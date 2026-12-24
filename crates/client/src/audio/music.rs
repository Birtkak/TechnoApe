//! The worlds' music (docs/design/sound.md, "Music"): now and then a calm piece of two to three minutes, then minutes
//! of quiet. Every world has its own track, a short score in `data/music.toml`; this file plays it: soft voices made
//! of sines, a room round them, both sides of the head. The same score never sounds quite the same twice (the seed sets
//! its tempo, its touch and which voices join where). It plays on the music bus: the Music slider sets it.

use serde::Deserialize;

/// The rate a piece is made at: nothing in it is over some 5 kHz, and at half the sound card's rate it is half the work
/// and half the memory (about 30 MB while it plays).
pub const RATE: f32 = 24000.0;
/// Seconds of quiet before the first piece, and between one piece's start and the next (`Schedule`): a piece is at
/// most `LONGEST` s, so the quiet between is 3 to 9 minutes.
pub const FIRST: (f64, f64) = (60.0, 150.0);
pub const LONGEST: f64 = 200.0;
pub const GAP: (f64, f64) = (LONGEST + 180.0, LONGEST + 420.0);
/// How soon a world's track comes after the first landing there, and how long after the last piece at the least.
pub const ARRIVE: (f64, f64) = (20.0, 45.0);
/// The pieces' level on the music bus (its slider over it; the title's `music.menu` plays at 0.35).
pub const GAIN: f32 = 0.6;
/// Every piece's mean loudness (its middle, as `heard`), whatever its voices, and the most one sample may reach.
const LOUD: f32 = 0.06;
const PEAK: f32 = 0.6;

pub const TOML: &str = include_str!("../../../../data/music.toml");

/// Who plays: each is a handful of sines (`Voice::tone`).
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Voice {
    Felt,
    Bell,
    Glass,
    Bowl,
    Pluck,
    Flute,
    Bowed,
    Strings,
    Choir,
    Organ,
    /// The bass under every chord; not for the file.
    #[serde(skip)]
    Low,
}

/// A row of `data/music.toml` as written there.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    #[serde(default)]
    worlds: Vec<String>,
    #[serde(default)]
    other: bool,
    #[serde(default)]
    space: bool,
    root: f64,
    beat: f64,
    chord: f64,
    chords: Vec<String>,
    theme: String,
    answer: String,
    lead: Voice,
    second: Voice,
    pad: Voice,
    arp: Option<Voice>,
    #[serde(default = "one")]
    arp_step: f64,
    bright: f32,
    hall: f32,
    wet: f32,
    #[serde(default = "one_f")]
    level: f32,
}
fn one() -> f64 {
    1.0
}
fn one_f() -> f32 {
    1.0
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    track: Vec<Row>,
}

/// A note of a tune: beats from the start, how many it lasts, semitones over the root.
type Step = (f64, f64, f64);

/// A world's track, read and checked.
#[derive(Clone, Debug)]
pub struct Track {
    row: Row,
    /// Each chord: its bass and the notes held over it.
    chords: Vec<(f64, Vec<f64>)>,
    theme: Vec<Step>,
    answer: Vec<Step>,
}

impl Place {
    /// Where `p` is: a world up to a quarter of its radius over its ground, space over that.
    pub fn of(world: &engine::world::World, p: glam::DVec3) -> Place {
        let (i, at) = world.whereabouts(p);
        let b = &world.bodies[i];
        if at.length() > b.radius * (1.0 + LOW) {
            return Place::Space;
        }
        Place::World { name: b.name.clone(), planet: world.bodies.get(b.parent).map(|p| p.name.clone()) }
    }
    /// A world by its name in `data/bodies.toml`.
    pub fn named(name: &str) -> Option<Place> {
        let all = &*engine::bodies::BODIES;
        let b = all.iter().find(|b| b.name.eq_ignore_ascii_case(name))?;
        Some(Place::World { name: b.name.clone(), planet: b.parent.map(|p| all[p].name.clone()) })
    }
}

/// How high over a world is still that world for the music, in its radii.
const LOW: f64 = 0.25;

impl Track {
    pub fn name(&self) -> &str {
        &self.row.name
    }
}

/// The tracks of `text`; what is wrong with it is named by track.
pub fn parse(text: &str) -> Result<Vec<Track>, String> {
    let rows = toml::from_str::<File>(text).map_err(|e| e.to_string())?.track;
    let mut out: Vec<Track> = Vec::new();
    for row in rows {
        let no = |why: String| format!("track '{}': {why}", row.name);
        let number = |s: &str| s.parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(|| no(format!("'{s}' is no number")));
        if out.iter().any(|t| t.row.name == row.name) {
            return Err(no("named twice".into()));
        }
        if let Some(w) = row.worlds.iter().find(|w| out.iter().any(|t| t.row.worlds.contains(w))) {
            return Err(no(format!("{w} has a track already")));
        }
        let within = |what: &str, x: f64, a: f64, b: f64| if (a..=b).contains(&x) { Ok(()) } else { Err(no(format!("{what} {x} is not within {a} to {b}"))) };
        within("root", row.root, 24.0, 60.0)?;
        within("beat", row.beat, 30.0, 120.0)?;
        within("chord", row.chord, 1.0, 16.0)?;
        within("arp_step", row.arp_step, 0.25, 8.0)?;
        within("bright", row.bright as f64, 500.0, 8000.0)?;
        within("hall", row.hall as f64, 0.5, 10.0)?;
        within("wet", row.wet as f64, 0.0, 1.0)?;
        within("level", row.level as f64, 0.1, 1.5)?;
        let mut chords = Vec::new();
        for c in &row.chords {
            let (bass, over) = c.split_once('|').ok_or_else(|| no(format!("chord '{c}' has no '|' after its bass")))?;
            let over = over.split_whitespace().map(number).collect::<Result<Vec<_>, _>>()?;
            if over.is_empty() {
                return Err(no(format!("chord '{c}' holds nothing")));
            }
            chords.push((number(bass.trim())?, over));
        }
        if !(2..=16).contains(&chords.len()) {
            return Err(no(format!("{} chords, not 2 to 16", chords.len())));
        }
        let tune = |what: &str, s: &str| -> Result<Vec<Step>, String> {
            let parts: Vec<&str> = s.split('/').collect();
            if parts.len() != chords.len() {
                return Err(no(format!("its {what} has {} parts for {} chords", parts.len(), chords.len())));
            }
            let mut v = Vec::new();
            for (k, p) in parts.iter().enumerate() {
                let mut at = k as f64 * row.chord;
                for n in p.split_whitespace() {
                    let (pitch, len) = n.split_once(':').ok_or_else(|| no(format!("'{n}' in its {what} is not 'semitones:beats'")))?;
                    let len = number(len)?;
                    if len <= 0.0 {
                        return Err(no(format!("'{n}' in its {what} lasts nothing")));
                    }
                    if pitch != "." {
                        v.push((at, len, number(pitch)?));
                    }
                    at += len;
                }
                if (at - (k + 1) as f64 * row.chord).abs() > 1e-6 {
                    return Err(no(format!("part {} of its {what} is {} beats, a chord is {}", k + 1, at - k as f64 * row.chord, row.chord)));
                }
            }
            Ok(v)
        };
        let (theme, answer) = (tune("theme", &row.theme)?, tune("answer", &row.answer)?);
        let t = Track { chords, theme, answer, row };
        let s = t.seconds(t.row.beat * (1.0 - SWAY));
        if s > LONGEST {
            return Err(format!("track '{}': up to {s:.0} s long, over {LONGEST}", t.row.name));
        }
        out.push(t);
    }
    for (what, n) in [("other", out.iter().filter(|t| t.row.other).count()), ("space", out.iter().filter(|t| t.row.space).count())] {
        if n != 1 {
            return Err(format!("{n} tracks say `{what} = true`, not one"));
        }
    }
    Ok(out)
}

/// The tracks in use: `file` as it is now when it is there and reads, else the ones built in.
pub fn tracks(file: &std::path::Path) -> Vec<Track> {
    match std::fs::read_to_string(file).map_err(|e| (e.kind() != std::io::ErrorKind::NotFound).then(|| e.to_string())).and_then(|t| parse(&t).map_err(Some)) {
        Ok(v) => return v,
        Err(Some(e)) => eprintln!("[technoape] {} refused, the built-in music plays: {e}", file.display()),
        // (no file beside the game: nothing to say)
        Err(None) => {}
    }
    parse(TOML).expect("the compiled-in data/music.toml")
}

/// Where the player is, for the music: open space, or a world by name with its planet if it is a moon.
#[derive(Clone, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Place {
    Space,
    World { name: String, planet: Option<String> },
}

/// The track of a place, and whether it is borrowed by a moon that has none of its own (`Some`: the moon's name).
pub fn pick<'a>(tracks: &'a [Track], place: &Place) -> (&'a Track, Option<String>) {
    let of = |w: &str| tracks.iter().find(|t| t.row.worlds.iter().any(|x| x.eq_ignore_ascii_case(w)));
    let only = |f: fn(&Row) -> bool| tracks.iter().find(|t| f(&t.row)).unwrap_or(&tracks[0]);
    match place {
        Place::Space => (only(|r| r.space), None),
        Place::World { name, planet } => match (of(name), planet.as_deref().and_then(of)) {
            (Some(t), _) => (t, None),
            (None, Some(t)) => (t, Some(name.clone())),
            (None, None) => (only(|r| r.other), None),
        },
    }
}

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
    /// When the last piece is over.
    over: f64,
    /// The places the player has been this session: only the first arrival calls for music.
    been: std::collections::BTreeSet<Place>,
    rng: Rng,
}

impl Schedule {
    pub fn new(seed: u32) -> Schedule {
        let mut rng = Rng::new(seed);
        Schedule { next: rng.within(FIRST), over: 0.0, been: Default::default(), rng }
    }
    /// The player is at `place` at `t` s. Somewhere new (not where the session began) its track comes soon, once what
    /// plays is over.
    pub fn at(&mut self, place: &Place, t: f64) {
        if self.been.contains(place) {
            return;
        }
        self.been.insert(place.clone());
        if self.been.len() > 1 {
            let soon = t.max(self.over) + self.rng.within(ARRIVE);
            self.next = self.next.min(soon);
        }
    }
    /// A piece asked for at `t` s, whatever is due: its seed.
    pub fn now(&mut self, t: f64) -> u32 {
        self.next = t;
        self.tick(t).expect("it is due")
    }
    /// At `t` s: the seed of a piece to start now, the next one put a gap on; None while it is quiet.
    pub fn tick(&mut self, t: f64) -> Option<u32> {
        if t < self.next {
            return None;
        }
        (self.next, self.over) = (t + self.rng.within(GAP), t + LONGEST);
        Some(self.rng.next())
    }
}

/// How far a piece's tempo may be from its track's, as a share.
const SWAY: f64 = 0.04;

/// A note to play: seconds, MIDI pitch, how loud, where it stands (-1 left to 1 right), who.
struct Note {
    at: f64,
    len: f64,
    midi: f64,
    amp: f64,
    side: f64,
    voice: Voice,
}

/// How a voice sounds.
struct Tone {
    /// Its sines: how many times the pitch, how loud, and (struck voices) how much faster each dies than the first.
    sines: &'static [(f64, f64, f64)],
    /// Seconds in; and out after the note's length, or (struck) the time the first sine takes to fall to 1/e.
    attack: f64,
    out: f64,
    struck: bool,
    /// Two of it a hair apart, this many cents, one to each side: a section instead of one player.
    wide: f64,
    /// How much its pitch sways, in cents, once it has sounded a while.
    sway: f64,
}

impl Voice {
    fn tone(self) -> Tone {
        let t = |sines, attack, out, struck, wide, sway| Tone { sines, attack, out, struck, wide, sway };
        match self {
            Voice::Felt => t(&[(1.0, 1.0, 1.0), (2.0, 0.32, 1.6), (3.0, 0.12, 2.4), (4.01, 0.05, 3.5), (5.02, 0.02, 5.0)], 0.012, 1.5, true, 0.0, 0.0),
            Voice::Bell => t(&[(1.0, 1.0, 1.0), (2.0, 0.30, 1.4), (2.99, 0.14, 2.6), (5.42, 0.05, 5.0)], 0.006, 1.9, true, 0.0, 0.0),
            Voice::Glass => t(&[(1.0, 1.0, 1.0), (2.003, 0.10, 0.9), (4.1, 0.06, 2.5)], 0.09, 2.4, true, 3.0, 0.0),
            Voice::Bowl => t(&[(0.5, 0.5, 0.6), (1.0, 1.0, 1.0), (1.004, 0.7, 0.9), (2.71, 0.16, 2.0), (5.15, 0.03, 4.0)], 0.03, 4.0, true, 2.0, 0.0),
            Voice::Pluck => t(&[(1.0, 1.0, 1.0), (2.0, 0.55, 1.5), (3.0, 0.30, 2.1), (4.0, 0.16, 2.9), (5.0, 0.09, 3.8), (6.0, 0.05, 5.0)], 0.005, 0.95, true, 0.0, 0.0),
            Voice::Flute => t(&[(1.0, 1.0, 0.0), (2.0, 0.16, 0.0), (3.0, 0.07, 0.0)], 0.16, 0.5, false, 0.0, 9.0),
            Voice::Bowed => t(&[(1.0, 1.0, 0.0), (2.0, 0.42, 0.0), (3.0, 0.22, 0.0), (4.0, 0.12, 0.0), (5.0, 0.06, 0.0)], 0.5, 1.1, false, 5.0, 7.0),
            Voice::Strings => t(&[(1.0, 1.0, 0.0), (2.0, 0.34, 0.0), (3.0, 0.17, 0.0), (4.0, 0.08, 0.0), (5.0, 0.04, 0.0)], 1.6, 2.4, false, 7.0, 4.0),
            Voice::Choir => t(&[(1.0, 1.0, 0.0), (2.0, 0.55, 0.0), (3.0, 0.16, 0.0), (4.0, 0.10, 0.0)], 1.4, 2.2, false, 10.0, 11.0),
            Voice::Organ => t(&[(0.5, 0.25, 0.0), (1.0, 1.0, 0.0), (2.0, 0.40, 0.0), (4.0, 0.12, 0.0)], 0.9, 1.8, false, 4.0, 0.0),
            // (its octave is what a small speaker lets hear of it)
            Voice::Low => t(&[(1.0, 1.0, 0.0), (2.0, 0.40, 0.0), (3.0, 0.08, 0.0)], 0.7, 1.6, false, 0.0, 0.0),
        }
    }
}

impl Track {
    /// Seconds a piece takes at `beat` beats a minute: half the chords, three times all of them, and the last one.
    fn seconds(&self, beat: f64) -> f64 {
        let n = self.chords.len();
        ((n - n / 2) + 3 * n) as f64 * self.row.chord * 60.0 / beat + last(self) + self.row.hall as f64
    }

    /// The notes of the piece of `seed`; for a moon that borrows the track (`moon`), in its own key and without the
    /// broken chord and the answer's strings.
    fn notes(&self, seed: u32, moon: Option<&str>) -> (Vec<Note>, f64) {
        let row = &self.row;
        let mut r = Rng::new(seed);
        let beat = 60.0 / (row.beat * r.within((1.0 - SWAY, 1.0 + SWAY)));
        // a moon's key: its own always, two to five semitones off its planet's
        let key = moon.map_or(0.0, |m| [-3.0, -2.0, 2.0, 3.0, 5.0][m.bytes().fold(7usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize)) % 5]);
        let root = row.root + key;
        let chord = row.chord * beat;
        let n = self.chords.len();
        let mut notes = Vec::new();
        let hold = |notes: &mut Vec<Note>, at: f64, len: f64, k: usize, loud: f64| {
            let (bass, over) = &self.chords[k];
            let low = root + bass + if root + bass < 33.0 { 12.0 } else { 0.0 };
            notes.push(Note { at, len, midi: low, amp: 0.10 * loud, side: 0.0, voice: Voice::Low });
            // (a struck pad dies away under its chord: it starts louder, and rolled, a note after the other)
            let (each, roll) = if row.pad.tone().struck { (0.15, 0.14) } else { (0.07, 0.0) };
            for (j, x) in over.iter().enumerate() {
                let side = if over.len() > 1 { j as f64 / (over.len() - 1) as f64 * 1.2 - 0.6 } else { 0.0 };
                notes.push(Note { at: at + j as f64 * roll, len, midi: root + x, amp: each * loud, side, voice: row.pad });
            }
        };
        let tune = |notes: &mut Vec<Note>, r: &mut Rng, steps: &[Step], from: f64, voice: Voice, up: f64, loud: f64, side: f64| {
            for &(at, len, x) in steps {
                // a player's hand: a little early or late, a little softer or harder, the first of a bar the firmest
                let firm = if at % row.chord == 0.0 { 1.0 } else { 0.86 };
                let late = r.within((0.0, 0.03));
                // (the ear hears a high note louder: 3 dB less for each octave over G4)
                let midi = root + x + up;
                let high = 2f64.powf(-(midi - 67.0).max(0.0) / 24.0);
                notes.push(Note { at: from + at * beat + late, len: len * beat * 0.95, midi, amp: loud * firm * high * r.within((0.85, 1.1)), side, voice });
            }
        };
        // the chords alone: the second half of them, which leads into the first
        let half = n / 2;
        for k in half..n {
            hold(&mut notes, (k - half) as f64 * chord, chord, k, 0.8);
        }
        let mut t = (n - half) as f64 * chord;
        let whole = n as f64 * chord;
        // the arpeggio may wait for the theme's return, and a low voice may join it there
        let (arp_early, doubled) = (r.unit() < 0.6, r.unit() < 0.45);
        for part in 0..3 {
            for k in 0..n {
                hold(&mut notes, t + k as f64 * chord, chord, k, [0.9, 1.0, 1.0][part]);
            }
            if part == 1 {
                tune(&mut notes, &mut r, &self.answer, t, row.second, 0.0, loudness(row.second), 0.25);
            } else {
                tune(&mut notes, &mut r, &self.theme, t, row.lead, 0.0, loudness(row.lead), -0.15);
            }
            if part == 2 && doubled {
                tune(&mut notes, &mut r, &self.theme, t, row.second, -12.0, 0.35 * loudness(row.second), 0.35);
            }
            if let (Some(voice), None, true) = (row.arp, moon, (part == 1 && arp_early) || part == 2) {
                // up through the chord and back, softly; not on the chord's first beat, which is the tune's
                for (k, (_, over)) in self.chords.iter().enumerate() {
                    let round = (2 * over.len()).saturating_sub(2).max(1);
                    let steps = (row.chord / row.arp_step).floor() as usize;
                    for s in 1..steps {
                        let j = s % round;
                        let j = if j < over.len() { j } else { round - j };
                        let at = t + k as f64 * chord + s as f64 * row.arp_step * beat + r.within((0.0, 0.03));
                        notes.push(Note { at, len: row.arp_step * beat, midi: root + over[j] + 12.0, amp: 0.38 * loudness(voice) * r.within((0.7, 1.0)), side: if s % 2 == 0 { -0.6 } else { 0.6 }, voice });
                    }
                }
            }
            t += whole;
        }
        // the last chord is the first, left to die away, with one note over it
        hold(&mut notes, t, last(self) - 2.5, 0, 0.8);
        let top = self.chords[0].1.last().copied().unwrap_or(12.0);
        notes.push(Note { at: t + beat, len: 4.0, midi: root + top + 12.0, amp: 0.7 * loudness(row.lead), side: -0.15, voice: row.lead });
        (notes, t + last(self) + row.hall as f64)
    }

    /// The piece of `seed`, left and right at `RATE`: every track equally loud (`level` over it), in and out of silence.
    pub fn piece(&self, seed: u32, moon: Option<&str>) -> [Vec<f32>; 2] {
        let (notes, secs) = self.notes(seed, moon);
        let n = (secs * RATE as f64) as usize;
        let mut out = [vec![0f32; n], vec![0f32; n]];
        for x in &notes {
            sound(&mut out, x);
        }
        hall(&mut out, self.row.hall, self.row.wet);
        for o in &mut out {
            // two gentle low-passes for `bright`, and a high-pass under the lowest bass
            let a = 1.0 - (-std::f32::consts::TAU * self.row.bright / RATE).exp();
            let b = 1.0 - (-std::f32::consts::TAU * 28.0 / RATE).exp();
            let (mut z, mut y, mut dc) = (0f32, 0f32, 0f32);
            for s in o.iter_mut() {
                z += a * (*s - z);
                y += a * (z - y);
                dc += b * (y - dc);
                *s = y - dc;
            }
            // in over 2 s, out over the last 5
            let (i_n, o_n) = (2.0 * RATE, 5.0 * RATE);
            for (i, s) in o.iter_mut().enumerate() {
                *s *= (i as f32 / i_n).min(1.0) * ((n - 1 - i) as f32 / o_n).min(1.0);
            }
        }
        let mid = |o: &[f32]| heard(&o[n / 4..3 * n / 4]);
        // (both ears alike over the piece: a tune that stands a little to one side does not weigh it down)
        let (a, b) = (mid(&out[0]).max(1e-9), mid(&out[1]).max(1e-9));
        let mean = ((a + b) / (n / 2 * 2) as f32).sqrt();
        for (o, side) in out.iter_mut().zip([a, b]) {
            let even = ((a + b) / 2.0 / side).sqrt();
            o.iter_mut().for_each(|s| *s *= even);
        }
        let peak = out.iter().flatten().fold(0f32, |m, s| m.max(s.abs())).max(1e-6);
        let k = (LOUD * self.row.level / mean).min(PEAK / peak);
        out.iter_mut().flatten().for_each(|s| *s *= k);
        out
    }
}

/// The power of `s` as an ear weighs it, summed: what is under some 150 Hz counts little, or a deep bass would make the
/// rest of its piece too soft.
fn heard(s: &[f32]) -> f32 {
    let a = 1.0 - (-std::f32::consts::TAU * 150.0 / RATE).exp();
    let mut z = 0.0;
    s.iter()
        .map(|x| {
            z += a * (x - z);
            (x - z) * (x - z)
        })
        .sum()
}

/// Seconds the last chord is held.
fn last(t: &Track) -> f64 {
    (t.row.chord * 60.0 / t.row.beat).clamp(5.0, 8.0)
}

/// How loud a tune is in this voice: a struck note dies away, so it starts louder than a held one.
fn loudness(v: Voice) -> f64 {
    match v {
        Voice::Felt | Voice::Pluck => 0.26,
        Voice::Bell => 0.23,
        Voice::Glass => 0.20,
        Voice::Bowl => 0.17,
        Voice::Flute => 0.14,
        Voice::Bowed => 0.12,
        _ => 0.11,
    }
}

/// Adds a note, each of its sines turned round step by step (a rotation: no `sin` per sample).
fn sound(out: &mut [Vec<f32>; 2], x: &Note) {
    const BLOCK: usize = 48;
    let tone = x.voice.tone();
    let n = out[0].len();
    let (from, rate) = ((x.at.max(0.0) * RATE as f64) as usize, RATE as f64);
    // a struck note rings for its time however short it is written, a high one shorter; a held one lets go at its end
    let ring = tone.out * 2f64.powf((60.0 - x.midi) / 30.0);
    let secs = if tone.struck { 6.0 * ring } else { x.len + tone.out };
    let len = ((secs * rate) as usize).min(n.saturating_sub(from));
    let copies: &[(f64, f64)] = if tone.wide > 0.0 { &[(-1.0, -0.6), (1.0, 0.6)] } else { &[(0.0, 0.0)] };
    // (a short held note never reaches its full loudness: no click, only softer)
    let attack = if tone.struck { tone.attack } else { tone.attack.min(x.len * 0.5) };
    for (c, &(off, lean)) in copies.iter().enumerate() {
        let a = ((x.side + lean).clamp(-1.0, 1.0) + 1.0) * std::f64::consts::FRAC_PI_4;
        let (left, right) = ((a.cos() * x.amp) as f32, (a.sin() * x.amp) as f32);
        let share = 1.0 / (copies.len() as f64).sqrt();
        for (k, &(times, loud, quick)) in tone.sines.iter().enumerate() {
            let f = 440.0 * 2f64.powf((x.midi - 69.0 + off * tone.wide / 100.0) / 12.0) * times;
            if f > rate * 0.35 {
                continue;
            }
            // each sine starts at its own place in its round, so many together never peak at once; a struck one at zero
            let start = if tone.struck { 0.0 } else { (k * 7 + c * 3) as f64 * 1.7 + x.midi };
            let (mut s, mut co) = start.sin_cos();
            let env = |t: f64| {
                let rise = (t / attack).min(1.0);
                let rise = rise * rise * (3.0 - 2.0 * rise);
                let fall = if tone.struck {
                    (-t * quick / ring).exp() * ((secs - t) / 0.1).clamp(0.0, 1.0)
                } else {
                    let go = ((x.len + tone.out - t) / tone.out).clamp(0.0, 1.0);
                    go * go * (3.0 - 2.0 * go)
                };
                rise * fall * loud * share
            };
            let mut e0 = env(0.0);
            let mut i = 0;
            while i < len {
                let m = BLOCK.min(len - i);
                let t = i as f64 / rate;
                let e1 = env((i + m) as f64 / rate);
                // the sway comes in over the note's first second and a half, each copy's at its own speed
                let bend = tone.sway * (t / 1.5).min(1.0) * (std::f64::consts::TAU * (4.6 + 0.5 * c as f64) * t + x.midi).sin() / 1200.0;
                let w = std::f64::consts::TAU * f * (1.0 + bend * std::f64::consts::LN_2) / rate;
                let (sw, cw) = w.sin_cos();
                let step = (e1 - e0) / m as f64;
                let mut e = e0;
                let (l, r) = out.split_at_mut(1);
                for (a, b) in l[0][from + i..from + i + m].iter_mut().zip(&mut r[0][from + i..from + i + m]) {
                    let v = (s * e) as f32;
                    *a += v * left;
                    *b += v * right;
                    (s, co) = (s * cw + co * sw, co * cw - s * sw);
                    e += step;
                }
                // (the first block of a struck note rises from nothing in under a millisecond's worth of steps)
                (e0, i) = (e1, i + m);
            }
        }
    }
}

/// The room: eight delays that feed each other, each a little duller every time round, gone to a thousandth in `secs`.
fn hall(out: &mut [Vec<f32>; 2], secs: f32, wet: f32) {
    // samples at `RATE`, none a multiple of another: 38 to 91 ms
    const LAGS: [usize; 8] = [911, 1093, 1259, 1423, 1597, 1787, 1973, 2179];
    let mut line: Vec<Vec<f32>> = LAGS.iter().map(|&n| vec![0.0; n]).collect();
    let keep: Vec<f32> = LAGS.iter().map(|&n| 10f32.powf(-3.0 * n as f32 / RATE / secs)).collect();
    let (mut at, mut dull) = ([0usize; 8], [0f32; 8]);
    // the first of the room comes a moment after the note
    let pre = (0.025 * RATE) as usize;
    let mut wait = vec![[0f32; 2]; pre];
    let n = out[0].len();
    for i in 0..n {
        let x = std::mem::replace(&mut wait[i % pre], [out[0][i], out[1][i]]);
        let mut v = [0f32; 8];
        for k in 0..8 {
            let d = line[k][at[k]];
            dull[k] += 0.55 * (d - dull[k]);
            v[k] = dull[k] * keep[k];
        }
        let (l, r) = (v[0] - v[2] + v[4] - v[6], v[1] - v[3] + v[5] - v[7]);
        // every delay hears every other one (a Hadamard matrix, in three rounds of sums and differences)
        for gap in [1, 2, 4] {
            for k in (0..8).filter(|k| k & gap == 0) {
                (v[k], v[k + gap]) = (v[k] + v[k + gap], v[k] - v[k + gap]);
            }
        }
        for k in 0..8 {
            line[k][at[k]] = v[k] * 0.353_553_4 + x[k % 2] * 0.5;
            at[k] = (at[k] + 1) % LAGS[k];
        }
        out[0][i] = out[0][i] * (1.0 - 0.5 * wet) + l * wet;
        out[1][i] = out[1][i] * (1.0 - 0.5 * wet) + r * wet;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Track> {
        parse(TOML).unwrap()
    }
    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    /// Every track is a quiet piece of two to three minutes, as loud as the others, out of silence and back into it, on
    /// both sides alike, with no gap in it and nothing that jumps out.
    #[test]
    fn every_track_is_a_calm_piece_out_of_silence_and_back() {
        for t in all() {
            let t0 = std::time::Instant::now();
            let [l, r] = t.piece(7, None);
            let (secs, took) = (l.len() as f64 / RATE as f64, t0.elapsed().as_millis());
            let name = t.name();
            assert!((90.0..=LONGEST).contains(&secs), "{name}: {secs} s");
            let peak = l.iter().chain(&r).fold(0f32, |m, s| m.max(s.abs()));
            assert!(peak <= PEAK + 1e-3 && l.iter().chain(&r).all(|s| s.is_finite()), "{name}: peak {peak}");
            let (a, b) = (rms(&l), rms(&r));
            assert!((a / b).log10().abs() * 20.0 < 2.0, "{name}: {a} left, {b} right");
            let middle = &l[l.len() / 4..3 * l.len() / 4];
            let (mean, weighed) = (rms(middle), (heard(middle) / middle.len() as f32).sqrt());
            assert!((0.9..1.1).contains(&(weighed / (LOUD * t.row.level))), "{name}: {weighed} loud");
            assert!(l[0].abs() < 1e-4 && l[l.len() - 1].abs() < 1e-4, "{name}: starts and ends in silence");
            // second by second from the fade in to the last chord: never silent, never over three times its mean
            let second = RATE as usize;
            let parts: Vec<f32> = l[4 * second..l.len() - (t.row.hall as usize + 8) * second].chunks_exact(second).map(rms).collect();
            let (lo, hi) = parts.iter().fold((f32::MAX, 0f32), |(a, b), &x| (a.min(x), b.max(x)));
            assert!(lo > 0.12 * mean && hi < 3.0 * mean, "{name}: a second from {lo} to {hi} about {mean}");
            // no click: no step between samples a tone this dark could not make
            let jump = l.windows(2).fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
            assert!(jump < 0.2, "{name}: jumps by {jump}");
            eprintln!("{name}: {secs:.0} s in {took} ms, mean {mean:.3}, peak {peak:.2}, seconds {lo:.3} to {hi:.3}, jump {jump:.3}");
        }
    }

    /// The same seed the same piece, another seed another one of the same track.
    #[test]
    fn a_seed_is_its_piece() {
        let t = &all()[1];
        assert_eq!(t.piece(3, None), t.piece(3, None));
        assert_ne!(t.piece(3, None)[0][..240_000], t.piece(4, None)[0][..240_000]);
    }

    /// Every note sits in the ear's calm range, and none of a tune's rubs a semitone (or its octaves) against a chord
    /// note held under it for longer than a passing beat.
    #[test]
    fn no_tune_grinds_against_its_chord() {
        for t in all() {
            for (what, tune) in [("theme", &t.theme), ("answer", &t.answer)] {
                for &(at, len, x) in tune {
                    let (bass, over) = &t.chords[(at / t.row.chord) as usize];
                    let hz = 440.0 * 2f64.powf((t.row.root + x - 69.0) / 12.0);
                    assert!((120.0..1400.0).contains(&hz), "{}: a {what} note at {hz:.0} Hz", t.name());
                    // a minor ninth over a chord note is the harsh one; a major seventh over one is sweet
                    let harsh = over.iter().chain([bass]).any(|c| (x - c).rem_euclid(12.0) == 1.0);
                    assert!(!harsh || len < 2.0, "{}: {what} {x}:{len} at beat {at} over {over:?}", t.name());
                }
            }
        }
    }

    /// Every world there is has a track; the six of the first request have their own, a moon its planet's in its own key.
    #[test]
    fn every_world_has_its_track() {
        let tracks = all();
        let at = |name: &str, planet: Option<&str>| {
            let (t, moon) = pick(&tracks, &Place::World { name: name.into(), planet: planet.map(Into::into) });
            (t.name().to_string(), moon)
        };
        for w in ["Terra", "Luna", "Mars", "Venus", "Mercury", "Jupiter", "Saturn", "Uranus", "Neptune"] {
            assert_eq!(at(w, None), (w.to_lowercase(), None));
        }
        assert_eq!(at("Luna", Some("Terra")), ("luna".into(), None), "a moon with its own keeps it");
        assert_eq!(at("Callisto", Some("Jupiter")), ("jupiter".into(), Some("Callisto".into())));
        assert_eq!(at("Ceres", None), ("far".into(), None));
        assert_eq!(pick(&tracks, &Place::Space).0.name(), "space");
        let jupiter = tracks.iter().find(|t| t.name() == "jupiter").unwrap();
        let (own, moon) = (jupiter.notes(5, None).0, jupiter.notes(5, Some("Callisto")).0);
        assert_ne!(own[0].midi, moon[0].midi, "its own key");
    }

    /// On the ground, in a mine and in a balloon it is the world's; a good way up it is space's.
    #[test]
    fn a_place_is_a_world_or_space() {
        let w = engine::world::World::new(768, 256, 1);
        for i in 0..2 {
            let b = &w.bodies[i];
            let up = |h: f64| Place::of(&w, b.centre + glam::DVec3::Y * (b.radius + h));
            let own = Place::World { name: b.name.clone(), planet: (i == 1).then(|| "Terra".to_string()) };
            assert_eq!((up(2.0), up(-20.0), up(b.radius * 0.2)), (own.clone(), own.clone(), own));
            assert_eq!(up(b.radius * 0.3), Place::Space);
        }
    }

    /// Every world of `data/bodies.toml` is found by name, and a name in a track's `worlds` is one of them or one still to
    /// come, so a slip of the pen is seen here.
    #[test]
    fn the_worlds_of_the_tracks_are_worlds() {
        let tracks = all();
        for b in engine::bodies::BODIES.iter() {
            let (t, moon) = pick(&tracks, &Place::named(&b.name).unwrap());
            assert!(!t.row.space, "{}", b.name);
            eprintln!("{}: {}{}", b.name, t.name(), if moon.is_some() { ", in its own key" } else { "" });
        }
        const COMING: [&str; 4] = ["Saturn", "Uranus", "Neptune", "Pluto"];
        for w in tracks.iter().flat_map(|t| &t.row.worlds) {
            assert!(Place::named(w).is_some() || COMING.contains(&w.as_str()), "no world '{w}' in data/bodies.toml");
        }
    }

    /// What is wrong with the file is said by track and part, not played.
    #[test]
    fn a_bad_track_is_refused_by_name() {
        let toml = TOML.replace("\r\n", "\n");
        for (from, to, why) in [
            ("theme = \"31:3 28:1 /", "theme = \"31:3 28:2 /", "part 1 of its theme is 5 beats"),
            ("chords = [\"0 | 14 16 19 23\", ", "chords = [", "parts for 7 chords"),
            ("worlds = [\"Luna\"]", "worlds = [\"Terra\"]", "Terra has a track already"),
            ("\nspace = true", "", "space = true"),
            ("beat = 58", "beat = 580", "beat 580"),
            ("lead = \"felt\"", "lead = \"kazoo\"", "kazoo"),
        ] {
            assert!(toml.contains(from), "{from}");
            let e = parse(&toml.replacen(from, to, 1)).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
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
        assert!(starts.len() >= 24, "five hours hold {} pieces", starts.len());
    }

    /// The first time on another world its track comes within a minute, but never over a piece that plays, and going back
    /// and forth calls for nothing.
    #[test]
    fn a_new_world_is_greeted_once() {
        let world = |n: &str| Place::World { name: n.into(), planet: None };
        let mut s = Schedule::new(5);
        s.at(&world("Terra"), 0.0);
        assert!(s.next >= FIRST.0, "where the session begins is no arrival");
        let first = s.next;
        s.tick(first).unwrap();
        s.at(&world("Mars"), first + 50.0);
        assert!(s.next >= first + LONGEST + ARRIVE.0 && s.next <= first + LONGEST + ARRIVE.1, "after what plays");
        let second = s.next;
        s.tick(second).unwrap();
        let due = s.next;
        for k in 0..20 {
            s.at(&world(["Terra", "Mars"][k % 2]), second + LONGEST + k as f64);
        }
        assert_eq!(s.next, due);
    }

    /// For the developer's ears: `cargo test --release -p client music_sample -- --ignored` writes every track to
    /// `out/music/<track>.wav` (`MUSIC_SEED` another playing of them).
    #[test]
    #[ignore]
    fn music_sample() {
        let spec = hound::WavSpec { channels: 2, sample_rate: RATE as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/music");
        std::fs::create_dir_all(&dir).unwrap();
        let seed = std::env::var("MUSIC_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        for t in all() {
            let mut w = hound::WavWriter::create(dir.join(format!("{}.wav", t.name())), spec).unwrap();
            let [l, r] = t.piece(seed, None);
            for (l, r) in l.iter().zip(&r) {
                w.write_sample((l * 32767.0) as i16).unwrap();
                w.write_sample((r * 32767.0) as i16).unwrap();
            }
            w.finalize().unwrap();
        }
    }
}
