//! Sound: a bank of sounds made in code, rules for which of them are heard,
//! and the output, to a sound card or to memory.

mod bank;
mod mix;
mod synth;
mod tape;

pub use bank::{Hum, Sound, Tone};
pub use mix::{Cue, Ear, Source};
pub use synth::RATE;
pub use tape::{Tape, write_wav};

use anyhow::{Result, anyhow};
use bank::Bank;
pub use kira::backend::Backend;
use kira::backend::DefaultBackend;
use kira::effect::compressor::CompressorBuilder;
use kira::effect::filter::FilterBuilder;
use kira::effect::reverb::ReverbBuilder;
use kira::effect::{Effect, EffectBuilder};
use kira::info::Info;
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle, StaticSoundSettings};
use kira::track::{MainTrackBuilder, TrackBuilder, TrackHandle};
use kira::{AudioManager, AudioManagerSettings, Decibels, Frame, Tween};
use mix::{Mixer, blend};
use std::fmt::Debug;
use std::sync::Arc;
use std::time::Duration;
use synth::Dice;

/// Loudness of the player's own sounds against the battlefield.
fn tone_gain(tone: Tone) -> f32 {
    match tone {
        Tone::Select => 0.16,
        Tone::Order => 0.16,
        Tone::Refused => 0.16,
        Tone::Placed => 0.32,
        Tone::Ready => 0.2,
        Tone::UnderAttack => 0.26,
        Tone::Victory | Tone::Defeat => 0.42,
    }
}

/// One-off sounds of a tick start anywhere in the next this many seconds: a
/// tick's worth of rifles all at once would be one bang.
const SPREAD: f32 = 0.05;

pub struct Audio<B: Backend = DefaultBackend> {
    manager: AudioManager<B>,
    /// The battlefield close by, and far off, where it is dull and echoes.
    near: TrackHandle,
    far: TrackHandle,
    tones: TrackHandle,
    sound_data: Vec<Vec<StaticSoundData>>,
    tone_data: Vec<StaticSoundData>,
    /// By `Hum`; always playing, mostly silent.
    hums: Vec<StaticSoundHandle>,
    wind: StaticSoundHandle,
    mixer: Mixer,
    dice: Dice,
}

impl Audio {
    /// Opens the default sound card. `volume` is 0 to 1.
    pub fn open(volume: f32) -> Result<Audio> {
        Audio::start(volume, Default::default())
    }
}

impl Audio<Tape> {
    /// Plays into memory; `read` takes what was played.
    pub fn to_tape(volume: f32) -> Result<Audio<Tape>> {
        Audio::start(volume, ())
    }

    /// The next `seconds` of output, as left and right.
    pub fn read(&mut self, seconds: f32) -> Vec<[f32; 2]> {
        self.manager.backend_mut().read((seconds * RATE as f32).round() as usize)
    }
}

impl<B: Backend> Audio<B> {
    fn start(volume: f32, backend_settings: B::Settings) -> Result<Audio<B>>
    where
        B::Error: Debug,
    {
        // Sums of loud sounds are eased in under full scale, never cut off square.
        let main = MainTrackBuilder::new().volume(decibels(volume)).with_effect(Ceiling);
        let mut manager = AudioManager::<B>::new(AudioManagerSettings {
            capacities: Default::default(),
            main_track_builder: main,
            internal_buffer_size: 128,
            backend_settings,
        })
        .map_err(|e| anyhow!("no sound output: {e:?}"))?;

        // A heavy moment pushes everything else on the battlefield down.
        let squeeze = CompressorBuilder::new()
            .threshold(-12.0)
            .ratio(2.0)
            .attack_duration(Duration::from_millis(4))
            .release_duration(Duration::from_millis(220));
        let mut world = manager.add_sub_track(TrackBuilder::new().with_effect(squeeze))?;
        let near = TrackBuilder::new().sound_capacity(128).with_effect(ReverbBuilder::new().feedback(0.55).mix(0.05));
        let far = TrackBuilder::new()
            .sound_capacity(128)
            .with_effect(FilterBuilder::new().cutoff(1100.0))
            .with_effect(ReverbBuilder::new().feedback(0.82).damping(0.5).mix(0.3));
        let (mut near, far) = (world.add_sub_track(near)?, world.add_sub_track(far)?);
        let tones = manager.add_sub_track(TrackBuilder::new())?;

        let bank = Bank::build();
        let mut steady = |samples: &[f32]| {
            let settings = StaticSoundSettings::new().loop_region(..).volume(Decibels::SILENCE);
            near.play(StaticSoundData { settings, ..data(samples) }).map_err(|e| anyhow!("{e:?}"))
        };
        let hums = bank.hums.iter().map(|h| steady(h)).collect::<Result<_>>()?;
        let wind = steady(&bank.wind)?;
        Ok(Audio {
            near,
            far,
            tones,
            sound_data: bank.sounds.iter().map(|takes| takes.iter().map(|s| data(s)).collect()).collect(),
            tone_data: bank.tones.iter().map(|s| data(s)).collect(),
            hums,
            wind,
            mixer: Mixer::default(),
            dice: Dice::new(1),
            manager,
        })
    }

    /// One frame of the battlefield: starts the loudest of `cues`, and sets
    /// the steady sounds to match `sources`. `dt` is the seconds since the last.
    pub fn update(&mut self, ear: &Ear, cues: &[Cue], sources: &[Source], dt: f32) {
        self.mixer.pass(dt);
        let sounds = &self.sound_data;
        for voice in self.mixer.choose(cues, ear, |s| sounds[s as usize][0].duration().as_secs_f32()) {
            let takes = &sounds[voice.sound as usize];
            let take = &takes[(self.dice.roll() * takes.len() as f32) as usize % takes.len()];
            let settings = StaticSoundSettings::new()
                .start_time(Duration::from_secs_f32(self.dice.roll() * SPREAD))
                .playback_rate(self.dice.between(0.95, 1.05) as f64)
                .volume(decibels(voice.heard.gain))
                .panning(voice.heard.pan);
            let track = if voice.heard.far { &mut self.far } else { &mut self.near };
            if let Err(e) = track.play(take.with_settings(settings)) {
                log::debug!("dropped a sound: {e:?}");
            }
        }
        let ease = Tween { duration: Duration::from_millis(180), ..Default::default() };
        for hum in Hum::ALL {
            let heard = blend(sources, hum, ear);
            self.hums[hum as usize].set_volume(decibels(heard.gain), ease);
            self.hums[hum as usize].set_panning(heard.pan, ease);
        }
        // The higher the view, the more of what is heard is wind.
        self.wind.set_volume(decibels(0.025 + 0.05 * (ear.distance / 400.0).min(1.0)), ease);
    }

    pub fn play(&mut self, tone: Tone) {
        let settings = StaticSoundSettings::new().volume(decibels(tone_gain(tone)));
        if let Err(e) = self.tones.play(self.tone_data[tone as usize].with_settings(settings)) {
            log::debug!("dropped {tone:?}: {e:?}");
        }
    }
}

fn data(samples: &[f32]) -> StaticSoundData {
    let frames: Arc<[Frame]> = samples.iter().map(|x| Frame::from_mono(*x)).collect();
    StaticSoundData { sample_rate: RATE, frames, settings: StaticSoundSettings::new(), slice: None }
}

fn decibels(gain: f32) -> Decibels {
    Decibels((20.0 * gain.max(1e-6).log10()).max(Decibels::SILENCE.0))
}

/// Leaves quiet sound alone and bends loud sound over so it never reaches 1.
struct Ceiling;

impl Ceiling {
    fn bend(x: f32) -> f32 {
        const KNEE: f32 = 0.6;
        let over = x.abs() - KNEE;
        if over <= 0.0 { x } else { (KNEE + (0.98 - KNEE) * (over / (0.98 - KNEE)).tanh()).copysign(x) }
    }
}

impl EffectBuilder for Ceiling {
    type Handle = ();

    fn build(self) -> (Box<dyn Effect>, ()) {
        (Box::new(self), ())
    }
}

impl Effect for Ceiling {
    fn process(&mut self, input: &mut [Frame], _dt: f64, _info: &Info) {
        for f in input {
            *f = Frame::new(Ceiling::bend(f.left), Ceiling::bend(f.right));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec2, Vec3};

    const EAR: Ear = Ear { focus: Vec3::ZERO, right: Vec2::X, distance: 60.0 };

    fn loudness(tape: &[[f32; 2]]) -> [f32; 2] {
        [0, 1].map(|side| (tape.iter().map(|f| f[side] * f[side]).sum::<f32>() / tape.len() as f32).sqrt())
    }

    #[test]
    fn a_shot_to_the_left_is_heard_on_the_left() {
        let mut audio = Audio::to_tape(1.0).unwrap();
        audio.update(&EAR, &[], &[], 0.05);
        audio.read(1.0);
        let quiet = loudness(&audio.read(0.5));
        audio.update(&EAR, &[Cue { sound: Sound::Cannon, at: Vec3::new(-50.0, 0.0, 0.0), level: 1.0 }], &[], 0.05);
        let [left, right] = loudness(&audio.read(0.5));
        assert!(left > right * 1.3, "{left} left, {right} right");
        assert!(right > quiet[1] * 3.0, "{right} against {quiet:?} of wind");
    }

    #[test]
    fn the_biggest_battle_never_overloads_the_output() {
        let mut audio = Audio::to_tape(1.0).unwrap();
        let mut peak = 0.0f32;
        for tick in 0..60 {
            let at = |i: usize| Vec3::new((i * 7 % 60) as f32 - 30.0, 0.0, (i * 13 % 50) as f32 - 25.0);
            let cues: Vec<Cue> =
                (0..60).map(|i| Cue { sound: Sound::ALL[(i + tick) % 6], at: at(i + tick), level: 1.5 }).collect();
            let sources: Vec<Source> =
                (0..200).map(|i| Source { hum: Hum::ALL[i % 5], at: at(i), level: 1.0 }).collect();
            audio.update(&EAR, &cues, &sources, 0.05);
            for f in audio.read(0.05) {
                peak = peak.max(f[0].abs()).max(f[1].abs());
            }
        }
        assert!(peak > 0.4 && peak < 0.99, "peak {peak}");
    }

    #[test]
    fn engines_stop_when_their_source_goes() {
        let mut audio = Audio::to_tape(1.0).unwrap();
        let tank = [Source { hum: Hum::Tank, at: Vec3::ZERO, level: 1.0 }];
        audio.update(&EAR, &[], &tank, 0.05);
        audio.read(0.5);
        let running = loudness(&audio.read(1.0))[0];
        audio.update(&EAR, &[], &[], 0.05);
        audio.read(0.5);
        let gone = loudness(&audio.read(1.0))[0];
        assert!(running > gone * 3.0, "{running} running, {gone} after");
    }
}
