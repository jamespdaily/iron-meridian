//! Which sounds are heard, how loud and from where. A battle makes hundreds
//! of sounds a second; played as they come they would be noise.

use crate::bank::{Hum, Sound};
use glam::{Vec2, Vec3};

/// Something to be heard once, at a place.
#[derive(Clone, Copy, Debug)]
pub struct Cue {
    pub sound: Sound,
    pub at: Vec3,
    /// 1 for the sound as made; its size, for an explosion.
    pub level: f32,
}

/// Something making a steady noise.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub hum: Hum,
    pub at: Vec3,
    pub level: f32,
}

/// Where the player listens from: the spot they look at, not the camera, so
/// that what is in the middle of the screen is what is heard.
#[derive(Clone, Copy, Debug)]
pub struct Ear {
    pub focus: Vec3,
    /// The camera's right along the ground, as (x, z).
    pub right: Vec2,
    /// How far back the camera stands, metres.
    pub distance: f32,
}

/// How a place sounds from an ear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub gain: f32,
    /// -1 left to 1 right.
    pub pan: f32,
    /// Too far off to be crisp.
    pub far: bool,
}

/// Zooming out this much counts as walking away by one metre.
const ZOOM_WEIGHT: f32 = 0.55;
/// Past this many metres the air has taken the top off a sound.
const FAR: f32 = 150.0;

impl Ear {
    /// How something at `at` sounds, if it is down to half its loudness (a
    /// quarter of its power) at `reach` metres.
    pub fn hear(&self, at: Vec3, reach: f32) -> Heard {
        let off = Vec2::new(at.x - self.focus.x, at.z - self.focus.z);
        let back = self.distance * ZOOM_WEIGHT;
        let d = (off.length_squared() + back * back).sqrt();
        // Never hard to one side: that is unpleasant on headphones.
        let pan = off.dot(self.right) / (off.length() + 0.6 * self.distance).max(1.0) * 0.95;
        Heard { gain: 1.0 / (1.0 + (d / reach).powi(2)), pan, far: d > FAR }
    }
}

/// How a kind of sound sits in the mix.
struct Place {
    gain: f32,
    reach: f32,
    /// How many may play at once.
    voices: usize,
}

fn place(sound: Sound) -> Place {
    let (gain, reach, voices) = match sound {
        Sound::Rifle => (0.26, 95.0, 12),
        Sound::Cannon => (0.62, 170.0, 7),
        Sound::Explosion => (0.62, 200.0, 8),
        Sound::Collapse => (0.85, 230.0, 3),
        Sound::Dirt => (0.12, 55.0, 5),
        Sound::Metal => (0.13, 70.0, 5),
    };
    Place { gain, reach, voices }
}

/// Loudness and reach of a hum.
fn hum_place(hum: Hum) -> (f32, f32) {
    match hum {
        Hum::Tank => (0.25, 60.0),
        Hum::Truck => (0.15, 50.0),
        Hum::Tracks => (0.13, 55.0),
        Hum::Fire => (0.13, 60.0),
        Hum::Works => (0.24, 50.0),
    }
}

/// Quieter than this is not worth a voice.
const FLOOR: f32 = 0.004;

/// One sound to start.
#[derive(Clone, Copy, Debug)]
pub struct Voice {
    pub sound: Sound,
    pub heard: Heard,
}

struct Playing {
    sound: Sound,
    gain: f32,
    left: f32,
}

/// Keeps count of what is playing.
#[derive(Default)]
pub struct Mixer {
    playing: Vec<Playing>,
}

impl Mixer {
    /// Lets `dt` seconds go by.
    pub fn pass(&mut self, dt: f32) {
        self.playing.retain_mut(|p| {
            p.left -= dt;
            p.left > 0.0
        });
    }

    /// Chooses which of `cues` to play: the loudest, up to each kind's number
    /// of voices. Those left out make the rest a little louder, so a big fight
    /// still sounds bigger. `lasts` is how long a kind of sound goes on.
    pub fn choose(&mut self, cues: &[Cue], ear: &Ear, lasts: impl Fn(Sound) -> f32) -> Vec<Voice> {
        let mut out = Vec::new();
        for sound in Sound::ALL {
            let Place { gain, reach, voices } = place(sound);
            let mut heard: Vec<Heard> = cues
                .iter()
                .filter(|c| c.sound == sound)
                .map(|c| {
                    let h = ear.hear(c.at, reach * c.level.sqrt());
                    Heard { gain: h.gain * gain * c.level.sqrt(), ..h }
                })
                .filter(|h| h.gain > FLOOR)
                .collect();
            heard.sort_by(|a, b| b.gain.total_cmp(&a.gain));
            let wanted = heard.len();
            // Only voices at least half as loud hold a new one back, so a
            // distant fight never silences a shot under the player's nose.
            let as_loud =
                |playing: &[Playing], g: f32| playing.iter().filter(|p| p.sound == sound && p.gain > g / 2.0).count();
            let first = out.len();
            for h in heard {
                if as_loud(&self.playing, h.gain) < voices {
                    self.playing.push(Playing { sound, gain: h.gain, left: lasts(sound) });
                    out.push(Voice { sound, heard: h });
                }
            }
            let crowd = wanted as f32 / (out.len() - first).max(1) as f32;
            for v in &mut out[first..] {
                v.heard.gain *= crowd.powf(0.25).min(1.5);
            }
        }
        out
    }
}

/// One voice for all the sources of `hum`: their powers added, from the
/// direction most of it comes from. A crowd is louder than one, but not
/// without limit.
pub fn blend(sources: &[Source], hum: Hum, ear: &Ear) -> Heard {
    let (gain, reach) = hum_place(hum);
    let (mut power, mut side) = (0.0, 0.0);
    for s in sources.iter().filter(|s| s.hum == hum) {
        let h = ear.hear(s.at, reach);
        let p = (h.gain * s.level).powi(2);
        power += p;
        side += p * h.pan;
    }
    let sum = power.sqrt();
    Heard { gain: gain * sum / (1.0 + 0.35 * sum), pan: if power > 0.0 { side / power } else { 0.0 }, far: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EAR: Ear = Ear { focus: Vec3::new(100.0, 0.0, 100.0), right: Vec2::X, distance: 60.0 };

    fn cue(sound: Sound, x: f32) -> Cue {
        Cue { sound, at: Vec3::new(100.0 + x, 0.0, 100.0), level: 1.0 }
    }

    #[test]
    fn sounds_come_from_their_side_and_fade_with_distance_and_zoom() {
        let (left, right) = (EAR.hear(cue(Sound::Rifle, -40.0).at, 90.0), EAR.hear(cue(Sound::Rifle, 40.0).at, 90.0));
        assert!(left.pan < -0.2 && right.pan > 0.2);
        assert_eq!(left.gain, right.gain);
        let away = EAR.hear(cue(Sound::Rifle, 300.0).at, 90.0);
        assert!(away.gain < right.gain / 4.0 && away.far && !right.far);
        let high = Ear { distance: 400.0, ..EAR };
        assert!(high.hear(EAR.focus, 90.0).gain < EAR.hear(EAR.focus, 90.0).gain / 2.0);
    }

    #[test]
    fn a_storm_of_shots_is_held_to_its_voices_and_the_near_ones_win() {
        let cues: Vec<Cue> = (0..200).map(|i| cue(Sound::Rifle, 200.0 - i as f32)).collect();
        let mut mixer = Mixer::default();
        let voices = mixer.choose(&cues, &EAR, |_| 0.6);
        assert_eq!(voices.len(), place(Sound::Rifle).voices);
        assert!(voices.iter().all(|v| v.heard.pan < 0.3), "the nearest were picked");
        assert!(mixer.choose(&cues, &EAR, |_| 0.6).is_empty(), "no room until some finish");
        mixer.pass(1.0);
        assert!(!mixer.choose(&cues, &EAR, |_| 0.6).is_empty());
    }

    #[test]
    fn a_distant_fight_does_not_silence_a_shot_close_by() {
        let mut mixer = Mixer::default();
        mixer.choose(&vec![cue(Sound::Cannon, 400.0); 50], &EAR, |_| 2.0);
        assert_eq!(mixer.choose(&[cue(Sound::Cannon, 0.0)], &EAR, |_| 2.0).len(), 1);
    }

    #[test]
    fn many_engines_are_one_louder_engine() {
        let tank = |x: f32| Source { hum: Hum::Tank, at: Vec3::new(x, 0.0, 100.0), level: 1.0 };
        let one = blend(&[tank(120.0)], Hum::Tank, &EAR);
        let forty = blend(&[tank(120.0); 40], Hum::Tank, &EAR);
        assert!(forty.gain > one.gain * 1.5 && forty.gain < one.gain * 6.3);
        assert!((forty.pan - one.pan).abs() < 1e-3 && one.pan > 0.0);
        assert_eq!(blend(&[], Hum::Tank, &EAR).gain, 0.0);
    }
}
