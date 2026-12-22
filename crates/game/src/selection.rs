//! Which of the local player's units are selected, and control groups.
//!
//! Selection is client-side: it never enters the simulation, only the orders
//! issued to the selected units do.

use glam::Vec2;
use im_ecs::Entity;

pub const GROUPS: usize = 10;

#[derive(Clone, Debug, Default)]
pub struct Selection {
    /// Sorted by entity, no duplicates.
    units: Vec<Entity>,
    groups: [Vec<Entity>; GROUPS],
}

impl Selection {
    pub fn units(&self) -> &[Entity] {
        &self.units
    }

    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }

    pub fn contains(&self, e: Entity) -> bool {
        self.units.binary_search(&e).is_ok()
    }

    /// Replaces the selection, or adds to it when `add` is true (Shift).
    pub fn select(&mut self, units: impl IntoIterator<Item = Entity>, add: bool) {
        if !add {
            self.units.clear();
        }
        self.units.extend(units);
        self.units.sort();
        self.units.dedup();
    }

    pub fn clear(&mut self) {
        self.units.clear();
    }

    /// Drops units that no longer exist from the selection and every group.
    pub fn retain(&mut self, mut alive: impl FnMut(Entity) -> bool) {
        self.units.retain(|e| alive(*e));
        for g in &mut self.groups {
            g.retain(|e| alive(*e));
        }
    }

    pub fn group(&self, group: usize) -> &[Entity] {
        &self.groups[group]
    }

    pub fn assign_group(&mut self, group: usize) {
        self.groups[group] = self.units.clone();
    }

    /// Selects group `group`. Returns false (and changes nothing) if it is empty.
    pub fn recall_group(&mut self, group: usize) -> bool {
        if self.groups[group].is_empty() {
            return false;
        }
        self.units = self.groups[group].clone();
        true
    }
}

/// Units whose screen position lies inside the rectangle spanned by `a` and `b`.
pub fn in_rect(units: impl IntoIterator<Item = (Entity, Vec2)>, a: Vec2, b: Vec2) -> Vec<Entity> {
    let (lo, hi) = (a.min(b), a.max(b));
    units.into_iter().filter(|(_, p)| p.cmpge(lo).all() && p.cmple(hi).all()).map(|(e, _)| e).collect()
}

/// The unit nearest `cursor` on screen, if any is within `radius` pixels.
pub fn nearest(units: impl IntoIterator<Item = (Entity, Vec2)>, cursor: Vec2, radius: f32) -> Option<Entity> {
    units
        .into_iter()
        .map(|(e, p)| (e, p.distance_squared(cursor)))
        .filter(|(_, d)| *d <= radius * radius)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(e, _)| e)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(i: u32) -> Entity {
        Entity::from_parts(i, 0)
    }

    #[test]
    fn select_replaces_and_shift_adds_without_duplicates() {
        let mut s = Selection::default();
        s.select([e(3), e(1)], false);
        assert_eq!(s.units(), [e(1), e(3)]);
        s.select([e(2), e(3)], true);
        assert_eq!(s.units(), [e(1), e(2), e(3)]);
        s.select([e(9)], false);
        assert_eq!(s.units(), [e(9)]);
        assert!(s.contains(e(9)) && !s.contains(e(1)));
    }

    #[test]
    fn control_groups_store_and_recall() {
        let mut s = Selection::default();
        s.select([e(1), e(2)], false);
        s.assign_group(1);
        s.select([e(5)], false);
        assert!(s.recall_group(1));
        assert_eq!(s.units(), [e(1), e(2)]);
        assert!(!s.recall_group(4), "an empty group leaves the selection alone");
        assert_eq!(s.units(), [e(1), e(2)]);
    }

    #[test]
    fn dead_units_leave_the_selection_and_groups() {
        let mut s = Selection::default();
        s.select([e(1), e(2), e(3)], false);
        s.assign_group(0);
        s.retain(|u| u != e(2));
        assert_eq!(s.units(), [e(1), e(3)]);
        assert!(s.recall_group(0));
        assert_eq!(s.units(), [e(1), e(3)]);
    }

    #[test]
    fn rectangle_works_dragged_in_any_direction() {
        let pts = [(e(1), Vec2::new(10.0, 10.0)), (e(2), Vec2::new(50.0, 50.0)), (e(3), Vec2::new(200.0, 5.0))];
        assert_eq!(in_rect(pts, Vec2::new(0.0, 0.0), Vec2::new(60.0, 60.0)), [e(1), e(2)]);
        assert_eq!(in_rect(pts, Vec2::new(60.0, 60.0), Vec2::new(0.0, 0.0)), [e(1), e(2)]);
        assert!(in_rect(pts, Vec2::new(300.0, 300.0), Vec2::new(400.0, 400.0)).is_empty());
    }

    #[test]
    fn click_picks_the_closest_unit_within_reach() {
        let pts = [(e(1), Vec2::new(10.0, 10.0)), (e(2), Vec2::new(14.0, 10.0))];
        assert_eq!(nearest(pts, Vec2::new(13.0, 10.0), 8.0), Some(e(2)));
        assert_eq!(nearest(pts, Vec2::new(100.0, 100.0), 8.0), None);
    }
}
