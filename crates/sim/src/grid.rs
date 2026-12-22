//! A uniform grid over the map for finding units near a point.

use im_core::{FVec2, Fixed};

/// Points bucketed into square cells: cell `c` holds `order[start[c]..start[c + 1]]`,
/// indices into the slice the index was built from, in that slice's order.
#[derive(Debug, Default)]
pub(crate) struct CellIndex {
    side: u32,
    cell: Fixed,
    start: Vec<u32>,
    order: Vec<u32>,
    fill: Vec<u32>,
}

impl CellIndex {
    pub fn new(side: u32, cell: Fixed) -> CellIndex {
        CellIndex { side, cell, ..CellIndex::default() }
    }

    fn coords(&self, p: FVec2) -> (i64, i64) {
        let last = self.side as i64 - 1;
        ((p.x / self.cell).floor_int().clamp(0, last), (p.y / self.cell).floor_int().clamp(0, last))
    }

    /// Re-buckets `points`; earlier contents are discarded. A counting sort, so
    /// it costs one pass over the points and one over the cells.
    pub fn rebuild(&mut self, points: &[FVec2]) {
        let cells = (self.side * self.side) as usize;
        let flat = |(i, j): (i64, i64)| (j * self.side as i64 + i) as usize;
        self.start.clear();
        self.start.resize(cells + 1, 0);
        for p in points {
            let c = flat(self.coords(*p));
            self.start[c + 1] += 1;
        }
        for c in 0..cells {
            self.start[c + 1] += self.start[c];
        }
        self.fill.clear();
        self.fill.extend_from_slice(&self.start[..cells]);
        self.order.clear();
        self.order.resize(points.len(), 0);
        for (k, p) in points.iter().enumerate() {
            let c = flat(self.coords(*p));
            self.order[self.fill[c] as usize] = k as u32;
            self.fill[c] += 1;
        }
    }

    /// Indices of the points in every cell the square of half-width `radius`
    /// around `p` touches: a superset of the points within `radius`. Cells come
    /// in row order and points in build order within a cell.
    pub fn near(&self, p: FVec2, radius: Fixed) -> impl Iterator<Item = u32> + '_ {
        let (lo_i, lo_j) = self.coords(FVec2::new(p.x - radius, p.y - radius));
        let (hi_i, hi_j) = self.coords(FVec2::new(p.x + radius, p.y + radius));
        (lo_j..=hi_j).flat_map(move |j| {
            (lo_i..=hi_i).flat_map(move |i| {
                let c = (j * self.side as i64 + i) as usize;
                self.order[self.start[c] as usize..self.start[c + 1] as usize].iter().copied()
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_finds_every_point_within_the_radius() {
        let points: Vec<FVec2> = (0..200)
            .map(|k| FVec2::new(Fixed::from_ratio(k * 37 % 640, 10), Fixed::from_ratio(k * 53 % 640, 10)))
            .collect();
        let mut index = CellIndex::new(8, Fixed::from_int(8));
        index.rebuild(&points);
        let centre = FVec2::from_ints(30, 25);
        let radius = Fixed::from_int(9);
        let mut found: Vec<u32> =
            index.near(centre, radius).filter(|k| (points[*k as usize] - centre).length() <= radius).collect();
        found.sort_unstable();
        let expected: Vec<u32> = (0..200).filter(|k| (points[*k as usize] - centre).length() <= radius).collect();
        assert!(!expected.is_empty());
        assert_eq!(found, expected);
    }

    #[test]
    fn points_off_the_grid_land_in_edge_cells() {
        let points = [FVec2::from_ints(-5, -5), FVec2::from_ints(500, 500)];
        let mut index = CellIndex::new(4, Fixed::from_int(10));
        index.rebuild(&points);
        assert_eq!(index.near(FVec2::from_ints(1, 1), Fixed::ONE).collect::<Vec<_>>(), [0]);
        assert_eq!(index.near(FVec2::from_ints(39, 39), Fixed::ONE).collect::<Vec<_>>(), [1]);
    }
}
