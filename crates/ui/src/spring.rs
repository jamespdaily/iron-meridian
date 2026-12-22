/// A number that is pulled towards its target, a little past it, and back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub at: f32,
    speed: f32,
}

/// Pull and drag that settle in about a fifth of a second, overshooting by about 2%.
const PULL: f32 = 24.0;
const DRAG: f32 = 0.78;
const STEP: f32 = 1.0 / 240.0;

impl Spring {
    pub fn new(at: f32) -> Spring {
        Spring { at, speed: 0.0 }
    }

    /// Moves `dt` seconds on. The same whatever the frame rate, near enough.
    pub fn follow(&mut self, target: f32, dt: f32) {
        // After a long stall it would have settled anyway.
        let mut left = dt.min(0.5);
        while left > 0.0 {
            let h = left.min(STEP);
            self.speed += (PULL * PULL * (target - self.at) - 2.0 * DRAG * PULL * self.speed) * h;
            self.at += self.speed * h;
            left -= h;
        }
        if (target - self.at).abs() < 1e-3 && self.speed.abs() < 1e-2 {
            *self = Spring::new(target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_arrives_in_a_quarter_second_and_overshoots_only_a_little() {
        for fps in [30.0, 144.0] {
            let (mut s, mut most, mut t) = (Spring::new(0.0), 0.0f32, 0.0);
            while t < 0.25 {
                s.follow(1.0, 1.0 / fps);
                most = most.max(s.at);
                t += 1.0 / fps;
            }
            assert!((s.at - 1.0).abs() < 0.03, "at {} after a quarter second at {fps} fps", s.at);
            assert!(most > 1.0 && most < 1.05, "went to {most} at {fps} fps");
        }
        let mut s = Spring::new(0.0);
        s.follow(1.0, 60.0);
        assert_eq!(s, Spring::new(1.0), "a long stall lands on the target");
    }
}
