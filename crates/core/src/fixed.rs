//! 48.16 signed fixed-point numbers.
//!
//! 16 fractional bits give a resolution of about 0.015 mm when one unit is a
//! metre, and the 48 integer bits leave room far beyond any map size. All
//! arithmetic is integer arithmetic, so results are identical everywhere.
//! Overflow is a bug in the caller and panics rather than wrapping silently.

use std::fmt;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Fixed(i64);

impl Fixed {
    pub const FRAC_BITS: u32 = 16;
    pub const ZERO: Fixed = Fixed(0);
    pub const ONE: Fixed = Fixed(1 << Self::FRAC_BITS);
    pub const HALF: Fixed = Fixed(1 << (Self::FRAC_BITS - 1));
    pub const MAX: Fixed = Fixed(i64::MAX);
    pub const MIN: Fixed = Fixed(i64::MIN);
    const FRAC_MASK: i64 = (1 << Self::FRAC_BITS) - 1;

    pub const fn from_bits(bits: i64) -> Fixed {
        Fixed(bits)
    }

    pub const fn to_bits(self) -> i64 {
        self.0
    }

    pub const fn from_int(n: i32) -> Fixed {
        Fixed((n as i64) << Self::FRAC_BITS)
    }

    /// `num / den`, rounded toward zero. Panics if `den` is zero.
    pub const fn from_ratio(num: i32, den: i32) -> Fixed {
        Fixed(((num as i64) << Self::FRAC_BITS) / den as i64)
    }

    /// For rendering and display only: never feed the result back into the simulation.
    pub fn to_f32(self) -> f32 {
        self.0 as f32 / (1i64 << Self::FRAC_BITS) as f32
    }

    /// The largest integer not greater than `self`.
    pub const fn floor_int(self) -> i64 {
        self.0 >> Self::FRAC_BITS
    }

    /// `self - floor(self)`, always in `[0, 1)`.
    pub const fn fract(self) -> Fixed {
        Fixed(self.0 & Self::FRAC_MASK)
    }

    pub const fn abs(self) -> Fixed {
        Fixed(self.0.abs())
    }

    pub fn min(self, other: Fixed) -> Fixed {
        Ord::min(self, other)
    }

    pub fn max(self, other: Fixed) -> Fixed {
        Ord::max(self, other)
    }

    pub fn clamp(self, lo: Fixed, hi: Fixed) -> Fixed {
        Ord::clamp(self, lo, hi)
    }

    /// Square root, rounded down. Panics on a negative input.
    pub fn sqrt(self) -> Fixed {
        assert!(self.0 >= 0, "sqrt of negative fixed-point value {self:?}");
        // sqrt(bits / 2^16) * 2^16 == sqrt(bits * 2^16)
        let root = isqrt_u128((self.0 as u128) << Self::FRAC_BITS);
        Fixed(root as i64)
    }

    /// Cubic smoothstep `3t² - 2t³` for `t` in `[0, 1]`.
    pub fn smoothstep(self) -> Fixed {
        let t = self.clamp(Fixed::ZERO, Fixed::ONE);
        t * t * (Fixed::from_int(3) - Fixed::from_int(2) * t)
    }

    /// Linear interpolation from `a` to `b` by `t`.
    pub fn lerp(a: Fixed, b: Fixed, t: Fixed) -> Fixed {
        a + (b - a) * t
    }
}

/// Integer square root by the digit-by-digit method: exact and branch-deterministic.
fn isqrt_u128(n: u128) -> u128 {
    let mut rem = n;
    let mut root: u128 = 0;
    let mut bit: u128 = 1 << 126;
    while bit > rem {
        bit >>= 2;
    }
    while bit != 0 {
        if rem >= root + bit {
            rem -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    root
}

fn narrow(wide: i128, op: &str) -> i64 {
    i64::try_from(wide).unwrap_or_else(|_| panic!("fixed-point overflow in {op}"))
}

impl Add for Fixed {
    type Output = Fixed;
    fn add(self, rhs: Fixed) -> Fixed {
        Fixed(self.0.checked_add(rhs.0).expect("fixed-point overflow in add"))
    }
}

impl Sub for Fixed {
    type Output = Fixed;
    fn sub(self, rhs: Fixed) -> Fixed {
        Fixed(self.0.checked_sub(rhs.0).expect("fixed-point overflow in sub"))
    }
}

impl Neg for Fixed {
    type Output = Fixed;
    fn neg(self) -> Fixed {
        Fixed(self.0.checked_neg().expect("fixed-point overflow in neg"))
    }
}

impl Mul for Fixed {
    type Output = Fixed;
    /// Rounds toward negative infinity.
    fn mul(self, rhs: Fixed) -> Fixed {
        Fixed(narrow((self.0 as i128 * rhs.0 as i128) >> Self::FRAC_BITS, "mul"))
    }
}

impl Div for Fixed {
    type Output = Fixed;
    /// Rounds toward zero. Panics on division by zero.
    fn div(self, rhs: Fixed) -> Fixed {
        assert!(rhs.0 != 0, "fixed-point division by zero");
        Fixed(narrow(((self.0 as i128) << Self::FRAC_BITS) / rhs.0 as i128, "div"))
    }
}

impl AddAssign for Fixed {
    fn add_assign(&mut self, rhs: Fixed) {
        *self = *self + rhs;
    }
}

impl SubAssign for Fixed {
    fn sub_assign(&mut self, rhs: Fixed) {
        *self = *self - rhs;
    }
}

impl fmt::Debug for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fixed({} = {})", self.0, self.to_f32())
    }
}

impl fmt::Display for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_f32())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_round_trip() {
        assert_eq!(Fixed::from_int(7).floor_int(), 7);
        assert_eq!(Fixed::from_int(-3).floor_int(), -3);
        assert_eq!(Fixed::from_int(5).to_f32(), 5.0);
    }

    #[test]
    fn floor_and_fract_of_negative_values() {
        let v = Fixed::from_ratio(-3, 2); // -1.5
        assert_eq!(v.floor_int(), -2);
        assert_eq!(v.fract(), Fixed::HALF);
    }

    #[test]
    fn multiply_and_divide() {
        let half = Fixed::from_ratio(1, 2);
        assert_eq!(half * Fixed::from_int(3), Fixed::from_ratio(3, 2));
        assert_eq!(Fixed::from_int(-4) * half, Fixed::from_int(-2));
        assert_eq!(Fixed::from_int(3) / Fixed::from_int(4), Fixed::from_ratio(3, 4));
        assert_eq!(Fixed::from_int(-9) / Fixed::from_int(3), Fixed::from_int(-3));
    }

    #[test]
    fn sqrt_is_exact_for_squares_and_floors_otherwise() {
        assert_eq!(Fixed::from_int(4).sqrt(), Fixed::from_int(2));
        assert_eq!(Fixed::from_int(10_000).sqrt(), Fixed::from_int(100));
        assert_eq!(Fixed::ZERO.sqrt(), Fixed::ZERO);
        // sqrt(2) * 65536 = 92681.9..., floored.
        assert_eq!(Fixed::from_int(2).sqrt().to_bits(), 92_681);
        // Smallest positive value: sqrt(2^-16) = 2^-8.
        assert_eq!(Fixed::from_bits(1).sqrt().to_bits(), 256);
    }

    #[test]
    fn sqrt_matches_definition_over_a_range() {
        for bits in (0..2_000_000i64).step_by(7919) {
            let r = Fixed::from_bits(bits).sqrt().to_bits() as i128;
            let target = (bits as i128) << 16;
            assert!(r * r <= target && (r + 1) * (r + 1) > target, "bits={bits}");
        }
    }

    #[test]
    #[should_panic(expected = "sqrt of negative")]
    fn sqrt_of_negative_panics() {
        let _ = Fixed::from_int(-1).sqrt();
    }

    #[test]
    #[should_panic(expected = "overflow in mul")]
    fn overflow_panics_instead_of_wrapping() {
        let big = Fixed::from_int(i32::MAX);
        let _ = big * big;
    }

    #[test]
    #[should_panic(expected = "division by zero")]
    fn division_by_zero_panics() {
        let _ = Fixed::ONE / Fixed::ZERO;
    }

    #[test]
    fn smoothstep_end_points_and_midpoint() {
        assert_eq!(Fixed::ZERO.smoothstep(), Fixed::ZERO);
        assert_eq!(Fixed::ONE.smoothstep(), Fixed::ONE);
        assert_eq!(Fixed::HALF.smoothstep(), Fixed::HALF);
        assert_eq!(Fixed::from_int(2).smoothstep(), Fixed::ONE);
    }

    #[test]
    fn lerp_between_values() {
        let a = Fixed::from_int(10);
        let b = Fixed::from_int(20);
        assert_eq!(Fixed::lerp(a, b, Fixed::ZERO), a);
        assert_eq!(Fixed::lerp(a, b, Fixed::ONE), b);
        assert_eq!(Fixed::lerp(a, b, Fixed::from_ratio(1, 4)), Fixed::from_ratio(25, 2));
    }
}
