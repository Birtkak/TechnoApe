//! Recipes of the crafting grid (`data/recipes.toml`; ADR 0140, superseding ADR 0139's list): a
//! shaped pattern of items and what it makes. The grid is 9 of the player's own slots (`items::CRAFT_AT`): the
//! inventory's 2 x 2 is its top left, a workbench's 3 x 3 all of it. The wire names a recipe by its name.
use crate::same::Same;
use crate::items::{self, Items, Slot, Stack, CRAFT, CRAFT_AT, ITEMS};
use serde::Deserialize;
use std::collections::BTreeMap;

/// The grid's side at a workbench; the inventory's is 2.
pub const SIDE: usize = 3;

#[derive(Deserialize)]
#[serde(untagged)]
enum Key {
    One(String),
    Any(Vec<String>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    grid: Vec<String>,
    key: BTreeMap<String, Key>,
    /// Letters whose item stays in its cell, a tool worn a use a make (the saw, ADR 0213).
    #[serde(default)]
    keep: String,
    /// No hand makes it, an assembler alone (`Recipe::assembler`).
    #[serde(default)]
    assembler: bool,
    /// How long an assembler at full power takes over one; not given: `CELL_S` for each cell filled.
    seconds: Option<f32>,
    out: (String, u16),
}

/// One `[item, n]`, or a list of them (a work's `with` and `out`: several inputs and outputs, [draft]).
#[derive(Deserialize)]
#[serde(untagged)]
enum Many {
    One((String, u16)),
    List(Vec<(String, u16)>),
}

impl Many {
    fn all(&self) -> &[(String, u16)] {
        match self {
            Many::One(x) => std::slice::from_ref(x),
            Many::List(v) => v,
        }
    }
}

/// A furnace's work (ADR 0141): a `melt` or a `cast` row.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkRow {
    name: String,
    #[serde(rename = "in")]
    input: (String, u16),
    /// A melt's second input, in the other input slot (ADR 0142); a list of two: its second and third ([draft]).
    with: Option<Many>,
    /// A cast's mould (ADR 0323): one mould a shape, so the mould in its slot says what is cast.
    mould: Option<String>,
    /// What it gives; a list of up to three: the first in the out slot, the others in the second and third ([draft]).
    out: Many,
    heat: f32,
    seconds: f32,
    /// A melt's input container given back empty in its slot.
    leaves: Option<String>,
    /// A melt worked only in a crucible in a fire (ADR 0324: the metals); a cast always is.
    #[serde(default)]
    crucible: bool,
    /// The furnace block it is worked in alone (an electrolyser's); none: any whose heat reaches it.
    machine: Option<String>,
    /// The energy a make takes, J (its electricity, or its heat for a reduction): booked for the power that will
    /// draw it, not drawn yet.
    #[serde(default)]
    energy: f64,
    /// What a make takes from the air where its machine stands, kmol by gas; under 0, what it gives back. It is worked
    /// only in air at least half of the gas it takes (`Work::breathes`).
    #[serde(default)]
    air: BTreeMap<String, f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FuelRow {
    item: String,
    energy: f64,
    heat: f32,
    /// The furnace blocks it burns in alone (`Fuel::only`); left out, any fire.
    only: Option<Vec<String>>,
    /// What is left of one burnt (`Fuel::leaves`).
    leaves: Option<String>,
    /// Its smoke, g a MJ (`Fuel::smoke`); left out, none.
    #[serde(default)]
    smoke: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FurnaceRow {
    block: String,
    top: f32,
    rise: f32,
    fall: f32,
    #[serde(default)]
    open: bool,
    /// The crucible item its fire takes in its crucible slot, and the heat it is then held to (ADR 0324: the fire
    /// banked round the pot).
    crucible: Option<(String, f32)>,
    /// Its fire's heat release, W: how fast it burns its fuel, and what it breathes (a driven or powered one none).
    #[serde(default)]
    hrr: f64,
    /// Turned by a shaft, not fired (`FurnaceDef::driven`).
    #[serde(default)]
    driven: bool,
    /// Its fire is its power share (`FurnaceDef::powered`).
    #[serde(default)]
    powered: bool,
    /// How many suns its mirrors gather (`FurnaceDef::suns`); left out, none: it is heated by wire.
    #[serde(default)]
    suns: f64,
    /// Where alone it works (`FurnaceDef::stands`): "methane" or "geyser"; left out, anywhere.
    stands: Option<Stands>,
    /// Makes the grid recipe chosen in it (`FurnaceDef::assembles`).
    #[serde(default)]
    assembles: bool,
    /// How many seconds of work it does in one at full power (`FurnaceDef::speed`); left out, one.
    speed: Option<f32>,
    /// The block that blows it and the heat that adds to its fire, C (`FurnaceDef::blast`).
    blast: Option<(String, f32)>,
    /// Its fire makes electricity (`FurnaceDef::generates`).
    #[serde(default)]
    generates: bool,
    /// The only fuels it burns (`FurnaceDef::burns`); left out, any but another furnace's own (`Fuel::only`).
    burns: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    recipe: Vec<Row>,
    #[serde(default)]
    melt: Vec<WorkRow>,
    #[serde(default)]
    cast: Vec<WorkRow>,
    #[serde(default)]
    fuel: Vec<FuelRow>,
    #[serde(default)]
    furnace: Vec<FurnaceRow>,
    /// What an item is made of or holds, by its name: kmol of each formula, ` + ` between ("50 H2O + 1 tank"; a
    /// lowercase word counts a container). Read by the tests that hold every work to its elements.
    #[serde(default)]
    chem: BTreeMap<String, String>,
}

/// What a furnace works (ADR 0141): `in` in an input slot becomes `out` once at `heat` (C) for `secs`. A melt `with` a
/// second input needs both, either order; a one-input work runs only while the other slot is empty (ADR 0142). A cast
/// needs its `mould` kept (ADR 0323).
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub name: String,
    pub input: (u16, u16),
    pub with: Option<(u16, u16)>,
    /// Its inputs after the second ([draft]), only with `with`: a melt's third, an assembler's to its sixth.
    pub more: Vec<(u16, u16)>,
    pub mould: Option<u16>,
    pub out: (u16, u16),
    /// What it gives beside `out`, in the second and third out slots (`furnace::OUTS`), all at once ([draft]).
    pub also: Vec<(u16, u16)>,
    pub heat: f32,
    pub secs: f32,
    /// Left in the input's slot when the work takes the last of it, emptied (a container's own empty one).
    pub leaves: Option<u16>,
    /// Worked only with a crucible in the fire's crucible slot (ADR 0324), and then only such works are.
    pub crucible: bool,
    /// The furnace block it is worked in alone; None: any.
    pub machine: Option<u16>,
    /// J a make takes (`WorkRow::energy`).
    pub energy: f64,
    /// Kmol of each gas a make takes from the air, under 0 given back (`WorkRow::air`).
    pub air: Vec<(String, f64)>,
    /// A grid recipe made by an assembler (`Recipes::assembly`).
    pub assembled: bool,
}

/// A fuel (ADR 0414): one item gives `energy` (J), burned at its fire's power (`FurnaceDef::hrr`), the fire heading for
/// `heat` (C).
#[derive(Clone, Debug, PartialEq)]
pub struct Fuel {
    pub item: u16,
    pub energy: f64,
    pub heat: f32,
    /// The furnace blocks it burns in alone (a reactor's fuel rod, [draft]); empty: any fire.
    pub only: Vec<u16>,
    /// The item one burnt leaves in the out slot (a spent fuel rod, [draft]). Such a fuel burns no air.
    pub leaves: Option<u16>,
    /// Grams of fine smoke it gives off for each megajoule: what makes smog (`Weather::smoke`).
    pub smoke: f64,
}

/// A furnace block: its fire's heat is held to `top`; heat rises `rise` and falls `fall` C a second.
#[derive(Clone, Debug, PartialEq)]
pub struct FurnaceDef {
    pub block: u16,
    pub top: f32,
    pub rise: f32,
    pub fall: f32,
    /// An open fire (the cooking fire, ADR 0251): its fuel burns with or without work, for warmth and light, and
    /// its flame radiates at its `top` (`World::fires`); a closed furnace burns only while it works.
    pub open: bool,
    /// The crucible item it takes (its crucible slot) and its top while one is in it (ADR 0324).
    pub crucible: Option<(u16, f32)>,
    /// Its fire's heat release while it burns, W: a fuel item lasts its energy over it (ADR 0414), and it is the oxygen the
    /// fire breathes out of the air (`fire::J_PER_KG_O2`).
    pub hrr: f64,
    /// Turned by a shaft, not fired (the crusher, ADR 0374): it takes no fuel and burns
    /// nothing; its works count their seconds at the share of its full rate its shaft gives (`Furnace::step`'s `drive`).
    pub driven: bool,
    /// Heated by wire, not fired (the electric furnace, [draft]): no fuel, no spark, no air; its heat heads for its top by the share
    /// of its power its network gives it (`Furnace::step`'s `drive`), to the air's at none.
    pub powered: bool,
    /// Heated by sunlight in place of wire (the solar furnace, [draft]): how many times over its mirrors gather it; 0 none. A `powered`
    /// one whose `drive` is what the sun reaches there (`sun_heat`).
    pub suns: f64,
    /// The one kind of place it works in (`Stands`); None: any.
    pub stands: Option<Stands>,
    /// The assembler ([draft]): it works no melt or cast but the grid recipe chosen in it (`Furnace::choice`, `Recipes::assembly`).
    pub assembles: bool,
    /// Seconds of work a driven one does a second at its full rate: 1, the industrial assembler's 4.
    pub speed: f32,
    /// Blown (the blast furnace, ADR 0399): the part of a shaft's line (the bellows) that blows it from any of its four
    /// sides, and how much hotter its fuel then burns at that part's full rate, C (`Furnace::step`'s `drive`).
    pub blast: Option<(u16, f32)>,
    /// A generator ([draft]: the diesel generator, the steam plant, the reactor): it works nothing, starts itself, and burns its fuel at the
    /// share of its power its network asks of it (`Furnace::step`'s `drive`; data/power.toml gives its watts).
    pub generates: bool,
    /// The only fuels it burns; empty: any that is no other furnace's own.
    pub burns: Vec<u16>,
}

/// A place a machine must stand in to work (ADR 0653, Saturn's moons).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Stands {
    /// One of its six sides touches one of the methane lakes its world came with (Titan's), or such a lake lies beside it, no more than `HOSE` cells
    /// lower with nothing solid between: a shore stands over its lake. What a bucket poured is no lake.
    Methane,
    /// On a geyser's mouth, whose blow drives it in place of wire (`FurnaceDef::powered` without a row in data/power.toml).
    Geyser,
}

/// How far down a machine by a methane lake reaches for it, cells.
const HOSE: i32 = 4;

impl Stands {
    /// How hard the place at block `b` drives such a machine now, 0 to 1 (methane: 1); None: it is no such place.
    pub fn drive(self, w: &crate::world::World, b: crate::world::Block) -> Option<f64> {
        let at = w.block_centre(b);
        match self {
            Stands::Methane => {
                let kind = crate::fluids::FLUIDS.kind("methane")?;
                let (level, _) = w.bodies[b.body as usize].lakes.filter(|l| l.1 == kind)?;
                let cell = |d: glam::IVec3| crate::world::Block { pos: b.pos + d, ..b };
                let wet = |d: glam::IVec3| ((b.pos.z + d.z) as f64) < level && w.fluid_at(w.block_centre(cell(d))) == Some(kind);
                // (over a cube face's edge the cell as that face names it, where what was dug or built is kept)
                let open = |d: glam::IVec3| !crate::blocks::BLOCKS.solid(w.block(w.block_at(w.block_centre(cell(d)))));
                let below = |d: &glam::IVec3| (0..=HOSE).map(|k| *d - glam::IVec3::Z * k).take_while(|d| open(*d)).any(wet);
                (crate::pipes::FACES.iter().any(|d| wet(*d)) || crate::pipes::FACES.iter().filter(|d| d.z == 0).any(below)).then_some(1.0)
            }
            Stands::Geyser => {
                let body = &w.bodies[b.body as usize];
                let r = at - body.centre;
                body.jets.iter().find(|j| j.under(r)).map(|j| j.blows(w.time))
            }
        }
    }
}

impl FurnaceDef {
    /// What `item` burns as in it, if it does.
    pub fn fuel<'a>(&self, r: &'a Recipes, item: u16) -> Option<&'a Fuel> {
        r.fuel(item).filter(|x| !self.driven && !self.powered && if x.only.is_empty() { self.burns.is_empty() || self.burns.contains(&item) } else { x.only.contains(&self.block) })
    }

    /// Whether its fire breathes: a reactor's own fuel needs no air.
    pub fn breathes(&self, r: &Recipes) -> bool {
        !r.fuels.iter().any(|x| x.leaves.is_some() && x.only.contains(&self.block))
    }
}

/// The gases of a body's air, by formula, in the order of `bodies::Gases::mix`.
pub const AIR: [&str; 4] = ["N2", "O2", "Ar", "CO2"];
/// The share of the air a gas must be for a machine to work it out of the air.
pub const BREATHES: f64 = 0.5;
/// The share of the light on its mirrors a solar furnace's pot takes in; what mirrors and their dust lose is gone.
const MIRRORED: f64 = 0.9;

impl FurnaceDef {
    /// The share of its top a solar furnace reaches in sunlight of `flux` W/m2 (its `drive`): its pot heats until it glows away all it is
    /// given (Stefan-Boltzmann), so its kelvin go by the fourth root of the light. The mirrors turn to the sun: its height does not matter.
    pub fn sun_share(&self, flux: f64) -> f32 {
        let c = (self.suns * flux.max(0.0) * MIRRORED / crate::world::SIGMA).powf_same(0.25) - 273.15;
        ((c as f32 - crate::furnace::AIR_C) / (self.top - crate::furnace::AIR_C)).clamp(0.0, 1.0)
    }
}

impl Work {
    /// Whether it can be worked in air of mix `mix` (`AIR`'s order; None: no air): every gas it takes is at least `BREATHES` of it
    /// (what no air holds comes from the place its machine stands in, `FurnaceDef::stands`).
    pub fn breathes(&self, mix: Option<[f64; 4]>) -> bool {
        self.air.iter().filter(|a| a.1 > 0.0 && AIR.contains(&a.0.as_str())).all(|(g, _)| mix.is_some_and(|m| AIR.iter().zip(m).any(|(n, x)| n == g && x >= BREATHES)))
    }

    /// Its inputs: `input`, `with`, `more`.
    pub fn inputs(&self) -> impl Iterator<Item = (u16, u16)> + '_ {
        std::iter::once(self.input).chain(self.with).chain(self.more.iter().copied())
    }

    /// How often a machine of speed `speed` (`FurnaceDef::speed`) does it in a minute, with all it needs.
    pub fn a_minute(&self, speed: f32) -> f32 {
        60.0 * speed / self.secs.max(1e-3)
    }

    /// Whether it takes any heat: a hammer's or a mixer's rows are written at 1 or 20 C, which is no temperature to reach.
    pub fn heats(&self) -> bool {
        self.heat > 20.0
    }

    /// What it gives: `out`, then `also`, each to its out slot (`furnace::OUTS`).
    pub fn outputs(&self) -> impl Iterator<Item = (u16, u16)> + '_ {
        std::iter::once(self.out).chain(self.also.iter().copied())
    }
}

/// The hottest a fire, a work or a furnace may name (C).
pub const HEAT_MAX: f32 = 4000.0;
/// The longest a work or a fuel may take (s).
pub const SECS_MAX: f32 = 600.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub name: String,
    /// The pattern's width and height, 1..3.
    pub w: usize,
    pub h: usize,
    /// Row by row, `h` rows of `w`: the items a cell takes (any one of them), None for an empty cell.
    pub cells: Vec<Option<Vec<u16>>>,
    /// Per cell, as `cells`: its item stays, a tool worn a use (`keep`).
    pub kept: Vec<bool>,
    /// An assembler alone makes it ([draft]; the developer, 2026-12-23: connected machines are needed early): no grid of a hand's matches it.
    pub assembler: bool,
    /// Seconds an assembler at full power takes over one (a hand none).
    pub secs: f32,
    pub out: (u16, u16),
}

pub struct Recipes {
    pub rows: Vec<Recipe>,
    /// The furnaces' melts, then their casts (ADR 0141).
    pub works: Vec<Work>,
    pub fuels: Vec<Fuel>,
    pub furnaces: Vec<FurnaceDef>,
    by_block: crate::blocks::Rows,
    /// The works of each machine (None: a fire's) by their place in `works`, in its order: a machine looks for its work every tick.
    by_machine: std::collections::HashMap<Option<u16>, Vec<usize>>,
    /// What an assembler makes, by its grid recipe's name (`assembly`).
    pub assembly: std::collections::HashMap<String, Vec<Work>>,
    /// What one of every item weighs, kg (lane C's matter): `mass`.
    pub masses: std::collections::HashMap<u16, f64>,
    /// What items are made of (`File::chem`), each formula's elements in kmol (`elements`).
    pub chem: std::collections::HashMap<u16, BTreeMap<String, f64>>,
}

/// Tanks a melt may hand back holding what it made, not their empty one (Luna's water and air): water split leaves
/// hydrogen, the reduction leaves water, molten dust leaves oxygen; methane drawn off into canisters leaves its tank. Input, then what it leaves.
pub const TANK_LEAVES: [(&str, &str); 5] = [("methane tank", "empty tank"), ("water tank", "hydrogen tank"), ("water tank", "methane tank"), ("hydrogen tank", "water tank"), ("empty tank", "oxygen tank")];

/// The elements of `formula`, kmol each: terms `N F` joined by ` + `, F a formula of element symbols each with an
/// optional count (FeTiO3, H2O), or a lowercase word that counts as itself (a container).
pub fn elements(formula: &str) -> Result<BTreeMap<String, f64>, String> {
    let mut out: BTreeMap<String, f64> = BTreeMap::new();
    for term in formula.split(" + ") {
        let (n, f) = term.trim().split_once(' ').ok_or(format!("'{term}': not 'N formula'"))?;
        let n: f64 = n.parse().map_err(|_| format!("'{term}': no amount"))?;
        if f.chars().all(|c| c.is_ascii_lowercase()) {
            *out.entry(f.to_string()).or_default() += n;
            continue;
        }
        let cs: Vec<char> = f.chars().collect();
        let mut k = 0;
        while k < cs.len() {
            if !cs[k].is_ascii_uppercase() {
                return Err(format!("'{term}': an element starts with a capital"));
            }
            let mut el = cs[k].to_string();
            k += 1;
            while k < cs.len() && cs[k].is_ascii_lowercase() {
                el.push(cs[k]);
                k += 1;
            }
            let d0 = k;
            while k < cs.len() && cs[k].is_ascii_digit() {
                k += 1;
            }
            let count: f64 = if k > d0 { cs[d0..k].iter().collect::<String>().parse().unwrap() } else { 1.0 };
            *out.entry(el).or_default() += n * count;
        }
    }
    Ok(out)
}

/// A block's density, kg/m3, by its sound (lane C): a block item is its whole cell of it.
/// shortcut: one density a sound and wood's and ice's; a block row's own `density` where it is written (the ores', for the
/// gravimeter).
fn density(d: &crate::blocks::Def) -> f64 {
    if d.density > 0.0 {
        return d.density;
    }
    if d.wood {
        return 600.0;
    }
    // ice floats (its sound is glass's)
    if d.name == "ice" {
        return 917.0;
    }
    match d.sound.as_str() {
        "dirt" => 1500.0,
        "dust" => 1600.0,
        "glass" => 2500.0,
        "grass" => 1300.0,
        "plant" => 200.0,
        "metal" => 7800.0,
        _ => 2600.0,
    }
}

/// What item `id` is made of weighs, kg/m3: a block's its cell's (`density`), an item's its row's or else its look
/// block's. What a stack floats on (`Server::lay`): a liquid denser than it.
pub fn density_of(id: u16) -> f64 {
    let item = crate::items::ITEMS.get(id).filter(|d| d.id >= crate::items::ITEM_BASE);
    match item {
        Some(d) if d.density > 0.0 => d.density,
        Some(d) => crate::blocks::BLOCKS.get(d.look).map_or(2600.0, density),
        None => crate::blocks::BLOCKS.get(id).map_or(2600.0, density),
    }
}

/// Every item's mass (lane C): a block's cell's (unless a recipe makes it), an item's row's; grid and cast outputs
/// weigh what they take (a kept tool not), a full bucket its bucket. So grids and casts keep matter exactly; melts,
/// worn tools and grids that keep a tool (a saw's dust) may only lose it. A grid output may name its own mass when grids make each other; the check holds every
/// grid recipe to what it takes.
fn masses(items: &Items, rows: &[Recipe], works: &[Work]) -> Result<std::collections::HashMap<u16, f64>, String> {
    let mut m: std::collections::HashMap<u16, f64> = crate::blocks::BLOCKS.placeable().map(|d| (d.id, density(d))).collect();
    let cast = |w: &&Work| w.mould.is_some();
    // a made block (a workbench, a door) weighs what made it, not its cell
    for r in rows {
        m.remove(&r.out.0);
    }
    for d in &items.defs {
        let made = works.iter().filter(cast).any(|w| w.out.0 == d.id) || d.full.is_some();
        if !(d.mass >= 0.0 && d.mass.is_finite()) || (d.mass > 0.0 && made) {
            return Err(format!("item '{}': a mass is kg over 0, and none when a cast makes it or it is a full bucket", d.name));
        }
        if d.mass > 0.0 {
            m.insert(d.id, d.mass);
        }
    }
    // what a made item takes, once all of it weighs something known (any of a cell's items: they weigh the same)
    let takes = |m: &std::collections::HashMap<u16, f64>, r: &Recipe| -> Result<Option<f64>, String> {
        let mut sum = 0.0;
        for any in r.cells.iter().zip(&r.kept).filter(|(_, k)| !**k).filter_map(|(c, _)| c.as_ref()) {
            let Some(w) = any.iter().map(|i| m.get(i).copied()).collect::<Option<Vec<f64>>>() else { return Ok(None) };
            if w.iter().any(|x| (x - w[0]).abs() > 1e-9 * w[0]) {
                return Err(format!("recipe '{}': a cell's items weigh {w:?} kg, not the same", r.name));
            }
            sum += w[0];
        }
        Ok(Some(sum))
    };
    loop {
        let mut grew = false;
        for r in rows {
            if let (false, Some(w)) = (m.contains_key(&r.out.0), takes(&m, r)?) {
                m.insert(r.out.0, w / r.out.1 as f64);
                grew = true;
            }
        }
        for w in works.iter().filter(cast) {
            if let (false, Some(&x)) = (m.contains_key(&w.out.0), m.get(&w.input.0)) {
                m.insert(w.out.0, x * w.input.1 as f64 / w.out.1 as f64);
                grew = true;
            }
        }
        for d in &items.defs {
            if let (false, Some(&x)) = (m.contains_key(&d.id), d.full.as_ref().and_then(|f| m.get(&f.1))) {
                m.insert(d.id, x);
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    // (an item weighing nothing known is refused by the shipped data's test, so a few rows parse alone)
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.max(b);
    for r in rows {
        // (a tool that stays cuts: what it cuts away is dust)
        let cuts = r.kept.contains(&true);
        if takes(&m, r)?.zip(m.get(&r.out.0)).map(|(w, o)| (w, o * r.out.1 as f64)).is_some_and(|(w, o)| !close(w, o) && !(cuts && o < w)) {
            return Err(format!("recipe '{}': its {} of '{}' weigh other than what it takes", r.name, r.out.1, items.name(r.out.0)));
        }
    }
    let kg = |(i, n): (u16, u16)| m.get(&i).map(|x| x * n as f64);
    // (what a machine draws out of the air weighs too: the test of the elements holds those works)
    for w in works.iter().filter(|w| w.air.is_empty()) {
        // (a full bucket weighs its empty one's: the cubic metre of water in it, which is no item, goes into the work)
        let water = w.inputs().filter(|(i, _)| items.get(*i).is_some_and(|d| d.full.as_ref().is_some_and(|f| f.0 == "water"))).map(|(_, n)| n as f64 * 1000.0).sum::<f64>();
        let (takes, gives) = (w.inputs().map(kg).sum::<Option<f64>>().map(|t| t + water), w.outputs().map(kg).sum::<Option<f64>>());
        if let Some((takes, gives)) = takes.zip(gives).filter(|(t, g)| *g > t * (1.0 + 1e-9)) {
            return Err(format!("work '{}': makes {gives} kg of {takes} kg", w.name));
        }
    }
    for d in &items.defs {
        let into = d.tool.as_ref().and_then(|t| t.leaves);
        if let Some(i) = into.into_iter().find(|i| m.get(i).zip(m.get(&d.id)).is_some_and(|(a, b)| *a > b * (1.0 + 1e-9))) {
            return Err(format!("item '{}': worn, it leaves '{}', heavier", d.name, items.name(i)));
        }
    }
    Ok(m)
}

/// What one of `item` weighs, kg (lane C); 0 for an id nothing names.
/// shortcut: fixed when the recipes load; an items.toml reload that changes or adds a `mass` is not seen
/// (held items keep the old weight), so reweigh with the recipes once they reload live.
pub fn mass(item: u16) -> f64 {
    RECIPES.masses.get(&item).copied().unwrap_or(0.0)
}

/// The grid's 9 cells as items, row by row (`items::CRAFT_AT`).
pub fn grid(slots: &[Slot]) -> [Option<u16>; CRAFT] {
    std::array::from_fn(|k| slots.get(CRAFT_AT + k).copied().flatten().map(|s| s.item))
}

/// Fill (ADR 0140): the moves, (from, to, n) within the ape's slots in order, that lay one make of
/// `r` in the grid from its top left: first what lies in a cell the pattern does not want there goes back into the
/// usable slots, then one of a wanted item from them (or off a grid cell with more than one) into each pattern cell not holding one already. Also the cells
/// whose items the slots lack; with any lacking nothing moves at all (the developer, 2026-11-30). None when `r` needs the bench and only the 2 x 2 is open.
pub fn fill_plan(slots: &[Slot], r: &Recipe, three: bool) -> Option<(Vec<(usize, usize, u16)>, Vec<usize>)> {
    if r.bench() && !three {
        return None;
    }
    let want = |k: usize| (k / 3 < r.h && k % 3 < r.w).then(|| r.cells[k / 3 * r.w + k % 3].as_ref()).flatten();
    let (mut s, mut moves, mut lack) = (slots.to_vec(), Vec::new(), Vec::new());
    // (a stack partly used, a full bucket or a drawn-from tank, makes nothing: `make`)
    let whole = |t: Stack| t.payload == 0 || crate::items::tool(Some(t)).is_some();
    for k in 0..CRAFT {
        let at = CRAFT_AT + k;
        let Some(st) = s[at].filter(|st| !want(k).is_some_and(|any| any.contains(&st.item) && whole(*st))) else { continue };
        let room = |t: Slot| t.is_some_and(|t| t.item == st.item && t.payload == st.payload && t.n + st.n <= ITEMS.stack(t.item));
        let to = crate::items::usable(&s).find(|&j| room(s[j])).or_else(|| crate::items::usable(&s).find(|&j| s[j].is_none()));
        if let Some(j) = to.filter(|&j| crate::items::shift(&mut s, at, None, j, st.n)) {
            moves.push((at, j, st.n));
        } else {
            // (no room to clear it: nothing can be laid out)
            lack.push(k);
        }
    }
    for k in 0..CRAFT {
        let Some(any) = want(k).filter(|_| s[CRAFT_AT + k].is_none()) else { continue };
        let has = |j: &usize, n: u16| s[*j].is_some_and(|t| t.n >= n && any.contains(&t.item) && whole(t));
        match crate::items::usable(&s).find(|j| has(j, 1)).or_else(|| (CRAFT_AT..CRAFT_AT + CRAFT).find(|j| has(j, 2))) {
            Some(j) if crate::items::shift(&mut s, j, None, CRAFT_AT + k, 1) => moves.push((j, CRAFT_AT + k, 1)),
            _ => lack.push(k),
        }
    }
    // a piece missing: nothing moved at all, only the lacking cells marked (the developer, 2026-11-30)
    if !lack.is_empty() {
        moves.clear();
    }
    Some((moves, lack))
}

/// Shift's Fill ([draft]): the moves that lay `r` out for as many makes as the usable slots and the grid hold together, a cell's stack at the
/// most; a cell whose item stays (`kept`) has one. Each cell keeps to one item, the kinds shared out so the most makes come of them. Where not
/// even two can be laid, `fill_plan`'s own.
pub fn fill_most(slots: &[Slot], r: &Recipe, three: bool) -> Option<Vec<(usize, usize, u16)>> {
    let (one, lack) = fill_plan(slots, r, three)?;
    if !lack.is_empty() {
        return Some(one);
    }
    let whole = |t: &Stack| t.payload == 0 || crate::items::tool(Some(*t)).is_some();
    let grid = CRAFT_AT..CRAFT_AT + CRAFT;
    let cells: Vec<(usize, &Vec<u16>, bool)> = (0..r.cells.len()).filter_map(|c| Some((CRAFT_AT + c / r.w * 3 + c % r.w, r.cells[c].as_ref()?, r.kept[c]))).collect();
    // what there is of each thing a cell takes, in the slots' order
    let mut have: Vec<(Stack, u32)> = Vec::new();
    for t in crate::items::usable(slots).chain(grid.clone()).filter_map(|j| slots[j]).filter(|t| whole(t) && cells.iter().any(|c| c.1.contains(&t.item))) {
        match have.iter_mut().find(|h| (h.0.item, h.0.payload) == (t.item, t.payload)) {
            Some(h) => h.1 += t.n as u32,
            None => have.push((t, t.n as u32)),
        }
    }
    let same = |a: &Stack, b: &Stack| (a.item, a.payload) == (b.item, b.payload);
    let lay = |makes: u16| -> Option<Vec<(usize, usize, u16)>> {
        // each cell's item: the one in it if there is enough, else the first there is enough of
        let mut left = have.clone();
        let mut want: Vec<(usize, Stack)> = Vec::new();
        for &(k, any, kept) in &cells {
            let n = if kept { 1 } else { makes };
            let fits = |h: &(Stack, u32)| any.contains(&h.0.item) && h.1 >= n as u32 && n <= ITEMS.stack(h.0.item);
            let at = left.iter().position(|h| fits(h) && slots[k].is_some_and(|t| same(&t, &h.0))).or_else(|| left.iter().position(fits))?;
            left[at].1 -= n as u32;
            want.push((k, Stack { n, ..left[at].0 }));
        }
        let (mut s, mut moves) = (slots.to_vec(), Vec::new());
        // what the grid has too much of, or in the wrong cell, goes back
        for k in grid.clone() {
            let Some(t) = s[k] else { continue };
            let stays = want.iter().find(|w| w.0 == k && same(&w.1, &t)).map_or(0, |w| w.1.n.min(t.n));
            if stays < t.n {
                let n = t.n - stays;
                let room = |f: Slot| f.is_some_and(|f| same(&f, &t) && f.n + n <= ITEMS.stack(f.item));
                let j = crate::items::usable(&s).find(|&j| room(s[j])).or_else(|| crate::items::usable(&s).find(|&j| s[j].is_none()))?;
                crate::items::shift(&mut s, k, None, j, n).then_some(())?;
                moves.push((k, j, n));
            }
        }
        for (k, w) in want {
            while let Some(n) = w.n.checked_sub(s[k].map_or(0, |t| t.n)).filter(|n| *n > 0) {
                let j = crate::items::usable(&s).find(|&j| s[j].is_some_and(|f| same(&f, &w)))?;
                let n = n.min(s[j].map_or(0, |f| f.n));
                crate::items::shift(&mut s, j, None, k, n).then_some(())?;
                moves.push((j, k, n));
            }
        }
        Some(moves)
    };
    let most = have.iter().map(|h| ITEMS.stack(h.0.item)).max().unwrap_or(1);
    // (a recipe of tools that all stay is laid once)
    let more = cells.iter().any(|c| !c.2).then(|| (2..=most).rev().find_map(lay)).flatten();
    Some(more.unwrap_or(one))
}

impl Recipe {
    /// Wider or taller than the inventory's 2 x 2: it needs a workbench.
    pub fn bench(&self) -> bool {
        self.w > 2 || self.h > 2
    }

    /// The cell at row r, column c, read mirrored left to right or not.
    fn at(&self, r: usize, c: usize, mirror: bool) -> &Option<Vec<u16>> {
        &self.cells[r * self.w + if mirror { self.w - 1 - c } else { c }]
    }

    /// Whether it is made in any arrangement (bugs/2026-12-23_14-00-47: a log over a saw): two or three things, one of
    /// each. A pattern of more cells, or with a thing in two of them, keeps its shape.
    pub fn loose(&self) -> bool {
        let of: Vec<&Vec<u16>> = self.cells.iter().flatten().collect();
        (2..=3).contains(&of.len()) && (0..of.len()).all(|k| of[..k].iter().all(|a| !a.iter().any(|i| of[k].contains(i))))
    }

    /// Whether the grid's cells (`grid`) hold this pattern (a `loose` one's things, wherever each lies): anywhere in the grid, mirrored or not, every cell
    /// outside it empty, each of its cells one of the items it takes.
    pub fn fits(&self, g: &[Option<u16>; CRAFT]) -> bool {
        let full: Vec<usize> = (0..CRAFT).filter(|&k| g[k].is_some()).collect();
        let (Some(r0), Some(c0)) = (full.iter().map(|k| k / SIDE).min(), full.iter().map(|k| k % SIDE).min()) else { return false };
        if self.loose() {
            // (no item suits two of its cells, so as many things as cells, and one for each, is one to one)
            let mut cells = self.cells.iter().flatten();
            return full.len() == self.cells.iter().flatten().count() && cells.all(|any| full.iter().any(|&k| g[k].is_some_and(|i| any.contains(&i))));
        }
        let (r1, c1) = (full.iter().map(|k| k / SIDE).max().unwrap(), full.iter().map(|k| k % SIDE).max().unwrap());
        if (r1 - r0 + 1, c1 - c0 + 1) != (self.h, self.w) {
            return false;
        }
        [false, true].into_iter().any(|m| (0..self.h).all(|r| (0..self.w).all(|c| match (self.at(r, c, m), g[(r0 + r) * SIDE + c0 + c]) {
            (None, None) => true,
            (Some(any), Some(i)) => any.contains(&i),
            _ => false,
        })))
    }

    /// Whether some grid could hold both patterns: one size, and mirrored or not every cell empty in both or
    /// taking an item in common; with a `loose` one, their cells paired off in some order.
    fn overlaps(&self, o: &Recipe) -> bool {
        if self.loose() || o.loose() {
            fn pairs(a: &[&Vec<u16>], b: &mut Vec<&Vec<u16>>) -> bool {
                let Some((first, rest)) = a.split_first() else { return b.is_empty() };
                (0..b.len()).any(|k| {
                    let it = b.remove(k);
                    let ok = first.iter().any(|i| it.contains(i)) && pairs(rest, b);
                    b.insert(k, it);
                    ok
                })
            }
            return pairs(&self.cells.iter().flatten().collect::<Vec<_>>(), &mut o.cells.iter().flatten().collect());
        }
        (self.w, self.h) == (o.w, o.h)
            && [false, true].into_iter().any(|m| {
                (0..self.h).all(|r| (0..self.w).all(|c| match (self.at(r, c, false), o.at(r, c, m)) {
                    (None, None) => true,
                    (Some(a), Some(b)) => a.iter().any(|i| b.contains(i)),
                    _ => false,
                }))
            })
    }
}

impl Recipes {
    /// Reads and checks the recipes against `items`, refused with the row's name: an unknown item, a key letter
    /// unused or undefined, ragged rows, larger than 3 x 3, an empty row or column at the pattern's edge, an
    /// amount of 0, a name used twice, its output among its inputs, two recipes that can match one grid.
    pub fn parse(text: &str, items: &Items) -> Result<Recipes, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut rows: Vec<Recipe> = Vec::new();
        for r in &f.recipe {
            let bad = |why: &str| Err(format!("recipe '{}': {why}", r.name));
            let item = |n: &str| items.named(n).ok_or(format!("recipe '{}': no item '{n}'", r.name));
            let (h, w) = (r.grid.len(), r.grid.first().map_or(0, |l| l.chars().count()));
            if h == 0 || w == 0 || h > SIDE || w > SIDE || r.grid.iter().any(|l| l.chars().count() != w) {
                return bad("its grid is 1 to 3 rows of 1 to 3 cells, every row as long");
            }
            let letters: Vec<char> = r.grid.iter().flat_map(|l| l.chars()).collect();
            let mut key: BTreeMap<char, Vec<u16>> = BTreeMap::new();
            for (k, v) in &r.key {
                let mut ch = k.chars();
                let (Some(c), None) = (ch.next(), ch.next()) else { return bad(&format!("key '{k}' is not one letter")) };
                let names: Vec<&str> = match v {
                    Key::One(n) => vec![n.as_str()],
                    Key::Any(l) => l.iter().map(String::as_str).collect(),
                };
                if names.is_empty() || c == ' ' || !letters.contains(&c) {
                    return bad(&format!("key '{k}' unused, a space, or naming no item"));
                }
                key.insert(c, names.into_iter().map(item).collect::<Result<_, _>>()?);
            }
            if let Some(c) = letters.iter().find(|c| **c != ' ' && !key.contains_key(c)) {
                return bad(&format!("letter '{c}' has no key"));
            }
            let cells: Vec<Option<Vec<u16>>> = letters.iter().map(|c| key.get(c).cloned()).collect();
            let edge = |ks: Vec<usize>| ks.into_iter().all(|k| cells[k].is_none());
            if edge((0..w).collect()) || edge(((h - 1) * w..h * w).collect()) || edge((0..h).map(|y| y * w).collect()) || edge((0..h).map(|y| y * w + w - 1).collect()) {
                return bad("an empty row or column at its pattern's edge");
            }
            let out = (item(&r.out.0)?, r.out.1);
            if out.1 == 0 {
                return bad("an amount of 0");
            }
            if f.recipe.iter().filter(|o| o.name.eq_ignore_ascii_case(&r.name)).count() > 1 {
                return bad("the name used twice");
            }
            if cells.iter().flatten().any(|any| any.contains(&out.0)) {
                return bad("it makes its own input");
            }
            if r.keep.chars().any(|c| c == ' ' || !key.contains_key(&c) || key[&c].iter().any(|&i| items.get(i).is_none_or(|d| d.tool.is_none()))) {
                return bad("keep names a letter of its key whose items are all tools");
            }
            let kept = letters.iter().map(|c| r.keep.contains(*c)).collect();
            if r.assembler && !r.keep.is_empty() {
                return bad("an assembler holds no tool (keep)");
            }
            let secs = r.seconds.unwrap_or(CELL_S * cells.iter().flatten().count() as f32);
            if !(secs.is_finite() && secs > 0.0) {
                return bad("seconds over 0");
            }
            let me = Recipe { name: r.name.clone(), w, h, cells, kept, assembler: r.assembler, secs, out };
            if let Some(o) = rows.iter().find(|o| o.overlaps(&me)) {
                return bad(&format!("one grid could match it and '{}'", o.name));
            }
            rows.push(me);
        }
        let (works, fuels, furnaces) = works(&f, items, &rows)?;
        let assembly = assembly(items, &rows);
        let masses = masses(items, &rows, &works)?;
        let mut chem = std::collections::HashMap::new();
        for (n, formula) in &f.chem {
            let id = items.named(n).ok_or(format!("chem: no item '{n}'"))?;
            chem.insert(id, elements(formula).map_err(|e| format!("chem '{n}': {e}"))?);
        }
        let by_block = crate::blocks::Rows::new(furnaces.iter().enumerate().map(|(k, f)| (f.block, k)));
        let mut by_machine: std::collections::HashMap<Option<u16>, Vec<usize>> = Default::default();
        works.iter().enumerate().for_each(|(k, w)| by_machine.entry(w.machine).or_default().push(k));
        Ok(Recipes { rows, works, fuels, furnaces, by_block, by_machine, assembly, masses, chem })
    }

    /// The furnace work that makes `item`, if one does (the viewer's): first one made for it, else one that gives it beside another thing
    /// (diesel beside naphtha).
    pub fn work_making(&self, item: u16) -> Option<&Work> {
        self.works.iter().find(|w| w.out.0 == item).or_else(|| self.works.iter().find(|w| w.outputs().any(|o| o.0 == item)))
    }

    /// Whether the furnace block `block` is a machine: a work names it, and it runs only those (the electrolyser); or an assembler.
    pub fn machine(&self, block: u16) -> bool {
        self.by_machine.contains_key(&Some(block)) || self.by_block.get(block).is_some_and(|k| self.furnaces[k].assembles || self.furnaces[k].generates)
    }

    /// The works of `machine` (None: a fire's), in their order.
    pub fn works_of(&self, machine: Option<u16>) -> impl Iterator<Item = &Work> {
        self.by_machine.get(&machine).into_iter().flatten().map(|&k| &self.works[k])
    }

    /// The furnace block `m` is, if it is one. (A turned twin, the portable boiler's, is the block it drops.)
    pub fn furnace(&self, m: u16) -> Option<&FurnaceDef> {
        let base = crate::blocks::BLOCKS.get(m).map_or(m, |d| d.upright());
        self.by_block.get(base).map(|k| &self.furnaces[k])
    }

    pub fn fuel(&self, item: u16) -> Option<&Fuel> {
        self.fuels.iter().find(|f| f.item == item)
    }

    /// Whether `item` is a mould: some cast names it.
    pub fn mould(&self, item: u16) -> bool {
        self.works.iter().any(|w| w.mould == Some(item))
    }

    /// Whether `item` is a fire's crucible (ADR 0324).
    pub fn crucible(&self, item: u16) -> bool {
        self.furnaces.iter().any(|f| f.crucible.is_some_and(|c| c.0 == item))
    }

    /// The casts a furnace of `top` C can work, in the file's order.
    pub fn casts(&self, top: f32) -> impl Iterator<Item = &Work> {
        self.works.iter().filter(move |w| w.mould.is_some() && w.heat <= top)
    }
}

/// Checks the furnaces' rows (ADR 0141), refused by name: unknown item or block, amount 0, heat or seconds out of
/// range, melt without or cast with a mould (wrong), a work making its own input or mould, a name used twice, two melts
/// of one input in one machine, a cast's second input the same as its first, two casts of one mould and input, a fuel
/// twice, a furnace whose block opens no crucible window.
fn works(f: &File, items: &Items, grid: &[Recipe]) -> Result<(Vec<Work>, Vec<Fuel>, Vec<FurnaceDef>), String> {
    let item = |who: &str, n: &str| items.named(n).ok_or(format!("'{who}': no item '{n}'"));
    let heat = |who: &str, h: f32| if h > 0.0 && h <= HEAT_MAX { Ok(h) } else { Err(format!("'{who}': a heat over 0 to {HEAT_MAX} C")) };
    let secs = |who: &str, s: f32| if s > 0.0 && s <= SECS_MAX { Ok(s) } else { Err(format!("'{who}': seconds over 0 to {SECS_MAX}")) };
    let mut works: Vec<Work> = Vec::new();
    for (r, cast) in f.melt.iter().map(|r| (r, false)).chain(f.cast.iter().map(|r| (r, true))) {
        let who = format!("{} '{}'", if cast { "cast" } else { "melt" }, r.name);
        let bad = |why: &str| Err(format!("{who}: {why}"));
        let pairs = |m: &Many| m.all().iter().map(|(n, k)| Ok((item(&who, n)?, *k))).collect::<Result<Vec<(u16, u16)>, String>>();
        let outs = pairs(&r.out)?;
        let withs = r.with.as_ref().map(pairs).transpose()?.unwrap_or_default();
        if outs.is_empty() || outs.len() > 3 || withs.len() > 2 || r.with.is_some() && withs.is_empty() {
            return bad("one to three outputs, one or two more inputs in `with`");
        }
        let (input, out, also, more) = ((item(&who, &r.input.0)?, r.input.1), outs[0], outs[1..].to_vec(), withs.iter().skip(1).copied().collect());
        if input.1 == 0 || outs.iter().chain(&withs).any(|p| p.1 == 0) {
            return bad("an amount of 0");
        }
        let mould = r.mould.as_ref().map(|m| item(&who, m)).transpose()?;
        if mould.is_some() != cast {
            return bad("a cast names its mould, a melt none");
        }
        let with = withs.first().copied();
        // (a slot holds one stack: a work wanting or making more than that would never run, or overfill its out)
        if input.1 > items.stack(input.0) || outs.iter().chain(&withs).any(|p| p.1 > items.stack(p.0)) {
            return bad("an amount over the item's stack");
        }
        if cast && with.is_some() || with.is_some_and(|w| w.0 == input.0) {
            return bad("a second input only on a melt, and another item than the first");
        }
        if out.0 == input.0 || Some(out.0) == mould || with.is_some_and(|w| w.0 == out.0) {
            return bad("it makes its own input or mould");
        }
        // (the third input and the other outputs: no item twice among them all, each its own slot)
        let all: Vec<u16> = [input.0].into_iter().chain(withs.iter().chain(&outs).map(|p| p.0)).chain(mould).collect();
        if (1..all.len()).any(|i| all[..i].contains(&all[i])) {
            return bad("an item twice among its inputs, outputs and mould");
        }
        let named = |n: &str| n.eq_ignore_ascii_case(&r.name);
        if grid.iter().any(|g| named(&g.name)) || f.melt.iter().chain(&f.cast).filter(|o| named(&o.name)).count() > 1 {
            return bad("the name used twice");
        }
        let machine = match &r.machine {
            Some(m) => Some(f.furnace.iter().any(|o| &o.block == m).then(|| crate::blocks::BLOCKS.placeable().find(|d| &d.name == m).map(|d| d.id)).flatten().ok_or(format!("{who}: machine '{m}' is no furnace"))?),
            None => None,
        };
        // a melt's inputs as a set, any order: no two melts of one in the same furnaces (a machine runs only its
        // own works, so a crusher's crush and a crucible's melt of one rubble never meet)
        let set = |mut v: Vec<u16>| {
            v.sort_unstable();
            v
        };
        let mine = set([input.0].into_iter().chain(withs.iter().map(|p| p.0)).collect());
        if !cast && works.iter().any(|w| w.mould.is_none() && w.machine == machine && set(w.inputs().map(|p| p.0).collect()) == mine) {
            return bad("two melts of one input");
        }
        if cast && works.iter().any(|w| w.mould == mould && w.input.0 == input.0) {
            return bad("two casts of one mould and input");
        }
        let leaves = r.leaves.as_ref().map(|n| item(&who, n)).transpose()?;
        // its own empty one, or a tank named in `TANK_LEAVES` that comes out holding what the work made
        let own = items.get(input.0).and_then(|d| d.full.as_ref()).map(|f| f.1) == leaves;
        let tank = leaves.is_some_and(|l| TANK_LEAVES.iter().any(|&(i, o)| items.named(i) == Some(input.0) && items.named(o) == Some(l)));
        if leaves.is_some() && (cast || input.1 != 1 || items.stack(input.0) != 1 || !(own || tank)) {
            return bad("leaves only on a melt of one full container, its own empty one (or a tank of TANK_LEAVES)");
        }
        if !(r.energy >= 0.0 && r.energy.is_finite()) {
            return bad("energy is J, 0 or more");
        }
        // (a gas it takes is one of a body's air's; `elements` reads every one for the elements' and the mass's tests)
        // (a machine that stands in one kind of place alone takes what is there: a lake's methane, a jet's water)
        let stands = r.machine.as_ref().is_some_and(|m| f.furnace.iter().any(|x| x.block == *m && x.stands.is_some()));
        for (g, x) in &r.air {
            if !x.is_finite() || *x == 0.0 || *x > 0.0 && !AIR.contains(&g.as_str()) && !stands || elements(&format!("1 {g}")).is_err() {
                return bad("air names gases by formula, kmol of each, one of the air's where it takes it");
            }
        }
        if stands && r.heat < 30.0 {
            return bad("a machine that stands in one kind of place alone works at 30 C or more, or it would run on the air's own warmth anywhere");
        }
        if !r.air.is_empty() && (cast || machine.is_none() || !r.air.values().any(|x| *x > 0.0)) {
            return bad("air only on a machine's melt that takes some");
        }
        works.push(Work { name: r.name.clone(), input, with, more, mould, out, also, heat: heat(&who, r.heat)?, secs: secs(&who, r.seconds)?, leaves, crucible: cast || r.crucible, machine, energy: r.energy, air: r.air.clone().into_iter().collect(), assembled: false });
    }
    let mut fuels: Vec<Fuel> = Vec::new();
    for r in &f.fuel {
        let who = format!("fuel '{}'", r.item);
        let it = item(&who, &r.item)?;
        if fuels.iter().any(|o| o.item == it) {
            return Err(format!("{who}: the item twice"));
        }
        if !(r.energy > 0.0 && r.energy.is_finite()) {
            return Err(format!("{who}: energy is J, over 0"));
        }
        let only = r.only.iter().flatten().map(|n| f.furnace.iter().any(|o| &o.block == n).then(|| crate::blocks::BLOCKS.placeable().find(|d| &d.name == n).map(|d| d.id)).flatten().ok_or(format!("{who}: only '{n}' is no furnace"))).collect::<Result<Vec<u16>, String>>()?;
        let leaves = r.leaves.as_ref().map(|n| item(&who, n)).transpose()?;
        if leaves == Some(it) {
            return Err(format!("{who}: it leaves itself"));
        }
        if !(0.0..=10.0).contains(&r.smoke) {
            return Err(format!("{who}: a smoke of {} g/MJ is not 0 to 10", r.smoke));
        }
        fuels.push(Fuel { item: it, energy: r.energy, heat: heat(&who, r.heat)?, only, leaves, smoke: r.smoke });
    }
    let mut furnaces: Vec<FurnaceDef> = Vec::new();
    for r in &f.furnace {
        let who = format!("furnace '{}'", r.block);
        let d = crate::blocks::BLOCKS.placeable().find(|d| d.name == r.block).ok_or(format!("{who}: no block '{}'", r.block))?;
        if d.window.as_deref() != Some("crucible") {
            return Err(format!("{who}: its block opens no crucible's window"));
        }
        if furnaces.iter().any(|o| o.block == d.id) {
            return Err(format!("{who}: the block twice"));
        }
        if !(r.rise > 0.0 && r.fall > 0.0) {
            return Err(format!("{who}: rise and fall over 0"));
        }
        if !r.driven && !r.powered && !(r.hrr > 0.0 && r.hrr <= 10e6) {
            return Err(format!("{who}: a fire's hrr, W, over 0 and at most 10 MW"));
        }
        if !(0.0..=10_000.0).contains(&r.suns) || r.suns > 0.0 && !r.powered {
            return Err(format!("{who}: suns 0 to 10,000, of a powered one only"));
        }
        if r.stands.is_some() && !r.powered {
            return Err(format!("{who}: stands, of a powered one only"));
        }
        let burns = r.burns.iter().flatten().map(|n| item(&who, n).and_then(|i| fuels.iter().any(|x| x.item == i).then_some(i).ok_or(format!("{who}: burns '{n}', no fuel")))).collect::<Result<Vec<u16>, String>>()?;
        if r.generates && (r.driven || r.powered || r.assembles || r.open || r.crucible.is_some() || r.blast.is_some()) {
            return Err(format!("{who}: a generator is a closed fire and nothing else"));
        }
        let speed = r.speed.unwrap_or(1.0);
        if !(speed > 0.0 && speed <= 64.0) || r.speed.is_some() && !r.driven {
            return Err(format!("{who}: a speed over 0 to 64, of a driven one only"));
        }
        let crucible = match &r.crucible {
            Some((n, t)) => Some((item(&who, n)?, heat(&format!("{who} crucible"), *t)?)),
            None => None,
        };
        let blast = match &r.blast {
            Some((n, t)) => {
                let by = crate::blocks::BLOCKS.placeable().find(|d| d.name == *n).map(|d| d.id).filter(|b| crate::shaft::SHAFTS.of(*b).is_some_and(|p| p.load()));
                Some((by.ok_or(format!("{who} blast: '{n}' is no load of data/shafts.toml"))?, heat(&format!("{who} blast"), *t)?))
            }
            None => None,
        };
        furnaces.push(FurnaceDef { block: d.id, top: heat(&format!("{who} top"), r.top)?, rise: r.rise, fall: r.fall, open: r.open, crucible, hrr: r.hrr, driven: r.driven, powered: r.powered, suns: r.suns, stands: r.stands, assembles: r.assembles, speed, blast, generates: r.generates, burns });
    }
    Ok((works, fuels, furnaces))
}

/// Seconds an assembler at full power takes for each cell its recipe fills, where the recipe gives none (the developer, 2026-12-25: much slower than
/// the 0.5 of before).
const CELL_S: f32 = 2.0;

/// The works of an assembler ([draft]) by grid recipe: every recipe but one that keeps a tool (a machine has no hand to swing it), a
/// cell's alternatives each a work of its own (a make takes one wood throughout, not two). One whose items would not fit its slots
/// is left out.
fn assembly(items: &Items, rows: &[Recipe]) -> std::collections::HashMap<String, Vec<Work>> {
    let mut all = std::collections::HashMap::new();
    for r in rows.iter().filter(|r| !r.kept.contains(&true)) {
        let mut ways: Vec<BTreeMap<u16, u16>> = vec![BTreeMap::new()];
        let mut keys: Vec<(&Vec<u16>, u16)> = Vec::new();
        for any in r.cells.iter().flatten() {
            match keys.iter_mut().find(|k| k.0 == any) {
                Some(k) => k.1 += 1,
                None => keys.push((any, 1)),
            }
        }
        for (any, n) in &keys {
            ways = ways.iter().flat_map(|w| any.iter().map(move |&i| {
                let mut w = w.clone();
                *w.entry(i).or_default() += n;
                w
            })).collect();
        }
        ways.retain(|w| w.len() <= crate::furnace::INS.len() && w.iter().all(|(&i, &n)| n <= items.stack(i)) && r.out.1 <= items.stack(r.out.0));
        let secs = r.secs;
        let works: Vec<Work> = ways.into_iter().filter_map(|w| {
            let mut ins = w.into_iter();
            Some(Work { name: r.name.clone(), input: ins.next()?, with: ins.next(), more: ins.collect(), mould: None, out: r.out, also: Vec::new(), heat: 0.0, secs, leaves: None, crucible: false, machine: None, energy: 0.0, air: Vec::new(), assembled: true })
        }).collect();
        if !works.is_empty() {
            all.insert(r.name.clone(), works);
        }
    }
    all
}

impl Recipes {
    /// The recipe of this name, any case; `_` stands for a space.
    pub fn named(&self, name: &str) -> Option<&Recipe> {
        let name = name.replace('_', " ");
        self.rows.iter().find(|r| r.name.eq_ignore_ascii_case(&name))
    }

    /// An assembler's chosen recipe as it is called now: one named after a block renamed since (its `was`) follows the block.
    pub fn choice_now(&self, choice: String) -> String {
        if self.assembly.contains_key(&choice) {
            return choice;
        }
        let now = crate::blocks::BLOCKS.placeable().find(|d| d.was.contains(&choice)).map(|d| d.name.clone());
        now.filter(|n| self.assembly.contains_key(n)).unwrap_or(choice)
    }

    /// The recipe that makes `item`, if one does (the viewer's).
    pub fn making(&self, item: u16) -> Option<&Recipe> {
        self.rows.iter().find(|r| r.out.0 == item)
    }

    /// Whether a recipe or a furnace's work gives `item`: glass and sintered regolith come out of a fire alone.
    pub fn makes(&self, item: u16) -> bool {
        self.making(item).is_some() || self.works.iter().any(|w| w.out.0 == item || w.also.iter().any(|a| a.0 == item))
    }

    /// The recipe the grid's cells in `slots` hold: of the 3 x 3 at a workbench (`three`), else of the 2 x 2 only
    /// (anything outside it, or a recipe that needs the bench, matches nothing).
    pub fn matched(&self, slots: &[Slot], three: bool) -> Option<&Recipe> {
        let g = grid(slots);
        if !three && (0..CRAFT).any(|k| !items::in_two(k) && g[k].is_some()) {
            return None;
        }
        // a bucket kind holding a fluid in its payload is no empty bucket ([draft]; `make` refuses any partly used stack too)
        if slots.iter().skip(CRAFT_AT).take(CRAFT).flatten().any(|st| ITEMS.get(st.item).is_some_and(|d| d.melts.is_some()) && ITEMS.held_fluid(*st).is_some()) {
            return None;
        }
        self.rows.iter().find(|r| !r.assembler && (three || !r.bench()) && r.fits(&g))
    }
}

/// The recipes in force, read against the items in force on first use. Items are only added or changed in
/// place while a game runs (ADR 0134), so the ids it holds stay right.
pub static RECIPES: std::sync::LazyLock<Recipes> = std::sync::LazyLock::new(|| Recipes::parse(include_str!("../../../data/recipes.toml"), &ITEMS).unwrap_or_else(|e| panic!("data/recipes.toml: {e}")));

/// Makes `r` up to `n` times from the grid's cells in an ape's slots: each make takes one item from each full cell and
/// puts output in usable slots (`items::give`), stopping when cells no longer hold `r` or output has no room. A kept
/// cell's tool wears a use (`keep`); one worn away counts as taken, its leftover (a saw's stick) as given. Returns the
/// count made, items taken, and items a worn tool left.
pub fn make(slots: &mut Vec<Slot>, r: &Recipe, n: u32) -> (u32, Vec<u16>, Vec<u16>) {
    make_sparing(slots, r, n, &mut || true)
}

/// The same, each use of a kept tool asked of `wears`: false, it costs the tool nothing (`boosts::Boosts::spares`).
pub fn make_sparing(slots: &mut Vec<Slot>, r: &Recipe, n: u32, wears: &mut dyn FnMut() -> bool) -> (u32, Vec<u16>, Vec<u16>) {
    let (mut used, mut left) = (Vec::new(), Vec::new());
    for made in 0..n {
        let g = grid(slots);
        if !r.fits(&g) {
            return (made, used, left);
        }
        let kept = kept_cells(r, &g);
        let mut s = slots.clone();
        let (mut took, mut gave) = (Vec::new(), Vec::new());
        for (k, c) in s[CRAFT_AT..CRAFT_AT + CRAFT].iter_mut().enumerate() {
            let Some(st) = *c else { continue };
            if kept[k] {
                if ITEMS.get(st.item).is_some_and(|d| d.tool.is_some()) && !wears() {
                    continue;
                }
                if items::wear(c) {
                    took.push(st.item);
                    gave.extend(c.map(|l| l.item));
                }
            } else if st.payload != 0 && items::tool(Some(st)).is_none() {
                // a stack partly used (an oxygen tank drawn from) is not the whole item a recipe takes
                return (made, used, left);
            } else {
                took.push(st.item);
                *c = (st.n > 1).then_some(Stack { n: st.n - 1, ..st });
            }
        }
        if items::give(&mut s, Stack::new(r.out.0, r.out.1)) > 0 {
            return (made, used, left);
        }
        *slots = s;
        used.extend(took);
        left.extend(gave);
    }
    (n, used, left)
}

/// Which of the grid's cells `g` (that hold `r`) are kept cells: the pattern found where `fits` finds it.
fn kept_cells(r: &Recipe, g: &[Option<u16>; CRAFT]) -> [bool; CRAFT] {
    let mut out = [false; CRAFT];
    if !r.kept.contains(&true) {
        return out;
    }
    if r.loose() {
        let kept = |i: u16| r.cells.iter().zip(&r.kept).any(|(any, kept)| *kept && any.as_ref().is_some_and(|a| a.contains(&i)));
        return std::array::from_fn(|k| g[k].is_some_and(kept));
    }
    let full: Vec<usize> = (0..CRAFT).filter(|&k| g[k].is_some()).collect();
    let (r0, c0) = (full.iter().map(|k| k / SIDE).min().unwrap_or(0), full.iter().map(|k| k % SIDE).min().unwrap_or(0));
    // mirrored only when the unmirrored reading does not hold it, as `fits` tries them
    let holds = |m: bool| (0..r.h).all(|y| (0..r.w).all(|x| match (r.at(y, x, m), g[(r0 + y) * SIDE + c0 + x]) {
        (None, None) => true,
        (Some(any), Some(i)) => any.contains(&i),
        _ => false,
    }));
    let m = !holds(false);
    for y in 0..r.h {
        for x in 0..r.w {
            let cell = y * r.w + if m { r.w - 1 - x } else { x };
            out[(r0 + y) * SIDE + c0 + x] = r.kept[cell];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: &str) -> u16 {
        ITEMS.named(n).unwrap_or_else(|| panic!("no item {n}"))
    }

    /// [draft] A bucket holding a fluid in its payload is no empty bucket to a grid recipe (the portable boiler's pail): the
    /// recipe shows as not matched and makes nothing, so the fluid is not lost unbooked; an empty one makes it.
    #[test]
    fn a_full_bucket_is_no_empty_one_to_a_recipe() {
        let lava = crate::fluids::FLUIDS.now().kind("lava").unwrap();
        let mut slots: Vec<Slot> = vec![None; CRAFT_AT + CRAFT];
        let at = |r: usize, c: usize| CRAFT_AT + r * 3 + c;
        for k in [at(0, 1), at(1, 0), at(1, 2)] {
            slots[k] = Some(Stack::new(id("bronze ingot"), 1));
        }
        for c in 0..3 {
            slots[at(2, c)] = Some(Stack::new(id("stone"), 1));
        }
        slots[at(1, 1)] = Some(Stack { payload: items::bucket_payload(lava, 100, 1150.0), ..Stack::new(id("bucket"), 1) });
        assert_eq!(RECIPES.matched(&slots, true).map(|r| ITEMS.name(r.out.0)), None, "a bucket of lava");
        let before = slots.clone();
        let r = RECIPES.making(id("portable boiler")).unwrap();
        assert_eq!((make(&mut slots, r, 1).0, slots == before), (0, true));
        slots[at(1, 1)] = Some(Stack::new(id("bucket"), 1));
        assert_eq!(RECIPES.matched(&slots, true).map(|r| ITEMS.name(r.out.0)), Some("portable boiler"), "an empty one");
    }

    /// A grid of 9 cells from rows of item names ("" empty).
    fn g(cells: [&str; 9]) -> [Option<u16>; CRAFT] {
        cells.map(|n| (!n.is_empty()).then(|| id(n)))
    }

    #[test]
    fn the_recipes_read_the_copper_tools_are_a_head_above_a_stick_and_flint_and_logs_a_workbench() {
        let tools = ["pick", "axe", "shovel", "knife", "hammer"].into_iter().zip(["pick head", "axe head", "shovel head", "knife blade", "hammer head"]);
        for (tool, head) in ["copper", "bronze"].into_iter().flat_map(|m| tools.clone().map(move |(t, h)| (format!("{m} {t}"), format!("{m} {h}")))) {
            let (tool, head) = (tool.as_str(), head.as_str());
            let r = RECIPES.named(&tool.replace(' ', "_")).unwrap_or_else(|| panic!("no recipe {tool}"));
            assert_eq!((r.w, r.h, r.cells.clone(), r.out), (1, 2, vec![Some(vec![id(head)]), Some(vec![id("twig"), id("stick")])], (id(tool), 1)));
            assert!(!r.bench() && RECIPES.making(id(tool)) == Some(r));
        }
        let b = RECIPES.named("workbench").unwrap();
        assert_eq!((b.w, b.h, b.out, b.bench()), (2, 2, (id("workbench"), 1), false));
        assert!(b.cells[..2].iter().all(|c| c.as_deref() == Some(&[id("flint")][..])), "two flint on top (ADR 0213)");
        assert!(b.cells[2..].iter().all(|c| c.as_ref().is_some_and(|any| any.contains(&id("log")) && any.contains(&id("oak log")))));
        assert!(RECIPES.making(id("twig")).is_none());
    }

    /// The developer, 2026-12-23: what lies on the ground is a twig, and a saw over planks cuts sticks. Whatever takes one
    /// takes the other and none names one alone, so nobody waits for a saw and no twig is left without a use. Four sticks
    /// a plank by hand as in the sawmill, and all the sticks of a log burn no longer than the log.
    #[test]
    fn twigs_do_for_sticks_and_a_saw_cuts_sticks_from_planks() {
        let (twig, stick, planks, saw) = (id("twig"), id("stick"), id("planks"), id("copper saw"));
        let mut takes = 0;
        for r in &RECIPES.rows {
            for any in r.cells.iter().flatten().filter(|c| c.contains(&twig) || c.contains(&stick)) {
                assert!(any.contains(&twig) && any.contains(&stick), "{}: takes only one of the two", r.name);
                takes += 1;
            }
        }
        assert!(takes > 60, "{takes} cells");
        let mut s = items::ape();
        s[CRAFT_AT] = Some(Stack::new(saw, 1));
        s[CRAFT_AT + 3] = Some(Stack::new(planks, 16));
        let r = RECIPES.matched(&s, false).expect("a saw over planks, in the pack's own grid").clone();
        assert_eq!(make(&mut s, &r, 16), (16, vec![planks; 16], vec![]));
        assert_eq!((items::count(&s, stick), s[CRAFT_AT].map(|t| t.payload)), (64, Some(16)), "a full stack for 16 uses of the saw");
        let mill = RECIPES.works_of(Some(crate::blocks::BLOCKS.id("sawmill"))).find(|w| w.input == (planks, 1)).expect("the sawmill's too");
        assert_eq!(mill.out, r.out);
        let (log, heat) = (RECIPES.named("planks").unwrap().out.1 * r.out.1, |i| RECIPES.fuel(i).unwrap().energy);
        assert!(heat(stick) * log as f64 <= heat(id("oak log")), "{log} sticks of a log burn longer than it");
        // (a stick's look is the planks', whose block sinks)
        assert!([twig, stick].iter().all(|i| density_of(*i) < 1000.0), "wood floats");
        // only a grid that cuts may weigh less than it takes, and only this one does
        let light: Vec<&str> = RECIPES.rows.iter().filter(|r| {
            let took: f64 = r.cells.iter().zip(&r.kept).filter(|(_, k)| !**k).filter_map(|(c, _)| Some(mass(c.as_ref()?[0]))).sum();
            mass(r.out.0) * (r.out.1 as f64) < took * (1.0 - 1e-6)
        }).map(|r| r.name.as_str()).collect();
        assert_eq!(light, ["sticks"], "sawdust");
    }

    #[test]
    fn a_pattern_matches_anywhere_mirrored_with_alternatives_and_nothing_else() {
        let pick = RECIPES.named("copper pick").unwrap();
        let (h, s) = ("copper pick head", "stick");
        // anywhere in the grid: top left, the far column, the bottom rows
        assert!(pick.fits(&g([h, "", "", s, "", "", "", "", ""])));
        assert!(pick.fits(&g(["", "", h, "", "", s, "", "", ""])));
        assert!(pick.fits(&g(["", "", "", "", h, "", "", s, ""])));
        // two things, one of each: in any arrangement (`loose`); an extra item, one of them twice or one alone: nothing
        assert!(pick.fits(&g([s, "", "", h, "", "", "", "", ""])));
        assert!(pick.fits(&g([h, s, "", "", "", "", "", "", ""])));
        assert!(pick.fits(&g([h, "", "", "", "", "", s, "", ""])));
        assert!(!pick.fits(&g([h, "", "", s, "", "", "", "", "flint"])));
        assert!(!pick.fits(&g([s, "", "", s, "", "", "", "", ""])));
        assert!(!pick.fits(&g([h, "", "", "", "", "", "", "", ""])));
        assert!(!pick.fits(&g([""; 9])));
        // alternatives: any log in either log cell of the bench's 2 x 2, the flint over them
        let bench = RECIPES.named("workbench").unwrap();
        assert!(bench.fits(&g(["flint", "flint", "", "pine log", "palm log", "", "", "", ""])));
        assert!(bench.fits(&g(["", "", "", "", "flint", "flint", "", "oak log", "oak log"])));
        assert!(!bench.fits(&g(["flint", "flint", "", "pine log", "stick", "", "", "", ""])));
        assert!(!bench.fits(&g(["pine log", "log", "", "flint", "flint", "", "", "", ""])));
        assert!(!bench.fits(&g(["flint", "flint", "", "pine log", "", "", "", "", ""])));
        // mirrored left to right: an L of a test recipe and its mirror both match, never upside down
        let t = Recipes::parse("[[recipe]]\nname='l'\ngrid=['A ', 'AB']\nkey={A='stick', B='flint'}\nout=['flint knife', 1]\n", &ITEMS).unwrap();
        let l = &t.rows[0];
        assert!(l.fits(&g(["stick", "", "", "stick", "flint", "", "", "", ""])));
        assert!(l.fits(&g(["", "", "stick", "", "flint", "stick", "", "", ""])));
        assert!(!l.fits(&g(["stick", "flint", "", "stick", "", "", "", "", ""])));
    }

    #[test]
    fn a_work_that_makes_more_than_a_stack_is_refused() {
        let text = include_str!("../../../data/recipes.toml").replace("out = [\"copper pick head\", 1]", "out = [\"copper pick head\", 2]");
        let e = Recipes::parse(&text, &ITEMS).err().unwrap_or_else(|| panic!("a cast of two pick heads loaded"));
        assert!(e.contains("stack"), "{e}");
    }

    #[test]
    fn the_grid_matches_its_recipe_the_2x2_only_without_a_bench() {
        let mut s = items::ape();
        let at = |k: usize, n: &str| (CRAFT_AT + k, Some(Stack::new(id(n), 1)));
        for (k, v) in [at(1, "copper pick head"), at(4, "stick")] {
            s[k] = v;
        }
        assert_eq!(RECIPES.matched(&s, false).map(|r| r.name.as_str()), Some("copper pick"));
        assert_eq!(RECIPES.matched(&s, true).map(|r| r.name.as_str()), Some("copper pick"));
        // the far column is the bench's: away from one it matches nothing
        let mut far = items::ape();
        for (k, v) in [at(2, "copper pick head"), at(5, "stick")] {
            far[k] = v;
        }
        assert_eq!(RECIPES.matched(&far, false), None);
        assert_eq!(RECIPES.matched(&far, true).map(|r| r.name.as_str()), Some("copper pick"));
        // a recipe taller than 2 needs the bench even in the 2 x 2's own cells
        let t = Recipes::parse("[[recipe]]\nname='tall'\ngrid=['S', 'S', 'S']\nkey={S='stick'}\nout=['flint knife', 1]\n", &ITEMS).unwrap();
        let mut tall = items::ape();
        for k in [0, 3, 6] {
            tall[CRAFT_AT + k] = Some(Stack::new(id("stick"), 1));
        }
        assert!(t.rows[0].bench() && t.matched(&tall, false).is_none() && t.matched(&tall, true) == Some(&t.rows[0]));
    }

    /// A log and a saw make planks however they lie, and the saw is what stays (bugs/2026-12-23_14-00-47).
    #[test]
    fn planks_are_sawn_however_the_saw_and_the_log_lie() {
        let (saw, log) = (id("copper saw"), id("oak log"));
        for (a, b) in [(0, 3), (3, 0), (4, 3), (8, 0)] {
            let mut s = items::ape();
            s[CRAFT_AT + a] = Some(Stack::new(saw, 1));
            s[CRAFT_AT + b] = Some(Stack::new(log, 2));
            let r = RECIPES.matched(&s, true).filter(|r| r.name == "planks").unwrap_or_else(|| panic!("saw at {a}, log at {b}"));
            assert_eq!(make(&mut s, r, 9).0, 2);
            assert_eq!((s[CRAFT_AT + a].map(|t| (t.item, t.payload)), s[CRAFT_AT + b]), (Some((saw, 2)), None), "the saw worn two uses, the logs gone");
        }
        // a thing in two cells keeps the pattern
        assert!(!RECIPES.named("campfire").unwrap().loose() && !RECIPES.named("tinder").unwrap().loose());
    }

    /// Lane C: every item weighs something; a made one what it takes (a block item its cell, a full bucket its
    /// bucket), so a grid and a cast keep matter; a work that would make matter is refused.
    #[test]
    fn every_item_weighs_what_made_it() {
        let id = |n: &str| ITEMS.named(n).unwrap_or_else(|| crate::blocks::BLOCKS.id(n));
        let m = |n: &str| mass(id(n));
        for i in ITEMS.all() {
            assert!(mass(i) > 0.0, "'{}' weighs {} kg", ITEMS.name(i), mass(i));
        }
        assert_eq!((m("flint knife"), m("workbench"), m("planks")), (m("flint") + m("stick"), 2.0 * m("flint") + 2.0 * m("log"), m("log") / 4.0));
        assert_eq!((m("water bucket"), m("copper pick head"), m("log")), (m("bucket"), 2.0 * m("copper ingot"), 600.0));
        let melt = "[[melt]]
name='gold'
in=['tin ingot', 1]
out=['copper ingot', 2]
heat=1100
seconds=8
";
        let e = Recipes::parse(melt, &ITEMS).err().unwrap_or_default();
        assert!(e.contains("'gold'") && e.contains("kg"), "{e}");
    }

    #[test]
    fn bad_recipes_are_refused_with_their_name() {
        let row = |name: &str, grid: &str, key: &str, out: &str| format!("[[recipe]]\nname='{name}'\ngrid=[{grid}]\nkey={{{key}}}\nout={out}\n");
        let ok = row("r", "'H', 'S'", "H='flint', S='stick'", "['flint knife', 1]");
        assert!(Recipes::parse(&ok, &ITEMS).is_ok());
        let other = row("q", "'SS'", "S='stick'", "['flint', 1]");
        for (text, says) in [
            (row("r", "'H', 'S'", "H='spoon', S='stick'", "['flint knife', 1]"), "no item 'spoon'"),
            (row("r", "'H', 'S'", "H=['flint', 'spoon'], S='stick'", "['flint knife', 1]"), "no item 'spoon'"),
            (row("r", "'H', 'S'", "H='flint', S='stick'", "['spoon', 1]"), "no item 'spoon'"),
            (row("r", "'H', 'S'", "H='flint', S='stick', X='flint'", "['flint knife', 1]"), "unused"),
            (row("r", "'H', 'S'", "H='flint'", "['flint knife', 1]"), "no key"),
            (row("r", "'HH', 'S'", "H='flint', S='stick'", "['flint knife', 1]"), "every row as long"),
            (row("r", "'HHHH'", "H='flint'", "['flint knife', 1]"), "1 to 3"),
            (row("r", "'H', 'S', 'S', 'S'", "H='flint', S='stick'", "['flint knife', 1]"), "1 to 3"),
            (row("r", "", "", "['flint knife', 1]"), "1 to 3"),
            (row("r", "'H ', 'S '", "H='flint', S='stick'", "['flint knife', 1]"), "edge"),
            (row("r", "' ', 'H'", "H='flint'", "['flint knife', 1]"), "edge"),
            (row("r", "'H', 'S'", "H='flint', S='stick'", "['flint knife', 0]"), "amount"),
            (format!("{ok}{ok}"), "twice"),
            (row("r", "'H', 'S'", "H='flint', S='stick'", "['flint', 2]"), "its own input"),
            // two that one grid could match: the same pattern for another output, a mirror, a shared alternative
            (format!("{other}{}", row("r", "'SS'", "S='stick'", "['flint knife', 1]")), "and 'q'"),
            (format!("{}{}", row("q", "'A ', 'AB'", "A='stick', B='flint'", "['flint knife', 1]"), row("r", "' A', 'BA'", "A='stick', B='flint'", "['log', 1]")), "and 'q'"),
            // things in any arrangement against a pattern of the same
            (format!("{}{}", row("q", "'S', 'H'", "H='flint', S='stick'", "['flint knife', 1]"), row("r", "'H ', ' S'", "H='flint', S='stick'", "['log', 1]")), "and 'q'"),
            (format!("{other}{}", row("r", "'SL'", "S=['log', 'stick'], L=['flint', 'stick']", "['flint knife', 1]")), "and 'q'"),
        ] {
            let e = Recipes::parse(&text, &ITEMS).err().unwrap_or_default();
            assert!(e.contains(says) && e.contains("recipe 'r'"), "{text}: {e}");
        }
        // an upside-down pattern is another recipe, unless its things are made in any arrangement
        let two = |a: &str, b: &str| Recipes::parse(&format!("{}{}", row("p", a, "H='flint', S='stick'", "['flint knife', 1]"), row("q", b, "H='flint', S='stick'", "['log', 1]")), &ITEMS);
        assert!(two("'SS', 'H '", "'H ', 'SS'").is_ok() && two("'S', 'H'", "'H', 'S'").is_err());
    }

    /// ADR 0324: the raw crucible is five clay at a bench, fired at a campfire into the crucible, which the campfire
    /// takes (to 1100 C); the metals' melts and every cast need it, the rest not. The fuels, melts and casts read.
    #[test]
    fn the_crucible_needs_the_bench_and_its_rows_read() {
        let c = RECIPES.named("raw crucible").unwrap();
        assert!(c.bench() && c.out == (id("raw crucible"), 1) && c.cells.iter().filter(|k| k.is_some()).count() == 5);
        let fired = RECIPES.work_making(id("crucible")).unwrap();
        assert!(fired.input == (id("raw crucible"), 1) && !fired.crucible && fired.heat <= RECIPES.furnace(id("campfire")).unwrap().top);
        // (the induction furnace has its own pot: a machine's work wants none)
        assert!(RECIPES.works.iter().all(|w| w.crucible == (w.mould.is_some() || w.machine.is_none() && ["copper ingot", "copper nugget", "gold nugget", "tin ingot", "bronze ingot", "lead ingot", "solder"].iter().any(|&n| w.out.0 == id(n)))));
        // ADR 0323: a mould a shape, of clay raw (the small ones by hand, the pick's arch and the saw's row at a
        // bench), fired at a campfire's heat into the mould
        let campfire = RECIPES.furnace(id("campfire")).unwrap().top;
        for (mould, bench) in [("pick head mould", true), ("axe head mould", false), ("shovel head mould", false), ("knife blade mould", false), ("hammer head mould", false), ("saw blade mould", true), ("hoe head mould", false)] {
            let raw = format!("raw {mould}");
            let m = RECIPES.named(&raw).unwrap_or_else(|| panic!("no recipe for the {raw}"));
            assert!(m.bench() == bench && m.out == (id(&raw), 1) && RECIPES.mould(id(mould)) && !RECIPES.mould(id(&raw)), "{mould}");
            let fire = RECIPES.work_making(id(mould)).unwrap();
            assert!(fire.input == (id(&raw), 1) && fire.mould.is_none() && fire.heat <= campfire, "{mould}");
        }
        assert!(RECIPES.furnace(id("crucible")).is_none(), "placed, the crucible is no furnace");
        let f = RECIPES.furnace(id("campfire")).unwrap();
        assert_eq!((f.crucible, f.rise > 0.0, f.fall > 0.0), (Some((id("crucible"), 1100.0)), true, true));
        assert!(!RECIPES.mould(id("clay")));
        assert!(RECIPES.fuel(id("pine log")).is_some() && RECIPES.fuel(id("copper ingot")).is_none());
        assert_eq!(RECIPES.work_making(id("copper ingot")).map(|w| w.heat), Some(1085.0));
        assert_eq!(RECIPES.work_making(id("copper hammer head")).map(|w| (w.input.1, w.mould)), Some((3, Some(id("hammer head mould")))));
    }

    #[test]
    fn bad_furnace_rows_are_refused_with_their_name() {
        let melt = |name: &str, inp: &str, out: &str, more: &str| format!("[[melt]]\nname='{name}'\nin={inp}\nout={out}\nheat=1085\nseconds=8\n{more}");
        let cast = |name: &str, more: &str| format!("[[cast]]\nname='{name}'\nin=['copper ingot', 2]\nout=['copper pick head', 1]\nheat=1085\nseconds=5\n{more}");
        let ok = format!("{}{}", melt("m", "['copper gravel', 2]", "['copper ingot', 1]", ""), cast("c", "mould='clay'\n"));
        let r = Recipes::parse(&ok, &ITEMS).unwrap();
        assert_eq!(r.works.len(), 2);
        // ADR 0142: a melt of two inputs, and one of either of them alone, read
        let alloy = |name: &str, inp: &str, with: &str| melt(name, inp, "['bronze ingot', 4]", &format!("with={with}\n"));
        let two = alloy("a", "['copper ingot', 3]", "['tin ingot', 1]");
        assert_eq!(Recipes::parse(&format!("{two}{}", melt("t", "['tin ingot', 1]", "['flint', 1]", "")), &ITEMS).map(|r| r.works[0].with), Ok(Some((id("tin ingot"), 1))));
        // ([draft]) a list of outputs, and of two more inputs, read in their order
        let many = melt("x", "['copper gravel', 2]", "[['copper ingot', 1], ['flint', 2]]", "with=[['tin ingot', 1], ['stick', 3]]\n");
        let x = Recipes::parse(&many, &ITEMS).unwrap().works.remove(0);
        assert_eq!((x.out, x.also, x.with, x.more), ((id("copper ingot"), 1), vec![(id("flint"), 2)], Some((id("tin ingot"), 1)), vec![(id("stick"), 3)]));
        let furnace = |block: &str, top: &str| format!("[[furnace]]\nblock='{block}'\ntop={top}\nrise=100\nfall=25\nhrr=20000\n");
        let fuel = |item: &str, s: &str, h: &str| format!("[[fuel]]\nitem='{item}'\nenergy={s}\nheat={h}\n");
        assert!(Recipes::parse(&format!("{}{}", furnace("campfire", "1100"), fuel("stick", "8", "700")), &ITEMS).is_ok());
        for (text, who, says) in [
            (melt("m", "['spoon', 2]", "['copper ingot', 1]", ""), "'m'", "no item 'spoon'"),
            (melt("m", "['copper gravel', 0]", "['copper ingot', 1]", ""), "'m'", "amount"),
            (melt("m", "['copper gravel', 2]", "['copper ingot', 0]", ""), "'m'", "amount"),
            (melt("m", "['copper gravel', 2]", "['copper gravel', 1]", ""), "'m'", "its own"),
            (melt("m", "['copper gravel', 2]", "['copper ingot', 1]", "mould='clay'\n"), "'m'", "mould"),
            (cast("c", ""), "'c'", "mould"),
            (cast("c", "mould='copper pick head'\n"), "'c'", "its own"),
            // a second input: unknown, of 0, on a cast, the first again, its own output; two casts of one mould
            // and input; two melts of one pair, either order
            (alloy("a", "['copper ingot', 3]", "['spoon', 1]"), "'a'", "no item 'spoon'"),
            (alloy("a", "['copper ingot', 3]", "['tin ingot', 0]"), "'a'", "amount"),
            (alloy("a", "['copper ingot', 3]", "['copper ingot', 1]"), "'a'", "second input"),
            (alloy("a", "['copper ingot', 3]", "['bronze ingot', 1]"), "'a'", "its own"),
            (cast("c", "mould='clay'\nwith=['tin ingot', 1]\n"), "'c'", "second input"),
            (format!("{ok}{}", cast("d", "mould='clay'\n").replace("copper pick head", "copper axe head")), "'d'", "one mould"),
            (format!("{two}{}", alloy("b", "['tin ingot', 1]", "['copper ingot', 3]")), "'b'", "one input"),
            (format!("{two}{}", alloy("b", "['copper ingot', 2]", "['tin ingot', 2]")), "'b'", "one input"),
            (melt("m", "['copper gravel', 2]", "['copper ingot', 1]", "").replace("heat=1085", "heat=0"), "'m'", "heat"),
            (melt("m", "['copper gravel', 2]", "['copper ingot', 1]", "").replace("heat=1085", "heat=9000"), "'m'", "heat"),
            (melt("m", "['copper gravel', 2]", "['copper ingot', 1]", "").replace("seconds=8", "seconds=0"), "'m'", "seconds"),
            (format!("{ok}{}", cast("c", "mould='flint'\n")), "'c'", "twice"),
            (melt("workbench", "['copper gravel', 2]", "['copper ingot', 1]", "").replace("[[melt]]", "[[recipe]]\nname='workbench'\ngrid=['L']\nkey={L='log'}\nout=['stick', 1]\n[[melt]]"), "'workbench'", "twice"),
            (format!("{ok}{}", melt("n", "['copper gravel', 4]", "['copper ingot', 2]", "")), "'n'", "one input"),
            (fuel("spoon", "8", "700"), "'spoon'", "no item"),
            (format!("{}{}", fuel("stick", "8", "700"), fuel("stick", "9", "700")), "'stick'", "twice"),
            (fuel("stick", "0", "700"), "'stick'", "energy"),
            // (a fire burns its fuel at a power: ADR 0414)
            (furnace("campfire", "1100").replace("hrr=20000\n", ""), "'campfire'", "hrr"),
            // several inputs and outputs ([draft]): at most three of each, no item twice, no amount of 0
            (melt("m", "['copper gravel', 2]", "[['copper ingot', 1], ['flint', 1], ['stick', 1], ['clay', 1]]", ""), "'m'", "three outputs"),
            (melt("m", "['copper gravel', 2]", "['copper ingot', 1]", "with=[['tin ingot', 1], ['flint', 1], ['stick', 1]]\n"), "'m'", "three outputs"),
            (melt("m", "['copper gravel', 2]", "[['copper ingot', 1], ['copper ingot', 2]]", ""), "'m'", "twice"),
            (melt("m", "['copper gravel', 2]", "[['copper ingot', 1], ['tin ingot', 1]]", "with=[['flint', 1], ['tin ingot', 1]]\n"), "'m'", "twice"),
            (melt("m", "['copper gravel', 2]", "[['copper ingot', 1], ['flint', 0]]", ""), "'m'", "amount"),
            (fuel("stick", "8", "-1"), "'stick'", "heat"),
            (furnace("spoon", "1100"), "'spoon'", "no block"),
            (furnace("workbench", "1100"), "'workbench'", "crucible"),
            (furnace("campfire", "0"), "'campfire'", "top"),
            (format!("{}{}", furnace("campfire", "1100"), furnace("campfire", "1400")), "'campfire'", "twice"),
            (furnace("campfire", "1100").replace("rise=100", "rise=0"), "'campfire'", "rise"),
            (format!("{}crucible=['spoon', 1100]\n", furnace("campfire", "600")), "'campfire'", "no item 'spoon'"),
            (format!("{}crucible=['crucible', 0]\n", furnace("campfire", "600")), "'campfire'", "crucible"),
        ] {
            let e = Recipes::parse(&text, &ITEMS).err().unwrap_or_default();
            assert!(e.contains(says) && e.contains(who), "{text}: {e}");
        }
    }

    #[test]
    fn a_make_takes_one_from_each_cell_and_gives_its_output_or_changes_nothing() {
        let r = RECIPES.named("copper pick").unwrap();
        let (head, stick, pick) = (id("copper pick head"), id("stick"), id("copper pick"));
        let mut s = items::ape();
        s[CRAFT_AT + 1] = Some(Stack::new(head, 2));
        s[CRAFT_AT + 4] = Some(Stack::new(stick, 5));
        // three asked, two made: then the head's cell is empty and the grid holds no pick
        let (made, used, _) = make(&mut s, r, 3);
        assert_eq!((made, used.len()), (2, 4));
        assert_eq!((items::count(&s, pick), s[CRAFT_AT + 1], s[CRAFT_AT + 4]), (2, None, Some(Stack::new(stick, 3))));
        assert!(items::ape_fits(&s));
        let before = s.clone();
        assert_eq!(make(&mut s, r, 1).0, 0);
        assert_eq!(s, before, "no head: nothing changes");
        // no room for the output: nothing changes
        let mut full = items::ape();
        while items::give(&mut full, Stack::new(id("flint"), 16)) == 0 {}
        full[CRAFT_AT] = Some(Stack::new(head, 1));
        full[CRAFT_AT + 3] = Some(Stack::new(stick, 1));
        let before = full.clone();
        assert_eq!(make(&mut full, r, 1), (0, vec![], vec![]));
        assert_eq!(full, before, "no room: nothing changes");
    }

    /// A tank drawn from (its payload the grams taken) is no full tank: a grid takes only untouched ones, else a
    /// nearly empty oxygen tank would make full propellant.
    #[test]
    fn a_drawn_tank_makes_nothing() {
        let r = RECIPES.named("rocket propellant").unwrap();
        let (h, o) = (id("hydrogen tank"), id("oxygen tank"));
        let mut s = items::ape();
        s[CRAFT_AT] = Some(Stack::new(h, 1));
        s[CRAFT_AT + 1] = Some(Stack { payload: 700_000, ..Stack::new(o, 1) });
        let before = s.clone();
        assert_eq!(make(&mut s, r, 1).0, 0, "drawn: refused");
        assert_eq!(s, before);
        s[CRAFT_AT + 1] = Some(Stack::new(o, 1));
        assert_eq!(make(&mut s, r, 1).0, 1, "full: made");
    }

    /// ADR 0213: the saw over a log, either column, cuts four planks a make and stays in its cell, worn a use; its
    /// last cut leaves its stick there, counted as left, and the saw as taken.
    #[test]
    fn the_saw_stays_in_its_cell_and_wears_a_use_a_cut() {
        let r = RECIPES.named("planks").unwrap();
        let (saw, log, planks, stick) = (id("copper saw"), id("oak log"), id("planks"), id("stick"));
        let uses = ITEMS.get(saw).unwrap().tool.as_ref().unwrap().uses as u64;
        for col in [0, 1] {
            let mut s = items::ape();
            s[CRAFT_AT + col] = Some(Stack::new(saw, 1));
            s[CRAFT_AT + 3 + col] = Some(Stack::new(log, 5));
            let (made, used, left) = make(&mut s, r, 2);
            assert_eq!((made, used, left), (2, vec![log, log], vec![]), "column {col}");
            assert_eq!(items::count(&s, planks), 8);
            assert_eq!(s[CRAFT_AT + col].map(|st| (st.item, st.payload)), Some((saw, 2)), "kept, worn twice");
            // one cut left: the saw goes, its stick stays where it lay
            s[CRAFT_AT + col].as_mut().unwrap().payload = uses - 1;
            assert_eq!(make(&mut s, r, 1), (1, vec![saw, log], vec![stick]));
            assert_eq!(s[CRAFT_AT + col], Some(Stack::new(stick, 1)));
        }
        // a kept letter must be one of the key's
        let bad = "[[recipe]]\nname='x'\ngrid=['L']\nkey={L='log'}\nkeep='Q'\nout=['stick', 1]\n";
        assert!(Recipes::parse(bad, &ITEMS).err().is_some_and(|e| e.contains("keep")));
        // and its items tools: a kept log would never be used up
        assert!(Recipes::parse(&bad.replace("keep='Q'", "keep='L'"), &ITEMS).err().is_some_and(|e| e.contains("keep")));
    }

    /// ADR 0213: the workbench is two flint over two logs, by hand; four logs make nothing now.
    #[test]
    fn the_workbench_is_two_flint_and_two_logs() {
        let g = |cells: [&str; 9]| -> Vec<Slot> {
            let mut s = items::ape();
            for (k, c) in cells.iter().enumerate() {
                s[CRAFT_AT + k] = (!c.is_empty()).then(|| Stack::new(id(c), 1));
            }
            s
        };
        let bench = g(["flint", "flint", "", "pine log", "log", "", "", "", ""]);
        assert_eq!(RECIPES.matched(&bench, false).map(|r| r.out), Some((id("workbench"), 1)));
        assert!(RECIPES.matched(&g(["log", "log", "", "log", "log", "", "", "", ""]), true).is_none());
        // the hand axe is gone (ADR 0331): a flint over a loose stone makes nothing
        assert!(RECIPES.matched(&g(["flint", "", "", "loose stone", "", "", "", "", ""]), false).is_none());
    }

    /// The developer, 2026-12-01: an ingot is nine nuggets, both ways: nine fill the workbench's grid, one ingot
    /// splits by hand.
    #[test]
    fn nine_copper_nuggets_make_an_ingot_and_an_ingot_nine_nuggets() {
        let mut s = items::ape();
        for k in 0..CRAFT {
            s[CRAFT_AT + k] = Some(Stack::new(id("copper nugget"), 1));
        }
        assert_eq!(RECIPES.matched(&s, true).map(|r| r.out), Some((id("copper ingot"), 1)));
        assert!(RECIPES.matched(&s, false).is_none(), "nine cells want the bench");
        let mut s = items::ape();
        s[CRAFT_AT] = Some(Stack::new(id("copper ingot"), 1));
        assert_eq!(RECIPES.matched(&s, false).map(|r| r.out), Some((id("copper nugget"), 9)));
    }

    /// IUPAC 2021 standard atomic weights, kg/kmol.
    fn atomic(e: &str) -> f64 {
        match e {
            "H" => 1.008,
            "O" => 15.999,
            "Fe" => 55.845,
            "Ti" => 47.867,
            "Si" => 28.085,
            "C" => 12.011,
            _ => panic!("no weight for {e}"),
        }
    }

    /// Sums (item, n) of known matter into its elements.
    fn sum(parts: &[(u16, u16)]) -> BTreeMap<String, f64> {
        let mut out: BTreeMap<String, f64> = BTreeMap::new();
        for &(i, n) in parts {
            for (e, m) in &RECIPES.chem[&i] {
                *out.entry(e.clone()).or_default() += m * n as f64;
            }
        }
        out
    }

    fn same(a: &BTreeMap<String, f64>, b: &BTreeMap<String, f64>) -> bool {
        a.len() == b.len() && a.iter().all(|(e, m)| b.get(e).is_some_and(|x| (x - m).abs() < 1e-9 * m.abs().max(1.0)))
    }

    /// Glass (ADR 0399) is sand and limestone in a bloomery and in no cooler fire; a telescope takes a lens of it, and a
    /// solar panel silicon, so glass alone makes no electricity.
    /// A survival dig of rock leaves its rubble (ADR 0093), never the block: a recipe that takes only the block cannot be made.
    #[test]
    fn no_recipe_needs_a_rock_that_digging_breaks() {
        let made = |i: u16| RECIPES.rows.iter().any(|r| r.out.0 == i) || RECIPES.works.iter().any(|w| w.out.0 == i);
        // (a diving craft catches diamonds whole, `deep::Gift`)
        let rows = crate::bodies::of(crate::world::GENERATION);
        let caught = |i: u16| rows.iter().filter_map(|r| r.deep.as_ref()).any(|d| d.layer.iter().filter_map(|l| l.gives.as_ref()).chain(d.bed.iter().filter_map(|b| b.gives.as_ref())).any(|g| ITEMS.named(&g.item) == Some(i)));
        let had = |i: u16| made(i) || caught(i) || crate::edit::dug(i, true) == crate::blocks::AIR;
        let stuck: Vec<&str> = RECIPES.rows.iter().filter(|r| r.cells.iter().flatten().any(|c| !c.iter().any(|&i| had(i)))).map(|r| r.name.as_str()).collect();
        assert!(stuck.is_empty(), "{stuck:?}");
    }

    /// Plain stone lies under 4.6 % of a baked planet's land, 1.6 km from the spawn of seed 1337: what is built of rock takes
    /// the rubble of whatever the land there is made of.
    #[test]
    fn what_takes_stone_rubble_takes_every_bedrocks() {
        use crate::blocks::BLOCKS;
        let stone = BLOCKS.id("stone rubble");
        let beds: std::collections::BTreeSet<u16> = crate::rock::ROCKS.provinces.iter().flat_map(|p| p.layers.iter().map(|l| l.0)).filter_map(|b| BLOCKS.get(b)?.rubble).collect();
        let cells: Vec<_> = RECIPES.rows.iter().flat_map(|r| r.cells.iter().flatten().map(move |c| (&r.name, c))).filter(|(_, c)| c.contains(&stone)).collect();
        assert!(!beds.is_empty() && !cells.is_empty());
        for (r, c) in cells {
            let refused: Vec<&str> = beds.iter().filter(|b| !c.contains(b)).map(|&b| BLOCKS.get(b).unwrap().name.as_str()).collect();
            assert!(refused.is_empty(), "{r} refuses {refused:?}");
        }
    }

    #[test]
    fn glass_is_melted_in_the_bloomery() {
        let id = |n: &str| ITEMS.named(n).unwrap();
        let w = RECIPES.works.iter().find(|w| w.out.0 == id("glass")).expect("a work makes glass");
        assert_eq!((w.input, w.with, w.out), ((id("sand"), 4), Some((id("limestone rubble"), 1)), (id("glass"), 3)));
        // (its lime is lime whatever it lay in: marble is baked limestone, and shells are what limestone was)
        for lime in ["marble rubble", "shells"] {
            let v = RECIPES.works.iter().find(|v| v.with.is_some_and(|x| x.0 == id(lime))).unwrap_or_else(|| panic!("{lime} makes glass"));
            // (a handful of shells is little lime: less glass)
            assert_eq!((v.input, v.out, v.heat, v.secs), (w.input, (w.out.0, if lime == "shells" { 2 } else { 3 }), w.heat, w.secs), "{lime}");
        }
        let top = |n: &str| RECIPES.furnaces.iter().find(|f| f.block == id(n)).unwrap().top;
        assert!(w.heat <= top("bloomery") && w.heat > top("campfire") && w.machine.is_none());
        let takes = |out: &str, what: &str| RECIPES.rows.iter().find(|r| r.out.0 == id(out)).unwrap().cells.iter().flatten().any(|c| c.contains(&id(what)));
        assert!(takes("telescope", "glass") && takes("solar panel", "silicon"));
    }

    /// Luna's water, air and suit: every furnace work and grid recipe whose items all say what they are (`chem`)
    /// keeps each element and each tank: its inputs are its output and what its input slot is left holding.
    #[test]
    fn every_work_of_known_matter_keeps_each_element() {
        let known = |i: &u16| RECIPES.chem.contains_key(i);
        let mut n = 0;
        for w in &RECIPES.works {
            let ins: Vec<(u16, u16)> = w.inputs().collect();
            let outs: Vec<(u16, u16)> = w.outputs().chain(w.leaves.map(|l| (l, 1))).collect();
            if ins.iter().chain(&outs).all(|p| known(&p.0)) {
                // (and what it takes from the air, less what it gives back)
                let mut had = sum(&ins);
                for (g, kmol) in &w.air {
                    for (e, m) in elements(&format!("1 {g}")).unwrap() {
                        *had.entry(e).or_default() += m * kmol;
                    }
                }
                had.retain(|_, m| *m != 0.0);
                assert!(same(&had, &sum(&outs)), "work '{}': {had:?} in, {:?} out", w.name, sum(&outs));
                n += 1;
            }
        }
        for r in &RECIPES.rows {
            let ins: Vec<(u16, u16)> = r.cells.iter().flatten().map(|c| (c[0], 1)).collect();
            if ins.iter().all(|p| known(&p.0)) && known(&r.out.0) {
                assert!(same(&sum(&ins), &sum(&[r.out])), "recipe '{}'", r.name);
                n += 1;
            }
        }
        // the ice melted, the water split, the ilmenite reduced, the dust electrolysed, the propellant strapped
        assert!(n >= 5, "{n} works of known matter");
    }

    /// Mars's reactor: its works draw carbon dioxide, so they run in her air (thin as it is) and in neither Terra's nor none;
    /// a work of no air runs anywhere. Air is only a machine's, and only a gas a body's air can hold.
    #[test]
    fn the_reactor_breathes_carbon_dioxide_alone() {
        let mix = |n: &str| crate::bodies::BODIES.iter().find(|r| r.name == n).unwrap().gases.map(|g| g.mix);
        let works: Vec<&Work> = RECIPES.works.iter().filter(|w| w.air.iter().any(|a| a.0 == "CO2")).collect();
        assert!(works.len() >= 2);
        for w in works {
            assert_eq!(["Mars", "Terra", "Luna"].map(|b| w.breathes(mix(b))), [true, false, false], "{}", w.name);
        }
        assert!(RECIPES.works.iter().find(|w| w.name == "water electrolysis").unwrap().breathes(None));
        let melt = |rest: &str| format!("[[melt]]\nname = 'x'\nin = ['empty tank', 1]\nout = ['silicon', 1]\nheat = 100\nseconds = 1\n{rest}");
        assert!(Recipes::parse(&melt("air = { CO2 = 1.0 }\n"), &ITEMS).err().is_some_and(|e| e.contains("air")), "no machine");
        let f = "machine = 'sabatier reactor'\n[[furnace]]\nblock = 'sabatier reactor'\ntop = 1000\nrise = 1\nfall = 1\npowered = true\n";
        assert!(Recipes::parse(&melt(&format!("air = {{ CO2 = 1.0 }}\n{f}")), &ITEMS).is_ok());
        assert!(Recipes::parse(&melt(&format!("air = {{ CH4 = 1.0 }}\n{f}")), &ITEMS).is_err(), "no air holds methane");
    }

    /// The tanks' and the products' rows weigh what they hold (their `chem` at the atomic weights) and their tank's.
    #[test]
    fn what_the_tanks_hold_is_what_they_weigh() {
        let tank = mass(id("empty tank"));
        assert!(tank > 0.0);
        for (i, els) in &RECIPES.chem {
            let Some(d) = ITEMS.get(*i).filter(|d| d.mass > 0.0) else { continue };
            let kg: f64 = els.iter().map(|(e, m)| if e == "tank" { m * tank } else { m * atomic(e) }).sum();
            assert!((kg - d.mass).abs() < 0.01, "{}: {} kg in its row, {kg} by what it holds", d.name, d.mass);
        }
        // the oxygen a tank gives a suit is all it holds
        let (empty, o2) = ITEMS.get(id("oxygen tank")).unwrap().breathes.unwrap();
        assert!(empty == id("empty tank") && (o2 - RECIPES.chem[&id("oxygen tank")]["O"] * atomic("O")).abs() < 0.01);
    }

    /// Water for oxygen is a full bucket's as well as ice's (the nearest ice may be 5 km off; the developer, 2026-12-25): the bucket comes back empty.
    #[test]
    fn a_bucket_of_water_fills_a_tank() {
        let id = |n: &str| ITEMS.named(n).unwrap();
        let w = RECIPES.works.iter().find(|w| w.out.0 == id("water tank") && w.input.0 == id("water bucket")).expect("a way");
        assert_eq!((w.input.1, w.with.as_ref().map(|x| (x.0, x.1)), w.leaves), (1, Some((id("empty tank"), 1)), Some(id("bucket"))));
        assert!(w.machine.is_none() && w.heat <= 100.0, "any fire does it");
    }

    /// Energies are real: water split takes at least its Gibbs energy (237.13 kJ/mol, NIST) and at most twice its
    /// enthalpy (285.83); the reduction at least 46.2 kJ/mol; oxygen from molten dust costs more than from ice.
    #[test]
    fn the_works_take_their_real_energies() {
        let w = |n: &str| RECIPES.works.iter().find(|w| w.name == n).unwrap_or_else(|| panic!("no work {n}"));
        let kmol_water = RECIPES.chem[&id("water tank")]["O"];
        let split = w("water electrolysis").energy;
        assert!(split >= 237.13e6 * kmol_water &&split <= 2.0 * 285.83e6 * kmol_water, "{split} J");
        let ilm = RECIPES.chem[&id("ilmenite rubble")]["Fe"] * 8.0;
        assert!(w("ilmenite reduction").energy >= 46.2e6 * ilm);
        let o2 = |k: &str| RECIPES.chem[&id(k)]["O"] * atomic("O");
        let from_ice = (w("water from ice").energy + split) / o2("oxygen tank");
        let from_dust = w("molten regolith electrolysis").energy / o2("oxygen tank");
        assert!(from_dust > from_ice && from_ice > 15e6, "{from_ice} J/kg from ice, {from_dust} J/kg from dust");
        // the electrolyser's works run in it alone, every work of this feature books its energy
        for n in ["water electrolysis", "molten regolith electrolysis"] {
            assert_eq!(w(n).machine, Some(crate::blocks::BLOCKS.id("electrolyser")), "{n}");
        }
        assert!(RECIPES.works.iter().filter(|w| w.energy > 0.0).count() >= 4);
    }

    /// A container leaves its own empty one; the tanks' works are the only named exceptions (`TANK_LEAVES`), so a
    /// melt of a water tank cannot hand back an oxygen tank it never was.
    #[test]
    fn a_container_leaves_its_own_empty_one_but_for_the_tanks() {
        assert!(RECIPES.works.iter().filter(|w| w.leaves.is_some()).count() >= 3, "the tanks' works load");
        let melt = |input: &str, leaves: &str| format!("[[melt]]\nname = 'x'\nin = ['{input}', 1]\nout = ['silicon', 1]\nheat = 100\nseconds = 1\nleaves = '{leaves}'\n");
        assert!(Recipes::parse(&melt("water tank", "hydrogen tank"), &ITEMS).is_ok(), "named");
        for (i, l) in [("water tank", "oxygen tank"), ("hydrogen tank", "empty tank"), ("empty tank", "water tank")] {
            assert!(Recipes::parse(&melt(i, l), &ITEMS).err().is_some_and(|e| e.contains("leaves")), "{i} leaving {l}");
        }
    }

    /// `elements` reads formulas and containers, and refuses what is not one.
    #[test]
    fn a_formula_reads_into_its_elements() {
        let e = elements("6.25 FeTiO3 + 1 tank").unwrap();
        assert_eq!(e.iter().map(|(k, v)| (k.as_str(), *v)).collect::<Vec<_>>(), [("Fe", 6.25), ("O", 18.75), ("Ti", 6.25), ("tank", 1.0)]);
        assert!(elements("H2O").is_err() && elements("2 h2O").is_err() && elements("x H2").is_err());
    }

    /// The developer's recipe calls of 2026-12-09: iron and steel are forged under a hammer that stays; steel's
    /// carbon is its fuel's; a log chars to one charcoal; the firebox has no gears; shafts are sawn from planks; a bedroll of fibre
    /// is the first place to sleep.
    #[test]
    fn iron_is_forged_steel_takes_carbon_and_a_bedroll_comes_first() {
        let hammers = [id("copper hammer"), id("bronze hammer"), id("iron hammer"), id("steel hammer")];
        for m in ["iron", "steel"] {
            for t in ["pick", "axe", "shovel", "knife", "hammer", "hoe"] {
                let r = RECIPES.named(&format!("{m} {t}")).unwrap();
                // (any hammer but the one made)
                let k = r.cells.iter().position(|c| c.as_ref().is_some_and(|any| hammers.iter().filter(|h| **h != r.out.0).all(|h| any.contains(h)))).unwrap_or_else(|| panic!("{m} {t}: no hammer"));
                assert!(r.kept[k], "{m} {t}: the hammer stays");
            }
        }
        // steel's carbon is its fuel's: coke alone burns hot enough, blown, to make it (ADR 0475), and coke is baked in a bloomery, in no campfire
        let steel = RECIPES.works.iter().find(|w| w.name == "steel").unwrap();
        let blast = RECIPES.furnaces.iter().find_map(|f| f.blast).unwrap().1;
        let hot: Vec<&str> = RECIPES.fuels.iter().filter(|f| f.heat + blast >= steel.heat).map(|f| ITEMS.name(f.item)).collect();
        assert_eq!(hot, ["coke"]);
        let (coke, top) = (RECIPES.works.iter().find(|w| w.name == "coke").unwrap(), |n: &str| RECIPES.furnace(id(n)).unwrap().top);
        assert!(top("campfire") < coke.heat && coke.heat <= top("bloomery") && !coke.crucible);
        assert!(RECIPES.fuel(id("coke")).unwrap().energy < RECIPES.fuel(id("coal lump")).unwrap().energy, "no coke gives more heat than its coal");
        for w in RECIPES.works.iter().filter(|w| w.name.starts_with("charcoal from")) {
            assert_eq!(w.out, (id("charcoal"), 1), "{}: a log chars to one", w.name);
        }
        let firebox = RECIPES.named("steel boiler interface").unwrap();
        assert!(!firebox.cells.iter().flatten().any(|c| c.contains(&id("bronze cog"))), "no gears in a boiler");
        let shaft = RECIPES.named("wooden shaft").unwrap();
        assert!(shaft.cells.iter().flatten().all(|c| c == &[id("planks")]), "shafts are sawn wood");
        let roll = RECIPES.making(id("fibre bedroll")).expect("a bedroll recipe");
        assert!(roll.cells.iter().flatten().all(|c| c == &[id("plant fibre")]), "fibre only");
        assert!(roll.bench() && roll.cells.iter().flatten().count() == 6 && roll.out == (id("fibre bedroll"), 1), "six fibre at the bench");
        let d = crate::blocks::BLOCKS.get(crate::blocks::BLOCKS.id("fibre bedroll")).unwrap();
        assert!(d.lie && d.seat, "lain on, it is a sleeping place");
    }

    /// Rubber (the developer, 2026-12-09: "let's add rubber trees"): the rain forest grows rubber trees; a knife struck
    /// on a standing rubber log taps latex (the server's), latex cures to rubber in a fire, and copper cable is wire in rubber. The rubber log
    /// is a log as the others are: a bench, planks, charcoal and fuel.
    #[test]
    fn rubber_trees_give_latex_that_cures_to_the_cables_rubber() {
        let rows = &*crate::biomes::ROWS;
        let tree = rows.plants.iter().position(|p| p.name == "rubber tree").expect("a rubber tree row");
        let rain = rows.biomes.iter().find(|b| b.name == "rain forest").unwrap();
        assert!(rain.plants.iter().any(|(p, share)| *p == tree && *share > 0.0), "grows in the rain forest");
        let log = id("rubber log");
        // (latex is tapped from the standing tree, the server's strike: no recipe)
        assert!(RECIPES.making(id("latex")).is_none());
        let cure = RECIPES.works.iter().find(|w| w.out.0 == id("rubber")).expect("rubber from latex");
        assert_eq!(cure.input.0, id("latex"));
        let cable = RECIPES.named("copper cable").unwrap();
        assert!(cable.cells.iter().flatten().any(|c| c == &[id("rubber")]), "insulated");
        assert!(RECIPES.named("workbench").unwrap().cells.iter().flatten().any(|c| c.contains(&log)), "a log for the bench");
        assert!(RECIPES.named("planks").unwrap().cells.iter().flatten().any(|c| c.contains(&log)), "sawn to planks");
        assert!(RECIPES.fuel(log).is_some() && RECIPES.works.iter().any(|w| w.input.0 == log && w.out.0 == id("charcoal")), "burns and chars");
    }

    /// [draft] The machine works (the developer, 2026-12-23): its gears and boards no hand can make, only an assembler, its units come out of
    /// it alone, and every bigger machine up to the rocket works needs one, so an early factory is several machines joined.
    #[test]
    fn bigger_machines_need_units_no_hand_makes() {
        for n in ["reduction gear", "control board"] {
            let r = RECIPES.named(n).unwrap();
            let mut slots = items::ape();
            for (k, c) in r.cells.iter().enumerate() {
                slots[CRAFT_AT + k] = c.as_ref().map(|any| Stack::new(any[0], 1));
            }
            assert!(r.fits(&grid(&slots)) && RECIPES.matched(&slots, true).is_none(), "{n}: laid right, and no hand makes it");
            assert!(RECIPES.assembly.contains_key(n), "{n}: an assembler does");
        }
        let works = Some(crate::blocks::BLOCKS.id("machine works"));
        for n in ["drive unit", "control unit"] {
            assert!(RECIPES.works.iter().filter(|w| w.outputs().any(|o| o.0 == id(n))).all(|w| w.machine == works) && RECIPES.making(id(n)).is_none(), "{n}: in the machine works alone");
        }
        let takes = |r: &str, n: &str| RECIPES.named(r).unwrap().cells.iter().flatten().any(|c| c.contains(&id(n)));
        for (r, n) in [("crystal puller", "drive unit"), ("chip fab", "control unit"), ("hydraulic press", "drive unit"), ("extruder", "drive unit"), ("machining centre", "drive unit"), ("industrial assembler", "drive unit"), ("cryocooler", "drive unit"), ("ball mill", "drive unit"), ("quarry", "drive unit"), ("autoclave", "control unit"), ("induction furnace interface", "control unit")] {
            assert!(takes(r, n), "the {r} needs a {n}");
        }
    }

    /// [draft] Steps 4 and 7 of the Electric age: the arc welder, the lathe and the mill make welded plate and the precision parts, the
    /// crystal puller and the steel shaft are built of them, and aluminium is split only in the aluminium smelter (a multiblock, ADR 0506),
    /// which draws more than one bus bar carries, never in the electrolyser.
    #[test]
    fn the_machine_shop_welder_and_smelter_make_their_parts() {
        use crate::power::{Kind, MACHINES};
        let block = |n: &str| crate::blocks::BLOCKS.id(n);
        let made_in = |out: &str, machine: &str| RECIPES.works.iter().any(|w| w.outputs().any(|o| o.0 == id(out)) && w.machine == Some(block(machine)));
        for (out, machine) in [("ball bearing", "lathe"), ("true shaft", "lathe"), ("cut gear", "milling machine"), ("welded plate", "arc welder"), ("aluminium ingot", "aluminium smelter")] {
            assert!(made_in(out, machine), "{out} in the {machine}");
        }
        assert!(!RECIPES.works.iter().any(|w| w.machine == Some(block("electrolyser")) && w.out.0 == id("aluminium ingot")), "the electrolyser splits no alumina");
        let takes = |r: &str, n: &str| RECIPES.named(r).unwrap().cells.iter().flatten().any(|c| c.contains(&id(n)));
        for n in ["ball bearing", "drive unit", "cut gear"] {
            assert!(takes("crystal puller", n), "the crystal puller needs {n}");
        }
        assert!(takes("steel shaft", "ball bearing") && takes("steel shaft", "true shaft"));
        assert!(takes("welded boiler casing", "welded plate") && takes("welded pressure tank", "welded plate"), "welded steel is the welder's");
        let watts = |n: &str| match MACHINES.of(block(n)).map(|m| m.kind) {
            Some(Kind::Use { watts, .. }) => watts,
            k => panic!("{n}: {k:?}"),
        };
        let bus = match MACHINES.of(block("bus bar")).unwrap().kind {
            Kind::Wire { carries, .. } => carries,
            _ => unreachable!(),
        };
        assert!(watts("aluminium smelter") > bus && RECIPES.furnace(block("aluminium smelter")).is_some_and(|f| f.powered));
        for n in ["arc welder", "lathe", "milling machine"] {
            assert!(watts(n) > 0.0 && RECIPES.furnace(block(n)).is_some_and(|f| f.driven), "{n}");
        }
    }
    /// [draft] Oil's products: the refinery column splits crude into naphtha, diesel and residue (the bucket back), the
    /// residue into lubricant and bitumen, both while heated by wire; naphtha and diesel burn stronger than coal;
    /// naphtha cracks into plastic, which insulates cable and packages chips.
    #[test]
    fn oils_products_have_their_uses() {
        let block = |n: &str| crate::blocks::BLOCKS.id(n);
        let work = |n: &str| RECIPES.works.iter().find(|w| w.name == n).unwrap_or_else(|| panic!("no work {n}"));
        let outs = |w: &Work| w.outputs().collect::<Vec<_>>();
        let crude = work("distil crude");
        assert_eq!((crude.input, crude.leaves, crude.machine), ((id("crude oil bucket"), 1), Some(id("bucket")), Some(block("refinery column"))));
        assert_eq!(outs(crude), [(id("naphtha"), 1), (id("diesel"), 1), (id("heavy residue"), 1)]);
        let residue = work("distil residue");
        assert_eq!((residue.input.0, residue.machine, outs(residue)), (id("heavy residue"), Some(block("refinery column")), vec![(id("lubricant"), 1), (id("bitumen"), 1)]));
        let col = RECIPES.furnace(block("refinery column")).unwrap();
        assert!(col.powered && col.top >= residue.heat && residue.heat > crude.heat, "{col:?}");
        let coal = RECIPES.fuel(id("coal lump")).unwrap().energy;
        for f in ["naphtha", "diesel"] {
            assert!(RECIPES.fuel(id(f)).is_some_and(|f| f.energy > 3.0 * coal), "{f} burns strong");
        }
        let plastic = work("plastic from naphtha");
        // (the review: oil is the bulk route to plastic, more a can than Bakelite gives a plank)
        let bakelite = work("plastic");
        assert_eq!((plastic.with.map(|w| w.0), plastic.out), (Some(id("naphtha")), (id("plastic"), 4)));
        assert!(plastic.out.1 >= bakelite.out.1, "{plastic:?} against {bakelite:?}");
        let takes = |r: &str, n: &str| RECIPES.named(r).unwrap().cells.iter().flatten().any(|c| c.contains(&id(n)));
        assert!(takes("copper cable in plastic", "plastic") && RECIPES.named("copper cable in plastic").unwrap().out == (id("copper cable"), 3));
        for chips in ["make chips", "make chips with aluminium"] {
            assert!(work(chips).inputs().any(|i| i.0 == id("plastic")), "{chips} packages them in plastic");
        }
        let (lube, charcoal) = (work("turn ball bearings with lubricant"), work("turn ball bearings"));
        assert!(lube.with == Some((id("lubricant"), 1)) && lube.out.1 > charcoal.out.1);
        assert!(takes("asphalt", "bitumen") && RECIPES.named("asphalt").unwrap().out.0 == id("asphalt"));
    }

    /// [draft] Cryolite (developer, 2026-12-18): the aluminium smelter takes a cryolite bath made of what the world's
    /// minerals give (`data/minerals.toml`), or water in a bucket; the bath goes at an eighth of the alumina's rate.
    #[test]
    fn the_smelters_cryolite_is_made_from_world_minerals() {
        use crate::blocks::BLOCKS;
        use std::collections::BTreeSet;
        let dug = |b: u16| {
            let d = BLOCKS.get(b).unwrap();
            d.yields.as_ref().and_then(|y| ITEMS.named(&y.0)).or(d.rubble).or(d.drops).unwrap_or(b)
        };
        let ground: BTreeSet<u16> = crate::ore::MINERALS.kinds.iter().map(|k| dug(k.block)).chain([id("water bucket")]).collect();
        fn made(i: u16, ground: &BTreeSet<u16>, path: &mut Vec<u16>) -> bool {
            if ground.contains(&i) {
                return true;
            }
            if path.contains(&i) {
                return false;
            }
            path.push(i);
            let ok = RECIPES.works.iter().filter(|w| w.outputs().any(|o| o.0 == i)).any(|w| w.inputs().all(|x| made(x.0, ground, path)))
                || RECIPES.rows.iter().filter(|r| r.out.0 == i).any(|r| r.cells.iter().flatten().all(|c| c.iter().any(|x| made(*x, ground, path))));
            path.pop();
            ok
        }
        let al = RECIPES.works.iter().find(|w| w.name == "aluminium").expect("the smelter's work");
        assert_eq!(al.more.first().map(|t| t.0), Some(id("cryolite")), "the smelter takes cryolite");
        assert!(al.more[0].1 * 8 <= al.input.1, "the bath goes slowly: {:?} for {:?}", al.more, al.input);
        for (i, _) in al.inputs() {
            assert!(made(i, &ground, &mut Vec::new()), "{} is not made from the world's minerals", ITEMS.name(i));
        }
    }

    /// The rocket's parts ([draft]): every item of the chain can be made from what the ground gives, step by step, so no part waits on
    /// one that nothing makes; and an engine core stands on more than a thousand parts, more than any first machine.
    #[test]
    fn a_rocket_engine_stands_on_hundreds_of_parts() {
        // what one of `i` takes, everything made on the way counted (each by the first way there is of making it; `seen` stops a ring)
        fn takes(i: u16, seen: &mut Vec<u16>) -> f64 {
            if seen.contains(&i) {
                return 1.0;
            }
            seen.push(i);
            let grid = RECIPES.rows.iter().find(|r| r.out.0 == i).map(|r| (r.cells.iter().zip(&r.kept).filter(|(_, k)| !**k).filter_map(|(c, _)| Some((c.as_ref()?[0], 1))).collect::<Vec<_>>(), r.out.1));
            let made = grid.or(RECIPES.works.iter().find(|w| w.out.0 == i).map(|w| (w.inputs().collect(), w.out.1)));
            let n = made.map_or(0.0, |(ins, out)| ins.into_iter().map(|(k, n)| takes(k, seen) * n as f64).sum::<f64>() / out as f64);
            seen.pop();
            1.0 + n
        }
        let of = |n: &str| takes(id(n), &mut Vec::new());
        for n in ["engine core", "tank section", "guidance unit", "life support unit", "landing strut", "heat shield panel", "hull panel", "propellant canister"] {
            assert!(RECIPES.making(id(n)).is_some() || RECIPES.work_making(id(n)).is_some(), "{n}: nothing makes it");
        }
        let (engine, press) = (of("engine core"), of("hydraulic press"));
        // (a first press took under a quarter until 2026-12-23: its drive unit is to want a mining drill on a belt, the developer's call)
        assert!(engine > 1000.0 && press < engine, "an engine core {engine}, a first press {press}");
    }

    /// A machine that starts a work on part of another's inputs would eat what a belt brings for the other: of the rocket parts' machines no
    /// work's inputs are all among another's.
    #[test]
    fn no_batch_starts_on_part_of_anothers_inputs() {
        for m in ["hydraulic press", "extruder", "machining centre", "autoclave", "cryocooler", "ball mill", "flotation cell", "induction furnace", "rocket works", "arc furnace", "arc welder"] {
            let works: Vec<&Work> = RECIPES.works.iter().filter(|w| w.machine == Some(id(m))).collect();
            assert!(!works.is_empty(), "{m} works nothing");
            for a in &works {
                for b in works.iter().filter(|b| b.name != a.name) {
                    assert!(!a.inputs().all(|p| b.inputs().any(|q| q.0 == p.0)), "{m}: '{}' starts on what '{}' waits for", a.name, b.name);
                }
            }
        }
    }

    /// Mercury's works ([draft]): her metals are won only in a solar furnace there. At home its mirrors make under 1000 C, enough for copper
    /// and not for iron, and no other fire gets to 1650 C; the magnet needs no Mercury.
    #[test]
    fn only_mercurys_sun_makes_samarium() {
        let id = |n: &str| ITEMS.named(n).unwrap();
        let f = RECIPES.furnace(id("solar furnace")).unwrap();
        let reaches = |flux: f64| crate::furnace::AIR_C + (f.top - crate::furnace::AIR_C) * f.sun_share(flux);
        let (home, near) = (reaches(crate::world::S0), reaches(crate::world::S0 / 0.387f64.powi(2)));
        eprintln!("the solar furnace: {home:.0} C at home, {near:.0} C at Mercury");
        assert!((940.0..1000.0).contains(&home) && (1700.0..=1720.0).contains(&near) && reaches(0.0) == crate::furnace::AIR_C);
        let ore = RECIPES.works.iter().find(|w| w.name == "samarium and cobalt from oldhamite").unwrap();
        assert!(ore.heat < near && ore.machine.is_none());
        let hot: Vec<u16> = RECIPES.furnaces.iter().filter(|o| !RECIPES.machine(o.block)).filter(|o| {
            let coke = RECIPES.fuels.iter().map(|u| u.heat).fold(0.0, f32::max) + o.blast.map_or(0.0, |b| b.1);
            (if o.powered { o.top } else { o.top.min(coke) }) >= ore.heat
        }).map(|o| o.block).collect();
        assert_eq!(hot, [f.block], "no other furnace");
        let magnet = RECIPES.works.iter().find(|w| w.out.0 == id("samarium-cobalt magnet")).unwrap();
        assert!(magnet.heat <= RECIPES.furnace(id("bloomery")).unwrap().top);
    }
}
