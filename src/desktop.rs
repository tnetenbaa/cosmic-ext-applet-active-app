// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Resolved metadata from a matching `.desktop` entry.
#[derive(Debug, Clone, Default)]
pub struct DesktopInfo {
    pub name: String,
    pub icon: Option<String>,
}

/// Resolves Wayland `app_id` strings to human-readable application names and icon names
/// by scanning standard XDG `.desktop` entry directories.
#[derive(Debug, Default)]
pub struct DesktopResolver {
    cache: HashMap<String, DesktopInfo>,
}

impl DesktopResolver {
    pub fn new() -> Self {
        let mut resolver = Self {
            cache: HashMap::new(),
        };
        resolver.index_desktop_files();
        resolver
    }

    /// Returns friendly display metadata for `app_id`, falling back to a cleaned-up
    /// version of the identifier when no `.desktop` file matches.
    pub fn resolve_info(&mut self, app_id: &str) -> DesktopInfo {
        if app_id.is_empty() {
            return DesktopInfo::default();
        }

        if let Some(info) = self.cache.get(app_id) {
            return info.clone();
        }

        let lower = app_id.to_lowercase();
        if let Some(info) = self.cache.get(&lower) {
            return info.clone();
        }

        // Re-scan once in case the app was installed after the applet started
        self.index_desktop_files();
        if let Some(info) = self.cache.get(app_id).or_else(|| self.cache.get(&lower)) {
            return info.clone();
        }

        DesktopInfo {
            name: prettify_app_id(app_id),
            icon: Some(app_id.to_string()),
        }
    }

    fn index_desktop_files(&mut self) {
        for dir in xdg_application_dirs() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                    continue;
                }
                if let Some((stem, info, startup_wm_class)) = parse_desktop_entry(&path) {
                    self.cache.entry(stem.clone()).or_insert_with(|| info.clone());
                    self.cache
                        .entry(stem.to_lowercase())
                        .or_insert_with(|| info.clone());
                    if let Some(wm_class) = startup_wm_class {
                        self.cache
                            .entry(wm_class.clone())
                            .or_insert_with(|| info.clone());
                        self.cache
                            .entry(wm_class.to_lowercase())
                            .or_insert_with(|| info.clone());
                    }
                }
            }
        }
    }
}

fn xdg_application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Ok(data_home) = env::var("XDG_DATA_HOME") {
        if !data_home.is_empty() {
            dirs.push(PathBuf::from(data_home).join("applications"));
        }
    } else if let Ok(home) = env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/applications"));
    }

    let data_dirs = env::var("XDG_DATA_DIRS")
        .unwrap_or_else(|_| "/usr/local/share:/usr/share".to_string());
    for part in data_dirs.split(':').filter(|s| !s.is_empty()) {
        dirs.push(PathBuf::from(part).join("applications"));
    }

    // Flatpak exported desktop entries
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    if let Ok(home) = env::var("HOME") {
        dirs.push(
            PathBuf::from(home).join(".local/share/flatpak/exports/share/applications"),
        );
    }

    dirs
}

fn parse_desktop_entry(path: &Path) -> Option<(String, DesktopInfo, Option<String>)> {
    let content = fs::read_to_string(path).ok()?;
    let stem = path.file_stem()?.to_str()?.to_string();

    let mut in_desktop_entry = false;
    let mut name: Option<String> = None;
    let mut icon: Option<String> = None;
    let mut startup_wm_class: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let value = value.trim();
            match key.trim() {
                "Name" if name.is_none() && !value.is_empty() => {
                    name = Some(value.to_string());
                }
                "Icon" if icon.is_none() && !value.is_empty() => {
                    icon = Some(value.to_string());
                }
                "StartupWMClass" if startup_wm_class.is_none() && !value.is_empty() => {
                    startup_wm_class = Some(value.to_string());
                }
                _ => {}
            }
        }
    }

    name.map(|n| {
        (
            stem,
            DesktopInfo { name: n, icon },
            startup_wm_class,
        )
    })
}

/// Converts a reverse-DNS app ID (e.g. `org.mozilla.firefox`) into a readable label (`Firefox`).
fn prettify_app_id(app_id: &str) -> String {
    let segment = app_id.rsplit('.').next().unwrap_or(app_id);
    let mut chars = segment.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}
