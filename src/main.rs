// SPDX-License-Identifier: GPL-3.0-only

mod bluetooth;
mod config;
mod media;
mod protocol;
mod tray;

use crate::bluetooth::{AirPodsDeviceInfo, BluetoothCommand, BluetoothEvent};
use crate::config::Config;
use crate::media::{AutoPauseState, MediaAction};
use crate::protocol::aacp::{AacpEvent, BatteryInfo, EarDetection, NoiseControlMode};
use crate::tray::{TrayAction, TraySnapshot, TrayUpdate};
use std::env;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

struct DaemonState {
    config: Config,
    connected_device: Option<AirPodsDeviceInfo>,
    battery: BatteryInfo,
    ear_detection: Option<EarDetection>,
    noise_control: Option<NoiseControlMode>,
    allow_off_option: bool,
    auto_pause: AutoPauseState,
}

impl DaemonState {
    fn new(config: Config) -> Self {
        Self {
            config,
            connected_device: None,
            battery: BatteryInfo::default(),
            ear_detection: None,
            noise_control: None,
            allow_off_option: true,
            auto_pause: AutoPauseState::default(),
        }
    }

    fn reset_device(&mut self) {
        self.connected_device = None;
        self.battery = BatteryInfo::default();
        self.ear_detection = None;
        self.noise_control = None;
        self.auto_pause.reset();
    }

    fn tray_update(&self) -> TrayUpdate {
        match &self.connected_device {
            Some(device) => TrayUpdate::Active(TraySnapshot {
                device_name: device.name.clone(),
                battery: self.battery,
                ear_detection: self.ear_detection,
                noise_control: self.noise_control,
                allow_off_option: self.allow_off_option,
                auto_pause_enabled: self.config.auto_pause_enabled,
            }),
            None => TrayUpdate::Disconnected,
        }
    }
}

/// Acquires an exclusive non-blocking flock so two daemon instances never
/// compete for the AirPods L2CAP channel (`PSM 0x1001`) or register duplicate
/// tray icons.
fn acquire_instance_lock() -> Option<File> {
    let base = env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            // SAFETY: `getuid` has no preconditions and cannot fail.
            let uid = unsafe { libc::getuid() };
            PathBuf::from(format!("/tmp/cosmic-airpods-{uid}"))
        });

    if let Err(err) = std::fs::create_dir_all(&base) {
        warn!(%err, dir = %base.display(), "failed to ensure runtime dir for lock file");
        return None;
    }

    let lock_path = base.join("cosmic-airpods.lock");
    let file = match OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
    {
        Ok(f) => f,
        Err(err) => {
            warn!(%err, path = %lock_path.display(), "failed to open lock file");
            return None;
        }
    };

    // SAFETY: `file` is a valid open descriptor owned by this process.
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        Some(file)
    } else {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::EWOULDBLOCK) {
            None
        } else {
            warn!(%err, path = %lock_path.display(), "flock failed unexpectedly");
            Some(file)
        }
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let Some(_instance_lock) = acquire_instance_lock() else {
        warn!("another cosmic-airpods instance is already running; exiting");
        return;
    };

    info!("starting cosmic-airpods background daemon");

    let mut state = DaemonState::new(Config::load());

    let (bt_cmd_tx, bt_cmd_rx) = mpsc::channel::<BluetoothCommand>(16);
    let (bt_evt_tx, mut bt_evt_rx) = mpsc::channel::<BluetoothEvent>(32);
    let (tray_update_tx, tray_update_rx) = mpsc::channel::<TrayUpdate>(32);
    let (tray_action_tx, mut tray_action_rx) = mpsc::unbounded_channel::<TrayAction>();
    let (paused_tx, mut paused_rx) = mpsc::unbounded_channel::<Vec<String>>();

    let bt_task = tokio::spawn(bluetooth::run_worker(bt_evt_tx, bt_cmd_rx));
    let tray_task = tokio::spawn(tray::run_tray_manager(tray_update_rx, tray_action_tx));

    let mut sigterm = signal(SignalKind::terminate()).expect("failed to register SIGTERM handler");
    let mut sigint = signal(SignalKind::interrupt()).expect("failed to register SIGINT handler");

    loop {
        tokio::select! {
            maybe_bt = bt_evt_rx.recv() => {
                let Some(event) = maybe_bt else { break; };
                handle_bluetooth_event(&mut state, event, &tray_update_tx, &paused_tx).await;
            }
            maybe_tray = tray_action_rx.recv() => {
                let Some(action) = maybe_tray else { break; };
                if handle_tray_action(&mut state, action, &bt_cmd_tx, &tray_update_tx).await {
                    break;
                }
            }
            Some(players) = paused_rx.recv() => {
                debug!(count = players.len(), "recorded players paused by daemon");
                state.auto_pause.record_paused_players(players);
            }
            _ = sigterm.recv() => {
                info!("received SIGTERM; shutting down");
                break;
            }
            _ = sigint.recv() => {
                info!("received SIGINT; shutting down");
                break;
            }
        }
    }

    let _ = tray_update_tx.send(TrayUpdate::Shutdown).await;
    bt_task.abort();
    let _ = tray_task.await;
}

async fn handle_bluetooth_event(
    state: &mut DaemonState,
    event: BluetoothEvent,
    tray_update_tx: &mpsc::Sender<TrayUpdate>,
    paused_tx: &mpsc::UnboundedSender<Vec<String>>,
) {
    match event {
        BluetoothEvent::Connected(device) => {
            state.reset_device();
            state.connected_device = Some(device);
            send_tray_update(tray_update_tx, state.tray_update());
        }
        BluetoothEvent::Disconnected => {
            state.reset_device();
            send_tray_update(tray_update_tx, state.tray_update());
        }
        BluetoothEvent::Error(err) => {
            warn!(%err, "Bluetooth worker error");
        }
        BluetoothEvent::Aacp(aacp_event) => match aacp_event {
            AacpEvent::Battery(update) => {
                state.battery.merge(update);
                send_tray_update(tray_update_tx, state.tray_update());
            }
            AacpEvent::EarDetection(detection) => {
                state.ear_detection = Some(detection);
                send_tray_update(tray_update_tx, state.tray_update());

                match state
                    .auto_pause
                    .on_ear_detection(detection, state.config.auto_pause_enabled)
                {
                    MediaAction::PauseActive => {
                        let tx = paused_tx.clone();
                        tokio::spawn(async move {
                            let players = media::pause_playing_players().await;
                            let _ = tx.send(players);
                        });
                    }
                    MediaAction::ResumePaused => {
                        let players = state.auto_pause.take_paused_players();
                        tokio::spawn(async move {
                            media::resume_players(players).await;
                        });
                    }
                    MediaAction::None => {}
                }
            }
            AacpEvent::NoiseControl(mode) => {
                state.noise_control = Some(mode);
                send_tray_update(tray_update_tx, state.tray_update());
            }
            AacpEvent::AllowOffOption(allow) => {
                state.allow_off_option = allow;
                send_tray_update(tray_update_tx, state.tray_update());
            }
        },
    }
}

/// Returns `true` when the daemon should exit.
async fn handle_tray_action(
    state: &mut DaemonState,
    action: TrayAction,
    bt_cmd_tx: &mpsc::Sender<BluetoothCommand>,
    tray_update_tx: &mpsc::Sender<TrayUpdate>,
) -> bool {
    match action {
        TrayAction::SetNoiseControl(mode) => {
            state.noise_control = Some(mode);
            send_tray_update(tray_update_tx, state.tray_update());
            if let Err(err) = bt_cmd_tx
                .send(BluetoothCommand::SetNoiseControl(mode))
                .await
            {
                warn!(%err, "failed to send noise control command");
            }
            false
        }
        TrayAction::ToggleAutoPause(enabled) => {
            state.config.auto_pause_enabled = enabled;
            if !enabled {
                state.auto_pause.take_paused_players();
            }
            state.config.save();
            send_tray_update(tray_update_tx, state.tray_update());
            false
        }
        TrayAction::Quit => true,
    }
}

fn send_tray_update(tx: &mpsc::Sender<TrayUpdate>, update: TrayUpdate) {
    if let Err(err) = tx.try_send(update) {
        warn!(%err, "failed to enqueue tray update");
    }
}
