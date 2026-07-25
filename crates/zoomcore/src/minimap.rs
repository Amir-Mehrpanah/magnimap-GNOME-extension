use crate::config::Config;
use crate::derive::{domain, viewport};
use crate::dir::Edge;
use crate::geom::Rect;
use crate::state::State;

/// Minimap pixel size, aspect-preserving: `frac` is a fraction of the
/// output's long edge, applied to the domain's long edge.
pub fn minimap_size(cfg: &Config, st: &State) -> (f64, f64) {
    let d = domain(cfg, st);
    let (dw, dh) = (d.width(), d.height());
    let long_edge = cfg.output[0].max(cfg.output[1]);
    let px = st.minimap.frac * long_edge;
    if dw >= dh {
        (px, dh * px / dw)
    } else {
        (dw * px / dh, px)
    }
}

/// Where the minimap is drawn, in output space. Touches exactly the snapped
/// edge; centered along the other axis.
pub fn minimap_dst(cfg: &Config, st: &State) -> Rect {
    let (mw, mh) = minimap_size(cfg, st);
    let (w, h) = (cfg.output[0], cfg.output[1]);
    match st.minimap.snap {
        Edge::Left => Rect {
            min: [0.0, (h - mh) / 2.0],
            max: [mw, (h - mh) / 2.0 + mh],
        },
        Edge::Right => Rect {
            min: [w - mw, (h - mh) / 2.0],
            max: [w, (h - mh) / 2.0 + mh],
        },
        Edge::Top => Rect {
            min: [(w - mw) / 2.0, 0.0],
            max: [(w - mw) / 2.0 + mw, mh],
        },
        Edge::Bottom => Rect {
            min: [(w - mw) / 2.0, h - mh],
            max: [(w - mw) / 2.0 + mw, h],
        },
    }
}

/// Scale factor from domain space to minimap-texture space.
pub fn mu(cfg: &Config, st: &State) -> f64 {
    let (mw, _) = minimap_size(cfg, st);
    mw / domain(cfg, st).width()
}

/// The green viewport-indicator rect, in absolute output space:
/// `dst.min + mu * (V(c_d) - min(O'))`. `None` if the minimap is disabled.
pub fn indicator(cfg: &Config, st: &State) -> Option<Rect> {
    if !st.minimap.enabled {
        return None;
    }
    let d = domain(cfg, st);
    let v = viewport(cfg, st);
    let m = mu(cfg, st);
    let dst = minimap_dst(cfg, st);
    Some(Rect {
        min: [
            dst.min[0] + (v.min[0] - d.min[0]) * m,
            dst.min[1] + (v.min[1] - d.min[1]) * m,
        ],
        max: [
            dst.min[0] + (v.max[0] - d.min[0]) * m,
            dst.min[1] + (v.max[1] - d.min[1]) * m,
        ],
    })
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

    fn state_with_minimap(minimap: Minimap) -> State {
        State {
            minimap,
            ..State::default()
        }
    }

    #[test]
    fn snap_left_touches_left_edge() {
        let cfg = cfg();
        let st = state_with_minimap(Minimap {
            enabled: true,
            snap: Edge::Left,
            frac: 0.2,
        });
        let dst = minimap_dst(&cfg, &st);
        assert_eq!(dst.min[0], 0.0);
        assert!(dst.max[0] <= cfg.output[0]);
        assert!(dst.min[1] >= 0.0 && dst.max[1] <= cfg.output[1]);
    }

    #[test]
    fn snap_right_touches_right_edge() {
        let cfg = cfg();
        let st = state_with_minimap(Minimap {
            enabled: true,
            snap: Edge::Right,
            frac: 0.2,
        });
        let dst = minimap_dst(&cfg, &st);
        assert_eq!(dst.max[0], cfg.output[0]);
    }

    #[test]
    fn snap_top_touches_top_edge() {
        let cfg = cfg();
        let st = state_with_minimap(Minimap {
            enabled: true,
            snap: Edge::Top,
            frac: 0.2,
        });
        let dst = minimap_dst(&cfg, &st);
        assert_eq!(dst.min[1], 0.0);
    }

    #[test]
    fn snap_bottom_touches_bottom_edge() {
        let cfg = cfg();
        let st = state_with_minimap(Minimap {
            enabled: true,
            snap: Edge::Bottom,
            frac: 0.2,
        });
        let dst = minimap_dst(&cfg, &st);
        assert_eq!(dst.max[1], cfg.output[1]);
    }

    #[test]
    fn indicator_none_when_disabled() {
        let cfg = cfg();
        let st = state_with_minimap(Minimap {
            enabled: false,
            snap: Edge::Right,
            frac: 0.2,
        });
        assert!(indicator(&cfg, &st).is_none());
    }

    #[test]
    fn indicator_some_when_enabled() {
        let cfg = cfg();
        let st = state_with_minimap(Minimap {
            enabled: true,
            snap: Edge::Right,
            frac: 0.2,
        });
        assert!(indicator(&cfg, &st).is_some());
    }
}
