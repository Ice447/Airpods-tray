// SPDX-License-Identifier: GPL-3.0-only
//! Dynamic StatusNotifierItem tray integration using `ksni`.
//!
//! When AirPods disconnect, the tray handle is shut down completely so the
//! COSMIC panel Status Area allocates zero pixels.

pub mod icon;

use crate::protocol::aacp::{BatteryInfo, ComponentBattery, NoiseControlMode};
use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem};
use ksni::{Handle, MenuItem, Status, ToolTip, Tray, TrayMethods};
use tokio::sync::mpsc;
use tracing::{info, warn};

/// Snapshot of AirPods state rendered by the tray icon, tooltip, and menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySnapshot {
    pub device_name: String,
    pub battery: BatteryInfo,
    pub noise_control: Option<NoiseControlMode>,
    pub allow_off_option: bool,
    pub auto_pause_enabled: bool,
}

impl TraySnapshot {
    fn summary_line(&self) -> String {
        let fmt_part = |reading: Option<ComponentBattery>| match reading
            .and_then(ComponentBattery::available_level)
        {
            Some(lvl) if reading.is_some_and(|r| r.state.is_charging()) => format!("{lvl}% ⚡"),
            Some(lvl) => format!("{lvl}%"),
            None => "—".to_owned(),
        };

        format!(
            "L: {} · R: {} · Case: {}",
            fmt_part(self.battery.left),
            fmt_part(self.battery.right),
            fmt_part(self.battery.case),
        )
    }

    fn any_bud_charging(&self) -> bool {
        self.battery.left.is_some_and(|b| b.state.is_charging())
            || self.battery.right.is_some_and(|b| b.state.is_charging())
    }
}

/// Lifecycle updates pushed from the daemon state machine to the tray manager.
#[derive(Debug, Clone)]
pub enum TrayUpdate {
    Active(TraySnapshot),
    Disconnected,
    Shutdown,
}

/// User actions emitted by left-click or right-click menu interactions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleWindow,
    SetNoiseControl(NoiseControlMode),
    ToggleAutoPause(bool),
    Quit,
}

struct AirPodsTray {
    snapshot: TraySnapshot,
    action_tx: mpsc::UnboundedSender<TrayAction>,
}

impl Tray for AirPodsTray {
    fn id(&self) -> String {
        "io.github.ice.CosmicAirpods".to_owned()
    }

    fn status(&self) -> Status {
        Status::Active
    }

    fn title(&self) -> String {
        self.snapshot.device_name.clone()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![icon::render_battery_icon(
            self.snapshot.battery.panel_percentage(),
            self.snapshot.any_bud_charging(),
        )]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.snapshot.device_name.clone(),
            description: self.snapshot.summary_line(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.action_tx.send(TrayAction::ToggleWindow);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let modes: Vec<NoiseControlMode> = NoiseControlMode::ALL
            .into_iter()
            .filter(|&mode| mode != NoiseControlMode::Off || self.snapshot.allow_off_option)
            .collect();

        let selected_mode = self
            .snapshot
            .noise_control
            .and_then(|current| modes.iter().position(|&m| m == current))
            .unwrap_or(0);

        let radio_options: Vec<RadioItem> = modes
            .iter()
            .map(|mode| RadioItem {
                label: mode.label().to_owned(),
                ..Default::default()
            })
            .collect();

        vec![
            StandardItem {
                label: format!(
                    "{} — {}",
                    self.snapshot.device_name,
                    self.snapshot.summary_line()
                ),
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Show Details".to_owned(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.action_tx.send(TrayAction::ToggleWindow);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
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
            MenuItem::Separator,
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
            MenuItem::Separator,
            StandardItem {
                label: "Quit".to_owned(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.action_tx.send(TrayAction::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// Manages spawning, updating, and cleanly unregistering the SNI tray icon.
pub async fn run_tray_manager(
    mut update_rx: mpsc::Receiver<TrayUpdate>,
    action_tx: mpsc::UnboundedSender<TrayAction>,
) {
    let mut handle: Option<Handle<AirPodsTray>> = None;

    while let Some(update) = update_rx.recv().await {
        match update {
            TrayUpdate::Active(snapshot) => {
                if let Some(existing) = &handle {
                    let snap = snapshot;
                    let _ = existing
                        .update(move |tray: &mut AirPodsTray| {
                            tray.snapshot = snap;
                        })
                        .await;
                } else {
                    let tray = AirPodsTray {
                        snapshot,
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
}
