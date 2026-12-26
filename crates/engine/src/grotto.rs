//! What grows in caves: dripstone, crystals and glowing fungus, a pure function of the seed and the cave, as clutter is of
//! the ground (`clutter`, ADR 0082). The rows are `data/clutter.toml`'s with a `cave` table; nothing is stored but what was
//! taken, so every world shows them, old ones too, and the server steps nothing. Drawn as still models in the chunk's mesh.
use crate::clutter::{Row, Thing, CLUTTER};
use crate::fluids::WATER;
use crate::liquid::U;
use crate::same::Same;
use crate::world::{mix, unit, Block, Body, Key, World, CS, P};
use glam::{DVec3, IVec3};
use serde::Deserialize;
use std::sync::LazyLock;

/// Where in a cave a row stands.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum At {
    Floor,
    Roof,
    Wall,
}

/// How a row spreads.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// By the column where water comes through the rock, in bands (`seepage`): the roof's drips, and on the floor under one.
    Drip,
    /// In a footprint's one pocket (`spots`), a ball of `POCKET_R`.
    Pocket,
    /// In a footprint's one patch of growth, `PATCH_R` round its heart.
    Patch,
    /// At the middle of a patch: it gives the patch's light.
    Heart,
}

/// A row's `cave` table (`data/clutter.toml`).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Cave {
    pub at: At,
    pub way: Way,
    /// The share of the cells it may stand in, 0..1: of the seeping roof, of the floor under a drip, of a pocket's or patch's middle.
    pub share: f32,
    /// Its cells: 2 hangs (or stands) into the next one.
    #[serde(default = "one")]
    pub tall: i32,
    /// Metres under the ground at least.
    #[serde(default)]
    pub deep: f64,
    /// It grows under water, and only there; the other rows only where it is dry.
    #[serde(default)]
    pub wet: bool,
    /// Metres under the level of the sea beneath its body's ice (`Body::sea_under`) at least: only for a `wet` one.
    #[serde(default)]
    pub under: f64,
    /// Part of the rock: no hand takes it, only digging out what it stands on (a hot vent).
    #[serde(default)]
    pub rooted: bool,
    /// The bodies it is found on, names of data/bodies.toml; all when left out.
    #[serde(default)]
    pub bodies: Vec<String>,
    /// The light a heart gives, as a block's `light`.
    #[serde(default)]
    pub light: [f32; 3],
    /// The model it is drawn with, one drawn standing: turned to hang from a roof or stand out of a wall. Its own name's,
    /// as drawn, when left out.
    #[serde(default)]
    pub model: Option<String>,
}

fn one() -> i32 {
    1
}

impl Cave {
    /// The faces of a model drawn standing (`model`), (corner, u and v edges) in the cell's metres, turned to where the row
    /// grows: the roof's hang from the cell's top, the wall's stand out of its +x side (`thing` turns that to the wall).
    pub fn turned(&self, faces: Vec<([glam::Vec3; 3], [u32; 4])>) -> Vec<([glam::Vec3; 3], [u32; 4])> {
        let turn: fn(glam::Vec3) -> glam::Vec3 = match self.at {
            _ if self.model.is_none() => return faces,
            At::Floor => return faces,
            At::Roof => |v| glam::Vec3::new(v.x, -v.y, -v.z),
            At::Wall => |v| glam::Vec3::new(-v.y, v.x, v.z),
        };
        let mid = glam::Vec3::splat(0.5);
        faces.into_iter().map(|([o, u, v], r)| ([turn(o - mid) + mid, turn(u), turn(v)], r)).collect()
    }
    /// What is wrong with it, if anything is.
    pub fn check(&self) -> Result<(), String> {
        if !(0.0..=1.0).contains(&self.share) || !(1..=2).contains(&self.tall) || !(0.0..=200.0).contains(&self.deep) {
            return Err("a cave row's share is 0 to 1, tall 1 or 2 cells, deep 0 to 200 m".into());
        }
        if self.way == Way::Drip && self.at == At::Wall || self.way == Way::Heart && self.at != At::Floor {
            return Err("a drip hangs from the roof or stands under one, a heart stands on the floor".into());
        }
        if self.under != 0.0 && !(self.wet && (0.0..=200.0).contains(&self.under)) {
            return Err("`under` is a wet row's, 0 to 200 m".into());
        }
        if (self.way == Way::Heart) != (self.light != [0.0; 3]) || self.light.iter().any(|c| !(0.0..=1.0).contains(c)) {
            return Err("a heart, and only a heart, gives light, 0 to 1".into());
        }
        if let Some(b) = self.bodies.iter().find(|n| !crate::bodies::BODIES.iter().any(|b| &&b.name == n)) {
            return Err(format!("no body '{b}'"));
        }
        Ok(())
    }
}

/// The rows that grow in caves, by their place in `CLUTTER`.
static ROWS: LazyLock<Vec<(usize, &'static Row, &'static Cave)>> = LazyLock::new(|| CLUTTER.iter().enumerate().filter_map(|(k, r)| Some((k, r, r.cave.as_ref()?))).collect());

/// A pocket's radius and a patch's, metres.
const POCKET_R: f64 = 3.3;
const PATCH_R: f64 = 3.9;
/// The share of footprints (32 x 32 columns) with a cave that hold a pocket and a patch, and the cave's columns there at least.
const SPOT_SHARE: [f32; 2] = [0.45, 0.6];
const SPOT_COLS: usize = 24;
/// A pocket and a patch lie this deep at least, metres: past a mouth's daylight.
const SPOT_DEEP: f64 = 7.0;
/// The columns a footprint's spot is looked for in, by their hashes.
const SPOT_TRIES: usize = 6;
/// How wide a band of seeping rock is, columns.
const SEEP: i32 = 7;

/// A footprint's pocket and patch, each a cell of the cave (a patch's on its floor): `Body::grotto_spots`.
pub type Spots = [Option<IVec3>; 2];

/// Something grown in a cave: its cell, the cell of rock it stands on, and what it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grown {
    pub at: IVec3,
    pub on: IVec3,
    pub th: Thing,
}

impl Grown {
    fn cave(&self) -> &'static Cave {
        CLUTTER[self.th.row].cave.as_ref().expect("a cave's row")
    }
    /// The cells an edit in which takes it away: its own, its rock's, and the next one it reaches into.
    pub fn cells(&self) -> impl Iterator<Item = IVec3> {
        let c = self.cave();
        let next = if c.at == At::Roof { self.at - IVec3::Z } else { self.at + IVec3::Z };
        [Some(self.at), Some(self.on), (c.tall > 1).then_some(next)].into_iter().flatten()
    }
}

fn hash(seed: u64, face: u8, p: IVec3) -> u64 {
    mix(mix(seed ^ 0x6770_7474_6f00 ^ (face as u64) << 58 ^ (p.x as u32 as u64) << 29 ^ p.y as u32 as u64) ^ (p.z as u32 as u64) << 7)
}

/// How much water comes through the rock over column (i, j), 0..1: bands some `SEEP` columns wide with dry rock between.
fn seepage(seed: u64, face: u8, i: i32, j: i32) -> f32 {
    let at = |a: i32, b: i32| unit(hash(seed ^ 0x5eeb, face, IVec3::new(a, b, 0)));
    let (a, b) = (i.div_euclid(SEEP), j.div_euclid(SEEP));
    let s = |v: i32| {
        let t = (v.rem_euclid(SEEP) as f32 + 0.5) / SEEP as f32;
        t * t * (3.0 - 2.0 * t)
    };
    let (u, v) = (s(i), s(j));
    let n = (at(a, b) * (1.0 - u) + at(a + 1, b) * u) * (1.0 - v) + (at(a, b + 1) * (1.0 - u) + at(a + 1, b + 1) * u) * v;
    ((n - 0.35) / 0.4).clamp(0.0, 1.0)
}

/// A thing of row `row` by hash `h`; against the wall on side (di, dj) turned to stand out of it, in its cell's middle
/// (the bits `Thing::shape` reads).
fn thing(row: usize, h: u64, wall: Option<(i32, i32)>) -> Thing {
    let Some(side) = wall else { return Thing { row, h } };
    let quarter = match side {
        (1, 0) => 0,
        (0, -1) => 1,
        (-1, 0) => 2,
        _ => 3,
    };
    Thing { row, h: h & !(0xfff << 24) | (quarter * 4) << 24 | 7 << 28 | 8 << 32 }
}

/// The first of the rows `ask` lets through on rock `on`, each at its share times `k`, by roll `h`.
fn choose(body: &Body, h: u64, k: f32, deep: f64, on: impl FnOnce() -> u16, ask: impl Fn(&Cave) -> bool) -> Option<(usize, &'static Cave)> {
    let fits = |c: &Cave| ask(c) && deep >= c.deep && (c.bodies.is_empty() || c.bodies.contains(&body.name));
    // (the roll first: the rock is the dear part)
    let mut u = unit(h);
    let most: f32 = ROWS.iter().filter(|r| fits(r.2)).map(|r| r.2.share * k).sum();
    if u >= most {
        return None;
    }
    let on = on();
    if !crate::blocks::BLOCKS.solid(on) {
        return None;
    }
    ROWS.iter().filter(|r| fits(r.2) && (r.1.on.is_empty() || r.1.on.contains(&on))).find(|r| {
        u -= r.2.share * k;
        u < 0.0
    }).map(|r| (r.0, r.2))
}

impl Body {
    /// Footprint (x, y) of `face`'s spots, kept (`HeightCache::grottos`; dropped with the plants).
    fn grotto_spots(&self, seed: u64, face: u8, x: i32, y: i32) -> Spots {
        self.kept_spots((face, x, y), || {
            let cols = self.cave_columns(face, x, y);
            let mut out = [None; 2];
            for (k, out) in out.iter_mut().enumerate() {
                let r = hash(seed ^ (0x90_c4e7 + k as u64), face, IVec3::new(x, y, 0));
                if cols.len() < SPOT_COLS || unit(r) >= SPOT_SHARE[k] {
                    continue;
                }
                // (clear of the footprint's rim, so that nothing of a spot lies in the next one)
                let rim = 4..=CS - 5;
                let mut on: Vec<(u64, IVec3)> = cols.iter().filter(|c| rim.contains(&(c.x - x * CS)) && rim.contains(&(c.y - y * CS))).map(|&c| (mix(r ^ hash(seed, face, c)), c)).collect();
                on.sort_unstable_by_key(|c| c.0);
                *out = on.into_iter().take(SPOT_TRIES).find_map(|(h, c)| {
                    let spans = self.col_caves(face, c.x, c.y);
                    let (lo, hi) = spans[(h >> 8) as usize % spans.len()];
                    // (no patch in a lake: its heart would drown and the banks glow without their lamp)
                    if hi - lo < 2 || k == 1 && self.pool(face, c.x, c.y).is_some() {
                        return None;
                    }
                    // a pocket on the floor, up a wall or in the roof; a patch on the floor
                    let z = if k == 1 || unit(mix(h)) < 0.4 { lo } else { lo + (mix(h ^ 3) % (hi - lo) as u64) as i32 };
                    let ground = self.col_height(face, c.x, c.y);
                    (hi < self.first_air(ground) && ground - self.layer_r(z as f64) >= SPOT_DEEP).then_some(IVec3::new(c.x, c.y, z))
                });
            }
            out
        })
    }

    /// What grows in the caves of column (i, j) of `face`, as generated; nothing in a hollow open to the sky, in a volcano's
    /// and under water only what grows there (`Cave::wet`).
    pub fn grown(&self, face: u8, i: i32, j: i32) -> Vec<Grown> {
        let mut out = Vec::new();
        let (caves, Some(seed)) = (self.col_caves(face, i, j), self.baked_seed()) else { return out };
        if caves.is_empty() || !self.lava_col(face, i, j).is_empty() {
            return out;
        }
        let ground = self.col_height(face, i, j);
        let top = self.first_air(ground);
        let water = self.ground_water_col(face, i, j);
        let wet = |z: i32| water.iter().any(|w| w.3 == WATER && (w.0..w.1).contains(&(z as i64 * U)));
        let spots = self.grotto_spots(seed, face, i.div_euclid(CS), j.div_euclid(CS));
        let seep = seepage(seed, face, i, j);
        let sea = self.sea_under();
        let suits = |c: &Cave, z: i32| c.wet == wet(z) && (c.under == 0.0 || sea.is_some_and(|s| s - self.layer_r(z as f64) >= c.under));
        let far = |s: IVec3, z: i32| (s - IVec3::new(i, j, z)).as_dvec3().length();
        for &(lo, hi) in caves.iter() {
            if hi >= top || lo < 1 {
                continue;
            }
            let cell = |z: i32| IVec3::new(i, j, z);
            let deep = |z: i32| ground - self.layer_r(z as f64 + 0.5);
            let rock = |p: IVec3| self.generated(face, p);
            let mut put = |at: IVec3, on: IVec3, got: Option<(usize, &'static Cave)>, h: u64, wall: Option<(i32, i32)>| {
                let Some((row, c)) = got else { return false };
                // (a long one leaves room to walk under it)
                if c.tall > 1 && hi - lo < 5 || out.iter().any(|g: &Grown| g.at == at) {
                    return false;
                }
                out.push(Grown { at, on, th: thing(row, h, wall) });
                true
            };
            // a patch: its heart, the growth round it on the floor and low on the walls
            if let Some(s) = spots[1].filter(|s| far(IVec3::new(s.x, s.y, lo), lo) <= PATCH_R && (s.z - lo).abs() <= 2) {
                let h = hash(seed ^ 0xf7, face, cell(lo));
                let d = far(IVec3::new(s.x, s.y, lo), lo);
                let k = (1.0 - (d / PATCH_R).powi_same(2)) as f32;
                let way = if s == cell(lo) { Way::Heart } else { Way::Patch };
                let k = if way == Way::Heart { 1.0 } else { k };
                put(cell(lo), cell(lo - 1), choose(self, h, k, deep(lo), || rock(cell(lo - 1)), |c| c.way == way && c.at == At::Floor && suits(c, lo)), mix(h ^ 9), None);
                for z in lo..hi.min(lo + 3) {
                    self.on_walls(seed ^ 0xf8, face, cell(z), k, deep(z), &|c| c.way == Way::Patch && suits(c, z), &mut put);
                }
            }
            // a pocket: every face of rock in its ball
            if let Some(s) = spots[0].filter(|s| far(IVec3::new(s.x, s.y, 0), 0) <= POCKET_R) {
                for z in lo.max(s.z - 4)..hi.min(s.z + 5) {
                    let d = far(s, z);
                    if d > POCKET_R {
                        continue;
                    }
                    let (h, k) = (hash(seed ^ 0xc4, face, cell(z)), (1.0 - 0.6 * (d / POCKET_R).powi_same(2)) as f32);
                    for (at, side) in [(At::Floor, -1), (At::Roof, 1)] {
                        if z == if side < 0 { lo } else { hi - 1 } {
                            let on = cell(z + side);
                            put(cell(z), on, choose(self, mix(h ^ side as u64), k, deep(z), || rock(on), |c| c.way == Way::Pocket && c.at == at && suits(c, z)), mix(h ^ 9), None);
                        }
                    }
                    self.on_walls(seed ^ 0xc5, face, cell(z), k, deep(z), &|c| c.way == Way::Pocket && suits(c, z), &mut put);
                }
            }
            // drips: from the roof, and what they built under them on the floor
            if hi - lo >= 2 && seep > 0.0 {
                let h = hash(seed ^ 0xd1, face, cell(lo));
                let roof = choose(self, h, seep, deep(hi - 1), || rock(cell(hi)), |c| c.way == Way::Drip && c.at == At::Roof && suits(c, hi - 1));
                if put(cell(hi - 1), cell(hi), roof, mix(h ^ 9), None) && hi - lo >= 3 {
                    let g = mix(h ^ 0xf1);
                    put(cell(lo), cell(lo - 1), choose(self, g, 1.0, deep(lo), || rock(cell(lo - 1)), |c| c.way == Way::Drip && c.at == At::Floor && suits(c, lo)), mix(g ^ 9), None);
                }
            }
        }
        out
    }

    /// What stands out of the wall into cell `p`, asked of its first side with one.
    #[allow(clippy::too_many_arguments)]
    fn on_walls(&self, seed: u64, face: u8, p: IVec3, k: f32, deep: f64, ask: &dyn Fn(&Cave) -> bool, put: &mut impl FnMut(IVec3, IVec3, Option<(usize, &'static Cave)>, u64, Option<(i32, i32)>) -> bool) {
        let h = hash(seed, face, p);
        for n in 0..4 {
            let (di, dj) = [(1, 0), (0, -1), (-1, 0), (0, 1)][((h >> 50) as usize + n) % 4];
            let on = p + IVec3::new(di, dj, 0);
            if self.col_caves(face, on.x, on.y).iter().any(|&(lo, hi)| (lo..hi).contains(&p.z)) {
                continue;
            }
            put(p, on, choose(self, h, k, deep, || self.generated(face, on), |c| c.at == At::Wall && ask(c)), mix(h ^ 9), Some((di, dj)));
            return;
        }
    }
}

/// What grows in air cell `b`, if it still stands there: no edit in its cells. (Taken or not: `clutter::lies`.)
pub fn at(world: &World, b: Block) -> Option<Thing> {
    let body = world.bodies.get(b.body as usize)?;
    if !body.col_caves(b.face, b.pos.x, b.pos.y).iter().any(|&(lo, hi)| (lo..hi).contains(&b.pos.z)) {
        return None;
    }
    let g = body.kept_grown(b.face, b.pos.x, b.pos.y).iter().copied().find(|g| g.at == b.pos)?;
    g.cells().all(|p| world.edit(Block { pos: p, ..b }).is_none()).then_some(g.th)
}

/// What stands in the caves of `b`'s column within `r` cells over and under it, each in its cell (taken or not: `clutter::lies`).
pub fn standing(world: &World, b: Block, r: i32) -> Vec<(Block, Thing)> {
    // (for the frame thread: a footprint the mesher has not hollowed yet is none, and a cave out of reach grows nothing)
    let body = world.bodies.get(b.body as usize).filter(|x| x.hollow_made(b.face, b.pos.x.div_euclid(CS), b.pos.y.div_euclid(CS)));
    let Some(body) = body.filter(|x| x.col_caves(b.face, b.pos.x, b.pos.y).iter().any(|&(lo, hi)| lo <= b.pos.z + r && hi >= b.pos.z - r)) else { return Vec::new() };
    let whole = |g: &&Grown| (g.at.z - b.pos.z).abs() <= r && g.cells().all(|p| world.edit(Block { pos: p, ..b }).is_none());
    body.kept_grown(b.face, b.pos.x, b.pos.y).iter().filter(whole).map(|g| (Block { pos: g.at, ..b }, g.th)).collect()
}

/// The hot vent (the row that is `rooted`) nearest to `b` within `r` cells of it on its body, itself in reach of its foot or its mouth.
pub fn vent_by(world: &World, b: Block, r: i32) -> Option<Block> {
    let body = world.bodies.get(b.body as usize)?;
    body.sea_under()?;
    let n = body.n as i32;
    let mut near: Option<(i32, Block)> = None;
    for di in -r..=r {
        for dj in -r..=r {
            let (i, j) = (b.pos.x + di, b.pos.y + dj);
            if !(0..n).contains(&i) || !(0..n).contains(&j) || body.col_caves(b.face, i, j).is_empty() {
                continue;
            }
            for g in body.kept_grown(b.face, i, j).iter().filter(|g| g.cave().rooted) {
                let d = g.at - b.pos;
                let far = di.abs().max(dj.abs()).max(if d.z < 0 { (-d.z - 1).max(0) } else { d.z });
                if far <= r && near.is_none_or(|n| far < n.0) && g.cells().all(|p| world.edit(Block { pos: p, ..b }).is_none()) {
                    near = Some((far, Block { pos: g.at, ..b }));
                }
            }
        }
    }
    near.map(|n| n.1)
}

/// The hot vent of footprint (x, y) (32 x 32 columns) of `face` of body `body`, as generated: the cell of its foot.
pub fn vent_of(world: &World, body: usize, face: u8, x: i32, y: i32) -> Option<IVec3> {
    let b = world.bodies.get(body)?;
    b.sea_under()?;
    let s = b.grotto_spots(b.baked_seed()?, face, x, y)[1]?;
    b.kept_grown(face, s.x, s.y).iter().find(|g| g.cave().rooted).map(|g| g.at)
}

/// The still quads of what grows in the caves of level-0 chunk `key` (`clutter::quads`' ground is the surface's): `edits`,
/// `taken` and `year` as there. A thing is laid by the chunk of its own cell.
pub fn quads(body: &Body, key: Key, edits: &[(u32, u16)], still: &crate::clutter::Still, year: u32, taken: &[(IVec3, u32)]) -> Vec<[u32; 2]> {
    let mut out = Vec::new();
    if key.level != 0 || still.faces.is_empty() {
        return out;
    }
    let base = key.pos * CS;
    let within = |z: i32| (base.z..base.z + CS).contains(&z);
    let mut edited: Option<crate::world::FxMap<IVec3, ()>> = None;
    for c in body.cave_columns(key.face, key.pos.x, key.pos.y) {
        if !body.col_caves(key.face, c.x, c.y).iter().any(|&(lo, hi)| lo < base.z + CS && hi > base.z) {
            continue;
        }
        for g in body.grown(key.face, c.x, c.y) {
            let row = &CLUTTER[g.th.row];
            if !within(g.at.z) || !crate::clutter::lies(row, taken.iter().find(|x| x.0 == g.at).map(|x| x.1), year) {
                continue;
            }
            let edited = edited.get_or_insert_with(|| {
                let at = |k: i32| base - 1 + IVec3::new(k % P as i32, k / P as i32 % P as i32, k / (P * P) as i32);
                edits.iter().map(|e| (at(e.0 as i32), ())).collect()
            });
            if g.cells().any(|p| edited.contains_key(&p)) {
                continue;
            }
            let alts = &still.rows[g.th.row];
            if alts.is_empty() {
                continue;
            }
            let (a, turn, du, dv) = g.th.shape(alts.len());
            let l = (g.at - base).as_uvec3();
            let (first, n) = alts[a];
            out.extend((first..first + n).map(|f| crate::clutter::quad(l.x, l.y, l.z, du, dv, f, turn)));
        }
    }
    out
}

impl World {
    /// The lamps of the glowing patches within `reach` m of the camera `cams` of the body it is nearest, as a lamp block's
    /// (`lights`): one a patch, at its heart, while that stands (`lies`: not taken). None for an eye over the ground but for
    /// those about its own height or higher (a hillside's): a lamp under one's feet would take the place of one that is seen.
    pub fn grotto_lamps(&self, cams: &[DVec3], reach: f64, lies: impl Fn(Block, &Thing) -> bool, out: &mut Vec<(u16, DVec3, [f32; 3])>) {
        // (`cams` is one camera, in each body's own frame)
        let over = |k: usize| (cams[k] - self.bodies[k].centre).length() - self.bodies[k].radius;
        let Some(bi) = (0..self.bodies.len().min(cams.len())).min_by(|&a, &b| over(a).total_cmp(&over(b))) else { return };
        let (cam, body) = (cams[bi], &self.bodies[bi]);
        let Some(seed) = body.baked_seed().filter(|_| !body.caves.is_empty()) else { return };
        let (_, face, g) = self.grid_in(bi, cam);
        let eye = (cam - body.centre).length();
        let under = eye < body.height(cam - body.centre);
        let near = |v: f64| ((v - reach).floor() as i32).div_euclid(CS)..=((v + reach).floor() as i32).div_euclid(CS);
        for (x, y) in near(g.x).flat_map(|x| near(g.y).map(move |y| (x, y))) {
            if !body.hollow_made(face as u8, x, y) {
                continue;
            }
            let Some(at) = body.grotto_spots(seed, face as u8, x, y)[1] else { continue };
            let b = Block { body: bi as u16, face: face as u8, pos: at };
            let c = self.block_centre(b);
            if c.distance(cam) >= reach || !under && (c - body.centre).length() < eye - 4.0 {
                continue;
            }
            if let Some(th) = self::at(self, b).filter(|t| lies(b, t)) {
                let light = CLUTTER[th.row].cave.as_ref().map_or([0.0; 3], |c| c.light);
                if light != [0.0; 3] {
                    out.push((b.body, c, crate::bodies::tinted(light, self.rows[bi].glow)));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "grotto_tests.rs"]
mod tests;
