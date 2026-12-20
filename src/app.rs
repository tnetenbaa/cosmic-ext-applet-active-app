// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::path::PathBuf;

use cosmic::app::{Core, Task};
use cosmic::iced::platform_specific::shell::wayland::commands::blur::blur;
use cosmic::iced::platform_specific::shell::wayland::commands::popup::{destroy_popup, get_popup};
use cosmic::iced::window::{self, Id};
use cosmic::iced::{Alignment, Length, Limits, Point, Rectangle, Size, Subscription};
use cosmic::widget::{self, button, column, container, divider, icon, row, text};
use cosmic::Element;
use futures::StreamExt;

use crate::config::AppletConfig;
use crate::desktop::DesktopResolver;
use crate::icon_util::{load_greyscale_icon, tint_greyscale_icon, ProcessedIcon};
use crate::wayland::{spawn_active_window_listener, ActiveWindowInfo};

/// Maximum number of characters shown in the panel before truncating with an ellipsis.
const MAX_PANEL_CHARS: usize = 36;
const PANEL_ICON_SIZE: u16 = 16;

/// Controls what text the panel displays for the focused window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DisplayMode {
    #[default]
    AppName,
    WindowTitle,
    AppAndTitle,
}

/// Controls whether the panel renders the full-color, greyscale, or accent-tinted icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconMode {
    #[default]
    Original,
    Greyscale,
    Accent,
}

/// Controls whether the panel text uses white/black (by theme mode) or the COSMIC accent color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextColorMode {
    #[default]
    Neutral,
    Accent,
}

#[derive(Debug, Clone)]
pub enum Message {
    ActiveWindowChanged(Option<ActiveWindowInfo>),
    TogglePopup,
    PopupOpened(Id),
    PopupClosed(Id),
    PopupResized(Id, Size),
    SetDisplayMode(DisplayMode),
    SetShowIcon(bool),
    SetIconMode(IconMode),
    SetTextColorMode(TextColorMode),
}

pub struct ActiveAppApplet {
    core: Core,
    popup: Option<Id>,
    last_popup_size: Option<Size>,
    resolver: DesktopResolver,
    greyscale_cache: HashMap<String, Option<ProcessedIcon>>,
    tinted_cache: HashMap<(String, (u8, u8, u8)), ProcessedIcon>,
    active_app_name: String,
    active_app_id: String,
    active_title: String,
    active_icon: Option<String>,
    display_mode: DisplayMode,
    show_icon: bool,
    icon_mode: IconMode,
    text_color_mode: TextColorMode,
}

impl ActiveAppApplet {
    fn save_config(&self) {
        AppletConfig {
            display_mode: self.display_mode,
            show_icon: self.show_icon,
            icon_mode: self.icon_mode,
            text_color_mode: self.text_color_mode,
        }
        .save();
    }

    fn popup_corner_radius(&self) -> f32 {
        // Follow the active COSMIC theme's corner radius (Square / Slightly Round / Round).
        cosmic::theme::active().cosmic().corner_radii.radius_m[0]
    }

    fn popup_blur_task(&self, id: Id, size: Size) -> Task<Message> {
        let theme = cosmic::theme::active();
        if self.core.frosted(theme.cosmic()) {
            let radius = self.popup_corner_radius();
            let rects = rounded_rect_regions(size.width, size.height, radius);
            blur(id, Some(rects)).discard()
        } else {
            blur(id, None).discard()
        }
    }

    fn panel_label(&self) -> String {
        if self.active_app_name.is_empty() && self.active_title.is_empty() {
            return "Desktop".to_string();
        }

        let raw = match self.display_mode {
            DisplayMode::AppName => {
                if self.active_app_name.is_empty() {
                    &self.active_title
                } else {
                    &self.active_app_name
                }
            }
            DisplayMode::WindowTitle => {
                if self.active_title.is_empty() {
                    &self.active_app_name
                } else {
                    &self.active_title
                }
            }
            DisplayMode::AppAndTitle => {
                if self.active_app_name.is_empty() {
                    return truncate(&self.active_title, MAX_PANEL_CHARS);
                }
                if self.active_title.is_empty() || self.active_title == self.active_app_name {
                    return truncate(&self.active_app_name, MAX_PANEL_CHARS);
                }
                return truncate(
                    &format!("{} — {}", self.active_app_name, self.active_title),
                    MAX_PANEL_CHARS,
                );
            }
        };

        truncate(raw, MAX_PANEL_CHARS)
    }

    fn build_panel_icon(&self) -> Option<Element<'_, Message>> {
        if !self.show_icon {
            return None;
        }

        let icon_value = self.active_icon.as_deref()?;
        if icon_value.is_empty() {
            return None;
        }

        match self.icon_mode {
            IconMode::Greyscale => {
                if let Some(Some(grey)) = self.greyscale_cache.get(icon_value) {
                    return Some(render_processed_icon(grey));
                }
            }
            IconMode::Accent => {
                let tint = current_accent_rgb();
                if let Some(tinted) = self.tinted_cache.get(&(icon_value.to_string(), tint)) {
                    return Some(render_processed_icon(tinted));
                }
                if let Some(Some(grey)) = self.greyscale_cache.get(icon_value) {
                    let tinted = tint_greyscale_icon(grey, tint);
                    return Some(render_processed_icon(&tinted));
                }
            }
            IconMode::Original => {}
        }

        let path = PathBuf::from(icon_value);
        let handle = if path.is_absolute() && path.exists() {
            icon::from_path(path)
        } else {
            icon::from_name(icon_value).symbolic(false).handle()
        };

        Some(icon::icon(handle).size(PANEL_ICON_SIZE).into())
    }
}

impl cosmic::Application for ActiveAppApplet {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    type Message = Message;

    const APP_ID: &'static str = "io.github.example.CosmicAppletActiveApp";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _flags: Self::Flags) -> (Self, Task<Self::Message>) {
        let config = AppletConfig::load();
        let app = Self {
            core,
            popup: None,
            last_popup_size: None,
            resolver: DesktopResolver::new(),
            greyscale_cache: HashMap::new(),
            tinted_cache: HashMap::new(),
            active_app_name: String::new(),
            active_app_id: String::new(),
            active_title: String::new(),
            active_icon: None,
            display_mode: config.display_mode,
            show_icon: config.show_icon,
            icon_mode: config.icon_mode,
            text_color_mode: config.text_color_mode,
        };

        (app, Task::none())
    }

    fn on_close_requested(&self, id: Id) -> Option<Message> {
        Some(Message::PopupClosed(id))
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::batch([
            Subscription::run(|| {
                let rx = spawn_active_window_listener();
                rx.map(Message::ActiveWindowChanged)
            }),
            window::open_events().map(Message::PopupOpened),
            window::resize_events().map(|(id, size)| Message::PopupResized(id, size)),
        ])
    }

    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        match message {
            Message::ActiveWindowChanged(Some(info)) => {
                let resolved = self.resolver.resolve_info(&info.app_id);
                if let Some(icon_name) = resolved.icon.as_deref() {
                    if !self.greyscale_cache.contains_key(icon_name) {
                        let grey = load_greyscale_icon(icon_name);
                        self.greyscale_cache.insert(icon_name.to_string(), grey);
                    }
                    let tint = current_accent_rgb();
                    if let Some(Some(grey)) = self.greyscale_cache.get(icon_name) {
                        let key = (icon_name.to_string(), tint);
                        if !self.tinted_cache.contains_key(&key) {
                            self.tinted_cache
                                .insert(key, tint_greyscale_icon(grey, tint));
                        }
                    }
                }
                self.active_app_name = resolved.name;
                self.active_icon = resolved.icon;
                self.active_app_id = info.app_id;
                self.active_title = info.title;
            }
            Message::ActiveWindowChanged(None) => {
                self.active_app_name.clear();
                self.active_app_id.clear();
                self.active_title.clear();
                self.active_icon = None;
            }
            Message::TogglePopup => {
                return if let Some(id) = self.popup.take() {
                    destroy_popup(id)
                } else {
                    let new_id = Id::unique();
                    self.popup.replace(new_id);
                    let mut popup_settings = self.core.applet.get_popup_settings(
                        self.core.main_window_id().unwrap(),
                        new_id,
                        None,
                        None,
                        None,
                    );
                    popup_settings.positioner.size_limits = Limits::NONE
                        .min_width(360.0)
                        .max_width(360.0)
                        .min_height(1.0)
                        .max_height(1000.0);
                    let popup_task = get_popup(popup_settings);
                    // Queue blur immediately with get_popup so libcosmic stores it in
                    // pending_blur and applies it synchronously before the first commit.
                    let initial_size = self.last_popup_size.unwrap_or(Size::new(360.0, 280.0));
                    let blur_task = self.popup_blur_task(new_id, initial_size);
                    Task::batch([popup_task, blur_task])
                };
            }
            Message::PopupOpened(id) => {
                if self.popup == Some(id) {
                    return window::size(id).map(move |size| {
                        cosmic::Action::App(Message::PopupResized(id, size))
                    });
                }
            }
            Message::PopupClosed(id) => {
                if self.popup.as_ref() == Some(&id) {
                    self.popup = None;
                }
            }
            Message::PopupResized(id, size) => {
                if self.popup == Some(id) && size.width > 0.0 && size.height > 0.0 {
                    self.last_popup_size = Some(size);
                    return self.popup_blur_task(id, size);
                }
            }
            Message::SetDisplayMode(mode) => {
                self.display_mode = mode;
                self.save_config();
            }
            Message::SetShowIcon(show) => {
                self.show_icon = show;
                self.save_config();
            }
            Message::SetIconMode(mode) => {
                self.icon_mode = mode;
                if mode == IconMode::Accent {
                    if let Some(icon_name) = self.active_icon.as_deref() {
                        let tint = current_accent_rgb();
                        if let Some(Some(grey)) = self.greyscale_cache.get(icon_name) {
                            let key = (icon_name.to_string(), tint);
                            if !self.tinted_cache.contains_key(&key) {
                                self.tinted_cache
                                    .insert(key, tint_greyscale_icon(grey, tint));
                            }
                        }
                    }
                }
                self.save_config();
            }
            Message::SetTextColorMode(mode) => {
                self.text_color_mode = mode;
                self.save_config();
            }
        }

        Task::none()
    }

    fn view(&self) -> Element<'_, Self::Message> {
        let label = self.panel_label();
        let text_color = match self.text_color_mode {
            TextColorMode::Neutral => {
                if cosmic::theme::active().cosmic().is_dark {
                    cosmic::iced::Color::WHITE
                } else {
                    cosmic::iced::Color::BLACK
                }
            }
            TextColorMode::Accent => {
                let (r, g, b) = current_accent_rgb();
                cosmic::iced::Color::from_rgb8(r, g, b)
            }
        };

        let label_widget = self
            .core
            .applet
            .text(label)
            .class(text_color)
            .wrapping(cosmic::iced::widget::text::Wrapping::None)
            .align_y(Alignment::Center);

        let content_row = if let Some(app_icon) = self.build_panel_icon() {
            row![app_icon, label_widget]
                .spacing(6)
                .align_y(Alignment::Center)
        } else {
            row![label_widget].align_y(Alignment::Center)
        };

        let btn = button::custom(
            container(content_row)
                .padding(cosmic::iced::Padding {
                    top: 5.0,
                    right: 14.0,
                    bottom: 7.0,
                    left: 14.0,
                })
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        )
        .padding(0)
        .on_press(Message::TogglePopup)
        .class(cosmic::theme::Button::AppletIcon);

        self.core.applet.autosize_window(btn).into()
    }

    fn view_window(&self, _id: Id) -> Element<'_, Self::Message> {
        let app_name = if self.active_app_name.is_empty() {
            "Desktop"
        } else {
            &self.active_app_name
        };

        let title_text = if self.active_title.is_empty() {
            "No active window"
        } else {
            &self.active_title
        };

        let app_id_text = if self.active_app_id.is_empty() {
            "—"
        } else {
            &self.active_app_id
        };

        let header = column![
            text::title4(app_name),
            text::body(title_text),
            text::caption(format!("App ID: {app_id_text}")),
        ]
        .spacing(4);

        let mode_row = row![
            mode_button("App", DisplayMode::AppName, self.display_mode),
            mode_button("Title", DisplayMode::WindowTitle, self.display_mode),
            mode_button("Both", DisplayMode::AppAndTitle, self.display_mode),
        ]
        .spacing(6)
        .width(Length::Fill);

        let text_color_row = row![
            text_color_button("Neutral", TextColorMode::Neutral, self.text_color_mode),
            text_color_button("Accent", TextColorMode::Accent, self.text_color_mode),
        ]
        .spacing(6)
        .width(Length::Fill);

        let show_icon_toggle = widget::toggler(self.show_icon)
            .label("Show icon".to_string())
            .on_toggle(Message::SetShowIcon);

        let icon_row = row![
            icon_mode_button("Original", IconMode::Original, self.icon_mode),
            icon_mode_button("Grey", IconMode::Greyscale, self.icon_mode),
            icon_mode_button("Accent", IconMode::Accent, self.icon_mode),
        ]
        .spacing(6)
        .width(Length::Fill);

        let mut content = column![
            header,
            divider::horizontal::default(),
            text::caption("Panel display"),
            mode_row,
            text::caption("Text color"),
            text_color_row,
            divider::horizontal::default(),
            show_icon_toggle,
        ]
        .spacing(10)
        .padding(12);

        if self.show_icon {
            content = content.push(text::caption("Icon style")).push(icon_row);
        }

        self.core.applet.popup_container(content).into()
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}

/// Approximates a rounded rectangle as horizontal 1px strips for Wayland's `wl_region`,
/// which only accepts axis-aligned rectangles.
fn rounded_rect_regions(width: f32, height: f32, radius: f32) -> Vec<Rectangle> {
    let w = width.floor();
    let h = height.floor();
    if w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }

    let r = radius.clamp(0.0, (w / 2.0).min(h / 2.0)).floor();
    if r < 1.0 {
        return vec![Rectangle::new(Point::ORIGIN, Size::new(w, h))];
    }

    let ri = r as i32;
    let mut rects = Vec::with_capacity((ri * 2 + 1) as usize);

    for row in 0..ri {
        let dy = r - (row as f32 + 0.5);
        let dx = (r * r - dy * dy).max(0.0).sqrt();
        let inset = (r - dx).ceil();
        let strip_w = (w - 2.0 * inset).max(0.0);
        if strip_w > 0.0 {
            rects.push(Rectangle::new(
                Point::new(inset, row as f32),
                Size::new(strip_w, 1.0),
            ));
            rects.push(Rectangle::new(
                Point::new(inset, h - 1.0 - row as f32),
                Size::new(strip_w, 1.0),
            ));
        }
    }

    let mid_h = h - 2.0 * r;
    if mid_h > 0.0 {
        rects.push(Rectangle::new(Point::new(0.0, r), Size::new(w, mid_h)));
    }

    rects
}

fn mode_button(
    label: &'static str,
    mode: DisplayMode,
    active: DisplayMode,
) -> Element<'static, Message> {
    let btn = if mode == active {
        widget::button::suggested(label)
    } else {
        widget::button::standard(label)
    };

    btn.on_press(Message::SetDisplayMode(mode))
        .width(Length::Fill)
        .into()
}

fn icon_mode_button(
    label: &'static str,
    mode: IconMode,
    active: IconMode,
) -> Element<'static, Message> {
    let btn = if mode == active {
        widget::button::suggested(label)
    } else {
        widget::button::standard(label)
    };

    btn.on_press(Message::SetIconMode(mode))
        .width(Length::Fill)
        .into()
}

fn text_color_button(
    label: &'static str,
    mode: TextColorMode,
    active: TextColorMode,
) -> Element<'static, Message> {
    let btn = if mode == active {
        widget::button::suggested(label)
    } else {
        widget::button::standard(label)
    };

    btn.on_press(Message::SetTextColorMode(mode))
        .width(Length::Fill)
        .into()
}

fn render_processed_icon(processed: &ProcessedIcon) -> Element<'static, Message> {
    match processed {
        ProcessedIcon::Svg(bytes) => {
            let handle = widget::svg::Handle::from_memory(bytes.clone());
            widget::svg(handle)
                .width(Length::Fixed(f32::from(PANEL_ICON_SIZE)))
                .height(Length::Fixed(f32::from(PANEL_ICON_SIZE)))
                .into()
        }
        ProcessedIcon::Raster {
            width,
            height,
            pixels,
        } => {
            let handle = widget::image::Handle::from_rgba(*width, *height, pixels.clone());
            widget::image(handle)
                .width(Length::Fixed(f32::from(PANEL_ICON_SIZE)))
                .height(Length::Fixed(f32::from(PANEL_ICON_SIZE)))
                .into()
        }
    }
}

fn current_accent_rgb() -> (u8, u8, u8) {
    let accent = cosmic::theme::active().cosmic().accent_color();
    (
        (accent.red.clamp(0.0, 1.0) * 255.0).round() as u8,
        (accent.green.clamp(0.0, 1.0) * 255.0).round() as u8,
        (accent.blue.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn truncate(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_string();
    }
    let kept: String = input.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{kept}…")
}
