//! Talks to a running `zoomwm` over the same socket `zoomctl` uses (see
//! `crates/zoomctl/src/main.rs` — this mirrors that connect/write-line/
//! read-line pattern rather than sharing code with it, since both are thin
//! enough that a shared crate would be more ceremony than the duplication
//! it removes).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

use zoomproto::{QueryKind, Request, Response};

fn socket_path() -> Option<String> {
    std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .map(|dir| format!("{dir}/zoomwm.sock"))
}

fn send(request: &Request) -> Result<Response, String> {
    let path = socket_path().ok_or("XDG_RUNTIME_DIR is not set")?;
    let mut stream = UnixStream::connect(&path).map_err(|e| format!("connect {path}: {e}"))?;

    let line = zoomproto::to_line(request).map_err(|e| format!("encode request: {e}"))?;
    stream
        .write_all(line.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .map_err(|e| format!("write to socket: {e}"))?;

    let mut reply = String::new();
    BufReader::new(&stream)
        .read_line(&mut reply)
        .map_err(|e| format!("read from socket: {e}"))?;

    zoomproto::from_line(reply.trim_end()).map_err(|e| format!("decode response: {e}"))
}

pub type Keymap = std::collections::BTreeMap<String, String>;

/// `Ok(None)` means zoomwm isn't reachable (not running, or no socket) — the
/// caller shows a "start zoomwm first" placeholder rather than guessing at
/// defaults, since the default keymap table only lives in `zoomwm`'s own
/// `keymap.rs` and duplicating it here would be a second source of truth to
/// drift out of sync.
pub fn query_config() -> Result<Option<(Keymap, zoomcore::Config)>, String> {
    match send(&Request::Query(QueryKind::Config)) {
        Ok(Response::Config { keymap, geometry }) => Ok(Some((keymap, geometry))),
        Ok(Response::Error { message }) => Err(message),
        Ok(_) => Err("unexpected response variant".to_string()),
        Err(_) => Ok(None),
    }
}

/// Best-effort: the config file is already written by the time this is
/// called, so a failure here just means the running compositor won't pick
/// up the change until its next restart (or a manual `zoomctl
/// reload-config`) — not a reason to fail the whole Save operation.
pub fn reload_config() -> Result<(), String> {
    match send(&Request::ReloadConfig) {
        Ok(Response::Config { .. }) => Ok(()),
        Ok(Response::Error { message }) => Err(message),
        Ok(_) => Err("unexpected response variant".to_string()),
        Err(message) => Err(message),
    }
}
