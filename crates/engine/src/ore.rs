//! Ore bodies as counted objects (W4 stage 10, ADR 0063; `docs/design/ore-budget.md`). Each body is an
//! ellipsoid in a face's grid, of a kind from `data/minerals.toml`, placed from the map and the seed when a
//! planet loads (the same on the server and every client) where its geology is, and the first of a kind in the
//! ring from the spawn the budget names. Its cells are the solid generated ground inside it: `Body::generated`
//! puts the ore there, the mesher's fill too (`world::generate`), and `count` counts them for the ledger.
use crate::same::Same;
use crate::bake::rock::NAMES;
use crate::biomes::ROWS;
use crate::blocks::BLOCKS;
use crate::rock::ROCKS;
use crate::world::{Body, SEA_DEPTH};
use glam::DVec3;
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Lump,
    Vein,
    Seam,
    Layer,
    Blanket,
    Cap,
    Bog,
    Gravel,
}

impl Shape {
    /// Its width over its length, and its half height: metres, or a share of its length when negative.
    fn form(self) -> (f64, f64) {
        match self {
            Shape::Lump => (1.0, -0.75),
            Shape::Vein => (0.0, -0.6),
            Shape::Seam => (0.7, 1.0),
            Shape::Layer => (0.7, 1.5),
            Shape::Blanket => (0.8, 0.5),
            Shape::Cap => (1.0, 1.5),
            Shape::Bog => (0.8, 0.75),
            Shape::Gravel => (0.3, 0.75),
        }
    }
    /// Lies at a depth under the ground of each column (a bed, a blanket), not at a layer.
    pub fn follows_ground(self) -> bool {
        matches!(self, Shape::Blanket | Shape::Cap | Shape::Bog | Shape::Gravel)
    }
    /// Its half axes (length, width, height) for a body of `blocks` cubic metres: 4/3 pi a b h = blocks.
    pub fn axes(self, blocks: f64) -> (f64, f64, f64) {
        let v = blocks / (4.0 / 3.0 * std::f64::consts::PI);
        if self == Shape::Vein {
            // a metre wide each way: two metres thin
            let a = (v / 0.6).sqrt();
            return (a, 1.0, 0.6 * a);
        }
        let (w, h) = self.form();
        let a = if h < 0.0 { (v / (w * -h)).cbrt_same() } else { (v / (w * h)).sqrt() };
        (a, w * a, if h < 0.0 { -h * a } else { h })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKind {
    name: String,
    block: String,
    gives: String,
    shape: Shape,
    count: u32,
    blocks: u32,
    depth: [f64; 2],
    provinces: Vec<String>,
    host: Option<String>,
    #[serde(default)]
    biomes: Vec<String>,
    near: Option<[f64; 2]>,
    #[serde(default)]
    near_since: u8,
    gravel: Option<String>,
    #[serde(default)]
    gossan: f64,
    #[serde(default)]
    halo: Vec<String>,
    #[serde(default)]
    halo_m: f64,
    sample: Option<String>,
    pressure: Option<[f64; 2]>,
    heat: Option<[f64; 2]>,
    seal: Option<String>,
    #[serde(default)]
    trap: f64,
    #[serde(default)]
    appended: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    kind: Vec<RawKind>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Kind {
    pub name: String,
    pub block: u16,
    /// The element the ledger counts it as; empty for the rusty ground over a body (no ore).
    pub gives: String,
    pub shape: Shape,
    pub count: u32,
    pub blocks: u32,
    pub depth: [f64; 2],
    pub provinces: Vec<u8>,
    pub host: Option<u16>,
    pub biomes: Vec<u8>,
    pub near: Option<[f64; 2]>,
    /// The generation of worlds its ring counts in (`world::CLOSE_ORES`); in an older one it lies by its rock alone.
    pub near_since: u8,
    pub gravel: Option<usize>,
    pub gossan: f64,
    /// The altered rock around it (ADR 0095), outermost grade first; empty for none.
    pub halo: Vec<u16>,
    /// How far out the halo reaches from the ore, metres.
    pub halo_m: f64,
    /// Item loose on the ground over bodies (a sample, clutter's), by name: `items::Items::parse` holds it to a row.
    pub sample: Option<String>,
    /// Where it forms (ADR 0158): a body only where `Body::pressure` (MPa) and `Body::heat`
    /// (C) at its middle lie in these [min, max]. A kind with a window forms in the mantle, on a body with one.
    pub pressure: Option<[f64; 2]>,
    pub heat: Option<[f64; 2]>,
    /// The `data/bodies.toml` row its provinces belong to (`rock::Province::body`): forms on that body only, its
    /// `count` on that body's standard size (`bodies::columns`, 4 km planet); a ring from spawn is row 0's alone.
    pub body: usize,
    /// [draft] The rock a body rises under through its host (`seal`): placed, it rises until the rock over its top is no longer
    /// its host, and that rock must be this (oil under shale).
    pub seal: Option<u16>,
    /// [draft] A body only where its column's fold (`fold`) stands at this share of its height or over: an anticline's crest; 0 any.
    pub trap: f64,
    /// Added after worlds were made (`appended` in the file): it comes after every other row, so theirs keep their places and
    /// seeds and an old world's bodies lie where they did; any body's crust kind, none with a window.
    pub appended: bool,
}

impl Kind {
    /// It has a window of pressure or heat: it forms deep, its bodies are not cut at the crust's old floor.
    pub fn deep(&self) -> bool {
        self.pressure.is_some() || self.heat.is_some()
    }
}

/// The farthest any halo reaches, metres: `World::set_ores` registers a body this much wider.
pub const HALO_MAX: f64 = 12.0;

#[derive(Debug)]
pub struct Minerals {
    pub kinds: Vec<Kind>,
    /// The kind of rusty ground over a deep body (`gossan`), the last.
    pub gossan: usize,
}

impl Minerals {
    /// Reads and checks the file: every kind names an ore block, provinces, biomes and a gravel kind that exist,
    /// depths and distances in order, a gravel kind is gravel.
    pub fn parse(text: &str) -> Result<Minerals, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let block = |owner: &str, n: &str| BLOCKS.placeable().find(|d| d.name == n).filter(|d| d.solid).map(|d| d.id).ok_or(format!("kind '{owner}': no solid block '{n}'"));
        let mut kinds = Vec::new();
        for r in &f.kind {
            let provinces = r.provinces.iter().map(|p| NAMES.iter().position(|n| n == p).map(|i| i as u8).ok_or(format!("kind '{}': no province '{p}'", r.name))).collect::<Result<Vec<u8>, String>>()?;
            // one body's provinces, the home's or another's; a ring from the spawn is the home's alone
            let body = provinces.first().map_or(0, |&p| ROCKS.provinces[p as usize].body);
            if provinces.iter().any(|&p| ROCKS.provinces[p as usize].body != body) || body != 0 && r.near.is_some() {
                return Err(format!("kind '{}': its provinces are one body's, and a ring from the spawn is the home's alone", r.name));
            }
            let biomes = r.biomes.iter().map(|b| ROWS.biomes.iter().position(|o| &o.name == b).map(|i| i as u8).ok_or(format!("kind '{}': no biome '{b}'", r.name))).collect::<Result<Vec<u8>, String>>()?;
            let gravel = match &r.gravel {
                None => None,
                Some(g) => match f.kind.iter().position(|o| &o.name == g) {
                    Some(k) if f.kind[k].shape == Shape::Gravel => Some(k),
                    _ => return Err(format!("kind '{}': '{g}' is no gravel kind", r.name)),
                },
            };
            let deep = r.pressure.is_some() || r.heat.is_some();
            let window = |w: Option<[f64; 2]>, lo: f64, hi: f64| w.is_none_or(|w| lo <= w[0] && w[0] < w[1] && w[1] <= hi);
            if !window(r.pressure, 0.0, 1000.0) || !window(r.heat, -50.0, 2000.0) || deep && (r.shape.follows_ground() || !r.halo.is_empty() || r.gossan > 0.0 || r.gravel.is_some()) {
                return Err(format!("kind '{}': a window is [min, max], min under max, pressure 0..1000 MPa, heat -50..2000 C, for a body at a depth with no halo, gossan or gravel", r.name));
            }
            // (after the gossan's index: the crust's kinds and the bodies they place are as before the windows; a
            // row's place seeds it, so another body's kinds come after the home's, last)
            if kinds.iter().any(|k: &Kind| k.appended) && !r.appended || r.appended && deep {
                return Err(format!("kind '{}': an appended kind comes after every other row and has no window", r.name));
            }
            if !r.appended && (body == 0 && kinds.iter().any(|k: &Kind| !deep && k.deep() || k.body != 0) || body != 0 && deep) {
                return Err(format!("kind '{}': the kinds with a window come last of the home's, another body's (with none) after them", r.name));
            }
            // the mantle's kinds lie down to its floor; the crust's to 180 m
            let floor = if deep { 1400.0 } else { 180.0 };
            if !(r.depth[0] >= 0.0 && r.depth[0] <= r.depth[1] && r.depth[1] <= floor) || r.near.is_some_and(|n| !(n[0] >= 0.0 && n[0] < n[1])) || r.blocks == 0 || r.gives.is_empty() {
                return Err(format!("kind '{}': depth 0..{floor} m in order, near in order, blocks over 0, gives an element", r.name));
            }
            if r.host.is_some() && r.shape.follows_ground() {
                return Err(format!("kind '{}': a host rock is for a body at a depth, not one under the ground", r.name));
            }
            let host = r.host.as_ref().map(|h| block(&r.name, h)).transpose()?;
            if !r.halo.is_empty() && (r.shape.follows_ground() || !(r.halo_m > 0.0 && r.halo_m <= HALO_MAX) || r.halo.len() > 3) {
                return Err(format!("kind '{}': a halo is for a body at a depth, one to three grades, halo_m over 0 and at most {HALO_MAX}", r.name));
            }
            let halo = r.halo.iter().map(|h| block(&r.name, h)).collect::<Result<Vec<u16>, String>>()?;
            if r.seal.is_some() && host.is_none() || !(0.0..=1.0).contains(&r.trap) {
                return Err(format!("kind '{}': a seal is over a host rock, a trap 0..1", r.name));
            }
            let seal = r.seal.as_ref().map(|h| block(&r.name, h)).transpose()?;
                        kinds.push(Kind { name: r.name.clone(), block: block(&r.name, &r.block)?, gives: r.gives.clone(), shape: r.shape, count: r.count, blocks: r.blocks, depth: r.depth, provinces, host, biomes, near: r.near, near_since: r.near_since, gravel, gossan: r.gossan, halo, halo_m: r.halo_m, sample: r.sample.clone(), pressure: r.pressure, heat: r.heat, body, appended: r.appended, seal, trap: r.trap });
        }
        if kinds.iter().map(|k| &k.name).collect::<std::collections::BTreeSet<_>>().len() != kinds.len() {
            return Err("two kinds share a name".into());
        }
        // the gossan after the crust's kinds, before the deep ones: its index (in every body of it) is as before
        let gossan = kinds.iter().position(|k| k.deep()).unwrap_or(kinds.len());
        kinds.insert(gossan, Kind { name: "gossan".into(), block: BLOCKS.id("gossan"), gives: String::new(), shape: Shape::Blanket, count: 0, blocks: 1, depth: [0.5, 0.5], provinces: Vec::new(), host: None, biomes: Vec::new(), near: None, near_since: 0, gravel: None, gossan: 0.0, halo: Vec::new(), halo_m: 0.0, sample: None, pressure: None, heat: None, body: 0, appended: false, seal: None, trap: 0.0 });
        Ok(Minerals { kinds, gossan })
    }
}

pub static MINERALS: LazyLock<Minerals> = LazyLock::new(|| Minerals::parse(include_str!("../../../data/minerals.toml")).unwrap_or_else(|e| panic!("data/minerals.toml: {e}")));

/// One ore body: an ellipsoid of half axes (a along `angle`, b across, h up) in a face's grid. `at` is (column
/// i, column j, layer), or for a kind that follows the ground (column i, column j, metres under the ground).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OreBody {
    pub kind: u16,
    pub face: u8,
    pub at: DVec3,
    pub a: f64,
    pub b: f64,
    pub h: f64,
    pub angle: f64,
}

impl OreBody {
    /// Where column (i, j) lies across it: 0 at its middle, 1 at its rim; None outside.
    pub fn across(&self, i: i32, j: i32) -> Option<f64> {
        let (dx, dy) = (i as f64 + 0.5 - self.at.x, j as f64 + 0.5 - self.at.y);
        let (c, s) = (self.angle.cos_same(), self.angle.sin_same());
        let (u, v) = ((dx * c + dy * s) / self.a, (dy * c - dx * s) / self.b);
        let q = u * u + v * v;
        (q < 1.0).then_some(q)
    }
    /// The layers [lo, hi) it holds in column (i, j) of `body`, whose ground there is at radius `ground`.
    pub fn span(&self, body: &Body, i: i32, j: i32, ground: f64) -> Option<(i32, i32)> {
        let q = self.across(i, j)?;
        let hh = self.h * (1.0 - q).sqrt();
        // the layers whose middles lie inside: z + 0.5 between the two ends
        let kind = &MINERALS.kinds[self.kind as usize];
        let (bot, top) = if kind.shape.follows_ground() {
            (body.layer_of(ground - (self.at.z + hh)), body.layer_of(ground - (self.at.z - hh)))
        } else {
            (self.at.z - hh, self.at.z + hh)
        };
        // no crust's ore under the old worlds' floor (ADR 0152): the mantle holds only the kinds that form there
        let floor = if kind.deep() { 0 } else { body.mantle };
        let (lo, hi) = (((bot - 0.5).ceil() as i32).max(floor), (top - 0.5).floor() as i32 + 1);
        (lo < hi).then_some((lo, hi))
    }
    /// Ingots an ore block gives at column (i, j): 3 in its middle, 2 further out, 1 at its rim (ore-budget.md).
    pub fn grade(&self, i: i32, j: i32) -> u32 {
        match self.across(i, j) {
            Some(q) if q < 0.25 => 3,
            Some(q) if q < 0.6 => 2,
            _ => 1,
        }
    }
    /// Cell (i, j, z) in its own frame: along, across, up, metres from its middle.
    fn local(&self, i: i32, j: i32, z: i32) -> (f64, f64, f64) {
        let (dx, dy) = (i as f64 + 0.5 - self.at.x, j as f64 + 0.5 - self.at.y);
        let (c, s) = (self.angle.cos_same(), self.angle.sin_same());
        (dx * c + dy * s, dy * c - dx * s, z as f64 + 0.5 - self.at.z)
    }
    /// Whether a point of its frame (`local`) lies inside it with each half axis grown by `t` metres: a vein's
    /// halo a sheet, a lump's a shell; `t` out along its axes, a little less between them (off a vein's tip).
    fn grown(&self, (u, v, w): (f64, f64, f64), t: f64) -> bool {
        let (u, v, w) = (u / (self.a + t), v / (self.b + t), w / (self.h + t));
        u * u + v * v + w * w < 1.0
    }
    /// Whether cell (i, j, z) lies inside it grown by `t` metres (`grown`), for a body at a depth.
    pub fn within(&self, i: i32, j: i32, z: i32, t: f64) -> bool {
        self.grown(self.local(i, j, z), t)
    }
    /// Halo grade of cell (i, j, z), 0 outermost: if its kind has a halo and the cell lies in it, not the body. Grade g
    /// reaches `halo_m` (1 - g / grades) out, edges frayed by a cell hash (grades mix over 30 % where they meet).
    /// `mantle`: layers for the hash.
    pub fn halo_grade(&self, face: u8, i: i32, j: i32, z: i32, mantle: i32) -> Option<usize> {
        let kind = &MINERALS.kinds[self.kind as usize];
        let n = kind.halo.len();
        if n == 0 {
            return None;
        }
        let p = self.local(i, j, z);
        if !self.grown(p, kind.halo_m * (1.0 + FRAY)) || self.grown(p, 0.0) {
            return None;
        }
        let h = crate::world::mix(0x4a10 ^ (face as u64) << 58 ^ (i as u32 as u64) << 29 ^ (j as u32 as u64) ^ ((z - mantle) as u32 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let fray = (crate::world::unit(h) as f64 - 0.5) * 2.0 * FRAY;
        (0..n).rev().find(|&g| self.grown(p, kind.halo_m * (1.0 - g as f64 / n as f64 - fray)))
    }
    /// Layers [lo, hi) its halo reaches in column (i, j), None outside (the mesher's cut before `halo_grade`).
    pub fn halo_span(&self, i: i32, j: i32) -> Option<(i32, i32)> {
        let r = MINERALS.kinds[self.kind as usize].halo_m * (1.0 + FRAY) + 1.0;
        let (dx, dy) = (i as f64 + 0.5 - self.at.x, j as f64 + 0.5 - self.at.y);
        let (c, s) = (self.angle.cos_same(), self.angle.sin_same());
        let (u, v) = (dx * c + dy * s, dy * c - dx * s);
        (u.abs() < self.a + r && v.abs() < self.b + r).then(|| ((self.at.z - self.h - r).floor() as i32, (self.at.z + self.h + r).ceil() as i32 + 1))
    }
    /// Where column (i, j) lies across its samples' spread (its footprint, each half axis at least
    /// `SAMPLE_SPREAD_M`): 0 at its middle, 1 at the rim; None outside.
    pub fn spread(&self, i: i32, j: i32) -> Option<f64> {
        OreBody { a: self.a.max(SAMPLE_SPREAD_M), b: self.b.max(SAMPLE_SPREAD_M), ..*self }.across(i, j)
    }
    /// Metres from cell (i, j, z) of `body` to its surface, 0 inside.
    pub fn distance(&self, body: &Body, i: i32, j: i32, z: i32) -> f64 {
        let (u, v, mut w) = self.local(i, j, z);
        if MINERALS.kinds[self.kind as usize].shape.follows_ground() {
            // its middle is `at.z` metres under the ground of each column
            w = self.at.z - (body.col_height(self.face, i, j) - body.layer_r(z as f64 + 0.5));
        }
        to_surface([u, v, w], [self.a, self.b, self.h])
    }
    /// Its middle in `body`'s frame from the centre (ground-following: `at.z` under the middle column's ground).
    pub fn middle(&self, body: &Body) -> DVec3 {
        let r = if MINERALS.kinds[self.kind as usize].shape.follows_ground() {
            body.col_height(self.face, self.at.x.floor() as i32, self.at.y.floor() as i32) - self.at.z
        } else {
            body.layer_r(self.at.z)
        };
        body.dir(self.face as usize, self.at.x, self.at.y) * r
    }
    /// Metres from point `p` of `body`'s frame to its surface, laid into its face's grid by tangents (ADR 0242): a
    /// strike across the seam. Near `distance` on its own face.
    pub fn distance_from(&self, body: &Body, p: DVec3) -> f64 {
        let (c, f, x, y) = (self.middle(body), self.face as usize, self.at.x, self.at.y);
        let col = |di: f64, dj: f64| (body.dir(f, x + di, y + dj) - body.dir(f, x - di, y - dj)) * c.length();
        let (ti, tj, d) = (col(0.5, 0.0), col(0.0, 0.5), p - c);
        let (dx, dy) = (d.dot(ti) / ti.length_squared(), d.dot(tj) / tj.length_squared());
        let w = if MINERALS.kinds[self.kind as usize].shape.follows_ground() { p.length() - c.length() } else { body.layer_of(p.length()) - self.at.z };
        let (cs, sn) = (self.angle.cos_same(), self.angle.sin_same());
        to_surface([dx * cs + dy * sn, dy * cs - dx * sn, w], [self.a, self.b, self.h])
    }
    /// Its footprint's columns, a column to spare.
    pub fn columns(&self) -> impl Iterator<Item = (i32, i32)> {
        let r = self.a.max(self.b) + 1.0;
        let (i0, i1, j0, j1) = ((self.at.x - r).floor() as i32, (self.at.x + r).ceil() as i32, (self.at.y - r).floor() as i32, (self.at.y + r).ceil() as i32);
        let me = *self;
        (j0..=j1).flat_map(move |j| (i0..=i1).map(move |i| (i, j))).filter(move |&(i, j)| me.across(i, j).is_some())
    }
}

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// How ragged a halo grade's edge is, a share of `halo_m` either way.
pub const FRAY: f64 = 0.15;

/// Bodies keep this many columns from a face's seam. Nothing keeps off the spawn (the developer, 2026-12-18: every ore is random,
/// only copper's ring is drawn near it).
const SEAM: f64 = 6.0;

/// [draft] How high the fold stands in a column of `rock`: its layers' top over their unfolded datum, a share of its province's fold
/// height (-1 in a trough to 1 on a crest; 0 without a fold).
pub fn fold(b: &Body, rock: crate::rock::Rock) -> f64 {
    let Some(p) = ROCKS.provinces.get(rock.province as usize).filter(|p| p.fold[0] > 0.0) else { return 0.0 };
    (rock.top as f64 - (b.radius - SEA_DEPTH + ROCKS.datum as f64)) / p.fold[0] as f64
}

/// Every ore body of a baked planet, in a fixed order: kind by kind as the file lists them, each body's gravel
/// and rusty ground after it. Counts are the file's on the 4 km planet, scaled by area (at least one).
pub fn place(b: &Body, seed: u64) -> Vec<OreBody> {
    place_with(b, seed, &MINERALS)
}

/// `place` with the kinds of `minerals` (a test's file without a row).
fn place_with(b: &Body, seed: u64, minerals: &Minerals) -> Vec<OreBody> {
    let Some(map) = b.map().filter(|_| b.rock_field()) else { return Vec::new() };
    let (n, me) = (b.n as f64, b.rock_body());
    let (sf, si, sj) = b.locate(b.spawn);
    // the river cells over the sea, by face, at their columns, with the way they flow
    let m = map.m as usize;
    // (a map cell's middle in the block grid, which the warp moves, ADR 0131)
    let cell_at = |c: u32| {
        let (i, j) = b.unwarp_col(((c as usize % m) as f64 + 0.5) * n / m as f64, (((c as usize / m) % m) as f64 + 0.5) * n / m as f64);
        ((c as usize / (m * m)), i, j)
    };
    let rivers: Vec<(usize, f64, f64, f64)> = map
        .rivers
        .iter()
        .map(|r| {
            let ((f, i, j), (ft, it, jt)) = (cell_at(r.cell), cell_at(r.to));
            (f, i, j, if ft == f { (jt - j).atan2_same(it - i) } else { 0.0 })
        })
        .collect();
    let mut out: Vec<OreBody> = Vec::new();
    // each body of `out`: whether it follows the spawn (placed by a kind with a ring, its gravels and gossans too); a kind with no
    // ring passes over those, so nothing but the ring's kinds moves with the spawn
    let mut follows: Vec<bool> = Vec::new();
    // no shore on a body without a sea: its depths are from the ground alone
    let sea = if b.sea.is_some() { b.radius - SEA_DEPTH } else { f64::NEG_INFINITY };
    let fits = |out: &[OreBody], follows: &[bool], ring: bool, k: usize, face: usize, i: f64, j: f64, a: f64| -> Option<f64> {
        let kind = &minerals.kinds[k];
        if i < SEAM + a || j < SEAM + a || i > n - SEAM - a || j > n - SEAM - a {
            return None;
        }
        let ground = b.ground_r(face, i, j);
        let near = |(o, f): (&OreBody, &bool)| (ring || !f) && o.face as usize == face && (o.at.x - i).hypot_same(o.at.y - j) < o.a + a;
        if ground - sea < 2.0 || out.iter().zip(follows).any(near) {
            return None;
        }
        let d = b.dir(face, i, j);
        let rock = b.rock_at(face, i, j, d);
        if !kind.provinces.contains(&rock.province) || (!kind.biomes.is_empty() && !b.biome_at(face, i, j, d).is_some_and(|x| kind.biomes.contains(&x))) {
            return None;
        }
        Some(ground)
    };
    for (k, kind) in minerals.kinds.iter().enumerate() {
        // the mantle's kinds on a body with a mantle only; each kind on its own body, scaled by that body's area
        let scale = (n / crate::bodies::columns(kind.body, 6144) as f64).powi_same(2);
        let want = if kind.count == 0 || kind.deep() && b.mantle == 0 || kind.body != me { 0 } else { ((kind.count as f64 * scale).round() as u32).max(1) };
        let mut rng = Rng(seed ^ 0x0e0e ^ (k as u64) << 40);
        // the dry bed's own draws: the kind's own stream stays as it was, so the other kinds' bodies never follow the spawn
        let mut dry_rng = Rng(seed ^ 0xd7be ^ (k as u64) << 40);
        let near = kind.near.filter(|_| kind.body == 0 && b.gen >= kind.near_since);
        let rings = near.is_some();
        let (a, w, h) = kind.shape.axes(kind.blocks as f64);
        let (mut placed, mut tries) = (0, 0);
        while placed < want && tries < want * 600 {
            tries += 1;
            // the first of a kind with a ring from the spawn in the ring, while it has tries
            // (a ring of `CLOSE_ORES` widens where its rock is not found: lead's limestone lies in basins alone)
            // (metres; a ring's reach was counted in columns before `KIND_START`, which are longer or shorter by the place on the face)
            let col = if b.gen >= crate::world::KIND_START { b.col_m(sf, si, sj) } else { 1.0 };
            let columns = |[lo, hi]: [f64; 2]| [lo / col, hi / col];
            let wider = |[lo, hi]: [f64; 2]| if kind.near_since > 0 { [lo, hi * (1u32 << (tries / 100)) as f64] } else { [lo, hi] };
            let ring = near.filter(|_| placed == 0 && tries < 400).map(wider).map(columns);
            // a gravel kind keeps to the streams, but its first lies in its ring even where no stream runs there: an old,
            // dry stream bed (3 of 6 worlds of 8 km had no stream within 150 m of the spawn, 2026-12-15)
            let from = |r: &(usize, f64, f64, f64)| (r.1 - si).hypot_same(r.2 - sj);
            let streams: Vec<&(usize, f64, f64, f64)> = match ring {
                _ if kind.shape != Shape::Gravel => Vec::new(),
                Some([lo, hi]) => rivers.iter().filter(|r| r.0 == sf && (lo..hi).contains(&from(r))).collect(),
                None => rivers.iter().collect(),
            };
            // (generation 32 on, the newest when this came: older worlds keep their ground to the bit)
            let dry = kind.shape == Shape::Gravel && ring.is_some() && streams.is_empty() && b.gen >= crate::world::DESERT_HILLS;
            let rng = if dry { &mut dry_rng } else { &mut rng };
            let (face, i, j, angle) = match (kind.shape, ring) {
                (Shape::Gravel, _) if !streams.is_empty() => {
                    let r = streams[(rng.f() * streams.len() as f64) as usize % streams.len()];
                    (r.0, r.1, r.2, r.3)
                }
                (Shape::Gravel, _) if !dry => {
                    tries += 400;
                    continue;
                }
                (_, Some([lo, hi])) => {
                    let (dist, t) = (lo + rng.f() * (hi.min(n) - lo), rng.f() * std::f64::consts::TAU);
                    (sf, si + dist * t.cos_same(), sj + dist * t.sin_same(), rng.f() * std::f64::consts::PI)
                }
                _ => ((rng.f() * 6.0) as usize % 6, rng.f() * n, rng.f() * n, rng.f() * std::f64::consts::PI),
            };
            let Some(ground) = fits(&out, &follows, rings, k, face, i, j, a) else { continue };
            let depth = kind.depth[0] + rng.f() * (kind.depth[1] - kind.depth[0]);
            let mut z = if kind.shape.follows_ground() { depth } else { b.layer_of(ground - depth) };
            // (under the one sea of a newer Europa: the chimneys stand in its floor, not where the halls' was)
            if let Some(floor) = b.sea_floor(b.dir(face, i, j)).filter(|_| b.gen >= crate::world::SHELL_SEA) {
                z = b.layer_of(b.sea_under().unwrap() - floor) - 1.5;
            }
            if let Some(host) = kind.host {
                let rock = b.rock_at(face, i, j, b.dir(face, i, j));
                // (the crust's kinds by the crust's layers alone, as before the mantle's rocks)
                let here = if kind.deep() { b.rock(rock, b.layer_r(z) as f32, 0) } else { ROCKS.at(rock, b.layer_r(z) as f32, 0) };
                if here != host {
                    continue;
                }
                // [draft] a sealed kind (oil) rises through its host until the rock over its top is not the host: that is its seal, on
                // a fold's crest (an anticline), or it is no trap
                if let Some(seal) = kind.seal {
                    let at = |z: f64| ROCKS.at(rock, b.layer_r(z) as f32, 0);
                    if fold(b, rock) < kind.trap {
                        continue;
                    }
                    // (no higher than its depth band's top: never just under a thin skin of shale at the ground, the review)
                    let top = b.layer_of(ground - kind.depth[0]) - h;
                    while z + 1.0 <= top && at(z + h + 1.0) == host {
                        z += 1.0;
                    }
                    if at(z + h + 1.0) != seal {
                        continue;
                    }
                }
            }
            // where the field at its middle lies in its window
            let (ci, cj) = (i.floor() as i32, j.floor() as i32);
            let inside = |w: Option<[f64; 2]>, v: Option<f32>| w.is_none_or(|w| v.is_some_and(|v| (w[0]..w[1]).contains(&(v as f64))));
            if kind.deep() && !(inside(kind.pressure, b.pressure(face as u8, ci, cj, z)) && inside(kind.heat, b.formed_heat(face as u8, ci, cj, z))) {
                continue;
            }
            out.push(OreBody { kind: k as u16, face: face as u8, at: DVec3::new(i, j, z), a, b: w, h, angle });
            placed += 1;
            if let Some(g) = kind.gravel {
                // the stream bed below it, where a stream runs within 300 m: a few cells downstream of the nearest
                let near = rivers.iter().filter(|r| r.0 == face).min_by(|x, y| (x.1 - i).hypot_same(x.2 - j).total_cmp(&(y.1 - i).hypot_same(y.2 - j)));
                if let Some(&(f, ri, rj, ra)) = near.filter(|r| (r.1 - i).hypot_same(r.2 - j) < 300.0) {
                    let along = 12.0 + rng.f() * 30.0;
                    let (gi, gj) = (ri + ra.cos_same() * along, rj + ra.sin_same() * along);
                    let gk = &minerals.kinds[g];
                    let (ga, gw, gh) = gk.shape.axes(gk.blocks as f64);
                    if fits(&out, &follows, rings, g, f, gi, gj, ga).is_some() {
                        out.push(OreBody { kind: g as u16, face: f as u8, at: DVec3::new(gi, gj, gk.depth[0]), a: ga, b: gw, h: gh, angle: ra });
                    }
                }
            }
            if kind.gossan > 0.0 {
                let r = kind.gossan * 0.5;
                out.push(OreBody { kind: minerals.gossan as u16, face: face as u8, at: DVec3::new(i, j, 0.5), a: r, b: r, h: 0.5, angle: 0.0 });
            }
        }
        follows.resize(out.len(), rings);
    }
    out
}

/// One sample lies on this many square metres of ground at the middle of a body's footprint, thinning to none at
/// its rim (ADR 0138; the developer's to tune).
pub const SAMPLE_EVERY_M2: f64 = 40.0;
/// Samples spread at least this far from a body's middle line, metres: a vein two metres thin still shows.
pub const SAMPLE_SPREAD_M: f64 = 6.0;

/// Metres from point `p` to the surface of the ellipsoid of half axes `e` about the origin; 0 inside.
pub fn to_surface(p: [f64; 3], e: [f64; 3]) -> f64 {
    let p = p.map(f64::abs);
    if (0..3).map(|k| (p[k] / e[k]).powi_same(2)).sum::<f64>() <= 1.0 {
        return 0.0;
    }
    // the nearest point is x_k = e_k^2 p_k / (t + e_k^2) for the t >= 0 where it lies on the surface (the sum
    // falls with t; at t = |e p| it is at most 1): bisected
    let f = |t: f64| (0..3).map(|k| (e[k] * p[k] / (t + e[k] * e[k])).powi_same(2)).sum::<f64>();
    let (mut lo, mut hi) = (0.0, (0..3).map(|k| (e[k] * p[k]).powi_same(2)).sum::<f64>().sqrt());
    for _ in 0..64 {
        let mid = 0.5 * (lo + hi);
        if f(mid) > 1.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (0..3).map(|k| (p[k] - e[k] * e[k] * p[k] / (hi + e[k] * e[k])).powi_same(2)).sum::<f64>().sqrt()
}

/// A coarse way (ADR 0242; the gravimeter's): `ways` compass sectors (`sector` 0 north,
/// counting east); with 8 ways `tilt` 1 up, 0 level, -1 down; `ways` 0 when steeply above or below. North is body +z
/// (`nav::north_east`).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bearing {
    pub ways: u8,
    pub sector: u8,
    pub tilt: Option<i8>,
}

impl Bearing {
    /// Its middle, degrees east of north; None straight above or below.
    pub fn deg(self) -> Option<f64> {
        (self.ways > 0).then(|| self.sector as f64 * 360.0 / self.ways as f64)
    }
    /// "E", "NE, down", "below".
    pub fn text(self) -> String {
        if self.ways == 0 {
            return if self.tilt.unwrap_or(-1) > 0 { "above" } else { "below" }.to_string();
        }
        const EIGHT: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
        let way = EIGHT[(self.sector as usize * 8 / self.ways.max(1) as usize) % 8];
        match self.tilt {
            Some(t) => format!("{way}, {}", ["down", "level", "up"][(t.clamp(-1, 1) + 1) as usize]),
            None => way.to_string(),
        }
    }
}

/// An ore a prospecting tool can be set to look for (data/prospecting.toml).
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Sought {
    /// The element (`Kind::gives`), what the player reads, and the colour of its lines.
    pub gives: String,
    pub name: String,
    pub colour: [f32; 3],
    /// Offered to a tool that hears at least this far, m (`Tool::prospects`).
    pub from: f64,
}
pub static SOUGHT: LazyLock<Vec<Sought>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        ore: Vec<Sought>,
    }
    toml::from_str::<File>(include_str!("../../../data/prospecting.toml")).unwrap_or_else(|e| panic!("data/prospecting.toml: {e}")).ore
});

/// The rows of `SOUGHT` a tool of `range` that finds the kinds `only` (`Tool::seeks`) can be set to on `body`, in order: the ores that form there.
pub fn choices(body: &Body, range: f64, only: &[String]) -> Vec<usize> {
    let row = body.rock_body();
    (0..SOUGHT.len()).filter(|&k| SOUGHT[k].from <= range && MINERALS.kinds.iter().any(|m| m.body == row && m.gives == SOUGHT[k].gives && heard(m, only))).collect()
}

/// Whether a tool that finds the kinds `only` finds `k`: every one where it names none.
fn heard(k: &Kind, only: &[String]) -> bool {
    only.is_empty() || only.contains(&k.name)
}

/// Times a tool's range within which a strike hears a body (the developer, 2026-12-18: early prospecting gave no heading to go and
/// find iron by). 80, for the flint pick's 1,280 m: seven worlds had their nearest dry iron 156 to 1,007 m from the start (2026-12-23).
pub const FAR: f64 = 80.0;
/// The most ores a strike set to no ore names, and the elements it names besides them whenever they are in reach: the metals that hold
/// up the next tools. At the start of five worlds of seven iron came fourth or further (the developer's playtest, 2026-12-23).
pub const NEAREST: usize = 3;
pub const ALWAYS: [&str; 2] = ["iron", "tin"];

/// A body with less than this share of its ore left (the `open` ledger) is told no more: its last blocks in the walls of the mine would
/// hide the next vein (the developer, 2026-11-16: a body dug almost empty must stop ringing).
pub const SPENT: f64 = 1.0 / 32.0;

/// One ore a strike found (the developer, 2026-12-23: "Iron 200m EAST, 21m DOWN"), measured from the striker's feet.
#[derive(serde::Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Find {
    /// The element (`Kind::gives`).
    pub ore: String,
    /// Degrees east of north to it and metres along the ground; None: it lies in the column the player stands in.
    pub way: Option<(u16, u32)>,
    /// Metres down to its top, or (negative) up to its underside; 0: level with the feet.
    pub down: i32,
    /// A shallow body under a lake or the sea.
    pub wet: bool,
}

impl Find {
    /// "Iron 200m EAST, 21m DOWN"; right under the player "Iron 21m DOWN".
    pub fn text(&self) -> String {
        const EIGHT: [&str; 8] = ["NORTH", "NORTH-EAST", "EAST", "SOUTH-EAST", "SOUTH", "SOUTH-WEST", "WEST", "NORTH-WEST"];
        let name = SOUGHT.iter().find(|s| s.gives == self.ore).map_or(self.ore.as_str(), |s| s.name.as_str());
        let high = match self.down {
            0 => None,
            d => Some(format!("{}m {}", d.abs(), if d > 0 { "DOWN" } else { "UP" })),
        };
        let line = match (self.way, high) {
            (Some((deg, m)), Some(h)) => format!("{name} {m}m {}, {h}", EIGHT[(deg as usize * 8 + 180) / 360 % 8]),
            (Some((deg, m)), None) => format!("{name} {m}m {}, LEVEL with you", EIGHT[(deg as usize * 8 + 180) / 360 % 8]),
            (None, Some(h)) => format!("{name} {h}"),
            (None, None) => format!("{name} 0m, right HERE"),
        };
        if self.wet { format!("{line} (under water)") } else { line }
    }
}

/// The colour of a line `Find::text` wrote, None for any other line.
pub fn line_colour(line: &str) -> Option<[f32; 3]> {
    let row = SOUGHT.iter().find(|s| line.strip_prefix(s.name.as_str()).and_then(|r| r.strip_prefix(' ')).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit())))?;
    ["UP", "DOWN", "LEVEL with you", "HERE"].iter().any(|e| line.trim_end_matches(" (under water)").ends_with(e)).then_some(row.colour)
}

/// What a strike hears from feet `feet` (the frame of body `body`, from its centre) within `reach` m, nearest first, of the bodies not
/// `SPENT`. Set to no ore (`want` empty): each element's nearest body, at most `NEAREST` and what of `ALWAYS` they leave out. Set to
/// one: its nearest body just under the ground and its nearest deep one, so a surface patch never hides the vein. A body near the
/// surface with water over it counts only where there is no dry one in reach: no one digs a lake bed. Only the kinds `only` names, if any.
pub fn prospect(w: &crate::world::World, body: u16, feet: DVec3, reach: f64, want: &str, only: &[String], open: &[i64]) -> Vec<Find> {
    let Some(b) = w.bodies.get(body as usize) else { return Vec::new() };
    // every body in reach, the wanted one's kinds alone: (whether under water, how far, whether it follows the ground, the body)
    let mut near: Vec<(bool, f64, bool, &OreBody)> = Vec::new();
    for (k, o) in b.ores.iter().enumerate() {
        let kind = &MINERALS.kinds[o.kind as usize];
        let at = w.ore_base(body as usize) + k;
        let spent = w.ore_left.as_ref().and_then(|l| l.get(at)).is_some_and(|&n| n <= 0 || (n as f64) < SPENT * open.get(at).map_or(n, |&o| o) as f64);
        if kind.gives.is_empty() || !want.is_empty() && kind.gives != want || !heard(kind, only) || spent {
            continue;
        }
        // (`distance_from` measures along the body's own level: past a quarter of the way round a small moon it shrinks again, so
        // never under the straight line to its middle less its longest half axis)
        let least = (o.middle(b) - feet).length() - o.a.max(o.b).max(o.h);
        if least > reach {
            continue;
        }
        let d = o.distance_from(b, feet).max(least);
        let shallow = kind.shape.follows_ground();
        let (i, j) = (o.at.x as i32, o.at.y as i32);
        let wet = shallow && b.rest_water_at(o.face, i, j).is_some_and(|w| b.layer_r(w.0) > b.col_height(o.face, i, j));
        if d <= reach {
            near.push((wet, d, shallow, o));
        }
    }
    near.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
    // the first of each ore (set to one: of each depth) with ore still standing where a player is sent
    let mut told: Vec<(bool, Find)> = Vec::new();
    for (wet, _, shallow, o) in near {
        let gives = &MINERALS.kinds[o.kind as usize].gives;
        if !told.iter().any(|(s, f)| f.ore == *gives && (want.is_empty() || *s == shallow)) {
            told.extend(find(w, body, feet, o, wet).map(|f| (shallow, f)));
        }
    }
    let off = |f: &Find| f.way.map_or(0.0, |w| w.1 as f64).hypot_same(f.down as f64);
    told.sort_by(|x, y| off(&x.1).total_cmp(&off(&y.1)));
    let named = told.into_iter().enumerate().filter(|(k, (_, f))| !want.is_empty() || *k < NEAREST || ALWAYS.contains(&f.ore.as_str()));
    named.map(|(_, (_, f))| f).collect()
}

/// Columns round the feet searched for the nearest ore still standing, once this near a body or in the mine dug into it.
const ROUND: i32 = 24;

/// Where ore of body `o` still stands, from `feet`: in the feet's own column; else, near it, in the nearest column; else in the first
/// column on the way to its middle and out the other side, a step or two in from the rim. None: none stands there.
fn find(w: &crate::world::World, body: u16, feet: DVec3, o: &OreBody, wet: bool) -> Option<Find> {
    let b = &w.bodies[body as usize];
    let block = b.ore_of(o);
    // the lowest and highest cell of its ore standing in a column
    let stands = |i: i32, j: i32| {
        let (lo, hi) = o.span(b, i, j, b.col_height(o.face, i, j))?;
        let ore = |z: &i32| w.block(crate::world::Block { body, face: o.face, pos: glam::IVec3::new(i, j, *z) }) == block;
        Some((i, j, ((lo..hi).find(ore)?, (lo..hi).rev().find(ore)?)))
    };
    let (f, fi, fj) = b.locate(feet);
    let under = (f as u8 == o.face).then(|| stands(fi as i32, fj as i32)).flatten();
    // the feet in columns of the body's face from its middle, laid out over a seam as `distance_from` does
    let (c, x, y) = (o.middle(b), o.at.x, o.at.y);
    let col = |di: f64, dj: f64| (b.dir(o.face as usize, x + di, y + dj) - b.dir(o.face as usize, x - di, y - dj)) * c.length();
    let (ti, tj, d) = (col(0.5, 0.0), col(0.0, 0.5), feet - c);
    let (dx, dy) = if f as u8 == o.face { (fi - x, fj - y) } else { (d.dot(ti) / ti.length_squared(), d.dot(tj) / tj.length_squared()) };
    let (away, rim) = (dx.hypot_same(dy), o.a.max(o.b) + 1.0);
    let round = || {
        if away > rim + ROUND as f64 {
            return None;
        }
        let (ci, cj) = ((x + dx).floor() as i32, (y + dy).floor() as i32);
        let mut near: Vec<(i32, i32)> = (-ROUND..=ROUND).flat_map(|p| (-ROUND..=ROUND).map(move |q| (p, q))).filter(|(p, q)| p * p + q * q <= ROUND * ROUND).collect();
        near.sort_by_key(|(p, q)| p * p + q * q);
        near.into_iter().find_map(|(p, q)| stands(ci + p, cj + q))
    };
    let across = || {
        let (ux, uy) = if away > 1e-6 { (dx / away, dy / away) } else { (1.0, 0.0) };
        let on = |t: f64| stands((x + ux * t).floor() as i32, (y + uy * t).floor() as i32);
        let mut t = away.min(rim);
        while t >= -rim {
            if let Some(s) = on(t) {
                return on(t - 2.0).or(on(t - 1.0)).or(Some(s));
            }
            t -= 1.0;
        }
        None
    };
    let (i, j, (lo, hi)) = under.or_else(round).or_else(across)?;
    let up = feet.normalize();
    let to = b.dir(o.face as usize, i as f64 + 0.5, j as f64 + 0.5);
    // north and east as the compass has them (client `nav::north_east`); at a pole the body's +x is north
    let n = DVec3::Z - up * up.z;
    let n = if n.length() < 1e-6 { DVec3::X } else { n.normalize() };
    let deg = to.dot(n.cross(up)).atan2_same(to.dot(n)).to_degrees().rem_euclid(360.0).round() as u16 % 360;
    let off = (up.cross(to).length().atan2_same(up.dot(to)) * feet.length()).round().max(1.0) as u32;
    // from the cell the feet stand in: digging `down` blocks takes the first of the ore
    let z = (b.layer_of(feet.length()) + 0.01).floor() as i32;
    let metres = |a: i32, c: i32| (b.layer_r(a as f64) - b.layer_r(c as f64)).round() as i32;
    let down = if hi < z { metres(z, hi).max(1) } else if lo > z { -metres(lo, z).max(1) } else { 0 };
    Some(Find { ore: MINERALS.kinds[o.kind as usize].gives.clone(), way: under.is_none().then_some((deg, off)), down, wet })
}

/// Way from `p` to `to` (body frame), as coarse as `band` allows (ADR 0242): traces none; some the nearest of 4; strong
/// and rich of 8, up or down past 30 degrees; beyond `STEEP_DEG` only above or below.
pub const STEEP_DEG: f64 = 60.0;
pub fn bearing(p: DVec3, to: DVec3, band: u8) -> Option<Bearing> {
    let ways = match band {
        0 => return None,
        1 => 4u8,
        _ => 8,
    };
    let (up, d) = (p.normalize(), to - p);
    // north and east as the compass has them (client `nav::north_east`); at a pole the body's +x is north
    let n = DVec3::Z - up * up.z;
    let n = if n.length() < 1e-6 { DVec3::X } else { n.normalize() };
    let e = n.cross(up);
    let (vert, flat) = (d.dot(up), (d - up * d.dot(up)).length());
    let deg = d.dot(e).atan2_same(d.dot(n)).to_degrees().rem_euclid(360.0);
    let sector = (deg / (360.0 / ways as f64)).round() as u8 % ways;
    let el = vert.atan2_same(flat).to_degrees();
    if el.abs() > STEEP_DEG {
        return Some(Bearing { ways: 0, sector: 0, tilt: Some(el.signum() as i8) });
    }
    let tilt = (ways == 8).then_some(if el > 30.0 { 1 } else if el < -30.0 { -1 } else { 0 });
    Some(Bearing { ways, sector, tilt })
}

/// What a body holds in the ground: blocks and the ingots they give.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub blocks: u32,
    pub ingots: u32,
}

/// Every body's cells as generated: the solid ground inside it that is its own (an earlier body wins a cell
/// two share). Exact; parallel over the bodies.
pub fn count(b: &Body) -> Vec<Held> {
    use rayon::prelude::*;
    (0..b.ores.len())
        .into_par_iter()
        .map(|k| {
            let o = &b.ores[k];
            let mut held = Held::default();
            for c in cells(b, k) {
                held.blocks += 1;
                held.ingots += o.grade(c.x, c.y);
            }
            held
        })
        .collect()
}

/// Every body's halo as generated (ADR 0095): blocks of each grade, outermost first, that are its own (the
/// cell's highest grade, the first body on a tie). Rock with a look: the ledger never counts it. Parallel.
pub fn count_halo(b: &Body) -> Vec<Vec<u32>> {
    use rayon::prelude::*;
    (0..b.ores.len())
        .into_par_iter()
        .map(|k| {
            let o = &b.ores[k];
            let kind = &MINERALS.kinds[o.kind as usize];
            let mut out = vec![0u32; kind.halo.len()];
            if kind.halo.is_empty() {
                return out;
            }
            let r = (o.a.max(o.b) + kind.halo_m * (1.0 + FRAY) + 1.0).ceil() as i32;
            let (ci, cj) = (o.at.x.floor() as i32, o.at.y.floor() as i32);
            for (i, j) in (cj - r..=cj + r).flat_map(|j| (ci - r..=ci + r).map(move |i| (i, j))) {
                // only the face's own columns: past its seam the cells are the next face's, which has no halo
                if !(0..b.n).contains(&i) || !(0..b.n).contains(&j) {
                    continue;
                }
                let Some((lo, hi)) = o.halo_span(i, j) else { continue };
                let ground = b.col_height(o.face, i, j);
                for z in lo.max(b.mantle)..hi {
                    // the rule of `World::generated_under`: rock under the soil band, no cave, no ore
                    if ground - b.layer_r(z as f64 + 0.5) < 4.0 || b.ore_at(o.face, i, j, z, ground).is_some() || b.col_caves(o.face, i, j).iter().any(|&(l, h)| (l..h).contains(&z)) {
                        continue;
                    }
                    if let Some((w, g)) = b.halo_at(o.face, i, j, z) {
                        out[g] += (w as usize == k) as u32;
                    }
                }
            }
            out
        })
        .collect()
}

/// The cells (i, j, layer) of body `k` as generated.
pub fn cells(b: &Body, k: usize) -> Vec<glam::IVec3> {
    let o = &b.ores[k];
    let (mut out, mut before) = (Vec::new(), Vec::new());
    for (i, j) in o.columns().into_iter().filter(|&(i, j)| !b.in_monolith(o.face, i, j)) {
        // (`Body::col_height` without its look at the heights kept, whose locks every thread of `count` would wait for)
        let ground = b.ground_r(o.face as usize, i as f64 + 0.5, j as f64 + 0.5);
        let Some((lo, hi)) = o.span(b, i, j, ground) else { continue };
        // (`Body::ore_at` of each cell: the column asked once, for the bodies before this one, and the caves)
        let on = b.tile_ores(o.face, i.div_euclid(crate::world::CS), j.div_euclid(crate::world::CS));
        let Some(at) = on.iter().position(|&q| q == k as u32) else { continue };
        before.clear();
        before.extend(on[..at].iter().filter_map(|&q| b.ores[q as usize].span(b, i, j, ground)));
        let caves = b.col_caves(o.face, i, j);
        for z in lo.max(0)..hi {
            if ground >= b.layer_r(z as f64 + 0.5) && !before.iter().chain(caves.iter()).any(|&(l, h)| (l..h).contains(&z)) {
                out.push(glam::IVec3::new(i, j, z));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cells` asks a column's bodies and caves once: the cells `Body::ore_at` gives the body, cell by cell, with
    /// bodies that share cells and caves through them among them.
    #[test]
    fn a_bodys_cells_are_those_ore_at_gives_it() {
        let mut w = crate::world::World::baked(1536, crate::bodies::moon_columns(1536), 7);
        // (no two of its bodies share a cell: each is laid a second time, a step aside)
        let ores = w.bodies[0].ores.clone();
        let aside = ores.iter().map(|o| OreBody { at: o.at + DVec3::new(2.0, 1.0, 0.0), ..*o });
        w.body_mut(0).set_ores(ores.iter().copied().chain(aside).collect());
        let (mut shared, mut hollow) = (0, 0);
        for b in &w.bodies[..2] {
            for k in 0..b.ores.len() {
                let o = &b.ores[k];
                let mut slow = Vec::new();
                for (i, j) in o.columns() {
                    let ground = b.col_height(o.face, i, j);
                    let Some((lo, hi)) = o.span(b, i, j, ground) else { continue };
                    for z in lo..hi {
                        match b.ore_at(o.face, i, j, z, ground) {
                            Some(q) if q == k as u32 => slow.push(glam::IVec3::new(i, j, z)),
                            Some(_) => shared += 1,
                            None => hollow += b.col_caves(o.face, i, j).iter().any(|&(l, h)| (l..h).contains(&z)) as u32,
                        }
                    }
                }
                assert_eq!(cells(b, k), slow, "{} body {k}", b.name);
            }
        }
        assert!(shared > 0 && hollow > 0, "{shared} cells shared, {hollow} hollowed");
    }

    /// The first body of each ring kind lies in its ring (bugs, 2026-12-15: copper gravel 348-528 m out on 3 of 6 8 km
    /// worlds, ring 0-150 m). Baked worlds: RING_SEEDS= (default 1337,1,3), RING_N= (default 12288); `cargo test -p
    /// engine --profile play --lib the_rings_kinds -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn the_rings_kinds_lie_in_their_ring_on_baked_worlds() {
        let seeds = std::env::var("RING_SEEDS").unwrap_or("1337,1,3".into());
        let n: i32 = std::env::var("RING_N").ok().and_then(|v| v.parse().ok()).unwrap_or(12288);
        let mut bad = Vec::new();
        for seed in seeds.split(',').map(|s| s.trim().parse::<i32>().unwrap()) {
            let w = crate::world::World::baked(n, crate::bodies::moon_columns(n), seed);
            let b = &w.bodies[0];
            for (k, kind) in MINERALS.kinds.iter().enumerate() {
                let Some([_, hi]) = kind.near else { continue };
                let near = b.ores.iter().filter(|o| o.kind as usize == k).map(|o| b.radius * b.dir(o.face as usize, o.at.x, o.at.y).angle_between(b.spawn)).fold(f64::MAX, f64::min);
                eprintln!("seed {seed} planet {n}: nearest {} {near:.0} m, ring to {hi:.0}", kind.name);
                if near > hi {
                    bad.push(format!("seed {seed}: {} at {near:.0} m", kind.name));
                }
            }
        }
        assert!(bad.is_empty(), "outside their ring: {bad:?}");
    }

    /// An ore body is cut at the old worlds' floor on a body with a mantle as it was at layer 0 before (ADR 0152):
    /// the mantle holds no ore and the ore budget holds.
    #[test]
    fn an_ore_body_stops_at_the_old_floor_over_the_mantle() {
        let b = Body::new(DVec3::ZERO, 6144, 1).with_mantle();
        let k = MINERALS.kinds.iter().position(|k| !k.shape.follows_ground()).unwrap() as u16;
        let o = OreBody { kind: k, face: 2, at: DVec3::new(100.0, 100.0, b.mantle as f64 + 3.0), a: 5.0, b: 5.0, h: 20.0, angle: 0.0 };
        assert_eq!(o.span(&b, 100, 100, b.radius).map(|s| s.0), Some(b.mantle), "cut at the old floor, layer {}", b.mantle);
        assert!(o.halo_span(100, 100).is_none_or(|(lo, _)| lo < b.mantle), "(its halo's box reaches under, the loop cuts it)");
    }

    /// The file reads, every kind's ore is a block, and a body of each shape holds the blocks it names.
    #[test]
    fn the_minerals_read_and_their_shapes_hold_their_blocks() {
        let m = &*MINERALS;
        assert!(m.kinds.len() > 10 && m.kinds[m.gossan].name == "gossan");
        for k in &m.kinds[..m.gossan] {
            let (a, b, h) = k.shape.axes(k.blocks as f64);
            let v = 4.0 / 3.0 * std::f64::consts::PI * a * b * h;
            assert!((v / k.blocks as f64 - 1.0).abs() < 1e-6, "{}: {v} m3 for {}", k.name, k.blocks);
            assert!(a >= b && b >= 1.0 - 1e-9 && h > 0.0, "{}: axes {a} {b} {h}", k.name);
        }
        // a checkout on Windows may give the file CRLF line ends
        let bad = include_str!("../../../data/minerals.toml").replace("\r\n", "\n").replace("provinces = [\"basin\"]\nhost = \"limestone\"", "provinces = [\"moon\"]\nhost = \"limestone\"");
        assert!(Minerals::parse(&bad).unwrap_err().contains("no province 'moon'"));
        let bad = include_str!("../../../data/minerals.toml").replace("gravel = \"tin gravel\"", "gravel = \"tin vein\"");
        assert!(Minerals::parse(&bad).unwrap_err().contains("no gravel kind"));
        let bad = include_str!("../../../data/minerals.toml").replace("\r\n", "\n").replace("halo_m = 3.0\n", "halo_m = 30.0\n");
        assert!(Minerals::parse(&bad).unwrap_err().contains("a halo is for"));
        let bad = include_str!("../../../data/minerals.toml").replace("\"greisen\"", "\"greisen stone\"");
        assert!(Minerals::parse(&bad).unwrap_err().contains("no solid block 'greisen stone'"));
        // a window out of order or out of range, and a crust's kind after a deep one
        for (from, to, says) in [("heat = [0.0, 110.0]", "heat = [110.0, 0.0]", "a window"), ("pressure = [36.0, 56.0]", "pressure = [-5.0, 56.0]", "a window"), ("heat = [0.0, 110.0]", "heat = [0.0, 110.0]\n\n[[kind]]\nname = \"late\"\nblock = \"coal\"\ngives = \"coal\"\nshape = \"seam\"\ncount = 1\nblocks = 10\ndepth = [5.0, 9.0]\nprovinces = [\"basin\"]", "come last")] {
            let bad = include_str!("../../../data/minerals.toml").replace(from, to);
            assert!(Minerals::parse(&bad).unwrap_err().contains(says), "{from} -> {to}");
        }
        // Luna's kinds (0166-luna-ore-and-caves): her provinces alone, no ring from a spawn, after the home's
        let text = include_str!("../../../data/minerals.toml").replace("\r\n", "\n");
        for (from, to, says) in [("provinces = [\"mare\"]", "provinces = [\"mare\", \"rift\"]", "one body's"), ("provinces = [\"mare\"]", "provinces = [\"mare\"]\nnear = [0.0, 100.0]", "the home's alone"), ("provinces = [\"folded belt\", \"shield\", \"volcanic arc\", \"basin\"]\ngravel = \"gold gravel\"", "provinces = [\"mare\"]\ngravel = \"gold gravel\"", "come last")] {
            let e = Minerals::parse(&text.replace(from, to)).unwrap_err();
            assert!(e.contains(says), "{from} -> {to}: {e}");
        }
        let luna = crate::bodies::moon(&crate::bodies::BODIES).unwrap();
        let names: Vec<(&str, &str)> = MINERALS.kinds.iter().filter(|k| k.body == luna).map(|k| (k.name.as_str(), k.gives.as_str())).collect();
        assert_eq!(names, [("ilmenite bed", "titanium"), ("merrillite pocket", "thorium"), ("meteoritic iron", "nickel")]);
        // the gossan's index is the crust's kinds' count, the deep kinds after it
        let m = &*MINERALS;
        assert!(m.kinds[..m.gossan].iter().all(|k| !k.deep() && k.body == 0) && m.kinds[m.gossan + 1..].iter().all(|k| k.deep() || k.body != 0 || k.appended) && m.kinds.iter().any(Kind::deep));
    }

    /// [draft] Oil lies in sedimentary traps: every oil field of a baked planet is in a basin, in its reservoir rock (limestone), risen
    /// to right under its seal (shale) on the crest of a fold (an anticline); none is drawn to the spawn (no ring).
    #[test]
    fn oil_lies_only_in_sedimentary_traps_under_a_seal() {
        let k = MINERALS.kinds.iter().position(|k| k.gives == "oil").expect("an oil kind");
        let kind = &MINERALS.kinds[k];
        assert!(kind.near.is_none() && kind.seal.is_some() && kind.trap > 0.0, "{kind:?}");
        let w = crate::world::World::baked(1536, crate::bodies::moon_columns(1536), 7);
        let b = &w.bodies[0];
        let fields: Vec<&OreBody> = b.ores.iter().filter(|o| o.kind as usize == k).collect();
        assert!(!fields.is_empty(), "some oil field");
        for o in fields {
            let rock = b.rock_at(o.face as usize, o.at.x, o.at.y, b.dir(o.face as usize, o.at.x, o.at.y));
            let at = |z: f64| ROCKS.at(rock, b.layer_r(z) as f32, 0);
            assert_eq!(NAMES[rock.province as usize], "basin", "{o:?}");
            assert_eq!(at(o.at.z), kind.host.unwrap(), "in its reservoir: {o:?}");
            assert_eq!(at(o.at.z + o.h + 1.0), kind.seal.unwrap(), "under its seal: {o:?}");
            assert!(fold(b, rock) >= kind.trap, "on a crest: {o:?}");
            // (risen, still in its depth band: never just under a thin skin of shale at the ground, the review)
            let deep = b.ground_r(o.face as usize, o.at.x, o.at.y) - b.layer_r(o.at.z + o.h);
            assert!(deep >= kind.depth[0] - 1.0, "{deep} m down: {o:?}");
        }
    }

    /// [draft] The review: a kind's index seeds it and names its bodies, so oil comes after every kind there was (diamond, Luna's
    /// kinds and the gossan keep theirs) and places last: the file without its row reads the same kinds at the same indices.
    #[test]
    fn adding_oil_moves_no_other_kind() {
        let text = include_str!("../../../data/minerals.toml").replace("\r\n", "\n");
        let (from, to) = (text.find("[[kind]]\nname = \"oil field\"").unwrap(), text.find("sample = \"bitumen\"\n").unwrap());
        let without = Minerals::parse(&format!("{}{}", &text[..from], &text[to + "sample = \"bitumen\"\n".len()..])).unwrap();
        let names = |m: &Minerals| m.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>();
        let oil = MINERALS.kinds.iter().position(|k| k.name == "oil field").unwrap();
        assert_eq!(names(&MINERALS)[..oil], names(&without)[..oil], "the kinds before oil");
        assert_eq!((MINERALS.kinds.len(), MINERALS.gossan), (without.kinds.len() + 1, without.gossan));
    }

    /// [draft] Oil is placed by its rock alone (the developer, 2026-12-18: nothing is kept from the spawn): the spawn moved onto a
    /// field's middle, the same fields lie where they lay.
    #[test]
    fn oil_does_not_move_with_the_spawn() {
        let k = MINERALS.kinds.iter().position(|k| k.gives == "oil").unwrap() as u16;
        let mut w = crate::world::World::baked(1536, crate::bodies::moon_columns(1536), 7);
        let seed = w.bodies[0].baked_seed().unwrap();
        let oil = |o: &Vec<OreBody>| o.iter().filter(|o| o.kind == k).copied().collect::<Vec<_>>();
        let was = oil(&w.bodies[0].ores);
        let f = was[0];
        let to = w.bodies[0].dir(f.face as usize, f.at.x, f.at.y);
        w.body_mut(0).spawn = to;
        assert_eq!(oil(&place(&w.bodies[0], seed)), was, "the oil with the spawn on a field");
    }

    /// The distance to an ellipsoid's surface is the nearest of its points, a sphere's and a thin vein's alike.
    #[test]
    fn the_distance_to_a_body_is_to_its_nearest_point() {
        assert!((to_surface([8.0, 0.0, 0.0], [5.0; 3]) - 3.0).abs() < 1e-6);
        assert_eq!(to_surface([1.0, 2.0, -1.0], [5.0; 3]), 0.0);
        for (p, e) in [([20.0, 3.0, 0.0], [24.0, 1.0, 14.0]), ([-30.0, 2.0, 9.0], [24.0, 1.0, 14.0]), ([3.0, 4.0, 5.0], [8.0, 6.0, 1.5])] {
            let mut best = f64::MAX;
            for a in 0..=600 {
                for b in 0..=600 {
                    let (th, ph) = (a as f64 / 600.0 * std::f64::consts::PI, b as f64 / 600.0 * std::f64::consts::TAU);
                    let q = [e[0] * th.sin() * ph.cos(), e[1] * th.sin() * ph.sin(), e[2] * th.cos()];
                    best = best.min(((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt());
                }
            }
            let d = to_surface(p, e);
            assert!((d - best).abs() < 0.05, "{p:?} to {e:?}: {d}, sampled {best}");
        }
    }

    /// A world with these bodies set about the spawn (kind, metres north, east and under the feet, half axis), and the feet there.
    fn struck(bodies: &[(&str, f64, f64, f64, f64)]) -> (crate::world::World, DVec3) {
        let mut w = crate::world::World::new(1024, 32, 1);
        let b = &w.bodies[0];
        let (f, i, j) = b.locate(b.spawn);
        let feet = b.dir(f, i.floor() + 0.5, j.floor() + 0.5) * b.layer_r((b.layer_of(b.col_height(f as u8, i as i32, j as i32)) - 40.0).floor());
        let up = feet.normalize();
        let east = DVec3::Z.cross(up).normalize();
        let north = up.cross(east);
        let ores = bodies.iter().map(|&(name, n, e, under, r)| {
            let (th, way) = (n.hypot(e) / feet.length(), (north * n + east * e).normalize_or_zero());
            let q = (up * th.cos() + way * th.sin()) * (feet.length() - under);
            let (bf, bi, bj) = b.locate(q);
            let kind = MINERALS.kinds.iter().position(|k| k.name == name).unwrap() as u16;
            let z = if MINERALS.kinds[kind as usize].shape.follows_ground() { 1.5 } else { b.layer_of(q.length()) };
            OreBody { kind, face: bf as u8, at: DVec3::new(bi, bj, z), a: r, b: r, h: if z == 1.5 { 1.5 } else { r }, angle: 0.0 }
        });
        let ores = ores.collect();
        w.body_mut(0).set_ores(ores);
        (w, feet)
    }

    /// The developer's own wording (2026-12-23): name, metres along the ground, the way, metres down to the ore's top or up to its underside.
    #[test]
    fn a_strike_says_how_far_which_way_and_how_deep() {
        let say = |bodies: &[(&str, f64, f64, f64, f64)]| {
            let (w, feet) = struck(bodies);
            prospect(&w, 0, feet, 1280.0, "", &[], &[]).iter().map(Find::text).collect::<Vec<_>>()
        };
        assert_eq!(say(&[("banded iron", 0.0, 60.0, 24.0, 4.0)]), ["Iron 59m EAST, 21m DOWN"]);
        assert_eq!(say(&[("lead pocket", -40.0, -40.0, -14.0, 4.0)]), ["Lead 54m SOUTH-WEST, 11m UP"]);
        assert_eq!(say(&[("coal seam", 50.0, 0.0, 0.0, 4.0)]), ["Coal 48m NORTH, LEVEL with you"]);
        // over the ore there is no way to walk, only down
        assert_eq!(say(&[("banded iron", 0.0, 2.0, 24.0, 6.0)]), ["Iron 20m DOWN"]);
        // each line in its ore's colour, no other line in one
        for (line, ore) in [("Iron 200m EAST, 21m DOWN", Some("iron")), ("Lead 10m UP", Some("lead")), ("Tin 12m WEST, 1m DOWN (under water)", Some("tin")), ("Iron is found here", None), ("Tina 3m DOWN", None), ("No iron within 1280m", None)] {
            assert_eq!(line_colour(line), ore.map(|o| SOUGHT.iter().find(|s| s.gives == o).unwrap().colour), "{line}");
        }
    }

    /// A mine dug into the middle of a big body: a strike in it points at the ore still standing round it, not at the air.
    #[test]
    fn a_strike_in_a_mine_points_at_the_ore_still_there() {
        let (mut w, feet) = struck(&[("banded iron", 0.0, 0.0, 20.0, 14.0)]);
        let (f, i, j) = w.bodies[0].locate(feet);
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let b = &w.bodies[0];
        let pit: Vec<_> = (-8..=8).flat_map(|p| (-8..=8).map(move |q| (i + p, j + q))).filter_map(|(i, j)| Some((i, j, b.ores[0].span(b, i, j, 0.0)?))).collect();
        for (i, j, (lo, hi)) in pit {
            for z in lo..hi {
                w.set_block(crate::world::Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) }, crate::blocks::AIR);
            }
        }
        let found = prospect(&w, 0, feet, 1280.0, "iron", &[], &[]);
        assert!(matches!(found[..], [Find { way: Some((_, 9..=10)), .. }]), "{found:?}");
    }

    /// On a small moon a body on its far side is as far as it is, not near.
    #[test]
    fn a_body_on_the_far_side_is_not_near() {
        let r = struck(&[]).1.length();
        let (w, feet) = struck(&[("lead pocket", r * 3.0, 0.0, 5.0, 3.0), ("lead pocket", 0.0, 120.0, 5.0, 3.0)]);
        let found = prospect(&w, 0, feet, 1e5, "lead", &[], &[]);
        assert!(matches!(found[..], [Find { way: Some((80..=100, 110..=125)), .. }]), "{found:?}");
    }

    /// The depth told is what is dug: from the feet, the last of `down` blocks is the ore's first.
    #[test]
    fn the_depth_told_is_the_blocks_dug_to_the_ore() {
        let (w, feet) = struck(&[("banded iron", 0.0, 1.0, 24.0, 6.0)]);
        let found = prospect(&w, 0, feet, 1280.0, "iron", &[], &[]);
        let [Find { way: None, down, .. }] = found[..] else { panic!("{found:?}") };
        let b = &w.bodies[0];
        let iron = MINERALS.kinds.iter().find(|k| k.name == "banded iron").unwrap().block;
        let below = |n: i32| w.block(w.block_at(b.centre + feet * (1.0 - (n as f64 - 0.5) / feet.length())));
        assert_eq!(below(down), iron, "{down} m down");
        assert_ne!(below(down - 1), iron, "not before");
    }

    /// Set to no ore a strike names the three nearest and iron and tin; set to one, that ore alone: the nearest patch at the ground and
    /// the nearest deep body, so a patch close by does not hide the vein.
    #[test]
    fn a_strike_set_to_an_ore_names_it_alone_and_its_deep_vein_too() {
        let (mut w, feet) = struck(&[("coal seam", 0.0, 70.0, 5.0, 3.0), ("lead pocket", -80.0, 0.0, 5.0, 3.0), ("gold vein", 60.0, 60.0, 5.0, 3.0), ("banded iron", 0.0, -150.0, 24.0, 5.0), ("banded iron", 0.0, 190.0, 24.0, 5.0), ("tin vein", 60.0, 0.0, 5.0, 3.0), ("bog iron", 100.0, 0.0, 0.0, 5.0)]);
        let ores = |w: &crate::world::World, reach: f64, want: &str| prospect(w, 0, feet, reach, want, &[], &[]).into_iter().map(|f| f.ore).collect::<Vec<_>>();
        assert_eq!(ores(&w, 1280.0, ""), ["tin", "coal", "lead", "iron"]);
        assert_eq!(ores(&w, 75.0, ""), ["tin", "coal"], "only within reach");
        assert_eq!(ores(&w, 1280.0, "gold"), ["gold"]);
        assert!(ores(&w, 1280.0, "uranium").is_empty());
        let ways = |w: &crate::world::World| prospect(w, 0, feet, 1280.0, "iron", &[], &[]).iter().map(|f| f.way.unwrap().0).collect::<Vec<_>>();
        let near = |v: Vec<u16>, want: &[u16]| assert!(v.len() == want.len() && v.iter().zip(want).all(|(a, b)| (a + 360 - b + 4) % 360 <= 8), "{v:?} for {want:?}");
        near(ways(&w), &[0, 270]);
        // the nearer vein mined out: the other
        w.ore_left = Some(vec![9, 9, 9, 0, 9, 9, 9]);
        near(ways(&w), &[0, 90]);
        // almost mined out (2 of 100 left) is as good as mined out, a tenth left is not
        for (left, iron) in [(2, 90), (10, 270)] {
            w.ore_left = Some(vec![100, 100, 100, left, 100, 100, 100]);
            near(prospect(&w, 0, feet, 1280.0, "iron", &[], &[100; 7]).iter().map(|f| f.way.unwrap().0).collect(), &[0, iron]);
        }
    }

    /// Every element a body holds can be looked for, once, and a flint pick's list on Terra is short.
    #[test]
    fn every_ore_can_be_looked_for() {
        for k in MINERALS.kinds.iter().filter(|k| !k.gives.is_empty()) {
            assert_eq!(SOUGHT.iter().filter(|s| s.gives == k.gives).count(), 1, "data/prospecting.toml: {}", k.gives);
        }
        for s in SOUGHT.iter() {
            assert!(MINERALS.kinds.iter().any(|k| k.gives == s.gives), "{} forms nowhere", s.gives);
            assert!(s.from <= 48.0 && s.colour.iter().all(|c| (0.0..=1.0).contains(c)), "{}", s.gives);
        }
        let w = crate::world::World::new(256, 32, 1);
        let names = |r: f64| choices(&w.bodies[0], r, &[]).into_iter().map(|k| SOUGHT[k].name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(16.0), ["Copper", "Tin", "Iron", "Coal"]);
        let flint = &crate::items::ITEMS.get(crate::items::ITEMS.named("flint pick").unwrap()).unwrap().tool.as_ref().unwrap().seeks;
        assert_eq!(flint, &["copper gravel", "bog iron"], "the developer, 2026-12-26");
        assert!(flint.iter().all(|n| MINERALS.kinds.iter().any(|k| k.name == *n)), "data/items.toml: seeks names a kind of data/minerals.toml");
        assert_eq!(choices(&w.bodies[0], 16.0, flint).into_iter().map(|k| SOUGHT[k].name.as_str()).collect::<Vec<_>>(), ["Copper", "Iron"]);
        assert!(names(48.0).contains(&"Diamond") && !names(48.0).contains(&"Titanium"));
    }

    /// The developer, 2026-12-26: a flint pick finds bog iron and copper gravel alone. Malachite and a deep layer nearer by are not told, nor
    /// is tin; a tool that finds every ore tells them.
    #[test]
    fn a_tool_that_seeks_some_kinds_tells_no_others() {
        // (name, metres north, east and under the feet, half axis)
        let (w, feet) = struck(&[("copper cap", 40.0, 0.0, 0.0, 4.0), ("tin vein", 0.0, 60.0, 6.0, 4.0), ("copper gravel", 90.0, 0.0, 0.0, 4.0), ("bog iron", 0.0, -90.0, 0.0, 4.0), ("banded iron", 0.0, 30.0, 6.0, 4.0)]);
        let told = |want: &str, only: &[String]| prospect(&w, 0, feet, 1280.0, want, only, &[]).iter().map(|f| (f.ore.clone(), f.way.map_or(0, |v| v.1) > 70)).collect::<Vec<_>>();
        let flint = ["copper gravel".to_string(), "bog iron".to_string()];
        let mut both = told("", &flint);
        both.sort();
        assert_eq!(both, [("copper".to_string(), true), ("iron".to_string(), true)], "the far ones, for the near are of other kinds");
        assert_eq!(told("copper", &flint), [("copper".to_string(), true)]);
        assert_eq!(told("tin", &flint), []);
        assert!(told("", &[]).iter().any(|f| f.0 == "tin") && told("copper", &[])[0] == ("copper".to_string(), false));
    }

    /// Across a face's seam (ADR 0242): a lump just over the edge of the face stood on is found as near as it is.
    #[test]
    fn a_strike_hears_a_body_across_the_seam() {
        let mut w = crate::world::World::new(256, 32, 1);
        let b = &w.bodies[0];
        let n = b.n as i32;
        let (i, j) = (n - 1, n / 2);
        let z = b.layer_of(b.col_height(0, i, j)) as i32 - 30;
        let p = b.dir(0, i as f64 + 0.5, j as f64 + 0.5) * b.layer_r(z as f64);
        // 7 columns on, over the seam
        let q = b.dir(0, i as f64 + 7.5, j as f64 + 0.5) * b.layer_r(z as f64 + 0.5);
        let (bf, bi, bj) = b.locate(q);
        assert_ne!(bf, 0, "the lump lies on another face");
        let lead = MINERALS.kinds.iter().position(|k| k.name == "lead pocket").unwrap() as u16;
        let lump = OreBody { kind: lead, face: bf as u8, at: DVec3::new(bi, bj, z as f64 + 0.5), a: 2.0, b: 2.0, h: 2.0, angle: 0.0 };
        let far = (q - p).length();
        let want = bearing(p, q, 2).unwrap().sector as u16;
        w.body_mut(0).set_ores(vec![lump]);
        let found = prospect(&w, 0, p, 32.0, "", &[], &[]);
        let [Find { way: Some((deg, m)), down: 0, .. }] = found[..] else { panic!("{found:?}") };
        assert!((m as f64 - far).abs() <= 1.5, "{m} m told, {far:.1}");
        assert_eq!((deg * 8 + 180) / 360 % 8, want);
    }

    /// [draft] A kind added (fluorite, 2026-12-18) comes last, `appended`: older bodies, home and Luna, keep place and
    /// index; an old world gets the new bodies in unmined rock.
    #[test]
    fn an_appended_kind_moves_no_other_kinds_bodies() {
        // (each appended kind in turn, oil after fluorite: the file cut from its row on places every older body as it was)
        let text = include_str!("../../../data/minerals.toml").replace("\r\n", "\n");
        let w = crate::world::World::baked(1536, crate::bodies::moon_columns(1536), 7);
        for name in ["fluorite vein", "oil field"] {
            let row = text.find(&format!("[[kind]]\nname = \"{name}\"")).expect("the row");
            let without = Minerals::parse(&text[..row]).unwrap();
            let k = MINERALS.kinds.iter().position(|k| k.name == name).unwrap();
            assert_eq!((MINERALS.gossan, k), (without.gossan, without.kinds.len()), "the gossan's index kept, {name} after the older kinds");
            let mut added = 0;
            for b in &w.bodies[..2] {
                let seed = b.baked_seed().unwrap();
                let (all, old) = (place(b, seed), place_with(b, seed, &without));
                assert_eq!(&all[..old.len()], &old[..], "{}: every body older than {name} where it was", b.name);
                assert!(all[old.len()..].iter().all(|o| MINERALS.kinds[o.kind as usize].appended || o.kind as usize == MINERALS.gossan));
                added += all[old.len()..].iter().filter(|o| o.kind as usize == k).count();
            }
            assert!(added > 0, "{name} placed");
        }
    }

    /// [draft] Every world gets its fluorite (the smelter's cryolite needs it) and the other kinds the ages need, on a few seeds of a
    /// small planet: no one is stuck for an ore (`technoape-server report=1` gives the standard planet's distances; ore-budget.md).
    #[test]
    fn every_world_gets_its_fluorite() {
        // and every other kind the ages need up to the chips, on a planet a sixteenth of the 4 km one's area
        let need = [("fluorite vein", 2), ("tin vein", 1), ("bog iron", 1), ("coal seam", 1), ("bauxite", 1), ("lead pocket", 1), ("gold vein", 1)];
        for seed in [1, 2, 7] {
            let w = crate::world::World::baked(1536, crate::bodies::moon_columns(1536), seed);
            for (name, least) in need {
                let k = MINERALS.kinds.iter().position(|k| k.name == name).unwrap();
                let n = w.bodies[0].ores.iter().filter(|o| o.kind as usize == k).count();
                assert!(n >= least, "seed {seed}: {n} of {name}");
            }
        }
    }

    /// [draft] Developer, 2026-12-18: every ore is random; only copper keeps a ring (and since 2026-12-24 the first tin, bog iron and
    /// lead of a new world, and since 2026-12-25 malachite). With the spawn moved onto a coal seam, ringless kinds place the same bodies and caves are the same: no keep-out.
    #[test]
    fn only_the_rings_kinds_follow_the_spawn() {
        let mut w = crate::world::World::baked(1536, crate::bodies::moon_columns(1536), 7);
        let seed = w.bodies[0].baked_seed().unwrap();
        let ringless = |v: Vec<OreBody>| -> Vec<OreBody> { v.into_iter().filter(|o| o.kind as usize != MINERALS.gossan && MINERALS.kinds[o.kind as usize].near.is_none()).collect() };
        let before = ringless(place(&w.bodies[0], seed));
        let coal = MINERALS.kinds.iter().position(|k| k.name == "coal seam").unwrap() as u16;
        let o = *before.iter().find(|o| o.kind == coal).expect("a coal seam");
        let to = w.bodies[0].dir(o.face as usize, o.at.x, o.at.y);
        w.body_mut(0).spawn = to;
        let after = ringless(place(&w.bodies[0], seed));
        assert_eq!(before, after, "the spawn moved onto a coal seam moved no ringless body");
        let caves = crate::caves::make(&w.bodies[0], seed);
        w.body_mut(0).spawn = -to;
        assert_eq!(crate::caves::make(&w.bodies[0], seed), caves, "the caves with the spawn moved");
        let names: Vec<&str> = MINERALS.kinds.iter().filter(|k| k.near.is_some()).map(|k| k.name.as_str()).collect();
        assert_eq!(names, ["copper gravel", "copper cap", "deep copper", "tin vein", "bog iron", "lead pocket"], "the kinds with a ring");
    }

    /// The developer, 2026-12-24 ("iron, tin and lead closer to the start in new worlds"): a new world has its first of each within a
    /// short walk (lead where its rock allows), nearer than a world of the generation before, whose ores stay where they were.
    #[test]
    fn a_new_worlds_first_iron_tin_and_lead_lie_close() {
        let mut w = crate::world::World::baked(1536, crate::bodies::moon_columns(1536), 7);
        let seed = w.bodies[0].baked_seed().unwrap();
        let nearest = |b: &Body, ores: &[OreBody], name: &str| {
            let k = MINERALS.kinds.iter().position(|k| k.name == name).unwrap();
            ores.iter().filter(|o| o.kind as usize == k).map(|o| b.radius * b.dir(o.face as usize, o.at.x, o.at.y).angle_between(b.spawn)).fold(f64::MAX, f64::min)
        };
        w.body_mut(0).gen = crate::world::CLOSE_ORES;
        let new = place(&w.bodies[0], seed);
        w.body_mut(0).gen = crate::world::CLOSE_ORES - 1;
        let old = place(&w.bodies[0], seed);
        let text = include_str!("../../../data/minerals.toml").replace("\r\n", "\n");
        let ringless: String = text.lines().map(|l| if l.starts_with("near_since") { String::new() } else { format!("{l}\n") }).collect();
        let ringless = Minerals::parse(&ringless.replace("near = [150.0, 500.0]\n", "").replace("near = [200.0, 700.0]\n", "")).unwrap();
        assert_eq!(old, place_with(&w.bodies[0], seed, &ringless), "an older world's ores are as without the rings");
        let b = &w.bodies[0];
        for (name, most) in [("tin vein", 560.0), ("bog iron", 560.0), ("lead pocket", 1500.0)] {
            let (o, n) = (nearest(b, &old, name), nearest(b, &new, name));
            eprintln!("{name}: {o:.0} m, now {n:.0} m");
            assert!(n <= most, "{name} at {n:.0} m, before {o:.0}");
        }
    }

    /// The developer, 2026-12-25 ("the first good copper closer" in new worlds): the first malachite of a new world lies in its ring, and a world of
    /// the generation before keeps every ore where it was.
    #[test]
    fn a_new_worlds_first_malachite_lies_close() {
        let mut w = crate::world::World::baked(1536, crate::bodies::moon_columns(1536), 7);
        let seed = w.bodies[0].baked_seed().unwrap();
        let k = MINERALS.kinds.iter().position(|k| k.name == "copper cap").unwrap();
        let nearest = |b: &Body, ores: &[OreBody]| ores.iter().filter(|o| o.kind as usize == k).map(|o| b.radius * b.dir(o.face as usize, o.at.x, o.at.y).angle_between(b.spawn)).fold(f64::MAX, f64::min);
        let new = nearest(&w.bodies[0], &place(&w.bodies[0], seed));
        assert!(new <= 510.0, "malachite at {new:.0} m");
        w.body_mut(0).gen = crate::world::KIND_START - 1;
        let old = place(&w.bodies[0], seed);
        let text = include_str!("../../../data/minerals.toml").replace("\r\n", "\n");
        let ringless = Minerals::parse(&text.replace("near = [150.0, 500.0]\nnear_since = 42\n", "")).unwrap();
        assert!(ringless.kinds[k].near.is_none());
        assert_eq!(old, place_with(&w.bodies[0], seed, &ringless), "an older world's ores are as without the ring");
    }
}
