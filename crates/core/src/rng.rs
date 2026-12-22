//! PCG32 (XSH RR 64/32), the reference generator from pcg-random.org.
//!
//! The simulation owns exactly one of these; every random decision in the
//! simulation draws from it in a fixed order, so all peers stay in step.

use crate::Fixed;

const MULTIPLIER: u64 = 6_364_136_223_846_793_005;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pcg32 {
    state: u64,
    inc: u64,
}

impl Pcg32 {
    /// Seeds as the reference `pcg32_srandom_r(initstate, initseq)` does.
    pub fn new(initstate: u64, initseq: u64) -> Pcg32 {
        let mut rng = Pcg32 { state: 0, inc: (initseq << 1) | 1 };
        rng.next_u32();
        rng.state = rng.state.wrapping_add(initstate);
        rng.next_u32();
        rng
    }

    /// A generator from a single seed, on a fixed stream.
    pub fn from_seed(seed: u64) -> Pcg32 {
        Pcg32::new(seed, 0xda3e_39cb_94b9_5bdb)
    }

    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(MULTIPLIER).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    /// A value in `[0, bound)`. Panics if `bound` is zero.
    pub fn below(&mut self, bound: u32) -> u32 {
        assert!(bound > 0, "Pcg32::below(0)");
        ((self.next_u32() as u64 * bound as u64) >> 32) as u32
    }

    /// A fixed-point value in `[0, 1)`.
    pub fn unit(&mut self) -> Fixed {
        Fixed::from_bits((self.next_u32() >> (32 - Fixed::FRAC_BITS)) as i64)
    }

    /// A fixed-point value in `[lo, hi)`.
    pub fn range(&mut self, lo: Fixed, hi: Fixed) -> Fixed {
        lo + (hi - lo) * self.unit()
    }

    /// The generator's full internal state, for state hashing.
    pub fn raw_state(&self) -> (u64, u64) {
        (self.state, self.inc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_reference_implementation() {
        // pcg32-global-demo output for pcg32_srandom(42, 54).
        let mut rng = Pcg32::new(42, 54);
        let got: Vec<u32> = (0..6).map(|_| rng.next_u32()).collect();
        assert_eq!(got, [0xa15c02b7, 0x7b47f409, 0xba1d3330, 0x83d2f293, 0xbfa4784b, 0xcbed606e]);
    }

    #[test]
    fn same_seed_same_sequence() {
        let mut a = Pcg32::from_seed(7);
        let mut b = Pcg32::from_seed(7);
        for _ in 0..1000 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
    }

    #[test]
    fn bounded_values_stay_in_range() {
        let mut rng = Pcg32::from_seed(1);
        for _ in 0..10_000 {
            assert!(rng.below(13) < 13);
            let u = rng.unit();
            assert!(u >= Fixed::ZERO && u < Fixed::ONE);
            let r = rng.range(Fixed::from_int(-5), Fixed::from_int(5));
            assert!(r >= Fixed::from_int(-5) && r < Fixed::from_int(5));
        }
    }
}
