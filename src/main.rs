// SPDX-License-Identifier: GPL-3.0-only

mod app;
mod bluetooth;
mod config;
mod media;
mod protocol;
mod tray;

fn main() -> cosmic::iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let settings = cosmic::app::Settings::default()
        .no_main_window(true)
        .exit_on_close(false)
        .is_daemon(true);

    cosmic::app::run::<app::AirPodsDaemon>(settings, ())
}
