// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::env;
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::thread;

use cosmic_protocols::toplevel_info::v1::client::{
    zcosmic_toplevel_handle_v1::{self, ZcosmicToplevelHandleV1},
    zcosmic_toplevel_info_v1::{self, ZcosmicToplevelInfoV1},
};
use futures::channel::mpsc;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
    ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
};

/// State code for `activated` in `zcosmic_toplevel_handle_v1::State`.
const STATE_ACTIVATED: u32 = 2;

/// Snapshot of the currently focused application window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveWindowInfo {
    pub app_id: String,
    pub title: String,
}

#[derive(Debug, Default)]
struct ToplevelData {
    app_id: String,
    title: String,
    activated: bool,
    cosmic_handle: Option<ZcosmicToplevelHandleV1>,
}

struct WaylandState {
    toplevel_info: Option<ZcosmicToplevelInfoV1>,
    toplevels: HashMap<u32, ToplevelData>,
    /// Maps a `ZcosmicToplevelHandleV1` protocol ID back to its parent
    /// `ExtForeignToplevelHandleV1` protocol ID.
    cosmic_to_foreign: HashMap<u32, u32>,
    last_sent: Option<Option<ActiveWindowInfo>>,
    tx: mpsc::UnboundedSender<Option<ActiveWindowInfo>>,
}

impl WaylandState {
    fn emit_if_changed(&mut self) {
        let active = self.toplevels.values().find(|t| t.activated).map(|t| {
            ActiveWindowInfo {
                app_id: t.app_id.clone(),
                title: t.title.clone(),
            }
        });

        let next = Some(active.clone());
        if self.last_sent != next {
            self.last_sent = next;
            let _ = self.tx.unbounded_send(active);
        }
    }
}

/// Spawns a dedicated Wayland event-loop thread and returns a receiver that emits
/// `Some(ActiveWindowInfo)` when a window is focused or `None` when none is active.
pub fn spawn_active_window_listener() -> mpsc::UnboundedReceiver<Option<ActiveWindowInfo>> {
    let (tx, rx) = mpsc::unbounded();

    thread::Builder::new()
        .name("cosmic-active-app-wayland".to_string())
        .spawn(move || {
            if let Err(err) = run_wayland_loop(tx.clone()) {
                eprintln!("cosmic-applet-active-app: Wayland listener error: {err}");
                let _ = tx.unbounded_send(None);
            }
        })
        .expect("failed to spawn Wayland listener thread");

    rx
}

fn run_wayland_loop(
    tx: mpsc::UnboundedSender<Option<ActiveWindowInfo>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let conn = connect_host_wayland()?;
    let (globals, mut event_queue): (_, EventQueue<WaylandState>) = registry_queue_init(&conn)?;
    let qh = event_queue.handle();

    let _foreign_list: ExtForeignToplevelListV1 = globals.bind(&qh, 1..=1, ())?;
    let toplevel_info: ZcosmicToplevelInfoV1 = globals.bind(&qh, 2..=3, ())?;

    let mut state = WaylandState {
        toplevel_info: Some(toplevel_info),
        toplevels: HashMap::new(),
        cosmic_to_foreign: HashMap::new(),
        last_sent: None,
        tx,
    };

    // Fetch initial open windows immediately after binding globals
    event_queue.roundtrip(&mut state)?;

    loop {
        event_queue.blocking_dispatch(&mut state)?;
    }
}

/// Connects to the host Wayland compositor instead of `cosmic-panel`'s nested
/// `WAYLAND_SOCKET`, which does not expose toplevel-info protocols.
fn connect_host_wayland() -> Result<Connection, Box<dyn std::error::Error>> {
    // 1. Preferred: privileged socket passed by cosmic-panel when X-HostWaylandDisplay=true
    if let Ok(fd_str) = env::var("X_PRIVILEGED_WAYLAND_SOCKET") {
        if let Ok(fd) = fd_str.parse::<i32>() {
            let stream = unsafe { UnixStream::from_raw_fd(fd) };
            stream.set_nonblocking(true)?;
            return Ok(Connection::from_socket(stream)?);
        }
    }

    // 2. Fallback: connect directly to WAYLAND_DISPLAY, bypassing WAYLAND_SOCKET
    if let Ok(display) = env::var("WAYLAND_DISPLAY") {
        if !display.is_empty() {
            let path = if display.starts_with('/') {
                PathBuf::from(&display)
            } else {
                let runtime_dir = env::var("XDG_RUNTIME_DIR")?;
                PathBuf::from(runtime_dir).join(&display)
            };
            let stream = UnixStream::connect(path)?;
            stream.set_nonblocking(true)?;
            return Ok(Connection::from_socket(stream)?);
        }
    }

    // 3. Last resort for standalone testing
    Ok(Connection::connect_to_env()?)
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &wl_registry::WlRegistry,
        _event: wl_registry::Event,
        _data: &GlobalListContents,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &ExtForeignToplevelListV1,
        event: ext_foreign_toplevel_list_v1::Event,
        _data: &(),
        _conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } = event {
            let foreign_id = toplevel.id().protocol_id();
            let mut data = ToplevelData::default();

            if let Some(info) = &state.toplevel_info {
                let cosmic_handle = info.get_cosmic_toplevel(&toplevel, qh, ());
                state
                    .cosmic_to_foreign
                    .insert(cosmic_handle.id().protocol_id(), foreign_id);
                data.cosmic_handle = Some(cosmic_handle);
            }

            state.toplevels.insert(foreign_id, data);
        }
    }

    wayland_client::event_created_child!(WaylandState, ExtForeignToplevelListV1, [
        ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &ExtForeignToplevelHandleV1,
        event: ext_foreign_toplevel_handle_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        let foreign_id = proxy.id().protocol_id();
        match event {
            ext_foreign_toplevel_handle_v1::Event::Title { title } => {
                if let Some(entry) = state.toplevels.get_mut(&foreign_id) {
                    entry.title = title;
                }
                state.emit_if_changed();
            }
            ext_foreign_toplevel_handle_v1::Event::AppId { app_id } => {
                if let Some(entry) = state.toplevels.get_mut(&foreign_id) {
                    entry.app_id = app_id;
                }
                state.emit_if_changed();
            }
            ext_foreign_toplevel_handle_v1::Event::Done => {
                state.emit_if_changed();
            }
            ext_foreign_toplevel_handle_v1::Event::Closed => {
                if let Some(entry) = state.toplevels.remove(&foreign_id) {
                    if let Some(handle) = entry.cosmic_handle {
                        state.cosmic_to_foreign.remove(&handle.id().protocol_id());
                        handle.destroy();
                    }
                }
                proxy.destroy();
                state.emit_if_changed();
            }
            _ => {}
        }
    }
}

impl Dispatch<ZcosmicToplevelInfoV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &ZcosmicToplevelInfoV1,
        event: zcosmic_toplevel_info_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let zcosmic_toplevel_info_v1::Event::Done = event {
            state.emit_if_changed();
        }
    }
}

impl Dispatch<ZcosmicToplevelHandleV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &ZcosmicToplevelHandleV1,
        event: zcosmic_toplevel_handle_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        let cosmic_id = proxy.id().protocol_id();
        let Some(&foreign_id) = state.cosmic_to_foreign.get(&cosmic_id) else {
            return;
        };

        match event {
            zcosmic_toplevel_handle_v1::Event::State { state: raw_states } => {
                let activated = raw_states
                    .chunks_exact(4)
                    .any(|chunk| u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) == STATE_ACTIVATED);

                if let Some(entry) = state.toplevels.get_mut(&foreign_id) {
                    entry.activated = activated;
                }
                state.emit_if_changed();
            }
            zcosmic_toplevel_handle_v1::Event::Closed => {
                state.cosmic_to_foreign.remove(&cosmic_id);
                if let Some(entry) = state.toplevels.get_mut(&foreign_id) {
                    entry.activated = false;
                    entry.cosmic_handle = None;
                }
                proxy.destroy();
            }
            zcosmic_toplevel_handle_v1::Event::Title { title } => {
                // Fallback for compositors advertising protocol v1
                if let Some(entry) = state.toplevels.get_mut(&foreign_id) {
                    entry.title = title;
                }
            }
            zcosmic_toplevel_handle_v1::Event::AppId { app_id } => {
                // Fallback for compositors advertising protocol v1
                if let Some(entry) = state.toplevels.get_mut(&foreign_id) {
                    entry.app_id = app_id;
                }
            }
            _ => {}
        }
    }
}
