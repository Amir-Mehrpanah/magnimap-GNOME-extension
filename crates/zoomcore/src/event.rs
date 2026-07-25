use serde::{Deserialize, Serialize};

use crate::dir::{Dir, Edge};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Event {
    ZoomIn,
    ZoomOut,
    ZoomPreset(usize),
    ZoomSet(f64),
    /// `bool` = pressed (true) / released (false).
    Look(Dir, bool),
    ToggleMinimap,
    SnapMinimap(Edge),
    MinimapBigger,
    MinimapSmaller,
    ToggleExtend,
    SetSensitivity(f64),
    PointerAbs([f64; 2]),
    PointerRel([f64; 2]),
    /// The caller must update `Config.output` before calling `step` with
    /// this event; `step` itself only re-clamps against the already-updated
    /// `cfg` (see `step.rs` doc-comment for the full rationale).
    OutputResized([f64; 2]),
}
