//! Layer 1 property tests (magnifier-compositor-plan.md §7). A random
//! `Config` and a random `Vec<Event>`, folded through `step`, asserting the
//! invariants in §1.1 hold after every step (I1/I2) or across a targeted
//! scenario (the rest). No panic anywhere in this suite across all
//! generated cases is itself the I8 check ("every hotkey is a total
//! function") — proptest surfaces a panic as a failing case, so there is no
//! separate assertion for it.

mod support;

use proptest::prelude::*;

use support::{arb_config, arb_event, arb_event_no_pointer, arb_state0, fold};
use zoomcore::{admissible, dead_zone, domain, half_extent, plan, viewport, Event, State};

const MAX_WALK: usize = 200;

fn approx_eq(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * a.abs().max(b.abs()).max(1.0)
}

/// `v.min >= d.min && v.max <= d.max`, with a narrow per-component epsilon.
///
/// I1 is stated as an exact closed-set containment in the spec (real-number
/// math), but the implementation reaches the boundary via `cd = clamp(x,
/// [.., w-he])` followed by `cd + he` — and `(w - he) + he` is not always
/// bit-exact equal to `w` in IEEE754 (Sterbenz's lemma doesn't apply for
/// arbitrary `w`/`he` magnitudes here), so a strict `<=` spuriously fails by
/// 1-2 ULPs at the boundary. This mirrors the epsilon already needed for I2
/// and is not a general weakening: it is bounded to `tol * scale`, far
/// tighter than any real geometry bug would produce.
fn subseteq(v: zoomcore::Rect, d: zoomcore::Rect, tol: f64) -> bool {
    let ge = |a: f64, b: f64| a >= b || approx_eq(a, b, tol);
    let le = |a: f64, b: f64| a <= b || approx_eq(a, b, tol);
    ge(v.min[0], d.min[0])
        && ge(v.min[1], d.min[1])
        && le(v.max[0], d.max[0])
        && le(v.max[1], d.max[1])
}

fn scenario() -> impl Strategy<Value = (zoomcore::Config, State, Vec<Event>)> {
    arb_config().prop_flat_map(|cfg| {
        let st0 = arb_state0(cfg.clone());
        let events = proptest::collection::vec(arb_event(), 0..MAX_WALK);
        (Just(cfg), st0, events)
    })
}

proptest! {
    /// I1: the viewport stays inside the domain after every single step of
    /// an arbitrary walk, not just at the end.
    #[test]
    fn i1_viewport_subseteq_domain_after_every_step((cfg, st0, events) in scenario()) {
        let mut st = st0;
        for ev in events {
            st = zoomcore::step(&cfg, &st, ev);
            let v = viewport(&cfg, &st);
            let d = domain(&cfg, &st);
            prop_assert!(subseteq(v, d, 1e-9), "v={:?} d={:?}", v, d);
        }
    }

    /// I2 (area/aspect half): the viewport's size always equals `k * output`.
    /// This involves an add-then-subtract round trip through the
    /// look-shifted, clamped center, so — as documented in the plan — this
    /// is the one place a narrow relative epsilon is used instead of exact
    /// equality; it is not a general weakening of the other invariants.
    #[test]
    fn i2_viewport_size_matches_k_times_output_after_every_step((cfg, st0, events) in scenario()) {
        let mut st = st0;
        for ev in events {
            st = zoomcore::step(&cfg, &st, ev);
            let v = viewport(&cfg, &st);
            prop_assert!(approx_eq(v.width(), st.k * cfg.output[0], 1e-9));
            prop_assert!(approx_eq(v.height(), st.k * cfg.output[1], 1e-9));
        }
    }

    /// I3: a pointer landing inside the dead zone leaves `center` bit-for-bit
    /// unchanged. `p` is sampled from inside `dead_zone(cfg, &st)`, which is
    /// always a subset of `domain(cfg, &st)` given `center` already
    /// satisfies `admissible` — see `derive.rs`'s doc-comments for why.
    #[test]
    fn i3_pointer_inside_dead_zone_is_idempotent(
        (cfg, st0, events) in arb_config().prop_flat_map(|cfg| {
            let st0 = arb_state0(cfg.clone());
            let events = proptest::collection::vec(arb_event_no_pointer(), 0..50);
            (Just(cfg), st0, events)
        }),
        (tx, ty) in (0.0f64..=1.0, 0.0f64..=1.0),
    ) {
        let st = fold(&cfg, st0, &events);
        let dz = dead_zone(&cfg, &st);
        let p = [
            dz.min[0] + tx * (dz.max[0] - dz.min[0]),
            dz.min[1] + ty * (dz.max[1] - dz.min[1]),
        ];
        let next = zoomcore::step(&cfg, &st, Event::PointerAbs(p));
        prop_assert_eq!(next.center, st.center);
    }

    /// I4: `Look(d, true)` immediately followed by `Look(d, false)` is an
    /// exact round trip, provided `d` was not already held (if it was, the
    /// release would wrongly clear a pre-existing hold — that's outside
    /// I4's scope, not a counterexample to it).
    ///
    /// The precondition is checked with a plain early return rather than
    /// `prop_assume!`: long walks (up to 200 events, weighted toward look
    /// presses) make "some direction already held" common enough that
    /// `prop_assume!`'s reject-budget (a fixed 1024 regardless of case
    /// count) gets exhausted under higher `PROPTEST_CASES` settings. An
    /// early return skips the case for free instead of spending budget.
    #[test]
    fn i4_look_press_release_round_trip(
        (cfg, st0, events) in scenario(),
        dir in prop_oneof![
            Just(zoomcore::Dir::Left), Just(zoomcore::Dir::Right),
            Just(zoomcore::Dir::Up), Just(zoomcore::Dir::Down),
        ],
    ) {
        let st = fold(&cfg, st0, &events);
        if st.held_looks.contains(dir) {
            return Ok(());
        }
        let pressed = zoomcore::step(&cfg, &st, Event::Look(dir, true));
        let released = zoomcore::step(&cfg, &pressed, Event::Look(dir, false));
        prop_assert_eq!(released, st);
    }

    /// I9: two distinct, not-yet-held look directions compose additively.
    ///
    /// `st` (after an arbitrary walk) may already have *other* directions
    /// held — e.g. a `Look(Right, true)` with no matching release earlier in
    /// the walk — and those keep contributing to `look` too. So "expected"
    /// is computed by summing over `both.held_looks` (the real post-press
    /// held set, which is guaranteed to contain d1/d2 plus whatever was
    /// already held), not just over `d1`/`d2` in isolation — otherwise a
    /// pre-existing held direction that happens to cancel with `d1`/`d2` in
    /// one axis (e.g. `Right` canceling a freshly-pressed `Left`) would
    /// produce a spurious mismatch against a test formula that ignored it.
    #[test]
    fn i9_two_looks_compose_additively(
        (cfg, st0, events) in scenario(),
        (d1, d2) in (
            prop_oneof![Just(zoomcore::Dir::Left), Just(zoomcore::Dir::Right), Just(zoomcore::Dir::Up), Just(zoomcore::Dir::Down)],
            prop_oneof![Just(zoomcore::Dir::Left), Just(zoomcore::Dir::Right), Just(zoomcore::Dir::Up), Just(zoomcore::Dir::Down)],
        ),
    ) {
        // Early returns rather than `prop_assume!` — see the rationale on
        // `i4_look_press_release_round_trip`.
        if d1 == d2 {
            return Ok(());
        }
        let st = fold(&cfg, st0, &events);
        if st.held_looks.contains(d1) || st.held_looks.contains(d2) {
            return Ok(());
        }
        let both = zoomcore::step(&cfg, &zoomcore::step(&cfg, &st, Event::Look(d1, true)), Event::Look(d2, true));
        prop_assert!(both.held_looks.contains(d1) && both.held_looks.contains(d2));
        let he = half_extent(&cfg, &both);
        let mut sum = [0.0, 0.0];
        for d in both.held_looks.iter() {
            let u = d.unit();
            sum[0] += u[0];
            sum[1] += u[1];
        }
        let expected = [cfg.look_frac * he[0] * sum[0], cfg.look_frac * he[1] * sum[1]];
        prop_assert_eq!(both.look, expected);
    }

    /// `ToggleMinimap` twice is an exact identity for every state — no
    /// exception, unlike `ToggleExtend` (see the `Minimap` deviation in
    /// `state.rs`).
    #[test]
    fn toggle_minimap_twice_is_identity((cfg, st0, events) in scenario()) {
        let st = fold(&cfg, st0, &events);
        let twice = zoomcore::step(&cfg, &zoomcore::step(&cfg, &st, Event::ToggleMinimap), Event::ToggleMinimap);
        prop_assert_eq!(twice, st);
    }

    /// `ToggleExtend` twice, with nothing else interleaved.
    ///
    /// This is *not* a clean identity for every state — only for states that
    /// already have `extend == false` (the `0->1->0` direction: `C` only
    /// grows on the first toggle, so it's a no-op, and the center never left
    /// the small box the second toggle reclamps into). Starting from
    /// `extend == true` (`1->0->1`) the *first* toggle can genuinely move
    /// `center` (into the smaller unextended admissible set) *and*
    /// `pointer` (into the smaller unextended domain), and the second
    /// toggle (widening again) does not undo either. Both directions, both
    /// fields, are captured by one formula: exactly one `pi_C`/`pi_{O'}`
    /// application into the admissible/domain sets of the *opposite* extend
    /// value from `st`'s own.
    #[test]
    fn toggle_extend_twice_is_identity_modulo_one_clamp((cfg, st0, events) in scenario()) {
        let st = fold(&cfg, st0, &events);
        let twice = zoomcore::step(&cfg, &zoomcore::step(&cfg, &st, Event::ToggleExtend), Event::ToggleExtend);

        let opposite = State { extend: !st.extend, ..st.clone() };
        let a = admissible(&cfg, &opposite);
        let d = domain(&cfg, &opposite);
        let expected_center = [
            st.center[0].clamp(a.min[0], a.max[0]),
            st.center[1].clamp(a.min[1], a.max[1]),
        ];
        let expected_pointer = [
            st.pointer[0].clamp(d.min[0], d.max[0]),
            st.pointer[1].clamp(d.min[1], d.max[1]),
        ];
        let expected = State { center: expected_center, pointer: expected_pointer, ..st };
        prop_assert_eq!(twice, expected);
    }

    /// I5: `e: 0->1->(arbitrary non-pointer events)->0` returns every field
    /// to its pre-final-toggle value except `extend` (flips back), `center`
    /// (exactly one `pi_C` application), and `pointer` (exactly one
    /// `pi_{O'}` application — `pointer` is reclamped into `domain` on every
    /// step just like `center` is into `admissible`) — stated as a literal
    /// equation, not a tolerance.
    ///
    /// The interior events include `ToggleExtend` itself (it's part of
    /// `arb_event_no_pointer`), so `mid.extend` at the point of the *final*
    /// toggle isn't necessarily `true` — the clamp targets are therefore the
    /// admissible/domain sets of whatever `mid.extend` is *not*, not a
    /// hardcoded `false` (see the general formula in
    /// `toggle_extend_twice_is_identity_modulo_one_clamp`, which this is a
    /// generalization of).
    #[test]
    fn i5_extend_round_trip_modulo_one_clamp(
        (cfg, st0) in arb_config().prop_flat_map(|cfg| {
            let st0 = arb_state0(cfg.clone());
            (Just(cfg), st0)
        }),
        events in proptest::collection::vec(arb_event_no_pointer(), 0..50),
    ) {
        let extended = zoomcore::step(&cfg, &st0, Event::ToggleExtend);
        let mid = fold(&cfg, extended, &events);
        let back = zoomcore::step(&cfg, &mid, Event::ToggleExtend);

        let opposite = State { extend: !mid.extend, ..mid.clone() };
        let a = admissible(&cfg, &opposite);
        let d = domain(&cfg, &opposite);
        let expected_center = [
            mid.center[0].clamp(a.min[0], a.max[0]),
            mid.center[1].clamp(a.min[1], a.max[1]),
        ];
        let expected_pointer = [
            mid.pointer[0].clamp(d.min[0], d.max[0]),
            mid.pointer[1].clamp(d.min[1], d.max[1]),
        ];
        let expected = State {
            center: expected_center,
            pointer: expected_pointer,
            extend: !mid.extend,
            ..mid
        };
        prop_assert_eq!(back, expected);
    }

    /// Monotonicity: repeated `ZoomIn` strictly decreases `k` until the
    /// floor, then becomes a full-state identity.
    #[test]
    fn zoom_in_monotonic_until_floor_then_identity((cfg, st0) in arb_config().prop_flat_map(|cfg| {
        let st0 = arb_state0(cfg.clone());
        (Just(cfg), st0)
    })) {
        let mut st = st0;
        for _ in 0..500 {
            let next = zoomcore::step(&cfg, &st, Event::ZoomIn);
            if next.k == st.k {
                let again = zoomcore::step(&cfg, &next, Event::ZoomIn);
                prop_assert_eq!(again, next);
                return Ok(());
            }
            prop_assert!(next.k < st.k);
            st = next;
        }
        prop_assert!(false, "ZoomIn never reached the k floor within 500 steps");
    }

    /// Snap: the minimap's `dst_out` (from the public `RenderPlan`) touches
    /// exactly the snapped edge and stays within the output rect.
    #[test]
    fn minimap_snap_touches_exact_edge((cfg, st0) in arb_config().prop_flat_map(|cfg| {
        let st0 = arb_state0(cfg.clone());
        (Just(cfg), st0)
    })) {
        for edge in [zoomcore::Edge::Left, zoomcore::Edge::Right, zoomcore::Edge::Top, zoomcore::Edge::Bottom] {
            let st = State {
                minimap: zoomcore::Minimap { enabled: true, snap: edge, frac: 0.2 },
                ..st0.clone()
            };
            let p = plan(&cfg, &st);
            let dst = p.minimap.expect("minimap enabled").dst_out;
            match edge {
                zoomcore::Edge::Left => prop_assert_eq!(dst.min[0], 0.0),
                zoomcore::Edge::Right => prop_assert_eq!(dst.max[0], cfg.output[0]),
                zoomcore::Edge::Top => prop_assert_eq!(dst.min[1], 0.0),
                zoomcore::Edge::Bottom => prop_assert_eq!(dst.max[1], cfg.output[1]),
            }
            prop_assert!(dst.min[0] >= 0.0 && dst.max[0] <= cfg.output[0]);
            prop_assert!(dst.min[1] >= 0.0 && dst.max[1] <= cfg.output[1]);
        }
    }

    /// Commutation: the indicator rect equals `dst.min + mu * (viewport -
    /// domain.min)` recomputed independently in the test — from the public
    /// `RenderPlan`'s own `dst_out` — never by calling the crate's private
    /// `indicator()`/`mu()` helpers.
    #[test]
    fn indicator_matches_independently_recomputed_affine_map((cfg, st0, events) in scenario()) {
        let mut st = fold(&cfg, st0, &events);
        st.minimap.enabled = true;
        let p = plan(&cfg, &st);
        let dst = p.minimap.expect("minimap enabled").dst_out;
        let dom = domain(&cfg, &st);
        let v = viewport(&cfg, &st);
        let mu = dst.width() / dom.width();

        let expected_min = [
            dst.min[0] + (v.min[0] - dom.min[0]) * mu,
            dst.min[1] + (v.min[1] - dom.min[1]) * mu,
        ];
        let expected_max = [
            dst.min[0] + (v.max[0] - dom.min[0]) * mu,
            dst.min[1] + (v.max[1] - dom.min[1]) * mu,
        ];

        let indicator = p.indicator.expect("minimap enabled");
        prop_assert!(approx_eq(indicator.min[0], expected_min[0], 1e-9));
        prop_assert!(approx_eq(indicator.min[1], expected_min[1], 1e-9));
        prop_assert!(approx_eq(indicator.max[0], expected_max[0], 1e-9));
        prop_assert!(approx_eq(indicator.max[1], expected_max[1], 1e-9));
    }

    /// I1b: `k` and `minimap.frac` sit inside `cfg`'s bounds after *every*
    /// step — not just when their own event arm (Zoom*/Minimap*) fires. This
    /// matters for live config reload: a state reached under one `Config`
    /// (possibly with wider bounds) must still get reclamped correctly the
    /// moment `step` is called against a *different*, possibly tighter,
    /// `Config` — exactly the "old state + new config" shape a `ReloadConfig`
    /// IPC request produces. `cfg2` is a second, independently generated
    /// config (not derived from `cfg`) so this naturally covers both
    /// shrinking and widening across many trials.
    #[test]
    fn i1b_k_and_minimap_frac_always_in_cfg_bounds(
        (cfg, st0, events) in scenario(),
        cfg2 in arb_config(),
        ev in arb_event(),
    ) {
        let st = fold(&cfg, st0, &events);
        let next = zoomcore::step(&cfg2, &st, ev);
        prop_assert!(next.k >= cfg2.k_bounds.0 && next.k <= cfg2.k_bounds.1);
        prop_assert!(
            next.minimap.frac >= cfg2.minimap_frac_bounds.0
                && next.minimap.frac <= cfg2.minimap_frac_bounds.1
        );
    }

    /// `release_all_looks` empties `held_looks` and zeroes `look`, for any
    /// state reachable by an arbitrary walk.
    #[test]
    fn release_all_looks_empties_held_and_zeroes_look((cfg, st0, events) in scenario()) {
        let st = fold(&cfg, st0, &events);
        let released = zoomcore::release_all_looks(&cfg, &st);
        prop_assert!(released.held_looks.is_empty());
        prop_assert_eq!(released.look, [0.0, 0.0]);
    }
}
