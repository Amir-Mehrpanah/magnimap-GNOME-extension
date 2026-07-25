//! The `zoomctl` Unix socket (magnifier-compositor-plan.md §6), registered
//! into the same `calloop` `LoopHandle` as the wayland client socket and
//! display-FD pump — mirrors exactly how anvil injects its own
//! `ListeningSocketSource` and `Generic` display source.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};

use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction};

use crate::state::ZoomWm;

pub fn register(handle: &LoopHandle<'static, ZoomWm>) {
    let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") else {
        tracing::warn!("XDG_RUNTIME_DIR not set; zoomctl socket disabled");
        return;
    };
    let path = format!("{runtime_dir}/zoomwm.sock");
    let _ = std::fs::remove_file(&path);

    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(err) => {
            tracing::warn!("failed to bind zoomctl socket at {path}: {err}");
            return;
        }
    };
    if let Err(err) = listener.set_nonblocking(true) {
        tracing::warn!("failed to set zoomctl socket non-blocking: {err}");
        return;
    }
    tracing::info!(path, "listening on zoomctl socket");

    let source = Generic::new(listener, Interest::READ, Mode::Level);
    let inserted = handle.insert_source(source, |_, listener, state: &mut ZoomWm| {
        match listener.accept() {
            Ok((stream, _)) => handle_connection(state, stream),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(err) => tracing::warn!("zoomctl accept error: {err}"),
        }
        Ok(PostAction::Continue)
    });
    if let Err(err) = inserted {
        tracing::warn!("failed to register the zoomctl socket in the event loop: {err}");
    }
}

/// Reads and answers exactly one request. Blocking on this per-connection
/// stream (rather than registering it as its own calloop source) is fine
/// for a low-frequency control socket — see the M2 scaffold notes in
/// magnifier-compositor-plan.md's implementation plan; revisit if a
/// long-lived streaming client ever needs this.
fn handle_connection(state: &mut ZoomWm, stream: UnixStream) {
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line).is_err() || line.trim().is_empty() {
        return;
    }

    let response = match zoomproto::from_line::<zoomproto::Request>(line.trim_end()) {
        Ok(zoomproto::Request::Query(zoomproto::QueryKind::State)) => reply_with_state(state),
        Ok(zoomproto::Request::Query(zoomproto::QueryKind::Config)) => reply_with_config(state),
        Ok(zoomproto::Request::Inject(event)) => {
            state.zoom_state = zoomcore::step(&state.zoom_cfg, &state.zoom_state, event);
            reply_with_state(state)
        }
        Ok(zoomproto::Request::ReloadConfig) => match crate::config::try_load() {
            Ok(Some((keymap, geometry))) => apply_reload(state, keymap, geometry),
            Ok(None) => apply_reload(
                state,
                crate::keymap::Keymap::default(),
                zoomcore::Config::default(),
            ),
            Err(message) => zoomproto::Response::Error { message },
        },
        Err(err) => zoomproto::Response::Error {
            message: format!("invalid request: {err}"),
        },
    };

    if let Ok(json) = zoomproto::to_line(&response) {
        let mut stream = &stream;
        let _ = stream.write_all(json.as_bytes());
        let _ = stream.write_all(b"\n");
    }
}

fn reply_with_state(state: &ZoomWm) -> zoomproto::Response {
    zoomproto::Response::State {
        state: state.zoom_state.clone(),
        plan: zoomcore::plan(&state.zoom_cfg, &state.zoom_state),
    }
}

fn reply_with_config(state: &ZoomWm) -> zoomproto::Response {
    zoomproto::Response::Config {
        keymap: state.keymap.as_string_map(),
        geometry: state.zoom_cfg.clone(),
    }
}

/// Applies a (re)loaded keymap/geometry to the live session. `output` is
/// never overwritten by the file (it's runtime-derived, see `config.rs`);
/// the trailing `ZoomSet` re-triggers `step`'s universal tail so `k`/
/// `minimap.frac` reclamp against the new bounds immediately, even if
/// nothing else in the config actually changed.
fn apply_reload(
    state: &mut ZoomWm,
    keymap: crate::keymap::Keymap,
    geometry: zoomcore::Config,
) -> zoomproto::Response {
    state.keymap = keymap;
    state.zoom_cfg = zoomcore::Config {
        output: state.zoom_cfg.output,
        ..geometry
    };
    state.zoom_state = zoomcore::step(
        &state.zoom_cfg,
        &state.zoom_state,
        zoomcore::Event::ZoomSet(state.zoom_state.k),
    );
    reply_with_config(state)
}
