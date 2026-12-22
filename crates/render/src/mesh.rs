//! CPU-side mesh data, built here and uploaded once by the renderer.

use crate::effects::{Light, Mark, Particle};
use crate::figure::{FigureCopy, FigureList};
use bytemuck::{Pod, Zeroable};
use glam::{Affine3A, Mat4, Vec2, Vec3};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

/// Triangles wind counter-clockwise when seen from the side their normals face.
#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    /// Adds another mesh to this one.
    pub fn append(&mut self, other: &MeshData) {
        let first = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|i| i + first));
    }
}

/// One corner of a model. Matches the model shader's vertex inputs.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct ModelVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// Linear RGB, then how much of the owner's colour replaces it (0 to 1).
    pub color: [f32; 4],
    /// Roughness, metallic, glow, and how worn this edge is.
    pub surface: [f32; 4],
    /// Metres along a caterpillar track, or negative if this is not one.
    pub tread: f32,
}

/// A model's triangles, winding as in [`MeshData`].
#[derive(Clone, Debug, Default)]
pub struct ModelMesh {
    pub vertices: Vec<ModelVertex>,
    pub indices: Vec<u32>,
}

/// One copy of a model in the scene. Matches the model shader's instance inputs.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct ModelInstance {
    /// The rows of its transform, which may turn, move and evenly scale.
    pub rows: [[f32; 4]; 3],
    /// The owner's colour (linear RGB), then how far its tracks have run in metres.
    pub team: [f32; 4],
    /// A colour laid over everything, and how strongly (0 to 1).
    pub tint: [f32; 4],
    /// Any number; copies with different ones weather differently.
    pub seed: f32,
}

impl ModelInstance {
    pub fn new(transform: Affine3A, team: [f32; 3]) -> ModelInstance {
        let m = Mat4::from(transform).transpose();
        ModelInstance {
            rows: [m.x_axis.to_array(), m.y_axis.to_array(), m.z_axis.to_array()],
            team: [team[0], team[1], team[2], 0.0],
            tint: [0.0; 4],
            seed: 0.0,
        }
    }

    /// Where the model's origin is.
    pub fn position(&self) -> Vec3 {
        Vec3::new(self.rows[0][3], self.rows[1][3], self.rows[2][3])
    }
}

/// Everything to draw this frame but the terrain, grouped by model.
#[derive(Clone, Debug, Default)]
pub struct DrawList {
    /// Smoke, fire and sparks, in any order.
    pub particles: Vec<Particle>,
    /// Fires and flashes; past a limit only the brightest are drawn.
    pub lights: Vec<Light>,
    /// New marks on the ground. The renderer takes them as it draws them, and
    /// `clear` leaves them, so none is lost if a frame is skipped.
    pub marks: Vec<Mark>,
    by_model: Vec<Vec<ModelInstance>>,
    pub(crate) figures: FigureList,
}

impl DrawList {
    /// Empties the list, keeping its memory for the next frame.
    pub fn clear(&mut self) {
        self.by_model.iter_mut().for_each(Vec::clear);
        self.figures.clear();
        self.particles.clear();
        self.lights.clear();
    }

    /// Adds a copy of the model at `model` in the list the renderer was given.
    pub fn push(&mut self, model: u32, instance: ModelInstance) {
        let model = model as usize;
        if self.by_model.len() <= model {
            self.by_model.resize_with(model + 1, Vec::new);
        }
        self.by_model[model].push(instance);
    }

    /// Adds a copy of the figure at `figure` in the list the renderer was given.
    /// `bones` take each of its bones from where it was built to where it is.
    pub fn push_figure(&mut self, figure: u32, copy: FigureCopy, bones: &[Affine3A]) {
        self.figures.push(figure as usize, copy, bones);
    }

    /// How many copies of a figure there are, and where.
    pub fn figures(&self, figure: u32) -> impl Iterator<Item = &FigureCopy> {
        self.figures.copies.get(figure as usize).into_iter().flatten().map(|(copy, _)| copy)
    }

    /// The copies of each model, by model number.
    pub fn by_model(&self) -> &[Vec<ModelInstance>] {
        &self.by_model
    }

    /// How many copies of models and figures there are.
    pub fn len(&self) -> usize {
        self.by_model.iter().map(Vec::len).sum::<usize>() + self.figures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A grid mesh from `(cells + 1)²` corner heights in row-major order (rows run along +z).
pub fn heightfield(heights: &[f32], cells: u32, cell_size: f32) -> MeshData {
    let side = cells + 1;
    assert_eq!(heights.len(), (side * side) as usize, "heights must cover every grid corner");
    let h = |i: i64, j: i64| {
        let c = |v: i64| v.clamp(0, cells as i64) as u32;
        heights[(c(j) * side + c(i)) as usize]
    };
    let mut vertices = Vec::with_capacity(heights.len());
    for j in 0..side as i64 {
        for i in 0..side as i64 {
            // Central differences, one-sided at the edges.
            let dx = (h(i + 1, j) - h(i - 1, j)) / (cell_size * ((i + 1).min(cells as i64) - (i - 1).max(0)) as f32);
            let dz = (h(i, j + 1) - h(i, j - 1)) / (cell_size * ((j + 1).min(cells as i64) - (j - 1).max(0)) as f32);
            let normal = Vec3::new(-dx, 1.0, -dz).normalize();
            vertices.push(Vertex {
                position: [i as f32 * cell_size, h(i, j), j as f32 * cell_size],
                normal: normal.to_array(),
            });
        }
    }
    let mut indices = Vec::with_capacity((cells * cells * 6) as usize);
    for j in 0..cells {
        for i in 0..cells {
            let a = j * side + i;
            let (b, c, d) = (a + 1, a + side, a + side + 1);
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    MeshData { vertices, indices }
}

/// Ground of height `height` at (x, z) on a grid whose lines lie at `lines` along both axes,
/// leaving out squares where `keep(i, j)` says no.
pub fn ground(lines: &[f32], height: impl Fn(Vec2) -> f32, keep: impl Fn(usize, usize) -> bool) -> MeshData {
    let side = lines.len();
    let grid = |(i, j): (usize, usize)| Vec2::new(lines[i], lines[j]);
    let vertices = (0..side * side).map(|k| {
        let p = grid((k % side, k / side));
        let slope = |by: Vec2| (height(p + by) - height(p - by)) / 2.0;
        Vertex {
            position: [p.x, height(p), p.y],
            normal: Vec3::new(-slope(Vec2::X), 1.0, -slope(Vec2::Y)).normalize().to_array(),
        }
    });
    let mut indices = Vec::new();
    for (j, i) in (0..side - 1).flat_map(|j| (0..side - 1).map(move |i| (j, i))).filter(|(j, i)| keep(*i, *j)) {
        let a = (j * side + i) as u32;
        let (b, c, d) = (a + 1, a + side as u32, a + side as u32 + 1);
        indices.extend_from_slice(&[a, c, b, b, c, d]);
    }
    MeshData { vertices: vertices.collect(), indices }
}

/// A unit cube centred on the origin with flat-shaded faces.
pub fn cube() -> MeshData {
    // (normal, u, v) with u × v = normal, so the corners below wind counter-clockwise.
    let faces = [
        (Vec3::X, Vec3::Y, Vec3::Z),
        (Vec3::NEG_X, Vec3::Z, Vec3::Y),
        (Vec3::Y, Vec3::Z, Vec3::X),
        (Vec3::NEG_Y, Vec3::X, Vec3::Z),
        (Vec3::Z, Vec3::X, Vec3::Y),
        (Vec3::NEG_Z, Vec3::Y, Vec3::X),
    ];
    let mut mesh = MeshData::default();
    for (n, u, v) in faces {
        let base = mesh.vertices.len() as u32;
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = (n + u * su + v * sv) * 0.5;
            mesh.vertices.push(Vertex { position: p.to_array(), normal: n.to_array() });
        }
        mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_faces_point_along_normals(mesh: &MeshData) {
        for tri in mesh.indices.chunks(3) {
            let p = |k: usize| Vec3::from(mesh.vertices[tri[k] as usize].position);
            let face = (p(1) - p(0)).cross(p(2) - p(0));
            let n = Vec3::from(mesh.vertices[tri[0] as usize].normal);
            assert!(face.dot(n) > 0.0, "triangle {tri:?} winds against its normal");
        }
    }

    #[test]
    fn an_instance_keeps_its_transform_and_a_list_groups_by_model() {
        let turn = Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(0.7), Vec3::new(1.0, 2.0, 3.0));
        let i = ModelInstance::new(turn, [0.1, 0.2, 0.3]);
        let p = Vec3::new(4.0, 5.0, 6.0);
        let placed = Vec3::from_array(i.rows.map(|r| glam::Vec4::from(r).dot(p.extend(1.0))));
        assert!((placed - turn.transform_point3(p)).length() < 1e-5);
        assert_eq!(i.position(), Vec3::new(1.0, 2.0, 3.0));

        let mut list = DrawList::default();
        for model in [2, 0, 2] {
            list.push(model, i);
        }
        assert_eq!(list.by_model().iter().map(Vec::len).collect::<Vec<_>>(), [1, 0, 2]);
        list.clear();
        assert!(list.is_empty());
    }

    #[test]
    fn cube_has_six_outward_faces() {
        let m = cube();
        assert_eq!((m.vertices.len(), m.indices.len()), (24, 36));
        assert_faces_point_along_normals(&m);
        for v in &m.vertices {
            assert!(v.position.iter().all(|c| c.abs() == 0.5));
            assert!(Vec3::from(v.position).dot(Vec3::from(v.normal)) > 0.0, "normal points outward");
        }
    }

    #[test]
    fn flat_heightfield_faces_up() {
        let m = heightfield(&[3.0; 25], 4, 2.0);
        assert_eq!((m.vertices.len(), m.indices.len()), (25, 96));
        assert!(m.vertices.iter().all(|v| v.normal == [0.0, 1.0, 0.0] && v.position[1] == 3.0));
        assert_faces_point_along_normals(&m);
        assert_eq!(m.vertices[24].position, [8.0, 3.0, 8.0]);
    }

    #[test]
    fn slope_normal_leans_downhill() {
        // Height rises 1 m per metre along +x: the normal is (-1, 1, 0) normalised.
        let heights: Vec<f32> = (0..9).map(|k| (k % 3) as f32).collect();
        let m = heightfield(&heights, 2, 1.0);
        let n = Vec3::from(m.vertices[4].normal);
        assert!((n - Vec3::new(-1.0, 1.0, 0.0).normalize()).length() < 1e-6, "{n}");
        assert_faces_point_along_normals(&m);
    }
}
