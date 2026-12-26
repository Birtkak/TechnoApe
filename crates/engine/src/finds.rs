//! Rare finds ([draft]; the developer, 2026-12-26, chose "trips worth taking"): what turns up near a player for a while (`data/finds.toml`). A meteorite
//! with a heart of star iron, a hollow full of crystals that has opened, a rich vein a slide laid bare. Here is what each is made of, cell by cell, from the
//! ground as it lies; when one comes, who is told, and how it goes again is `server::finds`.
use crate::blocks::{AIR, BLOCKS};
use crate::liquid::Ground;
use crate::same::Same;
use crate::world::{Block, World};
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub first: f64,
    pub apart: [f64; 2],
    pub lasts: f64,
    pub near_m: f64,
    pub far_m: [f64; 2],
    pub after: String,
    pub newest: usize,
    pub vein: Vec<Vein>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Vein {
    pub ore: String,
    pub after: String,
}

impl Params {
    pub fn parse(text: &str) -> Result<Params, String> {
        let p: Params = toml::from_str(text).map_err(|e| format!("data/finds.toml: {e}"))?;
        let span = |r: [f64; 2]| r[0] > 0.0 && r[0] <= r[1] && r[1].is_finite();
        if !span(p.apart) || !span(p.far_m) || !(p.first > 0.0 && p.first.is_finite()) || !(5.0..=240.0).contains(&p.lasts) || !(20.0..p.far_m[0]).contains(&p.near_m) {
            return Err("data/finds.toml: first over 0, apart and far_m the least and the most, lasts 5 to 240, near_m 20 to under far_m".into());
        }
        let page = |n: &str| crate::journal::JOURNAL.index(n).is_some();
        if !page(&p.after) || p.newest == 0 || p.vein.is_empty() {
            return Err("data/finds.toml: after is a page of the journal, newest 1 or more, and there are veins".into());
        }
        for v in &p.vein {
            if !BLOCKS.placeable().any(|d| d.name == v.ore && d.solid && !d.falls) || !page(&v.after) {
                return Err(format!("data/finds.toml: '{}': a block that stands by itself, after a page of the journal", v.ore));
            }
        }
        Ok(p)
    }
}

pub static FINDS: LazyLock<Params> = LazyLock::new(|| Params::parse(include_str!("../../../data/finds.toml")).unwrap_or_else(|e| panic!("{e}")));

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Meteorite,
    Hollow,
    Vein,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Meteorite, Kind::Hollow, Kind::Vein];
    /// What its mark is called.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Meteorite => "Fresh meteorite",
            Kind::Hollow => "Crystal hollow",
            Kind::Vein => "Rich vein",
        }
    }
    /// What lies there, for its card on the map.
    pub fn holds(self) -> &'static str {
        match self {
            Kind::Meteorite => "Star iron lies in its crater",
            Kind::Hollow => "Diamonds and glowing crystals",
            Kind::Vein => "Ore lies open in a trench",
        }
    }
}

/// A find as the clients are told of it: where its mark stands, and how many s it still lies there.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Told {
    pub kind: Kind,
    pub at: Block,
    pub left: u32,
}

/// What a find is made of: each cell with what is put there, and the cells of what one comes for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub cells: Vec<(Block, u16)>,
    pub prize: Vec<Block>,
    /// Where its mark stands, if not over its middle.
    pub mark: Option<Block>,
}

/// A number in [0, 1) from `seed` and `k`.
pub fn share(seed: u64, k: u64) -> f64 {
    let mut h = seed ^ k.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for m in [0xbf58_476d_1ce4_e5b9u64, 0x94d0_49bb_1331_11eb] {
        h = (h ^ (h >> 30)).wrapping_mul(m);
    }
    ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

fn cell_share(seed: u64, p: IVec3) -> f64 {
    share(seed, (p.x as u64 & 0xffff) | (p.y as u64 & 0xffff) << 16 | (p.z as u64 & 0xffff) << 32)
}

/// The ground round a place, looked at once a column: `at` is the first free cell over the middle one.
struct Land<'a> {
    w: &'a World,
    at: Block,
    /// Rows run this way: a quarter turn each.
    turn: u8,
    tops: BTreeMap<(i32, i32), i32>,
    rock: u16,
}

impl<'a> Land<'a> {
    /// Why not, where a column `x` in `xs` and `y` in `ys` cells off is no open, dry ground within `steps` layers of the middle's, as the world made it: a
    /// pond, a cliff, a face's edge, or, from column `open` on, a tree.
    fn new(w: &'a World, at: Block, turn: u8, xs: std::ops::RangeInclusive<i32>, ys: std::ops::RangeInclusive<i32>, steps: i32, deep: i32, open: i32) -> Result<Land<'a>, &'static str> {
        let mut l = Land { w, at, turn, tops: BTreeMap::new(), rock: AIR };
        let b = &w.bodies[at.body as usize];
        // (the middle and the corners first: most places fail there)
        let corners = [(0, 0), (*xs.start(), *ys.start()), (*xs.start(), *ys.end()), (*xs.end(), *ys.start()), (*xs.end(), *ys.end())];
        for (x, y) in corners.into_iter().chain(xs.clone().flat_map(|x| ys.clone().map(move |y| (x, y)))) {
            if l.tops.contains_key(&(x, y)) {
                continue;
            }
            let c = l.cell(x, y, 0);
            if c.pos.x < 1 || c.pos.y < 1 || c.pos.x + 1 >= b.n || c.pos.y + 1 >= b.n || c.pos.z - deep < 8 {
                return Err("an edge");
            }
            let d = b.dir(c.face as usize, c.pos.x as f64 + 0.5, c.pos.y as f64 + 0.5);
            let mut top = w.block_at(b.centre + d * (b.height(d) + 0.1));
            if (top.face, top.pos.x, top.pos.y) != (c.face, c.pos.x, c.pos.y) {
                return Err("an edge");
            }
            let block = |z: i32| w.block(Block { pos: IVec3::new(top.pos.x, top.pos.y, z), ..top });
            let z = (top.pos.z - 2..=top.pos.z + 2).find(|&z| block(z) == AIR && BLOCKS.solid(block(z - 1))).ok_or("no ground")?;
            if (z - at.pos.z).abs() > steps {
                return Err("steep");
            }
            if x >= open && (1..5).any(|o| block(z + o) != AIR) {
                return Err("a tree");
            }
            top.pos.z = z;
            let p = w.block_centre(top);
            if w.fluid_surface(p).is_some() || w.fluid_surface(p - d).is_some() {
                return Err("wet");
            }
            // (nor where ground water would fill it)
            if w.ground().aquifer(World::col(top)).is_some_and(|a| a.table > (at.pos.z - deep - 1) as f64) {
                return Err("ground water");
            }
            l.tops.insert((x, y), z);
        }
        // the rock its walls are made of where the ground there would run in
        let own = |z: i32| w.block(l.cell(0, 0, z));
        let stands = |m: u16| BLOCKS.solid(m) && BLOCKS.get(m).is_some_and(|d| !d.falls && d.tool.as_deref() == Some("pick") && d.grade <= 2);
        l.rock = (1..=deep + 8).map(|k| own(-k)).find(|&m| stands(m)).unwrap_or_else(|| BLOCKS.id("basalt"));
        Ok(l)
    }
    fn cell(&self, x: i32, y: i32, z: i32) -> Block {
        let (x, y) = match self.turn & 3 {
            0 => (x, y),
            1 => (-y, x),
            2 => (-x, -y),
            _ => (y, -x),
        };
        Block { pos: self.at.pos + IVec3::new(x, y, z), ..self.at }
    }
    /// The first free layer over column (x, y), from the middle's.
    fn top(&self, x: i32, y: i32) -> Option<i32> {
        self.tops.get(&(x, y)).map(|z| z - self.at.pos.z)
    }
    fn block(&self, p: IVec3) -> u16 {
        self.w.block(self.cell(p.x, p.y, p.z))
    }
    /// `put` as a shape, and whatever would run into what is dug (sand, gravel) made rock.
    fn shape(&self, mut put: BTreeMap<[i32; 3], u16>, prize: Vec<IVec3>) -> Shape {
        let dug: Vec<IVec3> = put.iter().filter(|c| !BLOCKS.solid(*c.1)).map(|c| IVec3::from_array(*c.0)).collect();
        for p in dug {
            for o in [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y, IVec3::Z, -IVec3::Z] {
                let q = p + o;
                if !put.contains_key(&q.to_array()) && BLOCKS.get(self.block(q)).is_some_and(|d| d.falls) {
                    put.insert(q.to_array(), self.rock);
                }
            }
        }
        // (from below up, so nothing hangs for a moment)
        let mut cells: Vec<([i32; 3], u16)> = put.into_iter().collect();
        cells.sort_by_key(|c| (c.0[2], c.0[0], c.0[1]));
        let at = |p: IVec3| self.cell(p.x, p.y, p.z);
        Shape { cells: cells.into_iter().map(|(p, m)| (at(IVec3::from_array(p)), m)).collect(), prize: prize.into_iter().map(at).collect(), mark: None }
    }
}

/// How many cells below the ground the floor of a hollow lies.
const HOLLOW_DEEP: i32 = 12;
/// How far the ground over it may lie from its middle's, up or down, and from which column on the way down may come out: no tree stands there.
const HOLLOW_STEPS: i32 = 6;
const HOLLOW_OPEN: i32 = 9;
/// Half a hollow's length and width, cells; it is as high as it is wide from its middle.
const HOLLOW: [f64; 2] = [6.0, 4.5];

/// What its walls hold: the blocks of diamond one comes for, and those that give light.
const DIAMONDS: usize = 6;
const LAMPS: usize = 5;

/// A trench a slide left in the ground at `at` (its middle's first free cell), its floor two layers of `ore`; None where the ground does not suit.
pub fn vein(w: &World, at: Block, turn: u8, ore: u16) -> Option<Shape> {
    let (a, b) = (7, 3);
    let l = Land::new(w, at, turn, -a - 1..=a + 1, -b - 1..=b + 1, 3, 6, i32::MIN).ok()?;
    let (mut put, mut prize) = (BTreeMap::new(), Vec::new());
    for x in -a..=a {
        for y in -b..=b {
            let q = (x as f64 / (a as f64 + 0.5)).powi_same(2) + (y as f64 / (b as f64 + 0.5)).powi_same(2);
            if q >= 1.0 {
                continue;
            }
            let (top, deep) = (l.top(x, y)?, (3.0 * (1.0 - q)).ceil() as i32);
            for z in top - deep..top {
                put.insert([x, y, z], AIR);
            }
            for z in top - deep - 2..top - deep {
                put.insert([x, y, z], ore);
                prize.push(IVec3::new(x, y, z));
            }
        }
    }
    Some(l.shape(put, prize))
}

/// A hollow full of crystals under the ground at `at`, and the way down into it that has opened, a step a cell; None where the ground does not suit.
pub fn hollow(w: &World, at: Block, turn: u8, seed: u64) -> Option<Shape> {
    let [long, wide] = HOLLOW;
    let floor = -HOLLOW_DEEP;
    let end = long as i32 + HOLLOW_DEEP + 5;
    // (over the chamber only that there is ground enough: a tree there keeps its roots)
    let side = wide as i32 + 2;
    Land::new(w, at, turn, -(long as i32) - 1..=long as i32 + 1, -side..=side, HOLLOW_STEPS, HOLLOW_DEEP + 3, i32::MAX).ok().filter(|l| l.tops.values().all(|z| z - at.pos.z >= -3))?;
    let l = Land::new(w, at, turn, 0..=end, -2..=2, HOLLOW_STEPS, HOLLOW_DEEP + 3, HOLLOW_OPEN).ok()?;
    let mut put: BTreeMap<[i32; 3], u16> = BTreeMap::new();
    let q = |x: i32, y: i32, z: i32| ((x as f64 / long).powi_same(2) + (y as f64 / wide).powi_same(2) + ((z - floor) as f64 / wide).powi_same(2)).sqrt();
    let inside = |x: i32, y: i32, z: i32| z >= floor && q(x, y, z) < 1.0;
    let (rx, ry) = (long as i32 + 1, wide as i32 + 1);
    let (glow, plain) = (BLOCKS.id("glowing amethyst"), BLOCKS.id("amethyst"));
    let grown = [BLOCKS.id("amethyst crystals"), BLOCKS.id("quartz crystals")];
    // the chamber, its walls a third of crystal
    let (mut walls, mut grounds) = (Vec::new(), Vec::new());
    for x in -rx..=rx {
        for y in -ry..=ry {
            for z in floor - 1..=floor + ry {
                let p = IVec3::new(x, y, z);
                if inside(x, y, z) {
                    put.insert(p.to_array(), AIR);
                    if z == floor {
                        grounds.push(p);
                    }
                } else if [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y, IVec3::Z, -IVec3::Z].iter().any(|o| inside(x + o.x, y + o.y, z + o.z)) {
                    let m = if cell_share(seed, p) < 0.33 { plain } else { l.rock };
                    put.insert(p.to_array(), m);
                    // (what can be reached from the floor, and is not in the way in)
                    if (floor..floor + 3).contains(&z) && x < 2 {
                        walls.push(p);
                    }
                }
            }
        }
    }
    for p in grounds.iter().filter(|p| p.x.abs() + p.y.abs() > 1 && p.x < 3) {
        let u = cell_share(seed ^ 0x6772_6f77, *p);
        if u < 0.4 {
            put.insert(p.to_array(), grown[(u < 0.12) as usize]);
        }
    }
    // the way down: three wide, three high
    for x in 0..=end {
        let z0 = floor + (x - long as i32 + 1).max(0);
        for y in -1..=1 {
            let top = l.top(x, y)?;
            for z in z0..(z0 + 3).min(top.max(z0)) {
                let e = put.entry([x, y, z]).or_insert(AIR);
                if BLOCKS.solid(*e) {
                    *e = AIR;
                }
            }
            // (no thin lid of ground left over it)
            if z0 < top && top - (z0 + 3) < 2 {
                (z0..top).for_each(|z| _ = put.insert([x, y, z], AIR));
            }
        }
    }
    // it has to come out in the open
    if l.top(end, 0)? > floor + end - long as i32 + 1 {
        return None;
    }
    walls.retain(|p| put.get(&p.to_array()).is_some_and(|m| BLOCKS.solid(*m)));
    walls.sort_by(|a, b| cell_share(!seed, *a).total_cmp(&cell_share(!seed, *b)));
    // (few lamps: more of them together burn the whole hall white)
    let lamps = walls.split_off(walls.len().min(DIAMONDS));
    lamps.iter().take(LAMPS).for_each(|p| _ = put.insert(p.to_array(), glow));
    walls.iter().for_each(|p| _ = put.insert(p.to_array(), BLOCKS.id("diamond")));
    // (its mark stands at the mouth of the way down, not over the grass of its roof)
    let step = |x: i32| floor + x - long as i32 + 1;
    let mouth = (long as i32..=end).find(|&x| l.top(x, 0).is_some_and(|t| step(x) >= t - 1))?;
    let mark = Some(l.cell(mouth, 0, l.top(mouth, 0)?));
    Some(Shape { mark, ..l.shape(put, walls) })
}

/// Five blocks of star iron on the floor of the crater round `hit`: the lowest free cells near its middle.
pub fn heart(w: &World, hit: Block) -> Shape {
    let b = &w.bodies[hit.body as usize];
    let mut free: Vec<Block> = Vec::new();
    for (x, y) in (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y))) {
        let mut c = Block { pos: hit.pos + IVec3::new(x, y, 8), ..hit };
        if c.pos.x < 0 || c.pos.y < 0 || c.pos.x >= b.n || c.pos.y >= b.n || w.block(c) != AIR {
            continue;
        }
        while c.pos.z > hit.pos.z - 16 && !BLOCKS.solid(w.block(Block { pos: c.pos - IVec3::Z, ..c })) {
            c.pos.z -= 1;
        }
        free.push(c);
    }
    let from = |c: &Block| (c.pos - hit.pos).truncate().length_squared();
    free.sort_by_key(|c| (c.pos.z, from(c), c.pos.x, c.pos.y));
    free.truncate(5);
    let m = BLOCKS.id("star iron");
    Shape { cells: free.iter().map(|c| (*c, m)).collect(), prize: free, mark: None }
}

/// The ores of a world other than the home that a trench can hold: what lies in its own ground and stands by itself.
pub fn ores(w: &World, body: usize) -> Vec<u16> {
    let b = &w.bodies[body];
    let mut v: Vec<u16> = b.ores.iter().map(|o| b.ore_of(o)).filter(|&m| BLOCKS.solid(m) && BLOCKS.get(m).is_some_and(|d| !d.falls && d.tool.as_deref() == Some("pick") && d.grade <= 3)).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Which way, of a place near a walker at `feet` on `body`: `far` m off and `way` radians east of north.
pub fn toward(w: &World, body: usize, feet: DVec3, far: f64, way: f64) -> DVec3 {
    let b = &w.bodies[body];
    let up = (feet - b.centre).normalize();
    let (north, east) = crate::meteorites::north_east(up);
    let (sin, cos) = way.sin_cos_same();
    let (s, c) = (far / b.radius).sin_cos_same();
    (up * c + (north * cos + east * sin) * s).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads_and_refuses_nonsense() {
        let text = include_str!("../../../data/finds.toml");
        assert!(Params::parse(text).is_ok());
        for (a, b) in [("ore = \"malachite\"", "ore = \"water\""), ("ore = \"malachite\"", "ore = \"sand\""), ("lasts = 25.0", "lasts = 1.0"), ("after = \"tin\"", "after = \"tinn\""), ("near_m = 48.0", "near_m = 500.0"), ("apart = [22.0, 38.0]", "apart = [38.0, 22.0]")] {
            assert!(text.contains(a) && Params::parse(&text.replacen(a, b, 1)).is_err(), "{b}");
        }
    }

    /// How many places on land suit each find, and why the others do not: `N=1536 SEED=5 cargo test -p engine --lib places_that_suit -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn places_that_suit() {
        let env = |k: &str, d: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        let (n, seed) = (env("N", 1536), env("SEED", 5));
        let w = World::baked_lazy(n, crate::bodies::moon_columns(n), seed, 1.0, crate::world::GENERATION, true);
        let mut why: BTreeMap<(&str, &str), u32> = BTreeMap::new();
        let mut spent = std::time::Duration::ZERO;
        for k in 0..2000 {
            let (z, a) = (2.0 * share(1, k) - 1.0, std::f64::consts::TAU * share(2, k));
            let r = (1.0 - z * z).sqrt();
            let at = w.air_over_ground(0, DVec3::new(r * a.cos(), r * a.sin(), z));
            if w.fluid_surface(w.block_centre(at)).is_some() {
                continue;
            }
            let t = std::time::Instant::now();
            let turn = (k % 4) as u8;
            *why.entry(("vein", Land::new(&w, at, turn, -8..=8, -4..=4, 3, 6, i32::MIN).err().unwrap_or("suits"))).or_default() += 1;
            *why.entry(("way down", Land::new(&w, at, turn, 0..=23, -2..=2, HOLLOW_STEPS, 15, HOLLOW_OPEN).err().unwrap_or("suits"))).or_default() += 1;
            *why.entry(("hollow", if hollow(&w, at, turn, k).is_some() { "made" } else { "not made" })).or_default() += 1;
            spent += t.elapsed();
        }
        println!("{why:#?} in {spent:?}");
    }
}
