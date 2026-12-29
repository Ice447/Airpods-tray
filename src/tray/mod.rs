// SPDX-License-Identifier: GPL-3.0-only
//! Dynamic menu-only StatusNotifierItem tray integration using `ksni`.
//!
//! Sets `MENU_ON_ACTIVATE = true` (`ItemIsMenu = true`) so left-click opens
//! the compact, panel-anchored COSMIC Status Area menu directly. Uses a
//! COSMIC-style monochrome symbolic SVG path so the Status Area automatically
//! tints the icon to match the active Dark/Light panel theme.

pub mod icon;

use crate::protocol::aacp::{BatteryInfo, ComponentBattery, EarDetection, NoiseControlMode};
use icon::IconCache;
use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem};
use ksni::{Handle, MenuItem, Status, ToolTip, Tray, TrayMethods};
use tokio::sync::mpsc;
use tracing::{info, warn};

/// Snapshot of AirPods state rendered by the tray icon, tooltip, and menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySnapshot {
    pub device_name: String,
    pub battery: BatteryInfo,
    pub ear_detection: Option<EarDetection>,
    pub noise_control: Option<NoiseControlMode>,
    pub allow_off_option: bool,
    pub auto_pause_enabled: bool,
}

impl TraySnapshot {
    fn format_battery(reading: Option<ComponentBattery>) -> String {
        match reading.and_then(ComponentBattery::available_level) {
            Some(lvl) if reading.is_some_and(|r| r.state.is_charging()) => format!("{lvl}% ⚡"),
            Some(lvl) => format!("{lvl}%"),
            None => "—".to_owned(),
        }
    }

    fn is_single_headphone(&self) -> bool {
        self.battery.left.is_none()
            && self.battery.right.is_none()
            && self.battery.headphone.is_some()
    }

    fn summary_line(&self) -> String {
        if self.is_single_headphone() {
            return format!("Battery: {}", Self::format_battery(self.battery.headphone));
        }
        format!(
            "L: {} · R: {} · Case: {}",
            Self::format_battery(self.battery.left),
            Self::format_battery(self.battery.right),
            Self::format_battery(self.battery.case),
        )
    }

    fn header_line(&self) -> String {
        match self.ear_detection.map(EarDetection::in_ear_count) {
            Some(2) => format!("{} (Both in ear)", self.device_name),
            Some(1) => format!("{} (One in ear)", self.device_name),
            Some(_) => format!("{} (Out of ear)", self.device_name),
            None => self.device_name.clone(),
        }
    }

    fn any_bud_charging(&self) -> bool {
        self.battery.left.is_some_and(|b| b.state.is_charging())
            || self.battery.right.is_some_and(|b| b.state.is_charging())
            || self
                .battery
                .headphone
                .is_some_and(|b| b.state.is_charging())
    }
}

/// Lifecycle updates pushed from the daemon state machine to the tray manager.
#[derive(Debug, Clone)]
pub enum TrayUpdate {
    Active(TraySnapshot),
    Disconnected,
    Shutdown,
}

/// User actions emitted by menu interactions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    SetNoiseControl(NoiseControlMode),
    ToggleAutoPause(bool),
    Quit,
}

struct AirPodsTray {
    snapshot: TraySnapshot,
    icon_path: String,
    action_tx: mpsc::UnboundedSender<TrayAction>,
}

impl Tray for AirPodsTray {
    /// Exposes `ItemIsMenu = true` and omits `Activate` so left-click opens
    /// the compact panel-anchored menu immediately.
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "io.github.ice.CosmicAirpods".to_owned()
    }

    fn status(&self) -> Status {
        Status::Active
    }

    fn title(&self) -> String {
        self.snapshot.device_name.clone()
    }

    fn icon_name(&self) -> String {
        self.icon_path.clone()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        Vec::new()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.snapshot.header_line(),
            description: self.snapshot.summary_line(),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = vec![
            StandardItem {
                label: self.snapshot.header_line(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
        ];

        if self.snapshot.is_single_headphone() {
            items.push(
                StandardItem {
                    label: format!(
                        "Battery: {}",
                        TraySnapshot::format_battery(self.snapshot.battery.headphone)
                    ),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        } else {
            items.push(
                StandardItem {
                    label: format!(
                        "Left: {}",
                        TraySnapshot::format_battery(self.snapshot.battery.left)
                    ),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                StandardItem {
                    label: format!(
                        "Right: {}",
                        TraySnapshot::format_battery(self.snapshot.battery.right)
                    ),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                StandardItem {
                    label: format!(
                        "Case: {}",
                        TraySnapshot::format_battery(self.snapshot.battery.case)
                    ),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }

        // Only show Noise Control on models that report a listening mode
        // (e.g. AirPods Pro 1/2, AirPods 4 ANC, AirPods Max).
        if let Some(current_mode) = self.snapshot.noise_control {
            let modes: Vec<NoiseControlMode> = NoiseControlMode::ALL
                .into_iter()
                .filter(|&mode| mode != NoiseControlMode::Off || self.snapshot.allow_off_option)
                .collect();

            let selected_mode = modes.iter().position(|&m| m == current_mode).unwrap_or(0);

            let radio_options: Vec<RadioItem> = modes
                .iter()
                .map(|mode| RadioItem {
                    label: mode.label().to_owned(),
                    ..Default::default()
                })
                .collect();

            items.push(MenuItem::Separator);
            items.push(
                RadioGroup {
                    selected: selected_mode,
                    options: radio_options,
                    select: Box::new(move |tray: &mut Self, idx: usize| {
                        if let Some(&mode) = modes.get(idx) {
                            let _ = tray.action_tx.send(TrayAction::SetNoiseControl(mode));
                        }
                    }),
                }
                .into(),
            );
        }

        items.push(MenuItem::Separator);
        items.push(
            CheckmarkItem {
                label: "In-Ear Auto-Pause".to_owned(),
                checked: self.snapshot.auto_pause_enabled,
                activate: Box::new(|tray: &mut Self| {
                    let next = !tray.snapshot.auto_pause_enabled;
                    let _ = tray.action_tx.send(TrayAction::ToggleAutoPause(next));
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit".to_owned(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.action_tx.send(TrayAction::Quit);
                }),
                ..Default::default()
            }
            .into(),
        );

        items
    }
}

/// Manages spawning, updating, and cleanly unregistering the SNI tray icon.
pub async fn run_tray_manager(
    mut update_rx: mpsc::Receiver<TrayUpdate>,
    action_tx: mpsc::UnboundedSender<TrayAction>,
) {
    let icon_cache = IconCache::new();
    let mut handle: Option<Handle<AirPodsTray>> = None;

    while let Some(update) = update_rx.recv().await {
        match update {
            TrayUpdate::Active(snapshot) => {
                let icon_path = icon_cache
                    .ensure_icon(
                        snapshot.battery.panel_percentage(),
                        snapshot.any_bud_charging(),
                    )
                    .unwrap_or_default();

                if let Some(existing) = &handle {
                    let snap = snapshot;
                    let _ = existing
                        .update(move |tray: &mut AirPodsTray| {
                            tray.snapshot = snap;
                            tray.icon_path = icon_path;
                        })
                        .await;
                } else {
                    let tray = AirPodsTray {
                        snapshot,
                        icon_path,
                        action_tx: action_tx.clone(),
                    };
                    match tray.spawn().await {
                        Ok(new_handle) => {
                            info!("registered AirPods system tray icon");
                            handle = Some(new_handle);
                        }
                        Err(err) => {
                            warn!(%err, "failed to spawn ksni tray icon");
                        }
                    }
                }
            }
            TrayUpdate::Disconnected => {
                if let Some(existing) = handle.take() {
                    info!("AirPods disconnected; unregistering system tray icon");
                    let _ = existing.shutdown().await;
                }
            }
            TrayUpdate::Shutdown => {
                if let Some(existing) = handle.take() {
                    let _ = existing.shutdown().await;
                }
                break;
            }
        }
    }

    if let Some(existing) = handle.take() {
        let _ = existing.shutdown().await;
    }
    icon_cache.cleanup();
}
