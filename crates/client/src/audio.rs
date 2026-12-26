//! Sound (docs/design/sound.md, ADR 0032). Every sound is a row of `data/sounds.toml`: made in code here
//! (`render`), or a recording in `data/sounds/` of the row's name. The sound card's own thread mixes them
//! with `Mixer::mix`, the same function the tests call; the game only sends it small messages.
pub mod chain;
pub mod music;

use glam::DVec3;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex};

/// The rate the rows are rendered at; the mixer plays them at the sound card's.
pub const RATE: f32 = 48000.0;
/// The most voices at once; past it the quietest one-shot goes.
pub const VOICES: usize = 32;
/// The most plays of one row at once: past it more of the same (a hall of hammers) is only louder, and takes the voices of all else.
pub const ALIKE: usize = 6;

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Wave {
    /// White noise through a band-pass filter at `freq`.
    Noise,
    /// Air moving past: noise through resonances that wander, swelling with its own gusts (`rate`, `depth`,
    /// `wander`). A loop, made around itself so its gust pattern goes round without a seam.
    Air,
    /// Many drops: short rings at random times, pitches, strengths (`rate`, `depth`, `vary`, `decay`); a rain field.
    Drops,
    Sine,
    Triangle,
    Square,
}

/// Whose volume slider it follows (the settings' Sound page).
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Bus {
    World = 0,
    Steps = 1,
    Music = 3,
    Ui = 2,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    wave: Wave,
    /// Hz at its start and its end: a tone's pitch, a noise's filter.
    freq: [f32; 2],
    /// How narrow a noise's filter is.
    #[serde(default = "one")]
    q: f32,
    #[serde(default = "attack")]
    attack: f32,
    /// Seconds to fall to a thousandth; a loop has none.
    #[serde(default)]
    decay: f32,
    #[serde(default = "one")]
    gain: f32,
    #[serde(default)]
    delay: f32,
    /// A texture's events a second: `air`'s gusts, `drops`' drops.
    #[serde(default)]
    rate: Option<f32>,
    /// A texture's swing, 0..1: how far loudness rises and falls (`air`), or density (`drops`).
    #[serde(default)]
    depth: Option<f32>,
    /// How far `air`'s resonances wander either way, in octaves.
    #[serde(default)]
    wander: Option<f32>,
    /// How far one `drops` drop's pitch strays from the next, in octaves.
    #[serde(default)]
    vary: Option<f32>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub name: String,
    pub bus: Bus,
    /// Metres at which it is gone.
    #[serde(default = "reach")]
    pub reach: f32,
    /// Its loudest sample.
    #[serde(default = "one")]
    pub gain: f32,
    /// How many different takes are made of it.
    #[serde(default = "one_n")]
    pub variants: u32,
    /// The share each play's pitch varies by.
    #[serde(default)]
    pub pitch: f32,
    /// How wide a loop stands around the head: 0 hears one take in the middle, 1 hears two takes of it
    /// uncorrelated, one an ear. A breeze or a rain field has no single place; a fire has.
    #[serde(default)]
    pub width: f32,
    /// Seconds of a sound that goes round; 0 for one that plays once.
    #[serde(default, rename = "loop")]
    pub loops: f32,
    /// How much the mix turns it up or down, dB: its place among the others. `gain` is the sound's own.
    #[serde(default)]
    pub mix: f32,
    /// Metres at which it is half as loud as at the head: a small thing's 4, a bursting boiler's some 30.
    #[serde(default = "near")]
    pub near: f32,
    /// How far it turns the world and the music down while it is loud, dB. What does is never turned down itself.
    #[serde(default)]
    pub duck: f32,
    #[serde(default)]
    pub layer: Vec<Layer>,
    /// Made from other sounds instead of layers (ADR 0048): rows by name, or recordings in data/sounds/base/.
    #[serde(default)]
    pub from: Vec<Base>,
    #[serde(default, rename = "chain")]
    chain_toml: Vec<toml::Table>,
    #[serde(default, rename = "spread")]
    spread_toml: toml::Table,
    /// The chain of its recordings, if it has any (`chain` is for what is made in code).
    #[serde(default, rename = "polish")]
    polish_toml: Vec<toml::Table>,
    /// The changes made to every take in turn, and how far each take's numbers stray (read by `parse`).
    #[serde(skip)]
    pub chain: Vec<chain::Step>,
    #[serde(skip)]
    pub spread: Vec<chain::Spread>,
    #[serde(skip)]
    pub polish: Vec<chain::Step>,
}

impl Row {
    /// `mix` as a factor.
    fn level(&self) -> f32 {
        10f32.powf(self.mix / 20.0)
    }
}

/// One sound a row is made from: a row's name, or a recording `data/sounds/base/<base>.wav`.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Base {
    pub base: String,
    #[serde(default = "one")]
    pub gain: f32,
    #[serde(default)]
    pub delay: f32,
}
fn one() -> f32 {
    1.0
}
fn one_n() -> u32 {
    1
}
fn attack() -> f32 {
    0.002
}
fn reach() -> f32 {
    24.0
}
fn near() -> f32 {
    4.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    sound: Vec<Row>,
}

/// Reads and checks the rows: names once each, every number in its range.
pub fn parse(text: &str) -> Result<Vec<Row>, String> {
    let mut f: File = toml::from_str(text).map_err(|e| e.to_string())?;
    for r in &mut f.sound {
        let name = r.name.clone();
        let bad = |what: &str| format!("sound '{name}': {what}");
        r.chain = r.chain_toml.iter().map(chain::Step::parse).collect::<Result<_, _>>().map_err(|e| bad(&e))?;
        r.polish = r.polish_toml.iter().map(chain::Step::parse).collect::<Result<_, _>>().map_err(|e| bad(&e))?;
        r.spread = chain::parse_spread(&r.spread_toml).map_err(|e| bad(&e))?;
        if r.spread.iter().any(|p| !r.chain.iter().any(|s| s.kind == p.step)) {
            return Err(bad("a spread on a step its chain does not have"));
        }
        // a switched-off step is checked, then left out; its spread draws nothing without it
        let on: Vec<bool> = r.chain_toml.iter().map(chain::Step::is_on).collect();
        let mut on = on.into_iter();
        r.chain.retain(|_| on.next().unwrap());
        let mut on = r.polish_toml.iter().map(chain::Step::is_on);
        r.polish.retain(|_| on.next().unwrap());
        if r.loops > 0.0 && r.chain.iter().chain(&r.polish).any(|s| matches!(s.name(), "trim" | "fade")) {
            return Err(bad("a loop's chain has no trim or fade (it goes round)"));
        }
        if r.from.iter().any(|b| !(0.0..=2.0).contains(&b.gain) || !(0.0..=10.0).contains(&b.delay) || (r.loops > 0.0 && b.delay >= r.loops)) {
            return Err(bad("a base's gain 0..2, delay 0..10 (within a loop)"));
        }
    }
    // a row made from itself, directly or through others, is refused: follow every row's bases
    for r in &f.sound {
        let mut path = vec![r.name.as_str()];
        fn walk<'a>(rows: &'a [Row], path: &mut Vec<&'a str>) -> Result<(), String> {
            let Some(r) = rows.iter().find(|r| r.name == *path.last().unwrap()) else { return Ok(()) };
            for b in &r.from {
                if b.base == path[0] {
                    return Err(format!("sound '{}': made from itself (through {})", path[0], path[1..].iter().chain([&b.base.as_str()]).map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", ")));
                }
                if !path.contains(&b.base.as_str()) {
                    path.push(&b.base);
                    walk(rows, path)?;
                    path.pop();
                }
            }
            Ok(())
        }
        walk(&f.sound, &mut path)?;
    }
    for r in &f.sound {
        let bad = |what: &str| Err(format!("sound '{}': {what}", r.name));
        if f.sound.iter().filter(|o| o.name == r.name).count() > 1 {
            return bad("its name is used twice");
        }
        if r.layer.is_empty() == r.from.is_empty() || !(1..=8).contains(&r.variants) {
            return bad("needs layers or bases (`from`), not both, and 1 to 8 variants");
        }
        if !(0.0..=2.0).contains(&r.gain) || !(1.0..=200.0).contains(&r.reach) || !(0.0..=0.5).contains(&r.pitch) || !(r.loops == 0.0 || (0.5..=60.0).contains(&r.loops)) {
            return bad("gain 0..2, reach 1..200, pitch 0..0.5, loop 0.5..60 or none");
        }
        if !(-24.0..=12.0).contains(&r.mix) || !(1.0..=100.0).contains(&r.near) || !(0.0..=18.0).contains(&r.duck) {
            return bad("mix -24..12 dB, near 1..100 m, duck 0..18 dB");
        }
        if !(0.0..=1.0).contains(&r.width) || (r.width > 0.0 && (r.loops == 0.0 || r.layer.is_empty())) {
            return bad("width 0..1, and a wide row is a loop of layers (`from` bases carry no second side)");
        }
        for l in &r.layer {
            if l.freq.iter().any(|f| !(20.0..=16000.0).contains(f)) || !(0.5..=20.0).contains(&l.q) || !(0.0..=2.0).contains(&l.gain) {
                return bad("a layer's freq 20..16000, q 0.5..20, gain 0..2");
            }
            if l.wave == Wave::Noise && (l.q < 0.6 || l.freq.iter().any(|f| *f > 7000.0)) {
                return bad("a noise layer's q from 0.6, freq to 7000 (past that its filter is not stable)");
            }
            let texture = matches!(l.wave, Wave::Air | Wave::Drops);
            if !texture && [l.rate, l.depth, l.wander, l.vary].iter().any(Option::is_some) {
                return bad("rate, depth, wander and vary are a texture's (`air` or `drops`)");
            }
            if texture {
                if r.loops <= 0.0 || l.delay != 0.0 {
                    return bad("a texture (`air` or `drops`) is a loop, and it has no delay");
                }
                let (rate, wander, vary) = (l.rate.unwrap_or(if l.wave == Wave::Air { 0.15 } else { 400.0 }), l.wander.unwrap_or(1.0), l.vary.unwrap_or(0.5));
                let (rmin, rmax) = if l.wave == Wave::Air { (0.01, 10.0) } else { (1.0, 1500.0) };
                if !(rmin..=rmax).contains(&rate) || !(0.0..=1.0).contains(&l.depth.unwrap_or(0.6)) || !(0.0..=4.0).contains(&wander) || !(0.0..=3.0).contains(&vary) {
                    return bad("a texture's rate (air 0.01..10, drops 1..1500 a second), depth 0..1, wander 0..4, vary 0..3");
                }
                if l.wave == Wave::Drops && (!(0.001..=1.0).contains(&l.decay) || !(0.0005..=0.02).contains(&l.attack)) {
                    return bad("a drop field's decay 0.001..1 s (its longest ring) and attack 0.0005..0.02 s");
                }
                if l.wave == Wave::Air && l.decay != 0.0 {
                    return bad("air has no decay (it blows round the whole loop)");
                }
            }
            if r.loops > 0.0 {
                // (a layer with a decay is a note in the loop; without, it sounds all the way round)
                if !(0.0005..=10.0).contains(&l.attack) || !(0.0..r.loops).contains(&l.delay) || !(0.0..=20.0).contains(&l.decay) || l.attack + l.decay > r.loops || (l.decay == 0.0 && l.delay != 0.0) {
                    return bad("in a loop a layer's attack 0.0005..10, delay within the loop (none without a decay), decay 0..20, and no longer than the loop");
                }
            } else if !(0.0005..=1.0).contains(&l.attack) || !(0.0..=1.0).contains(&l.delay) || !(0.005..=4.0).contains(&l.decay) {
                return bad("a layer's attack 0.0005..1, delay 0..1, decay 0.005..4");
            }
        }
    }
    Ok(f.sound)
}

/// A landing's thump (the row `land`) by the metres fallen: none for a jump's own landing, a small one
/// from two blocks, louder and lower from higher. `(gain, pitch)`.
pub fn thump(drop: f64) -> Option<(f32, f32)> {
    let over = (drop - 1.6) as f32;
    (over >= 0.0).then(|| ((0.3 + over * 0.1).min(1.5), 1.0 - (over * 0.04).min(0.35)))
}

/// How loud the wind blows (the held row `wind`): by the metres over the ground, the body's own speed (only
/// past a run's, so a walk or a sprint adds nothing: bug report 2026-11-26_14-44-11) and the weather's wind.
pub fn wind(over_air: f64, speed: f64, blow: f64) -> f32 {
    // (the weather's share by the square of its speed: a breeze barely there, a storm loud; the developer, 2026-12-09)
    (0.005 + over_air.clamp(0.0, 400.0) / 400.0 * 0.15 + (speed - 8.0).max(0.0) / 150.0 + (blow / 30.0).powi(2)).min(1.0) as f32
}

/// The wind's level split into `(breeze, wind)` rows: the soft code-made breeze up to 0.3, the recorded
/// wind (intense) only over it, alone from 0.6 (a storm, a fall from high), by equal power between.
pub fn wind_mix(level: f32) -> (f32, f32) {
    let h = ((level - 0.3) / 0.3).clamp(0.0, 1.0);
    let a = h * std::f32::consts::FRAC_PI_2;
    if h == 0.0 {
        (level, 0.0)
    } else if h == 1.0 {
        (0.0, level)
    } else {
        (level * a.cos(), level * a.sin())
    }
}

/// How loud a bolt `far` metres off cracks (the row `thunder.near`): 1 at 120 m, 1.4 within 80, half at 285,
/// so that among many the closest stand out.
pub fn close_strike(far: f64) -> f32 {
    (120.0 / far.max(1.0)).powf(0.8).clamp(0.3, 1.4) as f32
}

/// How much of the far thunder's roll (the row `thunder`) goes under a bolt `far` metres off: all from 500 m, hardly any near,
/// as a near one's takes roll by themselves, and a storm's many would melt into one roar.
pub fn far_roll(far: f64) -> f32 {
    (far / 500.0).clamp(0.0, 1.0) as f32
}

/// A splash (row `splash`) for feet sinking into water at `sink` metres a second: none for stepping in, louder and
/// lower the faster. `(gain, pitch)`. Heard rain at `rain` mm an hour, 0 to 1 (`rain_level`: soft below a downpour).
pub fn rain_level(rain: f32) -> f32 {
    (rain.max(0.0) / 20.0).powf(0.75).min(1.0)
}

pub fn splash(sink: f64) -> Option<(f32, f32)> {
    let over = (sink - 2.5) as f32;
    (over >= 0.0).then(|| ((0.3 + over * 0.1).min(1.5), 1.1 - (over * 0.025).min(0.4)))
}

/// Walker splashes (`step.water`): water over the feet, not the chest. `wet`: water so many metres over the feet.
pub fn wading(wet: impl Fn(f64) -> bool) -> bool {
    wet(0.05) && !wet(1.2)
}

/// Which take plays next: any but the one this row played last, so no sound is heard twice running.
pub fn next_take(seed: &mut u32, variants: u32, last: u8) -> u8 {
    if variants < 2 {
        return 0;
    }
    // one of the others, each as likely
    let t = ((rand(seed) * (variants - 1) as f32) as u8).min(variants as u8 - 2);
    t + (t >= last) as u8
}

fn rand(s: &mut u32) -> f32 {
    *s ^= *s << 13;
    *s ^= *s >> 17;
    *s ^= *s << 5;
    (*s >> 8) as f32 / (1 << 24) as f32
}

/// One take of a row, made in code: the same samples for the same row and variant.
pub fn render(r: &Row, variant: u32) -> Vec<f32> {
    render_salted(r, variant, 0)
}

/// `render`, with a salt: a wide row's other side uses another salt, so its noise and drops are its own.
fn render_salted(r: &Row, variant: u32, salt: u32) -> Vec<f32> {
    let hash = r.name.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let mut seed = hash ^ (variant + 1).wrapping_mul(0x9E3779B9) ^ salt.wrapping_mul(0x85EBCA6B) | 1;
    // the shape of a texture's gust is the row's, not the side's: both ears swell together, the noise apart
    let mut plan = hash ^ (variant + 1).wrapping_mul(0xC2B2AE35) | 1;
    // a loop is made a little longer and its tail faded into its head, so it goes round without a seam
    let fade = if r.loops > 0.0 { (0.1 * RATE) as usize } else { 0 };
    let lap = (r.loops * RATE) as usize;
    // (In a loop a decaying layer is a note: it rings round the end into the start; a texture is no note.)
    let note = |l: &Layer| r.loops > 0.0 && l.decay > 0.0 && !matches!(l.wave, Wave::Air | Wave::Drops);
    let n_of = |l: &Layer| if r.loops > 0.0 && !note(l) { lap + fade } else { ((l.attack + l.decay) * RATE) as usize };
    let len = if r.loops > 0.0 { lap + fade } else { r.layer.iter().map(|l| (l.delay * RATE) as usize + (n_of(l) as f32 * 1.16) as usize).max().unwrap_or(0) };
    let mut out = vec![0.0f32; len];
    let mut ring = vec![0.0f32; if r.layer.iter().any(note) { lap } else { 0 }];
    let mut one = Vec::new();
    for l in &r.layer {
        let tune = 1.0 + r.pitch * (rand(&mut seed) - 0.5);
        // Each one-shot take varies in length and layer weights, so the ear can't learn it (bugs 2026-11-11_12-56-13).
        let (long, weight) = if r.loops == 0.0 && r.variants > 1 { (1.0 + 0.3 * (rand(&mut seed) - 0.5), 1.0 + 0.3 * (rand(&mut seed) - 0.5)) } else { (1.0, 1.0) };
        let l = &Layer { decay: l.decay * long, gain: l.gain * weight, ..l.clone() };
        let (n, start) = (n_of(l), (l.delay * RATE) as usize);
        if matches!(l.wave, Wave::Air | Wave::Drops) {
            one = if l.wave == Wave::Air { air_texture(n, l, &mut seed, &mut plan, lap) } else { drops_texture(n, l, &mut seed, &mut plan, lap) };
            let peak = one.iter().fold(1e-9f32, |m, s| m.max(s.abs()));
            for (i, s) in one.iter().enumerate() {
                out[start + i] += s / peak * l.gain;
            }
            continue;
        }
        let (mut low, mut band, mut phase) = ([0.0f32; 2], [0.0f32; 2], 0.0f32);
        one.clear();
        for i in 0..n {
            let t = i as f32 / RATE;
            let along = if r.loops > 0.0 && !note(l) { 0.0 } else { t / (l.attack + l.decay) };
            let f = l.freq[0] * (l.freq[1] / l.freq[0]).powf(along) * tune;
            let s = match l.wave {
                Wave::Noise => {
                    // a state-variable filter's band-pass (stable while f stays under a sixth of the rate)
                    let fc = 2.0 * (std::f32::consts::PI * f.min(RATE / 6.5) / RATE).sin();
                    // twice over, so what lies far from `freq` is really gone (once leaves a hiss on a thud)
                    let mut x = rand(&mut seed) * 2.0 - 1.0;
                    for k in 0..2 {
                        low[k] += fc * band[k];
                        band[k] += fc * (x - low[k] - band[k] / l.q);
                        x = band[k];
                    }
                    x
                }
                w => {
                    phase = (phase + f / RATE).fract();
                    match w {
                        Wave::Sine => (std::f32::consts::TAU * phase).sin(),
                        Wave::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
                        Wave::Square => 0.5f32.copysign(0.5 - phase),
                        Wave::Noise | Wave::Air | Wave::Drops => unreachable!("made above"),
                    }
                }
            };
            let env = if r.loops > 0.0 && !note(l) {
                1.0
            } else if t < l.attack {
                t / l.attack
            } else {
                (-6.9 * (t - l.attack) / l.decay).exp()
            };
            one.push(s * env);
        }
        let peak = one.iter().fold(1e-9f32, |m, s| m.max(s.abs()));
        for (i, s) in one.iter().enumerate() {
            if note(l) {
                ring[(start + i) % lap] += s / peak * l.gain;
            } else {
                out[start + i] += s / peak * l.gain;
            }
        }
    }
    if fade > 0 {
        let keep = len - fade;
        for i in 0..fade {
            let w = i as f32 / fade as f32;
            out[i] = out[i] * w.sqrt() + out[keep + i] * (1.0 - w).sqrt();
        }
        out.truncate(keep);
        out.iter_mut().zip(&ring).for_each(|(o, n)| *o += n);
    }
    let peak = out.iter().fold(1e-9f32, |m, s| m.max(s.abs()));
    out.iter_mut().for_each(|s| *s *= r.gain / peak);
    out
}

/// Control numbers of `air`, worked out a block at a time: the gust's loudness, the rumble's low-pass and the
/// three band-passes' biquad coefficients, and the whistle's weight over them.
type AirControl = [f32; 15];

/// `air`: white noise made heavy below, shaped by two wandering resonances, swelling with slow gusts, a thin whistle
/// over the strongest. `lap` is its loop in samples: whole swings, so the end is the start.
fn air_texture(n: usize, l: &Layer, seed: &mut u32, plan: &mut u32, lap: usize) -> Vec<f32> {
    use std::f32::consts::TAU;
    let lap_s = (lap as f32 / RATE).max(0.01);
    let (lo, hi) = (l.freq[0].min(l.freq[1]).max(20.0), l.freq[0].max(l.freq[1]).max(40.0));
    let q = l.q.max(0.5);
    let rate = l.rate.unwrap_or(0.15).clamp(0.01, 10.0);
    let depth = l.depth.unwrap_or(0.6).clamp(0.0, 1.0);
    let wander = l.wander.unwrap_or(1.0).clamp(0.0, 4.0);
    // gusts and wander: whole turns a loop, near the row's rate and its own harmonics
    let base = (rate * lap_s).round().max(1.0);
    let k = [base, (base * 1.618).round().max(1.0), (base * 2.618).round().max(1.0), (base * 4.236).round().max(1.0), (base * 0.5).round().max(1.0), (base * 2.0).round().max(1.0)];
    let ph: [f32; 6] = std::array::from_fn(|_| rand(plan) * TAU);
    let flutter_hz = 2.0 + rand(plan) * 5.0;
    let flutter_ph = rand(plan) * TAU;
    // a band-pass of the cookbook's kind: 0 dB at its centre, a gentle skirt either side
    let band = |hz: f32, q: f32| -> [f32; 4] {
        let w0 = TAU * hz.clamp(20.0, 0.45 * RATE) / RATE;
        let (sn, cs) = w0.sin_cos();
        let alpha = sn / (2.0 * q);
        let a0 = 1.0 + alpha;
        [alpha / a0, -alpha / a0, -2.0 * cs / a0, (1.0 - alpha) / a0]
    };
    let at = |i: usize| -> AirControl {
        let a = TAU * i as f32 / (lap_s * RATE);
        let s = |j: usize| (k[j] * a + ph[j]).sin();
        let gust = 0.3 * s(0) + 0.28 * s(1) + 0.24 * s(2) + 0.18 * s(3);
        // Swings deeper at lulls and strongest gusts, as air does (near alike: first at half, wind heaved like surf).
        let g = 1.0 - depth + depth * (0.5 + 0.5 * gust).powf(1.8);
        let over = 0.65 * s(4) + 0.35 * s(5);
        let rumble = (lo * 2f32.powf(wander * 0.5 * over)).clamp(20.0, RATE / 8.0);
        let c1 = (lo * (hi / lo).sqrt() * 2f32.powf(wander * 0.6 * over)).clamp(30.0, 0.45 * RATE);
        let c2 = (c1 * 2.3).clamp(30.0, 0.45 * RATE);
        let c3 = (hi * 0.9 * 2f32.powf(wander * 0.35 * s(5))).clamp(400.0, 0.45 * RATE);
        let whistle = 0.25 * ((g - 0.55) / 0.45).max(0.0).powi(2);
        let fl = 1.0 + 0.08 * (TAU * flutter_hz * i as f32 / RATE + flutter_ph).sin();
        let (b1, b2, b3) = (band(c1, q), band(c2, q * 1.5), band(c3, q * 3.0));
        [g * fl, 1.0 - (-TAU * rumble / RATE).exp(), b1[0], b1[1], b1[2], b1[3], b2[0], b2[1], b2[2], b2[3], b3[0], b3[1], b3[2], b3[3], whistle]
    };
    let mut rum1 = 0.0f32;
    let mut rum2 = 0.0f32;
    // each band's x[n-1], x[n-2], y[n-1], y[n-2]
    let mut st = [[0.0f32; 4]; 3];
    let mut out = Vec::with_capacity(n);
    let block = 64;
    for start in (0..n).step_by(block) {
        let c = at(start);
        let m = (n - start).min(block);
        for _ in 0..m {
            let grown = c[0];
            let aa = c[1];
            let x = rand(seed) * 2.0 - 1.0;
            rum1 += aa * (x - rum1);
            rum2 += aa * (rum1 - rum2);
            let mut sum = 0.0;
            for b in 0..3 {
                let (b0, b2, a1, a2) = (c[2 + 4 * b], c[3 + 4 * b], c[4 + 4 * b], c[5 + 4 * b]);
                let [x1, x2, y1, y2] = st[b];
                let y = b0 * x + b2 * x2 - a1 * y1 - a2 * y2;
                st[b] = [x, x1, y, y1];
                sum += y * if b == 0 { 1.1 } else if b == 1 { 0.5 } else { c[14] };
            }
            out.push((1.3 * rum2 + sum) * grown);
        }
    }
    out
}

/// `drops`: rings scattered through the loop, each its own pitch, length and strength, the field thickening
/// and thinning as the gust (`depth`) does. A dense field is the rain's patter; a sparse one, drips.
fn drops_texture(n: usize, l: &Layer, seed: &mut u32, plan: &mut u32, lap: usize) -> Vec<f32> {
    use std::f32::consts::TAU;
    let lap_s = (lap as f32 / RATE).max(0.01);
    let (lo, hi) = (l.freq[0].min(l.freq[1]).max(300.0), l.freq[0].max(l.freq[1]).max(600.0));
    let rate = l.rate.unwrap_or(400.0).clamp(1.0, 1500.0);
    let depth = l.depth.unwrap_or(0.5).clamp(0.0, 1.0);
    let vary = l.vary.unwrap_or(0.5).clamp(0.0, 3.0);
    let decay = l.decay.clamp(0.001, 1.0);
    let attack = l.attack.clamp(0.0005, 0.02);
    // the field's own swell: 2 to 7 turns a loop
    let k = (2.0 + rand(plan) * 5.0).round().max(1.0);
    let ph = rand(plan) * TAU;
    let mut out = vec![0.0f32; n];
    let mut at = rand(seed) * 0.02 * RATE;
    while (at as usize) < n {
        let dens = 1.0 - depth + depth * (0.5 + 0.5 * (TAU * k * at / (lap_s * RATE) + ph).sin());
        // a wait drawn from the field's rate now (an exponential wait, so drops bunch as they do)
        at += -((1.0 - rand(seed)).max(1e-6)).ln() / (rate * dens) * RATE;
        let start = at as usize;
        if start >= n {
            break;
        }
        let f = (lo * (hi / lo).powf(rand(seed)) * 2f32.powf(vary * (rand(seed) - 0.5))).clamp(20.0, RATE * 0.45);
        let amp = 0.08 + 0.92 * rand(seed).powi(3);
        let ring = decay * (0.12 + 0.88 * rand(seed).powi(2));
        let phase = rand(seed) * TAU;
        let w = TAU * f / RATE;
        // a two-pole oscillator rings at f with no sine a sample: s[n] = 2 cos(w) s[n-1] - s[n-2]
        let (c2, mut s1, mut s2) = (2.0 * w.cos(), phase.sin(), (phase - w).sin());
        let over = ((attack + ring) * RATE) as usize;
        let an = ((attack * RATE) as usize).max(1);
        let fall = (-6.9 / (ring * RATE)).exp();
        // A drop's first instant is a noise tick as well as its ring; narrower q leaves less of it.
        let (mut tick, tick_fall, mut prev) = (amp * (0.75 / l.q.max(0.5).sqrt()).clamp(0.15, 0.8), (-6.9 / (0.0015 * RATE)).exp(), 0.0f32);
        let mut env = 0.0;
        for j in 0..over.min(n - start) {
            env = if j < an { j as f32 / an as f32 } else if j == an { 1.0 } else { env * fall };
            let x = rand(seed) * 2.0 - 1.0;
            out[start + j] += amp * env * s1 + tick * (x - prev);
            prev = x;
            tick *= tick_fall;
            let s0 = c2 * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
    }
    out
}

#[derive(Clone)]
pub struct Clip {
    pub data: Arc<[f32]>,
    pub rate: f32,
    /// A wide row's other side (`Row::width`): the same row made again, uncorrelated; None for mono.
    pub right: Option<Arc<[f32]>>,
}

/// A recording as samples. shortcut: WAV only (16 or 24 bit, float); compress them when they weigh too much.
fn wav(path: &Path) -> Result<Clip, String> {
    let mut r = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = r.spec();
    let all: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>(),
        hound::SampleFormat::Int => {
            let full = (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.map(|s| s as f32 / full)).collect::<Result<_, _>>()
        }
    }
    .map_err(|e| e.to_string())?;
    let ch = spec.channels.max(1) as usize;
    let data: Vec<f32> = all.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect();
    if data.is_empty() || spec.sample_rate == 0 {
        return Err("no samples, or no rate".into());
    }
    Ok(Clip { data: data.into(), rate: spec.sample_rate as f32, right: None })
}

pub const ROWS_TOML: &str = include_str!("../../../data/sounds.toml");

/// `sound_dir=dir`: the folder that holds `sounds.toml` and `sounds/` (`data` when unset), set once at start.
pub static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// The sounds' file in use (`sound_dir=`).
pub fn rows_file() -> std::path::PathBuf {
    files().0
}

/// The sounds' file and folder under `DIR`.
fn files() -> (std::path::PathBuf, std::path::PathBuf) {
    let d = DIR.get().map_or(Path::new("data"), |p| p.as_path());
    (d.join("sounds.toml"), d.join("sounds"))
}

/// The rows a run starts with (ADR 0048, Review): the file on disk when it is there and parses, else the
/// compiled-in rows; also why a file that is there was not used.
pub fn start_rows(toml: &Path) -> (Vec<Row>, Option<String>) {
    let compiled = || parse(ROWS_TOML).expect("the compiled-in data/sounds.toml");
    match std::fs::read_to_string(toml) {
        Err(_) => (compiled(), None),
        Ok(t) => match parse(&t) {
            Ok(rows) => (rows, None),
            Err(e) => (compiled(), Some(format!("{} refused, the built-in sounds play: {e}", toml.display()))),
        },
    }
}

/// Every row with its takes, ready to play.
pub struct Bank {
    pub rows: Vec<Row>,
    pub clips: Vec<Vec<Clip>>,
    /// The recordings under `<dir>/base/` by name: what rows may be made `from` besides other rows.
    pub bases: BTreeMap<String, Clip>,
    /// What each row's takes were made of (the row, its bases' keys, its recordings' file times): a reload
    /// keeps the takes of a row whose key is the same.
    keys: Vec<u64>,
    /// The folder the recordings were read from.
    dir: Option<std::path::PathBuf>,
}

/// A row's recordings under `dir`: `<name>.wav` and `<name>.1.wav` to `.8.wav`.
fn takes_files(dir: Option<&Path>, name: &str) -> Vec<std::path::PathBuf> {
    dir.into_iter().flat_map(|d| std::iter::once(format!("{name}.wav")).chain((1..=8).map(|k| format!("{name}.{k}.wav"))).map(move |n| d.join(n))).filter(|p| p.exists()).collect()
}

/// The recordings in `files` as row `r`'s takes, at its gain and through its `polish`; those that do not read are named in `errors`.
fn recorded(files: &[std::path::PathBuf], r: &Row, errors: &mut Vec<String>) -> Vec<Clip> {
    let read = files.iter().filter_map(|p| wav(p).map_err(|e| errors.push(format!("sound {}: {e}", p.display()))).ok());
    let mut clips: Vec<Clip> = read
        .map(|c| {
            if r.polish.is_empty() {
                return Clip { data: c.data.iter().map(|s| s * r.gain).collect(), rate: c.rate, right: None };
            }
            // (the steps are for `RATE`; as loud a loudest sample after them as before, so `gain` means what it did)
            let x = if c.rate == RATE { c.data.to_vec() } else { chain::resample(&c.data, c.rate / RATE) };
            let peak = |x: &[f32]| x.iter().fold(1e-9f32, |m, s| m.max(s.abs()));
            let was = peak(&x);
            let mut x = if r.loops > 0.0 { round(&x, &r.polish) } else { r.polish.iter().fold(x, chain::apply) };
            let k = r.gain * was / peak(&x);
            x.iter_mut().for_each(|s| *s *= k);
            Clip { data: x.into(), rate: RATE, right: None }
        })
        .collect();
    if r.loops == 0.0 {
        even(&mut clips);
    }
    clips
}

/// How far a one-shot's recorded takes may stand from the middle of their row, dB: some life, no limp.
const EVEN_DB: f32 = 1.5;

/// How loud an ear finds a take: the most power in 0.4 s of it, what is low counting less.
fn loud(c: &Clip) -> f32 {
    let (k, n) = ((-std::f32::consts::TAU * 150.0 / c.rate).exp(), ((0.4 * c.rate) as usize).max(1));
    let (mut low, mut sum, mut best) = (0.0f32, 0.0f64, 0.0f64);
    let mut p = Vec::with_capacity(c.data.len());
    for (i, x) in c.data.iter().enumerate() {
        low = x + (low - x) * k;
        p.push(((x - low) as f64).powi(2));
        sum += p[i] - if i >= n { p[i - n] } else { 0.0 };
        best = best.max(sum);
    }
    ((best / n as f64) as f32).max(1e-12)
}

/// The takes of a row brought within `EVEN_DB` of their middle: recordings come as loud as they were made.
fn even(clips: &mut [Clip]) {
    let db: Vec<f32> = clips.iter().map(|c| 10.0 * loud(c).log10()).collect();
    let mid = db.iter().sum::<f32>() / db.len().max(1) as f32;
    for (c, d) in clips.iter_mut().zip(db) {
        let off = (mid - d) - (mid - d).clamp(-EVEN_DB, EVEN_DB);
        if off != 0.0 {
            let k = 10f32.powf(off / 20.0);
            c.data = c.data.iter().map(|s| s * k).collect();
        }
    }
}

/// How many takes row `r` has to choose from: its recordings (`files`), else as many as are made of it.
fn heard_takes(r: &Row, files: usize) -> u32 {
    if files > 0 { files as u32 } else { r.variants }
}

/// A loop through `steps`: three laps go through, so a lap's end rings into the next; the middle lap is kept, its tail
/// faded into its head (straight line, not two as in `render`; equal power, else 3 dB louder).
fn round(x: &[f32], steps: &[chain::Step]) -> Vec<f32> {
    let period = steps.iter().fold(x.len() as f32, |p, s| match s.name() {
        "speed" => p / s.n[0],
        "stretch" => p * s.n[0],
        _ => p,
    }) as usize;
    let y = steps.iter().fold(x.repeat(3), chain::apply);
    let mut seg = y[period.min(y.len())..(2 * period + (0.1 * RATE) as usize).min(y.len())].to_vec();
    let fade = seg.len().saturating_sub(period).min(period / 4);
    for i in 0..fade {
        let w = i as f32 / fade as f32;
        seg[i] = seg[i] * w + seg[period + i] * (1.0 - w);
    }
    seg.truncate(period);
    seg
}

/// A file's time and length, so a change to it is seen.
fn stamp(p: &Path) -> Option<(std::time::SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

impl Bank {
    /// `build` with no old bank, what went wrong printed.
    pub fn load(rows: Vec<Row>, dir: Option<&Path>) -> Bank {
        let (bank, errors) = Bank::build(rows, dir, None);
        for e in errors {
            eprintln!("[technoape] {e}");
        }
        bank
    }

    /// Each row's takes: recordings `<dir>/<name>.wav` and `<name>.1.wav` to `.8.wav` if any, else made in code
    /// (`make`), bases first. Takes whose key `old` matches are kept. A failed row gets a silent take.
    pub fn build(rows: Vec<Row>, dir: Option<&Path>, old: Option<&Bank>) -> (Bank, Vec<String>) {
        use std::hash::{Hash, Hasher};
        let (mut errors, mut bases, mut base_keys) = (Vec::new(), BTreeMap::new(), BTreeMap::new());
        for p in dir.and_then(|d| std::fs::read_dir(d.join("base")).ok()).into_iter().flatten().flatten().map(|e| e.path()) {
            let Some(name) = p.file_stem().and_then(|s| s.to_str()).filter(|_| p.extension().is_some_and(|e| e == "wav")) else { continue };
            match wav(&p) {
                Ok(c) => {
                    bases.insert(name.to_string(), c);
                    base_keys.insert(name.to_string(), stamp(&p));
                }
                Err(e) => errors.push(format!("sound base {}: {e}", p.display())),
            }
        }
        let (mut clips, mut keys): (Vec<Option<Vec<Clip>>>, _) = (vec![None; rows.len()], vec![0u64; rows.len()]);
        let silent = || vec![Clip { data: vec![0.0f32].into(), rate: RATE, right: None }];
        loop {
            let mut made = false;
            for (k, r) in rows.iter().enumerate() {
                if clips[k].is_some() {
                    continue;
                }
                // its bases first: a row's key, or a recording's file time
                let deps: Option<Vec<u64>> = r
                    .from
                    .iter()
                    .map(|b| match rows.iter().position(|o| o.name == b.base) {
                        Some(j) => clips[j].as_ref().map(|_| keys[j]),
                        None => Some(base_keys.get(&b.base).map_or(1, |t| {
                            let mut h = std::hash::DefaultHasher::new();
                            t.hash(&mut h);
                            h.finish()
                        })),
                    })
                    .collect();
                let Some(deps) = deps else { continue };
                made = true;
                let files = takes_files(dir, &r.name);
                let mut h = std::hash::DefaultHasher::new();
                (format!("{r:?}"), &deps, files.iter().map(|f| (f, stamp(f))).collect::<Vec<_>>()).hash(&mut h);
                keys[k] = h.finish();
                if let Some(o) = old.and_then(|o| o.rows.iter().position(|x| x.name == r.name).filter(|&j| o.keys[j] == keys[k]).map(|j| &o.clips[j])) {
                    clips[k] = Some(o.clone());
                    continue;
                }
                let recorded = recorded(&files, r, &mut errors);
                let takes = if !recorded.is_empty() {
                    recorded
                } else {
                    let base = |name: &str| match rows.iter().position(|o| o.name == name) {
                        Some(j) => clips[j].clone().map(|c| (c, rows[j].loops > 0.0)),
                        None => bases.get(name).map(|c| (vec![c.clone()], false)),
                    };
                    match make(r, None, &base, 0) {
                        Ok(t) => {
                            let mut cs: Vec<Clip> = t.into_iter().map(|d| Clip { data: d.into(), rate: RATE, right: None }).collect();
                            // a wide loop's other side: the same row made again from another salt, so the two
                            // ears hear two takes of the weather rather than one take twice
                            if r.loops > 0.0 && r.width > 0.0 && !r.layer.is_empty() {
                                match make(r, None, &base, 1) {
                                    Ok(side) => cs.iter_mut().zip(side).for_each(|(c, s)| c.right = Some(s.into())),
                                    Err(e) => errors.push(e),
                                }
                            }
                            cs
                        }
                        Err(e) => {
                            errors.push(e);
                            silent()
                        }
                    }
                };
                clips[k] = Some(takes);
            }
            if !made {
                break;
            }
        }
        // (only a row list `parse` never saw can be made from itself)
        let clips = clips.into_iter().zip(&rows).map(|(c, r)| c.unwrap_or_else(|| (errors.push(format!("sound '{}': made from itself", r.name)), silent()).1)).collect();
        (Bank { rows, clips, bases, keys, dir: dir.map(Path::to_path_buf) }, errors)
    }
}

/// A row's takes as samples at `RATE`: from layers (`render`) or bases, then its chain, each with its own spread draw.
/// `skip` leaves one chain step out. `base` gives a base's takes by name, and whether it loops.
fn make(r: &Row, skip: Option<usize>, base: &dyn Fn(&str) -> Option<(Vec<Clip>, bool)>, salt: u32) -> Result<Vec<Vec<f32>>, String> {
    let lap = (r.loops * RATE) as usize;
    let hash = r.name.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    (0..r.variants)
        .map(|v| {
            let mut x = if r.from.is_empty() {
                render_salted(r, v, salt)
            } else {
                let mut x = vec![0.0f32; lap];
                for b in &r.from {
                    let (takes, round) = base(&b.base).ok_or_else(|| format!("sound '{}': no base '{}' (a row, or data/sounds/base/{}.wav)", r.name, b.base, b.base))?;
                    // each take of the row on its own take of the base, where it has several
                    let c = &takes[v as usize % takes.len()];
                    let s = if c.rate == RATE { c.data.to_vec() } else { chain::resample(&c.data, c.rate / RATE) };
                    let start = (b.delay * RATE) as usize;
                    if lap > 0 {
                        // in a loop a base that goes round fills it; one that plays once is a note, rung round its end
                        for i in 0..if round { lap } else { s.len() } {
                            x[(start + i) % lap] += s[i % s.len()] * b.gain;
                        }
                    } else {
                        x.resize(x.len().max(start + s.len()), 0.0);
                        x[start..].iter_mut().zip(&s).for_each(|(o, s)| *o += s * b.gain);
                    }
                }
                let peak = x.iter().fold(1e-9f32, |m, s| m.max(s.abs()));
                x.iter_mut().for_each(|s| *s *= r.gain / peak);
                x
            };
            if r.chain.is_empty() {
                return Ok(x);
            }
            let mut seed = hash ^ (v + 1).wrapping_mul(0x85EBCA6B) ^ salt.wrapping_mul(0xC2B2AE35) | 1;
            // a skipped step draws nothing, as a step written off (left out by `parse`) does
            let steps: Vec<chain::Step> = r.chain.iter().enumerate().filter(|(i, _)| Some(*i) != skip).map(|(_, s)| s.spread(&r.spread, &mut || rand(&mut seed) * 2.0 - 1.0)).collect();
            if lap > 0 {
                x = round(&x, &steps);
            } else {
                for s in &steps {
                    x = chain::apply(x, s);
                }
                // shortcut: a take is cut at a minute, unfaded; a row that long wants a fade step
                x.truncate((60.0 * RATE) as usize);
            }
            // never past the row's gain, however the chain built up
            let peak = x.iter().fold(1e-9f32, |m, s| m.max(s.abs()));
            if peak > r.gain {
                x.iter_mut().for_each(|s| *s *= r.gain / peak);
            }
            Ok(x)
        })
        .collect()
}

/// For the Studio: every take of `r` at `RATE`, made as in-game from the bank's rows (`r` need not be banked), `skip`
/// one chain step off. Recorded rows give their recordings at `RATE` and gain.
pub fn render_row(bank: &Bank, r: &Row, skip: Option<usize>) -> Result<Vec<Vec<f32>>, String> {
    let mut errors = Vec::new();
    let takes = recorded(&takes_files(bank.dir.as_deref(), &r.name), r, &mut errors);
    if let Some(e) = errors.pop() {
        return Err(e);
    }
    if !takes.is_empty() {
        return Ok(takes.iter().map(|c| if c.rate == RATE { c.data.to_vec() } else { chain::resample(&c.data, c.rate / RATE) }).collect());
    }
    let base = |name: &str| match bank.rows.iter().position(|o| o.name == name) {
        Some(j) => Some((bank.clips[j].clone(), bank.rows[j].loops > 0.0)),
        None => bank.bases.get(name).map(|c| (vec![c.clone()], false)),
    };
    make(r, skip, &base, 0)
}

#[cfg(test)]
fn rows_for_tests() -> Vec<Row> {
    parse(ROWS_TOML).unwrap()
}

pub enum Msg {
    /// Plays a take once: loudness, pitch, place (metres right, up, ahead; none if nowhere), dull 0..1.
    Play { row: u16, take: u8, gain: f32, pitch: f32, rel: Option<[f32; 3]>, dull: f32 },
    /// A row that goes round: how loud and how dull it is now. It starts with the first of these.
    /// `side`: how far to the right (-1 to 1) it is heard from, 0 all round.
    Hold { row: u16, gain: f32, dull: f32, side: f32 },
    Levels { master: f32, bus: [f32; 4] },
    /// Samples that are no row (the Studio's audition): played once as a row of this reach and bus would be.
    Clip { clip: Clip, reach: f32, near: f32, bus: Bus, gain: f32, rel: Option<[f32; 3]>, dull: f32 },
    /// Every one-shot playing fades out (the Studio's Stop, and its next audition).
    Hush,
    /// The music playing fades out over some seconds (the title is back, or `/music` starts another piece).
    MusicOff,
    /// The sounds made again (a reload): what plays on plays out, a held row's new take fades in over its old.
    Bank(Arc<Bank>),
    /// The place the head is in (`room`): how much of the cave's reverb (0..1) and how big it is (metres).
    Room { wet: f32, size: f32 },
}

/// How far the rays of `room` look, in metres.
pub const ROOM_RAY: f64 = 24.0;

/// Closedness of the head (ADR 0054): 14 rays (six faces, eight corners of a cube on `ear[2]`, not the look), each out
/// to `ROOM_RAY` (corners √3 as far) in 1 m steps. Gives reverb share (0 below half the rays hitting, 1 if all) and
/// room size: mean sideways and upward hit distance (not the floor).
pub fn room(solid: &dyn Fn(DVec3) -> bool, ear: &[DVec3; 4]) -> (f32, f32) {
    let up = ear[2].normalize();
    let (a, b) = up.any_orthonormal_pair();
    let (mut hits, mut over, mut far) = (0u32, 0u32, 0.0f64);
    for x in -1..=1i32 {
        for y in -1..=1i32 {
            for z in -1..=1i32 {
                // the six ways (one axis) and the eight corners (all three); not the twelve edges
                if (x * x + y * y + z * z) % 2 == 0 {
                    continue;
                }
                let d = a * x as f64 + up * y as f64 + b * z as f64;
                if let Some(t) = (1..=ROOM_RAY as i32).map(|t| t as f64).find(|t| solid(ear[0] + d * *t)) {
                    hits += 1;
                    if y >= 0 {
                        (over, far) = (over + 1, far + t * d.length());
                    }
                }
            }
        }
    }
    let wet = ((hits as f32 / 14.0 - 0.5) * 2.0).clamp(0.0, 1.0);
    (wet, if over == 0 { 0.0 } else { (far / over as f64) as f32 })
}

/// Cave reverb (ADR 0054): one for every sound, after Freeverb as `chain::reverb`; each ear its own combs.
struct Reverb {
    /// Four combs an ear (its samples and its low-pass's state), then two all-passes an ear.
    combs: Vec<(Vec<f32>, f32)>,
    passes: Vec<Vec<f32>>,
    /// Each comb's feedback, eased toward the room's (a new size while it rings never steps).
    fb: [f32; 8],
    fb_want: [f32; 8],
    n: usize,
    /// How much of it is heard, eased (so a change never clicks), and how much is wanted.
    wet: f32,
    want: f32,
}

impl Reverb {
    fn new(rate: f32) -> Reverb {
        let s = rate / 44100.0;
        let len = |d: f32| vec![0.0f32; (d * s) as usize];
        // the right ear's 23 samples longer, as Freeverb's
        let combs = [0.0, 23.0].iter().flat_map(|o| [1557.0, 1617.0, 1491.0, 1422.0].map(|d| (len(d + o), 0.0))).collect();
        let passes = [0.0, 23.0].iter().flat_map(|o| [556.0, 441.0].map(|d| len(d + o))).collect();
        let mut r = Reverb { combs, passes, fb: [0.0; 8], fb_want: [0.0; 8], n: 0, wet: 0.0, want: 0.0 };
        r.size(4.0, rate);
        r.fb = r.fb_want;
        r
    }

    /// A room `size` metres across rings from 0.4 s (a burrow) to 3 s (a hall of `ROOM_RAY`) to a thousandth.
    fn size(&mut self, size: f32, rate: f32) {
        let t60 = (0.4 + 2.6 * (size / ROOM_RAY as f32).clamp(0.0, 1.0)) * rate;
        for (k, (c, _)) in self.combs.iter().enumerate() {
            self.fb_want[k] = 0.001f32.powf(c.len() as f32 / t60);
        }
    }

    /// `x` the sounds sent to it, mono; gives each ear's echo of the room.
    fn tick(&mut self, x: f32) -> [f32; 2] {
        self.wet += (self.want - self.wet) * 0.001;
        // a floor far under hearing, so silence rings down to it and never into denormals (slow on x86)
        let x = x + 1e-20;
        let mut out = [0.0f32; 2];
        for (e, o) in out.iter_mut().enumerate() {
            for k in 4 * e..4 * e + 4 {
                self.fb[k] += (self.fb_want[k] - self.fb[k]) * 0.001;
                let (buf, low) = &mut self.combs[k];
                let i = self.n % buf.len();
                let y = buf[i];
                *low = y * 0.8 + *low * 0.2;
                buf[i] = x * (1.0 - self.fb[k]) + *low * self.fb[k];
                *o += y * 0.25;
            }
            for buf in &mut self.passes[2 * e..2 * e + 2] {
                let i = self.n % buf.len();
                let y = buf[i];
                buf[i] = *o + y * 0.5;
                *o = y - *o;
            }
            *o *= self.wet * ROOM_MIX;
        }
        self.n += 1;
        out
    }

    /// Out of every cave and eased there: silent, so it is not run (what rings in it is let go).
    fn idle(&mut self) -> bool {
        if self.want > 0.0 || self.wet > 1e-4 {
            return false;
        }
        if self.wet > 0.0 {
            self.wet = 0.0;
            self.combs.iter_mut().for_each(|(b, l)| (b.fill(0.0), *l = 0.0).1);
            self.passes.iter_mut().for_each(|b| b.fill(0.0));
        }
        true
    }
}

/// How loud a cave's reverb is under its sounds, at its fullest.
const ROOM_MIX: f32 = 0.5;

/// What the mixer reports, for F3 and the run's JSON.
#[derive(Default)]
pub struct Stats {
    pub rate: AtomicU32,
    pub voices_peak: AtomicU32,
    pub mix_us_max: AtomicU32,
    /// The longest the sound card said a buffer waits before it is heard, in microseconds.
    pub delay_us: AtomicU32,
    pub device: Mutex<String>,
    /// The system's output devices by name, in its order (the Sound device setting counts from 1 in it).
    pub devices: Mutex<Vec<String>>,
    /// The game's side is gone, or the card is (unplugged): the card's thread closes.
    gone: AtomicBool,
}

struct Voice {
    clip: Clip,
    /// Where it is in the clip, in samples, and how far a frame moves it.
    at: f64,
    step: f64,
    /// Each ear: its share and how many samples later it hears.
    pan: [f32; 2],
    lag: [f64; 2],
    /// The shares a held row's ears are going to (it turns with the head, without a click).
    toward: [f32; 2],
    /// How loud it is and is going to be (a held row is eased, so a change never clicks).
    level: f32,
    want: f32,
    /// The low-pass's weight and each ear's state.
    lp: f32,
    z: [f32; 2],
    bus: usize,
    /// The row it plays; none for samples that are no row (music, the Studio's).
    row: Option<u16>,
    /// How far it turns the rest down when loud (`Row::duck`), and how loud it has been of late.
    duck: f32,
    heard: f32,
    held: Option<u16>,
    /// It goes round (held, or a held row's old take fading out after a reload).
    wrap: bool,
    /// How wide a held row stands (Row::width): 0 one take in the middle, 1 a second take in the other ear.
    width: f32,
    /// How fast `level` goes to `want`, a share a frame (`EASE`; the music's fade is slower).
    ease: f32,
}

/// What a one-shot voice starts from: its row's numbers, or those of samples that are no row.
struct From {
    row: Option<u16>,
    reach: f32,
    near: f32,
    bus: Bus,
    duck: f32,
}

/// Each ear's share of a sound so far to the right (-1 to 1), as loud in all wherever it is.
fn ears(side: f32) -> [f32; 2] {
    let a = (side + 1.0) * std::f32::consts::FRAC_PI_4;
    [a.cos(), a.sin()]
}

/// A change of loudness takes some 20 ms: no click.
const EASE: f32 = 0.001;

pub struct Mixer {
    rx: mpsc::Receiver<Msg>,
    bank: Arc<Bank>,
    rate: f32,
    voices: Vec<Voice>,
    master: (f32, f32),
    bus: [f32; 4],
    stats: Arc<Stats>,
    room: Reverb,
    /// What the world's sounds send the reverb this buffer, mono.
    send: Vec<f32>,
    /// How loud all that a big moment turns down is now, and is going to be.
    under: (f32, f32),
    /// The last stage's grip: the loudest of late, and the gain that keeps it under `CEIL`.
    top: f32,
    grip: f32,
    /// For tools/soundcheck: only this row (None: the music) comes out, though all of them play on and turn each other down.
    pub solo: Option<Option<u16>>,
}

/// Frames worked out at a time: what turns what down is looked at this often.
const STRETCH: usize = 480;
/// What turns others down begins to at this loudness (mean of its samples squared, rooted) and does so fully at that one: heard
/// from afar it hardly does.
const DUCK_FROM: f32 = 0.02;
const DUCK_FULL: f32 = 0.12;
/// The loudest the sum is let through as it is.
const CEIL: f32 = 0.8;

/// The share of a row's `duck` that a voice of loudness `heard` uses, by the ear's measure (dB).
fn ducks(heard: f32) -> f32 {
    ((heard / DUCK_FROM).max(1e-6).ln() / (DUCK_FULL / DUCK_FROM).ln()).clamp(0.0, 1.0)
}

/// One sample under `CEIL` as it is, over it bent towards 1 and never past.
fn bend(x: f32) -> f32 {
    let over = x.abs() - CEIL;
    if over <= 0.0 {
        x
    } else {
        (CEIL + (1.0 - CEIL) * (over / (1.0 - CEIL)).tanh()).copysign(x)
    }
}

impl Mixer {
    pub fn new(rx: mpsc::Receiver<Msg>, bank: Arc<Bank>, rate: f32, stats: Arc<Stats>) -> Mixer {
        stats.rate.store(rate as u32, Relaxed);
        Mixer { rx, bank, rate, voices: Vec::with_capacity(VOICES), master: (1.0, 1.0), bus: [1.0; 4], stats, room: Reverb::new(rate), send: Vec::with_capacity(STRETCH), under: (1.0, 1.0), top: 0.0, grip: 1.0, solo: None }
    }

    /// The low-pass's weight for a dullness of 0 (open) to 1 (800 Hz).
    fn lp(&self, dull: f32) -> f32 {
        let fc = 18000.0 * (800.0f32 / 18000.0).powf(dull.clamp(0.0, 1.0));
        1.0 - (-std::f32::consts::TAU * fc / self.rate).exp()
    }

    fn take(&mut self, m: Msg) {
        match m {
            Msg::Levels { master, bus } => (self.master.1, self.bus) = (master, bus),
            Msg::Hold { row, gain, dull, side } => {
                let toward = ears(side);
                let lp = self.lp(dull);
                let gain = gain * self.bank.rows.get(row as usize).map_or(1.0, Row::level);
                if let Some(k) = self.voices.iter().position(|v| v.held == Some(row)) {
                    self.voices[k].want = gain;
                    // (one told to stop fades where it is: opened up to the middle it would tick)
                    if gain > 0.0 {
                        (self.voices[k].lp, self.voices[k].toward) = (lp, toward);
                    }
                } else if let (Some(c), true) = (self.bank.clips.get(row as usize).and_then(|c| c.first()), gain > 0.0 && self.voices.len() < VOICES) {
                    let bus = self.bank.rows[row as usize].bus as usize;
                    let (width, duck) = (self.bank.rows[row as usize].width, self.bank.rows[row as usize].duck);
                    self.voices.push(Voice { clip: c.clone(), at: 0.0, step: (c.rate / self.rate) as f64, pan: toward, toward, lag: [0.0; 2], level: 0.0, want: gain, lp, z: [0.0; 2], bus, row: Some(row), duck, heard: 0.0, held: Some(row), wrap: true, width, ease: EASE });
                }
            }
            Msg::Play { row, take, gain, pitch, rel, dull } => {
                let Some(r) = self.bank.rows.get(row as usize) else { return };
                let c = &self.bank.clips[row as usize];
                let from = From { row: Some(row), reach: r.reach, near: r.near, bus: r.bus, duck: r.duck };
                self.start(c[take as usize % c.len()].clone(), from, gain * r.level(), pitch, rel, dull);
            }
            Msg::Clip { clip, reach, near, bus, gain, rel, dull } => {
                // samples with a right side of their own (a piece of music) are heard as they are, a side an ear
                let wide = clip.right.is_some();
                if self.start(clip, From { row: None, reach, near, bus, duck: 0.0 }, gain, 1.0, rel, dull) && wide {
                    self.voices.last_mut().unwrap().width = 1.0;
                }
            }
            Msg::MusicOff => {
                let slow = 1.0 / (1.5 * self.rate);
                self.voices.iter_mut().filter(|v| v.held.is_none() && v.bus == Bus::Music as usize).for_each(|v| (v.want, v.ease) = (0.0, slow));
            }
            Msg::Hush => self.voices.iter_mut().filter(|v| v.held.is_none()).for_each(|v| v.want = 0.0),
            Msg::Room { wet, size } => {
                self.room.want = wet.clamp(0.0, 1.0);
                self.room.size(size, self.rate);
            }
            Msg::Bank(b) => {
                for k in 0..self.voices.len() {
                    let Some(row) = self.voices[k].held else {
                        // (one that plays out is counted by its row's new place)
                        let name = self.voices[k].row.map(|r| &self.bank.rows[r as usize].name);
                        self.voices[k].row = name.and_then(|n| b.rows.iter().position(|r| r.name == *n)).map(|j| j as u16);
                        continue;
                    };
                    let name = &self.bank.rows[row as usize].name;
                    let (now, room) = (b.rows.iter().position(|r| r.name == *name), self.voices.len() < VOICES);
                    let v = &mut self.voices[k];
                    if let Some(j) = now {
                        (v.row, v.duck) = (Some(j as u16), b.rows[j].duck);
                    }
                    match now.map(|j| (j, &b.clips[j][0])) {
                        Some((j, c)) if Arc::ptr_eq(&c.data, &v.clip.data) => {
                            v.held = Some(j as u16);
                            v.width = b.rows[j].width;
                        }
                        Some((j, c)) if room => {
                            let new = Voice { clip: c.clone(), at: 0.0, step: (c.rate / self.rate) as f64, level: 0.0, held: Some(j as u16), width: b.rows[j].width, ..*v };
                            (v.held, v.want) = (None, 0.0);
                            self.voices.push(new);
                        }
                        // shortcut: with every voice taken the new take starts where the old one was (it may click)
                        Some((j, c)) => (v.held, v.clip, v.at) = (Some(j as u16), c.clone(), v.at % c.data.len() as f64),
                        None => (v.held, v.want) = (None, 0.0),
                    }
                }
                // (the old bank's takes are let go on the card's thread, which keeps it a while: not freed here)
                self.bank = b;
            }
        }
    }

    /// A one-shot voice for a take: where it is and how far, as `Msg::Play` says. False: too quiet to have one.
    fn start(&mut self, c: Clip, from: From, gain: f32, pitch: f32, rel: Option<[f32; 3]>, dull: f32) -> bool {
        let (mut pan, mut lag, mut gain, mut dull) = ([0.707; 2], [0.0; 2], gain, dull);
        if let Some(rel) = rel {
            let d = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt().max(0.01);
            let (x, z) = (rel[0] / d, rel[2] / d);
            // quieter with distance and gone at the row's reach; left and right by where it is
            // around the head, the far ear up to 0.6 ms late; duller behind
            gain *= (1.0 - d / from.reach).max(0.0) / (1.0 + d / from.near);
            pan = ears(x);
            lag = [(x.max(0.0) * 0.0006 * c.rate) as f64, ((-x).max(0.0) * 0.0006 * c.rate) as f64];
            dull = dull.max(-z * 0.5);
        }
        if gain < 0.001 {
            return false;
        }
        // (of one row only so many at once: then the one least heard now fades, unless this one is quieter still)
        let alike = |v: &Voice| v.held.is_none() && v.row.is_some() && v.row == from.row;
        if self.voices.iter().filter(|v| alike(v)).count() >= ALIKE {
            match self.voices.iter_mut().filter(|v| alike(v)).min_by(|a, b| a.heard.total_cmp(&b.heard)) {
                Some(v) if v.heard < gain => (v.want, v.row, v.ease) = (0.0, None, 0.3 * EASE),
                _ => return false,
            }
        }
        if self.voices.len() == VOICES {
            // the quietest one-shot makes room (one that fades first), unless this one is quieter still
            let quiet = self.voices.iter().enumerate().filter(|(_, v)| v.held.is_none()).map(|(k, v)| (k, v.want)).min_by(|a, b| a.1.total_cmp(&b.1));
            match quiet {
                Some((k, want)) if want < gain => drop(self.voices.swap_remove(k)),
                _ => return false,
            }
        }
        let v = Voice { step: (c.rate / self.rate * pitch) as f64, clip: c, at: 0.0, pan, toward: pan, lag, level: gain, want: gain, lp: self.lp(dull), z: [0.0; 2], bus: from.bus as usize, row: from.row, duck: from.duck, heard: gain, held: None, wrap: false, width: 0.0, ease: EASE };
        self.voices.push(v);
        true
    }

    /// Fills `out` (left and right in turn) with the next stretch of sound.
    pub fn mix(&mut self, out: &mut [f32]) {
        let t0 = std::time::Instant::now();
        loop {
            match self.rx.try_recv() {
                Ok(m) => self.take(m),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.stats.gone.store(true, Relaxed);
                    break;
                }
            }
        }
        out.fill(0.0);
        out.chunks_mut(2 * STRETCH).for_each(|b| self.stretch(b));
        // the master eases over the buffer (a mute never clicks)
        let frames = out.len() / 2;
        let (from, to) = self.master;
        let (fall, tighten, loosen) = (1.0 - 1.0 / (0.15 * self.rate), 1.0 - (-1.0 / (0.0007 * self.rate)).exp(), 1.0 - (-1.0 / (0.3 * self.rate)).exp());
        for (f, b) in out.chunks_exact_mut(2).enumerate() {
            let g = from + (to - from) * (f + 1) as f32 / frames as f32;
            // a loud moment is held under the ceiling as a whole, so it stays clean; what is past it before the grip has closed is bent
            self.top = (self.top * fall).max(b[0].abs().max(b[1].abs()) * g).clamp(1e-6, 100.0);
            let want = if self.top > CEIL { CEIL / self.top } else { 1.0 };
            self.grip += (want - self.grip) * if want < self.grip { tighten } else { loosen };
            b.iter_mut().for_each(|s| *s = bend(*s * g * self.grip));
        }
        self.master.0 = to;
        self.stats.voices_peak.fetch_max(self.voices.len() as u32, Relaxed);
        self.stats.mix_us_max.fetch_max(t0.elapsed().as_micros() as u32, Relaxed);
    }

    /// Adds the next `STRETCH` frames at the most of every voice to `out`, before the volume and the ceiling.
    fn stretch(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        // what the big ones of the last stretch leave the others; down in some 30 ms, back up in half a second
        let down = self.voices.iter().filter(|v| v.duck > 0.0).map(|v| v.duck * ducks(v.heard)).fold(0.0, f32::max);
        let was = self.under.0;
        self.under.1 = 10f32.powf(-down / 20.0);
        let (secs, slow) = (frames as f32 / self.rate, if self.under.1 < was { 0.03 } else { 0.5 });
        self.under.0 += (self.under.1 - was) * (1.0 - (-secs / slow).exp());
        let under = (was, (self.under.0 - was) / frames as f32);
        let wet = !self.room.idle();
        self.send.clear();
        self.send.resize(if wet { frames } else { 0 }, 0.0);
        for v in &mut self.voices {
            let (d, n, bus) = (&v.clip.data, v.clip.data.len(), self.bus[v.bus]);
            // a wide held row's other side; a point or a one-shot hears one take in both ears
            let right = v.clip.right.as_deref();
            let wrap = v.wrap;
            // Mono part kept in the other ear as the sides part: 1 at width 0, 0 at width 1, mix set back to full
            // loudness (a linear crossfade would dip). A recording has no other side: it stands in the middle.
            let w = if right.is_some() { v.width.clamp(0.0, 1.0) } else { 0.0 };
            let keep = 1.0 - w;
            let norm = 1.0 / (keep * keep + w * w).max(1e-9).sqrt();
            let sample = |src: &[f32], p: f64| {
                let i = p as usize;
                if p < 0.0 || i >= n {
                    0.0
                } else {
                    let next = if i + 1 < n { src[i + 1] } else if wrap { src[0] } else { 0.0 };
                    src[i] + (next - src[i]) * (p - i as f64) as f32
                }
            };
            // the world's sounds and the steps are in the cave; the interface and the music are in the head
            let send = wet && v.bus <= Bus::Steps as usize;
            let ducked = v.duck == 0.0 && v.bus != Bus::Ui as usize;
            let out_of = self.solo.is_none_or(|s| s == v.row);
            let mut sum = 0.0f32;
            for f in 0..frames {
                v.level += (v.want - v.level) * v.ease;
                v.pan = [0, 1].map(|e| v.pan[e] + (v.toward[e] - v.pan[e]) * EASE);
                let loud = v.level * bus * if ducked { under.0 + under.1 * f as f32 } else { 1.0 };
                for e in 0..2 {
                    let p = v.at - v.lag[e];
                    let a = sample(d, p);
                    let s = if e == 1 && w > 0.0 {
                        (a * keep + sample(right.unwrap_or(d), p) * w) * norm
                    } else {
                        a
                    };
                    v.z[e] += v.lp * (s - v.z[e]);
                    let s = v.z[e] * v.pan[e] * loud;
                    sum += s * s;
                    if !out_of {
                        continue;
                    }
                    out[2 * f + e] += s;
                    if send {
                        self.send[f] += s * 0.5;
                    }
                }
                v.at += v.step;
                if v.wrap && v.at >= n as f64 {
                    v.at -= n as f64;
                }
            }
            v.heard = (sum / frames as f32).sqrt().max(v.heard * (-secs / 0.25).exp());
        }
        // A one-shot is done when its later ear has heard its end (a faded held row frees its voice).
        self.voices.retain(|v| (v.want > 0.0 || v.level > 1e-4) && (v.wrap || v.at - v.lag[0].max(v.lag[1]) < v.clip.data.len() as f64));
        for (f, x) in self.send.iter().enumerate() {
            let [l, r] = self.room.tick(*x);
            (out[2 * f], out[2 * f + 1]) = (out[2 * f] + l, out[2 * f + 1] + r);
        }
    }
}

/// Opens the sound card and plays the mixer until the game's side is gone, on its own thread. Device by setting
/// (`want`: 0 the default, k the k-th of `n`); None or gone (unplugged): the default.
fn pick(want: usize, n: usize) -> Option<usize> {
    want.checked_sub(1).filter(|&k| k < n)
}

fn card(rx: mpsc::Receiver<Msg>, rows: Vec<Row>, mut seen: Vec<(std::path::PathBuf, Option<(std::time::SystemTime, u64)>)>, stats: Arc<Stats>, fresh: Fresh, want: usize) -> Result<(), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    // shortcut: the setting is the device's place in the list, so a device added before it moves the choice; store its name if that bites
    let mut devs: Vec<cpal::Device> = host.output_devices().map(|d| d.collect()).unwrap_or_default();
    *stats.devices.lock().unwrap() = devs.iter().map(|d| d.name().unwrap_or_default()).collect();
    let dev = match pick(want, devs.len()) {
        Some(k) => devs.swap_remove(k),
        None => host.default_output_device().ok_or("no sound device")?,
    };
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    if cfg.sample_format() != cpal::SampleFormat::F32 {
        // shortcut: the systems' shared mixers all take floats; convert here if a card ever does not
        return Err(format!("the sound card wants {:?} samples", cfg.sample_format()));
    }
    let (ch, rate) = (cfg.channels() as usize, cfg.sample_rate().0);
    // 10 ms buffers where the card lets us choose (fundamentals.md: a sound starts within 20 ms)
    let size = match cfg.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } => cpal::BufferSize::Fixed((rate / 100).clamp(*min, *max)),
        _ => cpal::BufferSize::Default,
    };
    let mut config: cpal::StreamConfig = cfg.into();
    config.buffer_size = size;
    *stats.device.lock().unwrap() = dev.name().unwrap_or_default();
    let (toml, dir) = files();
    let (toml, dir) = (toml.as_path(), dir.as_path());
    // (`seen`: the files' times when `rows` were read; a change since is a reload at the first look)
    let bank = Arc::new(Bank::load(rows, Some(dir)));
    // what was asked for while the takes were being made is old news; levels and held rows still count
    let mut mixer = Mixer::new(rx, bank.clone(), rate as f32, stats.clone());
    for m in mixer.rx.try_iter().collect::<Vec<_>>() {
        if !matches!(m, Msg::Play { .. } | Msg::Clip { .. }) {
            mixer.take(m);
        }
    }
    let mut pair = vec![0.0f32; 2 * 16384];
    let (st, lost) = (stats.clone(), stats.clone());
    let stream = dev
        .build_output_stream(
            &config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let frames = data.len() / ch;
                if ch == 2 {
                    mixer.mix(data);
                } else if frames * 2 <= pair.len() {
                    mixer.mix(&mut pair[..frames * 2]);
                    data.fill(0.0);
                    for f in 0..frames {
                        if ch == 1 {
                            data[f] = (pair[2 * f] + pair[2 * f + 1]) * 0.5;
                        } else {
                            data[f * ch..f * ch + 2].copy_from_slice(&pair[2 * f..2 * f + 2]);
                        }
                    }
                } else {
                    data.fill(0.0);
                }
                let t = info.timestamp();
                if let Some(d) = t.playback.duration_since(&t.callback) {
                    st.delay_us.fetch_max(d.as_micros() as u32 + (frames as u64 * 1_000_000 / rate as u64) as u32, Relaxed);
                }
            },
            move |e| {
                eprintln!("[technoape] sound: {e}");
                lost.gone.store(true, Relaxed);
            },
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    // Live reload (ADR 0048): files checked twice a second; a change is remade here, off both threads, and the new bank
    // passed on. The last two banks are kept, so none still playing is freed on the card's thread.
    let (mut now, mut kept, mut tick) = (bank, Vec::new(), 0u32);
    while !stats.gone.load(Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(50));
        tick += 1;
        if tick % 10 != 0 || stamps(toml, dir) == seen {
            continue;
        }
        seen = stamps(toml, dir);
        match reload(&now, toml, dir) {
            Ok(b) => {
                // the rows whose first take's samples changed: a check without ears
                let changed: Vec<&str> = b.rows.iter().zip(&b.clips).filter(|(r, c)| now.rows.iter().position(|o| o.name == r.name).is_none_or(|i| now.clips[i][0].data[..] != c[0].data[..])).map(|(r, _)| r.name.as_str()).collect();
                eprintln!("[technoape] sounds made again from {}, samples changed: [{}]", toml.display(), changed.join(","));
                let b = Arc::new(b);
                kept.push(std::mem::replace(&mut now, b.clone()));
                if kept.len() > 2 {
                    kept.remove(0);
                }
                *fresh.lock().unwrap() = Some(b);
            }
            Err(e) => eprintln!("[technoape] {} refused, the old sounds stay: {e}", toml.display()),
        }
    }
    Ok(())
}

/// A piece of music, left and right (`music::Track::piece`).
type Piece = [Arc<[f32]>; 2];

/// A bank made on the card's thread, waiting for the game's side to pass it on.
type Fresh = Arc<Mutex<Option<Arc<Bank>>>>;

/// The sounds' file and every file under their folder, with their times: a change to any is a reload.
fn stamps(toml: &Path, dir: &Path) -> Vec<(std::path::PathBuf, Option<(std::time::SystemTime, u64)>)> {
    let (mut v, mut todo) = (vec![(toml.to_path_buf(), stamp(toml))], vec![dir.to_path_buf()]);
    while let Some(d) = todo.pop() {
        for p in std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.is_dir() {
                todo.push(p);
            } else {
                v.push((p.clone(), stamp(&p)));
            }
        }
    }
    v.sort();
    v
}

/// Sounds remade from the files as they are, keeping takes of unchanged rows. Refused with reasons if the file does not
/// parse, a row cannot be made, or a row is gone (the game may still play it).
pub fn reload(old: &Bank, toml: &Path, dir: &Path) -> Result<Bank, String> {
    let rows = parse(&std::fs::read_to_string(toml).map_err(|e| e.to_string())?)?;
    if let Some(r) = old.rows.iter().find(|o| !rows.iter().any(|r| r.name == o.name)) {
        return Err(format!("sound '{}': gone, and the game may play it", r.name));
    }
    let (bank, errors) = Bank::build(rows, Some(dir), Some(old));
    if errors.is_empty() {
        Ok(bank)
    } else {
        Err(errors.join("; "))
    }
}

/// The game's side: it names a sound and a place, this works out what the head hears of it and tells the
/// mixer. Without a sound card (off-screen runs) it only counts what would have played.
pub struct Audio {
    tx: mpsc::Sender<Msg>,
    rows: Vec<Row>,
    /// How many takes each row has (`heard_takes`).
    takes: Vec<u32>,
    pub stats: Arc<Stats>,
    /// How often each row was played, for the run's JSON: a check without ears.
    pub played: BTreeMap<String, u32>,
    /// What was heard, in words (`captions`).
    pub(crate) captions: crate::captions::Captions,
    /// The loudest each held row was asked to be (`hold`), for the run's JSON: an ambience checked without ears.
    pub held: BTreeMap<String, f32>,
    seed: u32,
    levels: (f32, [f32; 4]),
    /// The take each row played last (`next_take`).
    last: Vec<u8>,
    /// The head: where it is, and its right, up and ahead.
    pub ear: [DVec3; 4],
    /// How much sound the air carries here (0 in space, by settings), and how dull everything is under water.
    pub carry: f32,
    pub dull: f32,
    open: bool,
    /// The Sound device setting the card was opened with (frame/hear.rs opens it again on a change).
    pub device: usize,
    fresh: Fresh,
    /// When a lost card may be opened again.
    retry: std::time::Instant,
    /// The rows asked for that the bank lacks, each named once on stderr.
    missing: std::collections::BTreeSet<String>,
    /// The sounds' files as they were when `rows` were read: the card reloads from any change after.
    seen: Vec<(std::path::PathBuf, Option<(std::time::SystemTime, u64)>)>,
    /// The place the head is in (`room`: the reverb's share and the size), when it was last measured, and
    /// the longest a measure took, in microseconds.
    pub room: (f32, f32),
    room_at: Option<std::time::Instant>,
    room_us: u32,
    /// The background music (`music`): when the next piece is due, counted from `music_t0`, and a piece being made.
    music_next: music::Schedule,
    music_t0: std::time::Instant,
    music_made: Option<mpsc::Receiver<Piece>>,
    /// A piece was sent to the mixer since the music was last told to stop.
    music_on: bool,
    /// The pieces the mixer has or had: let go here, never on the card's thread (some 30 MB each).
    music_kept: Vec<Piece>,
}

impl Audio {
    pub fn new() -> Audio {
        // at start, not per frame: the files' times first, so a save while they are read is a reload later
        let (toml, dir) = files();
        let seen = stamps(&toml, &dir);
        let (rows, refused) = start_rows(&toml);
        if let Some(e) = refused {
            eprintln!("[technoape] {e}");
        }
        let takes = rows.iter().map(|r| heard_takes(r, takes_files(Some(&dir), &r.name).len())).collect();
        // the far end is dropped: until a card is opened the messages go nowhere
        Audio { tx: mpsc::channel().0, rows, takes, stats: Arc::default(), played: BTreeMap::new(), captions: Default::default(), held: BTreeMap::new(), seed: 0x2F6E2B1, levels: (-1.0, [0.0; 4]), last: Vec::new(), ear: [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z], carry: 1.0, dull: 0.0, open: false, device: 0, fresh: Fresh::default(), retry: std::time::Instant::now(), missing: Default::default(), seen, room: (0.0, 0.0), room_at: None, room_us: 0, music_next: music::Schedule::new(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos())), music_t0: std::time::Instant::now(), music_made: None, music_on: false, music_kept: Vec::new() }
    }

    /// Cave reverb: four times a second, `room`'s rays from `ear` through `solid`; the mixer is told on a change. None
    /// without a card (off-screen: `sound=1`), or past `ROOM_RAY` over `over_top` metres: open.
    pub fn listen(&mut self, solid: &dyn Fn(DVec3) -> bool, over_top: &dyn Fn(DVec3) -> f64) {
        if !self.open || self.room_at.is_some_and(|t| t.elapsed().as_millis() < 250) {
            return;
        }
        let t = std::time::Instant::now();
        let r = if over_top(self.ear[0]) > ROOM_RAY { (0.0, 0.0) } else { room(solid, &self.ear) };        self.room_us = self.room_us.max(t.elapsed().as_micros() as u32);
        self.room_at = Some(t);
        if (r.0 - self.room.0).abs() > 0.02 || (r.1 - self.room.1).abs() > 1.0 {
            self.room = r;
            let _ = self.tx.send(Msg::Room { wet: r.0, size: r.1 });
        }
    }

    /// A reload made on the card's thread: the rows by their new places from here on, in order with the plays.
    fn take_fresh(&mut self) {
        if let Some(b) = self.fresh.try_lock().ok().and_then(|mut f| f.take()) {
            (self.rows, self.last) = (b.rows.clone(), Vec::new());
            self.takes = b.clips.iter().map(|c| c.len() as u32).collect();
            let _ = self.tx.send(Msg::Bank(b));
        }
    }

    /// Stops what `audition` started.
    pub fn hush(&mut self) {
        let _ = self.tx.send(Msg::Hush);
    }

    /// For the Studio: a card that only auditions samples, open at once (no row's takes to make first).
    pub fn for_audition() -> Audio {
        let mut a = Audio::new();
        a.rows.clear();
        a.open();
        a
    }

    /// Starts the sound card's thread; a machine without one plays on in silence.
    pub fn open(&mut self) {
        let (tx, rx) = mpsc::channel();
        // each card has its own stats: the old one's `gone` must not close the new one
        (self.tx, self.open, self.levels.0, self.stats, self.fresh) = (tx, true, -1.0, Arc::default(), Fresh::default());
        // a new card's mixer starts in the open: the place is told it again at the next measure
        (self.room, self.room_at) = ((0.0, 0.0), None);
        let (rows, stats, fresh, seen, want) = (self.rows.clone(), self.stats.clone(), self.fresh.clone(), self.seen.clone(), self.device);
        std::thread::spawn(move || {
            if let Err(e) = card(rx, rows, seen, stats.clone(), fresh, want) {
                eprintln!("[technoape] no sound: {e}");
            }
            stats.gone.store(true, Relaxed);
        });
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn has(&self, name: &str) -> bool {
        self.rows.iter().any(|r| r.name == name)
    }

    /// Plays a row at a world place (`None`: in the head, as UI's are); `gain` and `pitch` scale it. `touch`: the
    /// player's own body made it, heard through the suit where no air carries it. False if nothing is heard.
    pub fn play(&mut self, name: &str, at: Option<DVec3>, gain: f32, pitch: f32, touch: bool) -> bool {
        self.take_fresh();
        // (a model's event or state may name a row the file lacks: named once, skipped)
        let Some(k) = self.rows.iter().position(|r| r.name == name) else {
            if self.missing.insert(name.to_string()) {
                eprintln!("[technoape] no sound '{name}' in data/sounds.toml: not played");
            }
            return false;
        };
        let r = &self.rows[k];
        let (mut gain, mut dull) = (gain, 0.0f32);
        if r.bus != Bus::Ui {
            dull = self.dull;
            if touch {
                gain *= 0.5 + 0.5 * self.carry;
                dull = dull.max(1.0 - self.carry);
            } else {
                gain *= self.carry;
            }
        }
        let rel = at.map(|p| {
            let d = p - self.ear[0];
            [d.dot(self.ear[1]) as f32, d.dot(self.ear[2]) as f32, d.dot(self.ear[3]) as f32]
        });
        if gain < 0.001 || rel.is_some_and(|d| d[0] * d[0] + d[1] * d[1] + d[2] * d[2] >= r.reach * r.reach) {
            return false;
        }
        // never the same twice running: another take, and each play a little louder or softer, higher or lower
        self.last.resize(self.rows.len(), u8::MAX);
        let take = next_take(&mut self.seed, self.takes[k], self.last[k]);
        self.last[k] = take;
        let pitch = pitch * (1.0 + r.pitch * (rand(&mut self.seed) * 2.0 - 1.0));
        if r.bus != Bus::Ui {
            gain *= 0.85 + 0.3 * rand(&mut self.seed);
        }
        *self.played.entry(name.to_string()).or_default() += 1;
        // (as the mixer weighs it by distance; one's own landing is no news)
        let loud = gain * rel.map_or(1.0, |d| {
            let d = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            (1.0 - d / r.reach).max(0.0) / (1.0 + d / r.near)
        });
        if !(touch && r.bus == Bus::Steps) {
            self.captions.played(name, at.map_or(crate::captions::Source::Round, crate::captions::Source::At), loud, std::time::Instant::now());
        }
        let _ = self.tx.send(Msg::Play { row: k as u16, take, gain, pitch, rel, dull });
        true
    }

    /// As `play`, for a sound whose words (`captions`) would be wrong here: another told beside it says what happens.
    pub(crate) fn play_untold(&mut self, name: &str, at: Option<DVec3>, gain: f32, pitch: f32, touch: bool) -> bool {
        let on = std::mem::take(&mut self.captions.on);
        let heard = self.play(name, at, gain, pitch, touch);
        self.captions.on = on;
        heard
    }

    /// Loudness now of a looping row (wind); called each frame, also retrying a lost card every two seconds.
    pub fn hold(&mut self, name: &str, gain: f32) {
        self.hold_from(name, gain, DVec3::ZERO);
    }

    /// As `hold`, for a sound with a place: `way` is where it comes from, in the world's axes, 1 long when it is all from
    /// there and shorter the more it is all round (the machines of a hall one stands in).
    pub fn hold_from(&mut self, name: &str, gain: f32, way: DVec3) {
        if gain > 0.0 {
            self.captions.held(name, gain, way, std::time::Instant::now());
            match self.held.get_mut(name) {
                Some(g) => *g = g.max(gain),
                None => _ = self.held.insert(name.to_string(), gain),
            }
        }
        if !self.open {
            return;
        }
        if self.stats.gone.load(Relaxed) && self.retry.elapsed().as_secs() >= 2 {
            self.retry = std::time::Instant::now();
            self.open();
        }
        self.take_fresh();
        if let Some(k) = self.rows.iter().position(|r| r.name == name) {
            let (side, ahead) = (way.dot(self.ear[1]) as f32, way.dot(self.ear[3]) as f32);
            let _ = self.tx.send(Msg::Hold { row: k as u16, gain, dull: self.dull.max(-ahead * 0.5), side: side.clamp(-1.0, 1.0) });
        }
    }

    /// Studio: plays samples at `RATE` (`distance` metres ahead, 0 in head; `bus`; gone at `reach`; `dull` 0..1).
    /// shortcut: caves duller only until cave reverb (sound.md); `reverb` step meanwhile.
    pub fn audition(&mut self, samples: &[f32], row: Option<&Row>, distance: f32, dull: f32) {
        let rel = (distance > 0.0).then_some([0.0, 0.0, distance]);
        let (reach, near, bus, gain) = row.map_or((reach(), near(), Bus::World, 1.0), |r| (r.reach, r.near, r.bus, r.level()));
        let _ = self.tx.send(Msg::Clip { clip: Clip { data: samples.into(), rate: RATE, right: None }, reach, near, bus, gain, rel, dull });
    }

    /// The world's music, each frame: `place` while in a world, None on the title and where nobody listens. A due piece is
    /// made on a worker (a second or two of one core) and played on the music bus once ready; no card: only counted
    /// (`played`'s "music").
    pub fn music(&mut self, place: Option<music::Place>) {
        let t = self.music_t0.elapsed().as_secs_f64();
        // a piece the mixer is done with is freed on a thread of its own
        if let Some(k) = self.music_kept.iter().position(|p| p.iter().all(|s| Arc::strong_count(s) == 1)) {
            let old = self.music_kept.swap_remove(k);
            let _ = std::thread::Builder::new().name("music".into()).spawn(move || drop(old));
        }
        let Some(place) = place else {
            // (the title and the boot don't count: the first piece comes a minute or two into the world)
            self.music_next.next = self.music_next.next.max(t + music::FIRST.0);
            self.music_off();
            return;
        };
        if let Some(rx) = &self.music_made {
            match rx.try_recv() {
                Ok(piece) => {
                    self.music_kept.push(piece.clone());
                    let [left, right] = piece;
                    let clip = Clip { data: left, rate: music::RATE, right: Some(right) };
                    let _ = self.tx.send(Msg::Clip { clip, reach: 1.0, near: near(), bus: Bus::Music, gain: music::GAIN, rel: None, dull: 0.0 });
                    (self.music_made, self.music_on) = (None, true);
                }
                Err(mpsc::TryRecvError::Disconnected) => self.music_made = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        self.music_next.at(&place, t);
        if let Some(seed) = self.music_next.tick(t) {
            *self.played.entry("music".into()).or_default() += 1;
            self.make_music(seed, move |tracks| {
                let (t, moon) = music::pick(tracks, &place);
                (t.clone(), moon)
            });
        }
    }

    /// Stops the music that plays, softly, and drops a piece on its way.
    fn music_off(&mut self) {
        self.music_made = None;
        if std::mem::take(&mut self.music_on) {
            let _ = self.tx.send(Msg::MusicOff);
        }
    }

    /// Makes a piece of the track `which` picks, on its own thread: the file is read there too.
    fn make_music(&mut self, seed: u32, which: impl FnOnce(&[music::Track]) -> (music::Track, Option<String>) + Send + 'static) {
        if !self.open {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let file = rows_file().with_file_name("music.toml");
        let _ = std::thread::Builder::new().name("music".into()).spawn(move || {
            let (track, moon) = which(&music::tracks(&file));
            let _ = tx.send(track.piece(seed, moon.as_deref()).map(Arc::from));
        });
        self.music_made = Some(rx);
    }

    /// `/music <track or world>`, for the developer's ears: that piece now, in place of what plays; nothing named: the
    /// track of `here`. What to say about it.
    pub fn music_now(&mut self, name: &str, here: music::Place) -> String {
        let tracks = music::tracks(&rows_file().with_file_name("music.toml"));
        let names = || tracks.iter().map(|t| t.name()).collect::<Vec<_>>().join(", ");
        let (track, moon) = if name.is_empty() {
            music::pick(&tracks, &here)
        } else if let Some(t) = tracks.iter().find(|t| t.name().eq_ignore_ascii_case(name)) {
            (t, None)
        } else if let Some(p) = music::Place::named(name) {
            music::pick(&tracks, &p)
        } else {
            return format!("No music '{name}'. There is {}.", names());
        };
        let (track, said) = (track.clone(), format!("Music: {}", track.name()));
        self.music_off();
        let t = self.music_t0.elapsed().as_secs_f64();
        let seed = self.music_next.now(t);
        self.make_music(seed, move |_| (track, moon));
        said
    }

    /// The volume sliders, each 0..1; sent on when they change.
    pub fn levels(&mut self, master: f32, bus: [f32; 4]) {
        if self.levels != (master, bus) {
            self.levels = (master, bus);
            let _ = self.tx.send(Msg::Levels { master, bus });
        }
    }

    /// The run's JSON: the card, its delay, the mixer's cost and what was played.
    pub fn json(&self) -> String {
        let s = &self.stats;
        let played: Vec<String> = self.played.iter().map(|(k, n)| format!("\"{k}\":{n}")).collect();
        let held: Vec<String> = self.held.iter().map(|(k, g)| format!("\"{k}\":{g:.3}")).collect();
        format!(
            "\"audio\":{{\"device\":\"{}\",\"devices\":[{}],\"rate\":{},\"delay_ms\":{:.1},\"voices_peak\":{},\"mix_us_max\":{},\"room\":{{\"wet\":{:.2},\"size\":{:.1},\"us_max\":{}}},\"played\":{{{}}},\"held\":{{{}}}}},",
            s.device.lock().unwrap().replace(['"', '\\'], ""),
            s.devices.lock().unwrap().iter().map(|d| format!("\"{}\"", d.replace(['"', '\\'], ""))).collect::<Vec<_>>().join(","),
            s.rate.load(Relaxed),
            s.delay_us.load(Relaxed) as f32 / 1000.0,
            s.voices_peak.load(Relaxed),
            s.mix_us_max.load(Relaxed),
            self.room.0,
            self.room.1,
            self.room_us,
            played.join(","),
            held.join(",")
        )
    }
}

impl Default for Audio {
    fn default() -> Self {
        Self::new()
    }
}

/// `sounds=1`: every row's takes as numbers (seconds, loudest sample, mean loudness, pitch from zero crossings), one
/// JSON line; per row its bases, chain and take time (`ms`), and whole-bank time (`load_ms`).
pub fn report() -> String {
    let t0 = std::time::Instant::now();
    let (toml, dir) = files();
    let (rows, refused) = start_rows(&toml);
    if let Some(e) = refused {
        eprintln!("[technoape] {e}");
    }
    let bank = Bank::load(rows, Some(&dir));
    let load_ms = t0.elapsed().as_secs_f32() * 1000.0;
    let rows: Vec<String> = bank
        .rows
        .iter()
        .zip(&bank.clips)
        .map(|(r, cs)| {
            let c = &cs[0];
            let n = c.data.len() as f32;
            let peak = c.data.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            let rms = (c.data.iter().map(|s| s * s).sum::<f32>() / n).sqrt();
            let cross = c.data.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f32;
            let t = std::time::Instant::now();
            let _ = render_row(&bank, r, None);
            let ms = t.elapsed().as_secs_f32() * 1000.0;
            let list = |v: Vec<String>| v.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(",");
            let made = format!("\"from\":[{}],\"chain\":[{}]", list(r.from.iter().map(|b| b.base.clone()).collect()), list(r.chain.iter().map(|s| s.name().to_string()).collect()));
            // the files `Bank::build` plays for the row (a 48 kHz recording looked like a made take by its rate)
            let rec: Vec<String> = std::iter::once(format!("{}.wav", r.name)).chain((1..=8).map(|k| format!("{}.{k}.wav", r.name))).filter(|f| dir.join(f).exists()).collect();
            format!("{{\"name\":\"{}\",\"takes\":{},\"made_in_code\":{},\"recordings\":[{}],\"seconds\":{:.3},\"peak\":{:.3},\"rms\":{:.3},\"hz\":{:.0},{made},\"ms\":{ms:.2}}}", r.name, cs.len(), rec.is_empty(), list(rec), n / c.rate, peak, rms, cross / 2.0 / (n / c.rate))
        })
        .collect();
    format!("{{\"sounds\":[{}],\"load_ms\":{load_ms:.1}}}", rows.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::blocks::BLOCKS;

    fn rows() -> Vec<Row> {
        parse(ROWS_TOML).unwrap()
    }

    /// 2026-12-06 (ADR 0380): the wind is no longer one hiss. Its spectrum wanders with its gusts (a band's
    /// share of the sound rises and falls), it gusts by more than twice, and it stands around the head.
    #[test]
    fn the_wind_wanders_gusts_and_stands_around_the_head() {
        let bank = test_bank();
        let clip = |name: &str| bank.clips[bank.rows.iter().position(|r| r.name == name).unwrap()][0].data.to_vec();
        let wind = clip("wind");
        assert!(wind.len() as f32 / RATE >= 20.0, "a short round would come back: {} s", wind.len() as f32 / RATE);
        let per = (0.5 * RATE) as usize;
        let rms = |x: &[f32]| (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt();
        let (soft, loud) = wind.chunks_exact(per).fold((f32::MAX, 0.0f32), |(l, h), w| (l.min(rms(w)), h.max(rms(w))));
        assert!(loud > 2.0 * soft, "the wind is steady: {soft} .. {loud}");
        // how often it crosses zero: a cheap stand-in for where its spectrum sits, which the wander moves
        let zcr = |x: &[f32]| x.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f32 / (x.len() as f32 / RATE);
        let (lo, hi) = wind.chunks_exact(RATE as usize).fold((f32::MAX, 0.0f32), |(l, h), w| (l.min(zcr(w)), h.max(zcr(w))));
        assert!(hi > 1.1 * lo, "the wind's colour never moves: {lo} .. {hi} crossings a second");
        // two sides, not one take twice
        let (tx, mut m, rows) = mixer();
        let k = row(&rows, "wind") as usize;
        assert!(bank.clips[k][0].right.is_some(), "the wind has no second side");
        assert!(corr(&bank.clips[k][0].data, bank.clips[k][0].right.as_deref().unwrap()) < 0.3, "the wind's sides are one take");
        tx.send(Msg::Hold { row: k as u16, gain: 1.0, dull: 0.0, side: 0.0 }).unwrap();
        let mut b = vec![0.0f32; 2 * RATE as usize];
        m.mix(&mut b);
        let (l, r): (Vec<f32>, Vec<f32>) = (b.iter().step_by(2).copied().collect(), b.iter().skip(1).step_by(2).copied().collect());
        assert!(energy(&b, 0) > 0.0 && energy(&b, 1) > 0.0);
        assert!(corr(&l, &r) < 0.5, "the wind is in the middle of the head: {:.2}", corr(&l, &r));
        // and the rain too
        let k = row(&rows, "rain");
        tx.send(Msg::Hold { row: k, gain: 1.0, dull: 0.0, side: 0.0 }).unwrap();
        m.mix(&mut b);
        let (l, r): (Vec<f32>, Vec<f32>) = (b.iter().step_by(2).copied().collect(), b.iter().skip(1).step_by(2).copied().collect());
        assert!(corr(&l, &r) < 0.5, "the rain is a hiss in the middle: {:.2}", corr(&l, &r));
    }

    /// 2026-12-06 (ADR 0380): rain is rings at random times, not filtered noise; sparse fields leave silence.
    #[test]
    fn drops_are_scattered_rings_and_the_rain_is_made_of_them() {
        let rows = parse("[[sound]]\nname='d'\nbus='world'\nloop=4.0\nlayer=[{ wave='drops', freq=[1200, 3600], q=1.5, rate=4, attack=0.001, decay=0.03 }]\n").unwrap();
        let bank = Bank::load(rows, None);
        let a = &bank.clips[0][0].data;
        let rms = (a.iter().map(|s| s * s).sum::<f32>() / a.len() as f32).sqrt();
        let quiet = (0.005 * RATE) as usize;
        let busy = a.chunks_exact(quiet).filter(|w| (w.iter().map(|s| s * s).sum::<f32>() / w.len() as f32).sqrt() > 0.5 * rms).count();
        let share = busy as f32 / (a.len() / quiet) as f32;
        // 16 drops of about 30 ms in 4 s: a little of the time is busy, and most of it is silence
        assert!(share > 0.003 && share < 0.5, "no drops to hear between: {share}");
        // the game's rows use the textures rather than a band of noise
        let all = test_bank();
        let of = |name: &str| all.rows.iter().find(|r| r.name == name).unwrap();
        assert!(of("wind").layer.iter().all(|l| l.wave == Wave::Air) && of("wind").layer.len() >= 2, "the wind is air");
        assert!(of("rain").layer.iter().any(|l| l.wave == Wave::Drops && l.rate.unwrap_or(0.0) > 500.0), "the rain is drops");
        assert!(of("rain").width > 0.5 && of("wind").width > 0.5, "and both stand around the head");
    }

    /// A row may be as wide as the head (two takes, one an ear); width 0 is the middle; only layered loops may be wide.
    #[test]
    fn a_row_may_stand_around_the_head() {
        let rows = parse("[[sound]]\nname='w'\nbus='world'\nloop=2.0\nwidth=0.8\nlayer=[{ wave='noise', freq=[800,800], q=0.7 }]\n").unwrap();
        let bank = Bank::load(rows, None);
        let c = &bank.clips[0][0];
        let (l, r) = (c.data.as_ref(), c.right.as_deref().expect("a second side"));
        assert_eq!(l.len(), r.len());
        assert!(!l.windows(1000).zip(r.windows(1000)).all(|(a, b)| a == b), "the sides are one take twice");
        assert!(corr(l, r) < 0.5, "{:.2}", corr(l, r));
        for bad in [
            "[[sound]]\nname='w'\nbus='world'\nwidth=0.8\nlayer=[{ wave='noise', freq=[800,800], q=0.7, decay=0.1 }]\n",
            "[[sound]]\nname='w'\nbus='world'\nloop=2.0\nwidth=0.8\nfrom=[{ base='x' }]\n",
            "[[sound]]\nname='w'\nbus='world'\nloop=2.0\nwidth=1.5\nlayer=[{ wave='noise', freq=[800,800], q=0.7 }]\n",
        ] {
            assert!(parse(bad).unwrap_err().contains("width"), "{bad}");
        }
    }

    /// The share of `x`'s energy from about `hz` up (two one-pole high-passes).
    fn above(x: &[f32], hz: f32) -> f32 {
        let k = 1.0 - (-std::f32::consts::TAU * hz / RATE).exp();
        let (mut a, mut b, mut e) = (0.0f32, 0.0f32, 0.0f32);
        for &s in x {
            a += k * (s - a);
            b += k * (s - a - b);
            e += (s - a - b).powi(2);
        }
        e / x.iter().map(|s| s * s).sum::<f32>()
    }

    /// `x`'s loudness by the half second.
    fn halves(x: &[f32]) -> Vec<f32> {
        x.chunks_exact((0.5 * RATE) as usize).map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt()).collect()
    }

    /// The largest share of a loudness curve's swing that one steady cycle holds: near 1 it heaves like surf.
    fn one_cycle(e: &[f32]) -> f32 {
        let n = e.len() as f32;
        let mean = e.iter().sum::<f32>() / n;
        let power = |k: usize| {
            let (c, s) = e.iter().enumerate().fold((0.0, 0.0), |(c, s), (i, v)| {
                let a = std::f32::consts::TAU * k as f32 * i as f32 / n;
                (c + (v - mean) * a.cos(), s + (v - mean) * a.sin())
            });
            c * c + s * s
        };
        let p: Vec<f32> = (1..e.len() / 2).map(power).collect();
        p.iter().fold(0.0f32, |m, v| m.max(*v)) / p.iter().sum::<f32>()
    }

    /// Wind is low: over 1 kHz no more than before (5.6 % by `above`; first `air` had 26 %), gusts uneven (was 67 %).
    #[test]
    fn the_wind_is_no_hiss_and_no_surf() {
        let bank = test_bank();
        let c = &bank.clips[row(&bank.rows, "wind") as usize][0];
        for side in [&c.data[..], c.right.as_deref().unwrap()] {
            let (hiss, surf) = (above(side, 1000.0), one_cycle(&halves(side)));
            assert!(hiss < 0.056, "{:.1} % of the wind is over 1 kHz", hiss * 100.0);
            assert!(surf < 0.45, "one cycle holds {:.0} % of the gusts", surf * 100.0);
        }
    }

    /// Rain falls steadily (within 2 dB; it breathed every 5 s); under a roof darker, about as loud (rms 0.072).
    #[test]
    fn the_rain_is_steady_and_darker_through_a_roof() {
        let bank = test_bank();
        let clip = |n: &str| &bank.clips[row(&bank.rows, n) as usize][0].data;
        for n in ["rain", "rain.in"] {
            let e = halves(clip(n));
            let (lo, hi) = e.iter().fold((f32::MAX, 0.0f32), |(l, h), &v| (l.min(v), h.max(v)));
            assert!(20.0 * (hi / lo).log10() < 2.0, "{n} swings {:.1} dB", 20.0 * (hi / lo).log10());
        }
        let roof = clip("rain.in");
        assert!(above(roof, 1000.0) < 0.1 && above(clip("rain"), 1000.0) > 0.5, "{} and {}", above(roof, 1000.0), above(clip("rain"), 1000.0));
        let rms = (roof.iter().map(|s| s * s).sum::<f32>() / roof.len() as f32).sqrt();
        assert!((0.06..0.085).contains(&rms), "rain.in's loudness {rms}");
    }

    /// A chained loop: end and start faded across in a straight line, by equal power (no 3 dB bump).
    #[test]
    fn a_chained_loop_has_no_bump_where_it_goes_round() {
        let make = |chain: &str| {
            let rows = parse(&format!("[[sound]]\nname='n'\nbus='world'\nloop=2.0\nlayer=[{{ wave='noise', freq=[2000,2000], q=0.7 }}]\n{chain}")).unwrap();
            Bank::load(rows, None).clips[0][0].data.clone()
        };
        // (a high-pass far under the noise: the chain changes nothing but the seam)
        let (plain, chained) = (make(""), make("chain=[{ highpass = 20 }]\n"));
        let head = (0.1 * RATE) as usize;
        let e = |x: &[f32]| x.iter().map(|s| s * s).sum::<f32>();
        let bump = (e(&chained[..head]) / e(&chained[head..])) / (e(&plain[..head]) / e(&plain[head..]));
        assert!((bump - 1.0).abs() < 0.05, "the round's start is {bump} times as strong");
    }

    /// A recording in a wide row's place has no second side: both ears hear it alike.
    #[test]
    fn a_recording_of_a_wide_row_is_as_loud_in_both_ears() {
        let rows = parse("[[sound]]\nname='w'\nbus='world'\nloop=2.0\nwidth=0.85\nlayer=[{ wave='noise', freq=[800,800], q=0.7 }]\n").unwrap();
        let mut bank = Bank::load(rows, None);
        bank.clips[0][0].right = None; // (as `wav` reads one)
        let (tx, rx) = mpsc::channel();
        let mut m = Mixer::new(rx, Arc::new(bank), RATE, Arc::default());
        tx.send(Msg::Hold { row: 0, gain: 0.3, dull: 0.0, side: 0.0 }).unwrap();
        let mut b = vec![0.0f32; 9600];
        m.mix(&mut b);
        assert!(energy(&b, 0) > 0.0 && (energy(&b, 1) / energy(&b, 0) - 1.0).abs() < 1e-3, "{} and {}", energy(&b, 0), energy(&b, 1));
    }

    fn corr(a: &[f32], b: &[f32]) -> f32 {
        let n = a.len().min(b.len()) as f32;
        let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
        let cov: f32 = a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum();
        let (va, vb): (f32, f32) = (a.iter().map(|x| (x - ma).powi(2)).sum(), b.iter().map(|y| (y - mb).powi(2)).sum());
        if va <= 1e-9 || vb <= 1e-9 { 1.0 } else { cov / (va * vb).sqrt() }
    }

    /// The texture numbers are checked, and only a texture may have them.
    #[test]
    fn textures_are_checked() {
        let row = |layer: &str| format!("[[sound]]\nname='t'\nbus='world'\nloop=4.0\nlayer=[{{ {layer} }}]\n");
        let ok = parse(&row("wave='air', freq=[80,1200], q=0.7, rate=0.2, depth=0.7, wander=1.5"));
        assert!(ok.is_ok(), "{:?}", ok.err());
        assert!(parse(&row("wave='drops', freq=[1000,5000], q=1, rate=400, attack=0.001, decay=0.02, depth=0.5, vary=0.4")).is_ok());
        for (layer, why) in [
            ("wave='air', freq=[80,1200], q=0.7, rate=0", "rate"),
            ("wave='air', freq=[80,1200], q=0.7, depth=2", "depth"),
            ("wave='air', freq=[80,1200], q=0.7, decay=0.1", "decay"),
            ("wave='drops', freq=[1000,5000], q=1, rate=400, decay=0", "decay"),
            ("wave='noise', freq=[800,800], q=0.7, rate=2", "texture"),
            ("wave='drops', freq=[1000,5000], q=1, rate=400, decay=0.02, delay=1", "delay"),
        ] {
            assert!(parse(&row(layer)).unwrap_err().contains(why), "{layer}");
        }
        // a texture is a loop
        assert!(parse(&format!("[[sound]]\nname='t'\nbus='world'\nlayer=[{{ wave='air', freq=[80,1200], q=0.7 }}]\n")).unwrap_err().contains("loop"));
    }

    #[test]
    fn the_sound_device_counts_from_one_and_a_missing_one_is_the_default() {
        assert_eq!(pick(0, 3), None);
        assert_eq!(pick(1, 3), Some(0));
        assert_eq!(pick(3, 3), Some(2));
        assert_eq!(pick(4, 3), None);
        assert_eq!(pick(1, 0), None);
    }
    /// Rows' bank, made once for tests: each `mixer()` would make the weather again (seconds of samples).
    fn test_bank() -> Arc<Bank> {
        static BANK: std::sync::OnceLock<Arc<Bank>> = std::sync::OnceLock::new();
        BANK.get_or_init(|| Arc::new(Bank::load(rows(), None))).clone()
    }
    fn mixer() -> (mpsc::Sender<Msg>, Mixer, Vec<Row>) {
        let (tx, rx) = mpsc::channel();
        (tx, Mixer::new(rx, test_bank(), RATE, Arc::default()), rows())
    }
    fn row(rows: &[Row], name: &str) -> u16 {
        rows.iter().position(|r| r.name == name).unwrap() as u16
    }
    fn energy(b: &[f32], ear: usize) -> f32 {
        b.iter().skip(ear).step_by(2).map(|s| s * s).sum()
    }

    #[test]
    fn every_row_makes_a_clean_sound() {
        let bank = test_bank();
        for (r, cs) in bank.rows.iter().zip(&bank.clips) {
            let a = &cs[0].data[..];
            assert_eq!(a, &render_row(&bank, r, None).unwrap()[0][..], "{}: the same take twice", r.name);
            let peak = a.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            let rms = (a.iter().map(|s| s * s).sum::<f32>() / a.len() as f32).sqrt();
            // (a chain may lower a take's loudest sample, never raise it past the row's gain)
            assert!(((peak - r.gain).abs() < 1e-3 || (!r.chain.is_empty() && peak < r.gain)) && peak <= 2.0, // 2: the most a row's gain may be (the mixer's last stage keeps it from clipping)
                "{}: peak {peak}", r.name);
            assert!(rms > 0.01 * r.gain, "{}: all but silent, rms {rms}", r.name);
            assert!(a.len() as f32 / RATE <= 60.0, "{}: {} s", r.name, a.len() as f32 / RATE);
            if r.loops > 0.0 {
                // no seam: the step from its end to its start is no bigger than its steps anywhere else
                let big = a.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
                assert!((a[0] - a[a.len() - 1]).abs() <= big, "{}: a seam where it goes round", r.name);
            } else {
                assert!(a[a.len() - 48..].iter().all(|s| s.abs() < 0.02 * r.gain), "{}: ends with a click", r.name);
                assert!(r.variants == 1 || a != &cs[1].data[..], "{}: its takes are the same", r.name);
            }
        }
    }

    /// bugs/2026-11-29_15-25-00: the wind hissed steadily and the fire looped every 3 s. Now the wind gusts (more than
    /// twice over half seconds) and the fire's loop is too long to hear coming back.
    #[test]
    fn the_wind_gusts_and_the_fire_does_not_repeat_soon() {
        let bank = test_bank();
        let clip = |name: &str| bank.clips[bank.rows.iter().position(|r| r.name == name).unwrap()][0].data.to_vec();
        let loudness = |a: &[f32], s: f32| a.chunks_exact((s * RATE) as usize).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()).collect::<Vec<_>>();
        let wind = loudness(&clip("wind"), 0.5);
        let (lo, hi) = wind.iter().fold((f32::MAX, 0.0f32), |(l, h), &x| (l.min(x), h.max(x)));
        assert!(hi > 2.0 * lo, "the wind is steady: {lo} .. {hi}");
        let fire = clip("fire");
        assert!(fire.len() as f32 / RATE >= 7.0, "the fire goes round every {} s", fire.len() as f32 / RATE);
    }

    /// ADR 0048: bases and chains change nothing for the rows made before them, sample for sample.
    /// Of a storm's many bolts the nearest stand out, and none is louder than a row may play.
    #[test]
    fn a_nearer_bolt_cracks_louder() {
        let all: Vec<f32> = [0.0, 60.0, 120.0, 250.0, 499.0].map(close_strike).to_vec();
        assert!(all.windows(2).all(|w| w[0] >= w[1]) && all[0] <= 1.4 && (all[2] - 1.0).abs() < 1e-6, "{all:?}");
        assert!(all[2] > all[3] * 1.7 && all[4] >= 0.3, "{all:?}");
        assert!(far_roll(50.0) < 0.2 && far_roll(500.0) == 1.0 && far_roll(3000.0) == 1.0);
    }

    #[test]
    fn the_old_rows_sound_as_before() {
        let bank = test_bank();
        let mut h = 0xcbf29ce484222325u64;
        for (r, cs) in bank.rows.iter().zip(&bank.clips) {
            if r.name.starts_with("base.") || !r.chain.is_empty() || !r.from.is_empty() {
                continue;
            }
            for s in cs.iter().flat_map(|c| c.data.iter()) {
                h = (h ^ s.to_bits() as u64).wrapping_mul(0x100000001b3);
            }
        }
        // (With the fire's crackle, 2026-11-28: earlier rows hash as before; bugs/2026-11-29_15-25-00 made the wind and
        // fire bases, which leaves them out of this hash, as every `base.*` row is.) (Takes recut 2026-12-12; the dig and place gains 2026-12-22.)
        assert_eq!(h, 13971979179352780496, "the rows' samples changed");
    }

    #[test]
    fn every_block_has_its_sounds() {
        let rows = rows();
        for d in BLOCKS.placeable() {
            for what in ["dig", "place", "step"] {
                let name = format!("{what}.{}", d.sound);
                assert!(rows.iter().any(|r| r.name == name), "block '{}' needs the sound '{name}'", d.name);
            }
            // what swings (ADR 0419) has a sound each way, by its `swing` or else its place sound
            for twin in [d.id].into_iter().chain(d.opens) {
                let name = engine::edit::swing_sound(twin).unwrap();
                assert!(d.opens.is_none() || rows.iter().any(|r| r.name == name), "block '{}' needs the sound '{name}'", d.name);
            }
        }
        let gate = |n: &str| engine::edit::swing_sound(BLOCKS.id(n)).unwrap();
        assert_eq!((gate("open wooden gate 1"), gate("wooden gate"), gate("open wooden door")), ("open.gate".to_string(), "close.gate".into(), "open.door".into()));
        // each door in its own material's sound (family 2): wood, iron, a sliding screen, a shutter, a window
        let heard: Vec<String> = ["wooden door top 2", "open iron door", "open sliding door 1", "sliding door", "open wooden shutter", "open wooden window 3"].iter().map(|n| gate(n)).collect();
        assert_eq!(heard, ["close.door", "open.iron", "open.slide", "close.slide", "open.shutter", "open.window"]);
        for name in ["ui.hover", "ui.click", "ui.tick", "wind", "land", "hurt", "heartbeat", "music.menu"] {
            assert!(rows.iter().any(|r| r.name == name), "{name}");
        }
    }

    #[test]
    fn a_sound_has_a_place() {
        let (tx, mut m, rows) = mixer();
        let k = row(&rows, "dig.stone");
        let mut hear = |rel: [f32; 3]| {
            tx.send(Msg::Play { row: k, take: 0, gain: 1.0, pitch: 1.0, rel: Some(rel), dull: 0.0 }).unwrap();
            let mut b = vec![0.0f32; 2 * 48000];
            m.mix(&mut b);
            assert!(m.voices.is_empty(), "it is over after a second");
            assert!(b.iter().all(|s| s.abs() <= 1.0));
            b
        };
        let right = hear([2.0, 0.0, 2.0]);
        assert!(energy(&right, 1) > 4.0 * energy(&right, 0), "louder in the right ear");
        let first = |ear: usize| right.iter().skip(ear).step_by(2).position(|s| s.abs() > 1e-4).unwrap();
        assert!(first(1) + 10 < first(0), "and the right ear hears it first: {} then {}", first(1), first(0));
        let (near, far) = (hear([0.0, 0.0, 2.0]), hear([0.0, 0.0, 12.0]));
        assert!((energy(&near, 0) - energy(&near, 1)).abs() < 1e-3 * energy(&near, 0), "ahead is the same in both ears");
        assert!(energy(&far, 0) < 0.25 * energy(&near, 0), "quieter from afar");
        let behind = hear([0.0, 0.0, -2.0]);
        assert!(energy(&behind, 0) < 0.95 * energy(&near, 0), "duller behind");
        assert_eq!(energy(&hear([0.0, 0.0, 500.0]), 0), 0.0, "nothing past its reach");
    }

    #[test]
    fn the_voices_are_capped_and_the_levels_hold() {
        let (tx, mut m, rows) = mixer();
        // (of eight rows in turn: one row has only `ALIKE` voices)
        let turn = std::cell::Cell::new(0);
        let some = ["dig.dirt", "dig.stone", "dig.wood", "dig.metal", "dig.glass", "dig.grass", "dig.gravel", "dig.plant"];
        let play = |tx: &mpsc::Sender<Msg>, gain| tx.send(Msg::Play { row: row(&rows, some[turn.replace((turn.get() + 1) % 8)]), take: 0, gain, pitch: 1.0, rel: None, dull: 0.0 }).unwrap();
        for _ in 0..40 {
            play(&tx, 0.5);
        }
        play(&tx, 0.01);
        let mut b = vec![0.0f32; 512];
        m.mix(&mut b);
        assert_eq!(m.voices.len(), VOICES);
        assert!(m.voices.iter().all(|v| v.want == 0.5), "a quieter one does not push a louder one out");
        assert!(b.iter().all(|s| s.abs() <= 1.0), "many at once do not clip");
        // the master at nothing: silence once it has eased there, and the voices still end
        tx.send(Msg::Levels { master: 0.0, bus: [1.0; 4] }).unwrap();
        m.mix(&mut b);
        let mut b = vec![0.0f32; 2 * 48000];
        m.mix(&mut b);
        assert!(b.iter().all(|s| *s == 0.0) && m.voices.is_empty());
        // a bus at nothing silences its own sounds only
        tx.send(Msg::Levels { master: 1.0, bus: [0.0, 1.0, 1.0, 1.0] }).unwrap();
        play(&tx, 1.0);
        m.mix(&mut b);
        assert!(b[1000..].iter().all(|s| *s == 0.0));
        tx.send(Msg::Play { row: row(&rows, "ui.click"), take: 0, gain: 1.0, pitch: 1.0, rel: None, dull: 0.0 }).unwrap();
        m.mix(&mut b);
        assert!(energy(&b, 0) > 0.0);
    }

    fn heard(m: &mut Mixer, secs: f32) -> Vec<f32> {
        let mut b = vec![0.0f32; 2 * (secs * RATE) as usize];
        m.mix(&mut b);
        b
    }

    /// 2026-12-24: a boiler that burst was barely louder than the factory round it. A big moment turns the rest down while it is
    /// loud, far off hardly, and never the interface or another that does the same.
    #[test]
    fn a_big_moment_turns_the_rest_down_and_lets_go() {
        let (tx, mut m, rows) = mixer();
        let hum = row(&rows, "boiler.run");
        tx.send(Msg::Hold { row: hum, gain: 1.0, dull: 0.0, side: 0.0 }).unwrap();
        m.solo = Some(Some(hum));
        heard(&mut m, 4.0);
        // (each a whole round of the hum, so its own swells are the same in both)
        let before = energy(&heard(&mut m, 4.0), 0);
        let burst = |rel| tx.send(Msg::Play { row: row(&rows, "boiler.burst"), take: 0, gain: 1.0, pitch: 1.0, rel, dull: 0.0 }).unwrap();
        burst(None);
        let first = heard(&mut m, 0.5);
        assert!(m.under.0 < 0.45, "the hum is left {}", m.under.0);
        assert!(first.windows(4).all(|w| (w[2] - w[0]).abs() < 0.2), "it clicks");
        heard(&mut m, 7.5);
        assert!((energy(&heard(&mut m, 4.0), 0) / before - 1.0).abs() < 0.05, "it does not come back");
        burst(Some([0.0, 0.0, 150.0]));
        heard(&mut m, 0.5);
        assert!(m.under.0 > 0.9, "far off it turns the hum down to {}", m.under.0);
        // what must be heard through one is not turned down: the count, an alarm, the interface
        for name in ["dial.alarm", "ship.alarm", "count.tick", "count.go", "hurt", "ui.click"] {
            let (tx, mut m, rows) = mixer();
            m.solo = Some(Some(row(&rows, name)));
            let play = |name| tx.send(Msg::Play { row: row(&rows, name), take: 0, gain: 1.0, pitch: 1.0, rel: None, dull: 0.0 }).unwrap();
            play(name);
            let alone = energy(&heard(&mut m, 1.0), 0);
            play("boiler.burst");
            heard(&mut m, 0.2);
            play(name);
            assert!((energy(&heard(&mut m, 1.0), 0) / alone - 1.0).abs() < 0.1, "{name} is turned down");
        }
    }

    /// The loudest of the game (a strike of a meteorite in a storm) is held under the ceiling as a whole; quiet sound is left alone.
    #[test]
    fn a_loud_sum_is_held_not_crushed() {
        assert_eq!(bend(0.5), 0.5);
        assert!(bend(5.0) <= 1.0 && bend(-5.0) >= -1.0 && bend(0.9) > 0.88);
        let (tx, mut m, rows) = mixer();
        for name in ["thunder", "thunder.near", "eruption", "ship.crash"] {
            tx.send(Msg::Play { row: row(&rows, name), take: 0, gain: 1.4, pitch: 1.0, rel: None, dull: 0.0 }).unwrap();
        }
        let b = heard(&mut m, 2.0);
        assert!(b.iter().all(|s| s.abs() <= 1.0));
        let bent = b.iter().filter(|s| s.abs() > CEIL + 0.02).count() as f32 / b.len() as f32;
        assert!(m.top > 0.0 && bent < 0.01, "{bent} of it is bent");
        heard(&mut m, 9.0);
        assert!(m.grip > 0.99, "it never lets go: {}", m.grip);
    }

    /// A hall of hammers is no wall of sound: so many of a row at once, the loudest of them, and room for others.
    #[test]
    fn many_of_a_kind_take_only_so_many_voices() {
        let (tx, mut m, rows) = mixer();
        for k in 0..40 {
            tx.send(Msg::Play { row: row(&rows, "hammer.strike"), take: 0, gain: 0.1 + k as f32 / 100.0, pitch: 1.0, rel: None, dull: 0.0 }).unwrap();
        }
        tx.send(Msg::Play { row: row(&rows, "dial.alarm"), take: 0, gain: 0.05, pitch: 1.0, rel: None, dull: 0.0 }).unwrap();
        heard(&mut m, 0.01);
        assert_eq!(m.voices.iter().filter(|v| v.row == Some(row(&rows, "hammer.strike"))).count(), ALIKE);
        assert!(m.voices.len() <= VOICES && m.voices.iter().any(|v| v.row == Some(row(&rows, "dial.alarm"))), "no room for the alarm");
        let least = m.voices.iter().filter(|v| v.row == Some(row(&rows, "hammer.strike"))).map(|v| v.level).fold(f32::MAX, f32::min);
        assert!(least >= 0.43, "a quieter one kept its voice: {least}");
        // a rumble a second (a quake) lets its oldest fade: no step where it goes
        let (tx, mut m, rows) = mixer();
        for _ in 0..10 {
            tx.send(Msg::Play { row: row(&rows, "eruption"), take: 0, gain: 0.5, pitch: 0.7, rel: None, dull: 0.0 }).unwrap();
            let b = heard(&mut m, 1.0);
            assert!(b.windows(3).all(|w| (w[2] - w[0]).abs() < 0.05), "it clicks");
        }
    }

    /// What is huge carries: at forty metres a burst has lost some 8 dB, a footstep of the same reach would have lost 20.
    #[test]
    fn a_huge_sound_carries() {
        let at = |near: f32| {
            let (tx, mut m, rows) = mixer();
            let mut bank = Bank::build(Vec::new(), None, None).0;
            let k = row(&rows, "boiler.burst") as usize;
            (bank.rows, bank.clips) = (vec![Row { near, ..rows[k].clone() }], vec![m.bank.clips[k].clone()]);
            tx.send(Msg::Bank(Arc::new(bank))).unwrap();
            tx.send(Msg::Play { row: 0, take: 0, gain: 1.0, pitch: 1.0, rel: Some([0.0, 0.0, 40.0]), dull: 0.0 }).unwrap();
            energy(&heard(&mut m, 1.0), 0)
        };
        assert!(at(30.0) > 10.0 * at(4.0));
    }

    /// A row's `polish` goes over its recordings: as loud a loudest sample, the rumble gone, a loop still without a seam.
    #[test]
    fn a_recording_is_polished() {
        let dir = std::env::temp_dir().join(format!("technoape-polish-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let n = RATE as usize;
        let mut w = hound::WavWriter::create(dir.join("r.wav"), hound::WavSpec { channels: 1, sample_rate: RATE as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float }).unwrap();
        (0..n).for_each(|i| w.write_sample(0.4 * (std::f32::consts::TAU * 30.0 * i as f32 / RATE).sin() + 0.1 * (std::f32::consts::TAU * 1000.0 * i as f32 / RATE).sin()).unwrap());
        w.finalize().unwrap();
        let made = |polish: &str| {
            let rows = parse(&format!("[[sound]]\nname='r'\nbus='world'\nloop=1.0\ngain=0.5\n{polish}layer=[{{ wave='sine', freq=[100,100] }}]\n")).unwrap();
            Bank::load(rows, Some(&dir)).clips[0][0].data.to_vec()
        };
        let (raw, clean) = (made(""), made("polish=[{ highpass = 300 }]\n"));
        std::fs::remove_dir_all(&dir).unwrap();
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((peak(&raw) - peak(&clean)).abs() < 1e-3 && raw.len() == clean.len());
        assert!(above(&raw, 300.0) < 0.1 && above(&clean, 300.0) > 0.7, "{} {}", above(&raw, 300.0), above(&clean, 300.0));
        let step = clean.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!((clean[0] - clean[clean.len() - 1]).abs() <= 1.01 * step, "a seam");
        assert!(parse("[[sound]]\nname='r'\nbus='world'\nloop=1.0\npolish=[{ fade = 0.1 }]\nlayer=[{ wave='sine', freq=[100,100] }]\n").is_err());
    }

    /// ADR 0054: the rays tell an open field from a small cave and a small cave from a hall.
    #[test]
    fn rays_tell_a_cave_from_a_field() {
        let ear = [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z];
        let field = room(&|p: DVec3| p.y < -1.6, &ear);
        let cave = room(&|p: DVec3| p.abs().max_element() > 3.0, &ear);
        let hall = room(&|p: DVec3| p.abs().max_element() > 10.0, &ear);
        assert_eq!(field.0, 0.0, "a field has no reverb: {field:?}");
        assert!(cave.0 == 1.0 && hall.0 == 1.0, "closed all round: {cave:?} {hall:?}");
        assert!(cave.1 < 6.0 && hall.1 > 2.0 * cave.1, "a hall is bigger than a cave: {cave:?} {hall:?}");
        // turned with the head, the same room
        let turned = [DVec3::ZERO, DVec3::Z, DVec3::Y, DVec3::NEG_X];
        assert_eq!(room(&|p: DVec3| p.y < -1.6, &turned).0, 0.0);
        // review: the field stands on another side of the planet (up is x): still open, nothing sideways or above
        let tilted = [DVec3::ZERO, DVec3::Z, DVec3::X, DVec3::NEG_Y];
        assert_eq!(room(&|p: DVec3| p.x < -1.6, &tilted), (0.0, 0.0), "a field with x up");
    }

    /// Review of ADR 0054: a hall 30 m across and 20 m high, the head 1.6 m over its floor, is fully wet and bigger than a 3 m
    /// tunnel (the corner rays reach its walls; the floor does not shrink its size).
    #[test]
    fn a_big_hall_is_as_wet_as_a_tunnel_and_bigger() {
        let ear = [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z];
        let hall = room(&|p: DVec3| p.x.abs() > 15.0 || p.z.abs() > 15.0 || p.y < -1.6 || p.y > 18.4, &ear);
        let tunnel = room(&|p: DVec3| p.x.abs() > 1.5 || p.y < -1.6 || p.y > 1.4, &ear);
        assert_eq!(hall.0, 1.0, "the hall is closed all round: {hall:?}");
        assert!(hall.1 > 3.0 * tunnel.1, "and bigger than the tunnel: {hall:?} {tunnel:?}");
    }

    /// Review of ADR 0054: the rays go by the body's up, not the look: pitching the head changes nothing.
    #[test]
    fn looking_up_or_down_does_not_change_the_room() {
        let tunnel = |p: DVec3| p.x.abs() > 1.5 || p.y < -1.6 || p.y > 1.4;
        let level = room(&tunnel, &[DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z]);
        let down = room(&tunnel, &[DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::new(0.0, -0.7, 0.7).normalize()]);
        assert_eq!(level, down);
    }

    /// Review of ADR 0054: nothing to hear, no rays: no card open, or high over where blocks can be.
    #[test]
    fn no_rays_with_nothing_to_hear() {
        let asked = std::cell::Cell::new(0);
        let solid = |_: DVec3| {
            asked.set(asked.get() + 1);
            true
        };
        let mut a = Audio::new();
        a.listen(&solid, &|_| 1.6);
        assert_eq!(asked.get(), 0, "no card");
        a.open = true;
        a.listen(&solid, &|_| 100.0);
        assert_eq!(asked.get(), 0, "high over the build headroom");
        a.room_at = None;
        a.listen(&solid, &|_| 1.6);
        assert!(asked.get() > 0 && a.room.0 == 1.0, "in a cave: {:?}", a.room);
    }

    /// Review of ADR 0054: the reverb itself, before the mixer's tanh: its combs die away at every size, a
    /// bigger room rings longer, a new size eases in, and silence never leaves denormals in it.
    #[test]
    fn the_reverb_dies_away_and_a_bigger_room_rings_longer() {
        let ring = |size: f32| {
            let mut r = Reverb::new(RATE);
            (r.want, r.wet) = (1.0, 1.0);
            r.size(size, RATE);
            for _ in 0..RATE as usize {
                r.tick(0.0);
            }
            assert!(r.fb.iter().all(|f| *f > 0.0 && *f < 1.0), "size {size}: {:?}", r.fb);
            let mut late = 0.0;
            for n in 0..2 * RATE as usize {
                let o = r.tick(if n == 0 { 1.0 } else { 0.0 });
                assert!(o.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "size {size}: {o:?}");
                if n > RATE as usize / 2 {
                    late += o[0] * o[0] + o[1] * o[1];
                }
            }
            late
        };
        let (small, big) = (ring(0.0), ring(ROOM_RAY as f32));
        assert!(big > 10.0 * small, "a hall rings longer: {big} against {small}");
        // the World and Steps sliders at 0 in a cave: the combs ring down to nothing, never to denormals
        let mut r = Reverb::new(RATE);
        (r.want, r.wet) = (1.0, 1.0);
        r.size(0.0, RATE);
        for n in 0..30 * RATE as usize {
            let o = r.tick(if n == 0 { 1.0 } else { 0.0 });
            assert!(o.iter().chain(r.combs.iter().map(|c| &c.1)).all(|s| *s == 0.0 || s.is_normal()), "a denormal at {n}");
        }
        // a new size while it rings: the feedback eases, it does not step
        let mut r = Reverb::new(RATE);
        let before = r.fb;
        r.size(ROOM_RAY as f32, RATE);
        assert_eq!(r.fb, before, "no step");
        for _ in 0..RATE as usize {
            r.tick(0.0);
        }
        assert!(r.fb.iter().zip(before).all(|(f, b)| *f > b), "but it gets there: {:?} {before:?}", r.fb);
    }

    /// ADR 0054: in a cave a sound rings on after its end; in the open, or in the head (the interface), not.
    #[test]
    fn a_cave_rings_on_after_the_sound_and_a_field_does_not() {
        let tail = |wet: f32, name: &str| {
            let (tx, mut m, rows) = mixer();
            let k = row(&rows, name);
            tx.send(Msg::Room { wet, size: 4.0 }).unwrap();
            tx.send(Msg::Play { row: k, take: 0, gain: 1.0, pitch: 1.0, rel: Some([0.0, 0.0, 2.0]), dull: 0.0 }).unwrap();
            let mut b = vec![0.0f32; 2 * 96000];
            m.mix(&mut b);
            let end = m.bank.clips[k as usize][0].data.len() + 100;
            (energy(&b[2 * end..], 0) + energy(&b[2 * end..], 1), energy(&b[..2 * end], 0))
        };
        let (open, head) = tail(0.0, "dig.stone");
        let (cave, cave_head) = tail(1.0, "dig.stone");
        assert_eq!(open, 0.0, "nothing after the sound in the open");
        assert!(cave > 1e-3 * head, "the cave rings on: {cave} against {head}");
        assert!(cave_head < 2.0 * head, "and does not drown the sound: {cave_head} against {head}");
        assert!(tail(1.0, "ui.click").0 < 1e-12, "the interface is in the head, not in the cave");
    }

    /// Bugs 2026-11-11_12-56-46, 12-57-17: thump from two blocks, louder higher, none for a jump's landing (1.25 m).
    #[test]
    fn a_fall_of_two_blocks_thumps_and_a_higher_one_louder() {
        assert_eq!(thump(1.3), None, "a jump's landing is a step");
        let (small, big) = (thump(2.0).expect("two blocks"), thump(8.0).expect("eight"));
        assert!(small.0 >= 0.2 && small.0 <= 0.6 && big.0 > small.0 * 1.5 && big.1 < small.1, "{small:?} {big:?}");
        assert!(thump(500.0).unwrap().0 <= 1.5);
    }

    /// Bug report 2026-11-26_14-44-11: the wind was too strong, and walking made it louder.
    #[test]
    fn the_wind_is_soft_and_walking_does_not_raise_it() {
        let stand = wind(30.0, 0.0, 1.6);
        assert!(stand < 0.1, "{stand}");
        let sprint = engine::phys::WALK * engine::phys::SPRINT;
        assert_eq!(wind(30.0, engine::phys::WALK, 1.6), stand);
        assert_eq!(wind(30.0, sprint, 1.6), stand);
        let (fast, storm) = (wind(30.0, 40.0, 1.6), wind(30.0, 0.0, 20.0));
        assert!(fast > 2.0 * stand && fast < 0.4 && storm > 3.0 * stand, "a long fall or fast flight and a storm are still heard: {fast} {storm}");
        assert!(wind(4000.0, 4000.0, 100.0) <= 1.0);
    }

    /// The developer, 2026-12-09: the recorded wind is intense, so only high wind plays it; a breeze the rest.
    #[test]
    fn a_breeze_most_of_the_time_the_recorded_wind_only_when_it_blows_hard() {
        for level in [0.0, wind(30.0, 0.0, 1.6), wind(30.0, 40.0, 1.6), 0.3] {
            assert_eq!(wind_mix(level), (level, 0.0), "standing, walking, a fast flight: the breeze alone at {level}");
        }
        let storm = wind(30.0, 0.0, 30.0);
        assert_eq!(wind_mix(storm), (0.0, storm), "a storm: the recording alone");
        let (b, g) = wind_mix(0.45);
        assert!(b > 0.0 && g > 0.0 && ((b * b + g * g).sqrt() - 0.45).abs() < 1e-4, "between, both by equal power: {b} {g}");
    }

    /// The developer, 2026-12-09: the weather sounds were mostly too loud. Calm and a light breeze are barely
    /// there, a storm is loud; light rain a whisper, a cloudburst full.
    #[test]
    fn calm_and_a_breeze_are_barely_heard_and_a_storm_is_loud() {
        let (calm, light, storm) = (wind(0.0, 0.0, 0.0), wind(0.0, 0.0, 4.0), wind(0.0, 0.0, 25.0));
        assert!(calm < 0.02 && light < 0.05 && storm > 0.6, "{calm} {light} {storm}");
        assert!(rain_level(0.5) < 0.1 && rain_level(3.0) < 0.35 && rain_level(30.0) > 0.9, "{} {} {}", rain_level(0.5), rain_level(3.0), rain_level(30.0));
        assert_eq!(rain_level(0.0), 0.0);
    }

    /// Bug report 2026-11-26_14-48-01: a splash by how fast the feet hit the water.
    #[test]
    fn falling_into_water_splashes_louder_the_faster() {
        assert_eq!(splash(1.0), None, "walking down into a pond is no splash");
        let (hop, dive) = (splash(4.5).expect("a jump"), splash(15.0).expect("a high fall"));
        assert!(hop.0 > 0.25 && dive.0 > 1.8 * hop.0 && dive.1 < hop.1, "{hop:?} {dive:?}");
        let top = splash(170.0).unwrap();
        assert!(top.0 <= 1.5 && top.1 >= 0.7, "{top:?}");
    }

    /// And wading: water over the feet, not over the chest (heights over the feet, metres).
    #[test]
    fn wading_is_shallow_water_only() {
        let depth = |d: f64| move |h: f64| h < d;
        assert!(!wading(depth(0.0)), "dry");
        assert!(wading(depth(0.2)) && wading(depth(0.9)), "ankle to waist");
        assert!(!wading(depth(1.8)), "under water the ground's own step, dulled");
    }

    /// Bug report 2026-11-26_14-46-24: plants rustle and snap, and wading has its own step.
    #[test]
    fn plants_and_water_have_their_sounds() {
        let rows = rows();
        for name in ["dig.plant", "place.plant", "step.plant", "step.water", "splash"] {
            assert!(rows.iter().any(|r| r.name == name), "{name}");
        }
        for name in ["shrub", "oak leaves", "spruce leaves"] {
            let id = BLOCKS.id(name);
            assert_eq!(BLOCKS.get(id).unwrap().sound, "plant", "{name}");
        }
    }

    /// The takes the game ships with, each as loud as an ear finds it, dB (`loud`): the recordings beside `data/sounds.toml`.
    fn shipped() -> Vec<(Row, usize, Vec<f32>)> {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/sounds"));
        let dir = if dir.is_dir() { dir.to_path_buf() } else { Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../data/sounds")).to_path_buf() };
        let mut errors = Vec::new();
        let all: Vec<_> = rows().into_iter().map(|r| (takes_files(Some(&dir), &r.name), r)).filter(|(f, _)| !f.is_empty()).map(|(f, r)| {
            let clips = recorded(&f, &r, &mut errors);
            (r, f.len(), clips.iter().map(|c| 10.0 * loud(c).log10()).collect())
        }).collect();
        assert!(errors.is_empty() && all.len() > 50, "{errors:?}, {} recorded rows", all.len());
        all
    }

    /// 2026-12-25: half of the eight splashes and hammer blows were never heard (their rows say four takes), and a walk on
    /// planks, four takes in a row of eight, played one twice running.
    #[test]
    fn every_recorded_take_is_heard_and_none_twice_running() {
        for (r, files, _) in shipped() {
            let (n, mut seed, mut last) = (heard_takes(&r, files), 77u32, u8::MAX);
            let mut met = std::collections::BTreeSet::new();
            for _ in 0..400 {
                let t = next_take(&mut seed, n, last);
                assert!((t as usize) < files, "{}: take {t} of {files}", r.name);
                assert!(files == 1 || t != last, "{}: take {t} twice running", r.name);
                met.insert(t);
                last = t;
            }
            assert_eq!(met.len(), files, "{}: takes never heard", r.name);
        }
    }

    /// 2026-12-25: a walk through plants had one footstep in eight 8 dB over another, and splashes were 10 apart.
    #[test]
    fn a_rows_takes_are_about_as_loud() {
        for (r, _, l) in shipped().iter().filter(|(r, ..)| r.loops == 0.0) {
            let apart = l.iter().fold(f32::MIN, |m, x| m.max(*x)) - l.iter().fold(f32::MAX, |m, x| m.min(*x));
            assert!(apart <= 2.0 * EVEN_DB + 0.1, "{}: its takes are {apart:.1} dB apart", r.name);
        }
    }

    /// Bug report 2026-11-11_12-56-13 (fatigue): a row never plays the same take twice running.
    #[test]
    fn no_take_twice_running() {
        let (mut seed, mut last) = (77u32, 0u8);
        for _ in 0..500 {
            let t = next_take(&mut seed, 4, last);
            assert!(t < 4 && t != last);
            last = t;
        }
        assert_eq!(next_take(&mut seed, 1, 0), 0, "one take is all there is");
        // (xorshift's fixed point of all ones gives the largest number `rand` can: still a take there is)
        assert!(next_take(&mut 0xFFFF_FFFFu32.clone(), 4, 0) < 4 && next_take(&mut 0xFFFF_FF00u32.clone(), 2, 0) == 1);
    }

    /// A piece of music keeps its two sides apart, and goes in seconds when it is told to, not at once and not never.
    #[test]
    fn music_has_two_sides_and_fades_away() {
        let (tx, mut m, _) = mixer();
        let side = |x: f32| -> Arc<[f32]> { vec![x; 24000 * 20].into() };
        tx.send(Msg::Clip { clip: Clip { data: side(0.2), rate: music::RATE, right: Some(side(-0.1)) }, reach: 1.0, near: 4.0, bus: Bus::Music, gain: 0.6, rel: None, dull: 0.0 }).unwrap();
        let mut b = vec![0.0; 2 * 48000];
        m.mix(&mut b);
        let (l, r) = (b[2 * 40000], b[2 * 40000 + 1]);
        assert!(l > 0.05 && r < -0.025 && (l / r + 2.0).abs() < 0.05, "left {l}, right {r}");
        tx.send(Msg::MusicOff).unwrap();
        m.mix(&mut b);
        assert!(b[2 * 24000] > 0.5 * l, "still there half a second on: {}", b[2 * 24000]);
        for _ in 0..14 {
            m.mix(&mut b);
        }
        assert!(m.voices.is_empty() && b.iter().all(|s| s.abs() < 1e-3), "gone after some fifteen seconds");
    }

    /// Bugs 2026-11-11_12-55-41: the title plays music, not wind. In a loop, a decaying layer is a note.
    #[test]
    fn a_note_in_a_loop_rings_round_its_end() {
        let rows = parse("[[sound]]\nname='x'\nbus='music'\nloop=2.0\nlayer=[{wave='sine',freq=[220,220],delay=1.8,attack=0.1,decay=1.0}]").unwrap();
        let a = render(&rows[0], 0);
        assert_eq!(a.len(), 2 * RATE as usize);
        let e = |from: usize, to: usize| a[from..to].iter().map(|s| s * s).sum::<f32>();
        assert!(e(0, 4800) > 10.0, "the note's tail is at the start: {}", e(0, 4800));
        assert!(e(48000, 72000) < 1e-3, "and silence before it starts: {}", e(48000, 72000));
        // (the review: rows that would have broken the making of a loop are refused)
        for bad in ["loop=4.0\nlayer=[{wave='sine',freq=[200,200],delay=1}]", "loop=0.00001\nlayer=[{wave='sine',freq=[200,200],attack=0.000001,decay=0.000001}]"] {
            assert!(parse(&format!("[[sound]]\nname='x'\nbus='music'\n{bad}")).is_err(), "{bad}");
        }
        let all = super::rows_for_tests();
        let m = all.iter().find(|r| r.name == "music.menu").expect("the title's music");
        assert!(m.bus == Bus::Music && m.loops >= 20.0);
    }

    /// A row held at nothing takes no voice, and one that has faded away gives its voice back.
    #[test]
    fn a_silent_held_row_takes_no_voice() {
        let (tx, mut m, rows) = mixer();
        let k = row(&rows, "wind");
        let mut b = vec![0.0f32; 2 * 48000];
        tx.send(Msg::Hold { row: k, gain: 0.0, dull: 0.0, side: 0.0 }).unwrap();
        m.mix(&mut b);
        assert!(m.voices.is_empty());
        tx.send(Msg::Hold { row: k, gain: 1.0, dull: 0.0, side: 0.0 }).unwrap();
        m.mix(&mut b);
        tx.send(Msg::Hold { row: k, gain: 0.0, dull: 0.0, side: 0.0 }).unwrap();
        m.mix(&mut b);
        m.mix(&mut b);
        assert!(m.voices.is_empty(), "faded away and gone");
    }

    #[test]
    fn a_held_row_goes_round_and_fades() {
        let (tx, mut m, rows) = mixer();
        let k = row(&rows, "wind");
        tx.send(Msg::Hold { row: k, gain: 1.0, dull: 0.0, side: 0.0 }).unwrap();
        let mut b = vec![0.0f32; 2 * 48000];
        for _ in 0..12 {
            m.mix(&mut b);
            assert!(energy(&b, 0) > 1.0, "still blowing");
        }
        tx.send(Msg::Hold { row: k, gain: 0.7, dull: 0.0, side: 0.0 }).unwrap();
        m.mix(&mut b);
        assert_eq!(m.voices.len(), 1, "one voice, however often it is told");
        tx.send(Msg::Hold { row: k, gain: 0.0, dull: 0.0, side: 0.0 }).unwrap();
        m.mix(&mut b);
        assert!(b[2 * 47000..].iter().all(|s| s.abs() < 1e-3), "faded out");
    }

    /// A machine at the right is heard at the right, and one the head turns away from goes over to the other ear without a click.
    #[test]
    fn a_held_row_is_heard_from_its_side() {
        let (tx, mut m, rows) = mixer();
        let k = row(&rows, "dynamo.hum");
        let mut b = vec![0.0f32; 2 * 24000];
        let mut hear = |side: f32| {
            tx.send(Msg::Hold { row: k, gain: 1.0, dull: 0.0, side }).unwrap();
            m.mix(&mut b);
            m.mix(&mut b);
            (energy(&b, 0), energy(&b, 1), m.voices.len())
        };
        let (l, r, _) = hear(0.0);
        assert!((l / r - 1.0).abs() < 0.01, "in the middle: {l} {r}");
        let (l, r, _) = hear(0.8);
        assert!(r > 20.0 * l, "at the right: {l} {r}");
        let (l, r, n) = hear(-0.8);
        assert!(l > 20.0 * r && n == 1, "at the left: {l} {r}, {n} voices");
        tx.send(Msg::Hold { row: k, gain: 0.0, dull: 0.0, side: 0.0 }).unwrap();
        m.mix(&mut b[..2 * 480]);
        assert!(m.voices[0].toward == ears(-0.8), "it fades where it is");
        // what the game sends: the way to it against where the ears are
        let (tx, rx) = mpsc::channel();
        let mut a = Audio { tx, open: true, ..Audio::new() };
        a.ear = [DVec3::ZERO, DVec3::Z, DVec3::Y, DVec3::X];
        for (way, want) in [(DVec3::NEG_X, (0.5, 0.0)), (DVec3::Z, (0.0, 1.0)), (DVec3::NEG_Z, (0.0, -1.0))] {
            a.hold_from("wind", 1.0, way);
            let sent = rx.try_iter().find_map(|m| if let Msg::Hold { dull, side, .. } = m { Some((dull, side)) } else { None });
            assert_eq!(sent, Some(want), "from {way}: how dull, how far right");
        }
    }

    #[test]
    fn a_recording_replaces_the_row_of_its_name() {
        let dir = std::env::temp_dir().join(format!("technoape-sounds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let spec = hound::WavSpec { channels: 2, sample_rate: 22050, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(dir.join("ui.click.wav"), spec).unwrap();
        for i in 0..2204 {
            w.write_sample(if i % 2 == 0 { 16384i16 } else { 0 }).unwrap();
        }
        w.finalize().unwrap();
        let rows = rows();
        let bank = Bank::load(rows.clone(), Some(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
        let k = row(&rows, "ui.click") as usize;
        let c = &bank.clips[k][0];
        // two channels become one (their mean), at the file's own rate, times the row's gain
        assert_eq!((bank.clips[k].len(), c.data.len(), c.rate), (1, 1102, 22050.0));
        assert!((c.data[0] - 0.25 * rows[k].gain).abs() < 1e-4);
        assert_eq!(bank.clips[k + 1].len(), rows[k + 1].variants as usize, "the others are still made in code");
    }

    /// Without its recordings a row falls back on `variants` takes made in code: as many as it has recordings.
    #[test]
    fn every_call_of_the_deer_and_the_hare_is_heard() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/sounds");
        let rows = rows();
        for name in ["deer.call", "hare.squeak"] {
            let files = takes_files(Some(&dir), name).len();
            assert_eq!((files, rows[row(&rows, name) as usize].variants), (5, 5), "{name}: recordings, variants");
        }
    }

    #[test]
    fn space_carries_only_what_you_touch() {
        let mut a = Audio::new();
        let at = Some(DVec3::new(0.0, 0.0, 3.0));
        assert!(a.play("dig.stone", at, 1.0, 1.0, false));
        assert!(!a.play("dig.stone", Some(DVec3::Z * 900.0), 1.0, 1.0, false), "too far to hear");
        a.carry = 0.0;
        assert!(!a.play("dig.stone", at, 1.0, 1.0, false), "no air, no sound");
        assert!(a.play("dig.stone", at, 1.0, 1.0, true), "but your own digging, through the suit");
        assert!(a.play("ui.click", None, 1.0, 1.0, false), "and the interface");
        // what the mixer is told: half as loud and fully dull, and a place to the head's right is +x
        let (tx, rx) = mpsc::channel();
        a.tx = tx;
        a.ear = [DVec3::ZERO, DVec3::NEG_Z, DVec3::Y, DVec3::X];
        a.play("dig.stone", Some(DVec3::new(1.0, 2.0, -3.0)), 1.0, 1.0, true);
        match rx.try_recv() {
            // (each play is up to 15% louder or softer)
            Ok(Msg::Play { gain, dull, rel, .. }) => assert!((0.42..0.58).contains(&gain) && (dull, rel) == (1.0, Some([3.0, 2.0, 1.0])), "{gain} {dull} {rel:?}"),
            _ => panic!("no message"),
        }
        assert_eq!(a.played["dig.stone"], 3);
        assert!(a.json().contains("\"dig.stone\":3"));
    }

    /// ADR 0048: a small row made from a base, with a chain and a spread.
    const MINI: &str = "
[[sound]]
name = 'b'
bus = 'world'
variants = 3
layer = [{ wave = 'sine', freq = [440, 440], decay = 0.3 }]

[[sound]]
name = 'x'
bus = 'world'
variants = 4
from = [{ base = 'b' }, { base = 'b', gain = 0.5, delay = 0.1 }]
chain = [{ pitch = 2 }, { lowpass = 2000 }, { echo = 0.1, feedback = 0.3, mix = 0.4 }]
spread = { pitch = 1.0, echo = { mix = 0.2 } }
";

    #[test]
    fn a_row_is_made_from_bases_and_a_chain_and_its_takes_differ() {
        let rows = parse(MINI).unwrap();
        let bank = Bank::load(rows.clone(), None);
        let takes: Vec<&[f32]> = bank.clips[1].iter().map(|c| &c.data[..]).collect();
        assert_eq!(takes.len(), 4);
        for i in 0..4 {
            for j in i + 1..4 {
                assert!(takes[i] != takes[j], "takes {i} and {j} are the same");
            }
            assert!(takes[i].iter().all(|s| s.abs() <= 1.0) && takes[i].iter().any(|s| s.abs() > 0.5), "never past its gain, and not quiet");
        }
        // a rebuild makes the same takes, and so does the Studio's render
        assert!(Bank::load(rows.clone(), None).clips[1].iter().zip(&takes).all(|(c, t)| &c.data[..] == *t));
        let studio = render_row(&bank, &rows[1], None).unwrap();
        assert!(studio.iter().zip(&takes).all(|(a, b)| &a[..] == *b));
    }

    /// `MINI` with its pitch in the middle of the chain: a spread step (pitch) before another (echo).
    fn mini_pitch_between() -> String {
        MINI.replace("chain = [{ pitch = 2 }, { lowpass = 2000 },", "chain = [{ lowpass = 2000 }, { pitch = 2 },")
    }

    #[test]
    fn a_step_switched_off_in_the_studio_is_the_row_without_it() {
        // the pitch in the middle off: the echo after it draws the numbers it draws without the pitch
        let rows = parse(&mini_pitch_between()).unwrap();
        let bank = Bank::load(rows.clone(), None);
        let off = render_row(&bank, &rows[1], Some(1)).unwrap();
        let mut without = rows[1].clone();
        without.chain.remove(1);
        assert_eq!(off, render_row(&bank, &without, None).unwrap());
        assert!(off[0] != render_row(&bank, &rows[1], None).unwrap()[0]);
    }

    #[test]
    fn a_step_written_off_is_the_row_without_it() {
        // the pitch in the middle off, its spread kept for when it is on again: the game's takes are the
        // row's without it, and the Studio's render with that step skipped the same
        let text = mini_pitch_between();
        let off = parse(&text.replace("{ pitch = 2 }", "{ on = false, pitch = 2 }")).unwrap();
        let without = parse(&text.replace(", { pitch = 2 }", "").replace("pitch = 1.0, ", "")).unwrap();
        let (a, b) = (Bank::load(off.clone(), None), Bank::load(without, None));
        assert!(a.clips[1].iter().zip(&b.clips[1]).all(|(x, y)| x.data[..] == y.data[..]));
        assert_eq!(off[1].chain.len(), 2);
        let on = parse(&text).unwrap();
        let studio = render_row(&a, &on[1], Some(1)).unwrap();
        assert!(studio.iter().zip(&a.clips[1]).all(|(s, c)| s[..] == c.data[..]), "the Studio's skipped step and the game's off step draw different numbers");
        assert!(parse(&MINI.replace("{ echo = 0.1,", "{ on = 1, echo = 0.1,")).unwrap_err().contains("on = false"));
        // a loop whose one fade is off is a loop without it, not refused
        let lp = "[[sound]]\nname = 'a'\nbus = 'world'\nloop = 2.0\nlayer = [{ wave = 'sine', freq = [440, 440] }]\nchain = [{ on = false, fade = 0.1 }]\n";
        assert_eq!(parse(lp).unwrap()[0].chain.len(), 0);
    }

    #[test]
    fn a_base_loop_and_bad_rows_are_refused_by_name() {
        let row = |name: &str, extra: &str| format!("[[sound]]\nname = '{name}'\nbus = 'world'\n{extra}\n");
        let lay = "layer = [{ wave = 'sine', freq = [440, 440], decay = 0.1 }]";
        let cases = [
            (row("a", "from = [{ base = 'b' }]") + &row("b", "from = [{ base = 'c' }]") + &row("c", "from = [{ base = 'a' }]"), "made from itself (through 'b', 'c', 'a')"),
            (row("a", "from = [{ base = 'a' }]"), "made from itself"),
            (row("a", &format!("{lay}\nfrom = [{{ base = 'x' }}]")), "not both"),
            (row("a", &format!("{lay}\nchain = [{{ lowpas = 100 }}]")), "chain step"),
            (row("a", &format!("{lay}\nchain = [{{ lowpass = 100, mix = 1 }}]")), "no number 'mix'"),
            (row("a", &format!("{lay}\nchain = [{{ lowpass = 100 }}]\nspread = {{ pitch = 1 }}")), "a spread on a step"),
            (row("a", "loop = 2.0\nlayer = [{ wave = 'sine', freq = [440, 440] }]\nchain = [{ fade = 0.1 }]"), "trim or fade"),
        ];
        for (t, why) in cases {
            let e = parse(&t).unwrap_err();
            assert!(e.contains("sound 'a'") && e.contains(why), "{e}");
        }
        assert!(parse(&format!("{}{}", row("a", lay), row("z", "from = [{ base = 'a' }]\nchain = [{ reverse = true }]"))).is_ok());
    }

    #[test]
    fn a_base_may_be_a_recording_and_a_missing_one_is_named() {
        let dir = std::env::temp_dir().join(format!("technoape-bases-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("base")).unwrap();
        let spec = hound::WavSpec { channels: 1, sample_rate: 24000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(dir.join("base/knock.wav"), spec).unwrap();
        for i in 0..2400 {
            w.write_sample(((1.0 - i as f32 / 2400.0) * 16000.0) as i16).unwrap();
        }
        w.finalize().unwrap();
        let rows = parse("[[sound]]\nname = 'k'\nbus = 'world'\ngain = 0.5\nfrom = [{ base = 'knock' }]").unwrap();
        let (bank, errors) = Bank::build(rows.clone(), Some(&dir), None);
        // the Studio hears a row's own recording, at the edited gain, as the game plays it
        std::fs::copy(dir.join("base/knock.wav"), dir.join("k.wav")).unwrap();
        let mut louder = rows[0].clone();
        louder.gain = 1.0;
        let heard = render_row(&bank, &louder, None).unwrap();
        assert!((heard[0].len() as i32 - 4800).abs() <= 2 && (heard[0][0] - 16000.0 / 32768.0).abs() < 1e-3, "{} {}", heard[0].len(), heard[0][0]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        let c = &bank.clips[0][0];
        // at the game's rate (twice the file's), set to the row's gain
        assert!((c.data.len() as i32 - 4800).abs() <= 2 && (c.data[0] - 0.5).abs() < 1e-3, "{} {}", c.data.len(), c.data[0]);
        let (_, errors) = Bank::build(rows, None, None);
        assert!(errors.len() == 1 && errors[0].contains("sound 'k': no base 'knock'"), "{errors:?}");
    }

    #[test]
    fn a_hush_stops_an_audition_at_once() {
        let (tx, mut m, _) = mixer();
        tx.send(Msg::Clip { clip: Clip { data: vec![0.5f32; RATE as usize * 8].into(), rate: RATE, right: None }, reach: 24.0, near: 4.0, bus: Bus::World, gain: 1.0, rel: None, dull: 0.0 }).unwrap();
        let mut b = vec![0.0f32; 960];
        m.mix(&mut b);
        assert!(energy(&b, 0) > 0.01);
        tx.send(Msg::Hush).unwrap();
        for _ in 0..40 {
            m.mix(&mut b);
        }
        assert!(m.voices.is_empty(), "gone within 0.4 s, not at the clip's end");
    }

    #[test]
    fn a_reload_makes_only_what_changed_and_refuses_a_bad_file() {
        let dir = std::env::temp_dir().join(format!("technoape-reload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let toml = dir.join("sounds.toml");
        let bank = Bank::load(parse(MINI).unwrap(), Some(&dir));
        std::fs::write(&toml, MINI.replace("lowpass = 2000", "lowpass = 3000")).unwrap();
        let seen = stamps(&toml, &dir);
        let new = reload(&bank, &toml, &dir).unwrap();
        assert!(Arc::ptr_eq(&new.clips[0][0].data, &bank.clips[0][0].data), "the base did not change: kept");
        assert!(!Arc::ptr_eq(&new.clips[1][0].data, &bank.clips[1][0].data) && new.clips[1][0].data != bank.clips[1][0].data, "the changed row made again");
        std::fs::write(&toml, MINI.replace("lowpass = 2000", "lowpas = 2000")).unwrap();
        assert!(stamps(&toml, &dir) != seen, "a save is seen");
        let e = reload(&new, &toml, &dir).err().unwrap();
        assert!(e.contains("sound 'x'"), "{e}");
        std::fs::write(&toml, &MINI[..MINI.find("[[sound]]\nname = 'x'").unwrap()]).unwrap();
        let e = reload(&new, &toml, &dir).err().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(e.contains("sound 'x': gone"), "{e}");
    }

    #[test]
    fn a_reload_swaps_a_held_row_without_a_gap() {
        let (tx, mut m, mut rows) = mixer();
        let (wind, dig) = (row(&rows, "wind") as usize, row(&rows, "dig.stone"));
        tx.send(Msg::Hold { row: wind as u16, gain: 1.0, dull: 0.0, side: 0.0 }).unwrap();
        let mut out = Vec::new();
        let mut b = vec![0.0f32; 960];
        for _ in 0..200 {
            m.mix(&mut b);
            out.extend_from_slice(&b);
        }
        // (another wind: softer, and a sound of its own, so a jump to it would click)
        rows[wind].gain *= 0.5;
        rows[wind].layer[0].gain *= 0.3; // (the wind is layers since 2026-12-06)
        let (new, errors) = Bank::build(rows, None, Some(&m.bank));
        assert!(errors.is_empty() && Arc::ptr_eq(&new.clips[dig as usize][0].data, &m.bank.clips[dig as usize][0].data));
        // (a quiet one-shot under it, which plays on through the swap)
        tx.send(Msg::Play { row: dig, take: 0, gain: 0.02, pitch: 1.0, rel: None, dull: 0.0 }).unwrap();
        m.mix(&mut b);
        out.extend_from_slice(&b);
        assert_eq!(m.voices.len(), 2);
        let new = Arc::new(new);
        tx.send(Msg::Bank(new.clone())).unwrap();
        let at = out.len();
        for _ in 0..200 {
            m.mix(&mut b);
            assert!(energy(&b, 0) > 0.01, "no gap");
            out.extend_from_slice(&b);
        }
        let jump = |s: &[f32]| s.chunks(2).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0f32, f32::max);
        assert!(jump(&out[at - 960..at + 9600]) <= 1.5 * jump(&out[..at - 960]), "no click: {} against {}", jump(&out[at - 960..at + 9600]), jump(&out[..at - 960]));
        assert_eq!(m.voices.len(), 1, "the old take faded out, the one-shot played out");
        assert!(m.voices[0].held == Some(wind as u16) && Arc::ptr_eq(&m.voices[0].clip.data, &new.clips[wind][0].data));
        assert!(energy(&b, 0) < 0.6 * energy(&out[at - 1920..at - 960], 0), "and it is the new, softer wind");
    }

    #[test]
    fn the_rows_start_from_the_file_on_disk() {
        let dir = std::env::temp_dir().join(format!("technoape-start-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let toml = dir.join("sounds.toml");
        std::fs::write(&toml, MINI).unwrap();
        let (on_disk, e) = start_rows(&toml);
        assert!(e.is_none() && on_disk.iter().map(|r| &r.name).eq(parse(MINI).unwrap().iter().map(|r| &r.name)), "the file as it is now");
        std::fs::write(&toml, MINI.replace("lowpass = 2000", "lowpas = 2000")).unwrap();
        let (bad, e) = start_rows(&toml);
        assert!(bad.len() == rows().len() && e.is_some_and(|e| e.contains("sounds.toml")), "a bad file: named, the compiled-in rows");
        std::fs::remove_dir_all(&dir).unwrap();
        let (gone, e) = start_rows(&toml);
        assert!(gone.len() == rows().len() && e.is_none(), "no file: the compiled-in rows, quietly");
    }

    #[test]
    fn a_reload_reaches_the_mixer_with_nothing_held() {
        let (tx, rx) = mpsc::channel();
        let mut a = Audio::new();
        a.tx = tx;
        *a.fresh.lock().unwrap() = Some(test_bank());
        assert!(a.play("ui.click", None, 1.0, 1.0, false));
        let got: Vec<Msg> = rx.try_iter().collect();
        assert!(matches!(got[..], [Msg::Bank(_), Msg::Play { .. }]), "the new bank first, then the play");
    }

    #[test]
    fn a_missing_row_is_named_once_and_skipped() {
        let mut a = Audio::new();
        assert!(!a.play("no.such.sound", None, 1.0, 1.0, false));
        assert!(!a.play("no.such.sound", None, 1.0, 1.0, false));
        assert_eq!(a.missing.len(), 1);
    }

    #[test]
    fn the_studio_auditions_samples_at_a_distance() {
        let (tx, rx) = mpsc::channel();
        let mut m = Mixer::new(rx, test_bank(), RATE, Arc::default());
        let mut a = Audio::new();
        a.tx = tx;
        let clip: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.05).sin()).collect();
        let mut hear = |d: f32| {
            a.audition(&clip, None, d, 0.0);
            let mut b = vec![0.0f32; 2 * 9600];
            m.mix(&mut b);
            energy(&b, 0)
        };
        let (near, far, gone) = (hear(0.0), hear(10.0), hear(30.0));
        assert!(near > 4.0 * far && far > 0.0 && gone == 0.0, "{near} {far} {gone}");
    }
}
