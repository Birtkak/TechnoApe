//! Clutter (docs/design/clutter-and-pickups.md, ADR 0082): the small things on the ground, a pure function of the
//! seed, the column and the season, drawn as still box models in the chunk's mesh (ADR 0068, 0081). Nothing is
//! stored for them; a column with an edit has none. Small plants are rows too (ADR 0091): painted flat planes
//! crossed in the cell, placed the same way, scaled by the Vegetation setting, swayed and tinted by the shader.
use crate::same::Same;
use crate::models::Model;
use crate::palette::Palette;
use crate::world::{mix, pidx, unit, Block, Body, HeightTile, Key, World, CS, P};
use glam::IVec3;
use serde::Deserialize;
use std::sync::LazyLock;

/// The seasons a row names, in `sky::season_at`'s order.
pub const SEASONS: [&str; 4] = ["spring", "summer", "autumn", "winter"];
/// A model's alternates: `<name>.1.toml` to `.4`, beside `<name>.toml`.
pub const ALTERNATES: usize = 4;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Taken by hand (7b): the server answers for it; one that gives nothing is broken (fallen leaves).
    Pickup,
    /// crossed painted planes (ADR 0091), thinned by the Vegetation setting
    Plant,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Near {
    /// Within `TREE` columns of a standing trunk.
    Tree,
    /// Not near a trunk.
    Open,
}
/// How near a trunk `near = "tree"` is, in columns.
pub const TREE: i32 = 3;
/// The farthest a row's `water` may reach, columns (a face's own columns; a bank and its gravel bar).
pub const WATER_MAX: i32 = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    clutter: Vec<RawRow>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRow {
    name: String,
    kind: Kind,
    #[serde(default)]
    gives: Option<(String, u16)>,
    on: Vec<String>,
    #[serde(default)]
    near: Option<Near>,
    #[serde(default)]
    season: Vec<String>,
    #[serde(default = "yes")]
    tropics: bool,
    #[serde(default)]
    regrow: Option<String>,
    #[serde(default)]
    planes: Option<u8>,
    #[serde(default)]
    looks: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(default)]
    wades: bool,
    #[serde(default)]
    water: Option<i32>,
    #[serde(default)]
    over: Vec<String>,
    #[serde(default)]
    least: Option<u16>,
    #[serde(default)]
    wild: bool,
    #[serde(default)]
    glow: bool,
    #[serde(default)]
    grounded: bool,
    #[serde(default)]
    cave: Option<crate::grotto::Cave>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub kind: Kind,
    /// A pick-up's item by name and how many: a name, not an id, since the items' rows read the minerals' and
    /// rocks', which read the biomes', which read these (`item` resolves it; a test holds every name to a row).
    pub gives: Option<(String, u16)>,
    /// The ground blocks it lies on.
    pub on: Vec<u16>,
    pub near: Option<Near>,
    /// A bit per season it is there (`SEASONS`), all four when the row names none.
    pub seasons: u8,
    /// Whether it is there near the equator, where there are no seasons (`NO_SEASON`): all but what a season leaves behind (fallen leaves).
    pub tropics: bool,
    /// A pick-up taken comes back the next year (absent: never, a stone).
    pub regrow: bool,
    /// And sooner, some days after it was taken, while its season lasts: the server says when (`BACK`).
    pub soon: bool,
    /// a plant's crossed planes (2 to 4); 0 for a model
    pub planes: u8,
    /// a plant's other paintings `<name>.<look>.png` and the parts of the year (`part`, a bit each) they show in
    pub looks: Vec<(String, u8)>,
    /// a plant that also stands in fresh water up to `WADE` deep (reeds)
    pub wades: bool,
    /// Where it lies, besides its ground (ADR 0097): within this many columns of water (a river, a lake, the
    /// sea), or over one of `over`'s rocks (the rock under the soil band). Neither set: anywhere its ground is.
    pub water: Option<i32>,
    pub over: Vec<u16>,
    /// A pick-up that gives between this many and `gives`' count, by the thing's own roll (`Row::count`; a wild
    /// potato's 1 to 3); `gives`' count when the row names none.
    pub least: u16,
    /// A wild crop (ADR 0285): rolled apart from the old rows, by a hash and at a rate of its own (`wild`), so
    /// adding one moves no other thing of any world.
    pub wild: bool,
    /// Its bright texels give their own light (`GLOW`).
    pub glow: bool,
    /// It takes the colour of some grounds (`ground_colour`).
    pub grounded: bool,
    /// It grows in caves, not on the ground (`grotto`).
    pub cave: Option<crate::grotto::Cave>,
}

fn yes() -> bool {
    true
}

/// Reads and checks the rows: names unique, ground blocks and items that exist, at least one of what a row gives,
/// seasons by name, `regrow` "year" or "days" on a pick-up only.
pub fn parse(text: &str) -> Result<Vec<Row>, String> {
    let f: Raw = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut out: Vec<Row> = Vec::new();
    for r in f.clutter {
        let who = format!("clutter '{}'", r.name);
        if out.iter().any(|o| o.name == r.name) {
            return Err(format!("{who}: named twice"));
        }
        let on = r.on.iter().map(|n| crate::blocks::BLOCKS.placeable().find(|d| &d.name == n).map(|d| d.id).ok_or(format!("{who}: no block '{n}'"))).collect::<Result<Vec<_>, _>>()?;
        let gives = match (&r.gives, r.kind) {
            (Some((n, k)), Kind::Pickup | Kind::Plant) if *k >= 1 => Some((n.clone(), *k)),
            // (no fake clutter: a plant is cut for what it gives, so a plant that gives nothing is not in the data)
            (None, Kind::Plant) => return Err(format!("{who}: a plant gives an item and at least one")),
            (None, _) => None,
            _ => return Err(format!("{who}: gives an item and at least one")),
        };
        let mut seasons = if r.season.is_empty() { 15 } else { 0 };
        for s in &r.season {
            seasons |= 1 << SEASONS.iter().position(|n| n == s).ok_or(format!("{who}: no season '{s}'"))?;
        }
        let (regrow, soon) = match (r.regrow.as_deref(), r.kind) {
            (None, _) => (false, false),
            (Some("year"), Kind::Pickup) => (true, false),
            (Some("days"), Kind::Pickup) => (true, true),
            _ => return Err(format!("{who}: regrow is \"year\" or \"days\", on a pick-up")),
        };
        if r.water.is_some_and(|w| !(1..=WATER_MAX).contains(&w)) {
            return Err(format!("{who}: water is 1 to {WATER_MAX} columns"));
        }
        let over = r.over.iter().map(|n| crate::blocks::BLOCKS.placeable().find(|d| &d.name == n).map(|d| d.id).ok_or(format!("{who}: no rock '{n}'"))).collect::<Result<Vec<_>, _>>()?;
        let planes = match (r.planes, r.kind) {
            (None, Kind::Plant) => 2,
            (Some(n @ 2..=4), Kind::Plant) => n,
            (None, _) => 0,
            _ => return Err(format!("{who}: planes are 2 to 4, on a plant")),
        };
        if !r.looks.is_empty() && r.kind != Kind::Plant {
            return Err(format!("{who}: looks are a plant's"));
        }
        if r.wades && r.kind != Kind::Plant {
            return Err(format!("{who}: wades is a plant's"));
        }
        let most = gives.as_ref().map_or(0, |g| g.1);
        let least = r.least.unwrap_or(most);
        if r.least.is_some() && !(r.kind == Kind::Pickup && (1..=most).contains(&least)) {
            return Err(format!("{who}: least is a pick-up's, 1 to its count"));
        }
        if r.wild && r.kind != Kind::Pickup {
            return Err(format!("{who}: wild is a pick-up's"));
        }
        if let Some(c) = &r.cave {
            c.check().map_err(|e| format!("{who}: {e}"))?;
            if r.kind != Kind::Pickup || seasons != 15 || r.near.is_some() || r.water.is_some() || r.wild || !over.is_empty() {
                return Err(format!("{who}: a cave's row is a pick-up of the whole year, with no near, water, over or wild"));
            }
        }
        let mut looks = Vec::new();
        for (n, parts) in &r.looks {
            let mut m = 0u8;
            for p in parts {
                m |= part_bits(p).ok_or(format!("{who}: look '{n}': no part of the year '{p}' (a season, or early or late one)"))?;
            }
            looks.push((n.clone(), m));
        }
        out.push(Row { name: r.name, kind: r.kind, gives, on, near: r.near, seasons, tropics: r.tropics, regrow, soon, planes, looks, wades: r.wades, water: r.water, over, least, wild: r.wild, glow: r.glow, grounded: r.grounded, cave: r.cave });
    }
    Ok(out)
}

impl Row {
    /// Whether it is there in `season` (`season`'s: 0..4, or `NO_SEASON`).
    pub fn grows(&self, season: u8) -> bool {
        if season == NO_SEASON { self.tropics } else { self.seasons >> season & 1 == 1 }
    }

    /// A pick-up's item id and how many (None when it gives nothing, or an item name no row has).
    pub fn item(&self) -> Option<(u16, u16)> {
        self.gives.as_ref().and_then(|(n, k)| Some((crate::items::ITEMS.named(n)?, *k)))
    }

    /// How many the thing of hash `h` gives: `least` to `gives`' count by a roll of its own, the same every time
    /// it is asked (the server's take and the save agree).
    pub fn count(&self, h: u64) -> u16 {
        let most = self.gives.as_ref().map_or(0, |g| g.1);
        self.least + (mix(h ^ COUNT_ROLL) % (most - self.least.min(most) + 1) as u64) as u16
    }
}
const COUNT_ROLL: u64 = 0xc0_0a7_0000_0001;

pub static CLUTTER: LazyLock<Vec<Row>> = LazyLock::new(|| parse(include_str!("../../../data/clutter.toml")).unwrap_or_else(|e| panic!("data/clutter.toml: {e}")));

/// What lies on a column: its row and the hash that picks its alternate, turn and place in the cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thing {
    pub row: usize,
    pub h: u64,
}
impl Thing {
    /// Its alternate of `n`, its turn in sixteenths, its place in the cell (two numbers 0..16).
    pub fn shape(&self, n: usize) -> (usize, u32, u32, u32) {
        let h = self.h;
        (((h >> 16) % n.max(1) as u64) as usize, (h >> 24) as u32 & 15, (h >> 28) as u32 & 15, (h >> 32) as u32 & 15)
    }
}

/// Model on column (face, i, j) of a body with `seed`, `biome` and top block `ground`, in `season` (0..4, or `NO_SEASON`): one roll
/// over the biome's pick-ups for that ground at their weights, nothing if out of season. A cell holds one row in every
/// season, so the taken mark is the cell's and autumn leaves never hide a summer flint (review 2026-12-01). `trees`:
/// trunks near the column. Plants roll apart (`plant`).
#[allow(clippy::too_many_arguments)]
pub fn pick(body: &Body, seed: u64, face: u8, i: i32, j: i32, biome: u8, ground: u16, season: u8, trees: &[(i32, i32)]) -> Option<Thing> {
    any_season(body, seed, face, i, j, biome, ground, trees).filter(|t| CLUTTER[t.row].grows(season))
}

/// `pick` whatever the season: the one row the column holds over the year.
#[allow(clippy::too_many_arguments)]
fn any_season(body: &Body, seed: u64, face: u8, i: i32, j: i32, biome: u8, ground: u16, trees: &[(i32, i32)]) -> Option<Thing> {
    if body.flat() {
        return None;
    }
    let h = roll(seed, face, i, j);
    // a sample over an ore body first: it lies on any ground (ADR 0138)
    if let Some(t) = sample(body, seed, face, i, j) {
        return Some(t);
    }
    // a model's place rule (ADR 0097: near water, over a rock) last
    let b = crate::biomes::ROWS.biomes.get(biome as usize)?;
    let keep = |t: &Thing| wet_or_over(body, face, i, j, &CLUTTER[t.row]);
    // (a wild row's own place first: shells rolled away from water must not hide the flint there)
    // (a pick-up's season is not asked in `choose`)
    wild(h, i, j, &b.clutter, ground, trees).filter(keep).or_else(|| choose(h, &[(Kind::Pickup, 1.0)], i, j, &b.clutter, ground, 0, trees).filter(keep))
}

/// Plant `grows` (`plant`'s), as drawn and cut (ADR 0147): in fresh water (`wet`) only a wading one, and none on a
/// column holding a pick-up (`any`, `any_season`'s) that gives something (in season or not, taken or not); cutting it
/// would hide that pick-up for good, a fake grass (developer, 2026-12-06).
fn stands(grows: Option<Thing>, any: Option<Thing>, wet: bool) -> Option<Thing> {
    grows.filter(|g| if wet { CLUTTER[g.row].wades } else { any.is_none_or(|p| CLUTTER[p.row].gives.is_none()) })
}

/// Per mineral kind (`ore::MINERALS`), the pick-up row that gives its `sample`: the row of a sample lying on
/// the ground over its bodies (ADR 0138).
pub static SAMPLES: LazyLock<Vec<Option<usize>>> = LazyLock::new(|| {
    let gives = |s: &String| CLUTTER.iter().position(|r| r.kind == Kind::Pickup && r.gives.as_ref().is_some_and(|g| &g.0 == s));
    crate::ore::MINERALS.kinds.iter().map(|k| k.sample.as_ref().map(|s| gives(s).unwrap_or_else(|| panic!("data/clutter.toml: no pick-up gives '{s}', kind '{}''s sample", k.name)))).collect()
});

/// The sample lying on column (face, i, j), if one does: a roll per body whose spread (`OreBody::spread`)
/// covers it, against `1 - q` over `ore::SAMPLE_EVERY_M2`, so densest over the middle and none at the rim.
pub fn sample(body: &Body, seed: u64, face: u8, i: i32, j: i32) -> Option<Thing> {
    let h = roll(seed, face, i, j);
    body.tile_ores(face, i.div_euclid(CS), j.div_euclid(CS)).iter().find_map(|&k| {
        let o = &body.ores[k as usize];
        let row = SAMPLES[o.kind as usize]?;
        let q = o.spread(i, j)?;
        ((unit(mix(h ^ SAMPLE_ROLL ^ k as u64)) as f64) < (1.0 - q) / crate::ore::SAMPLE_EVERY_M2).then_some(Thing { row, h })
    })
}
const SAMPLE_ROLL: u64 = 0x5a3b_1e00_0063;

/// The wild crop on the column (ADR 0285), if one is: a roll of its own (`WILD_ROLL`) over the biome's wild rows
/// that fit the ground (in season or not, as `pick`), each at its weight, and the `near` rule. Apart from
/// `choose`, which never counts a wild row, so listing one moved no other thing of any world.
fn wild(h: u64, i: i32, j: i32, list: &[(usize, f32)], ground: u16, trees: &[(i32, i32)]) -> Option<Thing> {
    let rows = &*CLUTTER;
    let mut u = unit(mix(h ^ WILD_ROLL));
    let &(row, _) = list.iter().filter(|c| rows[c.0].wild && rows[c.0].on.contains(&ground)).find(|c| {
        u -= c.1 / 100.0;
        u < 0.0
    })?;
    near_ok(&rows[row], i, j, trees).then_some(Thing { row, h })
}
const WILD_ROLL: u64 = 0x3c0f_a700_0284;

/// A row's `near` rule on column (i, j), `trees` the trunks near it.
fn near_ok(row: &Row, i: i32, j: i32, trees: &[(i32, i32)]) -> bool {
    let near = || trees.iter().any(|t| (t.0 - i).abs() <= TREE && (t.1 - j).abs() <= TREE);
    match row.near {
        Some(Near::Tree) => near(),
        Some(Near::Open) => !near(),
        None => true,
    }
}

/// The plant that grows on the column (ADR 0091), as `pick` but by its own roll at `vegetation` times the
/// biome's weights (`VEGETATION`): no seasonal pick-up moves a plant, and a lower
/// Vegetation setting is a subset of a higher one. Which of them stand: `stands`.
#[allow(clippy::too_many_arguments)]
pub fn plant(seed: u64, face: u8, i: i32, j: i32, biome: u8, ground: u16, season: u8, vegetation: f32, trees: &[(i32, i32)]) -> Option<Thing> {
    let b = crate::biomes::ROWS.biomes.get(biome as usize)?;
    choose(mix(roll(seed, face, i, j) ^ PLANT_ROLL), &[(Kind::Plant, vegetation)], i, j, &b.clutter, ground, season, trees)
}
const PLANT_ROLL: u64 = 0x91a4_7000_0091;

/// One roll `h` over the biome's rows of `kinds` (each at its weight times its density, in that order) that fit
/// the ground and (a plant) the season, then which row of the kind by a second roll; the `near` rule last. A
/// pick-up's season is `pick`'s to ask.
#[allow(clippy::too_many_arguments)]
fn choose(h: u64, kinds: &[(Kind, f32)], i: i32, j: i32, list: &[(usize, f32)], ground: u16, season: u8, trees: &[(i32, i32)]) -> Option<Thing> {
    let rows = &*CLUTTER;
    // (a wild row is `wild`'s, never counted here)
    let fits = |r: &Row| !r.wild && r.on.contains(&ground) && (r.kind == Kind::Pickup || r.grows(season));
    let mut u = unit(h);
    let mut found = None;
    for &(k, d) in kinds {
        let w = list.iter().filter(|c| rows[c.0].kind == k && fits(&rows[c.0])).map(|c| c.1 / 100.0).sum::<f32>();
        if u < w * d {
            found = Some((k, w));
            break;
        }
        u -= w * d;
    }
    let (kind, w) = found?;
    // which of that kind, by a second roll over their weights; four plants in five take their patch's roll
    // (about 12 columns across, ragged at the edges), so a kind grows in drifts of its own
    let r = if kind == Kind::Plant && unit(mix(h ^ 0xd41f7)) < 0.8 {
        let jig = |k: u64| ((mix(h ^ k) & 3) as i32) - 1;
        mix(PLANT_ROLL ^ ((i + jig(0x11)).div_euclid(12) as u32 as u64) << 32 ^ (j + jig(0x22)).div_euclid(12) as u32 as u64)
    } else {
        mix(h ^ 0x5eed)
    };
    let mut v = unit(r) * w;
    let &(row, _) = list.iter().filter(|c| rows[c.0].kind == kind && fits(&rows[c.0])).find(|c| {
        v -= c.1 / 100.0;
        v < 0.0
    })?;
    near_ok(&rows[row], i, j, trees).then_some(Thing { row, h })
}

/// Whether row's place rule holds on column (face, i, j) (ADR 0097): near water or over one of its rocks, or it
/// has none. Asked only of the few columns whose roll chose the row.
pub fn wet_or_over(body: &Body, face: u8, i: i32, j: i32, row: &Row) -> bool {
    if row.water.is_none() && row.over.is_empty() {
        return true;
    }
    if let Some(r) = row.water {
        // water standing over the ground (`water_at` names the sea for every dry column too)
        let wet = |i: i32, j: i32| body.rest_water_at(face, i, j).is_some_and(|w| w.0 > body.first_air(body.col_height(face, i, j)) as f64);
        if (-r..=r).flat_map(|a| (-r..=r).map(move |c| (i + a, j + c))).any(|(i, j)| (0..body.n).contains(&i) && (0..body.n).contains(&j) && wet(i, j)) {
            return true;
        }
    }
    // the rock under the soil band, as `World::generated_under` has it there
    let h = body.col_height(face, i, j);
    !row.over.is_empty() && row.over.contains(&crate::rock::ROCKS.at(body.col_rock(face, i, j), (h - 6.0) as f32, 0))
}

fn roll(seed: u64, face: u8, i: i32, j: i32) -> u64 {
    mix(seed ^ 0xc1_0773_5000 ^ (face as u64) << 58 ^ (i as u32 as u64) << 29 ^ j as u32 as u64)
}

/// Whether anything can lie on the column at all: its rolls against every row of the biome, of any ground and
/// season (`vegetation`: the Vegetation setting's). A bound on `pick` and `plant` that costs two
/// hashes, so the mesher asks the ground and the season only of the columns that pass.
pub fn may(seed: u64, face: u8, i: i32, j: i32, biome: u8, vegetation: f32) -> bool {
    may_of(may_shares(biome, vegetation), seed, face, i, j)
}

/// `may`'s two shares of a biome (things lying, plants): the same for every column of the biome, so the mesher
/// sums them once a run of columns.
fn may_shares(biome: u8, vegetation: f32) -> Option<(f32, f32, f32)> {
    let b = crate::biomes::ROWS.biomes.get(biome as usize)?;
    let (mut models, mut plants, mut wild) = (0.0, 0.0, 0.0);
    for c in &b.clutter {
        match CLUTTER[c.0].kind {
            _ if CLUTTER[c.0].wild => wild += c.1 / 100.0,
            Kind::Pickup => models += c.1 / 100.0,
            Kind::Plant => plants += c.1 / 100.0 * vegetation,
        }
    }
    Some((models, plants, wild))
}

/// `may` from the biome's shares (`may_shares`).
fn may_of(shares: Option<(f32, f32, f32)>, seed: u64, face: u8, i: i32, j: i32) -> bool {
    let Some((models, plants, wild)) = shares else { return false };
    let h = roll(seed, face, i, j);
    unit(h) < models || plants > 0.0 && unit(mix(h ^ PLANT_ROLL)) < plants || wild > 0.0 && unit(mix(h ^ WILD_ROLL)) < wild
}

/// The Vegetation setting's density of plants (few, normal, many; ADR 0091).
pub const VEGETATION: [f32; 3] = [0.4, 1.0, 1.6];

/// The climate a plant's and the grass's tint is made from at column (face, i, j) (ADR 0091): heat and wetness,
/// 0 to 1, from the bake's year (the air at the column's height, -5 to 35 C, and the rain, 0 to 6 mm a day on a
/// root scale). None on a body with no climate.
pub fn climate(body: &Body, face: u8, i: i32, j: i32) -> Option<[f32; 2]> {
    let (theta, _, rain) = body.climate_at(face as usize, i as f64 + 0.5, j as f64 + 0.5)?;
    // the air cools 6.5 K a km over the sea (`climate_at`'s temperature is the sea level's)
    let over = body.col_height(face, i, j) - body.layer_r(body.sea.unwrap_or(0.0));
    let t = theta - 0.0065 * over.max(0.0) as f32;
    Some([((t + 5.0) / 40.0).clamp(0.0, 1.0), (rain.max(0.0) / 6.0).sqrt().clamp(0.0, 1.0)])
}

/// The climate at a chunk `key` footprint's corners (ADR 0091), a byte each (heat 4 | wetness 4 << 4; x0y0, x1y0, x0y1,
/// x1y1): the shader's `chunk_climate` mixes them over the chunk, so a field and its ground share one tint. 0x77 a
/// corner on a body with no climate.
pub fn chunk_climate(body: &Body, key: Key) -> u32 {
    let (b, e) = (key.base(), CS << key.level);
    let q = |v: f32| ((v * 15.0).round() as u32).min(15);
    [(0, 0), (e, 0), (0, e), (e, e)].iter().enumerate().fold(0, |acc, (n, &(x, y))| {
        let c = climate(body, key.face, b.x + x, b.y + y).unwrap_or([0.5, 0.5]);
        acc | (q(c[0]) | q(c[1]) << 4) << (8 * n)
    })
}

/// Tint of a green pixel (ADR 0091): yellow-green where dry and warm, deep green where wet; plants also fresh in
/// spring, yellowing late summer, dull in winter, by `season` (0..1; 0 for grass, whose paintings carry their seasons)
/// at `part` of the year. The shader's `climate_tint` mirrors it line for line.
pub fn tint(heat: f32, wet: f32, part: u8, season: f32) -> [f32; 3] {
    const SHIFT: [f32; 8] = [-0.2, -0.1, 0.0, 0.15, 0.35, 0.5, 0.4, 0.3];
    let dry = ((1.0 - wet) * (0.35 + 0.65 * heat) + SHIFT[part as usize & 7] * season).clamp(0.0, 1.0);
    let (wet_c, dry_c) = ([0.62, 0.86, 0.56], [1.4, 0.86, 0.36]);
    let dim = 1.0 - if part >= 6 { 0.18 * season } else { 0.0 };
    // squared: a middling climate stays green, only the dry end turns to straw
    std::array::from_fn(|k| (wet_c[k] + (dry_c[k] - wet_c[k]) * dry * dry) * dim)
}

/// The season (0..4, `SEASONS`) at time `t` over a point of direction `up` from its body's centre: the nearest
/// season's middle (`sky::season_at`); `NO_SEASON` near the equator, where the compass says there are none.
pub fn season(up: glam::DVec3, t: f64, year: f64) -> u8 {
    if crate::sky::season_at(up, t, year).1 <= 0.0 { NO_SEASON } else { part(up, t, year) / 2 }
}
/// `season` where there are none: all that has a season is there all year (`Row::grows`), but what a season leaves behind.
pub const NO_SEASON: u8 = 4;

/// Where clutter would lie on level-0 column (i, j) of `tile`'s footprint (tile of face, x, y): the first layer
/// of generated air over it, and its generated top block and biome; None under the sea
/// or in a river or lake. The one ground the mesher and the server ask (ADR 0082).
pub fn ground(body: &Body, tile: &HeightTile, face: u8, i: i32, j: i32) -> Option<(i32, u16, u8)> {
    ground_under(body, tile, face, i, j, 0.0)
}

/// How deep the fresh water a wading plant stands in may be, in metres (ADR 0091).
pub const WADE: f64 = 0.8;

/// `ground`, also under fresh water less than `depth` deep (never under the sea).
pub fn ground_under(body: &Body, tile: &HeightTile, face: u8, i: i32, j: i32, depth: f64) -> Option<(i32, u16, u8)> {
    ground_wet(body, tile, face, i, j, depth).map(|(z, top, biome, _)| (z, top, biome))
}

/// `ground_under`, and whether fresh water stands over that ground (one look at the water for both).
fn ground_wet(body: &Body, tile: &HeightTile, face: u8, i: i32, j: i32, depth: f64) -> Option<(i32, u16, u8, bool)> {
    let (x, y) = (i.div_euclid(CS), j.div_euclid(CS));
    let k = (i - x * CS + 1) as usize + (j - y * CS + 1) as usize * P;
    body.baked_seed()?;
    // (nothing lies on the monolith)
    if body.by_monolith(face, i, j, 0) {
        return None;
    }
    let z = body.first_air(tile.h[k]);
    if body.sea.is_some_and(|s| z as f64 <= s) {
        return None;
    }
    let w = body.rest_water_at(face, i, j);
    if w.is_some_and(|w| w.0 - z as f64 >= depth) {
        return None;
    }
    Some((z, tile.g[k][0], tile.biome[k], w.is_some_and(|w| (z as f64) < w.0)))
}

/// The parts of the year a look names, a bit each of `part`'s eighths: "summer" both halves, "early summer" or
/// "late summer" one.
pub fn part_bits(name: &str) -> Option<u8> {
    let (half, season) = match name.split_once(' ') {
        Some(("early", s)) => (1, s),
        Some(("late", s)) => (2, s),
        _ => (3, name),
    };
    Some(half << (2 * SEASONS.iter().position(|n| *n == season)?))
}

/// The part of the year (0..8: early spring, late spring, early summer, ..) at time `t` over direction `up`: the
/// season's first or second half around its middle (`sky::season_at`); `season` is this halved. Early summer all year where there
/// are no seasons, as the blocks look there.
pub fn part(up: glam::DVec3, t: f64, year: f64) -> u8 {
    let (phase, strength) = crate::sky::season_at(up, t, year);
    if strength <= 0.0 { 2 } else { ((phase + 0.5) * 2.0).floor().rem_euclid(8.0) as u8 }
}

/// The year (whole years of `year`, `sky::Sky::year`) at time `t`: a regrowing pick-up taken in an earlier one is back.
pub fn year(t: f64, year: f64) -> u32 {
    (t / year).floor().max(0.0) as u32
}

/// When level 0 must lay its clutter again: the part of the year at time `t` (a whole count of eighths, where
/// both hemispheres' parts turn) and its year.
pub fn stamp(t: f64, y: f64) -> (i64, u32) {
    ((t / y * 8.0).floor() as i64, year(t, y))
}

/// Said in place of a year in `net::ToClient::Taken`: what was taken there has grown back.
pub const BACK: u32 = u32::MAX;

/// Whether a thing taken in year `taken` (None: never taken) lies there in year `now`.
pub fn lies(row: &Row, taken: Option<u32>, now: u32) -> bool {
    taken.is_none_or(|y| row.regrow && y != now)
}

/// The pick-up of air cell `b` at time `t`, taken or not: the server's check and the client's aim, which ask
/// the ground, the edits and the season as the mesher does (ADR 0082). None if no pick-up lies there.
pub fn pickup_at(world: &World, b: Block, t: f64) -> Option<Thing> {
    pickup(world, b, t, false)
}

/// `pickup_at`; `built` asks only height tiles already built (the frame thread's aim): None on a miss.
fn pickup(world: &World, b: Block, t: f64, built: bool) -> Option<Thing> {
    let c = column(world, b, built, 0.0)?;
    let s = season(c.0.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5), t, world.sky.year);
    pick_in(&c, b).filter(|p| CLUTTER[p.row].grows(s))
}

/// A column as `column` gives it.
type Column<'a> = (&'a Body, u64, std::sync::Arc<HeightTile>, u16, u8, bool);

/// The pick-up column `c` (of cell `b`) holds in any season; none where fresh water stands, as `quads`.
fn pick_in(c: &Column, b: Block) -> Option<Thing> {
    let (body, seed, tile, top, biome, wet) = c;
    any_season(body, *seed, b.face, b.pos.x, b.pos.y, *biome, *top, &tile.trees).filter(|_| !wet)
}

/// What a click on air cell `b` reaches (ADR 0082, 0144, ADR 0147): the pick-up lying there (`lies`: not
/// taken), else the plant that stands there (`stands`) at Vegetation `density`: every plant drawn is reached, the
/// grass over fallen leaves once they are broken. `built` as `pickup`.
pub fn thing_at(world: &World, b: Block, t: f64, density: f32, built: bool, lies: impl Fn(Block, &Thing) -> bool) -> Option<Thing> {
    if let Some(th) = crate::grotto::at(world, b).filter(|th| lies(b, th)) {
        return Some(th);
    }
    let c = column(world, b, built, WADE)?;
    let season = season(c.0.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5), t, world.sky.year);
    let any = pick_in(&c, b);
    if let Some(p) = any.filter(|p| CLUTTER[p.row].grows(season) && lies(b, p)) {
        return Some(p);
    }
    let (_, seed, tile, top, biome, wet) = &c;
    stands(plant(*seed, b.face, b.pos.x, b.pos.y, *biome, *top, season, density, &tile.trees), any, *wet)
}

/// The column of air cell `b` as clutter asks it (ADR 0082): its body, seed, tile, generated top block, biome and
/// whether fresh water (at most `wade` deep) stands over it; None unless `b` is the first air over the generated
/// ground, untouched, with no edit on the column in the ground cell's chunk (which lays its clutter).
fn column(world: &World, b: Block, built: bool, wade: f64) -> Option<Column<'_>> {
    // (the flat world lays none, `quads`)
    let body = world.bodies.get(b.body as usize).filter(|x| !x.flat())?;
    let seed = body.baked_seed()?;
    let (i, j) = (b.pos.x, b.pos.y);
    let (x, y) = (i.div_euclid(CS), j.div_euclid(CS));
    let tile = if built { body.tile_if_built(b.face, 0, x, y)? } else { body.tile(b.face, 0, x, y) };
    let (z, top, biome) = ground_under(body, &tile, b.face, i, j, wade)?;
    let under = Block { pos: b.pos - IVec3::Z, ..b };
    if z != b.pos.z || world.block(b) != 0 || world.block(under) != top {
        return None;
    }
    let key = Key { body: b.body, face: b.face, level: 0, pos: under.pos.div_euclid(IVec3::splat(CS)) };
    if touched(world, key, i, j) {
        return None;
    }
    // (from generation 21 a lake's top is a whole layer: the cell at it is dry)
    let wet = body.rest_water_at(b.face, i, j).is_some_and(|w| (z as f64) < w.0);
    Some((body, seed, tile, top, biome, wet))
}

/// Whether column (i, j) of chunk `key` (level 0) holds an edit in the chunk's padded layers, those its mesh reads.
fn touched(world: &World, key: Key, i: i32, j: i32) -> bool {
    // (asked cell by cell: the chunk's whole list, copied for each column the aim passes, took 1.2 ms a frame over a mine)
    (-1..=CS).any(|dz| world.edit(Block { body: key.body, face: key.face, pos: IVec3::new(i, j, key.pos.z * CS + dz) }).is_some())
}

/// A plant's hit box in its cell (ADR 0147): this wide each way of the plant's middle (times its width), as high
/// as its painting is drawn; `plant_turn` sets both.
pub const PLANT_BOX: f64 = 0.35;

/// A plant's place and size as shader_models.wgsl `plant_turn` draws it, by its column (i, j) on `face`: its
/// middle off the cell's (cells along i and j), its width and its height factor. Kept in step by hand.
pub fn plant_turn(face: u8, i: i32, j: i32, shrub: bool) -> (glam::DVec2, f64, f64) {
    // shader_sky_fx.wgsl `pcg3d` and `hash4`
    let pcg = |p: [u32; 3]| {
        let mut v = p.map(|x| x.wrapping_mul(1664525).wrapping_add(1013904223));
        let mix = |v: &mut [u32; 3]| {
            v[0] = v[0].wrapping_add(v[1].wrapping_mul(v[2]));
            v[1] = v[1].wrapping_add(v[2].wrapping_mul(v[0]));
            v[2] = v[2].wrapping_add(v[0].wrapping_mul(v[1]));
        };
        mix(&mut v);
        v = v.map(|x| x ^ (x >> 16));
        mix(&mut v);
        v
    };
    let hash4 = |p: [u32; 3]| {
        let a = pcg(p);
        let b = pcg(a.map(|x| x ^ 0x9e37_79b9));
        [a[0], a[1], a[2], b[0]].map(|x| (x >> 8) as f32 / 16_777_215.0)
    };
    let (h, k) = (hash4([i as u32, j as u32, face as u32]), hash4([i as u32, j as u32, face as u32 + 8]));
    let at = glam::DVec2::new((k[0] as f64 - 0.5) * 0.66, (k[1] as f64 - 0.5) * 0.66);
    if shrub {
        // (wider one way than the other: the wider)
        let z = 0.85 + 0.4 * (k[0] * 7.31).fract();
        return (at, (1.1 + 0.4 * k[2]).max(z) as f64, (0.7 + 0.25 * h[0]) as f64);
    }
    (at, (0.85 + 0.3 * k[2]) as f64, (0.8 + 0.4 * h[0]) as f64)
}

/// Faces of `th` in air cell `b` as drawn (its alternate's in `still`), each as corner and edge ends in the world, via
/// `still_local`'s turn and place (flat between corners, under a millimetre off on a 1 m cell); kept in step with
/// `still_local` and `quads`' (alternate, turn, du, dv) by hand, as the shader cannot run in a test.
pub fn thing_faces(world: &World, still: &Still, b: Block, th: &Thing) -> Vec<[glam::DVec3; 3]> {
    let (Some(body), Some(alts)) = (world.bodies.get(b.body as usize), still.rows.get(th.row)) else { return Vec::new() };
    if alts.is_empty() {
        return Vec::new();
    }
    let (a, turn, du, dv) = th.shape(alts.len());
    let p = b.pos.as_dvec3();
    let corner = |d: glam::DVec3| body.centre + body.dir(b.face as usize, p.x + d.x, p.y + d.y) * body.layer_r(p.z + d.z);
    let o = corner(glam::DVec3::ZERO);
    let (ex, ey, ez) = (corner(glam::DVec3::X) - o, corner(glam::DVec3::Y) - o, corner(glam::DVec3::Z) - o);
    if CLUTTER[th.row].kind == Kind::Plant {
        // its box: where the shader sets the plant and as wide and high as it sizes it, as high as the alternate's
        // planes reach (their corners' model y, metres = cells; bug 2026-11-19_03-41-59: it stood in the middle)
        let (first, n) = alts[a];
        let (at, wide, high) = plant_turn(b.face, b.pos.x, b.pos.y, still.faces[first as usize][13] & SHRUB != 0);
        let top = still.faces[first as usize..(first + n) as usize]
            .iter()
            .flat_map(|f| {
                let y = |k: usize| f32::from_bits(f[k + 1]);
                [y(0), y(0) + y(4), y(0) + y(8), y(0) + y(4) + y(8)]
            })
            .fold(0.0f32, f32::max) as f64
            * high;
        let side = |bit: bool| PLANT_BOX * wide * if bit { 1.0 } else { -1.0 };
        let k = |n: usize| corner(glam::DVec3::new(0.5 + at.x + side(n & 1 == 1), 0.5 + at.y + side(n & 2 == 2), if n & 4 == 4 { top } else { 0.0 }));
        return [[0, 1, 2], [4, 5, 6], [0, 1, 4], [2, 3, 6], [0, 2, 4], [1, 3, 5]].map(|[o, u, v]| [k(o), k(u), k(v)]).to_vec();
    }
    let (s, c) = (turn as f64 * std::f64::consts::TAU / 16.0).sin_cos_same();
    let off = |k: u32| (k as f64 / 15.0 - 0.5) * 0.5;
    // model x, y (up), z about its middle, turned about y: model y is the cell's up, model z its -j
    let place = |m: glam::Vec3| {
        let d = m.as_dvec3() - glam::DVec3::new(0.5, 0.0, 0.5);
        let (rx, rz) = (d.x * c - d.z * s, d.x * s + d.z * c);
        o + ex * (0.5 + off(du) + rx) + ey * (0.5 + off(dv) - rz) + ez * d.y
    };
    let (first, n) = alts[a];
    still.faces[first as usize..(first + n) as usize]
        .iter()
        .map(|f| {
            let v = |k: usize| glam::Vec3::new(f32::from_bits(f[k]), f32::from_bits(f[k + 1]), f32::from_bits(f[k + 2]));
            [place(v(0)), place(v(0) + v(4)), place(v(0) + v(8))]
        })
        .collect()
}

/// The thing (`thing_at`: a pick-up, else a plant at Vegetation `density`) the ray from `eye` along unit `dir` meets
/// on its own faces (a plant's box) within `reach` metres, before any block `edit::aim` would stop at (ADR 0144,
/// ADR 0147): its air cell and itself. `lies` says whether a pick-up found still lies there (not taken).
/// A ray through a thing's cell that misses its faces goes on to what is behind.
/// shortcut: only the cells the ray passes are asked, so a face reaching over its cell's side is hit only from
/// within the cell; the models stay inside theirs but for a turned corner.
#[allow(clippy::too_many_arguments)]
pub fn aim_thing(world: &World, still: &Still, eye: glam::DVec3, dir: glam::DVec3, reach: f64, t: f64, density: f32, lies: impl Fn(Block, &Thing) -> bool) -> Option<(Block, Thing)> {
    // the distance along the ray to a face, grown by AIM_SLACK metres each way (small things are hard to hit)
    let hits = |[o, a, c]: &[glam::DVec3; 3]| {
        let (eu, ev) = (*a - *o, *c - *o);
        let den = dir.dot(eu.cross(ev));
        let d = (*o - eye).dot(eu.cross(ev)) / den;
        let q = eye + dir * d - *o;
        let (uu, uv, vv, qu, qv) = (eu.dot(eu), eu.dot(ev), ev.dot(ev), q.dot(eu), q.dot(ev));
        let det = uu * vv - uv * uv;
        let (x, y) = ((qu * vv - qv * uv) / det, (qv * uu - qu * uv) / det);
        let (mx, my) = (AIM_SLACK / uu.sqrt().max(1e-6), AIM_SLACK / vv.sqrt().max(1e-6));
        (den.abs() > 1e-12 && (0.0..=reach).contains(&d) && (-mx..=1.0 + mx).contains(&x) && (-my..=1.0 + my).contains(&y)).then_some(d)
    };
    let mut prev = None;
    let mut s = 0.0;
    // the nearest hit so far, returned once the ray has reached it (never through a block in front of it)
    let mut best: Option<(f64, Block, Thing)> = None;
    while s < reach {
        let b = world.block_at(eye + dir * s);
        s += 0.05;
        if prev == Some(b) {
            continue;
        }
        prev = Some(b);
        // the things of this cell and of its eight neighbours: a plant set off its middle overhangs the next
        // column (bugs/2026-11-29_08-11-23). shortcut: neighbours across a face's edge are not looked at
        // (and in a cave of the cells over and under it: a long stalactite hangs into the next one)
        let caved = world.bodies.get(b.body as usize).is_some_and(|x| !x.col_caves(b.face, b.pos.x, b.pos.y).is_empty());
        let long = [-1, 1].into_iter().filter(|_| caved).map(|dz| Block { pos: b.pos + IVec3::Z * dz, ..b });
        for n in (-1..=1).flat_map(|di| (-1..=1).map(move |dj| Block { pos: b.pos + IVec3::new(di, dj, 0), ..b })).chain(long) {
            let Some(th) = thing_at(world, n, t, density, true, &lies) else { continue };
            if let Some(d) = thing_faces(world, still, n, &th).iter().filter_map(hits).reduce(f64::min) {
                if best.as_ref().is_none_or(|x| d < x.0) {
                    best = Some((d, n, th));
                }
            }
        }
        let solid = b.pos.z >= 0 && crate::blocks::BLOCKS.get(world.block(b)).is_some_and(|d| d.solid || d.model.is_some());
        if solid || best.as_ref().is_some_and(|x| x.0 <= s) {
            return best.filter(|x| x.0 <= s).map(|(_, n, th)| (n, th));
        }
    }
    best.map(|(_, n, th)| (n, th))
}

/// Metres a thing's hit box grows each side when aimed at, so small ground things are easier to hit (bugs/2026-11-29).
pub const AIM_SLACK: f64 = 0.06;

/// The still models' faces (ADR 0068, 0081): every face of every clutter row's model and alternates once, at rest
/// in the cell's metres, with the paintings they read; what the GPU holds and the mesher indexes.
#[derive(Default)]
pub struct Still {
    /// Per face, as shader.wgsl `SFace`: corner xyz, its painting's first texel, width edge xyz, the painting's
    /// width, height edge xyz, the rectangle's x | y << 16, w | h << 16, and three words of padding.
    pub faces: Vec<[u32; 16]>,
    /// The paintings' texels, RGBA8, one after another.
    pub paint: Vec<u32>,
    /// Per clutter row, its alternates as (first face, faces).
    pub rows: Vec<Vec<(u32, u32)>>,
    /// per row, a plant's looks: the parts of the year (bits of `part`) and the faces (first, count) they draw
    pub looks: Vec<Vec<(u8, (u32, u32))>>,
    /// per row, a plant's `<name>.back.png` (faces), drawn inside a stand, where its four neighbours grow it too:
    /// a bed darker within than at its edge, from every side (ADR 0091)
    pub back: Vec<Option<(u32, u32)>>,
}

impl Still {
    /// Whether still quad `q` is a low plant's: it has shrunk into the ground by the plants' reach, where a shrub and
    /// a model stand on.
    pub fn low(&self, q: &[u32; 2]) -> bool {
        self.faces[(q[1] & 0xffff) as usize][13] & (PLANT | SHRUB) == PLANT
    }
}

/// A face's flags in the table's word 13: a plant's plane, drawn from both sides, swayed, tinted and faded far
/// away (ADR 0091).
pub const PLANT: u32 = 1;
/// A shrub's (four planes or more): wider than tall, lopsided by its hash, seen twice as far as grass (ADR 0091).
pub const SHRUB: u32 = 2;
/// The meadow ground's painting (`data/plants/meadow ground.png`, three 32 px tiles): never drawn as a face,
/// always face 0, the grass tops take it where the plants have thinned (ADR 0091).
pub const MEADOW: u32 = 4;
/// A model whose bright green-blue or orange texels give their own light (a row's `glow`: a cave's fungus, embers).
pub const GLOW: u32 = 8;
/// A plant's painting's pixels a metre: 32, finer than a block's 16 so a blade reads (the developer's call of
/// 2026-11-13; its size is its painting's, a column's painting 32 px wide so neighbours merge).
pub const PLANT_PX: f32 = 32.0;

/// How far a plant's planes lean off upright, each to its own side by turns (ADR 0091): seen from above a tuft
/// then covers ground, so a meadow reads from 20 m up and not only from the side.
pub const PLANT_LEAN: f32 = 0.26;

/// A plant's planes (ADR 0091): `n` planes through the cell's middle, turned by 180/n degrees each and leaning
/// `PLANT_LEAN` off upright to either side by turns, as wide and high (along the plane) as the painting at
/// `PLANT_PX`; each face's corner is its painting's top left, `ev` down.
pub fn plant_faces(n: u8, w: u32, h: u32) -> Vec<([glam::Vec3; 3], [u32; 4])> {
    if n >= 4 {
        // a shrub: three bulging clumps of three planes, of different sizes and turns, set apart in the cell so
        // it is lobed with dents between them, wider than tall together, not one card cross
        let clumps = [(glam::Vec3::new(-0.22, 0.0, -0.08), 0.85, 0.0), (glam::Vec3::new(0.2, 0.0, 0.12), 0.7, 0.35), (glam::Vec3::new(0.02, 0.0, 0.26), 0.55, 0.8)];
        return clumps
            .iter()
            .flat_map(|&(at, size, turn)| {
                plant_cross(3, w, h, size, turn).into_iter().map(move |(v, r)| ([v[0] + at, v[1], v[2]], r))
            })
            .collect();
    }
    plant_cross(n, w, h, 1.0, 0.0)
}

/// `n` leaning planes through the cell's middle at `size` of the painting, the first turned `turn` radians.
fn plant_cross(n: u8, w: u32, h: u32, size: f32, turn: f32) -> Vec<([glam::Vec3; 3], [u32; 4])> {
    let (wm, hm) = (w as f32 / PLANT_PX * size, h as f32 / PLANT_PX * size);
    (0..n)
        .map(|k| {
            let a = std::f32::consts::PI * k as f32 / n as f32 + turn;
            let d = glam::Vec3::new(a.cos_same(), 0.0, a.sin_same()) * wm;
            let side = if k % 2 == 0 { 1.0 } else { -1.0 } * PLANT_LEAN.sin_same();
            let up = glam::Vec3::new(-a.sin_same() * side, PLANT_LEAN.cos_same(), a.cos_same() * side) * hm;
            ([glam::Vec3::new(0.5, 0.0, 0.5) + up - d * 0.5, d, -up], [0, 0, w, h])
        })
        .collect()
}

/// A plant model's faces, a card's once: a model's plane is two faces back to back, and a plant's face is drawn from both
/// sides (`still_paint`), so the second would be drawn over the first, mirrored.
fn one_sided(faces: Vec<([glam::Vec3; 3], [u32; 4])>) -> Vec<([glam::Vec3; 3], [u32; 4])> {
    let mid = |v: &[glam::Vec3; 3]| v[0] + (v[1] + v[2]) * 0.5;
    let mut out: Vec<([glam::Vec3; 3], [u32; 4])> = Vec::with_capacity(faces.len());
    for f in faces {
        // (two cards may cross at one middle: the back of one looks the other way)
        let back = |l: &[glam::Vec3; 3]| l[1].cross(l[2]).normalize_or_zero().dot(f.0[1].cross(f.0[2]).normalize_or_zero()) < -0.99;
        if out.last().is_none_or(|l| l.1 != f.1 || !back(&l.0) || mid(&l.0).distance(mid(&f.0)) > 1e-4) {
            out.push(f);
        }
    }
    out
}

/// The most faces the table holds: a still quad names its face in 16 bits.
pub const MAX_FACES: usize = 1 << 16;

impl Still {
    /// Each clutter row's model from `dir`: `<name>.toml` and `<name>.png`, and alternates `<name>.1` to `.4` beside
    /// it. A missing or refused file is named in the returned list, and its row (or alternate) draws nothing.
    pub fn load(dir: &std::path::Path, plants: &std::path::Path, palette: &Palette) -> (Still, Vec<String>) {
        let mut s = Still::default();
        let mut bad = Vec::new();
        // face 0: the meadow ground, three 32 px tiles (the shader's `ground_tint` reads it), or a 1 px stand-in
        let meadow = std::fs::read(plants.join("meadow ground.png")).map_err(|e| e.to_string()).and_then(|b| crate::models::painting(&b, palette));
        let meadow = meadow.unwrap_or_else(|e| {
            bad.push(format!("data/plants/meadow ground.png: {e}"));
            crate::models::Painting { w: 1, h: 1, px: vec![[0x4c, 0x94, 0x33, 255]] }
        });
        let face = ([glam::Vec3::ZERO; 3], [0, 0, meadow.w, meadow.h]);
        if let Err(e) = s.push("meadow ground", &meadow, vec![face], MEADOW) {
            bad.push(e);
        }
        // word 14: its mean colour, RGBA8, which far grass fades to instead of point-sampling (no shimmer)
        s.faces[0][14] = mean_colour(&meadow);
        for r in CLUTTER.iter() {
            let mut alts = Vec::new();
            let mut looks = Vec::new();
            // a plant with a model of its own (the reeds: bugs/2026-12-06_14-06-25, "still ugly and flat looking" -- two
            // crossed painted planes are flat from every side) is drawn as its boxes below, still swayed and tinted as a plant
            let modelled = dir.join(format!("{}.toml", r.name)).exists();
            if r.kind == Kind::Plant && !modelled {
                // a plant: its painting, alternates <name>.1.png to .4, and a painting per look
                let one = |base: &str, s: &mut Still| -> Option<Result<(u32, u32), String>> {
                    let png = plants.join(format!("{base}.png"));
                    if base.contains('.') && !png.exists() {
                        return None;
                    }
                    let p = match std::fs::read(&png).map_err(|e| e.to_string()).and_then(|b| crate::models::painting(&b, palette)) {
                        Ok(p) => p,
                        Err(e) => return Some(Err(format!("data/plants/{base}.png: {e}"))),
                    };
                    // what a chunk's bounds and the faces' table can hold (shortcut: the chunk's bounding sphere has no
                    // margin over its top, so a tall plant on a chunk's top layer may be culled a frame early at an edge)
                    if p.w as f32 > 2.0 * PLANT_PX || p.h as f32 > 2.5 * PLANT_PX {
                        return Some(Err(format!("data/plants/{base}.png: {} x {} px, a plant is at most 2 m wide and 2.5 m high ({PLANT_PX} px a metre)", p.w, p.h)));
                    }
                    Some(s.push(base, &p, plant_faces(r.planes, p.w, p.h), PLANT | if r.planes >= 4 { SHRUB } else { 0 }))
                };
                for a in 0..=ALTERNATES {
                    let base = if a == 0 { r.name.clone() } else { format!("{}.{a}", r.name) };
                    match one(&base, &mut s) {
                        Some(Ok(f)) => alts.push(f),
                        Some(Err(e)) => bad.push(e),
                        None => {}
                    }
                }
                for (n, m) in &r.looks {
                    match one(&format!("{}.{n}", r.name), &mut s) {
                        Some(Ok(f)) => looks.push((*m, f)),
                        Some(Err(e)) => bad.push(e),
                        None => bad.push(format!("data/plants/{}.{n}.png: missing, its row names the look", r.name)),
                    }
                }
                let back = match one(&format!("{}.back", r.name), &mut s) {
                    Some(Ok(f)) => Some(f),
                    Some(Err(e)) => {
                        bad.push(e);
                        None
                    }
                    None => None,
                };
                s.rows.push(alts);
                s.looks.push(looks);
                s.back.push(back);
                continue;
            }
            for a in 0..=ALTERNATES {
                let name = r.cave.as_ref().and_then(|c| c.model.as_ref()).unwrap_or(&r.name);
                let base = if a == 0 { name.clone() } else { format!("{name}.{a}") };
                let (toml, png) = (dir.join(format!("{base}.toml")), dir.join(format!("{base}.png")));
                if a > 0 && !toml.exists() {
                    continue;
                }
                let read = || -> Result<(Model, crate::models::Painting), String> {
                    let text = std::fs::read_to_string(&toml).map_err(|e| e.to_string())?;
                    let m = Model::parse(&base, &text, palette)?;
                    let p = crate::models::painting(&std::fs::read(&png).map_err(|e| format!("{base}.png: {e}"))?, palette).map_err(|e| format!("{base}.png: {e}"))?;
                    m.check_painting(&p)?;
                    Ok((m, p))
                };
                let flags = if r.kind == Kind::Plant { PLANT } else { 0 } | if r.glow { GLOW } else { 0 };
                let faces = |m: &Model, p: &crate::models::Painting| match &r.cave {
                    Some(c) => c.turned(m.seen_faces(p)),
                    None if r.kind == Kind::Plant => one_sided(m.rest_faces()),
                    None => m.seen_faces(p),
                };
                match read().and_then(|(m, p)| s.push(&base, &p, faces(&m, &p), flags)) {
                    Ok(f) => alts.push(f),
                    Err(e) => bad.push(format!("data/models/{base}: {e}")),
                }
            }
            s.rows.push(alts);
            s.looks.push(looks);
            s.back.push(None);
        }
        (s, bad)
    }

    /// Puts painting `p` and its `faces` (rest corner, u and v edges in the cell's metres; painting rectangle)
    /// with `flags` in the tables: (first face, count).
    fn push(&mut self, base: &str, p: &crate::models::Painting, faces: Vec<([glam::Vec3; 3], [u32; 4])>, flags: u32) -> Result<(u32, u32), String> {
        if self.faces.len() + faces.len() > MAX_FACES {
            return Err(format!("{base}: the still faces' table is full ({MAX_FACES})"));
        }
        let base_tx = self.paint.len() as u32;
        self.paint.extend(p.px.iter().map(|c| u32::from_le_bytes(*c)));
        let first = self.faces.len() as u32;
        for ([o, eu, ev], [x, y, w, h]) in faces.iter().copied() {
            let f = |v: f32| v.to_bits();
            self.faces.push([f(o.x), f(o.y), f(o.z), base_tx, f(eu.x), f(eu.y), f(eu.z), p.w, f(ev.x), f(ev.y), f(ev.z), x | y << 16, w | h << 16, flags, 0, 0]);
        }
        Ok((first, faces.len() as u32))
    }
}

/// A still quad (ADR 0068): lo = the cell x6 y6 z6, its place in the cell u4 v4, dir 7 at bit 28 (no face of a
/// block has it); hi = the face's index in `Still::faces`, its turn in sixteenths at bit 16.
pub fn quad(x: u32, y: u32, z: u32, du: u32, dv: u32, face: u32, turn: u32) -> [u32; 2] {
    [x | y << 6 | z << 12 | du << 18 | dv << 22 | 7 << 28, face | turn << 16]
}

/// The ground's colour that a `grounded` row on block `top` takes, bits 20 and 21 of a quad's second word (the shader's
/// `grounded`): 1 straw on savanna grass, 2 sand; 0 its own.
pub fn ground_colour(row: &Row, top: u16) -> u32 {
    static OF: std::sync::LazyLock<[u16; 2]> = std::sync::LazyLock::new(|| ["savanna grass", "sand"].map(|n| crate::blocks::BLOCKS.id(n)));
    if !row.grounded { 0 } else { OF.iter().position(|&b| b == top).map_or(0, |k| k as u32 + 1) }
}

/// Still quads of the clutter on level-0 chunk `key` (its padded `cells`, the `edits` it was made with): each column
/// with a top in it, untouched by an edit, gets what `pick` puts there unless `taken` (cell, year) and not back by the
/// sky's year at `t` (its hemisphere's season, as `pickup_at`). Low plants (`Still::low`) come last.
#[allow(clippy::too_many_arguments)]
pub fn quads(body: &Body, key: Key, cells: &[u16; P * P * P], edits: &[(u32, u16)], still: &Still, t: f64, vegetation: f32, taken: &[(IVec3, u32)]) -> Vec<[u32; 2]> {
    // the flat world lays no clutter (`bake::flat`)
    if body.flat() {
        return Vec::new();
    }
    let (mut out, mut low) = (Vec::new(), Vec::new());
    let Some(seed) = body.baked_seed() else { return out };
    if key.level != 0 || still.faces.is_empty() {
        return out;
    }
    let tile = body.tile(key.face, 0, key.pos.x, key.pos.y);
    // a chunk no ground top lies in (a cave's, the air's) has none: its cells' z range against the tile's
    let c0z = key.pos.z * CS - 1;
    if body.first_air(tile.max as f64) < c0z + 2 || body.first_air(tile.min as f64) > c0z + CS + 1 {
        return out;
    }
    let year = year(t, body.year);
    // ore bodies under the chunk: its columns may hold a sample whatever the biome's roll
    let ores = !body.tile_ores(key.face, key.pos.x, key.pos.y).is_empty();
    let mut edited = [false; P * P];
    for &(c, _) in edits {
        edited[c as usize % (P * P)] = true;
    }
    let c0 = key.pos * CS - 1;
    // the last biome's shares (`may_shares`), and per column whether it has ground (0 not asked, 1 yes, 2 no):
    // a plant's neighbours ask it again
    let mut shares: Option<(u8, Option<(f32, f32, f32)>)> = None;
    let has: [std::cell::Cell<u8>; P * P] = std::array::from_fn(|_| std::cell::Cell::new(0));
    for v in 1..=CS as usize {
        for u in 1..=CS as usize {
            if edited[u + v * P] {
                continue;
            }
            let (i, j) = (c0.x + u as i32, c0.y + v as i32);
            // the roll first: one hash turns most columns away before the ground's lookups
            let bi = tile.biome[u + v * P];
            if shares.is_none_or(|s| s.0 != bi) {
                shares = Some((bi, may_shares(bi, vegetation)));
            }
            if !may_of(shares.unwrap().1, seed, key.face, i, j) && (!ores || sample(body, seed, key.face, i, j).is_none()) {
                continue;
            }
            // shallow fresh water too: a wading plant (reeds) stands in it, nothing else does
            let ground = ground_wet(body, &tile, key.face, i, j, WADE);
            has[u + v * P].set(if ground.is_some() { 1 } else { 2 });
            let Some((z, top, biome, wet)) = ground else { continue };
            let zl = z - c0.z;
            // the chunk that holds the ground cell lays it: that chunk is never all air
            if !(2..=CS + 1).contains(&zl) || cells[pidx(u, v, zl as usize)] != 0 || cells[pidx(u, v, zl as usize - 1)] != top {
                continue;
            }
            let up = body.dir(key.face as usize, i as f64 + 0.5, j as f64 + 0.5);
            let (p8, season) = (part(up, t, body.year), season(up, t, body.year));
            let any = any_season(body, seed, key.face, i, j, biome, top, &tile.trees).filter(|_| !wet);
            let model = any.filter(|p| CLUTTER[p.row].grows(season));
            let grows = stands(plant(seed, key.face, i, j, biome, top, season, vegetation, &tile.trees), any, wet);
            for t in [model, grows].into_iter().flatten() {
                let row = &CLUTTER[t.row];
                // (only a pick-up is ever taken: the list is not looked through for the rest)
                if row.kind == Kind::Pickup && !lies(row, taken.iter().find(|x| x.0 == IVec3::new(i, j, z)).map(|x| x.1), year) {
                    continue;
                }
                let alts = &still.rows[t.row];
                if alts.is_empty() {
                    continue;
                }
                let (a, turn, du, dv) = t.shape(alts.len());
                // a neighbour counts if it grows this row and has ground (none too deep: the bed's open-water edge
                // keeps the light painting). shortcut: the neighbours are asked with this column's biome and ground,
                // and past the chunk's tile their ground is not looked up; fine for a look, revisit if it shows
                let has_ground = |ni: i32, nj: i32| {
                    if ni.div_euclid(CS) != key.pos.x || nj.div_euclid(CS) != key.pos.y {
                        return true;
                    }
                    let h = &has[(ni - c0.x) as usize + (nj - c0.y) as usize * P];
                    if h.get() == 0 {
                        h.set(if ground_under(body, &tile, key.face, ni, nj, WADE).is_some() { 1 } else { 2 });
                    }
                    h.get() == 1
                };
                let inside = || [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|&(di, dj)| has_ground(i + di, j + dj) && plant(seed, key.face, i + di, j + dj, biome, top, season, vegetation, &tile.trees).is_some_and(|o| o.row == t.row));
                let alt = match still.back[t.row] {
                    Some(b) if row.kind == Kind::Plant && inside() => b,
                    _ => alts[a],
                };
                let (first, n) = still.looks[t.row].iter().find(|l| l.0 >> p8 & 1 == 1).map_or(alt, |l| l.1);
                for f in first..first + n {
                    let mut q = quad(u as u32 - 1, v as u32 - 1, zl as u32 - 1, du, dv, f, turn);
                    q[1] |= ground_colour(row, top) << 20;
                    if still.low(&q) { low.push(q) } else { out.push(q) }
                }
            }
        }
    }
    out.extend(low);
    out
}

/// A painting's mean colour over its opaque pixels, packed RGBA8 (r in the low byte).
fn mean_colour(p: &crate::models::Painting) -> u32 {
    let (mut sum, mut n) = ([0u32; 3], 0u32);
    for px in p.px.iter().filter(|px| px[3] >= 128) {
        (0..3).for_each(|k| sum[k] += px[k] as u32);
        n += 1;
    }
    let m = sum.map(|v| v / n.max(1));
    m[0] | m[1] << 8 | m[2] << 16 | 255 << 24
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The data's still models and plants.
    fn still() -> Still {
        let pal = Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        Still::load(&data.join("models"), &data.join("plants"), &pal).0
    }

    /// Grass on savanna grass is straw and a stone on sand is sandy; on other ground, and what has a colour to be known by (a
    /// nugget, a flower), keeps its own.
    #[test]
    fn grass_and_stones_take_the_colour_of_dry_ground() {
        let of = |row: &str, top: &str| ground_colour(CLUTTER.iter().find(|r| r.name == row).unwrap(), crate::blocks::BLOCKS.id(top));
        assert_eq!([of("tall grass", "savanna grass"), of("short grass", "savanna grass"), of("loose stone", "sand"), of("pebbles", "sand")], [1, 1, 2, 2]);
        assert_eq!([of("tall grass", "grass"), of("loose stone", "grass"), of("copper nugget", "sand"), of("flowers", "savanna grass")], [0; 4]);
        // (beside the face's number and its turn, in bits of its own)
        let q = quad(1, 2, 3, 15, 15, 0xffff, 15)[1];
        assert_eq!(q & 3 << 20, 0);
    }

    /// A shrub (four planes or more) is several bulging clumps, not one card cross (ADR 0091): three crosses of
    /// different sizes, set apart in the cell, wider than tall together.
    #[test]
    fn a_shrub_is_several_clumps() {
        let f = plant_faces(4, 40, 40);
        let feet: Vec<glam::Vec3> = f.iter().map(|(v, _)| v[0] + v[2] + v[1] * 0.5).collect();
        let mut centres: Vec<(i32, i32)> = feet.iter().map(|p| ((p.x * 20.0).round() as i32, (p.z * 20.0).round() as i32)).collect();
        centres.sort();
        centres.dedup();
        assert!(centres.len() >= 3, "three clumps or more: {centres:?}");
        let (lo, hi) = feet.iter().fold((glam::Vec3::splat(9.0), glam::Vec3::splat(-9.0)), |(a, b), p| (a.min(*p), b.max(*p)));
        let top = f.iter().map(|(v, _)| v[0].y).fold(0.0f32, f32::max);
        assert!((hi.x - lo.x).max(hi.z - lo.z) > 0.3, "set apart: {lo:?} {hi:?}");
        assert!(f.iter().map(|(v, _)| v[2].length()).fold(9.0f32, f32::min) < 0.9 * f[0].0[2].length().max(1.25), "of different sizes");
        assert!(top < 1.25, "lower than its painting: {top}");
    }

    #[test]
    fn plant_planes_lean_and_cover_ground() {
        // each plane stands on the cell's middle line and leans to its own side, so from above a tuft covers ground
        let f = plant_faces(3, 32, 32);
        for (k, (v, _)) in f.iter().enumerate() {
            let (top, bottom) = (v[0], v[0] + v[2]);
            assert!(bottom.y.abs() < 1e-5 && (top.y - PLANT_LEAN.cos()).abs() < 1e-4, "{k}: {v:?}");
            let lean = glam::Vec2::new(top.x - bottom.x, top.z - bottom.z).length();
            assert!(lean > 0.2, "{k} leans {lean}");
        }
        let dx = |k: usize| f[k].0[0].x + f[k].0[0].z - (f[k].0[0] + f[k].0[2]).x - (f[k].0[0] + f[k].0[2]).z;
        assert!(dx(0).signum() != dx(1).signum() || dx(1).signum() != dx(2).signum(), "they lean by turns");
    }

    /// The pebbles and twigs drawn on the ground look like a stone and a twig to take, and are (bug
    /// 2026-11-25_19-49-14: the grey stones on a beach were decoration, aimed through to the sand).
    #[test]
    fn pebbles_and_twigs_are_taken_as_a_stone_and_a_twig() {
        for (name, gives) in [("pebbles", "loose stone"), ("twigs", "twig")] {
            let r = CLUTTER.iter().find(|r| r.name == name).unwrap();
            assert_eq!((r.kind, r.gives.clone()), (Kind::Pickup, Some((gives.to_string(), 1))), "{name}");
        }
    }

    /// A thing on the ground is aimed at by its own faces (ADR 0144): a ray hits it before the ground behind; one
    /// through its cell beside it falls to the ground block; past reach, or taken, it is not aimed at.
    #[test]
    fn a_thing_is_aimed_at_by_its_own_faces() {
        use glam::DVec3;
        let map = crate::bake::shared(5, 1536);
        let w = World::with_grid(1536, 32, 5, Some(map.clone()), None, 0.0, 0);
        let still = still();
        let b = &w.bodies[0];
        let (f, si, sj) = b.locate(b.spawn);
        let (f, si, sj) = (f as u8, si as i32, sj as i32);
        let mut tried = 0;
        for (i, j) in (-60..=60).flat_map(|a| (-60..=60).map(move |c| (si + a, sj + c))) {
            let tile = b.tile(f, 0, i.div_euclid(CS), j.div_euclid(CS));
            let Some((z, _, _)) = ground(b, &tile, f, i, j) else { continue };
            let at = Block { body: 0, face: f, pos: IVec3::new(i, j, z) };
            let Some(th) = pickup_at(&w, at, 0.0) else { continue };
            let under = Block { pos: at.pos - IVec3::Z, ..at };
            let faces = thing_faces(&w, &still, at, &th);
            assert!(!faces.is_empty(), "{}: faces", CLUTTER[th.row].name);
            // read from the packed table as `Still::push` wrote it: each face, in the grid's cells (the shader
            // places in cells, so metres follow the column's size), as long and wide as its words say, and the
            // thing in its cell, on its floor
            let (alt, ..) = th.shape(still.rows[th.row].len());
            let first = still.rows[th.row][alt].0 as usize;
            let grid = |p: DVec3| w.grid_at(p).2 - at.pos.as_dvec3();
            for (k, [o, u, v]) in faces.iter().enumerate() {
                let word = |n: usize| glam::Vec3::new(f32::from_bits(still.faces[first + k][n]), f32::from_bits(still.faces[first + k][n + 1]), f32::from_bits(still.faces[first + k][n + 2])).length() as f64;
                let (g, gu, gv) = (grid(*o), grid(*u), grid(*v));
                assert!(((gu - g).length() - word(4)).abs() < 2e-3 && ((gv - g).length() - word(8)).abs() < 2e-3, "face {k}: its edges' lengths {} {} against {} {}", (gu - g).length(), (gv - g).length(), word(4), word(8));
                assert!(g.min_element() > -0.3 && g.x < 1.3 && g.y < 1.3 && g.z > -0.05, "face {k} lies in its cell, on its floor: {g:?}");
            }
            // the middle of its first face (a heap of pebbles has gaps: the mean of all its corners can fall between them)
            let [_, u, v] = faces[0];
            let mid = (u + v) * 0.5;
            let up = b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5);
            let eye = w.block_centre(at) + up * 1.8 + up.any_orthonormal_vector() * 0.3;
            // from above the cell: open sky between (no leaves), the block ray meets the ground under
            if crate::edit::aim(&w, eye, (mid - eye).normalize(), 8.0).map(|a| a.0) != Some(under) {
                continue;
            }
            tried += 1;
            let at_it = (mid - eye).normalize();
            // the aim builds no height tile (it runs on the frame thread): in a world that has built none yet it
            // finds nothing, and once the tile is there it finds the thing
            let fresh = World::with_grid(1536, 32, 5, Some(map.clone()), None, 0.0, 0);
            assert!(aim_thing(&fresh, &still, eye, at_it, 8.0, 0.0, 0.0, |_, _| true).is_none(), "no tile built: nothing aimed at");
            assert!(fresh.bodies[0].tile_if_built(f, 0, i.div_euclid(CS), j.div_euclid(CS)).is_none(), "the aim built no tile");
            assert_eq!(
aim_thing(&w, &still, eye, at_it, 8.0, 0.0, 0.0, |_, _| true).map(|a| a.0), Some(at), "{}: aimed at its middle", CLUTTER[th.row].name);
            assert!(aim_thing(&w, &still, eye, at_it, (mid - eye).length() * 0.5, 0.0, 0.0, |_, _| true).is_none(), "out of reach");
            assert!(aim_thing(&w, &still, eye, at_it, 8.0, 0.0, 0.0, |_, _| false).is_none(), "taken");
            // the floor's corner farthest from it, inside its cell: the ray falls to the ground block
            let p = at.pos.as_dvec3();
            let floor = [(0.05, 0.05), (0.95, 0.05), (0.05, 0.95), (0.95, 0.95)].map(|(u, v)| b.centre + b.dir(f as usize, p.x + u, p.y + v) * b.layer_r(p.z));
            let far = floor.into_iter().max_by(|a, c| a.distance(mid).total_cmp(&c.distance(mid))).unwrap();
            let beside = (far - eye).normalize();
            assert!(aim_thing(&w, &still, eye, beside, 8.0, 0.0, 0.0, |_, _| true).is_none(), "{}: beside it", CLUTTER[th.row].name);
            assert_eq!(crate::edit::aim(&w, eye, beside, 8.0).map(|a| a.0), Some(under), "beside it the ground is aimed at");
            if tried >= 8 {
                break;
            }
        }
        assert!(tried >= 3, "{tried} things looked at");
        // the cost, once (the client aims once a frame): from the eye at the spawn, down and ahead
        let (n, t0) = (2000, std::time::Instant::now());
        let e = b.centre + b.spawn * (b.height(b.spawn) + 1.6);
        for k in 0..n {
            let d = (-b.spawn + DVec3::new(0.3, (k % 7) as f64 * 0.1, 0.2)).normalize();
            std::hint::black_box(aim_thing(&w, &still, e, d, 8.0, 0.0, VEGETATION[2], |_, _| true));
        }
        eprintln!("aim_thing: {:.1} us a call", t0.elapsed().as_secs_f64() * 1e6 / n as f64);
    }

    /// A column is touched when the chunk's whole list of edits, as its mesh reads it, has one in it: one at each
    /// padded layer and one past either end, with the client's far summary and without.
    #[test]
    fn a_touched_column_is_one_the_mesh_sees_an_edit_in() {
        let mut w = World::new(256, 32, 1);
        let key = Key { body: 0, face: 2, level: 0, pos: IVec3::new(1, 2, 1) };
        let at = key.pos * CS;
        // a column a layer, -2 to CS + 1 (rows 5 and 6), and the next chunk's columns beside this one
        for (n, dz) in (-2..CS + 2).enumerate() {
            let n = n as i32;
            w.set_block(Block { body: 0, face: 2, pos: at + IVec3::new(n % CS, 5 + n / CS, dz) }, 1);
            w.set_block(Block { body: 0, face: 2, pos: at + IVec3::new(-1, n % CS, dz) }, 1);
        }
        for far in [false, true] {
            if far {
                w.open_far();
            }
            let slow: std::collections::HashSet<usize> = w.edits_for(key).iter().map(|e| e.0 as usize % (P * P)).collect();
            let mut n = 0;
            for (i, j) in (0..CS).flat_map(|i| (0..CS).map(move |j| (i, j))) {
                let is = touched(&w, key, at.x + i, at.y + j);
                assert_eq!(is, slow.contains(&((i + 1) as usize + (j + 1) as usize * P)), "column {i} {j}, far {far}");
                n += is as i32;
            }
            assert_eq!(n, CS + 2, "the padded layers' columns alone");
        }
    }

    /// The aim's cost over a mine, as the client asks it each frame (`open_far`): every other column dug `deep`
    /// blocks from 3 under the ground, 48 m about the spawn.
    /// `cargo test --profile play -p engine aim_over_a_mine_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn aim_over_a_mine_cost() {
        use glam::DVec3;
        let still = still();
        let mut w = World::with_grid(1536, 32, 5, Some(crate::bake::shared(5, 1536)), None, 0.0, 0);
        w.open_far();
        let (f, si, sj) = w.bodies[0].locate(w.bodies[0].spawn);
        let mut dug = 0;
        for deep in [0, 2, 16] {
            for (i, j) in (-24..24).flat_map(|a| (-24..24).map(move |c| (si as i32 + a, sj as i32 + c))) {
                let tile = w.bodies[0].tile(f as u8, 0, i.div_euclid(CS), j.div_euclid(CS));
                let z = w.bodies[0].first_air(tile.h[(i.rem_euclid(CS) + 1) as usize + (j.rem_euclid(CS) + 1) as usize * P]);
                for d in (0..deep).filter(|_| (i + j) % 2 == 0) {
                    w.set_block(Block { body: 0, face: f as u8, pos: IVec3::new(i, j, z - 4 - d) }, 0);
                    dug += 1;
                }
            }
            let b = &w.bodies[0];
            let e = b.centre + b.spawn * (b.height(b.spawn) + 1.6);
            let t0 = std::time::Instant::now();
            for k in 0..2000 {
                // ahead and down, a turn about
                let a = k as f64 * 0.7;
                let (x, y) = (b.spawn.any_orthonormal_vector(), b.spawn.cross(b.spawn.any_orthonormal_vector()));
                let d: DVec3 = (x * a.cos() + y * a.sin() - b.spawn * 0.3).normalize();
                std::hint::black_box(aim_thing(&w, &still, e, d, 8.0, 0.0, VEGETATION[2], |_, _| true));
            }
            println!("{{\"dug\":{},\"aim_us\":{:.1}}}", w.edits.values().map(|m| m.len()).sum::<usize>(), t0.elapsed().as_secs_f64() * 1e6 / 2000.0);
        }
        assert!(dug > 0);
    }

    /// A plant is aimed at by its hit box (ADR 0147): from above at its middle it is hit before the
    /// ground; from the side at its cell's floor corner, outside the box, the ray falls to the ground block; at a
    /// Vegetation that does not draw it, it is not aimed at.
    #[test]
    fn a_plant_is_aimed_at_by_its_box() {
        use glam::DVec3;
        let w = World::with_grid(1536, 32, 5, Some(crate::bake::shared(5, 1536)), None, 0.0, 0);
        let still = still();
        let b = &w.bodies[0];
        let (f, si, sj) = b.locate(b.spawn);
        let (f, si, sj) = (f as u8, si as i32, sj as i32);
        let (mut tried, mut beside, mut fibre) = (0, 0, 0);
        for (i, j) in (-60..=60).flat_map(|a| (-60..=60).map(move |c| (si + a, sj + c))) {
            let tile = b.tile(f, 0, i.div_euclid(CS), j.div_euclid(CS));
            let Some((z, _, _)) = ground_under(b, &tile, f, i, j, WADE) else { continue };
            let at = Block { body: 0, face: f, pos: IVec3::new(i, j, z) };
            let Some(th) = thing_at(&w, at, 0.0, 1.0, false, |_, _| true) else { continue };
            if CLUTTER[th.row].kind != Kind::Plant {
                continue;
            }
            fibre += CLUTTER[th.row].item().is_some() as usize;
            let under = Block { pos: at.pos - IVec3::Z, ..at };
            let faces = thing_faces(&w, &still, at, &th);
            assert_eq!(faces.len(), 6, "{}: a box", CLUTTER[th.row].name);
            let mid = faces.iter().flatten().sum::<DVec3>() / 18.0;
            let up = b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5);
            let eye = w.block_centre(at) + up * 1.8 + up.any_orthonormal_vector() * 0.3;
            let at_it = (mid - eye).normalize();
            if crate::edit::aim(&w, eye, at_it, 8.0).map(|a| a.0) != Some(under) {
                continue;
            }
            tried += 1;
            let name = &CLUTTER[th.row].name;
            assert_eq!(aim_thing(&w, &still, eye, at_it, 8.0, 0.0, 1.0, |_, _| true), Some((at, th)), "{name}: aimed at its middle");
            assert!(aim_thing(&w, &still, eye, at_it, 8.0, 0.0, 0.0, |_, _| true).is_none(), "{name}: not drawn, not aimed at");
            // from the side, 1.5 m out past the floor corner the plant stands furthest from and 0.6 m up, at it
            let p = at.pos.as_dvec3();
            let point = |u: f64, v: f64, l: f64| b.centre + b.dir(f as usize, p.x + u, p.y + v) * b.layer_r(p.z + l);
            let off = plant_turn(f, i, j, false).0;
            let (su, sv) = (if off.x > 0.0 { 1.0 } else { -1.0 }, if off.y > 0.0 { 1.0 } else { -1.0 });
            let corner = point(0.5 - 0.46 * su, 0.5 - 0.46 * sv, 0.0);
            let side = point(0.5 - 1.5 * su, 0.5 - 1.5 * sv, 0.6);
            let dir = (corner - side).normalize();
            if crate::edit::aim(&w, side, dir, 8.0).map(|a| a.0) == Some(under) {
                beside += 1;
                assert_ne!(aim_thing(&w, &still, side, dir, 8.0, 0.0, 1.0, |_, _| true).map(|a| a.0), Some(at), "{name}: beside its box");
            }
            if tried >= 12 {
                break;
            }
        }
        assert!(tried >= 3 && beside >= 1 && fibre >= 1, "{tried} plants looked at, {beside} from the side, {fibre} giving fibre");
    }

    /// Bug report 2026-11-29_08-11-23 ("non selectable grass"): a plant set off its cell's middle reaches over into
    /// the next column; looked at from above where it overhangs, it is aimed at, not the ground under it.
    #[test]
    fn a_plant_is_aimed_at_where_it_overhangs_the_next_column() {
        let w = World::with_grid(1536, 32, 5, Some(crate::bake::shared(5, 1536)), None, 0.0, 0);
        let still = still();
        let b = &w.bodies[0];
        let (f, si, sj) = b.locate(b.spawn);
        let (f, si, sj) = (f as u8, si as i32, sj as i32);
        let mut tried = 0;
        for (i, j) in (-60..=60).flat_map(|a| (-60..=60).map(move |c| (si + a, sj + c))) {
            let tile = b.tile(f, 0, i.div_euclid(CS), j.div_euclid(CS));
            let Some((z, _, _)) = ground_under(b, &tile, f, i, j, WADE) else { continue };
            let at = Block { body: 0, face: f, pos: IVec3::new(i, j, z) };
            let Some(th) = thing_at(&w, at, 0.0, 1.0, false, |_, _| true) else { continue };
            if CLUTTER[th.row].kind != Kind::Plant {
                continue;
            }
            let shrub = still.faces[still.rows[th.row][th.shape(still.rows[th.row].len()).0].0 as usize][13] & SHRUB != 0;
            let (off, wide, _) = plant_turn(f, i, j, shrub);
            let su = if off.x > 0.0 { 1.0 } else { -1.0 };
            let u = 0.5 + off.x + su * (PLANT_BOX * wide - 0.03);
            if (0.0..1.0).contains(&u) {
                continue;
            }
            let next = Block { pos: at.pos + IVec3::new(su as i32, 0, 0), ..at };
            if crate::blocks::BLOCKS.get(w.block(next)).is_some_and(|d| d.solid) || (-1..=1).any(|dz| thing_at(&w, Block { pos: next.pos + IVec3::Z * dz, ..next }, 0.0, 1.0, false, |_, _| true).is_some()) {
                continue;
            }
            let p = at.pos.as_dvec3();
            let up = b.dir(f as usize, p.x + u, p.y + 0.5 + off.y);
            let eye = b.centre + up * b.layer_r(p.z + 1.8);
            if crate::edit::aim(&w, eye, -up, 8.0).is_none() {
                continue;
            }
            tried += 1;
            assert_eq!(aim_thing(&w, &still, eye, -up, 8.0, 0.0, 1.0, |_, _| true), Some((at, th)), "{}: aimed at where it overhangs", CLUTTER[th.row].name);
            if tried >= 8 {
                break;
            }
        }
        assert!(tried >= 2, "{tried} overhanging plants looked at");
    }

    /// Bug 2026-11-19_03-41-59 (reeds' selection box took the whole block): a plant's outline and hit box stand where
    /// its planes are drawn, off the middle, sized by its column's hash as `still_local` does, narrower than its cell.
    #[test]
    fn a_plants_box_stands_where_its_planes_are_drawn() {
        use glam::{DVec2, DVec3};
        let w = World::with_grid(1536, 32, 5, Some(crate::bake::shared(5, 1536)), None, 0.0, 0);
        let still = still();
        let b = &w.bodies[0];
        let (f, si, sj) = b.locate(b.spawn);
        let (f, si, sj) = (f as u8, si as i32, sj as i32);
        let mut seen = 0;
        for (i, j) in (-60..=60).flat_map(|a| (-60..=60).map(move |c| (si + a, sj + c))) {
            let tile = b.tile(f, 0, i.div_euclid(CS), j.div_euclid(CS));
            let Some((z, _, _)) = ground_under(b, &tile, f, i, j, WADE) else { continue };
            let at = Block { body: 0, face: f, pos: IVec3::new(i, j, z) };
            let Some(th) = thing_at(&w, at, 0.0, 1.0, false, |_, _| true) else { continue };
            if CLUTTER[th.row].kind != Kind::Plant {
                continue;
            }
            let name = &CLUTTER[th.row].name;
            // the planes as still_local draws them, in the cell's (i, j, layer): turned, sized, set off its middle
            let alts = &still.rows[th.row];
            let (first, n) = alts[th.shape(alts.len()).0];
            let faces = &still.faces[first as usize..(first + n) as usize];
            // (a shrub's clumps stand off its middle: the box is round its middle, not their foot)
            if faces[0][13] & SHRUB != 0 {
                continue;
            }
            let (off, wide, high) = plant_turn(f, i, j, false);
            let (mut bottom, mut top) = (Vec::new(), 0.0f64);
            for q in faces {
                let v = |k: usize| DVec3::new(f32::from_bits(q[k]) as f64, f32::from_bits(q[k + 1]) as f64, f32::from_bits(q[k + 2]) as f64);
                for m in [v(0), v(0) + v(4), v(0) + v(8), v(0) + v(4) + v(8)] {
                    // (the turn about the plant's own up moves no corner's height, nor the middle of its foot)
                    if m.y.abs() < 1e-4 {
                        bottom.push(DVec2::new(0.5 + off.x, 0.5 + off.y) + DVec2::new(m.x - 0.5, -(m.z - 0.5)) * wide);
                    }
                    top = top.max(m.y * high);
                }
            }
            let foot = bottom.iter().sum::<DVec2>() / bottom.len() as f64;
            // the box's corners back in the cell: its floor's middle, its height, its width
            let boxed = thing_faces(&w, &still, at, &th);
            let cell = |x: DVec3| w.grid_at(x).2 - at.pos.as_dvec3();
            let corners: Vec<DVec3> = boxed.iter().flatten().map(|&x| cell(x)).collect();
            let lo = corners.iter().fold(DVec3::splat(f64::MAX), |a, c| a.min(*c));
            let hi = corners.iter().fold(DVec3::splat(f64::MIN), |a, c| a.max(*c));
            let mid = DVec2::new(lo.x + hi.x, lo.y + hi.y) * 0.5;
            assert!((mid - foot).length() < 0.01, "{name} at {i} {j}: the box's middle {mid:?}, its planes' foot {foot:?}");
            assert!((hi.z - top).abs() < 0.01, "{name} at {i} {j}: the box {} high, its planes {top}", hi.z);
            assert!(hi.x - lo.x < 0.95 && hi.y - lo.y < 0.95, "{name} at {i} {j}: the box {:?} wide, the whole cell", hi - lo);
            seen += 1;
            if seen >= 20 {
                break;
            }
        }
        assert!(seen >= 5, "{seen} plants looked at");
    }

    /// Flint (ADR 0097, more of it ADR 0288) lies where a new player looks first: near the spawn of every seed, at least `NEAR` within
    /// 60 m, and each one near water (a bank, a beach, a gravel bar) or over limestone or marble.
    #[test]
    fn flint_lies_within_a_short_walk_of_every_spawn() {
        use crate::world::{Block, World};
        const NEAR: usize = 30;
        let flint = CLUTTER.iter().position(|r| r.name == "flint").unwrap();
        for seed in [5, 11, 23] {
            let w = World::with_grid(1536, 32, seed, Some(crate::bake::shared(seed, 1536)), None, 0.0, 0);
            let b = &w.bodies[0];
            let (f, si, sj) = b.locate(b.spawn);
            let (f, si, sj) = (f as u8, si as i32, sj as i32);
            let mut found = Vec::new();
            for (i, j) in (-60..=60).flat_map(|a| (-60..=60).map(move |c| (si + a, sj + c))).filter(|&(i, j)| ((i - si).pow(2) + (j - sj).pow(2)) <= 3600) {
                let tile = b.tile(f, 0, i.div_euclid(CS), j.div_euclid(CS));
                let Some((z, _, _)) = ground(b, &tile, f, i, j) else { continue };
                if pickup_at(&w, Block { body: 0, face: f, pos: IVec3::new(i, j, z) }, 0.0).is_some_and(|t| t.row == flint) {
                    found.push((i, j));
                }
            }
            eprintln!("seed {seed}: {} flints within 60 m of the spawn", found.len());
            assert!(found.len() >= NEAR, "seed {seed}: {} flints within 60 m of the spawn", found.len());
            for &(i, j) in &found {
                assert!(wet_or_over(b, f, i, j, &CLUTTER[flint]), "seed {seed}: a flint at ({i}, {j}) neither near water nor over its rock");
            }
            // the rule picks places: most dry land of the face is neither by water nor over limestone. Not held on seed
            // 5: hill country has about four times the lakes, and on its face more than half the dry land lies by open
            // water (3,332 of 6,290 columns; 2,926 of 6,127 on the land before it). Seeds 11 and 23: 28% and 30%
            let sea = b.sea.unwrap();
            let land: Vec<_> = (0..b.n).step_by(13).flat_map(|i| (0..b.n).step_by(13).map(move |j| (i, j))).filter(|&(i, j)| b.first_air(b.col_height(f, i, j)) as f64 > sea + 2.0).collect();
            let ok = land.iter().filter(|&&(i, j)| wet_or_over(b, f, i, j, &CLUTTER[flint])).count();
            eprintln!("seed {seed}: {ok} of {} dry columns take flint", land.len());
            assert!(seed == 5 || ok * 2 < land.len(), "seed {seed}: {ok} of {} dry columns take flint", land.len());
        }
    }

    /// Limestone seldom shows at the ground (none within 400 m of three starts, 2026-12-26), so lime for glass also lies on the
    /// banks and beaches: shells, a handful within a short walk of every spawn, by the water and nowhere else.
    #[test]
    fn shells_for_glass_lie_by_the_water_near_every_spawn() {
        use crate::world::{Block, World};
        let shells = CLUTTER.iter().position(|r| r.name == "shells").expect("a row of shells");
        assert!(CLUTTER[shells].wild && CLUTTER[shells].seasons == 15);
        for seed in [5, 11, 23] {
            let w = World::with_grid(1536, 32, seed, Some(crate::bake::shared(seed, 1536)), None, 0.0, 0);
            let b = &w.bodies[0];
            let (f, si, sj) = b.locate(b.spawn);
            let (f, si, sj) = (f as u8, si as i32, sj as i32);
            let mut found = 0;
            for (i, j) in (-150..=150).flat_map(|a| (-150..=150).map(move |c| (si + a, sj + c))).filter(|&(i, j)| (0..b.n).contains(&i) && (0..b.n).contains(&j)) {
                let tile = b.tile(f, 0, i.div_euclid(CS), j.div_euclid(CS));
                let Some((z, _, _)) = ground(b, &tile, f, i, j) else { continue };
                if pickup_at(&w, Block { body: 0, face: f, pos: IVec3::new(i, j, z) }, 0.0).is_some_and(|t| t.row == shells) {
                    assert!(wet_or_over(b, f, i, j, &CLUTTER[shells]), "seed {seed}: shells at ({i}, {j}), away from water");
                    found += 1;
                }
            }
            eprintln!("seed {seed}: {found} shells within 150 m of the spawn");
            assert!((8..400).contains(&found), "seed {seed}: {found} shells within 150 m of the spawn");
        }
    }

    /// Ore samples (ADR 0138): every kind's sample has a pick-up row; over the bodies
    /// of the kinds that have one their item lies loose on the dry ground, about `SAMPLE_EVERY_M2` apart at the
    /// middle and thinning to none at the spread's rim, and none lies off every body's spread.
    #[test]
    fn samples_lie_over_the_bodies_and_not_away_from_them() {
        use crate::ore::{MINERALS, SAMPLE_EVERY_M2, SAMPLE_SPREAD_M};
        use crate::world::{Block, World};
        for k in &MINERALS.kinds {
            if let Some(s) = &k.sample {
                assert!(SAMPLES[MINERALS.kinds.iter().position(|o| o.name == k.name).unwrap()].is_some_and(|r| CLUTTER[r].gives.as_ref().is_some_and(|g| &g.0 == s) && CLUTTER[r].kind == Kind::Pickup), "{}: a pick-up row gives '{s}'", k.name);
            }
        }
        let w = World::baked(1536, 32, 7);
        let b = &w.bodies[0];
        let (mut seen, mut want, mut kinds) = (0usize, 0.0f64, std::collections::BTreeSet::new());
        for o in &b.ores {
            let Some(row) = SAMPLES[o.kind as usize] else { continue };
            let r = (o.a.max(o.b).max(SAMPLE_SPREAD_M) + 8.0).ceil() as i32;
            let (ci, cj) = (o.at.x as i32, o.at.y as i32);
            for (i, j) in (ci - r..=ci + r).flat_map(|i| (cj - r..=cj + r).map(move |j| (i, j))).filter(|&(i, j)| (0..b.n).contains(&i) && (0..b.n).contains(&j)) {
                let tile = b.tile(o.face, 0, i.div_euclid(CS), j.div_euclid(CS));
                let Some((z, _, _)) = ground(b, &tile, o.face, i, j) else { continue };
                let here = pickup_at(&w, Block { body: 0, face: o.face, pos: IVec3::new(i, j, z) }, 0.0).is_some_and(|t| t.row == row);
                let others = b.ores.iter().any(|p| SAMPLES[p.kind as usize] == Some(row) && p != o && p.face == o.face && p.spread(i, j).is_some());
                match o.spread(i, j) {
                    Some(q) => {
                        want += (1.0 - q) / SAMPLE_EVERY_M2;
                        seen += here as usize;
                        kinds.insert(o.kind);
                    }
                    None => assert!(!here || others, "{}: a sample at ({i}, {j}) off its body's spread", MINERALS.kinds[o.kind as usize].name),
                }
            }
        }
        eprintln!("{seen} samples over {} kinds' bodies, {want:.1} expected", kinds.len());
        assert!(kinds.len() >= 3 && want > 20.0, "{} kinds, {want} expected", kinds.len());
        assert!((0.7..1.4).contains(&(seen as f64 / want)), "{seen} samples, {want:.1} expected");
    }

    #[test]
    fn the_rows_load_and_the_biomes_name_them() {
        let rows = &*CLUTTER;
        // (pebbles and twigs are pick-ups since ADR 0214; fallen leaves one that gives nothing, 2026-12-01)
        assert!(rows.iter().find(|r| r.name == "fallen leaves").is_some_and(|r| r.kind == Kind::Pickup && r.gives.is_none() && r.regrow));
        assert!(crate::biomes::ROWS.biomes.iter().filter(|b| !b.clutter.is_empty()).count() >= 4);
        // every row that gives something (a pick-up always, a plant when cut) names an item of data/items.toml
        for r in rows.iter().filter(|r| r.gives.is_some()) {
            assert!(r.item().is_some(), "{}: gives {:?}, an item of data/items.toml", r.name, r.gives);
        }
        let bad = |t: &str| parse(t).is_err();
        assert!(bad("[[clutter]]\nname = \"x\"\nkind = \"pickup\"\non = [\"no such block\"]\n"));
        assert!(bad("[[clutter]]\nname = \"x\"\nkind = \"decoration\"\non = [\"grass\"]\n"), "no decoration kind: what lies there is broken or taken");
        assert!(bad("[[clutter]]\nname = \"x\"\nkind = \"pickup\"\ngives = [\"stick\", 0]\non = [\"grass\"]\n"), "at least one");
        assert!(bad("[[clutter]]\nname = \"x\"\nkind = \"pickup\"\non = [\"grass\"]\nseason = [\"monsoon\"]\n"));
        assert!(!bad("[[clutter]]\nname = \"x\"\nkind = \"pickup\"\non = [\"grass\"]\nseason = [\"autumn\"]\n"), "a pick-up may give nothing");
    }

    /// Every plant drawn can be cut (2026-12-06, "there are fake grasses again u cannot mine"): where the mesher draws
    /// one, a click reaches it once what lies there is taken, whatever pick-up any season puts on its column.
    #[test]
    fn every_plant_drawn_can_be_cut() {
        let w = World::with_grid(1536, 32, 5, Some(crate::bake::shared(5, 1536)), None, 0.0, 0);
        let b = &w.bodies[0];
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let pal = Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let still = Still::load(&data.join("models"), &data.join("plants"), &pal).0;
        let (f, si, sj) = b.locate(b.spawn);
        let (x0, y0) = (si as i32 / CS, sj as i32 / CS);
        let (mut plants, mut fake) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
        for t in [0.0, 0.3, 0.55].map(|s| s * w.sky.year) {
            for (x, y) in (-3..=3).flat_map(|a| (-3..=3).map(move |c| (x0 + a, y0 + c))) {
                let tile = b.tile(f as u8, 0, x, y);
                for z in (b.first_air(tile.min as f64) - 1).div_euclid(CS)..=(b.first_air(tile.max as f64) - 1).div_euclid(CS) {
                    let key = Key { body: 0, face: f as u8, level: 0, pos: IVec3::new(x, y, z) };
                    let crate::world::Gen::Cells(c) = crate::world::generate(b, key, &[]) else { continue };
                    for [lo, hi] in quads(b, key, &c, &[], &still, t, VEGETATION[2], &[]) {
                        if still.faces[(hi & 0xffff) as usize][13] & PLANT == 0 {
                            continue;
                        }
                        let pos = key.pos * CS + IVec3::new((lo & 63) as i32, (lo >> 6 & 63) as i32, (lo >> 12 & 63) as i32);
                        let at = Block { body: 0, face: f as u8, pos };
                        plants.insert(pos.to_array());
                        // (all that lies there taken)
                        if !thing_at(&w, at, t, VEGETATION[2], false, |_, _| false).is_some_and(|th| CLUTTER[th.row].kind == Kind::Plant) {
                            fake.insert(pos.to_array());
                        }
                    }
                }
            }
        }
        assert!(plants.len() > 1000, "{} plants", plants.len());
        assert!(fake.is_empty(), "{} of {} plants cannot be cut", fake.len(), plants.len());
    }

    /// Every row's model and painting load and fit the palette and the face table (ADR 0081, 0082).
    #[test]
    fn every_row_has_a_model_that_loads() {
        let pal = Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let (s, bad) = Still::load(&data.join("models"), &data.join("plants"), &pal);
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!(s.rows.len(), CLUTTER.len());
        assert!(s.rows.iter().all(|a| !a.is_empty()), "every row has a model or painting");
        // the meadow ground the far grass tops take is face 0, three 32 px tiles side by side (ADR 0091)
        assert_eq!(s.faces[0][13], MEADOW, "the meadow ground is face 0");
        assert_eq!(s.faces[0][12], 96 | 32 << 16, "three tiles of 32 x 32");
        let mean = s.faces[0][14].to_le_bytes();
        assert!(mean[3] == 255 && mean[1] > mean[0] && mean[1] > mean[2], "the meadow ground's mean is green: {mean:?}");
        // (64 bytes each on the GPU; a quad names one of 65,536)
        assert!(s.faces.len() < 12000, "{} faces", s.faces.len());
        // in the cell's metres: every corner within a block of the cell (a plant up to 2.5 m high), none of them
        // in pixels or voxels
        // (what grows in a cave hangs or leans into the next cell: up to two)
        let cave = |k: u32| CLUTTER.iter().zip(&s.rows).any(|(r, alts)| r.cave.is_some() && alts.iter().any(|a| (a.0..a.0 + a.1).contains(&k)));
        for (_, f) in s.faces.iter().enumerate().filter(|(k, _)| !cave(*k as u32)) {
            let o = [0, 1, 2].map(|k| f32::from_bits(f[k]));
            let top = if f[13] & PLANT != 0 { 2.5 } else { 1.5 };
            assert!(o.iter().all(|v| (-0.5..=top).contains(v)), "{o:?}");
            assert!(o[1] >= -0.05, "nothing below the ground: {o:?}");
        }
        for (r, row) in CLUTTER.iter().enumerate() {
            assert_eq!(s.looks[r].len(), row.looks.len(), "{}: a painting per look", row.name);
            let plant = s.faces[s.rows[r][0].0 as usize][13] & PLANT != 0;
            assert_eq!(plant, row.kind == Kind::Plant, "{}", row.name);
            // a shrub (four planes or more) is drawn wide and lopsided and reaches twice as far (ADR 0091)
            let shrub = s.faces[s.rows[r][0].0 as usize][13] & SHRUB != 0;
            assert_eq!(shrub, plant && row.planes >= 4, "{}", row.name);
        }
        // a plant's plane is one face, not two back to back (it is drawn from both sides), and the wild flowers of 2026-12-23
        // stay cheap: no more faces than two tufts of grass
        for (r, row) in CLUTTER.iter().enumerate().filter(|r| r.1.kind == Kind::Plant) {
            for &(from, n) in &s.rows[r] {
                let of = |i: usize| {
                    let f = &s.faces[from as usize + i];
                    let v = |k: usize| glam::Vec3::from([k, k + 1, k + 2].map(|k| f32::from_bits(f[k])));
                    (v(0) + (v(4) + v(8)) * 0.5, v(4).cross(v(8)).normalize_or_zero())
                };
                let twice = (1..n as usize).any(|i| of(i).0.distance(of(i - 1).0) < 1e-4 && of(i).1.dot(of(i - 1).1) < -0.99);
                println!("{}: {n} faces", row.name);
                assert!(!twice, "{}: a plane drawn twice", row.name);
            }
        }
        let flowers = CLUTTER.iter().position(|r| r.name == "bluebell").unwrap();
        for (r, row) in CLUTTER.iter().enumerate().skip(flowers).filter(|r| r.1.kind == Kind::Plant) {
            assert!(s.rows[r].iter().all(|a| a.1 <= 8), "{}: {:?}", row.name, s.rows[r]);
        }
        // the reeds are drawn from a model (2026-12-06): its boxes, no outlines and no darker inside
        let reeds = CLUTTER.iter().position(|r| r.name == "reeds").unwrap();
        assert!(s.rows[reeds].len() == 1 && s.back[reeds].is_none() && s.rows[reeds][0].1 > 6, "reeds.toml's boxes: {:?}", s.rows[reeds]);
        assert!(CLUTTER[reeds].wades, "reeds stand in shallow water");
        // the flowers are of kinds (2026-12-22): daisies, poppies, buttercups, lupins, all swayed as plants
        let flowers = &s.rows[CLUTTER.iter().position(|r| r.name == "flowers").unwrap()];
        assert!(flowers.len() == 4 && flowers.iter().all(|f| s.faces[f.0 as usize][13] & PLANT != 0), "{flowers:?}");
    }

    /// Bug 2026-11-13_14-24-52 (ADR 0099): twigs, stones and grass too small to read from standing height. A
    /// row's longest box edge in metres: a fallen branch 0.6 m or more, a twig 0.75, stones 0.3; short grass
    /// mostly 0.6 m high, with one young outline lower.
    #[test]
    fn clutter_reads_from_standing_height() {
        let pal = Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let (s, _) = Still::load(&data.join("models"), &data.join("plants"), &pal);
        let edge = |f: &[u32; 16], k: usize| glam::Vec3::from_array([k, k + 1, k + 2].map(|i| f32::from_bits(f[i]))).length();
        let row = |name: &str| &s.rows[CLUTTER.iter().position(|r| r.name == name).unwrap()];
        let longest = |&(first, n): &(u32, u32)| (first..first + n).map(|i| edge(&s.faces[i as usize], 4).max(edge(&s.faces[i as usize], 8))).fold(0.0, f32::max);
        for (name, least) in [("twigs", 0.6), ("twig", 0.75), ("pebbles", 0.3), ("loose stone", 0.3)] {
            for alt in row(name) {
                assert!(longest(alt) >= least, "{name}: {} m, at least {least}", longest(alt));
            }
        }
        // a plant's planes are as high as its painting along `ev`
        let high: Vec<f32> = row("short grass").iter().map(|&(first, _)| edge(&s.faces[first as usize], 8)).collect();
        assert!(high.iter().filter(|&&h| h >= 0.6).count() >= 3, "short grass mostly tall: {high:?}");
        assert!(high.iter().any(|&h| h < 0.5), "and a young one: {high:?}");
    }

    /// The review of 2026-11-13: the season alone turns at a season's middle, so a year began without a new mesh
    /// and a regrowing pick-up taken then stayed drawn; the stamp turns at both.
    #[test]
    fn the_stamp_turns_with_the_season_and_the_year() {
        let y = crate::sky::YEAR;
        let season_only = |t: f64| (t / y * 4.0).round() as i64;
        assert_eq!(season_only(y - 1.0), season_only(y + 1.0), "the old key missed the year's start");
        assert_ne!(stamp(y - 1.0, y), stamp(y + 1.0, y));
        assert_ne!(stamp(y * 0.125 - 1.0, y), stamp(y * 0.125 + 1.0, y), "a season's middle");
        assert_ne!(stamp(y * 0.25 - 1.0, y), stamp(y * 0.25 + 1.0, y), "a season's halves (ADR 0091's looks)");
        assert_eq!(stamp(y * 0.3, y), stamp(y * 0.32, y));
        // the stamp turns wherever any part does, in either hemisphere
        for k in 0..800 {
            let t = y * k as f64 / 400.0;
            for z in [0.9, -0.9] {
                let up = glam::DVec3::new(0.4, 0.0, z).normalize();
                if stamp(t, y) == stamp(t + y / 400.0, y) {
                    assert_eq!(part(up, t + 1.0, y), part(up, t + y / 400.0 - 1.0, y), "t {t}");
                }
            }
        }
    }

    /// A plant row (ADR 0091): planes 2 to 4 on a plant only, looks by parts of the year.
    #[test]
    fn plant_rows_are_checked() {
        let bad = |t: &str| parse(t).is_err();
        let row = |extra: &str| format!("[[clutter]]\nname = \"x\"\nkind = \"plant\"\ngives = [\"plant fibre\", 1]\non = [\"grass\"]\n{extra}");
        assert!(!bad(&row("")));
        assert_eq!(parse(&row("")).unwrap()[0].planes, 2, "two planes unless it says");
        assert!(!bad(&row("planes = 4\nlooks = { fruit = [\"late summer\"], bloom = [\"spring\"] }\n")));
        assert!(bad(&row("planes = 1\n")) && bad(&row("planes = 5\n")));
        // a plant that stands in shallow fresh water too (reeds), and only a plant
        assert!(!bad(&row("wades = true\n")));
        assert!(bad("[[clutter]]\nname = \"x\"\nkind = \"pickup\"\non = [\"grass\"]\nwades = true\n"), "wading is a plant's");
        assert!(bad(&row("looks = { fruit = [\"midsummer\"] }\n")));
        assert!(bad("[[clutter]]\nname = \"x\"\nkind = \"pickup\"\non = [\"grass\"]\nplanes = 2\n"), "planes are a plant's");
        // no fake clutter: a plant gives what it is cut for
        assert!(bad("[[clutter]]\nname = \"x\"\nkind = \"plant\"\non = [\"grass\"]\n"), "a plant that gives nothing");
        assert!(bad("[[clutter]]\nname = \"x\"\nkind = \"pickup\"\non = [\"grass\"]\nlooks = { a = [\"spring\"] }\n"));
        let r = &parse(&row("looks = { fruit = [\"late summer\"], bloom = [\"spring\"] }\n")).unwrap()[0];
        assert_eq!(r.looks, vec![("bloom".to_string(), 0b11), ("fruit".to_string(), 0b1000)]);
        let plants: Vec<(&str, u8)> = CLUTTER.iter().filter(|r| r.kind == Kind::Plant).map(|r| (r.name.as_str(), r.seasons)).collect();
        assert_eq!(plants, [("short grass", 0b111), ("tall grass", 0b111), ("fern", 0b111), ("reeds", 0b111), ("flowers", 0b11), ("berry bush", 0b111), ("wild wheat", 0b110), ("bluebell", 0b1), ("wood anemone", 0b1), ("foxglove", 0b10), ("cornflower", 0b10), ("wild tulip", 0b1), ("sunflower", 0b110), ("heather", 0b110), ("arctic poppy", 0b11), ("cotton grass", 0b11), ("fireweed", 0b110), ("yellow iris", 0b11), ("sea thrift", 0b11), ("desert marigold", 0b101), ("aloe", 0b1111), ("hibiscus", 0b1111), ("orchid", 0b1111), ("edelweiss", 0b10), ("gentian", 0b110)], "and the seasons each grows in, spring first");
        // no fake clutter: every plant is cut for what it gives (`parse` refuses one that gives nothing)
        assert!(CLUTTER.iter().filter(|r| r.kind == Kind::Plant).all(|r| r.gives.is_some()), "a plant gives");
        assert!(CLUTTER.iter().any(|r| r.name == "wild berries"), "the berries are a pick-up");
    }

    /// Near the equator, where the compass says there are no seasons, wild plants and forage are there all year, but no leaves have
    /// fallen; a little further out the year turns.
    #[test]
    fn the_tropics_have_no_seasons() {
        let y = crate::sky::YEAR;
        let at = |lat: f64| glam::DVec3::new(lat.to_radians().cos(), 0.0, lat.to_radians().sin());
        let row = |n: &str| CLUTTER.iter().find(|r| r.name == n).unwrap();
        for k in 0..32 {
            let t = y * (k as f64 + 0.5) / 32.0;
            for lat in [-9.0, 0.0, 9.0] {
                assert_eq!((season(at(lat), t, y), part(at(lat), t, y)), (NO_SEASON, 2), "{lat} at {t}");
            }
            for lat in [-12.0, 12.0] {
                assert_eq!(season(at(lat), t, y), part(at(lat), t, y) / 2, "{lat} at {t}");
            }
        }
        for n in ["mushroom", "wild berries", "morel", "wild potato", "desert marigold", "tall grass"] {
            assert!(row(n).grows(NO_SEASON), "{n}");
        }
        assert!(!row("fallen leaves").grows(NO_SEASON) && row("fallen leaves").grows(2));
        assert_eq!(CLUTTER.iter().filter(|r| !r.tropics).count(), 1);
        let grass = crate::blocks::BLOCKS.id("grass");
        let b = crate::biomes::ROWS.biomes.iter().position(|b| b.name == "temperate forest").unwrap() as u8;
        let stands = |s: u8| (0..200).flat_map(|i| (0..200).map(move |j| (i, j))).filter(|&(i, j)| plant(7, 2, i, j, b, grass, s, 1.0, &[]).is_some()).count();
        assert!(stands(NO_SEASON) >= stands(1), "as many plants as in summer at least");
    }

    /// The parts of the year: eighths, early and late halves of `season`'s seasons (ADR 0091).
    #[test]
    fn parts_halve_the_seasons() {
        let up = glam::DVec3::new(0.3, 0.0, 0.9).normalize();
        let y = crate::sky::YEAR;
        let mut seen = [false; 8];
        for k in 0..400 {
            let t = y * k as f64 / 400.0;
            let p = part(up, t, y);
            seen[p as usize] = true;
            assert_eq!(season(up, t, y), p / 2);
            let phase = crate::sky::season_at(up, t, y).0;
            assert_eq!(p % 2 == 1, phase - phase.round() >= 0.0, "t {t}: late is past the middle");
        }
        assert!(seen.iter().all(|&s| s));
        assert_eq!(part_bits("summer"), Some(0b1100));
        assert_eq!(part_bits("late summer"), Some(0b1000));
        assert_eq!(part_bits("early winter"), Some(0b0100_0000));
        assert_eq!(part_bits("late"), None);
    }

    /// Dense meadows (ADR 0091): plants cover most open meadow; the Vegetation setting thins them as a subset
    /// and moves no pick-up.
    #[test]
    fn vegetation_scales_plants_only() {
        let bi = crate::biomes::ROWS.biomes.iter().position(|b| b.name == "grassland").unwrap() as u8;
        let meadow = crate::blocks::BLOCKS.id("meadow grass");
        let w = crate::world::World::with_map(256, 32, 1, None);
        let body = &w.bodies[0];
        let n = 200 * 200;
        let mut count = [0usize; 3];
        for i in 0..200 {
            for j in 0..200 {
                let at = |v: f32| plant(9, 1, i, j, bi, meadow, 1, v, &[]);
                let k = VEGETATION.map(at);
                for (c, t) in count.iter_mut().zip(&k) {
                    *c += t.is_some() as usize;
                }
                if let Some(t) = k[0] {
                    assert_eq!(k[2], Some(t), "few is a subset of many");
                    assert_eq!(CLUTTER[t.row].kind, Kind::Plant);
                }
                // the review of 2026-11-13: plants shared the models' roll and hopped with the seasons' models; now
                // that roll lays no plant
                if let Some(m) = pick(body, 9, 1, i, j, bi, meadow, 1, &[]) {
                    assert_ne!(CLUTTER[m.row].kind, Kind::Plant);
                }
            }
        }
        // short grass fills what the tall leaves open: no bare ground between tufts (the overseer, 2026-11-13)
        assert!(count[1] * 100 > n * 85, "85 % or more of open meadow has a plant at normal: {count:?} of {n}");
        // the overseer's call of 2026-11-13: kinds grow in drifts of their own, not sprinkled evenly; a uniform
        // pick would make two neighbours alike about (0.45/0.75)^2 + .. = 0.42 of the time
        let (mut same, mut pairs) = (0, 0);
        for i in 0..200 {
            for j in 0..200 {
                if let (Some(a), Some(b)) = (plant(9, 1, i, j, bi, meadow, 1, 1.0, &[]), plant(9, 1, i + 1, j, bi, meadow, 1, 1.0, &[])) {
                    pairs += 1;
                    same += (a.row == b.row) as usize;
                }
            }
        }
        assert!(same * 10 > pairs * 6, "neighbours alike {same} of {pairs}");
        assert!(count[0] < count[1] && count[1] < count[2], "{count:?}");
    }

    /// The tint (ADR 0091): yellow-green where it is dry and warm, deep green where it is wet, yellower in autumn
    /// than in spring, its bits round-trip.
    #[test]
    fn the_tint_follows_the_climate_and_the_season() {
        let (dry, wet) = (tint(0.9, 0.05, 2, 1.0), tint(0.6, 0.95, 2, 1.0));
        assert!(dry[0] > dry[2] * 2.0 && dry[0] > dry[1] * 0.95, "yellow-green: {dry:?}");
        assert!(dry.iter().chain(&wet).all(|&v| v <= 1.4), "it hardly brightens: {dry:?}");
        // a painting's mid green (0.3, 0.6, 0.15) comes out as a dry grass's yellow where it is driest, as the
        // savanna's ground is: red at least four fifths of green
        let g = tint(1.0, 0.0, 2, 1.0);
        assert!(0.3 * g[0] >= 0.8 * 0.6 * g[1], "dry grass yellow: {g:?}");
        // and a temperate meadow (heat and wetness halfway) stays green, red under green
        let m = tint(0.5, 0.5, 2, 1.0);
        assert!(m[0] < m[1], "a temperate meadow green: {m:?}");
        assert!(wet[1] > wet[0] && wet[1] > wet[2] && wet[1] < 1.0, "deep green: {wet:?}");
        assert!(dry[0] / dry[1] > wet[0] / wet[1] + 0.2);
        let (spring, autumn) = (tint(0.5, 0.5, 0, 1.0), tint(0.5, 0.5, 4, 1.0));
        assert!(autumn[0] / autumn[2] > spring[0] / spring[2], "{spring:?} {autumn:?}");
        assert!(tint(0.5, 0.5, 7, 1.0)[1] < tint(0.5, 0.5, 2, 1.0)[1], "dull in winter");
        // the grass block (season 0) and the plants at a season's middle (part 2's shift is 0) are one colour
        assert_eq!(tint(0.7, 0.3, 2, 1.0), tint(0.7, 0.3, 5, 0.0));
        assert_eq!(tint(0.5, 0.5, 4, 0.0), tint(0.5, 0.5, 0, 0.0), "no season where the place has none");
    }

    /// 2026-12-25: on a flat world nothing small is drawn (`quads`), yet the aim met tall grass all over it, and cutting that gave fibre.
    #[test]
    fn a_flat_worlds_bare_ground_has_nothing_to_aim_at() {
        let w = crate::world::World::with_map(256, 32, 1, Some(crate::bake::flat(1, 256)));
        let body = &w.bodies[0];
        let mut asked = 0;
        for (i, j) in (100..140).flat_map(|i| (100..140).map(move |j| (i, j))) {
            let Some((z, ..)) = ground(body, &body.tile(0, 0, i / CS, j / CS), 0, i, j) else { continue };
            asked += 1;
            let b = Block { body: 0, face: 0, pos: IVec3::new(i, j, z) };
            assert!(thing_at(&w, b, 0.0, 1.0, false, |_, _| true).is_none(), "a thing at {b:?}");
        }
        assert!(asked > 1000, "{asked} columns of ground");
    }

    /// `may` bounds `pick`: whatever `pick` lays, `may` lets through.
    #[test]
    fn may_lets_through_all_that_pick_lays() {
        let bi = crate::biomes::ROWS.biomes.iter().position(|b| b.name == "temperate forest").unwrap() as u8;
        let grass = crate::blocks::BLOCKS.id("grass");
        let w = crate::world::World::with_map(256, 32, 1, None);
        let body = &w.bodies[0];
        let (mut laid, mut asked) = (0, 0);
        for i in 0..300 {
            for j in 0..300 {
                for d in VEGETATION {
                    let m = may(7, 2, i, j, bi, d);
                    asked += m as usize;
                    if pick(body, 7, 2, i, j, bi, grass, 1, &[(150, 150)]).is_some() || plant(7, 2, i, j, bi, grass, 1, d, &[(150, 150)]).is_some() {
                        laid += 1;
                        assert!(m);
                    }
                }
            }
        }
        assert!(laid > 0 && asked < 300 * 300 * 3, "{asked} asked");
    }

    /// `pick` lays only pick-ups (fallen leaves among them, near trunks in autumn), and the season and the
    /// ground choose the rows.
    #[test]
    fn pick_lays_pickups_and_seasons_choose() {
        let rows = &*CLUTTER;
        let bi = crate::biomes::ROWS.biomes.iter().position(|b| b.name == "temperate forest").unwrap() as u8;
        let grass = crate::blocks::BLOCKS.id("grass");
        let w = crate::world::World::with_map(256, 32, 1, None);
        let body = &w.bodies[0];
        // trunks all over: fallen leaves lie near them
        let trees: Vec<(i32, i32)> = (0..200).step_by(6).flat_map(|i| (0..200).step_by(6).map(move |j| (i, j))).collect();
        let leaves = rows.iter().position(|r| r.name == "fallen leaves").unwrap();
        let (mut fallen, mut picks) = (0, 0);
        let mut by_season = [0usize; 4];
        for i in 0..200 {
            for j in 0..200 {
                if let Some(t) = pick(body, 7, 2, i, j, bi, grass, 2, &trees) {
                    assert_eq!(rows[t.row].kind, Kind::Pickup);
                    picks += 1;
                    fallen += (t.row == leaves) as usize;
                }
                assert!(pick(body, 7, 2, i, j, bi, crate::blocks::BLOCKS.id("stone"), 2, &[]).is_none_or(|t| rows[t.row].on.contains(&crate::blocks::BLOCKS.id("stone"))));
                for (s, n) in by_season.iter_mut().enumerate() {
                    if let Some(t) = pick(body, 7, 2, i, j, bi, grass, s as u8, &trees).or(plant(7, 2, i, j, bi, grass, s as u8, 1.0, &trees)) {
                        assert!(rows[t.row].seasons >> s & 1 == 1);
                        *n += 1;
                    }
                }
                // one pick-up row a cell in every season it lies (the review of 2026-12-01): the taken mark is the
                // cell's, so breaking autumn leaves never hides the cell's summer flint
                let mut seen = (0..4).filter_map(|s| pick(body, 7, 2, i, j, bi, grass, s, &trees)).map(|t| t.row);
                if let Some(first) = seen.next() {
                    assert!(seen.all(|r| r == first), "({i}, {j}) holds two pick-ups by season");
                }
            }
        }
        assert!(fallen > 0 && picks > fallen, "fallen leaves {fallen} of {picks} pick-ups");
        assert!(by_season.iter().all(|&n| n > 0), "{by_season:?}");
    }

    /// Simple farming (ADR 0285): the wild crops lie only in the biomes whose climate suits each, rarely (a few
    /// tens a km2 of open ground there, none elsewhere), and one gives 1 to 3 of its crop, by its own roll.
    #[test]
    fn wild_crops_lie_where_their_climate_suits_and_give_one_to_three() {
        let rows = &*CLUTTER;
        let biomes = &crate::biomes::ROWS.biomes;
        let row = |n: &str| rows.iter().position(|r| r.name == n).unwrap();
        for (crop, suits) in [("wild potato", &["temperate forest", "grassland"][..]), ("wild carrot", &["tundra", "cold forest", "grassland"][..]), ("wild corn", &["dry scrub", "savanna", "dry forest", "steppe"][..]), ("wild turnip", &["tundra", "cold forest", "forest tundra"][..]), ("wild pumpkin", &["grassland", "rain forest", "temperate rain forest"][..])] {
            let k = row(crop);
            let lists: Vec<&str> = biomes.iter().filter(|b| b.clutter.iter().any(|c| c.0 == k)).map(|b| b.name.as_str()).collect();
            assert_eq!(lists, suits, "{crop}: only where its climate suits");
            assert_eq!((rows[k].kind, rows[k].least, rows[k].gives.as_ref().map(|g| g.1)), (Kind::Pickup, 1, Some(3)), "{crop}");
        }
        let w = crate::world::World::with_map(2048, 32, 1, None);
        let (body, grass) = (&w.bodies[0], crate::blocks::BLOCKS.id("grass"));
        let bi = biomes.iter().position(|b| b.name == "grassland").unwrap() as u8;
        let desert = biomes.iter().position(|b| b.name == "desert").unwrap() as u8;
        let (potato, mut found, mut counts) = (row("wild potato"), 0, [0; 4]);
        for i in 0..1000 {
            for j in 0..1000 {
                if let Some(t) = pick(body, 7, 2, i, j, bi, grass, 0, &[]).filter(|t| t.row == potato) {
                    found += 1;
                    counts[rows[t.row].count(t.h) as usize] += 1;
                }
                assert!(pick(body, 7, 2, i, j, desert, grass, 0, &[]).is_none_or(|t| !rows[t.row].name.starts_with("wild ")));
            }
        }
        assert!((60..=200).contains(&found), "{found} wild potatoes a km2 of open grassland");
        // and no other thing of a world moves: outside the wild cells, pick is the roll over the biome's rows as
        // they were before the wild rows were listed
        let old: Vec<(usize, f32)> = biomes[bi as usize].clutter.iter().copied().filter(|c| !rows[c.0].wild).collect();
        assert!(old.len() < biomes[bi as usize].clutter.len());
        let mut moved = 0;
        for i in 0..1000 {
            for j in 0..1000 {
                let t = pick(body, 7, 2, i, j, bi, grass, 0, &[]);
                if t.is_some_and(|t| rows[t.row].wild) {
                    continue;
                }
                let was = sample(body, 7, 2, i, j).or_else(|| choose(roll(7, 2, i, j), &[(Kind::Pickup, 1.0)], i, j, &old, grass, 0, &[]).filter(|t| rows[t.row].seasons & 1 == 1 && wet_or_over(body, 2, i, j, &rows[t.row])));
                moved += (t != was) as u32;
            }
        }
        assert_eq!(moved, 0, "columns whose thing the wild rows moved");
        assert!(counts[0] == 0 && counts[1..].iter().all(|&n| n > 0), "1 to 3 each: {counts:?}");
    }
}
