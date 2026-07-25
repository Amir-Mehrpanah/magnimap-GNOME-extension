//! `$XDG_CONFIG_HOME/zoomwm/config.toml` — keymap overrides + a subset of
//! `zoomcore::Config`'s geometry fields. zoomwm never writes this file
//! itself (see the module-level policy note in `ipc.rs`); it only reads.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;

use crate::keymap::Keymap;

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    base.join("zoomwm").join("config.toml")
}

#[derive(Debug, Default, Deserialize)]
struct RawConfig {
    #[serde(default)]
    keymap: BTreeMap<String, String>,
    #[serde(default)]
    geometry: RawGeometry,
}

#[derive(Debug, Default, Deserialize)]
struct RawGeometry {
    presets: Option<Vec<f64>>,
    k_step: Option<f64>,
    k_bounds: Option<(f64, f64)>,
    look_frac: Option<f64>,
    minimap_frac_bounds: Option<(f64, f64)>,
    minimap_frac_step: Option<f64>,
}

fn merge_geometry(raw: RawGeometry) -> zoomcore::Config {
    let d = zoomcore::Config::default();
    zoomcore::Config {
        // `output` is always runtime-derived from the real display/window
        // size (see backend/winit.rs) — never a config-file field.
        output: d.output,
        presets: raw.presets.unwrap_or(d.presets),
        k_step: raw.k_step.unwrap_or(d.k_step),
        k_bounds: raw.k_bounds.unwrap_or(d.k_bounds),
        look_frac: raw.look_frac.unwrap_or(d.look_frac),
        minimap_frac_bounds: raw.minimap_frac_bounds.unwrap_or(d.minimap_frac_bounds),
        minimap_frac_step: raw.minimap_frac_step.unwrap_or(d.minimap_frac_step),
    }
}

/// Startup only: never fails. A missing file or a parse error both fall
/// back to hardcoded defaults (a parse error is logged, not silently
/// swallowed, so a typo'd config doesn't look like it was ignored).
pub fn load_or_default() -> (Keymap, zoomcore::Config) {
    match try_load() {
        Ok(Some((keymap, geometry))) => (keymap, geometry),
        Ok(None) => (Keymap::default(), zoomcore::Config::default()),
        Err(message) => {
            tracing::warn!(message, "failed to load config file, using defaults");
            (Keymap::default(), zoomcore::Config::default())
        }
    }
}

/// Reload only: `Ok(None)` = no file (caller should apply defaults, same as
/// startup); `Ok(Some(..))` = parsed; `Err(msg)` = the file exists but is
/// invalid TOML/schema — the caller must NOT clobber the live session on
/// error, just surface `msg` back over IPC.
pub fn try_load() -> Result<Option<(Keymap, zoomcore::Config)>, String> {
    let path = config_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("reading {}: {err}", path.display())),
    };
    let raw: RawConfig =
        toml::from_str(&text).map_err(|err| format!("parsing {}: {err}", path.display()))?;
    let keymap = Keymap::from_defaults_with_overrides(&raw.keymap);
    let geometry = merge_geometry(raw.geometry);
    Ok(Some((keymap, geometry)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_path_uses_xdg_config_home_when_set() {
        std::env::set_var("XDG_CONFIG_HOME", "/tmp/zoomwm-test-xdg");
        assert_eq!(
            config_path(),
            PathBuf::from("/tmp/zoomwm-test-xdg/zoomwm/config.toml")
        );
        std::env::remove_var("XDG_CONFIG_HOME");
    }

    #[test]
    fn merge_geometry_falls_back_to_defaults_for_missing_fields() {
        let d = zoomcore::Config::default();
        let merged = merge_geometry(RawGeometry::default());
        assert_eq!(merged, d);
    }

    #[test]
    fn merge_geometry_applies_present_overrides_only() {
        let merged = merge_geometry(RawGeometry {
            k_step: Some(0.9),
            ..RawGeometry::default()
        });
        let d = zoomcore::Config::default();
        assert_eq!(merged.k_step, 0.9);
        assert_eq!(merged.look_frac, d.look_frac);
    }
}
