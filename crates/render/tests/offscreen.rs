//! Renders real frames through Vulkan and checks the pixels.
//!
//! These need a Vulkan device. CI runs them on Mesa's software driver
//! (lavapipe) with the validation layer on; run them locally with
//! `cargo test -p im-render -- --ignored`.

use glam::Vec3;
use glam::camera::rh::{proj::directx, view};
use im_render::{Renderer, SceneView, Target, UiFrame, UnitInstance, egui, mesh};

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

    r.render(&view, &[red_unit], None).unwrap();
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
    r.render(&view, &[], None).unwrap();
    let empty = r.read_pixels().unwrap();

    // 5,000 units behind the camera: more than the initial instance buffer holds.
    let hidden: Vec<UnitInstance> = (0..5_000)
        .map(|i| UnitInstance { centre: [i as f32 * 0.01, 1.0, 200.0], size: 1.0, color: [0.0, 0.0, 1.0, 1.0] })
        .collect();
    r.render(&view, &hidden, None).unwrap();
    r.render(&view, &hidden, None).unwrap(); // both frames in flight grow their buffers
    assert_eq!(r.read_pixels().unwrap(), empty);
    assert_eq!(r.validation_errors(), 0);
}

/// Paints a solid magenta square in the top-left corner with egui.
fn ui_with_square(ctx: &egui::Context) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(W as f32, H as f32))),
        ..Default::default()
    };
    ctx.run_ui(input, |root| {
        egui::Area::new(egui::Id::new("square")).fixed_pos(egui::pos2(0.0, 0.0)).show(root.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 30.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 0.0, egui::Color32::from_rgb(255, 0, 255));
            ui.label("debug");
        });
    })
}

#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn draws_the_ui_over_the_scene_across_frames() {
    let mut r = renderer();
    let view = camera_looking_at(Vec3::new(16.0, 0.0, 16.0), Vec3::new(16.0, 14.0, 30.0));
    let ctx = egui::Context::default();
    // egui fades new areas in over time; the test has no clock, so turn that off.
    ctx.global_style_mut(|style| style.animation_time = 0.0);
    // Several frames: the first uploads the font texture, later ones reuse it,
    // and both frames in flight get used.
    for _ in 0..4 {
        let mut out = ui_with_square(&ctx);
        let primitives = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        let ui = UiFrame {
            primitives: &primitives,
            textures_delta: &mut out.textures_delta,
            pixels_per_point: out.pixels_per_point,
        };
        r.render(&view, &[], Some(ui)).unwrap();
    }
    let pixels = r.read_pixels().unwrap();
    assert_eq!(pixels_at(&pixels, 10, 10), [255, 0, 255, 255], "the UI square is drawn on top");
    let [cr, cg, cb, _] = pixels_at(&pixels, W / 2, H - 2);
    assert!(!(cr > 200 && cg < 50 && cb > 200), "the scene shows outside the UI");
    assert_eq!(r.validation_errors(), 0);
}

fn pixels_at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    pixel(pixels, x, y)
}
