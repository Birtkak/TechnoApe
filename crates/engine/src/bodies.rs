//! The bodies as rows of data, from `data/bodies.toml` (fundamentals, section 2: more bodies is more rows).
//! Built into the binary like the blocks, so a client and a server from one build agree.
use crate::bake::Stage;
use crate::blocks::BLOCKS;
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Generator {
    /// Continents, oceans and a sea (ADR 0021).
    Continents,
    /// Noise hills, no sea.
    Hills,
}

/// The bake making a body's map: its stages in order (0165-bake-stages; `bake::check`) and its sun at its highest
/// (`luna::sun_high`, read by an airless `ice`). Terra's (ADR 0043) and Luna's (ADR 0070) keep their files and layouts;
/// a planet's crust (a list starting `crust` on a body circling the sun) is `bake::mars`, step 5a.
#[derive(Clone, Debug, PartialEq)]
pub struct Bake(pub Vec<Stage>, pub f64, pub Option<Planet>);

/// What a planet's crust stages read of its row (`bake::mars`), and the name its map is kept under.
#[derive(Clone, Debug, PartialEq)]
pub struct Planet {
    pub name: String,
    /// How old its surface is, 0..1: the share of the impacts' power law it has collected (Luna's highlands 1).
    pub age: f64,
    /// An icy body's crust (step 6c, `bake::icy`: Luna's stages on ice, its own kinds) in place of a planet's: the
    /// sun's height over its equator that its ice stage reads (`luna::sun_high`), so its map's file names it too.
    pub icy: Option<f64>,
    /// A crust under thick air (its list holds `climate`): `bake::venus`, in place of `bake::mars`.
    pub hot: bool,
    /// An airless planet's crust (`bake::mercury`: impacts, lava, cliffs, hollows): the sun's height over its equator
    /// that its ice stage reads. A planet without `[body.gases]` whose stages list no `erosion`, which air and water did.
    pub airless: Option<f64>,
    /// The sun's height in `icy` or `airless` as the system's own maths makes it: a map from before `world::SAME_MATHS` was
    /// baked from it and names its file by it (0 where neither reads it).
    pub was: f64,
    /// The entry of `bake::crusts` its row's `crust` names, in place of all of the above.
    pub crust: Option<&'static crate::bake::crusts::Crust>,
    /// Added to the world's seed for its bake, from its name, so two worlds of one size and one bake are not one ground; 0 for
    /// the rows before `world::PLANETS`, whose maps hold.
    pub salt: i32,
    /// The sun's height over its equator, rad, that a crust of that table is baked with (0 without one).
    pub high: f64,
}

impl Bake {
    /// `get` for a world of generation `gen`.
    pub fn get_at(&self, seed: i32, n: i32, gen: u8) -> std::sync::Arc<crate::bake::Map> {
        match &self.0[..] {
            s if s == Stage::TERRA && self.2.is_none() => crate::bake::get_at(seed, n, gen),
            s if s == Stage::LUNA && self.2.is_none() => crate::bake::luna::get_at(seed, n, gen),
            _ => match &self.2 {
                Some(p) => crate::bake::mars::get_at(&self.0, seed, n, p, gen),
                None => self.get(seed, n),
            },
        }
    }
    /// `file` for a world of generation `gen`.
    pub fn file_at(&self, seed: i32, n: i32, gen: u8) -> std::path::PathBuf {
        match &self.0[..] {
            s if s == Stage::TERRA && self.2.is_none() => crate::bake::file_at(seed, n, gen),
            s if s == Stage::LUNA && self.2.is_none() => crate::bake::luna::file_at(seed, n, gen),
            _ => match &self.2 {
                Some(p) => crate::bake::mars::file_at(&self.0, seed, n, p, gen),
                None => self.file(seed, n),
            },
        }
    }
    /// This bake's map of a world: from memory, the disk or baked now.
    pub fn get(&self, seed: i32, n: i32) -> std::sync::Arc<crate::bake::Map> {
        if let Some(p) = &self.2 {
            return crate::bake::mars::get(&self.0, seed, n, p);
        }
        match &self.0[..] {
            s if s == Stage::TERRA => crate::bake::get(seed, n),
            s if s == Stage::LUNA => crate::bake::luna::get(seed, n),
            // shortcut: a moon's list other than Luna's is baked at every start and not kept, until a body has one
            s => std::sync::Arc::new(crate::bake::run(s, seed, n, self.1)),
        }
    }
    /// The map of this hash, baked again if it is not kept; None when this build bakes another.
    pub fn for_hash(&self, seed: i32, n: i32, hash: u64) -> Option<std::sync::Arc<crate::bake::Map>> {
        if let Some(p) = &self.2 {
            return crate::bake::mars::for_hash(&self.0, seed, n, p, hash);
        }
        match &self.0[..] {
            s if s == Stage::TERRA => crate::bake::for_hash(seed, n, hash),
            s if s == Stage::LUNA => crate::bake::luna::for_hash(seed, n, hash),
            _ => Some(self.get(seed, n)).filter(|m| m.hash == hash),
        }
    }
    /// Where this bake's map of a world is kept (a planet's crust: `mars::file`; another moon's list: a name never
    /// written, `get`).
    pub fn file(&self, seed: i32, n: i32) -> std::path::PathBuf {
        if let Some(p) = &self.2 {
            return crate::bake::mars::file(&self.0, seed, n, p);
        }
        match &self.0[..] {
            s if s == Stage::TERRA => crate::bake::file(seed, n),
            s if s == Stage::LUNA => crate::bake::luna::file(seed, n),
            s => std::path::PathBuf::from(crate::bake::DIR).join(format!("seed-{seed}-planet-{n}-{s:?}.map")),
        }
    }
    /// Whether it makes, or made before `world::SAME_MATHS`, maps of version `v` (a planet's: Terra's and Luna's have their own).
    pub fn makes(&self, v: u32) -> bool {
        self.2.as_ref().is_some_and(|p| crate::bake::mars::makes(p, v))
    }
    /// This bake's map version, for a message.
    pub fn version(&self) -> u32 {
        match &self.2 {
            _ if self.0[0] == Stage::Plates => crate::bake::VERSION,
            Some(p) => crate::bake::mars::version(p),
            None => crate::bake::luna::VERSION,
        }
    }
    /// Whether it bakes on plates (Terra's kind of map, with a sea); else an airless crust's (Luna's).
    pub fn plates(&self) -> bool {
        self.0[0] == Stage::Plates
    }
}

/// The maps of a new world's bodies (`get_at` of each of `todo`, generation `gen`) baked side by side: the home's
/// erosion keeps some threads busy while others bake on the rest (8 km: Luna, Mars and Callisto took 25 s, against
/// Terra's 161 s one by one); the first runs on this thread, so the bar `bake::reporting` draws follows it. The rest
/// share a pool of a third of the threads, since on the home's pool erosion's short passes waited on others' long
/// pieces (fine steps 10.8 s, 7.4 so; 2026-12-16).
pub fn get_all(todo: Vec<(Bake, i32, i32)>, gen: u8) -> Vec<std::sync::Arc<crate::bake::Map>> {
    let pool = rayon::ThreadPoolBuilder::new().num_threads((rayon::current_num_threads() / 3).max(3)).build().unwrap();
    let pool = &pool;
    std::thread::scope(|s| {
        let mut todo = todo.iter();
        let first = todo.next();
        let rest: Vec<_> = todo.map(|(b, seed, k)| s.spawn(move || pool.install(|| b.get_at(*seed, *k, gen)))).collect();
        let first = first.map(|(b, seed, k)| b.get_at(*seed, *k, gen));
        first.into_iter().chain(rest.into_iter().map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))).collect()
    })
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Raw {
    name: String,
    parent: String,
    #[serde(default)]
    home: bool,
    stages: Option<Vec<Stage>>,
    #[serde(default)]
    words: Vec<String>,
    n: Option<i32>,
    generator: Option<Generator>,
    ground: Option<[String; 3]>,
    air: bool,
    day: Option<f64>,
    turns: Option<f64>,
    faces: Option<String>,
    colour: Option<[f32; 3]>,
    saying: Option<String>,
    orbit: Option<f64>,
    orbit_min: Option<f64>,
    size: Option<f64>,
    sun: Option<f64>,
    kind: Kind,
    iron: f64,
    heat: f64,
    density: [f64; 3],
    #[serde(default)]
    pull: f64,
    old: Option<Old>,
    tilt: Option<f64>,
    incline: Option<f64>,
    later: Option<Later>,
    #[serde(default)]
    magnet: f64,
    aurora: Option<Aurora>,
    haze: Option<Haze>,
    sunlight: Option<f64>,
    gain: Option<f32>,
    glow: Option<[f32; 3]>,
    sun_density: Option<f64>,
    age: Option<f64>,
    crust: Option<String>,
    #[serde(default)]
    since: u8,
    #[serde(default)]
    hills: u8,
    gases: Option<RawGases>,
    deep: Option<crate::deep::Deep>,
    #[serde(default)]
    falls: f64,
    clouds: Option<Clouds>,
    #[serde(default)]
    rings: Vec<Ring>,
}

/// A gas body's look (`[body.clouds]`), drawn by the sky's shader (`giant`).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Clouds {
    /// Its belts and zones from the south pole to the north, even in the sine of latitude: 2 to `BANDS` colours.
    pub bands: Vec<[f32; 3]>,
    /// How far the wind tears the bands' edges, and how strongly the eddies shade them: 1 is Jupiter's.
    #[serde(default = "one")]
    pub torn: f32,
    #[serde(default = "one")]
    pub eddies: f32,
    /// White ovals in a row at this latitude, degrees (none if left out).
    pub ovals: Option<f32>,
    /// Its north pole's jet runs in a polygon of this many sides (Saturn's 6; 0: round).
    #[serde(default)]
    pub polygon: u8,
    /// Its great storm.
    pub storm: Option<Storm>,
}

/// A great storm: an oval at `at` (longitude and latitude, degrees), `size` across half its length and height, degrees; its eye's
/// colour and its arms', and the pale collar's round it.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Storm {
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub eye: [f32; 3],
    pub arms: [f32; 3],
    pub collar: [f32; 3],
}

/// One ring (`[[body.rings]]`) round a gas body's equator: from `inner` to `outer`, in its planet's radii; `depth` how much light it
/// stops (its optical depth, straight through); its colour; `grain` how unevenly it is spread in ringlets, 0 even to 1;
/// `dust` how much of it is fine dust, 0 to 1, which has soft edges and glows before the sun; `thick` half its thickness in its planet's radii, 0 flat (only dust
/// may stand up); `clumps` how unevenly it lies along its way round, 0 to 1; `spokes` how strong the dark fingers over it are, 0 to 1.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Ring {
    pub inner: f32,
    pub outer: f32,
    pub depth: f32,
    pub colour: [f32; 3],
    #[serde(default)]
    pub grain: f32,
    #[serde(default)]
    pub dust: f32,
    #[serde(default)]
    pub thick: f32,
    #[serde(default)]
    pub clumps: f32,
    #[serde(default)]
    pub spokes: f32,
}

fn one() -> f32 {
    1.0
}

/// The most cloud bands and rings a gas body's row holds: the shader's arrays (client `gpu::GiantGpu`).
pub const BANDS: usize = 16;
pub const RINGS: usize = 20;

/// Whether a gas body's look can be drawn: its clouds, and its rings outward, none over another.
fn check_look(gas: bool, clouds: Option<&Clouds>, rings: &[Ring]) -> Result<(), String> {
    if !gas {
        return if clouds.is_some() || !rings.is_empty() { Err("only a gas body has clouds or rings".into()) } else { Ok(()) };
    }
    let colour = |c: &[f32; 3]| c.iter().all(|v| (0.0..=1.0).contains(v));
    if let Some(c) = clouds {
        if !(2..=BANDS).contains(&c.bands.len()) || !c.bands.iter().all(colour) {
            return Err(format!("clouds: 2 to {BANDS} bands, each red, green and blue from 0 to 1"));
        }
        if !(0.0..=2.0).contains(&c.torn) || !(0.0..=2.0).contains(&c.eddies) || c.ovals.is_some_and(|l| !(-80.0..=80.0).contains(&l)) || !matches!(c.polygon, 0 | 3..=12) {
            return Err("clouds: torn and eddies 0 to 2, ovals a latitude to 80, polygon 0 or 3 to 12 sides".into());
        }
        if let Some(s) = &c.storm {
            if !(-80.0..=80.0).contains(&s.at[1]) || !s.size.iter().all(|v| (0.1..=40.0).contains(v)) || ![&s.eye, &s.arms, &s.collar].into_iter().all(colour) {
                return Err("clouds: a storm's latitude is to 80, its size 0.1 to 40 degrees, its colours 0 to 1".into());
            }
        }
    }
    if rings.len() > RINGS {
        return Err(format!("{} rings; at most {RINGS}", rings.len()));
    }
    let mut last = 1.0;
    for r in rings {
        if !(r.inner >= if r.thick > 0.0 { 1.0 } else { last } && r.outer > r.inner && r.outer <= 20.0) {
            return Err(format!("a ring from {} to {}: over the cloud tops (1), outward, none over another", r.inner, r.outer));
        }
        if !(r.depth > 0.0 && r.depth <= 10.0) || !colour(&r.colour) || !(0.0..=1.0).contains(&r.grain) {
            return Err(format!("a ring's depth is over 0 to 10, its colour and grain 0 to 1: {r:?}"));
        }
        if ![r.dust, r.clumps, r.spokes].iter().all(|v| (0.0..=1.0).contains(v)) || !(0.0..=0.5).contains(&r.thick) || (r.thick > 0.0 && r.dust < 1.0) {
            return Err(format!("a ring's dust, clumps and spokes are 0 to 1, its half thickness to 0.5 and only of one all dust: {r:?}"));
        }
        // (a cloud of dust may lie over a flat ring)
        if r.thick == 0.0 {
            last = r.outer;
        }
    }
    Ok(())
}

/// A row's `[body.gases]`: the pressure at its datum, Pa, and its mix by mole fraction, by gas.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct RawGases {
    pa: f64,
    mix: std::collections::BTreeMap<String, f64>,
}

/// The gases a mix may name: molar mass, kg/mol, and heat capacity at constant pressure near 250 K, J/(kg K).
const GASES: [(&str, f64, f64); 4] = [("n2", 0.028_014, 1040.0), ("o2", 0.031_998, 915.0), ("ar", 0.039_948, 520.0), ("co2", 0.044_01, 800.0)];

/// A body's air, from its row's mix: what its pressure falls by with height (`liquid::phases::pressure`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gases {
    /// At its datum (the sea, or its radius where it has none), Pa.
    pub pa: f64,
    /// The mix's molar mass, kg/mol (its scale height R T / (M g)), and its heat capacity by mass, J/(kg K).
    pub molar: f64,
    pub cp: f64,
    /// The mix by mole fraction, in `GASES`' order (n2, o2, ar, co2; 0 where it names none), summing to 1: the air at
    /// rest the near gas takes and gives back (`gas::amb`).
    pub mix: [f64; 4],
}

impl Gases {
    /// The air of `kg` of each gas (`GASES`' order) at `pa` at the datum: its mole shares, molar mass and heat capacity
    /// (`atmos::Atmos::gases`).
    pub fn of_kg(pa: f64, kg: [f64; 4]) -> Gases {
        let mol: [f64; 4] = std::array::from_fn(|s| kg[s] / GASES[s].1);
        let n: f64 = mol.iter().sum();
        let mix = mol.map(|m| m / n);
        let molar: f64 = (0..4).map(|s| mix[s] * GASES[s].1).sum();
        let heat: f64 = (0..4).map(|s| mix[s] * GASES[s].1 * GASES[s].2).sum();
        Gases { pa, molar, cp: heat / molar, mix }
    }
}

impl RawGases {
    fn gases(&self) -> Result<Gases, String> {
        let (mut sum, mut molar, mut heat, mut mix) = (0.0, 0.0, 0.0, [0.0; 4]);
        for (name, &x) in &self.mix {
            let k = GASES.iter().position(|g| g.0 == name).ok_or(format!("gases: '{name}' is not one of {:?}", GASES.map(|g| g.0)))?;
            let (_, m, cp) = GASES[k];
            mix[k] = x;
            if !(x > 0.0) {
                return Err(format!("gases: {name}'s share {x} is over 0"));
            }
            (sum, molar, heat) = (sum + x, molar + x * m, heat + x * m * cp);
        }
        if (sum - 1.0).abs() > 0.01 {
            return Err(format!("gases: the mix's shares sum to 1, not {sum}"));
        }
        if !(self.pa > 0.0) {
            return Err(format!("gases: pa {} is over 0", self.pa));
        }
        Ok(Gases { pa: self.pa, molar: molar / sum, cp: heat / molar, mix: mix.map(|x| x / sum) })
    }
}

/// A row's make-up in the worlds before real gravity (`world::REAL`), where it was not its own: its `iron`,
/// `density` and the pull its rock was weighed with.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Old {
    iron: f64,
    density: [f64; 3],
    weight_g: Option<f64>,
}

/// How a body turns in the worlds from `world::LIVELY` on, where its row's own (`day`, `tilt`) held it still or upright before
/// (`[body.later]`): an older world keeps the sky what stands on it was built under.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Later {
    /// Its axis's lean, degrees, as `Row::tilt` (a body that circles the sun).
    pub tilt: Option<f64>,
    /// A moon's own day in the home's days, in place of one side always to its planet; its axis stands on the ecliptic.
    pub day: Option<f64>,
    /// It tumbles (a moon with a `day`): the axis it turns on stands `tumble[0]` degrees off, and goes round itself in `tumble[1]` of
    /// the home's days, so no two of its days are alike.
    pub tumble: Option<[f64; 2]>,
}

/// The light a body's thin air gives by night (`[body.aurora]`; the client draws it, aurora.rs): the home's is of its field alone and has none.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Aurora {
    pub when: Glow,
    /// Its colour at its foot and at its top.
    pub low: [f32; 3],
    pub high: [f32; 3],
    /// Its foot and its top over the ground, shares of the body's radius.
    pub from: f64,
    pub to: f64,
    /// How far its ovals lie from the magnetic poles, degrees (none: as its field says, `sky::aurora`).
    pub colat: Option<f64>,
    /// Times as bright as its field makes it; without a field, how bright: 1 is the home's.
    #[serde(default = "one")]
    pub bright: f32,
}

/// What an aurora comes of.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Glow {
    /// The body's own magnetic field: curtains round its magnetic poles.
    Field,
    /// Its giant's belts, which rain on all of it: a faint glow over the whole night.
    Always,
    /// The solar storms, against which it has no field: the same glow while one blows.
    Storm,
}

/// A haze too thin to breathe or to burn in, seen only along the ground (`[body.haze]`; aurora.rs): its colour in the sun, how high it takes to
/// thin to a third, as a share of the body's radius, how many layers it lies in (0: none), and how thick it is: 1 stands white at the horizon.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Haze {
    pub colour: [f32; 3],
    pub high: f64,
    #[serde(default)]
    pub layers: u8,
    pub much: f32,
}

/// A glowing thing's colour in its world's own hue `to` (`Row::glow`): as bright and as far from white as `c` is (shader_models.wgsl
/// `world_hue`, line for line); `c` itself without one.
pub fn tinted(c: [f32; 3], to: Option<[f32; 3]>) -> [f32; 3] {
    let v = c.into_iter().fold(0.0, f32::max);
    let Some(to) = to.filter(|_| v > 0.0) else { return c };
    let s = 1.0 - c.into_iter().fold(f32::MAX, f32::min) / v;
    to.map(|t| v * (1.0 - s * (1.0 - t)))
}

/// Nonsense in a body's aurora or haze.
fn check_glow(home: bool, aurora: &Option<Aurora>, haze: &Option<Haze>) -> Result<(), String> {
    let colour = |c: &[f32; 3]| c.iter().all(|v| (0.0..=2.0).contains(v));
    if home && (aurora.is_some() || haze.is_some()) {
        return Err("the home's aurora and air are its own (no [body.aurora] or [body.haze])".into());
    }
    if let Some(a) = aurora {
        if !colour(&a.low) || !colour(&a.high) || !(a.from > 0.0 && a.from < a.to && a.to <= 0.3) || !(a.bright > 0.0 && a.bright <= 20.0) || a.colat.is_some_and(|c| !(1.0..=90.0).contains(&c)) {
            return Err("aurora: colours 0 to 2, 0 < from < to <= 0.3 of its radius, bright over 0 to 20, colat 1 to 90 degrees".into());
        }
    }
    match haze {
        Some(h) if !colour(&h.colour) || !(h.high > 0.0 && h.high <= 0.1) || !(h.much > 0.0 && h.much <= 1.0) || h.layers > 40 => Err("haze: colour 0 to 2, high over 0 to 0.1 of its radius, much over 0 to 1, at most 40 layers".into()),
        _ => Ok(()),
    }
}

/// What a body is (planet-model.md): only rocky bodies are built.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Rocky,
    Icy,
    Gas,
}

/// What a body is made of: its interior (`interior::Interior`) is derived from this and its radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Makeup {
    pub kind: Kind,
    /// The metal core's radius over the body's, 0..1.
    pub iron: f64,
    /// How hot the inside still is, 0 dead (the core all solid) to 1 young (all liquid).
    pub heat: f64,
    /// The crust's rock, the mantle's and the core's metal, kg/m3, lightest on top.
    pub density: [f64; 3],
    /// Pull its rock's weight is reckoned with, m/s^2, where not its own (Luna: Terra's until her deep is hers).
    pub weight_g: Option<f64>,
    /// The least it pulls at its ground, m/s^2 (0: what its rock gives it): on a world of a few hundred metres its own pull is a
    /// thousandth of the home's, and one step would be a flight. Its mass is what this takes (`Interior::heavy`).
    pub pull: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    body: Vec<Raw>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    /// The row it circles; None: the sun.
    pub parent: Option<usize>,
    /// Whether it is the home world (the first row, and only it): the spawn, the ore and its ledger, the
    /// weather and the herds are its.
    pub home: bool,
    /// The bake that makes its map; None: generated from the seed alone.
    pub bake: Option<Bake>,
    /// Other words /goto takes for it, lower case.
    pub words: Vec<String>,
    /// Columns per face edge by default (another body's follow from the first's: `columns`).
    pub n: i32,
    pub generator: Generator,
    /// Block ids: the top, the band under it, the rock below.
    pub ground: [u16; 3],
    pub air: bool,
    /// (radii of its parent, at least metres): a moon's; None for a body that circles the sun.
    pub orbit: Option<(f64, f64)>,
    /// The home body's radius over this one's; None for the home body.
    pub size: Option<f64>,
    /// The sun's distance in this body's radii: a body that circles the sun has it.
    pub sun: Option<f64>,
    pub makeup: Makeup,
    /// Its make-up in a world before `world::REAL` where its row says another (`makeup_at`).
    pub old: Option<Makeup>,
    /// The sun's mean density, kg/m3 (the home's row; `SUN_DENSITY` if left out): its mass, with the radius the
    /// sky gives it, sets every year by Kepler's law from `world::REAL` on.
    pub sun_density: Option<f64>,
    /// The first world generation it is in (`world::GENERATION`; 0: every world): a world of an older one is
    /// made, saved and sent without it (`of`).
    pub since: u8,
    /// The worlds before this generation have it as hills of the seed's noise (its `generator` and `ground`), without a bake (`of`; 0: none).
    pub hills: u8,
    /// Its sidereal day in the home's days (a body that circles the sun and is not home; under 0: it turns the other way; None: it does not turn,
    /// 0163-n-bodies): the giant's bands turn with it and its field's spin is it.
    pub day: Option<f64>,
    /// How often it turns in one of its years, in place of `day`: a planet the sun's tide has locked into step (Mercury's
    /// 1.5: three turns in two years, so one noon to the next is two years). A whole or half number.
    pub turns: Option<f64>,
    /// The moon (a row below) it always turns the same side to, in place of `day`: its day is that moon's month (Pluto's Charon).
    pub faces: Option<usize>,
    /// How far its axis leans, degrees (a body that circles the sun and is not home): the axis is the ecliptic's north turned toward
    /// +y, as the home's is (`sky::Sky::planet`), and its moons circle in its equator's plane. Over 90: it turns the other way.
    pub tilt: f64,
    /// How far a moon's circle leans off its parent's equator, degrees; None: `sky::INCLINATION`. Over 90: it goes round the other way.
    pub incline: Option<f64>,
    /// How it turns in worlds from `world::LIVELY` on, where not as above.
    pub later: Option<Later>,
    /// How far the poles of its magnetic field stand off the poles it turns on, degrees (its auroras lie round them).
    pub magnet: f64,
    pub aurora: Option<Aurora>,
    pub haze: Option<Haze>,
    /// The share of the sun's light its clouds let through to the ground (1: all of it), as panels and solar furnaces take it. Its sky and its
    /// heat are its own.
    pub sunlight: f64,
    /// How much wider the eye opens to its ground than to another's (1: no wider): a world of rock as dark as coal is seen by it. The
    /// client's alone (frame/airs.rs `eye_opens`), as `glow` is but for its lamps' colour.
    pub gain: f32,
    /// The hue its caves' glowing things and their light take (`tinted`); None: as painted.
    pub glow: Option<[f32; 3]>,
    /// The colour its point of light shines in when its disc is under a pixel (`sky::point_light`).
    pub colour: [f32; 3],
    /// What its card on the map says of it, over the trip: a few words, or none.
    pub saying: Option<String>,
    /// Its air (`[body.gases]`); None: airless. `air` is its sky's colour, which a thin air may not have yet (Mars).
    pub gases: Option<Gases>,
    /// A gas body's own air (`[body.deep]`, deep.rs): what is sunk into under its cloud tops. None: they hold as a floor.
    pub deep: Option<crate::deep::Deep>,
    /// Meteorites that fall on it by themselves a year of the home's (`meteorites`; 0: none). The server makes the
    /// home's alone.
    pub falls: f64,
    /// A gas body's look: its clouds (none stated: even ones in its `colour`) and its rings.
    pub clouds: Option<Clouds>,
    pub rings: Vec<Ring>,
}

/// The world's clock is held well short of this, s (some 30,000 years; `/time`).
pub const T_MAX: f64 = 1e12;

/// The real Sun's mean density, kg/m3: the sun's when the home's row names none.
pub const SUN_DENSITY: f64 = 1408.0;

impl Row {
    /// Its make-up in a world of generation `gen`: its `old` one before real gravity, else its row's.
    pub fn makeup_at(&self, gen: u8) -> &Makeup {
        match &self.old {
            Some(o) if gen < crate::world::REAL => o,
            _ => &self.makeup,
        }
    }
    /// Its axis's lean in a world of generation `gen`, degrees.
    pub fn tilt_at(&self, gen: u8) -> f64 {
        self.later.filter(|_| gen >= crate::world::LIVELY).and_then(|l| l.tilt).unwrap_or(self.tilt)
    }
    /// A moon's own day in such a world, in the home's days; None: it keeps one side to its planet.
    pub fn own_day(&self, gen: u8) -> Option<f64> {
        self.later.filter(|_| gen >= crate::world::LIVELY && self.parent.is_some()).and_then(|l| l.day)
    }
    /// A gas body (step 6a): no blocks, so no grid, map, chunks, bake or save data; drawn by the sky's shader.
    pub fn gas(&self) -> bool {
        self.makeup.kind == Kind::Gas
    }
    /// Whether /goto `w` (any case) means this body.
    pub fn named(&self, w: &str) -> bool {
        self.name.eq_ignore_ascii_case(w) || self.words.iter().any(|x| x.eq_ignore_ascii_case(w))
    }
}

/// Reads and checks the rows: at least one, names and words unique, each `parent` the sun or a row above it
/// (so poses are worked out down the rows, never round a loop), exactly one home, the first row, circling the
/// sun and with a moon (its first moon sizes the sun, `sky::Sky::new`), every ground block exists.
pub fn parse(text: &str) -> Result<Vec<Row>, String> {
    let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
    if f.body.is_empty() {
        return Err("no bodies".into());
    }
    if f.body.len() > MAX {
        return Err(format!("{} bodies; a world holds at most {MAX}", f.body.len()));
    }
    let mut seen: Vec<String> = Vec::new();
    let mut rows: Vec<Row> = Vec::new();
    let mut faces = Vec::new();
    for (i, r) in f.body.into_iter().enumerate() {
        faces.extend(r.faces.clone().map(|m| (i, m)));
        for w in std::iter::once(&r.name).chain(&r.words) {
            let w = w.to_lowercase();
            if w == "sun" || seen.contains(&w) {
                return Err(format!("body '{}': the word '{w}' is taken", r.name));
            }
            seen.push(w);
        }
        let parent = match r.parent.as_str() {
            "sun" => None,
            p => Some(rows.iter().position(|x| x.name == p).ok_or(format!("body '{}': its parent '{p}' is not a row above it", r.name))?),
        };
        if r.home != (i == 0) {
            return Err(format!("body '{}': the first row is the home body, and only it", r.name));
        }
        // a generation's bodies are the rows down to its last (`of`): the home in every world, a row never older
        // than the one above it
        if r.home && r.since > 0 {
            return Err(format!("body '{}': the home's since is 0, not {}", r.name, r.since));
        }
        if let Some(p) = rows.last().filter(|p| p.since > r.since) {
            return Err(format!("body '{}': since {} is under the row above's {}: new rows go at the end", r.name, r.since, p.since));
        }
        // (one generation so far: `of` keeps one older list)
        if r.hills != 0 && (r.hills != crate::world::LANDMARKS || r.stages.is_none()) {
            return Err(format!("body '{}': hills is 0 or {}, on a body with stages", r.name, crate::world::LANDMARKS));
        }
        let n = match (r.home, parent, r.n, r.size, r.sun) {
            (true, None, Some(n), None, Some(sun)) if sun > 1.0 => n,
            (true, ..) => return Err(format!("body '{}': the home body circles the sun, has n and a sun over 1 radius, and no size", r.name)),
            (false, None, None, Some(k), Some(sun)) if k > 0.0 && sun > 1.0 => size_columns(rows[0].n, k),
            (false, None, ..) => return Err(format!("body '{}': a body that circles the sun and is not home has a size over 0 and a sun over 1 radius, and no n", r.name)),
            (false, Some(_), None, Some(k), None) if k >= 1.0 => size_columns(rows[0].n, k),
            _ => return Err(format!("body '{}': a moon has a size of 1 or more, and no n or sun", r.name)),
        };
        if n <= 0 || n % crate::world::CS != 0 {
            return Err(format!("body '{}': n must be a positive multiple of {}", r.name, crate::world::CS));
        }
        let orbit = match (parent, r.orbit, r.orbit_min) {
            (None, None, None) => None,
            (None, _, _) => return Err(format!("body '{}': a body that circles the sun has no orbit (its sun says how far)", r.name)),
            (Some(_), Some(o), m) if o > 1.0 => Some((o, m.unwrap_or(0.0))),
            _ => return Err(format!("body '{}': needs an orbit over 1 radius of its parent", r.name)),
        };
        // a baked moon of a moon is not built: its sun's height (`luna::sun_high`) would take its orbit in its parent's
        // radii for the home's
        if let Some(p) = parent.filter(|&p| rows[p].parent.is_some() && r.stages.is_some()) {
            return Err(format!("body '{}': a baked moon of a moon ('{}') is not built yet", r.name, rows[p].name));
        }
        // Its ground clear of its parent's (radii in the home's), with room for both reliefs: `AMP` over the home's
        // radius, the same share of each body's.
        if let (Some(p), Some((o, _)), Some(k)) = (parent, orbit, r.size) {
            let share = crate::world::AMP / (rows[0].n as f64 * crate::world::BLOCK / (2.0 * std::f64::consts::PI / 3.0).sqrt());
            let (rp, rm) = (1.0 / rows[p].size.unwrap_or(1.0), 1.0 / k);
            if (o - 1.0) * rp - rm <= share * (rp + rm) {
                return Err(format!("body '{}': its ground would be inside its parent '{}' at an orbit of {o} of its radii", r.name, rows[p].name));
            }
        }
        let makeup = Makeup { kind: r.kind, iron: r.iron, heat: r.heat, density: r.density, weight_g: None, pull: r.pull };
        check(&makeup).map_err(|e| format!("body '{}': {e}", r.name))?;
        if !(0.0..=5.0).contains(&r.pull) || r.home && r.pull > 0.0 {
            return Err(format!("body '{}': pull {} is the least it pulls, 0 to 5 m/s^2, and not the home's", r.name, r.pull));
        }
        match r.tilt {
            Some(t) if !(0.0..=180.0).contains(&t) => return Err(format!("body '{}': tilt {t} is its axis's lean, 0 to 180 degrees", r.name)),
            Some(_) if r.home || parent.is_some() => return Err(format!("body '{}': only a body that circles the sun and is not home has a tilt", r.name)),
            _ => {}
        }
        match r.incline {
            Some(t) if !(0.0..=180.0).contains(&t) => return Err(format!("body '{}': incline {t} is its orbit's lean off its parent's equator, 0 to 180 degrees", r.name)),
            Some(_) if parent.is_none() => return Err(format!("body '{}': only a moon has an incline", r.name)),
            _ => {}
        }
        if let Some(l) = &r.later {
            let bad = |why: &str| Err(format!("body '{}': later: {why}", r.name));
            if l.tilt.is_some_and(|t| !(0.0..=180.0).contains(&t)) || l.tilt.is_some() && (r.home || parent.is_some()) {
                return bad("tilt is 0 to 180 degrees, of a body that circles the sun and is not home");
            }
            if l.day.is_some_and(|d| !(d != 0.0 && d.is_finite())) || l.day.is_some() && parent.is_none() {
                return bad("day is a moon's, in the home's days, not 0");
            }
            if l.tumble.is_some_and(|[a, d]| !(0.0..=90.0).contains(&a) || !(d > 0.0 && d.is_finite())) || l.tumble.is_some() && l.day.is_none() {
                return bad("tumble is 0 to 90 degrees and over 0 days, of a moon with a day");
            }
        }
        check_glow(r.home, &r.aurora, &r.haze).map_err(|e| format!("body '{}': {e}", r.name))?;
        if r.sunlight.is_some_and(|s| !(s > 0.0 && s <= 1.0)) {
            return Err(format!("body '{}': sunlight over 0 to 1", r.name));
        }
        if r.gain.is_some_and(|g| !(1.0..=3.0).contains(&g)) || r.glow.is_some_and(|g| g.iter().any(|c| !(0.0..=1.0).contains(c)) || !g.contains(&1.0)) {
            return Err(format!("body '{}': gain is 1 to 3, and glow a full hue, 0 to 1 with a 1 in it", r.name));
        }
        if !(0.0..=90.0).contains(&r.magnet) || r.home && r.magnet > 0.0 {
            return Err(format!("body '{}': magnet {} is its magnetic poles' way off its own, 0 to 90 degrees, and not the home's", r.name, r.magnet));
        }
        let old = r.old.as_ref().map(|o| Makeup { iron: o.iron, density: o.density, weight_g: o.weight_g, ..makeup });
        if let Some(o) = &old {
            check(o).map_err(|e| format!("body '{}': its old make-up: {e}", r.name))?;
        }
        if !(r.falls >= 0.0 && r.falls <= 1000.0) {
            return Err(format!("body '{}': falls {} is meteorites a year, 0 to 1000", r.name, r.falls));
        }
        match r.sun_density {
            Some(_) if !r.home => return Err(format!("body '{}': only the home's row names the sun's density", r.name)),
            Some(d) if !(d > 0.0 && d.is_finite()) => return Err(format!("body '{}': sun_density {d} is kg/m3, over 0", r.name)),
            _ => {}
        }
        // gas has no blocks (step 6a): no ground, generator or bake; a rocky body has its ground
        let gas = r.kind == Kind::Gas;
        check_look(gas, r.clouds.as_ref(), &r.rings).map_err(|e| format!("body '{}': {e}", r.name))?;
        let mut ground = [crate::blocks::AIR; 3];
        match (gas, &r.ground, r.generator) {
            (true, None, None) if r.stages.is_none() => {}
            (true, None, None) => return Err(format!("body '{}': a gas body has no bake (no stages)", r.name)),
            (true, ..) => return Err(format!("body '{}': a gas body has no ground (no ground or generator)", r.name)),
            (false, Some(names), Some(_)) => {
                for (g, name) in ground.iter_mut().zip(names) {
                    *g = BLOCKS.placeable().find(|d| &d.name == name).ok_or(format!("body '{}': no block '{name}'", r.name))?.id;
                }
            }
            (false, ..) => return Err(format!("body '{}': a rocky body has its ground and generator", r.name)),
        }
        match r.day {
            Some(d) if !(d != 0.0 && d.is_finite()) => return Err(format!("body '{}': day {d} is its day in the home's days, not 0 (under 0: it turns the other way)", r.name)),
            Some(_) if r.home || parent.is_some() => return Err(format!("body '{}': only a body that circles the sun and is not home has a day of its own", r.name)),
            _ => {}
        }
        match r.turns {
            Some(k) if !(k > 0.0 && k <= 100.0 && (2.0 * k).fract() == 0.0) => return Err(format!("body '{}': turns {k} is its turns in one of its years, whole or half", r.name)),
            Some(_) if r.home || parent.is_some() || r.day.is_some() => return Err(format!("body '{}': turns is for a body that circles the sun, is not home and has no day", r.name)),
            _ => {}
        }
        if let Some(c) = r.colour.filter(|c| !c.iter().all(|v| (0.0..=1.0).contains(v))) {
            return Err(format!("body '{}': colour {c:?} is red, green and blue, each from 0 to 1", r.name));
        }
        if let Some(s) = &r.stages {
            // (a crust of the table reads its own list, so a moon's may hold what a planet's may)
            // and may leave out 'impacts', where lava buries every crater (Io): checked as if they were in it
            let mut list = s.clone();
            if r.crust.is_some() && list.first() == Some(&Stage::Crust) && !list.contains(&Stage::Impacts) {
                list.insert(1, Stage::Impacts);
            }
            crate::bake::check(&list, parent.is_some() && r.crust.is_none()).map_err(|e| format!("body '{}': {e}", r.name))?;
        }
        // an icy body's crust (`bake::icy`, step 6c): Luna's stages on ice, with no lava to flood it
        let icy = r.kind == Kind::Icy && r.stages.is_some() && r.crust.is_none();
        // a crust of its own (`bake::crusts`)
        let crust = match &r.crust {
            Some(c) if r.stages.as_ref().is_none_or(|s| s[0] != Stage::Crust) => return Err(format!("body '{}': crust '{c}' needs stages that start with 'crust'", r.name)),
            Some(c) => Some(crate::bake::crusts::named(c).ok_or(format!("body '{}': no crust '{c}' in bake/crusts.rs", r.name))?),
            None => None,
        };
        match &r.stages {
            Some(s) if icy && s[0] != Stage::Crust => return Err(format!("body '{}': an icy body bakes on a 'crust', not on plates", r.name)),
            Some(s) if icy && s.contains(&Stage::Volcanism) => return Err(format!("body '{}': stage 'volcanism' is not built yet on an icy crust", r.name)),
            _ => {}
        }
        // a planet's crust (`bake::mars`) reads its surface's age; no other bake does
        let planet = r.stages.as_ref().is_some_and(|s| s[0] == Stage::Crust) && parent.is_none() && !icy && crust.is_none();
        let planet = match (planet, r.age.unwrap_or(1.0)) {
            (true, a) if a > 0.0 && a <= 1.0 => Some(Planet { name: r.name.clone(), age: a, icy: None, airless: (r.gases.is_none() && !r.stages.as_ref().is_some_and(|s| s.contains(&Stage::Erosion))).then_some(0.0), was: 0.0, hot: r.stages.as_ref().is_some_and(|s| s.contains(&Stage::Climate)), crust: None, high: 0.0, salt: 0 }),
            (true, a) => return Err(format!("body '{}': age {a} is the share of the craters its surface has collected, over 0 and at most 1", r.name)),
            (false, a) if crust.is_some() && a > 0.0 && a <= 1.0 => Some(Planet { name: r.name.clone(), age: a, icy: None, airless: None, was: 0.0, hot: false, crust, high: 0.0, salt: 0 }),
            (false, _) if r.age.is_some() => return Err(format!("body '{}': age is read only by a planet's crust (stages starting with 'crust' on a body that circles the sun)", r.name)),
            // kept by its row's name and hash as a planet's map is (`mars::file`), baked on ice
            _ if icy => Some(Planet { name: r.name.clone(), age: 1.0, icy: Some(0.0), airless: None, was: 0.0, hot: false, crust: None, high: 0.0, salt: 0 }),
            _ => None,
        };
        // the sun at its highest over its equator (`luna::sun_high`): a moon of a body that is not the home sees the
        // home's moon's sun disc smaller by its system's distance from the sun over the home's
        let high = || match parent.filter(|&t| t != 0) {
            Some(t) => {
                let far = rows[0].sun.unwrap_or(1.0) / (rows[t].sun.unwrap_or(1.0) / rows[t].size.unwrap_or(1.0));
                // (over its equator the sun climbs as far as its circle leans off the ecliptic, either way up)
                let lean = match (r.incline, rows[t].tilt) {
                    (None, 0.0) => crate::sky::INCLINATION,
                    (own, tilt) => {
                        let a = (own.map_or(crate::sky::INCLINATION, f64::to_radians) - tilt.to_radians()).abs();
                        a.min(std::f64::consts::PI - a)
                    }
                };
                lean + (crate::bake::luna::sun_high(None, None) - crate::sky::INCLINATION) * far
            }
            // an airless planet turns with its pole square to its orbit: the sun's disc alone, as wide as its distance makes it
            None if planet.as_ref().is_some_and(|p| p.airless.is_some() || p.crust.is_some()) => {
                let far = rows[0].sun.unwrap_or(1.0) / (r.sun.unwrap_or(1.0) / r.size.unwrap_or(1.0));
                (crate::bake::luna::sun_high(None, None) - crate::sky::INCLINATION) * far
            }
            // a leaning world that circles the sun: over its equator the sun climbs as far as its axis leans
            None if r.tilt.is_some_and(|t| t > 0.0) => {
                let (a, far) = (r.tilt.unwrap().to_radians(), rows[0].sun.unwrap_or(1.0) / (r.sun.unwrap_or(1.0) / r.size.unwrap_or(1.0)));
                a.min(std::f64::consts::PI - a) + (crate::bake::luna::sun_high(None, None) - crate::sky::INCLINATION) * far
            }
            None => crate::bake::luna::sun_high(r.size, orbit),
        };
        let (high, was) = (crate::same::on_this_thread(false, &high), crate::same::on_this_thread(true, &high));
        let planet = planet.map(|p| Planet { icy: p.icy.map(|_| high), airless: p.airless.map(|_| high), was: if p.icy.or(p.airless).is_some() { was } else { 0.0 }, high: if p.crust.is_some() { high } else { 0.0 }, salt: if r.since >= crate::world::PLANETS { crate::world::fnv(crate::world::FNV0, r.name.as_bytes()) as i32 | 1 } else { 0 }, ..p });
        let gases = match &r.gases {
            Some(g) => Some(g.gases().map_err(|e| format!("body '{}': {e}", r.name))?),
            None if r.air => return Err(format!("body '{}': air = true needs its gases ([body.gases])", r.name)),
            None => None,
        };
        if let Some(d) = &r.deep {
            if !gas {
                return Err(format!("body '{}': only a gas body is deep ([body.deep])", r.name));
            }
            d.check().map_err(|e| format!("body '{}': {e}", r.name))?;
        }
        rows.push(Row { gases, deep: r.deep, name: r.name, parent, home: r.home, bake: r.stages.map(|s| Bake(s, high, planet)), words: r.words.iter().map(|w| w.to_lowercase()).collect(), n, generator: r.generator.unwrap_or(Generator::Hills), ground, air: r.air, orbit, size: r.size, sun: r.sun, makeup, old, sun_density: r.sun_density, since: r.since, day: r.day, turns: r.turns, faces: None, tilt: r.tilt.unwrap_or(0.0), incline: r.incline, hills: r.hills, later: r.later, magnet: r.magnet, aurora: r.aurora, haze: r.haze, sunlight: r.sunlight.unwrap_or(1.0), gain: r.gain.unwrap_or(1.0), glow: r.glow, colour: r.colour.unwrap_or([0.7; 3]), saying: r.saying, falls: r.falls, clouds: r.clouds, rings: r.rings });
    }
    for (i, name) in faces {
        let m = rows.iter().position(|r| r.name == name && r.parent == Some(i));
        let r = &mut rows[i];
        if m.is_none() || r.home || r.parent.is_some() || r.day.is_some() || r.turns.is_some() {
            return Err(format!("body '{}': faces '{name}': it is for a body that circles the sun, is not home, has no day or turns, and names a moon of its own", r.name));
        }
        r.faces = m;
    }
    if moon(&rows).is_none() {
        return Err(format!("body '{}': the home body needs a moon (its first sizes the sun)", rows[0].name));
    }
    Ok(rows)
}

/// The most bodies a world holds (step 6b; was 4, then 16, 0163-n-bodies). 1024 (ADR 0355): a `Block`, `Key` and `Col` keep the body in a u16 (a packed word's top
/// 12 bits, `liquid::body_word`); the GPU holds 256 of them (client `gpu::MAX_BODIES`).
pub const MAX: usize = 1024;

/// A welcome's body list against this build's rows for the world's generation (the welcome has no version):
/// one of another length is a server of another build, refused as `world::known_generation` refuses a newer world.
pub fn known_bodies(n: usize, gen: u8) -> Result<(), String> {
    let mine = of(gen).len();
    if n == mine { Ok(()) } else { Err(format!("the server has {n} bodies, this game {mine}: update the game")) }
}

/// The rows of a world of generation `gen`: those whose `since` it has reached (they are the first rows, `parse`).
pub fn of(gen: u8) -> &'static [Row] {
    // the rows as they were while some moons were still hills (`Row::hills`)
    static HILLS: LazyLock<Vec<Row>> = LazyLock::new(|| BODIES.iter().map(|r| Row { bake: r.bake.clone().filter(|_| r.hills == 0), ..r.clone() }).collect());
    // the Indigenti's planet and the wreck of the world beside it
    static CITY: LazyLock<Vec<Row>> = LazyLock::new(|| parse(include_str!("../../../data/indigenti-bodies.toml")).unwrap_or_else(|e| panic!("data/indigenti-bodies.toml: {e}")));
    if gen == crate::world::CITY {
        return &CITY;
    }
    let rows: &'static [Row] = if gen < crate::world::LANDMARKS { &HILLS } else { &BODIES };
    &rows[..rows.iter().take_while(|r| r.since <= gen).count()]
}

/// The home body's first moon: the one the sky's eclipses and moonlight are of (`sky::Sky`).
pub fn moon(rows: &[Row]) -> Option<usize> {
    rows.iter().position(|r| r.parent == Some(0))
}

/// The lean `Body::lean` holds, radians: a sun-circler's axis's, a moon's orbit's off the ecliptic (its own off its parent's
/// leaning equator; all of them lean about one line, so the two just add).
pub fn lean(rows: &[Row], i: usize, gen: u8) -> f64 {
    let r = &rows[i];
    match r.parent {
        None => r.tilt_at(gen).to_radians(),
        Some(p) => r.incline.map_or(crate::sky::INCLINATION, f64::to_radians) - rows[p].tilt_at(gen).to_radians(),
    }
}

/// Columns per face edge of every row, in row order, in a world whose home body has `planet_n` and its first
/// moon `moon_n` (planet= and moon=, ADR 0021); any other body is its row's `size` smaller than the home.
pub fn sizes(rows: &[Row], planet_n: i32, moon_n: i32) -> Vec<i32> {
    let m = moon(rows);
    (0..rows.len()).map(|i| if i == 0 { planet_n } else if Some(i) == m { moon_n } else { rows[i].size.map_or(planet_n, |k| size_columns(planet_n, k)) }).collect()
}

/// Makeup the interior derives from: rocky or gas body, a core inside, heat 0..1, densities 500..30000 kg/m3 growing
/// down, positive pull. On a gas body (step 6a) `iron` is the conducting fluid's top over the radius and `heat` leaves
/// its core 1 - heat of that; `density` is the gas's (the core reckoned at the fluid's); mass follows as for rocky.
fn check(m: &Makeup) -> Result<(), String> {
    if !(m.iron > 0.0 && m.iron < 1.0) {
        return Err(format!("iron {} is the core's radius over the body's, over 0 and under 1", m.iron));
    }
    if !(0.0..=1.0).contains(&m.heat) {
        return Err(format!("heat {} is 0 (dead) to 1 (young)", m.heat));
    }
    let [c, mantle, core] = m.density;
    if !m.density.iter().all(|d| (500.0..=30000.0).contains(d)) || !(c <= mantle && mantle <= core) {
        return Err(format!("density {:?}: crust, mantle and core, 500..30000 kg/m3, none lighter than the one over it", m.density));
    }
    if m.weight_g.is_some_and(|g| !(g > 0.0 && g < 1000.0)) {
        return Err("weight_g is a pull over 0 m/s^2".into());
    }
    Ok(())
}

pub static BODIES: LazyLock<Vec<Row>> =
    LazyLock::new(|| parse(include_str!("../../../data/bodies.toml")).unwrap_or_else(|e| panic!("data/bodies.toml: {e}")));

/// Columns per face edge of a body `size` times smaller than one of `first_n`: the nearest multiple of a chunk, at
/// least one, kept to six significant bits (an odd part of at most 63), so the chunk tree tiles a face edge in at
/// most 63 roots: the nearest multiple alone gave the 16 km Terra's Mars 415 chunks, 415 roots an edge at level 0
/// (218 million roots, `every_body_tiles_into_few_roots`; ADR 0267). Six bits leave every size the smaller planets had.
fn size_columns(first_n: i32, size: f64) -> i32 {
    let cs = crate::world::CS;
    let q = (first_n as f64 / size / cs as f64).max(1.0);
    let shift = (q.round() as i32).ilog2().saturating_sub(5);
    let m = (q / (1u32 << shift) as f64).round() as i32;
    (m << shift) * cs
}

/// Body `i`'s columns per face edge in a world whose first body has `first_n`: client, server and new-world page all
/// ask this, so a moon is always its row's `size` times smaller (ADR 0041); a save keeps its own columns.
pub fn columns(i: usize, first_n: i32) -> i32 {
    BODIES[i].size.map_or(first_n, |k| size_columns(first_n, k))
}

/// Columns per face edge of a new world's Terra (ADR 0265): the 8 km planet (menu's first size, `run=play`, the server
/// without `planet=`); the rows' own Terra (`BODIES[0].n`, the 4 km planet) stays the measured runs' and tests' size.
pub const NEW_TERRA: i32 = 12288;

/// The home's first moon's columns (`columns`): what moon= means when it is not given.
pub fn moon_columns(first_n: i32) -> i32 {
    columns(moon(&BODIES).expect("the home has a moon (parse)"), first_n)
}

/// The body /goto `w` means, by name or word.
pub fn find(w: &str) -> Option<usize> {
    BODIES.iter().position(|r| r.named(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new world's making as the title's Create world bakes it (`get_all`), seconds and each map's hash: the 8 km
    /// world of BAKE_SEED (BAKE_N= another size, BAKE_GEN= another generation, BAKE_FROM= the first row; maps kept under crates/engine/saves/bakes)
    /// (BAKE_LAPS=1 cargo test -p engine --profile play --lib a_new_worlds_bake -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn a_new_worlds_bake() {
        let env = |k: &str, d: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        let (seed, n, gen) = (env("BAKE_SEED", 4242), env("BAKE_N", NEW_TERRA), env("BAKE_GEN", crate::world::GENERATION as i32) as u8);
        let rows = of(gen);
        let todo: Vec<_> = sizes(rows, n, moon_columns(n)).into_iter().zip(rows).skip(env("BAKE_FROM", 0) as usize).filter_map(|(k, r)| r.bake.clone().map(|b| (b, seed, k))).collect();
        let t = std::time::Instant::now();
        let maps = get_all(todo, gen);
        eprintln!("[bake] a new world of seed {seed} planet {n} generation {gen}: {:.1} s", t.elapsed().as_secs_f64());
        for m in maps {
            eprintln!("[bake]   {} {} version {}: hash {:016x}", m.seed, m.n, m.version, m.hash);
        }
    }

    /// Pluto and Charon keep the same side to each other: Charon hangs still in Pluto's sky, over the point the bake counts from
    /// (`dwarfs::TO_CHARON`), and Pluto in Charon's.
    #[test]
    fn pluto_and_charon_look_at_each_other() {
        let w = crate::world::World::new(256, 64, 1);
        let (p, c) = (w.find("Pluto").unwrap(), w.find("Charon").unwrap());
        assert_eq!(w.rows[p].faces, Some(c));
        assert!(w.bodies[p].day > 0.0 && w.bodies[p].day == w.bodies[c].period);
        for k in 0..9 {
            let t = 12_345.0 * k as f64;
            let (a, b) = (w.pose(p, t), w.pose(c, t));
            let (up, down) = (a.rot.inverse() * (b.centre - a.centre).normalize(), b.rot.inverse() * (a.centre - b.centre).normalize());
            assert!((up - crate::bake::dwarfs::TO_CHARON).length() < 1e-6 && (down + glam::DVec3::X).length() < 1e-6, "{t}: {up} {down}");
        }
        // (and so while its ground waits, and once it is loaded)
        let mut l = crate::world::World::baked_lazy(256, 64, 1, 0.0, crate::world::PLANETS, true);
        let month = l.bodies[c].period;
        // (a new world leaves its map unmade; made later it is the one the seed gives, and the world says so from then on)
        assert_eq!(l.map_hash(p), Some(crate::world::UNMADE));
        assert_ne!(l.map_hash(2), Some(crate::world::UNMADE), "Mars's is made at once, as it was");
        assert!(l.bodies[p].map().is_none() && l.bodies[p].day == month);
        let ground = l.loader(p).expect("Pluto comes later")().unwrap();
        l.put(p, ground);
        assert!(l.bodies[p].map().is_some() && l.bodies[p].day == month);
        assert_eq!(l.map_hash(p), Some(l.rows[p].bake.as_ref().unwrap().get_at(1, l.bodies[p].n, crate::world::PLANETS).hash));
        l.unload(p);
        assert!(l.bodies[p].map().is_none() && l.bodies[p].day == month);
        // (a moon of another, or none, is refused)
        let text = include_str!("../../../data/bodies.toml");
        for to in ["Luna", "Pluto", "Nowhere"] {
            assert!(parse(&text.replace("faces = \"Charon\"", &format!("faces = \"{to}\""))).unwrap_err().contains("'Pluto': faces"), "{to}");
        }
    }

    /// The worlds that glow and those that have a thin haze; each kind for its reason: `field` needs one, `always` a giant's belts, `storm` neither.
    #[test]
    fn the_worlds_that_glow_have_a_reason_to() {
        let w = crate::world::World::new(256, 64, 1);
        let has = |f: &dyn Fn(&Row) -> bool| BODIES.iter().filter(|r| f(r)).map(|r| r.name.as_str()).collect::<Vec<_>>();
        assert_eq!(has(&|r| r.aurora.is_some()), ["Mars", "Jupiter", "Io", "Ganymede", "Saturn", "Uranus", "Neptune"]);
        assert_eq!(has(&|r| r.haze.is_some()), ["Triton", "Pluto"]);
        for (b, r) in BODIES.iter().enumerate() {
            let Some(a) = r.aurora else { continue };
            let field = w.field(b) > crate::sky::AURORA_MIN;
            assert_eq!(field, a.when == Glow::Field, "{}: {}", r.name, w.field(b));
            assert_eq!(a.when == Glow::Always, !field && r.parent.is_some());
        }
        let text = include_str!("../../../data/bodies.toml");
        for (a, b) in [("when = \"storm\"", "when = \"often\""), ("from = 0.06", "from = 0.6"), ("layers = 14", "layers = 90"), ("colat = 45.0", "colat = 145.0")] {
            assert!(text.contains(a), "{a}");
            assert!(parse(&text.replacen(a, b, 1)).is_err(), "{b}");
        }
    }

    /// From `world::LIVELY` on Mars leans as the real one does and its moons stay over its equator, Phoebe and Nereid have days of their own and
    /// Hyperion tumbles; an older world keeps the sky it had, and every other body its own in both.
    #[test]
    fn each_world_turns_as_the_real_one_from_its_generation_on() {
        use crate::sky::{DAY, REPEAT};
        let of = |gen: u8| crate::world::World::of(of(gen), sizes(of(gen), 6144, moon_columns(6144)).into_iter().map(|k| (k, None)).collect(), 1, 0.0, gen);
        let (old, new) = (of(crate::world::LIVELY - 1), of(crate::world::LIVELY));
        let at = |n: &str| find(n).unwrap();
        let moved = ["Mars", "Phobos", "Deimos", "Hyperion", "Phoebe", "Nereid"];
        for (i, r) in BODIES.iter().enumerate() {
            let same = [777.0, 5.0e5, 3.3e7].iter().all(|&t| old.pose(i, t).rot == new.pose(i, t).rot && old.pose(i, t).centre == new.pose(i, t).centre);
            assert_eq!(same, !moved.contains(&&r.name[..]), "{}", r.name);
            for t in [0.0, 12_345.0] {
                let (a, b) = (new.pose(i, t).rot, new.pose(i, t + REPEAT).rot);
                assert!(a.angle_between(b) < 1e-6 && a.is_normalized(), "{}'s sky repeats", r.name);
            }
        }
        // the sun climbs to 25 degrees over Mars's equator in her summers, both ways
        let mars = at("Mars");
        let high = |w: &crate::world::World, t: f64| { let p = w.pose(mars, t); (p.rot.inverse() * (w.sky.sun(t) - p.centre).normalize()).z.asin().to_degrees() };
        let year = new.bodies[mars].period;
        let year_of = |w: &crate::world::World| (0..400).map(|k| high(w, year * k as f64 / 400.0)).fold((0.0f64, 0.0f64), |a, b| (a.0.min(b), a.1.max(b)));
        let ((lo, hi), was) = (year_of(&new), year_of(&old));
        assert!((hi - 25.2).abs() < 0.1 && (lo + 25.2).abs() < 0.1 && was.1 < 1e-6, "{lo} {hi} {was:?}");
        for m in ["Phobos", "Deimos"] {
            let far = (0..50).map(|k| { let t = 900.0 * k as f64; let p = new.pose(mars, t); (p.rot.inverse() * (new.pose(at(m), t).centre - p.centre).normalize()).z.abs() }).fold(0.0, f64::max);
            assert!(far < 1.2f64.to_radians(), "{m} stays over the equator: {far}");
        }
        // the way to the planet goes round the sky of a moon with its own day, and stands still over the others
        let faces = |w: &crate::world::World, i: usize| (0..60).map(|k| { let t = w.bodies[i].period * k as f64 / 60.0; let p = w.pose(i, t); (p.rot.inverse() * (w.pose(w.bodies[i].parent, t).centre - p.centre).normalize()).dot(-glam::DVec3::X) }).fold(1.0, f64::min);
        for n in ["Phoebe", "Nereid", "Hyperion"] {
            assert!(faces(&old, at(n)) > 0.9999 && faces(&new, at(n)) < -0.5, "{n}");
        }
        assert!(faces(&new, at("Iapetus")) > 0.9999);
        // no two of Hyperion's days are alike: the axis it turns on stands elsewhere each time
        let h = new.bodies[at("Hyperion")].clone();
        let axis = |t: f64| { let (a, b) = (new.pose(at("Hyperion"), t).rot, new.pose(at("Hyperion"), t + 5.0).rot); (b * a.inverse()).to_axis_angle().0 };
        assert!((1..6).all(|k| axis(0.0).dot(axis(k as f64 * h.day)) < 0.95), "{:?}", (0..6).map(|k| axis(k as f64 * h.day)).collect::<Vec<_>>());
        assert!((h.day / DAY - 3.5).abs() < 0.02);
        // and the ground under a foot never moves fast, however it turns
        for n in ["Hyperion", "Phoebe", "Nereid"] {
            let b = &new.bodies[at(n)];
            assert!(b.radius * std::f64::consts::TAU / b.day < 5.0, "{n}");
        }
    }

    /// Chunk-tree roots tile a face edge in (n / 32) >> trailing zeros: an odd count of chunks is that many roots an
    /// edge at level 0 (16 km Terra's Mars, 415 chunks: 218 million roots, 164 ms a frame and 3.5 GB of keys). Smaller
    /// bodies keep the columns they had.
    #[test]
    fn every_body_tiles_into_few_roots() {
        let cs = crate::world::CS;
        for n in [768, 1536, 3072, 6144, 12288, 24576] {
            for (i, r) in BODIES.iter().enumerate() {
                let c = columns(i, n) / cs;
                assert!(c >> c.trailing_zeros() <= 63, "{} under a {n} Terra: {c} chunks an edge, {} roots", r.name, c >> c.trailing_zeros());
            }
        }
        // (110 chunks, twice 55, were half a million slots of Io, walked in 100 ms every frame: a new row picks a `size` that halves often)
        for (i, r) in BODIES.iter().enumerate().filter(|(_, r)| r.since >= 38) {
            let c = columns(i, 12288) / cs;
            assert!(c >> c.trailing_zeros() <= 19, "{}: {c} chunks an edge, {} roots", r.name, c >> c.trailing_zeros());
        }
        let was: Vec<i32> = (0..BODIES.len()).map(|i| columns(i, 12288)).collect();
        assert_eq!(was[..3], [12288, 3328, 6656], "the 8 km Terra's bodies as made before");
        assert_eq!(columns(2, 24576), 13312, "the giant's Mars: 13 x 32 chunks");
    }

    #[test]
    fn each_body_breathes_its_own_air() {
        // Terra's mix gives Earth's air's molar mass and heat capacity; Mars's is nearly all CO2 at 610 Pa; Luna none
        let g = |i: usize| BODIES[i].gases.unwrap_or_else(|| panic!("{} has air", BODIES[i].name));
        let (terra, mars) = (g(0), g(2));
        assert!((terra.molar - 0.028_97).abs() < 5e-5 && (terra.cp - 1005.0).abs() < 25.0 && terra.pa == 101_325.0, "{terra:?}");
        assert!((mars.molar - 0.0435).abs() < 3e-4 && mars.pa == 610.0, "{mars:?}");
        assert_eq!((BODIES[1].gases, BODIES[4].gases), (None, None), "Luna and Callisto are airless");
        let bad = |mix: &str| parse(&format!("[[body]]
name = \"A\"
parent = \"sun\"
home = true
n = 512
generator = \"hills\"
ground = [\"stone\", \"stone\", \"stone\"]
air = true
sun = 100.0
{MAKEUP}{mix}")).unwrap_err();
        assert!(bad("").contains("air = true needs its gases"), "{}", bad(""));
        assert!(bad("[body.gases]
pa = 1000.0
mix = { n2 = 0.5 }
").contains("sum to 1"));
        assert!(bad("[body.gases]
pa = 1000.0
mix = { xe = 1.0 }
").contains("'xe'"));
    }

    /// Venus: her own bake under thick air, 92 bar of CO2, turning the other way; no row at 0 days.
    #[test]
    fn venus_is_hot_and_turns_the_other_way() {
        let v = &BODIES[find("venus").unwrap()];
        assert_eq!((v.parent, v.home, v.since, v.air), (None, false, crate::world::VENUS, true));
        let b = v.bake.as_ref().unwrap();
        assert!(b.2.as_ref().unwrap().hot && b.version() == crate::bake::venus::VERSION, "{b:?}");
        let g = v.gases.unwrap();
        assert!(g.pa == 9.2e6 && (g.molar - 0.0435).abs() < 2e-4 && g.mix[3] > 0.96, "{g:?}");
        assert!(v.day.unwrap() < -200.0);
        let row = include_str!("../../../data/bodies.toml");
        assert!(parse(&row.replace("day = -243.0", "day = 0.0")).unwrap_err().contains("not 0"));
    }

    #[test]
    fn the_data_file_has_terra_luna_and_mars() {
        let names: Vec<&str> = BODIES.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names[..7], ["Terra", "Luna", "Mars", "Jupiter", "Callisto", "Venus", "Mercury"]);
        // a world of generation 4 or before has the first two, from 5 Mars too, from 6 the giant, from 7 its icy moon
        // (ADR 0160's rule: old worlds as they were)
        assert_eq!([0, 4, 5, 6, 7, 33, crate::world::VENUS, crate::world::MERCURY, crate::world::PLANETS - 1].map(|g| of(g).len()), [2, 2, 3, 4, 5, 5, 6, 7, 7]);
        assert_eq!(BODIES[..7].iter().map(|r| r.since).collect::<Vec<_>>(), [0, 0, 5, 6, 7, 34, 35]);
        assert!(known_bodies(2, 4).is_ok() && known_bodies(3, 5).is_ok() && known_bodies(4, 6).is_ok() && known_bodies(5, 7).is_ok());
        assert!(known_bodies(3, 6).unwrap_err().contains("the server has 3 bodies, this game 4"));
        let e = known_bodies(2, 5).unwrap_err();
        assert!(e.contains("the server has 2 bodies, this game 3") && e.contains("update the game"), "{e}");
        assert_eq!(find("mars"), Some(2));
        let two = of(4);
        assert_eq!((two[0].generator, two[0].air, two[0].orbit), (Generator::Continents, true, None));
        assert_eq!((two[1].generator, two[1].air, two[1].orbit), (Generator::Hills, false, Some((60.0, 0.0))));
        assert_eq!(two[1].ground[0], BLOCKS.id("regolith"));
        assert_eq!(two.iter().map(|r| (r.parent, r.home, r.bake.as_ref().map(|b| b.0.clone()))).collect::<Vec<_>>(), [(None, true, Some(Stage::TERRA.to_vec())), (Some(0), false, Some(Stage::LUNA.to_vec()))]);
        assert_eq!((moon(two), sizes(two, 1536, 512), moon_columns(6144)), (Some(1), vec![1536, 512], 1664));
        assert_eq!(sizes(&BODIES[..7], 6144, 1664), [6144, 1664, 3328, 67584, 1536, 5888, 2368]);
        assert_eq!((two[0].n, two[1].n), (6144, 1664), "6144 / 3.7 is 1660.5: 52 chunks");
        assert_eq!((find("home"), find("TERRA"), find("luna"), find("sun")), (Some(0), Some(0), Some(1), None));
        assert_eq!((find("planet"), find("moon")), (None, None), "the bodies go by their names (bugs/2026-11-11_13-10-42)");
    }

    /// The whole solar system (`world::PLANETS`): every planet, every round moon, each moon in its real order out from its
    /// planet and clear of the next, and round each the room a ship needs, on ground that holds a walker.
    #[test]
    fn every_planet_and_round_moon_is_a_world_of_its_own() {
        let moons = |p: &str| -> Vec<&str> {
            let p = BODIES.iter().position(|r| r.name == p).unwrap();
            let mut v: Vec<&Row> = BODIES.iter().filter(|r| r.parent == Some(p)).collect();
            v.sort_by(|a, b| a.orbit.unwrap().0.total_cmp(&b.orbit.unwrap().0));
            v.iter().map(|r| &r.name[..]).collect()
        };
        let mut round: Vec<&Row> = BODIES.iter().filter(|r| r.parent.is_none()).collect();
        round.sort_by(|a, b| { let far = |r: &Row| r.sun.unwrap() / r.size.unwrap_or(1.0); far(a).total_cmp(&far(b)) });
        assert_eq!(round.iter().map(|r| &r.name[..]).collect::<Vec<_>>(), ["Mercury", "Venus", "Terra", "Mars", "Ceres", "Jupiter", "Saturn", "Uranus", "Neptune", "Pluto"]);
        // two worlds of one size on one bake are not one ground
        let hashes: Vec<u64> = ["Mimas", "Miranda", "Tethys"].map(|n| BODIES[find(n).unwrap()].bake.as_ref().unwrap().get(-5, 96).hash).to_vec();
        assert!(hashes[0] != hashes[1] && hashes[1] != hashes[2] && hashes[0] != hashes[2]);
        let kept = BODIES[find("Tethys").unwrap()].bake.as_ref().unwrap().get(-5, 96);
        assert!(kept.seed == -5 && crate::bake::Map::from_bytes(&kept.to_bytes()).unwrap().hash == kept.hash, "it reads back as itself");
        // a server's map is kept under the world it is of, though another bakes the same version
        let file = |n: &str| BODIES[find(n).unwrap()].bake.as_ref().unwrap().file(-5, 96);
        for n in ["Mimas", "Miranda", "Tethys"] {
            let _ = std::fs::remove_file(file(n));
        }
        crate::bake::keep_for(crate::bake::Map::from_bytes(&kept.to_bytes()).unwrap(), find("Tethys").unwrap());
        assert!(file("Tethys").exists() && !file("Mimas").exists());
        let _ = std::fs::remove_file(file("Tethys"));
        assert_eq!(moons("Terra"), ["Luna"]);
        assert_eq!(moons("Mars"), ["Phobos", "Deimos"]);
        assert_eq!(moons("Jupiter"), ["Amalthea", "Io", "Europa", "Ganymede", "Callisto"]);
        assert_eq!(moons("Saturn"), ["Mimas", "Enceladus", "Tethys", "Dione", "Rhea", "Titan", "Hyperion", "Iapetus", "Phoebe"]);
        assert_eq!(moons("Uranus"), ["Puck", "Miranda", "Ariel", "Umbriel", "Titania", "Oberon"]);
        assert_eq!(moons("Neptune"), ["Proteus", "Triton", "Nereid"]);
        assert_eq!(moons("Pluto"), ["Charon"]);
        for n in [6144, NEW_TERRA, 24576] {
            let gen = crate::world::PLANETS;
            let list = sizes(&BODIES, n, moon_columns(n)).into_iter().map(|k| (k, None)).collect();
            let w = crate::world::World::of(&BODIES, list, 1, 0.0, gen);
            for (i, b) in w.bodies.iter().enumerate() {
                let (soi, at) = (w.soi(i), b.centre + glam::DVec3::Z * (b.radius + 1.0));
                assert!(w.surface_g(i) > 1.37, "{}: {}", b.name, w.surface_g(i));
                assert_eq!((w.frame_at(at), w.locate(w.to_inertial(at)).1), (i, i), "{}'s ground is its own", b.name);
                assert!(soi > 2.0 * b.radius + 2000.0, "{}: {soi:.0} m round {:.0}", b.name, b.radius);
                // (a ship ends its crossing `CLEAR` up, one too big to land 500 m over that at all but the small ones: `Server::cross`)
                let up = crate::ship::CLEAR + if b.radius < 2000.0 { 0.0 } else { 500.0 };
                assert!(b.parent == crate::world::INERTIAL || soi > 1.1 * (b.radius + up), "{} of {n}: {soi:.0} m holds no arriving ship over {:.0}", b.name, b.radius);
                for (k, o) in w.bodies.iter().enumerate().skip(i + 1) {
                    assert!((b.centre - o.centre).length() > 1.5 * (soi + w.soi(k)), "the grids of {} and {}", b.name, o.name);
                    if b.parent == o.parent && b.parent != crate::world::INERTIAL {
                        assert!((b.orbit - o.orbit).abs() > soi + w.soi(k), "{} and {} pass clear: {:.0} m, {soi:.0} and {:.0}", b.name, o.name, (b.orbit - o.orbit).abs(), w.soi(k));
                    }
                }
                // a moon keeps one face to its planet whichever way it goes round it, and goes round over its equator
                if b.parent != crate::world::INERTIAL {
                    for t in [0.0, 1234.5, 5e6] {
                        let (m, p) = (w.pose(i, t), w.pose(b.parent, t));
                        let to = (p.centre - m.centre).normalize();
                        assert!((m.rot * -glam::DVec3::X).dot(to) > 1.0 - 1e-9, "{}", b.name);
                        let off = (p.rot.inverse() * -to).z.asin().abs().to_degrees();
                        let lean = BODIES[i].incline.unwrap_or(2.0);
                        assert!(b.parent == 0 || off <= lean.min(180.0 - lean) + 1e-6, "{}: {off} degrees off its planet's equator", b.name);
                    }
                }
            }
            // Phobos goes round Mars faster than Mars turns, so it rises in the west; Deimos hangs behind
            let (mars, month) = (w.bodies[find("Mars").unwrap()].day, |k: &str| w.bodies[find(k).unwrap()].period);
            assert!((n < NEW_TERRA || month("Phobos") < mars) && month("Deimos") > mars, "{} {} {mars}", month("Phobos"), month("Deimos"));
            // the three that go round the wrong way do (Triton and Phoebe by their orbit; Uranus's axis lies over)
            let goes = |name: &str| {
                let i = find(name).unwrap();
                let (p, x) = (w.bodies[i].parent, |t: f64| w.pose(i, t).centre - w.pose(w.bodies[i].parent, t).centre);
                (w.pose(p, 0.0).rot.inverse() * x(0.0).cross(x(1.0))).z.signum()
            };
            assert_eq!(["Titan", "Triton", "Phoebe", "Miranda"].map(goes), [1.0, -1.0, -1.0, 1.0]);
        }
    }

    #[test]
    fn bad_rows_are_refused() {
        let a = format!("[[body]]\nname = \"A\"\nparent = \"sun\"\nhome = true\nn = 512\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false\nsun = 100.0\n{MAKEUP}");
        let a = a.as_str();
        let row = |name: &str, extra: &str| format!("[[body]]\nname = \"{name}\"\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false\n{MAKEUP}{extra}");
        let b = |extra: &str| format!("{a}{}", row("B", extra));
        let good = b("parent = \"A\"\norbit = 3.0\nsize = 4.0\n");
        let ok = parse(&good).unwrap();
        assert_eq!(ok[1].n, 128, "a quarter of the first body's 512 columns");
        assert_eq!((ok[0].parent, ok[0].home, ok[1].parent, ok[1].home, ok[1].bake.is_some()), (None, true, Some(0), false, false));
        // a moon of the moon, and one that circles the sun
        let more = format!("{good}{}{}", row("C", "parent = \"B\"\norbit = 3.0\nsize = 16.0\n"), row("D", "parent = \"sun\"\nsun = 300.0\nsize = 2.0\nstages = [\"crust\", \"impacts\"]\n"));
        let ok = parse(&more).unwrap();
        assert_eq!((ok[2].parent, ok[2].n, ok[3].parent, ok[3].n, ok[3].bake.as_ref().map(|b| b.0.clone())), (Some(1), 32, None, 256, Some(vec![Stage::Crust, Stage::Impacts])));
        for (bad, why) in [
            (String::new(), "empty"),
            (a.to_string(), "a home without a moon"),
            (b("parent = \"A\"\nsize = 4.0\n"), "no orbit for the moon"),
            (b("parent = \"A\"\norbit = 3.0\n"), "no size for the moon"),
            (b("orbit = 3.0\nsize = 4.0\n"), "no parent"),
            (b("parent = \"Z\"\norbit = 3.0\nsize = 4.0\n"), "a parent of no row"),
            (b("parent = \"B\"\norbit = 3.0\nsize = 4.0\n"), "its own parent"),
            (format!("{}{}", row("C", "parent = \"B\"\norbit = 3.0\nsize = 4.0\n"), &good), "a parent below it"),
            (b("parent = \"A\"\norbit = 3.0\nsize = 4.0\nhome = true\n"), "two homes"),
            (good.replace("home = true\n", ""), "no home"),
            (format!("{good}{}", row("D", "parent = \"sun\"\nsize = 2.0\n")), "circles the sun with no sun"),
            (format!("{good}{}", row("D", "parent = \"sun\"\nsun = 300.0\nsize = 2.0\norbit = 3.0\n")), "circles the sun with an orbit"),
            (b("parent = \"A\"\norbit = 3.0\nsize = 4.0\nn = 128\n"), "both a size and n"),
            (b("parent = \"A\"\norbit = 3.0\nsize = 0.5\n"), "bigger than the first"),
            (good.replace("sun = 100.0\n", ""), "no sun for the first"),
            (good.replacen("sun = 100.0\n", "sun = 100.0\norbit = 3.0\n", 1), "an orbit for the first"),
            (b("parent = \"A\"\norbit = 3.0\nsize = 4.0\nwords = [\"a\"]\n"), "a word taken"),
            (good.replace("512", "500"), "n not a chunk multiple"),
            (good.replacen("\"stone\", \"stone\", \"stone\"", "\"stone\", \"cheese\", \"stone\"", 1), "no such block"),
            (good.replacen("hills", "lava", 1), "no such generator"),
            (b("parent = \"A\"\norbit = 3.0\nsize = 4.0\ntilt = 5.0\n"), "a moon with a tilt"),
            (b("parent = \"A\"\norbit = 3.0\nsize = 4.0\nincline = 200.0\n"), "an orbit past half a turn"),
            (b("parent = \"A\"\norbit = 3.0\nsize = 4.0\npull = 9.0\n"), "a least pull over 5"),
            (good.replacen("sun = 100.0\n", "sun = 100.0\nincline = 3.0\n", 1), "a sun-circler's incline"),
        ] {
            assert!(parse(&bad).is_err(), "{why}");
        }
        // `since` (generation 5): the home's is 0, and rows never go back in it; refused, saying so
        let later = |s: &str| s.replacen("sun = 100.0\n", "sun = 100.0\nsince = 5\n", 1);
        for (bad, says) in [
            (later(&good), "the home's since is 0, not 5"),
            (later(&b("parent = \"A\"\norbit = 3.0\nsize = 4.0\nsince = 5\n")), "the home's since is 0, not 5"),
            (format!("{}{}", b("parent = \"A\"\norbit = 3.0\nsize = 4.0\nsince = 5\n"), row("C", "parent = \"A\"\norbit = 5.0\nsize = 4.0\n")), "since 0 is under the row above's 5"),
        ] {
            let e = parse(&bad).unwrap_err();
            assert!(e.contains(says), "{says}: {e}");
        }
        // a stage list (0165-bake-stages): an unknown stage, and one without what it needs, refused and saying why
        let stages = |s: &str| parse(&b(&format!("parent = \"A\"\norbit = 3.0\nsize = 4.0\nstages = {s}\n")));
        for (s, says) in [
            ("[\"plates\", \"mars\"]", "unknown variant `mars`"),
            ("[]", "starts with 'plates' or 'crust'"),
            ("[\"erosion\"]", "starts with 'plates' or 'crust'"),
            ("[\"plates\", \"climate\", \"life\"]", "'climate' needs 'erosion' before it"),
            ("[\"plates\", \"erosion\", \"climate\", \"life\", \"ice\"]", "'life' after it"),
            ("[\"plates\", \"erosion\"]", "ends with 'life'"),
            ("[\"crust\", \"volcanism\"]", "'volcanism' needs 'impacts' before it"),
            ("[\"crust\", \"erosion\"]", "not built yet on a crust without plates"),
            ("[\"plates\", \"impacts\", \"erosion\", \"climate\", \"life\"]", "not built yet on plates"),
            ("[\"crust\", \"impacts\", \"impacts\"]", "twice"),
            ("[\"crust\", \"plates\"]", "only the first"),
        ] {
            let e = stages(s).expect_err(s);
            // (an unknown name is the file's reader's error, with its line)
            assert!(e.contains(says) && (s.contains("mars") || e.contains("body 'B'")), "{s}: {e}");
        }
        assert!(stages("[\"crust\", \"impacts\", \"ice\", \"volcanism\"]").is_ok() && stages("[\"plates\", \"erosion\", \"climate\", \"life\"]").is_ok());
        // a planet's crust (step 5a): erosion on it after the impacts, its age read; the crossings still refused
        let planet = |extra: &str| parse(&format!("{good}{}", row("D", &format!("parent = \"sun\"\nsun = 300.0\nsize = 2.0\n{extra}"))));
        for (s, says) in [
            ("stages = [\"crust\", \"erosion\"]\n", "'erosion' needs 'impacts' before it"),
            ("stages = [\"crust\", \"impacts\", \"climate\"]\n", "'climate' needs 'volcanism' before it"),
            ("stages = [\"crust\", \"impacts\", \"erosion\", \"life\"]\n", "not built yet on a crust without plates"),
            ("stages = [\"plates\", \"impacts\", \"erosion\", \"climate\", \"life\"]\n", "not built yet on plates"),
            ("stages = [\"crust\", \"impacts\"]\nage = 0.0\n", "age 0"),
            ("stages = [\"crust\", \"impacts\"]\nage = 1.5\n", "age 1.5"),
            ("stages = [\"plates\", \"erosion\", \"climate\", \"life\"]\nage = 1.0\n", "age is read only by a planet's crust"),
            ("age = 1.0\n", "age is read only by a planet's crust"),
        ] {
            let e = planet(s).expect_err(s);
            assert!(e.contains(says) && e.contains("body 'D'"), "{s}: {e}");
        }
        assert!(stages("[\"crust\", \"impacts\", \"age\"]").is_err(), "no stage 'age'");
        let ok = planet("stages = [\"crust\", \"impacts\", \"volcanism\", \"erosion\", \"ice\"]\nage = 0.5\n").unwrap();
        assert_eq!(ok[2].bake.as_ref().unwrap().2, Some(Planet { name: "D".into(), age: 0.5, icy: None, airless: None, was: 0.0, hot: false, crust: None, high: 0.0, salt: 0 }));
        assert_eq!(planet("stages = [\"crust\", \"impacts\"]\n").unwrap()[2].bake.as_ref().unwrap().2.as_ref().map(|p| p.age), Some(1.0), "an age of 1 when not given");
        // a moon's crust is Luna's kind: no age, no planet
        assert_eq!(stages("[\"crust\", \"impacts\"]").unwrap()[1].bake.as_ref().unwrap().2, None);
    }

    /// Mars's row (planet-model.md step 5): a planet's crust with the developer's stage list, 1.85 times smaller
    /// than Terra, in the worlds of generation 5 on.
    #[test]
    fn the_mars_row_parses_and_its_list_is_accepted() {
        let m = &BODIES[2];
        assert_eq!(m.since, 5);
        assert_eq!((m.name.as_str(), m.parent, m.home, m.n, m.orbit), ("Mars", None, false, 3328, None));
        assert_eq!(m.n / crate::world::CS, 104, "13 x 8 chunks, as Luna's 52 are 13 x 4");
        let b = m.bake.as_ref().unwrap();
        assert_eq!(b.0, [Stage::Crust, Stage::Impacts, Stage::Volcanism, Stage::Erosion, Stage::Ice]);
        assert_eq!(b.2, Some(Planet { name: "Mars".into(), age: 1.0, icy: None, airless: None, was: 0.0, hot: false, crust: None, high: 0.0, salt: 0 }));
        assert_eq!(b.version(), crate::bake::mars::VERSION);
        assert_eq!((m.makeup.kind, m.makeup.iron, m.makeup.heat, m.makeup.density), (Kind::Rocky, 0.5, 1.0, [2900.0, 3500.0, 6700.0]));
        assert_eq!(m.sun, Some(1.5 * 23500.0 * 1.85), "1.5 AU in its radii");
    }

    /// The gas giant (planet-model.md "Gas planets", step 6a): 11 times Terra's radius, 5 times her distance from the
    /// sun, a fast spin, in the worlds of generation 6 on; no bake, no ground, no grid of its own (`Row::gas`).
    #[test]
    fn the_giant_row_is_a_gas_body() {
        let j = &BODIES[3];
        assert_eq!((j.name.as_str(), j.parent, j.home, j.since, j.bake.is_none()), ("Jupiter", None, false, 6, true));
        assert_eq!(j.makeup.kind, Kind::Gas);
        assert!(j.gas() && !BODIES[..3].iter().any(Row::gas) && !BODIES[4].gas());
        assert_eq!(j.n, 6144 * 11, "11 Terra radii");
        assert_eq!(j.sun, Some(5.0 * 23500.0 / 11.0), "5 AU in its radii");
        assert_eq!(j.day, Some(0.4), "a day of 0.4 Terra's (the real one's 10 hours)");
        assert_eq!(j.ground, [crate::blocks::AIR; 3], "no ground: gas has no blocks");
        assert_eq!(find("jupiter"), Some(3));
        // the colours its point of light shines in (and the others')
        assert!(BODIES.iter().all(|r| r.colour.iter().all(|c| (0.0..=1.0).contains(c))));
        assert!(BODIES[2].colour[0] > BODIES[2].colour[2] && BODIES[0].colour[2] > BODIES[0].colour[0], "red Mars, blue Terra");
    }

    /// The giant's icy moon (planet-model.md step 6c): the first body whose parent is neither the sun nor the home and
    /// the first of kind icy, in the worlds of generation 7 on; its map named by its row and hash as Mars's is, baked
    /// on ice (`bake::icy`), under a sun five times farther than the home's moon's.
    #[test]
    fn the_icy_moon_row_parses_and_is_the_giants() {
        let c = &BODIES[4];
        assert_eq!((c.name.as_str(), c.parent, c.home, c.since, c.makeup.kind), ("Callisto", Some(3), false, 7, Kind::Icy));
        assert_eq!((c.n, c.n / crate::world::CS, c.orbit, c.size), (1536, 48, Some((8.0, 0.0)), Some(4.0)));
        assert_eq!([4, 5, 6, 7].map(|g| of(g).len()), [2, 3, 4, 5], "a world of generation 6 has four bodies, of 7 five");
        assert!(known_bodies(5, 7).is_ok() && known_bodies(4, 7).is_err());
        assert_eq!(find("callisto"), Some(4));
        assert_eq!(moon(&BODIES), Some(1), "the home's moon is still Luna");
        assert_eq!(sizes(&BODIES[..7], 6144, 1664), [6144, 1664, 3328, 67584, 1536, 5888, 2368]);
        let b = c.bake.as_ref().unwrap();
        assert_eq!(b.0, [Stage::Crust, Stage::Impacts, Stage::Ice]);
        assert_eq!(b.2, Some(Planet { name: "Callisto".into(), age: 1.0, icy: Some(b.1), airless: None, was: b.2.as_ref().unwrap().was, hot: false, crust: None, high: 0.0, salt: 0 }));
        assert_eq!(b.version(), crate::bake::icy::VERSION);
        assert!(b.file(1, 1536).to_str().unwrap().contains("-callisto-"), "named by its row: {:?}", b.file(1, 1536));
        // the sun at its highest over its equator: the orbit's tilt and the sun's disc, five times smaller than from
        // the home's moon (the giant's 5 AU), not the disc of a sun at Luna's distance
        let luna = BODIES[1].bake.as_ref().unwrap().1;
        let disc = luna - crate::sky::INCLINATION;
        assert!((b.1 - crate::sky::INCLINATION - disc / 5.0).abs() < 1e-9, "{} against {}", b.1, crate::sky::INCLINATION + disc / 5.0);
    }

    /// A moon of a non-home parent (step 6c): accepted with Luna's stage family; refused, saying why, if its parent is
    /// a later row or itself, lies inside its parent, or an icy crust lists volcanism.
    #[test]
    fn a_moon_of_another_parent_is_accepted_and_bad_ones_refused() {
        let rocky = "generator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\n";
        let home = format!("[[body]]\nname = \"A\"\nparent = \"sun\"\nhome = true\nn = 512\n{rocky}air = false\nsun = 100.0\n{MAKEUP}[[body]]\nname = \"B\"\nparent = \"A\"\norbit = 3.0\nsize = 4.0\n{rocky}air = false\n{MAKEUP}");
        let giant = format!("{home}[[body]]\nname = \"G\"\nparent = \"sun\"\nsun = 300.0\nsize = 0.5\nair = false\nkind = \"gas\"\niron = 0.8\nheat = 0.9\ndensity = [500.0, 500.0, 1700.0]\n");
        let icy = "kind = \"icy\"\niron = 0.5\nheat = 0.0\ndensity = [950.0, 1700.0, 3000.0]\n";
        let moon = |name: &str, extra: &str| format!("[[body]]\nname = \"{name}\"\n{rocky}air = false\n{icy}{extra}");
        let ok = parse(&format!("{giant}{}", moon("C", "parent = \"G\"\norbit = 10.0\nsize = 8.0\nstages = [\"crust\", \"impacts\", \"ice\"]\n"))).unwrap();
        assert_eq!((ok[3].parent, ok[3].makeup.kind, ok[3].n), (Some(2), Kind::Icy, 64));
        assert_eq!(ok[3].bake.as_ref().unwrap().2.as_ref().map(|p| (&p.name[..], p.age)), Some(("C", 1.0)));
        // its map's file names every input its bake reads: the sun's height over it comes from the giant's sun and
        // size, so another giant is another file, and the same rows the same one
        let file = |g: &str| parse(&format!("{}{}", g, moon("C", "parent = \"G\"\norbit = 10.0\nsize = 8.0\nstages = [\"crust\", \"impacts\", \"ice\"]\n"))).unwrap()[3].bake.as_ref().unwrap().file(1, 64);
        assert_eq!(file(&giant), file(&giant));
        assert_ne!(file(&giant), file(&giant.replace("sun = 300.0", "sun = 600.0")), "the giant farther from the sun");
        assert_ne!(file(&giant), file(&giant.replace("size = 0.5", "size = 0.25")), "a larger giant");
        for (bad, says) in [
            (format!("{home}{}{giant_row}", moon("C", "parent = \"G\"\norbit = 10.0\nsize = 8.0\n"), giant_row = &giant[home.len()..]), "its parent 'G' is not a row above it"),
            (format!("{giant}{}", moon("C", "parent = \"C\"\norbit = 10.0\nsize = 8.0\n")), "its parent 'C' is not a row above it"),
            // the giant is 2 home radii, the moon an eighth of one: 1.05 of the giant's radii is 0.1 over its cloud tops
            (format!("{giant}{}", moon("C", "parent = \"G\"\norbit = 1.05\nsize = 8.0\n")), "inside its parent"),
            // grounds that just touch (1.0625 of the giant's radii) overlap by their relief
            (format!("{giant}{}", moon("C", "parent = \"G\"\norbit = 1.0625\nsize = 8.0\n")), "inside its parent"),
            (format!("{giant}{}", moon("C", "parent = \"G\"\norbit = 2.0\nsize = 8.0\n")), "inside its parent"),
            // a baked moon of a moon: its sun's height would be worked out from the wrong orbit
            (format!("{giant}{}", moon("C", "parent = \"B\"\norbit = 20.0\nsize = 32.0\nstages = [\"crust\", \"impacts\", \"ice\"]\n")), "a baked moon of a moon"),
            (format!("{giant}{}", moon("C", "parent = \"G\"\norbit = 10.0\nsize = 8.0\nstages = [\"crust\", \"impacts\", \"ice\", \"volcanism\"]\n")), "'volcanism' is not built yet on an icy crust"),
            (format!("{giant}{}", moon("C", "parent = \"G\"\norbit = 10.0\nsize = 8.0\nstages = [\"crust\", \"impacts\"]\nage = 0.5\n")), "age is read only by a planet's crust"),
        ] {
            let e = parse(&bad).expect_err(says);
            assert!(e.contains(says) && e.contains("body 'C'"), "{says}: {e}");
        }
    }

    #[test]
    fn a_gas_row_is_refused_with_what_it_cannot_have() {
        let rocky = "generator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\n";
        let home = format!("[[body]]\nname = \"A\"\nparent = \"sun\"\nhome = true\nn = 512\n{rocky}air = false\nsun = 100.0\n{MAKEUP}[[body]]\nname = \"B\"\nparent = \"A\"\norbit = 3.0\nsize = 4.0\n{rocky}air = false\n{MAKEUP}");
        let gas = |extra: &str| format!("{home}[[body]]\nname = \"G\"\nparent = \"sun\"\nsun = 300.0\nsize = 0.5\nair = false\nkind = \"gas\"\niron = 0.8\nheat = 0.9\ndensity = [500.0, 500.0, 1700.0]\n{extra}");
        let ok = parse(&gas("day = 0.4\n")).unwrap();
        assert!(ok[2].gas() && ok[2].bake.is_none() && ok[2].n == 1024);
        for (extra, says) in [
            ("stages = [\"crust\", \"impacts\"]\n", "a gas body has no bake"),
            ("ground = [\"stone\", \"stone\", \"stone\"]\n", "a gas body has no ground"),
            ("generator = \"hills\"\n", "a gas body has no ground"),
            ("day = 0.0\n", "day 0"),
            ("day = nan\n", "day NaN"),
            ("day = inf\n", "day inf"),
            ("colour = [-0.1, 0.5, 0.5]\n", "colour"),
            ("colour = [1.5, 0.5, 0.5]\n", "colour"),
            ("colour = [0.5, nan, 0.5]\n", "colour"),
        ] {
            let e = parse(&gas(extra)).expect_err(extra);
            assert!(e.contains(says) && e.contains("body 'G'"), "{extra}: {e}");
        }
        // a rocky body still needs its ground
        let e = parse(&home.replacen("ground = [\"stone\", \"stone\", \"stone\"]\n", "", 1)).unwrap_err();
        assert!(e.contains("ground"), "{e}");
    }

    const MAKEUP: &str = "kind = \"rocky\"\niron = 0.5\nheat = 0.5\ndensity = [2700.0, 3300.0, 7900.0]\n";

    /// Room for many bodies (step 6b): a world of `MAX` (256) rows builds, every body in its own frame; a 257th row
    /// is refused by the file's reader and by `World::of`, each with a message naming the limit.
    #[test]
    fn every_body_up_to_the_limit_builds_and_one_more_is_refused() {
        let file = |k: usize| {
            let mut s = format!("[[body]]\nname = \"A\"\nparent = \"sun\"\nhome = true\nn = 512\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false\nsun = 100.0\n{MAKEUP}");
            s += &format!("[[body]]\nname = \"B\"\nparent = \"A\"\norbit = 3.0\nsize = 4.0\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false\n{MAKEUP}");
            for i in 2..k {
                s += &format!("[[body]]\nname = \"P{i}\"\nparent = \"sun\"\nsun = {}\nsize = 4.0\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false\n{MAKEUP}", 400.0 + 100.0 * i as f64);
            }
            s
        };
        let rows = parse(&file(MAX)).unwrap();
        assert_eq!(MAX, 1024);
        let w = crate::world::World::of(&rows, rows.iter().map(|r| (r.n, None)).collect(), 1, 0.0, crate::world::GENERATION);
        assert_eq!(w.bodies.len(), MAX);
        // each body's grid is its own frame, and the last one's gravity is its own
        for i in 0..MAX {
            assert_eq!(w.frame_at(w.bodies[i].centre + glam::DVec3::Y * w.bodies[i].radius), i, "body {i}");
        }
        let top = w.bodies[MAX - 1].centre + glam::DVec3::Z * w.bodies[MAX - 1].radius;
        assert!(w.gravity(top).normalize().dot(-glam::DVec3::Z) > 0.99);
        let e = parse(&file(MAX + 1)).unwrap_err();
        assert!(e.contains("1025 bodies") && e.contains("at most 1024"), "{e}");
        let mut more = rows.clone();
        more.push(Row { name: "P1024".into(), ..rows[MAX - 1].clone() });
        let e = std::panic::catch_unwind(|| crate::world::World::of(&more, more.iter().map(|r| (r.n, None)).collect(), 1, 0.0, crate::world::GENERATION)).map(|_| ()).unwrap_err();
        let e = e.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(e.contains("1025 bodies") && e.contains("at most 1024"), "{e}");
    }

    #[test]
    fn a_makeup_is_whole_and_in_range() {
        let moon = format!("[[body]]\nname = \"B\"\nparent = \"A\"\norbit = 3.0\nsize = 4.0\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false\n{MAKEUP}");
        let row = |makeup: &str| format!("[[body]]\nname = \"A\"\nparent = \"sun\"\nhome = true\nn = 512\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false\nsun = 100.0\n{makeup}{moon}");
        let ok = parse(&row(MAKEUP)).unwrap();
        assert_eq!(ok[0].makeup, Makeup { kind: Kind::Rocky, iron: 0.5, heat: 0.5, density: [2700.0, 3300.0, 7900.0], weight_g: None, pull: 0.0 });
        let with = |from: &str, to: &str| row(&MAKEUP.replace(from, to));
        for (bad, why, says) in [
            (with("iron = 0.5\n", ""), "no iron", "iron"),
            (with("heat = 0.5\n", ""), "no heat", "heat"),
            (with("kind = \"rocky\"\n", ""), "no kind", "kind"),
            (with("density = [2700.0, 3300.0, 7900.0]\n", ""), "no density", "density"),
            (with("iron = 0.5", "iron = 1.0"), "a core as big as the body", "iron"),
            (with("iron = 0.5", "iron = 0.0"), "no core", "iron"),
            (with("heat = 0.5", "heat = 1.5"), "hotter than young", "heat"),
            (with("heat = 0.5", "heat = -0.1"), "colder than dead", "heat"),
            (with("3300.0", "2000.0"), "a mantle lighter than its crust", "density"),
            (with("7900.0", "90000.0"), "a core of neutron star", "density"),
            (with("2700.0, ", ""), "two densities", "density"),
            (format!("{}weight_g = -1.0\n", row(MAKEUP)), "a pull upward", "weight_g"),
            (with("rocky", "cheese"), "no such kind", "kind"),
        ] {
            let e = parse(&bad).expect_err(why);
            assert!(e.contains(says), "{why}: {e}");
        }
    }

    /// Each ice moon's caves glow in a hue of their own (the developer, 2026-12-25), and where the glowing ice grows, one is said.
    #[test]
    fn every_ice_moons_caves_glow_in_a_hue_of_their_own() {
        let grows = |r: &Row| crate::clutter::CLUTTER.iter().any(|c| c.gives.as_ref().is_some_and(|_| c.name == "great glowing ice") && c.cave.as_ref().is_some_and(|c| c.bodies.contains(&r.name)));
        let hues: Vec<(&str, [f32; 3])> = BODIES.iter().filter(|r| { assert_eq!(grows(r), r.glow.is_some(), "{}", r.name); grows(r) }).map(|r| (r.name.as_str(), r.glow.unwrap())).collect();
        assert_eq!(hues.len(), 22);
        for (i, a) in hues.iter().enumerate() {
            for b in &hues[..i] {
                assert!((0..3).map(|k| (a.1[k] - b.1[k]).powi(2)).sum::<f32>() > 0.19 * 0.19, "{} and {} look alike", a.0, b.0);
            }
        }
        // white stays white, a pure colour takes the hue whole, and the light's strength stays
        assert_eq!(tinted([0.5; 3], Some([1.0, 0.0, 0.0])), [0.5; 3]);
        assert_eq!(tinted([0.0, 0.25, 0.5], Some([1.0, 0.5, 0.0])), [0.5, 0.25, 0.0]);
        assert_eq!((tinted([0.1, 0.3, 0.5], None), tinted([0.0; 3], Some([1.0; 3]))), ([0.1, 0.3, 0.5], [0.0; 3]));
    }

    /// A gas body's clouds and rings come from its row: only a gas body has them, the rings outward and none over
    /// another, and the giant has the look it had when it was the shader's own.
    #[test]
    fn a_gas_bodys_clouds_and_rings_are_its_rows() {
        let j = &BODIES[find("jupiter").unwrap()];
        let c = j.clouds.as_ref().unwrap();
        assert_eq!((c.bands.len(), c.torn, c.eddies, c.polygon, j.rings.len()), (16, 1.0, 1.0, 0, 3));
        assert!((c.storm.as_ref().unwrap().at[1].to_radians() + 0.384).abs() < 1e-3);
        assert!(BODIES.iter().all(|r| r.gas() || (r.clouds.is_none() && r.rings.is_empty())));
        let ring = |inner, outer| Ring { inner, outer, depth: 1.0, colour: [0.5; 3], grain: 0.0, dust: 0.0, thick: 0.0, clumps: 0.0, spokes: 0.0 };
        assert!(check_look(true, None, &[ring(1.2, 1.5), ring(1.5, 2.0)]).is_ok());
        for (gas, rings) in [(false, vec![ring(1.2, 1.5)]), (true, vec![ring(0.9, 1.5)]), (true, vec![ring(1.2, 1.5), ring(1.4, 2.0)]), (true, vec![ring(1.5, 1.2)]), (true, vec![Ring { depth: 0.0, ..ring(1.2, 1.5) }])] {
            assert!(check_look(gas, None, &rings).is_err(), "{gas} {rings:?}");
        }
        // a cloud of dust stands up and may lie over the others; one of ice may not, and shares are 0 to 1
        let cloud = Ring { dust: 1.0, thick: 0.05, ..ring(1.2, 1.9) };
        assert!(check_look(true, None, &[ring(1.2, 1.5), cloud.clone(), ring(1.5, 2.0)]).is_ok());
        for bad in [Ring { dust: 0.9, ..cloud.clone() }, Ring { thick: 0.6, ..cloud.clone() }, Ring { clumps: 1.1, ..ring(1.2, 1.5) }, Ring { spokes: -0.1, ..ring(1.2, 1.5) }] {
            assert!(check_look(true, None, &[bad.clone()]).is_err(), "{bad:?}");
        }
        assert!(check_look(false, Some(c), &[]).is_err() && check_look(true, Some(&Clouds { bands: vec![[0.5; 3]], ..c.clone() }), &[]).is_err());
    }
}
