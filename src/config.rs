// SPDX-License-Identifier: GPL-3.0-only

use cosmic::cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};

#[derive(Debug, Clone, CosmicConfigEntry, Eq, PartialEq)]
#[version = 2]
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
