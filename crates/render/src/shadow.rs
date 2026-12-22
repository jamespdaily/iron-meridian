//! Fits the sun's shadow cascades to what the camera sees.
//!
//! The view is cut into slices by distance and each gets its own shadow map,
//! so shadows are sharp up close and still reach the far edge of the screen.
//! Each map covers a sphere around its slice and moves in whole texels, so
//! shadow edges don't crawl when the camera pans or turns.

use glam::{Mat4, Vec2, Vec3, Vec4};

pub const CASCADES: usize = 4;
/// Pixels along one cascade's square map. The four share one atlas image.
pub const CASCADE_SIZE: u32 = 2048;
pub const ATLAS_SIZE: u32 = CASCADE_SIZE * 2;
/// How far towards the sun something can stand and still cast into view, metres.
const CASTER_REACH: f32 = 220.0;
/// 0 spaces the slices evenly, 1 by equal ratios.
const LOG_SPACING: f32 = 0.7;

#[derive(Clone, Copy, Debug)]
pub struct Cascades {
    /// World to each cascade's clip space, with reverse-Z depth like the camera's.
    pub view_proj: [Mat4; CASCADES],
    /// The size of one shadow texel, metres.
    pub texel: [f32; CASCADES],
}

/// The distances that cut `near..far` into slices.
fn splits(near: f32, far: f32) -> [f32; CASCADES + 1] {
    std::array::from_fn(|i| {
        let t = i as f32 / CASCADES as f32;
        let log = near * (far / near).powf(t);
        let even = near + (far - near) * t;
        even + (log - even) * LOG_SPACING
    })
}

/// `view_proj` is an infinite reverse-Z camera; `range` is the span of
/// distances from it, in metres, that need shadows. `sun` is a unit vector.
pub fn fit(view_proj: Mat4, sun: Vec3, range: (f32, f32)) -> Cascades {
    let inverse = view_proj.inverse();
    // This projection writes near / distance as depth.
    let near_plane = view_proj.row(2).w;
    let at = |ndc: Vec2, distance: f32| inverse.project_point3(ndc.extend(near_plane / distance));
    let splits = splits(range.0, range.1);

    let right = Vec3::Y.cross(sun).try_normalize().unwrap_or(Vec3::X);
    let up = sun.cross(right);
    let mut cascades = Cascades { view_proj: [Mat4::IDENTITY; CASCADES], texel: [0.0; CASCADES] };
    for i in 0..CASCADES {
        let corners: [Vec3; 8] = std::array::from_fn(|k| {
            let ndc = Vec2::new(if k & 1 == 0 { -1.0 } else { 1.0 }, if k & 2 == 0 { -1.0 } else { 1.0 });
            at(ndc, splits[i + (k >> 2)])
        });
        let centre = corners.iter().sum::<Vec3>() / 8.0;
        let radius = corners.iter().map(|c| c.distance(centre)).fold(0.0, f32::max);
        // Rounded, so float noise doesn't resize the map from frame to frame.
        let radius = (radius * 8.0).ceil() / 8.0;
        let texel = 2.0 * radius / CASCADE_SIZE as f32;
        let snap = |v: f32| (v / texel).round() * texel;
        let (x, y, z) = (snap(centre.dot(right)), snap(centre.dot(up)), centre.dot(sun));
        // Depth 1 at the far reach towards the sun, 0 on the far side of the slice.
        let low = z - radius;
        let depth = 2.0 * radius + CASTER_REACH;
        cascades.view_proj[i] = Mat4::from_cols(
            (right / radius).extend(-x / radius),
            (up / radius).extend(-y / radius),
            (sun / depth).extend(-low / depth),
            Vec4::W,
        )
        .transpose();
        cascades.texel[i] = texel;
    }
    cascades
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::camera::rh::{proj::directx, view};

    const SUN: Vec3 = Vec3::new(0.6, 0.64, 0.48);

    fn camera(eye: Vec3) -> Mat4 {
        directx::perspective_infinite_reverse(0.8, 1.6, 0.5)
            * view::look_to_mat4(eye, Vec3::new(0.0, -0.6, -0.8), Vec3::Y)
    }

    #[test]
    fn slices_cover_the_range_and_grow() {
        let s = splits(20.0, 300.0);
        assert!((s[0] - 20.0).abs() < 1e-3 && (s[CASCADES] - 300.0).abs() < 1e-3);
        for w in s.windows(3) {
            assert!(w[1] - w[0] < w[2] - w[1], "{s:?}");
        }
    }

    #[test]
    fn every_visible_point_in_range_falls_inside_a_cascade() {
        let vp = camera(Vec3::new(50.0, 80.0, 90.0));
        let c = fit(vp, SUN, (30.0, 300.0));
        let inverse = vp.inverse();
        for distance in [30.5, 60.0, 120.0, 299.0] {
            for ndc in [Vec2::ZERO, Vec2::new(-0.99, 0.99), Vec2::new(0.99, -0.99)] {
                let p = inverse.project_point3(ndc.extend(0.5 / distance));
                let inside = c.view_proj.iter().any(|m| {
                    let q = m.project_point3(p);
                    q.x.abs() <= 1.0 && q.y.abs() <= 1.0 && (0.0..=1.0).contains(&q.z)
                });
                assert!(inside, "{ndc} at {distance} m");
            }
        }
    }

    #[test]
    fn nearer_the_sun_is_greater_depth() {
        let c = fit(camera(Vec3::new(0.0, 80.0, 0.0)), SUN, (30.0, 300.0));
        let p = Vec3::new(0.0, 0.0, -60.0);
        let (low, high) = (c.view_proj[1].project_point3(p), c.view_proj[1].project_point3(p + SUN * 20.0));
        assert!(high.z > low.z);
        assert!((high.truncate() - low.truncate()).length() < 1e-4, "straight along the light");
    }

    #[test]
    fn maps_move_in_whole_texels() {
        let a = fit(camera(Vec3::new(50.0, 80.0, 90.0)), SUN, (30.0, 300.0));
        let b = fit(camera(Vec3::new(51.37, 80.0, 88.21)), SUN, (30.0, 300.0));
        for i in 0..CASCADES {
            assert_eq!(a.texel[i], b.texel[i]);
            let moved = b.view_proj[i].project_point3(Vec3::ZERO) - a.view_proj[i].project_point3(Vec3::ZERO);
            for shift in [moved.x, moved.y] {
                let texels = shift * CASCADE_SIZE as f32 / 2.0;
                assert!((texels - texels.round()).abs() < 0.02, "cascade {i} moved {texels} texels");
            }
        }
    }
}
