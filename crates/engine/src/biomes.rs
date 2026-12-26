//! Terra's biomes and still plants as rows of data, from `data/biomes.toml` (ADR 0042, 0043): each biome's
//! ground (top, band, rock, patches, snow on the heights) and the plants that stand on it, generated as
//! plain blocks. The rows follow the bake's biomes (`bake::life::BIOMES`) in order.
use crate::same::Same;
use crate::bake::life;
use crate::blocks::BLOCKS;
use serde::Deserialize;
use std::sync::LazyLock;

/// No crown is wider than this many blocks from its trunk: a column looks this far for the plants over it,
/// and a plant stands this far inside its face (so none crosses a seam).
pub const REACH: i32 = 6;
/// One candidate spot for a plant every `SPACING` x `SPACING` columns, jittered inside them.
pub const SPACING: i32 = 4;
/// The tallest plant, blocks.
pub const TALLEST: i32 = 16;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Cone,
    Round,
    Flat,
    Droop,
    Palm,
    Column,
    Bush,
    /// Bare stone and ice (`Shape::stone`), on worlds without air: a leaning horn, a lump broken off along flat faces, a slab on
    /// a thin stem, a cluster of leaning crystals, a bow, a row of thin blades.
    Spire,
    Boulder,
    Table,
    Shards,
    Arch,
    Blades,
}

impl Shape {
    /// Whether it is a formation of stone or ice, not a plant: made of its row's `stone` and `cap`, its foot `SUNK` under the ground.
    pub fn stone(self) -> bool {
        matches!(self, Shape::Spire | Shape::Boulder | Shape::Table | Shape::Shards | Shape::Arch | Shape::Blades)
    }
}

/// How many blocks of a formation's height lie under the ground at its middle, so on a slope its low side still stands on it.
pub const SUNK: i32 = 3;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlant {
    name: String,
    shape: Shape,
    #[serde(default)]
    trunk: Option<String>,
    #[serde(default)]
    leaves: Option<String>,
    #[serde(default)]
    stone: Option<String>,
    #[serde(default)]
    cap: Option<String>,
    height: [i32; 2],
    radius: i32,
    #[serde(default)]
    fork: Option<f32>,
    #[serde(default)]
    limbs: Option<u8>,
    #[serde(default)]
    bare: Option<f32>,
    #[serde(default)]
    depth: Option<f32>,
    #[serde(default)]
    thick: bool,
    #[serde(default)]
    warm: Option<f32>,
    #[serde(default)]
    bears: Option<f32>,
    #[serde(default)]
    since: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBiome {
    name: String,
    top: String,
    band: String,
    rock: String,
    #[serde(default)]
    patches: Vec<(String, f32)>,
    #[serde(default)]
    snow_over: Option<f32>,
    #[serde(default)]
    turf: Option<(String, f32)>,
    #[serde(default)]
    plants: Vec<(String, f32)>,
    #[serde(default)]
    clutter: Vec<(String, f32)>,
    #[serde(default)]
    undergrowth: Vec<(String, f32)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    plant: Vec<RawPlant>,
    biome: Vec<RawBiome>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plant {
    pub name: String,
    pub shape: Shape,
    /// Block ids (0 where the shape has none).
    pub trunk: u16,
    pub leaves: u16,
    /// A formation's block, and the one on its top (a spire's tip, a table's slab); 0 on a plant.
    pub stone: u16,
    pub cap: u16,
    pub height: [i32; 2],
    pub radius: i32,
    /// Round, flat and droop: the share of its height where the trunk forks, and into how many limbs.
    pub fork: f32,
    pub limbs: u8,
    /// Cone: the share of its height that is bare trunk under the lowest tier.
    pub bare: f32,
    /// Round, flat and droop: how thick the crown is each way from its middle, blocks.
    pub depth: f32,
    /// Round, flat and droop: a large one stands on a trunk of 2 x 2.
    pub thick: bool,
    /// It grows only where the year's mean air is at least this, C.
    pub warm: Option<f32>,
    /// A fruit tree's fruit among its leaves (`Plant::cell`).
    pub fruit: Option<Fruit>,
    /// The first world generation it grows wild in (`Biome::plant`).
    pub since: u8,
}

/// What a fruit tree bears: some of its leaves are `ripe`, which give their fruit when picked (the block's `yields`) and
/// stand `unripe` until it is back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fruit {
    pub ripe: u16,
    pub unripe: u16,
    /// The share of its leaves that bear, 0..1 (of the fronds' feet, on a palm).
    pub share: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Biome {
    pub name: String,
    /// Block ids: the top, the band under it, the rock below.
    pub ground: [u16; 3],
    /// (block, the share of the surface it covers), in order.
    pub patches: Vec<(u16, f32)>,
    pub snow_over: Option<f32>,
    /// (block, height over the sea): the top under that height is that block instead of `top`.
    pub turf: Option<(u16, f32)>,
    /// (index into `Rows::plants`, its share of the candidate spots), in order.
    pub plants: Vec<(usize, f32)>,
    /// (index into `clutter::CLUTTER`, how many lie on 100 columns of its ground), in order (ADR 0082): the
    /// `clutter` list's models, then the `undergrowth` list's plants of planes (ADR 0091).
    pub clutter: Vec<(usize, f32)>,
}

pub struct Rows {
    pub plants: Vec<Plant>,
    pub biomes: Vec<Biome>,
    /// The rolls [lo, hi) that pick a tree (a plant with a trunk, or a formation) in some biome: a roll outside them grows no
    /// tree anywhere, so the far canopy turns its spot down before asking the biome (ADR 0102).
    pub tree_rolls: Vec<(f32, f32)>,
    /// A roll from here on picks no formation (`Shape::stone`) in any biome: most spots of a world without air are turned down by it.
    pub stone_rolls: f32,
}

impl Rows {
    /// The blocks some biome's far cells are mixed with (`Biome::far_patch`), in the biomes' order: a far cell
    /// names its own by its place here + 1, in 4 bits (`far_code`; the client's look rows hold the same list).
    // shortcut: 15 such blocks; a wider place in the quad past that
    pub fn far_patches(&self) -> Vec<u16> {
        let mut v = Vec::new();
        for (b, _) in self.biomes.iter().filter_map(|b| b.far_patch(f32::MIN)) {
            if !v.contains(&b) && v.len() < 15 {
                v.push(b);
            }
        }
        v
    }
    /// A far cell's patch in a byte (`HeightTile::leaf` of a cell under no canopy): its block's place in
    /// `far_patches` + 1 in the high four bits, its share in sixteenths, 1..=15, in the low; 0 for none.
    pub fn far_code(patches: &[u16], patch: Option<(u16, f32)>) -> u8 {
        patch.and_then(|(b, s)| Some(((patches.iter().position(|&p| p == b)? as u8 + 1) << 4) | ((s * 16.0).round() as u8).clamp(1, 15))).unwrap_or(0)
    }
    /// The fruit that fruiting leaves `m` bear, ripe or not (None: any other block).
    pub fn fruit_of(&self, m: u16) -> Option<Fruit> {
        self.plants.iter().filter_map(|p| p.fruit).find(|f| f.ripe == m || f.unripe == m)
    }
    /// Whether `roll` picks a tree in some biome (`tree_rolls`); false, it picks none in any.
    pub fn may_tree(&self, roll: f32) -> bool {
        self.tree_rolls.iter().any(|&(lo, hi)| roll >= lo && roll < hi)
    }
}

/// How far (metres) the snow and turf lines wander up and down from their heights, over the patches.
const ZONE_RAGGED: f32 = 30.0;

impl Biome {
    /// The surface block, from `roll` (uniform in 0..1, the same over a patch) and the height over the sea.
    pub fn top(&self, roll: f32, over_sea: f32) -> u16 {
        // the snow and turf lines ragged by the patch, so they wander up and down a slope rather than ring it
        let edge = ZONE_RAGGED * ((roll * 7.0).fract() - 0.5);
        if self.snow_over.is_some_and(|s| over_sea >= s + edge) {
            return *crate::snow::SNOW;
        }
        let mut acc = 0.0;
        for &(b, share) in &self.patches {
            acc += share;
            if roll < acc {
                return b;
            }
        }
        match self.turf {
            Some((b, under)) if over_sea < under + edge => b,
            _ => self.ground[0],
        }
    }
    /// `top` of a far cell, which holds many patches: the block with the largest share of the surface (far
    /// colour's spike; the ground's own on a tie).
    pub fn top_far(&self, over_sea: f32) -> u16 {
        if self.snow_over.is_some_and(|s| over_sea >= s) {
            return *crate::snow::SNOW;
        }
        // (`max_by` keeps the last of equals: the ground's own)
        self.shares().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(self.ground[0], |p| p.0)
    }
    /// The block a far cell's top colour is mixed with, and its share of the surface: the largest after
    /// `top_far`'s, so a far alpine slope keeps its stone as a tint. None over the snow line or with no patches.
    // shortcut: one patch a far cell, a biome of three blocks loses its smallest from far; a second place in the quad then
    pub fn far_patch(&self, over_sea: f32) -> Option<(u16, f32)> {
        if self.snow_over.is_some_and(|s| over_sea >= s) {
            return None;
        }
        let top = self.top_far(over_sea);
        self.shares().filter(|p| p.0 != top && p.1 > 0.0).max_by(|a, b| a.1.total_cmp(&b.1))
    }
    /// Its surface's blocks and their shares: the patches, then the ground's own with the rest (a block a row
    /// lists twice counts apart: no row of `data/biomes.toml` does).
    fn shares(&self) -> impl Iterator<Item = (u16, f32)> + '_ {
        let rest = 1.0 - self.patches.iter().map(|p| p.1).sum::<f32>();
        self.patches.iter().copied().chain([(self.ground[0], rest)])
    }
    /// The plant at a candidate spot of a world of generation `gen`, from `roll` (uniform in 0..1): the first of `plants`
    /// (the rows') whose share, added up, passes it. One newer than the world leaves its spots bare, so a new species
    /// listed last changes no tree of an older world.
    pub fn plant(&self, plants: &[Plant], roll: f32, gen: u8) -> Option<usize> {
        let mut acc = 0.0;
        for &(p, share) in &self.plants {
            acc += share;
            if roll < acc {
                return Some(p).filter(|&p| plants[p].since <= gen);
            }
        }
        None
    }
}

impl Plant {
    /// The block that holds it up: a tree's wood, a formation's stone; 0: neither (a bush). What a far tile looks for.
    pub fn stem(&self) -> u16 {
        if self.trunk != 0 { self.trunk } else { self.stone }
    }
    /// Small, medium or large (0, 1, 2): where height `h` falls in the row's range (ADR 0092).
    pub fn size(&self, h: i32) -> i32 {
        ((h - self.height[0]) * 3 / (self.height[1] - self.height[0] + 1)).clamp(0, 2)
    }
    /// The crown's radius at height `h`: 2, 1 or 0 blocks narrower than `radius` for a small, medium or large
    /// tree, at least 1.
    pub fn crown(&self, h: i32) -> i32 {
        (self.radius + self.size(h) - 2).max(1).min(self.radius.max(1))
    }

    /// The block of a plant `h` blocks tall at (dx, dz) columns from its trunk and `z` layers over its foot (0 the
    /// first layer of air), and whether it is wood (wood wins over leaves where two plants meet). `v` is the
    /// tree's own hash (`world::Foot::v`): where its limbs go and which leaves its crown lets fall (ADR 0092).
    pub fn block(&self, h: i32, v: u32, dx: i32, dz: i32, z: i32) -> Option<(u16, bool)> {
        self.cell(&self.shape_of(h, v), h, v, dx, dz, z)
    }
    /// The limbs and clumps of a tree `h` tall of hash `v`, built once for all its blocks (ADR 0102): `cell` with
    /// it is `block`, the test's reference.
    pub(crate) fn shape_of(&self, h: i32, v: u32) -> Crown {
        match self.shape {
            Shape::Round => Crown::Clumps(self.clumps(h, v)),
            Shape::Flat | Shape::Droop => Crown::Lens(self.lens(h, v)),
            Shape::Column | Shape::Bush | Shape::Cone | Shape::Palm => Crown::None,
            _ => Crown::Stone(self.formation(h, v)),
        }
    }
    /// `block` at every layer 0..=h of column (dx, dz), lowest first, its crown built once for the column.
    pub fn column(&self, h: i32, v: u32, dx: i32, dz: i32, mut put: impl FnMut(i32, (u16, bool))) {
        let r = self.radius;
        if dx.abs() > r || dz.abs() > r || (dx * dx + dz * dz) as f32 > (r * r) as f32 + 0.5 {
            return;
        }
        let crown = self.shape_of(h, v);
        for z in 0..=h {
            if let Some(b) = self.cell(&crown, h, v, dx, dz, z) {
                put(z, b);
            }
        }
    }
    /// `block` from the tree's `shape_of`: its shape's, some of a fruit tree's leaves bearing by the hash (a palm's hang
    /// round its top, at the fronds' feet).
    pub(crate) fn cell(&self, crown: &Crown, h: i32, v: u32, dx: i32, dz: i32, z: i32) -> Option<(u16, bool)> {
        let b = self.shaped(crown, h, v, dx, dz, z)?;
        let Some(f) = self.fruit.filter(|_| !b.1) else { return Some(b) };
        let place = self.shape != Shape::Palm || dx.abs() + dz.abs() == 1;
        let bears = place && (hash(v, dx, dz, z + 64) as f32) < f.share * (1 << 24) as f32;
        Some((if bears { f.ripe } else { b.0 }, false))
    }
    fn shaped(&self, crown: &Crown, h: i32, v: u32, dx: i32, dz: i32, z: i32) -> Option<(u16, bool)> {
        let r = self.radius;
        if z < 0 || z > h || dx.abs() > r || dz.abs() > r || (dx * dx + dz * dz) as f32 > (r * r) as f32 + 0.5 {
            return None;
        }
        let centre = dx == 0 && dz == 0;
        if let Crown::Stone(g) = crown {
            return g.block(self, h, v, dx, dz, z);
        }
        let wood = |yes: bool| (yes && self.trunk != 0).then_some((self.trunk, true));
        let leaf = |yes: bool| (yes && self.leaves != 0).then_some((self.leaves, false));
        match self.shape {
            Shape::Column if self.leaves == 0 || r == 0 => wood(centre && z < h),
            Shape::Column => self.stalks(h, v, dx, dz, z),
            // low, wide and lopsided: one layer; a clump of the middle, most of its four sides and a corner
            // only beside a side, and on one side by the hash a second, smaller clump two out
            Shape::Bush => {
                let side = |x: i32, y: i32| (x == 0) != (y == 0) && x.abs() <= 1 && y.abs() <= 1 && !hash(v, x, y, 6).is_multiple_of(4);
                // never all four corners: one by the hash is always open, so no bush is a square
                let open = [(1, 1), (-1, 1), (-1, -1), (1, -1)][(hash(v, 0, 0, 5) % 4) as usize];
                let corner = dx.abs() == 1 && dz.abs() == 1 && (dx, dz) != open && hash(v, dx, dz, 6).is_multiple_of(2) && (side(dx, 0) || side(0, dz));
                // the second clump: two out along an axis, and one beside it
                let way = (hash(v, 0, 0, 7) % 4) as i32;
                let (ax, az) = [(1, 0), (0, 1), (-1, 0), (0, -1)][way as usize];
                let (u, w) = (dx * ax + dz * az, dx * az - dz * ax);
                let second = r >= 2 && u == 2 && (w == 0 || (w.abs() == 1 && hash(v, dx, dz, 7).is_multiple_of(2))) && side(ax, az);
                leaf(z == 0 && (centre || side(dx, dz) || corner || second))
            }
            Shape::Cone => self.tiers(h, v, dx, dz, z),
            Shape::Spire | Shape::Boulder | Shape::Table | Shape::Shards | Shape::Arch | Shape::Blades => unreachable!("a formation is its `Crown::Stone`"),
            Shape::Palm => {
                if centre {
                    return wood(z < h).or_else(|| leaf(z == h));
                }
                // Four fronds along the axes, bowing at their tips, and short ones between in most quarters, by hash.
                let (ax, az, cr) = (dx.abs(), dz.abs(), self.crown(h));
                let (d, axis) = (ax.max(az), ax == 0 || az == 0);
                let quarter = (dx > 0) as i32 * 2 + (dz > 0) as i32;
                let frond = if axis {
                    (z == h && d < cr) || (z == h - 1 && d >= cr - 1 && d <= cr)
                } else {
                    z == h && d < cr && (ax == az || ax == az + 1) && !hash(v, quarter, 0, 7).is_multiple_of(3)
                };
                leaf(frond)
            }
            Shape::Round => match crown {
                Crown::Clumps(g) => self.clumped(g, v, dx, dz, z),
                _ => unreachable!("a round tree's crown is its clumps"),
            },
            Shape::Flat | Shape::Droop => match crown {
                Crown::Lens(g) => self.crowned(g, h, v, dx, dz, z),
                _ => unreachable!("a flat or droop tree's crown is its lens"),
            },
        }
    }

    /// Forking tree (round, flat, droop): trunk (2 x 2 on a large `thick` one) to `fork` of its height; `limbs` spread
    /// to two thirds of the crown's radius, each parting into three branches on a crown of three or more. Leaves are a
    /// lens `depth` thick, wider than tall, outer ones by hash, never one with an open way in. A willow (droop): a
    /// sagging rim, a withe hanging from each limb's middle branch, strands of leaves to a block or two over the
    /// ground.
    fn lens(&self, h: i32, v: u32) -> Lens {
        // a crown is wider than tall at every size: a smaller one is thinner too
        let cr = self.crown(h) as f32;
        let rim = cr + 0.5;
        let cv = (0.7 * rim).max(1.5).min(self.depth);
        let droop = self.shape == Shape::Droop;
        let bend = if droop { 1.2 } else { 0.0 };
        // the lens's middle over a column d2 (squared) out from the trunk
        let mid = |d2: f32| h as f32 - cv - bend * d2 / (rim * rim);
        let layer = |z: f32| (z.round() as i32).clamp(1, h - 1);
        // where the limbs part into branches: just under the lens
        let zb = layer(mid(0.0) - cv);
        let fork = ((self.fork * h as f32).round() as i32).min(zb - 1).max(1);
        let large = self.size(h) == 2 && self.thick;
        // the limbs and branches as segments, and where each ends: directions from a table of sixteen, not sin
        // and cos, whose last bit a Linux server and a Windows client may round apart
        let (n, turn) = (self.limbs as i32, (hash(v, 0, 0, 2) % 16) as i32);
        let at = |d: i32, r: f32, z: i32| [(r * COS16[d.rem_euclid(16) as usize]).round(), (r * COS16[(d + 12).rem_euclid(16) as usize]).round(), z as f32];
        let reach = (cr - 1.0).max(0.0);
        let end_z = layer(mid(reach * reach));
        // on the stack: limbs are at most 6 (`parse`), so 24 segments; a willow's withes hang from each limb's
        // middle branch, six at most
        let (mut segs, mut ns, mut ends, mut ne) = ([([0f32; 3], [0f32; 3]); 24], 0, [[0f32; 3]; 6], 0);
        for k in 0..n {
            let d = turn + k * 16 / n + (hash(v, k, 0, 3) % 3) as i32 - 1;
            let base = [0.0, 0.0, fork as f32];
            if cr >= 3.0 {
                let m = at(d, 0.65 * cr, zb.min(end_z));
                (segs[ns], ns) = ((base, m), ns + 1);
                for j in [-2, 0, 2] {
                    let e = at(d + j, reach, end_z);
                    (segs[ns], ns) = ((m, e), ns + 1);
                    if j == 0 {
                        (ends[ne], ne) = (e, ne + 1);
                    }
                }
            } else {
                let e = at(d, reach, end_z);
                (segs[ns], ns, ends[ne], ne) = ((base, e), ns + 1, e, ne + 1);
            }
        }
        // the trunk and its leader up into the lens to two under its top
        Lens { cr, rim, cv, droop, bend, fork, large, leader: layer(mid(0.0)).max(h - 2), segs, ns, ends, ne }
    }
    fn crowned(&self, g: &Lens, h: i32, v: u32, dx: i32, dz: i32, z: i32) -> Option<(u16, bool)> {
        let Lens { cr, rim, cv, droop, bend, fork, large, leader, .. } = *g;
        let d2 = (dx * dx + dz * dz) as f32;
        // nothing of the tree lies outside its rim: the limbs end inside it (cheap first, for the chunk's sake)
        if d2 > rim * rim {
            return None;
        }
        let mid = |d2: f32| h as f32 - cv - bend * d2 / (rim * rim);
        // the trunk, and its leader up into the lens to two under its top
        if (dx, dz) == (0, 0) && z <= leader {
            return Some((self.trunk, true));
        }
        if large && (0..=1).contains(&dx) && (0..=1).contains(&dz) && z < fork {
            return Some((self.trunk, true));
        }
        let (segs, ends) = (&g.segs[..g.ns], &g.ends[..g.ne]);
        let c = [dx as f32, dz as f32, z as f32];
        if segs.iter().any(|&(a, b)| on(a, b, c)) || (droop && ends.iter().any(|e| (e[0], e[1]) == (c[0], c[1]) && z >= self.withe(v, e) && (z as f32) < e[2])) {
            return Some((self.trunk, true));
        }
        // how deep in the lens a cell is (0 its middle, 1 its skin), and whether it holds a leaf
        let depth = |x: i32, y: i32, zz: i32| {
            let q = (x * x + y * y) as f32;
            q / (rim * rim) + ((zz as f32 - mid(q)) / cv).powi_same(2)
        };
        let lens = |x: i32, y: i32, zz: i32| {
            let e = depth(x, y, zz);
            if e > 1.0 {
                return false;
            }
            if e < 0.6 {
                return true;
            }
            let (ix, iy) = if x.abs() >= y.abs() { (x - x.signum(), y) } else { (x, y - y.signum()) };
            let iz = zz - (zz as f32 - mid((x * x + y * y) as f32)).signum() as i32;
            // a small crown keeps its skin whole: ragged, it would be a few leaves
            cr < 4.0 || (hash(v, x, y, zz) % 256 >= 80 && (depth(ix, iy, zz) < 0.6 || depth(x, y, iz) < 0.6))
        };
        if lens(dx, dz, z) {
            return Some((self.leaves, false));
        }
        // A willow's strand: on every other column each way of the rim beside a withe, from under the umbrella to a
        // block or two over the ground; one in four stops halfway.
        if droop && d2 >= (cr - 1.0) * (cr - 1.0) && dx.rem_euclid(2) == 0 && dz.rem_euclid(2) == 0 {
            let k = hash(v, dx, dz, 1);
            let withe = ends.iter().any(|e| (e[0] - c[0]).abs() <= 2.0 && (e[1] - c[1]).abs() <= 2.0);
            let low = if k.is_multiple_of(4) { h / 2 } else { 1 + (k >> 2) as i32 % 2 };
            if withe && !k.is_multiple_of(5) && z >= low && (z as f32) < mid(d2) {
                return Some((self.leaves, false));
            }
        }
        None
    }

    /// Broad-leaved (round) tree: a trunk leaning a block by hash (a large `thick` one stands straight on 2 x 2 below
    /// its fork) to a leaf clump at its top; at `fork`, `limbs` spread under the crown, each parting into two branches
    /// ending in clumps a block or two under the top. Clumps are 2 or 2.5 blocks across, 0.85 of that high, so the
    /// crown is lobed with sky between. Outer leaves fall by hash, never one with an open way in.
    fn clumps(&self, h: i32, v: u32) -> Clumps {
        // a clump is two blocks across at least, so the smallest crown is too
        let cr = self.crown(h).max(2) as f32;
        // a clump may hang half a block over the crown's radius, but not over the row's
        let rim = (cr + 1.0).min(self.radius.max(2) as f32 + 0.5);
        let large = self.size(h) == 2 && self.thick;
        let at = |d: i32, r: f32| ((r * COS16[d.rem_euclid(16) as usize]).round(), (r * COS16[(d + 12).rem_euclid(16) as usize]).round());
        // a clump's size: 2 or 2.5 across each way, never wider than the crown
        let size = |k: i32| (2.0 + (hash(v, k, 0, 9) % 2) as f32 * 0.5).min(cr);
        // the top clump, and the trunk's lean to it: two trees in three lean a block, a large thick one not
        let r0 = size(99);
        let ztop = ((h as f32 - 0.75 * r0).round() as i32).clamp(2, h - 1);
        let (lx, lz) = if large || hash(v, 0, 0, 8).is_multiple_of(3) { (0.0, 0.0) } else { at((hash(v, 0, 1, 8) % 8) as i32 * 2, 1.0) };
        // the limbs' ends: a block or two under the top, each its own length
        let (n, turn) = (self.limbs as i32, (hash(v, 0, 0, 2) % 16) as i32);
        let two = cr >= 3.0;
        // on the stack: limbs are at most 6 (`parse`), two branches each, and the top
        let (mut clumps, mut nc) = ([([0f32; 3], 0f32); 13], 1);
        clumps[0] = ([lx, lz, ztop as f32], r0);
        for k in 0..n {
            let d = turn + k * 16 / n + (hash(v, k, 0, 3) % 3) as i32 - 1;
            for j in if two { [-1, 1].as_slice() } else { [0].as_slice() } {
                let r = size(k * 2 + (j + 1) / 2);
                let reach = (cr + 1.0 - r - 0.5 * (hash(v, k, *j, 10) % 2) as f32).max(1.0);
                let (ex, ez) = at(d + j, reach);
                // never so low that its leaves reach a walker's head: its lowest leaf two over the ground
                let ze = (h - 2 - (hash(v, k, *j, 11) % 2) as i32).max((0.85 * r).ceil() as i32 + 2).min(h - 1);
                (clumps[nc], nc) = (([ex, ez, ze as f32], r), nc + 1);
            }
        }
        let low = clumps[..nc].iter().map(|c| c.0[2] as i32).min().unwrap_or(ztop);
        let fork = ((self.fork * h as f32).round() as i32).min(low - 1).max(1);
        // where the limbs leave the trunk: its cell at the fork's layer; where each bends to its branches
        let f = fork as f32 / ztop as f32;
        let base = [(lx * f).round(), (lz * f).round(), fork as f32];
        let mut elbows = [[0f32; 3]; 6];
        for k in 0..n {
            let d = turn + k * 16 / n + (hash(v, k, 0, 3) % 3) as i32 - 1;
            elbows[k as usize] = if two {
                let (mx, mz) = at(d, 0.5 * cr);
                [mx, mz, (low - 1).max(fork) as f32]
            } else {
                clumps[1 + k as usize].0
            };
        }
        let bare = clumps[..nc].iter().map(|c| (c.0[2] - 0.85 * c.1).floor() as i32).min().unwrap_or(0).min(fork);
        Clumps { cr, rim, large, top: [lx, lz, ztop as f32], fork, bare, base, two, n: n as usize, clumps, nc, elbows }
    }
    fn clumped(&self, g: &Clumps, v: u32, dx: i32, dz: i32, z: i32) -> Option<(u16, bool)> {
        let Clumps { cr, rim, large, top, fork, base, two, .. } = *g;
        if (dx * dx + dz * dz) as f32 > rim * rim || quick() && z < g.bare && dx.abs().max(dz.abs()) > 1 {
            return None;
        }
        let clumps = &g.clumps[..g.nc];
        // the wood: the trunk to the top clump, a 2 x 2 foot on a large thick one, the limbs and branches
        let c = [dx as f32, dz as f32, z as f32];
        if on([0.0, 0.0, 0.0], top, c) || (large && (0..=1).contains(&dx) && (0..=1).contains(&dz) && z < fork) {
            return Some((self.trunk, true));
        }
        for (k, &elbow) in g.elbows[..g.n].iter().enumerate() {
            let ends = &clumps[1 + k * (1 + two as usize)..][..1 + two as usize];
            if on(base, elbow, c) || (two && ends.iter().any(|e| on(elbow, e.0, c))) {
                return Some((self.trunk, true));
            }
        }
        // the leaves: in any clump
        let depth = |e: &([f32; 3], f32), x: f32, y: f32, zz: f32| ((x - e.0[0]).powi_same(2) + (y - e.0[1]).powi_same(2)) / (e.1 * e.1) + ((zz - e.0[2]) / (0.85 * e.1)).powi_same(2);
        let leaf = clumps.iter().any(|e| {
            let q = depth(e, c[0], c[1], c[2]);
            if q > 1.0 {
                return false;
            }
            if q < 0.6 || cr < 4.0 {
                return true;
            }
            // a step towards the clump's middle along the way it is farthest: a kept outer leaf has core there
            let o = [c[0] - e.0[0], c[1] - e.0[1], (c[2] - e.0[2]) / 0.85];
            let i = (0..3).max_by(|&a, &b| o[a].abs().total_cmp(&o[b].abs())).unwrap();
            let mut n = c;
            n[i] -= o[i].signum();
            hash(v, dx, dz, z) % 256 >= 80 && depth(e, n[0], n[1], n[2]) < 0.6
        });
        leaf.then_some((self.leaves, false))
    }

    /// The lowest layer of a willow's withe from limb end `e`: one or two over the ground.
    fn withe(&self, v: u32, e: &[f32; 3]) -> i32 {
        1 + (hash(v, e[0] as i32, e[1] as i32, 4) % 2) as i32
    }

    /// The columns a formation's lowest layer stands on, from its middle.
    pub fn foot(&self, h: i32, v: u32) -> Vec<(i32, i32)> {
        let (crown, r) = (self.shape_of(h, v), self.radius);
        (-r..=r).flat_map(|x| (-r..=r).map(move |y| (x, y))).filter(|&(x, y)| self.cell(&crown, h, v, x, y, 0).is_some()).collect()
    }

    /// Eight columns round its crown's edge, from its middle.
    pub fn rim(&self) -> [(i32, i32); 8] {
        let (r, s) = (self.radius, (self.radius * 7 + 5) / 10);
        [(r, 0), (-r, 0), (0, r), (0, -r), (s, s), (s, -s), (-s, s), (-s, -s)]
    }

    /// A formation's few numbers, from its hash: the way it leans or runs, and its faces or crystals.
    fn formation(&self, h: i32, v: u32) -> Stone {
        let turn = (hash(v, 0, 0, 2) % 16) as i32;
        let way = |d: i32| [COS16[d.rem_euclid(16) as usize], COS16[(d + 12).rem_euclid(16) as usize]];
        let some = |k: i32, lo: f32, hi: f32| lo + (hi - lo) * (hash(v, k, 0, 21) % 1024) as f32 / 1023.0;
        // (the half blocks it may be over its radius would be cut off square by the round reach)
        let (r, up) = (self.crown(h) as f32 + 0.3, (h - SUNK) as f32);
        let mut parts = [[0.0f32; 4]; 7];
        let mut n = 0;
        match self.shape {
            // each a face: its way out, how steep it looks up, and how far from the middle it cuts
            Shape::Boulder => {
                for k in 0..7 {
                    let [x, y] = way(turn + k * 16 / 7 + (hash(v, k, 0, 22) % 2) as i32);
                    parts[n] = [x, y, some(k, -0.25, 0.75), some(k + 10, 0.62, 0.95)];
                    n += 1;
                }
            }
            // each a crystal: its way out, how far its tip lies out, how high
            Shape::Shards => {
                for k in 0..(3 + (hash(v, 0, 0, 23) % 4) as i32) {
                    let [x, y] = if k == 0 { [0.0, 0.0] } else { way(turn + k * 16 / 5 + (hash(v, k, 0, 22) % 3) as i32) };
                    parts[n] = [x, y, some(k, 0.55, 0.95) * r, up * if k == 0 { 1.0 } else { some(k + 10, 0.4, 0.8) }];
                    n += 1;
                }
            }
            // each a blade: how far it lies to the side, how far along its middle is, half its length, how high
            Shape::Blades => {
                let every = 2.4;
                for k in 0..((2.0 * r / every) as i32 + 1).min(7) {
                    let side = (k as f32 - 0.5 * ((2.0 * r / every) as i32) as f32) * every;
                    parts[n] = [side, some(k, -0.25, 0.25) * r, some(k + 10, 0.5, 0.95) * r, up * some(k + 20, 0.45, 1.0)];
                    n += 1;
                }
            }
            _ => {}
        }
        Stone { r, up, way: way(turn), lean: some(30, 0.0, 0.16), parts, n }
    }

    /// Layered conifer (cone): trunk to the top, bare under `bare` of its height, then tiers from the top down, wider
    /// as they go, a gap layer under each; a tier's lower layer carries limbs along three or four axes by hash.
    fn tiers(&self, h: i32, v: u32, dx: i32, dz: i32, z: i32) -> Option<(u16, bool)> {
        let leaf = Some((self.leaves, false));
        if dx == 0 && dz == 0 {
            return if z < h { Some((self.trunk, true)) } else { leaf };
        }
        let base = ((self.bare * h as f32).round() as i32).max(2);
        let t = h - z;
        if z < base || t % 3 == 2 {
            return None;
        }
        let tier = t / 3;
        let cr = self.crown(h) as f32;
        let mut w = (cr * (t + 1) as f32 / (h - base + 1).max(1) as f32 + 0.7).min(cr);
        if t % 3 == 0 {
            w -= 1.0;
        }
        let d2 = (dx * dx + dz * dz) as f32;
        if d2 > w * w + 0.3 {
            return None;
        }
        let k = hash(v, tier, 0, 4);
        let skip = if k.is_multiple_of(4) { 4 } else { (k >> 2) % 4 };
        let mut near = d2 <= 2.0;
        for (a, (ax, az)) in [(1, 0), (0, 1), (-1, 0), (0, -1)].into_iter().enumerate() {
            if a as u32 == skip {
                continue;
            }
            let (along, across) = (dx * ax + dz * az, (dx * az - dz * ax).abs());
            if along >= 1 && across == 0 && t % 3 == 1 && (along as f32) <= w - 1.0 {
                return Some((self.trunk, true));
            }
            near |= along >= 1 && across <= 1;
        }
        if near { leaf } else { None }
    }

    /// A clump of stalks (bamboo): the middle one and about a third of those around it, each 0..3 shorter than
    /// `h` and topped with a leaf, with leaves beside it on its upper three layers.
    fn stalks(&self, h: i32, v: u32, dx: i32, dz: i32, z: i32) -> Option<(u16, bool)> {
        let r = self.radius - 1;
        let stalk = |x: i32, y: i32| -> Option<i32> {
            let here = (x, y) == (0, 0) || (x.abs() <= r && y.abs() <= r && hash(v, x, y, 5).is_multiple_of(3));
            here.then(|| (h - (hash(v, x, y, 6) % 4) as i32).max(1))
        };
        if let Some(top) = stalk(dx, dz) {
            return if z < top { Some((self.trunk, true)) } else if z == top { Some((self.leaves, false)) } else { None };
        }
        let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(a, b)| stalk(dx + a, dz + b).is_some_and(|top| z >= top - 3 && z < top));
        (beside && hash(v, dx, dz, z).is_multiple_of(2)).then_some((self.leaves, false))
    }
}

/// Whether a tree's cells take their early ways out: always, but for the test that holds them to the whole sum.
#[cfg(not(test))]
fn quick() -> bool {
    true
}
#[cfg(test)]
thread_local! { static WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cfg(test)]
fn quick() -> bool {
    !WHOLE.get()
}

/// A tree's limbs and clumps, built once for all its blocks (`Plant::shape_of`, ADR 0102).
pub(crate) enum Crown {
    None,
    Stone(Stone),
    Clumps(Clumps),
    Lens(Lens),
}
/// A formation's (`Plant::formation`): its half width and height over the ground, its way, its lean (blocks a block up), its parts.
pub(crate) struct Stone {
    r: f32,
    up: f32,
    way: [f32; 2],
    lean: f32,
    parts: [[f32; 4]; 7],
    n: usize,
}

impl Stone {
    /// The block at (dx, dz) columns from its middle, `z` layers over its sunk foot.
    fn block(&self, p: &Plant, h: i32, v: u32, dx: i32, dz: i32, z: i32) -> Option<(u16, bool)> {
        let (x, y, u) = (dx as f32, dz as f32, (z - SUNK) as f32 + 0.5);
        let Stone { r, up, way: [ax, ay], lean, .. } = *self;
        let parts = &self.parts[..self.n];
        // how far up it is, 0 at the ground to 1 at its top; under the ground as at it
        let t = (u / up).max(0.0);
        let (along, across) = (x * ax + y * ay, y * ax - x * ay);
        // a lump's outline: each quarter of the round pushed in or out by the hash, and by the layer
        let ragged = |k: i32| 0.8 + 0.4 * (hash(v, (dx > 0) as i32 * 2 + (dz > 0) as i32, k, 24) % 256) as f32 / 255.0;
        let (inside, cap) = match p.shape {
            Shape::Spire => {
                // (straight up from a wide foot, and to a point)
                let wide = r * (0.62 * (1.0 - t) + 0.38 * (1.0 - t).max(0.0).powi_same(4)) * ragged(z / 4) + 0.35;
                let (sx, sy) = (x - ax * lean * u.max(0.0), y - ay * lean * u.max(0.0));
                (sx * sx + sy * sy <= wide * wide, t > 0.72)
            }
            Shape::Boulder => {
                let c = [x / r, y / r, (u - 0.3 * up) / (0.75 * up)];
                (c[0] * c[0] + c[1] * c[1] + c[2] * c[2] <= 1.0 && parts.iter().all(|f| c[0] * f[0] + c[1] * f[1] + c[2] * f[2] <= f[3]), false)
            }
            Shape::Table => {
                let slab = (0.24 * up).max(1.6);
                let d = (x * x + y * y).sqrt();
                if u > up - slab {
                    // its slab, set a little to one side of the stem and thinner at its edge
                    let d = ((x - ax * 0.12 * r).powi_same(2) + (y - ay * 0.12 * r).powi_same(2)).sqrt();
                    (d <= r * 0.9 * ragged(0) && (u > up - slab + 1.0 || d < 0.7 * r), true)
                } else {
                    let waist = 0.3 + 0.35 * (2.0 * t - 1.0).powi_same(2);
                    (d <= (r * waist * ragged(1 + z / 3)).max(0.9), false)
                }
            }
            Shape::Shards => {
                let mut at = (false, false);
                for c in parts {
                    let k = u.max(0.0) / c[3];
                    if k <= 1.0 {
                        let (sx, sy) = (x - c[0] * c[2] * (0.25 + 0.75 * k), y - c[1] * c[2] * (0.25 + 0.75 * k));
                        // thick to near its tip, then to a point
                        let wide = (0.27 * r + 0.25) * (1.0 - ((k - 0.6) / 0.4).max(0.0)) + 0.3;
                        at.0 |= sx.abs() + sy.abs() <= wide * 1.25;
                        at.1 |= at.0 && k > 0.75;
                    }
                }
                at
            }
            Shape::Arch => {
                // half a ring in the plane of its way, thicker at its feet
                let (thick, mid) = (0.9 + 0.8 * (1.0 - t), r - 1.4);
                let e = ((along / mid).powi_same(2) + (u.max(0.0) / (up - 0.9)).powi_same(2)).sqrt();
                ((e - 1.0).abs() * mid.min(up) <= thick && across.abs() <= thick * ragged(z / 3), false)
            }
            Shape::Blades => {
                // (all of a world's run one way, as the sun cuts them: the row's hash turns none)
                let mut at = (false, false);
                for b in parts {
                    let k = 1.0 - ((x - b[1]) / b[2]).powi_same(2);
                    if (y - b[0]).abs() <= 0.5 && k > 0.0 {
                        let top = b[3] * k * (0.8 + 0.4 * (hash(v, dx, b[0] as i32, 25) % 256) as f32 / 255.0);
                        at.0 |= u <= top;
                        at.1 |= at.0 && u > top - 2.0;
                    }
                }
                at
            }
            _ => (false, false),
        };
        (inside && z <= h).then_some((if cap && p.cap != 0 { p.cap } else { p.stone }, true))
    }
}

/// A round tree's (`Plant::clumps`): the top clump, then two (one on a small crown) a limb.
pub(crate) struct Clumps {
    cr: f32,
    rim: f32,
    large: bool,
    top: [f32; 3],
    fork: i32,
    /// under this layer there is only the trunk, within a block of the foot
    bare: i32,
    base: [f32; 3],
    two: bool,
    n: usize,
    clumps: [([f32; 3], f32); 13],
    nc: usize,
    elbows: [[f32; 3]; 6],
}
/// A flat or droop tree's (`Plant::lens`): its lens and limbs as segments, and where each middle branch ends.
pub(crate) struct Lens {
    cr: f32,
    rim: f32,
    cv: f32,
    droop: bool,
    bend: f32,
    fork: i32,
    large: bool,
    leader: i32,
    segs: [([f32; 3], [f32; 3]); 24],
    ns: usize,
    ends: [[f32; 3]; 6],
    ne: usize,
}

/// cos(d 22.5 degrees) for d in 0..16, to four places (sin is cos four steps on): the limbs' directions.
const COS16: [f32; 16] = [1.0, 0.9239, 0.7071, 0.3827, 0.0, -0.3827, -0.7071, -0.9239, -1.0, -0.9239, -0.7071, -0.3827, 0.0, 0.3827, 0.7071, 0.9239];

/// Whether the segment from `a` to `b` passes through cell `c` (its middle). Plain arithmetic only, the same on
/// every platform.
fn on(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> bool {
    // (most cells of a crown are far from any one limb: turned down before the divisions)
    if quick() && (0..3).any(|i| a[i].max(b[i]) < c[i] - 0.501 || a[i].min(b[i]) > c[i] + 0.501) {
        return false;
    }
    // the segment's span inside the cell's cube, a hair larger so a segment through an edge or a corner takes
    // every cell there: the cells it passes are joined face to face (a limb steps out, then up)
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for i in 0..3 {
        let (min, max, d) = (c[i] - 0.501, c[i] + 0.501, b[i] - a[i]);
        if d == 0.0 {
            if a[i] < min || a[i] > max {
                return false;
            }
        } else {
            let (t0, t1) = ((min - a[i]) / d, (max - a[i]) / d);
            lo = lo.max(t0.min(t1));
            hi = hi.min(t0.max(t1));
        }
    }
    lo <= hi
}

/// A hash of a tree's own hash and a small cell, 24 bits.
fn hash(v: u32, a: i32, b: i32, c: i32) -> u32 {
    (crate::world::mix(((v as u64) << 32) | ((a & 0x3ff) as u64) << 20 | ((b & 0x3ff) as u64) << 10 | (c & 0x3ff) as u64) >> 40) as u32
}

/// Reads and checks the rows: plant names unique, heights 1..=TALLEST, radii 0..=REACH, blocks exist, shapes complete;
/// biome shares in 0..1 summing to at most 1; every plant named exists.
pub fn parse(text: &str) -> Result<Rows, String> {
    let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
    let block = |owner: &str, name: &Option<String>| -> Result<u16, String> {
        name.as_ref().map_or(Ok(0), |n| BLOCKS.placeable().find(|d| &d.name == n).map(|d| d.id).ok_or(format!("{owner}: no block '{n}'")))
    };
    let mut plants: Vec<Plant> = Vec::new();
    for p in f.plant {
        let who = format!("plant '{}'", p.name);
        if plants.iter().any(|q| q.name == p.name) {
            return Err(format!("{who}: named twice"));
        }
        if !(1 <= p.height[0] && p.height[0] <= p.height[1] && p.height[1] <= TALLEST) || !(0..=REACH).contains(&p.radius) {
            return Err(format!("{who}: height 1..={TALLEST}, radius 0..={REACH}"));
        }
        let (trunk, leaves) = (block(&who, &p.trunk)?, block(&who, &p.leaves)?);
        let (stone, cap) = (block(&who, &p.stone)?, block(&who, &p.cap)?);
        if p.shape.stone() != (stone != 0) || p.shape.stone() && (trunk | leaves != 0 || p.height[0] < SUNK + 2 || p.radius < 2) || cap != 0 && stone == 0 {
            return Err(format!("{who}: a formation is of stone (and a cap), {} or more tall and 2 or more in radius; a plant of its trunk and leaves", SUNK + 2));
        }
        let needs = match p.shape {
            s if s.stone() => true,
            Shape::Column => trunk != 0,
            Shape::Bush => leaves != 0,
            _ => trunk != 0 && leaves != 0,
        };
        if !needs {
            return Err(format!("{who}: a {:?} needs its trunk and leaves", p.shape));
        }
        let (fork, limbs, bare, depth) = (p.fork.unwrap_or(0.5), p.limbs.unwrap_or(3), p.bare.unwrap_or(0.2), p.depth.unwrap_or(1.5));
        if !(0.1..=0.9).contains(&fork) || !(1..=6).contains(&limbs) || !(0.0..=0.8).contains(&bare) || !(0.5..=4.0).contains(&depth) || p.warm.is_some_and(|t| !(-30.0..=40.0).contains(&t)) {
            return Err(format!("{who}: fork 0.1..0.9, limbs 1..6, bare 0..0.8, depth 0.5..4, warm -30..40 C"));
        }
        let forks = matches!(p.shape, Shape::Round | Shape::Flat | Shape::Droop);
        let lens = matches!(p.shape, Shape::Flat | Shape::Droop);
        if (!forks && (p.fork.is_some() || p.limbs.is_some() || p.thick)) || (!lens && p.depth.is_some()) || (p.shape != Shape::Cone && p.bare.is_some()) {
            return Err(format!("{who}: fork, limbs and thick are for round, flat and droop, depth for flat and droop, bare for cone"));
        }
        // a forked tree needs room under its crown (its layers clamp to 1..h-1), and a 2 x 2 trunk a radius of 2
        if forks && (p.height[0] < 3 || (p.thick && p.radius < 2)) {
            return Err(format!("{who}: a forked tree is 3 or more tall, and a thick one has a radius of 2 or more"));
        }
        // three sizes need three heights; a bush or a stalk has none
        let sized = p.radius > 0 && p.shape != Shape::Bush;
        if sized && p.height[1] - p.height[0] < 2 {
            return Err(format!("{who}: a tree's height spans at least three values, one for each size"));
        }
        // (its bearing leaves are named after its leaves, and the ripe ones say what they give)
        let fruit = match (p.bears, &p.leaves) {
            (None, _) => None,
            (Some(share), Some(l)) if share > 0.0 && share <= 1.0 => {
                let (ripe, unripe) = (block(&who, &Some(format!("ripe {l}")))?, block(&who, &Some(format!("unripe {l}")))?);
                if BLOCKS.get(ripe).is_none_or(|d| d.yields.is_none()) {
                    return Err(format!("{who}: 'ripe {l}' yields its fruit"));
                }
                Some(Fruit { ripe, unripe, share })
            }
            _ => return Err(format!("{who}: bears is the share of its leaves with fruit, over 0 to 1")),
        };
        plants.push(Plant { name: p.name, shape: p.shape, trunk, leaves, stone, cap, height: p.height, radius: p.radius, fork, limbs, bare, depth, thick: p.thick, warm: p.warm, fruit, since: p.since });
    }
    // Terra's biomes, then Luna's kinds of ground (`bake::luna`, ADR 0070), then Mars's (`bake::mars`), then the
    // giant's icy moon's (`bake::icy`), the later ones, the ground an impact melted (`life::MOLTEN`), and
    // Venus's (`bake::venus`), Mercury's (`bake::mercury`) and the table's worlds' (`bake::crusts`)
    let names: Vec<&str> = life::BIOMES.iter().map(|b| b.0).chain(crate::bake::luna::KINDS).chain(crate::bake::mars::KINDS).chain(crate::bake::icy::KINDS).chain(life::MORE.iter().map(|b| b.0)).chain(crate::bake::luna::MORE).chain(["molten plain"]).chain(crate::bake::venus::KINDS).chain(crate::bake::mercury::KINDS).chain(crate::bake::crusts::CRUSTS.iter().flat_map(|c| c.kinds.iter().map(|k| k.0))).collect();
    if f.biome.len() != names.len() {
        return Err(format!("{} biomes, the bakes make {}", f.biome.len(), names.len()));
    }
    let mut biomes = Vec::new();
    for (b, want) in f.biome.into_iter().zip(names) {
        let who = format!("biome '{}'", b.name);
        if b.name != want {
            return Err(format!("{who}: the bake's biome here is '{want}'"));
        }
        let ground = [block(&who, &Some(b.top))?, block(&who, &Some(b.band))?, block(&who, &Some(b.rock))?];
        let shares = |v: &[(String, f32)]| v.iter().all(|s| (0.0..=1.0).contains(&s.1)) && v.iter().map(|s| s.1).sum::<f32>() <= 1.0;
        if !shares(&b.patches) || !shares(&b.plants) {
            return Err(format!("{who}: shares lie in 0..1 and add up to at most 1"));
        }
        let patches = b.patches.iter().map(|(n, s)| Ok((block(&who, &Some(n.clone()))?, *s))).collect::<Result<_, String>>()?;
        let turf = match &b.turf {
            Some((n, h)) => Some((block(&who, &Some(n.clone()))?, *h)),
            None => None,
        };
        let plants = b.plants.iter().map(|(n, s)| Ok((plants.iter().position(|p| &p.name == n).ok_or(format!("{who}: no plant '{n}'"))?, *s))).collect::<Result<_, String>>()?;
        let rows = &*crate::clutter::CLUTTER;
        let mut clutter = Vec::new();
        for (list, plants) in [(&b.clutter, false), (&b.undergrowth, true)] {
            let key = if plants { "undergrowth" } else { "clutter" };
            if list.iter().any(|c| !(0.0..=100.0).contains(&c.1)) || list.iter().map(|c| c.1).sum::<f32>() > 100.0 {
                return Err(format!("{who}: {key} lies on 0..100 of 100 columns, adding up to at most 100"));
            }
            for (n, k) in list {
                let r = rows.iter().position(|r| &r.name == n).ok_or(format!("{who}: no clutter '{n}' in data/clutter.toml"))?;
                if (rows[r].kind == crate::clutter::Kind::Plant) != plants {
                    return Err(format!("{who}: '{n}' is in {key}, which lists {}", if plants { "plants" } else { "models (decoration and pick-ups)" }));
                }
                clutter.push((r, *k));
            }
        }
        biomes.push(Biome { name: b.name, ground, patches, snow_over: b.snow_over, turf, plants, clutter });
    }
    // each biome's plant intervals as `Biome::plant` accumulates them, to the bit
    let (mut tree_rolls, mut stone_rolls) = (Vec::new(), 0.0f32);
    for b in &biomes {
        let mut acc = 0.0f32;
        for &(p, share) in &b.plants {
            let lo = acc;
            acc += share;
            if plants[p].stem() != 0 {
                tree_rolls.push((lo, acc));
            }
            if plants[p].shape.stone() {
                stone_rolls = stone_rolls.max(acc);
            }
        }
    }
    Ok(Rows { plants, biomes, tree_rolls, stone_rolls })
}

/// Leaf decay reach: a leaf may lie up to this many steps from wood through leaves, through all 26 cells round
/// (`leaves.rs`); every crown lies within it (developer 2026-12-09: "like mc").
pub const LEAF_REACH: u32 = 6;

pub static ROWS: LazyLock<Rows> = LazyLock::new(|| parse(include_str!("../../../data/biomes.toml")).unwrap_or_else(|e| panic!("data/biomes.toml: {e}")));

#[cfg(test)]
mod tests {
    use super::*;

    /// A far forest cell names its leaves by their place among `Registry::cutouts`, which holds 255: one past it and its trees are gone from
    /// afar. Decoration drawn as models filled the list once (2026-12-26) and the fruit trees fell off.
    #[test]
    fn every_trees_leaves_are_seen_from_afar() {
        let far: Vec<u16> = crate::blocks::BLOCKS.cutouts().collect();
        for p in ROWS.plants.iter().filter(|p| p.trunk != 0 && p.leaves != 0) {
            let bears = p.fruit.iter().flat_map(|f| [f.ripe, f.unripe]);
            for l in std::iter::once(p.leaves).chain(bears) {
                assert!(far.contains(&l), "{} is not among the far leaves", crate::blocks::BLOCKS.get(l).unwrap().name);
            }
        }
    }

    /// The early ways out of a tree's cells leave every block of it as it was, for every plant at every height.
    #[test]
    fn a_trees_early_ways_out_change_no_block() {
        let mut blocks = 0;
        for p in &ROWS.plants {
            for (h, v) in (p.height[0]..=p.height[1]).flat_map(|h| (0..40u32).map(move |v| (h, v.wrapping_mul(0x9e3779b9)))) {
                for (dx, dz) in (-p.radius..=p.radius).flat_map(|x| (-p.radius..=p.radius).map(move |z| (x, z))) {
                    for z in 0..=h {
                        WHOLE.set(true);
                        let whole = p.block(h, v, dx, dz, z);
                        WHOLE.set(false);
                        assert_eq!(p.block(h, v, dx, dz, z), whole, "{} {h} tall, hash {v}, at {dx} {dz} {z}", p.name);
                        blocks += whole.is_some() as u32;
                    }
                }
            }
        }
        assert!(blocks > 10_000, "{blocks}");
    }

    #[test]
    fn the_data_file_has_every_biome_of_the_bake() {
        let r = &*ROWS;
        use crate::bake::mars;
        assert_eq!(r.biomes.len(), 15 + crate::bake::luna::KINDS.len() + mars::KINDS.len() + crate::bake::icy::KINDS.len() + life::MORE.len() + crate::bake::luna::MORE.len() + 1 + crate::bake::venus::KINDS.len() + crate::bake::mercury::KINDS.len() + crate::bake::crusts::CRUSTS.iter().map(|c| c.kinds.len()).sum::<usize>(), "Terra's 15, then Luna's kinds, then Mars's, then the icy moon's, then Terra's later ones, then Luna's");
        assert_eq!((life::MOLTEN as usize, r.biomes[life::MOLTEN as usize].name.as_str()), (crate::bake::venus::PLAIN as usize - 1, "molten plain"));
        // Venus's kinds after it: bare rock, nothing of Terra's life
        for (k, name) in crate::bake::venus::KINDS.iter().enumerate() {
            let row = &r.biomes[crate::bake::venus::PLAIN as usize + k];
            assert_eq!(&row.name, name);
            assert!(row.plants.is_empty() && row.clutter.is_empty() && row.snow_over.is_none(), "{name}: nothing of Terra's life");
        }
        assert_eq!(r.biomes[crate::bake::mercury::FIRST as usize].name, crate::bake::mercury::KINDS[0]);
        // Luna's later kinds (ADR 0330) after Terra's later biomes: nothing of Terra's life
        assert_eq!(crate::bake::luna::DARK_MANTLE as usize, life::ALL_BIOMES);
        for (k, name) in crate::bake::luna::MORE.iter().enumerate() {
            let row = &r.biomes[crate::bake::luna::DARK_MANTLE as usize + k];
            assert_eq!(&row.name, name);
            assert!(row.plants.is_empty() && row.clutter.is_empty() && (row.patches.is_empty() || *name == "lit rim"), "{name}: nothing of Terra's life");
        }
        // a lit rim (research feature 7): the highland's dust speckled with fresh, so it can be seen
        let rim = &r.biomes[crate::bake::luna::LIT_RIM as usize];
        assert_eq!((rim.ground[0], rim.patches.as_slice()), (BLOCKS.id("regolith"), [(BLOCKS.id("fresh regolith"), 0.5)].as_slice()));
        // Terra's later biomes (ADR 0329) from `life::BOG`, after the icy moon's: each with its plants or undergrowth
        assert_eq!(life::BOG as usize, crate::bake::icy::FROST as usize + 1);
        for (k, (name, _)) in life::MORE.iter().enumerate() {
            let row = &r.biomes[life::BOG as usize + k];
            assert_eq!(&row.name, name);
            assert!(!row.plants.is_empty() || !row.clutter.is_empty(), "{name}: Terra's life");
        }
        // the giant's icy moon's (step 6c): a dark lag over dirty ice over clean ice on its old plains, clean ice in
        // its young craters, dirty ice on the flowed-flat basins, frost where no sun reaches; nothing of Terra's life
        {
            use crate::bake::icy;
            assert_eq!(icy::PLAIN as usize, 15 + crate::bake::luna::KINDS.len() + mars::KINDS.len());
            for (k, name) in icy::KINDS.iter().enumerate() {
                let row = &r.biomes[icy::PLAIN as usize + k];
                assert_eq!(&row.name, name);
                // (its later worlds have standing shapes of ice)
                let rock = row.plants.iter().all(|&(p, _)| r.plants[p].shape.stone());
                assert!(rock && row.clutter.is_empty() && row.patches.is_empty() && row.snow_over.is_none(), "{name}: nothing of Terra's life");
            }
            let g = |k: u8, n: [&str; 3]| assert_eq!(r.biomes[k as usize].ground, n.map(|n| BLOCKS.id(n)), "{}", icy::KINDS[(k - icy::PLAIN) as usize]);
            g(icy::PLAIN, ["dark lag", "dusty ice", "ice"]);
            g(icy::FRESH, ["ice", "ice", "ice"]);
            g(icy::PALIMPSEST, ["dusty ice", "dusty ice", "ice"]);
            g(icy::FROST, ["frost", "dark lag", "ice"]);
        }
        for (k, name) in crate::bake::luna::KINDS.iter().enumerate() {
            assert_eq!(&r.biomes[crate::bake::luna::HIGHLAND as usize + k].name, name);
        }
        // Mars's ground (planet-model.md step 5b): no plants, clutter or patches; red dust on highlands, basalt sand on
        // young lava, pale clay over gypsum in old lake beds, breccia, water ice at the caps, frost in cold craters.
        for (k, name) in mars::KINDS.iter().enumerate() {
            let row = &r.biomes[mars::HIGHLAND as usize + k];
            assert_eq!(&row.name, name);
            assert!(row.plants.is_empty() && row.clutter.is_empty() && row.patches.is_empty() && row.snow_over.is_none(), "{name}: nothing of Terra's life");
        }
        let g = |k: u8, n: [&str; 3]| assert_eq!(r.biomes[k as usize].ground, n.map(|n| BLOCKS.id(n)), "{}", mars::KINDS[(k - mars::HIGHLAND) as usize]);
        g(mars::HIGHLAND, ["red dust", "mars regolith", "breccia"]);
        g(mars::PLAIN, ["red dust", "mars regolith", "basalt"]);
        g(mars::LAVA, ["basalt sand", "basalt", "basalt"]);
        g(mars::SHIELD, ["basalt sand", "mars regolith", "basalt"]);
        g(mars::SEDIMENT, ["clay", "gypsum", "gypsum"]);
        g(mars::CAP, ["ice", "dusty ice", "basalt"]);
        g(mars::FROST, ["frost", "mars regolith", "breccia"]);
        // Luna's ice (the developer, ADR 0070): under 1 m of dust where the sun never reaches
        let shadow = &r.biomes[crate::bake::luna::SHADOW as usize].ground;
        assert_eq!(shadow[..2], [BLOCKS.id("regolith"), BLOCKS.id("ice")]);
        let b = |i: u8| &r.biomes[i as usize];
        assert_eq!(b(life::DESERT).ground, [BLOCKS.id("sand"), BLOCKS.id("sand"), BLOCKS.id("stone")]);
        assert_eq!(b(life::TEMPERATE_FOREST).ground[0], BLOCKS.id("grass"));
        assert!(b(life::ICE).plants.is_empty() && b(life::ALPINE).plants.is_empty(), "no plants on ice or the heights");
        // the heights in zones (ADR 0327): turf low, scree over it, snow on the peaks; a stone patch at any height
        assert_eq!(b(life::ALPINE).top(0.9, 280.0), BLOCKS.id("snow"), "snow on the peaks");
        assert_eq!(b(life::ALPINE).top(0.9, 210.0), BLOCKS.id("gravel"), "scree under the snow");
        assert_eq!(b(life::ALPINE).top(0.9, 160.0), BLOCKS.id("tundra grass"), "turf on the lower heights");
        assert_eq!(b(life::ALPINE).top(0.1, 210.0), BLOCKS.id("stone"), "a stone patch");
        assert_eq!(b(life::ALPINE).top(0.1, 160.0), BLOCKS.id("stone"));
        let any = u8::MAX;
        let spruce = r.plants.iter().position(|p| p.name == "spruce").unwrap();
        assert_eq!(b(life::COLD_FOREST).plant(&r.plants, 0.01, any), Some(spruce));
        assert_eq!(b(life::COLD_FOREST).plant(&r.plants, 0.99, any), None);
    }

    /// Some trees' own hashes (`Foot::v`), spread over the bits.
    fn hashes() -> impl Iterator<Item = u32> {
        (0..256u64).map(|k| crate::world::mix(k * 0x9e37_79b9 + 1) as u32)
    }
    /// Every block of one tree: (dx, dz, z) -> (block, wood).
    fn tree(p: &Plant, h: i32, v: u32) -> std::collections::BTreeMap<(i32, i32, i32), (u16, bool)> {
        let mut out = std::collections::BTreeMap::new();
        for dx in -REACH - 1..=REACH + 1 {
            for dz in -REACH - 1..=REACH + 1 {
                for z in -1..=TALLEST + 1 {
                    if let Some(b) = p.block(h, v, dx, dz, z) {
                        out.insert((dx, dz, z), b);
                    }
                }
            }
        }
        out
    }

    /// ADR 0102: every block of every plant, at every height and 256 hashes, is what the code before the
    /// crown was built once a column made it (the hash pinned from that code, and again when the reed clumps went), and `column` is `block` per layer.
    #[test]
    fn plants_are_the_same_block_for_block() {
        let mut acc = 0u64;
        // (the rows pinned then: one added after, the rubber tree, is shaped by the same code)
        for p in ROWS.plants.iter().filter(|p| p.name != "rubber tree" && p.since == 0) {
            for h in p.height[0]..=p.height[1] {
                for v in hashes() {
                    for (k, (m, wood)) in tree(p, h, v) {
                        acc = crate::world::mix(acc ^ ((k.0 as u64 & 0xff) << 40 | (k.1 as u64 & 0xff) << 32 | (k.2 as u64 & 0xff) << 24 | (m as u64) << 1 | wood as u64));
                    }
                    for (dx, dz) in (-REACH - 1..=REACH + 1).flat_map(|a| (-REACH - 1..=REACH + 1).map(move |c| (a, c))) {
                        let mut col = Vec::new();
                        p.column(h, v, dx, dz, |z, b| col.push((z, b)));
                        let one: Vec<_> = (0..=h).filter_map(|z| p.block(h, v, dx, dz, z).map(|b| (z, b))).collect();
                        assert_eq!(col, one, "{} {h} {v} at {dx} {dz}", p.name);
                    }
                }
            }
        }
        assert_eq!(acc, 9631554617770750853, "the plants' blocks changed");
    }

    /// ADR 0092: a tree is a pure function of its height and hash, inside its footprint (its radius and its
    /// height), on its foot; trees of one species differ by their hash.
    #[test]
    fn plants_keep_to_their_reach_and_stand_on_a_trunk() {
        for p in ROWS.plants.iter().filter(|p| !p.shape.stone()) {
            let mut shapes = std::collections::BTreeSet::new();
            for h in p.height[0]..=p.height[1] {
                for v in hashes() {
                    let t = tree(p, h, v);
                    assert_eq!(t, tree(p, h, v), "{} is the same each time", p.name);
                    assert!(!t.is_empty(), "{} of {h}", p.name);
                    for (&(dx, dz, z), &(b, wood)) in &t {
                        assert!(dx.abs() <= p.radius && dz.abs() <= p.radius && (0..=h).contains(&z), "{} at {dx} {dz} {z}", p.name);
                        assert!(BLOCKS.solid(b));
                        assert!(if wood { b == p.trunk } else { b == p.leaves || p.fruit.is_some_and(|f| f.ripe == b) }, "{}", p.name);
                    }
                    assert!(p.block(h, v, 0, 0, 0).is_some(), "{} stands on its foot", p.name);
                    shapes.insert(format!("{t:?}"));
                }
            }
            if p.radius > 0 && p.shape != Shape::Bush {
                assert!(shapes.len() > (p.height[1] - p.height[0] + 1) as usize, "{}: trees of one height differ by their hash", p.name);
            }
        }
    }

    /// The standing shapes of the airless worlds: each inside its reach and height, of its own stone alone, a column
    /// at a time as block by block, every block joined to the ones sunk in the ground (no overhang floats; a leaning crystal goes up
    /// corner by corner),
    /// and no two alike.
    #[test]
    fn formations_stand_in_the_ground_in_one_piece() {
        let mut kinds = 0;
        for p in ROWS.plants.iter().filter(|p| p.shape.stone()) {
            kinds += 1;
            let mut shapes = std::collections::BTreeSet::new();
            for h in p.height[0]..=p.height[1] {
                for v in hashes() {
                    let t = tree(p, h, v);
                    let why = format!("{} of {h} ({v:x})", p.name);
                    for (&(dx, dz, z), &(b, _)) in &t {
                        assert!(dx.abs() <= p.radius && dz.abs() <= p.radius && (0..=h).contains(&z), "{why}: out of reach at {dx} {dz} {z}");
                        assert!(b == p.stone || b == p.cap, "{why}: {b}");
                    }
                    let mut todo: Vec<_> = t.keys().copied().filter(|k| k.2 < SUNK).collect();
                    let mut seen: std::collections::BTreeSet<_> = todo.iter().copied().collect();
                    while let Some(k) = todo.pop() {
                        for d in 0..27 {
                            let q = (k.0 + d % 3 - 1, k.1 + d / 3 % 3 - 1, k.2 + d / 9 - 1);
                            if t.contains_key(&q) && seen.insert(q) {
                                todo.push(q);
                            }
                        }
                    }
                    assert_eq!(seen.len(), t.len(), "{why}: a loose part");
                    assert!(t.keys().any(|k| k.2 >= SUNK + 1), "{why}: nothing over the ground");
                    for (dx, dz) in (-REACH - 1..=REACH + 1).flat_map(|a| (-REACH - 1..=REACH + 1).map(move |c| (a, c))) {
                        let mut col = Vec::new();
                        p.column(h, v, dx, dz, |z, b| col.push((z, b)));
                        let one: Vec<_> = (0..=h).filter_map(|z| p.block(h, v, dx, dz, z).map(|b| (z, b))).collect();
                        assert_eq!(col, one, "{why} at {dx} {dz}");
                    }
                    shapes.insert(format!("{t:?}"));
                }
            }
            assert!(shapes.len() > 40, "{}: {} shapes", p.name, shapes.len());
        }
        assert_eq!(kinds, 11);
    }

    /// The limbs' table is the rounded circle it stands for.
    #[test]
    fn the_limb_table_is_a_circle() {
        for (d, c) in COS16.iter().enumerate() {
            assert!((*c as f64 - (d as f64 * std::f64::consts::TAU / 16.0).cos()).abs() < 1e-4, "{d}");
        }
    }

    /// ADR 0092 (the overseer's winter stills: branch blocks that met only at corners floated off the trunk): a
    /// bare tree is one skeleton, every block of wood joined face to face to wood on the ground.
    #[test]
    fn the_wood_is_one_skeleton() {
        for p in ROWS.plants.iter().filter(|p| p.trunk != 0) {
            for h in p.height[0]..=p.height[1] {
                for v in hashes() {
                    let t = tree(p, h, v);
                    let wood: std::collections::BTreeSet<(i32, i32, i32)> = t.iter().filter(|b| b.1 .1).map(|b| *b.0).collect();
                    let mut seen: std::collections::BTreeSet<(i32, i32, i32)> = wood.iter().filter(|k| k.2 == 0).copied().collect();
                    let mut todo: Vec<(i32, i32, i32)> = seen.iter().copied().collect();
                    while let Some(k) = todo.pop() {
                        for n in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)].map(|d| (k.0 + d.0, k.1 + d.1, k.2 + d.2)) {
                            if wood.contains(&n) && seen.insert(n) {
                                todo.push(n);
                            }
                        }
                    }
                    let loose: Vec<_> = wood.difference(&seen).collect();
                    assert!(loose.is_empty(), "{} of {h} ({v:x}): wood joined to nothing by a face at {loose:?}", p.name);
                }
            }
        }
    }

    /// ADR 0092: no leaf hangs alone: each has a leaf or wood of its tree beside it (one of six faces), or the
    /// ground under it (a shrub).
    #[test]
    fn every_leaf_touches_a_leaf_or_a_branch() {
        for p in &ROWS.plants {
            for h in p.height[0]..=p.height[1] {
                for v in hashes() {
                    let t = tree(p, h, v);
                    for (&(x, y, z), &(_, wood)) in &t {
                        let touches = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)].iter().any(|d| t.contains_key(&(x + d.0, y + d.1, z + d.2)));
                        assert!(wood || touches || z == 0, "{} of {h} ({v:x}): a lone leaf at {x} {y} {z}", p.name);
                    }
                }
            }
        }
    }

    /// ADR 0092: every leaf of a tree that loses its leaves lies within two blocks of its wood on each axis, so a bare
    /// crown is a skeleton, no twig far from one.
    #[test]
    fn every_leaf_of_a_bare_crown_is_near_its_wood() {
        for n in ["broadleaf", "oak", "birch", "willow"] {
            let p = ROWS.plants.iter().find(|p| p.name == n).unwrap();
            assert!(BLOCKS.get(p.leaves).is_some_and(|d| d.seasons.is_some()), "{n} loses its leaves");
            for h in p.height[0]..=p.height[1] {
                for v in hashes() {
                    let t = tree(p, h, v);
                    let wood: Vec<(i32, i32, i32)> = t.iter().filter(|b| b.1 .1).map(|b| *b.0).collect();
                    for (&(x, y, z), _) in t.iter().filter(|b| !b.1 .1) {
                        let near = wood.iter().any(|w| (w.0 - x).abs() <= 2 && (w.1 - y).abs() <= 2 && (w.2 - z).abs() <= 2);
                        assert!(near, "{n} of {h} ({v:x}): the leaf at {x} {y} {z} is over two blocks from wood");
                    }
                }
            }
        }
    }

    /// ADR 0092: a forked crown is at least three times its trunk's width at every size, seven blocks or more on a
    /// large tree; a trunk is 2 x 2 only on a large tree.
    #[test]
    fn crowns_are_wide_for_their_trunks() {
        for p in ROWS.plants.iter().filter(|p| matches!(p.shape, Shape::Round | Shape::Flat | Shape::Droop)) {
            for h in p.height[0]..=p.height[1] {
                for v in hashes().take(64) {
                    let t = tree(p, h, v);
                    let trunk = t.iter().filter(|(k, b)| b.1 && k.2 == 0).count();
                    let large = p.size(h) == 2;
                    assert!(trunk == 1 || (trunk == 4 && large), "{} of {h}: a trunk of {trunk} blocks", p.name);
                    let leaves: Vec<(i32, i32, i32)> = t.iter().filter(|b| !b.1 .1).map(|b| *b.0).collect();
                    let span = |f: fn(&(i32, i32, i32)) -> i32| leaves.iter().map(f).max().unwrap() - leaves.iter().map(f).min().unwrap() + 1;
                    let wide = span(|k| k.0).min(span(|k| k.1));
                    let width = if trunk == 4 { 2 } else { 1 };
                    assert!(wide >= 3 * width && (!large || wide >= 7), "{} of {h} ({v:x}): a crown {wide} wide on a trunk {width} wide", p.name);
                    // not a sheet: most leaves have the crown (leaf or wood) over or under them
                    let thick = leaves.iter().filter(|k| t.contains_key(&(k.0, k.1, k.2 + 1)) || t.contains_key(&(k.0, k.1, k.2 - 1))).count();
                    assert!(p.shape == Shape::Flat || thick * 3 >= leaves.len() * 2, "{} of {h}: a crown over a block thick ({thick} of {} leaves)", p.name, leaves.len());
                    // a dome, not a ball on a pole: no taller than it is wide (a willow's strands aside)
                    let tall = span(|k| k.2);
                    assert!(p.shape == Shape::Droop || tall <= wide, "{} of {h} ({v:x}): a crown {tall} tall and {wide} wide", p.name);
                }
            }
        }
    }

    /// ADR 0092: trees fork into branches inside and under the crown, conifers stand in tiers with gaps, and a
    /// species comes in three sizes whose crowns widen with them.
    #[test]
    fn trees_branch_in_tiers_and_sizes() {
        let named = |n: &str| ROWS.plants.iter().find(|p| p.name == n).unwrap_or_else(|| panic!("no plant {n}"));
        for n in ["broadleaf", "oak", "birch", "jungle tree", "acacia", "willow", "spruce", "pine"] {
            let p = named(n);
            let branched = hashes().filter(|&v| tree(p, p.height[1], v).iter().any(|(&(x, y, _), &(_, wood))| wood && (x, y) != (0, 0))).count();
            assert!(branched * 4 >= hashes().count() * 3, "{n}: most large ones branch ({branched})");
            let wide = |h: i32| hashes().map(|v| tree(p, h, v).keys().map(|k| k.0.abs().max(k.1.abs())).max().unwrap()).max().unwrap();
            assert!(wide(p.height[0]) < wide(p.height[1]), "{n}: a small crown is narrower than a large one");
            assert_eq!(p.size(p.height[0]), 0);
            assert_eq!(p.size(p.height[1]), 2);
        }
        for n in ["spruce", "pine"] {
            let p = named(n);
            for v in hashes() {
                let t = tree(p, p.height[1], v);
                let leafy = |z: i32| t.iter().any(|(k, b)| k.2 == z && !b.1);
                let layers: Vec<i32> = (0..=p.height[1]).filter(|&z| leafy(z)).collect();
                let gaps = layers.windows(2).filter(|w| w[1] - w[0] > 1).count();
                assert!(gaps >= 2, "{n} ({v:x}): tiers with gaps, leaves on {layers:?}");
                assert!(layers[0] as f32 >= p.bare * p.height[1] as f32 - 1.0, "{n}: bare under {}", layers[0]);
            }
        }
        // a willow's rim hangs low, a palm's fronds spread from its top, bamboo stands in a clump of stalks
        let w = named("willow");
        let bare = hashes().find(|&v| !tree(w, w.height[1], v).iter().any(|(k, b)| !b.1 && k.2 <= w.height[1] / 2 && (k.0, k.1) != (0, 0)));
        assert!(bare.is_none(), "a willow hangs ({bare:x?})");
        let palm = named("palm");
        let t = tree(palm, palm.height[1], 1);
        assert!(t.iter().filter(|(k, b)| !b.1 && k.2 >= palm.height[1] - 1).count() >= 8 && t.iter().all(|(k, b)| b.1 || k.2 >= palm.height[1] - 1), "fronds only at the top");
        // a bush is low and wide: one layer, two or three blocks across (the overseer: not a pillar)
        let shrub = named("shrub");
        for v in hashes() {
            let t = tree(shrub, shrub.height[1], v);
            assert!(t.keys().all(|k| k.2 == 0) && t.len() >= 2 && t.keys().any(|k| k.0 != 0 || k.1 != 0), "a low, wide bush ({v:x}): {:?}", t.keys());
            // lopsided: not a square, and often longer one way than the other
            assert!(!(-1..=1).all(|x| (-1..=1).all(|y| t.contains_key(&(x, y, 0)))), "a square bush ({v:x})");
        }
        let span = |t: &std::collections::BTreeMap<(i32, i32, i32), (u16, bool)>| {
            let f = |g: fn(&(i32, i32, i32)) -> i32| t.keys().map(g).max().unwrap() - t.keys().map(g).min().unwrap() + 1;
            f(|k| k.0).max(f(|k| k.1))
        };
        assert!(hashes().filter(|&v| span(&tree(shrub, shrub.height[1], v)) == 4).count() >= 32, "a bush with a second clump, four across, now and then");
        let bamboo = named("bamboo");
        assert!(hashes().any(|v| tree(bamboo, bamboo.height[1], v).iter().filter(|(k, b)| b.1 && k.2 == 0).count() >= 3), "a clump of stalks");
    }

    /// Leaf decay: every leaf a tree grows lies within `LEAF_REACH` steps (of the 26 round) through its leaves of its
    /// wood, so none of a whole tree falls.
    #[test]
    fn every_crown_lies_within_the_leaf_reach() {
        for p in ROWS.plants.iter().filter(|p| crate::blocks::BLOCKS.get(p.leaves).is_some_and(|d| d.name.ends_with(" leaves"))) {
            for h in p.height[0]..=p.height[1] {
                for v in hashes().take(32) {
                    let t = tree(p, h, v);
                    let leaf = |k: &(i32, i32, i32)| t.get(k).is_some_and(|(_, w)| !w);
                    let mut near: std::collections::BTreeMap<(i32, i32, i32), u32> = std::collections::BTreeMap::new();
                    let mut ring: Vec<(i32, i32, i32)> = t.iter().filter(|(_, (_, w))| *w).map(|(k, _)| *k).collect();
                    for step in 1..=LEAF_REACH {
                        let mut next = Vec::new();
                        for (x, y, z) in ring {
                            for n in (-1..=1).flat_map(|a| (-1..=1).flat_map(move |b| (-1..=1).map(move |c| (x + a, y + b, z + c)))) {
                                if leaf(&n) && !near.contains_key(&n) {
                                    near.insert(n, step);
                                    next.push(n);
                                }
                            }
                        }
                        ring = next;
                    }
                    let far = t.keys().filter(|k| leaf(k) && !near.contains_key(k)).count();
                    assert_eq!(far, 0, "{} {h} {v}: {far} leaves past the reach", p.name);
                }
            }
        }
    }

    /// ADR 0092: the new species, each with its own log and leaves, in botanically sensible biomes.
    #[test]
    fn the_species_grow_in_their_biomes() {
        let r = &*ROWS;
        let grows = |biome: u8, plant: &str| r.biomes[biome as usize].plants.iter().any(|&(i, s)| r.plants[i].name == plant && s > 0.0);
        for (plant, log, leaves) in [("birch", "birch log", "birch leaves"), ("oak", "oak log", "oak leaves"), ("pine", "pine log", "pine leaves"), ("willow", "willow log", "willow leaves"), ("palm", "palm log", "palm leaves"), ("rubber tree", "rubber log", "rubber leaves"), ("bamboo", "bamboo", "bamboo leaves")] {
            let p = r.plants.iter().find(|p| p.name == plant).unwrap_or_else(|| panic!("no plant {plant}"));
            assert_eq!((p.trunk, p.leaves), (BLOCKS.id(log), BLOCKS.id(leaves)), "{plant}");
        }
        for (biome, plant) in [(life::COLD_FOREST, "birch"), (life::COLD_FOREST, "pine"), (life::COLD_FOREST, "spruce"), (life::TEMPERATE_FOREST, "oak"), (life::TEMPERATE_FOREST, "willow"), (life::WETLAND, "oak"), (life::WETLAND, "willow"), (life::BEACH, "palm"), (life::RAIN_FOREST, "palm"), (life::RAIN_FOREST, "bamboo"), (life::RAIN_FOREST, "jungle tree"), (life::SAVANNA, "acacia"), (life::TEMPERATE_FOREST, "broadleaf")] {
            assert!(grows(biome, plant), "{plant} in {}", r.biomes[biome as usize].name);
        }
        let palm = r.plants.iter().find(|p| p.name == "palm").unwrap();
        assert!(palm.warm.is_some_and(|t| t >= 15.0), "palms only where it is warm");
        assert!(!grows(life::COLD_FOREST, "palm") && !grows(life::RAIN_FOREST, "pine") && !grows(life::DESERT, "oak"));
    }

    /// The fruit trees (generation 38): a world from before grows none of them and every other plant where it always did, and
    /// each stands in some biome of a new one.
    #[test]
    fn fruit_trees_grow_only_in_new_worlds() {
        let (r, new) = (&*ROWS, crate::world::ORCHARDS);
        let mut met = std::collections::BTreeSet::new();
        for b in &r.biomes {
            for roll in (0..4000).map(|k| k as f32 / 4000.0) {
                let (old, now) = (b.plant(&r.plants, roll, new - 1), b.plant(&r.plants, roll, new));
                assert!(old.is_none() || old == now, "{} at {roll}: {old:?}", b.name);
                if let Some(p) = now.filter(|_| old.is_none()).map(|p| &r.plants[p]) {
                    assert_eq!(p.since, new, "{} in {}", p.name, b.name);
                    met.insert(p.name.as_str());
                }
            }
        }
        assert_eq!(met.into_iter().collect::<Vec<_>>(), ["apple tree", "banana plant", "cherry tree", "date palm", "mango tree", "orange tree"]);
    }

    /// Every fruit tree bears: each of 40 has some ripe leaves, on a round crown fewer than plain ones; and nine in ten have fruit
    /// that a player on the ground beside the trunk reaches (`items::BENCH_REACH` from the feet to the block's middle).
    #[test]
    fn every_fruit_tree_bears() {
        for p in ROWS.plants.iter().filter(|p| p.fruit.is_some()) {
            let (f, mut reached) = (p.fruit.unwrap(), 0);
            for v in 0..40u32 {
                let (v, h) = (v.wrapping_mul(0x9E37_79B9), p.height[0] + v as i32 % (p.height[1] - p.height[0] + 1));
                let (mut ripe, mut plain, mut low) = (0, 0, f32::MAX);
                for (dx, dy) in (-REACH..=REACH).flat_map(|x| (-REACH..=REACH).map(move |y| (x, y))) {
                    for dz in 0..=TALLEST {
                        match p.block(h, v, dx, dy, dz) {
                            Some((m, _)) if m == f.ripe => {
                                ripe += 1;
                                // (standing under it, or a block beside the trunk)
                                let away = if (dx, dy) == (0, 0) { 1.0 } else { 0.0 };
                                low = low.min(glam::Vec2::new(away, dz as f32 + 0.5).length());
                            }
                            Some((m, _)) if m == p.leaves => plain += 1,
                            _ => {}
                        }
                    }
                }
                assert!(ripe >= 1 && (ripe < plain || p.shape == Shape::Palm), "{} {h} high: {ripe} ripe, {plain} plain", p.name);
                reached += (low <= crate::items::BENCH_REACH as f32) as u32;
            }
            assert!(reached >= 36, "{}: fruit in reach on {reached} of 40", p.name);
        }
    }

    #[test]
    fn bad_rows_are_refused() {
        // A checkout on Windows may give the file CRLF line ends; the rows below are written with LF.
        let good = &include_str!("../../../data/biomes.toml").replace("\r\n", "\n");
        assert!(parse(good).is_ok());
        for (from, to, why) in [
            ("height = [7, 14]", "height = [7, 40]", "too tall"),
            ("radius = 3\nbare = 0.15", "radius = 9\nbare = 0.15", "too wide"),
            ("leaves = \"spruce leaves\"", "leaves = \"cheese\"", "no such block"),
            ("[\"spruce\", 0.32]", "[\"spruce\", 0.99]", "shares over 1"),
            ("[\"spruce\", 0.32]", "[\"baobab\", 0.2]", "no such plant"),
            ("fork = 0.35", "fork = 1.5", "a fork over the top"),
            ("warm = 15.0", "warm = nan", "warm not a number"),
            ("bare = 0.55", "bare = 0.55\nfork = 0.5", "a fork on a cone"),
            ("height = [5, 10]\nradius = 6", "height = [8, 9]\nradius = 6", "too few heights for three sizes"),
            ("depth = 0.8", "depth = 9.0", "a crown too deep"),
            ("limbs = 4\nthick", "limbs = 4\ndepth = 2.0\nthick", "a depth that does nothing on a round crown"),
            ("leaves = \"willow leaves\"
height = [6, 10]", "leaves = \"willow leaves\"
height = [1, 10]", "a forked tree too short to fork"),
            ("leaves = \"willow leaves\"
height = [6, 10]
radius = 5", "leaves = \"willow leaves\"
height = [6, 10]
radius = 1", "a 2 x 2 trunk wider than its radius"),
            ("bare = 0.55", "bare = 0.55\nthick = true", "a thick cone"),
            ("limbs = 4\nthick", "limbs = 9\nthick", "too many limbs"),
            ("name = \"tundra\"", "name = \"steppe\"", "not the bake's biome"),
            ("name = \"cactus\"\nshape = \"column\"\ntrunk = \"cactus\"", "name = \"cactus\"\nshape = \"column\"", "a column with no trunk"),
        ] {
            assert!(good.contains(from), "{why}: the test's text is gone");
            assert!(parse(&good.replacen(from, to, 1)).is_err(), "{why}");
        }
    }
}
