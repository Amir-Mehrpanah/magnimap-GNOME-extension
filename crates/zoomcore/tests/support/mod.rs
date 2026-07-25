//! Shared proptest generators for the Layer 1 invariant suite. Not a test
//! binary itself (included via `mod support;` from `invariants.rs`).

use proptest::collection::vec;
use proptest::prelude::*;
use zoomcore::{Config, Dir, Edge, Event, Minimap, State};

pub fn arb_config() -> impl Strategy<Value = Config> {
    (
        (64.0f64..4000.0, 64.0f64..4000.0),
        0.05f64..0.9,
        0.5f64..0.95,
        0.0f64..1.0,
        (0.02f64..0.3, 0.01f64..0.1),
    )
        .prop_flat_map(|(output, k_min, k_step, look_frac, (mm_min, mm_step))| {
            let k_max = k_min + 0.001..=1.0;
            let mm_max = mm_min + 0.01..=0.4;
            (
                Just(output),
                Just(k_min),
                k_max,
                Just(k_step),
                Just(look_frac),
                Just(mm_min),
                mm_max,
                Just(mm_step),
                vec(0.05f64..1.0, 0..6),
            )
        })
        .prop_map(
            |(output, k_min, k_max, k_step, look_frac, mm_min, mm_max, mm_step, mut presets)| {
                presets.retain(|k| *k >= k_min && *k <= k_max);
                presets.sort_by(|a, b| b.partial_cmp(a).unwrap());
                Config {
                    output: [output.0, output.1],
                    presets,
                    k_step,
                    k_bounds: (k_min, k_max),
                    look_frac,
                    minimap_frac_bounds: (mm_min, mm_max),
                    minimap_frac_step: mm_step,
                }
            },
        )
}

/// A `State` that already satisfies I1 (and I1b) for `cfg`: `k` at its upper
/// bound, `extend` off, `center`/`pointer` at the middle of the (unextended)
/// admissible set, `minimap.frac` inside `cfg.minimap_frac_bounds`.
///
/// `Minimap::default()`'s hardcoded `frac: 0.2` is only valid for a `cfg`
/// whose `minimap_frac_bounds` happens to contain `0.2` — `arb_config()`
/// generates bounds anywhere in `[0.02, 0.4]`, so a naively-defaulted state
/// is frequently already out-of-bounds for its own `cfg` before any event
/// fires. `step`'s universal tail (I1b) then reclamps it on the very first
/// call, which broke `ToggleMinimap`/`ToggleExtend` involution tests that
/// compare against the original, never-reclamped `frac` — the same class of
/// bug as `center` needing to be built from `admissible(cfg, ..)` instead of
/// `State::default()`'s hardcoded value.
pub fn arb_state0(cfg: Config) -> impl Strategy<Value = State> {
    Just(cfg).prop_map(|cfg| {
        let k = cfg.k_bounds.1;
        let he = [k * cfg.output[0] / 2.0, k * cfg.output[1] / 2.0];
        let center = [cfg.output[0] / 2.0, cfg.output[1] / 2.0];
        debug_assert!(center[0] >= he[0] && center[0] <= cfg.output[0] - he[0]);
        let frac = Minimap::default()
            .frac
            .clamp(cfg.minimap_frac_bounds.0, cfg.minimap_frac_bounds.1);
        State {
            k,
            center,
            look: [0.0, 0.0],
            held_looks: enumset::EnumSet::empty(),
            sensitivity: 1.0,
            minimap: Minimap {
                frac,
                ..Minimap::default()
            },
            extend: false,
            pointer: center,
        }
    })
}

fn arb_dir() -> impl Strategy<Value = Dir> {
    prop_oneof![
        Just(Dir::Left),
        Just(Dir::Right),
        Just(Dir::Up),
        Just(Dir::Down),
    ]
}

fn arb_edge() -> impl Strategy<Value = Edge> {
    prop_oneof![
        Just(Edge::Left),
        Just(Edge::Right),
        Just(Edge::Top),
        Just(Edge::Bottom),
    ]
}

fn arb_wide_point() -> impl Strategy<Value = [f64; 2]> {
    (-6000.0f64..8000.0, -6000.0f64..8000.0).prop_map(|(x, y)| [x, y])
}

fn arb_finite_or_weird() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -2.0f64..2.0,
        1 => Just(f64::NAN),
        1 => Just(f64::INFINITY),
        1 => Just(f64::NEG_INFINITY),
    ]
}

/// Weighted event generator, biased toward repeated zoom near the bound and
/// unpaired look presses, to exercise edge states.
pub fn arb_event() -> impl Strategy<Value = Event> {
    prop_oneof![
        3 => Just(Event::ZoomIn),
        3 => Just(Event::ZoomOut),
        1 => (0usize..8).prop_map(Event::ZoomPreset),
        1 => arb_finite_or_weird().prop_map(Event::ZoomSet),
        3 => (arb_dir(), any::<bool>()).prop_map(|(d, p)| Event::Look(d, p)),
        1 => Just(Event::ToggleMinimap),
        1 => arb_edge().prop_map(Event::SnapMinimap),
        1 => Just(Event::MinimapBigger),
        1 => Just(Event::MinimapSmaller),
        1 => Just(Event::ToggleExtend),
        1 => arb_finite_or_weird().prop_map(Event::SetSensitivity),
        4 => arb_wide_point().prop_map(Event::PointerAbs),
        4 => arb_wide_point().prop_map(Event::PointerRel),
        1 => (64.0f64..4000.0, 64.0f64..4000.0).prop_map(|(w, h)| Event::OutputResized([w, h])),
    ]
}

/// Same as `arb_event`, excluding `PointerAbs`/`PointerRel` — used by tests
/// that need to reason about `center` without pointer motion interfering.
pub fn arb_event_no_pointer() -> impl Strategy<Value = Event> {
    prop_oneof![
        3 => Just(Event::ZoomIn),
        3 => Just(Event::ZoomOut),
        1 => (0usize..8).prop_map(Event::ZoomPreset),
        1 => arb_finite_or_weird().prop_map(Event::ZoomSet),
        3 => (arb_dir(), any::<bool>()).prop_map(|(d, p)| Event::Look(d, p)),
        1 => Just(Event::ToggleMinimap),
        1 => arb_edge().prop_map(Event::SnapMinimap),
        1 => Just(Event::MinimapBigger),
        1 => Just(Event::MinimapSmaller),
        1 => arb_finite_or_weird().prop_map(Event::SetSensitivity),
    ]
}

pub fn fold(cfg: &Config, st0: State, events: &[Event]) -> State {
    events
        .iter()
        .fold(st0, |st, &ev| zoomcore::step(cfg, &st, ev))
}
