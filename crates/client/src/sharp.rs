//! The map's blocks (ADR 0609): zoomed in, each block column is a square of its own in the colour of its highest block. Generation's comes
//! from the body itself (`Body::roofs`), a chunk of 32 x 32 columns at a time on a worker, so land the stream has not loaded
//! has it too; what was dug and built (`globe::State::cuts`) is laid over it here. The GPU keeps `SLOTS` chunks and finds one
//! by a directory of `SIDE` x `SIDE` places a face (overlay.wgsl `sharp_at`); a chunk not there shows the map's coarse picture.
use crate::globe::{Column, View};
use crate::lay::Tints;
use engine::blocks::BLOCKS;
use engine::world::{Body, Roofs, CS, P};
use glam::DVec3;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// Chunks the GPU keeps, 4 MB: 1920 x 1080 has some 300 in sight at `FULL`, more than these at `FROM` (its rim stays coarse).
pub const SLOTS: usize = 1024;
/// The directory's places a face, each way: chunks this far apart share one, more than a screen is wide.
pub const SIDE: i32 = 64;
const CELLS: usize = (CS * CS) as usize;
pub const DIR: usize = 6 * (SIDE * SIDE) as usize;
/// u32s of the globe's buffer it takes: the directory, then the chunks.
pub const LEN: usize = DIR + SLOTS * CELLS;
/// Pixels a metre at which the blocks begin to show through the coarse map, and at which they are all there is.
const FROM: f64 = 1.5;
const FULL: f64 = 3.0;
/// Pixels a metre as close as the map goes.
pub const CLOSEST: f64 = 16.0;
/// Metres from a chunk's middle to its corners at the most.
const REACH: f64 = 32.0;
/// Metres the view moves before what is in sight is worked out again.
const STIR: f64 = 4.0;
/// Chunks coloured and sent to the GPU a frame at most, 4 KB each.
pub const A_FRAME: usize = 16;
/// Chunks on their way from the worker at once: few, so it turns to a new place at once when the map is dragged.
const ASKED: usize = 8;

/// How much of the map is blocks at `s` pixels a metre, 0 to 1.
pub fn share(s: f64) -> f64 {
    let t = ((s - FROM) / (FULL - FROM)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A chunk's footprint on the shown body: its face and its place there, in chunks.
pub type Tile = (u8, i32, i32);

struct Kept {
    slot: usize,
    roofs: Box<Roofs>,
    /// The look it was last in sight of, and whether the ground has changed since it was made (a scar).
    seen: u64,
    old: bool,
}

type Ask = (u64, Arc<Body>, Tile);
type Got = (u64, Tile, Box<Roofs>);

pub struct Sharp {
    body: Option<usize>,
    kept: HashMap<Tile, Kept>,
    free: Vec<usize>,
    asked: HashSet<Tile>,
    /// Goes up when what was asked is of no use any more (another body, or its ground changed).
    epoch: u64,
    to: Option<Sender<Ask>>,
    from: Option<Receiver<Got>>,
    /// Kept chunks to be coloured (again) and sent to the GPU, and the directory's places to be written.
    stale: BTreeSet<Tile>,
    places: BTreeMap<usize, u32>,
    /// What is in sight, nearest the middle first, and the look it is of.
    sight: Vec<Tile>,
    look: Option<[f64; 7]>,
    looks: u64,
    /// Each block's colour in the season they were made in, eighths of a quarter year and of its strength, and from the textures
    /// there were then (`gpu::PAINT_GEN`).
    colours: Vec<[f32; 3]>,
    season: Option<(i32, i32, u64)>,
}

impl Default for Sharp {
    fn default() -> Sharp {
        Sharp {
            body: None,
            kept: HashMap::new(),
            free: (0..SLOTS).rev().collect(),
            asked: HashSet::new(),
            epoch: 0,
            to: None,
            from: None,
            stale: BTreeSet::new(),
            places: BTreeMap::new(),
            sight: Vec::new(),
            look: None,
            looks: 0,
            colours: Vec::new(),
            season: None,
        }
    }
}

/// Where the directory has chunk `t`, and what stands there when it is in `slot`.
fn place(t: Tile) -> usize {
    (t.0 as i32 * SIDE * SIDE + t.2.rem_euclid(SIDE) * SIDE + t.1.rem_euclid(SIDE)) as usize
}
fn entry(t: Tile, slot: usize) -> u32 {
    (slot as u32 + 1) | ((t.1 / SIDE) as u32) << 11 | ((t.2 / SIDE) as u32) << 21
}

/// The chunks under a `w` x `h` window of view `v` at (x0, y0), nearest its middle first: from the one in the view's middle on to
/// its neighbours, over a cube edge too, as long as they reach into the window.
fn in_sight(body: &Body, v: &View, zero: DVec3, [x0, y0, w, h]: [f64; 4]) -> Vec<Tile> {
    let (half, m) = (CS as f64 / 2.0, v.r / body.radius);
    let tile = |d: DVec3| {
        let (f, i, j) = body.locate(d);
        let at = |c: f64| (c.floor() as i32).clamp(0, body.n - 1).div_euclid(CS);
        (f as u8, at(i), at(j))
    };
    let first = tile(crate::globe::dir(v.lat, v.lon, zero));
    let (mut out, mut met, mut next) = (Vec::new(), HashSet::from([first]), vec![first]);
    while let Some(t) = next.pop() {
        let mid = [(t.1 * CS) as f64 + half, (t.2 * CS) as f64 + half];
        let Some((x, y)) = v.project(body.dir(t.0 as usize, mid[0], mid[1]), zero) else { continue };
        let (dx, dy) = (x - x0 - w / 2.0, y - y0 - h / 2.0);
        if t != first && (dx.abs() > w / 2.0 + REACH * m || dy.abs() > h / 2.0 + REACH * m) {
            continue;
        }
        out.push((t, dx.hypot(dy)));
        for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (i, j) = (t.1 + a, t.2 + b);
            let on = |c: i32| (0..body.n / CS).contains(&c);
            let o = if on(i) && on(j) {
                (t.0, i, j)
            } else {
                // (over the edge: the chunk a few columns past it)
                tile(body.dir(t.0 as usize, mid[0] + a as f64 * (half + 4.0), mid[1] + b as f64 * (half + 4.0)))
            };
            if met.insert(o) {
                next.push(o);
            }
        }
    }
    out.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    // (of two that would share a place in the directory, the nearer)
    let mut places = HashSet::new();
    out.retain(|t| places.insert(place(t.0)));
    out.truncate(SLOTS);
    out.into_iter().map(|t| t.0).collect()
}

/// Water's colour over the ground it lies on, near the coarse map's so the one goes over into the other.
const WATER: [f32; 3] = [0.2, 0.46, 0.8];

/// The chunk's colours as the GPU has them: each column's highest block, a step up from its neighbours lighter and a step down
/// darker so walls and trenches stand out, a grain so blocks of one kind are still squares, and water over what lies under it.
fn paint(t: Tile, r: &Roofs, b: usize, cuts: &BTreeMap<Column, (i32, u16)>, tints: &Tints, colours: &[[f32; 3]]) -> Vec<u32> {
    let (mut z, mut block) = (r.z, r.block);
    let (i0, j0) = (t.1 * CS - 1, t.2 * CS - 1);
    for x in 0..P as i32 {
        for (k, c) in cuts.range((b as u16, t.0, i0 + x, j0)..(b as u16, t.0, i0 + x, j0 + P as i32)) {
            let at = x as usize + (k.3 - j0) as usize * P;
            (z[at], block[at]) = *c;
        }
    }
    (0..CELLS)
        .map(|k| {
            let (u, v) = (k % CS as usize + 1, k / CS as usize + 1);
            let at = u + v * P;
            let mut c = colours.get(block[at] as usize).copied().unwrap_or([0.5; 3]);
            let deep = r.water[k] - (z[at] + 1) as f32;
            let grain = ((i0 + u as i32).wrapping_mul(0x9E37) ^ (j0 + v as i32).wrapping_mul(0x79B9)).wrapping_mul(0x2545_F491) as u32 >> 24;
            let mut light = 0.97 + 0.06 * grain as f32 / 255.0;
            if deep > 0.0 {
                let share = (0.55 + 0.06 * deep).min(0.95);
                c = std::array::from_fn(|i| c[i] + (WATER[i] - c[i]) * share);
            } else {
                let up = (2 * z[at] - z[at - 1] - z[at - P]) as f32;
                light *= 1.0 + (0.08 * up).clamp(-0.4, 0.25);
            }
            // (what is laid out there, over it)
            if let Some((t, share)) = if tints.none() { None } else { tints.over((b as u16, t.0, i0 + u as i32, j0 + v as i32)) } {
                (c, light) = (std::array::from_fn(|i| c[i] * light + (t[i] - c[i] * light) * share), 1.0);
            }
            let [r, g, b] = c.map(|v| (v * light * 255.0).clamp(0.0, 255.0) as u32);
            r | g << 8 | b << 16 | 255 << 24
        })
        .collect()
}

impl Sharp {
    /// Body `b`'s ground has changed (a scar): its chunks are made again, the old ones shown till then.
    pub fn ground_changed(&mut self, b: usize) {
        if self.body == Some(b) {
            self.epoch += 1;
            self.asked.clear();
            self.kept.values_mut().for_each(|k| k.old = true);
        }
    }
    /// Column `k`'s highest block has changed: its chunk's colours, and those of the next ones it shades.
    pub fn touch(&mut self, k: Column) {
        if self.body == Some(k.0 as usize) {
            for (i, j) in [(k.2, k.3), (k.2 + 1, k.3), (k.2, k.3 + 1)] {
                let t = (k.1, i.div_euclid(CS), j.div_euclid(CS));
                if self.kept.contains_key(&t) {
                    self.stale.insert(t);
                }
            }
        }
    }
    /// Column `k` alone has another tint.
    pub fn recolour(&mut self, k: Column) {
        let t = (k.1, k.2.div_euclid(CS), k.3.div_euclid(CS));
        if self.body == Some(k.0 as usize) && self.kept.contains_key(&t) {
            self.stale.insert(t);
        }
    }
    /// Keeps the chunks under a window of view `v` on body `b` coming, and takes in those that came. `season`: where the view is.
    pub fn look(&mut self, b: usize, body: &Arc<Body>, v: &View, zero: DVec3, window: [f64; 4], season: (f64, f64)) {
        if self.body != Some(b) {
            let (epoch, to, from) = (self.epoch + 1, self.to.take(), self.from.take());
            // (what stood in the directory stands there no more)
            let gone = self.kept.keys().map(|t| (place(*t), 0)).collect();
            *self = Sharp { body: Some(b), epoch, to, from, places: gone, ..Sharp::default() };
        }
        let now = ((season.0 * 8.0).round() as i32, (season.1 * 8.0).round() as i32, crate::gpu::PAINT_GEN.load(std::sync::atomic::Ordering::Relaxed));
        if self.season != Some(now) {
            self.season = Some(now);
            self.colours = (0..crate::gpu::IDS as u16).map(|m| BLOCKS.get(m).map_or([0.5; 3], |d| crate::gpu::shown(d, season).0)).collect();
            self.stale.extend(self.kept.keys());
        }
        // (a little more than the window, and only again once the view has moved most of that)
        let m = v.r / body.radius;
        let mid = (crate::globe::dir(v.lat, v.lon, zero) * body.radius / STIR).round();
        let look = [mid.x, mid.y, mid.z, v.r, v.cx - window[0], v.cy - window[1], window[2] + window[3] * 1e-5];
        let window = [window[0] - 3.0 * STIR * m, window[1] - 3.0 * STIR * m, window[2] + 6.0 * STIR * m, window[3] + 6.0 * STIR * m];
        if self.look != Some(look) {
            self.look = Some(look);
            self.looks += 1;
            self.sight = in_sight(body, v, zero, window);
            for t in &self.sight {
                if let Some(k) = self.kept.get_mut(t) {
                    k.seen = self.looks;
                }
            }
        }
        while let Some((epoch, t, roofs)) = self.from.as_ref().and_then(|f| f.try_recv().ok()) {
            if epoch == self.epoch && self.asked.remove(&t) {
                self.keep(t, roofs);
            }
        }
        for t in &self.sight {
            if self.asked.len() >= ASKED {
                break;
            }
            if self.kept.get(t).is_none_or(|k| k.old) && !self.asked.contains(t) {
                let to = self.to.get_or_insert_with(|| {
                    let (to, asks) = channel::<Ask>();
                    let (give, from) = channel::<Got>();
                    self.from = Some(from);
                    let _ = std::thread::Builder::new().name("map blocks".into()).spawn(move || {
                        while let Ok((epoch, body, t)) = asks.recv() {
                            if give.send((epoch, t, Box::new(body.roofs(t.0, t.1, t.2)))).is_err() {
                                return;
                            }
                        }
                    });
                    to
                });
                let _ = to.send((self.epoch, body.clone(), *t));
                self.asked.insert(*t);
            }
        }
    }
    /// Chunk `t` came: over its old self, else in a free slot, else in that of the one longest out of sight.
    fn keep(&mut self, t: Tile, roofs: Box<Roofs>) {
        if let Some(k) = self.kept.get_mut(&t) {
            (k.roofs, k.old) = (roofs, false);
            self.stale.insert(t);
            return;
        }
        // (two chunks of one place in the directory cannot both be found)
        let same = self.kept.keys().copied().find(|o| place(*o) == place(t));
        let last = || self.kept.iter().min_by_key(|(t, k)| (k.seen, **t)).map(|(t, _)| *t);
        // (one the view has left meanwhile takes no other's place in sight, or the two would push each other out for ever)
        let seen = if self.sight.contains(&t) { self.looks } else { self.looks.saturating_sub(1) };
        if let Some(o) = same.or_else(|| if self.free.is_empty() { last() } else { None }) {
            if self.kept[&o].seen == self.looks {
                return;
            }
            let k = self.kept.remove(&o).expect("a kept chunk");
            self.free.push(k.slot);
            self.places.insert(place(o), 0);
            self.stale.remove(&o);
        }
        let Some(slot) = self.free.pop() else { return };
        self.kept.insert(t, Kept { slot, roofs, seen, old: false });
        self.stale.insert(t);
    }
    /// Hands `write` what the GPU is to have now, at most `n` chunks of it: words from a place in `LEN`. A chunk goes before the
    /// directory names it.
    pub fn send(&mut self, n: usize, cuts: &BTreeMap<Column, (i32, u16)>, tints: &Tints, mut write: impl FnMut(usize, &[u32])) {
        for (at, v) in std::mem::take(&mut self.places) {
            write(at, &[v]);
        }
        let Some(b) = self.body else { return };
        for _ in 0..n {
            let Some(t) = self.stale.pop_first() else { return };
            let Some(k) = self.kept.get(&t) else { continue };
            write(DIR + k.slot * CELLS, &paint(t, &k.roofs, b, cuts, tints, &self.colours));
            write(place(t), &[entry(t, k.slot)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::world::World;

    fn world() -> World {
        let rows = &engine::bodies::BODIES;
        World::of(rows, engine::bodies::sizes(rows, 768, 256).into_iter().map(|n| (n, None)).collect(), 1, 0.0, engine::world::GENERATION)
    }

    /// A buffer read as overlay.wgsl `sharp_at` reads it: the colour of column (f, i, j), None where the coarse map shows.
    fn read(buf: &[u32], f: u8, i: i32, j: i32) -> Option<u32> {
        let (x, y) = (i >> 5, j >> 5);
        let e = buf[(f as i32 * 4096 + (y & 63) * 64 + (x & 63)) as usize];
        let hit = e != 0 && (e >> 11 & 1023) as i32 == x >> 6 && (e >> 21) as i32 == y >> 6;
        hit.then(|| buf[DIR + ((e & 2047) as usize - 1) * 1024 + ((j & 31) * 32 + (i & 31)) as usize])
    }

    /// Looks until nothing more is to come, the GPU's buffer kept in `buf`.
    fn settle(s: &mut Sharp, w: &World, v: &View, window: [f64; 4], cuts: &BTreeMap<Column, (i32, u16)>, buf: &mut [u32]) {
        for _ in 0..4000 {
            s.look(0, &w.bodies[0], v, -DVec3::X, window, (0.0, 0.0));
            s.send(64, cuts, &Tints::default(), |at, d| buf[at..at + d.len()].copy_from_slice(d));
            if s.asked.is_empty() && s.stale.is_empty() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("it never settles");
    }

    /// Every pixel of the window finds its own column's block, over a cube edge too; a built block is its own square there, and
    /// after a look elsewhere and back it still is.
    #[test]
    fn every_column_on_the_screen_is_its_own_square() {
        let w = world();
        let body = &w.bodies[0];
        let zero = -DVec3::X;
        let mut s = Sharp::default();
        let mut buf = vec![0; LEN];
        // the middle of a cube edge, 40 degrees from the first face's middle
        let (lat, lon) = crate::nav::geo(body.dir(0, body.n as f64 - 3.0, body.n as f64 * 0.4), zero);
        let window = [0.0, 0.0, 800.0, 450.0];
        let view = |lat: f64| View { cx: 400.0, cy: 225.0, r: body.radius * FULL, lat, lon };
        let mut cuts = BTreeMap::new();
        settle(&mut s, &w, &view(lat), window, &cuts, &mut buf);
        let mut faces = BTreeSet::new();
        let mut columns = |buf: &[u32], v: &View| {
            for (x, y) in (0..80).flat_map(|x| (0..45).map(move |y| (x as f64 * 10.0 + 5.0, y as f64 * 10.0 + 5.0))) {
                let (f, i, j) = body.locate(v.pick(x, y, zero).unwrap());
                faces.insert(f);
                assert!(read(buf, f as u8, i as i32, j as i32).is_some(), "{f} {i} {j} is missing");
            }
        };
        columns(&buf, &view(lat));
        let (f, i, j) = body.locate(view(lat).pick(300.0, 200.0, zero).unwrap());
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let was = [-1, 0, 1].map(|d| read(&buf, f, i + d, j).unwrap());
        let snow = BLOCKS.id("snow");
        let top = body.roofs(f, i >> 5, j >> 5).z[((i & 31) + 1 + ((j & 31) + 1) * P as i32) as usize];
        cuts.insert((0, f, i, j), (top + 1, snow));
        s.touch((0, f, i, j));
        settle(&mut s, &w, &view(lat), window, &cuts, &mut buf);
        let is = [-1, 0, 1].map(|d| read(&buf, f, i + d, j).unwrap());
        assert_eq!(is[0], was[0], "the one before it as it was");
        assert_ne!(is[1], was[1], "the built one shows");
        settle(&mut s, &w, &view(lat - 50.0), window, &cuts, &mut buf);
        columns(&buf, &view(lat - 50.0));
        settle(&mut s, &w, &view(lat), window, &cuts, &mut buf);
        assert_eq!(read(&buf, f, i, j).unwrap(), is[1]);
        assert!(faces.len() > 1, "{faces:?}: over an edge");
    }

    /// More places than there are slots, one after the other: the last looked at is whole, and nothing is in two slots.
    #[test]
    fn the_longest_out_of_sight_makes_room() {
        let w = world();
        let body = &w.bodies[0];
        let mut s = Sharp::default();
        let mut buf = vec![0; LEN];
        let window = [0.0, 0.0, 1920.0, 1080.0];
        for k in 0..12 {
            let v = View { cx: 960.0, cy: 540.0, r: body.radius * 2.0, lat: -66.0 + 12.0 * k as f64, lon: 30.0 * k as f64 };
            settle(&mut s, &w, &v, window, &BTreeMap::new(), &mut buf);
            let sight = in_sight(body, &v, -DVec3::X, window);
            assert!(sight.iter().all(|t| read(&buf, t.0, t.1 * CS, t.2 * CS).is_some()), "{k}: all in sight is there");
        }
        let slots: BTreeSet<usize> = s.kept.values().map(|k| k.slot).collect();
        assert_eq!(slots.len(), s.kept.len());
        assert_eq!(s.free.len() + s.kept.len(), SLOTS);
        let named = buf[..DIR].iter().filter(|e| **e != 0).count();
        assert_eq!(named, s.kept.len(), "the directory names those kept, no other");
    }

    /// A chunk that comes after the view has left it takes no other's place in sight: a full screen comes to rest.
    #[test]
    fn a_late_chunk_pushes_none_out_of_sight() {
        let w = world();
        let body = &w.bodies[0];
        let mut s = Sharp::default();
        let mut buf = vec![0; LEN];
        let window = [0.0, 0.0, 1920.0, 1080.0];
        // some two thousand in the window: more than there are slots
        let at = |lon: f64| View { cx: 960.0, cy: 540.0, r: body.radius * 1.2, lat: 0.0, lon };
        for lon in [0.0, 30.0, 60.0] {
            s.look(0, body, &at(lon), -DVec3::X, window, (0.0, 0.0));
            s.send(64, &BTreeMap::new(), &Tints::default(), |at, d| buf[at..at + d.len()].copy_from_slice(d));
        }
        settle(&mut s, &w, &at(60.0), window, &BTreeMap::new(), &mut buf);
        assert_eq!(s.sight.len(), SLOTS);
        assert!(s.sight.iter().all(|t| read(&buf, t.0, t.1 * CS, t.2 * CS).is_some()));
    }

    /// The shader reads what `place`, `entry` and `send` wrote: its numbers are theirs.
    #[test]
    fn the_shader_reads_the_same_layout() {
        assert_eq!((SIDE, CELLS, DIR, CS), (64, 1024, 24576, 32));
        assert!(SLOTS < 2048, "a slot's 11 bits");
        let src = include_str!("overlay.wgsl");
        for part in ["at.face * 4096u + (t.y & 63u) * 64u + (t.x & 63u)", "24576u + ((e & 2047u) - 1u) * 1024u + (ij.y & 31u) * 32u + (ij.x & 31u)", "((e >> 11u) & 1023u) != t.x / 64u || (e >> 21u) != t.y / 64u"] {
            assert!(src.contains(part), "{part}");
        }
    }

    /// The map goes over from its coarse picture to blocks without a step.
    #[test]
    fn the_blocks_come_in_gradually() {
        assert_eq!((share(1.0), share(FROM), share(FULL), share(CLOSEST)), (0.0, 0.0, 1.0, 1.0));
        assert!((share((FROM + FULL) / 2.0) - 0.5).abs() < 1e-9);
    }
}
