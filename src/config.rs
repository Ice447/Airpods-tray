// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal, dependency-free XDG configuration storage for `cosmic-airpods`.

use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;
use tracing::warn;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub auto_pause_enabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            auto_pause_enabled: true,
        }
    }
}

impl Config {
    pub fn config_path() -> Option<PathBuf> {
        let base = env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("cosmic-airpods").join("config"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };

        match fs::read_to_string(&path) {
            Ok(contents) => Self::parse(&contents),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(err) => {
                warn!(%err, path = %path.display(), "failed to read config; using defaults");
                Self::default()
            }
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };

        if let Some(parent) = path.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            warn!(%err, path = %parent.display(), "failed to create config directory");
            return;
        }

        if let Err(err) = fs::write(&path, self.serialize()) {
            warn!(%err, path = %path.display(), "failed to write config");
        }
    }

    fn parse(contents: &str) -> Self {
        let mut config = Self::default();
        for line in contents.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = trimmed.split_once('=')
                && key.trim() == "auto_pause_enabled"
            {
                match value.trim() {
                    "true" => config.auto_pause_enabled = true,
                    "false" => config.auto_pause_enabled = false,
                    _ => {}
                }
            }
        }
        config
    }

    fn serialize(&self) -> String {
        format!("auto_pause_enabled={}\n", self.auto_pause_enabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_config_serialization() {
        for enabled in [true, false] {
            let cfg = Config {
                auto_pause_enabled: enabled,
            };
            assert_eq!(Config::parse(&cfg.serialize()), cfg);
        }
    }

    #[test]
    fn ignores_comments_and_invalid_values() {
        let raw = "# comment\nauto_pause_enabled=maybe\nunknown=1\n";
        assert_eq!(Config::parse(raw), Config::default());
    }
}
