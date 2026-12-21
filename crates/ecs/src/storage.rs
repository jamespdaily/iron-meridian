use crate::Entity;

/// Components of one type, packed densely. Lookup goes through a sparse
/// index; iteration walks the dense arrays.
#[derive(Clone, Debug)]
pub struct Storage<T> {
    sparse: Vec<Option<u32>>,
    entities: Vec<Entity>,
    data: Vec<T>,
}

impl<T> Default for Storage<T> {
    fn default() -> Self {
        Storage { sparse: Vec::new(), entities: Vec::new(), data: Vec::new() }
    }
}

impl<T> Storage<T> {
    pub fn new() -> Storage<T> {
        Storage::default()
    }

    fn slot(&self, e: Entity) -> Option<usize> {
        let dense = (*self.sparse.get(e.index() as usize)?)? as usize;
        (self.entities[dense] == e).then_some(dense)
    }

    /// Inserts or replaces the component, returning the previous value.
    pub fn insert(&mut self, e: Entity, value: T) -> Option<T> {
        let i = e.index() as usize;
        if i >= self.sparse.len() {
            self.sparse.resize(i + 1, None);
        }
        if let Some(dense) = self.sparse[i] {
            let dense = dense as usize;
            if self.entities[dense] == e {
                return Some(std::mem::replace(&mut self.data[dense], value));
            }
            // A stale entity from a previous generation still holds the slot.
            self.remove_dense(dense);
        }
        self.sparse[i] = Some(self.data.len() as u32);
        self.entities.push(e);
        self.data.push(value);
        None
    }

    pub fn remove(&mut self, e: Entity) -> Option<T> {
        let dense = self.slot(e)?;
        Some(self.remove_dense(dense))
    }

    fn remove_dense(&mut self, dense: usize) -> T {
        let removed = self.entities[dense];
        self.sparse[removed.index() as usize] = None;
        self.entities.swap_remove(dense);
        let value = self.data.swap_remove(dense);
        if let Some(&moved) = self.entities.get(dense) {
            self.sparse[moved.index() as usize] = Some(dense as u32);
        }
        value
    }

    pub fn get(&self, e: Entity) -> Option<&T> {
        self.slot(e).map(|d| &self.data[d])
    }

    pub fn get_mut(&mut self, e: Entity) -> Option<&mut T> {
        self.slot(e).map(|d| &mut self.data[d])
    }

    pub fn contains(&self, e: Entity) -> bool {
        self.slot(e).is_some()
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Dense order: insertion order, changed only by removals.
    pub fn iter(&self) -> impl Iterator<Item = (Entity, &T)> {
        self.entities.iter().copied().zip(self.data.iter())
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (Entity, &mut T)> {
        self.entities.iter().copied().zip(self.data.iter_mut())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Entities;

    #[test]
    fn insert_get_replace_remove() {
        let mut es = Entities::new();
        let a = es.spawn();
        let mut s = Storage::new();
        assert_eq!(s.insert(a, 1), None);
        assert_eq!(s.get(a), Some(&1));
        assert_eq!(s.insert(a, 2), Some(1));
        assert_eq!(s.remove(a), Some(2));
        assert_eq!(s.get(a), None);
        assert!(s.is_empty());
    }

    #[test]
    fn remove_keeps_other_entries_reachable() {
        let mut es = Entities::new();
        let (a, b, c) = (es.spawn(), es.spawn(), es.spawn());
        let mut s = Storage::new();
        s.insert(a, 'a');
        s.insert(b, 'b');
        s.insert(c, 'c');
        s.remove(a);
        assert_eq!(s.get(b), Some(&'b'));
        assert_eq!(s.get(c), Some(&'c'));
        assert_eq!(s.iter().map(|(_, v)| *v).collect::<String>(), "cb");
    }

    #[test]
    fn stale_handle_does_not_see_new_occupant() {
        let mut es = Entities::new();
        let old = es.spawn();
        let mut s = Storage::new();
        s.insert(old, 10);
        es.despawn(old);
        let new = es.spawn();
        assert_eq!(new.index(), old.index());
        assert_eq!(s.insert(new, 20), None, "stale entry is replaced, not returned");
        assert_eq!(s.get(old), None);
        assert_eq!(s.get(new), Some(&20));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn iter_mut_updates_in_place() {
        let mut es = Entities::new();
        let mut s = Storage::new();
        for i in 0..5 {
            s.insert(es.spawn(), i);
        }
        for (_, v) in s.iter_mut() {
            *v *= 10;
        }
        assert_eq!(s.iter().map(|(_, v)| *v).collect::<Vec<_>>(), [0, 10, 20, 30, 40]);
    }
}
