//! AI Server Process Manager
//!
//! Manages the lifecycle of llama.cpp server processes for the AI Dungeon Master.
//! Handles automatic startup, health checking, and cleanup of server processes.

use crate::error::GameError;
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;
use tokio::time::sleep;

/// Configuration for a single AI server instance
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Path to the llama-server executable
    pub executable: PathBuf,
    /// Path to the model file
    pub model_path: PathBuf,
    /// Port number to run on if `url` does not name one
    pub port: u16,
    /// Context size for the model
    pub ctx_size: usize,
    /// Number of threads to use
    pub threads: usize,
    /// Number of layers to offload to GPU (0 = CPU only, 99 = all layers)
    pub gpu_layers: usize,
    /// Server URL (e.g., "http://localhost:8080")
    pub url: String,
    /// Human-readable name for this server
    pub name: String,
    // ===== SPEED OPTIMIZATIONS =====
    /// Enable Flash Attention for faster GPU inference
    pub flash_attention: bool,
    /// Enable continuous batching for better throughput
    pub continuous_batching: bool,
    /// Keep KV cache in VRAM (faster but uses more VRAM)
    pub no_kv_offload: bool,
    /// Memory-map the model file for faster loading
    pub mmap: bool,
    /// Lock model in RAM to prevent swapping
    pub mlock: bool,
    /// Batch size for prompt processing
    pub batch_size: i32,
    /// Micro batch size for parallelism
    pub ubatch_size: i32,
    /// KV cache quantization type for K (q8_0, q4_0, f16, f32)
    pub cache_type_k: String,
    /// KV cache quantization type for V (q8_0, q4_0, f16, f32)
    pub cache_type_v: String,
}

impl ServerConfig {
    /// Port the game will talk to: the one in `url`, so that both sides agree
    fn listen_port(&self) -> u16 {
        reqwest::Url::parse(&self.url)
            .ok()
            .and_then(|url| url.port())
            .unwrap_or(self.port)
    }
}

/// Manages AI server processes
pub struct ServerManager {
    narrative_config: Option<ServerConfig>,
    extraction_config: Option<ServerConfig>,
    narrative_process: Option<Child>,
    extraction_process: Option<Child>,
}

impl ServerManager {
    /// Create a new server manager with the given configurations
    pub fn new(
        narrative_config: Option<ServerConfig>,
        extraction_config: Option<ServerConfig>,
    ) -> Self {
        Self {
            narrative_config,
            extraction_config,
            narrative_process: None,
            extraction_process: None,
        }
    }

    /// Start both servers if they're not already running
    pub async fn ensure_servers_running(&mut self) -> Result<()> {
        // Start narrative server if configured
        if let Some(config) = &self.narrative_config {
            if !self.is_server_running(&config.url).await {
                tracing::info!(
                    "Starting narrative AI server on port {}",
                    config.listen_port()
                );
                self.narrative_process = Some(self.start_server(config)?);
            } else {
                tracing::info!("Narrative AI server already running at {}", config.url);
            }
        }

        // Start extraction server if configured
        if let Some(config) = &self.extraction_config {
            if !self.is_server_running(&config.url).await {
                tracing::info!(
                    "Starting extraction AI server on port {}",
                    config.listen_port()
                );
                self.extraction_process = Some(self.start_server(config)?);
            } else {
                tracing::info!("Extraction AI server already running at {}", config.url);
            }
        }

        // Wait for servers to be ready
        if self.narrative_process.is_some() || self.extraction_process.is_some() {
            tracing::info!("Waiting for AI servers to initialize...");
            self.wait_for_servers_ready().await?;
        }

        Ok(())
    }

    /// Start a single server process
    fn start_server(&self, config: &ServerConfig) -> Result<Child> {
        // Convert paths to absolute paths
        let current_dir = std::env::current_dir().map_err(|e| {
            GameError::AIConnectionError(format!("Failed to get current directory: {}", e))
        })?;

        let executable = if config.executable.is_absolute() {
            config.executable.clone()
        } else {
            current_dir.join(&config.executable)
        };

        let model_path = if config.model_path.is_absolute() {
            config.model_path.clone()
        } else {
            current_dir.join(&config.model_path)
        };

        tracing::info!(
            "Starting {} server: exe={:?}, model={:?}",
            config.name,
            executable,
            model_path
        );

        // Redirect stdout/stderr to log files for debugging
        let log_dir = current_dir.join("llama-cpp");
        std::fs::create_dir_all(&log_dir).ok();

        let log_file_name = format!("server-{}.log", config.listen_port());
        let log_path = log_dir.join(log_file_name);

        let log_file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| GameError::AIConnectionError(format!("Failed to open log file: {}", e)))?;

        let child = Self::build_command(config, &executable, &model_path)
            .stdout(log_file.try_clone().unwrap())
            .stderr(log_file)
            .spawn()
            .map_err(|e| {
                GameError::AIConnectionError(format!(
                    "Failed to start {} server: {}. Make sure llama-server exists at {:?}",
                    config.name, e, executable
                ))
            })?;

        tracing::info!(
            "Started {} server (PID: {}) - logs: {:?}",
            config.name,
            child.id(),
            log_path
        );

        Ok(child)
    }

    /// Build the llama-server command line for a configuration
    fn build_command(config: &ServerConfig, executable: &Path, model_path: &Path) -> Command {
        // Build command with required parameters
        let mut cmd = Command::new(executable);
        cmd.arg("-m")
            .arg(model_path)
            .arg("--port")
            .arg(config.listen_port().to_string())
            .arg("-c")
            .arg(config.ctx_size.to_string())
            .arg("--threads")
            .arg(config.threads.to_string())
            .arg("-ngl") // GPU layers parameter
            .arg(config.gpu_layers.to_string());

        // ===== SPEED OPTIMIZATIONS =====
        let mut speedhacks: Vec<&str> = Vec::new();

        // Flash Attention for faster GPU inference (new syntax in llama.cpp b7150+)
        if config.flash_attention {
            cmd.arg("--flash-attn").arg("on");
            speedhacks.push("flash-attn");
        }

        // Continuous batching for better throughput (new syntax in llama.cpp b7150+)
        if config.continuous_batching {
            cmd.arg("--cont-batching");
            speedhacks.push("cont-batch");
        } else {
            // On by default in llama.cpp, so it has to be turned off explicitly
            cmd.arg("--no-cont-batching");
        }

        // Keep KV cache in VRAM (faster inference, uses more VRAM)
        if config.no_kv_offload {
            cmd.arg("--no-kv-offload");
            speedhacks.push("no-kv-offload");
        }

        // Memory-map is enabled by default in modern llama.cpp
        // No need to pass --mmap flag (it's not supported in newer versions)
        if config.mmap {
            speedhacks.push("mmap(default)");
        } else {
            cmd.arg("--no-mmap");
        }

        // Lock model in RAM to prevent swapping
        if config.mlock {
            cmd.arg("--mlock");
            speedhacks.push("mlock");
        }

        // Batch size for prompt processing
        if config.batch_size > 0 {
            cmd.arg("-b").arg(config.batch_size.to_string());
        }

        // Micro batch size for parallelism
        if config.ubatch_size > 0 {
            cmd.arg("-ub").arg(config.ubatch_size.to_string());
        }

        // KV cache quantization
        if !config.cache_type_k.is_empty() && config.cache_type_k != "f16" {
            cmd.arg("--cache-type-k").arg(&config.cache_type_k);
            speedhacks.push("kv-quant");
        }
        if !config.cache_type_v.is_empty() && config.cache_type_v != "f16" {
            cmd.arg("--cache-type-v").arg(&config.cache_type_v);
        }

        tracing::info!(
            "{} server speedhacks enabled: [{}]",
            config.name,
            speedhacks.join(", ")
        );

        cmd
    }

    /// Check if a server is responding at the given URL
    async fn is_server_running(&self, url: &str) -> bool {
        Self::health_status(url)
            .await
            .is_some_and(|status| status.is_success())
    }

    /// Status of the health endpoint, or None if nothing answers at the URL
    async fn health_status(url: &str) -> Option<reqwest::StatusCode> {
        let health_url = format!("{}/health", url);
        let client = reqwest::Client::new();

        client
            .get(&health_url)
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .ok()
            .map(|response| response.status())
    }

    /// Wait for all started servers to be ready to accept requests
    async fn wait_for_servers_ready(&mut self) -> Result<()> {
        let max_wait = Duration::from_secs(60); // Wait up to 60 seconds
        let check_interval = Duration::from_secs(2);
        let start = std::time::Instant::now();

        // Determine which servers we need to wait for
        let mut waiting: Vec<(&ServerConfig, &mut Child)> = Vec::new();

        if let (Some(config), Some(process)) = (&self.narrative_config, &mut self.narrative_process)
        {
            waiting.push((config, process));
        }

        if let (Some(config), Some(process)) =
            (&self.extraction_config, &mut self.extraction_process)
        {
            waiting.push((config, process));
        }

        let mut exited_servers: Vec<&str> = Vec::new();

        while !waiting.is_empty() && start.elapsed() < max_wait {
            // Check each server
            let mut still_waiting = Vec::new();
            for (config, process) in waiting {
                let exited = matches!(process.try_wait(), Ok(Some(_)));

                match Self::health_status(&config.url).await {
                    Some(status) if status.is_success() => {
                        tracing::info!("{} server is ready", config.name);
                    }
                    // Our process is gone and nobody else is loading a model at that URL
                    None if exited => {
                        tracing::error!("{} server exited during startup", config.name);
                        exited_servers.push(&config.name);
                    }
                    _ => still_waiting.push((config, process)),
                }
            }
            waiting = still_waiting;

            if !waiting.is_empty() {
                sleep(check_interval).await;
            }
        }

        if !exited_servers.is_empty() {
            return Err(GameError::AIConnectionError(format!(
                "Servers exited during startup: {:?}. Check that model files exist and see the server-<port>.log files in llama-cpp/.",
                exited_servers
            ))
            .into());
        }

        // Check which servers failed to start
        if !waiting.is_empty() {
            let failed_servers: Vec<&str> = waiting
                .iter()
                .map(|(config, _)| config.name.as_str())
                .collect();

            return Err(GameError::AIConnectionError(format!(
                "Timeout waiting for servers to start: {:?}. Check that model files exist and llama-server is compatible.",
                failed_servers
            ))
            .into());
        }

        tracing::info!("All AI servers are ready");
        Ok(())
    }

    /// Stop all running servers
    pub fn stop_servers(&mut self) {
        if let Some(mut process) = self.narrative_process.take() {
            tracing::info!("Stopping narrative AI server (PID: {})", process.id());
            let _ = process.kill();
        }

        if let Some(mut process) = self.extraction_process.take() {
            tracing::info!("Stopping extraction AI server (PID: {})", process.id());
            let _ = process.kill();
        }
    }
}

impl Drop for ServerManager {
    fn drop(&mut self) {
        self.stop_servers();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config(url: &str) -> ServerConfig {
        ServerConfig {
            executable: PathBuf::from("llama-server"),
            model_path: PathBuf::from("model.gguf"),
            port: 8080,
            ctx_size: 8192,
            threads: 8,
            gpu_layers: 99,
            url: url.to_string(),
            name: "Test AI".to_string(),
            flash_attention: true,
            continuous_batching: true,
            no_kv_offload: false,
            mmap: true,
            mlock: false,
            batch_size: 2048,
            ubatch_size: 512,
            cache_type_k: "q8_0".to_string(),
            cache_type_v: "q8_0".to_string(),
        }
    }

    #[test]
    fn test_listen_port_follows_url() {
        assert_eq!(test_config("http://localhost:9090").listen_port(), 9090);
        assert_eq!(test_config("http://localhost").listen_port(), 8080);
        assert_eq!(test_config("not a url").listen_port(), 8080);
    }

    #[test]
    fn test_command_turns_off_llama_defaults() {
        let args = |config: &ServerConfig| -> Vec<String> {
            ServerManager::build_command(config, &config.executable, &config.model_path)
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        };
        let has = |args: &[String], flag: &str| args.iter().any(|arg| arg == flag);

        let mut config = test_config("http://localhost:8080");
        let enabled = args(&config);
        assert!(has(&enabled, "--cont-batching"));
        assert!(!has(&enabled, "--no-cont-batching"));
        assert!(!has(&enabled, "--no-mmap"));

        config.mmap = false;
        config.continuous_batching = false;
        let disabled = args(&config);
        assert!(has(&disabled, "--no-mmap"));
        assert!(has(&disabled, "--no-cont-batching"));
        assert!(!has(&disabled, "--cont-batching"));
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn test_wait_stops_when_server_exits() {
        // A port nothing listens on: bound once to reserve a free one, then released
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let config = test_config(&format!("http://127.0.0.1:{}", port));

        let mut manager = ServerManager::new(Some(config), None);
        let mut process = Command::new("false").spawn().unwrap();
        process.wait().unwrap();
        manager.narrative_process = Some(process);

        let start = std::time::Instant::now();
        let error = manager.wait_for_servers_ready().await.unwrap_err();

        assert!(error.to_string().contains("exited during startup"));
        assert!(start.elapsed() < Duration::from_secs(30));
    }
}
