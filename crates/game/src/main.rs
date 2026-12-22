//! Iron Meridian.
//!
//! Usage:
//!   iron-meridian [--seed N] [--units N] [--no-ai] [--no-vsync] [--size WxH] [--debug-ui]
//!   iron-meridian --screenshot out.png [--ticks N] [--debug-ui] [--seed N] [--units N] [--size WxH]
//!
//! Controls: WASD / arrows / screen edges pan, Q/E or middle-drag rotate,
//! mouse wheel zooms, left-click or drag selects (Shift adds), right-click
//! moves the selection or attacks the enemy under the cursor, F then
//! left-click attack-moves, X stops, Ctrl+0–9 sets a control group and 0–9
//! recalls it (twice to centre on it), F1 toggles the debug panel, Esc quits.
//! `--units` is the size of each army. The computer plays the red army and
//! attacks after 30 seconds unless `--no-ai` is given. A screenshot sends
//! your army to attack-move at the enemy, then frames both armies.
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
    pub ticks: u64,
    /// Start with the debug panel open.
    pub debug_ui: bool,
    /// Whether the computer plays the other army.
    pub ai: bool,
}

fn parse_args() -> Result<Options> {
    let mut o = Options {
        sim: SimConfig::default(),
        size: (1600, 900),
        vsync: true,
        screenshot: None,
        ticks: 100,
        debug_ui: false,
        ai: true,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--seed" => o.sim.seed = value()?.parse()?,
            "--units" => o.sim.units_per_player = value()?.parse()?,
            "--no-vsync" => o.vsync = false,
            "--debug-ui" => o.debug_ui = true,
            "--no-ai" => o.ai = false,
            "--screenshot" => o.screenshot = Some(value()?.into()),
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
    o.sim.cell_size = Fixed::from_int(2);
    Ok(o)
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    #[cfg(feature = "profile")]
    tracy_client::Client::start();
    profiling::register_thread!("main");
    let options = parse_args()?;
    match options.screenshot.clone() {
        Some(path) => app::screenshot(&options, &path),
        None => app::run(options),
    }
}
