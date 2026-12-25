//! # AI Module
//!
//! AI Dungeon Master integration using llama.cpp for dynamic storytelling.
//!
//! ## Overview
//!
//! This module provides the AI dungeon master functionality that powers the
//! narrative experience. It communicates with a local llama.cpp server to
//! generate contextual responses based on game state, player actions, and
//! world knowledge.
//!
//! ## Key Components
//!
//! - [`AIDungeonMaster`]: Main AI client that generates DM responses
//! - [`extractor`]: Extracts structured game commands from AI responses
//!
//! ## Architecture
//!
//! The AI system:
//! 1. Builds a comprehensive prompt with game context
//! 2. Sends HTTP request to llama.cpp server
//! 3. Receives natural language response
//! 4. Extracts game commands (combat, items, etc.) from response
//!
//! ## Context Management
//!
//! The AI prompt includes:
//! - Character stats (SPECIAL, skills, HP, inventory)
//! - Combat state (active enemies, round number)
//! - Story context (last 10 conversation messages)
//! - Worldbook knowledge (known locations, NPCs, events)
//! - Current location and quest log
//!
//! ## Example
//!
//! ```no_run
//! use fallout_dnd::ai::AIDungeonMaster;
//! use fallout_dnd::config::Config;
//!
//! #[tokio::main]
//! async fn main() -> anyhow::Result<()> {
//!     let config = Config::default();
//!     let dm = AIDungeonMaster::new(config.llama);
//!
//!     // Test connection before use
//!     dm.test_connection().await?;
//!
//!     Ok(())
//! }
//! ```

pub mod cache;
pub mod extractor;
pub mod server_manager;

use crate::config::LlamaConfig;
use crate::error::GameError;
use crate::game::GameState;
use crate::templates::{
    self, CharacterContext, CombatContext, EnemyContext, SkillsContext, SpecialStats,
};
use anyhow::Result;
use cache::{TokenCache, WorldbookCache};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::Duration;
use tiktoken_rs::CoreBPE;
use tokio::sync::mpsc;

#[derive(Debug, Serialize)]
struct LlamaRequest {
    prompt: String,
    temperature: f32,
    top_p: f32,
    top_k: i32,
    n_predict: i32,
    repeat_penalty: f32,
    stop: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
}

/// Streaming response chunk from llama.cpp
#[derive(Debug, Deserialize)]
struct LlamaStreamChunk {
    content: String,
    #[serde(default)]
    stop: bool,
}

/// Error response from llama.cpp (used when stream chunk parsing fails)
///
/// The server sends `{"error": {"code": .., "message": "..", "type": ".."}}`;
/// older builds sent a plain string.
#[derive(Debug, Deserialize)]
struct LlamaErrorResponse {
    #[serde(default)]
    error: Option<serde_json::Value>,
}

impl LlamaErrorResponse {
    /// Human-readable error text, if this is an error response at all
    fn into_message(self) -> Option<String> {
        let error = self.error?;
        let text = error.as_str().or_else(|| error.get("message")?.as_str());
        Some(text.map_or_else(|| error.to_string(), str::to_string))
    }
}

/// Splits a server-sent event byte stream into the payloads of its `data:` lines
///
/// Network chunks can end anywhere, including inside a multi-byte character, so
/// bytes are kept until their line is complete and only then decoded.
#[derive(Default)]
struct SseDecoder {
    buffer: Vec<u8>,
}

impl SseDecoder {
    fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(bytes);

        let mut payloads = Vec::new();
        while let Some(line_end) = self.buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=line_end).collect();
            if let Some(data) = String::from_utf8_lossy(&line).strip_prefix("data: ") {
                payloads.push(data.trim_end().to_string());
            }
        }
        payloads
    }
}

#[derive(Clone)]
pub struct AIDungeonMaster {
    config: LlamaConfig,
    client: reqwest::Client,
    token_cache: TokenCache,
    worldbook_cache: WorldbookCache,
}

impl AIDungeonMaster {
    pub fn new(config: LlamaConfig) -> Self {
        AIDungeonMaster {
            config,
            client: reqwest::Client::new(),
            token_cache: TokenCache::new(),
            worldbook_cache: WorldbookCache::new(),
        }
    }

    /// Generate a streaming response from the AI DM
    /// Returns a channel receiver that yields tokens as they are generated
    pub async fn generate_response_stream(
        &self,
        game_state: &GameState,
        player_action: &str,
    ) -> Result<mpsc::Receiver<Result<String, String>>> {
        let prompt = self.build_prompt(game_state, player_action).await;

        let request = LlamaRequest {
            prompt,
            temperature: self.config.temperature,
            top_p: self.config.top_p,
            top_k: self.config.top_k,
            n_predict: self.config.max_tokens,
            repeat_penalty: self.config.repeat_penalty,
            stop: vec![
                ">>> PLAYER:".to_string(),
                "\n>>> PLAYER:".to_string(),
                "Player:".to_string(),
                "\nPlayer:".to_string(),
            ],
            stream: Some(true), // Enable streaming for real-time token display
        };

        let url = format!("{}/completion", self.config.server_url);

        tracing::debug!(
            "Sending streaming request to: {}, prompt length: {} chars",
            url,
            request.prompt.len()
        );

        let response = self
            .client
            .post(&url)
            .json(&request)
            .timeout(Duration::from_secs(600)) // 10 minutes for slow generation
            .send()
            .await
            .map_err(|e| {
                GameError::AIConnectionError(format!(
                    "Failed to connect to llama.cpp server: {}. Make sure it's running at {}",
                    e, self.config.server_url
                ))
            })?;

        tracing::debug!("Got response with status: {}", response.status());

        if !response.status().is_success() {
            return Err(GameError::AIConnectionError(format!(
                "llama.cpp server returned error: {}",
                response.status()
            ))
            .into());
        }

        // Create a channel to send tokens
        let (tx, rx) = mpsc::channel::<Result<String, String>>(100);

        // Process streaming SSE response in background task
        tokio::spawn(async move {
            tracing::debug!("Starting to process streaming response");

            // Get the response body as bytes stream
            let mut stream = response.bytes_stream();
            use futures_util::StreamExt;

            let mut decoder = SseDecoder::default();

            while let Some(chunk_result) = stream.next().await {
                match chunk_result {
                    Ok(bytes) => {
                        for data in decoder.push(&bytes) {
                            // Parse the JSON chunk
                            match serde_json::from_str::<LlamaStreamChunk>(&data) {
                                Ok(chunk) => {
                                    if !chunk.content.is_empty()
                                        && tx.send(Ok(chunk.content)).await.is_err()
                                    {
                                        tracing::debug!("Receiver dropped, stopping stream");
                                        return;
                                    }
                                    if chunk.stop {
                                        tracing::debug!("Stream completed (stop=true)");
                                        return;
                                    }
                                }
                                Err(e) => {
                                    // Try parsing as error response
                                    if let Some(error) =
                                        serde_json::from_str::<LlamaErrorResponse>(&data)
                                            .ok()
                                            .and_then(LlamaErrorResponse::into_message)
                                    {
                                        let _ = tx.send(Err(error)).await;
                                        return;
                                    }
                                    tracing::warn!(
                                        "Failed to parse stream chunk: {} - data: {}",
                                        e,
                                        data
                                    );
                                }
                            }
                        }
                    }
                    Err(e) => {
                        tracing::error!("Stream error: {}", e);
                        let _ = tx.send(Err(format!("Stream error: {}", e))).await;
                        return;
                    }
                }
            }

            tracing::debug!("Stream ended naturally");
        });

        Ok(rx)
    }

    /// Accurate token counting using tiktoken-rs with caching
    ///
    /// Uses the cl100k_base tokenizer (used by GPT-4 and similar models).
    /// The tokenizer is cached globally to avoid re-initialization overhead.
    /// Token counts are cached using TokenCache for 10-50x speedup on repeated text.
    async fn estimate_tokens(&self, text: &str) -> usize {
        static TOKENIZER: OnceLock<CoreBPE> = OnceLock::new();

        self.token_cache
            .get_or_compute(text, |text| {
                let bpe = TOKENIZER.get_or_init(|| {
                    tiktoken_rs::cl100k_base()
                        .expect("Failed to initialize tokenizer - this should never fail")
                });
                bpe.encode_with_special_tokens(text).len()
            })
            .await
    }

    /// Build the prompt with game context (with caching)
    ///
    /// Uses WorldbookCache to cache expensive worldbook context building (~20x speedup).
    /// Drops the oldest conversation turns when the prompt would not fit the context window.
    async fn build_prompt(&self, game_state: &GameState, player_action: &str) -> String {
        let mut system = String::with_capacity(4096);

        // System prompt from template
        match templates::render_system_prompt() {
            Ok(system_prompt) => {
                system.push_str(&system_prompt);
                system.push_str("\n\n");
            }
            Err(e) => {
                // Fallback to config system prompt if template fails
                tracing::error!("Failed to render system prompt template: {}", e);
                system.push_str(&self.config.system_prompt);
                system.push_str("\n\n");
            }
        }

        // Build context from templates
        let character_ctx = Self::build_character_context(&game_state.character);
        let inventory_items: Vec<String> = game_state
            .character
            .inventory
            .iter()
            .map(|item| item.name.to_string())
            .collect();

        let combat_ctx = if game_state.combat.active {
            Some(Self::build_combat_context(&game_state.combat))
        } else {
            None
        };

        // Get conversation history
        let mut conversation_history = if !game_state.conversation.is_empty() {
            Self::get_conversation_messages(&game_state.conversation)
        } else if !game_state.story.is_empty() {
            // Fallback for old save files
            game_state.story.get_all().iter().cloned().collect()
        } else {
            Vec::new()
        };

        // Location, worldbook (with caching) and current player action
        let mut ending = format!("Location: {}\n\n", game_state.location);

        // Use WorldbookCache to cache expensive worldbook.build_context() calls
        let worldbook_hash = cache::hash_worldbook_state(&game_state.worldbook);
        let worldbook_context = self
            .worldbook_cache
            .get_or_compute(worldbook_hash, || game_state.worldbook.build_context())
            .await;

        if !worldbook_context.is_empty() {
            ending.push_str(&worldbook_context);
            ending.push('\n');
        }

        ending.push_str(&format!(">>> PLAYER: {}\n\n>>> DM (YOU):", player_action));

        // Keep the prompt within 75% of the context window (leaving room for response)
        let context_window = self.context_window();
        let token_limit = (context_window as f32 * 0.75) as usize;

        loop {
            // Render context template
            let context = match templates::render_context(
                Some(&character_ctx),
                Some(&inventory_items),
                combat_ctx.as_ref(),
                Some(&conversation_history),
            ) {
                Ok(context) => context,
                Err(e) => {
                    tracing::error!("Failed to render context template: {}", e);
                    // Fallback to old methods if template fails
                    Self::build_character_section(&game_state.character)
                        + Self::build_inventory_section(&game_state.character.inventory).as_str()
                }
            };

            let prompt = format!("{}{}{}", system, context, ending);
            let estimated_tokens = self.estimate_tokens(&prompt).await;
            if estimated_tokens <= token_limit {
                return prompt;
            }

            if conversation_history.is_empty() {
                tracing::warn!(
                    "Large prompt detected: {} tokens ({}% of {} token context window). Consider reducing worldbook or raising the context window.",
                    estimated_tokens,
                    (estimated_tokens as f32 / context_window as f32 * 100.0) as usize,
                    context_window
                );
                return prompt;
            }

            tracing::debug!(
                "Prompt is {} tokens (limit {}), dropping oldest conversation turn",
                estimated_tokens,
                token_limit
            );
            conversation_history.remove(0);
        }
    }

    /// Context window the server really has: one we start ourselves gets `narrative_ctx_size`
    fn context_window(&self) -> i32 {
        if self.config.auto_start {
            self.config
                .context_window
                .min(self.config.narrative_ctx_size)
        } else {
            self.config.context_window
        }
    }

    /// Build character context for templates
    fn build_character_context(character: &crate::game::character::Character) -> CharacterContext {
        CharacterContext {
            name: character.name.as_str().to_string(),
            level: character.level as u8,
            current_hp: character.current_hp,
            max_hp: character.max_hp,
            current_ap: character.current_ap as u8,
            max_ap: character.max_ap as u8,
            caps: character.caps,
            special: SpecialStats {
                strength: character.special.strength,
                perception: character.special.perception,
                endurance: character.special.endurance,
                charisma: character.special.charisma,
                intelligence: character.special.intelligence,
                agility: character.special.agility,
                luck: character.special.luck,
            },
            skills: SkillsContext {
                small_guns: character.skills.small_guns,
                speech: character.skills.speech,
                lockpick: character.skills.lockpick,
                science: character.skills.science,
                sneak: character.skills.sneak,
            },
        }
    }

    /// Build combat context for templates
    fn build_combat_context(combat: &crate::game::combat::CombatState) -> CombatContext {
        CombatContext {
            round: combat.round,
            enemies: combat
                .enemies
                .iter()
                .map(|enemy| EnemyContext {
                    name: enemy.name.as_str().to_string(),
                    current_hp: enemy.current_hp,
                    is_alive: enemy.is_alive(),
                })
                .collect(),
        }
    }

    /// Get conversation messages for templates
    fn get_conversation_messages(
        conversation: &crate::game::conversation::ConversationManager,
    ) -> Vec<String> {
        conversation
            .get_recent_turns(10)
            .iter()
            .map(|turn| format!("{:?}: {}", turn.speaker, turn.message))
            .collect()
    }

    /// Build character stats section (legacy fallback)
    fn build_character_section(character: &crate::game::character::Character) -> String {
        // SPECIAL stats - IMPORTANT: These are the actual character stats, do not make up different ones!
        format!(
            "CHARACTER: {} (Level {})\n\
             HP: {}/{} | AP: {}/{} | Caps: {}\n\
             SPECIAL: S:{} P:{} E:{} C:{} I:{} A:{} L:{}\n\
             Skills: Small Guns:{} Speech:{} Lockpick:{} Science:{} Sneak:{}\n",
            character.name,
            character.level,
            character.current_hp,
            character.max_hp,
            character.current_ap,
            character.max_ap,
            character.caps,
            character.special.strength,
            character.special.perception,
            character.special.endurance,
            character.special.charisma,
            character.special.intelligence,
            character.special.agility,
            character.special.luck,
            character.skills.small_guns,
            character.skills.speech,
            character.skills.lockpick,
            character.skills.science,
            character.skills.sneak
        )
    }

    /// Build inventory section (legacy fallback)
    fn build_inventory_section(inventory: &[crate::game::items::Item]) -> String {
        if inventory.is_empty() {
            return String::new();
        }

        let items: Vec<&str> = inventory.iter().map(|item| item.name.as_str()).collect();

        format!("Inventory: {}\n", items.join(", "))
    }

    /// Test connection to llama.cpp server
    pub async fn test_connection(&self) -> Result<()> {
        let url = format!("{}/health", self.config.server_url);

        let response = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|_| {
                GameError::AIConnectionError(format!(
                    "Cannot connect to llama.cpp at {}. Is it running?",
                    self.config.server_url
                ))
            })?;

        // llama-server answers 503 while the model is still loading
        if !response.status().is_success() {
            return Err(GameError::AIConnectionError(format!(
                "llama.cpp at {} is not ready: {}",
                self.config.server_url,
                response.status()
            ))
            .into());
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sse_decoder_character_split_across_chunks() {
        let stream = "data: {\"content\":\"caf\u{e9} \u{2014} \u{201c}hi\u{201d}\"}\n\ndata: {\"stop\":true}\n\n";
        let expected = vec![
            "{\"content\":\"caf\u{e9} \u{2014} \u{201c}hi\u{201d}\"}".to_string(),
            "{\"stop\":true}".to_string(),
        ];

        // Wherever the network cuts the stream, nothing may be lost
        for cut in 0..=stream.len() {
            let mut decoder = SseDecoder::default();
            let mut payloads = decoder.push(&stream.as_bytes()[..cut]);
            payloads.extend(decoder.push(&stream.as_bytes()[cut..]));
            assert_eq!(payloads, expected, "cut at byte {}", cut);
        }
    }

    #[test]
    fn test_error_response_object_and_string() {
        let message = |json: &str| {
            serde_json::from_str::<LlamaErrorResponse>(json)
                .unwrap()
                .into_message()
        };

        assert_eq!(
            message(
                r#"{"error":{"code":500,"message":"Context size has been exceeded.","type":"server_error"}}"#
            ),
            Some("Context size has been exceeded.".to_string())
        );
        assert_eq!(
            message(r#"{"error":"out of memory"}"#),
            Some("out of memory".to_string())
        );
        assert_eq!(message(r#"{"other":1}"#), None);
    }

    #[tokio::test]
    async fn test_prompt_drops_oldest_turns_to_fit_context_window() {
        use crate::game::character::{Character, Special};

        let mut game = GameState::new(Character::new("Tester".to_string(), Special::new()));
        for turn in 0..5 {
            game.conversation
                .add_player_turn(format!("player turn {}", turn));
            game.conversation.add_dm_turn(format!(
                "dm turn {} {}",
                turn,
                "wasteland dust ".repeat(600)
            ));
        }

        let config = crate::config::Config::default().llama;
        let limit = config.context_window as usize * 3 / 4;
        let dm = AIDungeonMaster::new(config);
        let prompt = dm.build_prompt(&game, "I open the door").await;

        assert!(dm.estimate_tokens(&prompt).await <= limit);
        assert!(!prompt.contains("player turn 0"));
        assert!(prompt.contains("dm turn 4"));
        assert!(prompt.ends_with(">>> PLAYER: I open the door\n\n>>> DM (YOU):"));
    }

    #[tokio::test]
    async fn test_prompt_keeps_short_conversation() {
        use crate::game::character::{Character, Special};

        let mut game = GameState::new(Character::new("Tester".to_string(), Special::new()));
        game.conversation.add_player_turn("first words".to_string());

        let dm = AIDungeonMaster::new(crate::config::Config::default().llama);
        let prompt = dm.build_prompt(&game, "I wait").await;

        assert!(prompt.contains("first words"));
    }

    #[tokio::test]
    async fn test_connection_reports_server_still_loading() {
        use std::io::{BufRead, BufReader, Write};

        for (status, ready) in [("503 Service Unavailable", false), ("200 OK", true)] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                let request = BufReader::new(socket.try_clone().unwrap());
                for line in request.lines() {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                write!(
                    socket,
                    "HTTP/1.1 {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    status
                )
                .unwrap();
            });

            let mut config = crate::config::Config::default().llama;
            config.server_url = format!("http://{}", address);
            let result = AIDungeonMaster::new(config).test_connection().await;

            server.join().unwrap();
            assert_eq!(result.is_ok(), ready, "{}", status);
        }
    }
}
