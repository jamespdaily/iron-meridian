/// A handle to an entity. The generation makes a stale handle to a recycled
/// slot compare unequal to the slot's new occupant.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Entity {
    index: u32,
    generation: u32,
}

impl Entity {
    pub const fn index(self) -> u32 {
        self.index
    }

    pub const fn generation(self) -> u32 {
        self.generation
    }

    /// Rebuilds a handle from its parts, e.g. when decoding a command.
    pub const fn from_parts(index: u32, generation: u32) -> Entity {
        Entity { index, generation }
    }
}

/// Allocates entity handles. Freed slots are reused last-in, first-out, which
/// is deterministic given the same sequence of spawns and despawns.
#[derive(Clone, Debug, Default)]
pub struct Entities {
    generations: Vec<u32>,
    alive: Vec<bool>,
    free: Vec<u32>,
    live_count: usize,
}

impl Entities {
    pub fn new() -> Entities {
        Entities::default()
    }

    pub fn spawn(&mut self) -> Entity {
        self.live_count += 1;
        if let Some(index) = self.free.pop() {
            let i = index as usize;
            self.alive[i] = true;
            Entity { index, generation: self.generations[i] }
        } else {
            let index = u32::try_from(self.generations.len()).expect("entity index space exhausted");
            self.generations.push(0);
            self.alive.push(true);
            Entity { index, generation: 0 }
        }
    }

    /// Returns false if the entity was already dead.
    pub fn despawn(&mut self, e: Entity) -> bool {
        if !self.is_alive(e) {
            return false;
        }
        let i = e.index as usize;
        self.alive[i] = false;
        self.generations[i] = self.generations[i].wrapping_add(1);
        self.free.push(e.index);
        self.live_count -= 1;
        true
    }

    pub fn is_alive(&self, e: Entity) -> bool {
        let i = e.index as usize;
        i < self.alive.len() && self.alive[i] && self.generations[i] == e.generation
    }

    pub fn len(&self) -> usize {
        self.live_count
    }

    pub fn is_empty(&self) -> bool {
        self.live_count == 0
    }

    /// Live entities in index order.
    pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
        self.alive
            .iter()
            .enumerate()
            .filter(|(_, alive)| **alive)
            .map(|(i, _)| Entity { index: i as u32, generation: self.generations[i] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_gives_fresh_indices() {
        let mut es = Entities::new();
        let a = es.spawn();
        let b = es.spawn();
        assert_ne!(a, b);
        assert_eq!(es.len(), 2);
        assert!(es.is_alive(a) && es.is_alive(b));
    }

    #[test]
    fn despawned_slot_is_reused_with_a_new_generation() {
        let mut es = Entities::new();
        let a = es.spawn();
        assert!(es.despawn(a));
        let b = es.spawn();
        assert_eq!(b.index(), a.index());
        assert_ne!(b.generation(), a.generation());
        assert!(!es.is_alive(a), "stale handle must not resolve to the new entity");
        assert!(es.is_alive(b));
    }

    #[test]
    fn double_despawn_is_refused() {
        let mut es = Entities::new();
        let a = es.spawn();
        assert!(es.despawn(a));
        assert!(!es.despawn(a));
        assert_eq!(es.len(), 0);
    }

    #[test]
    fn iter_lists_live_entities_in_index_order() {
        let mut es = Entities::new();
        let a = es.spawn();
        let b = es.spawn();
        let c = es.spawn();
        es.despawn(b);
        assert_eq!(es.iter().collect::<Vec<_>>(), vec![a, c]);
    }
}
