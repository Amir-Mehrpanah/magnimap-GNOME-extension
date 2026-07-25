use alloc::vec;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

/// Static configuration. Never mutated by `step`; the caller updates it
/// directly (e.g. on `OutputResized`) before calling `step` again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// (W, H), desktop space.
    pub output: [f64; 2],
    /// K values, sorted descending.
    pub presets: Vec<f64>,
    /// Multiplicative zoom step, e.g. `2^(-1/4)`. Must be in `(0, 1)`.
    pub k_step: f64,
    /// `(min, max)`, exclusive lower bound per the spec (`K in (0.2, 1]`).
    pub k_bounds: (f64, f64),
    /// Look shift as a fraction of the half-extent.
    pub look_frac: f64,
    pub minimap_frac_bounds: (f64, f64),
    pub minimap_frac_step: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            output: [1920.0, 1080.0],
            // 5 entries so the default keymap's Super+Alt+1..5 all bind to a
            // real preset; evenly log-spaced from 1.0 down to 0.25 (each step
            // is `0.25^(1/4) == 1/sqrt(2)`; `powf` is unavailable without
            // `libm` under `no_std`, so this uses the `core` constant instead
            // of a hardcoded literal).
            presets: vec![
                1.0,
                core::f64::consts::FRAC_1_SQRT_2,
                0.5,
                0.5 * core::f64::consts::FRAC_1_SQRT_2,
                0.25,
            ],
            // 2^(-1/4), hardcoded: `powf` is unavailable without `libm` under `no_std`.
            k_step: 0.8408964152537145,
            k_bounds: (0.2, 1.0),
            look_frac: 0.5,
            minimap_frac_bounds: (0.1, 0.3),
            minimap_frac_step: 0.05,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_internally_consistent() {
        let cfg = Config::default();
        assert!(cfg.output[0] > 0.0 && cfg.output[1] > 0.0);
        assert!(cfg.k_bounds.0 > 0.0 && cfg.k_bounds.0 <= cfg.k_bounds.1 && cfg.k_bounds.1 <= 1.0);
        assert!(cfg.k_step > 0.0 && cfg.k_step < 1.0);
        assert_eq!(cfg.presets.len(), 5, "default keymap binds 5 preset keys");
        for k in &cfg.presets {
            assert!(*k >= cfg.k_bounds.0 && *k <= cfg.k_bounds.1);
        }
    }
}
