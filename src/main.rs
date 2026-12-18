// SPDX-License-Identifier: GPL-3.0-or-later

mod app;
mod config;
mod desktop;
mod icon_util;
mod wayland;

fn main() -> cosmic::iced::Result {
    cosmic::applet::run::<app::ActiveAppApplet>(())
}
