//! What lies past the edge of the map: open country, and the wrecks of the first war on it.
//! It is only scenery. The simulation knows nothing of it.

use crate::models::Figure;
use crate::scene::TerrainView;
use glam::{Affine3A, Quat, Vec2, Vec3};
use im_render::{DrawList, FigureCopy, MeshData, mesh};

/// How far the country runs past the map, metres; haze hides the end of it.
const REACH: f32 = 2600.0;
/// How far past the edge the map's own hills take to give way to the country's.
const BLEND: f32 = 220.0;
/// Each strip of ground past the edge is this much wider than the last.
const GROWTH: f32 = 1.12;

struct Wreck {
    figure: Figure,
    /// Which way it lies from the middle of the map, in degrees clockwise from north.
    bearing: f32,
    /// How far past the edge of the map, metres.
    beyond: f32,
    /// Which way it points, in degrees.
    heading: f32,
    /// How much bigger it is than it was built.
    scale: f32,
}

/// At least one shows whichever way the camera faces.
const WRECKS: [Wreck; 5] = [
    Wreck { figure: Figure::Landship, bearing: 12.0, beyond: 340.0, heading: 68.0, scale: 26.0 },
    Wreck { figure: Figure::Airship, bearing: 288.0, beyond: 300.0, heading: 205.0, scale: 28.0 },
    Wreck { figure: Figure::Airship, bearing: 58.0, beyond: 560.0, heading: 120.0, scale: 34.0 },
    Wreck { figure: Figure::Landship, bearing: 118.0, beyond: 400.0, heading: 200.0, scale: 26.0 },
    Wreck { figure: Figure::Landship, bearing: 205.0, beyond: 470.0, heading: 285.0, scale: 28.0 },
];

/// The ground's height anywhere. On the map it is the map's.
fn height(terrain: &TerrainView, p: Vec2) -> f32 {
    let edge = p.clamp(Vec2::ZERO, Vec2::splat(terrain.size()));
    let past = p.distance(edge);
    let t = (past / BLEND).min(1.0);
    let country = 6.0 * (p.x / 83.0 + 1.3).sin() * (p.y / 97.0).cos()
        + 9.0 * (p.x / 260.0 - p.y / 190.0).sin()
        // Higher hills further off close the view.
        + (past / 1200.0).min(1.0) * 38.0 * (0.6 + (p.x / 410.0).cos() * (p.y / 350.0 + 0.7).sin());
    let map = terrain.height_at(edge);
    let country = country + terrain.shelf();
    map + (country - map) * t * t * (3.0 - 2.0 * t)
}

/// The country round the map. Its inner edge has the map's own corners, so no gap shows.
pub fn country(terrain: &TerrainView) -> MeshData {
    let mut outside = Vec::new();
    let (mut past, mut step) = (0.0, terrain.cell_size());
    while past < REACH {
        past += step;
        step *= GROWTH;
        outside.push(past);
    }
    let inside = (0..=terrain.cells()).map(|i| i as f32 * terrain.cell_size());
    let lines: Vec<f32> =
        outside.iter().rev().map(|d| -d).chain(inside).chain(outside.iter().map(|d| terrain.size() + d)).collect();
    let map = outside.len()..outside.len() + terrain.cells() as usize;
    mesh::ground(&lines, |p| height(terrain, p), |i, j| !(map.contains(&i) && map.contains(&j)))
}

/// Where a wreck lies, standing in the lowest ground under it.
fn place(terrain: &TerrainView, w: &Wreck) -> Affine3A {
    let half = terrain.size() / 2.0;
    let (sin, cos) = w.bearing.to_radians().sin_cos();
    let way = Vec2::new(sin, -cos);
    // The map is square, so its edge is further off towards the corners.
    let at = Vec2::splat(half) + way * (half / sin.abs().max(cos.abs()) + w.beyond);
    let turn = Quat::from_rotation_y(w.heading.to_radians());
    let along = turn * Vec3::Z;
    let under = [-4.0, -2.0, 0.0, 2.0, 4.0].map(|d| at + Vec2::new(along.x, along.z) * d * w.scale);
    let floor = under.map(|p| height(terrain, p)).into_iter().fold(f32::MAX, f32::min);
    Affine3A::from_scale_rotation_translation(Vec3::splat(w.scale), turn, Vec3::new(at.x, floor, at.y))
}

pub fn draw_wrecks(terrain: &TerrainView, out: &mut DrawList) {
    for (i, w) in WRECKS.iter().enumerate() {
        let place = place(terrain, w);
        let copy = FigureCopy {
            position: place.translation.into(),
            // Nobody's: none of their paint is an owner's.
            team: [0.0; 3],
            links: 0.0,
            tint: [0.0; 4],
            seed: i as f32 * 0.37,
        };
        out.push_figure(w.figure as u32, copy, &w.figure.skeleton().pose(place, 0.0, &[]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terrain() -> TerrainView {
        TerrainView::sloping(Vec2::new(0.1, -0.05), 64, 4.0)
    }

    #[test]
    fn the_country_meets_the_map_without_a_gap() {
        let t = terrain();
        let country = country(&t);
        for corner in t.mesh().vertices {
            let [x, _, z] = corner.position;
            if [x, z].iter().any(|v| *v == 0.0 || *v == t.size()) {
                assert!(
                    country.vertices.iter().any(|v| Vec3::from(v.position).distance(corner.position.into()) < 1e-4),
                    "nothing meets {x}, {z}"
                );
            }
        }
    }

    #[test]
    fn the_country_leaves_the_map_alone() {
        let t = terrain();
        let country = country(&t);
        for triangle in country.indices.chunks(3) {
            let corners = triangle.iter().map(|i| Vec3::from(country.vertices[*i as usize].position));
            let middle = corners.sum::<Vec3>() / 3.0;
            let inside = |v: f32| v > 0.0 && v < t.size();
            assert!(!(inside(middle.x) && inside(middle.z)), "{middle} is on the map");
        }
    }

    #[test]
    fn wrecks_lie_off_the_map_and_on_the_ground() {
        let t = terrain();
        for w in &WRECKS {
            let at = Vec3::from(place(&t, w).translation);
            let past = Vec2::new(at.x, at.z).distance(Vec2::new(at.x, at.z).clamp(Vec2::ZERO, Vec2::splat(t.size())));
            assert!(past > 100.0, "{past} m from the map, and it is that long");
            assert!(at.y <= height(&t, Vec2::new(at.x, at.z)));
        }
    }
}
