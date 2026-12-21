//! The window, the main loop and screenshot mode.

use crate::Options;
use anyhow::{Context, Result};
use glam::{Vec2, Vec3};
use im_game::camera::RtsCamera;
use im_game::scene::{TerrainView, interpolate};
use im_render::{Renderer, SceneView, Target, UnitInstance};
use im_sim::{Command, CommandSchedule, INPUT_DELAY_TICKS, Snapshot, TICK_RATE, World};
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICK_RATE as u64);
/// Most ticks run per frame; past this the game slows down rather than spiralling.
const MAX_TICKS_PER_FRAME: u32 = 8;
const SUN: Vec3 = Vec3::new(0.7, 0.42, 0.45);
const FOG_DENSITY: f32 = 0.0016;
const EDGE_SCROLL_PIXELS: f64 = 6.0;
const ROTATE_RATE: f32 = 1.8;

/// Everything about the running game that does not depend on the window.
struct Game {
    world: World,
    schedule: CommandSchedule,
    terrain: TerrainView,
    camera: RtsCamera,
    prev: Snapshot,
    cur: Snapshot,
    instances: Vec<UnitInstance>,
}

impl Game {
    fn new(options: &Options) -> Game {
        let world = World::new(&options.sim);
        let terrain = TerrainView::new(world.terrain());
        let size = terrain.size();
        let mut camera = RtsCamera::new((Vec2::ZERO, Vec2::splat(size)));
        camera.focus_height = terrain.height_at(camera.focus);
        let mut cur = Snapshot::default();
        world.snapshot(&mut cur);
        Game { world, schedule: CommandSchedule::new(), terrain, camera, prev: cur.clone(), cur, instances: Vec::new() }
    }

    fn step(&mut self) {
        let due = self.schedule.take(self.world.tick());
        self.world.step(&due);
        std::mem::swap(&mut self.prev, &mut self.cur);
        self.world.snapshot(&mut self.cur);
    }

    fn issue(&mut self, command: Command) {
        self.schedule.schedule(self.world.tick() + INPUT_DELAY_TICKS, command);
    }

    fn view(&mut self, aspect: f32, alpha: f32) -> SceneView {
        self.camera.focus_height = self.terrain.height_at(self.camera.focus);
        interpolate(&self.prev, &self.cur, alpha, &mut self.instances);
        SceneView {
            view_proj: self.camera.view_proj(aspect),
            camera_position: self.camera.eye(),
            sun_direction: SUN,
            fog_density: FOG_DENSITY,
        }
    }
}

/// Runs `options.ticks` ticks, renders one frame offscreen and writes it as a PNG.
pub fn screenshot(options: &Options, path: &Path) -> Result<()> {
    let mut game = Game::new(options);
    for _ in 0..options.ticks {
        game.step();
    }
    let mut renderer = Renderer::new(Target::Offscreen { size: options.size }, &game.terrain.mesh())?;
    log::info!("rendering on {}", renderer.gpu_name());
    let aspect = options.size.0 as f32 / options.size.1 as f32;
    let view = game.view(aspect, 1.0);
    renderer.render(&view, &game.instances)?;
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
    window: Window,
    keys: HashSet<KeyCode>,
    cursor: Option<PhysicalPosition<f64>>,
    rotating_from: Option<f64>,
    last_frame: Instant,
    accumulator: Duration,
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
        self.running = Some(Running {
            renderer,
            window,
            keys: HashSet::new(),
            cursor: None,
            rotating_from: None,
            last_frame: Instant::now(),
            accumulator: Duration::ZERO,
            stats: Stats::default(),
        });
        Ok(())
    }

    fn frame(&mut self) -> Result<()> {
        let Some(r) = self.running.as_mut() else { return Ok(()) };
        let game = &mut self.game;
        let now = Instant::now();
        let dt = (now - r.last_frame).min(Duration::from_millis(250));
        r.last_frame = now;

        game.camera.pan(pan_input(r), dt.as_secs_f32());
        let turn = key(r, KeyCode::KeyE) - key(r, KeyCode::KeyQ);
        game.camera.rotate(turn * ROTATE_RATE * dt.as_secs_f32());

        r.accumulator += dt;
        let mut ticks = 0;
        while r.accumulator >= TICK && ticks < MAX_TICKS_PER_FRAME {
            let started = Instant::now();
            game.step();
            r.stats.tick_time += started.elapsed();
            r.accumulator -= TICK;
            ticks += 1;
        }
        if ticks == MAX_TICKS_PER_FRAME {
            r.accumulator = r.accumulator.min(TICK);
        }
        r.stats.ticks += ticks;

        let size = r.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let alpha = r.accumulator.as_secs_f32() / TICK.as_secs_f32();
        let view = game.view(size.width as f32 / size.height as f32, alpha);
        r.renderer.render(&view, &game.instances)?;

        r.stats.frames += 1;
        let since = *r.stats.since.get_or_insert(now);
        let elapsed = now - since;
        if elapsed >= Duration::from_millis(500) {
            let fps = r.stats.frames as f64 / elapsed.as_secs_f64();
            let tick_ms = r.stats.tick_time.as_secs_f64() * 1e3 / r.stats.ticks.max(1) as f64;
            let status = format!(
                "{fps:.0} fps ({:.2} ms) — tick {} ({tick_ms:.2} ms) — {} units — {}",
                1e3 / fps,
                game.world.tick(),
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
            let units = self.game.world.units();
            self.game.issue(Command::MoveTo { units, target });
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
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => r.renderer.resize(size.width, size.height),
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return };
                match event.state {
                    ElementState::Pressed => {
                        r.keys.insert(code);
                        match code {
                            KeyCode::Escape => event_loop.exit(),
                            KeyCode::Space if !event.repeat => {
                                let units = self.game.world.units();
                                self.game.issue(Command::Wander { units });
                            }
                            _ => {}
                        }
                    }
                    ElementState::Released => {
                        r.keys.remove(&code);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(from) = r.rotating_from {
                    self.game.camera.rotate((position.x - from) as f32 * 0.006);
                    r.rotating_from = Some(position.x);
                }
                r.cursor = Some(position);
            }
            WindowEvent::CursorLeft { .. } => r.cursor = None,
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
                };
                self.game.camera.zoom(steps);
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Middle, ElementState::Pressed) => r.rotating_from = r.cursor.map(|c| c.x),
                (MouseButton::Middle, ElementState::Released) => r.rotating_from = None,
                (MouseButton::Right, ElementState::Pressed) => self.order_move(),
                _ => {}
            },
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.frame() {
                    self.fail(event_loop, e);
                }
            }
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
