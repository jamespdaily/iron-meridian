//! The window, the main loop and screenshot mode.

use crate::Options;
use anyhow::{Context, Result};
use glam::{Vec2, Vec3};
use im_ecs::Entity;
use im_game::camera::RtsCamera;
use im_game::clock::SimClock;
use im_game::debug_ui::{DebugAction, DebugInfo, DebugPanel, HISTORY};
use im_game::scene::{TerrainView, interpolate};
use im_game::selection::{self, Selection};
use im_render::{Renderer, SceneView, Target, UiFrame, UnitInstance, egui};
use im_sim::{Command, CommandSchedule, INPUT_DELAY_TICKS, Order, PlayerId, Snapshot, World};
use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

const SUN: Vec3 = Vec3::new(0.7, 0.42, 0.45);
const FOG_DENSITY: f32 = 0.0016;
const EDGE_SCROLL_PIXELS: f64 = 6.0;
const ROTATE_RATE: f32 = 1.8;
/// The player at this keyboard. Fixed until there is a lobby.
const LOCAL_PLAYER: PlayerId = 0;
/// A left-button press that moves less than this many pixels is a click, not a box.
const DRAG_THRESHOLD: f32 = 5.0;
/// How far from a unit's centre, in pixels, a click still picks it.
const PICK_RADIUS: f32 = 14.0;
/// Pressing a group key twice within this long centres the camera on the group.
const DOUBLE_TAP: Duration = Duration::from_millis(350);

/// Everything about the running game that does not depend on the window.
struct Game {
    world: World,
    schedule: CommandSchedule,
    clock: SimClock,
    terrain: TerrainView,
    camera: RtsCamera,
    prev: Snapshot,
    cur: Snapshot,
    instances: Vec<UnitInstance>,
    selection: Selection,
    /// Where a left-button drag started and where the cursor is now, in pixels.
    drag: Option<(Vec2, Vec2)>,
    /// The last control group recalled and when, to spot a double tap.
    last_recall: Option<(usize, Instant)>,
    panel: DebugPanel,
    /// Milliseconds per frame, most recent last.
    frame_times: VecDeque<f32>,
    /// Mean simulation tick time over the last stats window, in milliseconds.
    tick_ms: f32,
    fps: f32,
}

impl Game {
    fn new(options: &Options) -> Game {
        let world = World::new(&options.sim);
        let terrain = TerrainView::new(world.terrain());
        let mut cur = Snapshot::default();
        world.snapshot(&mut cur);
        let mut game = Game {
            camera: RtsCamera::new((Vec2::ZERO, Vec2::splat(terrain.size()))),
            world,
            schedule: CommandSchedule::new(),
            clock: SimClock::new(),
            terrain,
            prev: cur.clone(),
            cur,
            instances: Vec::new(),
            selection: Selection::default(),
            drag: None,
            last_recall: None,
            panel: DebugPanel::new(options.debug_ui),
            frame_times: VecDeque::with_capacity(HISTORY),
            tick_ms: 0.0,
            fps: 0.0,
        };
        game.reset_camera();
        game
    }

    /// Over the local army, facing the map centre (and so the enemy).
    fn reset_camera(&mut self) {
        let size = self.terrain.size();
        self.camera = RtsCamera::new((Vec2::ZERO, Vec2::splat(size)));
        let own = self.cur.units.iter().filter(|u| u.owner == LOCAL_PLAYER);
        let (sum, n) = own.fold((Vec2::ZERO, 0.0), |(s, n), u| (s + Vec2::new(u.position[0], u.position[2]), n + 1.0));
        if n > 0.0 {
            let home = sum / n;
            let to_centre = Vec2::splat(size / 2.0) - home;
            // forward() is (-sin yaw, -cos yaw).
            self.camera.yaw = (-to_centre.x).atan2(-to_centre.y);
            self.camera.look_at(home + to_centre.normalize_or_zero() * 40.0);
        }
    }

    fn step(&mut self) {
        profiling::scope!("sim tick");
        let due = self.schedule.take(self.world.tick());
        self.world.step(&due);
        std::mem::swap(&mut self.prev, &mut self.cur);
        self.world.snapshot(&mut self.cur);
        if !self.selection.is_empty() {
            let world = &self.world;
            self.selection.retain(|e| world.owner(e).is_some());
        }
    }

    fn issue(&mut self, order: Order) {
        let command = Command { player: LOCAL_PLAYER, order };
        self.schedule.schedule(self.world.tick() + INPUT_DELAY_TICKS, command);
    }

    /// The local player's units where they were last drawn, in pixels on a
    /// `size` screen. Instances follow the snapshot's unit order.
    fn own_units_on_screen(&self, size: Vec2) -> Vec<(Entity, Vec2)> {
        self.cur
            .units
            .iter()
            .zip(&self.instances)
            .filter(|(u, _)| u.owner == LOCAL_PLAYER)
            .filter_map(|(u, i)| Some((u.entity, self.camera.project(Vec3::from(i.centre), size)?)))
            .collect()
    }

    /// Selects by a click at `a` or a box from `a` to `b`.
    fn select_at(&mut self, a: Vec2, b: Vec2, size: Vec2, add: bool) {
        let units = self.own_units_on_screen(size);
        if a.distance(b) < DRAG_THRESHOLD {
            match selection::nearest(units, b, PICK_RADIUS) {
                Some(e) => self.selection.select([e], add),
                None if !add => self.selection.clear(),
                None => {}
            }
        } else {
            self.selection.select(selection::in_rect(units, a, b), add);
        }
    }

    fn control_group(&mut self, group: usize, assign: bool) {
        if assign {
            self.selection.assign_group(group);
            return;
        }
        if !self.selection.recall_group(group) {
            return;
        }
        let now = Instant::now();
        if let Some((last, at)) = self.last_recall
            && last == group
            && now - at < DOUBLE_TAP
        {
            self.centre_on_selection();
        }
        self.last_recall = Some((group, now));
    }

    fn centre_on_selection(&mut self) {
        let (mut sum, mut n) = (Vec2::ZERO, 0.0);
        for u in self.cur.units.iter().filter(|u| self.selection.contains(u.entity)) {
            sum += Vec2::new(u.position[0], u.position[2]);
            n += 1.0;
        }
        if n > 0.0 {
            self.camera.look_at(sum / n);
        }
    }

    fn view(&mut self, aspect: f32) -> SceneView {
        profiling::scope!("interpolate");
        self.camera.focus_height = self.terrain.height_at(self.camera.focus);
        let selection = &self.selection;
        interpolate(&self.prev, &self.cur, self.clock.alpha(), |e| selection.contains(e), &mut self.instances);
        SceneView {
            view_proj: self.camera.view_proj(aspect),
            camera_position: self.camera.eye(),
            sun_direction: SUN,
            fog_density: FOG_DENSITY,
        }
    }

    /// Builds the debug UI and applies what it asks for.
    fn ui(&mut self, ctx: &egui::Context, input: egui::RawInput, renderer: &Renderer) -> egui::FullOutput {
        profiling::scope!("ui");
        let (width, height) = renderer.extent();
        let times: Vec<f32> = self.frame_times.iter().copied().collect();
        // Hashing the world costs a little, so only while someone can see it.
        let state_hash = if self.panel.open { self.world.state_hash() } else { 0 };
        let info = DebugInfo {
            fps: self.fps,
            frame_times: &times,
            tick_ms: self.tick_ms,
            tick: self.world.tick(),
            units: self.cur.units.len(),
            selected: self.selection.units().len(),
            state_hash,
            gpu: renderer.gpu_name(),
            validation_errors: renderer.validation_enabled().then(|| renderer.validation_errors()),
            resolution: (width, height),
        };
        let mut actions = Vec::new();
        let output = ctx.run_ui(input, |root| {
            actions = self.panel.show(root.ctx(), &info, &self.clock, &self.camera);
            if let Some((a, b)) = self.drag
                && a.distance(b) >= DRAG_THRESHOLD
            {
                draw_drag_box(root.ctx(), a, b);
            }
        });
        for action in actions {
            match action {
                DebugAction::TogglePause => self.clock.paused = !self.clock.paused,
                DebugAction::Step => self.clock.step_once(),
                DebugAction::SetSpeed(s) => self.clock.speed = s,
                DebugAction::ResetCamera => self.reset_camera(),
            }
        }
        output
    }
}

/// Draws one frame, with the UI from `output` on top.
/// The selection box, from pixel corners `a` and `b`.
fn draw_drag_box(ctx: &egui::Context, a: Vec2, b: Vec2) {
    let ppp = ctx.pixels_per_point();
    let rect = egui::Rect::from_two_pos(egui::pos2(a.x / ppp, a.y / ppp), egui::pos2(b.x / ppp, b.y / ppp));
    let painter = ctx.layer_painter(egui::LayerId::background());
    painter.rect_filled(rect, 0.0, egui::Color32::from_rgba_unmultiplied(200, 170, 90, 24));
    painter.rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(1.0, egui::Color32::from_rgb(220, 190, 110)),
        egui::StrokeKind::Inside,
    );
}

fn draw(renderer: &mut Renderer, game: &mut Game, ctx: &egui::Context, mut output: egui::FullOutput) -> Result<()> {
    let (width, height) = renderer.extent();
    let view = game.view(width as f32 / height as f32);
    let primitives = {
        profiling::scope!("tessellate");
        ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point)
    };
    let ui = UiFrame {
        primitives: &primitives,
        textures_delta: &mut output.textures_delta,
        pixels_per_point: output.pixels_per_point,
    };
    renderer.render(&view, &game.instances, Some(ui))
}

/// Runs `options.ticks` ticks, renders one frame offscreen and writes it as a PNG.
///
/// So that selection and movement show, the local army is selected and sent
/// toward the map centre before the first tick.
pub fn screenshot(options: &Options, path: &Path) -> Result<()> {
    let mut game = Game::new(options);
    let own: Vec<Entity> = game.cur.units.iter().filter(|u| u.owner == LOCAL_PLAYER).map(|u| u.entity).collect();
    game.selection.select(own.iter().copied(), false);
    let centre = fixed_from_f32(game.terrain.size() / 2.0);
    game.issue(Order::MoveTo { units: own, target: im_core::FVec2::new(centre, centre) });
    for _ in 0..options.ticks {
        game.step();
    }
    // Pull back far enough to see both armies.
    game.camera.look_at(Vec2::splat(game.terrain.size() / 2.0));
    game.camera.distance = 330.0;
    let mut renderer = Renderer::new(Target::Offscreen { size: options.size }, &game.terrain.mesh())?;
    log::info!("rendering on {}", renderer.gpu_name());
    let ctx = egui::Context::default();
    // No clock drives a screenshot, so skip egui's fade-in animations.
    ctx.global_style_mut(|style| style.animation_time = 0.0);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(options.size.0 as f32, options.size.1 as f32),
        )),
        ..Default::default()
    };
    // egui lays windows out on the first pass and draws them sized on the second.
    // Texture uploads from both passes are kept, in order.
    let mut first = game.ui(&ctx, input.clone(), &renderer);
    let mut output = game.ui(&ctx, input, &renderer);
    let mut deltas = std::mem::take(&mut first.textures_delta);
    deltas.append(std::mem::take(&mut output.textures_delta));
    output.textures_delta = deltas;
    draw(&mut renderer, &mut game, &ctx, output)?;
    let pixels = renderer.read_pixels()?;
    let errors = renderer.validation_errors();
    write_png(path, options.size, &pixels)?;
    log::info!("wrote {} after {} ticks", path.display(), game.world.tick());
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

pub fn run(options: Options) -> Result<()> {
    let event_loop = EventLoop::new()?;
    let mut app = App { game: Game::new(&options), options, running: None, error: None };
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct App {
    options: Options,
    game: Game,
    running: Option<Running>,
    error: Option<anyhow::Error>,
}

/// State that exists while there is a window.
struct Running {
    // Fields drop in order: the renderer's surface must go before its window.
    renderer: Renderer,
    egui_state: egui_winit::State,
    window: Window,
    keys: HashSet<KeyCode>,
    cursor: Option<PhysicalPosition<f64>>,
    modifiers: ModifiersState,
    rotating_from: Option<f64>,
    last_frame: Instant,
    stats: Stats,
}

#[derive(Default)]
struct Stats {
    since: Option<Instant>,
    frames: u32,
    ticks: u32,
    tick_time: Duration,
}

impl App {
    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let attributes = Window::default_attributes()
            .with_title("Iron Meridian")
            .with_inner_size(PhysicalSize::new(self.options.size.0, self.options.size.1));
        let window = event_loop.create_window(attributes)?;
        let size = window.inner_size();
        let renderer = Renderer::new(
            Target::Window {
                display: window.display_handle()?.as_raw(),
                window: window.window_handle()?.as_raw(),
                size: (size.width, size.height),
                vsync: self.options.vsync,
            },
            &self.game.terrain.mesh(),
        )?;
        log::info!("rendering on {}", renderer.gpu_name());
        let ctx = egui::Context::default();
        let egui_state = egui_winit::State::new(
            ctx,
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        self.running = Some(Running {
            renderer,
            egui_state,
            window,
            keys: HashSet::new(),
            cursor: None,
            modifiers: ModifiersState::empty(),
            rotating_from: None,
            last_frame: Instant::now(),
            stats: Stats::default(),
        });
        Ok(())
    }

    fn frame(&mut self) -> Result<()> {
        profiling::scope!("frame");
        let Some(r) = self.running.as_mut() else { return Ok(()) };
        let game = &mut self.game;
        let now = Instant::now();
        let dt = (now - r.last_frame).min(Duration::from_millis(250));
        r.last_frame = now;

        let ctx = r.egui_state.egui_ctx().clone();
        if !ctx.egui_wants_keyboard_input() {
            game.camera.pan(pan_input(r), dt.as_secs_f32());
            let turn = key(r, KeyCode::KeyE) - key(r, KeyCode::KeyQ);
            game.camera.rotate(turn * ROTATE_RATE * dt.as_secs_f32());
        }

        let ticks = game.clock.advance(dt);
        for _ in 0..ticks {
            let started = Instant::now();
            game.step();
            r.stats.tick_time += started.elapsed();
        }
        r.stats.ticks += ticks;

        let size = r.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let input = r.egui_state.take_egui_input(&r.window);
        let mut output = game.ui(&ctx, input, &r.renderer);
        r.egui_state.handle_platform_output(&r.window, std::mem::take(&mut output.platform_output));
        draw(&mut r.renderer, game, &ctx, output)?;
        profiling::finish_frame!();

        if game.frame_times.len() == HISTORY {
            game.frame_times.pop_front();
        }
        game.frame_times.push_back(dt.as_secs_f32() * 1e3);
        r.stats.frames += 1;
        let since = *r.stats.since.get_or_insert(now);
        let elapsed = now - since;
        if elapsed >= Duration::from_millis(500) {
            game.fps = (r.stats.frames as f64 / elapsed.as_secs_f64()) as f32;
            if r.stats.ticks > 0 {
                game.tick_ms = (r.stats.tick_time.as_secs_f64() * 1e3 / r.stats.ticks as f64) as f32;
            }
            let status = format!(
                "{:.0} fps ({:.2} ms) — tick {} ({:.2} ms) — {} units — {}",
                game.fps,
                1e3 / game.fps,
                game.world.tick(),
                game.tick_ms,
                game.instances.len(),
                r.renderer.gpu_name(),
            );
            log::debug!("{status}");
            r.window.set_title(&format!("Iron Meridian — {status}"));
            r.stats = Stats { since: Some(now), ..Stats::default() };
        }
        Ok(())
    }

    fn order_move(&mut self) {
        if self.game.selection.is_empty() {
            return;
        }
        let Some(r) = &self.running else { return };
        let Some(cursor) = r.cursor else { return };
        let size = r.window.inner_size();
        let ndc = Vec2::new(
            (2.0 * cursor.x / size.width as f64 - 1.0) as f32,
            (1.0 - 2.0 * cursor.y / size.height as f64) as f32,
        );
        let aspect = size.width as f32 / size.height as f32;
        let (origin, dir) = self.game.camera.ray(ndc, aspect);
        if let Some(hit) = self.game.terrain.raycast(origin, dir, 4.0 * self.game.terrain.size()) {
            let target = im_core::FVec2::new(fixed_from_f32(hit.x), fixed_from_f32(hit.y));
            let units = self.game.selection.units().to_vec();
            self.game.issue(Order::MoveTo { units, target });
        }
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        log::error!("{error:#}");
        self.error = Some(error);
        event_loop.exit();
    }
}

/// Converts a picked ground point into the simulation's numbers. Only the
/// command carries it into the simulation, so every peer sees the same value.
fn fixed_from_f32(v: f32) -> im_core::Fixed {
    im_core::Fixed::from_bits((v as f64 * (1u64 << im_core::Fixed::FRAC_BITS) as f64).round() as i64)
}

/// Control group for a number key: 1–9 are groups 1–9 and 0 is group 0.
fn digit(code: KeyCode) -> Option<usize> {
    const KEYS: [KeyCode; selection::GROUPS] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    KEYS.iter().position(|k| *k == code)
}

fn key(r: &Running, code: KeyCode) -> f32 {
    if r.keys.contains(&code) { 1.0 } else { 0.0 }
}

fn pan_input(r: &Running) -> Vec2 {
    let mut v = Vec2::new(
        key(r, KeyCode::KeyD) + key(r, KeyCode::ArrowRight) - key(r, KeyCode::KeyA) - key(r, KeyCode::ArrowLeft),
        key(r, KeyCode::KeyW) + key(r, KeyCode::ArrowUp) - key(r, KeyCode::KeyS) - key(r, KeyCode::ArrowDown),
    );
    if let (Some(c), true) = (r.cursor, r.window.has_focus()) {
        let size = r.window.inner_size();
        if c.x <= EDGE_SCROLL_PIXELS {
            v.x -= 1.0;
        } else if c.x >= size.width as f64 - EDGE_SCROLL_PIXELS {
            v.x += 1.0;
        }
        if c.y <= EDGE_SCROLL_PIXELS {
            v.y += 1.0;
        } else if c.y >= size.height as f64 - EDGE_SCROLL_PIXELS {
            v.y -= 1.0;
        }
    }
    v.clamp(Vec2::NEG_ONE, Vec2::ONE)
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_none()
            && let Err(e) = self.start(event_loop)
        {
            self.fail(event_loop, e);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(r) = self.running.as_mut() else { return };
        // egui sees every event first; what it uses does not reach the game.
        let consumed = r.egui_state.on_window_event(&r.window, &event).consumed;
        let ctx = r.egui_state.egui_ctx().clone();
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => r.renderer.resize(size.width, size.height),
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.frame() {
                    self.fail(event_loop, e);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return };
                if event.state == ElementState::Released {
                    r.keys.remove(&code);
                    return;
                }
                if consumed || ctx.egui_wants_keyboard_input() {
                    return;
                }
                r.keys.insert(code);
                match code {
                    KeyCode::Escape => event_loop.exit(),
                    KeyCode::F1 if !event.repeat => self.game.panel.open = !self.game.panel.open,
                    KeyCode::KeyX if !event.repeat && !self.game.selection.is_empty() => {
                        let units = self.game.selection.units().to_vec();
                        self.game.issue(Order::Stop { units });
                    }
                    _ if !event.repeat => {
                        if let Some(group) = digit(code) {
                            self.game.control_group(group, r.modifiers.control_key());
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(from) = r.rotating_from {
                    self.game.camera.rotate((position.x - from) as f32 * 0.006);
                    r.rotating_from = Some(position.x);
                }
                r.cursor = Some(position);
                if let Some((_, to)) = &mut self.game.drag {
                    *to = Vec2::new(position.x as f32, position.y as f32);
                }
            }
            WindowEvent::ModifiersChanged(m) => r.modifiers = m.state(),
            WindowEvent::CursorLeft { .. } => r.cursor = None,
            WindowEvent::MouseWheel { delta, .. } if !consumed && !ctx.egui_wants_pointer_input() => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
                };
                self.game.camera.zoom(steps);
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Middle, ElementState::Released) => r.rotating_from = None,
                // A drag ends wherever the button is let go, even over the UI.
                (MouseButton::Left, ElementState::Released) => {
                    if let Some((a, b)) = self.game.drag.take() {
                        let size = r.window.inner_size();
                        let size = Vec2::new(size.width as f32, size.height as f32);
                        self.game.select_at(a, b, size, r.modifiers.shift_key());
                    }
                }
                _ if consumed || ctx.egui_wants_pointer_input() => {}
                (MouseButton::Middle, ElementState::Pressed) => r.rotating_from = r.cursor.map(|c| c.x),
                (MouseButton::Left, ElementState::Pressed) => {
                    self.game.drag = r.cursor.map(|c| {
                        let p = Vec2::new(c.x as f32, c.y as f32);
                        (p, p)
                    });
                }
                (MouseButton::Right, ElementState::Pressed) => self.order_move(),
                _ => {}
            },
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(r) = &self.running {
            r.window.request_redraw();
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // Drop the renderer before the window it draws to.
        self.running = None;
    }
}
