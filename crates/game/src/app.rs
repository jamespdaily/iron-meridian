//! The window, the main loop and what the keyboard and mouse do.

use crate::Options;
use crate::capture::draw;
use crate::front::{self, Faction, Front, Stage};
use crate::play::Game;
use anyhow::Result;
use glam::Vec2;
use im_audio::{Audio, Tone};
use im_game::debug_ui::HISTORY;
use im_game::{horizon, models, selection};
use im_render::{Renderer, Target, egui};
use im_ui::Action;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

const EDGE_SCROLL_PIXELS: f64 = 6.0;
const ROTATE_RATE: f32 = 1.8;

pub fn run(options: Options) -> Result<()> {
    let event_loop = EventLoop::new()?;
    let game = Game::new(&options);
    // The benchmark battle has no menu in front of it.
    let first = if options.sim.bases { "menu" } else { "battle" };
    let front = Front::new(&game, Stage::named(options.screen.as_deref().unwrap_or(first))?)?;
    let mut app = App { game, front, options, running: None, error: None };
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct App {
    options: Options,
    game: Game,
    front: Front,
    running: Option<Running>,
    error: Option<anyhow::Error>,
}

/// State that exists while there is a window.
struct Running {
    // Fields drop in order: the renderer's surface must go before its window.
    renderer: Renderer,
    /// None if there is no sound card: the game plays on in silence.
    audio: Option<Audio>,
    egui_state: egui_winit::State,
    window: Window,
    keys: HashSet<KeyCode>,
    cursor: Option<PhysicalPosition<f64>>,
    modifiers: ModifiersState,
    rotating_from: Option<f64>,
    /// The left button went down on the small map and is still down.
    on_map: bool,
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
        let data = front::data()?;
        let mut renderer = Renderer::new(
            Target::Window {
                display: window.display_handle()?.as_raw(),
                window: window.window_handle()?.as_raw(),
                size: (size.width, size.height),
                vsync: self.options.vsync,
            },
            &self.game.terrain.mesh(),
            &horizon::country(&self.game.terrain),
            &models::ground(&data)?,
            &models::all(),
            &models::figures(&data)?,
        )?;
        renderer.load_ui(&self.front.ui.art)?;
        log::info!("rendering on {}", renderer.gpu_name());
        let audio = Audio::open(self.options.volume).inspect_err(|e| log::warn!("{e:#}")).ok();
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
            audio,
            egui_state,
            window,
            keys: HashSet::new(),
            cursor: None,
            modifiers: ModifiersState::empty(),
            rotating_from: None,
            on_map: false,
            last_frame: Instant::now(),
            stats: Stats::default(),
        });
        Ok(())
    }

    fn frame(&mut self) -> Result<()> {
        profiling::scope!("frame");
        let Some(r) = self.running.as_mut() else { return Ok(()) };
        let (game, front) = (&mut self.game, &mut self.front);
        let now = Instant::now();
        let dt = (now - r.last_frame).min(Duration::from_millis(250));
        r.last_frame = now;

        let ctx = r.egui_state.egui_ctx().clone();
        if front.commanding(game) && !ctx.text_edit_focused() {
            game.camera.pan(pan_input(r), dt.as_secs_f32());
            let turn = key(r, KeyCode::KeyE) - key(r, KeyCode::KeyQ);
            game.camera.rotate(turn * ROTATE_RATE * dt.as_secs_f32());
        }

        let playing = front.stage == Stage::Battle;
        let ticks = if playing { game.clock.advance(dt) } else { 0 };
        for _ in 0..ticks {
            let started = Instant::now();
            game.step();
            r.stats.tick_time += started.elapsed();
        }
        r.stats.ticks += ticks;

        match &mut r.audio {
            Some(audio) => game.sound(audio, dt.as_secs_f32(), !playing),
            None => {
                game.effects.cues.clear();
                game.tones.clear();
            }
        }

        let size = r.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let input = r.egui_state.take_egui_input(&r.window);
        let size = Vec2::new(size.width as f32, size.height as f32);
        let cursor = r.cursor.map(pixels);
        let over_panel = over_panel(&ctx, r.cursor);
        let over_map = !over_panel && front.commanding(game) && !cursor.is_some_and(|c| front.ui.covers(c));
        game.pointer = cursor.filter(|_| over_map).map(|c| (c, size));
        // Interpolate first, so what is over the world lines up with what is drawn.
        let view = game.view(size.x / size.y);
        let started = Instant::now();
        front.ui.point(cursor.filter(|_| !over_panel));
        front.frame(game, size, dt.as_secs_f32());
        // Smoothed, or it is too jumpy to read.
        game.ui_ms += (started.elapsed().as_secs_f32() * 1e3 - game.ui_ms) * 0.05;
        let mut output = game.debug_ui(&ctx, input, &r.renderer);
        r.egui_state.handle_platform_output(&r.window, std::mem::take(&mut output.platform_output));
        draw(&mut r.renderer, game, &view, front, &ctx, output)?;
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
                game.cur.units.len(),
                r.renderer.gpu_name(),
            );
            log::debug!("{status}");
            r.window.set_title(&format!("Iron Meridian — {status}"));
            r.stats = Stats { since: Some(now), ..Stats::default() };
        }
        Ok(())
    }

    /// Does what was clicked, on whichever screen.
    fn act(&mut self, event_loop: &ActiveEventLoop, action: &Action) {
        if action.refused {
            self.game.tones.push(Tone::Refused);
            return;
        }
        if self.front.commanding(&self.game) {
            self.game.act(action);
            return;
        }
        self.game.tones.push(Tone::Select);
        let (name, about) = action.name.split_once(' ').unwrap_or((&action.name, ""));
        match name {
            "faction" => self.front.stage = Stage::Factions(Faction::named(about).unwrap_or(Faction::Bloc)),
            "start" | "again" => self.new_match(),
            "menu" | "leave" => self.front.stage = Stage::Menu,
            "resume" => self.front.stage = Stage::Battle,
            "quit" => event_loop.exit(),
            other => log::error!("nothing answers to {other:?}"),
        }
    }

    /// Starts over on the same map.
    fn new_match(&mut self) {
        let open = self.game.panel.open;
        self.game = Game::new(&self.options);
        self.game.panel.open = open;
        self.front.stage = Stage::Battle;
        if let Some(r) = &mut self.running {
            r.renderer.clear_marks();
            r.keys.clear();
        }
    }

    /// A mouse button went down or came up at `at`, in a window of `size` pixels.
    /// What it means goes by what is under it now: hover states lag a frame.
    fn button(&mut self, event_loop: &ActiveEventLoop, button: MouseButton, down: bool, at: Vec2, size: Vec2) {
        let Some(r) = self.running.as_mut() else { return };
        let (game, front) = (&mut self.game, &mut self.front);
        let shift = r.modifiers.shift_key();
        if !down {
            match button {
                MouseButton::Middle => r.rotating_from = None,
                MouseButton::Left => {
                    r.on_map = false;
                    // A drag ends wherever the button is let go, even over the UI.
                    if let Some((a, b)) = game.drag.take() {
                        game.select_at(a, b, size, shift);
                    } else if let Some(action) = front.ui.release(at) {
                        self.act(event_loop, &action);
                    }
                }
                _ => {}
            }
            return;
        }
        if over_panel(r.egui_state.egui_ctx(), r.cursor) {
            return;
        }
        let covered = if button == MouseButton::Left { front.ui.press(at) } else { front.ui.covers(at) };
        if !front.commanding(game) {
            return;
        }
        if let Some((place, true)) = front.on_map(at) {
            match button {
                MouseButton::Left => {
                    r.on_map = !game.attack_armed;
                    game.click_on_map(place);
                }
                MouseButton::Right if !game.disarm() => game.order_on_map(place),
                _ => {}
            }
            return;
        }
        if covered {
            return;
        }
        match button {
            MouseButton::Middle => r.rotating_from = r.cursor.map(|c| c.x),
            MouseButton::Left if game.attack_armed => game.attack_move_at(at, size),
            MouseButton::Left if game.placing.is_some() => game.place_at(at, size, shift),
            MouseButton::Left => game.drag = Some((at, at)),
            MouseButton::Right if !game.disarm() => game.order_at(at, size),
            _ => {}
        }
    }

    /// Escape gives up the smallest thing there is to give up.
    fn escape(&mut self) {
        self.front.stage = match self.front.stage {
            Stage::Battle if self.game.is_over() => Stage::Menu,
            Stage::Battle if self.game.disarm() => Stage::Battle,
            Stage::Battle => Stage::Paused,
            Stage::Paused => Stage::Battle,
            Stage::Factions(_) | Stage::Menu => Stage::Menu,
        };
        self.game.drag = None;
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        log::error!("{error:#}");
        self.error = Some(error);
        event_loop.exit();
    }
}

fn pixels(p: PhysicalPosition<f64>) -> Vec2 {
    Vec2::new(p.x as f32, p.y as f32)
}

/// Whether the debug panel covers the cursor, judged from its last layout rather
/// than from egui's hover state: a click that lands before the next
/// frame would otherwise fall through to the map.
fn over_panel(ctx: &egui::Context, cursor: Option<PhysicalPosition<f64>>) -> bool {
    let Some(c) = cursor else { return false };
    let ppp = ctx.pixels_per_point();
    // The root UI spans the screen on the background layer; panels sit above it.
    let layer = ctx.layer_id_at(egui::pos2(c.x as f32 / ppp, c.y as f32 / ppp));
    layer.is_some_and(|l| l.order != egui::Order::Background)
}

/// A key pressed while commanding the battle.
fn command_key(game: &mut Game, code: KeyCode, control: bool) {
    match code {
        KeyCode::KeyR => game.choose("R"),
        KeyCode::KeyT => game.choose("T"),
        KeyCode::KeyB => game.choose("B"),
        KeyCode::KeyV => game.choose("V"),
        KeyCode::KeyF => game.arm_attack(),
        KeyCode::KeyX => game.stop(),
        KeyCode::Backspace => game.cancel(None),
        KeyCode::Space => game.jump(),
        _ => {
            if let Some(group) = digit(code) {
                game.control_group(group, control);
            }
        }
    }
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
        // egui sees every event first. Whether the game also acts on it is
        // decided below from what is under the pointer and whether a text
        // field has focus, not from egui's verdict, which lags a frame.
        let _ = r.egui_state.on_window_event(&r.window, &event);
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
                if ctx.text_edit_focused() {
                    return;
                }
                r.keys.insert(code);
                match code {
                    _ if event.repeat => {}
                    KeyCode::Escape => self.escape(),
                    KeyCode::F1 => self.game.panel.open = !self.game.panel.open,
                    _ if self.front.commanding(&self.game) => {
                        command_key(&mut self.game, code, r.modifiers.control_key());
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
                let at = pixels(position);
                if r.on_map
                    && let Some((place, _)) = self.front.on_map(at)
                {
                    self.game.camera.look_at(place);
                }
                if let Some((_, to)) = &mut self.game.drag {
                    *to = at;
                }
            }
            WindowEvent::ModifiersChanged(m) => r.modifiers = m.state(),
            WindowEvent::CursorLeft { .. } => r.cursor = None,
            WindowEvent::MouseWheel { delta, .. } => {
                let covered = r.cursor.is_some_and(|c| self.front.ui.covers(pixels(c)));
                if covered || over_panel(&ctx, r.cursor) || !self.front.commanding(&self.game) {
                    return;
                }
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
                };
                self.game.camera.zoom(steps);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                let window = r.window.inner_size();
                let size = Vec2::new(window.width as f32, window.height as f32);
                // A button can come up after the pointer has left the window.
                let Some(at) = r.cursor.map(pixels).or((!down).then_some(Vec2::splat(-1.0))) else { return };
                self.button(event_loop, button, down, at, size);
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
