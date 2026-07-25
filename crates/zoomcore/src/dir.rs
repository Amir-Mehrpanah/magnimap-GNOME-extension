use enumset::EnumSetType;
use serde::{Deserialize, Serialize};

/// A held "look" direction. Desktop space is y-down, so `Up`/`Down` are
/// negative/positive y respectively.
#[derive(Debug, EnumSetType, Serialize, Deserialize)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    pub fn unit(self) -> [f64; 2] {
        match self {
            Dir::Left => [-1.0, 0.0],
            Dir::Right => [1.0, 0.0],
            Dir::Up => [0.0, -1.0],
            Dir::Down => [0.0, 1.0],
        }
    }
}

/// A snap edge for the minimap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_vectors() {
        assert_eq!(Dir::Left.unit(), [-1.0, 0.0]);
        assert_eq!(Dir::Right.unit(), [1.0, 0.0]);
        assert_eq!(Dir::Up.unit(), [0.0, -1.0]);
        assert_eq!(Dir::Down.unit(), [0.0, 1.0]);
    }
}
