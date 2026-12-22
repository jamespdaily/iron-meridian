//! Renders real frames through Vulkan and checks the pixels.
//!
//! These need a Vulkan device. CI runs them on Mesa's software driver
//! (lavapipe) with the validation layer on; run them locally with
//! `cargo test -p im-render -- --ignored`.

use glam::camera::rh::{proj::directx, view};
use glam::{Affine3A, Quat, Vec3};
use im_render::{DrawList, ModelInstance, ModelMesh, ModelVertex, Renderer, SceneView, Target, UiFrame, egui, mesh};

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
        shadow_range: (5.0, 60.0),
        time: 0.0,
    }
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * W + x) * 4) as usize;
    pixels[i..i + 4].try_into().unwrap()
}

/// A one-metre cube wholly in its owner's colour.
fn cube() -> ModelMesh {
    let cube = mesh::cube();
    let vertex = |v: &im_render::Vertex| ModelVertex {
        position: v.position,
        normal: v.normal,
        color: [0.0, 0.0, 0.0, 1.0],
        surface: [0.8, 0.0, 0.0, 0.0],
        tread: -1.0,
    };
    ModelMesh { vertices: cube.vertices.iter().map(vertex).collect(), indices: cube.indices }
}

fn boxes(all: impl IntoIterator<Item = (Vec3, f32, [f32; 3])>) -> DrawList {
    let mut list = DrawList::default();
    for (centre, size, color) in all {
        let at = Affine3A::from_scale_rotation_translation(Vec3::splat(size), Quat::IDENTITY, centre);
        list.push(1, ModelInstance::new(at, color));
    }
    list
}

fn renderer() -> Renderer {
    let _ = env_logger::builder().is_test(true).try_init();
    // A flat 32 m square at height 0.
    let ground = mesh::heightfield(&vec![0.0; 17 * 17], 16, 2.0);
    let r = Renderer::new(Target::Offscreen { size: (W, H) }, &ground, &[ModelMesh::default(), cube()])
        .expect("a Vulkan device");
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
    let red_unit = boxes([(Vec3::new(16.0, 1.5, 16.0), 3.0, [0.8, 0.05, 0.03])]);

    r.render(&view, &red_unit, None).unwrap();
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
    r.render(&view, &DrawList::default(), None).unwrap();
    let empty = r.read_pixels().unwrap();

    // 5,000 units behind the camera: more than the initial instance buffer holds.
    let hidden = boxes((0..5_000).map(|i| (Vec3::new(i as f32 * 0.01, 1.0, 200.0), 1.0, [0.0, 0.0, 1.0])));
    r.render(&view, &hidden, None).unwrap();
    r.render(&view, &hidden, None).unwrap(); // both frames in flight grow their buffers
    assert_eq!(r.read_pixels().unwrap(), empty);
    assert_eq!(r.validation_errors(), 0);
}

#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn a_unit_shades_the_ground_away_from_the_sun_and_nowhere_else() {
    let mut r = renderer();
    let mut view = camera_looking_at(Vec3::new(16.0, 0.0, 16.0), Vec3::new(16.0, 24.0, 28.0));
    // Low in the west, so the shadow falls east (+x, to the right on screen).
    view.sun_direction = Vec3::new(-1.0, 1.0, 0.0);
    let at = |view: &SceneView, p: Vec3| {
        let ndc = view.view_proj.project_point3(p);
        (((ndc.x + 1.0) * 0.5 * W as f32) as u32, ((1.0 - ndc.y) * 0.5 * H as f32) as u32)
    };
    // The mean brightness of a few pixels, so the ground's own texture evens out.
    let brightness = |pixels: &[u8], p: Vec3| {
        let (x, y) = at(&view, p);
        let patch = (0..9).flat_map(|i| pixel(pixels, x + i % 3 - 1, y + i / 3 - 1)[..3].to_vec());
        patch.map(|c| c as f32).sum::<f32>() / 27.0
    };
    // 2 m across, 5 m up: its shadow lands 5 m east, out from under it and its occlusion.
    let unit = boxes([(Vec3::new(16.0, 5.0, 16.0), 2.0, [0.2; 3])]);
    let (shaded, open) = (Vec3::new(21.0, 0.0, 16.0), Vec3::new(11.0, 0.0, 16.0));

    r.render(&view, &DrawList::default(), None).unwrap();
    let without = r.read_pixels().unwrap();
    r.render(&view, &unit, None).unwrap();
    let with = r.read_pixels().unwrap();
    let (before, after) = (brightness(&without, shaded), brightness(&with, shaded));
    assert!(after < before * 0.8, "the shadow darkens the ground: {before} to {after}");
    let (before, after) = (brightness(&without, open), brightness(&with, open));
    assert!((after - before).abs() < 4.0, "the sunny side is unchanged: {before} to {after}");
    assert_eq!(r.validation_errors(), 0);
}

#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn reports_gpu_time_for_each_pass_once_a_frame_has_finished() {
    let mut r = renderer();
    let view = camera_looking_at(Vec3::new(16.0, 0.0, 16.0), Vec3::new(16.0, 14.0, 30.0));
    assert!(r.gpu_times().is_empty());
    // Two frames in flight: the third reads back the first.
    for _ in 0..3 {
        r.render(&view, &DrawList::default(), None).unwrap();
    }
    let names: Vec<_> = r.gpu_times().iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["shadows", "depth", "occlusion", "scene", "bloom", "tone map"]);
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
        r.render(&view, &DrawList::default(), Some(ui)).unwrap();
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
