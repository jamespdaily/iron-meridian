//! CPU-side mesh data, built here and uploaded once by the renderer.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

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
