//! The heightfield the units stand on, generated from the world seed.

use im_core::{FVec2, Fixed};

/// One noise layer: features about `wavelength` metres across, `amplitude` metres tall.
struct Octave {
    wavelength: i32,
    amplitude: Fixed,
}

/// Rolling hills with smaller bumps on top. Placeholder shapes until the map editor exists.
const OCTAVES: [Octave; 3] = [
    Octave { wavelength: 160, amplitude: Fixed::from_int(26) },
    Octave { wavelength: 56, amplitude: Fixed::from_int(7) },
    Octave { wavelength: 16, amplitude: Fixed::from_ratio(3, 4) },
];

/// Height between terrace levels. Terracing turns steep hillsides into cliffs
/// with ramps where the ground is gentler, which gives pathfinding something to
/// route around.
pub const TERRACE_STEP: Fixed = Fixed::from_int(6);
/// Fraction of each terrace step spent climbing; the rest is flat shelf.
const TERRACE_RISE: Fixed = Fixed::from_ratio(1, 3);

/// Heights on a square grid of `cells × cells` cells, stored at the
/// `(cells + 1)²` grid corners in row-major order (`y` rows of `x`).
#[derive(Clone, Debug)]
pub struct Terrain {
    cells: u32,
    cell_size: Fixed,
    heights: Vec<Fixed>,
}

impl Terrain {
    /// A terrain with the given corner heights, row-major, `(cells + 1)²` of them.
    pub fn from_heights(cells: u32, cell_size: Fixed, heights: Vec<Fixed>) -> Terrain {
        assert_eq!(heights.len(), ((cells + 1) * (cells + 1)) as usize, "one height per grid corner");
        Terrain { cells, cell_size, heights }
    }

    pub fn generate(seed: u64, cells: u32, cell_size: Fixed) -> Terrain {
        assert!(cells > 0, "terrain needs at least one cell");
        let side = cells + 1;
        let mut heights = Vec::with_capacity((side * side) as usize);
        for j in 0..side {
            for i in 0..side {
                let p = FVec2::new(cell_size * Fixed::from_int(i as i32), cell_size * Fixed::from_int(j as i32));
                let h = OCTAVES.iter().enumerate().fold(Fixed::ZERO, |acc, (o, oct)| {
                    let w = Fixed::from_int(oct.wavelength);
                    acc + oct.amplitude * value_noise(seed.wrapping_add(o as u64), p.x / w, p.y / w)
                });
                heights.push(terrace(h));
            }
        }
        Terrain { cells, cell_size, heights }
    }

    pub fn cells(&self) -> u32 {
        self.cells
    }

    pub fn cell_size(&self) -> Fixed {
        self.cell_size
    }

    /// Edge length of the square map.
    pub fn size(&self) -> Fixed {
        self.cell_size * Fixed::from_int(self.cells as i32)
    }

    /// Height at grid corner `(i, j)`.
    pub fn corner(&self, i: u32, j: u32) -> Fixed {
        self.heights[(j * (self.cells + 1) + i) as usize]
    }

    /// Corner heights, row-major, for building a render mesh.
    pub fn heights(&self) -> &[Fixed] {
        &self.heights
    }

    /// Bilinearly interpolated height; positions outside the map are clamped to its edge.
    pub fn height_at(&self, p: FVec2) -> Fixed {
        let max = self.size();
        let gx = p.x.clamp(Fixed::ZERO, max) / self.cell_size;
        let gy = p.y.clamp(Fixed::ZERO, max) / self.cell_size;
        let last = self.cells - 1;
        let i = (gx.floor_int() as u32).min(last);
        let j = (gy.floor_int() as u32).min(last);
        let fx = gx - Fixed::from_int(i as i32);
        let fy = gy - Fixed::from_int(j as i32);
        let top = Fixed::lerp(self.corner(i, j), self.corner(i + 1, j), fx);
        let bottom = Fixed::lerp(self.corner(i, j + 1), self.corner(i + 1, j + 1), fx);
        Fixed::lerp(top, bottom, fy)
    }
}

/// Squeezes each `TERRACE_STEP` of height into a shelf and a steep rise.
fn terrace(h: Fixed) -> Fixed {
    let level = h / TERRACE_STEP;
    let base = Fixed::from_int(level.floor_int() as i32);
    let start = Fixed::ONE - TERRACE_RISE;
    let rise = ((level.fract() - start) / TERRACE_RISE).clamp(Fixed::ZERO, Fixed::ONE).smoothstep();
    (base + rise) * TERRACE_STEP
}

/// Smoothly interpolated random values on an integer lattice, in `[-1, 1)`.
fn value_noise(seed: u64, x: Fixed, y: Fixed) -> Fixed {
    let (ix, iy) = (x.floor_int(), y.floor_int());
    let (tx, ty) = (x.fract().smoothstep(), y.fract().smoothstep());
    let top = Fixed::lerp(lattice(seed, ix, iy), lattice(seed, ix + 1, iy), tx);
    let bottom = Fixed::lerp(lattice(seed, ix, iy + 1), lattice(seed, ix + 1, iy + 1), tx);
    Fixed::lerp(top, bottom, ty)
}

/// A random value in `[-1, 1)` fixed for each lattice point (SplitMix64 finaliser).
fn lattice(seed: u64, ix: i64, iy: i64) -> Fixed {
    let mut z =
        seed ^ (ix as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (iy as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    // The top 17 bits give [0, 2) in 16-bit fixed point; shift down to [-1, 1).
    Fixed::from_bits((z >> 47) as i64) - Fixed::ONE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terracing_keeps_levels_and_is_monotonic() {
        for level in -3..4 {
            let h = TERRACE_STEP * Fixed::from_int(level);
            assert_eq!(terrace(h), h, "level {level}");
            // The lower part of a step is flat shelf.
            assert_eq!(terrace(h + TERRACE_STEP * Fixed::from_ratio(1, 2)), h);
        }
        let mut last = terrace(Fixed::from_int(-20));
        for i in -200..200 {
            let next = terrace(Fixed::from_ratio(i, 10));
            assert!(next >= last, "terrace must not fall as height rises");
            last = next;
        }
    }

    fn small() -> Terrain {
        Terrain::generate(99, 32, Fixed::from_int(2))
    }

    #[test]
    fn same_seed_same_terrain() {
        assert_eq!(small().heights(), Terrain::generate(99, 32, Fixed::from_int(2)).heights());
        assert_ne!(small().heights(), Terrain::generate(100, 32, Fixed::from_int(2)).heights());
    }

    #[test]
    fn height_at_corners_matches_stored_heights() {
        let t = small();
        for (i, j) in [(0, 0), (5, 7), (32, 32), (31, 0)] {
            let p = FVec2::new(t.cell_size() * Fixed::from_int(i), t.cell_size() * Fixed::from_int(j));
            assert_eq!(t.height_at(p), t.corner(i as u32, j as u32), "corner ({i}, {j})");
        }
    }

    #[test]
    fn height_at_cell_centre_is_mean_of_corners() {
        let t = small();
        let p = FVec2::new(Fixed::from_int(3), Fixed::from_int(3)); // centre of cell (1, 1)
        let mean_bits =
            [t.corner(1, 1), t.corner(2, 1), t.corner(1, 2), t.corner(2, 2)].iter().map(|h| h.to_bits()).sum::<i64>()
                / 4;
        assert!((t.height_at(p).to_bits() - mean_bits).abs() <= 2, "rounding only");
    }

    #[test]
    fn positions_off_the_map_are_clamped() {
        let t = small();
        assert_eq!(t.height_at(FVec2::from_ints(-50, -50)), t.corner(0, 0));
        assert_eq!(t.height_at(FVec2::from_ints(1000, 1000)), t.corner(32, 32));
    }

    #[test]
    fn heights_stay_within_the_octave_amplitudes() {
        // Terracing can lift a height by up to one step.
        let limit: Fixed = OCTAVES.iter().fold(TERRACE_STEP, |a, o| a + o.amplitude);
        let t = Terrain::generate(5, 64, Fixed::from_int(4));
        assert!(t.heights().iter().all(|h| h.abs() <= limit));
        assert!(t.heights().iter().any(|h| *h != t.heights()[0]), "terrain is not flat");
    }
}
