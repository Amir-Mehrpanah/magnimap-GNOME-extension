use alloc::vec::Vec;

use crate::config::Config;
use crate::derive::{admissible, dead_zone, domain, half_extent};
use crate::event::Event;
use crate::geom::{add, clamp_point, sub};
use crate::state::State;

/// The only mutator. Total, deterministic, no I/O, never panics.
///
/// Ends with three universal post-passes applied regardless of which event
/// fired: `look` is always freshly derived from `held_looks` (never
/// accumulated), then `pointer` and `center` are re-clamped into the
/// (possibly just-changed) `domain`/`admissible` sets. Events that don't
/// touch `k`/`extend` leave those sets unchanged, so the reclamp is a bit-
/// identical no-op on an already-invariant state — this is what makes I1,
/// I4, and the ToggleMinimap/ToggleExtend involutions hold by construction
/// rather than by per-event special-casing.
pub fn step(cfg: &Config, st: &State, ev: Event) -> State {
    let mut next = st.clone();

    match ev {
        Event::ZoomIn => {
            next.k = (st.k * cfg.k_step).clamp(cfg.k_bounds.0, cfg.k_bounds.1);
        }
        Event::ZoomOut => {
            next.k = (st.k / cfg.k_step).clamp(cfg.k_bounds.0, cfg.k_bounds.1);
        }
        Event::ZoomPreset(i) => {
            // Out-of-range index leaves k unchanged: step must stay total (I8).
            if let Some(&k) = cfg.presets.get(i) {
                next.k = k.clamp(cfg.k_bounds.0, cfg.k_bounds.1);
            }
        }
        Event::ZoomSet(v) => {
            // Non-finite input leaves k unchanged: defensive against NaN/inf.
            if v.is_finite() {
                next.k = v.clamp(cfg.k_bounds.0, cfg.k_bounds.1);
            }
        }
        Event::Look(dir, pressed) => {
            // Only held_looks changes here; center is never written directly
            // by a look press/release. This is why I4's round-trip holds.
            if pressed {
                next.held_looks.insert(dir);
            } else {
                next.held_looks.remove(dir);
            }
        }
        Event::ToggleMinimap => {
            next.minimap.enabled = !st.minimap.enabled;
        }
        Event::SnapMinimap(edge) => {
            next.minimap.snap = edge;
        }
        Event::MinimapBigger => {
            next.minimap.frac = (st.minimap.frac + cfg.minimap_frac_step)
                .clamp(cfg.minimap_frac_bounds.0, cfg.minimap_frac_bounds.1);
        }
        Event::MinimapSmaller => {
            next.minimap.frac = (st.minimap.frac - cfg.minimap_frac_step)
                .clamp(cfg.minimap_frac_bounds.0, cfg.minimap_frac_bounds.1);
        }
        Event::ToggleExtend => {
            next.extend = !st.extend;
        }
        Event::SetSensitivity(v) => {
            if v.is_finite() {
                next.sensitivity = v.clamp(0.0, 1.0);
            }
        }
        Event::PointerAbs(p) => apply_pointer(cfg, st, &mut next, p),
        Event::PointerRel(d) => apply_pointer(cfg, st, &mut next, add(st.pointer, d)),
        Event::OutputResized(_) => {
            // Config.output is immutable input to step, not part of State.
            // The caller (zoomwm) updates its own Config.output before
            // calling step again; this event's only effect here is to fall
            // through to the universal reclamp below, evaluated against the
            // already-updated cfg.
        }
    }

    next.look = recompute_look(cfg, &next);
    next.pointer = clamp_point(next.pointer, domain(cfg, &next));
    next.center = clamp_point(next.center, admissible(cfg, &next));
    // I1b: k and minimap.frac always sit inside cfg's current bounds, even
    // when `cfg` itself just changed underneath them (e.g. a live config
    // reload that shrinks k_bounds/minimap_frac_bounds below a currently
    // active value) — not just when their own event arm fires. Without this,
    // a reload could leave `k`/`frac` silently out of bounds until the next
    // Zoom*/Minimap* event happens to touch them.
    next.k = next.k.clamp(cfg.k_bounds.0, cfg.k_bounds.1);
    next.minimap.frac = next
        .minimap
        .frac
        .clamp(cfg.minimap_frac_bounds.0, cfg.minimap_frac_bounds.1);

    next
}

/// Force-releases every currently held look direction — equivalent to
/// synthesizing `Event::Look(dir, false)` for each `dir` in `held_looks`.
/// Used by the compositor when a physical key-up cannot be trusted to
/// arrive (keyboard focus change, VT switch) so `held_looks` never leaks —
/// see magnifier-compositor-plan.md §5's key-leak note.
pub fn release_all_looks(cfg: &Config, st: &State) -> State {
    let held: Vec<crate::dir::Dir> = st.held_looks.iter().collect();
    held.into_iter().fold(st.clone(), |acc, dir| {
        step(cfg, &acc, Event::Look(dir, false))
    })
}

fn recompute_look(cfg: &Config, st: &State) -> [f64; 2] {
    let he = half_extent(cfg, st);
    let mut dir_sum = [0.0, 0.0];
    for dir in st.held_looks.iter() {
        let u = dir.unit();
        dir_sum[0] += u[0];
        dir_sum[1] += u[1];
    }
    [
        cfg.look_frac * he[0] * dir_sum[0],
        cfg.look_frac * he[1] * dir_sum[1],
    ]
}

/// `c <- pi_C(c + m - pi_{D(c)}(m))`, using the *old* (pre-event) center for
/// `D(c)`.
fn apply_pointer(cfg: &Config, st: &State, next: &mut State, p: [f64; 2]) {
    let m = clamp_point(p, domain(cfg, st));
    let clamped_m = clamp_point(m, dead_zone(cfg, st));
    next.pointer = m;
    next.center = clamp_point(add(st.center, sub(m, clamped_m)), admissible(cfg, st));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dir::Dir;

    fn cfg() -> Config {
        Config {
            output: [1000.0, 800.0],
            ..Config::default()
        }
    }

    /// A state that already satisfies I1 for `cfg` — `State::default()`'s
    /// hardcoded center is only valid for its own default output, so any
    /// test using a different `cfg` must start here instead.
    fn valid_state(cfg: &Config) -> State {
        let st = State::default();
        let center = admissible(cfg, &st).min;
        State {
            center,
            pointer: center,
            ..st
        }
    }

    #[test]
    fn zoom_in_decreases_k_until_floor_then_is_identity() {
        let cfg = cfg();
        let mut st = State {
            k: cfg.k_bounds.1,
            ..State::default()
        };
        st.center = admissible(&cfg, &st).min;
        let mut prev_k = st.k;
        loop {
            let next = step(&cfg, &st, Event::ZoomIn);
            if next.k == prev_k {
                // At the floor: one more ZoomIn must be a full identity.
                assert_eq!(step(&cfg, &next, Event::ZoomIn), next);
                break;
            }
            assert!(next.k < prev_k);
            prev_k = next.k;
            st = next;
        }
    }

    #[test]
    fn zoom_preset_out_of_range_is_noop_on_k() {
        let cfg = cfg();
        let st = valid_state(&cfg);
        let next = step(&cfg, &st, Event::ZoomPreset(999));
        assert_eq!(next.k, st.k);
    }

    #[test]
    fn zoom_set_nan_is_noop_on_k() {
        let cfg = cfg();
        let st = valid_state(&cfg);
        let next = step(&cfg, &st, Event::ZoomSet(f64::NAN));
        assert_eq!(next.k, st.k);
    }

    #[test]
    fn look_round_trip_is_identity() {
        let cfg = cfg();
        let st = valid_state(&cfg);
        let pressed = step(&cfg, &st, Event::Look(Dir::Left, true));
        let released = step(&cfg, &pressed, Event::Look(Dir::Left, false));
        assert_eq!(released, st);
    }

    #[test]
    fn two_looks_compose_additively() {
        let cfg = cfg();
        let st = valid_state(&cfg);
        let both = step(
            &cfg,
            &step(&cfg, &st, Event::Look(Dir::Left, true)),
            Event::Look(Dir::Up, true),
        );
        let he = half_extent(&cfg, &both);
        let expected = [
            cfg.look_frac * he[0] * (Dir::Left.unit()[0] + Dir::Up.unit()[0]),
            cfg.look_frac * he[1] * (Dir::Left.unit()[1] + Dir::Up.unit()[1]),
        ];
        assert_eq!(both.look, expected);
    }

    #[test]
    fn toggle_minimap_twice_is_identity() {
        let cfg = cfg();
        let st = valid_state(&cfg);
        let twice = step(
            &cfg,
            &step(&cfg, &st, Event::ToggleMinimap),
            Event::ToggleMinimap,
        );
        assert_eq!(twice, st);
    }

    #[test]
    fn toggle_extend_twice_is_identity() {
        let cfg = cfg();
        let st = valid_state(&cfg);
        let twice = step(
            &cfg,
            &step(&cfg, &st, Event::ToggleExtend),
            Event::ToggleExtend,
        );
        assert_eq!(twice, st);
    }

    #[test]
    fn pointer_inside_dead_zone_leaves_center_unchanged() {
        let cfg = cfg();
        let mut st = State::default();
        st.center = admissible(&cfg, &st).min;
        // sensitivity 1.0 by default => dead zone is just the center point.
        let next = step(&cfg, &st, Event::PointerAbs(st.center));
        assert_eq!(next.center, st.center);
    }
}
