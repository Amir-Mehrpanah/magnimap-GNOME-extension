use enumset::EnumSet;
use serde::{Deserialize, Serialize};

use crate::dir::{Dir, Edge};

/// Deliberate deviation from the spec's literal `Option<Minimap>` sketch:
/// `enabled` is a plain bool alongside persistent `snap`/`frac`, so that
/// disabling the minimap does not discard its placement/size. This makes
/// `ToggleMinimap` an exact involution for every state (matching how
/// `ToggleExtend` already behaves), rather than one that forgets
/// customization across a disable/enable cycle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Minimap {
    pub enabled: bool,
    pub snap: Edge,
    pub frac: f64,
}

impl Default for Minimap {
    fn default() -> Self {
        Minimap {
            enabled: false,
            snap: Edge::Right,
            frac: 0.2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub k: f64,
    pub center: [f64; 2],
    /// Derived from `held_looks` on every `step` call; never accumulated.
    pub look: [f64; 2],
    pub held_looks: EnumSet<Dir>,
    /// `s` in the spec, in `[0, 1]`.
    pub sensitivity: f64,
    pub minimap: Minimap,
    pub extend: bool,
    pub pointer: [f64; 2],
}

impl Default for State {
    fn default() -> Self {
        State {
            k: 1.0,
            center: [960.0, 540.0],
            look: [0.0, 0.0],
            held_looks: EnumSet::empty(),
            sensitivity: 1.0,
            minimap: Minimap::default(),
            extend: false,
            pointer: [960.0, 540.0],
        }
    }
}
