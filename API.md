# Public API Documentation

## Table of Contents
- [Overview](#overview)
- [Core Types](#core-types)
- [Game Module](#game-module)
- [AI Module](#ai-module)
- [TUI Module](#tui-module)
- [Configuration](#configuration)
- [Error Handling](#error-handling)
- [Usage Examples](#usage-examples)

---

## Overview

This document describes the public API for the Fallout D&D project. The API is organized into three main modules:

1. **`game`** - Core game logic (character, combat, worldbook)
2. **`ai`** - AI dungeon master integration
3. **`tui`** - Terminal user interface

Most types are serializable (implement `Serialize`/`Deserialize`) for save/load functionality.

---

## Core Types

### GameState

**Location:** `src/game/mod.rs`

The central hub for all game data.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameState {
    pub character: Character,
    pub combat: CombatState,
    pub conversation: ConversationManager,
    pub story: StoryManager,  // Legacy, use conversation instead
    pub location: String,
    pub quest_log: Vec<String>,
    pub worldbook: Worldbook,
    pub day: u32,
}
```

#### Methods

```rust
impl GameState {
    /// Create a new game with the given character
    pub fn new(character: Character) -> Self;

    /// Migrate legacy story context to conversation system
    pub fn migrate_story_to_conversation(&mut self);
}
```

#### Example

```rust
use fallout_dnd::game::{GameState, character::{Character, Special}};

let special = Special::new();
let character = Character::new("Vault Dweller".to_string(), special);
let mut game = GameState::new(character);

// Add conversation turns
game.conversation.add_player_turn("I explore the wasteland".to_string());
game.conversation.add_dm_turn("You see ruins ahead".to_string());
```

---

## Game Module

### Character

**Location:** `src/game/character.rs`

Represents the player character with SPECIAL stats, skills, and inventory.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Character {
    pub name: SmartString,
    pub level: u32,
    pub experience: u32,
    pub special: Special,
    pub skills: Skills,
    pub max_hp: i32,
    pub current_hp: i32,
    pub max_ap: i32,
    pub current_ap: i32,
    pub caps: u32,
    pub inventory: Vec<Item>,
    pub equipped_weapon: Option<SmartString>,
    pub equipped_armor: Option<SmartString>,
    pub traits: Vec<SmartString>,
    pub perks: Vec<SmartString>,
}
```

#### Methods

```rust
impl Character {
    /// Create a new character with given name and SPECIAL stats
    pub fn new(name: impl Into<SmartString>, special: Special) -> Self;

    /// Apply damage to the character
    pub fn take_damage(&mut self, damage: i32);

    /// Heal the character (up to max HP)
    pub fn heal(&mut self, amount: i32);

    /// Check if character is alive
    pub fn is_alive(&self) -> bool;

    /// Restore action points to maximum
    pub fn restore_ap(&mut self);

    /// Use action points (returns true if enough AP available)
    pub fn use_ap(&mut self, amount: i32) -> bool;

    /// Add experience points
    pub fn add_experience(&mut self, xp: u32);

    /// Check if character can level up
    pub fn can_level_up(&self) -> bool;

    /// Level up the character (increases max HP, level)
    pub fn level_up(&mut self);

    /// Get damage string for equipped weapon
    pub fn get_equipped_damage(&self) -> SmartString;

    /// Get combat skill for currently equipped weapon
    pub fn get_weapon_skill(&self) -> u8;
}
```

#### Example

```rust
use fallout_dnd::game::character::{Character, Special};

let mut special = Special::new();
special.strength = 6;
special.endurance = 7;
special.agility = 8;

let mut character = Character::new("Lone Wanderer", special);
println!("HP: {}/{}", character.current_hp, character.max_hp);

// Take damage
character.take_damage(15);
println!("After damage: {}/{}", character.current_hp, character.max_hp);

// Heal
character.heal(10);
println!("After healing: {}/{}", character.current_hp, character.max_hp);

// Gain XP
character.add_experience(500);
if character.can_level_up() {
    character.level_up();
    println!("Leveled up to level {}!", character.level);
}
```

---

### Special

**Location:** `src/game/character.rs`

SPECIAL attribute system.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Special {
    pub strength: u8,     // 1-10
    pub perception: u8,   // 1-10
    pub endurance: u8,    // 1-10
    pub charisma: u8,     // 1-10
    pub intelligence: u8, // 1-10
    pub agility: u8,      // 1-10
    pub luck: u8,         // 1-10
}
```

#### Methods

```rust
impl Special {
    /// Create default SPECIAL (all stats = 1)
    pub fn new() -> Self;

    /// Calculate total points allocated
    pub fn total_points(&self) -> u8;
}
```

#### Stat Effects

- **Strength**: Melee damage, carry weight
- **Perception**: Accuracy, detection
- **Endurance**: Max HP (15 + STR + END×2)
- **Charisma**: Speech, barter
- **Intelligence**: Skill points
- **Agility**: Max AP (5 + AGI/2), small guns
- **Luck**: Critical chance

---

### Skills

**Location:** `src/game/character.rs`

18 Fallout-style skills derived from SPECIAL.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skills {
    pub small_guns: u8,
    pub big_guns: u8,
    pub energy_weapons: u8,
    pub unarmed: u8,
    pub melee_weapons: u8,
    pub throwing: u8,
    pub first_aid: u8,
    pub doctor: u8,
    pub sneak: u8,
    pub lockpick: u8,
    pub steal: u8,
    pub traps: u8,
    pub science: u8,
    pub repair: u8,
    pub speech: u8,
    pub barter: u8,
    pub gambling: u8,
    pub outdoorsman: u8,
}
```

#### Methods

```rust
impl Skills {
    /// Calculate skills from SPECIAL stats
    pub fn from_special(special: &Special) -> Self;

    /// Get a skill value by name
    pub fn get_skill(&self, name: &str) -> u8;
}
```

#### Skill Formulas

```rust
small_guns = 5 + (agility × 4)
speech = charisma × 5
science = intelligence × 4
lockpick = 10 + perception + agility
// ... etc.
```

---

### CombatState

**Location:** `src/game/combat.rs`

Manages active combat encounters.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatState {
    pub active: bool,
    pub round: u32,
    pub enemies: SmallVec<[Enemy; 8]>,  // Optimized for ≤8 enemies
}
```

#### Methods

```rust
impl CombatState {
    /// Create a new inactive combat state
    pub fn new() -> Self;

    /// Start combat with given enemies
    pub fn start_combat(&mut self, enemies: Vec<Enemy>);

    /// End combat (cleanup)
    pub fn end_combat(&mut self);

    /// Advance to next round
    pub fn next_round(&mut self);

    /// True when no enemy is alive (dead enemies stay in the list)
    pub fn all_enemies_dead(&self) -> bool;

    /// Sum of the XP of all dead enemies
    pub fn total_xp_reward(&self) -> u32;
}
```

---

### Enemy

**Location:** `src/game/combat.rs`

Represents an enemy in combat.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Enemy {
    pub name: SmartString,
    pub level: u32,
    pub max_hp: i32,
    pub current_hp: i32,
    pub armor_class: i32,
    pub damage: SmartString,  // e.g., "2d6+3"
    pub ap: i32,
    pub xp_reward: u32,
    pub skill: u8,
    pub strength: u8,
}
```

#### Methods

```rust
impl Enemy {
    /// Create a generic enemy with scaling stats
    pub fn new(name: &str, level: u32) -> Self;

    /// Create a raider enemy (human with guns)
    pub fn raider(level: u32) -> Self;

    /// Create a radroach enemy (weak insect)
    pub fn radroach(level: u32) -> Self;

    /// Create a super mutant enemy (tough elite)
    pub fn super_mutant(level: u32) -> Self;

    /// Check if enemy is alive
    pub fn is_alive(&self) -> bool;

    /// Apply damage to enemy
    pub fn take_damage(&mut self, damage: i32);
}
```

#### Example

```rust
use fallout_dnd::game::combat::{CombatState, Enemy};

let mut combat = CombatState::new();
combat.start_combat(vec![
    Enemy::raider(3),
    Enemy::raider(2),
    Enemy::radroach(1),
]);

println!("Combat started! {} enemies", combat.enemies.len());
```

---

### Combat Functions

**Location:** `src/game/combat.rs`

```rust
/// Roll dice (supports "2d6+3", "1d20", etc.)
pub fn roll_dice(dice_str: &str) -> i32;

/// Replace stat modifiers ("1d8+STR" → "1d8+3")
/// Returns Cow<str> to avoid allocations (hot path)
pub fn resolve_stat_modifiers(damage_str: &str, strength: u8) -> Cow<'_, str>;

/// Roll damage, add a flat bonus, double it on a critical hit
/// Call resolve_stat_modifiers first: "STR" counts as 0 here
pub fn calculate_damage(base_damage: &str, stat_bonus: i32, is_critical: bool) -> i32;

/// Make an attack roll
/// Returns (hit: bool, critical: bool)
pub fn attack_roll(attacker_skill: u8, target_ac: i32) -> (bool, bool);
```

#### Example

```rust
use fallout_dnd::game::combat::{attack_roll, calculate_damage, resolve_stat_modifiers, roll_dice};

// Roll dice
let damage = roll_dice("2d6+3");
println!("Rolled: {}", damage);

// Calculate weapon damage
let dice = resolve_stat_modifiers("1d8+STR", 6); // "1d8+3"
let total_damage = calculate_damage(&dice, 0, false);
println!("Total damage: {}", total_damage);

// Attack roll
let (hit, critical) = attack_roll(50, 15);
if hit {
    if critical {
        println!("Critical hit!");
    } else {
        println!("Hit!");
    }
}
```

---

### Items

**Location:** `src/game/items/`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: SmartString,
    pub name: SmartString,
    pub description: SmartString,
    pub item_type: ItemType,
    pub weight: f32,
    pub value: u32,
    pub quantity: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ItemType {
    Weapon(WeaponStats),
    Armor(ArmorStats),
    Consumable(ConsumableEffect),
    Misc,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WeaponStats {
    pub damage: SmartString,
    pub damage_type: DamageType,
    pub weapon_type: WeaponType,
    pub ap_cost: i32,
    pub ammo_type: Option<SmartString>,
    pub range: u32,
    pub critical_multiplier: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum WeaponType {
    SmallGun,      // Pistols, SMGs
    BigGun,        // Miniguns, rocket launchers
    EnergyWeapon,  // Laser, plasma
    MeleeWeapon,   // Swords, clubs
    Unarmed,       // Fists, brass knuckles
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ConsumableEffect {
    Healing(i32),
    RadAway(i32),
    StatBuff { stat: SmartString, amount: i32, duration: u32 },
    Addiction { effect: SmartString },
}
```

#### Methods

```rust
impl Item {
    /// Create a new weapon
    pub fn new_weapon(
        id: &str, name: &str, description: &str,
        damage: &str, damage_type: DamageType,
        weapon_type: WeaponType, ap_cost: i32, value: u32
    ) -> Self;

    /// Create a new armor
    pub fn new_armor(
        id: &str, name: &str, description: &str,
        dr: i32, value: u32
    ) -> Self;

    /// Create a new consumable
    pub fn new_consumable(
        id: &str, name: &str, description: &str,
        effect: ConsumableEffect, value: u32
    ) -> Self;
}

/// Get starting items for new characters
pub fn get_starting_items() -> Vec<Item>;
```

---

### Worldbook

**Location:** `src/game/worldbook.rs`

Persistent world knowledge tracking.

```rust
// SmartString is smartstring::alias::String

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Worldbook {
    pub locations: HashMap<SmartString, Location>,
    pub npcs: HashMap<SmartString, NPC>,
    pub events: Vec<WorldEvent>,
    pub current_location: Option<SmartString>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Location {
    pub id: SmartString,
    pub name: SmartString,
    pub name_lowercase: SmartString,  // Filled in by add_location, not saved
    pub description: SmartString,
    pub location_type: SmartString,   // "settlement", "ruin", "vault", "wasteland"
    pub npcs_present: Vec<SmartString>,
    pub atmosphere: Option<SmartString>,
    pub first_visited: Option<SmartString>,
    pub last_visited: Option<SmartString>,
    pub visit_count: u32,
    pub notes: Vec<SmartString>,
    pub state: HashMap<SmartString, SmartString>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NPC {
    pub id: SmartString,
    pub name: SmartString,
    pub name_lowercase: SmartString,  // Filled in by add_npc, not saved
    pub role: SmartString,
    pub personality: Vec<SmartString>,
    pub current_location: Option<SmartString>,
    pub disposition: i32,             // -100 to 100
    pub knowledge: Vec<SmartString>,
    pub notes: SmartString,
    pub alive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldEvent {
    pub timestamp: SmartString,       // RFC 3339
    pub location: Option<SmartString>,
    pub event_type: SmartString,      // "npc_met", "combat", "discovery", "dialogue"
    pub description: SmartString,
    pub entities: Vec<SmartString>,
}
```

#### Methods

```rust
impl Worldbook {
    /// Create a new empty worldbook
    pub fn new() -> Self;

    /// Create worldbook with default Fallout locations
    pub fn with_defaults() -> Self;

    /// Add or update a location
    pub fn add_location(&mut self, location: Location);

    /// Get a location by ID
    pub fn get_location(&self, id: &str) -> Option<&Location>;

    /// Add or update an NPC
    pub fn add_npc(&mut self, npc: NPC);

    /// Get an NPC by ID
    pub fn get_npc(&self, id: &str) -> Option<&NPC>;

    /// Add an event to the timeline
    pub fn add_event(&mut self, event: WorldEvent);

    /// Set current location
    pub fn set_current_location(&mut self, location_id: Option<SmartString>);

    /// Count a visit and update the visit timestamps
    pub fn visit_location(&mut self, location_id: &str);

    /// Build the text about the current location for the AI prompt
    pub fn build_context(&self) -> String;
}
```

---

### Persistence

**Location:** `src/game/persistence.rs`

Save/load system with security validation.

```rust
/// Save game state to file
pub fn save_to_file(game: &GameState, name: &str) -> Result<()>;

/// Load game state from file
pub fn load_from_file(name: &str) -> Result<GameState>;

/// List all available save files
pub fn list_save_files() -> Vec<String>;
```

#### Security

- Validates filenames (prevents path traversal)
- Allows only letters, numbers, `-` and `_`, up to 50 characters
- Save directory: `saves/`
- Format: JSON

#### Example

```rust
use fallout_dnd::game::{GameState, persistence};

// Save game
persistence::save_to_file(&game, "my_save")?;

// List saves
let saves = persistence::list_save_files();
for save in saves {
    println!("Found save: {}", save);
}

// Load game
let loaded_game = persistence::load_from_file("my_save")?;
```

---

## AI Module

### AIDungeonMaster

**Location:** `src/ai/mod.rs`

Main AI client for generating DM responses.

```rust
#[derive(Clone)]
pub struct AIDungeonMaster {
    config: LlamaConfig,
    client: reqwest::Client,
    token_cache: TokenCache,
    worldbook_cache: WorldbookCache,
}
```

#### Methods

```rust
impl AIDungeonMaster {
    /// Create a new AI dungeon master
    pub fn new(config: LlamaConfig) -> Self;

    /// Generate a response, token by token (returns channel)
    pub async fn generate_response_stream(
        &self,
        game_state: &GameState,
        player_action: &str
    ) -> Result<mpsc::Receiver<Result<String, String>>>;

    /// Test connection to llama.cpp server
    pub async fn test_connection(&self) -> Result<()>;

    /// Build prompt with game context (internal)
    async fn build_prompt(&self, game_state: &GameState, player_action: &str) -> String;
}
```

#### Example

```rust
use fallout_dnd::ai::AIDungeonMaster;
use fallout_dnd::config::Config;
use fallout_dnd::game::{character::{Character, Special}, GameState};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::load()?;
    let dm = AIDungeonMaster::new(config.llama);
    let game = GameState::new(Character::new("Wanderer", Special::new()));

    // Test connection
    dm.test_connection().await?;

    // Print the response as it arrives
    let mut tokens = dm.generate_response_stream(&game, "I explore the ruins").await?;
    while let Some(token) = tokens.recv().await {
        match token {
            Ok(text) => print!("{}", text),
            Err(e) => eprintln!("Stream error: {}", e),
        }
    }

    Ok(())
}
```

---

### ExtractionAI

**Location:** `src/ai/extractor.rs`

Asks a second, smaller model for the locations, NPCs and events in a narrative.

```rust
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ExtractedEntities {
    pub locations: Vec<ExtractedLocation>,  // name, description, location_type
    pub npcs: Vec<ExtractedNPC>,            // name, role, personality, location
    pub events: Vec<ExtractedEvent>,        // event_type, description, location, entities
}
```

#### Methods

```rust
impl ExtractionAI {
    /// Create a client for the extraction server
    pub fn new(server_url: String) -> Self;

    /// Send the narrative to the server and parse the answer
    pub async fn extract_entities(&self, narrative: &str) -> Result<ExtractedEntities>;

    /// Parse the JSON in a model's answer
    pub fn parse_extraction(&self, content: &str) -> Result<ExtractedEntities>;

    /// Test connection to the extraction server
    pub async fn test_connection(&self) -> Result<()>;
}

impl ExtractedEntities {
    /// Convert to worldbook entries
    pub fn to_worldbook_entries(&self) -> (Vec<Location>, Vec<NPC>, Vec<WorldEvent>);

    pub fn is_empty(&self) -> bool;

    /// E.g. "Found: 1 location(s), 1 NPC(s)"
    pub fn summary(&self) -> String;
}
```

---

### Prompt Caches

**Location:** `src/ai/cache.rs`

Moka caches used while building prompts. AI responses are not cached.

```rust
impl TokenCache {
    /// Token count of `text`, computed on a miss (10,000 entries, 5 minutes)
    pub async fn get_or_compute<F>(&self, text: &str, compute: F) -> usize
    where F: FnOnce(&str) -> usize;
}

impl WorldbookCache {
    /// Context text for a worldbook hash, computed on a miss (1,000 entries, 2 minutes)
    pub async fn get_or_compute<F>(&self, key: u64, compute: F) -> Arc<String>
    where F: FnOnce() -> String;
}

/// Hash of the worldbook, used as the WorldbookCache key
pub fn hash_worldbook_state(worldbook: &Worldbook) -> u64;
```

---

## TUI Module

### App

**Location:** `src/tui/app.rs`

Main TUI application state.

```rust
pub struct App {
    pub should_quit: bool,
    pub input: String,
    pub game_state: GameState,
    pub message_log: VecDeque<LogMessage>,
    pub view_mode: ViewMode,
    pub waiting_for_ai: bool,
    pub is_streaming: bool,
    // ... other fields
}

pub enum ViewMode {
    Normal,
    Inventory,
    Stats,
    Worldbook,
    Combat,
    Equipment,
    GameOver,
}
```

#### Methods

```rust
impl App {
    /// Create a new app for a game
    pub fn new(game_state: GameState) -> Self;

    /// Add lines to the message log
    pub fn add_system_message(&mut self, message: String);
    pub fn add_combat_message(&mut self, message: String);
    pub fn add_error_message(&mut self, message: String);

    /// Return the typed input and clear it
    pub fn take_input(&mut self) -> String;

    /// Switch between views
    pub fn set_view_mode(&mut self, mode: ViewMode);

    /// Save the game (default name: "quicksave")
    pub fn perform_save(&mut self, save_name: Option<&str>) -> bool;
}
```

Keyboard input is handled in `src/game/tui_game_loop.rs`, drawing in `tui::ui::render`.

---

### Terminal Initialization

**Location:** `src/tui/mod.rs`

```rust
/// Initialize terminal for TUI
pub fn init_terminal() -> io::Result<Terminal<CrosstermBackend<io::Stdout>>>;

/// Restore terminal to original state
pub fn restore_terminal(terminal: Terminal<CrosstermBackend<io::Stdout>>) -> io::Result<()>;
```

#### Example

```rust
use fallout_dnd::tui::{self, init_terminal, restore_terminal, App, Event, EventHandler};

let mut terminal = init_terminal()?;
let mut app = App::new(game_state);
let events = EventHandler::new(50); // Tick every 50 ms

while !app.should_quit {
    terminal.draw(|f| tui::ui::render(f, &app))?;

    if let Event::Key(key) = events.next()? {
        // Handle the key
        app.should_quit = tui::events::is_quit_key(key);
    }
}

restore_terminal(terminal)?;
```

---

## Configuration

### Config

**Location:** `src/config.rs`

```rust
#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub llama: LlamaConfig,
    pub game: GameConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LlamaConfig {
    pub server_url: String,      // Narrative AI
    pub extraction_url: String,  // Extraction AI
    pub temperature: f32,
    pub top_p: f32,
    pub top_k: i32,
    pub max_tokens: i32,
    pub context_window: i32,
    pub repeat_penalty: f32,
    pub system_prompt: String,
    pub auto_start: bool,
    // ... model paths and server settings, see config.toml
}

#[derive(Debug, Clone, Deserialize)]
pub struct GameConfig {
    pub starting_level: u32,
    pub starting_caps: u32,
    pub permadeath: bool,
    pub autosave_interval: u32,
}
```

#### Methods

```rust
impl Config {
    /// Load and validate config.toml from the current directory
    pub fn load() -> Result<Self, GameError>;

    /// Load config.toml or the defaults, then apply the environment variables
    /// LLAMA_SERVER_URL and EXTRACTION_AI_URL
    pub fn load_with_env() -> Result<Self, GameError>;

    /// Check that all values are in range
    pub fn validate(&self) -> Result<(), GameError>;
}

impl Default for Config { /* built-in defaults */ }
```

---

## Error Handling

### GameError

**Location:** `src/error.rs`

```rust
#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum GameError {
    #[error("Save file error: {0}")]
    SaveFileError(#[from] std::io::Error),

    #[error("AI connection failed: {0}")]
    AIConnectionError(String),

    #[error("Path traversal detected: {0}")]
    PathTraversalError(String),

    #[error("Configuration error: {0}")]
    Config(#[from] ConfigError),

    #[error("Invalid input: {0}")]
    InvalidInput(String),

    // ... other variants
}
```

All functions return `Result<T, GameError>` or `anyhow::Result<T>`.

---

## Usage Examples

### Complete Game Loop

```rust
use fallout_dnd::{
    ai::{extractor::ExtractionAI, AIDungeonMaster},
    config::Config,
    game::{character::{Character, Special}, tui_game_loop::run_game_with_tui, GameState},
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Load config
    let config = Config::load_with_env()?;

    // Initialize both AI clients
    let dm = AIDungeonMaster::new(config.llama.clone());
    let extractor = ExtractionAI::new(config.llama.extraction_url.clone());

    // Create character
    let mut special = Special::new();
    special.strength = 6;
    special.agility = 8;
    special.intelligence = 7;
    let game = GameState::new(Character::new("Wanderer", special));

    // Runs until the player quits, and restores the terminal
    run_game_with_tui(game, &dm, &extractor, config).await?;

    Ok(())
}
```

---

### Custom Combat Encounter

```rust
use fallout_dnd::game::character::Character;
use fallout_dnd::game::combat::{calculate_damage, CombatState, Enemy};

fn run_combat(character: &mut Character) {
    let mut combat = CombatState::new();

    // Spawn enemies
    combat.start_combat(vec![
        Enemy::raider(3),
        Enemy::raider(2),
        Enemy::super_mutant(5),
    ]);

    while combat.active {
        // Player turn
        if let Some(enemy) = combat.enemies.iter_mut().find(|e| e.is_alive()) {
            let damage = calculate_damage("2d6+3", 0, false);
            enemy.take_damage(damage);
            println!("Dealt {} damage to {}", damage, enemy.name);
        }

        if combat.all_enemies_dead() {
            println!("Victory!");
            character.add_experience(combat.total_xp_reward());
            break;
        }

        // Enemy turn (simplified)
        for enemy in combat.enemies.iter().filter(|e| e.is_alive()) {
            let damage = calculate_damage(&enemy.damage, 0, false);
            character.take_damage(damage);
            println!("{} dealt {} damage", enemy.name, damage);
        }

        if !character.is_alive() {
            println!("Game over!");
            break;
        }

        combat.next_round();
    }
}
```

---

### Working with Worldbook

```rust
use fallout_dnd::game::worldbook::{Location, WorldEvent, Worldbook, NPC};
use std::collections::HashMap;

let mut worldbook = Worldbook::with_defaults();

// Add a location
worldbook.add_location(Location {
    id: "ruins".into(),
    name: "Abandoned Ruins".into(),
    name_lowercase: "".into(), // Filled in by add_location
    description: "Crumbling buildings covered in radioactive dust".into(),
    location_type: "ruin".into(),
    npcs_present: vec![],
    atmosphere: None,
    first_visited: None,
    last_visited: None,
    visit_count: 0,
    notes: vec!["Found a stimpak here".into()],
    state: HashMap::new(),
});
worldbook.visit_location("ruins");
worldbook.set_current_location(Some("ruins".into()));

// Add an NPC
worldbook.add_npc(NPC {
    id: "doc_mitchell".into(),
    name: "Doc Mitchell".into(),
    name_lowercase: "".into(), // Filled in by add_npc
    role: "doctor".into(),
    personality: vec!["kind".into()],
    current_location: Some("ruins".into()),
    disposition: 50,
    knowledge: vec![],
    notes: "Saved my life".into(),
    alive: true,
});

// Add an event
worldbook.add_event(WorldEvent {
    timestamp: chrono::Utc::now().to_rfc3339().into(),
    location: Some("ruins".into()),
    event_type: "discovery".into(),
    description: "Discovered the ruins".into(),
    entities: vec![],
});

// Query worldbook
println!("Locations: {}", worldbook.locations.len());
println!("NPCs here: {}", worldbook.get_npcs_at_location("ruins").len());
println!("{}", worldbook.build_context());
```

---

## Performance Considerations

### Hot Path Functions

These functions are called frequently and have been optimized:

- `resolve_stat_modifiers` - Returns `Cow<str>` to avoid allocations
- `roll_dice` - Inline, minimal allocations
- `calculate_damage` - Inline, fast path for common case
- Worldbook lookups - HashMap O(1) average

### Memory-Efficient Types

- `SmallVec<[Enemy; 8]>` - Stack allocation for ≤8 enemies
- `SmartString` - Stack allocation for strings ≤23 bytes
- `mimalloc` - Global allocator (5-6x faster)

### Caching

- Token counts and worldbook context cached with Moka
- Token counting uses OnceLock singleton

---

## Thread Safety

`AIDungeonMaster` and `ExtractionAI` are cheap to clone (they share one HTTP client and its
caches), so a background task can own its copy:

```rust
let extractor = extractor.clone();

tokio::spawn(async move {
    extractor.extract_entities("You meet Doc Mitchell.").await
});
```

---

## Versioning

Current version: `0.1.0`

Save file compatibility:
- Supports migration from legacy story context
- Forward compatibility not guaranteed between versions
- Always backup saves before updating

---

## See Also

- [ARCHITECTURE.md](ARCHITECTURE.md) - System design overview
- [PERFORMANCE.md](PERFORMANCE.md) - Performance optimizations
- [TESTING.md](TESTING.md) - Testing guide
- [README.md](README.md) - Getting started

---

**Last updated:** 2025-11-21
