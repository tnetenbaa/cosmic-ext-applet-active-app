// SPDX-License-Identifier: GPL-3.0-or-later

use std::env;
use std::fs;
use std::path::PathBuf;

use crate::app::{DisplayMode, IconMode, TextColorMode};

/// User preferences persisted to `$XDG_CONFIG_HOME/cosmic-applet-active-app/config`.
#[derive(Debug, Clone, Copy)]
pub struct AppletConfig {
    pub display_mode: DisplayMode,
    pub show_icon: bool,
    pub icon_mode: IconMode,
    pub text_color_mode: TextColorMode,
}

impl Default for AppletConfig {
    fn default() -> Self {
        Self {
            display_mode: DisplayMode::AppName,
            show_icon: true,
            icon_mode: IconMode::Original,
            text_color_mode: TextColorMode::Neutral,
        }
    }
}

impl AppletConfig {
    pub fn load() -> Self {
        let mut cfg = Self::default();
        let Some(path) = config_path() else {
            return cfg;
        };
        let Ok(content) = fs::read_to_string(path) else {
            return cfg;
        };

        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match (key.trim(), value.trim()) {
                ("display_mode", "app_name") => cfg.display_mode = DisplayMode::AppName,
                ("display_mode", "window_title") => cfg.display_mode = DisplayMode::WindowTitle,
                ("display_mode", "app_and_title") => cfg.display_mode = DisplayMode::AppAndTitle,
                ("show_icon", "true") => cfg.show_icon = true,
                ("show_icon", "false") => cfg.show_icon = false,
                ("icon_mode", "original") => cfg.icon_mode = IconMode::Original,
                ("icon_mode", "greyscale") => cfg.icon_mode = IconMode::Greyscale,
                ("icon_mode", "accent") => cfg.icon_mode = IconMode::Accent,
                ("text_color", "neutral") => cfg.text_color_mode = TextColorMode::Neutral,
                ("text_color", "accent") => cfg.text_color_mode = TextColorMode::Accent,
                _ => {}
            }
        }

        cfg
    }

    pub fn save(&self) {
        let Some(path) = config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let display_mode = match self.display_mode {
            DisplayMode::AppName => "app_name",
            DisplayMode::WindowTitle => "window_title",
            DisplayMode::AppAndTitle => "app_and_title",
        };
        let icon_mode = match self.icon_mode {
            IconMode::Original => "original",
            IconMode::Greyscale => "greyscale",
            IconMode::Accent => "accent",
        };

        let text_color = match self.text_color_mode {
            TextColorMode::Neutral => "neutral",
            TextColorMode::Accent => "accent",
        };

        let body = format!(
            "display_mode={display_mode}\nshow_icon={}\nicon_mode={icon_mode}\ntext_color={text_color}\n",
            self.show_icon
        );

        let _ = fs::write(path, body);
    }
}

fn config_path() -> Option<PathBuf> {
    if let Ok(xdg_config) = env::var("XDG_CONFIG_HOME") {
        if !xdg_config.is_empty() {
            return Some(
                PathBuf::from(xdg_config)
                    .join("cosmic-applet-active-app")
                    .join("config"),
            );
        }
    }

    env::var("HOME").ok().map(|home| {
        PathBuf::from(home)
            .join(".config")
            .join("cosmic-applet-active-app")
            .join("config")
    })
}
