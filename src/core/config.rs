use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tracing::Level;

use super::error::MemForgeError;

const DEFAULT_CONFIG_DIR: &str = "memforge";

/// Runtime configuration loaded from optional TOML and environment overrides.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Log filter directive (same syntax as `RUST_LOG`), e.g. `memforge=info`.
    #[serde(default = "default_log_filter")]
    pub log_filter: String,
}

fn default_log_filter() -> String {
    "memforge=info".to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            log_filter: default_log_filter(),
        }
    }
}

impl Config {
    /// Resolve `~/.config/memforge/config.toml` (or `XDG_CONFIG_HOME`) when present.
    pub fn load_user_overrides() -> Self {
        let path = default_config_path();
        Self::from_file(&path).unwrap_or_default()
    }

    pub fn from_file(path: &Path) -> std::result::Result<Self, MemForgeError> {
        let raw =
            std::fs::read_to_string(path).map_err(|e| MemForgeError::Config(e.to_string()))?;
        toml::from_str(&raw).map_err(|e| MemForgeError::Config(e.to_string()))
    }

    /// Applies `RUST_LOG` over [`Self::log_filter`] if set.
    pub fn effective_log_filter(&self) -> String {
        std::env::var("RUST_LOG").unwrap_or_else(|_| self.log_filter.clone())
    }

    pub fn init_tracing(&self) {
        let filter = self.effective_log_filter();
        let _ = tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_new(&filter)
                    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("memforge=info")),
            )
            .try_init();
    }

    /// Best-effort parse of default tracing level (for colored banner / CLI).
    pub fn default_level_hint(&self) -> Level {
        // Cheap heuristic: read first segment `crate=level`
        self.effective_log_filter()
            .split(',')
            .next()
            .and_then(|s| s.split('=').nth(1))
            .and_then(|l| match l.trim().to_lowercase().as_str() {
                "trace" => Some(Level::TRACE),
                "debug" => Some(Level::DEBUG),
                "info" => Some(Level::INFO),
                "warn" => Some(Level::WARN),
                "error" => Some(Level::ERROR),
                _ => None,
            })
            .unwrap_or(Level::INFO)
    }
}

fn default_config_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME").map_or_else(
        |_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            PathBuf::from(home).join(".config")
        },
        PathBuf::from,
    );
    base.join(DEFAULT_CONFIG_DIR).join("config.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_has_info_filter() {
        let c = Config::default();
        assert_eq!(c.log_filter, "memforge=info");
    }

    #[test]
    fn config_round_trips_toml() {
        let raw = r#"log_filter = "memforge=debug""#;
        let c: Config = toml::from_str(raw).unwrap();
        assert_eq!(c.log_filter, "memforge=debug");
    }

    #[test]
    fn level_hint_parses_info() {
        let c = Config::default();
        assert_eq!(c.default_level_hint(), Level::INFO);
    }

    #[test]
    fn level_hint_parses_debug() {
        let c = Config {
            log_filter: "memforge=debug".into(),
        };
        assert_eq!(c.default_level_hint(), Level::DEBUG);
    }

    #[test]
    fn level_hint_parses_warn() {
        let c = Config {
            log_filter: "memforge=warn".into(),
        };
        assert_eq!(c.default_level_hint(), Level::WARN);
    }
}
