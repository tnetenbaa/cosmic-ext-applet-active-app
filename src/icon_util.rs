// SPDX-License-Identifier: GPL-3.0-or-later

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Pre-converted icon data cached in memory (used for both greyscale and accent-tinted modes).
#[derive(Debug, Clone)]
pub enum ProcessedIcon {
    Svg(Vec<u8>),
    Raster {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    },
}

/// Locates an icon file by absolute path or XDG icon name and converts it to greyscale.
pub fn load_greyscale_icon(icon_value: &str) -> Option<ProcessedIcon> {
    let path = find_icon_path(icon_value)?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "svg" => {
            let content = fs::read_to_string(&path).ok()?;
            Some(ProcessedIcon::Svg(
                transform_svg_colors(&content, (255, 255, 255)).into_bytes(),
            ))
        }
        "png" => {
            let img = image::open(&path).ok()?.into_rgba8();
            let (width, height) = img.dimensions();
            let mut pixels = img.into_raw();
            for px in pixels.chunks_exact_mut(4) {
                let lum = luminance(px[0], px[1], px[2]);
                px[0] = lum;
                px[1] = lum;
                px[2] = lum;
                // preserve alpha px[3]
            }
            Some(ProcessedIcon::Raster {
                width,
                height,
                pixels,
            })
        }
        _ => None,
    }
}

/// Tints an already-greyscale icon by multiplying its luminance with the given RGB accent color.
pub fn tint_greyscale_icon(base: &ProcessedIcon, tint: (u8, u8, u8)) -> ProcessedIcon {
    match base {
        ProcessedIcon::Svg(bytes) => {
            let text = String::from_utf8_lossy(bytes);
            ProcessedIcon::Svg(transform_svg_colors(&text, tint).into_bytes())
        }
        ProcessedIcon::Raster {
            width,
            height,
            pixels,
        } => {
            let mut out = pixels.clone();
            for px in out.chunks_exact_mut(4) {
                let lum = px[0];
                px[0] = mul_channel(lum, tint.0);
                px[1] = mul_channel(lum, tint.1);
                px[2] = mul_channel(lum, tint.2);
                // preserve alpha px[3]
            }
            ProcessedIcon::Raster {
                width: *width,
                height: *height,
                pixels: out,
            }
        }
    }
}

/// Finds the best matching icon file on disk for an icon name or absolute path.
fn find_icon_path(icon_value: &str) -> Option<PathBuf> {
    let candidate = Path::new(icon_value);
    if candidate.is_absolute() && candidate.is_file() {
        return Some(candidate.to_path_buf());
    }

    let base_dirs = xdg_icon_dirs();
    let themes = ["hicolor", "Cosmic", "Pop", "Adwaita", "breeze", "Papirus"];
    let sizes = [
        "scalable/apps",
        "scalable/categories",
        "128x128/apps",
        "64x64/apps",
        "48x48/apps",
        "32x32/apps",
        "24x24/apps",
        "22x22/apps",
        "16x16/apps",
    ];
    let exts = ["svg", "png"];

    for base in &base_dirs {
        // 1. Direct match inside pixmaps or base dir
        for ext in exts {
            let p = base.join(format!("{icon_value}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }

        // 2. Standard themed icon directories
        for theme in themes {
            for size in sizes {
                for ext in exts {
                    let p = base.join(theme).join(size).join(format!("{icon_value}.{ext}"));
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }

    // 3. Fallback: scan top-level icon theme dirs in case of a custom theme name
    for base in &base_dirs {
        let Ok(entries) = fs::read_dir(base) else {
            continue;
        };
        for entry in entries.flatten() {
            let theme_dir = entry.path();
            if !theme_dir.is_dir() {
                continue;
            }
            for size in sizes {
                for ext in exts {
                    let p = theme_dir.join(size).join(format!("{icon_value}.{ext}"));
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }

    None
}

fn xdg_icon_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Ok(data_home) = env::var("XDG_DATA_HOME") {
        if !data_home.is_empty() {
            dirs.push(PathBuf::from(data_home).join("icons"));
        }
    } else if let Ok(home) = env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/icons"));
    }

    let data_dirs = env::var("XDG_DATA_DIRS")
        .unwrap_or_else(|_| "/usr/local/share:/usr/share".to_string());
    for part in data_dirs.split(':').filter(|s| !s.is_empty()) {
        dirs.push(PathBuf::from(part).join("icons"));
        dirs.push(PathBuf::from(part).join("pixmaps"));
    }

    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/icons"));
    if let Ok(home) = env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/flatpak/exports/share/icons"));
    }

    dirs
}

/// Converts hex (`#RGB`, `#RRGGBB`, `#RRGGBBAA`) and `rgb(r,g,b)` colors in an SVG
/// to perceptual luminance greyscale multiplied by `tint`.
fn transform_svg_colors(svg: &str, tint: (u8, u8, u8)) -> String {
    let with_hex = replace_hex_colors(svg, tint);
    replace_rgb_colors(&with_hex, tint)
}

fn replace_hex_colors(input: &str, tint: (u8, u8, u8)) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'#' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            let hex = &input[i + 1..j];
            let next_is_word = j < bytes.len()
                && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'-' || bytes[j] == b'_');
            if !next_is_word && matches!(hex.len(), 3 | 6 | 8) {
                if let Some(tinted) = hex_to_tinted(hex, tint) {
                    out.push_str(&tinted);
                    i = j;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn hex_to_tinted(hex: &str, tint: (u8, u8, u8)) -> Option<String> {
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1].repeat(2), 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2].repeat(2), 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3].repeat(2), 16).ok()?;
            let lum = luminance(r, g, b);
            Some(format!(
                "#{:02x}{:02x}{:02x}",
                mul_channel(lum, tint.0),
                mul_channel(lum, tint.1),
                mul_channel(lum, tint.2)
            ))
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let lum = luminance(r, g, b);
            Some(format!(
                "#{:02x}{:02x}{:02x}",
                mul_channel(lum, tint.0),
                mul_channel(lum, tint.1),
                mul_channel(lum, tint.2)
            ))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = &hex[6..8];
            let lum = luminance(r, g, b);
            Some(format!(
                "#{:02x}{:02x}{:02x}{a}",
                mul_channel(lum, tint.0),
                mul_channel(lum, tint.1),
                mul_channel(lum, tint.2)
            ))
        }
        _ => None,
    }
}

fn replace_rgb_colors(input: &str, tint: (u8, u8, u8)) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(pos) = rest.find("rgb(") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 4..];
        if let Some(end) = after.find(')') {
            let args = &after[..end];
            let parts: Vec<&str> = args.split(',').map(|s| s.trim()).collect();
            if parts.len() == 3 {
                if let (Ok(r), Ok(g), Ok(b)) = (
                    parts[0].parse::<u8>(),
                    parts[1].parse::<u8>(),
                    parts[2].parse::<u8>(),
                ) {
                    let lum = luminance(r, g, b);
                    out.push_str(&format!(
                        "rgb({},{},{})",
                        mul_channel(lum, tint.0),
                        mul_channel(lum, tint.1),
                        mul_channel(lum, tint.2)
                    ));
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        out.push_str("rgb(");
        rest = after;
    }

    out.push_str(rest);
    out
}

fn mul_channel(lum: u8, tint: u8) -> u8 {
    ((u16::from(lum) * u16::from(tint) + 127) / 255) as u8
}

fn luminance(r: u8, g: u8, b: u8) -> u8 {
    (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b))
        .round()
        .clamp(0.0, 255.0) as u8
}
