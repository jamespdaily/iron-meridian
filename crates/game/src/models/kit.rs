//! The parts every model is built from: bevelled plates and turned shapes,
//! like the pieces of a tabletop miniature.
//!
//! Models stand on y = 0 and face +z. Every edge is bevelled, because it is
//! the bevels that catch the light and show worn metal at game distance.

use glam::{Affine3A, Quat, Vec2, Vec3};
use im_render::{ModelMesh, ModelVertex};
use std::f32::consts::{FRAC_PI_2, TAU};

/// What weather and use do to a surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ages {
    /// Paint: gets dirty, and chips off edges to bare steel.
    Chips,
    /// Gets dirty.
    Dirt,
    /// Stays as it is.
    Never,
}

/// What a part is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// Linear RGB.
    pub color: [f32; 3],
    /// How much of the owner's colour replaces `color`, 0 to 1.
    pub team: f32,
    pub roughness: f32,
    pub metallic: f32,
    /// How brightly it glows in its own colour.
    pub glow: f32,
    pub ages: Ages,
}

pub const fn paint(color: [f32; 3], team: f32, roughness: f32) -> Paint {
    Paint { color, team, roughness, metallic: 0.0, glow: 0.0, ages: Ages::Chips }
}

pub const fn matte(color: [f32; 3], roughness: f32) -> Paint {
    Paint { ages: Ages::Dirt, ..paint(color, 0.0, roughness) }
}

pub const fn metal(color: [f32; 3], roughness: f32) -> Paint {
    Paint { metallic: 1.0, ages: Ages::Dirt, ..paint(color, 0.0, roughness) }
}

pub const fn glowing(color: [f32; 3], glow: f32) -> Paint {
    Paint { glow, ages: Ages::Never, ..paint(color, 0.0, 0.4) }
}

/// Oil and glass: nothing settles on it.
pub const fn slick(color: [f32; 3], roughness: f32) -> Paint {
    Paint { ages: Ages::Never, ..paint(color, 0.0, roughness) }
}

/// Builds one mesh part by part.
#[derive(Default)]
pub struct Kit {
    mesh: ModelMesh,
    place: Affine3A,
}

impl Kit {
    pub fn new() -> Kit {
        Kit::default()
    }

    pub fn finish(self) -> ModelMesh {
        self.mesh
    }

    /// Builds `parts` moved and turned as a group.
    pub fn at(&mut self, offset: Vec3, turn: Quat, parts: impl FnOnce(&mut Kit)) {
        let outer = self.place;
        self.place = outer * Affine3A::from_rotation_translation(turn, offset);
        parts(self);
        self.place = outer;
    }

    /// Builds `parts` twice: as given (`1.0`), then with `-1.0` for the other side.
    pub fn both_sides(&mut self, mut parts: impl FnMut(&mut Kit, f32)) {
        parts(self, 1.0);
        parts(self, -1.0);
    }

    /// A flat convex face. `normal_hint` says which way is out; `wear` is 1 on
    /// worn edges, and `tread` gives each corner its distance along a track.
    fn face(&mut self, corners: &[Vec3], normal_hint: Vec3, paint: Paint, wear: f32, tread: Option<&[f32]>) {
        // Newell's method: robust even when two corners coincide.
        let n = corners.len();
        let cross: Vec3 = (0..n).map(|i| corners[i].cross(corners[(i + 1) % n])).sum();
        let Some(normal) = cross.try_normalize() else { return };
        let flip = normal.dot(normal_hint) < 0.0;
        let normal = if flip { -normal } else { normal };
        let base = self.mesh.vertices.len() as u32;
        for (i, c) in corners.iter().enumerate() {
            self.vertex(*c, normal, paint, wear, tread.map_or(-1.0, |t| t[i]));
        }
        for i in 1..n as u32 - 1 {
            let (b, c) = if flip { (i + 1, i) } else { (i, i + 1) };
            self.mesh.indices.extend([base, base + b, base + c]);
        }
    }

    fn vertex(&mut self, p: Vec3, normal: Vec3, paint: Paint, wear: f32, tread: f32) {
        let [r, g, b] = paint.color;
        let wear = match paint.ages {
            Ages::Chips => wear,
            Ages::Dirt => 0.0,
            Ages::Never => -1.0,
        };
        self.mesh.vertices.push(ModelVertex {
            position: self.place.transform_point3(p).to_array(),
            normal: self.place.transform_vector3(normal).to_array(),
            color: [r, g, b, paint.team],
            surface: [paint.roughness, paint.metallic, paint.glow, wear],
            tread,
        });
    }

    /// A convex outline in (z, y), stretched sideways over `x` with bevelled rims.
    pub fn slab(&mut self, outline: &[Vec2], x: (f32, f32), bevel: f32, paint: Paint) {
        self.stretch(outline, x, bevel, paint, false);
    }

    fn stretch(&mut self, outline: &[Vec2], (x0, x1): (f32, f32), bevel: f32, paint: Paint, tread: bool) {
        let n = outline.len();
        let middle = outline.iter().sum::<Vec2>() / n as f32;
        let small = inset(outline, bevel);
        let at = |x: f32, p: Vec2| Vec3::new(x, p.y, p.x);
        let mut along = 0.0;
        for i in 0..n {
            let (a, b) = (outline[i], outline[(i + 1) % n]);
            let (sa, sb) = (small[i], small[(i + 1) % n]);
            let out = at(0.0, (a + b) / 2.0 - middle);
            let length = a.distance(b);
            let run = [along, along + length, along + length, along];
            along += length;
            // A short edge between longer ones is itself a bevel.
            let wear = if !tread && length < bevel * 1.6 { 1.0 } else { 0.0 };
            let wall = [at(x0 + bevel, a), at(x0 + bevel, b), at(x1 - bevel, b), at(x1 - bevel, a)];
            self.face(&wall, out, paint, wear, tread.then_some(&run[..]));
            for (rim, cap, side) in [(x0 + bevel, x0, -1.0), (x1 - bevel, x1, 1.0)] {
                let corners = [at(rim, a), at(rim, b), at(cap, sb), at(cap, sa)];
                self.face(&corners, out + Vec3::X * side * out.length(), paint, 1.0, None);
            }
        }
        for (cap, side) in [(x0, Vec3::NEG_X), (x1, Vec3::X)] {
            let corners: Vec<Vec3> = small.iter().map(|p| at(cap, *p)).collect();
            self.face(&corners, side, paint, 0.0, None);
        }
    }

    /// A bevelled box from its centre and full size.
    pub fn block(&mut self, centre: Vec3, size: Vec3, bevel: f32, paint: Paint) {
        let b = bevel.min(size.min_element() * 0.45);
        let (h, c) = (size / 2.0, Vec2::new(centre.z, centre.y));
        let (z, y) = (h.z, h.y);
        let outline =
            [(-z + b, -y), (z - b, -y), (z, -y + b), (z, y - b), (z - b, y), (-z + b, y), (-z, y - b), (-z, -y + b)]
                .map(|(a, b)| c + Vec2::new(a, b));
        self.stretch(&outline, (centre.x - h.x, centre.x + h.x), b, paint, false);
    }

    /// A caterpillar track: a loop `length` by `height` on the ground, centred on x and z.
    pub fn track(&mut self, x: f32, width: f32, length: f32, height: f32, paint: Paint) {
        let r = height / 2.0;
        let reach = length / 2.0 - r;
        let end = |z: f32, from: f32| {
            (0..=6).map(move |i| {
                let turn = from + i as f32 / 6.0 * TAU / 2.0;
                Vec2::new(z + r * turn.cos(), r + r * turn.sin())
            })
        };
        let outline: Vec<Vec2> = end(reach, -FRAC_PI_2).chain(end(-reach, FRAC_PI_2)).collect();
        self.stretch(&outline, (x - width / 2.0, x + width / 2.0), 0.03, paint, true);
    }

    /// A shape turned on a lathe about the y axis: `profile` is (radius, y)
    /// going up its outside. Ends with a radius are closed.
    pub fn turned(&mut self, profile: &[(f32, f32)], sides: u32, paint: Paint) {
        self.hoop(profile, sides, paint);
        for (end, out) in [(profile[0], Vec3::NEG_Y), (profile[profile.len() - 1], Vec3::Y)] {
            if end.0 > 0.0 {
                let rim = |i: u32| spoke(i, sides) * end.0 + Vec3::Y * end.1;
                let corners: Vec<Vec3> = (0..sides).map(rim).collect();
                self.face(&corners, out, paint, 0.0, None);
            }
        }
    }

    /// Like [`Kit::turned`], with its ends left open.
    pub fn hoop(&mut self, profile: &[(f32, f32)], sides: u32, paint: Paint) {
        for pair in profile.windows(2) {
            let ((r0, y0), (r1, y1)) = (pair[0], pair[1]);
            // Out is square to the outline: up the outside, that is to the right.
            let slope = Vec2::new(y1 - y0, r0 - r1).normalize_or_zero();
            let narrow = Vec2::new(r1 - r0, y1 - y0).length() < 0.07 && r0 > 0.0 && r1 > 0.0;
            let base = self.mesh.vertices.len() as u32;
            for i in 0..=sides {
                let s = spoke(i, sides);
                let normal = (s * slope.x + Vec3::Y * slope.y).normalize_or(Vec3::Y);
                for (r, y) in [(r0, y0), (r1, y1)] {
                    self.vertex(s * r + Vec3::Y * y, normal, paint, narrow as u32 as f32, -1.0);
                }
            }
            for i in 0..sides {
                let a = base + i * 2;
                if r0 > 0.0 {
                    self.mesh.indices.extend([a, a + 2, a + 1]);
                }
                if r1 > 0.0 {
                    self.mesh.indices.extend([a + 1, a + 2, a + 3]);
                }
            }
        }
    }

    /// A plain rod between two points.
    pub fn rod(&mut self, from: Vec3, to: Vec3, radius: f32, sides: u32, paint: Paint) {
        let along = to - from;
        self.at(from, Quat::from_rotation_arc(Vec3::Y, along.normalize()), |k| {
            k.turned(&[(radius, 0.0), (radius, along.length())], sides, paint);
        });
    }

    /// A wheel or disc facing sideways, centred on `centre`.
    pub fn wheel(&mut self, centre: Vec3, radius: f32, width: f32, paint: Paint) {
        let (h, b) = (width / 2.0, (radius * 0.12).min(width * 0.3));
        self.at(centre, Quat::from_rotation_z(-FRAC_PI_2), |k| {
            k.turned(&[(radius - b, -h), (radius, -h + b), (radius, h - b), (radius - b, h)], 14, paint);
        });
    }
}

/// The way out to corner `i` of a `sides`-sided circle about y.
fn spoke(i: u32, sides: u32) -> Vec3 {
    let a = i as f32 / sides as f32 * TAU;
    Vec3::new(a.sin(), 0.0, a.cos())
}

/// Moves every edge of a convex counter-clockwise or clockwise outline inwards by `by`.
fn inset(outline: &[Vec2], by: f32) -> Vec<Vec2> {
    let n = outline.len();
    let middle = outline.iter().sum::<Vec2>() / n as f32;
    let edge = |i: usize| {
        let (a, b) = (outline[i % n], outline[(i + 1) % n]);
        let mut inward = (b - a).perp().normalize_or_zero();
        if inward.dot(middle - a) < 0.0 {
            inward = -inward;
        }
        (a + inward * by, b - a)
    };
    (0..n)
        .map(|i| {
            // Where the two moved edges at this corner now meet.
            let ((p, d), (q, e)) = (edge(i + n - 1), edge(i));
            let cross = d.perp_dot(e);
            if cross.abs() < 1e-6 { q } else { p + d * ((q - p).perp_dot(e) / cross) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Paint = matte([0.5; 3], 0.5);

    /// Every triangle must wind counter-clockwise around its normal and face away from `inside`.
    fn assert_faces_out(mesh: &ModelMesh, inside: Vec3) {
        assert!(!mesh.indices.is_empty());
        for tri in mesh.indices.chunks(3) {
            let v = |k: usize| mesh.vertices[tri[k] as usize];
            let p = |k: usize| Vec3::from(v(k).position);
            let face = (p(1) - p(0)).cross(p(2) - p(0));
            assert!(face.length() > 1e-9, "sliver");
            assert!(face.dot(Vec3::from(v(0).normal)) > 0.0, "winds against its normal at {}", p(0));
            assert!(face.dot((p(0) + p(1) + p(2)) / 3.0 - inside) > 0.0, "faces inwards at {}", p(0));
        }
    }

    #[test]
    fn a_block_fills_its_size_and_faces_out() {
        let mut k = Kit::new();
        let (centre, size) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(2.0, 1.0, 4.0));
        k.block(centre, size, 0.1, PLAIN);
        let m = k.finish();
        assert_faces_out(&m, centre);
        let at = |f: fn(Vec3, Vec3) -> Vec3| m.vertices.iter().map(|v| Vec3::from(v.position)).reduce(f).unwrap();
        assert!((at(Vec3::min) - (centre - size / 2.0)).length() < 1e-5);
        assert!((at(Vec3::max) - (centre + size / 2.0)).length() < 1e-5);
    }

    #[test]
    fn turned_shapes_and_tracks_face_out() {
        let mut k = Kit::new();
        k.turned(&[(0.5, 0.0), (1.0, 0.5), (1.0, 1.5), (0.0, 2.0)], 12, PLAIN);
        assert_faces_out(&k.finish(), Vec3::Y);
        let mut k = Kit::new();
        k.track(0.0, 0.5, 3.0, 0.8, PLAIN);
        let m = k.finish();
        assert_faces_out(&m, Vec3::Y * 0.4);
        assert!(m.vertices.iter().any(|v| v.tread > 6.0), "the tread runs all the way round");
        assert!(m.vertices.iter().all(|v| v.position[1] > -1e-5), "it stands on the ground");
    }

    #[test]
    fn groups_place_their_parts_and_then_let_go() {
        let mut k = Kit::new();
        k.at(Vec3::X * 5.0, Quat::from_rotation_y(FRAC_PI_2), |k| {
            k.block(Vec3::Z, Vec3::splat(0.5), 0.05, PLAIN);
        });
        let turned = k.mesh.vertices.len();
        k.block(Vec3::ZERO, Vec3::splat(0.5), 0.05, PLAIN);
        let centre = |v: &[ModelVertex]| v.iter().map(|v| Vec3::from(v.position)).sum::<Vec3>() / v.len() as f32;
        assert!((centre(&k.mesh.vertices[..turned]) - Vec3::new(6.0, 0.0, 0.0)).length() < 1e-4);
        assert!(centre(&k.mesh.vertices[turned..]).length() < 1e-4);
    }
}
