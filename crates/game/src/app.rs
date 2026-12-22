//! The window, the main loop and screenshot mode.

use crate::{Framing, Options};
use anyhow::{Context, Result};
use glam::{Vec2, Vec3};
use im_audio::{Audio, Ear, Tape, Tone};
use im_ecs::Entity;
use im_game::camera::RtsCamera;
use im_game::clock::{SimClock, TICK};
use im_game::debug_ui::{DebugAction, DebugInfo, DebugPanel, HISTORY};
use im_game::effects::Effects;
use im_game::models;
use im_game::notices::Notices;
use im_game::pose::Poses;
use im_game::scene::{TerrainView, building_floor, building_hit, draw_ghost, draw_structures, draw_units, ground_arc};
use im_game::selection::{self, Selection};
use im_render::{DrawList, Renderer, SceneView, Target, UiFrame, egui};
use im_sim::ai::PushAi;
use im_sim::{
    BuildingKind, BuildingView, CAPTURE_RADIUS, Command, CommandSchedule, INPUT_DELAY_TICKS, Order, PlayerId,
    QUEUE_LIMIT, Refusal, Snapshot, UnitKind, World,
};
use std::collections::{HashSet, VecDeque};
use std::io::Write;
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
/// The computer opponent's slot.
const AI_PLAYER: PlayerId = 1;
/// Health bar size in points, and how far above a unit's centre it floats, in metres.
const HEALTH_BAR: egui::Vec2 = egui::vec2(14.0, 2.5);
const HEALTH_BAR_LIFT: f32 = 1.4;
const BUILDING_BAR: egui::Vec2 = egui::vec2(48.0, 5.0);
/// Capture ring colours: nobody's, ours, theirs.
const RING_NEUTRAL: egui::Color32 = egui::Color32::from_rgb(190, 185, 170);
const RING_OWNERS: [egui::Color32; 2] = [egui::Color32::from_rgb(200, 235, 90), egui::Color32::from_rgb(240, 85, 60)];
/// Text colour of the placeholder HUD.
const HUD_TEXT: egui::Color32 = egui::Color32::from_rgb(230, 205, 140);

/// The key that queues `kind` at the selected building. Keys only need to be
/// unique per building: the HQ builds trucks, the factory riflemen and tanks.
fn production_key(kind: UnitKind) -> KeyCode {
    match kind {
        UnitKind::Rifleman => KeyCode::KeyR,
        UnitKind::Tank | UnitKind::Truck => KeyCode::KeyT,
    }
}

/// What the HQ can put up, and the key for each.
const BUILD_MENU: [(BuildingKind, KeyCode); 2] =
    [(BuildingKind::Refinery, KeyCode::KeyB), (BuildingKind::Factory, KeyCode::KeyV)];

fn key_label(code: KeyCode) -> &'static str {
    match code {
        KeyCode::KeyR => "R",
        KeyCode::KeyT => "T",
        KeyCode::KeyB => "B",
        KeyCode::KeyV => "V",
        _ => "?",
    }
}

/// What the HUD asks for this frame.
enum HudAction {
    Produce(Entity, UnitKind),
    Cancel(Entity),
    Place(BuildingKind),
}

/// Where the building being placed would stand, and whether it may.
struct Site {
    kind: BuildingKind,
    centre: im_core::FVec2,
    verdict: Result<(), Refusal>,
}

/// Everything about the running game that does not depend on the window.
struct Game {
    world: World,
    schedule: CommandSchedule,
    clock: SimClock,
    terrain: TerrainView,
    camera: RtsCamera,
    prev: Snapshot,
    cur: Snapshot,
    poses: Poses,
    effects: Effects,
    notices: Notices,
    /// Sounds for the player to hear this frame.
    tones: Vec<Tone>,
    /// What this frame draws besides the terrain.
    drawn: DrawList,
    /// The middle of each unit as drawn this frame, in the order of `cur.units`.
    centres: Vec<Vec3>,
    selection: Selection,
    ai: Option<PushAi>,
    /// The next left click sets an attack-move destination.
    attack_armed: bool,
    /// The building the next left click puts down.
    placing: Option<BuildingKind>,
    /// The cursor and window size in pixels, while the cursor is over the map.
    pointer: Option<(Vec2, Vec2)>,
    /// Where `placing` would go this frame, if the cursor is over ground.
    site: Option<Site>,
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
            poses: Poses::default(),
            effects: Effects::default(),
            notices: Notices::default(),
            tones: Vec::new(),
            drawn: DrawList::default(),
            centres: Vec::new(),
            selection: Selection::default(),
            ai: options.ai.then(|| PushAi::new(AI_PLAYER)),
            attack_armed: false,
            placing: None,
            pointer: None,
            site: None,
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

    /// Over the local HQ, or the army if there is none, facing the map centre
    /// (and so the enemy).
    fn reset_camera(&mut self) {
        let size = self.terrain.size();
        self.camera = RtsCamera::new((Vec2::ZERO, Vec2::splat(size)));
        let hq = self.cur.buildings.iter().find(|b| b.owner == LOCAL_PLAYER && b.kind == BuildingKind::Hq);
        let (home, ahead) = match hq {
            Some(hq) => (Some(Vec2::new(hq.centre[0], hq.centre[2])), 15.0),
            None => (army_centre(&self.cur, |owner| owner == LOCAL_PLAYER), 40.0),
        };
        if let Some(home) = home {
            let to_centre = Vec2::splat(size / 2.0) - home;
            // forward() is (-sin yaw, -cos yaw).
            self.camera.yaw = (-to_centre.x).atan2(-to_centre.y);
            self.camera.look_at(home + to_centre.normalize_or_zero() * ahead);
        }
    }

    fn step(&mut self) {
        profiling::scope!("sim tick");
        // The AI plays by the same rules as a person: its orders wait out the input delay.
        for command in self.ai.map(|ai| ai.think(&self.world)).unwrap_or_default() {
            self.schedule.schedule(self.world.tick() + INPUT_DELAY_TICKS, command);
        }
        let due = self.schedule.take(self.world.tick());
        let was_over = self.world.is_over();
        self.world.step(&due);
        std::mem::swap(&mut self.prev, &mut self.cur);
        self.world.snapshot(&mut self.cur);
        self.poses.advance(&self.prev, &self.cur, Vec2::splat(self.terrain.size() / 2.0));
        self.effects.advance(&self.prev, &self.cur, &self.poses, &self.terrain, TICK.as_secs_f32());
        self.tones.extend(self.notices.of(&self.prev, &self.cur, LOCAL_PLAYER));
        if self.world.is_over() && !was_over {
            let won = self.world.winner() == Some(LOCAL_PLAYER);
            self.tones.push(if won { Tone::Victory } else { Tone::Defeat });
        }
        if !self.selection.is_empty() {
            let world = &self.world;
            self.selection.retain(|e| world.owner(e).is_some());
        }
    }

    /// Plays what happened since the last call, `dt` seconds ago.
    fn sound<B: im_audio::Backend>(&mut self, audio: &mut Audio<B>, dt: f32) {
        let (focus, right) = (self.camera.target(), self.camera.right());
        let ear = Ear { focus, right, distance: self.camera.distance };
        let sources = if self.clock.paused { &[] } else { &self.effects.sources[..] };
        audio.update(&ear, &self.effects.cues, sources, dt);
        self.effects.cues.clear();
        // Orders to several buildings at once are one order to the player.
        self.tones.dedup();
        for tone in self.tones.drain(..) {
            audio.play(tone);
        }
    }

    fn issue(&mut self, order: Order) {
        self.tones.push(match order {
            Order::Build { .. } => Tone::Placed,
            Order::Produce { .. } | Order::CancelProduction { .. } | Order::SetRally { .. } => Tone::Select,
            Order::MoveTo { .. } | Order::Stop { .. } | Order::Attack { .. } | Order::AttackMove { .. } => Tone::Order,
        });
        let command = Command { player: LOCAL_PLAYER, order };
        self.schedule.schedule(self.world.tick() + INPUT_DELAY_TICKS, command);
    }

    /// Units whose owner passes `whose`, where they were last drawn, in pixels
    /// on a `size` screen.
    fn units_on_screen(&self, size: Vec2, whose: impl Fn(PlayerId) -> bool) -> Vec<(Entity, Vec2)> {
        self.cur
            .units
            .iter()
            .zip(&self.centres)
            .filter(|(u, _)| whose(u.owner))
            .filter_map(|(u, i)| Some((u.entity, self.camera.project(*i, size)?)))
            .collect()
    }

    fn own_units_on_screen(&self, size: Vec2) -> Vec<(Entity, Vec2)> {
        self.units_on_screen(size, |owner| owner == LOCAL_PLAYER)
    }

    /// The ray through pixel `at` on a `size` screen.
    fn ray_at(&self, at: Vec2, size: Vec2) -> (Vec3, Vec3) {
        let ndc = Vec2::new(2.0 * at.x / size.x - 1.0, 1.0 - 2.0 * at.y / size.y);
        self.camera.ray(ndc, size.x / size.y)
    }

    /// The building drawn under pixel `at` on a `size` screen.
    fn building_under(&self, at: Vec2, size: Vec2) -> Option<&BuildingView> {
        let (origin, dir) = self.ray_at(at, size);
        building_hit(&self.terrain, &self.cur, origin, dir)
    }

    /// The ground point under pixel `at` on a `size` screen, in simulation numbers.
    fn ground_at(&self, at: Vec2, size: Vec2) -> Option<im_core::FVec2> {
        let (origin, dir) = self.ray_at(at, size);
        let hit = self.terrain.raycast(origin, dir, 4.0 * self.terrain.size())?;
        Some(im_core::FVec2::new(fixed_from_f32(hit.x), fixed_from_f32(hit.y)))
    }

    /// The first selected building, as last drawn.
    fn selected_building(&self) -> Option<&BuildingView> {
        self.cur.buildings.iter().find(|b| self.selection.contains(b.entity))
    }

    /// Queues `kind` at the selected building, if it makes that kind.
    fn produce(&mut self, kind: UnitKind) {
        let Some(b) = self.selected_building() else { return };
        if b.kind.produces().contains(&kind) {
            let building = b.entity;
            self.issue(Order::Produce { building, kind });
        }
    }

    fn hq_selected(&self) -> bool {
        self.selected_building().is_some_and(|b| b.kind == BuildingKind::Hq)
    }

    /// Starts choosing where `kind` goes.
    fn start_placing(&mut self, kind: BuildingKind) {
        self.attack_armed = false;
        self.placing = Some(kind);
    }

    /// Where the building being placed would go for a cursor at `at`.
    fn site_at(&self, at: Vec2, size: Vec2) -> Option<Site> {
        let kind = self.placing?;
        let ground = self.ground_at(at, size)?;
        let (_, centre) = self.world.footprint_at(kind, ground);
        let verdict = self.world.can_place(LOCAL_PLAYER, kind, ground).map(|_| ());
        Some(Site { kind, centre, verdict })
    }

    /// Left click while placing. A spot that is refused leaves the ghost up,
    /// with its reason, to try again; `keep` goes on to place another.
    fn place_at(&mut self, at: Vec2, size: Vec2, keep: bool) {
        let Some(site) = self.site_at(at, size) else { return };
        if site.verdict.is_err() {
            self.tones.push(Tone::Refused);
            return;
        }
        self.issue(Order::Build { kind: site.kind, at: site.centre });
        if !keep {
            self.placing = None;
        }
    }

    /// Right click: a selected building's rally point goes there; selected
    /// units attack the enemy unit or building under the cursor, or move there.
    fn order_at(&mut self, at: Vec2, size: Vec2) {
        if self.selection.is_empty() {
            return;
        }
        let ground = self.ground_at(at, size);
        let buildings: Vec<Entity> =
            self.cur.buildings.iter().map(|b| b.entity).filter(|e| self.selection.contains(*e)).collect();
        if let Some(target) = ground {
            for building in &buildings {
                self.issue(Order::SetRally { building: *building, target });
            }
        }
        let units: Vec<Entity> = self.selection.units().iter().copied().filter(|e| !buildings.contains(e)).collect();
        if units.is_empty() {
            return;
        }
        let enemies = self.units_on_screen(size, |owner| owner != LOCAL_PLAYER);
        if let Some(target) = selection::nearest(enemies, at, PICK_RADIUS) {
            self.issue(Order::Attack { units, target });
        } else if let Some(target) = self.building_under(at, size).filter(|b| b.owner != LOCAL_PLAYER).map(|b| b.entity)
        {
            self.issue(Order::Attack { units, target });
        } else if let Some(target) = ground {
            self.issue(Order::MoveTo { units, target });
        }
    }

    /// Left click while attack-move is armed.
    fn attack_move_at(&mut self, at: Vec2, size: Vec2) {
        self.attack_armed = false;
        if let (false, Some(target)) = (self.selection.is_empty(), self.ground_at(at, size)) {
            let units = self.selection.units().to_vec();
            self.issue(Order::AttackMove { units, target });
        }
    }

    /// Capture rings, health bars over damaged units and buildings, and the
    /// end-of-match banner. Units are where they were drawn this frame.
    fn draw_overlay(&self, ctx: &egui::Context, size: Vec2) {
        let ppp = ctx.pixels_per_point();
        let painter = ctx.layer_painter(egui::LayerId::background());
        let to_points = |p: Vec2| egui::pos2(p.x / ppp, p.y / ppp);
        for p in &self.cur.points {
            let centre = Vec2::new(p.position[0], p.position[2]);
            let ring = |share: f32, stroke: egui::Stroke| {
                let arc = ground_arc(&self.terrain, centre, CAPTURE_RADIUS.to_f32(), share);
                for pair in arc.windows(2) {
                    if let (Some(a), Some(b)) = (self.camera.project(pair[0], size), self.camera.project(pair[1], size))
                    {
                        painter.line_segment([to_points(a), to_points(b)], stroke);
                    }
                }
            };
            let colour = |side: PlayerId| RING_OWNERS[side as usize % RING_OWNERS.len()];
            let base = p.owner.map_or(RING_NEUTRAL, colour);
            ring(1.0, egui::Stroke::new(2.5, base));
            // While it changes hands, how firm the current grip is.
            if let Some(side) = p.side.filter(|_| p.grip < 1.0) {
                ring(p.grip, egui::Stroke::new(5.0, colour(side)));
            }
        }
        let units = self
            .cur
            .units
            .iter()
            .zip(&self.centres)
            .map(|(u, i)| (u.health, *i + Vec3::Y * HEALTH_BAR_LIFT, HEALTH_BAR));
        let buildings = self.cur.buildings.iter().map(|b| {
            (
                b.health,
                building_floor(&self.terrain, b) + Vec3::Y * (models::building_height(b.kind) + 2.0),
                BUILDING_BAR,
            )
        });
        for (health, above, bar) in units.chain(buildings) {
            if health >= 1.0 {
                continue;
            }
            let Some(at) = self.camera.project(above, size) else { continue };
            let rect = egui::Rect::from_center_size(to_points(at), bar);
            painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(160));
            let mut fill = rect;
            fill.set_width(rect.width() * health.clamp(0.0, 1.0));
            let colour = if health > 0.5 {
                egui::Color32::from_rgb(140, 190, 80)
            } else if health > 0.25 {
                egui::Color32::from_rgb(220, 170, 60)
            } else {
                egui::Color32::from_rgb(210, 70, 50)
            };
            painter.rect_filled(fill, 0.0, colour);
        }
        if self.world.is_over() {
            let text = match self.world.winner() {
                Some(LOCAL_PLAYER) => "Victory",
                Some(_) => "Defeat",
                None => "Draw",
            };
            egui::Area::new(egui::Id::new("match-over"))
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -80.0))
                .show(ctx, |ui| {
                    ui.label(egui::RichText::new(text).size(48.0).color(egui::Color32::from_rgb(230, 200, 120)));
                });
        }
    }

    /// The placeholder HUD, in egui until the game's own UI crate exists:
    /// fuel, Command Points and supply along the top, and the selected building's production
    /// below, with a line to its rally point.
    fn draw_hud(&self, ctx: &egui::Context, size: Vec2) -> Vec<HudAction> {
        let mut actions = Vec::new();
        let player = LOCAL_PLAYER as usize;
        let text = |s: String| egui::RichText::new(s).size(18.0).color(HUD_TEXT);
        egui::Area::new(egui::Id::new("resources")).anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 8.0)).show(
            ctx,
            |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(text(format!("Fuel {}", self.cur.fuel[player])));
                        ui.add_space(24.0);
                        ui.label(text(format!("Command {}", self.cur.command[player])));
                        ui.add_space(24.0);
                        ui.label(text(format!("Supply {} / {}", self.cur.supply[player], self.cur.supply_cap[player])));
                    });
                });
            },
        );
        if let Some(kind) = self.placing {
            let refusal = self.site.as_ref().and_then(|s| s.verdict.err());
            let (line, colour) = match refusal {
                Some(r) => (r.reason().to_string(), egui::Color32::from_rgb(230, 100, 80)),
                None => (format!("Left-click to build a {}", kind.name()), HUD_TEXT),
            };
            egui::Area::new(egui::Id::new("placing"))
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 56.0))
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(egui::RichText::new(line).size(18.0).color(colour));
                            ui.label("Shift keeps placing, right-click or Esc cancels");
                        });
                    });
                });
        }
        let Some(b) = self.selected_building() else { return actions };
        let ppp = ctx.pixels_per_point();
        if !b.kind.produces().is_empty()
            && let (Some(from), Some(to)) = (
                self.camera.project(Vec3::from(b.centre), size),
                self.camera.project(Vec3::from(b.rally) + Vec3::Y * 0.3, size),
            )
        {
            let painter = ctx.layer_painter(egui::LayerId::background());
            let (from, to) = (egui::pos2(from.x / ppp, from.y / ppp), egui::pos2(to.x / ppp, to.y / ppp));
            painter.line_segment([from, to], egui::Stroke::new(1.5, HUD_TEXT.gamma_multiply(0.6)));
            painter.circle_stroke(to, 6.0, egui::Stroke::new(2.0, HUD_TEXT));
        }
        egui::Area::new(egui::Id::new("production")).anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -16.0)).show(
            ctx,
            |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(320.0);
                    ui.label(text(b.kind.name().to_string()));
                    if b.built < 1.0 {
                        ui.add(egui::ProgressBar::new(b.built).text("Under construction"));
                        return;
                    }
                    if b.kind.refine_ticks().is_some() {
                        ui.label(format!("Crude waiting to refine: {}", b.crude));
                    }
                    ui.horizontal(|ui| {
                        for &kind in b.kind.produces() {
                            let stats = kind.stats();
                            let mut label =
                                format!("{} [{}]\n{} fuel", kind.name(), key_label(production_key(kind)), stats.cost);
                            if stats.command > 0 {
                                label += &format!(", {} command", stats.command);
                            }
                            let can = self.cur.fuel[player] >= stats.cost
                                && self.cur.command[player] >= stats.command
                                && b.queue.len() < QUEUE_LIMIT;
                            let button = ui.add_enabled(can, egui::Button::new(label).min_size(egui::vec2(96.0, 40.0)));
                            if button.clicked() {
                                actions.push(HudAction::Produce(b.entity, kind));
                            }
                        }
                        if b.kind == BuildingKind::Hq {
                            ui.separator();
                            for (kind, key) in BUILD_MENU {
                                let Some(cost) = kind.cost() else { continue };
                                let label = format!("{} [{}]\n{cost} fuel", kind.name(), key_label(key));
                                let can = self.cur.fuel[player] >= cost;
                                let button = egui::Button::new(label).min_size(egui::vec2(96.0, 40.0));
                                if ui.add_enabled(can, button).clicked() {
                                    actions.push(HudAction::Place(kind));
                                }
                            }
                        }
                    });
                    if let Some(first) = b.queue.first() {
                        ui.add(egui::ProgressBar::new(b.progress.clamp(0.0, 1.0)).text(first.name()));
                        let rest: Vec<&str> = b.queue[1..].iter().map(|k| k.name()).collect();
                        if !rest.is_empty() {
                            ui.label(format!("Then: {}", rest.join(", ")));
                        }
                        let cancel = ui.button("Cancel last [Backspace]");
                        if cancel.clicked() {
                            actions.push(HudAction::Cancel(b.entity));
                        }
                    }
                    if !b.kind.produces().is_empty() {
                        ui.label("Right-click the ground to set the rally point");
                    }
                });
            },
        );
        actions
    }

    /// Selects by a click at `a` or a box from `a` to `b`.
    fn select_at(&mut self, a: Vec2, b: Vec2, size: Vec2, add: bool) {
        let units = self.own_units_on_screen(size);
        if a.distance(b) < DRAG_THRESHOLD {
            let building = || self.building_under(b, size).filter(|b| b.owner == LOCAL_PLAYER).map(|b| b.entity);
            match selection::nearest(units, b, PICK_RADIUS) {
                Some(e) => self.selection.select([e], add),
                None => match building() {
                    Some(e) => self.selection.select([e], false),
                    None if !add => self.selection.clear(),
                    None => {}
                },
            }
        } else {
            self.selection.select(selection::in_rect(units, a, b), add);
        }
        if !self.selection.is_empty() {
            self.tones.push(Tone::Select);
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
        self.tones.push(Tone::Select);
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
        let alpha = self.clock.alpha();
        // Between ticks too, so machinery and clouds move smoothly.
        let time = (self.world.tick() as f32 + alpha) * TICK.as_secs_f32();
        let is_selected = |e| selection.contains(e);
        self.drawn.clear();
        let (drawn, centres) = (&mut self.drawn, &mut self.centres);
        draw_units(&self.prev, &self.cur, alpha, &self.poses, &self.terrain, is_selected, drawn, centres);
        draw_structures(&self.cur, &self.terrain, time, is_selected, drawn);
        self.effects.draw(&self.terrain, (1.0 - alpha) * TICK.as_secs_f32(), drawn);
        self.site = self.pointer.and_then(|(at, size)| self.site_at(at, size));
        if let Some(site) = &self.site {
            let (x, z) = (site.centre.x.to_f32(), site.centre.y.to_f32());
            let allowed = site.verdict.is_ok();
            let faces_east = im_sim::faces_east(LOCAL_PLAYER);
            draw_ghost(&self.terrain, site.kind, Vec2::new(x, z), faces_east, allowed, &mut self.drawn);
        }
        SceneView {
            view_proj: self.camera.view_proj(aspect),
            camera_position: self.camera.eye(),
            sun_direction: SUN,
            fog_density: FOG_DENSITY,
            shadow_range: self.camera.shadow_range(),
            time,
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
            particles: self.effects.particle_count(),
            selected: self.selection.units().len(),
            state_hash,
            gpu: renderer.gpu_name(),
            gpu_times: renderer.gpu_times(),
            validation_errors: renderer.validation_enabled().then(|| renderer.validation_errors()),
            resolution: (width, height),
        };
        let mut actions = Vec::new();
        let mut hud = Vec::new();
        let output = ctx.run_ui(input, |root| {
            actions = self.panel.show(root.ctx(), &info, &self.clock, &self.camera);
            self.draw_overlay(root.ctx(), Vec2::new(width as f32, height as f32));
            hud = self.draw_hud(root.ctx(), Vec2::new(width as f32, height as f32));
            if let Some((a, b)) = self.drag
                && a.distance(b) >= DRAG_THRESHOLD
            {
                draw_drag_box(root.ctx(), a, b);
            }
            if self.attack_armed {
                egui::Area::new(egui::Id::new("attack-armed"))
                    .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
                    .show(root.ctx(), |ui| {
                        ui.label(egui::RichText::new("Attack-move: left-click a destination").size(18.0));
                    });
            }
        });
        for action in hud {
            match action {
                HudAction::Produce(building, kind) => self.issue(Order::Produce { building, kind }),
                HudAction::Cancel(building) => self.issue(Order::CancelProduction { building }),
                HudAction::Place(kind) => self.start_placing(kind),
            }
        }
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

/// Draws one frame, with the UI from `output` on top.
fn draw(
    renderer: &mut Renderer,
    game: &mut Game,
    view: &SceneView,
    ctx: &egui::Context,
    mut output: egui::FullOutput,
) -> Result<()> {
    let primitives = {
        profiling::scope!("tessellate");
        ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point)
    };
    let ui = UiFrame {
        primitives: &primitives,
        textures_delta: &mut output.textures_delta,
        pixels_per_point: output.pixels_per_point,
    };
    renderer.render(view, &mut game.drawn, Some(ui))
}

/// Runs `options.ticks` ticks, renders one frame offscreen and writes it as a PNG.
///
/// In a match the factory and HQ are given work and the factory is left
/// selected, so the HUD shows, and the camera looks over the base. In a
/// battle the local army attack-moves at the enemy and both armies are framed.
pub fn screenshot(options: &Options, path: &Path) -> Result<()> {
    let mut game = Game::new(options);
    play_scene(&mut game, options);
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
    camera.focus_height = game.terrain.height_at(camera.focus);
}

/// Frames a second in a film.
const FILM_RATE: u32 = 30;

/// Plays the same scenes as `screenshot`, then films the next `options.seconds`
/// with their sound, the camera moving from `--camera` to `--camera-to`.
/// Writes `path` (.mp4) by way of ffmpeg, and the sound next to it as a .wav.
pub fn film(options: &Options, path: &Path) -> Result<()> {
    let mut game = Game::new(options);
    play_scene(&mut game, options);
    // The film shows the field, not the scripted player's clicks.
    game.selection.clear();
    game.tones.clear();
    game.effects.cues.clear();
    let from = Framing {
        focus: game.camera.focus.to_array(),
        distance: game.camera.distance,
        yaw: game.camera.yaw.to_degrees(),
    };
    let to = options.camera_to.unwrap_or(from);
    let (w, h) = options.size;
    let mut renderer = Renderer::new(Target::Offscreen { size: (w, h) }, &game.terrain.mesh(), &models::all())?;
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
        game.sound(&mut audio, dt.as_secs_f32());
        heard.extend(audio.read(dt.as_secs_f32()));
        let view = game.view(w as f32 / h as f32);
        renderer.render(&view, &mut game.drawn, None)?;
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
    game.camera.focus_height = game.terrain.height_at(game.camera.focus);
}

fn battle_screenshot(game: &mut Game, ticks: u64) {
    let own: Vec<Entity> = game.cur.units.iter().filter(|u| u.owner == LOCAL_PLAYER).map(|u| u.entity).collect();
    game.selection.select(own.iter().copied(), false);
    let enemy = army_centre(&game.cur, |owner| owner != LOCAL_PLAYER).unwrap_or(Vec2::splat(game.terrain.size() / 2.0));
    let target = im_core::FVec2::new(fixed_from_f32(enemy.x), fixed_from_f32(enemy.y));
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
    game.camera.focus_height = game.terrain.height_at(game.camera.focus);
}

fn render_screenshot(game: &mut Game, options: &Options, path: &Path) -> Result<()> {
    let view = game.view(options.size.0 as f32 / options.size.1 as f32);
    let mut renderer = Renderer::new(Target::Offscreen { size: options.size }, &game.terrain.mesh(), &models::all())?;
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
    draw(&mut renderer, game, &view, &ctx, output)?;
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
    /// None if there is no sound card: the game plays on in silence.
    audio: Option<Audio>,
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
            &models::all(),
        )?;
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
        // Only typing into a text field takes the keyboard from the game; a
        // clicked HUD button keeps egui's focus but must not block hotkeys.
        if !ctx.text_edit_focused() {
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

        match &mut r.audio {
            Some(audio) => game.sound(audio, dt.as_secs_f32()),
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
        let over_map = !over_ui(&ctx, r.cursor);
        game.pointer = r
            .cursor
            .filter(|_| over_map)
            .map(|c| (Vec2::new(c.x as f32, c.y as f32), Vec2::new(size.width as f32, size.height as f32)));
        // Interpolate first, so overlays line up with what is drawn.
        let view = game.view(size.width as f32 / size.height as f32);
        let mut output = game.ui(&ctx, input, &r.renderer);
        r.egui_state.handle_platform_output(&r.window, std::mem::take(&mut output.platform_output));
        draw(&mut r.renderer, game, &view, &ctx, output)?;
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

    /// The cursor in pixels and the window size, if the cursor is over the window.
    fn cursor(&self) -> Option<(Vec2, Vec2)> {
        let r = self.running.as_ref()?;
        let c = r.cursor?;
        let size = r.window.inner_size();
        Some((Vec2::new(c.x as f32, c.y as f32), Vec2::new(size.width as f32, size.height as f32)))
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        log::error!("{error:#}");
        self.error = Some(error);
        event_loop.exit();
    }
}

/// Whether a UI panel covers the cursor, judged from the panels' last layout
/// rather than from egui's hover state: a click that lands before the next
/// frame would otherwise fall through to the map.
fn over_ui(ctx: &egui::Context, cursor: Option<PhysicalPosition<f64>>) -> bool {
    let Some(c) = cursor else { return false };
    let ppp = ctx.pixels_per_point();
    // The root UI spans the screen on the background layer; panels sit above it.
    let layer = ctx.layer_id_at(egui::pos2(c.x as f32 / ppp, c.y as f32 / ppp));
    layer.is_some_and(|l| l.order != egui::Order::Background)
}

/// Mean ground position of the units whose owner passes `whose`.
fn army_centre(snapshot: &Snapshot, whose: impl Fn(PlayerId) -> bool) -> Option<Vec2> {
    let (sum, n) = snapshot
        .units
        .iter()
        .filter(|u| whose(u.owner))
        .fold((Vec2::ZERO, 0.0), |(s, n), u| (s + Vec2::new(u.position[0], u.position[2]), n + 1.0));
    (n > 0.0).then(|| sum / n)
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
                    KeyCode::Escape if self.game.attack_armed => self.game.attack_armed = false,
                    KeyCode::Escape if self.game.placing.is_some() => self.game.placing = None,
                    KeyCode::Escape => event_loop.exit(),
                    KeyCode::KeyF if !event.repeat && !self.game.selection.is_empty() => {
                        self.game.placing = None;
                        self.game.attack_armed = true;
                    }
                    KeyCode::KeyB | KeyCode::KeyV if !event.repeat && self.game.hq_selected() => {
                        if let Some((kind, _)) = BUILD_MENU.into_iter().find(|(_, key)| *key == code) {
                            self.game.start_placing(kind);
                        }
                    }
                    KeyCode::F1 if !event.repeat => self.game.panel.open = !self.game.panel.open,
                    KeyCode::KeyR | KeyCode::KeyT if !event.repeat => {
                        let kinds = self.game.selected_building().map(|b| b.kind.produces()).unwrap_or_default();
                        if let Some(kind) = kinds.iter().copied().find(|k| production_key(*k) == code) {
                            self.game.produce(kind);
                        }
                    }
                    KeyCode::Backspace if !event.repeat => {
                        if let Some(building) = self.game.selected_building().map(|b| b.entity) {
                            self.game.issue(Order::CancelProduction { building });
                        }
                    }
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
            WindowEvent::MouseWheel { delta, .. } if !over_ui(&ctx, r.cursor) => {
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
                // egui's own hover state lags a frame, so route by what is under the pointer.
                _ if over_ui(&ctx, r.cursor) => {}
                (MouseButton::Middle, ElementState::Pressed) => r.rotating_from = r.cursor.map(|c| c.x),
                (MouseButton::Left, ElementState::Pressed) if self.game.attack_armed => {
                    if let Some((at, size)) = self.cursor() {
                        self.game.attack_move_at(at, size);
                    }
                }
                (MouseButton::Left, ElementState::Pressed) if self.game.placing.is_some() => {
                    let keep = r.modifiers.shift_key();
                    if let Some((at, size)) = self.cursor() {
                        self.game.place_at(at, size, keep);
                    }
                }
                (MouseButton::Left, ElementState::Pressed) => {
                    self.game.drag = r.cursor.map(|c| {
                        let p = Vec2::new(c.x as f32, c.y as f32);
                        (p, p)
                    });
                }
                (MouseButton::Right, ElementState::Pressed) if self.game.attack_armed => self.game.attack_armed = false,
                (MouseButton::Right, ElementState::Pressed) if self.game.placing.is_some() => self.game.placing = None,
                (MouseButton::Right, ElementState::Pressed) => {
                    if let Some((at, size)) = self.cursor() {
                        self.game.order_at(at, size);
                    }
                }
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
