//! 2D fixed-point vectors for positions on the ground plane.

use crate::Fixed;
use std::ops::{Add, AddAssign, Mul, Sub};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct FVec2 {
    pub x: Fixed,
    pub y: Fixed,
}

impl FVec2 {
    pub const ZERO: FVec2 = FVec2 { x: Fixed::ZERO, y: Fixed::ZERO };

    pub const fn new(x: Fixed, y: Fixed) -> FVec2 {
        FVec2 { x, y }
    }

    pub const fn from_ints(x: i32, y: i32) -> FVec2 {
        FVec2 { x: Fixed::from_int(x), y: Fixed::from_int(y) }
    }

    pub fn length_squared(self) -> Fixed {
        self.x * self.x + self.y * self.y
    }

    pub fn length(self) -> Fixed {
        self.length_squared().sqrt()
    }

    /// Clamp each component into `[lo, hi]`.
    pub fn clamp(self, lo: FVec2, hi: FVec2) -> FVec2 {
        FVec2 { x: self.x.clamp(lo.x, hi.x), y: self.y.clamp(lo.y, hi.y) }
    }
}

impl Add for FVec2 {
    type Output = FVec2;
    fn add(self, rhs: FVec2) -> FVec2 {
        FVec2 { x: self.x + rhs.x, y: self.y + rhs.y }
    }
}

impl AddAssign for FVec2 {
    fn add_assign(&mut self, rhs: FVec2) {
        *self = *self + rhs;
    }
}

impl Sub for FVec2 {
    type Output = FVec2;
    fn sub(self, rhs: FVec2) -> FVec2 {
        FVec2 { x: self.x - rhs.x, y: self.y - rhs.y }
    }
}

impl Mul<Fixed> for FVec2 {
    type Output = FVec2;
    fn mul(self, rhs: Fixed) -> FVec2 {
        FVec2 { x: self.x * rhs, y: self.y * rhs }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_of_3_4_is_5() {
        assert_eq!(FVec2::from_ints(3, 4).length(), Fixed::from_int(5));
        assert_eq!(FVec2::from_ints(-3, -4).length(), Fixed::from_int(5));
    }

    #[test]
    fn arithmetic() {
        let a = FVec2::from_ints(1, 2);
        let b = FVec2::from_ints(3, -5);
        assert_eq!(a + b, FVec2::from_ints(4, -3));
        assert_eq!(a - b, FVec2::from_ints(-2, 7));
        assert_eq!(b * Fixed::from_int(2), FVec2::from_ints(6, -10));
    }

    #[test]
    fn clamp_per_component() {
        let v = FVec2::from_ints(-5, 50).clamp(FVec2::ZERO, FVec2::from_ints(10, 10));
        assert_eq!(v, FVec2::from_ints(0, 10));
    }
}
