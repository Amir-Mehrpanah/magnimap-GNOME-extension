//! Default hotkeys (magnifier-compositor-plan.md §5) plus a user-editable
//! keymap. `Action` mirrors `zoomcore::Event` minus the pointer variants
//! (pointer input isn't hotkey-driven); `press_event`/`release_event` map an
//! `Action` onto the concrete `Event` `step` expects.

use std::collections::{BTreeMap, HashMap};

use smithay::input::keyboard::{xkb, Keysym, ModifiersState};
use zoomcore::{Dir, Edge, Event};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    ZoomIn,
    ZoomOut,
    ZoomPreset(usize),
    ToggleMinimap,
    SnapMinimap(Edge),
    MinimapBigger,
    MinimapSmaller,
    ToggleExtend,
    Look(Dir),
}

impl Action {
    pub fn press_event(self) -> Event {
        match self {
            Action::ZoomIn => Event::ZoomIn,
            Action::ZoomOut => Event::ZoomOut,
            Action::ZoomPreset(i) => Event::ZoomPreset(i),
            Action::ToggleMinimap => Event::ToggleMinimap,
            Action::SnapMinimap(edge) => Event::SnapMinimap(edge),
            Action::MinimapBigger => Event::MinimapBigger,
            Action::MinimapSmaller => Event::MinimapSmaller,
            Action::ToggleExtend => Event::ToggleExtend,
            Action::Look(dir) => Event::Look(dir, true),
        }
    }

    /// `None` for one-shot actions — their key release has no event of its
    /// own, it just stops being intercepted (see `input.rs`).
    pub fn release_event(self) -> Option<Event> {
        match self {
            Action::Look(dir) => Some(Event::Look(dir, false)),
            _ => None,
        }
    }
}

/// An exact-match binding: `caps_lock`/`num_lock`/etc. are deliberately
/// excluded so toggling them can never break a binding, and matching is
/// exact (not "at least these modifiers") so e.g. `Ctrl+Super+Alt+=` does
/// not also fire `Super+Alt+=`'s action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct BindingKey {
    logo: bool,
    alt: bool,
    ctrl: bool,
    shift: bool,
    keysym: u32,
}

impl BindingKey {
    fn from_mods(mods: &ModifiersState, sym: Keysym) -> Self {
        BindingKey {
            logo: mods.logo,
            alt: mods.alt,
            ctrl: mods.ctrl,
            shift: mods.shift,
            keysym: sym.raw(),
        }
    }
}

/// Single-character tokens (`"="`, `"-"`, `"1"`, ...) map straight through
/// Latin-1/ASCII via `utf32_to_keysym`; named keys (`"Up"`, `"bracketleft"`)
/// go through `keysym_from_name`.
fn parse_key_token(tok: &str) -> Option<Keysym> {
    let mut chars = tok.chars();
    let sym = match (chars.next(), chars.next()) {
        (Some(c), None) => xkb::utf32_to_keysym(c as u32),
        _ => xkb::keysym_from_name(tok, xkb::KEYSYM_CASE_INSENSITIVE),
    };
    (sym.raw() != xkb::keysyms::KEY_NoSymbol).then_some(sym)
}

fn parse_binding(s: &str) -> Option<BindingKey> {
    let mut b = BindingKey {
        logo: false,
        alt: false,
        ctrl: false,
        shift: false,
        keysym: 0,
    };
    let mut have_key = false;
    for tok in s.split('+') {
        match tok.to_ascii_lowercase().as_str() {
            "super" | "logo" | "win" => b.logo = true,
            "alt" => b.alt = true,
            "ctrl" | "control" => b.ctrl = true,
            "shift" => b.shift = true,
            _ => {
                b.keysym = parse_key_token(tok)?.raw();
                have_key = true;
            }
        }
    }
    have_key.then_some(b)
}

pub struct Keymap {
    bindings: HashMap<BindingKey, Action>,
    /// action name -> binding string, in the config file's own syntax —
    /// what `Response::Config`/the settings GUI round-trips.
    names: BTreeMap<String, String>,
}

impl Keymap {
    pub fn lookup(&self, mods: &ModifiersState, sym: Keysym) -> Option<Action> {
        self.bindings
            .get(&BindingKey::from_mods(mods, sym))
            .copied()
    }

    pub fn as_string_map(&self) -> BTreeMap<String, String> {
        self.names.clone()
    }

    /// Builds from `(action_name, binding_string, action)` triples, skipping
    /// (and logging) any binding string that fails to parse — a single bad
    /// entry in a hand-edited config file shouldn't take down the whole
    /// keymap.
    fn from_entries<'a>(entries: impl IntoIterator<Item = (&'a str, &'a str, Action)>) -> Self {
        let mut bindings = HashMap::new();
        let mut names = BTreeMap::new();
        for (name, binding_str, action) in entries {
            match parse_binding(binding_str) {
                Some(key) => {
                    bindings.insert(key, action);
                    names.insert(name.to_string(), binding_str.to_string());
                }
                None => {
                    tracing::warn!(name, binding_str, "failed to parse keybinding, skipping");
                }
            }
        }
        Keymap { bindings, names }
    }

    /// The default table, with any `(action_name -> binding_string)`
    /// entries in `overrides` replacing the corresponding default.
    /// Unrecognized names in `overrides` are ignored (logged) rather than
    /// erroring the whole load — see `config.rs`'s error-handling policy.
    pub fn from_defaults_with_overrides(overrides: &BTreeMap<String, String>) -> Self {
        let mut table: Vec<(&str, &str, Action)> =
            DEFAULTS.iter().map(|(n, b, a)| (*n, *b, *a)).collect();
        for (name, binding) in overrides {
            match table.iter_mut().find(|(n, _, _)| n == name) {
                Some(entry) => entry.1 = binding.as_str(),
                None => tracing::warn!(name, "unknown keybinding action in config file, ignoring"),
            }
        }
        Keymap::from_entries(table)
    }
}

impl Default for Keymap {
    fn default() -> Self {
        Keymap::from_entries(DEFAULTS.iter().map(|(n, b, a)| (*n, *b, *a)))
    }
}

const DEFAULTS: &[(&str, &str, Action)] = &[
    ("zoom_in", "Super+Alt+=", Action::ZoomIn),
    ("zoom_out", "Super+Alt+-", Action::ZoomOut),
    ("zoom_preset_1", "Super+Alt+1", Action::ZoomPreset(0)),
    ("zoom_preset_2", "Super+Alt+2", Action::ZoomPreset(1)),
    ("zoom_preset_3", "Super+Alt+3", Action::ZoomPreset(2)),
    ("zoom_preset_4", "Super+Alt+4", Action::ZoomPreset(3)),
    ("zoom_preset_5", "Super+Alt+5", Action::ZoomPreset(4)),
    ("toggle_minimap", "Super+Alt+M", Action::ToggleMinimap),
    (
        "snap_minimap_left",
        "Super+Alt+H",
        Action::SnapMinimap(Edge::Left),
    ),
    (
        "snap_minimap_bottom",
        "Super+Alt+J",
        Action::SnapMinimap(Edge::Bottom),
    ),
    (
        "snap_minimap_top",
        "Super+Alt+K",
        Action::SnapMinimap(Edge::Top),
    ),
    (
        "snap_minimap_right",
        "Super+Alt+L",
        Action::SnapMinimap(Edge::Right),
    ),
    ("minimap_smaller", "Super+Alt+[", Action::MinimapSmaller),
    ("minimap_bigger", "Super+Alt+]", Action::MinimapBigger),
    ("toggle_extend", "Super+Alt+E", Action::ToggleExtend),
    ("look_up", "Super+Alt+Up", Action::Look(Dir::Up)),
    ("look_down", "Super+Alt+Down", Action::Look(Dir::Down)),
    ("look_left", "Super+Alt+Left", Action::Look(Dir::Left)),
    ("look_right", "Super+Alt+Right", Action::Look(Dir::Right)),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn no_mods() -> ModifiersState {
        ModifiersState::default()
    }

    fn super_alt() -> ModifiersState {
        ModifiersState {
            logo: true,
            alt: true,
            ..ModifiersState::default()
        }
    }

    #[test]
    fn every_default_binding_parses() {
        for (name, binding, _) in DEFAULTS {
            assert!(
                parse_binding(binding).is_some(),
                "{name}: {binding} failed to parse"
            );
        }
    }

    #[test]
    fn default_keymap_has_every_action() {
        let km = Keymap::default();
        assert_eq!(km.names.len(), DEFAULTS.len());
    }

    #[test]
    fn lookup_matches_exact_modifiers() {
        let km = Keymap::default();
        let sym = xkb::utf32_to_keysym('=' as u32);
        assert_eq!(km.lookup(&super_alt(), sym), Some(Action::ZoomIn));
        // Extra modifier (Ctrl) must NOT also match - exact match only.
        let ctrl_super_alt = ModifiersState {
            ctrl: true,
            ..super_alt()
        };
        assert_eq!(km.lookup(&ctrl_super_alt, sym), None);
        assert_eq!(km.lookup(&no_mods(), sym), None);
    }

    #[test]
    fn case_insensitive_named_key() {
        assert_eq!(parse_binding("Super+Alt+up"), parse_binding("Super+Alt+Up"));
    }

    #[test]
    fn unknown_key_name_fails_to_parse() {
        assert!(parse_binding("Super+Alt+NotAKey").is_none());
    }

    #[test]
    fn override_replaces_only_named_action() {
        let mut overrides = BTreeMap::new();
        // Single-char tokens go through `utf32_to_keysym`, which is
        // case-sensitive (unlike named-key tokens) — the override string and
        // the looked-up keysym must agree in case.
        overrides.insert("zoom_in".to_string(), "Super+Alt+z".to_string());
        let km = Keymap::from_defaults_with_overrides(&overrides);
        let z = xkb::utf32_to_keysym('z' as u32);
        let equals = xkb::utf32_to_keysym('=' as u32);
        assert_eq!(km.lookup(&super_alt(), z), Some(Action::ZoomIn));
        assert_eq!(km.lookup(&super_alt(), equals), None);
        // Untouched actions still work.
        assert_eq!(
            km.lookup(&super_alt(), xkb::utf32_to_keysym('-' as u32)),
            Some(Action::ZoomOut)
        );
    }
}
