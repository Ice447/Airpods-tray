// SPDX-License-Identifier: GPL-3.0-only

use crate::bluetooth::{self, AirPodsDeviceInfo, BluetoothCommand, BluetoothEvent};
use crate::config::Config;
use crate::media::{self, AutoPauseState, MediaAction};
use crate::protocol::aacp::{
    AacpEvent, BatteryInfo, ComponentBattery, EarDetection, NoiseControlMode,
};
use crate::tray::{self, TrayAction, TraySnapshot, TrayUpdate};
use cosmic::Application;
use cosmic::cosmic_config::{self, CosmicConfigEntry};
use cosmic::iced::keyboard::{self, Key, key::Named};
use cosmic::iced::{Alignment, Length, Size, Subscription, futures, window};
use cosmic::prelude::*;
use cosmic::widget;
use futures::SinkExt;
use tokio::sync::mpsc;
use tracing::{debug, error, warn};

/// Messages emitted by background workers, the tray icon, and the details window.
#[derive(Debug, Clone)]
pub enum Message {
    ChannelsReady {
        bt_cmd_tx: mpsc::Sender<BluetoothCommand>,
        tray_update_tx: mpsc::Sender<TrayUpdate>,
    },
    BluetoothEvent(BluetoothEvent),
    TrayAction(TrayAction),
    PlayersPaused(Vec<String>),
    SetNoiseControl(NoiseControlMode),
    ToggleAutoPause(bool),
    UpdateConfig(Config),
    WindowClosed(window::Id),
    CloseDetailsWindow,
}

/// Headless COSMIC daemon managing Bluetooth AACP, MPRIS auto-pause, dynamic
/// tray icon lifecycle, and an on-demand details window.
pub struct AirPodsDaemon {
    core: cosmic::Core,
    details_window: Option<window::Id>,
    config: Config,
    config_context: Option<cosmic_config::Config>,
    bt_cmd_tx: Option<mpsc::Sender<BluetoothCommand>>,
    tray_update_tx: Option<mpsc::Sender<TrayUpdate>>,
    connected_device: Option<AirPodsDeviceInfo>,
    battery: BatteryInfo,
    ear_detection: Option<EarDetection>,
    noise_control: Option<NoiseControlMode>,
    allow_off_option: bool,
    auto_pause: AutoPauseState,
}

impl AirPodsDaemon {
    fn save_config(&self) {
        if let Some(context) = &self.config_context
            && let Err(err) = self.config.write_entry(context)
        {
            error!(%err, "failed to persist config");
        }
    }

    fn sync_tray(&self) {
        let Some(tx) = &self.tray_update_tx else {
            return;
        };

        let update = if let Some(device) = &self.connected_device {
            TrayUpdate::Active(TraySnapshot {
                device_name: device.name.clone(),
                battery: self.battery,
                noise_control: self.noise_control,
                allow_off_option: self.allow_off_option,
                auto_pause_enabled: self.config.auto_pause_enabled,
            })
        } else {
            TrayUpdate::Disconnected
        };

        if let Err(err) = tx.try_send(update) {
            warn!(%err, "failed to enqueue tray update");
        }
    }

    fn open_or_close_details_window(&mut self) -> Task<cosmic::Action<Message>> {
        if let Some(id) = self.details_window.take() {
            return window::close(id);
        }

        let mut settings = window::Settings {
            size: Size::new(340.0, 390.0),
            resizable: false,
            decorations: true,
            exit_on_close_request: false,
            ..Default::default()
        };
        settings.platform_specific.application_id = Self::APP_ID.to_owned();

        let (id, task) = window::open(settings);
        self.details_window = Some(id);
        task.discard()
    }

    fn battery_row<'a>(
        &self,
        label: &'static str,
        reading: Option<ComponentBattery>,
    ) -> Element<'a, Message> {
        let level_opt = reading.and_then(ComponentBattery::available_level);
        let value_text = match (level_opt, reading.map(|r| r.state.is_charging())) {
            (Some(level), Some(true)) => format!("{level}% ⚡"),
            (Some(level), _) => format!("{level}%"),
            (None, _) => "—".to_owned(),
        };

        let progress_value = f32::from(level_opt.unwrap_or(0)) / 100.0;

        let header = widget::row::with_capacity(2)
            .align_y(Alignment::Center)
            .push(widget::text::body(label).width(Length::Fill))
            .push(widget::text::body(value_text));

        widget::column::with_capacity(2)
            .spacing(4)
            .push(header)
            .push(
                widget::determinate_linear(progress_value)
                    .girth(6.0)
                    .width(Length::Fill),
            )
            .into()
    }

    fn ear_status_caption(&self) -> Option<&'static str> {
        let ed = self.ear_detection?;
        match ed.in_ear_count() {
            2 => Some("Both AirPods in ear"),
            1 => Some("One AirPod in ear"),
            _ => Some("Out of ear"),
        }
    }

    fn noise_control_section(&self) -> Element<'_, Message> {
        let mut modes_row = widget::row::with_capacity(4).spacing(4).width(Length::Fill);

        for mode in NoiseControlMode::ALL {
            if mode == NoiseControlMode::Off && !self.allow_off_option {
                continue;
            }
            let selected = self.noise_control == Some(mode);
            let btn = if selected {
                widget::button::suggested(mode.label())
            } else {
                widget::button::standard(mode.label())
            }
            .width(Length::Fill)
            .on_press(Message::SetNoiseControl(mode));
            modes_row = modes_row.push(btn);
        }

        widget::column::with_capacity(2)
            .spacing(8)
            .push(widget::text::body("Noise Control"))
            .push(modes_row)
            .into()
    }

    fn set_noise_control(&mut self, mode: NoiseControlMode) -> Task<cosmic::Action<Message>> {
        self.noise_control = Some(mode);
        self.sync_tray();

        if let Some(tx) = &self.bt_cmd_tx {
            let tx = tx.clone();
            return Task::perform(
                async move {
                    if let Err(err) = tx.send(BluetoothCommand::SetNoiseControl(mode)).await {
                        warn!(%err, "failed to send noise control command");
                    }
                },
                |()| cosmic::Action::None,
            );
        }
        Task::none()
    }
}

impl cosmic::Application for AirPodsDaemon {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Message;

    const APP_ID: &'static str = "io.github.ice.CosmicAirpods";

    fn core(&self) -> &cosmic::Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut cosmic::Core {
        &mut self.core
    }

    fn init(
        core: cosmic::Core,
        _flags: Self::Flags,
    ) -> (Self, Task<cosmic::Action<Self::Message>>) {
        let (config_context, config) =
            match cosmic_config::Config::new(Self::APP_ID, Config::VERSION) {
                Ok(context) => {
                    let entry = match Config::get_entry(&context) {
                        Ok(cfg) => cfg,
                        Err((errors, cfg)) => {
                            for err in errors {
                                warn!(%err, "error loading daemon config");
                            }
                            cfg
                        }
                    };
                    (Some(context), entry)
                }
                Err(err) => {
                    warn!(%err, "failed to open cosmic_config context");
                    (None, Config::default())
                }
            };

        let app = Self {
            core,
            details_window: None,
            config,
            config_context,
            bt_cmd_tx: None,
            tray_update_tx: None,
            connected_device: None,
            battery: BatteryInfo::default(),
            ear_detection: None,
            noise_control: None,
            allow_off_option: true,
            auto_pause: AutoPauseState::default(),
        };

        (app, Task::none())
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        Some(Message::WindowClosed(id))
    }

    fn view(&self) -> Element<'_, Self::Message> {
        // Headless daemon: no main window is opened.
        widget::Space::new().into()
    }

    fn view_window(&self, _id: window::Id) -> Element<'_, Self::Message> {
        let (title, status_text) = match &self.connected_device {
            Some(device) => (
                device.name.clone(),
                self.ear_status_caption().unwrap_or("Connected").to_owned(),
            ),
            None => ("AirPods".to_owned(), "Disconnected".to_owned()),
        };

        let header = widget::column::with_capacity(2)
            .spacing(2)
            .push(widget::text::title4(title))
            .push(widget::text::caption(status_text));

        let mut col = widget::column::with_capacity(7)
            .spacing(12)
            .padding([16, 20])
            .width(Length::Fill)
            .push(header)
            .push(widget::divider::horizontal::default());

        if self.connected_device.is_some() {
            let batteries = widget::column::with_capacity(3)
                .spacing(10)
                .push(self.battery_row("Left", self.battery.left))
                .push(self.battery_row("Right", self.battery.right))
                .push(self.battery_row("Case", self.battery.case));

            col = col
                .push(batteries)
                .push(widget::divider::horizontal::default())
                .push(self.noise_control_section())
                .push(widget::divider::horizontal::default());
        } else {
            col = col
                .push(widget::text::body("AirPods are currently disconnected."))
                .push(widget::divider::horizontal::default());
        }

        let settings = widget::list_column().add(widget::settings::item(
            "In-ear auto-pause",
            widget::toggler(self.config.auto_pause_enabled).on_toggle(Message::ToggleAutoPause),
        ));

        col = col.push(settings);

        widget::container(col)
            .width(Length::Fill)
            .height(Length::Fill)
            .class(cosmic::theme::Container::Background)
            .into()
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        let workers = Subscription::run(|| {
            cosmic::iced::stream::channel(
                64,
                |mut ui_tx: futures::channel::mpsc::Sender<Message>| async move {
                    let (bt_cmd_tx, bt_cmd_rx) = mpsc::channel::<BluetoothCommand>(16);
                    let (bt_evt_tx, mut bt_evt_rx) = mpsc::channel::<BluetoothEvent>(32);
                    let (tray_update_tx, tray_update_rx) = mpsc::channel::<TrayUpdate>(32);
                    let (tray_action_tx, mut tray_action_rx) =
                        mpsc::unbounded_channel::<TrayAction>();

                    let _ = ui_tx
                        .send(Message::ChannelsReady {
                            bt_cmd_tx,
                            tray_update_tx,
                        })
                        .await;

                    tokio::spawn(bluetooth::run_worker(bt_evt_tx, bt_cmd_rx));
                    tokio::spawn(tray::run_tray_manager(tray_update_rx, tray_action_tx));

                    loop {
                        tokio::select! {
                            maybe_bt = bt_evt_rx.recv() => {
                                let Some(event) = maybe_bt else { break; };
                                if ui_tx.send(Message::BluetoothEvent(event)).await.is_err() {
                                    break;
                                }
                            }
                            maybe_tray = tray_action_rx.recv() => {
                                let Some(action) = maybe_tray else { break; };
                                if ui_tx.send(Message::TrayAction(action)).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                },
            )
        });

        let config_watch = self
            .core()
            .watch_config::<Config>(Self::APP_ID)
            .map(|update| {
                for err in update.errors {
                    warn!(%err, "config watch error");
                }
                Message::UpdateConfig(update.config)
            });

        if self.details_window.is_some() {
            let esc = keyboard::listen().filter_map(|event| match event {
                keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                } => Some(Message::CloseDetailsWindow),
                _ => None,
            });
            Subscription::batch(vec![workers, config_watch, esc])
        } else {
            Subscription::batch(vec![workers, config_watch])
        }
    }

    fn update(&mut self, message: Self::Message) -> Task<cosmic::Action<Self::Message>> {
        match message {
            Message::ChannelsReady {
                bt_cmd_tx,
                tray_update_tx,
            } => {
                self.bt_cmd_tx = Some(bt_cmd_tx);
                self.tray_update_tx = Some(tray_update_tx);
                self.sync_tray();
            }
            Message::BluetoothEvent(event) => match event {
                BluetoothEvent::Connected(device) => {
                    self.connected_device = Some(device);
                    self.battery = BatteryInfo::default();
                    self.ear_detection = None;
                    self.noise_control = None;
                    self.auto_pause.reset();
                    self.sync_tray();
                }
                BluetoothEvent::Disconnected => {
                    self.connected_device = None;
                    self.battery = BatteryInfo::default();
                    self.ear_detection = None;
                    self.noise_control = None;
                    self.auto_pause.reset();
                    self.sync_tray();
                    if let Some(id) = self.details_window.take() {
                        return window::close(id);
                    }
                }
                BluetoothEvent::Error(err) => {
                    warn!(%err, "Bluetooth worker error");
                }
                BluetoothEvent::Aacp(aacp_event) => match aacp_event {
                    AacpEvent::Battery(update) => {
                        self.battery.merge(update);
                        self.sync_tray();
                    }
                    AacpEvent::EarDetection(detection) => {
                        self.ear_detection = Some(detection);
                        let action = self
                            .auto_pause
                            .on_ear_detection(detection, self.config.auto_pause_enabled);
                        match action {
                            MediaAction::PauseActive => {
                                return Task::perform(media::pause_playing_players(), |players| {
                                    cosmic::Action::App(Message::PlayersPaused(players))
                                });
                            }
                            MediaAction::ResumePaused => {
                                let players = self.auto_pause.take_paused_players();
                                return Task::perform(
                                    async move {
                                        media::resume_players(players).await;
                                    },
                                    |()| cosmic::Action::None,
                                );
                            }
                            MediaAction::None => {}
                        }
                    }
                    AacpEvent::NoiseControl(mode) => {
                        self.noise_control = Some(mode);
                        self.sync_tray();
                    }
                    AacpEvent::AllowOffOption(allow) => {
                        self.allow_off_option = allow;
                        self.sync_tray();
                    }
                },
            },
            Message::TrayAction(action) => match action {
                TrayAction::ToggleWindow => return self.open_or_close_details_window(),
                TrayAction::SetNoiseControl(mode) => return self.set_noise_control(mode),
                TrayAction::ToggleAutoPause(enabled) => {
                    self.config.auto_pause_enabled = enabled;
                    if !enabled {
                        self.auto_pause.take_paused_players();
                    }
                    self.save_config();
                    self.sync_tray();
                }
                TrayAction::Quit => {
                    if let Some(tx) = &self.tray_update_tx {
                        let tx = tx.clone();
                        return Task::perform(
                            async move {
                                let _ = tx.send(TrayUpdate::Shutdown).await;
                            },
                            |()| cosmic::Action::None,
                        )
                        .chain(cosmic::iced::exit());
                    }
                    return cosmic::iced::exit();
                }
            },
            Message::PlayersPaused(players) => {
                debug!(count = players.len(), "recorded players paused by daemon");
                self.auto_pause.record_paused_players(players);
            }
            Message::SetNoiseControl(mode) => return self.set_noise_control(mode),
            Message::ToggleAutoPause(enabled) => {
                self.config.auto_pause_enabled = enabled;
                if !enabled {
                    self.auto_pause.take_paused_players();
                }
                self.save_config();
                self.sync_tray();
            }
            Message::UpdateConfig(config) => {
                self.config = config;
                self.sync_tray();
            }
            Message::WindowClosed(id) => {
                if self.details_window == Some(id) {
                    self.details_window = None;
                }
                return window::close(id);
            }
            Message::CloseDetailsWindow => {
                if let Some(id) = self.details_window.take() {
                    return window::close(id);
                }
            }
        }
        Task::none()
    }
}
