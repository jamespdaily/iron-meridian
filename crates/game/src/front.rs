//! The screens in front of the world: which are up, what they show, and the
//! machinery on them that moves. How they look is in `data/ui`.

use crate::play::{Game, LOCAL_PLAYER};
use anyhow::{Context, Result, bail};
use glam::{Affine2, Vec2, vec2};
use im_game::minimap::Minimap;
use im_sim::TICK_RATE;
use im_ui::{Canvas, Color, Ui, View, dashes, regular};
use std::f32::consts::{PI, TAU};
use std::path::PathBuf;

const SOOT: u32 = 0x17160f;
const SULPHUR: u32 = 0xf2c511;
const NEWSPRINT: u32 = 0xefe6cc;
const OLIVE: u32 = 0x6f7440;
const DANGER: u32 = 0xe23a1c;

/// How fast the belt runs while something is being made, units a second.
const BELT_SPEED: f32 = 46.0;
/// Seconds from one blow of the press to the next.
const BLOW: f32 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Faction {
    Bloc,
    Union,
    Guard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Menu,
    /// Choosing a side, with this one's panel open.
    Factions(Faction),
    Battle,
    Paused,
}

impl Stage {
    pub fn named(name: &str) -> Result<Stage> {
        Ok(match name {
            "menu" => Stage::Menu,
            "battle" | "over" => Stage::Battle,
            "pause" => Stage::Paused,
            other => Stage::Factions(Faction::named(other).with_context(|| {
                format!("no screen called {other:?}: try menu, bloc, union, guard, battle, pause or over")
            })?),
        })
    }

    pub fn in_match(self) -> bool {
        matches!(self, Stage::Battle | Stage::Paused)
    }
}

impl Faction {
    pub fn named(name: &str) -> Option<Faction> {
        match name {
            "bloc" => Some(Faction::Bloc),
            "union" => Some(Faction::Union),
            "guard" => Some(Faction::Guard),
            _ => None,
        }
    }
}

pub struct Front {
    pub ui: Ui,
    pub canvas: Canvas,
    pub stage: Stage,
    map: Minimap,
    machinery: Machinery,
}

/// What has moved, and how far.
#[derive(Default)]
struct Machinery {
    /// Seconds of match played.
    time: f32,
    /// How far the belt has run, units.
    belt: f32,
    /// How far into a blow the press is, 0 to 1. It finishes one it has begun.
    blow: f32,
    refining: bool,
}

/// The game's art, models and sheets: beside the program when installed, in
/// the source tree while developing.
pub fn data() -> Result<PathBuf> {
    let here = std::env::current_dir().ok();
    let program = std::env::current_exe().ok();
    let source = Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    for start in [here, program, source].into_iter().flatten() {
        if let Some(found) = start.ancestors().map(|d| d.join("data")).find(|d| d.join("ui").is_dir()) {
            return Ok(found);
        }
    }
    bail!("the data folder is missing: it belongs next to the program")
}

impl Front {
    pub fn new(game: &Game, stage: Stage) -> Result<Front> {
        Ok(Front {
            ui: Ui::load(&data()?.join("ui"))?,
            canvas: Canvas::default(),
            stage,
            map: Minimap::new(&game.terrain),
            machinery: Machinery::default(),
        })
    }

    /// Whether the player commands the battle, and not a menu over it.
    pub fn commanding(&self, game: &Game) -> bool {
        self.stage == Stage::Battle && !game.is_over()
    }

    /// Where on the ground a pixel of the small map is, and whether the map is what is under it.
    pub fn on_map(&self, at: Vec2) -> Option<(Vec2, bool)> {
        let (share, front) = self.ui.on("map", at)?;
        Some((self.map.ground(share), front))
    }

    /// Lays out and paints everything over the world, for a window of `size` pixels.
    pub fn frame(&mut self, game: &Game, size: Vec2, dt: f32) {
        profiling::scope!("game ui");
        let screens = match self.stage {
            Stage::Menu => vec![("menu/main", View::default().flag("always", true))],
            Stage::Factions(open) => vec![("menu/factions", factions(open))],
            Stage::Battle | Stage::Paused => {
                let mut screens = vec![("bloc/hud", game.hud())];
                if game.is_over() {
                    screens.push(("bloc/over", ending(game.world.winner().map(|w| w == LOCAL_PLAYER), game.cur.tick)));
                } else if self.stage == Stage::Paused {
                    screens.push(("bloc/pause", View::default()));
                }
                screens
            }
        };
        if self.commanding(game) {
            self.machinery.run(game, dt);
        }
        self.ui.frame(&screens, size, dt);
        self.canvas.begin(size);
        if self.stage.in_match() {
            game.draw_marks(&mut self.canvas, size);
        }
        let (map, machinery) = (&self.map, &self.machinery);
        self.ui.paint(&mut self.canvas, |name, arg, room, canvas, _| match name {
            "map" => map.draw(canvas, &game.cur, LOCAL_PLAYER, &game.camera, size.x / size.y),
            "flow" => machinery.flow(canvas),
            "press" => machinery.press(canvas),
            "belt" => machinery.belt(canvas, room),
            "lamp" => machinery.lamp(canvas),
            "tally" => tally(canvas, arg.parse().unwrap_or(0)),
            other => log::error!("nothing paints {other:?}"),
        });
    }

    /// Gets a screen to where it settles, for a picture of it.
    pub fn settle(&mut self, game: &Game, size: Vec2, pointer: Option<Vec2>) {
        self.ui.point(pointer);
        for _ in 0..8 {
            self.frame(game, size, 0.5);
        }
    }
}

fn factions(open: Faction) -> View {
    let state = |f, open_name: &'static str, shut: &'static str| if f == open { open_name } else { shut };
    View::default()
        .flag("always", true)
        .flag("bloc_open", open == Faction::Bloc)
        .flag("union_open", open == Faction::Union)
        .flag("guard_open", open == Faction::Guard)
        .text("bloc", state(Faction::Bloc, "open", "shut"))
        .text("union", state(Faction::Union, "open", "shut"))
        .text("guard", state(Faction::Guard, "open", "shut"))
        .text("bloc_poster", state(Faction::Bloc, "poster-open", "poster-shut"))
        .text("union_poster", state(Faction::Union, "poster-open", "poster-shut"))
        .text("guard_poster", state(Faction::Guard, "poster-open", "poster-shut"))
}

/// The end of a match `tick` ticks long. `won` is `None` for a draw.
fn ending(won: Option<bool>, tick: u64) -> View {
    let (verdict, line, result) = match won {
        Some(true) => ("Victory", "Quota met", "sulphur-print"),
        Some(false) => ("Defeat", "The line has stopped", "print"),
        None => ("Draw", "Nobody left to clock in", "print"),
    };
    let seconds = tick / TICK_RATE as u64;
    let line = format!("{line}, after {}:{:02}.", seconds / 60, seconds % 60);
    View::default().text("verdict", verdict).text("line", line).text("result", result)
}

impl Machinery {
    fn run(&mut self, game: &Game, dt: f32) {
        self.time += dt;
        let making = game.making();
        if making {
            self.belt += BELT_SPEED * dt;
        }
        if making || self.blow > 0.0 {
            self.blow += dt / BLOW;
            if self.blow >= 1.0 {
                self.blow = if making { self.blow.fract() } else { 0.0 };
            }
        }
        let own = game.cur.buildings.iter().filter(|b| b.owner == LOCAL_PLAYER);
        self.refining = own.map(|b| b.crude).sum::<i32>() > 0;
    }

    /// Crude on its way to being fuel, 96 by 48.
    fn flow(&self, canvas: &mut Canvas) {
        let pipe = [vec2(0.0, 24.0), vec2(60.0, 24.0)];
        canvas.stroke(&pipe, false, 16.0, Color::hex(OLIVE));
        if self.refining {
            for dash in dashes(&pipe, 18.0, 14.0, -self.time * 36.0) {
                canvas.stroke(&dash, false, 16.0, Color::hex(SULPHUR));
            }
        }
        canvas.fill(&[vec2(56.0, 0.0), vec2(96.0, 24.0), vec2(56.0, 48.0)], Color::hex(SULPHUR));
    }

    /// The press over the first crate, 120 by 66: up slowly, down hard.
    fn press(&self, canvas: &mut Canvas) {
        let lift = if self.blow < 0.75 { (self.blow / 0.75 * PI / 2.0).sin() } else { 1.0 - (self.blow - 0.75) / 0.25 };
        let ram = 48.0 - 24.0 * lift.clamp(0.0, 1.0);
        canvas.block(vec2(48.0, 10.0), vec2(70.0, ram + 6.0), Color::hex(NEWSPRINT));
        canvas.block(vec2(4.0, 2.0), vec2(116.0, 16.0), Color::hex(NEWSPRINT));
        canvas.block(vec2(10.0, ram), vec2(110.0, ram + 16.0), Color::hex(SULPHUR));
    }

    fn belt(&self, canvas: &mut Canvas, size: Vec2) {
        let half = size.y / 2.0;
        let round = |x: f32, from: f32| {
            (0..=12).map(move |i| vec2(x, half) + half * Vec2::from_angle(from + PI * i as f32 / 12.0))
        };
        let outline: Vec<Vec2> = round(size.x - half, -PI / 2.0).chain(round(half, PI / 2.0)).collect();
        canvas.fill(&outline, Color::hex(OLIVE));
        // A bolt on each wheel shows it turning, as fast as the belt runs.
        let wheels = 10;
        let apart = (size.x - 2.0 * half - 2.0) / (wheels - 1) as f32;
        for i in 0..wheels {
            let at = vec2(half + 1.0 + apart * i as f32, half);
            canvas.fill(&regular(at, 13.0, 24), Color::hex(NEWSPRINT));
            canvas.fill(&regular(at, 9.0, 20), Color::hex(SOOT));
            let bolt = at + Vec2::from_angle(self.belt / 13.0) * 4.5;
            canvas.fill(&regular(bolt, 2.5, 8), Color::hex(NEWSPRINT));
        }
    }

    /// The warning lamp, 84 by 84, turning like the ones on a factory wall.
    fn lamp(&self, canvas: &mut Canvas) {
        let middle = Vec2::splat(42.0);
        let glow = 0.5 + 0.5 * (self.time * TAU * 1.2).cos();
        canvas.fill(&regular(middle, 38.0, 40), Color::hex(SOOT));
        canvas.fill(&regular(middle, 28.0, 32), Color::hex(0x7a1c0c).mix(Color::hex(DANGER), 0.35 + 0.65 * glow));
        let shine: Vec<Vec2> = (0..=6).map(|i| middle + 20.0 * Vec2::from_angle(PI + i as f32 / 6.0 * 1.4)).collect();
        canvas.stroke(&shine, false, 6.0, Color::hex(0xffd2c4).fade(0.4 + 0.6 * glow));
        canvas.stroke(&[vec2(42.0, 4.0), vec2(42.0, 80.0)], false, 4.0, Color::hex(SOOT));
        canvas.stroke(&[vec2(4.0, 42.0), vec2(80.0, 42.0)], false, 4.0, Color::hex(SOOT));
    }
}

/// Health as fifteen blocks, `lit` of them full.
fn tally(canvas: &mut Canvas, lit: u32) {
    let upright = canvas.transform;
    // Leaning with the plate it is on.
    canvas.transform = upright * Affine2::from_mat2(glam::Mat2::from_cols(Vec2::X, vec2(-0.2, 1.0)));
    for i in 0..15 {
        let x = 5.0 + i as f32 * 14.0;
        let color = Color::hex(SOOT).fade(if i < lit { 1.0 } else { 0.22 });
        canvas.fill(&[vec2(x, 0.0), vec2(x + 10.0, 0.0), vec2(x + 10.0, 24.0), vec2(x, 24.0)], color);
    }
    canvas.transform = upright;
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_ui::Value;

    #[test]
    fn a_match_ends_with_its_verdict_and_how_long_it_took() {
        let shown = |won| {
            let view = ending(won, 725 * TICK_RATE as u64);
            ["verdict", "line"].map(|name| match view.get(name) {
                Some(Value::Text(t)) => t.clone(),
                other => panic!("{other:?}"),
            })
        };
        assert_eq!(shown(Some(true)), ["Victory", "Quota met, after 12:05."]);
        assert_eq!(shown(Some(false)), ["Defeat", "The line has stopped, after 12:05."]);
        assert_eq!(shown(None)[0], "Draw");
    }

    #[test]
    fn every_screen_has_a_name_to_photograph_it_by() {
        assert_eq!(Stage::named("menu").unwrap(), Stage::Menu);
        assert_eq!(Stage::named("union").unwrap(), Stage::Factions(Faction::Union));
        assert!(Stage::named("lobby").is_err());
    }
}
