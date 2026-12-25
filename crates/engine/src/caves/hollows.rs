//! The caves of the other worlds (generation `world::LANDMARKS` on): great tubes, cracks, vaults and mazes. Each is drawn into a
//! `Carve`, a floor and a roof for every column, so a floor can be a heap of fallen roof one climbs out by; what does not fit
//! its rock is left out, and only what hangs together with its way in is kept. A column becomes one narrow ball (`COLUMN_R`), so
//! every reader sees it as any other cave.
use super::{lerp, wrap, Kind, Probe, Rng, Shape, System, BAND, FLANK, TRIES};
use crate::same::Same;
use crate::world::{mix, unit, Cave, KIND_START};
use glam::DVec3;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::f64::consts::{PI, TAU};

/// A column's ball: it holds its own column's middle and no other's, on the warped grid too (a column is 0.75 to 1.3 m there).
const COLUMN_R: f64 = 0.62;
/// How steep a way down is, metres a metre: a block every second step or so.
const RAMP: f64 = 0.45;
/// Rock over a roof at least, metres; where a way in has less it lies open to the sky.
const COVER: f64 = 4.5;
/// The fewest columns a system has, and the share of its floor one must be able to walk from the way in.
const LEAST: usize = 120;
const WALKED: f64 = 0.5;
/// And from its first door alone, this share.
const FIRST: f64 = 1.0 / 3.0;
/// Head room, layers.
const ROOM: i32 = 2;
/// Clear of a lake's shore, and of a geyser's or a volcano's vent, metres.
const SHORE: f64 = 3.0;
pub(super) const VENT: f64 = 60.0;

/// One column: its floor's and roof's radius; `sky`: open over the floor.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cut {
    lo: f64,
    hi: f64,
    sky: bool,
}

/// A system as it is drawn.
struct Carve {
    cols: BTreeMap<(i32, i32), Cut>,
    axis: Vec<DVec3>,
    /// Where one walks in.
    door: (f64, f64),
    seed: u64,
}

impl Carve {
    fn new(rng: &mut Rng, door: (f64, f64)) -> Carve {
        Carve { cols: BTreeMap::new(), axis: Vec::new(), door, seed: (rng.f() * (1u64 << 52) as f64) as u64 }
    }
    /// A slow noise over the columns, -1..1, `wide` columns a wave.
    fn wave(&self, salt: u64, i: f64, j: f64, wide: f64) -> f64 {
        let (x, y) = (i / wide, j / wide);
        let (a, b) = (x.floor(), y.floor());
        let at = |a: f64, b: f64| unit(mix(self.seed ^ salt << 48 ^ (a as i64 as u64 & 0xff_ffff) << 24 ^ (b as i64 as u64 & 0xff_ffff))) as f64;
        let s = |t: f64| t * t * (3.0 - 2.0 * t);
        let (u, v) = (s(x - a), s(y - b));
        2.0 * ((at(a, b) * (1.0 - u) + at(a + 1.0, b) * u) * (1.0 - v) + (at(a, b + 1.0) * (1.0 - u) + at(a + 1.0, b + 1.0) * u) * v) - 1.0
    }
    fn cut(&mut self, at: (i32, i32), lo: f64, hi: f64, sky: bool) {
        self.cols.entry(at).and_modify(|c| *c = Cut { lo: c.lo.min(lo), hi: c.hi.max(hi), sky: c.sky || sky }).or_insert(Cut { lo, hi, sky });
    }
    /// The columns within r of (x, y), each with its distance as a share of r, the rim ragged by `rough` of it.
    fn disc(&self, x: f64, y: f64, r: f64, rough: f64) -> Vec<((i32, i32), f64)> {
        let m = (r * (1.0 + rough)).ceil() as i32 + 1;
        let (ci, cj) = (x.floor() as i32, y.floor() as i32);
        (-m..=m).flat_map(|a| (-m..=m).map(move |b| (ci + a, cj + b))).filter_map(|(i, j)| {
            let (px, py) = (i as f64 + 0.5, j as f64 + 0.5);
            let t = (px - x).hypot_same(py - y) / (r * (1.0 + rough * self.wave(1, px, py, 5.0)));
            (t < 1.0).then_some(((i, j), t))
        }).collect()
    }
    /// A stretch of passage at (x, y): w wide, h high, a flat floor under an arch.
    fn passage(&mut self, x: f64, y: f64, floor: f64, w: f64, h: f64) {
        for (at, t) in self.disc(x, y, w / 2.0, 0.22) {
            self.cut(at, floor, floor + h * (1.0 - 0.6 * t * t), false);
        }
    }
    /// A hall: a floor with low swells, a ragged dome, and a pillar here and there in a wide one.
    fn hall(&mut self, x: f64, y: f64, floor: f64, w: f64, h: f64) {
        for (at, t) in self.disc(x, y, w / 2.0, 0.16) {
            let (px, py) = (at.0 as f64, at.1 as f64);
            if w > 22.0 && t > 0.4 && t < 0.85 && self.wave(2, px, py, 6.0) > 0.78 {
                continue;
            }
            let dome = (1.0 - t * t).max(0.0).sqrt();
            let lo = floor + 1.2 * self.wave(3, px, py, 9.0).max(0.0) * (1.0 - t);
            self.cut(at, lo, (floor + h * (0.35 + 0.65 * dome) + 0.12 * h * self.wave(4, px, py, 4.0)).max(lo + 2.0), false);
        }
    }
    /// The roof fallen in over (x, y), r across: open to the sky, and what fell a heap on the floor.
    fn fallen(&mut self, x: f64, y: f64, r: f64, heap: f64) {
        for (at, _) in self.disc(x, y, r, 0.25) {
            if let Some(c) = self.cols.get_mut(&at) {
                c.sky = true;
            }
        }
        for (at, t) in self.disc(x, y, r * 1.5, 0.1) {
            if let Some(c) = self.cols.get_mut(&at) {
                c.lo += heap * (1.0 - t);
            }
        }
    }
}

/// The ground from a column's view, as `Probe` gives it.
impl Probe<'_> {
    /// The ground's radius at (i, j); past the face's edge, where nothing is dug, the edge's (a net of a small moon reaches further
    /// than a map's cells fold).
    fn over(&self, i: f64, j: f64) -> f64 {
        let n = self.b.n as f64 - 1.0;
        self.r(i.clamp(1.0, n), j.clamp(1.0, n))
    }
    /// Whether a hollow may be dug in column (i, j) between radii `lo` and `hi`: its rock is the kind's, no seam, lake or vent by.
    fn takes(&mut self, i: i32, j: i32, lo: f64, hi: f64, kind: &Kind) -> bool {
        let (x, y) = (i as f64 + 0.5, j as f64 + 0.5);
        if self.off(x, y, 0.0) || self.flooded(i, j) {
            return false;
        }
        // (a floor under a lake's level needs rock between the two)
        if let Some(s) = self.shore.filter(|&s| lo < s + 1.0) {
            if (-1..=1).flat_map(|a| (-1..=1).map(move |d| (i + 3 * a, j + 3 * d))).any(|(x, y)| self.ground(x, y) < s) {
                return false;
            }
        }
        let ground = self.ground(i, j);
        if self.shore.is_some_and(|s| ground < s + SHORE) || lo < self.b.layer_r(3.0) || self.b.sea_under().is_some_and(|s| lo < s + SHORE) {
            return false;
        }
        if kind.whole() {
            return true;
        }
        let rock = self.rock(i, j);
        let top = hi.min(ground - BAND);
        kind.provinces.contains(&rock.province) && (lo >= top || (0..=((top - lo) / 2.0) as i32).all(|n| kind.hosts.contains(&self.b.rock(rock, (lo + 0.5 + 2.0 * n as f64) as f32, 0))))
    }
}

/// The system near (i, j) of one of this file's shapes.
pub(super) fn make(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, i: f64, j: f64, out: &mut Vec<System>) {
    let carve = match kind.shape {
        Shape::Flow => flow(p, kind, rng, i, j),
        Shape::Crack => crack(p, kind, rng, i, j),
        Shape::Vault => vault(p, kind, rng, i, j),
        Shape::Maze => maze(p, kind, rng, i, j),
        _ => None,
    };
    if let Some(s) = carve.and_then(|c| settle(p, kind, k, c)) {
        out.push(s);
    }
}

const SIDES: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// The system of a drawing: what its rock allows, in whole layers, as far as it hangs together with its door.
fn settle(p: &mut Probe, kind: &Kind, k: u8, c: Carve) -> Option<System> {
    let b = p.b;
    let vents: Vec<(f64, f64, f64)> = p.vents.clone();
    let mut cols: BTreeMap<(i32, i32), (i32, i32, bool)> = BTreeMap::new();
    for (&(i, j), cut) in &c.cols {
        if p.off(i as f64 + 0.5, j as f64 + 0.5, 0.0) {
            continue;
        }
        let ground = p.ground(i, j);
        if vents.iter().any(|v| (v.0 - i as f64).hypot_same(v.1 - j as f64) < v.2) {
            continue;
        }
        // (a thin roof is no roof: it fell in)
        let top = b.first_air(ground);
        let sky = cut.sky || cut.hi > ground - COVER || top - (b.layer_of(cut.hi).round() as i32) < 4;
        let hi = if sky { ground + 2.0 } else { cut.hi };
        if cut.lo > ground - 0.5 || !p.takes(i, j, cut.lo, hi, kind) {
            continue;
        }
        let (lo, hi) = (b.layer_of(cut.lo).round() as i32, b.layer_of(hi).round() as i32);
        if lo < top && (hi - lo >= ROOM || sky && hi > lo) {
            // (an earlier cave there: into it on a level, or well over or under it; else rock is left between)
            if let Some(o) = p.dug.get(&(i, j)) {
                if (o.0 - lo).abs() > 1 && lo - o.1 < 3 && o.0 - hi < 3 {
                    continue;
                }
            }
            cols.insert((i, j), (lo, hi, sky));
        }
    }
    // its doors: every column open to the sky that is a step down from the ground by it
    let top = |p: &mut Probe, i: i32, j: i32| b.first_air(p.ground(i, j));
    let doors: Vec<(i32, i32)> = cols.keys().copied().filter(|&(i, j)| {
        let (lo, _, sky) = cols[&(i, j)];
        sky && SIDES.iter().any(|s| cols.get(&(i + s.0, j + s.1)).is_none_or(|c| !c.2) && (top(p, i + s.0, j + s.1) - lo).abs() <= 1)
    }).collect();
    // what one walks from there, and all the air that joins it
    let spread = |from: &[(i32, i32)], joins: &dyn Fn((i32, i32, bool), (i32, i32, bool)) -> bool| {
        let mut seen: BTreeSet<(i32, i32)> = from.iter().copied().collect();
        let mut todo: VecDeque<(i32, i32)> = from.iter().copied().collect();
        while let Some(q) = todo.pop_front() {
            for s in SIDES {
                let n = (q.0 + s.0, q.1 + s.1);
                if cols.get(&n).is_some_and(|&o| joins(cols[&q], o)) && seen.insert(n) {
                    todo.push_back(n);
                }
            }
        }
        seen
    };
    let step = |a: (i32, i32, bool), o: (i32, i32, bool)| (a.0 - o.0).abs() <= 1 && a.1.min(o.1) - a.0.max(o.0) >= ROOM;
    let walked = spread(&doors, &step);
    let mut air: BTreeSet<(i32, i32)> = BTreeSet::new();
    // (what its rock cut off is left out, unless it is a cave of its own)
    for &d in &doors {
        if !air.contains(&d) {
            let part = spread(&[d], &|a, o| a.1.min(o.1) > a.0.max(o.0));
            if part.len() >= LEAST {
                air.extend(part);
            }
        }
    }
    let floor = air.iter().filter(|q| cols[q].1 - cols[q].0 >= ROOM).count();
    let walked = walked.iter().filter(|q| air.contains(q)).count();
    if air.is_empty() || (walked as f64) < WALKED * floor as f64 {
        return None;
    }
    // (the door most of it is walked from; of those, the one nearest to where it was drawn)
    let far = |q: &(i32, i32)| (q.0 as f64 - c.door.0).hypot_same(q.1 as f64 - c.door.1);
    let mut best: Option<(usize, (i32, i32))> = None;
    let mut seen: BTreeSet<(i32, i32)> = BTreeSet::new();
    for &d in doors.iter().filter(|q| air.contains(q)) {
        if !seen.contains(&d) {
            let part = spread(&[d], &step);
            let near = doors.iter().copied().filter(|q| part.contains(q) && air.contains(q)).min_by(|a, b| far(a).total_cmp(&far(b)))?;
            if best.is_none_or(|b| part.len() > b.0) {
                best = Some((part.len(), near));
            }
            seen.extend(part);
        }
    }
    let (most, first) = best?;
    if (most as f64) < FIRST * floor as f64 {
        return None;
    }
    if b.gen >= KIND_START {
        fallen(p, kind, &mut cols, &mut air);
    }
    for q in &air {
        let (lo, hi, _) = cols[q];
        let o = p.dug.entry(*q).or_insert((lo, hi));
        *o = (o.0.min(lo), o.1.max(hi));
    }
    let face = p.face;
    let ball = |(i, j): (i32, i32)| {
        let (lo, hi, _) = cols[&(i, j)];
        let h = (hi - lo) as f64 / 2.0;
        Cave { face, at: DVec3::new(i as f64 + 0.5, j as f64 + 0.5, lo as f64 + h), r: COLUMN_R, h, floor: h, kind: k }
    };
    let balls: Vec<Cave> = air.iter().map(|&q| ball(q)).collect();
    let door = DVec3::new(first.0 as f64 + 0.5, first.1 as f64 + 0.5, b.layer_r(cols[&first].0 as f64));
    Some(System { kind: k, face, axis: c.axis, openings: Vec::new(), balls, halls: Vec::new(), mouths: vec![(door, 0..0)] })
}

/// What is left of a roof that nothing holds up fell in: a piece of rock over this cave's air, or left of an earlier one's roof or between
/// the two, that joins side by side to no rock that goes down, is air too. A column that may not open (a soil that is not to be
/// cut) is left standing whole.
fn fallen(p: &mut Probe, kind: &Kind, cols: &mut BTreeMap<(i32, i32), (i32, i32, bool)>, air: &mut BTreeSet<(i32, i32)>) {
    let b = p.b;
    let beside = |q: (i32, i32)| SIDES.map(|s| (q.0 + s.0, q.1 + s.1));
    // a column's rock from below, [from, to), the first of it for ever down, and the air under each of the others
    type Rock = Vec<(i32, i32, i32)>;
    let own: BTreeMap<(i32, i32), (i32, i32)> = air.iter().map(|q| (*q, (cols[q].0, cols[q].1))).collect();
    let mut known: BTreeMap<(i32, i32), Rock> = BTreeMap::new();
    let mut rock = |p: &mut Probe, q: (i32, i32)| -> Rock {
        known.entry(q).or_insert_with(|| {
            let top = b.first_air(p.ground(q.0, q.1));
            let mut spans: Vec<(i32, i32)> = own.get(&q).into_iter().chain(p.dug.get(&q)).copied().collect();
            spans.sort_unstable();
            let (mut out, mut from, mut under) = (Vec::new(), i32::MIN, i32::MIN);
            for (lo, hi) in spans {
                if lo > from {
                    out.push((from, lo.min(top), under));
                    under = lo;
                }
                from = from.max(hi);
            }
            out.push((from, top, under));
            out.retain(|r| r.0 < r.1);
            out
        }).clone()
    };
    let starts: BTreeSet<(i32, i32)> = air.iter().flat_map(|&q| beside(q).into_iter().chain([q])).collect();
    let (mut seen, mut loose) = (BTreeSet::new(), Vec::new());
    for start in starts {
        for r in rock(p, start) {
            if r.0 == i32::MIN || !seen.insert((start, r)) {
                continue;
            }
            let (mut piece, mut held, mut n) = (vec![(start, r)], false, 0);
            while n < piece.len() {
                let (q, r) = piece[n];
                n += 1;
                for o in beside(q) {
                    for s in rock(p, o).into_iter().filter(|s| s.0 < r.1 && r.0 < s.1) {
                        held |= s.0 == i32::MIN;
                        if s.0 != i32::MIN && seen.insert((o, s)) {
                            piece.push((o, s));
                        }
                    }
                }
            }
            if !held {
                loose.extend(piece);
            }
        }
    }
    for (q, (from, to, lo)) in loose {
        let ground = p.ground(q.0, q.1);
        let open = to == b.first_air(ground);
        if p.dug.contains_key(&q) || !open || p.takes(q.0, q.1, b.layer_r(lo as f64), ground + 2.0, kind) {
            // (what lies over a piece between two caves is air up to the other's roof)
            let hi = if open { b.layer_of(ground + 2.0).round() as i32 } else { own.get(&q).into_iter().chain(p.dug.get(&q)).map(|s| s.1).max().unwrap_or(to).max(from) };
            let was = cols.get(&q).copied().filter(|_| air.contains(&q)).unwrap_or((lo, hi, open));
            cols.insert(q, (was.0.min(lo), was.1.max(hi), was.2 || open));
            air.insert(q);
        } else {
            air.remove(&q);
        }
    }
}

/// `f` made walkable: raised where it falls or climbs faster than `RAMP` a step of `step` metres.
fn eased(f: &mut [f64], step: f64) {
    for n in 1..f.len() {
        f[n] = f[n].max(f[n - 1] - RAMP * step);
    }
    for n in (1..f.len()).rev() {
        f[n - 1] = f[n - 1].max(f[n] - RAMP * step);
    }
}

/// A great lava tube: from the high end of its flow down the slope, wide and tall, under a roof that has fallen in here and
/// there. Along one side of each such place the rubble climbs from the tube's floor to the ground: the ways down.
fn flow(p: &mut Probe, kind: &Kind, rng: &mut Rng, i: f64, j: f64) -> Option<Carve> {
    let (w0, h0, len) = (lerp(rng, kind.width), lerp(rng, kind.height), lerp(rng, kind.length));
    let roof = kind.depth[0] + rng.f() * (kind.depth[1] - kind.depth[0] - h0).clamp(0.0, 4.0);
    let mid = roof + h0 / 2.0;
    let (gx, gy) = p.grad_over(i, j, FLANK);
    let a0 = if gx.hypot_same(gy) > 0.004 { (-gy).atan2_same(-gx) } else { rng.f() * TAU };
    let (ph, ph2) = (rng.f() * TAU, rng.f() * TAU);
    // up the slope to its high end, and down it to its low one
    let mut line: Vec<(f64, f64, f64)> = Vec::new();
    for (up, part) in [(true, 0.4), (false, 1.0)] {
        let sign = if up { 1.0 } else { -1.0 };
        let (mut x, mut y, mut a) = (i, j, if up { a0 + PI } else { a0 });
        let mut n = 0;
        while (line.len() as f64) < len * part {
            // (nor back on to itself, where the ground has a low place)
            let back = line.iter().take((line.len() as f64 - 3.0 * w0).max(0.0) as usize).step_by(4).any(|q| (q.0 - x).hypot_same(q.1 - y) < 2.0 * w0);
            if p.off(x, y, w0) || back || !kind.whole() && !p.host(x, y, mid, kind) {
                break;
            }
            if n > 0 || up {
                line.push((x, y, a));
            }
            let (gx, gy) = p.grad_over(x, y, FLANK);
            // along the slope where the ground has one, straight on over level ground, always winding a little
            let pull = (gx.hypot_same(gy) / 0.05).min(1.0) * 0.06;
            a += wrap((sign * gy).atan2_same(sign * gx) - a).clamp(-pull, pull) + 0.018 * (n as f64 / 37.0 + ph).sin_same();
            (x, y, n) = (x + a.cos_same(), y + a.sin_same(), n + 1);
        }
        if up {
            line.reverse();
            line.iter_mut().for_each(|q| q.2 += PI);
        }
    }
    // (long enough for a way down and a hall's length beyond it)
    let run = (roof + h0 * 0.9) / RAMP;
    if (line.len() as f64) < run + 2.0 * w0 {
        return None;
    }
    let mut f: Vec<f64> = line.iter().map(|q| p.over(q.0, q.1) - roof - h0).collect();
    eased(&mut f, 1.0);
    let mut c = Carve::new(rng, (line[0].0, line[0].1));
    let wide = |s: usize| w0 * (1.0 + 0.16 * (s as f64 / 33.0 + ph2).sin_same());
    for (s, &(x, y, _)) in line.iter().enumerate() {
        c.axis.push(DVec3::new(x, y, f[s]));
        for (at, t) in c.disc(x, y, wide(s) / 2.0, 0.08) {
            // (the last of the lava set level, a bench along either wall)
            let lo = f[s] + if t > 0.78 { 1.0 } else { 0.0 };
            c.cut(at, lo, f[s] + h0 * (1.0 - 0.75 * t * t), false);
        }
    }
    // the falls: the first near the high end
    let mut at = w0 * 0.6;
    let mut first = true;
    while at + run + w0 * 0.6 < line.len() as f64 {
        let (s0, s1) = (at as usize, (at + run) as usize);
        let side = if rng.f() < 0.5 { 1.0 } else { -1.0 };
        for (s, &(x, y, a)) in line.iter().enumerate().take(s1 + 1).skip(s0) {
            let t = (s - s0) as f64 / (s1 - s0) as f64;
            let (nx, ny) = (-a.sin_same() * side, a.cos_same() * side);
            let r = wide(s) / 2.0 * (0.9 + 0.25 * (PI * t).sin_same());
            let g = p.over(x, y);
            // (open from wall to wall in the middle, narrowing to its ends)
            for (q, _) in c.disc(x, y, r * (0.55 + 0.45 * (PI * t).sin_same()), 0.1) {
                let e = (q.0 as f64 + 0.5 - x) * nx + (q.1 as f64 + 0.5 - y) * ny;
                let u = (q.0 as f64 + 0.5 - x) * a.cos_same() + (q.1 as f64 + 0.5 - y) * a.sin_same();
                if u.abs() > 0.75 {
                    continue;
                }
                // the rubble on its side: from the ground at the high end to the tube's floor
                let g = g.min(p.ground(q.0, q.1));
                let heap = if e > 0.15 * r { g - 0.5 - t * (g - 0.5 - f[s]) } else { f[s] + ((e / r + 0.5).max(0.0) * 3.0).min(2.0) };
                let e = c.cols.entry(q).or_insert(Cut { lo: heap, hi: heap + 3.0, sky: true });
                *e = Cut { lo: if e.sky { e.lo.min(heap) } else { heap }, hi: e.hi, sky: true };
            }
            if s == s0 && first {
                c.door = (x + nx * r * 0.45, y + ny * r * 0.45);
                first = false;
            }
        }
        at += run + kind.skylight * (0.7 + 0.6 * rng.f());
    }
    Some(c)
}

/// A crack in ice or rock pulled apart: long, in straight runs with kinks, its floor sloping in from the ground at either end to
/// its deepest, its walls drawing together downward. Part of it is roofed over again (`open`: the share that is not), and at the foot of it hollows
/// lead off.
fn crack(p: &mut Probe, kind: &Kind, rng: &mut Rng, i: f64, j: f64) -> Option<Carve> {
    let (w0, deep, len) = (lerp(rng, kind.width), lerp(rng, kind.height), lerp(rng, kind.length));
    let len = len.max(2.6 * deep / RAMP);
    let (mut a, mut x, mut y) = (rng.f() * TAU, i, j);
    let (mut line, mut turn, mut a1) = (Vec::new(), 0.0, a);
    // (half a metre a step; along the contour rather than across a cliff)
    for s in 0..(2.0 * len) as usize {
        if s as f64 >= turn {
            turn = s as f64 + 2.0 * (12.0 + 26.0 * rng.f());
            a1 = a + (rng.f() - 0.5) * 1.1;
        }
        if p.off(x, y, w0) {
            break;
        }
        line.push((x, y, a));
        a += (a1 - a).clamp(-0.12, 0.12);
        (x, y) = (x + 0.5 * a.cos_same(), y + 0.5 * a.sin_same());
    }
    let n = line.len();
    if (n as f64) < 4.0 * deep / RAMP {
        return None;
    }
    let ph = rng.f() * TAU;
    let g: Vec<f64> = line.iter().map(|q| p.over(q.0, q.1)).collect();
    let mut f: Vec<f64> = (0..n).map(|s| {
        // (a sea under the ice stays under it)
        let most = p.b.sea_under().map_or(deep, |l| (g[s] - l - 2.0 * SHORE).clamp(0.0, deep));
        let d = most * (0.86 + 0.14 * (s as f64 / 47.0 + ph).sin_same());
        g[s] - 0.6 - d.min(RAMP * 0.5 * s.min(n - 1 - s) as f64)
    }).collect();
    eased(&mut f, 0.5);
    let mut c = Carve::new(rng, (line[0].0, line[0].1));
    // the bridged stretches
    let period = 2.0 * (30.0 + 40.0 * rng.f());
    let phase = rng.f() * period;
    let bridged = |s: usize| (s as f64 + phase).rem_euclid(period) > period * kind.open && g[s] - f[s] > 9.5;
    for (s, &(x, y, a)) in line.iter().enumerate() {
        if s % 2 == 0 {
            c.axis.push(DVec3::new(x, y, f[s]));
        }
        let down = g[s] - f[s];
        let tip = (s.min(n - 1 - s) as f64 / 24.0).min(1.0);
        // half its width at the ground and at its foot
        let (top, foot) = ((w0 / 2.0 * (0.45 + 0.55 * tip)).max(1.6), (w0 * 0.24).max(1.6));
        let roofed = bridged(s);
        let m = top.ceil() as i32 + 2;
        let (nx, ny) = (-a.sin_same(), a.cos_same());
        for (di, dj) in (-m..=m).flat_map(|u| (-m..=m).map(move |v| (u, v))) {
            let q = (x.floor() as i32 + di, y.floor() as i32 + dj);
            let (px, py) = (q.0 as f64 + 0.5, q.1 as f64 + 0.5);
            let (u, e) = ((px - x) * a.cos_same() + (py - y) * a.sin_same(), ((px - x) * nx + (py - y) * ny).abs());
            // (ragged walls: each block of ice broke off on its own)
            let e = (e + 0.8 * c.wave(5, px, py, 3.0)).max(0.0);
            if u.abs() > 0.8 || e >= top {
                continue;
            }
            let lo = if e <= foot { f[s] } else { f[s] + down * ((e - foot) / (top - foot).max(0.5)).powi_same(2) };
            if roofed {
                // under a bridge it narrows upward too
                let hi = (g[s] - (down * 0.46).clamp(COVER + 0.2, 6.0)).min(f[s] + 3.0 + (down - 9.0).max(0.0) * (1.0 - (e / top).powi_same(2)));
                if hi - lo >= 2.0 {
                    c.cut(q, lo, hi, false);
                }
            } else {
                c.cut(q, lo, g[s] + 2.0, true);
            }
        }
    }
    // the hollows: off the foot of the deep part, to either side
    if kind.hall[1] > 0.0 {
        let mut s = n / 5;
        while s < n * 4 / 5 {
            let (x, y, a) = line[s];
            let (w, h) = (lerp(rng, kind.hall), lerp(rng, kind.hall_height));
            if g[s] - f[s] > h + COVER + 2.0 {
                let b = a + if rng.f() < 0.5 { 1.0 } else { -1.0 } * (PI / 2.0 + (rng.f() - 0.5) * 0.6);
                let d = w / 2.0 + w0 * 0.3 + 2.0 + 6.0 * rng.f();
                for t in 0..=(d as usize) {
                    c.passage(x + b.cos_same() * t as f64, y + b.sin_same() * t as f64, f[s], 4.5, 3.5);
                }
                c.hall(x + b.cos_same() * d, y + b.sin_same() * d, f[s], w, h);
            }
            s += 2 * (kind.skylight * (0.7 + 0.6 * rng.f())) as usize;
        }
    }
    Some(c)
}

/// A way in on open ground near (i, j): the place, its heading (up the slope, so the roof is soon thick) and the metres of ramp
/// down to `deep` under the ground.
fn way_in(p: &mut Probe, kind: &Kind, rng: &mut Rng, i: f64, j: f64, deep: f64) -> Option<(f64, f64, f64)> {
    for _ in 0..TRIES {
        let reach = kind.spacing as f64 * 0.4;
        let (i, j, any) = (i + (rng.f() * 2.0 - 1.0) * reach, j + (rng.f() * 2.0 - 1.0) * reach, rng.f() * TAU);
        if p.off(i, j, 1.0) {
            continue;
        }
        let (gx, gy) = p.grad_over(i, j, FLANK);
        let a = if gx.hypot_same(gy) > 0.03 { gy.atan2_same(gx) } else { any };
        let run = deep / RAMP;
        let end = (i + run * a.cos_same(), j + run * a.sin_same());
        if !p.off(end.0, end.1, 1.0) && gx.hypot_same(gy) < 0.8 && (kind.whole() || p.host(end.0, end.1, deep, kind)) {
            return Some((i, j, a));
        }
    }
    None
}

/// A ramp from the ground at (i, j) along `a` to `deep` under it, w wide and h high past its open mouth; where it ends and its floor.
fn ramp(p: &mut Probe, c: &mut Carve, (i, j, a): (f64, f64, f64), deep: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
    let (mut x, mut y, mut a1, mut f, mut s) = (i, j, a, p.over(i, j) - 0.8, 0.0);
    while p.over(x, y) - f < deep && s < 3.0 * deep / RAMP {
        c.passage(x, y, f, w * (1.0 + 0.5 * (1.0 - s / 12.0).max(0.0)), h);
        c.axis.push(DVec3::new(x, y, f));
        a1 = a + 0.5 * (s / 14.0).sin_same();
        (x, y) = (x + a1.cos_same(), y + a1.sin_same());
        (f, s) = (f - RAMP, s + 1.0);
    }
    (x, y, a1, f)
}

/// Halls in a row under the ground, passages between them, the roof of some fallen in (`open`: the share): the way in is a ramp.
fn vault(p: &mut Probe, kind: &Kind, rng: &mut Rng, i: f64, j: f64) -> Option<Carve> {
    let (w, h) = (lerp(rng, kind.width), lerp(rng, kind.height));
    let deep = lerp(rng, [kind.depth[0] + kind.hall_height[0], kind.depth[1]]);
    let door = way_in(p, kind, rng, i, j, deep)?;
    let mut c = Carve::new(rng, (door.0, door.1));
    let (x, y, a, f) = ramp(p, &mut c, door, deep, w, h);
    let mut todo = vec![(x, y, a, f, lerp(rng, kind.length), 1)];
    let mut first = true;
    while let Some((mut x, mut y, mut a, mut f, len, sides)) = todo.pop() {
        let mut gone = 0.0;
        while gone < len {
            // the hall, as big as its place allows
            let (hw, hh) = (lerp(rng, kind.hall), lerp(rng, kind.hall_height).min(p.over(x, y) - f - COVER - 1.0));
            let (hx, hy) = (x + a.cos_same() * hw / 2.0, y + a.sin_same() * hw / 2.0);
            for t in 0..=(hw / 2.0) as usize {
                c.passage(x + a.cos_same() * t as f64, y + a.sin_same() * t as f64, f, w, h);
            }
            if hh >= 3.0 {
                c.hall(hx, hy, f, hw, hh);
                c.axis.push(DVec3::new(hx, hy, f));
                // (the first is always open, where a kind has such: its light shows from the ramp)
                if kind.open > 0.0 && (first || rng.f() < kind.open) {
                    let r = lerp(rng, kind.shaft).min(hw * 0.7) / 2.0;
                    let off = 0.25 * hw * rng.f();
                    let t = rng.f() * TAU;
                    c.fallen(hx + off * t.cos_same(), hy + off * t.sin_same(), r, (0.4 * hh).min(r * 1.5 * RAMP * 1.6));
                }
                first = false;
            }
            if sides > 0 && rng.f() < 0.45 {
                let b = a + if rng.f() < 0.5 { 1.0 } else { -1.0 } * (1.2 + 0.5 * rng.f());
                todo.push((hx + b.cos_same() * hw * 0.42, hy + b.sin_same() * hw * 0.42, b, f, len * 0.35, 0));
            }
            // on to the next, a little up or down
            let b = a + (rng.f() - 0.5) * 1.4;
            (x, y) = (hx + b.cos_same() * hw * 0.42, hy + b.sin_same() * hw * 0.42);
            let gap = 8.0 + 14.0 * rng.f();
            let to = (p.over(x + gap * b.cos_same(), y + gap * b.sin_same()) - deep).clamp(f - 0.3 * gap, f + 0.3 * gap);
            let (f0, mut t) = (f, 0.0);
            while t < gap {
                f = f0 + (to - f0) * t / gap;
                c.passage(x, y, f, w, h);
                (x, y, t) = (x + b.cos_same(), y + b.sin_same(), t + 1.0);
            }
            f = to;
            a = b;
            gone += hw + gap;
        }
    }
    Some(c)
}

/// Passages along two sets of joints that cross, as a liquid widened them, or the pores of a sponge (`slope`: how much the
/// crossings lie higher and lower, metres): a net with loops, small halls at some crossings, `open` of them to the sky.
fn maze(p: &mut Probe, kind: &Kind, rng: &mut Rng, i: f64, j: f64) -> Option<Carve> {
    let (w, h) = (lerp(rng, kind.width), lerp(rng, kind.height));
    let deep = lerp(rng, [kind.depth[0] + h, kind.depth[1]]);
    let door = way_in(p, kind, rng, i, j, deep)?;
    let mut c = Carve::new(rng, (door.0, door.1));
    let (x, y, a, f) = ramp(p, &mut c, door, deep, w, h);
    // the net: crossings `cell` apart in the ramp's own direction, moved about, over a square `length` wide
    let cell = kind.skylight;
    let half = ((lerp(rng, kind.length) / cell / 2.0).round() as i32).max(1);
    let skew = PI / 2.0 + (rng.f() - 0.5) * 0.5;
    let (u, v) = ((a.cos_same(), a.sin_same()), ((a + skew).cos_same(), (a + skew).sin_same()));
    let loose = if kind.slope > 1.5 { 0.3 } else { 0.12 };
    let mut nodes: BTreeMap<(i32, i32), (f64, f64, f64)> = BTreeMap::new();
    for m in 0..=2 * half {
        for n in -half..=half {
            let (dx, dy, dz) = (rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5);
            let at = if (m, n) == (0, 0) { (x, y, f) } else {
                let (s, t) = ((m as f64 + 2.0 * loose * dx) * cell, (n as f64 + 2.0 * loose * dy) * cell);
                let (nx, ny) = (x + s * u.0 + t * v.0, y + s * u.1 + t * v.1);
                // (level where the liquid stood; a sponge's pores follow its ground)
                let level = if kind.slope > 1.5 { p.over(nx, ny) - deep } else { f };
                (nx, ny, level + 2.0 * kind.slope * dz)
            };
            nodes.insert((m, n), at);
        }
    }
    let mut lines = Vec::new();
    for &(m, n) in nodes.keys() {
        for (o, keep) in [((m + 1, n), 0.8), ((m, n + 1), 0.62)] {
            let roll = rng.f();
            if nodes.contains_key(&o) && (roll < keep || (m, n) == (0, 0)) {
                lines.push(((m, n), o));
            }
        }
    }
    for (from, to) in lines {
        let (q, o) = (nodes[&from], nodes[&to]);
        let d = (o.0 - q.0).hypot_same(o.1 - q.1);
        let (sw, bend) = (w * (0.75 + 0.5 * rng.f()), (rng.f() - 0.5) * 0.25 * d);
        for s in 0..=d as usize {
            let t = s as f64 / d;
            let b = bend * (PI * t).sin_same();
            let (x, y) = (q.0 + (o.0 - q.0) * t - (o.1 - q.1) / d * b, q.1 + (o.1 - q.1) * t + (o.0 - q.0) / d * b);
            // (a passage is lowest in no place: straight from the one crossing's floor to the other's)
            c.passage(x, y, q.2 + (o.2 - q.2) * t, sw, h * (0.85 + 0.3 * (PI * t).sin_same()));
        }
    }
    for (&at, &(x, y, f)) in &nodes {
        let (hall, open) = (rng.f() < 0.4, rng.f() < kind.open);
        let (hw, hh) = (lerp(rng, kind.hall), lerp(rng, kind.hall_height));
        c.axis.push(DVec3::new(x, y, f));
        if at != (0, 0) && (hall || open) {
            c.hall(x, y, f, hw, hh.min(p.over(x, y) - f - COVER));
        }
        if at != (0, 0) && open {
            c.fallen(x, y, lerp(rng, kind.shaft) / 2.0, 1.5);
        }
    }
    Some(c)
}

#[cfg(test)]
#[path = "hollows_tests.rs"]
mod tests;
