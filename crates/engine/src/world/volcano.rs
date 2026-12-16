//! Terra's volcanoes in the world (docs/design/volcanoes.md steps 1 and 2; draft decision 2026-11-23): the bake's
//! cones (`bake::volcano`) put in the block grid, the heat round a live one's chamber and conduit, and the lava
//! generation keeps there. One temperature field: the far rock's (`Body::heat` as before) plus
//! `(T_chamber - T_far) * R / r` round the chamber and the same round the conduit; where it is over lava's freeze
//! point inside those hollows the cell holds lava at rest, a formula as the untouched sea is.
use super::*;
use crate::bake::volcano::Volcano;

/// A volcano placed in its body's block grid.
#[derive(Clone, Debug)]
pub struct Crater {
    pub v: Volcano,
    pub face: u8,
    /// The middle of its crater, in columns of its face.
    pub at: (f64, f64),
    /// The chamber's middle and the conduit's top, from the body's centre, m.
    pub chamber: DVec3,
    pub top: DVec3,
    /// Its chamber's heat, C (its province's `chamber`; 0: a dead volcano, cold).
    pub heat: f32,
    /// The layer its lava stands level under (the lake's surface): a live volcano whose crater holds a lake.
    pub lake: Option<i32>,
    /// Its lake's columns (i, j), sorted, and its lamps (`World::fluid_lamps`): at most LAKE_LAMPS, each the middle
    /// of a patch of the lake's surface from the body's centre and how many 2 x 2 patches' light it gives (a quarter
    /// of its columns), so the lake is as bright in sum as a lamp a 2 x 2 patch. Worked out once: the lake is a
    /// formula and never moves.
    pub lake_cols: Vec<(i32, i32)>,
    pub lamps: Vec<(DVec3, f32)>,
}

/// The most lamps a crater's lake gives (a 4 x 4 grid of patches over it), so torches beside it keep theirs.
pub const LAKE_LAMPS: i32 = 4;
/// A live volcano's cone is bare this many crater radii out from its middle: no plant on its upper cone.
// shortcut: a look by distance, standing in for heat, gas and fresh rock killing plants; a rule of the heat
// field once it takes the ground's surface as a boundary and plants read temperature
pub const BARE: f64 = 2.0;
/// The bare cone's ground.
pub(super) static BASALT: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| crate::blocks::BLOCKS.id("basalt"));

/// Lava's row of `data/fluids.toml` and its freeze point, C.
pub(super) fn lava() -> (u8, f32) {
    let rows = crate::fluids::FLUIDS.now();
    let k = rows.kind("lava").expect("data/fluids.toml has lava");
    (k, rows.get(k).freeze.as_ref().map_or(f32::INFINITY, |f| f.at))
}

/// Lava's pour heat, C (its row's `heat.pour`).
pub(super) fn lava_pour() -> f32 {
    let rows = crate::fluids::FLUIDS.now();
    rows.get(lava().0).heat.as_ref().map_or(1150.0, |h| h.pour)
}

impl Body {
    /// Its map's volcanoes in its grid (`with_map`, once the map is in: the lake is levelled on the ground as
    /// generated). A live one's lake stands a third of the crater's depth over its floor, and two metres under the
    /// lowest ground round the crater's rim, so it never spills; a whole layer, so its level is the same everywhere
    /// it is read (a closed gap's pressure is a whole number of units).
    pub(super) fn craters_of(&self, map: &Map) -> Vec<Crater> {
        let (m, k) = (map.m as usize, self.n as f64 / map.m as f64);
        let hot = ROCKS.provinces.get(crate::bake::rock::ARC as usize).and_then(|p| p.chamber).unwrap_or(0.0);
        map.volcanoes
            .iter()
            .map(|v| {
                let c = v.cell as usize;
                let (f, x, y) = (c / (m * m), c % m, (c / m) % m);
                let (ci, cj) = self.unwarp_col((x as f64 + 0.5) * k, (y as f64 + 0.5) * k);
                let face = f as u8;
                let (i0, j0) = (ci.floor() as i32, cj.floor() as i32);
                let floor = self.col_height(face, i0, j0);
                let heat = if v.alive { hot } else { 0.0 };
                // the map dug the crater in metres: on the warped grid its rim and lake are counted in the columns
                // of its place (near a corner the rim's ring fell inside the bowl and the lake was gone); the old
                // grid's as they were, to the bit
                let rc = if self.warp == 0.0 { v.crater as f64 } else { v.crater as f64 / self.col_m(f, ci, cj) };
                let reach = rc.ceil() as i32 + 3;
                let mut rim = f64::INFINITY;
                for (i, j) in (i0 - reach..=i0 + reach).flat_map(|i| (j0 - reach..=j0 + reach).map(move |j| (i, j))) {
                    let d = (i as f64 + 0.5 - ci).hypot(j as f64 + 0.5 - cj);
                    if (rc..rc + 1.5).contains(&d) {
                        let h = self.col_height(face, i, j);
                        rim = rim.min(h);
                    }
                }
                let level = (floor + v.depth as f64 / 3.0).min(rim - 2.0);
                let lake = (self.layer_of(level).floor() as i32).max(0);
                // shortcut: a crater too shallow for its lake has no lava at all (the bake's crater is deep enough on
                // every map seen), until the conduit's own top is drawn
                let lake = (heat > 0.0 && lake > self.first_air(floor)).then_some(lake);
                let up = self.dir(f, ci, cj);
                let chamber = up * (self.radius - SEA_DEPTH + v.chamber as f64);
                let top = up * self.layer_r(lake.unwrap_or_else(|| self.first_air(floor)) as f64);
                // the lake's columns: in the crater, the ground under the lake's surface (shortcut: a cave opening a
                // column whose ground stands over the lake is not counted, `lava_col` would give it lava)
                let mut lake_cols = Vec::new();
                let mut lamps = Vec::new();
                if let Some(l) = lake {
                    let r = rc.ceil() as i32 + 1;
                    lake_cols = (i0 - r..=i0 + r)
                        .flat_map(|i| (j0 - r..=j0 + r).map(move |j| (i, j)))
                        .filter(|&(i, j)| (i as f64 + 0.5 - ci).hypot(j as f64 + 0.5 - cj) < rc && self.first_air(self.col_height(face, i, j)) < l)
                        .collect();
                    lake_cols.sort_unstable();
                    let cell = ((2 * r + 1) as f64 / LAKE_LAMPS as f64).ceil() as i32;
                    for (a, b) in (0..LAKE_LAMPS).flat_map(|a| (0..LAKE_LAMPS).map(move |b| (a, b))) {
                        let at: Vec<DVec3> = lake_cols
                            .iter()
                            .filter(|&&(i, j)| (i - (i0 - r)) / cell == a && (j - (j0 - r)) / cell == b)
                            .map(|&(i, j)| self.dir(f, i as f64 + 0.5, j as f64 + 0.5) * self.layer_r(l as f64 - 0.5))
                            .collect();
                        if !at.is_empty() {
                            lamps.push((at.iter().sum::<DVec3>() / at.len() as f64, at.len() as f32 / 4.0));
                        }
                    }
                }
                Crater { v: *v, face, at: (ci, cj), chamber, top, heat, lake, lake_cols, lamps }
            })
            .collect()
    }
    /// A live volcano's hollows, as caves (`set_caves` carves them): its chamber, a ball, and its conduit, a ball a
    /// layer from the chamber's middle up to the lake's surface (so every column within its radius is hollow all the
    /// way). None for a dead one: its chamber is cold rock.
    pub(super) fn crater_caves(&self, c: &Crater) -> Vec<Cave> {
        let Some(lake) = c.lake else { return Vec::new() };
        let mid = self.layer_of(c.chamber.length());
        let mut out = vec![Cave::ball(c.face, DVec3::new(c.at.0, c.at.1, mid), c.v.chamber_r as f64)];
        out.extend((mid.floor() as i32..lake).map(|z| Cave::ball(c.face, DVec3::new(c.at.0, c.at.1, z as f64 + 0.5), c.v.conduit as f64)));
        out
    }
    /// Its volcanoes in its grid (none before generation 10's map).
    pub fn craters(&self) -> &[Crater] {
        self.baked.as_ref().map_or(&[], |b| &b.craters)
    }
    /// The rock's heat at point p (from the body's centre) whose far heat is `far`, C: the warmest of every live
    /// volcano's conduction, `(T_chamber - far) * R / r` from its chamber and the same from its conduit (a segment
    /// from the chamber's middle to its top, R its radius), all of `T_chamber` inside them.
    pub(super) fn volcano_heat(&self, p: DVec3, far: f32) -> f32 {
        let mut t = far;
        for c in self.craters().iter().filter(|c| c.heat > 0.0) {
            let ball = c.v.chamber_r as f64 / (p - c.chamber).length();
            let ax = c.top - c.chamber;
            let s = ((p - c.chamber).dot(ax) / ax.length_squared().max(1e-9)).clamp(0.0, 1.0);
            let pipe = c.v.conduit as f64 / (p - (c.chamber + ax * s)).length();
            let share = ball.max(pipe).min(1.0) as f32;
            t = t.max(far + (c.heat - far) * share);
        }
        t
    }
    /// Whether column (face, i, j) is on a live volcano's bare upper cone (`BARE`).
    pub(super) fn bare_cone(&self, face: u8, i: i32, j: i32) -> bool {
        self.craters().iter().any(|c| c.heat > 0.0 && c.face == face && (i as f64 + 0.5 - c.at.0).hypot(j as f64 + 0.5 - c.at.1) < BARE * c.v.crater as f64)
    }
    /// The live volcano whose hot ground direction d is on (ADR 0205, hot ground; from generation
    /// `HOT_GROUND`): its crater and its bare upper cone, within `BARE` crater radii of its middle in metres on the
    /// ground (by direction, so the same on the conformal grid and over a face's seam); None elsewhere, and in a
    /// world of an earlier generation. No animal is made, stands or walks there (`herds`).
    pub fn hot_ground(&self, d: DVec3) -> Option<&Crater> {
        if self.gen < HOT_GROUND {
            return None;
        }
        self.craters().iter().find(|c| c.heat > 0.0 && (d - c.top.normalize()).length() * c.top.length() < BARE * c.v.crater as f64)
    }
    /// The water tiles (`liquid::Col::tile`) of body `body` (this one) that hold a live crater's lake: what a client
    /// draws as generated lava, as it draws stored fluid.
    pub fn lava_tiles(&self, body: u16) -> Vec<Col> {
        let mut out: Vec<Col> = Vec::new();
        for c in self.craters().iter().filter(|c| c.lake.is_some()) {
            let r = c.v.crater as f64 + 1.0;
            let span = |v: f64| ((v - r).floor() as i32).div_euclid(TILE)..=((v + r).floor() as i32).div_euclid(TILE);
            out.extend(span(c.at.0).flat_map(|x| span(c.at.1).map(move |y| Col::new(body, c.face, x, y))));
        }
        out.sort_unstable();
        out.dedup();
        out
    }
    /// Whether column (face, i, j) lies within `reach` columns of a volcano's crater (no plant grows there).
    pub(super) fn in_crater(&self, face: u8, i: i32, j: i32, reach: i32) -> bool {
        self.craters().iter().any(|c| c.face == face && (i as f64 + 0.5 - c.at.0).hypot(j as f64 + 0.5 - c.at.1) < c.v.crater as f64 + reach as f64 + 1.0)
    }
    /// The heat a fluid at layer z of column (face, i, j) rests at, C (`liquid::Ground::heat`): where generation keeps
    /// lava (`lava_col`), its volcano's chamber heat, which by the formula holds it there liquid (the lake's lava
    /// is its conduit's, turned over); elsewhere the rock's and air's (`heat`), or `liquid::AMBIENT` without a map.
    pub fn rest_heat(&self, face: u8, i: i32, j: i32, z: f64) -> f32 {
        let [t] = self.rest_heats(face, i, j, [z]);
        t
    }
    /// `rest_heat` at several layers of one column, its column's part asked once (`Body::heats`).
    pub fn rest_heats<const N: usize>(&self, face: u8, i: i32, j: i32, zs: [f64; N]) -> [f32; N] {
        let d = |c: &Crater| (i as f64 + 0.5 - c.at.0).hypot(j as f64 + 0.5 - c.at.1);
        let lava = self.craters().iter().find(|c| c.face == face && c.lake.is_some() && d(c) < c.v.crater.max(c.v.chamber_r) as f64 + 1.0).map(|c| (c.heat, self.lava_col(face, i, j)));
        let rock = self.heats(face, i, j, zs);
        std::array::from_fn(|k| {
            let u = (zs[k] * U as f64) as i64;
            match &lava {
                Some((t, col)) if col.iter().any(|w| (w.0..w.1).contains(&u)) => *t,
                _ => rock.map_or(crate::liquid::AMBIENT, |r| r[k]),
            }
        })
    }
    /// The heat lava at layer z of column (face, i, j) rests at (`liquid::Ground::heat_of`): `rest_heat`, and in a
    /// live crater's bowl over its lake's floor, up to the crater's depth over the lake, its chamber's heat: the lake
    /// is its conduit's lava turned over, so lava an eruption lifts over the lake's rest level stays as hot as the
    /// lake (ADR 0236 stage 4; before it, lifted lava rested at the air's and froze in the crater). Only lava rests
    /// there: water in the bowl, its air and its rock stay `rest_heat`'s (`felt`, the water's phases; the review).
    pub fn fluid_heat(&self, face: u8, i: i32, j: i32, z: f64) -> f32 {
        let bowl = self.craters().iter().find(|c| {
            c.face == face && c.lake.is_some_and(|l| z < (l as f64 + c.v.depth as f64)) && (i as f64 + 0.5 - c.at.0).hypot(j as f64 + 0.5 - c.at.1) < c.v.crater as f64
        });
        match bowl {
            Some(c) if z >= self.first_air(self.col_height(face, i, j)) as f64 => c.heat,
            // a melted sea's lava rests at lava's pour heat, as a crater's lake at its chamber's (ADR 0437)
            // (in the generated lava only: lava poured or flowed anywhere else under the old level cools)
            _ if self.melt_sea_col(face, i, j).iter().any(|w| (w.0..w.1).contains(&((z * U as f64) as i64))) => lava_pour(),
            _ => self.rest_heat(face, i, j, z),
        }
    }
    /// The lava sea a melt left where the sea was (ADR 0437), as `lava_col` gives a crater's lake: lava from the
    /// column's floor to the old sea's level, open at the melt's stage 0, under the sheet of its crust (`ice_sheet`)
    /// after. Empty where no melt took the sea or the ground stands over it.
    pub fn melt_sea_col(&self, face: u8, i: i32, j: i32) -> Vec<(i64, i64, i64, u8)> {
        let Some((sea, stage)) = self.lava_sea(face, i, j) else { return Vec::new() };
        let zs = self.first_air(self.col_height(face, i, j)) as i64 * U;
        let top = if stage == 0 { (sea * U as f64) as i64 } else { sea.floor() as i64 * U };
        if top <= zs {
            return Vec::new();
        }
        vec![(zs, top, 0, lava().0)]
    }
    /// The lava generation keeps in column (face, i, j), as `liquid::Ground::generated_other` gives it: in a live
    /// volcano's chamber and conduit (the column's hollows, which in a volcano's foot are its own) and its crater's
    /// lake, where the heat there is over lava's freeze point. A hollow closed under the ground is full and holds the
    /// lake's head under pressure (`liquid::K`); the one open to the sky holds lava up to the lake's level. So all of
    /// it stands at one head: untouched, nothing moves.
    pub fn lava_col(&self, face: u8, i: i32, j: i32) -> Vec<(i64, i64, i64, u8)> {
        let d = |c: &Crater| (i as f64 + 0.5 - c.at.0).hypot(j as f64 + 0.5 - c.at.1);
        let Some(c) = self.craters().iter().find(|c| c.face == face && c.lake.is_some() && d(c) < c.v.crater.max(c.v.chamber_r) as f64 + 1.0) else { return Vec::new() };
        let (kind, freeze) = lava();
        let molten = |z: f64| self.heat(face, i, j, z).is_some_and(|t| t > freeze);
        let lake = c.lake.expect("found with one") as i64 * U;
        let zs = self.first_air(self.col_height(face, i, j));
        let mut open = if d(c) < c.v.crater as f64 { zs } else { i32::MAX };
        let mut out = Vec::new();
        for &(lo, hi) in self.col_caves(face, i, j) {
            if hi >= zs {
                open = open.min(lo);
            } else if molten((lo + hi) as f64 * 0.5) {
                out.push((lo as i64 * U, hi as i64 * U, (lake - hi as i64 * U).max(0) / crate::liquid::K, kind));
            }
        }
        // the lake's heat: its conduit's top under it
        let (ci, cj) = (c.at.0.floor() as i32, c.at.1.floor() as i32);
        if open < i32::MAX && lake > open as i64 * U && self.heat(face, ci, cj, c.lake.unwrap() as f64 - 0.5).is_some_and(|t| t > freeze) {
            out.push((open as i64 * U, lake, 0, kind));
        }
        out
    }
}

/// What a chamber did in a step of `World::erupt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Its pressure passed nine tenths of what its plug bears: the warning.
    Stirs,
    /// Its pressure passed its plug's: the conduit opened.
    Erupts,
    /// The melt over its rest is spent: the conduit closed.
    Ends,
}

/// A live crater's chamber (`World::chamber`), in units of melt (`liquid::U` a cubic metre).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chamber {
    /// The melt over its rest, and whether its conduit is open.
    pub fill: f64,
    pub open: bool,
    /// The melt over its rest its plug bears (`plug / bulk` of its volume), and the plug's strength, MPa.
    pub holds: f64,
    pub plug: f64,
    /// What arrives from below a second, and what pours from the crater a second while it erupts.
    pub supply: f64,
    pub flow: f64,
}

impl Chamber {
    /// Its overpressure, MPa: `bulk` times its fill over its volume.
    pub fn pressure(&self) -> f64 {
        self.plug * self.fill / self.holds
    }
    /// Seconds until it erupts (0 while it does).
    pub fn next(&self) -> f64 {
        if self.open { 0.0 } else { ((self.holds - self.fill) / self.supply).max(0.0) }
    }
}

/// Lava bombs a crater throws each second its conduit is open (`World::bombs`): few, so a server carries them.
pub const BOMBS: u8 = 4;

impl World {
    /// The chamber of the home's crater k (`Body::craters`' order), None for a dead one or a province that never
    /// erupts. A chamber not stepped yet starts filled a share of its plug's by a hash of the seed and its cell, so
    /// a planet's volcanoes do not erupt together.
    pub fn chamber(&self, k: usize) -> Option<Chamber> {
        let b = &self.bodies[0];
        let c = b.craters().get(k).filter(|c| c.lake.is_some())?;
        let e = ROCKS.provinces.get(crate::bake::rock::ARC as usize)?.eruption?;
        let v = 4.0 / 3.0 * std::f64::consts::PI * (c.v.chamber_r as f64).powi(3) * U as f64;
        let holds = v * e.plug as f64 / e.bulk as f64;
        // a chamber of no volume is none (its pressure would be 0 / 0)
        if holds <= 0.0 {
            return None;
        }
        let seed = b.map().map_or(0, |m| m.seed);
        let (fill, open) = self.water.chambers.get(k).copied().unwrap_or_else(|| {
            let h = fnv(fnv(FNV0, &seed.to_le_bytes()), &c.v.cell.to_le_bytes());
            ((h >> 11) as f64 / (1u64 << 53) as f64 * holds, false)
        });
        Some(Chamber { fill, open, holds, plug: e.plug as f64, supply: v * e.supply as f64 / self.sky.year, flow: e.effuse as f64 * U as f64 })
    }

    /// `dt` seconds of the home's live chambers (volcanoes.md "Eruptions"; the server's, once a second with its heat
    /// step): each fills at its supply; past its plug its conduit opens and the melt over its rest enters the stored
    /// lava at its conduit's foot (the chamber's middle, in the crater's middle column), at its flow, until it is
    /// spent: counted as it arrives from below (`Liquids::erupted`), it lifts the lake up the conduit, and the lake
    /// spills over its rim's lowest notch by the ordinary flow (ADR 0236 stage 4). A handful of numbers a step,
    /// whatever the world's size.
    /// shortcut: the melt enters at a fixed flow, not one its overpressure drives through the conduit, until a
    /// conduit's flow law; and the lake does not drain back as the chamber's pressure falls.
    /// shortcut: poured whether a player is near or not (the liquid step runs on every stored column of a loaded
    /// body, and the home always is); held while the home is not loaded.
    pub fn erupt(&mut self, dt: f64) -> Vec<(usize, Stage)> {
        let mut out = Vec::new();
        let b = self.bodies[0].clone();
        if b.craters().iter().all(|c| c.lake.is_none()) {
            return out;
        }
        let lava = lava().0;
        for (k, c) in b.craters().iter().enumerate() {
            let Some(mut ch) = self.chamber(k) else { continue };
            if self.water.chambers.len() <= k {
                let all: Vec<(f64, bool)> = (0..b.craters().len()).map(|k| self.chamber(k).map_or((0.0, false), |c| (c.fill, c.open))).collect();
                self.water.chambers = all;
            }
            let was = ch.fill;
            // shortcut: no melt arrives while the conduit is open (a call pours at most a second's flow, so a coarse
            // step's supply outgrew the pour and it erupted for ever; the review): some 0.6 % of an eruption's melt at
            // the world's pace, until the supply and the pour run on one clock
            if !ch.open {
                ch.fill += ch.supply * dt;
            }
            if !ch.open && ch.fill > ch.holds {
                ch.open = true;
                out.push((k, Stage::Erupts));
            } else if !ch.open && was <= 0.9 * ch.holds && ch.fill > 0.9 * ch.holds {
                out.push((k, Stage::Stirs));
            }
            if ch.open && self.loaded(0) {
                // at most a second's flow a call: a coarse step (`/timewarp`) fills the chamber on the world's clock, but
                // the lava's flow runs at its own steps, and a coarse step's melt in one column stood kilometres
                // tall over the bowl, at the air's heat, and froze to a pillar of basalt
                let n = (ch.flow * dt.min(1.0)).min(ch.fill.floor()) as i64;
                let World { bodies, edits, water, sky, time, .. } = self;
                let g = Solid::at(bodies, edits, sky, *time);
                // the conduit's foot; refused there (its cell built over, its gap full of layers), the eruption ends
                // with its melt left below, rather than open and telling every second for ever (the review of ADR 0220)
                let foot = Col::new(0, c.face, c.at.0.floor() as i32, c.at.1.floor() as i32);
                let z = b.layer_of(c.chamber.length()).floor() as i32;
                let poured = n > 0 && g.gaps(foot).iter().any(|&(lo, hi)| lo <= z && z < hi) && water.pour_kind(&g, foot, z, n, lava);
                if poured {
                    ch.fill -= n as f64;
                    water.erupted += n;
                } else if n > 0 {
                    ch.fill = 0.0;
                }
                if ch.fill < 1.0 {
                    ch.open = false;
                    out.push((k, Stage::Ends));
                }
            }
            self.water.chambers[k] = (ch.fill, ch.open);
        }
        out
    }

    /// The lava bombs crater k throws this second of its eruption (bugs/2026-11-26_14-53-31; `seed` the server's
    /// and the tick's): `BOMBS` blobs of melt, each a `lava bomb` block 1.5 to 6 m out from `bomb_from` the way it flies, thrown up at
    /// 25..45 m/s within 34 degrees of its up, tumbling. The server makes them bodies, which fly by the planet's
    /// gravity. shortcut: the melt they carry is not taken from the chamber (a cubic metre each against tens a second
    /// poured), until bombs grow big or many.
    pub fn bombs(&self, k: usize, seed: u64) -> Vec<crate::impact::Thrown> {
        let b = &self.bodies[0];
        let Some(from) = self.bomb_from(k) else { return Vec::new() };
        let c = &b.craters()[k];
        let up = b.dir(c.face as usize, c.at.0, c.at.1);
        let (s1, s2) = up.any_orthonormal_pair();
        let block = crate::blocks::BLOCKS.id("lava bomb");
        (0..BOMBS)
            .map(|n| {
                let h = fnv(fnv(FNV0, &seed.to_le_bytes()), &[k as u8, (k >> 8) as u8, n]);
                let h2 = fnv(h, &[1]);
                let r = |s: u32| ((h >> s) & 0xffff) as f64 / 65535.0;
                let r2 = |s: u32| ((h2 >> s) & 0xffff) as f64 / 65535.0;
                let (tilt, turn) = (r(0) * 0.6, r(16) * std::f64::consts::TAU);
                let side = s1 * turn.cos() + s2 * turn.sin();
                let d = up * tilt.cos() + side * tilt.sin();
                // each a step further out its own way (1.5 m apart), so a second's bombs never start in each other: bodies
                // started overlapping are parted at great cost (24 at one point held a tick 61 ms)
                crate::impact::Thrown { block, pos: from + side * (1.5 + 1.5 * n as f64), v: d * (25.0 + 20.0 * r(32)), w: (s1 * (r2(0) - 0.5) + s2 * (r2(16) - 0.5)) * 6.0 }
            })
            .collect()
    }

    /// Where crater k's lava bombs are thrown from: 2 m over the first open cell over its lake's middle (a crater
    /// filled with rock or blocks throws from its top); None for a crater with no lake.
    pub fn bomb_from(&self, k: usize) -> Option<DVec3> {
        let b = &self.bodies[0];
        let c = b.craters().get(k)?;
        let mut at = Block { body: 0, face: c.face, pos: IVec3::new(c.at.0.floor() as i32, c.at.1.floor() as i32, c.lake?) };
        while crate::blocks::BLOCKS.solid(self.block(at)) {
            at.pos.z += 1;
        }
        Some(self.block_centre(at) + b.dir(c.face as usize, c.at.0, c.at.1) * 2.0)
    }

    /// A lava bomb came to rest hot at cell `at`: its cubic metre of melt poured there as counted lava
    /// (`Liquids::erupted`), a small splash that runs; whether there was room.
    pub fn splash(&mut self, at: Block) -> bool {
        self.pour_melt(at, 1)
    }
    /// `m3` cubic metres of melt poured in cell `at` as counted lava, at once; whether there was room.
    pub fn pour_melt(&mut self, at: Block, m3: i64) -> bool {
        let World { bodies, edits, water, sky, time, .. } = self;
        let g = Solid::at(bodies, edits, sky, *time);
        let ok = water.pour_kind(&g, World::col(at), at.pos.z, m3 * U, lava().0);
        if ok {
            water.erupted += m3 * U;
        }
        ok
    }

    /// `pour_melt` laid at once as the pool it ends as, asleep (`Liquids::pour_pool`), within `reach` m of the cell; false,
    /// and nothing poured, where it would run further or onto water.
    pub fn lay_melt(&mut self, at: Block, m3: i64, reach: f64) -> bool {
        let mid = self.block_centre(at);
        let World { bodies, edits, water, sky, time, .. } = self;
        let g = Solid::at(bodies, edits, sky, *time);
        let b = &bodies[at.body as usize];
        // (along the ground: the column's place at the cell's own height)
        let r = (mid - b.centre).length();
        let within = |c: Col| (b.centre + b.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5) * r).distance(mid) < reach;
        let ok = water.pour_pool(&g, World::col(at), at.pos.z, m3 * U, lava().0, within);
        if ok {
            water.erupted += m3 * U;
        }
        ok
    }

    /// The fluid lying in `at`'s column, and what is joined to it, laid at rest (`Liquids::settle_at`).
    pub fn settle_at(&mut self, at: Block) {
        let World { bodies, edits, water, sky, time, .. } = self;
        water.settle_at(&Solid::at(bodies, edits, sky, *time), World::col(at));
    }

    /// Tops the live chamber of the home's nearest to world point p up to its plug's strength, so it erupts by the
    /// rule at the next step (a command's, `/erupt`): its crater's index, None without a live one.
    pub fn force_eruption(&mut self, p: DVec3) -> Option<usize> {
        let b = self.bodies[0].clone();
        let k = (0..b.craters().len()).filter(|&k| self.chamber(k).is_some()).min_by(|&x, &y| {
            let d = |k: usize| (b.centre + b.craters()[k].top - p).length();
            d(x).total_cmp(&d(y))
        })?;
        self.erupt(0.0);
        let ch = self.chamber(k)?;
        // (while it erupts, nothing: topped up every second it would never end)
        if !ch.open {
            self.water.chambers[k].0 = ch.fill.max(ch.holds);
        }
        Some(k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world of generation 10 on the first small planet with a live volcano; `dead`: the same map with it dead.
    fn world(dead: bool) -> World {
        world_of(dead, VOLCANOES)
    }
    /// `world` in a world of generation `gen`.
    fn world_of(dead: bool, gen: u8) -> World {
        let (seed, map) = crate::bake::volcano::tests::live_seed();
        let map = if dead {
            let mut m = Map::from_bytes(&map.to_bytes()).unwrap();
            m.volcanoes.iter_mut().for_each(|v| v.alive = false);
            Arc::new(m)
        } else {
            map
        };
        World::with_grid(768, crate::bodies::moon_columns(768), seed, Some(map), None, 0.0, gen)
    }
    fn live(w: &World) -> Crater {
        w.bodies[0].craters().iter().find(|c| c.heat > 0.0).expect("a live volcano").clone()
    }

    /// A pit `n` x `n` columns and `deep` layers at the spawn (cold ground, far from the volcano), `units` of fluid
    /// `kind` poured into each column: its columns, row by row, and its floor layer.
    fn pit(w: &mut World, n: i32, deep: i32, units: i64, kind: u8) -> (Vec<Col>, i32) {
        let b = w.bodies[0].clone();
        let (f, i, j) = b.locate(b.spawn);
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let top = b.first_air(b.col_height(f, i, j));
        let z0 = top - deep;
        let cols: Vec<Col> = (0..n).flat_map(|a| (0..n).map(move |e| Col::new(0, f, i + a, j + e))).collect();
        for c in &cols {
            for z in z0..top + 3 {
                w.set_block(Block { body: 0, face: f, pos: IVec3::new(c.i(), c.j(), z) }, AIR);
            }
        }
        let World { bodies, edits, water, sky, time, .. } = w;
        let g = Solid::at(bodies, edits, sky, *time);
        for &c in &cols {
            assert!(water.pour_kind(&g, c, z0, units, kind));
        }
        (cols, z0)
    }

    /// The rock's heat a column (`Body::heats`) is made from its column's part once and kept until the land is
    /// reshaped: a scar's pool asked it of every lava node once a second, 360-585 ms (docs/perf-debt.md). What is kept
    /// gives the very heat made afresh (the reference), round the spawn and the live volcano, before a scar and after.
    #[test]
    fn a_columns_rock_heat_is_made_once_and_kept_until_a_scar() {
        use super::body::PARTS_MADE;
        let w = world(false);
        let b = w.bodies[0].clone();
        let c = live(&w);
        let (f, i, j) = b.locate(b.spawn);
        let mut cols: Vec<(u8, i32, i32)> = (0..20).flat_map(|a| (0..20).map(move |e| (f as u8, i as i32 + a, j as i32 + e))).collect();
        cols.extend((-10..10).flat_map(|a| (-10..10).map(move |e| (c.face, c.at.0 as i32 + a * 3, c.at.1 as i32 + e * 3))));
        // (at the layers of the ground before the scar)
        let tops: Vec<f64> = cols.iter().map(|&(f, i, j)| b.first_air(b.col_height(f, i, j)) as f64).collect();
        let heats = |made: bool| -> Vec<Option<[f32; 3]>> {
            cols.iter().zip(&tops).map(|(&(f, i, j), &top)| {
                let zs = [top - 3.0, top, top + 0.4];
                if made { b.heats_made(f, i, j, zs) } else { b.heats(f, i, j, zs) }
            }).collect()
        };
        // and `col_height`, which reads the height kept with it
        let heights = || cols.iter().all(|&(f, i, j)| {
            let (x, y) = (i as f64 + 0.5, j as f64 + 0.5);
            b.col_height(f, i, j) == b.height_at(f as usize, x, y, b.dir(f as usize, x, y), 0)
        });
        let before = heats(true);
        PARTS_MADE.with(|n| n.set(0));
        assert_eq!(heats(false), before, "kept and made afresh");
        let first = PARTS_MADE.with(|n| n.get());
        assert!(first <= cols.len(), "{first} parts for {} columns", cols.len());
        assert_eq!(heats(false), before);
        assert_eq!(PARTS_MADE.with(|n| n.get()), first, "the second time, none made");
        assert!(cols.iter().all(|&(f, i, j)| b.kept_height(f, i, j).is_some()) && heights(), "the heights kept");
        // a scar at the spawn: its columns' heights are new, and so their heats
        b.add_scar(crate::world::Scar { dir: b.spawn, radius: 12.0, depth: 6.0, rim: 1.0 });
        let after = heats(true);
        assert_ne!(after, before, "the scar moved no heat");
        assert_eq!(heats(false), after, "kept across the scar");
        assert!(heights(), "the heights, across the scar");
    }

    /// A column's plants where no tile holds them, kept until a scar, and its baked year: both as made afresh.
    #[test]
    fn a_columns_plants_and_year_are_kept_as_made() {
        let w = world(false);
        let b = w.bodies[0].clone();
        assert!(b.tiles.plants.lock().unwrap().is_empty(), "plants looked at for the spawn, before the caves, were kept");
        let (f, i, j) = b.locate(b.spawn);
        let cols: Vec<(u8, i32, i32)> = (-24..24).flat_map(|a| (-24..24).map(move |e| (f as u8, i as i32 + a, j as i32 + e))).collect();
        let made = || cols.iter().map(|&(f, i, j)| b.col_plants_made(f, i, j)).collect::<Vec<_>>();
        let kept = || cols.iter().map(|&(f, i, j)| b.col_plants(f, i, j)).collect::<Vec<_>>();
        let before = made();
        assert!(before.iter().any(|p| !p.is_empty()), "no plant round the spawn");
        assert_eq!((kept(), kept()), (before.clone(), before.clone()), "made, then kept");
        assert!(cols.iter().all(|c| b.tiles.plants.lock().unwrap().contains_key(c)), "a column's plants were not kept");
        b.add_scar(crate::world::Scar { dir: b.spawn, radius: 12.0, depth: 6.0, rim: 1.0 });
        let after = made();
        assert_ne!(after, before, "the scar moved no plant");
        assert_eq!((kept(), kept()), (after.clone(), after), "across the scar");
        for &(f, i, j) in &cols {
            let (g, x, y) = (f as usize, i as f64 + 0.5, j as f64 + 0.5);
            let year = b.climate_at(g, x, y).map(|c| (c.0, c.1, b.sea_share(g, x, y).unwrap_or(0.0)));
            assert_eq!((b.col_climate(f, i, j), b.col_climate(f, i, j)), (year, year));
        }
    }

    /// Plants made while a scar is landing, from a tree's spot it has not dropped yet, are not kept: the epoch moves once
    /// more after the spots are gone (`reshaped`).
    #[test]
    fn plants_made_while_a_scar_lands_are_not_kept() {
        let w = world(false);
        let b = w.bodies[0].clone();
        let before = b.scar_epoch();
        std::thread::scope(|s| {
            // the scar stops at the spots, its epoch already moved
            let spots = b.baked.as_ref().unwrap().spots.lock().unwrap();
            let scar = s.spawn(|| b.add_scar(crate::world::Scar { dir: b.spawn, radius: 12.0, depth: 6.0, rim: 1.0 }));
            while b.scar_epoch() == before {
                assert!(!scar.is_finished(), "the scar landed without moving the epoch");
                std::thread::yield_now();
            }
            let asked = b.scar_epoch();
            drop(spots);
            scar.join().unwrap();
            assert_ne!(b.scar_epoch(), asked, "`col_plants` would keep what it made from a spot of before the scar");
        });
    }

    /// Lava lights what is round it as a lamp block does (lava basics): a lamp at a stored pool's surface beside the
    /// block next to it, in lava's light, and none for water; a live crater's lake, untouched, gives lamps too.
    #[test]
    fn a_lava_pool_lights_the_block_beside_it_and_water_does_not() {
        let rows = crate::fluids::FLUIDS.now();
        for kind in [lava().0, crate::fluids::WATER] {
            let mut w = world(false);
            let (cols, z0) = pit(&mut w, 1, 2, U, kind);
            let beside = w.block_centre(Block { body: 0, face: cols[0].face(), pos: IVec3::new(cols[0].i() + 1, cols[0].j(), z0) });
            let lamps = w.fluid_lamps(&vec![beside; w.bodies.len()], 48.0);
            let lit = lamps.iter().any(|l| (l.1 - beside).length() < 1.5 && l.2 == rows.get(kind).light);
            assert_eq!(lit, kind != crate::fluids::WATER, "kind {kind}: lamps {lamps:?}");
        }
    }

    /// A live crater's lake lights by a few lamps worked out once (the review of lava basics): at most 16, as bright in
    /// sum as a lamp for every 2 x 2 columns of it, and the same lamps once its columns are stored and woken.
    #[test]
    fn a_craters_lake_lights_by_at_most_sixteen_lamps_that_hold_when_it_is_stored() {
        let mut w = world(false);
        let c = live(&w);
        let light = crate::fluids::FLUIDS.now().get(lava().0).light[0];
        let eye = w.bodies[0].centre + c.top;
        let cams = vec![eye; w.bodies.len()];
        // this lake's own (another crater's lamps lie in reach too): what lies within its lamps' farthest from the eye
        let far = c.lamps.iter().map(|l| (w.bodies[0].centre + l.0 - eye).length()).fold(0.0, f64::max) + 2.0;
        let near = |w: &World| -> Vec<(u16, DVec3, [f32; 3])> {
            let mut v: Vec<_> = w.fluid_lamps(&cams, 300.0).into_iter().filter(|l| (l.1 - eye).length() < far).collect();
            v.sort_by(|a, b| a.1.to_array().partial_cmp(&b.1.to_array()).unwrap());
            v
        };
        let lamps = near(&w);
        let sum: f32 = lamps.iter().map(|l| l.2[0] / light).sum();
        let want = c.lake_cols.len() as f32 / 4.0;
        assert!(want > 16.0, "a lake whose lamp a 2 x 2 patch ({want}) would pass the cap");
        assert!(!lamps.is_empty() && lamps.len() <= 16, "the lake's lamps: {}", lamps.len());
        assert!((sum - want).abs() < 1e-3 * want, "as bright as {want} patches: {sum}");
        {
            let World { bodies, edits, water, sky, time, .. } = &mut w;
            let g = Solid::at(bodies, edits, sky, *time);
            let cols: Vec<Col> = c.lake_cols.iter().map(|&(i, j)| Col::new(0, c.face, i, j)).collect();
            cols.iter().for_each(|&k| water.materialize(&g, k));
            cols.iter().for_each(|&k| water.regap(&g, k));
            assert!(water.stored() > 0);
        }
        assert_eq!(near(&w), lamps, "storing its columns moves no lamp");
    }

    /// Lava poured into a pit on cold ground freezes to basalt on the world's heat, its own loss at half pace (lava's row): a pit
    /// 3 x 3 and lava two blocks deep in each column. Every unit that froze is booked, so lava's ledger plus what froze
    /// is what was poured.
    ///
    /// The hand calculation for the whole pool (lava 2600 kg/m3, c 1200 J/(kg K), L 400 kJ/kg, k 1.5 W/(m K), poured
    /// at 1150 C, freezing at 1000 C, air and rock at about 15 C, rock effusivity 2200 W s^0.5/(m2 K)):
    /// - to hold: 9 columns of 5200 kg, 150 K of heat (9.4e8 J each) and the freeze (2.1e9 J each): 2.7e10 J;
    /// - the top, 9 m2 through 1 m of its own lava (0.67 m2 K/W) to a surface near 100 C: 1500 W/m2, 13.5 kW;
    /// - the bottom, 9 m2 through the same and the rock's warming (0.25 m2 K/W after a day, 0.55 after five):
    ///   about 1000 W/m2, 9 kW; the 12 outer sides, 24 m2 through half a block (0.33) and the rock: 1500 W/m2, 35 kW;
    /// - about 57 kW while it cools to the freeze point (8.4e9 J, 1.5e5 s), about 50 kW while it freezes (1.9e10 J,
    ///   the depth falling as it goes: 3.7e5 s). So about 5.2e5 s, six days real. The world's heat (flows times
    ///   `HEAT_PACE`, stored heats over `LIGHT`) runs it 300 times real, lava's row slows its own loss by half: 3,470 s.
    #[test]
    fn a_lava_pool_on_cold_ground_freezes_to_basalt_in_its_time_and_the_ledger_holds() {
        // at the server's step (a second) and a coarser one: the same physics, the same answer
        for dt in [1.0, 10.0] {
            let mut w = world(false);
            let kind = lava().0;
            let (cols, z0) = pit(&mut w, 3, 3, 2 * U, kind);
            let mid = cols[4];
            let ta = w.ground().heat(mid, z0 as f64 + 1.0);
            assert!(ta < 60.0, "cold ground: {ta} C");
            assert_eq!(w.water.temp_at(mid, z0), Some(1150.0), "poured at its row's heat");
            let basalt = crate::blocks::BLOCKS.id("basalt");
            let poured = 9 * 2 * U;
            let ledger = |w: &World| w.water.counted_of(kind) + w.water.froze.get(&kind).copied().unwrap_or(0);
            let mut t = 0.0;
            while w.water.total_of(kind) > 0 && t < 6.0e6 {
                w.cool_fluids(dt, |_| false);
                w.step_water();
                t += dt;
                if (t as i64) % 2_000 == 0 {
                    assert_eq!(ledger(&w), poured, "the ledger at {t} s");
                }
            }
            let row = crate::fluids::FLUIDS.now().get(kind).heat.as_ref().unwrap().pace as f64;
            let hand = 5.2e5 / (crate::interior::HEAT_PACE * crate::interior::LIGHT * row);
            eprintln!("dt {dt}: the pool froze through in {t:.0} s ({:.1} hours), by hand {hand:.0} s", t / 3600.0);
            assert!(t > hand / 2.0 && t < hand * 2.0, "dt {dt}: froze in {t} s, by hand {hand} s");
            assert_eq!((w.water.total_of(kind), ledger(&w)), (0, poured), "dt {dt}: all of it froze, every unit booked");
            let blocks = cols.iter().flat_map(|c| (z0..z0 + 2).map(move |z| Block { body: 0, face: c.face(), pos: IVec3::new(c.i(), c.j(), z) })).filter(|&b| w.block(b) == basalt).count();
            eprintln!("{blocks} blocks of basalt in the pit, {} units froze", w.water.froze[&kind]);
            assert!((16..=18).contains(&blocks), "dt {dt}: {blocks} blocks of basalt for 18 poured");
        }
    }

    /// Molten metals (ADR draft-molten-metals) are fluids like lava: molten copper poured on a pit's floor runs into a
    /// hole a layer under it, glows, and on cold ground freezes back into blocks of copper, every unit booked, so the
    /// metal poured is the metal frozen, a block for each U.
    #[test]
    fn molten_copper_runs_into_a_hole_and_freezes_back_into_copper_its_mass_kept() {
        let mut w = world(false);
        let rows = crate::fluids::FLUIDS.now();
        let kind = rows.kind("molten copper").expect("the molten copper row");
        assert!(rows.get(kind).glows());
        let (cols, z0) = pit(&mut w, 2, 2, 1, kind);
        let cell = |c: Col, z: i32| Block { body: 0, face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
        // a hole a layer deep under the far column, then two blocks of it poured at the near one
        let hole = cell(cols[3], z0 - 1);
        w.set_block(hole, AIR);
        w.regap(hole);
        let poured = {
            let World { bodies, edits, water, sky, time, .. } = &mut w;
            let g = Solid::at(bodies, edits, sky, *time);
            assert!(water.pour_kind(&g, cols[0], z0, 2 * U, kind));
            water.total_of(kind)
        };
        let ledger = |w: &World| w.water.counted_of(kind) + w.water.froze.get(&kind).copied().unwrap_or(0);
        assert_eq!(ledger(&w), poured);
        for _ in 0..600 {
            w.step_water();
        }
        let g = w.ground();
        assert_eq!(w.water.kind_in(&g, cols[3], z0 - 1), Some(kind), "it ran into the hole");
        drop(g);
        let copper = crate::blocks::BLOCKS.id("copper");
        let mut t = 0;
        while w.water.total_of(kind) > 0 && t < 100_000 {
            w.cool_fluids(10.0, |_| false);
            w.step_water();
            t += 1;
            assert_eq!(ledger(&w), poured, "the ledger at step {t}");
        }
        assert_eq!(w.water.total_of(kind), 0, "frozen through");
        let blocks = cols.iter().flat_map(|&c| (z0 - 1..z0 + 3).map(move |z| cell(c, z))).filter(|&b| w.block(b) == copper).count() as i64;
        eprintln!("froze in {} s: {blocks} blocks of copper, {} units frozen", t * 10, w.water.froze[&kind]);
        assert_eq!(w.block(hole), copper, "the hole holds copper");
        // what froze short of a block (a thin sheet's crust, `hand_crust`) is kept in `crust` until its column's next
        // freeze makes it a block: blocks and crust are all that was poured
        let crust: i64 = w.water.crust.iter().filter(|(k, _)| k.1 == kind).map(|(_, c)| c.1).sum();
        assert_eq!(blocks * U + crust, poured, "{blocks} blocks and {crust} units of crust");
    }

    /// The review of 82710449: water poured on molten copper boils off, its skin freezing to copper (the rows' `reacts`,
    /// their real heats), and molten copper burns as lava does (`lava_at`: any hot fluid), water does not.
    #[test]
    fn water_on_molten_copper_boils_and_molten_copper_burns() {
        let mut w = world(false);
        let kind = crate::fluids::FLUIDS.now().kind("molten copper").unwrap();
        let (cols, z0) = pit(&mut w, 1, 4, 2 * U, kind);
        let mid = |w: &World, z: f64| {
            let c = cols[0];
            let b = Block { body: 0, face: c.face(), pos: IVec3::new(c.i(), c.j(), z0) };
            w.block_centre(b) + crate::phys::up(w, w.block_centre(b)) * z
        };
        assert!(w.lava_at(mid(&w, 0.0)), "in molten copper");
        let v0 = w.water.vapour.get(&crate::fluids::WATER).copied().unwrap_or(0);
        {
            let World { bodies, edits, water, sky, time, .. } = &mut w;
            let g = Solid::at(bodies, edits, sky, *time);
            assert!(water.pour_kind(&g, cols[0], z0 + 2, U / 2, crate::fluids::WATER));
        }
        w.cool_fluids(1.0, |_| false);
        let v1 = w.water.vapour.get(&crate::fluids::WATER).copied().unwrap_or(0);
        assert!(v1 > v0, "the water boiled off");
        assert!(w.water.froze.get(&kind).copied().unwrap_or(0) > 0, "its skin froze");
        // water alone does not burn
        let mut w = world(false);
        let (wc, wz) = pit(&mut w, 1, 2, U, crate::fluids::WATER);
        let b = Block { body: 0, face: wc[0].face(), pos: IVec3::new(wc[0].i(), wc[0].j(), wz) };
        assert!(!w.lava_at(w.block_centre(b)), "water is no lava");
    }

    /// Freezing buries nothing: while the cell is taken (a player in it) the lava sets no block there and every unit
    /// stays booked; once it is free the lava freezes through as before, and the edit names the air it filled.
    #[test]
    fn freezing_lava_waits_while_its_cell_is_taken() {
        let mut w = world(false);
        let kind = lava().0;
        let (cols, z0) = pit(&mut w, 1, 2, U, kind);
        let basalt = crate::blocks::BLOCKS.id("basalt");
        let cell = Block { body: 0, face: cols[0].face(), pos: IVec3::new(cols[0].i(), cols[0].j(), z0) };
        let ledger = |w: &World| w.water.counted_of(kind) + w.water.froze.get(&kind).copied().unwrap_or(0);
        for _ in 0..10_000 {
            assert!(w.cool_fluids(60.0, |_| true).is_empty(), "no block while the cell is taken");
            w.step_water();
            assert_eq!(ledger(&w), U, "every unit booked");
        }
        assert_eq!(w.block(cell), AIR, "the taken cell holds no basalt");
        let mut set = Vec::new();
        for _ in 0..10_000 {
            set.extend(w.cool_fluids(60.0, |_| false));
            w.step_water();
        }
        assert_eq!(set, vec![(cell, AIR, basalt)], "free, it froze to a block that filled the air");
        assert_eq!((w.block(cell), w.water.total_of(kind), ledger(&w)), (basalt, 0, U));
    }

    /// Water's phases through the world's edits (liquids.md step 5): a pond 2 1/3 blocks deep under -30 C air freezes,
    /// but while its cell is taken (a player in it) no ice is set there and the freeze holds at the one block booked,
    /// waiting (decision D), every unit booked; free, the ice is set where the water's top was, once, then the next block
    /// under it, the third of a block short of one stays water; in +20 C air it all melts back to exactly its water.
    #[test]
    fn freezing_water_never_buries_a_player_and_its_ice_melts_back_in_warm_air() {
        // (on the land it was written for, a spawn on cold ground: on hill country seed 2's spawn lies on rock at 58 C,
        // which keeps the pond over freezing in any air)
        let (seed, map) = crate::bake::volcano::tests::live_seed_v11();
        let mut w = World::with_grid(768, crate::bodies::moon_columns(768), seed, Some(map), None, 0.0, VOLCANOES);
        let water = crate::fluids::WATER;
        let units = 2 * U + U / 3;
        let (cols, z0) = pit(&mut w, 1, 3, units, water);
        let ice = crate::blocks::BLOCKS.id("ice");
        let cell = |z| Block { body: 0, face: cols[0].face(), pos: IVec3::new(cols[0].i(), cols[0].j(), z) };
        let ledger = |w: &World| w.water.counted() + w.water.vapour.get(&water).copied().unwrap_or(0) + w.water.froze.get(&water).copied().unwrap_or(0);
        let (cold, warm) = (|_: Col, _: f64| Some(-30.0), |_: Col, _: f64| Some(20.0));
        for _ in 0..1000 {
            assert!(w.cool_fluids_in(600.0, |_| true, Some(&cold)).is_empty(), "no ice while the cell is taken");
            w.step_water();
            assert_eq!(ledger(&w), units, "every unit booked");
            assert!(w.water.waiting.len() <= 1, "one block waits: {:?}", w.water.waiting);
        }
        assert_eq!((w.block(cell(z0 + 2)), w.water.total(), w.water.waiting.len()), (AIR, units - U, 1), "one block waiting for the cell, the rest water");
        let mut set = Vec::new();
        for _ in 0..1000 {
            set.extend(w.cool_fluids_in(600.0, |_| false, Some(&cold)));
            w.step_water();
        }
        assert_eq!(set, vec![(cell(z0 + 2), AIR, ice), (cell(z0 + 1), AIR, ice)], "free, the waiting block once, then the next under it");
        assert_eq!((w.water.total(), ledger(&w)), (U / 3, units), "short of a block, water");
        let mut t = 0.0;
        while (w.block(cell(z0 + 2)) == ice || w.block(cell(z0 + 1)) == ice) && t < 1e7 {
            set.extend(w.cool_fluids_in(600.0, |_| false, Some(&warm)));
            w.step_water();
            t += 600.0;
        }
        eprintln!("melted back in {t:.0} s");
        assert_eq!(set.last().map(|s| s.2), Some(AIR), "the ice melted");
        assert_eq!((w.water.total(), ledger(&w)), (units, units), "back to exactly its water");
    }

    /// Ice melting where its water cannot be poured (decision F: the gap holds its most layers, here one of oil) stays
    /// ice and tries again each second; once the water has a place the block is its water.
    #[test]
    fn ice_whose_water_cannot_be_poured_stays_ice_until_it_can() {
        let mut w = world(false);
        let water = crate::fluids::WATER;
        let oil = crate::fluids::FLUIDS.now().kind("oil").unwrap();
        let (cols, z0) = pit(&mut w, 1, 3, U, oil);
        let ice = crate::blocks::BLOCKS.id("ice");
        let cell = Block { body: 0, face: cols[0].face(), pos: IVec3::new(cols[0].i(), cols[0].j(), z0 + 2) };
        w.set_block(cell, ice);
        w.regap(cell);
        w.watch_ice_near(cell);
        w.water.set_layers(1);
        let ledger = |w: &World| w.water.counted_of(water) + w.water.vapour.get(&water).copied().unwrap_or(0) + w.water.froze.get(&water).copied().unwrap_or(0);
        let warm = |_: Col, _: f64| Some(20.0);
        for _ in 0..200 {
            w.cool_fluids_in(600.0, |_| false, Some(&warm));
            w.step_water();
            assert_eq!(ledger(&w), 0, "every unit booked");
        }
        assert_eq!((w.block(cell), w.water.total_of(water)), (ice, 0), "kept as ice while its water has no place");
        w.water.set_layers(0);
        let mut t = 0.0;
        while w.block(cell) == ice && t < 1e6 {
            w.cool_fluids_in(600.0, |_| false, Some(&warm));
            w.step_water();
            t += 600.0;
        }
        assert_eq!((w.block(cell), w.water.total_of(water), ledger(&w)), (AIR, U, 0), "then its water");
    }

    /// Lava at a coarse step (decision C: the server's step under time warp) sets every whole block it froze, more than
    /// one a step if it must: 3 U poured are 3 blocks of basalt.
    #[test]
    fn lava_at_a_coarse_step_sets_every_block_it_froze() {
        for dt in [1e4, 1e5, 1e6] {
            let mut w = world(false);
            let kind = lava().0;
            let (cols, z0) = pit(&mut w, 1, 4, 3 * U, kind);
            let basalt = crate::blocks::BLOCKS.id("basalt");
            let mut t = 0.0;
            while w.water.total_of(kind) > 0 && t < 1e9 {
                w.cool_fluids(dt, |_| false);
                w.step_water();
                t += dt;
            }
            let blocks = (z0..z0 + 4).filter(|&z| w.block(Block { body: 0, face: cols[0].face(), pos: IVec3::new(cols[0].i(), cols[0].j(), z) }) == basalt).count() as i64;
            assert_eq!((w.water.total_of(kind), blocks * U, w.water.froze.get(&kind).copied()), (0, 3 * U, Some(3 * U)), "dt {dt}");
        }
    }

    /// An old world on the baked climate: a block placed in the sea and dug (its columns stored, regapped) and stepped
    /// with the heat step a while is just as it is stepped without it: no heat held, nothing frozen (decision A).
    #[test]
    fn stored_sea_on_the_baked_climate_steps_as_it_did_without_the_heat_step() {
        let after = |heat: bool| {
            let mut w = world(false);
            let b = w.bodies[0].clone();
            let (i, j) = (0..b.n).step_by(2).flat_map(|i| (0..b.n).step_by(2).map(move |j| (i, j))).find(|&(i, j)| b.height(b.dir(2, i as f64 + 0.5, j as f64 + 0.5)) < b.radius - 7.0).unwrap();
            let c = Col::new(0, 2, i, j);
            let (_, hi) = w.ground().generated(c);
            let at = Block { body: 0, face: 2, pos: IVec3::new(i, j, (hi / U) as i32) };
            w.set_block(at, crate::blocks::BLOCKS.id("stone"));
            w.regap(at);
            assert!(w.water.stored() > 0);
            for k in 0..600 {
                if k == 300 {
                    w.put_edit(at, None);
                    w.regap(at);
                }
                if heat {
                    assert!(w.cool_fluids(1.0, |_| false).is_empty(), "nothing freezes or melts");
                }
                for _ in 0..60 {
                    w.step_water();
                }
            }
            (w.water.all(), w.water.heats().len(), w.water.froze.clone(), w.water.vapour.clone())
        };
        let (with, without) = (after(true), after(false));
        assert_eq!(with.1, 0, "no heat held");
        assert_eq!(with, without);
    }

    /// Two blocks frozen for one cell that was taken (a reaction's two skins in one second): both are set the next
    /// time, the second on the first, in the water over it; none is lost and nothing comes back as lava.
    #[test]
    fn frozen_blocks_for_one_cell_stack_upward_and_none_is_lost() {
        let mut w = world(false);
        let kind = lava().0;
        let (cols, z0) = pit(&mut w, 1, 4, U, crate::fluids::WATER);
        let basalt = crate::blocks::BLOCKS.id("basalt");
        *w.water.froze.entry(kind).or_default() += 2 * U;
        w.water.unfreeze(cols[0], z0, kind);
        w.water.unfreeze(cols[0], z0, kind);
        let cell = |z| Block { body: 0, face: cols[0].face(), pos: IVec3::new(cols[0].i(), cols[0].j(), z) };
        let set = w.cool_fluids(1.0, |_| false);
        assert_eq!(set, vec![(cell(z0), AIR, basalt), (cell(z0 + 1), AIR, basalt)], "both set, the second on the first");
        assert_eq!((w.water.counted_of(kind), w.water.froze[&kind], w.water.total_of(crate::fluids::WATER)), (0, 2 * U, U));
    }

    /// The rest state (lava basics): a live crater's lake stored and woken, and a block of lava poured onto it, stepped
    /// a simulated week, freezes nothing: the crater's heat holds it at its chamber's, the formula's own reason.
    #[test]
    fn a_stored_lake_and_a_pour_onto_it_stay_liquid_in_the_craters_heat() {
        let mut w = world(false);
        let (c, kind) = (live(&w), lava().0);
        let (i, j) = (c.at.0.floor() as i32, c.at.1.floor() as i32);
        let r = c.v.crater.ceil() as i32 + 3;
        let cols: Vec<Col> = (i - r..=i + r).flat_map(|a| (j - r..=j + r).map(move |e| Col::new(0, c.face, a, e))).collect();
        let lake = c.lake.unwrap();
        {
            let World { bodies, edits, water, sky, time, .. } = &mut w;
            let g = Solid::at(bodies, edits, sky, *time);
            cols.iter().for_each(|&k| water.materialize(&g, k));
            cols.iter().for_each(|&k| water.regap(&g, k));
            assert!(water.pour_kind(&g, Col::new(0, c.face, i, j), lake - 1, U, kind));
        }
        for _ in 0..7 * 1440 {
            assert!(w.cool_fluids(60.0, |_| false).is_empty(), "nothing freezes");
            for _ in 0..4 {
                w.step_water();
            }
        }
        assert!(w.water.froze.is_empty() && w.water.counted_of(kind) == U, "froze {:?}, counted {}", w.water.froze, w.water.counted_of(kind) / U);
        assert!(w.water.heats().iter().all(|h| h.2.t > lava().1 as f64), "every heat held is over the freeze point");
    }

    /// The geotherm under the volcanoes (generation 11): with every volcano dead the rock's heat is the year's air plus
    /// `geotherm` by the province, exactly; with one live its chamber is its row's heat and the far side of the planet is
    /// that curve plus the chamber's faint R / r; a generation 10 world reads the straight line it read, to the bit.
    #[test]
    fn far_from_a_live_chamber_the_rock_is_the_plain_geotherm_and_in_it_the_chambers_heat() {
        let (live_w, dead_w, old) = (world_of(false, GEOTHERM), world_of(true, GEOTHERM), world_of(true, VOLCANOES));
        let c = live(&live_w);
        let b = &dead_w.bodies[0];
        let (f, i, j) = (c.face ^ 1, c.at.0 as i32, c.at.1 as i32);
        let ground = b.col_height(f, i, j);
        let (air, g) = (b.year_air(f as usize, i, j).unwrap(), ROCKS.provinces[b.col_rock(f, i, j).province as usize].heat);
        for d in [5.0, 20.0, 40.0] {
            let z = b.layer_of(ground - d);
            let plain = air + b.geotherm(g, ground, b.layer_r(z));
            assert_eq!(b.heat(f, i, j, z), Some(plain), "{d} m down, every volcano dead: the curve");
            assert!(plain > air + g * (ground - b.layer_r(z)) as f32, "{d} m down: over the line");
            let t = live_w.bodies[0].heat(f, i, j, z).unwrap();
            assert!(t >= plain && t - plain < 0.02 * (c.heat - plain), "{d} m down, a live chamber a planet away: {t} C, the curve {plain}");
            assert_eq!(old.bodies[0].heat(f, i, j, z), Some(air + g * (ground - b.layer_r(z)).max(0.0) as f32), "generation 10: the line");
        }
        let lb = &live_w.bodies[0];
        let mid = lb.layer_of(c.chamber.length());
        let t = lb.heat(c.face, c.at.0.floor() as i32, c.at.1.floor() as i32, mid).unwrap();
        assert!((t - c.heat).abs() < 1e-3, "{t} C in the chamber, its row's {}", c.heat);
    }

    /// The heat (volcanoes.md, the rule): all of the chamber's heat in it, over lava's freeze point, and round it the
    /// far heat plus `(T_chamber - T_far) * R / r`: twice as far, half the excess. A dead volcano adds nothing.
    #[test]
    fn the_heat_of_a_live_chamber_is_over_lavas_freeze_and_falls_as_r_over_r() {
        let w = world(false);
        let (b, c, freeze) = (&w.bodies[0], live(&w), lava().1);
        let (i, j) = (c.at.0.floor() as i32, c.at.1.floor() as i32);
        let mid = b.layer_of(c.chamber.length());
        let t = b.heat(c.face, i, j, mid).unwrap();
        assert!(t > freeze && (t - c.heat).abs() < 1e-3, "{t} C in the chamber, {} C its row's, lava freezes at {freeze} C", c.heat);
        let side = (b.dir(c.face as usize, c.at.0 + 1.0, c.at.1) - b.dir(c.face as usize, c.at.0, c.at.1)).normalize();
        let excess = |k: f64| b.volcano_heat(c.chamber + side * (k * c.v.chamber_r as f64), 20.0) - 20.0;
        let (two, four) = (excess(2.0), excess(4.0));
        assert!((two - (c.heat - 20.0) / 2.0).abs() < 1.0 && (two / four - 2.0).abs() < 0.01, "excess {two} C at 2 R, {four} C at 4 R");
        let dead = world(true);
        let t = dead.bodies[0].heat(c.face, i, j, mid).unwrap();
        assert!(t < 200.0, "a dead chamber is the far rock's heat: {t} C");
    }

    /// Lava where the heat keeps it (volcanoes.md, the inside): a live crater's conduit open to its lake, level at
    /// the lake's surface; a column over the chamber off the conduit, the chamber full under the lake's head and the
    /// lake over it; a player's feet there are in lava. A dead crater holds none, and has no hollows.
    #[test]
    fn a_live_crater_holds_lava_and_a_dead_one_none() {
        let w = world(false);
        let (b, c, kind) = (&w.bodies[0], live(&w), lava().0);
        let (i, j) = (c.at.0.floor() as i32, c.at.1.floor() as i32);
        let lake = c.lake.expect("a live crater's lake");
        let zs = b.first_air(b.col_height(c.face, i, j));
        let col = b.lava_col(c.face, i, j);
        assert!(col.len() == 1 && col[0].1 == lake as i64 * U && col[0].2 == 0 && col[0].3 == kind, "the conduit open to the lake: {col:?}");
        assert!(col[0].0 < (zs as i64 - 20) * U && zs < lake, "the conduit reaches down from under the lake: {col:?}, ground {zs}, lake {lake}");
        let off = i + c.v.conduit.ceil() as i32 + 2;
        let col = b.lava_col(c.face, off, j);
        assert!(col.len() == 2 && col[0].2 == (lake as i64 * U - col[0].1) / crate::liquid::K && col[1].1 == lake as i64 * U, "the chamber under pressure, the lake over it: {col:?}");
        let feet = b.centre + b.dir(c.face as usize, i as f64 + 0.5, j as f64 + 0.5) * b.layer_r(lake as f64 - 0.5);
        assert!(w.lava_at(feet) && !w.lava_at(b.centre + (feet - b.centre) * (1.0 + 4.0 / b.radius)), "in the lake, not over it");
        let dead = world(true);
        let (d, dc) = (&dead.bodies[0], dead.bodies[0].craters()[0].clone());
        assert!(dc.lake.is_none() && d.lava_col(c.face, i, j).is_empty() && d.col_caves(c.face, i, j).is_empty(), "a dead crater: no lava, no conduit");
    }

    /// The rest state (volcanoes.md: a formula like the untouched sea): the lake, its conduit and chamber stored and
    /// woken are already at one head, so stepped nothing moves; a cell dug under the lake takes lava by the ordinary
    /// flow, and the lava's ledger stays exact (what is stored is what generation gave).
    #[test]
    fn a_stored_patch_of_the_lava_lake_stepped_does_not_move() {
        let mut w = world(false);
        let (c, kind) = (live(&w), lava().0);
        let (i, j) = (c.at.0.floor() as i32, c.at.1.floor() as i32);
        let r = c.v.crater.ceil() as i32 + 3;
        let cols: Vec<Col> = (i - r..=i + r).flat_map(|a| (j - r..=j + r).map(move |e| Col::new(0, c.face, a, e))).collect();
        {
            let World { bodies, edits, water, sky, time, .. } = &mut w;
            let g = Solid::at(bodies, edits, sky, *time);
            cols.iter().for_each(|&k| water.materialize(&g, k));
            // every node awake: a step looks at all of them
            cols.iter().for_each(|&k| water.regap(&g, k));
        }
        let held = |w: &World| cols.iter().map(|&k| w.water.column(k).map(|n| n.map(|n| (n.floor, n.ceil, n.water, n.kind)).collect::<Vec<_>>())).collect::<Vec<_>>();
        let before = held(&w);
        let stored = w.water.total_of(kind);
        assert!(stored > 1000 * U && w.water.counted_of(kind) == 0, "{} blocks of lava stored, {} counted", stored / U, w.water.counted_of(kind));
        for _ in 0..600 {
            w.step_water();
        }
        assert!(held(&w) == before, "the stored lake moved");
        // a cell dug in the crater's floor, under the lake: lava runs in, and none is made or lost
        let (a, e) = (i + c.v.conduit.ceil() as i32 + 3, j);
        let floor = w.bodies[0].first_air(w.bodies[0].col_height(c.face, a, e)) - 1;
        let cell = Block { body: 0, face: c.face, pos: IVec3::new(a, e, floor) };
        w.set_block(cell, AIR);
        w.regap(cell);
        for _ in 0..600 {
            w.step_water();
        }
        assert_eq!(w.water.kind_at(&w.ground(), Col::new(0, c.face, a, e), floor as f64 + 0.5), Some(kind), "the dug cell holds lava");
        assert_eq!((w.water.counted_of(kind), w.water.counted()), (0, 0), "the ledgers stay exact");
    }

    /// The live crater's index.
    fn live_k(w: &World) -> usize {
        w.bodies[0].craters().iter().position(|c| c.lake.is_some()).expect("a live volcano")
    }
    /// Lava's ledger: what differs from generation, what of it froze and boiled off.
    fn lava_ledger(w: &World) -> i64 {
        let k = lava().0;
        w.water.counted_of(k) + w.water.froze.get(&k).copied().unwrap_or(0) + w.water.vapour.get(&k).copied().unwrap_or(0)
    }
    /// Crater k's chamber `holds - left` units short of erupting.
    fn short_of(w: &mut World, k: usize, left: f64) -> Chamber {
        w.erupt(0.0);
        let ch = w.chamber(k).unwrap();
        w.water.chambers[k].0 = ch.holds - left;
        w.chamber(k).unwrap()
    }

    /// A live chamber fills at its supply and erupts the step its fill passes what its plug bears, not before
    /// (volcanoes.md "Eruptions"): an hour a step from where the seed starts it, its fill growing by exactly its
    /// supply, nothing poured, until it passes; the warning nine tenths of the way. Its plug and supply give one
    /// eruption in three game years.
    #[test]
    fn a_chamber_fills_at_its_supply_and_erupts_when_it_passes_its_plug_not_before() {
        let mut w = world(false);
        let k = live_k(&w);
        let c0 = w.chamber(k).expect("a live chamber");
        let years = c0.holds / c0.supply / w.sky.year;
        eprintln!("chamber: holds {:.1} m3 over its rest, {:.3} m3 a day, starts at {:.1} m3, one eruption in {years:.2} years", c0.holds / U as f64, c0.supply * 1800.0 / U as f64, c0.fill / U as f64);
        assert!((years - 3.0).abs() < 0.01, "an eruption every {years} years");
        assert!(c0.fill >= 0.0 && c0.fill < c0.holds && !c0.open, "{c0:?}");
        let dt = 3600.0;
        let (mut stirred, mut n) = (false, 0);
        loop {
            let before = w.chamber(k).unwrap();
            let st = w.erupt(dt);
            let now = w.chamber(k).unwrap();
            if before.fill + before.supply * dt > before.holds {
                assert!(st.contains(&(k, Stage::Erupts)) && w.water.erupted > 0, "erupted the step it passed: {st:?}");
                break;
            }
            assert!(!now.open && w.water.erupted == 0 && !st.contains(&(k, Stage::Erupts)), "nothing before it passed: {st:?} {now:?}");
            assert!((now.fill - before.fill - before.supply * dt).abs() < 1e-6, "filled at its supply");
            stirred |= st.contains(&(k, Stage::Stirs));
            n += 1;
            assert!(n < 30_000, "never erupted");
        }
        assert!(stirred || c0.fill > 0.9 * c0.holds, "the warning came first");
        eprintln!("erupted after {n} hours");
    }

    /// An eruption pours exactly the chamber's melt over its rest, every unit booked as erupted (lava's ledger stays
    /// whole through the pour, the flow down the cone, freezing to basalt), and it ends when that melt is spent.
    #[test]
    fn an_eruption_pours_exactly_its_excess_and_lavas_ledger_holds_to_basalt() {
        let mut w = world(false);
        let k = live_k(&w);
        let supply = w.chamber(k).unwrap().supply;
        // three eruptions' melt, so the small planet's lake spills over its crest and the flow freezes on the cone
        let holds = short_of(&mut w, k, 0.0).holds;
        w.water.chambers[k].0 = 3.0 * holds - 0.5 * supply;
        let f0 = w.chamber(k).unwrap().fill;
        let mut stages = Vec::new();
        let mut supplied = 0.0;
        let mut basalt = 0;
        for _ in 0..600 {
            // (no melt arrives while the conduit is open)
            let before = w.chamber(k).unwrap();
            supplied += if before.open { 0.0 } else { before.supply };
            stages.extend(w.erupt(1.0));
            basalt += w.cool_fluids(1.0, |_| false).iter().filter(|e| e.2 == *BASALT).count();
            for _ in 0..60 {
                w.step_water();
            }
            assert_eq!(lava_ledger(&w), w.water.erupted, "every unit poured is booked");
        }
        let end = w.chamber(k).unwrap();
        assert_eq!(stages, vec![(k, Stage::Erupts), (k, Stage::Ends)]);
        // (spent to under a unit when it closed, then filling again at its supply)
        assert!(!end.open && end.fill < 1.0 + 600.0 * supply, "spent: {end:?}");
        assert!((w.water.erupted as f64 - (f0 + supplied - end.fill)).abs() < 1e-6, "poured {} of {}", w.water.erupted, f0 + supplied - end.fill);
        let m3 = |u: i64| u as f64 / U as f64;
        eprintln!("poured {:.1} m3; at 600 s {:.1} m3 still lava, {:.1} froze, {basalt} blocks of basalt", m3(w.water.erupted), m3(w.water.counted_of(lava().0)), m3(w.water.froze.get(&lava().0).copied().unwrap_or(0)));
        for _ in 0..1440 {
            basalt += w.cool_fluids(60.0, |_| false).iter().filter(|e| e.2 == *BASALT).count();
            for _ in 0..4 {
                w.step_water();
            }
            assert_eq!(lava_ledger(&w), w.water.erupted, "booked as it flows and freezes");
        }
        let lava_left = w.water.counted_of(lava().0);
        eprintln!("{basalt} blocks of basalt, {:.1} m3 still lava, {:.1} m3 froze", lava_left as f64 / U as f64, w.water.froze.get(&lava().0).copied().unwrap_or(0) as f64 / U as f64);
        assert!(basalt > 0, "the flow froze to basalt");
        // nothing frozen vanishes (the review): every unit that froze is a block set, a block waiting for its cell, or
        // a column's remainder under a block
        let froze = w.water.froze.get(&lava().0).copied().unwrap_or(0);
        let waiting = w.water.waiting.iter().filter(|x| x.2 == lava().0).count() as i64;
        let rest: Vec<i64> = w.water.crust.iter().filter(|x| x.0 .1 == lava().0).map(|x| x.1 .1).collect();
        eprintln!("{} columns hold {} units short of a block", rest.len(), rest.iter().sum::<i64>());
        assert!(rest.iter().all(|&u| 0 < u && u < U), "each under a block: {rest:?}");
        // and the crust a node still flowing holds, short of a block (`Therm::solid`)
        let held: i64 = w.water.heats().iter().zip(w.water.heat_kinds()).filter(|x| x.1 == lava().0).map(|x| x.0 .2.solid).sum();
        assert_eq!((basalt as i64 + waiting) * U + rest.iter().sum::<i64>() + held, froze, "blocks and remainders are what froze, to the unit");
    }

    /// Lava stored in column `c` over what generation keeps there (`Body::lava_col`), units.
    fn lava_over_rest(w: &World, c: Col) -> i64 {
        let kind = lava().0;
        let stored: i64 = w.water.column(c).map_or(0, |ns| ns.filter(|n| n.kind == kind).map(|n| n.water).sum());
        let gen: i64 = w.bodies[0].lava_col(c.face(), c.i(), c.j()).iter().map(|x| x.1 - x.0 + x.2).sum();
        if w.water.column(c).is_some() { stored - gen } else { 0 }
    }

    /// Water stage 4 (ADR 0236, the developer's "bigger eruptions"): the chamber's melt enters at its conduit's foot
    /// and lifts the stored lake up the conduit; nothing is poured on the cone. The first second's melt is all in the
    /// conduit's column; poured on, the lake rises over its lip and runs down the cone outside the crater, and every
    /// unit stays lava (none freezes in the crater: the lifted lake keeps its conduit's heat, `fluid_heat`).
    #[test]
    fn an_eruption_lifts_the_lake_up_its_conduit_and_spills_over_its_lip() {
        let mut w = world(false);
        let k = live_k(&w);
        let c = w.bodies[0].craters()[k].clone();
        // three eruptions' melt at once: the small planet's crater lake stands further under its crest than one
        // eruption lifts it (5.9 m of some 8), where a 4 km planet's spills on its first
        let ch = short_of(&mut w, k, 0.0);
        w.water.chambers[k].0 = 3.0 * ch.holds;
        w.erupt(1.0);
        let n = w.water.erupted;
        let foot = Col::new(0, c.face, c.at.0.floor() as i32, c.at.1.floor() as i32);
        assert!(n > 0 && lava_over_rest(&w, foot) == n, "the first second's {n} units in the conduit: {} there", lava_over_rest(&w, foot));
        let r = c.v.crater as f64;
        let ring: Vec<Col> = {
            let (i0, j0, s) = (c.at.0.floor() as i32, c.at.1.floor() as i32, (3.0 * r) as i32);
            (i0 - s..=i0 + s).flat_map(|i| (j0 - s..=j0 + s).map(move |j| (i, j))).filter(|&(i, j)| (i as f64 + 0.5 - c.at.0).hypot(j as f64 + 0.5 - c.at.1) > r + 1.5).map(|(i, j)| Col::new(0, c.face, i, j)).collect()
        };
        let mut s = 0;
        let mut froze_in = 0;
        let mut second = |w: &mut World| {
            froze_in += w.cool_fluids(1.0, |_| false).iter().filter(|e| (e.0.pos.x as f64 + 0.5 - c.at.0).hypot(e.0.pos.y as f64 + 0.5 - c.at.1) < r - 1.5).count();
            for _ in 0..60 {
                w.step_water();
            }
        };
        while w.chamber(k).unwrap().open && s < 3600 {
            w.erupt(1.0);
            second(&mut w);
            s += 1;
        }
        // the lake runs over its lip on after the chamber is spent
        for _ in 0..300 {
            second(&mut w);
        }
        assert_eq!(froze_in, 0, "lava froze to basalt in the crater's lake");
        let out: i64 = ring.iter().map(|&x| lava_over_rest(&w, x).max(0)).sum();
        eprintln!("erupted {:.0} m3 in {s} s; {:.0} m3 over the lip", w.water.erupted as f64 / U as f64, out as f64 / U as f64);
        assert!(out > 0, "nothing ran over the lip");
        assert_eq!(lava_ledger(&w), w.water.erupted, "every unit from the chamber is counted");
    }

    /// Under a coarse step (100,000 s here; on the 4 km planet `/timewarp` past some 160) an eruption still ends (the review of ADR 0236 stage 4): a call pours
    /// at most a second's flow, so a supply added on the world's clock while the conduit is open outgrew the pour and
    /// it erupted for ever.
    #[test]
    fn an_eruption_at_a_coarse_step_ends() {
        let mut w = world(false);
        let k = live_k(&w);
        let ch = short_of(&mut w, k, 0.0);
        let dt = 1.0e5;
        assert!(ch.supply * dt > ch.flow, "a coarse step's supply {} outgrows a second's flow {}", ch.supply * dt, ch.flow);
        // (the call that opens it adds that step's supply first)
        let calls = ((ch.holds + ch.supply * dt) / ch.flow).ceil() as usize + 3;
        let ended = (0..calls).any(|_| w.erupt(dt).contains(&(k, Stage::Ends)));
        assert!(ended, "still open after {calls} calls: {:?}", w.chamber(k));
    }

    /// Only lava rests at a live crater's heat in its bowl (the review of ADR 0236 stage 4): water there rests at the
    /// rock's (`rest_heat`: warm by the conduit, far under the chamber's), so a puddle in the crater is not boiled off
    /// at the chamber's heat.
    #[test]
    fn only_lava_rests_at_the_craters_heat_in_its_bowl() {
        let w = world(false);
        let c = live(&w);
        let b = &w.bodies[0];
        let (i, j) = (c.at.0.floor() as i32 + (c.v.crater * 0.8) as i32, c.at.1.floor() as i32);
        let z = b.first_air(b.col_height(c.face, i, j)) as f64 + 0.5;
        let g = w.ground();
        let col = Col::new(0, c.face, i, j);
        assert_eq!(g.heat_of(col, z, lava().0), c.heat, "lava in the bowl keeps the conduit's heat");
        let t = g.heat_of(col, z, crate::fluids::WATER);
        assert!(t == b.rest_heat(c.face, i, j, z) && t < c.heat - 500.0, "water in the bowl rests at {t} C");
    }

    /// A column's rest heat at two heights at once (`Ground::heats`, the water's phases a second) is `heat` at each, to the
    /// bit: in a live crater's bowl and lake, round its conduit, and on open ground far off.
    #[test]
    fn two_heights_at_once_are_the_heat_at_each() {
        let w = world(false);
        let c = live(&w);
        let b = &w.bodies[0];
        let g = w.ground();
        // `Body::heat` and `rest_heat` as they were before `heats`: one layer, the column asked anew (the reference)
        let old_heat = |face: u8, i: i32, j: i32, z: f64| -> Option<f32> {
            let bk = b.baked.as_ref()?;
            let s = bk.map.m as f64 / b.n as f64;
            let (x, y) = b.map_xy(s, i as f64 + 0.5, j as f64 + 0.5);
            let air = bk.map.temp(face as usize, x, y)?;
            let p = crate::rock::ROCKS.provinces.get(b.col_rock(face, i, j).province as usize)?;
            let far = air + b.geotherm(p.heat, b.col_height(face, i, j), b.layer_r(z));
            if bk.craters.is_empty() {
                return Some(far);
            }
            Some(b.volcano_heat(b.dir(face as usize, i as f64 + 0.5, j as f64 + 0.5) * b.layer_r(z), far))
        };
        let old_rest = |face: u8, i: i32, j: i32, z: f64| -> f32 {
            let u = (z * U as f64) as i64;
            let d = |c: &Crater| (i as f64 + 0.5 - c.at.0).hypot(j as f64 + 0.5 - c.at.1);
            if let Some(c) = b.craters().iter().find(|c| c.face == face && c.lake.is_some() && d(c) < c.v.crater.max(c.v.chamber_r) as f64 + 1.0) {
                if b.lava_col(face, i, j).iter().any(|w| (w.0..w.1).contains(&u)) {
                    return c.heat;
                }
            }
            old_heat(face, i, j, z).unwrap_or(crate::liquid::AMBIENT)
        };
        let (mut n, mut in_lava) = (0, 0);
        for di in (-40..=40).step_by(3) {
            for dj in (-40..=40).step_by(5).chain([400, 900]) {
                let (i, j) = (c.at.0.floor() as i32 + di, c.at.1.floor() as i32 + dj);
                let top = b.first_air(b.col_height(c.face, i, j)) as f64;
                let col = Col::new(0, c.face, i, j);
                for (z1, z2) in [(top - 30.0, top + 0.5), (top - 1.0, top + 2.25), (top + 0.5, top - 60.0)] {
                    let two = g.heats(col, [z1, z2]);
                    assert_eq!(two.map(f32::to_bits), [old_rest(c.face, i, j, z1), old_rest(c.face, i, j, z2)].map(f32::to_bits), "column {di} {dj} at {z1} and {z2}");
                    assert_eq!(two.map(f32::to_bits), [g.heat(col, z1), g.heat(col, z2)].map(f32::to_bits), "column {di} {dj} at {z1} and {z2}");
                    n += (two[0] != two[1]) as usize;
                    in_lava += two.iter().filter(|&&t| t == c.heat).count();
                }
            }
        }
        assert!(n > 100, "the heights differ in heat: {n}");
        assert!(in_lava > 0, "some heights are in the crater's lava");
    }

    /// It ends because the melt is spent, not on a timer: twice the melt over its rest pours twice as long.
    #[test]
    fn an_eruption_ends_when_its_excess_is_spent() {
        let last = |excess: f64| {
            let mut w = world(false);
            let k = live_k(&w);
            let ch = short_of(&mut w, k, 0.0);
            w.water.chambers[k].0 = ch.holds * excess;
            let mut s = 0;
            while s < 10_000 {
                s += 1;
                if w.erupt(1.0).contains(&(k, Stage::Ends)) {
                    break;
                }
            }
            (s, w.water.erupted)
        };
        let (a, b) = (last(5.0), last(10.0));
        eprintln!("{a:?} {b:?}");
        assert!(a.0 > 3 && (b.0 as f64 / a.0 as f64 - 2.0).abs() < 0.1, "seconds poured: {} and {}", a.0, b.0);
        assert!((b.1 as f64 / a.1 as f64 - 2.0).abs() < 0.01, "units poured: {} and {}", a.1, b.1);
    }

    /// An eruption whose melt is refused at its conduit's foot (its cell built over) ends, not open for ever
    /// telling every second (the review of ADR 0220).
    #[test]
    fn an_eruption_refused_at_its_conduit_ends() {
        let mut w = world(false);
        let k = live_k(&w);
        let b = w.bodies[0].clone();
        let c = b.craters()[k].clone();
        let cell = Block { body: 0, face: c.face, pos: IVec3::new(c.at.0.floor() as i32, c.at.1.floor() as i32, b.layer_of(c.chamber.length()).floor() as i32) };
        w.set_block(cell, *BASALT);
        w.regap(cell);
        short_of(&mut w, k, 0.0);
        let mut ended = false;
        for _ in 0..30 {
            ended |= w.erupt(1.0).contains(&(k, Stage::Ends));
        }
        assert!(ended && !w.chamber(k).unwrap().open, "still open: {:?}", w.chamber(k));
        assert_eq!(w.water.erupted, 0, "nothing poured");
    }

    /// Two worlds of one seed erupt the same, to the step: the same stages at the same steps and the same lava where
    /// it ran.
    #[test]
    fn two_worlds_of_one_seed_erupt_the_same_to_the_step() {
        let run = || {
            let mut w = world(false);
            let k = live_k(&w);
            let supply = w.chamber(k).unwrap().supply;
            short_of(&mut w, k, 3.5 * supply);
            let mut log = Vec::new();
            for s in 0..120 {
                log.extend(w.erupt(1.0).into_iter().map(|e| (s, e)));
                w.cool_fluids(1.0, |_| false);
                for _ in 0..60 {
                    w.step_water();
                }
            }
            (log, w.water.all(), w.water.chambers.iter().map(|c| (c.0.to_bits(), c.1)).collect::<Vec<_>>())
        };
        let (a, b) = (run(), run());
        assert!(a.0.len() == 2 && a.0[0].0 == 3, "erupted at its fourth second: {:?}", a.0);
        assert_eq!(a, b);
    }

    /// Eruptions at a coarse step (the server under a time warp of 10,000): the whole excess is poured into the lip at
    /// once and freezes nearly in place; every block it froze is set, none is left waiting, and lava's ledger stays
    /// exact, for one eruption and for five in a row.
    #[test]
    fn eruptions_at_a_coarse_step_set_every_frozen_block() {
        let mut w = world(false);
        // eight blocks of lava in a well, frozen through in one step without flowing: eight basalt blocks, none waiting
        let (cols, z0) = pit(&mut w, 1, 10, 8 * U, lava().0);
        for _ in 0..3 {
            w.cool_fluids(1.0e6, |_| false);
        }
        let set = (z0..z0 + 10).filter(|&z| w.block(Block { body: 0, face: cols[0].face(), pos: IVec3::new(cols[0].i(), cols[0].j(), z) }) == *BASALT).count();
        assert_eq!((set, w.water.waiting.len()), (8, 0), "a well's eight blocks of lava frozen at once");
        let k = live_k(&w);
        let dt = 1.0e4;
        for n in 1..=5 {
            short_of(&mut w, k, 0.0);
            let mut ended = false;
            for _ in 0..2000 {
                ended |= w.erupt(dt).contains(&(k, Stage::Ends));
                w.cool_fluids(dt, |_| false);
                // (a water step a heat step: it freezes nearly where it was poured)
                w.step_water();
                if ended && w.water.counted_of(lava().0) == 0 {
                    break;
                }
            }
            eprintln!("eruption {n}: {} units still lava, {} blocks waiting", w.water.counted_of(lava().0), w.water.waiting.len());
            assert!(ended, "eruption {n} ended");
            assert_eq!(lava_ledger(&w), w.water.erupted + 8 * U, "eruption {n}: the ledger (and the well's)");
            assert!(w.water.waiting.is_empty(), "eruption {n}: {} frozen blocks never set", w.water.waiting.len());
        }
    }

    /// `/erupt` while the conduit is open changes nothing: forced every second, the eruption still ends when its
    /// melt is spent.
    #[test]
    fn forcing_an_eruption_while_one_runs_changes_nothing() {
        let mut w = world(false);
        let k = live_k(&w);
        assert_eq!(w.force_eruption(w.bodies[0].centre + w.bodies[0].craters()[k].top), Some(k));
        let mut s = 0;
        loop {
            let st = w.erupt(1.0);
            if st.contains(&(k, Stage::Ends)) {
                break;
            }
            let before = w.chamber(k).unwrap();
            w.force_eruption(w.bodies[0].centre + w.bodies[0].craters()[k].top);
            assert_eq!(w.chamber(k).unwrap(), before, "second {s}: forced while open");
            s += 1;
            assert!(s < 1000, "never ended");
        }
    }

    /// A crater whose chamber holds nothing (no volume) has no chamber: no pressure of 0 / 0, nothing poured.
    #[test]
    fn a_crater_whose_chamber_holds_nothing_has_no_chamber() {
        let (seed, map) = crate::bake::volcano::tests::live_seed();
        let mut m = Map::from_bytes(&map.to_bytes()).unwrap();
        m.volcanoes.iter_mut().for_each(|v| v.chamber_r = 0.0);
        let mut w = World::with_grid(768, crate::bodies::moon_columns(768), seed, Some(Arc::new(m)), None, 0.0, VOLCANOES);
        let k = live_k(&w);
        assert_eq!(w.chamber(k), None);
        assert!(w.erupt(1.0e4).is_empty() && w.water.erupted == 0);
    }

    /// A dead volcano never erupts, forced or not; a world without a live one (no map, or the map's volcanoes dead)
    /// keeps no chamber and its water steps as it did.
    #[test]
    fn a_dead_volcano_never_erupts_and_a_world_without_a_live_one_steps_as_before() {
        let mut w = world(true);
        assert!((0..w.bodies[0].craters().len()).all(|k| w.chamber(k).is_none()));
        assert_eq!(w.force_eruption(w.bodies[0].centre), None, "nothing to force");
        for _ in 0..10_000 {
            assert!(w.erupt(1.0e4).is_empty());
        }
        assert!(w.water.chambers.is_empty() && w.water.erupted == 0 && w.water.stored() == 0);
        let mut old = World::new(256, 32, 5);
        let before = old.water.all();
        for _ in 0..100 {
            assert!(old.erupt(1.0e4).is_empty());
            old.step_water();
        }
        assert!(old.water.chambers.is_empty() && old.water.erupted == 0 && old.water.all() == before);
    }

    /// The upper cone of a live volcano is bare: no plant within `BARE` crater radii of its middle, beyond the
    /// crater's own rim. A dead volcano's cone stays green.
    #[test]
    fn a_live_volcanos_upper_cone_is_bare() {
        // (the candidate spots over the cone, and those whose plant is rooted on the upper cone outside the crater)
        let hot_plants = |w: &World| {
            let (b, c, sp) = (&w.bodies[0], w.bodies[0].craters()[0].clone(), crate::biomes::SPACING);
            let (ci, cj, r) = (c.at.0.floor() as i32, c.at.1.floor() as i32, c.v.radius as i32);
            let (mut spots, mut plants) = (0, 0);
            for cx in (ci - r).div_euclid(sp)..=(ci + r).div_euclid(sp) {
                for cy in (cj - r).div_euclid(sp)..=(cj + r).div_euclid(sp) {
                    spots += 1;
                    plants += b.candidate(c.face as usize, cx, cy).is_some_and(|f| (f.i as f64 + 0.5 - c.at.0).hypot(f.j as f64 + 0.5 - c.at.1) < BARE * c.v.crater as f64) as usize;
                }
            }
            (spots, plants)
        };
        let (n, plants) = hot_plants(&world(false));
        assert_eq!(plants, 0, "plants rooted on the upper cone, of {n} spots over the cone");
        assert!(hot_plants(&world(true)).1 > 0, "a dead cone keeps its plants");
        // and its ground is the bare rock, not soil
        let top = |w: &World| {
            let (b, c) = (&w.bodies[0], w.bodies[0].craters()[0].clone());
            b.col_ground(c.face, (c.at.0 + c.v.crater as f64 + 10.0) as i32, c.at.1 as i32, None)
        };
        let basalt = crate::blocks::BLOCKS.id("basalt");
        assert_eq!(top(&world(false)), [basalt; 3], "the live cone's ground");
        assert_ne!(top(&world(true))[0], basalt, "a dead cone keeps its soil");
    }

    /// Held heat comes only from the planet's own ground (ADR 0195, 2026-11-24): water in a basin of placed basalt in
    /// the air over a live crater's flank, where the chamber's heat reaches over 150 C, never boils and drops a heat it
    /// was given; the same water in a pit dug into the flank's hottest rock (over 180 C 3 m down) boils.
    #[test]
    fn water_boils_on_a_volcanos_own_hot_rock_and_not_in_a_basin_of_placed_blocks_over_it() {
        let w0 = world_of(false, GEOTHERM);
        let c = live(&w0);
        let b = w0.bodies[0].clone();
        let (f, r) = (c.face, c.v.crater as f64);
        let air = |i: i32, j: i32| b.first_air(b.col_height(f, i, j));
        let ring = |i: i32, j: i32| [(i - 1, j), (i + 1, j), (i, j - 1), (i, j + 1)];
        let near: Vec<(i32, i32)> = (-40..=40).flat_map(|a| (-40..=40).map(move |e| (a, e))).map(|(a, e)| (c.at.0 as i32 + a, c.at.1 as i32 + e)).filter(|&(i, j)| {
            let d = (i as f64 + 0.5 - c.at.0).hypot(j as f64 + 0.5 - c.at.1);
            d > r + 1.0 && i > 1 && j > 1 && i < b.n - 2 && j < b.n - 2 && !c.lake_cols.contains(&(i, j))
        }).collect();
        // the basin's floor two layers over the highest ground of it and its four neighbours
        let floor = |i: i32, j: i32| ring(i, j).iter().map(|&(a, e)| air(a, e)).fold(air(i, j), i32::max) + 2;
        // (on ground that holds no generated water, itself or its ring: water on its own hot ground beside the basin
        // would boil by right, and the proof is that none boils by the basin)
        let g0 = Solid::at(&w0.bodies, &w0.edits, &w0.sky, w0.time);
        let wet = |i: i32, j: i32| std::iter::once((i, j)).chain(ring(i, j)).any(|(a, e)| {
            let (lo, hi) = crate::liquid::Ground::generated(&g0, Col::new(0, f, a, e));
            lo < hi
        });
        let &(bi, bj) = near.iter().find(|&&(i, j)| !wet(i, j) && b.heat(f, i, j, floor(i, j) as f64 + 1.5).unwrap() > 150.0).expect("air over the flank heated over 150 C");
        let dry = |i: i32, j: i32| std::iter::once((i, j)).chain(ring(i, j)).all(|(a, e)| b.col_caves(f, a, e).is_empty() && b.lava_col(f, a, e).is_empty());
        let deep = |i: i32, j: i32| b.heat(f, i, j, air(i, j) as f64 - 2.5).unwrap();
        let &(di, dj) = near.iter().filter(|&&(i, j)| dry(i, j)).max_by(|x, y| deep(x.0, x.1).total_cmp(&deep(y.0, y.1))).unwrap();
        assert!(deep(di, dj) > 180.0, "the flank's rock 3 m down at most {} C", deep(di, dj));
        let mild = |_: Col, _: f64| Some(15.0);
        // five blocks and a third: deep enough that its four walls of rock outweigh the open air over it
        let units = 5 * U + U / 3;
        let basalt = crate::blocks::BLOCKS.id("basalt");
        for basin in [true, false] {
            let mut w = world_of(false, GEOTHERM);
            let set = |w: &mut World, i: i32, j: i32, z: i32, m: u16| w.set_block(Block { body: 0, face: f, pos: IVec3::new(i, j, z) }, m);
            let (col, z0) = if basin {
                let z = floor(bi, bj);
                set(&mut w, bi, bj, z, basalt);
                for (a, e) in ring(bi, bj) {
                    for k in 1..8 {
                        set(&mut w, a, e, z + k, basalt);
                    }
                }
                (Col::new(0, f, bi, bj), z + 1)
            } else {
                let z = air(di, dj) - 6;
                for k in z..air(di, dj) + 3 {
                    set(&mut w, di, dj, k, AIR);
                }
                (Col::new(0, f, di, dj), z)
            };
            {
                let World { bodies, edits, water, sky, time, .. } = &mut w;
                let g = Solid::at(bodies, edits, sky, *time);
                assert!(water.pour(&g, col, z0, units));
                let h = crate::liquid::Therm { t: 95.0, age: 0.0, frac: 0.0, solid: 0 };
                water.restore_heat(&g, &[(col, z0, h)], &[crate::fluids::WATER]);
            }
            // (generated water the edits cut off is stored too; where it lies on the flank's own hot rock it boils, and
            // every unit of vapour must be shown to come from such a column, none from the basin or its ring)
            let water_of = |w: &World| -> std::collections::BTreeMap<Col, (i64, i32)> {
                let mut m = std::collections::BTreeMap::new();
                for (c, gaps) in w.water.all() {
                    for (floor, _, v) in gaps {
                        let (kind, units) = ((v >> 56) as u8, v & ((1 << 56) - 1));
                        if kind == crate::fluids::WATER && units > 0 {
                            let e = m.entry(c).or_insert((0, floor));
                            e.0 += units;
                        }
                    }
                }
                m
            };
            let before = water_of(&w);
            let (mut held, mut boiled_at) = (Vec::new(), std::collections::BTreeSet::new());
            for _ in 0..300 {
                w.cool_fluids_in(600.0, |_| false, Some(&mild));
                held.push(w.water.heats().iter().filter(|h| h.0 == col && h.1 == z0).count());
                boiled_at.extend(w.water.boils.drain(..).map(|b| b.0));
            }
            let vapour = w.water.vapour.get(&crate::fluids::WATER).copied().unwrap_or(0);
            let after = water_of(&w);
            let lost: Vec<(Col, i64, i32)> = before.iter().map(|(&c, &(u, fl))| (c, u - after.get(&c).map_or(0, |x| x.0), fl)).filter(|x| x.1 > 0).collect();
            let near: Vec<(i32, i32)> = std::iter::once((col.i(), col.j())).chain(ring(col.i(), col.j())).collect();
            for &(c, units, fl) in &lost {
                let rock = w.bodies[0].heat(f, c.i(), c.j(), fl as f64 - 0.5).unwrap();
                let generated = w.edit(Block { body: 0, face: f, pos: IVec3::new(c.i(), c.j(), fl - 1) }).is_none();
                eprintln!("  column {},{}: {units} units boiled off rock at {rock:.0} C (generated: {generated})", c.i(), c.j());
                assert!(boiled_at.contains(&c) && generated && rock > 100.0 && !(basin && near.contains(&(c.i(), c.j()))), "basin {basin}: column {},{} lost {units} units on {rock} C rock, generated {generated}, boiled there {}, by the basin {}", c.i(), c.j(), boiled_at.contains(&c), near.contains(&(c.i(), c.j())));
            }
            assert_eq!(lost.iter().map(|x| x.1).sum::<i64>(), vapour, "every unit of vapour is from those columns");
            let t = w.bodies[0].heat(f, col.i(), col.j(), z0 as f64 + 0.5).unwrap();
            eprintln!("{}: {t:.0} C where the water is, {vapour} units boiled", if basin { "the basin" } else { "the pit" });
            let here: i64 = w.water.column(col).map_or(0, |c| c.filter(|n| n.kind == crate::fluids::WATER && n.floor == z0).map(|n| n.water).sum());
            if basin {
                assert_eq!((here, held.iter().sum::<usize>()), (units, 0), "the basin at {t} C: nothing boils, no heat held");
                assert!(!lost.iter().any(|x| near.contains(&(x.0.i(), x.0.j()))), "nothing boiled in or beside the basin");
            } else {
                assert!(vapour > 0 && here < units, "the pit in rock at {t} C boils: {here} units left");
            }
        }
    }
}
