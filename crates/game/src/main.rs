//! Iron Meridian.
//!
//! Usage:
//!   iron-meridian [--seed N] [--units N] [--tanks N] [--battle] [--no-ai] [--no-vsync] [--size WxH] [--debug-ui]
//!                 [--volume 0-100] [--screen NAME]
//!   iron-meridian --screenshot out.png [--ticks N] [--battle] [--debug-ui] [--seed N] [--units N] [--size WxH]
//!                 [--camera X,Z,DISTANCE,YAW] [--screen NAME] [--pointer X,Y]
//!   iron-meridian --film out.mp4 [--seconds S] [--camera-to X,Z,DISTANCE,YAW] [--ticks N] [--battle] [--seed N]
//!                 [--units N] [--camera X,Z,DISTANCE,YAW] [--screen NAME] [--pointer X,Y]
//!
//! Controls: WASD / arrows / screen edges pan, Q/E or middle-drag rotate,
//! mouse wheel zooms, left-click or drag selects (Shift adds), right-click
//! moves the selection or attacks the enemy under the cursor, F then
//! left-click attack-moves, X stops, Ctrl+0–9 sets a control group and 0–9
//! recalls it (twice to centre on it), Space looks at the last warning, F1
//! toggles the debug panel. Click a building to select it: the letters on its
//! cards order what they show, Backspace cancels the last unit, and right-click
//! sets where new units gather. On the small map, left-click looks there and
//! right-click sends the selection. Esc gives up a half-given order, or pauses.
//!
//! A match gives each side a base, three trucks and a few riflemen; `--units`
//! sets the riflemen and `--tanks` adds tanks in front of them. `--battle` instead starts the Phase 2 test scene: two
//! armies of 500 and no bases. The computer plays red, building from the
//! start and attacking after 30 seconds, unless `--no-ai` is given.
//! A screenshot of a match queues production and shows your base; of a
//! battle, it attack-moves your army at the enemy and frames both armies.
//! `--camera` frames it by hand: a ground point in metres, how far back to
//! stand, and the turn in degrees. `--film` plays the same scene for `--ticks`
//! and then films what follows, with its sound in a .wav beside it, while the
//! camera moves to `--camera-to`. It needs ffmpeg. `--screen` names what is in
//! front of the world: menu, bloc, union or guard (choosing a side), battle,
//! pause or over. A film shows none unless asked.
//!
//! Build with `--features profile` to stream timings to the Tracy profiler.

mod app;
mod capture;
mod front;
mod play;

use anyhow::{Context, Result, bail};
use im_core::Fixed;
use im_sim::SimConfig;
use std::path::PathBuf;

pub struct Options {
    pub sim: SimConfig,
    pub size: (u32, u32),
    pub vsync: bool,
    pub screenshot: Option<PathBuf>,
    /// Film the scene here instead of opening a window.
    pub film: Option<PathBuf>,
    pub seconds: f32,
    /// Where a film's camera ends up.
    pub camera_to: Option<Framing>,
    /// 0 to 1.
    pub volume: f32,
    pub ticks: u64,
    /// Where a screenshot looks from, instead of its usual framing.
    pub camera: Option<Framing>,
    /// The screen to start on, or to photograph.
    pub screen: Option<String>,
    /// Where the pointer rests in a screenshot, in pixels.
    pub pointer: Option<glam::Vec2>,
    /// Start with the debug panel open.
    pub debug_ui: bool,
    /// Whether the computer plays the other army.
    pub ai: bool,
}

/// A camera position: the ground point looked at, metres back from it, and
/// the turn in degrees.
#[derive(Clone, Copy, Debug)]
pub struct Framing {
    pub focus: [f32; 2],
    pub distance: f32,
    pub yaw: f32,
}

fn parse_framing(v: &str) -> Result<Framing> {
    let n = v.split(',').map(str::parse).collect::<Result<Vec<f32>, _>>()?;
    let [x, z, distance, yaw] = n[..] else { bail!("--camera wants X,Z,DISTANCE,YAW, got {v}") };
    Ok(Framing { focus: [x, z], distance, yaw })
}

fn parse_args() -> Result<Options> {
    let mut o = Options {
        sim: SimConfig::skirmish(),
        size: (1600, 900),
        vsync: true,
        screenshot: None,
        film: None,
        seconds: 6.0,
        camera_to: None,
        volume: 0.8,
        ticks: 100,
        camera: None,
        screen: None,
        pointer: None,
        debug_ui: false,
        ai: true,
    };
    let (mut units, mut tanks) = (None, 0);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--seed" => o.sim.seed = value()?.parse()?,
            "--units" => units = Some(value()?.parse()?),
            "--tanks" => tanks = value()?.parse()?,
            "--battle" => o.sim = SimConfig { seed: o.sim.seed, ..SimConfig::default() },
            "--no-vsync" => o.vsync = false,
            "--debug-ui" => o.debug_ui = true,
            "--no-ai" => o.ai = false,
            "--screenshot" => o.screenshot = Some(value()?.into()),
            "--film" => o.film = Some(value()?.into()),
            "--seconds" => o.seconds = value()?.parse()?,
            "--camera-to" => o.camera_to = Some(parse_framing(&value()?)?),
            "--volume" => o.volume = value()?.parse::<f32>()?.clamp(0.0, 100.0) / 100.0,
            "--camera" => o.camera = Some(parse_framing(&value()?)?),
            "--screen" => o.screen = Some(value()?),
            "--pointer" => {
                let v = value()?;
                let (x, y) = v.split_once(',').with_context(|| format!("--pointer wants X,Y, got {v}"))?;
                o.pointer = Some(glam::Vec2::new(x.parse()?, y.parse()?));
            }
            "--ticks" => o.ticks = value()?.parse()?,
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').with_context(|| format!("--size wants WxH, got {v}"))?;
                o.size = (w.parse()?, h.parse()?);
            }
            "--help" | "-h" => {
                println!(
                    "{}",
                    include_str!("main.rs")
                        .lines()
                        .take_while(|l| l.starts_with("//!"))
                        .map(|l| l.trim_start_matches("//!").trim_start_matches(' '))
                        .collect::<Vec<_>>()
                        .join("\n")
                );
                std::process::exit(0);
            }
            other => bail!("unknown argument {other:?} (try --help)"),
        }
    }
    if let Some(units) = units {
        o.sim.units_per_player = units;
    }
    o.sim.tanks_per_player = tanks;
    o.sim.cell_size = Fixed::from_int(2);
    Ok(o)
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    #[cfg(feature = "profile")]
    tracy_client::Client::start();
    profiling::register_thread!("main");
    let options = parse_args()?;
    if let Some(path) = &options.screenshot {
        capture::screenshot(&options, path)
    } else if let Some(path) = &options.film {
        capture::film(&options, path)
    } else {
        app::run(options)
    }
}
