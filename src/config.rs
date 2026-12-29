// SPDX-License-Identifier: GPL-3.0-only

use cosmic::cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};

#[derive(Debug, Clone, CosmicConfigEntry, Eq, PartialEq)]
#[version = 1]
pub struct Config {
    pub auto_pause_enabled: bool,
    pub hide_when_disconnected: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            auto_pause_enabled: true,
            hide_when_disconnected: false,
        }
    }
}
