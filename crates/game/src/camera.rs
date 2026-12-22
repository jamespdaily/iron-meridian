//! The RTS camera: orbits a focus point on the ground.
//!
//! Zooming in lowers the camera angle for a closer, more cinematic view, and
//! the last of it brings up the horizon; zooming out raises it towards top-down
//! for overview.

use glam::camera::rh::{proj::directx, view};
use glam::{Mat4, Vec2, Vec3};

pub const MIN_DISTANCE: f32 = 20.0;
pub const MAX_DISTANCE: f32 = 420.0;
const PITCH_NEAR: f32 = 35.0;
const PITCH_FAR: f32 = 62.0;
/// How much lower still the angle is at the closest, and the distance it starts from.
const DIP: f32 = 24.0;
const DIP_FROM: f32 = 75.0;
/// How far shadows are drawn when the ground on screen runs to the horizon, metres.
const SHADOW_REACH: f32 = 320.0;
/// The least height the eye keeps over the ground below it, metres.
const EYE_CLEARANCE: f32 = 2.5;
const FOV_Y_DEGREES: f32 = 45.0;
const NEAR_PLANE: f32 = 0.5;
/// Pan speed as a fraction of the camera distance per second.
const PAN_RATE: f32 = 1.1;
const ZOOM_STEP: f32 = 0.88;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RtsCamera {
    /// The ground point the camera looks at, as (x, z).
    pub focus: Vec2,
    /// Height of the ground at `focus`.
    pub focus_height: f32,
    /// Height of the ground under the eye, which stays above it.
    pub eye_ground: f32,
    /// Rotation about the vertical axis, radians. 0 looks towards -z (north).
    pub yaw: f32,
    pub distance: f32,
    /// The square the focus is kept inside, as (x, z) corners.
    pub bounds: (Vec2, Vec2),
}

impl RtsCamera {
    pub fn new(bounds: (Vec2, Vec2)) -> RtsCamera {
        RtsCamera {
            focus: (bounds.0 + bounds.1) / 2.0,
            focus_height: 0.0,
            eye_ground: f32::MIN,
            yaw: 0.0,
            distance: 140.0,
            bounds,
        }
    }

    /// Camera pitch below the horizon, radians, from the zoom level.
    pub fn pitch(&self) -> f32 {
        let t = (self.distance - MIN_DISTANCE) / (MAX_DISTANCE - MIN_DISTANCE);
        let close = ((DIP_FROM - self.distance) / (DIP_FROM - MIN_DISTANCE)).clamp(0.0, 1.0);
        let dip = DIP * close * close * (3.0 - 2.0 * close);
        (PITCH_NEAR + (PITCH_FAR - PITCH_NEAR) * t.clamp(0.0, 1.0) - dip).to_radians()
    }

    /// Unit vector, on the ground, the camera faces.
    pub fn forward(&self) -> Vec2 {
        Vec2::new(-self.yaw.sin(), -self.yaw.cos())
    }

    /// Unit vector, on the ground, to the camera's right.
    pub fn right(&self) -> Vec2 {
        Vec2::new(self.yaw.cos(), -self.yaw.sin())
    }

    pub fn target(&self) -> Vec3 {
        Vec3::new(self.focus.x, self.focus_height, self.focus.y)
    }

    pub fn eye(&self) -> Vec3 {
        let pitch = self.pitch();
        let back = -self.forward() * pitch.cos() * self.distance;
        let eye = self.target() + Vec3::new(back.x, pitch.sin() * self.distance, back.y);
        eye.with_y(eye.y.max(self.eye_ground + EYE_CLEARANCE))
    }

    /// Settles the camera on ground whose height at (x, z) is `height`.
    pub fn stand_on(&mut self, height: impl Fn(Vec2) -> f32) {
        self.focus_height = height(self.focus);
        let eye = self.eye();
        self.eye_ground = height(Vec2::new(eye.x, eye.z));
    }

    /// Moves the focus by `input` (x: right, y: forward, each in -1..=1) over `dt` seconds.
    pub fn pan(&mut self, input: Vec2, dt: f32) {
        let speed = self.distance * PAN_RATE;
        self.focus += (self.right() * input.x + self.forward() * input.y) * speed * dt;
        self.focus = self.focus.clamp(self.bounds.0, self.bounds.1);
    }

    pub fn rotate(&mut self, radians: f32) {
        self.yaw = (self.yaw + radians).rem_euclid(std::f32::consts::TAU);
    }

    /// Positive steps zoom in.
    pub fn zoom(&mut self, steps: f32) {
        self.distance = (self.distance * ZOOM_STEP.powf(steps)).clamp(MIN_DISTANCE, MAX_DISTANCE);
    }

    /// The nearest and furthest the ground on screen can be, metres. Generous
    /// at both ends, because hills rise above the focus and valleys fall below.
    /// Ground near the horizon goes without.
    pub fn shadow_range(&self) -> (f32, f32) {
        let half_fov = (FOV_Y_DEGREES / 2.0).to_radians();
        let height = self.pitch().sin() * self.distance;
        let slant = (self.pitch() - half_fov).sin().max(height / SHADOW_REACH);
        (height * 0.6, height / slant * 1.15)
    }

    /// Projection × view with reverse-Z depth and y-up clip space.
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let proj = directx::perspective_infinite_reverse(FOV_Y_DEGREES.to_radians(), aspect, NEAR_PLANE);
        proj * view::look_at_mat4(self.eye(), self.target(), Vec3::Y)
    }

    /// Where a world point appears on a `size`-pixel screen, origin top left;
    /// `None` if it is behind the camera.
    pub fn project(&self, point: Vec3, size: Vec2) -> Option<Vec2> {
        let clip = self.view_proj(size.x / size.y) * point.extend(1.0);
        if clip.w <= 0.0 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some(Vec2::new((ndc.x + 1.0) * 0.5 * size.x, (1.0 - ndc.y) * 0.5 * size.y))
    }

    /// Centres the view on a ground point, keeping the zoom and rotation.
    pub fn look_at(&mut self, point: Vec2) {
        self.focus = point.clamp(self.bounds.0, self.bounds.1);
    }

    /// The world-space ray through a point on screen, `ndc` in -1..=1 with +y up.
    pub fn ray(&self, ndc: Vec2, aspect: f32) -> (Vec3, Vec3) {
        let inv = self.view_proj(aspect).inverse();
        // Reverse-Z: depth 1 is the near plane; 0.5 is a point further along the same ray.
        let near = inv.project_point3(ndc.extend(1.0));
        let further = inv.project_point3(ndc.extend(0.5));
        (near, (further - near).normalize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> RtsCamera {
        RtsCamera::new((Vec2::ZERO, Vec2::splat(500.0)))
    }

    #[test]
    fn eye_is_behind_and_above_the_focus() {
        let c = camera();
        let eye = c.eye();
        assert!(eye.y > c.focus_height);
        assert!(eye.z > c.focus.y, "yaw 0 looks towards -z, so the eye sits at +z");
        assert!(((eye - c.target()).length() - c.distance).abs() < 1e-3);
    }

    #[test]
    fn panning_forward_follows_the_view_direction() {
        let mut c = camera();
        c.rotate(std::f32::consts::FRAC_PI_2); // now facing -x
        let before = c.focus;
        c.pan(Vec2::new(0.0, 1.0), 0.1);
        assert!(c.focus.x < before.x && (c.focus.y - before.y).abs() < 1e-3);
    }

    #[test]
    fn focus_stays_inside_the_bounds() {
        let mut c = camera();
        c.pan(Vec2::new(-1.0, -1.0), 1000.0);
        assert_eq!(c.focus, Vec2::new(0.0, 500.0));
    }

    #[test]
    fn zoom_is_clamped_and_changes_pitch() {
        let mut c = camera();
        c.zoom(100.0);
        assert_eq!(c.distance, MIN_DISTANCE);
        let close_pitch = c.pitch();
        c.zoom(-100.0);
        assert_eq!(c.distance, MAX_DISTANCE);
        assert!(c.pitch() > close_pitch, "zoomed out looks more steeply down");
    }

    #[test]
    fn the_horizon_shows_from_close_up_only() {
        let mut c = camera();
        let top = |c: &RtsCamera| c.ray(Vec2::Y, 16.0 / 9.0).1.y;
        c.distance = MIN_DISTANCE;
        assert!(top(&c) > 0.05, "sky above the horizon");
        c.distance = 100.0;
        assert!(top(&c) < 0.0, "only ground");
    }

    #[test]
    fn zooming_in_always_lowers_the_angle() {
        let mut c = camera();
        let mut last = f32::MAX;
        for distance in (MIN_DISTANCE as u32..=MAX_DISTANCE as u32).rev() {
            c.distance = distance as f32;
            assert!(c.pitch() < last, "at {distance} m");
            last = c.pitch();
        }
    }

    #[test]
    fn the_eye_stays_out_of_a_hillside() {
        let mut c = camera();
        c.distance = MIN_DISTANCE;
        // The ground climbs steeply behind the camera.
        let hill = |p: Vec2| (p.y - c.focus.y).max(0.0) * 2.0;
        let mut on_hill = c;
        on_hill.stand_on(hill);
        let eye = on_hill.eye();
        assert!(eye.y > hill(Vec2::new(eye.x, eye.z)) + 2.0, "{eye}");
        assert!(eye.y > c.eye().y);
    }

    #[test]
    fn centre_of_screen_ray_points_at_the_focus() {
        let c = camera();
        let (origin, dir) = c.ray(Vec2::ZERO, 16.0 / 9.0);
        let to_target = (c.target() - origin).normalize();
        assert!(dir.dot(to_target) > 0.9999, "{dir} vs {to_target}");
    }

    #[test]
    fn projection_puts_the_focus_mid_screen_and_drops_points_behind() {
        let c = camera();
        let size = Vec2::new(1600.0, 900.0);
        let p = c.project(c.target(), size).unwrap();
        assert!((p - size / 2.0).length() < 0.01, "{p}");
        let behind = c.eye() + (c.eye() - c.target());
        assert_eq!(c.project(behind, size), None);
    }

    #[test]
    fn projected_point_round_trips_through_the_picking_ray() {
        let c = camera();
        let size = Vec2::new(1280.0, 720.0);
        let world = c.target() + Vec3::new(30.0, 0.0, -20.0);
        let px = c.project(world, size).unwrap();
        let ndc = Vec2::new(px.x / size.x * 2.0 - 1.0, 1.0 - px.y / size.y * 2.0);
        let (origin, dir) = c.ray(ndc, size.x / size.y);
        let along = (world - origin).dot(dir);
        assert!((origin + dir * along - world).length() < 0.01);
    }

    #[test]
    fn shadows_reach_all_the_ground_on_screen() {
        let mut c = camera();
        for distance in [MIN_DISTANCE, 140.0, MAX_DISTANCE] {
            c.distance = distance;
            let (near, far) = c.shadow_range();
            for y in [-1.0, 1.0] {
                let (origin, dir) = c.ray(Vec2::new(0.0, y), 16.0 / 9.0);
                let to_ground = (origin.y - c.focus_height) / -dir.y;
                let to_ground = if to_ground > 0.0 { to_ground.min(SHADOW_REACH) } else { SHADOW_REACH };
                assert!(near < to_ground && to_ground < far, "{to_ground} m, not within {near}..{far}");
            }
        }
    }

    #[test]
    fn focus_projects_to_the_screen_centre_at_mid_depth() {
        let c = camera();
        let clip = c.view_proj(1.5) * c.target().extend(1.0);
        let ndc = clip.truncate() / clip.w;
        assert!(ndc.x.abs() < 1e-4 && ndc.y.abs() < 1e-4);
        assert!(ndc.z > 0.0 && ndc.z < 1.0, "reverse-Z depth is in (0, 1)");
    }
}
