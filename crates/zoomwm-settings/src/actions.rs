//! Display metadata for each bindable action. The action *names* (the
//! string keys) must match `crates/zoomwm/src/keymap.rs`'s `DEFAULTS`
//! table exactly — they're the wire-level identity shared over IPC and in
//! `config.toml`'s `[keymap]` section. Only the human-readable titles/group
//! labels below are this crate's own concern.

pub struct ActionInfo {
    pub name: &'static str,
    pub title: &'static str,
    pub group: &'static str,
}

pub const GROUPS: &[&str] = &["Zoom", "Minimap", "Look Around", "Other"];

pub const ACTIONS: &[ActionInfo] = &[
    ActionInfo {
        name: "zoom_in",
        title: "Zoom In",
        group: "Zoom",
    },
    ActionInfo {
        name: "zoom_out",
        title: "Zoom Out",
        group: "Zoom",
    },
    ActionInfo {
        name: "zoom_preset_1",
        title: "Zoom Preset 1",
        group: "Zoom",
    },
    ActionInfo {
        name: "zoom_preset_2",
        title: "Zoom Preset 2",
        group: "Zoom",
    },
    ActionInfo {
        name: "zoom_preset_3",
        title: "Zoom Preset 3",
        group: "Zoom",
    },
    ActionInfo {
        name: "zoom_preset_4",
        title: "Zoom Preset 4",
        group: "Zoom",
    },
    ActionInfo {
        name: "zoom_preset_5",
        title: "Zoom Preset 5",
        group: "Zoom",
    },
    ActionInfo {
        name: "toggle_minimap",
        title: "Toggle Minimap",
        group: "Minimap",
    },
    ActionInfo {
        name: "snap_minimap_left",
        title: "Snap Minimap Left",
        group: "Minimap",
    },
    ActionInfo {
        name: "snap_minimap_bottom",
        title: "Snap Minimap Bottom",
        group: "Minimap",
    },
    ActionInfo {
        name: "snap_minimap_top",
        title: "Snap Minimap Top",
        group: "Minimap",
    },
    ActionInfo {
        name: "snap_minimap_right",
        title: "Snap Minimap Right",
        group: "Minimap",
    },
    ActionInfo {
        name: "minimap_smaller",
        title: "Shrink Minimap",
        group: "Minimap",
    },
    ActionInfo {
        name: "minimap_bigger",
        title: "Grow Minimap",
        group: "Minimap",
    },
    ActionInfo {
        name: "toggle_extend",
        title: "Toggle Extend",
        group: "Other",
    },
    ActionInfo {
        name: "look_up",
        title: "Look Up",
        group: "Look Around",
    },
    ActionInfo {
        name: "look_down",
        title: "Look Down",
        group: "Look Around",
    },
    ActionInfo {
        name: "look_left",
        title: "Look Left",
        group: "Look Around",
    },
    ActionInfo {
        name: "look_right",
        title: "Look Right",
        group: "Look Around",
    },
];
