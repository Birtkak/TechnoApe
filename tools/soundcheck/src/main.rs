//! Hears the game without ears or a sound card: plays the scenes of `scenes.toml` through the game's own mixer
//! (`crates/client/src/audio.rs`) and writes what the speakers would get. `measure.py` says how loud it is and what
//! drowns out what; `tools/soundcheck/README.md` says how to run both.
//!   soundcheck <data folder> <scenes.toml> <out folder> [scene]
#[allow(dead_code)]
#[path = "../../../crates/client/src"]
mod client {
    pub mod audio;
}

use client::audio::{self, music, Bank, Bus, Clip, Mixer, Msg, RATE};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};

#[derive(Deserialize)]
struct File {
    scene: Vec<Scene>,
}

/// A stretch of the game: which rows are held how loud, and which are played when, as the client's code would.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Scene {
    name: String,
    /// In words, for who reads the result.
    #[allow(dead_code)]
    say: String,
    seconds: f32,
    /// The cave's reverb: its share and size in metres.
    #[serde(default)]
    room: [f32; 2],
    /// A track of data/music.toml that plays from the start.
    music: Option<String>,
    /// The row that must be heard over all others in this scene.
    #[allow(dead_code)]
    big: Option<String>,
    #[serde(default)]
    hold: Vec<Hold>,
    #[serde(default)]
    play: Vec<Play>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Hold {
    row: String,
    /// Seconds and gain, a straight line between.
    at: Vec<[f32; 2]>,
    #[serde(default)]
    dull: f32,
    /// How far to the right it is, -1 to 1.
    #[serde(default)]
    side: f32,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Play {
    row: String,
    t: f32,
    #[serde(default = "one")]
    gain: f32,
    #[serde(default = "one")]
    pitch: f32,
    /// Metres right, up and ahead; none: in the head.
    at: Option<[f32; 3]>,
    #[serde(default)]
    dull: f32,
    /// Again every so many seconds, `n` times in all.
    #[serde(default)]
    every: f32,
    #[serde(default = "once")]
    n: u32,
}
fn one() -> f32 {
    1.0
}
fn once() -> u32 {
    1
}

/// The sliders as the game ships them (settings.rs): all, then world, steps, interface and music.
const LEVELS: (f32, [f32; 4]) = (1.0, [1.0, 1.0, 1.0, 0.6]);
/// So quiet that the mixer's last stage leaves the sum alone: what the sum is before it (scaled back up).
const THIN: f32 = 0.01;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (data, out) = (PathBuf::from(&a[0]), PathBuf::from(&a[2]));
    std::fs::create_dir_all(&out).unwrap();
    let rows = audio::parse(&std::fs::read_to_string(data.join("sounds.toml")).unwrap()).unwrap();
    let bank = Arc::new(Bank::load(rows, Some(&data.join("sounds"))));
    let file: File = toml::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    // every take of every row at its own gain
    let rows_dir = out.join("rows");
    std::fs::create_dir_all(&rows_dir).unwrap();
    for (r, cs) in bank.rows.iter().zip(&bank.clips) {
        for (k, c) in cs.iter().enumerate() {
            write(&rows_dir.join(format!("{}@{k}.wav", r.name)), &[&c.data, c.right.as_deref().unwrap_or(&c.data)], c.rate as u32);
        }
    }
    let info: Vec<String> = bank.rows.iter().map(|r| format!("{{\"name\":\"{}\",\"bus\":{},\"reach\":{},\"gain\":{},\"loop\":{}}}", r.name, r.bus as u8, r.reach, r.gain, r.loops)).collect();
    std::fs::write(out.join("rows.json"), format!("[{}]", info.join(","))).unwrap();
    let tracks = music::tracks(&data.join("music.toml"));
    // (each scene as heard, then each of its rows with the others silent)
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut jobs: Vec<(Scene, Option<String>)> = Vec::new();
    for s in file.scene.iter().filter(|s| a.get(3).is_none_or(|n| *n == s.name)) {
        jobs.push((s.clone(), None));
        let mut names: Vec<String> = s.hold.iter().map(|h| h.row.clone()).chain(s.play.iter().map(|p| p.row.clone())).chain(s.music.iter().map(|_| "music".into())).collect();
        names.sort();
        names.dedup();
        jobs.extend(names.into_iter().map(|n| (s.clone(), Some(n))));
    }
    std::thread::scope(|sc| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
            sc.spawn(|| loop {
                let Some((s, solo)) = jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) else { break };
                let dir = out.join(&s.name);
                std::fs::create_dir_all(&dir).unwrap();
                match solo {
                    None => {
                        let (l, r) = render(s, &bank, &tracks, None, LEVELS.0);
                        write(&out.join(format!("{}.wav", s.name)), &[&l, &r], RATE as u32);
                        let (l, r) = render(s, &bank, &tracks, None, THIN);
                        write(&dir.join("sum.wav"), &[&up(l), &up(r)], RATE as u32);
                    }
                    Some(n) => {
                        let (l, r) = render(s, &bank, &tracks, Some(n), THIN);
                        write(&dir.join(format!("{n}.wav")), &[&up(l), &up(r)], RATE as u32);
                    }
                }
            });
        }
    });
}

/// A quiet render at the level the sum has before the mixer's last stage.
fn up(x: Vec<f32>) -> Vec<f32> {
    x.into_iter().map(|s| s / THIN * LEVELS.0).collect()
}

/// The scene through the mixer, left and right. `solo`: only this row comes out (`Mixer::solo`).
fn render(s: &Scene, bank: &Arc<Bank>, tracks: &[music::Track], solo: Option<&str>, master: f32) -> (Vec<f32>, Vec<f32>) {
    let row = |n: &str| bank.rows.iter().position(|r| r.name == n).unwrap_or_else(|| panic!("scene '{}': no row '{n}'", s.name)) as u16;
    let (tx, rx) = mpsc::channel();
    let mut m = Mixer::new(rx, bank.clone(), RATE, Arc::default());
    tx.send(Msg::Levels { master, bus: LEVELS.1 }).unwrap();
    tx.send(Msg::Room { wet: s.room[0], size: s.room[1] }).unwrap();
    m.solo = solo.map(|n| (n != "music").then(|| row(n)));
    // (the levels and the room are eased in: let them settle before the first sound)
    m.mix(&mut vec![0.0; 2 * RATE as usize / 4]);
    if let Some(name) = &s.music {
        let t = tracks.iter().find(|t| t.name() == name).unwrap_or_else(|| panic!("no track '{name}'"));
        let [left, right] = t.piece(7, None).map(Arc::<[f32]>::from);
        // (from its middle: a piece begins with a breath)
        let from = (40.0 * music::RATE) as usize;
        let clip = Clip { data: left[from..].into(), rate: music::RATE, right: Some(right[from..].into()) };
        tx.send(Msg::Clip { clip, reach: 1.0, near: 4.0, bus: Bus::Music, gain: music::GAIN, rel: None, dull: 0.0 }).unwrap();
    }
    let mut due: Vec<(f32, u8, &Play)> = s.play.iter().flat_map(|p| (0..p.n).map(move |k| (p.t + p.every * k as f32, k as u8, p))).collect();
    due.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut due = due.into_iter().peekable();
    let (step, n) = ((RATE / 100.0) as usize, (s.seconds * RATE) as usize);
    let mut out = vec![0.0f32; 2 * n];
    for (k, b) in out.chunks_mut(2 * step).enumerate() {
        let t = k as f32 / 100.0;
        for h in &s.hold {
            tx.send(Msg::Hold { row: row(&h.row), gain: line(&h.at, t), dull: h.dull, side: h.side }).unwrap();
        }
        while let Some((_, take, p)) = due.next_if(|d| d.0 <= t) {
            tx.send(Msg::Play { row: row(&p.row), take, gain: p.gain, pitch: p.pitch, rel: p.at, dull: p.dull }).unwrap();
        }
        m.mix(b);
    }
    (out.iter().step_by(2).copied().collect(), out.iter().skip(1).step_by(2).copied().collect())
}

/// The gain at `t` on the line through `at`, flat before its first point and past its last.
fn line(at: &[[f32; 2]], t: f32) -> f32 {
    match at.iter().position(|p| p[0] > t) {
        Some(0) => at[0][1],
        None => at.last().map_or(0.0, |p| p[1]),
        Some(k) => {
            let ([t0, g0], [t1, g1]) = (at[k - 1], at[k]);
            g0 + (g1 - g0) * (t - t0) / (t1 - t0)
        }
    }
}

fn write(p: &Path, x: &[&[f32]; 2], rate: u32) {
    let mut w = hound::WavWriter::create(p, hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float }).unwrap();
    x[0].iter().zip(x[1]).for_each(|(l, r)| [l, r].iter().for_each(|s| w.write_sample(**s).unwrap()));
    w.finalize().unwrap();
}
