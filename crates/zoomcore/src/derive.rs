use crate::config::Config;
use crate::geom::{add, clamp_point, scale, sub, Rect};
use crate::state::State;

pub fn half_extent(cfg: &Config, st: &State) -> [f64; 2] {
    [st.k * cfg.output[0] / 2.0, st.k * cfg.output[1] / 2.0]
}

/// The extended domain O'. Every point of `admissible` is a valid viewport
/// center whose viewport stays inside this rect (see `admissible`'s
/// doc-comment for why).
pub fn domain(cfg: &Config, st: &State) -> Rect {
    let (w, h) = (cfg.output[0], cfg.output[1]);
    if st.extend {
        let he = half_extent(cfg, st);
        Rect {
            min: [-he[0], -he[1]],
            max: [w + he[0], h + he[1]],
        }
    } else {
        Rect {
            min: [0.0, 0.0],
            max: [w, h],
        }
    }
}

/// The admissible set C of viewport centers.
///
/// When `extend == true` this deliberately returns the *un-extended* `O`,
/// not `O'` — this looks like it should be `O'` but isn't: for any `c` in
/// `O`, `V(c) = c + [-h,h] subseteq O + [-h,h] = O'` by construction, which
/// is exactly invariant I1. Returning `O'` here would let `c` roam past `O`
/// and break that containment.
pub fn admissible(cfg: &Config, st: &State) -> Rect {
    let (w, h) = (cfg.output[0], cfg.output[1]);
    if st.extend {
        Rect {
            min: [0.0, 0.0],
            max: [w, h],
        }
    } else {
        let he = half_extent(cfg, st);
        Rect {
            min: [he[0], he[1]],
            max: [w - he[0], h - he[1]],
        }
    }
}

/// V(c_d): the viewport around the displayed (look-shifted, clamped) center.
pub fn viewport(cfg: &Config, st: &State) -> Rect {
    let he = half_extent(cfg, st);
    let cd = clamp_point(add(st.center, st.look), admissible(cfg, st));
    Rect {
        min: sub(cd, he),
        max: add(cd, he),
    }
}

/// D(c): the dead zone around the *true* center (not c_d).
pub fn dead_zone(cfg: &Config, st: &State) -> Rect {
    let he = half_extent(cfg, st);
    let shrunk = scale(he, 1.0 - st.sensitivity);
    Rect {
        min: sub(st.center, shrunk),
        max: add(st.center, shrunk),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Minimap;

    fn cfg() -> Config {
        Config {
            output: [1000.0, 800.0],
            ..Config::default()
        }
    }

    fn state(k: f64, center: [f64; 2], extend: bool) -> State {
        State {
            k,
            center,
            look: [0.0, 0.0],
            held_looks: enumset::EnumSet::empty(),
            sensitivity: 1.0,
            minimap: Minimap::default(),
            extend,
            pointer: center,
        }
    }

    #[test]
    fn half_extent_scales_with_k() {
        let cfg = cfg();
        let st = state(0.5, [500.0, 400.0], false);
        assert_eq!(half_extent(&cfg, &st), [250.0, 200.0]);
    }

    #[test]
    fn domain_unextended_equals_output() {
        let cfg = cfg();
        let st = state(0.5, [500.0, 400.0], false);
        let d = domain(&cfg, &st);
        assert_eq!(d.min, [0.0, 0.0]);
        assert_eq!(d.max, [1000.0, 800.0]);
    }

    #[test]
    fn domain_extended_pads_by_half_extent() {
        let cfg = cfg();
        let st = state(0.5, [500.0, 400.0], true);
        let d = domain(&cfg, &st);
        assert_eq!(d.min, [-250.0, -200.0]);
        assert_eq!(d.max, [1250.0, 1000.0]);
    }

    #[test]
    fn admissible_extended_is_unextended_output() {
        let cfg = cfg();
        let st = state(0.5, [500.0, 400.0], true);
        let a = admissible(&cfg, &st);
        assert_eq!(a.min, [0.0, 0.0]);
        assert_eq!(a.max, [1000.0, 800.0]);
    }

    #[test]
    fn viewport_subseteq_domain_for_admissible_center() {
        let cfg = cfg();
        let st = state(
            0.5,
            admissible(&cfg, &state(0.5, [0.0, 0.0], false)).max,
            false,
        );
        let v = viewport(&cfg, &st);
        let d = domain(&cfg, &st);
        assert!(v.min[0] >= d.min[0] && v.min[1] >= d.min[1]);
        assert!(v.max[0] <= d.max[0] && v.max[1] <= d.max[1]);
    }

    #[test]
    fn dead_zone_uses_true_center_not_look_shifted() {
        let cfg = cfg();
        let mut st = state(0.5, [500.0, 400.0], false);
        st.look = [100.0, 0.0];
        let dz = dead_zone(&cfg, &st);
        // sensitivity 1.0 => dead zone collapses to the true center point.
        assert_eq!(dz.min, [500.0, 400.0]);
        assert_eq!(dz.max, [500.0, 400.0]);
    }
}
