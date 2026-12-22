//! A match as the player at this keyboard sees and commands it. Nothing here needs a window.

use crate::Options;
use glam::{Vec2, Vec3};
use im_audio::{Audio, Ear, Tone};
use im_ecs::Entity;
use im_game::camera::RtsCamera;
use im_game::clock::{SimClock, TICK};
use im_game::debug_ui::{DebugAction, DebugInfo, DebugPanel, HISTORY};
use im_game::effects::Effects;
use im_game::horizon;
use im_game::hud::{self, Choice, Status};
use im_game::notices::Notices;
use im_game::overlay::{Overlay, drag_box};
use im_game::pose::Poses;
use im_game::scene::{TerrainView, building_hit, draw_ghost, draw_structures, draw_units};
use im_game::selection::{self, Selection};
use im_render::{DrawList, Renderer, SceneView, egui};
use im_sim::ai::PushAi;
use im_sim::{
    BuildingKind, BuildingView, Command, CommandSchedule, INPUT_DELAY_TICKS, Order, PlayerId, Refusal, Snapshot, World,
};
use im_ui::{Action, Canvas, View};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const SUN: Vec3 = Vec3::new(0.7, 0.42, 0.45);
const FOG_DENSITY: f32 = 0.0016;
/// The player at this keyboard. Fixed until there is a lobby.
pub const LOCAL_PLAYER: PlayerId = 0;
/// The computer opponent's slot.
const AI_PLAYER: PlayerId = 1;
/// A left-button press that moves less than this many pixels is a click, not a box.
const DRAG_THRESHOLD: f32 = 5.0;
/// How far from a unit's centre, in pixels, a click still picks it.
const PICK_RADIUS: f32 = 14.0;
/// Pressing a group key twice within this long centres the camera on the group.
const DOUBLE_TAP: Duration = Duration::from_millis(350);

/// Where the building being placed would stand, and whether it may.
pub struct Site {
    kind: BuildingKind,
    centre: im_core::FVec2,
    verdict: Result<(), Refusal>,
}

/// Everything about the running game that does not depend on the window.
pub struct Game {
    pub world: World,
    schedule: CommandSchedule,
    pub clock: SimClock,
    pub terrain: TerrainView,
    pub camera: RtsCamera,
    pub prev: Snapshot,
    pub cur: Snapshot,
    poses: Poses,
    pub effects: Effects,
    notices: Notices,
    /// Sounds for the player to hear this frame.
    pub tones: Vec<Tone>,
    /// What this frame draws besides the terrain.
    pub drawn: DrawList,
    /// The middle of each unit as drawn this frame, in the order of `cur.units`.
    centres: Vec<Vec3>,
    pub selection: Selection,
    ai: Option<PushAi>,
    /// The next left click sets an attack-move destination.
    pub attack_armed: bool,
    /// The building the next left click puts down.
    pub placing: Option<BuildingKind>,
    /// The cursor and window size in pixels, while the cursor is over the map.
    pub pointer: Option<(Vec2, Vec2)>,
    /// Where `placing` would go this frame, if the cursor is over ground.
    site: Option<Site>,
    /// Where a left-button drag started and where the cursor is now, in pixels.
    pub drag: Option<(Vec2, Vec2)>,
    /// The last control group recalled and when, to spot a double tap.
    last_recall: Option<(usize, Instant)>,
    pub panel: DebugPanel,
    /// Milliseconds per frame, most recent last.
    pub frame_times: VecDeque<f32>,
    /// Mean simulation tick time over the last stats window, in milliseconds.
    pub tick_ms: f32,
    /// Time to lay out and paint the last frame's UI, in milliseconds.
    pub ui_ms: f32,
    pub fps: f32,
}

impl Game {
    pub fn new(options: &Options) -> Game {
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
            ui_ms: 0.0,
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

    pub fn step(&mut self) {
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

    /// Plays what happened since the last call, `dt` seconds ago. While `quiet`, the world makes no noise.
    pub fn sound<B: im_audio::Backend>(&mut self, audio: &mut Audio<B>, dt: f32, quiet: bool) {
        let (focus, right) = (self.camera.target(), self.camera.right());
        let ear = Ear { focus, right, distance: self.camera.distance };
        let sources = if quiet || self.clock.paused { &[] } else { &self.effects.sources[..] };
        audio.update(&ear, &self.effects.cues, sources, dt);
        self.effects.cues.clear();
        // Orders to several buildings at once are one order to the player.
        self.tones.dedup();
        for tone in self.tones.drain(..) {
            audio.play(tone);
        }
    }

    pub fn issue(&mut self, order: Order) {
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
        Some(ground(hit))
    }

    /// The first selected building, as last drawn.
    fn selected_building(&self) -> Option<&BuildingView> {
        self.cur.buildings.iter().find(|b| self.selection.contains(b.entity))
    }

    /// What the key `key` stands for at the selected building: a unit joins the
    /// line, a building waits for a place to go.
    pub fn choose(&mut self, key: &str) {
        let Some(b) = self.selected_building() else { return };
        let Some(choice) = hud::choices(b.kind).into_iter().find(|c| c.key() == key) else { return };
        let building = b.entity;
        if choice.refusal(&self.cur, LOCAL_PLAYER, b).is_some() {
            self.tones.push(Tone::Refused);
            return;
        }
        match choice {
            Choice::Make(kind) => self.issue(Order::Produce { building, kind }),
            Choice::Place(kind) => self.start_placing(kind),
        }
    }

    /// Takes unit `number` off the selected building's line, or the last one.
    pub fn cancel(&mut self, number: Option<u32>) {
        if let Some(b) = self.selected_building().filter(|b| !b.queue.is_empty()) {
            let building = b.entity;
            self.issue(Order::CancelProduction { building, number });
        }
    }

    /// The next click attack-moves, if there is anyone to do it.
    pub fn arm_attack(&mut self) {
        if !self.selection.is_empty() {
            self.placing = None;
            self.attack_armed = true;
        }
    }

    pub fn stop(&mut self) {
        if !self.selection.is_empty() {
            self.issue(Order::Stop { units: self.selection.units().to_vec() });
        }
    }

    /// Looks at the last warning.
    pub fn jump(&mut self) {
        if let Some(w) = &self.notices.warning {
            self.camera.look_at(w.at);
        }
    }

    /// Forgets a half-given order. Whether there was one.
    pub fn disarm(&mut self) -> bool {
        std::mem::take(&mut self.attack_armed) | self.placing.take().is_some()
    }

    /// Does what was clicked on the battle screen.
    pub fn act(&mut self, action: &Action) {
        match action.name.as_str() {
            "choose" => self.choose(&action.id),
            "cancel" => self.cancel(action.id.parse().ok()),
            "only" => {
                let kinds = self.cur.units.iter().filter(|u| u.kind.name() == action.id).map(|u| u.entity);
                let kept: Vec<Entity> = kinds.filter(|e| self.selection.contains(*e)).collect();
                self.selection.select(kept, false);
                self.tones.push(Tone::Select);
            }
            "group" => self.control_group(action.id.parse().unwrap_or(0), false),
            "attack" => self.arm_attack(),
            "stop" => self.stop(),
            "jump" => self.jump(),
            other => log::error!("nothing answers to {other:?}"),
        }
    }

    pub fn is_over(&self) -> bool {
        self.world.is_over()
    }

    /// What the battle screen shows.
    pub fn hud(&self) -> View {
        let refusal = self.site.as_ref().and_then(|s| s.verdict.err());
        Status {
            cur: &self.cur,
            player: LOCAL_PLAYER,
            selection: &self.selection,
            placing: self.placing.map(|kind| (kind, refusal)),
            attack_armed: self.attack_armed,
            warning: self.notices.warning.as_ref().map(|w| w.text.as_str()),
        }
        .view()
    }

    /// Whether the selected building is making something, and not just waiting for supply.
    pub fn making(&self) -> bool {
        self.selected_building().is_some_and(|b| !b.queue.is_empty() && b.progress < 1.0)
    }

    /// Marks over the world, on a canvas of `size` pixels.
    pub fn draw_marks(&self, canvas: &mut Canvas, size: Vec2) {
        let (cur, centres, terrain) = (&self.cur, &self.centres[..], &self.terrain);
        let (camera, selection) = (&self.camera, &self.selection);
        Overlay { cur, centres, terrain, camera, selection, player: LOCAL_PLAYER, size }.draw(canvas);
        if let Some((a, b)) = self.drag.filter(|(a, b)| a.distance(*b) >= DRAG_THRESHOLD) {
            drag_box(canvas, a, b, size);
        }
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
    pub fn place_at(&mut self, at: Vec2, size: Vec2, keep: bool) {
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
    pub fn order_at(&mut self, at: Vec2, size: Vec2) {
        let enemies = self.units_on_screen(size, |owner| owner != LOCAL_PLAYER);
        let target = selection::nearest(enemies, at, PICK_RADIUS)
            .or_else(|| self.building_under(at, size).filter(|b| b.owner != LOCAL_PLAYER).map(|b| b.entity));
        self.order(self.ground_at(at, size), target);
    }

    /// The same for a place picked on the small map.
    pub fn order_on_map(&mut self, place: Vec2) {
        self.order(Some(ground(place)), None);
    }

    fn order(&mut self, place: Option<im_core::FVec2>, target: Option<Entity>) {
        let buildings: Vec<Entity> =
            self.cur.buildings.iter().map(|b| b.entity).filter(|e| self.selection.contains(*e)).collect();
        if let Some(target) = place {
            for building in &buildings {
                self.issue(Order::SetRally { building: *building, target });
            }
        }
        let units: Vec<Entity> = self.selection.units().iter().copied().filter(|e| !buildings.contains(e)).collect();
        if units.is_empty() {
            return;
        }
        if let Some(target) = target {
            self.issue(Order::Attack { units, target });
        } else if let Some(target) = place {
            self.issue(Order::MoveTo { units, target });
        }
    }

    /// Left click on the small map: looks there, or sends an armed attack-move.
    pub fn click_on_map(&mut self, place: Vec2) {
        if self.attack_armed {
            self.attack_move(ground(place));
        } else {
            self.camera.look_at(place);
        }
    }

    /// Left click while attack-move is armed.
    pub fn attack_move_at(&mut self, at: Vec2, size: Vec2) {
        match self.ground_at(at, size) {
            Some(target) => self.attack_move(target),
            None => self.attack_armed = false,
        }
    }

    fn attack_move(&mut self, target: im_core::FVec2) {
        self.attack_armed = false;
        if !self.selection.is_empty() {
            self.issue(Order::AttackMove { units: self.selection.units().to_vec(), target });
        }
    }

    /// Selects by a click at `a` or a box from `a` to `b`.
    pub fn select_at(&mut self, a: Vec2, b: Vec2, size: Vec2, add: bool) {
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

    pub fn control_group(&mut self, group: usize, assign: bool) {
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

    pub fn view(&mut self, aspect: f32) -> SceneView {
        profiling::scope!("interpolate");
        self.camera.stand_on(|p| self.terrain.height_at(p));
        let selection = &self.selection;
        let alpha = self.clock.alpha();
        // Between ticks too, so machinery and clouds move smoothly.
        let time = (self.world.tick() as f32 + alpha) * TICK.as_secs_f32();
        let is_selected = |e| selection.contains(e);
        self.drawn.clear();
        let (drawn, centres) = (&mut self.drawn, &mut self.centres);
        draw_units(&self.prev, &self.cur, alpha, &self.poses, &self.terrain, is_selected, drawn, centres);
        draw_structures(&self.cur, &self.terrain, time, is_selected, drawn);
        horizon::draw_wrecks(&self.terrain, drawn);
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

    /// Builds the debug panel and applies what it asks for.
    pub fn debug_ui(&mut self, ctx: &egui::Context, input: egui::RawInput, renderer: &Renderer) -> egui::FullOutput {
        profiling::scope!("ui");
        let (width, height) = renderer.extent();
        let times: Vec<f32> = self.frame_times.iter().copied().collect();
        // Hashing the world costs a little, so only while someone can see it.
        let state_hash = if self.panel.open { self.world.state_hash() } else { 0 };
        let info = DebugInfo {
            fps: self.fps,
            frame_times: &times,
            tick_ms: self.tick_ms,
            ui_ms: self.ui_ms,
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
        let output = ctx.run_ui(input, |root| {
            actions = self.panel.show(root.ctx(), &info, &self.clock, &self.camera);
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

/// Mean ground position of the units whose owner passes `whose`.
pub fn army_centre(snapshot: &Snapshot, whose: impl Fn(PlayerId) -> bool) -> Option<Vec2> {
    let (sum, n) = snapshot
        .units
        .iter()
        .filter(|u| whose(u.owner))
        .fold((Vec2::ZERO, 0.0), |(s, n), u| (s + Vec2::new(u.position[0], u.position[2]), n + 1.0));
    (n > 0.0).then(|| sum / n)
}

/// Converts a picked ground point into the simulation's numbers. Only the
/// command carries it into the simulation, so every peer sees the same value.
pub fn ground(place: Vec2) -> im_core::FVec2 {
    let fixed =
        |v: f32| im_core::Fixed::from_bits((v as f64 * (1u64 << im_core::Fixed::FRAC_BITS) as f64).round() as i64);
    im_core::FVec2::new(fixed(place.x), fixed(place.y))
}
