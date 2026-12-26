//! Titan's floods (the developer, 2026-12-24: storms that flood the river valleys, so you choose with care where you build). A storm gathers over
//! one of the canyons that run down to her seas, methane pours off the high ground, and the river in it rises some metres, stands and
//! drains again. Only the ground a valley's map marks from the start is ever under it (the rule the vents go by, `vents`), and there only
//! what stands lower than `MOST` over the seas' level.
//!
//! Read off the finished map (`of`), so a world from before the floods has them too. When each comes is a schedule of the map's seed and the
//! clock, as the vents': nothing of it is sent or saved. No liquid is simulated: the surface is the lakes' own, lifted in the valley
//! (`World::fluid_surface`; drawn by shader_water.wgsl), and nothing at the mouth, where it runs out into the sea.
use crate::bake::grid::Grid;
use crate::bake::{titan, Map};
use crate::world::{Block, FxMap};
use glam::{DVec3, IVec3};

/// Each valley floods once in each window of this many seconds.
pub const EVERY_S: f64 = 7200.0;
/// The storm gathers over it this long before it rises, s; it rises, stands and drains for so long.
pub const WARN_S: f64 = 300.0;
pub const RISE_S: f64 = 120.0;
pub const STAND_S: f64 = 240.0;
pub const DRAIN_S: f64 = 300.0;
/// The least and the most a river rises over the seas' level, m. Every other ground on Titan stands higher (`titan::DRY`).
pub const LEAST: f64 = 3.5;
pub const MOST: f64 = 6.0;
/// Over this many metres on from where it is level with the sea (`Valley::flat`) a flood reaches its height.
pub const SLOPE_M: f64 = 130.0;
/// The most valleys a world has: the drawing's table.
pub const VALLEYS: usize = 32;
/// Liquid narrower than twice this is a river, m; a river shorter than the second is none. How far on from a mouth lies another.
const NARROW_M: f64 = 26.0;
const SHORT_M: f64 = 160.0;
const APART_M: f64 = 90.0;

/// A valley that floods.
#[derive(Clone, Debug, PartialEq)]
pub struct Valley {
    /// Where it meets the sea: one place, or two (else the same twice). So far from either it is level with it, m.
    pub mouths: [DVec3; 2],
    pub flat: f64,
    /// The valleys whose low ground meets this one's flood with it: the first of them, by whose number they go.
    pub with: usize,
    pub mid: DVec3,
    /// The marked ground's farthest from the middle, m.
    pub reach: f64,
    /// Points on the marked ground's edge, some metres apart, for the map.
    pub edge: Vec<DVec3>,
}

/// A map's valleys, the longest first, and the map cells each marks.
#[derive(Clone, Debug, Default)]
pub struct Floods {
    pub valleys: Vec<Valley>,
    cells: FxMap<u32, u8>,
    m: usize,
}

/// The open sea's number among the valleys' (`of`).
const SEA: u8 = u8::MAX;

fn beside(g: &Grid, c: u32) -> [u32; 4] {
    let (f, i, j) = g.fij(c);
    [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)].map(|(a, b)| {
        let (x, y) = (i as i64 + a, j as i64 + b);
        if (0..g.m as i64).contains(&x) && (0..g.m as i64).contains(&y) { g.idx(f, x as usize, y as usize) } else { g.locate(g.dir_at(f, x as f64 + 0.5, y as f64 + 0.5)) }
    })
}

/// The eight cells round `c`: a flood goes through a corner too.
fn round(g: &Grid, c: u32) -> [u32; 8] {
    let (f, i, j) = g.fij(c);
    [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1)].map(|(a, b)| {
        let (x, y) = (i as i64 + a, j as i64 + b);
        if (0..g.m as i64).contains(&x) && (0..g.m as i64).contains(&y) { g.idx(f, x as usize, y as usize) } else { g.locate(g.dir_at(f, x as f64 + 0.5, y as f64 + 0.5)) }
    })
}

/// Steps from the cells of `from` over cells `on` says, up to `most`: each cell reached and how far.
fn spread(g: &Grid, from: impl Iterator<Item = u32>, most: u32, on: impl Fn(u32) -> bool) -> FxMap<u32, u32> {
    let mut far: FxMap<u32, u32> = from.map(|c| (c, 0)).collect();
    let mut now: Vec<u32> = far.keys().copied().collect();
    now.sort_unstable();
    for s in 1..=most {
        let mut next = Vec::new();
        for c in now {
            for o in beside(g, c) {
                if !far.contains_key(&o) && on(o) {
                    far.insert(o, s);
                    next.push(o);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        now = next;
    }
    far
}

/// The valleys of a map; none on any but Titan's.
pub fn of(map: &Map) -> Floods {
    if !titan::is(map.version) {
        return Floods::default();
    }
    let m = map.m as usize;
    let r = crate::vents::radius(map);
    let g = Grid::bare(m, r);
    let cell = r * std::f64::consts::FRAC_PI_2 / m as f64;
    let steps = |len: f64| (len / cell).round().max(1.0) as u32;
    let at = |c: u32| { let (f, i, j) = g.fij(c); g.dir_at(f, i as f64 + 0.5, j as f64 + 0.5) };
    let wet = |c: u32| (map.h[c as usize] as f64) < titan::LEVEL;
    // the open sea: liquid far from any shore, and all within that of it. What is left is narrow
    let all: Vec<u32> = (0..map.h.len() as u32).filter(|c| wet(*c)).collect();
    let shore = all.iter().copied().filter(|&c| beside(&g, c).iter().any(|&o| !wet(o)));
    let n = steps(NARROW_M);
    let deep = spread(&g, shore, u32::MAX, wet);
    let open = spread(&g, all.iter().copied().filter(|c| deep.get(c).is_none_or(|d| *d >= n)), n + 1, wet);
    let mut seen: FxMap<u32, ()> = Default::default();
    let mut found: Vec<(f64, Vec<u32>)> = Vec::new();
    for &c in all.iter().filter(|c| !open.contains_key(c)) {
        if seen.contains_key(&c) {
            continue;
        }
        let part = spread(&g, std::iter::once(c), u32::MAX, |o| wet(o) && !open.contains_key(&o));
        seen.extend(part.keys().map(|k| (*k, ())));
        let mut line: Vec<u32> = part.into_keys().collect();
        line.sort_unstable();
        // (a pond meets no sea, a cove goes nowhere)
        let meets = line.iter().copied().filter(|c| beside(&g, *c).iter().any(|o| open.contains_key(o)));
        let Some(first) = meets.clone().next() else { continue };
        let long = line.iter().map(|c| at(*c).distance(at(first)) * r).fold(0.0, f64::max);
        if long >= SHORT_M {
            found.push((long, line));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1[0].cmp(&b.1[0])));
    found.truncate(VALLEYS);
    // each river's low ground: all that is nearer to it than to another or to the open sea, as the liquid would go, ponds and coves too
    let low = |c: u32| !open.contains_key(&c) && (map.h[c as usize] as f64) < titan::LEVEL + MOST + 1.0;
    let mut cells: FxMap<u32, u8> = Default::default();
    let mut now: Vec<(u32, u8)> = found.iter().enumerate().flat_map(|(k, f)| f.1.iter().map(move |c| (*c, k as u8))).collect();
    let mut sea: Vec<u32> = open.keys().copied().filter(|c| round(&g, *c).iter().any(|o| low(*o))).collect();
    sea.sort_unstable();
    now.extend(sea.into_iter().map(|c| (c, SEA)));
    cells.extend(now.iter().copied());
    while !now.is_empty() {
        let mut next = Vec::new();
        for (c, k) in now {
            for o in round(&g, c) {
                // (and the walls round it: halfway up to a high cell the ground is low yet)
                if !cells.contains_key(&o) && !open.contains_key(&o) {
                    cells.insert(o, k);
                    if low(o) {
                        next.push((o, k));
                    }
                }
            }
        }
        now = next;
    }
    let mut mine: Vec<Vec<u32>> = vec![Vec::new(); found.len()];
    cells.iter().filter(|c| *c.1 != SEA).for_each(|(c, k)| mine[*k as usize].push(*c));
    let mut out = Floods { m, ..Default::default() };
    for (k, mine) in mine.iter_mut().enumerate() {
        mine.sort_unstable();
        // where a flood would stand over what lies beside it: the sea, or its low shore
        let (mut leaks, mut edge) = (Vec::new(), Vec::<DVec3>::new());
        for &c in mine.iter() {
            let (mut outer, mut leak) = (false, false);
            for o in round(&g, c) {
                match cells.get(&o) {
                    Some(&n) if n as usize == k => {}
                    Some(&n) if n != SEA => {}
                    n => (outer, leak) = (true, leak || n.is_some() || wet(o)),
                }
            }
            // (a wall that has the sea behind it lets nothing out)
            if leak && low(c) {
                leaks.push(at(c));
            }
            if outer && edge.iter().all(|e| e.distance(at(c)) * r > 14.0) {
                edge.push(at(c));
            }
        }
        let far = |a: DVec3, b: DVec3| a.distance(b) * r;
        let mid = mine.iter().map(|c| at(*c)).sum::<DVec3>().normalize();
        // (their middle; and where some lie far off it, the two ends' own)
        let mean = |v: &[DVec3]| v.iter().sum::<DVec3>().normalize_or(mid);
        let one = mean(&leaks);
        let end = |from: DVec3| leaks.iter().copied().max_by(|a, b| a.distance(from).total_cmp(&b.distance(from))).unwrap_or(from);
        let mut mouths = [one; 2];
        if far(end(one), one) > APART_M {
            mouths = [end(one), end(end(one))];
            for _ in 0..8 {
                let (a, b): (Vec<DVec3>, Vec<DVec3>) = leaks.iter().partition(|l| far(**l, mouths[0]) < far(**l, mouths[1]));
                mouths = [mean(&a), mean(&b)];
            }
        }
        let flat = leaks.iter().map(|l| far(*l, mouths[0]).min(far(*l, mouths[1]))).fold(0.0, f64::max) + cell;
        let reach = mine.iter().map(|c| far(at(*c), mid)).fold(0.0, f64::max) + cell;
        out.valleys.push(Valley { mouths, flat, with: k, mid, reach, edge });
    }
    cells.retain(|_, k| *k != SEA);
    // (one that joins two groups later: all of them by the first)
    let near = |c: u32, k: u8| round(&g, c).into_iter().filter_map(|o| cells.get(&o).copied()).filter(move |o| *o != k).collect::<Vec<_>>();
    let mut meets: Vec<(u8, u8)> = cells.iter().flat_map(|(c, k)| near(*c, *k).into_iter().map(|o| (*k.min(&o), *k.max(&o)))).collect();
    meets.sort_unstable();
    meets.dedup();
    for _ in 0..out.valleys.len() {
        for &(a, b) in &meets {
            let first = out.valleys[a as usize].with.min(out.valleys[b as usize].with);
            (out.valleys[a as usize].with, out.valleys[b as usize].with) = (first, first);
        }
    }
    out.cells = cells;
    out
}

impl Valley {
    /// How much of its flood stands at unit direction `d` on a body `radius` m in radius, 0 to 1.
    pub fn share(&self, d: DVec3, radius: f64) -> f64 {
        let far = self.mouths[0].distance(d).min(self.mouths[1].distance(d)) * radius;
        let u = ((far - self.flat) / SLOPE_M).clamp(0.0, 1.0);
        u * u * (3.0 - 2.0 * u)
    }
}

impl Floods {
    /// The valley whose marked ground unit direction `d` lies on.
    pub fn valley(&self, d: DVec3) -> Option<usize> {
        if self.valleys.is_empty() {
            return None;
        }
        self.cells.get(&Grid::bare(self.m, 1.0).locate(d)).map(|k| *k as usize)
    }
}

/// One flood of a valley.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flood {
    pub window: u64,
    /// The world time it begins to rise, s, and how high it comes, m.
    pub start: f64,
    pub high: f64,
}

/// Where a flood stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    Quiet,
    /// The storm gathers over it.
    Gathers,
    Rises,
    Stands,
    Drains,
    Over,
}

/// The flood of valley `k` in the window that holds world time `t`.
pub fn flood(seed: u64, k: usize, t: f64) -> Flood {
    let window = (t.max(0.0) / EVERY_S) as u64;
    let share = |salt: u64| {
        let mut h = seed ^ ((k as u64 + 1) << 40) ^ window.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ salt.wrapping_mul(0xd6e8_feb8_6659_fd93);
        for m in [0xbf58_476d_1ce4_e5b9u64, 0x94d0_49bb_1331_11eb] {
            h = (h ^ (h >> 30)).wrapping_mul(m);
        }
        ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let room = EVERY_S - WARN_S - RISE_S - STAND_S - DRAIN_S - 1.0;
    Flood { window, start: window as f64 * EVERY_S + WARN_S + (share(1) * room).floor(), high: LEAST + (MOST - LEAST) * share(2) }
}

impl Flood {
    pub fn phase(&self, t: f64) -> Phase {
        let s = t - self.start;
        match s {
            _ if s < -WARN_S => Phase::Quiet,
            _ if s < 0.0 => Phase::Gathers,
            _ if s < RISE_S => Phase::Rises,
            _ if s < RISE_S + STAND_S => Phase::Stands,
            _ if s < RISE_S + STAND_S + DRAIN_S => Phase::Drains,
            _ => Phase::Over,
        }
    }
    /// How high it stands over the seas' level at world time `t`, m, away from the mouth.
    pub fn rise(&self, t: f64) -> f64 {
        let s = t - self.start;
        let u = (s / RISE_S).min((RISE_S + STAND_S + DRAIN_S - s) / DRAIN_S).clamp(0.0, 1.0);
        self.high * u * u * (3.0 - 2.0 * u)
    }
    /// How hard its storm rains, 0 to 1: from the warning until the valley drains.
    pub fn storm(&self, t: f64) -> f64 {
        let s = t - self.start;
        ((s + WARN_S) / 60.0).min((RISE_S + STAND_S - s) / 60.0).clamp(0.0, 1.0)
    }
}

impl crate::world::World {
    /// The valleys of body `b` that flood; none on the home, nor on a body not loaded.
    pub fn valleys(&self, b: usize) -> &[Valley] {
        self.bodies.get(b).filter(|_| b > 0).and_then(|b| b.floods()).map_or(&[], |f| &f.valleys)
    }
    /// Whether valley `v` of body `b` never floods: somebody had built there before the map marked it (`World::quiet`, as a vent's).
    pub fn valley_quiet(&self, b: usize, v: &Valley) -> bool {
        self.quiet.get(&(b as u16)).is_some_and(|q| q.iter().any(|d| v.mouths[0].distance(DVec3::from_array(*d)) < 1e-9))
    }
    /// What valley `k` of body `b` does now; None for one that never floods.
    pub fn flood_now(&self, b: usize, k: usize) -> Option<Flood> {
        let v = self.valleys(b).get(k)?;
        (!self.valley_quiet(b, v)).then(|| flood(self.bodies[b].map().map_or(0, |m| m.seed as u64), v.with, self.time))
    }
    /// Seconds until valley `k` of body `b` floods next; None for one that never does.
    pub fn flood_in(&self, b: usize, k: usize) -> Option<f64> {
        let (now, t) = (self.flood_now(b, k)?, self.time);
        let next = || flood(self.bodies[b].map().map_or(0, |m| m.seed as u64), self.valleys(b)[k].with, (now.window + 1) as f64 * EVERY_S);
        Some(if now.start > t { now.start } else { next().start } - t)
    }
    /// The valley on whose marked ground unit direction `d` of body `b` lies, whether it floods or not.
    pub fn valley_of(&self, b: usize, d: DVec3) -> Option<usize> {
        self.bodies.get(b).filter(|_| b > 0)?.floods()?.valley(d)
    }
    /// Whether a flood stands at cell `c`: over the middle of it, or in one beside it (a machine fills its own cell).
    pub fn washes(&self, c: Block) -> bool {
        let (b, p) = (c.body as usize, self.block_centre(c));
        let body = &self.bodies[b];
        let Some((level, _)) = body.lakes else { return false };
        let (rel, d) = (p - body.centre, (p - body.centre).normalize_or_zero());
        let flood = self.flood_at(b, d);
        if flood <= 0.0 || rel.length() > body.layer_r(level) + flood {
            return false;
        }
        [IVec3::ZERO, IVec3::Z, IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y].iter().any(|o| self.fluid_surface(self.block_centre(Block { pos: c.pos + *o, ..c })).is_some())
    }
    /// The valley on whose marked ground `p` stands, or over which it flies up to 200 m.
    pub fn valley_at(&self, p: DVec3) -> Option<(usize, usize)> {
        let b = self.frame_at(p);
        let body = self.bodies.get(b).filter(|_| b > 0)?;
        let rel = p - body.centre;
        let d = rel.normalize_or_zero();
        let k = body.floods()?.valley(d)?;
        (!self.valley_quiet(b, &self.valleys(b)[k]) && rel.length() - body.height(d) < 200.0).then_some((b, k))
    }
    /// How high the flood stands over the seas' level at unit direction `d` of body `b` now, m: 0 where none is.
    pub fn flood_at(&self, b: usize, d: DVec3) -> f64 {
        let body = &self.bodies[b];
        let Some(k) = body.floods().and_then(|f| f.valley(d)) else { return 0.0 };
        let Some(high) = self.flood_now(b, k).map(|f| f.rise(self.time)).filter(|h| *h > 0.0) else { return 0.0 };
        high * self.valleys(b)[k].share(d, body.radius)
    }
    /// How far the lakes of body `b` stand over their level at unit direction `d` now, m: the waves, and the flood in a valley.
    pub fn heave(&self, b: usize, d: DVec3) -> f64 {
        self.swell_at(b, d) + self.flood_at(b, d)
    }
    /// The waves' part of `heave`.
    pub fn swell_at(&self, b: usize, d: DVec3) -> f64 {
        let body = &self.bodies[b];
        let Some(s) = body.swell() else { return 0.0 };
        let (f, i, j) = body.locate(d);
        let share = s.share(f, i, j);
        if share <= 0.0 {
            return 0.0;
        }
        use crate::swell::{height, MOST};
        MOST * share * self.sea_runs(b) * height(d, body.radius, body.interior.surface_g, self.time)
    }
    /// How hard the slow sea of body `b` runs now, 0 to 1 of its most: by its spell of weather, and at its most while a hurricane blows.
    pub fn sea_runs(&self, b: usize) -> f64 {
        crate::swell::strength(self.bodies[b].map().map_or(0, |m| m.seed as u64), self.time).max(crate::hurricane::hard(self, b, self.time))
    }
    /// How hard a flood's storm rains at unit direction `d` of body `b`, 0 to 1: all over its valley and a way round it.
    pub fn flood_rain(&self, b: usize, d: DVec3) -> f64 {
        let r = self.bodies[b].radius;
        (0..self.valleys(b).len()).fold(0.0, |most: f64, k| {
            let v = &self.valleys(b)[k];
            let off = 1.0 - (v.mid.distance(d) * r - v.reach) / 350.0;
            if off <= 0.0 { most } else { most.max(off.min(1.0) * self.flood_now(b, k).map_or(0.0, |f| f.storm(self.time))) }
        })
    }
}

#[cfg(test)]
#[path = "floods_tests.rs"]
mod in_the_world;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bake::{crusts::Order, Stage};

    pub fn titans(seed: i32) -> Map {
        titan::bake(&Order { stages: &[Stage::Crust, Stage::Impacts, Stage::Volcanism, Stage::Erosion, Stage::Climate], seed, n: 4864, age: 0.05, high: 0.03, version: titan::CRUST.version })
    }

    /// The canyons are found, not the open seas nor the ponds; a flood at its highest stays in the marked ground but for a step a player could climb,
    /// and the landing place on the beach is in none.
    #[test]
    fn the_valleys_hold_their_floods() {
        for seed in [1, 2] {
            let map = titans(seed);
            let t = std::time::Instant::now();
            let f = of(&map);
            let took = t.elapsed();
            let (g, r) = (Grid::bare(f.m, 1.0), crate::vents::radius(&map));
            println!("seed {seed}: {} valleys in {took:?}, {} cells, reach {:?}", f.valleys.len(), f.cells.len(), f.valleys.iter().map(|v| (v.reach as i32, v.flat as i32, v.with, (v.mouths[0].distance(v.mouths[1]) * r) as i32)).collect::<Vec<_>>());
            assert!((5..=VALLEYS).contains(&f.valleys.len()));
            assert!(f.cells.len() as f64 / (map.h.len() as f64) < 0.03, "a small part of her");
            assert!(f.valley(DVec3::from_array(map.spawn)).is_none(), "one lands clear of them");
            // at the marks' edge: how far the flood stands over the ground just outside
            let (mut edges, mut spills, mut worst) = (0, 0, 0.0f64);
            for (&c, &k) in &f.cells {
                let (ff, i, j) = g.fij(c);
                let top = titan::LEVEL + MOST * f.valleys[k as usize].share(g.dir_at(ff, i as f64 + 0.5, j as f64 + 0.5), r);
                if (map.h[c as usize] as f64) >= top {
                    continue;
                }
                for o in beside(&g, c) {
                    if !f.cells.contains_key(&o) {
                        edges += 1;
                        let step = top - (map.h[o as usize] as f64).max(titan::LEVEL);
                        (spills, worst) = (spills + (step > 1.0) as u32, worst.max(step));
                    }
                }
            }
            println!("  {edges} edges, {spills} with a step over 1 m, the worst {worst:.1} m");
            // (all else round the low ground is marked with it)
            assert!(edges > 50 && spills == 0, "{spills} of {edges}");
            // and no valley's flood stands beside another's that comes at its own time
            for (&c, &k) in &f.cells {
                assert!(beside(&g, c).iter().filter_map(|o| f.cells.get(o)).all(|o| f.valleys[*o as usize].with == f.valleys[k as usize].with));
            }
        }
    }

    #[test]
    fn a_flood_rises_stands_and_drains_within_its_window() {
        for k in 0..20 {
            for w in 0..30 {
                let t0 = w as f64 * EVERY_S;
                let f = flood(9, k, t0 + 5.0);
                assert_eq!(f, flood(9, k, t0 + EVERY_S - 1.0));
                assert!(f.start - WARN_S >= t0 && f.start + RISE_S + STAND_S + DRAIN_S < t0 + EVERY_S);
                assert!((LEAST..=MOST).contains(&f.high));
                assert_eq!((f.rise(f.start - 1.0), f.rise(f.start + RISE_S + 5.0), f.rise(f.start + RISE_S + STAND_S + DRAIN_S)), (0.0, f.high, 0.0));
                assert!(f.storm(f.start - WARN_S) == 0.0 && f.storm(f.start) == 1.0 && f.storm(f.start + RISE_S + STAND_S) == 0.0);
            }
        }
        let f = flood(9, 0, 0.0);
        let mut was = Phase::Quiet;
        for s in 0..EVERY_S as usize {
            let p = f.phase(s as f64);
            assert!(p >= was);
            was = p;
        }
        assert_eq!(was, Phase::Over);
    }
}
