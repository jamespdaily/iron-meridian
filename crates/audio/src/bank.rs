//! Every sound in the game, built in code when it starts, as the models are.

use crate::synth::{Dice, Filter, Phase, RATE, hit, ring, round, shot, slide};
use std::f32::consts::TAU;

/// How many takes each battlefield sound has, so repeats don't sound stamped out.
const TAKES: u64 = 5;

/// A one-off sound out on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Rifle,
    Cannon,
    Explosion,
    Collapse,
    /// A bullet into the ground.
    Dirt,
    /// A bullet off armour.
    Metal,
}

impl Sound {
    pub const ALL: [Sound; 6] =
        [Sound::Rifle, Sound::Cannon, Sound::Explosion, Sound::Collapse, Sound::Dirt, Sound::Metal];
}

/// A sound that goes on as long as its source does. There is one voice of
/// each, however many sources: forty engines are one louder engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hum {
    Tank,
    Truck,
    /// Track links and squeal, while a tank moves.
    Tracks,
    Fire,
    /// Pumps and presses in a working building.
    Works,
}

impl Hum {
    pub const ALL: [Hum; 5] = [Hum::Tank, Hum::Truck, Hum::Tracks, Hum::Fire, Hum::Works];
}

/// A sound for the player alone, with no place on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Select,
    Order,
    Refused,
    /// A building was put down.
    Placed,
    /// A unit or building is finished.
    Ready,
    UnderAttack,
    Victory,
    Defeat,
}

impl Tone {
    pub const ALL: [Tone; 8] = [
        Tone::Select,
        Tone::Order,
        Tone::Refused,
        Tone::Placed,
        Tone::Ready,
        Tone::UnderAttack,
        Tone::Victory,
        Tone::Defeat,
    ];
}

/// Mono samples at `RATE` for everything.
pub struct Bank {
    /// By `Sound`, then take.
    pub sounds: Vec<Vec<Vec<f32>>>,
    pub hums: Vec<Vec<f32>>,
    pub tones: Vec<Vec<f32>>,
    pub wind: Vec<f32>,
}

impl Bank {
    /// Builds everything, a thread to each kind of sound.
    pub fn build() -> Bank {
        std::thread::scope(|s| {
            let sounds: Vec<_> =
                Sound::ALL.map(|k| s.spawn(move || (0..TAKES).map(|take| sound(k, take)).collect())).into();
            let hums: Vec<_> = Hum::ALL.map(|k| s.spawn(move || hum(k))).into();
            let tones: Vec<_> = Tone::ALL.map(|k| s.spawn(move || tone(k))).into();
            let wind = s.spawn(wind);
            let done = "building a sound does not panic";
            Bank {
                sounds: sounds.into_iter().map(|t| t.join().expect(done)).collect(),
                hums: hums.into_iter().map(|t| t.join().expect(done)).collect(),
                tones: tones.into_iter().map(|t| t.join().expect(done)).collect(),
                wind: wind.join().expect(done),
            }
        })
    }
}

fn sound(kind: Sound, take: u64) -> Vec<f32> {
    let mut dice = Dice::new(kind as u64 * 100 + take);
    match kind {
        Sound::Rifle => rifle(&mut dice),
        Sound::Cannon => cannon(&mut dice),
        Sound::Explosion => explosion(&mut dice),
        Sound::Collapse => collapse(&mut dice),
        Sound::Dirt => dirt(&mut dice),
        Sound::Metal => metal(&mut dice),
    }
}

/// A sharp crack, a woody knock under it, and a short slap off the ground.
fn rifle(dice: &mut Dice) -> Vec<f32> {
    let pitch = dice.between(0.88, 1.14);
    let echo = dice.between(0.05, 0.085);
    let (mut crack, mut body, mut tail, mut thump) =
        (Filter::default(), Filter::default(), Filter::default(), Phase::default());
    shot(0.6, |t| {
        let n = dice.noise();
        let crack = crack.run(n, 2600.0 * pitch, 0.8).high * hit(t, 0.0004, 0.011);
        let body = body.run(n, 950.0 * pitch, 1.6).band * hit(t, 0.0008, 0.038) * 1.7;
        let thump = thump.sine(slide(t, 210.0, 85.0, 0.02) * pitch) * hit(t, 0.001, 0.03) * 0.45;
        let far = hit(t - echo, 0.004, 0.10) * 0.22 + hit(t, 0.01, 0.16) * 0.12;
        let tail = tail.run(n, slide(t, 2600.0, 500.0, 0.12), 0.7).low * far * 2.0;
        ((crack + body + thump) * 1.8).tanh() + tail
    })
}

/// The blast, a chest-deep boom, and a roll that dies away over the hills.
fn cannon(dice: &mut Dice) -> Vec<f32> {
    let pitch = dice.between(0.92, 1.08);
    let (mut crack, mut blast, mut roll, mut boom, mut sub) =
        (Filter::default(), Filter::default(), Filter::default(), Phase::default(), Phase::default());
    let swell = dice.between(0.28, 0.4);
    shot(2.4, |t| {
        let n = dice.noise();
        let crack = crack.run(n, 1800.0, 0.7).high * hit(t, 0.0004, 0.012) * 0.9;
        let blast = blast.run(n, slide(t, 5200.0, 420.0, 0.09) * pitch, 0.8).low * hit(t, 0.001, 0.17) * 3.2;
        let boom = boom.sine(slide(t, 190.0, 58.0, 0.06) * pitch) * hit(t, 0.002, 0.2) * 0.8;
        let sub = sub.sine(42.0 * pitch) * hit(t, 0.01, 0.35) * 0.22;
        let away = hit(t, 0.05, 0.55) * 0.5 + hit(t - swell, 0.12, 0.5) * 0.35;
        let roll = roll.run(n, slide(t, 1100.0, 260.0, 0.5), 0.7).low * away * 1.8;
        ((crack + blast + boom + sub) * 1.5).tanh() + roll
    })
}

/// A fuel-fed burst: deep, dirty, and followed by falling scrap.
fn explosion(dice: &mut Dice) -> Vec<f32> {
    let pitch = dice.between(0.85, 1.15);
    let scrap: Vec<_> =
        (0..14).map(|_| (dice.between(0.25, 1.9), dice.between(700.0, 3200.0), dice.between(0.04, 0.16))).collect();
    let (mut blast, mut fire, mut bits, mut boom) =
        (Filter::default(), Filter::default(), Filter::default(), Phase::default());
    shot(3.0, |t| {
        let n = dice.noise();
        let blast = blast.run(n, slide(t, 6000.0, 380.0, 0.16) * pitch, 0.8).low * hit(t, 0.002, 0.32) * 3.4;
        let boom = boom.sine(slide(t, 130.0, 42.0, 0.12) * pitch) * hit(t, 0.004, 0.36) * 0.75;
        // Fire rushing in after the blast.
        let fire = fire.run(n, slide(t, 1400.0, 260.0, 0.6), 0.9).band * hit(t - 0.08, 0.15, 0.55) * 1.5;
        let bits =
            bits.run(n, 3000.0, 0.7).high * scrap.iter().map(|(s, _, a)| hit(t - s, 0.001, 0.012) * a).sum::<f32>();
        let clang: f32 =
            scrap.iter().step_by(3).map(|(s, f, a)| ring(t - s, *f, &[(1.0, 0.5, 0.05), (2.76, 0.3, 0.03)]) * a).sum();
        ((blast + boom) * 1.6).tanh() + fire + bits + clang
    })
}

/// A building coming down: masonry in lumps, steel giving way, dust settling.
fn collapse(dice: &mut Dice) -> Vec<f32> {
    let lumps: Vec<_> = (0..26)
        .map(|i| {
            let when = i as f32 * 0.09 + dice.between(0.0, 0.12);
            (when, dice.between(55.0, 130.0), dice.between(0.3, 1.0) * (1.3 - when / 3.2))
        })
        .collect();
    let groan = dice.between(0.9, 1.1);
    let (mut rumble, mut crush, mut dust) = (Filter::default(), Filter::default(), Filter::default());
    let (mut a, mut b) = (Phase::default(), Phase::default());
    shot(4.2, |t| {
        let n = dice.noise();
        let knocks: f32 = lumps.iter().map(|(s, _, a)| hit(t - s, 0.003, 0.06) * a).sum();
        let thuds: f32 = lumps.iter().map(|(s, f, a)| ring(t - s, *f, &[(1.0, 1.0, 0.09)]) * a).sum();
        let whole = (t / 0.25).min(1.0) * hit(t - 2.0, 0.001, 0.8).max(if t < 2.0 { 1.0 } else { 0.0 });
        let rumble = rumble.run(n, 260.0, 0.8).low * whole * 2.4;
        let crush = crush.run(n, 850.0, 0.9).band * knocks * 2.0;
        let dust = dust.run(n, 2600.0, 0.7).high * hit(t - 1.2, 1.0, 1.1) * 0.16;
        // Two beams bending against each other.
        let bend = 1.0 + 0.12 * (t * 2.3).sin() - 0.05 * t;
        let steel = (a.sine(172.0 * groan * bend) * b.sine(263.0 * groan * bend)) * hit(t - 0.15, 0.3, 0.7) * 0.35;
        ((rumble + crush + thuds * 0.45) * 0.9).tanh() + dust + steel
    })
}

fn dirt(dice: &mut Dice) -> Vec<f32> {
    let pitch = dice.between(0.8, 1.3);
    let (mut thud, mut spray, mut low) = (Filter::default(), Filter::default(), Phase::default());
    shot(0.28, |t| {
        let n = dice.noise();
        let thud = thud.run(n, slide(t, 900.0, 260.0, 0.02) * pitch, 0.9).low * hit(t, 0.0006, 0.022) * 2.2;
        let low = low.sine(slide(t, 170.0, 80.0, 0.02) * pitch) * hit(t, 0.001, 0.02) * 0.3;
        let spray = spray.run(n, 3800.0 * pitch, 0.7).band * hit(t - 0.008, 0.01, 0.05) * 0.4;
        (thud + low).tanh() + spray
    })
}

/// A ping; every other take whines off into the distance.
fn metal(dice: &mut Dice) -> Vec<f32> {
    let pitch = dice.between(0.8, 1.35);
    let whine = if dice.roll() < 0.5 { dice.between(0.12, 0.24) } else { 0.0 };
    let from = dice.between(2600.0, 3800.0);
    let (mut tick, mut fly) = (Filter::default(), Phase::default());
    const PLATE: [(f32, f32, f32); 6] = [
        (870.0, 0.5, 0.07),
        (1490.0, 0.7, 0.06),
        (2330.0, 0.6, 0.045),
        (3410.0, 0.45, 0.035),
        (4720.0, 0.3, 0.02),
        (6240.0, 0.2, 0.014),
    ];
    shot(0.55, |t| {
        let tick = tick.run(dice.noise(), 3200.0, 0.7).high * hit(t, 0.0002, 0.004);
        let fly = fly.sine(slide(t, from, from * 0.42, 0.22)) * hit(t - 0.01, 0.02, 0.13) * whine;
        tick + ring(t, pitch, &PLATE) * 0.5 + fly
    })
}

/// Samples in `seconds`, and the nearest pitch to `hertz` that fits it a whole number of times.
fn span(seconds: f32) -> usize {
    (seconds * RATE as f32) as usize
}
fn fit(hertz: f32, seconds: f32) -> f32 {
    (hertz * seconds).round() / seconds
}

/// Noise that repeats with the loop.
fn noise(n: usize, seed: u64) -> Vec<f32> {
    let mut dice = Dice::new(seed);
    (0..n).map(|_| dice.noise()).collect()
}

fn hum(kind: Hum) -> Vec<f32> {
    match kind {
        Hum::Tank => engine(900, 27.0, 6, 95.0, 0.55),
        Hum::Truck => engine(910, 41.0, 4, 150.0, 0.35),
        Hum::Tracks => tracks(),
        Hum::Fire => fire(),
        Hum::Works => works(),
    }
}

/// A diesel: `firing` strokes a second from `cylinders` that are none of them
/// quite alike, knocking a block that rings at `block` hertz.
fn engine(seed: u64, firing: f32, cylinders: usize, block: f32, clatter: f32) -> Vec<f32> {
    const SECONDS: f32 = 3.0;
    let n = span(SECONDS);
    let cycles = (firing * SECONDS / cylinders as f32).round() as usize;
    let strokes = cycles * cylinders;
    let mut dice = Dice::new(seed);
    let quirks: Vec<_> = (0..cylinders).map(|_| (dice.between(0.65, 1.0), dice.between(-0.07, 0.07))).collect();
    let fuel: Vec<f32> = (0..strokes).map(|_| dice.between(0.88, 1.0)).collect();
    let hiss = noise(n, seed + 1);
    let (mut low, mut pipe, mut knock) = (Filter::default(), Filter::default(), Filter::default());
    let mut rest = Filter::default();
    round(n, |i| {
        // How far into the current stroke, seconds. Each cylinder fires a little early or late.
        let x = i as f32 / n as f32 * strokes as f32;
        let stroke = x as usize % strokes;
        let (strength, late) = quirks[stroke % cylinders];
        let t = (x.fract() - 0.1 - late) * SECONDS / strokes as f32;
        let push = hit(t, 0.0015, 0.009) * strength * fuel[stroke];
        let low = low.run(push, block, 2.2).band * 1.6;
        let pipe = pipe.run(push * (1.0 + 0.5 * hiss[i]), block * 3.1, 2.0).band * 2.6;
        let knock = knock.run(hiss[i] * hit(t, 0.0003, 0.003) * strength, 1700.0, 1.0).band * clatter * 2.4;
        // Every stroke pushes the same way; only the shaking is sound.
        rest.run(((low + pipe) * 1.4).tanh() + knock, 40.0, 0.7).high
    })
}

/// Links slapping over the wheels, and a dry squeal that comes and goes.
fn tracks() -> Vec<f32> {
    const SECONDS: f32 = 2.8;
    let n = span(SECONDS);
    let links = 31usize;
    let mut dice = Dice::new(920);
    let slaps: Vec<_> =
        (0..links).map(|_| (dice.between(0.45, 1.0), dice.between(0.85, 1.2), dice.between(0.0, 0.25))).collect();
    let grit = noise(n, 921);
    let (mut clank, mut ground, mut dry) = (Filter::default(), Filter::default(), Filter::default());
    let (squeal, sway) = (fit(1130.0, SECONDS), fit(0.7, SECONDS));
    round(n, |i| {
        let t = i as f32 / RATE as f32;
        let x = i as f32 / n as f32 * links as f32;
        let (loud, pitch, late) = slaps[x as usize % links];
        let since = (x.fract() - late) * SECONDS / links as f32;
        let plate = ring(since, pitch, &[(410.0, 0.5, 0.018), (1130.0, 0.35, 0.012), (2210.0, 0.2, 0.007)]) * loud;
        let clank = clank.run(grit[i] * hit(since, 0.0005, 0.008) * loud, 1500.0, 1.2).band * 0.8;
        let ground = ground.run(grit[i], 240.0, 0.8).low * 0.9;
        let rub = (0.5 - 0.5 * (TAU * sway * t).cos()).powi(3);
        let dry = dry.run((TAU * squeal * t + 1.5 * (TAU * sway * 6.0 * t).sin()).sin().signum(), 2300.0, 5.0).band;
        plate + clank + ground + dry * rub * 0.035
    })
}

fn fire() -> Vec<f32> {
    const SECONDS: f32 = 4.0;
    let n = span(SECONDS);
    let hiss = noise(n, 930);
    let mut dice = Dice::new(931);
    let mut pops = vec![0.0f32; n];
    for _ in 0..70 {
        let (at, loud) = (dice.roll() * n as f32, dice.roll().powi(3) * 0.9 + 0.08);
        for k in 0..span(0.02) {
            pops[(at as usize + k) % n] += hit(k as f32 / RATE as f32, 0.0003, 0.003) * loud;
        }
    }
    let gusts = [fit(0.5, SECONDS), fit(1.3, SECONDS), fit(3.1, SECONDS)];
    let (mut roar, mut lick, mut snap) = (Filter::default(), Filter::default(), Filter::default());
    round(n, |i| {
        let t = i as f32 / RATE as f32;
        let gust = 0.7 + 0.14 * gusts.iter().map(|f| (TAU * f * t + f * 9.0).sin()).sum::<f32>();
        let roar = roar.run(hiss[i], 190.0, 0.8).low * gust * 1.5;
        let lick = lick.run(hiss[i], 620.0 * gust, 0.8).band * gust * 0.22;
        roar + lick + snap.run(hiss[i] * pops[i], 2400.0, 0.9).band * 1.2
    })
}

/// A beam engine's stroke, a press, and steam let off between them.
fn works() -> Vec<f32> {
    const SECONDS: f32 = 4.8;
    let n = span(SECONDS);
    let air = noise(n, 940);
    let (mut hum, mut puff, mut thud) = (Filter::default(), Filter::default(), Filter::default());
    let (mains, wobble) = (fit(50.0, SECONDS), fit(1.25, SECONDS));
    round(n, |i| {
        let t = i as f32 / RATE as f32;
        let since = |every: f32, offset: f32| (t - offset).rem_euclid(every);
        let press = since(2.4, 0.3);
        let stroke = since(0.8, 0.05);
        let whirr =
            ((TAU * mains * t).sin() + 0.4 * (TAU * mains * 3.0 * t).sin()) * (0.8 + 0.2 * (TAU * wobble * t).sin());
        let thud = thud.run(air[i], 210.0, 1.0).low * hit(press, 0.004, 0.09) * 5.0
            + ring(press, 1.0, &[(63.0, 0.9, 0.12), (347.0, 0.12, 0.1), (811.0, 0.08, 0.07)]);
        let pump = ring(stroke, 1.0, &[(92.0, 0.35, 0.05), (523.0, 0.06, 0.03)]);
        let steam = puff.run(air[i], 3100.0, 0.8).band * hit(since(2.4, 1.3), 0.05, 0.22) * 0.35;
        hum.run(whirr, 420.0, 0.8).low * 0.09 + thud + pump + steam
    })
}

/// Open country: what is heard when nothing is happening.
fn wind() -> Vec<f32> {
    const SECONDS: f32 = 12.0;
    let n = span(SECONDS);
    let air = noise(n, 950);
    let sway = [fit(0.09, SECONDS), fit(0.17, SECONDS), fit(0.42, SECONDS)];
    let (mut low, mut whistle) = (Filter::default(), Filter::default());
    round(n, |i| {
        let t = i as f32 / RATE as f32;
        let gust = 0.55 + 0.15 * sway.iter().map(|f| (TAU * f * t + f * 40.0).sin()).sum::<f32>();
        let low = low.run(air[i], 160.0 + 260.0 * gust, 0.7).low;
        low * gust + whistle.run(air[i], 500.0 + 500.0 * gust, 3.0).band * gust * gust * 0.12
    })
}

/// Notes on brass: a buzz that brightens as it is blown harder.
fn brass(t: f32, hertz: f32, starts: f32, lasts: f32) -> f32 {
    let t = t - starts;
    if t < 0.0 || t > lasts + 0.4 {
        return 0.0;
    }
    let blown = (t / 0.045).min(1.0) * if t > lasts { (-(t - lasts) / 0.09).exp() } else { 1.0 - 0.25 * t / lasts };
    let shake = 0.004 * (TAU * 5.2 * t).sin() * (t / 0.4).min(1.0);
    (1..=9)
        .map(|k| {
            let k = k as f32;
            // Higher partials speak later and only when it is loud.
            (TAU * hertz * k * (t + shake / TAU)).sin() * blown.powf(0.6 + 0.35 * k) / k.powf(0.9)
        })
        .sum::<f32>()
        * 0.3
}

fn tone(kind: Tone) -> Vec<f32> {
    let mut dice = Dice::new(960 + kind as u64);
    match kind {
        // A switch thrown on a steel panel.
        Tone::Select => {
            let mut f = Filter::default();
            shot(0.09, |t| {
                let n = dice.noise();
                let clicks = hit(t, 0.0002, 0.0035) + 0.6 * hit(t - 0.021, 0.0002, 0.003);
                f.run(n * clicks, 2100.0, 2.5).band + ring(t, 1.0, &[(640.0, 0.25, 0.012), (1730.0, 0.15, 0.008)])
            })
        }
        // A telegraph key: dot, dash.
        Tone::Order => {
            let mut f = Filter::default();
            shot(0.24, |t| {
                let key = |from: f32, to: f32| {
                    if t > from { ((t - from) / 0.003).min(1.0) * ((to - t) / 0.004).clamp(0.0, 1.0) } else { 0.0 }
                };
                let on = key(0.004, 0.045) + key(0.085, 0.185);
                let knock = hit(t - 0.004, 0.0003, 0.004) + hit(t - 0.085, 0.0003, 0.004);
                (TAU * 720.0 * t).sin() * on * 0.32 + f.run(dice.noise() * knock, 1500.0, 1.5).band
            })
        }
        // A buzzer that will not have it.
        Tone::Refused => {
            let (mut f, mut p) = (Filter::default(), Phase::default());
            shot(0.26, |t| {
                let on = (t / 0.004).min(1.0) * if t > 0.09 && t < 0.12 { 0.0 } else { 1.0 };
                f.run(if p.run(118.0) < 0.5 { 1.0 } else { -1.0 }, 900.0, 0.8).low * on
            })
        }
        // A rivet driven home.
        Tone::Placed => {
            let mut f = Filter::default();
            const BEAM: [(f32, f32, f32); 5] = [
                (196.0, 0.8, 0.14),
                (517.0, 0.5, 0.16),
                (983.0, 0.35, 0.12),
                (1622.0, 0.2, 0.08),
                (2470.0, 0.12, 0.05),
            ];
            shot(0.7, |t| {
                let blow = f.run(dice.noise(), 600.0, 0.8).low * hit(t, 0.0005, 0.03) * 2.0;
                blow + ring(t, 1.0, &BEAM) + 0.55 * ring(t - 0.13, 1.06, &BEAM)
            })
        }
        // Two strokes of a shop-floor bell.
        Tone::Ready => {
            const BELL: [(f32, f32, f32); 5] = [
                (784.0, 0.7, 0.42),
                (1568.0, 0.35, 0.3),
                (2117.0, 0.3, 0.2),
                (3340.0, 0.18, 0.12),
                (4390.0, 0.1, 0.07),
            ];
            shot(1.3, |t| ring(t, 1.0, &BELL) + 0.8 * ring(t - 0.17, 1.0, &BELL))
        }
        // A hand-cranked siren.
        Tone::UnderAttack => {
            let (mut p, mut f) = (Phase::default(), Filter::default());
            shot(1.9, |t| {
                let crank = (t / 0.55).min(1.0).powf(0.6) * (1.0 - ((t - 1.0) / 1.4).clamp(0.0, 0.6));
                let x = p.run(190.0 + 330.0 * crank);
                let chopped = (x * 2.0 - 1.0) * 0.6 + if x < 0.5 { 0.4 } else { -0.4 };
                f.run(chopped, 1500.0, 0.9).low * crank * ((1.9 - t) / 0.6).clamp(0.0, 1.0)
            })
        }
        // B flat major, up to the octave and held.
        Tone::Victory => shot(3.6, |t| {
            const TUNE: [(f32, f32, f32); 9] = [
                (233.1, 0.0, 0.22),
                (293.7, 0.26, 0.22),
                (349.2, 0.52, 0.22),
                (466.2, 0.8, 1.9),
                (349.2, 0.8, 1.9),
                (293.7, 0.8, 1.9),
                (233.1, 0.8, 1.9),
                (116.5, 0.0, 0.7),
                (116.5, 0.8, 1.9),
            ];
            TUNE.iter().map(|(f, s, l)| brass(t, *f, *s, *l)).sum()
        }),
        // The same horns, going down into the minor.
        Tone::Defeat => shot(4.0, |t| {
            const TUNE: [(f32, f32, f32); 7] = [
                (233.1, 0.0, 0.5),
                (207.7, 0.6, 0.5),
                (185.0, 1.2, 0.5),
                (174.6, 1.8, 1.6),
                (138.6, 1.8, 1.6),
                (116.5, 1.8, 1.6),
                (58.3, 1.8, 1.6),
            ];
            TUNE.iter().map(|(f, s, l)| brass(t, *f, *s, *l) * 0.9).sum()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_loud_enough_starts_and_ends_quietly() {
        let bank = Bank::build();
        let shots = bank.sounds.iter().flatten().chain(&bank.tones);
        for (i, s) in shots.enumerate() {
            let peak = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!((peak - 0.9).abs() < 1e-3, "{i}: peak {peak}"); // NaN fails too
            assert!(s[0].abs() < 0.25 && s[s.len() - 1].abs() < 0.01, "{i}: {} to {}", s[0], s[s.len() - 1]);
            let mean = s.iter().sum::<f32>() / s.len() as f32;
            assert!(mean.abs() < 0.02, "{i}: sits {mean} off centre");
        }
        assert!(bank.sounds.iter().all(|takes| takes[0] != takes[1]));
    }

    #[test]
    fn loops_join_without_a_seam() {
        let bank = Bank::build();
        for (i, s) in bank.hums.iter().chain([&bank.wind]).enumerate() {
            let steps: Vec<f32> = s.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
            let biggest = steps.iter().fold(0.0f32, |m, x| m.max(*x));
            let seam = (s[0] - s[s.len() - 1]).abs();
            assert!(seam <= biggest, "{i}: a step of {seam} at the seam, {biggest} inside");
            let mean = s.iter().sum::<f32>() / s.len() as f32;
            assert!(mean.abs() < 0.02, "{i}: sits {mean} off centre");
        }
    }
}
