//! IPC wire types for the `zoomwm` <-> `zoomctl` Unix socket, per
//! magnifier-compositor-plan.md §6: newline-delimited JSON, one `Request`
//! per line in, one `Response` per line out.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zoomcore::{Config, Event, RenderPlan, State};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Inject(Event),
    Query(QueryKind),
    /// Re-read the config file and apply it live. Settings GUI sends this
    /// after saving; zoomctl exposes it as `reload-config` for scripting.
    ReloadConfig,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueryKind {
    State,
    /// The currently-effective keymap + geometry config, without reloading
    /// anything — what the settings GUI uses to populate its UI.
    Config,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
// This is a low-frequency IPC message, not a hot-path value; boxing the
// large variant would only add indirection for no measurable benefit here.
#[allow(clippy::large_enum_variant)]
pub enum Response {
    State {
        state: State,
        plan: RenderPlan,
    },
    /// Reply to both `Query(Config)` and `ReloadConfig` — the latter doubles
    /// as confirmation of what's now active. `keymap` is `action name ->
    /// "Super+Alt+="`-style binding string, matching the config file's own
    /// syntax (single source of truth, see `zoomwm::keymap`).
    Config {
        keymap: BTreeMap<String, String>,
        geometry: Config,
    },
    Error {
        message: String,
    },
}

/// Serializes to a single line (no trailing newline) — the caller appends
/// `\n` before writing to the socket, matching the newline-delimited framing.
pub fn to_line<T: Serialize>(value: &T) -> serde_json::Result<String> {
    serde_json::to_string(value)
}

pub fn from_line<T: for<'de> Deserialize<'de>>(line: &str) -> serde_json::Result<T> {
    serde_json::from_str(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_inject_matches_spec_wire_shape() {
        let req = Request::Inject(Event::ZoomPreset(2));
        let json = to_line(&req).unwrap();
        assert_eq!(json, r#"{"inject":{"ZoomPreset":2}}"#);
    }

    #[test]
    fn request_query_state_matches_spec_wire_shape() {
        let req = Request::Query(QueryKind::State);
        let json = to_line(&req).unwrap();
        assert_eq!(json, r#"{"query":"state"}"#);
    }

    #[test]
    fn response_state_round_trips() {
        let cfg = zoomcore::Config::default();
        let state = zoomcore::State::default();
        let plan = zoomcore::plan(&cfg, &state);
        let resp = Response::State { state, plan };
        let json = to_line(&resp).unwrap();
        let back: Response = from_line(&json).unwrap();
        match back {
            Response::State { .. } => {}
            _ => panic!("expected State variant"),
        }
    }

    #[test]
    fn request_reload_config_matches_expected_wire_shape() {
        let json = to_line(&Request::ReloadConfig).unwrap();
        assert_eq!(json, r#""reload_config""#);
    }

    #[test]
    fn request_query_config_matches_expected_wire_shape() {
        let json = to_line(&Request::Query(QueryKind::Config)).unwrap();
        assert_eq!(json, r#"{"query":"config"}"#);
    }

    #[test]
    fn response_config_round_trips() {
        let mut keymap = BTreeMap::new();
        keymap.insert("zoom_in".to_string(), "Super+Alt+=".to_string());
        let resp = Response::Config {
            keymap,
            geometry: Config::default(),
        };
        let json = to_line(&resp).unwrap();
        let back: Response = from_line(&json).unwrap();
        match back {
            Response::Config { keymap, .. } => {
                assert_eq!(keymap.get("zoom_in"), Some(&"Super+Alt+=".to_string()));
            }
            _ => panic!("expected Config variant"),
        }
    }
}
