//! The background music (the developer, 2026-11-28: "some simple background music to break up silence"): now and
//! then a calm piece of about a minute, made here from a seed (no recording, nothing copied), then minutes of quiet,
//! as ambient survival games do. A piece is soft pad chords, a low sine under each, and a sparse bell-like tune over
//! them, all on one pentatonic scale so nothing clashes, with an echo and a slow fade in and out. It plays on the
//! music bus: the Music slider on the Sound page sets it.

use super::RATE;

/// Seconds of quiet before the first piece, and between one piece's start and the next (`Schedule`): a piece is at
/// most `LONGEST` s, so the quiet between is about 3 to 7 minutes.
pub const FIRST: (f64, f64) = (60.0, 150.0);
pub const LONGEST: f64 = 77.0;
pub const GAP: (f64, f64) = (LONGEST + 180.0, LONGEST + 420.0);
/// The pieces' level on the music bus (its slider over it; the title's `music.menu` plays at 0.35).
pub const GAIN: f32 = 0.6;

/// xorshift32: the pieces need only to differ, not to be good random numbers.
struct Rng(u32);
impl Rng {
    fn new(seed: u32) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9) | 1)
    }
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    fn unit(&mut self) -> f64 {
        self.next() as f64 / u32::MAX as f64
    }
    fn within(&mut self, (a, b): (f64, f64)) -> f64 {
        a + (b - a) * self.unit()
    }
}

/// When the next piece is due, in seconds of the session.
pub struct Schedule {
    pub next: f64,
    rng: Rng,
}

impl Schedule {
    pub fn new(seed: u32) -> Schedule {
        let mut rng = Rng::new(seed);
        Schedule { next: rng.within(FIRST), rng }
    }
    /// At `t` s: the seed of a piece to start now, the next one put a gap on; None while it is quiet.
    pub fn tick(&mut self, t: f64) -> Option<u32> {
        if t < self.next {
            return None;
        }
        self.next = t + self.rng.within(GAP);
        Some(self.rng.next())
    }
}

/// A note: when it starts and how long it sounds (s), its pitch (MIDI), how loud, and its voice.
struct Note {
    at: f64,
    len: f64,
    midi: f64,
    amp: f32,
    kind: Kind,
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Slow in and out, two sines a hair apart: a soft pad.
    Pad,
    /// A sine struck and dying away.
    Bass,
    /// A sine with an octave over it that fades faster: a soft bell or electric piano.
    Bell,
}

/// The piece of `seed`, mono samples at `RATE`, peaking at 0.5: 16 bars of 54 to 68 beats a minute (about 56 to 71 s)
/// and a few seconds of its echo dying away.
pub fn piece(seed: u32) -> Vec<f32> {
    let mut r = Rng::new(seed);
    let beat = 60.0 / r.within((54.0, 68.0));
    let bar = 4.0 * beat;
    let bars = 16;
    // a key from C3 to A3, a major or a minor pentatonic
    let root = 48.0 + [0.0, 2.0, 3.0, 5.0, 7.0, 9.0][r.next() as usize % 6];
    let scale: [f64; 5] = if r.next().is_multiple_of(2) { [0.0, 2.0, 4.0, 7.0, 9.0] } else { [0.0, 3.0, 5.0, 7.0, 10.0] };
    let pitch = |k: i32| root + 12.0 * k.div_euclid(5) as f64 + scale[k.rem_euclid(5) as usize];
    // four bars' chords by the scale's steps, played four times (the last time back home)
    let chords = [[0, 3, 1, 4], [0, 2, 3, 0], [0, 4, 3, 2], [0, 1, 3, 4]][r.next() as usize % 4];
    let mut notes = Vec::new();
    let mut tune = 7 + (r.next() % 3) as i32;
    for b in 0..bars {
        let c = if b == bars - 1 { 0 } else { chords[b % 4] };
        let t = b as f64 * bar;
        // the pad: the chord's three stacked steps an octave up; the bass under it
        for (k, amp) in [(c + 5, 0.09), (c + 7, 0.07), (c + 9, 0.06)] {
            notes.push(Note { at: t, len: bar + 0.5, midi: pitch(k), amp, kind: Kind::Pad });
        }
        notes.push(Note { at: t, len: bar, midi: pitch(c), amp: 0.16, kind: Kind::Bass });
        // the tune: not in the first two bars nor the last, sparser at the end of each four (a phrase breathes)
        if (2..bars - 1).contains(&b) {
            let chance = if b % 4 == 3 { 0.2 } else { 0.5 };
            for q in 0..8 {
                // on the beat more than off it, a chord's note on the bar's first beat
                let p = if q % 2 == 0 { chance } else { chance * 0.35 };
                if r.unit() >= p {
                    continue;
                }
                tune = if q == 0 { c + 10 + [0, 2][r.next() as usize % 2] } else { (tune + [-2, -1, -1, 1, 1, 2][r.next() as usize % 6]).clamp(8, 16) };
                notes.push(Note { at: t + q as f64 * beat / 2.0, len: 3.0, midi: pitch(tune), amp: 0.11, kind: Kind::Bell });
            }
        }
    }
    let n = ((bars as f64 * bar + 5.0) * RATE as f64) as usize;
    let mut out = vec![0f32; n];
    for x in &notes {
        sound(&mut out, x);
    }
    // an echo a dotted eighth after, fed back, and a warm one-pole low-pass
    let lag = (0.75 * beat * RATE as f64) as usize;
    for i in lag..n {
        out[i] += 0.35 * out[i - lag];
    }
    let a = 1.0 - (-std::f32::consts::TAU * 3000.0 / RATE).exp();
    let mut z = 0.0;
    for s in &mut out {
        z += a * (*s - z);
        *s = z;
    }
    // in over 3 s, out over the last 6
    let (fade_in, fade_out) = (3.0 * RATE, 6.0 * RATE);
    for (i, s) in out.iter_mut().enumerate() {
        *s *= (i as f32 / fade_in).min(1.0) * ((n - i) as f32 / fade_out).min(1.0);
    }
    let peak = out.iter().fold(0f32, |m, s| m.max(s.abs())).max(1e-6);
    out.iter_mut().for_each(|s| *s *= 0.5 / peak);
    out
}

/// Adds note `x` into `out`.
fn sound(out: &mut [f32], x: &Note) {
    let f = 440.0 * 2f64.powf((x.midi - 69.0) / 12.0);
    let tail = if x.kind == Kind::Pad { 2.5 } else { 0.0 };
    let (from, len) = ((x.at * RATE as f64) as usize, ((x.len + tail) * RATE as f64) as usize);
    let w = std::f64::consts::TAU * f / RATE as f64;
    for i in 0..len.min(out.len().saturating_sub(from)) {
        let t = i as f64 / RATE as f64;
        let ph = w * i as f64;
        let s = match x.kind {
            Kind::Pad => {
                // in over 1.8 s, held, out over `tail` after its length
                let env = (t / 1.8).min(1.0) * (1.0 - (t - x.len).max(0.0) / tail);
                env * (ph.sin() + 0.8 * (ph * 1.0015).sin() + 0.12 * (2.0 * ph).sin())
            }
            Kind::Bass => (t / 0.04).min(1.0) * (-t / 2.2).exp() * ph.sin(),
            Kind::Bell => {
                let env = (t / 0.008).min(1.0) * (-t / 1.1).exp();
                env * (ph.sin() + 0.35 * env * (2.0 * ph).sin() + 0.08 * env * env * (3.0 * ph).sin())
            }
        };
        out[from + i] += x.amp * s as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A piece is a minute or so, never silent, never louder than its peak, fades in and out, and is its seed's alone.
    #[test]
    fn a_piece_is_a_quiet_minute_that_fades_in_and_out() {
        let t0 = std::time::Instant::now();
        let p = piece(7);
        eprintln!("piece(7): {:.1} s of music made in {} ms", p.len() as f32 / RATE, t0.elapsed().as_millis());
        let secs = p.len() as f64 / RATE as f64;
        assert!((55.0..=LONGEST).contains(&secs), "{secs} s");
        let peak = p.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!((0.49..=0.5).contains(&peak), "peak {peak}");
        let rms = |s: &[f32]| (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt();
        let r = RATE as usize;
        assert!(rms(&p[10 * r..20 * r]) > 0.05, "it plays");
        assert!(p[0].abs() < 1e-3 && p[p.len() - 1].abs() < 1e-3, "it starts and ends in silence");
        assert!(rms(&p[..r / 4]) < rms(&p[10 * r..11 * r]), "it fades in");
        assert_eq!(p, piece(7), "the same seed, the same piece");
        assert_ne!(p[..r * 10], piece(8)[..r * 10], "another seed, another piece");
    }

    /// The first piece comes after a minute or two, then one now and then, with minutes of quiet between.
    #[test]
    fn pieces_come_now_and_then_with_minutes_of_quiet_between() {
        let mut s = Schedule::new(3);
        let starts: Vec<f64> = (0..36000).filter_map(|k| s.tick(k as f64 * 0.5).map(|_| k as f64 * 0.5)).collect();
        assert!((FIRST.0..=FIRST.1 + 0.5).contains(&starts[0]), "the first at {}", starts[0]);
        for w in starts.windows(2) {
            let quiet = w[1] - w[0] - LONGEST;
            assert!((179.0..=421.0).contains(&quiet), "{quiet} s of quiet");
        }
        assert!(starts.len() >= 30, "five hours hold {} pieces", starts.len());
    }

    /// For the developer's ears: `cargo test -p client music_sample -- --ignored` writes three pieces to out/music.wav.
    #[test]
    #[ignore]
    fn music_sample() {
        let spec = hound::WavSpec { channels: 1, sample_rate: RATE as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../out/music.wav");
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for seed in [1, 2, 3] {
            for s in piece(seed).into_iter().chain(std::iter::repeat_n(0.0, RATE as usize * 2)) {
                w.write_sample((s * 32767.0) as i16).unwrap();
            }
        }
        w.finalize().unwrap();
    }
}
