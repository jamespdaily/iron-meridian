//! Turns real time into simulation ticks, with pause, single-step and speed.
//!
//! Only how often ticks run changes; each tick is identical, so none of this
//! can affect determinism.

use im_sim::TICK_RATE;
use std::time::Duration;

pub const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICK_RATE as u64);
/// Most ticks run per frame; past this the game slows down rather than spiralling.
pub const MAX_TICKS_PER_FRAME: u32 = 8;
pub const SPEEDS: [f32; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];

#[derive(Clone, Debug)]
pub struct SimClock {
    pub paused: bool,
    pub speed: f32,
    accumulator: Duration,
    pending_steps: u32,
}

impl Default for SimClock {
    fn default() -> Self {
        SimClock { paused: false, speed: 1.0, accumulator: Duration::ZERO, pending_steps: 0 }
    }
}

impl SimClock {
    pub fn new() -> SimClock {
        SimClock::default()
    }

    /// Runs exactly one extra tick on the next frame; used while paused.
    pub fn step_once(&mut self) {
        self.pending_steps += 1;
    }

    /// How many ticks to run for a frame that took `dt`.
    pub fn advance(&mut self, dt: Duration) -> u32 {
        let mut ticks = std::mem::take(&mut self.pending_steps);
        if self.paused {
            return ticks;
        }
        self.accumulator += dt.mul_f32(self.speed);
        while self.accumulator >= TICK && ticks < MAX_TICKS_PER_FRAME {
            self.accumulator -= TICK;
            ticks += 1;
        }
        if ticks >= MAX_TICKS_PER_FRAME {
            self.accumulator = self.accumulator.min(TICK);
        }
        ticks
    }

    /// How far between the last two ticks to draw (0..=1). Paused shows the last tick exactly.
    pub fn alpha(&self) -> f32 {
        if self.paused { 1.0 } else { (self.accumulator.as_secs_f32() / TICK.as_secs_f32()).clamp(0.0, 1.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn one_tick_per_fifty_milliseconds_with_the_remainder_kept() {
        let mut c = SimClock::new();
        assert_eq!(c.advance(ms(30)), 0);
        assert_eq!(c.advance(ms(30)), 1);
        assert!((c.alpha() - 0.2).abs() < 1e-4, "10 ms of 50 left over: {}", c.alpha());
        assert_eq!(c.advance(ms(120)), 2);
    }

    #[test]
    fn paused_runs_nothing_but_single_steps() {
        let mut c = SimClock { paused: true, ..SimClock::new() };
        assert_eq!(c.advance(ms(500)), 0);
        c.step_once();
        assert_eq!(c.advance(ms(500)), 1);
        assert_eq!(c.advance(ms(500)), 0, "a step runs once");
        assert_eq!(c.alpha(), 1.0);
    }

    #[test]
    fn speed_scales_time() {
        let mut c = SimClock { speed: 2.0, ..SimClock::new() };
        assert_eq!(c.advance(ms(100)), 4);
        let mut c = SimClock { speed: 0.25, ..SimClock::new() };
        assert_eq!(c.advance(ms(199)), 0);
        assert_eq!(c.advance(ms(1)), 1);
    }

    #[test]
    fn a_long_stall_is_capped_instead_of_spiralling() {
        let mut c = SimClock::new();
        assert_eq!(c.advance(Duration::from_secs(5)), MAX_TICKS_PER_FRAME);
        assert!(c.advance(ms(0)) <= 1, "the backlog was dropped");
    }
}
