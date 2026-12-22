//! Renders real frames through Vulkan and checks the pixels.
//!
//! These need a Vulkan device. CI runs them on Mesa's software driver
//! (lavapipe) with the validation layer on; run them locally with
//! `cargo test -p im-render -- --ignored`.

use bytemuck::Zeroable;
use glam::camera::rh::{proj::directx, view};
use glam::{Affine3A, Mat4, Quat, Vec3, vec2};
use im_render::{
    DrawList, EguiFrame, Figure, FigureCopy, FigureMesh, FigureVertex, Ground, GroundMaterial, Light, Mark, MeshData,
    ModelInstance, ModelMesh, ModelVertex, Particle, Renderer, SceneView, Target, Texture, UiFrame, egui, mesh,
};
use im_ui::{Art, Brush, Canvas, Color};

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
    renderer_with(&[])
}

fn renderer_with(figures: &[Figure]) -> Renderer {
    let _ = env_logger::builder().is_test(true).try_init();
    // A flat 32 m square at height 0.
    let ground = mesh::heightfield(&vec![0.0; 17 * 17], 16, 2.0);
    let soil = || GroundMaterial::plain([110, 100, 70]);
    let materials = Ground { turf: soil(), mud: soil(), gravel: soil(), rock: soil() };
    let r = Renderer::new(
        Target::Offscreen { size: (W, H) },
        &ground,
        &MeshData::default(),
        &materials,
        &[ModelMesh::default(), cube()],
        figures,
    )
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
    let mut red_unit = boxes([(Vec3::new(16.0, 1.5, 16.0), 3.0, [0.8, 0.05, 0.03])]);

    r.render(&view, &mut red_unit, None).unwrap();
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
    r.render(&view, &mut DrawList::default(), None).unwrap();
    let empty = r.read_pixels().unwrap();

    // 5,000 units behind the camera: more than the initial instance buffer holds.
    let mut hidden = boxes((0..5_000).map(|i| (Vec3::new(i as f32 * 0.01, 1.0, 200.0), 1.0, [0.0, 0.0, 1.0])));
    r.render(&view, &mut hidden, None).unwrap();
    r.render(&view, &mut hidden, None).unwrap(); // both frames in flight grow their buffers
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
    let mut unit = boxes([(Vec3::new(16.0, 5.0, 16.0), 2.0, [0.2; 3])]);
    let (shaded, open) = (Vec3::new(21.0, 0.0, 16.0), Vec3::new(11.0, 0.0, 16.0));

    r.render(&view, &mut DrawList::default(), None).unwrap();
    let without = r.read_pixels().unwrap();
    r.render(&view, &mut unit, None).unwrap();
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
        r.render(&view, &mut DrawList::default(), None).unwrap();
    }
    let names: Vec<_> = r.gpu_times().iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["marks", "shadows", "depth", "occlusion", "scene", "bloom", "tone map"]);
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
        let egui = EguiFrame {
            primitives: &primitives,
            textures_delta: &mut out.textures_delta,
            pixels_per_point: out.pixels_per_point,
        };
        let ui = UiFrame { canvas: &Canvas::default(), egui };
        r.render(&view, &mut DrawList::default(), Some(ui)).unwrap();
    }
    let pixels = r.read_pixels().unwrap();
    assert_eq!(pixel(&pixels, 10, 10), [255, 0, 255, 255], "the UI square is drawn on top");
    let [cr, cg, cb, _] = pixel(&pixels, W / 2, H - 2);
    assert!(!(cr > 200 && cg < 50 && cb > 200), "the scene shows outside the UI");
    assert_eq!(r.validation_errors(), 0);
}

/// Mean brightness of the pixels around where `p` shows.
fn brightness(pixels: &[u8], view: &SceneView, p: Vec3) -> f32 {
    let ndc = view.view_proj.project_point3(p);
    let (x, y) = (((ndc.x + 1.0) * 0.5 * W as f32) as u32, ((1.0 - ndc.y) * 0.5 * H as f32) as u32);
    let patch = (0..9).flat_map(|i| pixel(pixels, x + i % 3 - 1, y + i / 3 - 1)[..3].to_vec());
    patch.map(|c| c as f32).sum::<f32>() / 27.0
}

fn smoke(at: Vec3) -> Particle {
    Particle {
        position: at.to_array(),
        radius: 1.5,
        reach: [0.0; 3],
        turn: 0.0,
        color: [0.0; 3],
        opacity: 1.0,
        heat: 0.0,
        age: 0.0,
        seed: 0.0,
        glow: 0.0,
    }
}

#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn smoke_hides_what_is_behind_it_but_not_what_is_in_front() {
    let mut r = renderer();
    let middle = Vec3::new(16.0, 2.0, 16.0);
    let view = camera_looking_at(middle, Vec3::new(16.0, 14.0, 30.0));
    let mut look = |scene: &mut DrawList| {
        r.render(&view, scene, None).unwrap();
        let seen = brightness(&r.read_pixels().unwrap(), &view, middle);
        assert_eq!(r.validation_errors(), 0);
        seen
    };
    let towards = (view.camera_position - middle).normalize();
    let unit = || boxes([(middle, 2.0, [0.7; 3])]);
    let bare = look(&mut unit());
    let mut veiled = unit();
    veiled.particles.push(smoke(middle + towards * 4.0));
    let mut behind = unit();
    behind.particles.push(smoke(middle - towards * 4.0));
    let (veiled, behind) = (look(&mut veiled), look(&mut behind));
    assert!(veiled < bare * 0.75, "smoke in front darkens it: {bare} to {veiled}");
    assert!((behind - bare).abs() < 3.0, "smoke behind does not show: {bare} to {behind}");
}

#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn a_light_reaches_the_ground_near_it_and_no_further_than_its_radius() {
    let mut r = renderer();
    let mut view = camera_looking_at(Vec3::new(16.0, 0.0, 16.0), Vec3::new(16.0, 24.0, 28.0));
    view.sun_direction = Vec3::new(-1.0, 0.15, 0.0); // dusk, so it shows
    let (near, far) = (Vec3::new(14.0, 0.0, 16.0), Vec3::new(24.0, 0.0, 16.0));
    r.render(&view, &mut DrawList::default(), None).unwrap();
    let before = r.read_pixels().unwrap();
    let mut lit = DrawList::default();
    lit.lights.push(Light::new([14.0, 1.5, 16.0], 6.0, [24.0, 12.0, 4.0]));
    r.render(&view, &mut lit, None).unwrap();
    let after = r.read_pixels().unwrap();
    let at = |pixels: &[u8], p| brightness(pixels, &view, p);
    assert!(at(&after, near) > at(&before, near) + 15.0, "{} to {}", at(&before, near), at(&after, near));
    assert!((at(&after, far) - at(&before, far)).abs() < 3.0, "{} to {}", at(&before, far), at(&after, far));
    assert_eq!(r.validation_errors(), 0);
}

#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn a_scorch_lands_where_it_is_put_and_stays() {
    let mut r = renderer();
    let view = camera_looking_at(Vec3::new(16.0, 0.0, 16.0), Vec3::new(16.0, 24.0, 28.0));
    // Off centre both ways, so a flipped axis would show.
    let (burnt, clean) = (Vec3::new(12.0, 0.0, 13.0), Vec3::new(20.0, 0.0, 19.0));
    r.render(&view, &mut DrawList::default(), None).unwrap();
    let before = r.read_pixels().unwrap();
    let mut scene = DrawList::default();
    let (half, seed) = ([3.0; 2], 0.0);
    scene.marks.push(Mark { centre: [burnt.x, burnt.z], half, heading: 0.0, strength: 1.0, seed, track: 0.0 });
    r.render(&view, &mut scene, None).unwrap();
    assert!(scene.marks.is_empty(), "drawn marks are taken");
    for _ in 0..3 {
        r.render(&view, &mut scene, None).unwrap();
    }
    let after = r.read_pixels().unwrap();
    let at = |pixels: &[u8], p| brightness(pixels, &view, p);
    assert!(at(&after, burnt) < at(&before, burnt) * 0.7, "{} to {}", at(&before, burnt), at(&after, burnt));
    assert!((at(&after, clean) - at(&before, clean)).abs() < 3.0);
    assert_eq!(r.validation_errors(), 0);
}

/// Seen from the sun's own direction, rounding takes a cosine past 1. That once
/// made one pixel NaN, and bloom spread it into a black block.
#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn looking_straight_down_the_sunlight_leaves_no_black_pixels() {
    let mut r = renderer();
    let middle = Vec3::new(16.0, 0.0, 16.0);
    let sun = Vec3::new(0.4, 1.0, 0.3).normalize();
    // The very middle of the picture is where four pixels meet; this puts it in one.
    let half_a_pixel = Mat4::from_translation(Vec3::new(1.0 / W as f32, -1.0 / H as f32, 0.0));
    for step in 0..40 {
        let sunward = middle + sun * (12.0 + step as f32 * 0.37);
        let view = camera_looking_at(middle, sunward);
        let view = SceneView { sun_direction: sun, view_proj: half_a_pixel * view.view_proj, ..view };
        r.render(&view, &mut DrawList::default(), None).unwrap();
        let pixels = r.read_pixels().unwrap();
        let black = pixels.chunks(4).filter(|p| p[..3] == [0; 3]).count();
        assert_eq!(black, 0, "from {sunward}");
    }
    assert_eq!(r.validation_errors(), 0);
}

/// What `canvas` looks like over an empty scene.
fn drawn(r: &mut Renderer, canvas: &Canvas) -> Vec<u8> {
    let view = camera_looking_at(Vec3::new(16.0, 0.0, 16.0), Vec3::new(16.0, 14.0, 30.0));
    let egui = EguiFrame { primitives: &[], textures_delta: &mut Default::default(), pixels_per_point: 1.0 };
    r.render(&view, &mut DrawList::default(), Some(UiFrame { canvas, egui })).unwrap();
    r.read_pixels().unwrap()
}

#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn draws_the_games_ui_in_its_own_colours_and_clips_it() {
    let mut r = renderer();
    let art = Art::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/ui").as_ref()).unwrap();
    r.load_ui(&art).unwrap();
    let mut canvas = Canvas::default();
    canvas.begin(vec2(W as f32, H as f32));
    let rect = |l: f32, t: f32, r: f32, b: f32| [vec2(l, t), vec2(r, t), vec2(r, b), vec2(l, b)];
    let (yellow, black) = (Color::hex(0xf2c511), Color::hex(0x000000));
    canvas.fill(&rect(0.0, 0.0, 160.0, 120.0), black);
    canvas.fill(&rect(10.0, 10.0, 50.0, 50.0), yellow);
    canvas.clip(vec2(60.0, 10.0), vec2(80.0, 30.0));
    canvas.fill(&rect(60.0, 10.0, 100.0, 50.0), yellow);
    canvas.unclip();
    let slot = art.picture("poster_bloc").unwrap();
    canvas.fill(&rect(110.0, 10.0, 150.0, 66.0), Brush::Picture(slot, vec2(110.0, 10.0), vec2(150.0, 66.0)));
    canvas.text(&art, "archivo", 60.0, 60.0, vec2(10.0, 55.0), "I", yellow);
    let pixels = drawn(&mut r, &canvas);
    let near = |x, y, want: [u8; 3]| {
        let got = pixel(&pixels, x, y);
        assert!((0..3).all(|c| got[c].abs_diff(want[c]) <= 1), "at {x},{y}: {got:?}, not {want:?}");
    };
    near(30, 30, [0xf2, 0xc5, 0x11]);
    near(5, 30, [0, 0, 0]);
    near(70, 20, [0xf2, 0xc5, 0x11]);
    near(90, 20, [0, 0, 0]);
    near(70, 40, [0, 0, 0]);
    let row = |y: u32, from: u32, to: u32| (from..to).map(move |x| (x, y));
    let lit = |at: (u32, u32)| pixel(&pixels, at.0, at.1)[0] > 120;
    let poster = (10..66).flat_map(|y| row(y, 110, 150)).filter(|p| lit(*p)).count();
    assert!(poster > 200, "the poster shows: {poster} bright pixels");
    let stem = row(85, 8, 40).filter(|p| lit(*p)).count();
    assert!((4..14).contains(&stem), "an I is one stem across: {stem} bright pixels");
    assert_eq!(r.validation_errors(), 0);
}

/// Two 2 m boxes with a bone each, all owner's paint. The right-hand one is a
/// track whose next link is 2 m higher.
fn two_boxes() -> Figure {
    let cube = cube();
    let mut mesh = FigureMesh::default();
    for (bone, x) in [(0, -2.0), (1, 2.0)] {
        let first = mesh.vertices.len() as u32;
        mesh.vertices.extend(cube.vertices.iter().map(|v| {
            let [a, b, c] = v.normal.map(|n| (n * 32767.0) as i16);
            FigureVertex {
                position: [v.position[0] * 2.0 + x, v.position[1] * 2.0, v.position[2] * 2.0],
                normal: [a, b, c, 0],
                tangent: [b, c, a, 32767],
                bones: [bone, 0, 0, 0],
                weights: [255, 0, 0, 0],
                // 2.0 as a half-precision float.
                slide: [0, if bone == 1 { 0x4000 } else { 0 }, 0, 0],
                slide_normal: [v.normal[0], v.normal[1], v.normal[2], 0.0].map(|n| (n * 127.0) as i8),
                ..FigureVertex::zeroed()
            }
        }));
        mesh.indices.extend(cube.indices.iter().map(|i| first + i));
    }
    let plain = |texel: [u8; 4]| Texture { size: (1, 1), levels: vec![texel.to_vec()] };
    Figure {
        details: vec![mesh],
        color: plain([127, 127, 127, 255]),
        normal: plain([128, 128, 0, 255]),
        surface: plain([255, 200, 0, 255]),
    }
}

#[test]
#[ignore = "needs a Vulkan device; CI runs it on lavapipe"]
fn a_figure_wears_its_owners_paint_and_moves_with_its_bones_and_tracks() {
    let mut r = renderer_with(&[two_boxes()]);
    let view = camera_looking_at(Vec3::new(16.0, 1.0, 16.0), Vec3::new(16.0, 6.0, 30.0));
    let mut red = |up: [f32; 2], links: f32| {
        let mut list = DrawList::default();
        let position = Vec3::new(16.0, 1.0, 16.0);
        let team = [0.8, 0.05, 0.03];
        let copy = FigureCopy { position, team, links, tint: [0.0; 4], seed: 0.0 };
        let bones = up.map(|y| Affine3A::from_translation(position + Vec3::Y * y));
        list.push_figure(0, copy, &bones);
        r.render(&view, &mut list, None).unwrap();
        let pixels = r.read_pixels().unwrap();
        assert_eq!(r.validation_errors(), 0);
        // The middle row of what is red, in the left and right halves of the picture.
        [0..W / 2, W / 2..W].map(|columns| {
            let rows = (0..H).flat_map(|y| columns.clone().map(move |x| (x, y)));
            let red: Vec<u32> = rows
                .filter(|(x, y)| {
                    let [r, g, b, _] = pixel(&pixels, *x, *y).map(u32::from);
                    r > 60 && r > 2 * g.max(b)
                })
                .map(|(_, y)| y)
                .collect();
            assert!(red.len() > 100, "each half shows a red box");
            red.iter().sum::<u32>() as f32 / red.len() as f32
        })
    };
    let [left, right] = red([0.0, 0.0], 0.0);
    assert!((left - right).abs() < 3.0, "side by side: {left} {right}");
    let [stays, lifted] = red([0.0, 2.0], 0.0);
    assert!((stays - left).abs() < 3.0 && lifted < right - 10.0, "only the second bone rose: {stays} {lifted}");
    let [stays, slid] = red([0.0, 0.0], 0.5);
    assert!((stays - left).abs() < 3.0 && slid < right - 5.0, "only the track slid: {stays} {slid}");
    let [_, round] = red([0.0, 0.0], 3.0);
    assert!((round - right).abs() < 1.0, "a whole number of links looks the same");
}
