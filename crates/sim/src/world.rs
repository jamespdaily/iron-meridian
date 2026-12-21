//! The simulated world and its tick.

use crate::{Command, TICK_DT, Terrain};
use im_core::{FVec2, Fixed, Pcg32, StateHasher};
use im_ecs::{Entities, Entity, Storage};

#[derive(Clone, Debug)]
pub struct SimConfig {
    pub seed: u64,
    pub unit_count: u32,
    pub terrain_cells: u32,
    pub cell_size: Fixed,
}

impl Default for SimConfig {
    /// A 512 m map with 1,000 units: the Phase 1 benchmark scene.
    fn default() -> Self {
        SimConfig { seed: 1, unit_count: 1000, terrain_cells: 256, cell_size: Fixed::from_int(2) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveMode {
    /// Pick a new random destination on arrival.
    Wander,
    /// Stay at the destination on arrival.
    Hold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mover {
    pub target: FVec2,
    /// Metres per second.
    pub speed: Fixed,
    pub mode: MoveMode,
}

/// Units keep this far from the map edge when wandering.
const EDGE_MARGIN: Fixed = Fixed::from_int(4);
/// Gap between units in a move formation.
const FORMATION_SPACING: Fixed = Fixed::from_int(2);
/// Edge length of a unit's placeholder cube.
const UNIT_SIZE: f32 = 1.2;
const MIN_SPEED: Fixed = Fixed::from_int(3);
const MAX_SPEED: Fixed = Fixed::from_int(8);
/// Number of distinct placeholder colours.
const TINTS: u32 = 4;

pub struct World {
    tick: u64,
    rng: Pcg32,
    terrain: Terrain,
    entities: Entities,
    positions: Storage<FVec2>,
    movers: Storage<Mover>,
    tints: Storage<u8>,
}

impl World {
    pub fn new(config: &SimConfig) -> World {
        let terrain = Terrain::generate(config.seed, config.terrain_cells, config.cell_size);
        let mut world = World {
            tick: 0,
            rng: Pcg32::from_seed(config.seed),
            terrain,
            entities: Entities::new(),
            positions: Storage::new(),
            movers: Storage::new(),
            tints: Storage::new(),
        };
        for _ in 0..config.unit_count {
            let e = world.entities.spawn();
            let at = world.random_point();
            let target = world.random_point();
            let speed = world.rng.range(MIN_SPEED, MAX_SPEED);
            let tint = world.rng.below(TINTS) as u8;
            world.positions.insert(e, at);
            world.movers.insert(e, Mover { target, speed, mode: MoveMode::Wander });
            world.tints.insert(e, tint);
        }
        world
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn terrain(&self) -> &Terrain {
        &self.terrain
    }

    /// Live units in index order.
    pub fn units(&self) -> Vec<Entity> {
        self.entities.iter().collect()
    }

    pub fn position(&self, e: Entity) -> Option<FVec2> {
        self.positions.get(e).copied()
    }

    pub fn mover(&self, e: Entity) -> Option<Mover> {
        self.movers.get(e).copied()
    }

    /// Advances one tick: applies `commands` in order, then runs the systems.
    pub fn step(&mut self, commands: &[Command]) {
        for command in commands {
            self.apply(command);
        }
        self.move_units();
        self.tick += 1;
    }

    fn apply(&mut self, command: &Command) {
        match command {
            Command::MoveTo { units, target } => {
                let target = self.clamp_to_map(*target);
                // Units that died after the order was issued are skipped, which is normal under lockstep.
                let live: Vec<Entity> = units.iter().copied().filter(|e| self.movers.contains(*e)).collect();
                for (slot, e) in live.iter().enumerate() {
                    let spot = self.clamp_to_map(target + formation_offset(slot, live.len()));
                    let mover = self.movers.get_mut(*e).expect("filtered to units with movers");
                    mover.target = spot;
                    mover.mode = MoveMode::Hold;
                }
            }
            Command::Wander { units } => {
                for e in units {
                    if let Some(mover) = self.movers.get_mut(*e) {
                        mover.mode = MoveMode::Wander;
                    }
                }
            }
        }
    }

    fn move_units(&mut self) {
        let (lo, hi) = self.bounds();
        let World { movers, positions, rng, .. } = self;
        for (e, mover) in movers.iter_mut() {
            let Some(pos) = positions.get_mut(e) else { continue };
            let to_target = mover.target - *pos;
            let distance = to_target.length();
            let step = mover.speed * TICK_DT;
            if distance <= step {
                *pos = mover.target;
                if mover.mode == MoveMode::Wander {
                    mover.target = FVec2::new(rng.range(lo.x, hi.x), rng.range(lo.y, hi.y));
                }
            } else {
                *pos += to_target * (step / distance);
            }
        }
    }

    fn bounds(&self) -> (FVec2, FVec2) {
        let far = self.terrain.size() - EDGE_MARGIN;
        (FVec2::new(EDGE_MARGIN, EDGE_MARGIN), FVec2::new(far, far))
    }

    fn clamp_to_map(&self, p: FVec2) -> FVec2 {
        let (lo, hi) = self.bounds();
        p.clamp(lo, hi)
    }

    fn random_point(&mut self) -> FVec2 {
        let (lo, hi) = self.bounds();
        FVec2::new(self.rng.range(lo.x, hi.x), self.rng.range(lo.y, hi.y))
    }

    /// A hash of everything that can change. Peers compare it each tick to detect desyncs.
    pub fn state_hash(&self) -> u64 {
        let mut h = StateHasher::new();
        h.write_u64(self.tick);
        let (state, inc) = self.rng.raw_state();
        h.write_u64(state);
        h.write_u64(inc);
        h.write_u64(self.entities.len() as u64);
        for e in self.entities.iter() {
            h.write_u32(e.index());
            h.write_u32(e.generation());
            if let Some(p) = self.positions.get(e) {
                h.write_fvec2(*p);
            }
            if let Some(m) = self.movers.get(e) {
                h.write_fvec2(m.target);
                h.write_fixed(m.speed);
                h.write_u8(m.mode as u8);
            }
            if let Some(t) = self.tints.get(e) {
                h.write_u8(*t);
            }
        }
        h.finish()
    }

    /// What the renderer needs from this tick, with units in index order.
    pub fn snapshot(&self, out: &mut Snapshot) {
        out.tick = self.tick;
        out.units.clear();
        for e in self.entities.iter() {
            let Some(p) = self.positions.get(e) else { continue };
            let ground = self.terrain.height_at(*p).to_f32();
            out.units.push(UnitView {
                entity: e,
                position: [p.x.to_f32(), ground + UNIT_SIZE / 2.0, p.y.to_f32()],
                size: UNIT_SIZE,
                tint: self.tints.get(e).copied().unwrap_or(0),
            });
        }
    }
}

/// Offset of formation slot `slot` of `count` in a square grid centred on the target.
fn formation_offset(slot: usize, count: usize) -> FVec2 {
    let columns = (Fixed::from_int(count as i32).sqrt().floor_int() as usize).max(1);
    let columns = if columns * columns < count { columns + 1 } else { columns };
    let (col, row) = ((slot % columns) as i32, (slot / columns) as i32);
    let rows = count.div_ceil(columns) as i32;
    let half = |n: i32| Fixed::from_ratio(n - 1, 2);
    FVec2::new(
        (Fixed::from_int(col) - half(columns as i32)) * FORMATION_SPACING,
        (Fixed::from_int(row) - half(rows)) * FORMATION_SPACING,
    )
}

/// One unit as the renderer sees it. Floats are for display only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitView {
    pub entity: Entity,
    /// Centre of the unit in world space: `x` east, `y` up, `z` south.
    pub position: [f32; 3],
    pub size: f32,
    pub tint: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub tick: u64,
    pub units: Vec<UnitView>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formation_is_centred_and_spaced() {
        let offsets: Vec<FVec2> = (0..4).map(|s| formation_offset(s, 4)).collect();
        assert_eq!(
            offsets,
            vec![FVec2::from_ints(-1, -1), FVec2::from_ints(1, -1), FVec2::from_ints(-1, 1), FVec2::from_ints(1, 1)]
        );
        assert_eq!(formation_offset(0, 1), FVec2::ZERO);
    }

    #[test]
    fn formation_slots_are_distinct_for_awkward_counts() {
        for count in [2, 3, 5, 7, 10, 99] {
            let mut seen: Vec<FVec2> = (0..count).map(|s| formation_offset(s, count)).collect();
            seen.sort_by_key(|v| (v.x, v.y));
            seen.dedup();
            assert_eq!(seen.len(), count, "count {count}");
        }
    }
}
