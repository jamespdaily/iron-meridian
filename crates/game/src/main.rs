//! Iron Meridian.
//!
//! Usage:
//!   iron-meridian [--seed N] [--units N] [--battle] [--no-ai] [--no-vsync] [--size WxH] [--debug-ui]
//!                 [--volume 0-100]
//!   iron-meridian --screenshot out.png [--ticks N] [--battle] [--debug-ui] [--seed N] [--units N] [--size WxH]
//!                 [--camera X,Z,DISTANCE,YAW]
//!   iron-meridian --film out.mp4 [--seconds S] [--camera-to X,Z,DISTANCE,YAW] [--ticks N] [--battle] [--seed N] [--units N] [--camera X,Z,DISTANCE,YAW]
//!
//! Controls: WASD / arrows / screen edges pan, Q/E or middle-drag rotate,
//! mouse wheel zooms, left-click or drag selects (Shift adds), right-click
//! moves the selection or attacks the enemy under the cursor, F then
//! left-click attack-moves, X stops, Ctrl+0–9 sets a control group and 0–9
//! recalls it (twice to centre on it), F1 toggles the debug panel, Esc quits.
//! Click a building to select it: R and T queue units there, Backspace
//! cancels the last one, and right-click sets where new units gather.
//!
//! A match gives each side a base, three trucks and a few riflemen; `--units`
//! sets the riflemen. `--battle` instead starts the Phase 2 test scene: two
//! armies of 500 and no bases. The computer plays red, building from the
//! start and attacking after 30 seconds, unless `--no-ai` is given.
//! A screenshot of a match queues production and shows your base; of a
//! battle, it attack-moves your army at the enemy and frames both armies.
//! `--camera` frames it by hand: a ground point in metres, how far back to
//! stand, and the turn in degrees. `--film` plays the same scene for `--ticks`
//! and then films what follows, with its sound in a .wav beside it, while the
//! camera moves to `--camera-to`. It needs ffmpeg.
//!
//! Build with `--features profile` to stream timings to the Tracy profiler.

mod app;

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
        debug_ui: false,
        ai: true,
    };
    let mut units = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--seed" => o.sim.seed = value()?.parse()?,
            "--units" => units = Some(value()?.parse()?),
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
        app::screenshot(&options, path)
    } else if let Some(path) = &options.film {
        app::film(&options, path)
    } else {
        app::run(options)
    }
}
