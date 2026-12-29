// SPDX-License-Identifier: GPL-3.0-only

mod app;
mod bluetooth;
mod config;
mod media;
mod protocol;

fn main() -> cosmic::iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    cosmic::applet::run::<app::AirPodsApplet>(())
}
