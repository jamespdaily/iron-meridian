//! Which patches of ground get standing grass, and how much. The shader does
//! the rest.

use crate::mesh::MeshData;
use glam::{Mat4, Vec2, Vec3, Vec4};

/// These match grass.wgsl: a patch's side in metres, how many tufts it has when
/// near, and how far off the last of them is.
const PATCH: f32 = 8.0;
const TUFTS: f32 = 900.0;
const REACH: f32 = 85.0;
/// Five blades of nine corners.
pub(crate) const TUFT_VERTICES: u32 = 45;

/// The ground's heights, on a square grid.
pub(crate) struct Heights {
    pub all: Vec<f32>,
    /// Squares along a side.
    pub cells: u32,
    pub size: f32,
}

impl Heights {
    pub fn of(terrain: &MeshData) -> Heights {
        let cells = terrain.vertices.len().isqrt().saturating_sub(1).max(1) as u32;
        let size = terrain.vertices.iter().map(|v| v.position[0]).fold(1.0, f32::max);
        Heights { all: terrain.vertices.iter().map(|v| v.position[1]).collect(), cells, size }
    }

    /// The height of the nearest corner.
    fn near(&self, p: Vec2) -> f32 {
        let at = (p / self.size * self.cells as f32).round().clamp(Vec2::ZERO, Vec2::splat(self.cells as f32));
        self.all.get((at.y as u32 * (self.cells + 1) + at.x as u32) as usize).copied().unwrap_or(0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Patch {
    pub corner: Vec2,
    pub tufts: u32,
}

/// The patches in view with any grass on them, nearest first so they hide the rest.
pub(crate) fn patches(view_proj: Mat4, camera: Vec3, ground: &Heights) -> Vec<Patch> {
    let rows = [0, 1, 3].map(|i| view_proj.row(i));
    let [x, y, w] = rows;
    let sides: [Vec4; 5] = [w + x, w - x, w + y, w - y, w].map(|p| p / p.truncate().length());
    let last = (ground.size / PATCH).ceil() as i32 - 1;
    let range = |c: f32| ((c - REACH) / PATCH).floor().max(0.0) as i32..=(((c + REACH) / PATCH) as i32).min(last);
    let mut found = Vec::new();
    for j in range(camera.z) {
        for i in range(camera.x) {
            let corner = Vec2::new(i as f32, j as f32) * PATCH;
            let middle = corner + PATCH / 2.0;
            let middle = Vec3::new(middle.x, ground.near(middle), middle.y);
            // Half the patch's diagonal, and some for the ground's rise and fall.
            let radius = PATCH * 0.95;
            let near = 1.0 - (middle.distance(camera) - radius).max(0.0) / REACH;
            if near > 0.0 && sides.iter().all(|s| s.dot(middle.extend(1.0)) > -radius) {
                let tufts = (near * near * TUFTS).ceil() as u32;
                found.push((middle.distance_squared(camera), Patch { corner, tufts }));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::camera::rh::{proj::directx, view};

    fn level(side: f32) -> Heights {
        Heights { all: vec![0.0; 9 * 9], cells: 8, size: side }
    }

    fn looking(from: Vec3, to: Vec3) -> Mat4 {
        directx::perspective_infinite_reverse(0.8, 1.6, 0.1) * view::look_at_mat4(from, to, Vec3::Y)
    }

    #[test]
    fn grass_stands_only_where_the_camera_sees_it_and_thins_out_with_distance() {
        let camera = Vec3::new(200.0, 12.0, 200.0);
        let found = patches(looking(camera, Vec3::new(200.0, 0.0, 225.0)), camera, &level(512.0));
        assert!(found.len() > 20, "{} patches", found.len());
        assert!(found.iter().all(|p| p.corner.y > 190.0), "none behind the camera");
        assert!(found.iter().any(|p| p.corner == Vec2::new(200.0, 224.0)), "the one it looks at");
        let (first, last) = (found[0], found[found.len() - 1]);
        assert!(first.tufts > 4 * last.tufts, "{first:?} then {last:?}");
    }

    #[test]
    fn none_is_drawn_from_high_up_or_off_the_map() {
        let high = Vec3::new(200.0, 120.0, 200.0);
        assert_eq!(patches(looking(high, Vec3::new(200.0, 0.0, 230.0)), high, &level(512.0)), []);
        let edge = Vec3::new(30.0, 10.0, 30.0);
        let found = patches(looking(edge, Vec3::new(0.0, 0.0, 0.0)), edge, &level(32.0));
        assert!(
            !found.is_empty() && found.iter().all(|p| p.corner.min_element() >= 0.0 && p.corner.max_element() < 32.0)
        );
    }
}
