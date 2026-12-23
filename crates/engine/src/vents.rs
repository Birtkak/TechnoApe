//! Vents: the marked places of a world where its crust erupts and falls in (the developer, 2026-12-23: frequent lava eruptions and vent
//! collapses, their damage real, but only inside areas the map marks from the start). Any body but the home may have them: `of` reads them
//! off its map, the server runs them (`server::vents`) and the map draws them. The home's own volcanoes are `World::erupt`'s.
//!
//! When each erupts is a schedule of its map's seed and the world's clock alone, as the dust storms' (`duststorm`): nothing of it is saved. What it
//! does to the ground is: its lava is a sheet of melted ground (`world::Melt`), which cools by the clock, and its collapse a `world::Scar`.
//! Both are a few numbers whatever their size: no fluid is simulated. The client works the schedule out for itself (its shaking, its sound,
//! its fountain): no message tells of it.
use crate::bake::grid::Grid;
use crate::bake::Map;
use crate::same::Same;
use crate::world::{Melt, Scar};
use glam::DVec3;

/// A vent and the area round it that its eruptions and collapses may touch; nothing outside is ever harmed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vent {
    pub dir: DVec3,
    /// The radius of the marked area, m along the ground.
    pub reach: f64,
}

/// Each vent erupts once in each window of this many seconds: an hour, so a world of twelve has one every five minutes.
pub const EVERY_S: f64 = 3600.0;
/// The ground shakes this long before it erupts, s.
pub const WARN_S: f64 = 300.0;
/// Its lava comes for so long, s, spreading in `SPREADS` steps.
pub const LASTS_S: f64 = 100.0;
pub const SPREADS: u32 = 5;
/// The emptied ground falls in this long after, s; one eruption in `COLLAPSES`, and a vent at most `PITS` times in all
/// (a pit stays: they would leave a hole through a small area).
pub const FALLS_S: f64 = 20.0;
const COLLAPSES: u64 = 3;
pub const PITS: usize = 2;
/// The areas' least and most, m.
const REACH: (f64, f64) = (24.0, 170.0);
/// Coarse cells a face edge the kinds are read on (`marked`), and the least of them a landform covers.
const COARSE: usize = 160;
const LEAST: usize = 6;

/// The vents of a body that stands on `map`, the largest first: over its live volcanoes where the map keeps some
/// (`Map::volcanoes`), else over the landforms its bake makes above rising heat (Venus's shields and coronae). Not for the home (`World::erupt`).
pub fn of(map: &Map) -> Vec<Vent> {
    if !map.volcanoes.is_empty() {
        let g = Grid::bare(map.m as usize, 1.0);
        let at = |c: usize| {
            let m = map.m as usize;
            g.dir_at(c / (m * m), (c % m) as f64 + 0.5, ((c / m) % m) as f64 + 0.5)
        };
        return map.volcanoes.iter().filter(|v| v.alive).map(|v| Vent { dir: at(v.cell as usize), reach: (v.crater as f64 * 2.5).clamp(REACH.0, REACH.1) }).collect();
    }
    if crate::bake::venus::is(map.version) {
        use crate::bake::venus::{CORONA, FLOW};
        let mut v = marked(map, FLOW, 0.16, 9);
        v.extend(marked(map, CORONA, 0.5, 6));
        return apart(v, map);
    }
    Vec::new()
}

/// A map's planet's radius, m: its columns are a square metre each in the mean, as every bake's.
fn radius(map: &Map) -> f64 {
    map.n as f64 / (2.0 * std::f64::consts::PI / 3.0).sqrt()
}

/// Those of `v` whose areas touch none before them.
fn apart(v: Vec<Vent>, map: &Map) -> Vec<Vent> {
    let mut out: Vec<Vent> = Vec::new();
    for a in v {
        if out.iter().all(|b| b.far(a.dir, radius(map)) > a.reach + b.reach) {
            out.push(a);
        }
    }
    out
}

/// The middles of the largest `most` landforms of kind `kind`, each area `share` of its landform's radius.
fn marked(map: &Map, kind: u8, share: f64, most: usize) -> Vec<Vent> {
    let fine = Grid::bare(map.m as usize, 1.0);
    let g = Grid::new(COARSE.min(map.m as usize), 1.0);
    let here: Vec<bool> = (0..g.n() as u32).map(|c| map.biome.get(fine.locate(g.d(c)) as usize) == Some(&kind)).collect();
    let mut seen = vec![false; g.n()];
    let mut found: Vec<(usize, DVec3, f64)> = Vec::new();
    for c in 0..g.n() {
        if !here[c] || seen[c] {
            continue;
        }
        let (mut todo, mut n, mut sum, mut area) = (vec![c as u32], 0, DVec3::ZERO, 0.0);
        seen[c] = true;
        while let Some(k) = todo.pop() {
            n += 1;
            let a = g.area(k) as f64;
            (sum, area) = (sum + g.d(k) * a, area + a);
            let (near, count) = g.neigh(k);
            for &o in &near[..count] {
                if here[o as usize] && !std::mem::replace(&mut seen[o as usize], true) {
                    todo.push(o);
                }
            }
        }
        if n >= LEAST && sum.length() > 0.0 {
            found.push((n, sum.normalize(), (area / std::f64::consts::PI).sqrt() * radius(map)));
        }
    }
    found.sort_by(|a, b| b.2.total_cmp(&a.2));
    found.truncate(most);
    found.into_iter().map(|(_, dir, r)| Vent { dir, reach: (r * share).clamp(REACH.0, REACH.1) }).collect()
}

fn hash(seed: u64, k: usize, window: u64, salt: u64) -> u64 {
    let mut h = seed ^ ((k as u64) << 32) ^ window.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ salt.wrapping_mul(0xd6e8_feb8_6659_fd93);
    for m in [0xbf58_476d_1ce4_e5b9u64, 0x94d0_49bb_1331_11eb] {
        h = (h ^ (h >> 30)).wrapping_mul(m);
    }
    h ^ (h >> 31)
}
fn share(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// One eruption of a vent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eruption {
    pub window: u64,
    /// The world time its lava comes, s.
    pub start: f64,
    /// How far its lava spreads in the end, m from the vent.
    pub flow: f64,
    /// Whether the ground falls in after it.
    pub collapse: bool,
}

/// Where an eruption stands, in the order things happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    Quiet,
    /// The ground shakes.
    Stirs,
    /// Its lava has spread this many of `SPREADS` steps.
    Erupts(u32),
    /// Its lava comes no more.
    Spent,
    /// The ground has fallen in, where it does.
    Fallen,
}

impl Vent {
    /// How far unit direction `d` lies from its middle on a body `radius` m in radius, m along the ground.
    pub fn far(&self, d: DVec3, radius: f64) -> f64 {
        d.dot(self.dir).clamp(-1.0, 1.0).acos_same() * radius
    }
    /// Its eruption, the `k`th vent's of the body whose map's seed is `seed`, in the window that holds world time `t`.
    pub fn eruption(&self, seed: u64, k: usize, t: f64) -> Eruption {
        let window = (t.max(0.0) / EVERY_S) as u64;
        let h = |salt| hash(seed, k, window, salt);
        let room = EVERY_S - WARN_S - LASTS_S - FALLS_S - 1.0;
        Eruption {
            window,
            // (whole seconds: the same number however it is reached)
            start: window as f64 * EVERY_S + WARN_S + (share(h(1)) * room).floor(),
            flow: self.reach * (0.45 + 0.45 * share(h(2))),
            collapse: h(3) % COLLAPSES == 0,
        }
    }
    /// The pit the ground falls into, the `n`th here: the first on the vent, the next ones beside it, their rims inside the area.
    pub fn pit(&self, seed: u64, k: usize, n: usize, body_r: f64) -> Scar {
        let radius = self.reach * 0.3;
        let dir = if n == 0 {
            self.dir
        } else {
            let (a, b) = self.dir.any_orthonormal_pair();
            let turn = std::f64::consts::TAU * (share(hash(seed, k, 0, 7)) + n as f64 * 0.4);
            (self.dir + (a * turn.cos_same() + b * turn.sin_same()) * (self.reach * 0.5 / body_r)).normalize()
        };
        Scar { dir, radius, depth: (radius * 0.45).clamp(5.0, 16.0), rim: 0.0 }
    }
}

impl Eruption {
    pub fn phase(&self, t: f64) -> Phase {
        let s = t - self.start;
        if s < -WARN_S {
            Phase::Quiet
        } else if s < 0.0 {
            Phase::Stirs
        } else if s < LASTS_S {
            Phase::Erupts(1 + (s / LASTS_S * SPREADS as f64) as u32)
        } else if s < LASTS_S + FALLS_S {
            Phase::Spent
        } else {
            Phase::Fallen
        }
    }
    /// Its lava after `step` of `SPREADS` steps.
    pub fn sheet(&self, v: &Vent, step: u32) -> Melt {
        Melt::sheet(v.dir, self.flow * (step.min(SPREADS) as f64 / SPREADS as f64).sqrt(), self.start)
    }
}

/// Blobs of lava a vent throws a second (`bombs`).
pub const BOMBS: u64 = 2;

impl crate::world::World {
    /// The vents of body `b` (`of`); none on the home, whose volcanoes have chambers (`World::erupt`), nor on a body not loaded.
    pub fn vents(&self, b: usize) -> &[Vent] {
        self.bodies.get(b).filter(|_| b > 0).map_or(&[], |b| b.vents())
    }
    /// What vent `k` of body `b` does now: its eruption and where that stands.
    pub fn vent_now(&self, b: usize, k: usize) -> Option<(Eruption, Phase)> {
        let e = self.vents(b).get(k)?.eruption(self.bodies[b].map()?.seed as u64, k, self.time);
        Some((e, e.phase(self.time)))
    }
    /// The vent whose area `p` lies in, up to 200 m over its ground: its body, its place in `vents` and how far in from the edge, m.
    pub fn vent_at(&self, p: DVec3) -> Option<(usize, usize, f64)> {
        let b = self.frame_at(p);
        let body = self.bodies.get(b)?;
        let rel = p - body.centre;
        let d = rel.normalize_or_zero();
        let (k, inside) = self.vents(b).iter().enumerate().map(|(k, v)| (k, v.reach - v.far(d, body.radius))).max_by(|a, b| a.1.total_cmp(&b.1))?;
        (inside > 0.0 && rel.length() - body.height(d) < 200.0).then_some((b, k, inside))
    }
    /// The blobs vent `k` of body `b` throws this second (`seed` the server's and the tick's). No higher than leaves them inside its
    /// area by the body's gravity: on a small world they rise slowly in a high arc, on Venus they fall within seconds.
    pub fn vent_bombs(&self, b: usize, k: usize, seed: u64) -> Vec<crate::impact::Thrown> {
        let (Some(v), body) = (self.vents(b).get(k), &self.bodies[b]) else { return Vec::new() };
        let from = body.centre + v.dir * (body.height(v.dir) + 2.0);
        let g = self.gravity(from).length().max(0.05);
        let (a, c) = v.dir.any_orthonormal_pair();
        (0..BOMBS)
            .map(|n| {
                let r = |salt| share(hash(seed, k, n, salt));
                let (tilt, turn) = (0.1 + 0.4 * r(1), std::f64::consts::TAU * r(2));
                let side = a * turn.cos_same() + c * turn.sin_same();
                // (thrown at `s`, it comes down `s^2 sin(2 tilt) / g` m off)
                let s = (v.reach * (0.3 + 0.4 * r(3)) * g / (2.0 * tilt).sin_same()).sqrt().min(45.0);
                let d = v.dir * tilt.cos_same() + side * tilt.sin_same();
                crate::impact::Thrown { block: crate::blocks::BLOCKS.id("lava bomb"), pos: from + side * (1.5 + 1.5 * n as f64), v: d * s, w: (a * (r(4) - 0.5) + c * (r(5) - 0.5)) * 6.0 }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bake::{venus, volcano::Volcano};

    fn vent() -> Vent {
        Vent { dir: DVec3::new(0.6, 0.0, 0.8), reach: 120.0 }
    }

    /// Each hour holds one whole eruption with its warning, never past its area, and vents do not go together.
    #[test]
    fn an_eruption_an_hour_inside_its_area() {
        let v = vent();
        let mut starts = Vec::new();
        let mut falls = 0;
        for k in 0..12 {
            for w in 0..50 {
                let t0 = w as f64 * EVERY_S;
                let e = v.eruption(9, k, t0 + 5.0);
                assert_eq!(e, v.eruption(9, k, t0 + EVERY_S - 1.0));
                assert!(e.start - WARN_S >= t0 && e.start + LASTS_S + FALLS_S < t0 + EVERY_S);
                assert!(e.flow > 0.4 * v.reach && e.flow < 0.95 * v.reach);
                falls += e.collapse as usize;
                starts.push(e.start as i64);
            }
        }
        starts.sort();
        starts.dedup();
        assert!(starts.len() > 580, "{}", starts.len());
        assert!((140..=260).contains(&falls), "{falls} of 600");
    }

    #[test]
    fn its_phases_come_in_order_and_its_lava_only_spreads() {
        let (v, mut was, mut reach) = (vent(), Phase::Quiet, 0.0);
        let e = v.eruption(3, 0, 0.0);
        for s in 0..EVERY_S as usize {
            let p = e.phase(s as f64);
            assert!(p >= was);
            if let Phase::Erupts(n) = p {
                assert!((1..=SPREADS).contains(&n));
                let m = e.sheet(&v, n);
                assert!(m.reach >= reach && m.reach <= e.flow + 1e-9);
                reach = m.reach;
            }
            was = p;
        }
        assert_eq!((was, reach), (Phase::Fallen, e.flow));
    }

    /// Every pit lies inside the area, its rim too, and no two on one spot.
    #[test]
    fn the_ground_falls_in_inside_the_area() {
        let (v, r) = (vent(), 2000.0);
        let pits: Vec<Scar> = (0..PITS).map(|n| v.pit(5, 1, n, r)).collect();
        for p in &pits {
            assert!(v.far(p.dir, r) + p.radius < v.reach, "{p:?}");
            assert_eq!(p.offset(p.radius), 0.0);
        }
        assert!(pits[0].dir != pits[1].dir);
    }

    /// A map's own live volcanoes are its vents; Venus's are read off her kinds, one for each landform, none in another's area.
    #[test]
    fn the_map_says_where() {
        let m = 80u32;
        let cell = |f: u32, i: u32, j: u32| (f * m + j) * m + i;
        let v = |cell, alive| Volcano { cell, radius: 80.0, summit: 30.0, crater: 20.0, depth: 10.0, chamber: -50.0, chamber_r: 10.0, conduit: 2.0, alive };
        let io = Map { n: 6000, m, volcanoes: vec![v(cell(1, 10, 10), true), v(cell(2, 40, 40), false)], ..Map::empty() };
        let found = of(&io);
        assert_eq!(found.len(), 1);
        assert_eq!(Grid::bare(m as usize, 1.0).locate(found[0].dir), cell(1, 10, 10));
        assert_eq!(found[0].reach, 50.0);

        let mut biome = vec![venus::PLAIN; (6 * m * m) as usize];
        for (f, i, j, r, kind) in [(0, 40, 40, 9, venus::FLOW), (3, 20, 60, 5, venus::FLOW), (4, 40, 40, 6, venus::CORONA)] {
            for (a, b) in (0..m).flat_map(|a| (0..m).map(move |b| (a, b))) {
                if a.abs_diff(i).pow(2) + b.abs_diff(j).pow(2) <= r * r {
                    biome[cell(f, a, b) as usize] = kind;
                }
            }
        }
        let map = Map { version: venus::VERSION, n: 6000, m, biome, ..Map::empty() };
        let found = of(&map);
        assert_eq!(found.len(), 3);
        assert!(found[0].reach > found[1].reach);
        assert!(found[0].dir.distance(Grid::bare(m as usize, 1.0).dir_at(0, 40.5, 40.5)) < 0.03);
        assert!(of(&Map { version: venus::VERSION, n: 6000, m, biome: vec![venus::PLAIN; (6 * m * m) as usize], ..Map::empty() }).is_empty());
    }
}
