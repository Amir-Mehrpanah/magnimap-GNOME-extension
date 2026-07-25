use serde::{Deserialize, Serialize};

/// Axis-aligned rectangle. Invariant: `min[i] <= max[i]` for both axes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub min: [f64; 2],
    pub max: [f64; 2],
}

impl Rect {
    pub fn width(&self) -> f64 {
        self.max[0] - self.min[0]
    }

    pub fn height(&self) -> f64 {
        self.max[1] - self.min[1]
    }

    pub fn area(&self) -> f64 {
        self.width() * self.height()
    }

    pub fn contains(&self, p: [f64; 2]) -> bool {
        p[0] >= self.min[0] && p[0] <= self.max[0] && p[1] >= self.min[1] && p[1] <= self.max[1]
    }
}

pub fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn scale(a: [f64; 2], s: f64) -> [f64; 2] {
    [a[0] * s, a[1] * s]
}

/// Componentwise clamp of `p` onto `r` (`pi_B` in the spec).
pub fn clamp_point(p: [f64; 2], r: Rect) -> [f64; 2] {
    [
        p[0].clamp(r.min[0], r.max[0]),
        p[1].clamp(r.min[1], r.max[1]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_inside_is_identity() {
        let r = Rect {
            min: [0.0, 0.0],
            max: [10.0, 10.0],
        };
        assert_eq!(clamp_point([5.0, 5.0], r), [5.0, 5.0]);
    }

    #[test]
    fn clamp_outside_snaps_to_boundary() {
        let r = Rect {
            min: [0.0, 0.0],
            max: [10.0, 10.0],
        };
        assert_eq!(clamp_point([-5.0, 20.0], r), [0.0, 10.0]);
    }

    #[test]
    fn degenerate_rect_clamps_to_point() {
        let r = Rect {
            min: [3.0, 3.0],
            max: [3.0, 3.0],
        };
        assert_eq!(clamp_point([0.0, 100.0], r), [3.0, 3.0]);
    }

    #[test]
    fn width_height_area() {
        let r = Rect {
            min: [1.0, 2.0],
            max: [4.0, 6.0],
        };
        assert_eq!(r.width(), 3.0);
        assert_eq!(r.height(), 4.0);
        assert_eq!(r.area(), 12.0);
    }
}
