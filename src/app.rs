// SPDX-License-Identifier: GPL-3.0-only

use crate::bluetooth::{self, AirPodsDeviceInfo, BluetoothCommand, BluetoothEvent};
use crate::config::Config;
use crate::media::{self, AutoPauseState, MediaAction};
use crate::protocol::aacp::{
    AacpEvent, BatteryInfo, ComponentBattery, EarDetection, NoiseControlMode,
};
use cosmic::cosmic_config::{self, CosmicConfigEntry};
use cosmic::iced::platform_specific::shell::wayland::commands::popup::{destroy_popup, get_popup};
use cosmic::iced::{Alignment, Length, Limits, Subscription, futures, window::Id};
use cosmic::prelude::*;
use cosmic::widget;
use futures::SinkExt;
use tokio::sync::mpsc;
use tracing::{debug, error, warn};

const ICON_SVG: &[u8] =
    include_bytes!("../resources/icons/io.github.ice.CosmicAppletAirpods-symbolic.svg");

/// Messages emitted by the panel button, popup widgets, and background workers.
#[derive(Debug, Clone)]
pub enum Message {
    TogglePopup,
    PopupClosed(Id),
    BluetoothReady(mpsc::Sender<BluetoothCommand>),
    BluetoothEvent(BluetoothEvent),
    PlayersPaused(Vec<String>),
    SetNoiseControl(NoiseControlMode),
    ToggleAutoPause(bool),
    ToggleHideWhenDisconnected(bool),
    UpdateConfig(Config),
}

/// COSMIC panel applet state model.
pub struct AirPodsApplet {
    core: cosmic::Core,
    popup: Option<Id>,
    config: Config,
    config_context: Option<cosmic_config::Config>,
    bt_cmd_tx: Option<mpsc::Sender<BluetoothCommand>>,
    connected_device: Option<AirPodsDeviceInfo>,
    battery: BatteryInfo,
    ear_detection: Option<EarDetection>,
    noise_control: Option<NoiseControlMode>,
    allow_off_option: bool,
    last_error: Option<String>,
    auto_pause: AutoPauseState,
}

impl AirPodsApplet {
    fn save_config(&self) {
        if let Some(context) = &self.config_context
            && let Err(err) = self.config.write_entry(context)
        {
            error!(%err, "failed to persist applet config");
        }
    }

    fn airpods_icon(&self, size: u16) -> widget::Icon {
        widget::icon::from_svg_bytes(ICON_SVG)
            .symbolic(true)
            .icon()
            .size(size)
    }

    fn battery_row<'a>(
        &self,
        label: &'static str,
        reading: Option<ComponentBattery>,
        subtitle: Option<&'static str>,
    ) -> Element<'a, Message> {
        let level_opt = reading.and_then(ComponentBattery::available_level);
        let value_text = match (level_opt, reading.map(|r| r.state.is_charging())) {
            (Some(level), Some(true)) => format!("{level}% ⚡"),
            (Some(level), _) => format!("{level}%"),
            (None, _) => "—".to_owned(),
        };

        let progress_value = f32::from(level_opt.unwrap_or(0)) / 100.0;

        let mut title_row = widget::row::with_capacity(2)
            .spacing(8)
            .align_y(Alignment::Center)
            .push(widget::text::body(label));
        if let Some(sub) = subtitle {
            title_row = title_row.push(widget::text::caption(sub));
        }

        let header = widget::row::with_capacity(2)
            .align_y(Alignment::Center)
            .push(title_row.width(Length::Fill))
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
}

impl cosmic::Application for AirPodsApplet {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Message;

    const APP_ID: &'static str = "io.github.ice.CosmicAppletAirpods";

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
                                warn!(%err, "error loading applet config");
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
            popup: None,
            config,
            config_context,
            bt_cmd_tx: None,
            connected_device: None,
            battery: BatteryInfo::default(),
            ear_detection: None,
            noise_control: None,
            allow_off_option: true,
            last_error: None,
            auto_pause: AutoPauseState::default(),
        };

        (app, Task::none())
    }

    fn on_close_requested(&self, id: Id) -> Option<Message> {
        Some(Message::PopupClosed(id))
    }

    fn view(&self) -> Element<'_, Self::Message> {
        if self.connected_device.is_none() && self.config.hide_when_disconnected {
            return self
                .core
                .applet
                .autosize_window(
                    widget::Space::new()
                        .width(Length::Fixed(1.0))
                        .height(Length::Fixed(1.0)),
                )
                .into();
        }

        let is_horizontal = self.core.applet.is_horizontal();
        let icon_size = self.core.applet.suggested_size(true).0;
        let icon = self.airpods_icon(icon_size);

        let content: Element<'_, Message> = if self.connected_device.is_some() {
            let label = match self.battery.panel_percentage() {
                Some(pct) => format!("{pct}%"),
                None => "…".to_owned(),
            };

            if is_horizontal {
                widget::row::with_capacity(2)
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .push(icon)
                    .push(widget::text::body(label))
                    .into()
            } else {
                widget::column::with_capacity(2)
                    .spacing(2)
                    .align_x(Alignment::Center)
                    .push(icon)
                    .push(widget::text::caption(label))
                    .into()
            }
        } else {
            icon.into()
        };

        let (major, minor) = self.core.applet.suggested_padding(true);
        let padding = if is_horizontal {
            [minor, major]
        } else {
            [major, minor]
        };

        let button = widget::button::custom(content)
            .padding(padding)
            .class(cosmic::theme::Button::AppletIcon)
            .on_press(Message::TogglePopup);

        self.core
            .applet
            .autosize_window(widget::container(button).align_y(Alignment::Center))
            .into()
    }

    fn view_window(&self, _id: Id) -> Element<'_, Self::Message> {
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

        let mut col = widget::column::with_capacity(8)
            .spacing(12)
            .padding([12, 16])
            .push(header)
            .push(widget::divider::horizontal::default());

        if self.connected_device.is_some() {
            let batteries = widget::column::with_capacity(3)
                .spacing(10)
                .push(self.battery_row("Left", self.battery.left, None))
                .push(self.battery_row("Right", self.battery.right, None))
                .push(self.battery_row("Case", self.battery.case, None));

            col = col
                .push(batteries)
                .push(widget::divider::horizontal::default())
                .push(self.noise_control_section())
                .push(widget::divider::horizontal::default());
        } else {
            col = col
                .push(widget::text::body(
                    "Connect your AirPods Pro 2 via Bluetooth to view battery levels and enable in-ear auto-pause.",
                ))
                .push(widget::divider::horizontal::default());
        }

        if let Some(err) = &self.last_error {
            col = col.push(widget::text::caption(format!("Last notice: {err}")));
        }

        let settings = widget::list_column()
            .add(widget::settings::item(
                "In-ear auto-pause",
                widget::toggler(self.config.auto_pause_enabled).on_toggle(Message::ToggleAutoPause),
            ))
            .add(widget::settings::item(
                "Hide when disconnected",
                widget::toggler(self.config.hide_when_disconnected)
                    .on_toggle(Message::ToggleHideWhenDisconnected),
            ));

        col = col.push(settings);

        self.core.applet.popup_container(col).into()
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::batch(vec![
            Subscription::run(|| {
                cosmic::iced::stream::channel(
                    32,
                    |mut ui_tx: futures::channel::mpsc::Sender<Message>| async move {
                        let (cmd_tx, cmd_rx) = mpsc::channel::<BluetoothCommand>(16);
                        let (evt_tx, mut evt_rx) = mpsc::channel::<BluetoothEvent>(32);

                        let _ = ui_tx.send(Message::BluetoothReady(cmd_tx)).await;

                        tokio::spawn(bluetooth::run_worker(evt_tx, cmd_rx));

                        while let Some(event) = evt_rx.recv().await {
                            if ui_tx.send(Message::BluetoothEvent(event)).await.is_err() {
                                break;
                            }
                        }
                    },
                )
            }),
            self.core()
                .watch_config::<Config>(Self::APP_ID)
                .map(|update| {
                    for err in update.errors {
                        warn!(%err, "config watch error");
                    }
                    Message::UpdateConfig(update.config)
                }),
        ])
    }

    fn update(&mut self, message: Self::Message) -> Task<cosmic::Action<Self::Message>> {
        match message {
            Message::TogglePopup => {
                return if let Some(popup_id) = self.popup.take() {
                    destroy_popup(popup_id)
                } else {
                    let Some(main_id) = self.core.main_window_id() else {
                        return Task::none();
                    };
                    let new_id = Id::unique();
                    self.popup.replace(new_id);
                    let mut popup_settings = self
                        .core
                        .applet
                        .get_popup_settings(main_id, new_id, None, None, None);
                    popup_settings.positioner.size_limits = Limits::NONE
                        .min_width(300.0)
                        .max_width(360.0)
                        .min_height(160.0)
                        .max_height(720.0);
                    get_popup(popup_settings)
                };
            }
            Message::PopupClosed(id) => {
                if self.popup.as_ref() == Some(&id) {
                    self.popup = None;
                }
            }
            Message::BluetoothReady(cmd_tx) => {
                self.bt_cmd_tx = Some(cmd_tx);
            }
            Message::BluetoothEvent(event) => match event {
                BluetoothEvent::Connected(device) => {
                    self.connected_device = Some(device);
                    self.battery = BatteryInfo::default();
                    self.ear_detection = None;
                    self.noise_control = None;
                    self.last_error = None;
                    self.auto_pause.reset();
                }
                BluetoothEvent::Disconnected => {
                    self.connected_device = None;
                    self.battery = BatteryInfo::default();
                    self.ear_detection = None;
                    self.noise_control = None;
                    self.auto_pause.reset();
                }
                BluetoothEvent::Error(err) => {
                    self.last_error = Some(err);
                }
                BluetoothEvent::Aacp(aacp_event) => match aacp_event {
                    AacpEvent::Battery(update) => {
                        self.battery.merge(update);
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
                    }
                    AacpEvent::AllowOffOption(allow) => {
                        self.allow_off_option = allow;
                    }
                },
            },
            Message::PlayersPaused(players) => {
                debug!(count = players.len(), "recorded players paused by applet");
                self.auto_pause.record_paused_players(players);
            }
            Message::SetNoiseControl(mode) => {
                if let Some(tx) = &self.bt_cmd_tx {
                    let tx = tx.clone();
                    self.noise_control = Some(mode);
                    return Task::perform(
                        async move {
                            if let Err(err) = tx.send(BluetoothCommand::SetNoiseControl(mode)).await
                            {
                                warn!(%err, "failed to send noise control command");
                            }
                        },
                        |()| cosmic::Action::None,
                    );
                }
            }
            Message::ToggleAutoPause(enabled) => {
                self.config.auto_pause_enabled = enabled;
                if !enabled {
                    self.auto_pause.take_paused_players();
                }
                self.save_config();
            }
            Message::ToggleHideWhenDisconnected(hide) => {
                self.config.hide_when_disconnected = hide;
                self.save_config();
            }
            Message::UpdateConfig(config) => {
                self.config = config;
            }
        }
        Task::none()
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}
