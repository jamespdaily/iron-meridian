//! Renders real frames through Vulkan and checks the pixels.
//!
//! These need a Vulkan device. CI runs them on Mesa's software driver
//! (lavapipe) with the validation layer on; run them locally with
//! `cargo test -p im-render -- --ignored`.

use glam::Vec3;
use glam::camera::rh::{proj::directx, view};
use im_render::{Renderer, SceneView, Target, UnitInstance, mesh};

const W: u32 = 160;
const H: u32 = 120;

fn camera_looking_at(target: Vec3, eye: Vec3) -> SceneView {
    // Y-up clip space: the shader compiler flips Y for Vulkan.
    let proj = directx::perspective_infinite_reverse(50f32.to_radians(), W as f32 / H as f32, 0.5);
    SceneView {
        view_proj: proj * view::look_at_mat4(eye, target, Vec3::Y),
        camera_position: eye,
        sun_direction: Vec3::new(0.4, 1.0, 0.3),
        fog_density: 0.0,
    }
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * W + x) * 4) as usize;
    pixels[i..i + 4].try_into().unwrap()
}

fn renderer() -> Renderer {
    let _ = env_logger::builder().is_test(true).try_init();
    // A flat 32 m square at height 0.
    let ground = mesh::heightfield(&vec![0.0; 17 * 17], 16, 2.0);
    let r = Renderer::new(Target::Offscreen { size: (W, H) }, &ground).expect("a Vulkan device");
    if std::env::var("IM_VALIDATION").as_deref() == Ok("1") {
        assert!(r.validation_enabled(), "IM_VALIDATION=1 but the validation layer did not load");
    }
    r
}

#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn draws_terrain_and_a_unit_with_no_validation_errors() {
    let mut r = renderer();
    let view = camera_looking_at(Vec3::new(16.0, 0.0, 16.0), Vec3::new(16.0, 14.0, 30.0));
    let red_unit = UnitInstance { centre: [16.0, 1.5, 16.0], size: 3.0, color: [0.8, 0.05, 0.03, 1.0] };

    r.render(&view, &[red_unit]).unwrap();
    let pixels = r.read_pixels().unwrap();
    assert_eq!(pixels.len(), (W * H * 4) as usize);

    let [cr, cg, cb, _] = pixel(&pixels, W / 2, H / 2);
    assert!(cr > 2 * cg.max(cb), "the unit in the centre is red, got {:?}", (cr, cg, cb));

    let sky = pixel(&pixels, W / 2, 1);
    let ground = pixel(&pixels, W / 2, H - 2);
    assert_ne!(sky, ground, "the top row shows sky and the bottom row shows terrain");

    assert_eq!(r.validation_errors(), 0, "the validation layer reported errors (see the log)");
}

#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn units_behind_the_camera_are_not_drawn_and_the_buffer_grows() {
    let mut r = renderer();
    let view = camera_looking_at(Vec3::new(16.0, 0.0, 16.0), Vec3::new(16.0, 14.0, 30.0));
    r.render(&view, &[]).unwrap();
    let empty = r.read_pixels().unwrap();

    // 5,000 units behind the camera: more than the initial instance buffer holds.
    let hidden: Vec<UnitInstance> = (0..5_000)
        .map(|i| UnitInstance { centre: [i as f32 * 0.01, 1.0, 200.0], size: 1.0, color: [0.0, 0.0, 1.0, 1.0] })
        .collect();
    r.render(&view, &hidden).unwrap();
    r.render(&view, &hidden).unwrap(); // both frames in flight grow their buffers
    assert_eq!(r.read_pixels().unwrap(), empty);
    assert_eq!(r.validation_errors(), 0);
}
