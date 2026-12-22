//! Where units can go, and flow fields that tell them how to get somewhere.
//!
//! The map is split into the terrain's cells. A cell is blocked when the ground
//! across it is steeper than `MAX_SLOPE`. A flow field holds, for every cell,
//! the cost of the cheapest path to one goal cell; a unit walks downhill
//! through it. One field serves every unit sent to the same place.

use crate::Terrain;
use im_core::{FVec2, Fixed};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Steepest ground a unit can climb: one metre up per metre across (45°).
pub const MAX_SLOPE: Fixed = Fixed::ONE;
/// Path cost of a straight step between cells, and of a diagonal one (×√2).
const STRAIGHT: u32 = 10;
const DIAGONAL: u32 = 14;
/// Cost of a cell no path reaches.
pub const UNREACHABLE: u32 = u32::MAX;

/// The eight neighbours as (dx, dy, cost): straight steps first, so ties
/// prefer them. Diagonals list their two straight neighbours' indices.
const STEPS: [(i32, i32, u32); 8] = [
    (1, 0, STRAIGHT),
    (-1, 0, STRAIGHT),
    (0, 1, STRAIGHT),
    (0, -1, STRAIGHT),
    (1, 1, DIAGONAL),
    (-1, 1, DIAGONAL),
    (1, -1, DIAGONAL),
    (-1, -1, DIAGONAL),
];

/// Which cells of the map can be walked on.
#[derive(Clone, Debug)]
pub struct NavGrid {
    cells: u32,
    cell_size: Fixed,
    blocked: Vec<bool>,
    /// Blocked by the ground itself, whatever is built on it.
    impassable: Vec<bool>,
}

impl NavGrid {
    pub fn new(terrain: &Terrain) -> NavGrid {
        let cells = terrain.cells();
        let cell_size = terrain.cell_size();
        let straight = MAX_SLOPE * cell_size;
        // √2 to five places is plenty for a slope limit.
        let diagonal = straight * Fixed::from_ratio(141_421, 100_000);
        let mut blocked = Vec::with_capacity((cells * cells) as usize);
        for j in 0..cells {
            for i in 0..cells {
                let a = terrain.corner(i, j);
                let b = terrain.corner(i + 1, j);
                let c = terrain.corner(i, j + 1);
                let d = terrain.corner(i + 1, j + 1);
                let steep = [(a, b), (c, d), (a, c), (b, d)].iter().any(|&(p, q)| (p - q).abs() > straight)
                    || (a - d).abs() > diagonal
                    || (b - c).abs() > diagonal;
                blocked.push(steep);
            }
        }
        NavGrid { cells, cell_size, impassable: blocked.clone(), blocked }
    }

    /// A grid with the given blocked cells, row-major; for tests and tools.
    pub fn from_blocked(cells: u32, cell_size: Fixed, blocked: Vec<bool>) -> NavGrid {
        assert_eq!(blocked.len(), (cells * cells) as usize, "one flag per cell");
        NavGrid { cells, cell_size, impassable: blocked.clone(), blocked }
    }

    pub fn cells(&self) -> u32 {
        self.cells
    }

    pub fn len(&self) -> usize {
        self.blocked.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocked.is_empty()
    }

    /// Marks a cell impassable, for a building's footprint.
    pub(crate) fn block(&mut self, cell: u32) {
        self.blocked[cell as usize] = true;
    }

    /// Clears a cell a building stood on. Cliffs under it stay blocked.
    pub(crate) fn unblock(&mut self, cell: u32) {
        self.blocked[cell as usize] = self.impassable[cell as usize];
    }

    pub fn is_blocked(&self, cell: u32) -> bool {
        self.blocked[cell as usize]
    }

    /// Blocked flags, row-major, for drawing.
    pub fn blocked(&self) -> &[bool] {
        &self.blocked
    }

    /// The cell containing `p`; points off the map count as the nearest edge cell.
    pub fn cell_at(&self, p: FVec2) -> u32 {
        let last = self.cells as i64 - 1;
        let i = (p.x / self.cell_size).floor_int().clamp(0, last) as u32;
        let j = (p.y / self.cell_size).floor_int().clamp(0, last) as u32;
        j * self.cells + i
    }

    pub fn centre(&self, cell: u32) -> FVec2 {
        let (i, j) = (cell % self.cells, cell / self.cells);
        let half = self.cell_size * Fixed::HALF;
        FVec2::new(self.cell_size * Fixed::from_int(i as i32) + half, self.cell_size * Fixed::from_int(j as i32) + half)
    }

    pub fn is_walkable(&self, p: FVec2) -> bool {
        !self.is_blocked(self.cell_at(p))
    }

    /// The walkable cell nearest `cell` (itself if walkable), or `None` if the
    /// whole map is blocked.
    pub fn nearest_walkable(&self, cell: u32) -> Option<u32> {
        self.nearest(cell, |_| true)
    }

    /// The walkable cell nearest `cell` that also passes `accept`. Searches
    /// outward ring by ring; within the first ring that has one, the closest
    /// by straight-line distance wins, then the lowest index.
    pub fn nearest(&self, cell: u32, accept: impl Fn(u32) -> bool) -> Option<u32> {
        let (ci, cj) = ((cell % self.cells) as i32, (cell / self.cells) as i32);
        let n = self.cells as i32;
        for r in 0..n {
            let mut best: Option<(i32, u32)> = None;
            for j in (cj - r).max(0)..=(cj + r).min(n - 1) {
                for i in (ci - r).max(0)..=(ci + r).min(n - 1) {
                    if (i - ci).abs().max((j - cj).abs()) != r {
                        continue;
                    }
                    let c = (j * n + i) as u32;
                    if self.blocked[c as usize] || !accept(c) {
                        continue;
                    }
                    let d = (i - ci) * (i - ci) + (j - cj) * (j - cj);
                    if best.is_none_or(|(bd, bc)| (d, c) < (bd, bc)) {
                        best = Some((d, c));
                    }
                }
            }
            if let Some((_, c)) = best {
                return Some(c);
            }
        }
        None
    }

    /// Whether a unit can walk the straight line from `a` to `b`, sampled
    /// every half cell.
    pub fn line_clear(&self, a: FVec2, b: FVec2) -> bool {
        let d = b - a;
        let samples = (d.length() / (self.cell_size * Fixed::HALF)).floor_int().max(0) as i32 + 1;
        let step = d * (Fixed::ONE / Fixed::from_int(samples));
        let mut p = a;
        for _ in 0..samples {
            p += step;
            if !self.is_walkable(p) {
                return false;
            }
        }
        true
    }

    /// Walkable neighbours of `cell` and the cost of stepping to each.
    /// A diagonal step needs both straight cells beside it walkable, so units
    /// never squeeze between two blocked corners.
    fn neighbours(&self, cell: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        let (i, j) = ((cell % self.cells) as i32, (cell / self.cells) as i32);
        let n = self.cells as i32;
        let open = move |i: i32, j: i32| i >= 0 && j >= 0 && i < n && j < n && !self.blocked[(j * n + i) as usize];
        STEPS.iter().filter_map(move |&(dx, dy, cost)| {
            let (x, y) = (i + dx, j + dy);
            let corner_ok = cost == STRAIGHT || (open(i + dx, j) && open(i, j + dy));
            (open(x, y) && corner_ok).then_some(((y * n + x) as u32, cost))
        })
    }
}

/// Path costs from every cell to one goal cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowField {
    goal: u32,
    cost: Vec<u32>,
}

impl FlowField {
    /// A field to `goal` that leads nowhere until it is built.
    pub fn unbuilt(grid: &NavGrid, goal: u32) -> FlowField {
        FlowField { goal, cost: vec![UNREACHABLE; grid.len()] }
    }

    /// Dijkstra outward from `goal`. Ties pop in cell order, so the result
    /// depends only on the grid and the goal.
    pub fn build(grid: &NavGrid, goal: u32) -> FlowField {
        let mut cost = vec![UNREACHABLE; grid.len()];
        if grid.is_blocked(goal) {
            return FlowField { goal, cost };
        }
        let mut open = BinaryHeap::new();
        cost[goal as usize] = 0;
        open.push(Reverse((0u32, goal)));
        while let Some(Reverse((c, cell))) = open.pop() {
            if c > cost[cell as usize] {
                continue;
            }
            for (next, step) in grid.neighbours(cell) {
                let through = c + step;
                if through < cost[next as usize] {
                    cost[next as usize] = through;
                    open.push(Reverse((through, next)));
                }
            }
        }
        FlowField { goal, cost }
    }

    pub fn goal(&self) -> u32 {
        self.goal
    }

    pub fn cost(&self, cell: u32) -> u32 {
        self.cost[cell as usize]
    }

    /// The neighbour to walk to from `cell`: the cheapest one, if it is
    /// cheaper than `cell`. `None` at the goal or where the goal can't be reached.
    pub fn next(&self, grid: &NavGrid, cell: u32) -> Option<u32> {
        let here = self.cost(cell);
        if here == UNREACHABLE {
            return None;
        }
        let mut best: Option<(u32, u32)> = None;
        for (n, _) in grid.neighbours(cell) {
            let c = self.cost(n);
            if c < here && best.is_none_or(|(bc, _)| c < bc) {
                best = Some((c, n));
            }
        }
        best.map(|(_, n)| n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid drawn as text: `#` blocked, anything else open. Rows run in +y.
    fn grid(rows: &[&str]) -> NavGrid {
        let cells = rows.len() as u32;
        let blocked = rows.iter().flat_map(|r| r.chars().map(|c| c == '#')).collect();
        NavGrid::from_blocked(cells, Fixed::from_int(2), blocked)
    }

    fn walk(grid: &NavGrid, field: &FlowField, from: u32) -> Vec<u32> {
        let mut path = vec![from];
        while let Some(n) = field.next(grid, *path.last().unwrap()) {
            assert!(!grid.is_blocked(n));
            path.push(n);
            assert!(path.len() < 100, "flow field loops");
        }
        path
    }

    #[test]
    fn flat_ground_is_walkable_and_cliffs_are_not() {
        let mut heights = vec![Fixed::ZERO; 5 * 5];
        // Raise the corner at (2, 2) by 5 m over 2 m cells: every cell touching it is too steep.
        heights[2 * 5 + 2] = Fixed::from_int(5);
        let terrain = Terrain::from_heights(4, Fixed::from_int(2), heights);
        let grid = NavGrid::new(&terrain);
        let blocked: Vec<u32> = (0..16).filter(|c| grid.is_blocked(*c)).collect();
        assert_eq!(blocked, vec![5, 6, 9, 10]);
    }

    #[test]
    fn a_slope_just_under_the_limit_is_walkable() {
        // Rising 1.9 m per 2 m cell eastward: 0.95, under the 1.0 limit.
        let heights = (0..9).map(|k| Fixed::from_ratio(19 * (k % 3), 10)).collect();
        let grid = NavGrid::new(&Terrain::from_heights(2, Fixed::from_int(2), heights));
        assert!(grid.blocked().iter().all(|b| !b));
    }

    #[test]
    fn costs_count_straight_and_diagonal_steps() {
        let g = grid(&["....", "....", "....", "...."]);
        let f = FlowField::build(&g, 0);
        assert_eq!(f.cost(0), 0);
        assert_eq!(f.cost(3), 3 * STRAIGHT);
        assert_eq!(f.cost(15), 3 * DIAGONAL);
        assert_eq!(f.cost(7), DIAGONAL + 2 * STRAIGHT);
    }

    #[test]
    fn paths_go_round_a_wall() {
        #[rustfmt::skip]
        let g = grid(&[
            "..#..",
            "..#..",
            "..#..",
            "..#..",
            ".....",
        ]);
        let f = FlowField::build(&g, 4); // top right
        let path = walk(&g, &f, 0); // top left
        assert_eq!(*path.last().unwrap(), 4);
        assert!(path.contains(&22), "must pass through the gap under the wall: {path:?}");
    }

    #[test]
    fn no_squeezing_between_diagonal_blocks() {
        #[rustfmt::skip]
        let g = grid(&[
            ".#.",
            "#..",
            "...",
        ]);
        let f = FlowField::build(&g, 0);
        // (0,0) is sealed off by two blocked cells touching only at a corner.
        assert_eq!(f.cost(4), UNREACHABLE);
        assert_eq!(f.next(&g, 4), None);
    }

    #[test]
    fn unreachable_and_blocked_goals() {
        let g = grid(&["..#.", "..#.", "..#.", "..#."]);
        let f = FlowField::build(&g, 3);
        assert_eq!(f.cost(0), UNREACHABLE);
        assert_eq!(f.cost(7), STRAIGHT);
        let blocked_goal = FlowField::build(&g, 2);
        assert!((0..16).all(|c| blocked_goal.cost(c) == UNREACHABLE));
    }

    #[test]
    fn nearest_walkable_prefers_the_closest_cell() {
        #[rustfmt::skip]
        let g = grid(&[
            "#####",
            "#####",
            "###.#",
            "#####",
            ".####",
        ]);
        assert_eq!(g.nearest_walkable(12), Some(13));
        assert_eq!(g.nearest_walkable(13), Some(13));
        assert_eq!(g.nearest_walkable(0), Some(13), "ring 3 holds (3,2); (0,4) is in ring 4");
        assert_eq!(grid(&["##", "##"]).nearest_walkable(0), None);
    }

    #[test]
    fn line_of_sight_stops_at_blocked_cells() {
        let g = grid(&["....", "..#.", "....", "...."]);
        let at = |x: i32, y: i32| FVec2::from_ints(x, y);
        assert!(g.line_clear(at(1, 1), at(7, 1)));
        assert!(!g.line_clear(at(1, 3), at(7, 3)));
        assert!(g.line_clear(at(1, 5), at(7, 5)));
        assert!(g.line_clear(at(3, 3), at(3, 3)));
    }

    #[test]
    fn cell_lookup_and_centres_agree() {
        let g = grid(&["...", "...", "..."]);
        for c in 0..9 {
            assert_eq!(g.cell_at(g.centre(c)), c);
        }
        assert_eq!(g.cell_at(FVec2::from_ints(-5, 100)), 6, "off-map points clamp to the edge");
    }
}
