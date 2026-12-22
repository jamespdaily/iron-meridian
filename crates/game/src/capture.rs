//! Screenshots and films: the same scripted scenes, without a window.

use crate::front::{self, Front, Stage};
use crate::play::{Game, LOCAL_PLAYER, army_centre, ground};
use crate::{Framing, Options};
use anyhow::{Context, Result};
use glam::Vec2;
use im_audio::{Audio, Tape};
use im_ecs::Entity;
use im_game::{horizon, models};
use im_render::{EguiFrame, Renderer, SceneView, Target, UiFrame, egui};
use im_sim::{BuildingKind, Order, UnitKind};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

/// Ticks a match may take to be photographed at its end.
const LONGEST_MATCH: u64 = 60_000;

/// Runs `options.ticks` ticks, renders one frame offscreen and writes it as a PNG.
///
/// In a match the factory and HQ are given work and the factory is left
/// selected, so the HUD shows, and the camera looks over the base. In a
/// battle the local army attack-moves at the enemy and both armies are framed.
pub fn screenshot(options: &Options, path: &Path) -> Result<()> {
    let mut game = Game::new(options);
    play_scene(&mut game, options);
    if options.screen.as_deref() == Some("over") {
        while !game.is_over() && game.world.tick() < LONGEST_MATCH {
            game.step();
        }
    }
    render_screenshot(&mut game, options, path)
}

/// Plays `options.ticks` ticks of the scripted match or battle and points the camera.
fn play_scene(game: &mut Game, options: &Options) {
    if options.sim.bases {
        base_screenshot(game, options.ticks);
    } else {
        battle_screenshot(game, options.ticks);
    }
    if let Some(framing) = options.camera {
        frame_by_hand(game, framing);
    }
}

fn frame_by_hand(game: &mut Game, framing: Framing) {
    let camera = &mut game.camera;
    camera.focus = framing.focus.into();
    camera.distance = framing.distance;
    camera.yaw = framing.yaw.to_radians();
    camera.stand_on(|p| game.terrain.height_at(p));
}

/// Frames a second in a film.
const FILM_RATE: u32 = 30;

/// Plays the same scenes as `screenshot`, then films the next `options.seconds`
/// with their sound, the camera moving from `--camera` to `--camera-to`.
/// Writes `path` (.mp4) by way of ffmpeg, and the sound next to it as a .wav.
pub fn film(options: &Options, path: &Path) -> Result<()> {
    let mut game = Game::new(options);
    play_scene(&mut game, options);
    let (w, h) = options.size;
    let size = Vec2::new(w as f32, h as f32);
    let mut front = None;
    if let Some(screen) = &options.screen {
        let mut f = Front::new(&game, Stage::named(screen)?)?;
        game.view(size.x / size.y);
        f.settle(&game, size, options.pointer);
        front = Some(f);
    } else {
        // The film shows the field, not the scripted player's clicks.
        game.selection.clear();
    }
    game.tones.clear();
    game.effects.cues.clear();
    let from = Framing {
        focus: game.camera.focus.to_array(),
        distance: game.camera.distance,
        yaw: game.camera.yaw.to_degrees(),
    };
    let to = options.camera_to.unwrap_or(from);
    let mut renderer = renderer(&game, Target::Offscreen { size: (w, h) })?;
    if let Some(front) = &front {
        renderer.load_ui(&front.ui.art)?;
    }
    let mut audio: Audio<Tape> = Audio::to_tape(options.volume)?;
    let mut heard = Vec::new();
    let mut ffmpeg = std::process::Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba"])
        .args(["-s", &format!("{w}x{h}"), "-r", &FILM_RATE.to_string(), "-i", "-"])
        .args(["-c:v", "libx264", "-crf", "17", "-pix_fmt", "yuv420p"])
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .context("starting ffmpeg, which --film needs")?;
    let mut pipe = ffmpeg.stdin.take().context("ffmpeg's input")?;
    let frames = (options.seconds * FILM_RATE as f32) as u32;
    let dt = Duration::from_secs(1) / FILM_RATE;
    for i in 0..frames {
        for _ in 0..game.clock.advance(dt) {
            game.step();
        }
        let t = i as f32 / frames.max(2) as f32;
        let t = t * t * (3.0 - 2.0 * t);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let focus = [mix(from.focus[0], to.focus[0]), mix(from.focus[1], to.focus[1])];
        frame_by_hand(
            &mut game,
            Framing { focus, distance: mix(from.distance, to.distance), yaw: mix(from.yaw, to.yaw) },
        );
        game.sound(&mut audio, dt.as_secs_f32(), false);
        heard.extend(audio.read(dt.as_secs_f32()));
        let view = game.view(size.x / size.y);
        let mut unused = egui::TexturesDelta::default();
        let ui = front.as_mut().map(|front| {
            front.frame(&game, size, dt.as_secs_f32());
            let egui = EguiFrame { primitives: &[], textures_delta: &mut unused, pixels_per_point: 1.0 };
            UiFrame { canvas: &front.canvas, egui }
        });
        renderer.render(&view, &mut game.drawn, ui)?;
        pipe.write_all(&renderer.read_pixels()?)?;
    }
    drop(pipe);
    anyhow::ensure!(ffmpeg.wait()?.success(), "ffmpeg failed");
    im_audio::write_wav(&path.with_extension("wav"), &heard)?;
    log::info!("filmed {frames} frames to {}", path.display());
    Ok(())
}

fn base_screenshot(game: &mut Game, ticks: u64) {
    let own = |kind| {
        game.cur.buildings.iter().find(|b| b.owner == LOCAL_PLAYER && b.kind == kind).map(|b| (b.entity, b.centre))
    };
    let (Some((factory, base)), Some((hq, hq_at))) = (own(BuildingKind::Factory), own(BuildingKind::Hq)) else {
        return;
    };
    game.issue(Order::Produce { building: hq, kind: UnitKind::Truck });
    for kind in [UnitKind::Rifleman, UnitKind::Tank, UnitKind::Rifleman] {
        game.issue(Order::Produce { building: factory, kind });
    }
    game.selection.select([factory], false);
    for tick in 0..ticks {
        // A second refinery, caught half-built.
        if tick + 210 == ticks
            && let Some(at) = game.world.find_site(LOCAL_PLAYER, BuildingKind::Refinery)
        {
            game.issue(Order::Build { kind: BuildingKind::Refinery, at });
        }
        // A late order, so the shot catches a unit part-built.
        if tick + 100 == ticks {
            game.issue(Order::Produce { building: factory, kind: UnitKind::Tank });
        }
        game.step();
    }
    // Over the base from behind, looking out past the HQ at the deposits.
    let hq_at = Vec2::new(hq_at[0], hq_at[2]);
    let toward = Vec2::new(game.terrain.size() / 2.0, hq_at.y) - hq_at;
    game.camera.yaw = (-toward.x).atan2(-toward.y);
    game.camera.look_at((hq_at + Vec2::new(base[0], base[2])) / 2.0 + toward.normalize_or_zero() * 14.0);
    game.camera.distance = 95.0;
    game.camera.stand_on(|p| game.terrain.height_at(p));
}

fn battle_screenshot(game: &mut Game, ticks: u64) {
    let own: Vec<Entity> = game.cur.units.iter().filter(|u| u.owner == LOCAL_PLAYER).map(|u| u.entity).collect();
    game.selection.select(own.iter().copied(), false);
    let enemy = army_centre(&game.cur, |owner| owner != LOCAL_PLAYER).unwrap_or(Vec2::splat(game.terrain.size() / 2.0));
    let target = ground(enemy);
    game.issue(Order::AttackMove { units: own, target });
    for _ in 0..ticks {
        game.step();
    }
    // Frame both armies: between their centres, pulled back by how far apart they are.
    let a = army_centre(&game.cur, |owner| owner == LOCAL_PLAYER);
    let b = army_centre(&game.cur, |owner| owner != LOCAL_PLAYER);
    let (focus, apart) = match (a, b) {
        (Some(a), Some(b)) => ((a + b) / 2.0, a.distance(b)),
        (Some(c), None) | (None, Some(c)) => (c, 0.0),
        (None, None) => (Vec2::splat(game.terrain.size() / 2.0), 0.0),
    };
    game.camera.look_at(focus);
    game.camera.distance = (apart * 1.1).clamp(90.0, 330.0);
    game.camera.stand_on(|p| game.terrain.height_at(p));
}

fn renderer(game: &Game, target: Target) -> Result<Renderer> {
    let data = front::data()?;
    Renderer::new(
        target,
        &game.terrain.mesh(),
        &horizon::country(&game.terrain),
        &models::ground(&data)?,
        &models::all(),
        &models::figures(&data)?,
    )
}

fn render_screenshot(game: &mut Game, options: &Options, path: &Path) -> Result<()> {
    let size = Vec2::new(options.size.0 as f32, options.size.1 as f32);
    let view = game.view(size.x / size.y);
    let mut front = Front::new(game, Stage::named(options.screen.as_deref().unwrap_or("battle"))?)?;
    front.settle(game, size, options.pointer);
    let mut renderer = renderer(game, Target::Offscreen { size: options.size })?;
    renderer.load_ui(&front.ui.art)?;
    log::info!("rendering on {}", renderer.gpu_name());
    let ctx = egui::Context::default();
    // No clock drives a screenshot, so skip egui's fade-in animations.
    ctx.global_style_mut(|style| style.animation_time = 0.0);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size.x, size.y))),
        ..Default::default()
    };
    // egui lays windows out on the first pass and draws them sized on the second.
    // Texture uploads from both passes are kept, in order.
    let mut first = game.debug_ui(&ctx, input.clone(), &renderer);
    let mut output = game.debug_ui(&ctx, input, &renderer);
    let mut deltas = std::mem::take(&mut first.textures_delta);
    deltas.append(std::mem::take(&mut output.textures_delta));
    output.textures_delta = deltas;
    draw(&mut renderer, game, &view, &front, &ctx, output)?;
    let pixels = renderer.read_pixels()?;
    let errors = renderer.validation_errors();
    write_png(path, options.size, &pixels)?;
    let c = &game.camera;
    log::info!(
        "wrote {} after {} ticks, looking at {:.0},{:.0} from {:.0} m, turned {:.0} degrees",
        path.display(),
        game.world.tick(),
        c.focus.x,
        c.focus.y,
        c.distance,
        c.yaw.to_degrees()
    );
    anyhow::ensure!(errors == 0, "{errors} Vulkan validation errors (see the log)");
    Ok(())
}

fn write_png(path: &Path, (w, h): (u32, u32), rgba: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(())
}

/// Draws one frame: the world, the screens over it, and the debug panel from `output` on top.
pub fn draw(
    renderer: &mut Renderer,
    game: &mut Game,
    view: &SceneView,
    front: &Front,
    ctx: &egui::Context,
    mut output: egui::FullOutput,
) -> Result<()> {
    let primitives = {
        profiling::scope!("tessellate");
        ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point)
    };
    let egui = EguiFrame {
        primitives: &primitives,
        textures_delta: &mut output.textures_delta,
        pixels_per_point: output.pixels_per_point,
    };
    renderer.render(view, &mut game.drawn, Some(UiFrame { canvas: &front.canvas, egui }))
}
