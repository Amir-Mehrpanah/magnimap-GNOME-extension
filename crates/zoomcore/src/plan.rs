use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::derive::{domain, viewport};
use crate::geom::Rect;
use crate::minimap;
use crate::state::State;

/// A single render pass: render scene `src` (desktop space) into `dst_out`
/// (output space).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pass {
    pub src: Rect,
    pub dst_out: Rect,
}

/// The sole interface to the renderer. The renderer contains no geometry
/// logic of its own — everything here is precomputed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderPlan {
    /// Pass A: the magnified view, filling the whole output.
    pub main: Pass,
    /// Pass B: the minimap. `None` if disabled.
    pub minimap: Option<Pass>,
    /// Overlay-only: the green indicator rect, in output space.
    pub indicator: Option<Rect>,
}

pub fn plan(cfg: &Config, st: &State) -> RenderPlan {
    let main = Pass {
        src: viewport(cfg, st),
        dst_out: Rect {
            min: [0.0, 0.0],
            max: cfg.output,
        },
    };
    let minimap_pass = st.minimap.enabled.then(|| Pass {
        src: domain(cfg, st),
        dst_out: minimap::minimap_dst(cfg, st),
    });
    RenderPlan {
        main,
        minimap: minimap_pass,
        indicator: minimap::indicator(cfg, st),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Minimap;

    #[test]
    fn main_pass_fills_output_at_k1() {
        let cfg = Config::default();
        let st = State::default();
        let p = plan(&cfg, &st);
        assert_eq!(p.main.dst_out.min, [0.0, 0.0]);
        assert_eq!(p.main.dst_out.max, cfg.output);
        assert_eq!(p.main.src.width(), cfg.output[0]);
        assert_eq!(p.main.src.height(), cfg.output[1]);
    }

    #[test]
    fn minimap_none_when_disabled() {
        let cfg = Config::default();
        let st = State::default();
        let p = plan(&cfg, &st);
        assert!(p.minimap.is_none());
        assert!(p.indicator.is_none());
    }

    #[test]
    fn minimap_some_when_enabled() {
        let cfg = Config::default();
        let st = State {
            minimap: Minimap {
                enabled: true,
                ..Minimap::default()
            },
            ..State::default()
        };
        let p = plan(&cfg, &st);
        assert!(p.minimap.is_some());
        assert!(p.indicator.is_some());
    }
}
