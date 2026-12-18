# COSMIC Active App Applet

A lightweight Rust panel applet for the **COSMIC Desktop** environment built with [`libcosmic`](https://github.com/pop-os/libcosmic). It displays the name of the currently focused application in the panel by listening to the Wayland `ext_foreign_toplevel_list_v1` and `zcosmic_toplevel_info_v1` protocols.

## Features

- **Live active-app tracking:** Watches Wayland toplevel focus events via `ext_foreign_toplevel_list_v1` and `zcosmic_toplevel_info_v1` (`cosmic-protocols` v0.2).
- **Human-readable names:** Resolves reverse-DNS Wayland `app_id` values (e.g., `com.system76.CosmicFiles`) against XDG `.desktop` files, including Flatpak exports, with a formatted fallback.
- **Display mode popup:** Click the applet in the panel to view the full app name, window title, and `app_id`, and switch between showing **App**, **Title**, or **Both**.
- **Dynamic panel sizing:** Uses `core.applet.autosize_window` and truncates long labels cleanly with an ellipsis.

## Prerequisites

Install the Rust toolchain, `just` (optional), and the system headers needed by `libcosmic`:

```bash
# Pop!_OS / Ubuntu / Debian
sudo apt install cargo just libwayland-dev libxkbcommon-dev libexpat1-dev libfontconfig-dev libfreetype-dev pkg-config
```

## Build & Install

Install for the current user (recommended for local testing):

```bash
just install-user
```

Or install system-wide into `/usr/local`:

```bash
sudo just install
```

Without `just`:

```bash
cargo build --release
install -Dm0755 target/release/cosmic-applet-active-app ~/.local/bin/cosmic-applet-active-app
install -Dm0644 data/io.github.example.CosmicAppletActiveApp.desktop ~/.local/share/applications/io.github.example.CosmicAppletActiveApp.desktop
```

## Enable in COSMIC Panel

1. Open **COSMIC Settings → Desktop → Panel → Configure panel applets**.
2. Click **Add applet** and select **Active App Name**.
3. Drag it to your preferred panel zone (Start, Center, or End).

If it does not appear immediately, log out and back in or restart `cosmic-panel`.

## Project Layout

```text
cosmic-applet-active-app/
├── Cargo.toml
├── justfile
├── README.md
├── data/
│   └── io.github.example.CosmicAppletActiveApp.desktop
└── src/
    ├── main.rs      # Entry point calling cosmic::applet::run
    ├── app.rs       # libcosmic Application (panel view, popup, display mode)
    ├── wayland.rs   # ext_foreign_toplevel_list_v1 + zcosmic_toplevel_info_v1 listener
    └── desktop.rs   # XDG .desktop resolver for friendly application names
```

## Note on App ID & Publishing

Replace `io.github.example.CosmicAppletActiveApp` in `src/app.rs`, `justfile`, and `data/` with your own reverse-DNS domain before distributing or publishing the applet.
