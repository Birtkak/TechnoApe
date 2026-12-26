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
    pub kind: Kind,
}

/// What the ground does in a marked area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Lava from a throat, and the ground falls in after some eruptions.
    Lava,
    /// The crust's root peels off below (lithospheric delamination, `sinks`): each time the ground sinks a few steps, then lava wells up over
    /// what sank.
    Sinks,
    /// A fault (`faults`): each time the ground drops up to so many metres along it, so a trough grows. No lava.
    Slips(f64),
    /// Ice a tide bends: each time a crack tears open further, so many metres deep. No lava.
    Cracks(f64),
}

impl Kind {
    /// Whether lava comes of it.
    pub fn hot(self) -> bool {
        matches!(self, Kind::Lava | Kind::Sinks)
    }
    /// How many of the first of its `SPREADS` steps take the ground down.
    pub fn drops(self) -> u32 {
        match self {
            Kind::Lava => 0,
            Kind::Sinks => DROPS,
            Kind::Slips(_) => 1,
            Kind::Cracks(_) => 2,
        }
    }
    /// What it is called, what it is said to do and to be doing.
    pub fn words(self) -> [&'static str; 3] {
        match self {
            Kind::Lava => ["vent", "erupts", "erupting"],
            Kind::Sinks => ["sinking crust", "drops", "dropping"],
            Kind::Slips(_) => ["fault", "slips", "slipping"],
            Kind::Cracks(_) => ["cracking ice", "cracks", "cracking"],
        }
    }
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
/// A sinking crust goes half as often, in the first `DROPS` of its steps the ground sinks, and `SUNK` drops in all (they stay): after that
/// lava alone comes.
pub const DROPS: u32 = 3;
pub const SUNK: usize = 6;
/// How often in all the ground drops along a fault, and pieces a crack tears open in: after that the place is still.
pub const SLIPS: usize = 5;
pub const CRACKS: usize = 6;
/// The areas' least and most, m.
const REACH: (f64, f64) = (24.0, 170.0);
/// Coarse cells a face edge the kinds are read on (`patches`), and the least of them a landform covers.
const COARSE: usize = 160;
const LEAST: usize = 6;

/// The vents of a body that stands on `map`, the largest first: over its live volcanoes where the map keeps some
/// (`Map::volcanoes`), else over the landforms its bake makes above rising heat (Venus's shields and coronae). Not for the home (`World::erupt`).
/// In a world of generation `gen`: from `world::HARSH` on Venus has more of them.
pub fn of(map: &Map, gen: u8) -> Vec<Vent> {
    if !map.volcanoes.is_empty() {
        let g = Grid::bare(map.m as usize, 1.0);
        let at = |c: usize| {
            let m = map.m as usize;
            g.dir_at(c / (m * m), (c % m) as f64 + 0.5, ((c / m) % m) as f64 + 0.5)
        };
        return map.volcanoes.iter().filter(|v| v.alive).map(|v| Vent { dir: at(v.cell as usize), reach: (v.crater as f64 * 2.5).clamp(REACH.0, REACH.1), kind: Kind::Lava }).collect();
    }
    if crate::bake::venus::is(map.version) {
        use crate::bake::venus::{CORONA, FLOW};
        let (m, r) = (map.m as usize, radius(map));
        // (the sinking ones first: the bake shaped the land there)
        let mut v = sinks(&map.biome, m, r);
        let [flows, coronae] = if gen >= crate::world::HARSH { [30, 18] } else { [9, 6] };
        for (kind, share, most) in [(FLOW, 0.16, flows), (CORONA, 0.5, coronae)] {
            v.extend(patches(&map.biome, m, r, kind).into_iter().take(most).map(|(dir, size)| Vent { dir, reach: (size * share).clamp(REACH.0, REACH.1), kind: Kind::Lava }));
        }
        return apart(v, r);
    }
    // (Titan's ice volcanoes: the slush runs down from the summit)
    if crate::bake::titan::is(map.version) {
        let (m, r) = (map.m as usize, radius(map));
        let kind = crate::bake::crusts::first(map.version) + crate::bake::titan::COLD;
        return apart(patches(&map.biome, m, r, kind).into_iter().take(4).map(|(dir, size)| Vent { dir, reach: (size * 0.6).clamp(REACH.0, REACH.1), kind: Kind::Lava }).collect(), r);
    }
    Vec::new()
}

/// The marked areas of the world `name` in a world of generation `gen`: its vents (`of`), then its faults, clear of them.
pub fn on(name: &str, map: &Map, gen: u8) -> Vec<Vent> {
    let mut v = of(map, gen);
    if let Some(r) = crate::quakes::row(name).filter(|_| gen >= crate::world::LIVELY) {
        v.extend(faults(map, r, gen));
        v = apart(v, radius(map));
    }
    v
}

/// The radius of a fault's and of a crack's marked area, m.
const FAULT_M: (f64, f64) = (60.0, 46.0);
/// Places a map is tried at for a fault.
const TRIES: u64 = 1500;

/// Where the crust of a world with no lava moves (`quakes::Row::slips` and `cracks`): faults under the steepest steps of the land, for a cliff is
/// where the ground slipped before, and cracks in even ice. Read off the map's heights; the same for all who have the map.
fn faults(map: &Map, row: &crate::quakes::Row, gen: u8) -> Vec<Vent> {
    let more = if gen >= crate::world::HARSH { row.more } else { [0, 0] };
    let (m, r) = (map.m as usize, radius(map));
    if m == 0 || map.h.len() != 6 * m * m {
        return Vec::new();
    }
    let (g, seed) = (Grid::bare(m, 1.0), map.seed as u64);
    let high = |d: DVec3| map.h[g.locate(d) as usize] as f64;
    // (not beside a geyser's mouth, whose jet stands on the ground there, nor over a sea or a lake)
    let jets = crate::geysers::of_map(map);
    let wet = |d: DVec3| map.table.get(g.locate(d) as usize).is_some_and(|t| *t as f64 >= high(d));
    let mut tried: Vec<(f64, DVec3)> = (0..TRIES)
        .filter_map(|k| {
            let (z, a) = (2.0 * share(hash(seed, 0, k, 21)) - 1.0, std::f64::consts::TAU * share(hash(seed, 0, k, 22)));
            let s = (1.0 - z * z).sqrt();
            let d = DVec3::new(s * a.cos_same(), s * a.sin_same(), z);
            if wet(d) || jets.iter().any(|j| j.mouth.dot(d).clamp(-1.0, 1.0).acos_same() * r < 2.5 * FAULT_M.0) {
                return None;
            }
            let (x, y) = d.any_orthonormal_pair();
            let round = [x, -x, y, -y].map(|v| high((d + v * (FAULT_M.0 / r)).normalize()));
            let step = round.iter().fold(f64::MIN, |a, b| a.max(*b)) - round.iter().fold(f64::MAX, |a, b| a.min(*b));
            Some((step, d))
        })
        .collect();
    tried.sort_by(|a, b| b.0.total_cmp(&a.0));
    // (the areas well apart: a world's faults do not all lie on its one great cliff)
    let mut out: Vec<Vent> = Vec::new();
    let mut take = |list: &mut dyn Iterator<Item = &(f64, DVec3)>, n: usize, reach: f64, kind: Kind| {
        let most = out.len() + n;
        for (_, dir) in list {
            if out.len() >= most {
                break;
            }
            if out.iter().all(|o| o.dir.dot(*dir) < 0.95 && o.far(*dir, r) > 4.0 * FAULT_M.0) {
                out.push(Vent { dir: *dir, reach, kind });
            }
        }
    };
    take(&mut tried.iter(), row.slips + more[0], FAULT_M.0, Kind::Slips(row.slip_m));
    take(&mut tried.iter().rev(), row.cracks + more[1], FAULT_M.1, Kind::Cracks(row.crack_m));
    out
}

/// A map's planet's radius, m: its columns are a square metre each in the mean, as every bake's.
pub(crate) fn radius(map: &Map) -> f64 {
    map.n as f64 / (2.0 * std::f64::consts::PI / 3.0).sqrt()
}

/// Those of `v` whose areas touch none before them.
fn apart(v: Vec<Vent>, radius: f64) -> Vec<Vent> {
    let mut out: Vec<Vent> = Vec::new();
    for a in v {
        if out.iter().all(|b| b.far(a.dir, radius) > a.reach + b.reach) {
            out.push(a);
        }
    }
    out
}

/// The places where Venus's crust sinks away: on the edges of her three largest highlands, whose thick crust hangs deepest into the mantle.
/// Read off the map's `kinds` (`m` cells a face edge, a planet `radius` m in radius), which the bake's sunken ground there leaves alone
/// (`bake::venus`), so that a map says the same before and after it.
pub fn sinks(kinds: &[u8], m: usize, radius: f64) -> Vec<Vent> {
    use crate::bake::venus::{FROST, TESSERA};
    let g = Grid::bare(m, 1.0);
    let high = |d: DVec3| matches!(kinds.get(g.locate(d) as usize), Some(&(TESSERA | FROST)));
    let mut out = Vec::new();
    for (k, (mid, size)) in patches(kinds, m, radius, TESSERA).into_iter().take(3).enumerate() {
        let (a, b) = mid.any_orthonormal_pair();
        // the shortest way out of the highland, of eight (past a hole near its middle: a crater, a rift)
        let first = (0.6 * size / radius / 0.005) as usize;
        let edge = (0..8).filter_map(|w| {
            let (sin, cos) = ((k as f64 * 0.7 + w as f64) * std::f64::consts::FRAC_PI_4).sin_cos_same();
            let u = a * cos + b * sin;
            (first..300).map(|n| (n, mid * (n as f64 * 0.005).cos_same() + u * (n as f64 * 0.005).sin_same())).find(|(_, d)| !high(*d))
        });
        if let Some((_, dir)) = edge.min_by_key(|e| e.0) {
            out.push(Vent { dir: dir.normalize(), reach: (0.3 * size).clamp(REACH.0, REACH.1), kind: Kind::Sinks });
        }
    }
    apart(out, radius)
}

/// The connected patches of `kind`, the widest first: each one's middle and the radius of a disc as large, m.
fn patches(kinds: &[u8], m: usize, radius: f64, kind: u8) -> Vec<(DVec3, f64)> {
    let fine = Grid::bare(m, 1.0);
    let g = Grid::new(COARSE.min(m), 1.0);
    let here: Vec<bool> = (0..g.n() as u32).map(|c| kinds.get(fine.locate(g.d(c)) as usize) == Some(&kind)).collect();
    let mut seen = vec![false; g.n()];
    let mut found: Vec<(DVec3, f64)> = Vec::new();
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
            found.push((sum.normalize(), (area / std::f64::consts::PI).sqrt() * radius));
        }
    }
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    found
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
    /// It erupts, or sinks, once in each window of this many seconds.
    pub fn every(&self) -> f64 {
        if matches!(self.kind, Kind::Sinks | Kind::Slips(_)) { 2.0 * EVERY_S } else { EVERY_S }
    }
    /// How far unit direction `d` lies from its middle on a body `radius` m in radius, m along the ground.
    pub fn far(&self, d: DVec3, radius: f64) -> f64 {
        d.dot(self.dir).clamp(-1.0, 1.0).acos_same() * radius
    }
    /// Its eruption, the `k`th vent's of the body whose map's seed is `seed`, in the window that holds world time `t`.
    pub fn eruption(&self, seed: u64, k: usize, t: f64) -> Eruption {
        let window = (t.max(0.0) / self.every()) as u64;
        let h = |salt| hash(seed, k, window, salt);
        let room = self.every() - WARN_S - LASTS_S - FALLS_S - 1.0;
        Eruption {
            window,
            // (whole seconds: the same number however it is reached)
            start: window as f64 * self.every() + WARN_S + (share(h(1)) * room).floor(),
            flow: self.reach * if self.kind != Kind::Lava { 0.5 } else { 0.45 + 0.45 * share(h(2)) },
            collapse: self.kind == Kind::Lava && h(3) % COLLAPSES == 0,
        }
    }
    /// Seconds from world time `t` to its next eruption's start, the `k`th vent's.
    pub fn next_in(&self, seed: u64, k: usize, t: f64) -> f64 {
        let e = self.eruption(seed, k, t);
        if e.start > t { e.start - t } else { self.eruption(seed, k, (e.window + 1) as f64 * self.every()).start - t }
    }
    /// How many times the ground here can go down (`pit`).
    pub fn pits(&self) -> usize {
        match self.kind {
            Kind::Lava => PITS,
            Kind::Sinks => SUNK,
            Kind::Slips(_) => SLIPS,
            Kind::Cracks(_) => CRACKS,
        }
    }
    /// The pit the ground falls into, the `n`th here. A sinking crust's lie in each other, each narrower, a flat step down behind a scarp. A
    /// vent's: the first on the vent, the next ones beside it, their rims inside the area.
    pub fn pit(&self, seed: u64, k: usize, n: usize, body_r: f64) -> Scar {
        if let Kind::Slips(depth) | Kind::Cracks(depth) = self.kind {
            // (along a line through the middle, whose way over the ground is the place's own: the first in its middle, the next on either side in
            // turn. A trough's bowls lie half in each other; a crack's narrow pits touch)
            let (radius, step) = if matches!(self.kind, Kind::Slips(_)) { (self.reach * 0.42, self.reach * 0.24) } else { (self.reach * 0.13, self.reach * 0.24) };
            let (a, b) = self.dir.any_orthonormal_pair();
            let turn = std::f64::consts::TAU * share(hash(seed, k, 0, 8));
            let along = step * (n as f64 / 2.0).ceil() * if n.is_multiple_of(2) { 1.0 } else { -1.0 };
            let dir = (self.dir + (a * turn.cos_same() + b * turn.sin_same()) * (along / body_r)).normalize();
            return Scar { dir, radius, depth, rim: 0.0 };
        }
        if self.kind == Kind::Sinks {
            let radius = self.reach * (0.92 - 0.07 * n as f64);
            return Scar { dir: self.dir, radius, depth: (0.05 * self.reach).clamp(2.0, 6.0), rim: 0.0 };
        }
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
    /// Its lava after `step` of `SPREADS` steps; none while its ground still sinks.
    pub fn sheet(&self, v: &Vent, step: u32) -> Option<Melt> {
        if !v.kind.hot() {
            return None;
        }
        let dry = v.kind.drops();
        let share = step.min(SPREADS).checked_sub(dry).filter(|n| *n > 0)? as f64 / (SPREADS - dry) as f64;
        Some(Melt::sheet(v.dir, self.flow * share.sqrt(), self.start))
    }
}

/// Blobs of lava a vent throws a second (`bombs`).
pub const BOMBS: u64 = 2;

impl crate::world::World {
    /// The vents of body `b` (`of`); none on the home, whose volcanoes have chambers (`World::erupt`), nor on a body not loaded.
    pub fn vents(&self, b: usize) -> &[Vent] {
        self.bodies.get(b).filter(|_| b > 0).map_or(&[], |b| b.vents())
    }
    /// Whether body `b`'s vents are ice volcanoes, which spit slush and burn nothing (`Body::cold_melt`).
    pub fn ice_vents(&self, b: usize) -> bool {
        self.bodies.get(b).is_some_and(|b| b.cold_melt())
    }
    /// Whether vent `v` of body `b` never erupts (`World::quiet`), or is a fault or a crack that has gone all it goes (`spent`): its area is
    /// neither marked nor harmed.
    pub fn vent_quiet(&self, b: usize, v: &Vent) -> bool {
        self.spent(b, v) || self.quiet.get(&(b as u16)).is_some_and(|q| q.iter().any(|d| v.far(DVec3::from_array(*d), self.bodies[b].radius) < v.reach))
    }
    /// Whether fault or crack `v` has taken the ground down as often as it does: there it is still from then on. (Lava goes on without end.)
    fn spent(&self, b: usize, v: &Vent) -> bool {
        if v.kind.hot() {
            return false;
        }
        let (Some(k), Some(map)) = (self.vents(b).iter().position(|o| o == v), self.bodies[b].map()) else { return false };
        let (has, r) = (self.bodies[b].scars(), self.bodies[b].radius);
        has.len() >= v.pits() && (0..v.pits()).all(|n| has.contains(&v.pit(map.seed as u64, k, n, r)))
    }
    /// What vent `k` of body `b` does now: its eruption and where that stands; None for one that never erupts.
    pub fn vent_now(&self, b: usize, k: usize) -> Option<(Eruption, Phase)> {
        if self.vent_quiet(b, self.vents(b).get(k)?) {
            return None;
        }
        let e = self.vents(b).get(k)?.eruption(self.bodies[b].map()?.seed as u64, k, self.time);
        Some((e, e.phase(self.time)))
    }
    /// The vent whose area `p` lies in, up to 200 m over its ground: its body, its place in `vents` and how far in from the edge, m.
    pub fn vent_at(&self, p: DVec3) -> Option<(usize, usize, f64)> {
        let b = self.frame_at(p);
        let body = self.bodies.get(b)?;
        let rel = p - body.centre;
        let d = rel.normalize_or_zero();
        let (k, inside) = self.vents(b).iter().enumerate().filter(|(_, v)| !self.vent_quiet(b, v)).map(|(k, v)| (k, v.reach - v.far(d, body.radius))).max_by(|a, b| a.1.total_cmp(&b.1))?;
        (inside > 0.0 && rel.length() - body.height(d) < 200.0).then_some((b, k, inside))
    }
    /// The blobs vent `k` of body `b` throws this second (`seed` the server's and the tick's). No higher than leaves them inside its
    /// area by the body's gravity: on a small world they rise slowly in a high arc, on Venus they fall within seconds.
    pub fn vent_bombs(&self, b: usize, k: usize, seed: u64) -> Vec<crate::impact::Thrown> {
        let (Some(v), body) = (self.vents(b).get(k).filter(|v| v.kind == Kind::Lava), &self.bodies[b]) else { return Vec::new() };
        // (slush falls as rain does: the client draws it)
        if body.cold_melt() {
            return Vec::new();
        }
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
        Vent { dir: DVec3::new(0.6, 0.0, 0.8), reach: 120.0, kind: Kind::Lava }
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
                let m = e.sheet(&v, n).unwrap();
                assert!(m.reach >= reach && m.reach <= e.flow + 1e-9);
                reach = m.reach;
            }
            was = p;
        }
        assert_eq!((was, reach), (Phase::Fallen, e.flow));
    }

    /// A sinking crust goes down first and floods after, half as often, each drop inside the one before and all of it in the area.
    #[test]
    fn a_sinking_crust_drops_then_floods() {
        let v = Vent { kind: Kind::Sinks, ..vent() };
        let e = v.eruption(3, 0, EVERY_S * 1.5);
        assert!(e.window == 0 && !e.collapse && e.start < 2.0 * EVERY_S);
        assert!((1..=DROPS).all(|n| e.sheet(&v, n).is_none()));
        assert!(e.sheet(&v, DROPS + 1).unwrap().reach < e.sheet(&v, SPREADS).unwrap().reach);
        let pits: Vec<Scar> = (0..v.pits()).map(|n| v.pit(3, 0, n, 2000.0)).collect();
        assert!(pits[0].radius < v.reach && pits.windows(2).all(|p| p[1].radius < p[0].radius) && pits[SUNK - 1].radius > e.flow);
        let deep: f64 = pits.iter().map(|p| -p.offset(0.0)).sum();
        assert!((10.0..=36.0).contains(&deep), "{deep}");
    }

    /// A year of eruptions leaves a handful of sheets, wherever on the body the vent lies; and one told late, already gone under a younger
    /// one, does not come back over it.
    #[test]
    fn its_sheets_never_pile_up() {
        use crate::world::COLD;
        let w = crate::world::World::new(256, 64, 1);
        let b = &w.bodies[1];
        for (n, sinks) in (0..40).map(|n| (n, n % 2 == 0)) {
            let v = Vent { dir: DVec3::new((n as f64).sin(), 0.3 + (n * n) as f64 % 1.7, (n as f64 * 0.7).cos()).normalize(), reach: 20.0, kind: if sinks { Kind::Sinks } else { Kind::Lava } };
            let mut last = None;
            for h in 0..60 {
                // (one vent after the other: their areas lie over each other here)
                let e = v.eruption(4, n, n as f64 * 200.0 * EVERY_S + h as f64 * v.every());
                let sheet = e.sheet(&v, SPREADS).unwrap();
                b.set_melt(sheet);
                if let Some(old) = last.replace(sheet) {
                    let cold = Melt { stage: COLD, ..old };
                    b.set_melt(cold);
                    b.set_melt(sheet);
                }
                let here = b.melts().iter().filter(|m| m.dir == v.dir).count();
                assert!(here <= 12, "vent {n}, eruption {h}: {here} sheets");
                assert_eq!(b.melt(v.dir).unwrap().born, sheet.born, "vent {n}, eruption {h}");
            }
            let here = b.melts().iter().filter(|m| m.dir == v.dir).count();
            assert!(!sinks || here <= 2, "vent {n}: {here}");
        }
        // told of the one that went, while the younger is hot
        let v = Vent { kind: Kind::Sinks, ..vent() };
        let [a, z] = [9000.0, 9002.0].map(|h| v.eruption(4, 0, h * EVERY_S).sheet(&v, SPREADS).unwrap());
        b.set_melt(a);
        b.set_melt(Melt { stage: COLD, ..a });
        b.set_melt(z);
        b.set_melt(Melt { stage: COLD, ..a });
        assert_eq!(b.melts().iter().filter(|m| m.dir == v.dir).count(), 1);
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
        let found = of(&io, 40);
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
        let found = of(&map, 40);
        assert_eq!(found.len(), 3);
        assert!(found[0].reach > found[1].reach);
        assert!(found[0].dir.distance(Grid::bare(m as usize, 1.0).dir_at(0, 40.5, 40.5)) < 0.03);
        // a highland with a snowy top: the ground sinks at its edge, and no vent's area lies in that one's
        let mut biome = map.biome.clone();
        for (a, b) in (0..m).flat_map(|a| (0..m).map(move |b| (a, b))) {
            let d = a.abs_diff(40).pow(2) + b.abs_diff(40).pow(2);
            if d <= 200 {
                biome[cell(5, a, b) as usize] = if d < 20 { venus::FROST } else { venus::TESSERA };
            }
        }
        let high = of(&Map { version: venus::VERSION, n: 6000, m, biome, ..Map::empty() }, 40);
        assert!(high.len() == 4 && high[0].kind == Kind::Sinks && high[1..].iter().all(|v| v.kind == Kind::Lava));
        let off = high[0].far(Grid::bare(m as usize, 1.0).dir_at(5, 40.5, 40.5), radius(&map)) / radius(&map);
        assert!((0.24..0.34).contains(&off), "{off}");
        assert!(of(&Map { version: venus::VERSION, n: 6000, m, biome: vec![venus::PLAIN; (6 * m * m) as usize], ..Map::empty() }, 40).is_empty());
    }

    /// Every world with faults has them on its map, all on land and clear of each other; the ground they take lies inside their marks; none in an
    /// older world, and none on the worlds that are dead (`cargo test ... its_faults -- --nocapture` says where).
    #[test]
    fn its_faults_are_marked_and_keep_to_their_marks() {
        use crate::bodies::BODIES;
        for r in crate::quakes::QUAKES.iter().filter(|r| r.slips + r.cracks > 0) {
            let i = crate::bodies::find(&r.body).unwrap();
            let map = BODIES[i].bake.as_ref().unwrap().get_at(1, crate::bodies::columns(i, 6144), crate::world::GENERATION);
            let rad = radius(&map);
            for (gen, more) in [(crate::world::LIVELY, [0, 0]), (crate::world::HARSH, r.more)] {
                let most = [r.slips + more[0], r.cracks + more[1]];
                let v = on(&r.body, &map, gen);
                println!("{}: {:?}", r.body, v.iter().map(|v| (v.kind, v.reach, (v.dir * 1000.0).round())).collect::<Vec<_>>());
                let kinds = |f: fn(&Vent) -> bool| v.iter().filter(|v| f(v)).count();
                let (slips, cracks) = (kinds(|v| matches!(v.kind, Kind::Slips(_))), kinds(|v| matches!(v.kind, Kind::Cracks(_))));
                assert!(slips <= most[0] && cracks <= most[1] && slips + cracks > (most[0] + most[1]) / 2, "{}: {slips} and {cracks}", r.body);
                assert_eq!(v, on(&r.body, &map, gen));
                assert_eq!(on(&r.body, &map, crate::world::LIVELY - 1), of(&map, 40), "an older world has its vents alone");
                for (k, a) in v.iter().enumerate() {
                    assert!(v[..k].iter().all(|b| b.far(a.dir, rad) > a.reach + b.reach));
                    let e = a.eruption(1, k, 3.5 * a.every());
                    assert!(a.kind == Kind::Lava || !e.collapse && e.sheet(a, SPREADS).is_none(), "no lava comes of it");
                    let pits: Vec<Scar> = (0..a.pits()).map(|n| a.pit(1, k, n, rad)).collect();
                    assert!(pits.iter().enumerate().all(|(n, p)| a.far(p.dir, rad) + p.radius < a.reach && !pits[..n].contains(p)), "{:?}", a);
                }
            }
        }
        assert!(crate::quakes::row("Terra").is_some_and(|r| r.slips + r.cracks == 0), "nothing at home is ever harmed");
    }
}
