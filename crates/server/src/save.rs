//! Saves (ADR 0016): only what differs from the seed. That is every edited cell plus every named player's
//! position, mode and inventory; the rest is generated again from the seed. Written whole to a temporary file
//! and renamed over the old save, so a crash mid-write keeps the old save.
use engine::blocks::BLOCKS;
use engine::items::{self, Slot, ITEMS, ITEM_BASE};
use engine::liquid::ColWater;
use engine::vitals::Vitals;
use engine::world::Block;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// 2 added water (ADR 0020), 3 the world's time (ADR 0022), 4 is the world of 1 m blocks (ADR 0033), 5 keeps
/// every player's health and hunger (ADR 0040), 6 was two things on two branches, 7 is both: the shared
/// coordinates of ADR 0041 (Luna's grid and the inertial frame moved out; `Server::from_save` moves the players
/// of a save older than 6) and the name of the baked map it was played on (ADR 0043). A 6 without a map has
/// the coordinates; a 6 that names a map is from before them, and is read as a 5 so its players are moved. A
/// save of versions 1 to 3 holds a world of 0.5 m blocks, whose cells mean other places now: it is refused.
/// One of version 4 loads, its players at full health and hunger; one from before the bake keeps its noise
/// land. A save keeps the version it was read as until it is written again. 8 keeps the live air grid (W3);
/// an older one on a map with a climate starts its air from the map's. A save on a map of version 1 or 2 needs
/// that map's file in `saves/bakes/`: since map version 3 a bake makes another climate (ADR 0060). 9 keeps the
/// river reaches' open water too (W5, ADR 0059); an 8 or older loads with none. 10 is the 192 m crust (ADR
/// 0063): the same layers, some 140 more under them, so a save of 9 or older moves its cells and water up by
/// its bodies' `deep_layers` on reading (9 lies on disk as 10 does).
/// 11 names Luna's baked map (W6, ADR 0070); a 10 or older keeps Luna on its hills, so edits there stay on the
/// ground they were made on. 12 keeps the rain each river reach holds and an air job back but not shown yet
/// (W5, ADR 0059), so a loaded server hands that job's runoff to the reaches on the same tick; an 11 or older
/// loads with none. 13 keeps slots in place of counts (ADR 0074): each player's stacks, the items' names (an
/// item's id is given at load, so a save maps its ids by name) and the piles on the ground; a 12 or older loads
/// its counts into slots in block id order, and what does not fit lies at the player's feet (`Server::from_save`).
/// 14 keeps the pick-ups taken (ADR 0082); a 13 loads with none taken. 15 keeps the furnaces (ADR 0141:
/// each one's slots, heat, fire, work and choice); a 14 loads with none. 16 gives a furnace its second input
/// (ADR 0142: five slots); a 15 is read as a 16 is, its furnaces' fifth slot empty. 17 keeps each player's thirst
/// (ADR 0145); a 16 or older loads its players with thirst full. 18 keeps each player's death mark and sleeping place
/// (draft death's cost, `Marks`); a 17 or older loads its players with neither. 19 keeps each player's journal
/// (ADR 0150): the entries it has done, by name (the ticks, ADR 0405; written empty from ADR 0302 until then). 20 says whether the
/// planet's grid goes down through the mantle (ADR 0154, 0152): a new world's does; a 19 or older
/// keeps its 192 m floor and every layer index it holds, and so does such a world written again as a 20. 21 keeps
/// the world's generation (`Body::gen`, ADR 0160-generation-number-and-arc-basalt) in its place: a 20 reads as
/// generation 1 with the mantle and 0 without. 22 keeps every body's columns and map as a list in
/// `data/bodies.toml`'s row order (0163-n-bodies) in place of the planet's and the moon's: a 21 or older lies
/// on disk as a `Save21` and reads as its two bodies, Terra (`planet_n`, `map`) and Luna (`moon_n`, `luna`).
/// 23 to 26 kept the pieces of broken planets, in one, two and then four lists after `bodies` (`pieces`: an empty list
/// is one 0 byte); a world with any is refused. 25 keeps the dev heat gun's heat by cell and the fluid it owes (ADR 0361
/// amended: `dev_heat`, after `gen`); a 24 or older reads with none.
/// 27 lies on disk as a 26 does: it says that a frozen sea's water is under its ice; a 26 or older has the water that
/// lies on its sea ice taken back on loading (`Liquids::clear_sheets`).
/// 28 writes the flags of the tails after the rigid bodies (the `_BIT`s below) in a word of their own before the bodies;
/// a 27 or older set them in the bodies' `next` (bits 21 to 31), which limited the ids (the review, 2026-12-18).
pub const VERSION: u32 = 28;
/// Set in the saved bodies' id counter when their loose stacks follow them (ADR 0341).
const LOOSE_BIT: u32 = 1 << 31;
/// `next`'s bit that says the scars follow the bodies (ADR 0351).
const SCARS_BIT: u32 = 1 << 30;
/// `next`'s bit that says the carts (ADR 0402) follow the scars.
const CARTS_BIT: u32 = 1 << 29;
/// `next`'s bit that says the melted ground follows the carts.
const MELTS_BIT: u32 = 1 << 28;
/// `next`'s bit that says the pipes' water (ADR 0418) follows the melted ground.
const PIPES_BIT: u32 = 1 << 27;
/// `next`'s bit that says the pipes' steam (ADR 0425) follows their water.
const STEAM_BIT: u32 = 1 << 26;
/// `next`'s bit that says the stores' charge (ADR 0438) follows the pipes' steam.
const CHARGE_BIT: u32 = 1 << 25;
/// `next`'s bit that says the cables' heat (ADR 0441) follows the stores' charge.
const CABLE_HEAT_BIT: u32 = 1 << 24;
/// `next`'s bit that says the heat of the pipes' water (ADR 0445) follows the cables' heat.
const PIPE_HEAT_BIT: u32 = 1 << 23;
/// `next`'s bit that says the works (the rock the wells cooled, the liquefiers' tanks; [draft]) follow the pipes' water's heat.
const WORKS_BIT: u32 = 1 << 22;
/// `next`'s bit that says the balloons in flight ([draft]) follow the works.
const BALLOONS_BIT: u32 = 1 << 21;
/// `next`'s bit that says the pole lines strung by hand ([draft]) follow the balloons.
const SPANS_BIT: u32 = 1 << 20;
/// The flags word's bit that says the casings' heat and the pumps' pressure ([draft]) follow the pole lines.
const COOLING_BIT: u32 = 1 << 19;
/// The flags' bit that says the liquids of the pipes' lines other than water ([draft]) follow the pole lines.
const PIPE_KINDS_BIT: u32 = 1 << 18;

/// A save of this version (27, and 26): `Save21`'s fields, every body in a list, the empty lists of pieces, the dev
/// heat; `Save<[u8; 2]>` is a 25, `Save<[u8; 2], ()>` a 24, `Save<[u8; 1], ()>` a 23, `Save<(), ()>` a 22 (`()` is no
/// bytes).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Save<P = [u8; 4], H = DevHeat> {
    pub version: u32,
    pub seed: i32,
    /// Every body's columns per face edge and the hash of the baked map it stands on (None: the seed's noise
    /// alone), in row order.
    pub bodies: Vec<(i32, Option<u64>)>,
    /// The empty lists of a broken planet's pieces: 0s, the bytes older builds read and wrote.
    pub pieces: P,
    pub blocks: Vec<(u16, String)>,
    pub edits: Vec<(Block, u16)>,
    pub players: Vec<Saved>,
    pub water: Vec<ColWater>,
    pub made: i64,
    pub removed: i64,
    pub sea_extra: i64,
    pub tick: u64,
    pub air: Option<engine::bake::air::State>,
    pub reaches: Reaches,
    pub rain: Rain,
    pub held: Held,
    pub gen: u8,
    /// The dev heat gun's heat by cell, J over the place's rest, and the fluid its melts still owe by kind, units
    /// (`Server::dev_heat`, `Server::dev_owed`; ADR 0361 amended); none before 25.
    pub dev_heat: H,
    /// The heat of stored fluids off their rest and what froze (lava basics, draft decision): not a field of the
    /// layout but bytes after it, written only when there is any, so a world without it (every water-only world,
    /// every older save) has the very bytes it had.
    #[serde(skip)]
    pub heat: Heat,
    /// What reactions boiled off and edits pushed out of a full gap, by fluid, and the frozen blocks still waiting for
    /// their cell (liquids.md step 4, draft decision): a
    /// second tail after the heat's, written (with the heat's, empty or not, before it) only when there is any.
    #[serde(skip)]
    pub booked: Booked,
    /// The fluid of each of the heat's heats, in its order (water's phases: layers of one gap share a floor): a third
    /// tail, written (with both before it) only when there is any; a save without it restores its heats onto fluids
    /// other than water, as it was written.
    #[serde(skip)]
    pub kinds: Vec<u8>,
    /// The volcanoes' chambers and the lava they poured (`Liquids::chambers`, `Liquids::erupted`; draft eruptions): a
    /// fourth tail, written (with the three before it) only when there is any, so a world without a live volcano
    /// writes the bytes it did; a save without it loads with every chamber where the seed starts it.
    #[serde(skip)]
    pub chambers: Chambers,
    /// Frozen rock short of a block held by a column (`Liquids::crust`: (column, fluid, floor, units)): a fifth tail,
    /// written (with the four before it) only when there is any.
    #[serde(skip)]
    pub crust: Vec<(engine::liquid::Col, u8, i32, i64)>,
    /// Snow in eighths (ADR 0189, `engine::snow::State`: the live columns, the blocks it packed, what it took
    /// from the air and still owes it): a sixth tail, written (with the five before it) only when there is any, so a
    /// world without snow writes the bytes it did.
    #[serde(skip)]
    pub snow: engine::snow::State,
    /// Ground water off its rest (ADR 0190: `Liquids::ground_extra`, `Liquids::rim` and the touched cells): a seventh
    /// tail, written (with the six before it) only when there is any, so a world without a table writes the bytes it
    /// did; a save without it loads with the aquifer at rest.
    #[serde(skip)]
    pub ground: GroundTail,
    /// Each stored water column's generated share as it was counted when stored (`Liquids::gens`, in `water`'s
    /// order): an eighth tail, written (with the seven before it) only when there are stored columns; a save without
    /// it asks generation again at the load's tide, as every save before it did.
    #[serde(skip)]
    pub gens: Vec<i64>,
    /// Every player's look by name (ADR 0212: the model `ape <species> <colour>` it wears), sorted by name: a ninth
    /// tail, written (with the eight before it) only when there is any; a save without it loads with none, and each
    /// player is given its first look again when it joins.
    #[serde(skip)]
    pub looks: Vec<(String, String)>,
    /// The rigid bodies (ADR 0226): a tenth tail, written (with the nine before it) only when there is any; a save
    /// without it loads with none.
    #[serde(skip)]
    pub rigid: engine::rigid::Bodies,
    /// The water cycle's coarse land (ADR 0236 stage 3, `hydro::State`: ground water, a store a river cell, a lake's
    /// volume): an eleventh tail, written (with the ten before it) only in a world of the water cycle; a save without it
    /// starts the land from the bake's rest.
    #[serde(skip)]
    pub land: Option<engine::hydro::State>,
    /// The scars on the bodies' land (ADR 0351): after the rigid bodies and their loose stacks, flagged by
    /// `SCARS_BIT`, so a save without them reads as it was.
    #[serde(skip)]
    pub scars: Vec<(u16, engine::world::Scar)>,
    /// The carts on the rails (ADR 0402), after the scars, flagged by `CARTS_BIT`.
    #[serde(skip)]
    pub carts: Vec<engine::rail::Cart>,
    /// The ground impacts melted, after the carts, flagged by `MELTS_BIT`.
    #[serde(skip)]
    pub melts: Vec<(u16, engine::world::Melt)>,
    /// The water in the pipes (ADR 0418), units by cell, after the melted ground, flagged by `PIPES_BIT`.
    #[serde(skip)]
    pub pipes: Vec<(Block, i64)>,
    /// The steam and dew in the pipes (ADR 0425), grains by cell, and the pipes' `loose` grains, after their water,
    /// flagged by `STEAM_BIT`; written only when there is any.
    #[serde(skip)]
    pub steam: (Vec<(Block, i64)>, i64),
    /// The electric stores' charge (ADR 0438), J by cell, after the pipes' steam, flagged by `CHARGE_BIT`; written
    /// only when a store holds any.
    #[serde(skip)]
    pub charge: Vec<(Block, f64)>,
    /// The cables' heat (ADR 0440, 0441), 0 to 1 by weak cell, after the stores' charge, flagged by `CABLE_HEAT_BIT`;
    /// written only when a cable is hot.
    #[serde(skip)]
    pub cable_heat: Vec<(Block, f64)>,
    /// The heat of the water in the pipes (ADR 0445), units x C by cell, after the cables' heat, flagged by `PIPE_HEAT_BIT`;
    /// written only when a pipe holds water. A save without it loads its pipes' water at `pipes::COLD`.
    #[serde(skip)]
    pub pipe_heat: Vec<(Block, i64)>,
    /// The works ([draft], `server::instruments`): the heat each cube of rock lost to wells, J, and each air liquefier's tanks, units;
    /// after the pipes' water's heat, flagged by `WORKS_BIT`, written only when there is any.
    #[serde(skip)]
    pub works: Works,
    /// The balloons in flight ([draft]): their rigid body's id, flight and whether one rode it, after the works, flagged by
    /// `BALLOONS_BIT`; written only when one flies. A save without it leaves their bodies lying as cloth.
    #[serde(skip)]
    pub balloons: Vec<(u32, engine::balloon::Flight, bool)>,
    /// The pole lines strung by hand ([draft], the power poles): each span's two poles, after the balloons, flagged by `SPANS_BIT`;
    /// written only when there is one. A save without it has none.
    #[serde(skip)]
    pub spans: Vec<(Block, Block)>,
    /// Each machine's casing's heat, C, by its cell (a parted multiblock's heart's kept heat too), and each vacuum pump's pressure, Pa
    /// ([draft], `server::cooling`); after the pole lines, flagged by `COOLING_BIT`, written only when there is any. A save without it
    /// starts the casings at the air's heat and the pumps at its pressure.
    #[serde(skip)]
    pub cooling: (Vec<(Block, f64)>, Vec<(Block, f64)>),
    /// The liquid of each pipe or tank that holds one other than water ([draft], any liquid in the pipes), a `fluids` kind by cell,
    /// after the pole lines, flagged by `PIPE_KINDS_BIT`; written only when there is one. A save without it holds water in its pipes.
    #[serde(skip)]
    pub pipe_kinds: Vec<(Block, u8)>,
}

/// The heat each cube of rock has lost to wells, J, by its corner's key, and each air liquefier's tanks (nitrogen, oxygen, argon), units.
pub type Works = (Vec<((u16, u8, i32, i32, i32), f64)>, Vec<((u16, u8, i32, i32, i32), [f64; 3])>);

/// `Server::dev_heat`'s cells and `Server::dev_owed`.
pub type DevHeat = (Vec<(Block, f64)>, Vec<(u8, f64)>);

/// `Liquids::chambers` and `Liquids::erupted`.
pub type Chambers = (Vec<(f64, bool)>, i64);
/// `Liquids::ground_extra`, `Liquids::rim` and `Liquids::aquifer`.
pub type GroundTail = (i64, i64, Vec<(u64, engine::liquid::Cell)>);

/// `Liquids::heats` (each node's column, floor and heat) and `Liquids::froze`.
pub type Heat = (Vec<(engine::liquid::Col, i32, engine::liquid::Therm)>, Vec<(u8, i64)>);
/// `Liquids::vapour`, `Liquids::spilt` and `Liquids::waiting` (blocks frozen whose cell was taken).
pub type Booked = (Vec<(u8, i64)>, Vec<(u8, i64)>, Vec<(engine::liquid::Col, i32, u8)>);

impl From<Save21> for Save {
    /// Terra and Luna, as a 21 or older names them.
    fn from(s: Save21) -> Save {
        let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen } = s;
        Save { version, seed, bodies: vec![(planet_n, map), (moon_n, luna)], pieces: [0; 4], blocks, edits, players, water, made, removed, sea_extra, tick, air, reaches, rain, held, gen, dev_heat: DevHeat::default(), heat: Heat::default(), booked: Booked::default(), kinds: Vec::new(), chambers: Chambers::default(), crust: Vec::new(), snow: Default::default(), ground: GroundTail::default(), gens: Vec::new(), looks: Vec::new(), rigid: Default::default(), land: None, scars: Vec::new(), carts: Vec::new(), melts: Vec::new(), pipes: Vec::new(), steam: Default::default(), charge: Vec::new(), cable_heat: Vec::new(), pipe_heat: Vec::new(), works: Works::default(), balloons: Vec::new(), spans: Vec::new(), cooling: Default::default(), pipe_kinds: Vec::new() }
    }
}

/// The rain each reach holds (`Liquids::rain_held`), an air job back but not shown yet as (ticks till it
/// shows, its view) (`Weather::pending`), and the water's steps (`Liquids::steps`: once a second the reaches
/// pass their water on, at the same step as a server that kept running).
pub type Rain = (Vec<(u32, i64)>, Option<(u64, engine::weather::View)>, u64);

/// The rain brought into the reaches, and what each reach's open water took in (`Liquids::rained`,
/// `Liquids::reach_extra`).
pub type Reaches = (i64, Vec<(u32, i64)>);

/// A save of version 21 or older as written; `Save21<SavedV4, (), (), (), ()>` is how version 4 lies on disk, `Save21<Saved, (), (), (), ()>`
/// version 5, `Save21<Saved, Option<u64>, (), (), ()>` 6 and 7 and `Save21<Saved, Option<u64>, Option<State>, (), ()>` 8, `Save21<.., Reaches, ()>` 9 and 10
/// (postcard keeps no field names, so a player with one more field is another layout; `()` is no bytes).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Save21<P = Saved, M = Option<u64>, A = Option<engine::bake::air::State>, R = Reaches, L = Option<u64>, W = Rain, I = Held, D = u8> {
    pub version: u32,
    pub seed: i32,
    pub planet_n: i32,
    pub moon_n: i32,
    /// Every registered block as (id, name) when saved: ids must keep their names (ADR 0013).
    pub blocks: Vec<(u16, String)>,
    /// Every edited cell, sorted, so one state always gives the same file.
    pub edits: Vec<(Block, u16)>,
    /// Sorted by name.
    pub players: Vec<P>,
    /// Every stored column's water, sorted, and what creative put in and took out (ADR 0020).
    pub water: Vec<ColWater>,
    pub made: i64,
    pub removed: i64,
    /// What the open sea took in (`Liquids::sea_extra`).
    pub sea_extra: i64,
    /// The world's age in ticks: the sky's clock (ADR 0022).
    pub tick: u64,
    /// The hash of the baked map the planet stands on (`engine::bake::Map`); None: the noise land of a save
    /// from before the bake.
    pub map: M,
    /// The live air grid's state (W3, `engine::weather`); None on the noise land or an older map.
    pub air: A,
    /// The river reaches' open water (W5); none before version 9.
    pub reaches: R,
    /// The hash of Luna's baked map (`engine::bake::luna`); None: Luna's hills, as every save before version 10.
    pub luna: L,
    /// The reaches' rain and the air's pending job (W5); none before version 12.
    pub rain: W,
    /// The items' names and the piles (ADR 0074); none before version 13.
    pub held: I,
    /// The world's generation (`Body::gen`; version 20 kept whether the planet's grid goes down through the
    /// mantle, generation 1, ADR 0152, in this byte); one of 19
    /// or older keeps its 192 m floor.
    pub gen: D,
}

/// The layout of versions 13 to 19 (before `mantle`), with players `P` and items `I`.
type Was<P, I = Held> = Save21<P, Option<u64>, Option<engine::bake::air::State>, Reaches, Option<u64>, Rain, I, ()>;

/// What a save of version 13 keeps of items: the (id, name) of every item that is not a block when saved, and
/// every pile on the ground, sorted by cell.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Held {
    pub items: Vec<(u16, String)>,
    /// The piles on the ground, then the chests' slots (lane C: a list `items::CHEST_SLOTS` long is a chest's, one
    /// `PILE_SLOTS` long a pile's; so a save kept its layout and version).
    pub piles: Vec<(Block, Vec<Slot>)>,
    /// The pick-ups taken (ADR 0082): the cell each lay in and the year, sorted by cell; none before 14.
    pub taken: Vec<(Block, u32)>,
    /// The furnaces (ADR 0141), sorted by cell; none before 15.
    pub furnaces: Vec<(Block, engine::furnace::Furnace)>,
}

/// `Held` as version 14 keeps it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Held14 {
    pub items: Vec<(u16, String)>,
    pub piles: Vec<(Block, Vec<Slot>)>,
    pub taken: Vec<(Block, u32)>,
}

/// `Held` as version 13 keeps it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Held13 {
    pub items: Vec<(u16, String)>,
    pub piles: Vec<(Block, Vec<Slot>)>,
}

/// A save of version 12 or older, before slots: what every older layout is read into first.
type Old = Save21<SavedV12, Option<u64>, Option<engine::bake::air::State>, Reaches, Option<u64>, Rain, (), ()>;

/// `Vitals` as a save of 16 or older keeps them: before thirst.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Vitals16 {
    pub health: u8,
    pub hunger: f64,
    pub clock: u32,
    pub dead: Option<String>,
}

impl Default for Vitals16 {
    fn default() -> Vitals16 {
        let Vitals { health, hunger, clock, dead, .. } = Vitals::default();
        Vitals16 { health, hunger, clock, dead }
    }
}

impl From<Vitals16> for Vitals {
    /// Thirst full.
    fn from(v: Vitals16) -> Vitals {
        Vitals { health: v.health, hunger: v.hunger, clock: v.clock, dead: v.dead, ..Vitals::default() }
    }
}

/// A save of 13 to 16's players as this version's.
fn thirsty(ps: Vec<Saved<Vitals16, (), ()>>) -> Vec<Saved> {
    ps.into_iter().map(|p| Saved { name: p.name, pos: p.pos, fwd: p.fwd, creative: p.creative, slots: p.slots, water: p.water, vitals: p.vitals.into(), marks: Marks::default(), journal: Vec::new() }).collect()
}

/// A player's marks from the game (draft death's cost): the cells its last death's things were laid in, lowest first,
/// those that still hold a pile (moved with them when they fall), and the sleeping place it claimed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Marks {
    pub death: Vec<Block>,
    pub home: Option<Block>,
}

impl Marks {
    /// The death mark's cells as they are now: these besides the ones it keeps, lowest first, each once.
    pub fn extend_death(&mut self, cells: impl Iterator<Item = Block>) {
        self.death.extend(cells);
        self.death.sort_by_key(|b| (b.pos.z, b.body, b.face, b.pos.x, b.pos.y));
        self.death.dedup();
    }
}

/// A player the save remembers, found again by name on `Hello` (`V`: its vitals' layout, `Vitals16` up to 16;
/// `K`: its marks, `()` up to 17).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Saved<V = Vitals, K = Marks, J = Vec<(String, engine::journal::State)>> {
    pub name: String,
    pub pos: [f64; 3],
    pub fwd: [f32; 3],
    pub creative: bool,
    /// Its slots (`items::APE_SLOTS`; a save of 12 or older gives its counts as a longer list of stacks, which
    /// `Server::from_save` puts into slots).
    pub slots: Vec<Slot>,
    /// Units in the bucket.
    pub water: u32,
    /// Health and hunger (ADR 0040), and how it died if it is dead; on disk with thirst too (`vitals::OnDisk`).
    pub vitals: V,
    pub marks: K,
    /// Its journal (ADR 0150): the entries it has done, by name (the ticks, ADR 0405).
    pub journal: J,
}

/// A player in a save of version 5 to 12: counts by block id in place of slots.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedV12 {
    pub name: String,
    pub pos: [f64; 3],
    pub fwd: [f32; 3],
    pub creative: bool,
    pub inv: Vec<(u16, u32)>,
    pub water: u32,
    pub vitals: Vitals16,
}

/// A player in a save of version 4: before health and hunger.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedV4 {
    pub name: String,
    pub pos: [f64; 3],
    pub fwd: [f32; 3],
    pub creative: bool,
    pub inv: Vec<(u16, u32)>,
    pub water: u32,
}

pub fn registry() -> Vec<(u16, String)> {
    BLOCKS.placeable().map(|d| (d.id, d.name.clone())).collect()
}

/// A save of 12 or older as this version: each player's counts as stacks, no piles.
fn upgrade(o: Old) -> Save21 {
    let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, .. } = o;
    let players = players.into_iter().map(|p| Saved { name: p.name, pos: p.pos, fwd: p.fwd, creative: p.creative, slots: items::from_counts(&p.inv), water: p.water, vitals: p.vitals.into(), marks: Marks::default(), journal: Vec::new() }).collect();
    Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held: Held::default(), gen: 0 }
}

impl Save21 {
    /// Reads a save of version 4 to 21 as a 21, unchecked (`Save::from_bytes` checks it).
    fn from_bytes(b: &[u8]) -> Result<Save21, String> {
        let v13 = || postcard::take_from_bytes::<Was<Saved<Vitals16, (), ()>, Held13>>(b).ok().filter(|(s, rest)| rest.is_empty() && s.version == 13).map(|(s, _)| s);
        let v16 = || postcard::take_from_bytes::<Was<Saved<Vitals16, (), ()>>>(b).ok().filter(|(s, rest)| rest.is_empty() && (s.version == 16 || s.version == 15)).map(|(s, _)| s);
        let v18 = || postcard::take_from_bytes::<Was<Saved<Vitals, Marks, ()>>>(b).ok().filter(|(s, rest)| rest.is_empty() && s.version == 18).map(|(s, _)| s);
        let v17 = || postcard::take_from_bytes::<Was<Saved<Vitals, (), ()>>>(b).ok().filter(|(s, rest)| rest.is_empty() && s.version == 17).map(|(s, _)| s);
        let v19 = || postcard::take_from_bytes::<Was<Saved>>(b).ok().filter(|(s, rest)| rest.is_empty() && s.version == 19).map(|(s, _)| s);
        // (a 20 lies on disk as a 21 does: its `mantle` was one byte, 0 or 1, as generation 0 or 1 is)
        let now = postcard::from_bytes::<Save21>(b).ok().filter(|s| s.version == 21 || s.version == 20);
        let now = now.or_else(|| {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = v19()?;
            Some(Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: 0 })
        });
        let now = now.or_else(|| {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = v18()?;
            let players = players.into_iter().map(|p| Saved { name: p.name, pos: p.pos, fwd: p.fwd, creative: p.creative, slots: p.slots, water: p.water, vitals: p.vitals, marks: p.marks, journal: Vec::new() }).collect();
            Some(Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: 0 })
        });
        let now = now.or_else(|| {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = v17()?;
            let players = players.into_iter().map(|p| Saved { name: p.name, pos: p.pos, fwd: p.fwd, creative: p.creative, slots: p.slots, water: p.water, vitals: p.vitals, marks: Marks::default(), journal: Vec::new() }).collect();
            Some(Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: 0 })
        });
        let now = now.or_else(|| {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = v16()?;
            Some(Save21 { version, seed, planet_n, moon_n, blocks, edits, players: thirsty(players), water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: 0 })
        });
        let now = now.or_else(|| {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = v13()?;
            Some(Save21 { version, seed, planet_n, moon_n, blocks, edits, players: thirsty(players), water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held: Held { items: held.items, piles: held.piles, taken: Vec::new(), furnaces: Vec::new() }, gen: 0 })
        });
        let v14 = || postcard::take_from_bytes::<Was<Saved<Vitals16, (), ()>, Held14>>(b).ok().filter(|(s, rest)| rest.is_empty() && s.version == 14).map(|(s, _)| s);
        let now = now.or_else(|| {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = v14()?;
            Some(Save21 { version, seed, planet_n, moon_n, blocks, edits, players: thirsty(players), water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held: Held { items: held.items, piles: held.piles, taken: held.taken, furnaces: Vec::new() }, gen: 0 })
        });
        let v12 = || postcard::take_from_bytes::<Old>(b).ok().filter(|(s, rest)| rest.is_empty() && s.version == 12).map(|(s, _)| s);
        // nothing left over: W6's pre-merge builds wrote a 10 with `luna` after it, on the old crust (ADR 0070)
        let lunar = || postcard::take_from_bytes::<Save21<SavedV12, Option<u64>, Option<engine::bake::air::State>, Reaches, Option<u64>, (), (), ()>>(b).ok().filter(|(s, rest)| rest.is_empty() && s.version == 11).map(|(s, _)| s);
        let rivered = || postcard::take_from_bytes::<Save21<SavedV12, Option<u64>, Option<engine::bake::air::State>, Reaches, (), (), (), ()>>(b).ok().filter(|(s, rest)| rest.is_empty() && (s.version == 10 || s.version == 9)).map(|(s, _)| s);
        let aired = || postcard::from_bytes::<Save21<SavedV12, Option<u64>, Option<engine::bake::air::State>, (), (), (), (), ()>>(b).ok().filter(|s| s.version == 8);
        let mapped = || postcard::from_bytes::<Save21<SavedV12, Option<u64>, (), (), (), (), (), ()>>(b).ok().filter(|s| s.version == 7 || s.version == 6);
        let bare = || postcard::from_bytes::<Save21<SavedV12, (), (), (), (), (), (), ()>>(b).ok().filter(|s| s.version == 5 || s.version == 6);
        let old: Option<Old> = if now.is_some() {
            None
        } else if let Some(s) = v12() {
            Some(s)
        } else if let Some(s) = lunar() {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, .. } = s;
            Some(Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain: Rain::default(), held: (), gen: () })
        } else if let Some(s) = rivered() {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, .. } = s;
            Some(Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna: None, rain: Rain::default(), held: (), gen: () })
        } else if let Some(s) = aired() {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, .. } = s;
            Some(Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches: Reaches::default(), luna: None, rain: Rain::default(), held: (), gen: () })
        } else if let Some(s) = mapped() {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, .. } = s;
            Some(Save21 { version: if version == 6 { 5 } else { version }, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air: None, reaches: Reaches::default(), luna: None, rain: Rain::default(), held: (), gen: () })
        } else if let Some(s) = bare() {
            let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, .. } = s;
            Some(Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map: None, air: None, reaches: Reaches::default(), luna: None, rain: Rain::default(), held: (), gen: () })
        } else {
            match postcard::from_bytes::<Save21<SavedV4, (), (), (), (), (), (), ()>>(b) {
                Ok(s) if s.version == 4 => {
                    let players = s.players.into_iter().map(|p| SavedV12 { name: p.name, pos: p.pos, fwd: p.fwd, creative: p.creative, inv: p.inv, water: p.water, vitals: Vitals16::default() }).collect();
                    let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, .. } = s;
                    Some(Save21 { version: 4, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map: None, air: None, reaches: Reaches::default(), luna: None, rain: Rain::default(), held: (), gen: () })
                }
                _ => return Err(format!("not a save of version 4 to {VERSION}: older ones are worlds of 0.5 m blocks (ADR 0033)")),
            }
        };
        Ok(match old {
            None => now.expect("read as this version"),
            Some(o) => upgrade(o),
        })
    }
}

impl<P, H> Save<P, H> {
    /// This save with `pieces` and `dev_heat` in place of its own (another version's layout).
    fn with<Q, D>(self, pieces: Q, dev_heat: D) -> Save<Q, D> {
        let Save { version, seed, bodies, pieces: _, blocks, edits, players, water, made, removed, sea_extra, tick, air, reaches, rain, held, gen, dev_heat: _, heat, booked, kinds, chambers, crust, snow, ground, gens, looks, rigid, land, scars, carts, melts, pipes, steam, charge, cable_heat, pipe_heat, works, balloons, spans, cooling, pipe_kinds } = self;
        Save { version, seed, bodies, pieces, blocks, edits, players, water, made, removed, sea_extra, tick, air, reaches, rain, held, gen, dev_heat, heat, booked, kinds, chambers, crust, snow, ground, gens, looks, rigid, land, scars, carts, melts, pipes, steam, charge, cable_heat, pipe_heat, works, balloons, spans, cooling, pipe_kinds }
    }
}

impl<P: Serialize, H: Serialize> Save<P, H> {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = postcard::to_allocvec(self).expect("a save serialises");
        let land = self.land.is_some();
        let steam = self.steam != Default::default();
        let rigid = !self.rigid.list.is_empty() || !self.scars.is_empty() || !self.carts.is_empty() || !self.melts.is_empty() || !self.pipes.is_empty() || steam || !self.charge.is_empty() || !self.cable_heat.is_empty() || !self.pipe_heat.is_empty() || self.works != Works::default() || !self.balloons.is_empty() || !self.spans.is_empty() || self.cooling != Default::default() || !self.pipe_kinds.is_empty() || land;
        let looks = !self.looks.is_empty() || rigid;
        let gens = !self.gens.is_empty() || looks;
        let ground = self.ground != GroundTail::default() || gens;
        let snow = self.snow != engine::snow::State::default() || ground;
        let crust = !self.crust.is_empty() || snow;
        let chambers = self.chambers != Chambers::default() || crust;
        let kinds = !self.kinds.is_empty() || chambers;
        let booked = self.booked != Booked::default() || kinds;
        if self.heat != Heat::default() || booked {
            b.extend(postcard::to_allocvec(&self.heat).expect("heat serialises"));
        }
        if booked {
            b.extend(postcard::to_allocvec(&self.booked).expect("the booked serialise"));
        }
        if kinds {
            b.extend(postcard::to_allocvec(&self.kinds).expect("the kinds serialise"));
        }
        if chambers {
            b.extend(postcard::to_allocvec(&self.chambers).expect("the chambers serialise"));
        }
        if crust {
            b.extend(postcard::to_allocvec(&self.crust).expect("the crust serialises"));
        }
        if snow {
            b.extend(postcard::to_allocvec(&self.snow).expect("the snow serialises"));
        }
        if ground {
            b.extend(postcard::to_allocvec(&self.ground).expect("the ground water serialises"));
        }
        if gens {
            b.extend(postcard::to_allocvec(&self.gens).expect("the generated shares serialise"));
        }
        if looks {
            b.extend(postcard::to_allocvec(&self.looks).expect("the looks serialise"));
        }
        if rigid {
            // the loose stacks (ADR 0341) right after the bodies, when there are any: the top flag says so, so a save
            // written before them reads as it was
            // (with which sleeping bodies fell asleep in a liquid, `Bodies::wet`)
            // (and the contacts' warm starts and deep pairs, so loaded bodies go on as the running ones do)
            let more = (self.rigid.loose(), self.rigid.wet(), self.rigid.contacts());
            // (28 on: the tails' flags in a word of their own before the bodies, so no body id is ever limited by them)
            let mut flags = 0u32;
            let flag = !more.0.is_empty() || !more.1.is_empty() || !more.2 .0.is_empty() || !more.2 .1.is_empty();
            if flag {
                flags |= LOOSE_BIT;
            }
            if !self.scars.is_empty() {
                flags |= SCARS_BIT;
            }
            if !self.carts.is_empty() {
                flags |= CARTS_BIT;
            }
            if !self.melts.is_empty() {
                flags |= MELTS_BIT;
            }
            if !self.pipes.is_empty() {
                flags |= PIPES_BIT;
            }
            if steam {
                flags |= STEAM_BIT;
            }
            if !self.charge.is_empty() {
                flags |= CHARGE_BIT;
            }
            if !self.cable_heat.is_empty() {
                flags |= CABLE_HEAT_BIT;
            }
            if !self.pipe_heat.is_empty() {
                flags |= PIPE_HEAT_BIT;
            }
            if self.works != Works::default() {
                flags |= WORKS_BIT;
            }
            if !self.balloons.is_empty() {
                flags |= BALLOONS_BIT;
            }
            if !self.spans.is_empty() {
                flags |= SPANS_BIT;
            }
            if self.cooling != Default::default() {
                flags |= COOLING_BIT;
            }
            if !self.pipe_kinds.is_empty() {
                flags |= PIPE_KINDS_BIT;
            }
            b.extend(postcard::to_allocvec(&(flags, &self.rigid)).expect("the bodies serialise"));
            if flag {
                b.extend(postcard::to_allocvec(&more).expect("the loose stacks serialise"));
            }
            if !self.scars.is_empty() {
                b.extend(postcard::to_allocvec(&self.scars).expect("the scars serialise"));
            }
            if !self.carts.is_empty() {
                b.extend(postcard::to_allocvec(&self.carts).expect("the carts serialise"));
            }
            if !self.melts.is_empty() {
                b.extend(postcard::to_allocvec(&self.melts).expect("the melted ground serialises"));
            }
            if !self.pipes.is_empty() {
                b.extend(postcard::to_allocvec(&self.pipes).expect("the pipes' water serialises"));
            }
            if steam {
                b.extend(postcard::to_allocvec(&self.steam).expect("the pipes' steam serialises"));
            }
            if !self.charge.is_empty() {
                b.extend(postcard::to_allocvec(&self.charge).expect("the stores' charge serialises"));
            }
            if !self.cable_heat.is_empty() {
                b.extend(postcard::to_allocvec(&self.cable_heat).expect("the cables' heat serialises"));
            }
            if !self.pipe_heat.is_empty() {
                b.extend(postcard::to_allocvec(&self.pipe_heat).expect("the pipes' water's heat serialises"));
            }
            if self.works != Works::default() {
                b.extend(postcard::to_allocvec(&self.works).expect("the works serialise"));
            }
            if !self.balloons.is_empty() {
                b.extend(postcard::to_allocvec(&self.balloons).expect("the balloons serialise"));
            }
            if !self.spans.is_empty() {
                b.extend(postcard::to_allocvec(&self.spans).expect("the pole lines serialise"));
            }
            if self.cooling != Default::default() {
                b.extend(postcard::to_allocvec(&self.cooling).expect("the casings' heat and the pumps' pressure serialise"));
            }
            if !self.pipe_kinds.is_empty() {
                b.extend(postcard::to_allocvec(&self.pipe_kinds).expect("the pipes' liquids serialise"));
            }
        }
        if let Some(l) = &self.land {
            b.extend(postcard::to_allocvec(l).expect("the land serialises"));
        }
        b
    }

}

impl Save {
    /// Reads a save and checks it is this version (or 4 to 26, carried over), of a generation still played
    /// (`engine::world::known_generation`: none before `world::OLDEST`, ADR 0470) and its blocks are this build's blocks.
    pub fn from_bytes(b: &[u8]) -> Result<Save, String> {
        Save::parse(b, Vec::new(), true)
    }

    /// `from_bytes` with `regions`' edits (a region save's, `Regions`) added before the edits are checked.
    /// `played`: refuse a generation no longer played (false: the tests of the older layouts, read for their generation).
    fn parse(b: &[u8], regions: Vec<(Block, u16)>, played: bool) -> Result<Save, String> {
        if let Ok(((version, ..), lists)) = postcard::take_from_bytes::<(u32, i32, Vec<(i32, Option<u64>)>)>(b) {
            let n = [1, 2, 2, 4, 4].get((version as usize).wrapping_sub(23)).copied().unwrap_or(0);
            if lists.iter().take(n).any(|&b| b != 0) {
                return Err("this world's planet was broken by an older version; breaking was removed".into());
            }
        }
        // (a 24 or older has no dev heat: its tails follow as they do a 25's)
        let now = postcard::take_from_bytes::<Save>(b)
            .ok()
            .filter(|s| (26..=VERSION).contains(&s.0.version))
            .or_else(|| {
                postcard::take_from_bytes::<Save<[u8; 2]>>(b).ok().filter(|s| s.0.version == 25).map(|(s, rest)| {
                    let h = s.dev_heat.clone();
                    (s.with([0; 4], h), rest)
                })
            })
            .or_else(|| postcard::take_from_bytes::<Save<[u8; 2], ()>>(b).ok().filter(|s| s.0.version == 24).map(|(s, rest)| (s.with([0; 4], DevHeat::default()), rest)))
            .or_else(|| postcard::take_from_bytes::<Save<[u8; 1], ()>>(b).ok().filter(|s| s.0.version == 23).map(|(s, rest)| (s.with([0; 4], DevHeat::default()), rest)))
            .or_else(|| postcard::take_from_bytes::<Save<(), ()>>(b).ok().filter(|s| s.0.version == 22).map(|(s, rest)| (s.with([0; 4], DevHeat::default()), rest)));
        let mut s = match now {
            Some((mut s, rest)) => {
                if !rest.is_empty() {
                    // a bad heat tail costs only the heat: the fluids take their pour heat again (`restore_heat`)
                    match postcard::take_from_bytes(rest) {
                        Ok((h, more)) => {
                            s.heat = h;
                            if !more.is_empty() {
                                match postcard::take_from_bytes(more) {
                                    Ok((k, last)) => {
                                        s.booked = k;
                                        if !last.is_empty() {
                                            match postcard::take_from_bytes(last) {
                                                Ok((k, tail)) => {
                                                    s.kinds = k;
                                                    if !tail.is_empty() {
                                                        match postcard::take_from_bytes(tail) {
                                                            Ok((c, end)) => {
                                                                s.chambers = c;
                                                                if !end.is_empty() {
                                                                    match postcard::take_from_bytes(end) {
                                                                        Ok((c, snow)) => {
                                                                            s.crust = c;
                                                                            if !snow.is_empty() {
                                                                                match postcard::take_from_bytes(snow) {
                                                                                    Ok((v, aq)) => {
                                                                                        s.snow = v;
                                                                                        if !aq.is_empty() {
                                                                                            match postcard::take_from_bytes(aq) {
                                                                                                Ok((g, gens)) => {
                                                                                                    s.ground = g;
                                                                                                    if !gens.is_empty() {
                                                                                                        match postcard::take_from_bytes(gens) {
                                                                                                            Ok((v, looks)) => {
                                                                                                                s.gens = v;
                                                                                                                // the looks (ADR 0212): unread, each player is given its first again
                                                                                                                if !looks.is_empty() {
                                                                                                                    match postcard::take_from_bytes(looks) {
                                                                                                                        Ok((l, rigid)) => {
                                                                                                                            s.looks = l;
                                                                                                                            // the rigid bodies (ADR 0226): unread, the world loads without them
                                                                                                                            if !rigid.is_empty() {
                                                                                                                                match rigid_tail(s.version, rigid) {
                                                                                                                                    Ok(((flags, r), land)) => {
                                                                                                                                        s.rigid = r;
                                                                                                                                        // the loose stacks (ADR 0341), flagged
                                                                                                                                        let land = if flags & LOOSE_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<(Vec<(u32, engine::rigid::Loose)>, Vec<u32>, engine::rigid::Contacts)>(land) {
                                                                                                                                                Ok(((l, wet, contacts), land)) => {
                                                                                                                                                    s.rigid.set_loose(&l);
                                                                                                                                                    s.rigid.set_wet(&wet);
                                                                                                                                                    s.rigid.set_contacts(contacts);
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's loose stacks unread, their bodies dropped: {e}");
                                                                                                                                                    s.rigid.list.retain(|b| b.dims != glam::IVec3::ONE);
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the scars (ADR 0351), flagged
                                                                                                                                        let land = if flags & SCARS_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Vec<(u16, engine::world::Scar)>>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.scars = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's scars unread, the land loaded without them: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the carts (ADR 0402), flagged
                                                                                                                                        let land = if flags & CARTS_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Vec<engine::rail::Cart>>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.carts = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's carts unread, the world loaded without them: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the ground impacts melted, flagged
                                                                                                                                        let land = if flags & MELTS_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Vec<(u16, engine::world::Melt)>>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.melts = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's melted ground unread, the land loaded unmelted: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the pipes' water (ADR 0418), flagged
                                                                                                                                        let land = if flags & PIPES_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Vec<(Block, i64)>>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.pipes = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's pipes' water unread, the pipes loaded empty: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the pipes' steam (ADR 0425), flagged
                                                                                                                                        let land = if flags & STEAM_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<(Vec<(Block, i64)>, i64)>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.steam = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's pipes' steam unread, the pipes loaded without it: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the stores' charge (ADR 0438), flagged
                                                                                                                                        let land = if flags & CHARGE_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Vec<(Block, f64)>>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.charge = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's stores' charge unread, every store loaded empty: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the cables' heat (ADR 0441), flagged
                                                                                                                                        let land = if flags & CABLE_HEAT_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Vec<(Block, f64)>>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.cable_heat = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's cables' heat unread, every cable loaded cool: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the heat of the pipes' water (ADR 0445), flagged
                                                                                                                                        let land = if flags & PIPE_HEAT_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Vec<(Block, i64)>>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.pipe_heat = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's pipes' water's heat unread, their water loaded cold: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the works ([draft]: the rock the wells cooled, the liquefiers' tanks), flagged
                                                                                                                                        let land = if flags & WORKS_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Works>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.works = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's works unread, the rock loaded at rest and the tanks empty: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the balloons in flight ([draft]), flagged
                                                                                                                                        let land = if flags & BALLOONS_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Vec<(u32, engine::balloon::Flight, bool)>>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.balloons = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's balloons unread, their bodies loaded as cloth: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the pole lines strung by hand ([draft]), flagged
                                                                                                                                        let land = if flags & SPANS_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Vec<(Block, Block)>>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.spans = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's pole lines unread, loaded with none: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the casings' heat and the pumps' pressure ([draft]), flagged
                                                                                                                                        let land = if flags & COOLING_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.cooling = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's casings' heat and pumps' pressure unread, loaded at the air's: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the liquids of the pipes' lines other than water ([draft]), flagged
                                                                                                                                        let land = if flags & PIPE_KINDS_BIT != 0 {
                                                                                                                                            match postcard::take_from_bytes::<Vec<(Block, u8)>>(land) {
                                                                                                                                                Ok((v, land)) => {
                                                                                                                                                    s.pipe_kinds = v;
                                                                                                                                                    land
                                                                                                                                                }
                                                                                                                                                Err(e) => {
                                                                                                                                                    eprintln!("the save's pipes' liquids unread, their lines loaded as water: {e}");
                                                                                                                                                    &[]
                                                                                                                                                }
                                                                                                                                            }
                                                                                                                                        } else {
                                                                                                                                            land
                                                                                                                                        };
                                                                                                                                        // the water cycle's land (ADR 0236 stage 3): unread, it starts from the bake's rest
                                                                                                                                        if !land.is_empty() {
                                                                                                                                            match postcard::from_bytes(land) {
                                                                                                                                                Ok(l) => s.land = Some(l),
                                                                                                                                                Err(e) => eprintln!("the save's coarse land ({} bytes) unread, loaded at rest: {e}", land.len()),
                                                                                                                                            }
                                                                                                                                        }
                                                                                                                                    }
                                                                                                                                    Err(e) => eprintln!("the save's rigid bodies ({} bytes) unread, loaded without them: {e}", rigid.len()),
                                                                                                                                }
                                                                                                                            }
                                                                                                                        }
                                                                                                                        Err(e) => eprintln!("the save's looks ({} bytes) unread, given again: {e}", looks.len()),
                                                                                                                    }
                                                                                                                }
                                                                                                            }
                                                                                                            Err(e) => eprintln!("the save's generated shares ({} bytes) unread, asked again: {e}", gens.len()),
                                                                                                        }
                                                                                                    }
                                                                                                }
                                                                                                Err(e) => eprintln!("the save's ground water ({} bytes) unread, loaded at rest: {e}", aq.len()),
                                                                                            }
                                                                                        }
                                                                                    }
                                                                                    Err(e) => eprintln!("the save's snow ({} bytes) unread, loaded without it: {e}", snow.len()),
                                                                                }
                                                                            }
                                                                        }
                                                                        Err(e) => eprintln!("the save's frozen crust ({} bytes) unread, loaded without it: {e}", end.len()),
                                                                    }
                                                                }
                                                            }
                                                            Err(e) => eprintln!("the save's volcano chambers ({} bytes) unread, loaded without them: {e}", tail.len()),
                                                        }
                                                    }
                                                }
                                                Err(e) => eprintln!("the save's heats' fluids ({} bytes) unread, loaded without them: {e}", last.len()),
                                            }
                                        }
                                    }
                                    Err(e) => eprintln!("the save's boiled and pushed-out fluid ({} bytes) unread, loaded without it: {e}", more.len()),
                                }
                            }
                        }
                        Err(e) => eprintln!("the save's fluid heat ({} bytes) unread, loaded without it: {e}", rest.len()),
                    }
                }
                s
            }
            None => Save21::from_bytes(b)?.into(),
        };
        s.edits.extend(regions);
        if played {
            engine::world::known_generation(s.gen)?;
        }
        // (the dev heat's cells on a body the save has, on its grid: another would index past the bodies; dropped)
        let before = s.dev_heat.0.len();
        let bodies = s.bodies.clone();
        s.dev_heat.0.retain(|(b, e)| e.is_finite() && b.face < 6 && b.pos.z >= 0 && bodies.get(b.body as usize).is_some_and(|&(n, _)| (0..n).contains(&b.pos.x) && (0..n).contains(&b.pos.y)));
        if s.dev_heat.0.len() < before {
            eprintln!("the save's dev heat: {} cells of no body here dropped", before - s.dev_heat.0.len());
        }
        // (what the melts owe, of a fluid there and a number: another would index past the fluids' rows; dropped)
        let fluids = engine::fluids::FLUIDS.now().rows.len();
        s.dev_heat.1.retain(|&(k, u)| (k as usize) < fluids && u.is_finite() && u.abs() < 1e9);
        // (every cell named is on a body the save has, on its grid: another would index past the world. Any layer: one
        // dug far under 0 loads)
        let on = |b: &Block| b.face < 6 && bodies.get(b.body as usize).is_some_and(|&(n, _)| (0..n).contains(&b.pos.x) && (0..n).contains(&b.pos.y));
        let mut named = s.edits.iter().map(|e| &e.0).chain(s.held.piles.iter().map(|p| &p.0)).chain(s.held.furnaces.iter().map(|f| &f.0)).chain(s.held.taken.iter().map(|t| &t.0)).chain(s.players.iter().flat_map(|p| p.marks.death.iter().chain(p.marks.home.iter())));
        if let Some(b) = named.find(|b| !on(b)) {
            return Err(format!("the save names cell {} {} {} of face {} of body {}, which is not there", b.pos.x, b.pos.y, b.pos.z, b.face, b.body));
        }
        if let Some((c, _)) = s.water.iter().find(|(c, _)| !on(&Block { body: c.body(), face: c.face(), pos: glam::IVec3::new(c.i(), c.j(), 0) })) {
            return Err(format!("the save names water in column {} {} of face {} of body {}, which is not there", c.i(), c.j(), c.face(), c.body()));
        }
        if s.version < 10 {
            let deep: Vec<i32> = s.bodies.iter().map(|b| engine::world::deep_layers(b.0)).collect();
            for (b, _) in &mut s.edits {
                b.pos.z += deep[b.body as usize];
            }
            for (c, gaps) in &mut s.water {
                let d = deep[c.body() as usize];
                for g in gaps {
                    g.0 += d;
                    if g.1 != engine::liquid::OPEN {
                        g.1 += d;
                    }
                }
            }
        }
        use engine::blocks::{AIR, DELETED};
        for (id, name) in s.blocks.iter().filter(|b| !DELETED.contains(&(b.0, b.1.as_str()))) {
            if !BLOCKS.get(*id).is_some_and(|d| &d.name == name || d.was.contains(name)) {
                return Err(format!("block {id} was '{name}' in the save; data/blocks.toml no longer has it so"));
            }
        }
        // (a deleted block's cells are air, its stacks below empty slots)
        let deleted = |id: u16| DELETED.iter().any(|d| d.0 == id);
        s.edits.iter_mut().filter(|e| deleted(e.1)).for_each(|e| e.1 = AIR);
        // the items' ids by name (ADR 0074): an id of the save's table becomes this build's id of that name; a
        // deleted item's (`items::DELETED`) none, its stacks empty slots; an item that is a block now (the copper pipe, ADR
        // 0418) that block
        let ids: Vec<(u16, Option<u16>)> = s
            .held
            .items
            .iter()
            .filter_map(|(id, name)| match ITEMS.named(name).filter(|&n| n != engine::blocks::AIR) {
                Some(n) => Some(Ok((*id, Some(n)))),
                None if items::DELETED.contains(&name.as_str()) => Some(Ok((*id, None))),
                None => Some(Err(format!("item {id} was '{name}' in the save; data/items.toml no longer has it"))),
            })
            .collect::<Result<_, _>>()?;
        let Save { players, held, removed, rigid, .. } = &mut s;
        // a 15's furnaces had four slots (the second input), a later one's five (until the crucible's slot, ADR 0324): appended, empty
        for f in held.furnaces.iter_mut().filter(|f| (4..engine::furnace::SLOTS).contains(&f.1.slots.len())) {
            f.1.slots.resize(engine::furnace::SLOTS, None);
        }
        for slot in players.iter_mut().flat_map(|p| p.slots.iter_mut()).chain(held.piles.iter_mut().flat_map(|p| p.1.iter_mut())).chain(held.furnaces.iter_mut().flat_map(|f| f.1.slots.iter_mut())) {
            if slot.is_some_and(|st| deleted(st.item)) {
                *slot = None;
            }
            if let Some(st) = slot.as_mut().filter(|st| st.item >= ITEM_BASE) {
                match ids.iter().find(|m| m.0 == st.item).ok_or(format!("the save holds item {}, which its table does not name", st.item))?.1 {
                    Some(n) => st.item = n,
                    // the water a deleted container held (a full pouch, a pot of water) leaves the ledger as removed
                    None => *removed += slot.take().map_or(0, |st| st.payload as i64),
                }
            }
        }
        // the loose stacks and the bodies' cells too (the review, 2026-12-07: one deleted or unknown id among them, and a
        // client refuses the whole message that tells it of them)
        rigid.list.retain_mut(|b| {
            b.cells.iter_mut().filter(|c| deleted(**c)).for_each(|c| *c = AIR);
            let kept = b.loose.as_mut().is_none_or(|l| {
                if l.stack.item >= ITEM_BASE {
                    match ids.iter().find(|m| m.0 == l.stack.item).and_then(|m| m.1) {
                        Some(n) => l.stack.item = n,
                        None => {
                            *removed += l.stack.payload as i64;
                            return false;
                        }
                    }
                }
                !deleted(l.stack.item) && ITEMS.known(l.stack.item)
            });
            kept && b.cells.iter().any(|&c| c != AIR)
        });
        // a stack over its item's size (a smaller `stack` in data/items.toml) loads: the server re-packs it
        let known = |v: &[Slot]| v.iter().flatten().all(|s| ITEMS.known(s.item));
        if !players.iter().all(|p| known(&p.slots)) || !held.piles.iter().all(|p| [items::PILE_SLOTS, items::CHEST_SLOTS].contains(&p.1.len()) && known(&p.1)) || !held.furnaces.iter().all(|f| known(&f.1.slots)) {
            return Err("the save holds a stack of an unknown block".into());
        }
        held.items = ITEMS.table();
        // the cells name only known blocks: an id past the registry would index into the mesh's other bits
        let bad = s.edits.iter().map(|e| e.1).find(|&id| BLOCKS.get(id).is_none());
        if let Some(id) = bad {
            return Err(format!("the save holds block {id}, which data/blocks.toml does not have"));
        }
        Ok(s)
    }

    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        synced(&self.to_bytes(), &path.with_extension("tmp"), path)
    }

    /// Reads a save: one file (every version before region saves), or a region save's header and the region files it
    /// names (`Regions`).
    pub fn read(path: &Path) -> Result<Save, String> {
        let b = std::fs::read(path).map_err(|e| e.to_string())?;
        let Some(head) = b.strip_prefix(MAGIC) else { return Save::from_bytes(&b) };
        let (index, rest) = postcard::take_from_bytes::<Vec<(Region, u64)>>(head).map_err(|e| format!("the save's region index: {e}"))?;
        let dir = path.with_extension("regions");
        let mut edits = Vec::new();
        for (r, n) in &index {
            let f = dir.join(r.file(*n));
            let bytes = std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            edits.extend(postcard::from_bytes::<Vec<(Block, u16)>>(&bytes).map_err(|e| format!("{}: {e}", f.display()))?);
        }
        // (in `snapshot`'s order, so a save read back is the save written)
        edits.sort_unstable_by_key(|(b, _)| (b.body, b.face, b.pos.x, b.pos.y, b.pos.z));
        Save::parse(rest, edits, true)
    }
}

/// A save's rigid bodies and the flags of the tails after them: a 28 on writes the flags before the bodies, an older
/// one in the top bits (21 to 31) of their `next`, its ids kept below 2^21 then.
fn rigid_tail(version: u32, b: &[u8]) -> postcard::Result<((u32, engine::rigid::Bodies), &[u8])> {
    if version >= 28 {
        return postcard::take_from_bytes(b);
    }
    let (mut r, rest) = postcard::take_from_bytes::<engine::rigid::Bodies>(b)?;
    let flags = r.next & (!0 << 21);
    r.next &= !flags;
    Ok(((flags, r), rest))
}

/// A region save's header starts with these bytes; a single-file save (every version before) starts with its version.
const MAGIC: &[u8; 8] = b"TApeRgn1";
/// Chunks per region edge (a region is 128 m on a side).
pub const REGION: i32 = 4;

/// A region of edits (incremental saves, ADR 0466): a body's face's cube of `REGION`^3 level 0 chunks.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Region {
    pub body: u16,
    pub face: u8,
    pub pos: [i32; 3],
}

impl Region {
    pub fn of(k: engine::world::Key) -> Region {
        let p = k.pos.div_euclid(glam::IVec3::splat(REGION));
        Region { body: k.body, face: k.face, pos: p.to_array() }
    }
    /// Its file in the regions' folder as the save numbered `n` wrote it: a new name each save, so a header still on
    /// disk never names a file being written.
    fn file(&self, n: u64) -> String {
        format!("{}_{}_{}_{}_{}_{n:016x}.r", self.body, self.face, self.pos[0], self.pos[1], self.pos[2])
    }
}

/// An incremental save (ADR 0466): the header (the save without its edits), the regions written now, and every
/// region with edits by the number of the save that wrote its file. `<save>` is the header; `<save stem>.regions/`
/// the region files. Written regions first, the header last, then the files no header names are swept: a crash
/// anywhere leaves the last whole save.
pub struct Regions {
    pub head: Save,
    pub n: u64,
    pub fresh: Vec<(Region, Vec<(Block, u16)>)>,
    pub index: Vec<(Region, u64)>,
}

impl Regions {
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let dir = path.with_extension("regions");
        std::fs::create_dir_all(&dir)?;
        for (r, edits) in &self.fresh {
            let f = dir.join(r.file(self.n));
            synced(&postcard::to_allocvec(edits).expect("edits serialise"), &f.with_extension("tmp"), &f)?;
        }
        let mut b = MAGIC.to_vec();
        b.extend(postcard::to_allocvec(&self.index).expect("the index serialises"));
        b.extend(self.head.to_bytes());
        synced(&b, &path.with_extension("tmp"), path)?;
        let named: std::collections::HashSet<String> = self.index.iter().map(|(r, n)| r.file(*n)).collect();
        for e in std::fs::read_dir(&dir)?.flatten() {
            if !e.file_name().to_str().is_some_and(|f| named.contains(f)) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        Ok(())
    }
}

/// Writes `bytes` to `tmp`, syncs it, then renames it to `to`: on the disk before the rename, so a crash leaves
/// the old file or the new one, never half of one.
pub(crate) fn synced(bytes: &[u8], tmp: &Path, to: &Path) -> std::io::Result<()> {
    let mut f = std::fs::File::create(tmp)?;
    std::io::Write::write_all(&mut f, bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(tmp, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;

    // The tests below write a save in the layouts of 21 and older as a `Save21`; one of this version is
    // written in its own layout (`Save`), and every save read is looked at as a 21 (its two bodies as
    // `planet_n`, `map`, `moon_n`, `luna`).
    impl Save21 {
        fn to_bytes(&self) -> Vec<u8> {
            if self.version == VERSION { Save::from(self.clone()).to_bytes() } else { postcard::to_allocvec(self).unwrap() }
        }
    }

    impl From<Save> for Save21 {
        fn from(s: Save) -> Save21 {
            let Save { version, seed, bodies, blocks, edits, players, water, made, removed, sea_extra, tick, air, reaches, rain, held, gen, .. } = s;
            let [(planet_n, map), (moon_n, luna)] = bodies[..] else { panic!("two bodies: {bodies:?}") };
            Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen }
        }
    }

    /// A save read in any layout and of any generation (`Save::parse`): what its older layouts held.
    fn load(b: &[u8]) -> Result<Save21, String> {
        Save::parse(b, Vec::new(), false).map(Save21::from)
    }

    /// 22 keeps every body in a list (0163-n-bodies): three bodies read back as written, and its bytes are not
    /// a 21's.
    #[test]
    fn a_save_of_three_bodies_reads_back() {
        let s = Save { bodies: vec![(256, Some(0x5eed)), (64, Some(0x1a2a)), (32, None)], ..Save::from(save(VERSION, registry())) };
        assert_eq!(Save::from_bytes(&s.to_bytes()).unwrap(), s);
        assert!(postcard::from_bytes::<Save21>(&s.to_bytes()).map_or(true, |o| o.version != 21 && o.version != 20));
    }

    /// A save that names a cell on no body, a face it has not or a column past its edge is refused with words,
    /// not left to index past the world when it loads; a cell on it still reads.
    #[test]
    fn a_save_that_names_a_cell_off_its_body_is_refused() {
        let base = || Save::from(save(VERSION, registry()));
        let stone = BLOCKS.id("stone");
        let n = base().bodies[0].0;
        for b in [Block { body: 9, face: 2, pos: IVec3::new(1, 1, 1) }, Block { body: 0, face: 7, pos: IVec3::new(1, 1, 1) }, Block { body: 0, face: 2, pos: IVec3::new(n, 1, 1) }, Block { body: 0, face: 2, pos: IVec3::new(1, -1, 1) }] {
            let mut s = base();
            s.edits.push((b, stone));
            assert!(Save::from_bytes(&s.to_bytes()).is_err(), "{b:?}");
        }
        let mut s = base();
        s.edits.push((Block { body: 0, face: 2, pos: IVec3::new(1, 1, 1) }, stone));
        // (layers far under 0 are cells too)
        s.edits.push((Block { body: 0, face: 2, pos: IVec3::new(1, 1, -2000) }, stone));
        assert!(Save::from_bytes(&s.to_bytes()).is_ok());
    }

    /// The layouts of 22 to 27 of a world that was never broken load, their tails (the looks here) too; a 27 is written
    /// as it was. One with a fragment, a free state, a broken body's cell or a break on its way is refused, and says why.
    #[test]
    fn a_save_of_a_broken_planet_is_refused() {
        // the lists after `bodies` as those builds wrote them, what they hold cut down to a name
        type Lists = (Vec<String>, Vec<u16>, Vec<u16>, Option<u64>);
        let s = Save { looks: vec![("anna".into(), "ape yeti grey".into())], ..Save::from(save(VERSION, registry())) };
        let none: Lists = Default::default();
        let at = |version| Save { version, ..s.clone() };
        assert_eq!(at(27).to_bytes(), at(27).with(none.clone(), DevHeat::default()).to_bytes(), "the same bytes");
        for (version, bytes) in [
            (22, at(22).with((), ()).to_bytes()),
            (23, at(23).with(none.0.clone(), ()).to_bytes()),
            (24, at(24).with((none.0.clone(), none.1.clone()), ()).to_bytes()),
            (25, at(25).with((none.0.clone(), none.1.clone()), DevHeat::default()).to_bytes()),
            (26, at(26).with(none.clone(), DevHeat::default()).to_bytes()),
            (27, at(27).with(none.clone(), DevHeat::default()).to_bytes()),
        ] {
            assert_eq!(Save::from_bytes(&bytes).unwrap(), at(version));
        }
        let f = vec!["Terra fragment 1".to_string()];
        for bytes in [
            at(23).with(f.clone(), ()).to_bytes(),
            at(24).with((f.clone(), vec![2u16]), ()).to_bytes(),
            at(25).with((f.clone(), vec![2u16]), DevHeat::default()).to_bytes(),
            at(26).with((f.clone(), none.1.clone(), none.2.clone(), none.3), DevHeat::default()).to_bytes(),
            at(27).with((none.0.clone(), vec![0u16], none.2.clone(), none.3), DevHeat::default()).to_bytes(),
            at(27).with((none.0.clone(), none.1.clone(), vec![0u16], none.3), DevHeat::default()).to_bytes(),
            at(27).with((none.0.clone(), none.1.clone(), none.2.clone(), Some(30u64)), DevHeat::default()).to_bytes(),
        ] {
            let e = Save::from_bytes(&bytes).unwrap_err();
            assert_eq!(e, "this world's planet was broken by an older version; breaking was removed");
        }
    }

    /// 25 and later keep the dev heat gun's heat by cell and the fluid it owes (ADR 0361 amended), the tails after it still
    /// read; a 24, written without it, reads with none.
    #[test]
    fn a_save_keeps_the_dev_heat_and_a_24_reads_with_none() {
        let b = Block { body: 0, face: 4, pos: IVec3::new(255, 7, 90) };
        let dev_heat = (vec![(b, 1.5e9), (Block { face: 5, pos: IVec3::new(0, 7, 90), ..b }, 3.25)], vec![(2, 0.51), (3, 0.125)]);
        let s = Save { dev_heat, looks: vec![("anna".into(), "ape yeti grey".into())], ..Save::from(save(VERSION, registry())) };
        assert_eq!((VERSION, Save::from_bytes(&s.to_bytes()).unwrap()), (28, s.clone()));
        let old = Save { version: 24, ..s.clone() }.with([0u8; 2], ());
        assert_eq!(Save::from_bytes(&old.to_bytes()).unwrap(), Save { version: 24, dev_heat: DevHeat::default(), ..s });
    }

    /// A body id past 2^20 (some 20 h of belts) saves and loads as it was, its tails with it (the review, 2026-12-18:
    /// the tails' flags were bits of `next`, and a save past them panicked).
    #[test]
    fn a_save_with_body_ids_past_the_old_flags_round_trips() {
        let mut s = Save::from(save(VERSION, registry()));
        s.rigid.spawn(IVec3::ONE, vec![engine::blocks::BLOCKS.id("stone")], glam::DVec3::X * 100.0, glam::DQuat::IDENTITY, true);
        s.rigid.next = (1 << 22) | (1 << 20) | 5;
        let (a, b) = (Block { body: 0, face: 2, pos: IVec3::new(5, 6, 7) }, Block { body: 0, face: 2, pos: IVec3::new(25, 6, 7) });
        s.spans = vec![(a, b)];
        let back = Save::from_bytes(&s.to_bytes()).unwrap();
        assert_eq!((back.rigid.next, back.rigid.list.len(), back.spans), (s.rigid.next, 1, s.spans));
    }

    /// A 27 kept its tails' flags in `next`'s bits 21 to 31: one whose `next` is between 2^20 and 2^21 loads it whole.
    #[test]
    fn a_27_with_body_ids_past_2_20_loads_them() {
        let mut s = Save { version: 27, looks: vec![("anna".into(), "ape yeti grey".into())], ..Save::from(save(VERSION, registry())) };
        // a 27's bytes: the save up to its looks, then its bodies with no flag set
        let mut b = s.to_bytes();
        s.rigid.spawn(IVec3::ONE, vec![engine::blocks::BLOCKS.id("stone")], glam::DVec3::X * 100.0, glam::DQuat::IDENTITY, true);
        s.rigid.next = (1 << 20) + 3;
        b.extend(postcard::to_allocvec(&s.rigid).unwrap());
        let back = Save::from_bytes(&b).unwrap();
        assert_eq!((back.version, back.rigid.next, back.rigid.list.len()), (27, (1 << 20) + 3, 1));
    }

    /// The review of 3815b871: a saved heat cell of no body here, or off its body's grid, is dropped on reading (it
    /// would index past the bodies); the rest are kept.
    #[test]
    fn a_saved_heat_cell_of_no_body_is_dropped() {
        let ok = Block { body: 1, face: 5, pos: IVec3::new(31, 0, 4) };
        let bad = [Block { body: 7, ..ok }, Block { face: 6, ..ok }, Block { pos: IVec3::new(32, 0, 4), ..ok }, Block { pos: IVec3::new(0, -1, 4), ..ok }, Block { pos: IVec3::new(0, 0, -1), ..ok }];
        let cells = std::iter::once((ok, 5.0)).chain(bad.iter().map(|b| (*b, 1.0))).collect();
        let s = Save { dev_heat: (cells, Vec::new()), ..Save::from(save(VERSION, registry())) };
        assert_eq!(Save::from_bytes(&s.to_bytes()).unwrap().dev_heat.0, vec![(ok, 5.0)]);
    }

    /// The bug hunt of 2026-12-02 (S9): a save is checked as the wire is. What the melts owe of no fluid, or no number,
    /// is dropped (it indexed past the fluids' rows).
    #[test]
    fn a_save_is_checked_as_the_wire_is() {
        let fluids = engine::fluids::FLUIDS.now().rows.len() as u8;
        let owed = vec![(2, 0.5), (fluids, 0.5), (3, f64::NAN), (1, f64::INFINITY)];
        let s = Save { dev_heat: (Vec::new(), owed), ..Save::from(save(VERSION, registry())) };
        assert_eq!(Save::from_bytes(&s.to_bytes()).unwrap().dev_heat.1, vec![(2, 0.5)]);
    }

    fn save(version: u32, blocks: Vec<(u16, String)>) -> Save21 {
        let b = Block { body: 0, face: 1, pos: IVec3::new(3, 4, 5) };
        Save21 { version, seed: 9, planet_n: 256, moon_n: 32, blocks, edits: vec![(b, 0)], players: Vec::new(), water: Vec::new(), made: 0, removed: 0, sea_extra: 0, tick: 7, map: Some(0x5eed), air: None, reaches: Reaches::default(), luna: None, rain: Rain::default(), held: Held { items: if version >= 13 { ITEMS.table() } else { Vec::new() }, piles: Vec::new(), taken: Vec::new(), furnaces: Vec::new() }, gen: engine::world::GENERATION }
    }

    /// A hurt player in the vitals' layout of 16 and older, and the vitals it loads with: the same, thirst full.
    fn old_player() -> (Saved<Vitals16, (), ()>, Vitals) {
        let v = Vitals16 { health: 7, hunger: 3.5, clock: 11, dead: None };
        (Saved { name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, slots: items::ape(), water: 5, vitals: v.clone(), marks: (), journal: () }, v.into())
    }

    /// The same save in the layout of versions 6 and 7: no air.
    fn without_air(s: &Save21) -> Vec<u8> {
        let Save21 { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, .. } = s.clone();
        postcard::to_allocvec(&Save21::<Saved, Option<u64>, (), (), (), (), (), ()> { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air: (), reaches: (), luna: (), rain: (), held: (), gen: () }).unwrap()
    }

    /// A save of version 7 (before the live air) loads with its map and no air; this version keeps the air's
    /// state, and one with a state reads back with it.
    #[test]
    fn a_save_from_before_the_air_loads_and_this_one_keeps_it() {
        let s = save(VERSION, registry());
        let v7 = load(&without_air(&Save21 { version: 7, ..s.clone() })).expect("version 7 loads");
        assert_eq!((v7.version, v7.map, v7.air.is_none()), (7, Some(0x5eed), true));
        let a = engine::bake::air::State { t: 12.5, theta: vec![1.0; 8], vap: vec![2; 8], cloud: vec![0; 8], dirt: vec![0; 8], wind: vec![0.5; 4], tg: vec![3.0; 2], soil: vec![4; 2], snow: vec![0; 2], dirt_down: vec![0; 2], sea: 99 };
        let aired = Save21 { air: Some(a), ..s };
        assert_eq!(load(&aired.to_bytes()).unwrap(), aired);
    }

    /// A save written while block ids were 8 bits (ADR 0062) loads unchanged: postcard writes a u16 under 128
    /// as the same one byte, and no build had a block id over 29 then.
    #[test]
    fn a_save_with_8_bit_block_ids_loads() {
        let b = Block { body: 0, face: 1, pos: IVec3::new(3, 4, 5) };
        // (the blocks of that time: Luna's from 200 came later, and a u8 over 127 is not a u16's byte)
        let then: Vec<(u16, String)> = registry().into_iter().filter(|b| b.0 < 128).collect();
        let blocks: Vec<(u8, String)> = then.iter().map(|(id, n)| (*id as u8, n.clone())).collect();
        let stone = BLOCKS.id("stone");
        let player = ("ape".to_string(), [1.0f64, 2.0, 3.0], [1.0f32, 0.0, 0.0], false, vec![(stone as u8, 5u32)], 7u32, Vitals16::default());
        let old = (9u32, 9i32, 256i32, 32i32, blocks, vec![(b, stone as u8)], vec![player], Vec::<ColWater>::new(), 0i64, 0i64, 0i64, 7u64, Some(0x5eedu64), None::<engine::bake::air::State>, Reaches::default());
        let s = load(&postcard::to_allocvec(&old).unwrap()).expect("an 8-bit save loads");
        assert_eq!((s.edits.clone(), s.players[0].slots.clone()), (vec![(b, stone)], vec![Some(items::Stack::new(stone, 5))]));
        assert_eq!(s.blocks, then);
        let mut bad = Save21 { version: VERSION, ..s.clone() };
        bad.players[0].slots.push(Some(items::Stack::new(4000, 1)));
        assert!(load(&bad.to_bytes()).unwrap_err().contains("unknown block"));
    }

    /// A save from before the 192 m crust (ADR 0063) moves its cells and water up by the deep layers of
    /// each body; one of this version reads as written.
    #[test]
    fn a_save_from_before_the_deep_ground_moves_up() {
        let (n, m) = (1536, 32);
        assert_eq!((engine::world::deep_layers(n), engine::world::deep_layers(m)), (146, 0));
        let at = |body: u16, z: i32| Block { body, face: 1, pos: IVec3::new(3, 4, z) };
        let col = engine::liquid::Col::new(0, 1, 3, 4);
        let mut s = Save21 { planet_n: n, moon_n: m, edits: vec![(at(0, 70), 0), (at(1, 70), 0)], water: vec![(col, vec![(60, 62, 5), (70, engine::liquid::OPEN, 0)])], gen: 0, ..save(9, registry()) };
        let mut bytes = s.to_bytes();
        let n = bytes.len();
        assert_eq!(bytes.split_off(n - 9), vec![0; 9], "a 9 has no `luna` (a None's one byte), `rain` (three: none, none, 0), `held` (four empty lists) nor `mantle` (false)");
        let old = load(&bytes).unwrap();
        assert_eq!(old.edits, vec![(at(0, 216), 0), (at(1, 70), 0)]);
        assert_eq!(old.water, vec![(col, vec![(206, 208, 5), (216, engine::liquid::OPEN, 0)])]);
        (s.version, s.held.items) = (VERSION, ITEMS.table());
        assert_eq!(load(&s.to_bytes()).unwrap(), s);
    }

    /// A save reads back as written; one from the world of 0.5 m blocks is refused, and says why.
    #[test]
    fn a_save_reads_back_and_an_older_world_is_refused() {
        let s = save(VERSION, registry());
        assert_eq!(load(&s.to_bytes()).unwrap(), s);
        let old = load(&save(3, registry()).to_bytes()).unwrap_err();
        assert!(old.contains("0.5 m"), "{old}");
    }

    /// A save of version 4 (before health and hunger) loads, its players at full health and hunger; a player
    /// that is hurt, hungry or dead comes back so from a save of this version.
    #[test]
    fn a_save_from_before_vitals_loads_at_full_health() {
        let p4 = SavedV4 { name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, inv: vec![(2, 5)], water: 7 };
        let s = save(VERSION, registry());
        let old = Save21::<SavedV4, (), (), (), (), (), (), ()> {
            version: 4, seed: s.seed, planet_n: s.planet_n, moon_n: s.moon_n, blocks: s.blocks.clone(), edits: s.edits.clone(), players: vec![p4],
            water: Vec::new(), made: 0, removed: 0, sea_extra: 0, tick: 7, map: (), air: (), reaches: (), luna: (), rain: (), held: (), gen: (),
        };
        let back = load(&postcard::to_allocvec(&old).unwrap()).expect("version 4 loads");
        assert_eq!((back.version, back.map), (4, None), "an old save keeps its version and its noise land");
        assert_eq!((back.players[0].name.as_str(), back.players[0].water, &back.players[0].vitals), ("ape", 7, &Vitals::default()));
        assert_eq!(back.edits, s.edits);
        let hurt = Vitals { health: 3, hunger: 0.25, clock: 17, dead: Some("ape fell 30 m".into()) };
        let mut now = back.clone();
        (now.version, now.players[0].vitals) = (VERSION, hurt.clone());
        assert_eq!(load(&now.to_bytes()).unwrap().players[0].vitals, hurt);
    }

    /// A save of version 5 (before the bake) loads on its noise land; this version keeps its map's hash.
    #[test]
    fn a_save_from_before_the_bake_keeps_its_noise_land() {
        let s = save(VERSION, registry());
        let Save21 { seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, .. } = s.clone();
        let v5 = Save21::<Saved, (), (), (), (), (), (), ()> { version: 5, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map: (), air: (), reaches: (), luna: (), rain: (), held: (), gen: () };
        let back = load(&postcard::to_allocvec(&v5).unwrap()).expect("version 5 loads");
        assert_eq!((back.map, back.edits.clone()), (None, s.edits.clone()));
        assert_eq!(load(&s.to_bytes()).unwrap().map, Some(0x5eed));
    }

    /// Version 6 was two layouts on two branches: without a map it has ADR 0041's coordinates and stays a 6; with
    /// a map it is from before them and reads as a 5, so `Server::from_save` moves its players.
    #[test]
    fn the_two_saves_of_version_6_are_told_apart() {
        let s = save(6, registry());
        let baked = load(&without_air(&s)).expect("a 6 with a map loads");
        assert_eq!((baked.version, baked.map), (5, Some(0x5eed)));
        let Save21 { seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, .. } = s;
        let bare = Save21::<Saved, (), (), (), (), (), (), ()> { version: 6, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map: (), air: (), reaches: (), luna: (), rain: (), held: (), gen: () };
        let moved = load(&postcard::to_allocvec(&bare).unwrap()).expect("a 6 without a map loads");
        assert_eq!((moved.version, moved.map), (6, None));
    }

    /// The reaches' open water (W5, ADR 0059) is kept: what each took in and the rain that came, so the count
    /// holds across a reload; a save of version 7, from before them, loads with none.
    #[test]
    fn the_reaches_water_is_kept_and_a_version_7_still_loads() {
        let mut s = save(VERSION, registry());
        s.reaches = (5, vec![(3, -40), (17, 12)]);
        assert_eq!(load(&s.to_bytes()).unwrap().reaches, s.reaches);
        let v7 = load(&without_air(&Save21 { version: 7, ..s })).expect("version 7 loads");
        assert_eq!((v7.version, v7.map, v7.reaches), (7, Some(0x5eed), Reaches::default()));
    }

    /// A save of version 8 (W3's live air, ADR 0060, before the reaches) loads with its air and no reaches.
    #[test]
    fn a_version_8_loads_with_its_air() {
        let Save21 { seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, .. } = save(VERSION, registry());
        let a = engine::bake::air::State { t: 12.5, theta: vec![1.0; 8], vap: vec![2; 8], cloud: vec![0; 8], dirt: vec![0; 8], wind: vec![0.5; 4], tg: vec![3.0; 2], soil: vec![4; 2], snow: vec![0; 2], dirt_down: vec![0; 2], sea: 99 };
        let v8 = Save21::<Saved, Option<u64>, Option<engine::bake::air::State>, (), (), (), (), ()> { version: 8, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air: Some(a.clone()), reaches: (), luna: (), rain: (), held: (), gen: () };
        let back = load(&postcard::to_allocvec(&v8).unwrap()).expect("version 8 loads");
        assert_eq!((back.version, back.map, back.air, back.reaches), (8, Some(0x5eed), Some(a), Reaches::default()));
    }

    /// A save of version 9 or 10 (before Luna's bake, ADR 0070) loads with Luna on its hills; this version names
    /// Luna's map and reads back with it.
    #[test]
    fn a_version_9_or_10_keeps_luna_on_its_hills() {
        for version in [9, 10] {
            let Save21 { seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, .. } = save(VERSION, registry());
            let reaches: Reaches = (5, vec![(2, 3)]);
            let old = Save21::<Saved, Option<u64>, Option<engine::bake::air::State>, Reaches, (), (), (), ()> { version, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air: None, reaches: reaches.clone(), luna: (), rain: (), held: (), gen: () };
            let back = load(&postcard::to_allocvec(&old).unwrap()).unwrap_or_else(|e| panic!("version {version} loads: {e}"));
            assert_eq!((back.version, back.map, back.reaches, back.luna), (version, Some(0x5eed), reaches, None));
        }
        let now = Save21 { luna: Some(0x1a2a), ..save(VERSION, registry()) };
        assert_eq!(load(&now.to_bytes()).unwrap().luna, Some(0x1a2a));
        // W6's builds before the merge wrote version 10 with `luna` on the old crust: refused, not read as W4's 10
        let branch = Save21 { version: 10, luna: Some(0x1a2a), ..save(VERSION, registry()) };
        assert!(load(&branch.to_bytes()).is_err());
    }

    /// 12 keeps the reaches' rain, the air's job back but not shown yet and the water's steps (W5); an 11
    /// loads with none of them.
    #[test]
    fn the_rain_is_kept_and_a_version_11_loads_without_it() {
        let mut s = save(VERSION, registry());
        s.rain = (vec![(3, 40), (9, -2)], None, 1234);
        assert_eq!(load(&s.to_bytes()).unwrap().rain, s.rain);
        let Save21 { seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, .. } = s;
        let v11 = Save21::<Saved, Option<u64>, Option<engine::bake::air::State>, Reaches, Option<u64>, (), (), ()> { version: 11, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain: (), held: (), gen: () };
        let back = load(&postcard::to_allocvec(&v11).unwrap()).expect("version 11 loads");
        assert_eq!((back.version, back.map, back.rain), (11, Some(0x5eed), Rain::default()));
    }

    /// The reed block is gone (2026-12-07): a save that holds one loads, air in its cell, its stacks gone.
    #[test]
    fn a_save_with_a_deleted_block_loads_it_as_air() {
        let b = Block { body: 0, face: 2, pos: IVec3::new(5, 6, 7) };
        let mut blocks = registry();
        blocks.push((21, "reed".into()));
        let mut s = save(VERSION, blocks);
        s.edits = vec![(b, 21)];
        s.held.piles = vec![(b, vec![Some(items::Stack::new(21, 3)); items::PILE_SLOTS])];
        let back = load(&s.to_bytes()).unwrap();
        assert!(back.held.piles[0].1.iter().all(|s| s.is_none()));
        assert_eq!(back.edits, vec![(b, 0)]);
        // the bodies' too (the review, 2026-12-07): its cell of a body air, a body of it alone and its loose stack gone, and
        // a loose item mapped by its name, one the table does not name gone
        let stone = engine::blocks::BLOCKS.id("stone");
        let flint = ITEMS.named("flint").unwrap();
        let (at, rot) = (glam::DVec3::X * 100.0, glam::DQuat::IDENTITY);
        let mut s: Save = s.into();
        s.held.items = vec![(60001, "flint".into())];
        s.rigid.spawn(IVec3::new(2, 1, 1), vec![21, stone], at, rot, true);
        s.rigid.spawn(IVec3::ONE, vec![21], at, rot, true);
        for item in [21, stone, 60001, 60002] {
            let l = engine::rigid::Loose { stack: items::Stack::new(stone, 1), size: glam::DVec3::splat(0.3), kg: 1.0, wait: (0, 0), mark: 0 };
            let id = s.rigid.spawn_loose(l, at, rot, glam::DVec3::ZERO, glam::DVec3::ZERO);
            let b = s.rigid.list.iter_mut().find(|b| b.id == id).unwrap();
            b.loose.as_mut().unwrap().stack.item = item;
        }
        let back = Save::from_bytes(&s.to_bytes()).unwrap().rigid.list;
        assert_eq!(back.iter().filter(|b| b.loose.is_none()).map(|b| b.cells.clone()).collect::<Vec<_>>(), [vec![0, stone]]);
        assert_eq!(back.iter().filter_map(|b| b.loose.map(|l| l.stack.item)).collect::<Vec<_>>(), [stone, flint]);
    }

    /// The brazier and the sundial are gone too (ADR 0422, 2026-12-09): a save of the day before that holds them loads,
    /// air in their cells, their stacks gone (it was refused: "data/blocks.toml no longer has it so").
    #[test]
    fn a_save_with_a_brazier_or_a_sundial_loads_them_as_air() {
        let (a, b) = (Block { body: 0, face: 2, pos: IVec3::new(5, 6, 7) }, Block { body: 0, face: 2, pos: IVec3::new(5, 6, 8) });
        let mut blocks = registry();
        blocks.extend([(754, "brazier".into()), (776, "sundial".into())]);
        let mut s = save(VERSION, blocks);
        s.edits = vec![(a, 754), (b, 776)];
        s.held.piles = vec![(a, vec![Some(items::Stack::new(776, 1)); items::PILE_SLOTS])];
        let back = load(&s.to_bytes()).unwrap();
        assert_eq!(back.edits, vec![(a, 0), (b, 0)]);
        assert!(back.held.piles[0].1.iter().all(|s| s.is_none()));
    }

    /// A block renamed in data (moon dust became regolith, W0) keeps its id: a save under the old name loads.
    #[test]
    fn a_save_with_a_renamed_block_loads() {
        let old: Vec<(u16, String)> = registry().into_iter().map(|(id, n)| (id, if n == "regolith" { "moon dust".into() } else { n })).collect();
        assert!(old.iter().any(|b| b.1 == "moon dust"));
        assert!(load(&save(VERSION, old).to_bytes()).is_ok());
        assert!(load(&save(VERSION, vec![(7, "cheese".to_string())]).to_bytes()).is_err(), "an unknown name is still refused");
    }

    /// 13 keeps slots, the items' names and the piles (ADR 0074): an item's id is mapped by its name, so a save
    /// whose items had other ids loads; an unknown name is refused; a 12 loads its counts as stacks.
    #[test]
    fn slots_and_piles_are_kept_and_items_are_found_by_name() {
        use items::Stack;
        let (stone, basket) = (BLOCKS.id("snow"), ITEMS.named("basket").unwrap());
        let p = |slots: Vec<Slot>| Saved { name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, slots, water: 0, vitals: Vitals::default(), marks: Marks::default(), journal: Vec::new() };
        let mut slots = items::ape();
        (slots[0], slots[1]) = (Some(Stack::new(stone, 5)), Some(Stack::new(basket + 7, 1)));
        let cell = Block { body: 0, face: 2, pos: IVec3::new(1, 2, 3) };
        let held = Held { items: vec![(basket + 7, "basket".into())], piles: vec![(cell, vec![Some(Stack::new(basket + 7, 1)), None, None, None])], taken: vec![(cell, 3)], furnaces: Vec::new() };
        let s = Save21 { players: vec![p(slots)], held, ..save(VERSION, registry()) };
        let back = load(&s.to_bytes()).expect("loads");
        assert_eq!((back.players[0].slots[1], back.held.piles[0].1[0]), (Some(Stack::new(basket, 1)), Some(Stack::new(basket, 1))));
        assert_eq!(back.held.items, ITEMS.table());
        let gone = Save21 { held: Held { items: vec![(basket + 7, "sledge".into())], ..s.held.clone() }, ..s.clone() };
        assert!(load(&gone.to_bytes()).unwrap_err().contains("sledge"));
        // a 12: counts
        let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, .. } = s;
        let old = SavedV12 { name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, inv: vec![(stone, 70)], water: 0, vitals: Vitals16::default() };
        let v12: Old = Save21 { version: 12, seed, planet_n, moon_n, blocks, edits, players: vec![old], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held: (), gen: () };
        let back = load(&postcard::to_allocvec(&v12).unwrap()).expect("version 12 loads");
        assert_eq!((back.version, back.players[0].slots.clone()), (12, vec![Some(Stack::new(stone, 64)), Some(Stack::new(stone, 6))]));
    }

    /// 14 keeps the pick-ups taken (ADR 0082); a 13 loads with none taken.
    #[test]
    fn the_pick_ups_taken_are_kept_and_a_13_has_none() {
        let cell = Block { body: 0, face: 2, pos: IVec3::new(1, 2, 3) };
        let mut s = save(VERSION, registry());
        s.held.taken = vec![(cell, 3)];
        assert_eq!(load(&s.to_bytes()).expect("loads").held.taken, vec![(cell, 3)]);
        let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = s;
        let (p, v) = old_player();
        let v13 = Save21 { version: 13, seed, planet_n, moon_n, blocks, edits, players: vec![p], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held: Held13 { items: held.items, piles: held.piles }, gen: () };
        let back = load(&postcard::to_allocvec(&v13).unwrap()).expect("version 13 loads");
        assert_eq!((back.version, back.held.taken, &back.players[0].vitals), (13, Vec::new(), &v));
    }

    /// 15 keeps the furnaces (ADR 0141), their items mapped by name as the slots'; a 14 loads with none.
    #[test]
    fn the_furnaces_are_kept_and_a_14_has_none() {
        let (cell, ingot) = (Block { body: 0, face: 2, pos: IVec3::new(1, 2, 3) }, ITEMS.named("copper ingot").unwrap());
        let mut s = save(VERSION, registry());
        let mut f = engine::furnace::Furnace { heat: 900.5, burn: 3.25, flame: 1150.0, work: 1.5, doing: Some("copper from gravel".into()), choice: Some("cast pick head".into()), ..Default::default() };
        f.slots[3] = Some(items::Stack::new(ingot, 2));
        s.held.furnaces = vec![(cell, f)];
        assert_eq!(load(&s.to_bytes()).expect("loads"), s);
        let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = s;
        let (p, v) = old_player();
        let v14 = Save21 { version: 14, seed, planet_n, moon_n, blocks, edits, players: vec![p], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held: Held14 { items: held.items, piles: held.piles, taken: vec![(cell, 4)] }, gen: () };
        let back = load(&postcard::to_allocvec(&v14).unwrap()).expect("version 14 loads");
        assert_eq!((back.version, back.held.taken, back.held.furnaces, &back.players[0].vitals), (14, vec![(cell, 4)], Vec::new(), &v));
    }

    /// 16 keeps a furnace's second input (ADR 0142); a 15's furnaces had four slots and load with
    /// that one empty, all they held where it was.
    #[test]
    fn a_15s_furnaces_load_with_their_second_input_empty() {
        let (cell, gravel, ingot) = (Block { body: 0, face: 2, pos: IVec3::new(1, 2, 3) }, ITEMS.named("copper gravel").unwrap(), ITEMS.named("copper ingot").unwrap());
        let mut s = save(15, registry());
        let old = vec![Some(items::Stack::new(gravel, 2)), None, None, Some(items::Stack::new(ingot, 1))];
        s.held.furnaces = vec![(cell, engine::furnace::Furnace { slots: old.clone(), heat: 700.0, doing: Some("copper from gravel".into()), ..Default::default() })];
        // (its players in the vitals' old layout)
        let Save21 { version, seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = s;
        let (p, v) = old_player();
        let v15: Was<Saved<Vitals16, (), ()>> = Save21 { version, seed, planet_n, moon_n, blocks, edits, players: vec![p], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: () };
        let back = load(&postcard::to_allocvec(&v15).unwrap()).expect("version 15 loads");
        assert_eq!(back.players[0].vitals, v);
        let f = &back.held.furnaces[0].1;
        assert_eq!((back.version, f.slots.len(), &f.slots[..4], f.slots[engine::furnace::IN2], f.heat), (15, engine::furnace::SLOTS, &old[..], None, 700.0));
        assert!(VERSION > 15);
    }

    /// [draft] several inputs and outputs: a save's furnace of six slots (before the third input and the two more outputs)
    /// loads with nine, all it held where it was, and runs its work into the new out slot.
    #[test]
    fn a_six_slot_furnace_loads_with_nine_and_works() {
        let (cell, id) = (Block { body: 0, face: 2, pos: IVec3::new(1, 2, 3) }, |n: &str| ITEMS.named(n).unwrap());
        let mut s = Save::from(save(VERSION, registry()));
        let old = vec![Some(items::Stack::new(id("water bucket"), 1)), None, None, None, Some(items::Stack::new(id("crushed galena"), 2)), None];
        s.held.furnaces = vec![(cell, engine::furnace::Furnace { slots: old.clone(), ..Default::default() })];
        let mut back = Save::from_bytes(&s.to_bytes()).expect("it loads");
        let f = &mut back.held.furnaces[0].1;
        assert_eq!((f.slots.len(), &f.slots[..6]), (engine::furnace::SLOTS, &old[..]));
        let reactor = engine::recipes::RECIPES.furnace(BLOCKS.id("chemical reactor")).unwrap();
        (0..20 * 80).for_each(|_| drop(f.step(reactor, &engine::recipes::RECIPES, 0.05, 1.0)));
        assert_eq!(f.slots[engine::furnace::OUT2], Some(items::Stack::new(id("lead ingot"), 1)), "{f:?}");
    }

    /// 17 kept a player's thirst (ADR 0145, gone 2026-11-30); a 16, from before it, loads its players as they were.
    #[test]
    fn a_16s_players_load_as_they_were() {
        let old = Vitals16 { health: 7, hunger: 3.5, clock: 11, dead: None };
        let p = Saved { name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, slots: items::ape(), water: 5, vitals: old.clone(), marks: (), journal: () };
        let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = save(16, registry());
        let v16: Was<Saved<Vitals16, (), ()>> = Save21 { version: 16, seed, planet_n, moon_n, blocks, edits, players: vec![p], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: () };
        let back = load(&postcard::to_allocvec(&v16).unwrap()).expect("version 16 loads");
        let v = &back.players[0].vitals;
        assert_eq!((back.version, v.health, v.hunger, v.clock, back.players[0].water), (16, 7, 3.5, 11, 5));
    }

    /// 18 keeps each player's death mark and sleeping place (draft death's cost); a 17 loads its players as they
    /// were with neither (they wake at the spawn), and so does every older one through the 17's mapping.
    #[test]
    fn a_17s_players_load_with_no_marks_and_this_version_keeps_them() {
        let hurt = Vitals { health: 7, ..Vitals::default() };
        let p = Saved { name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, slots: items::ape(), water: 5, vitals: hurt.clone(), marks: (), journal: () };
        let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = save(17, registry());
        let v17: Was<Saved<Vitals, (), ()>> = Save21 { version: 17, seed, planet_n, moon_n, blocks, edits, players: vec![p], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: () };
        let back = load(&postcard::to_allocvec(&v17).unwrap()).expect("version 17 loads");
        assert_eq!((back.version, &back.players[0].vitals, back.players[0].water, &back.players[0].marks), (17, &hurt, 5, &Marks::default()));
        let mut now = back.clone();
        now.version = VERSION;
        let (death, home) = (Block { body: 1, face: 3, pos: IVec3::new(4, 5, 6) }, Block { body: 0, face: 2, pos: IVec3::new(7, 8, 9) });
        now.players[0].marks = Marks { death: vec![death, Block { pos: death.pos + IVec3::Z, ..death }], home: Some(home) };
        assert_eq!(load(&now.to_bytes()).unwrap().players[0].marks, now.players[0].marks);
        // the 16 and older paths too
        let (old, _) = old_player();
        let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = save(16, registry());
        let v16: Was<Saved<Vitals16, (), ()>> = Save21 { version: 16, seed, planet_n, moon_n, blocks, edits, players: vec![old], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: () };
        assert_eq!(load(&postcard::to_allocvec(&v16).unwrap()).unwrap().players[0].marks, Marks::default());
    }

    /// 20 says whether the planet's grid goes down through the mantle (ADR 0152) and keeps it; a 19, from before,
    /// loads without one, all it held as it was.
    #[test]
    fn a_19_loads_without_the_mantle_and_this_version_keeps_it() {
        let deep = Save21 { gen: 1, ..save(VERSION, registry()) };
        assert_eq!(load(&deep.to_bytes()).unwrap().gen, 1);
        let Save21 { seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = deep.clone();
        let v19: Was<Saved> = Save21 { version: 19, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: () };
        let back = load(&postcard::to_allocvec(&v19).unwrap()).expect("version 19 loads");
        assert_eq!(back, Save21 { version: 19, gen: 0, ..deep });
    }

    /// 21 keeps the world's generation (`Body::gen`, ADR 0160-generation-number-and-arc-basalt) and a new save
    /// round-trips it; a 20, which said only whether the planet has the mantle, loads as generation 1 with it and
    /// 0 without, all else as it was.
    #[test]
    fn a_20_loads_as_generation_1_or_0_and_this_version_keeps_the_generation() {
        for gen in [2, 3] {
            let s = Save21 { gen, ..save(VERSION, registry()) };
            assert_eq!(load(&s.to_bytes()).unwrap(), s, "generation {gen}");
        }
        let new = Save21 { gen: engine::world::GENERATION, ..save(VERSION, registry()) };
        for mantle in [true, false] {
            let Save21 { seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = new.clone();
            let v20: Save21<Saved, Option<u64>, Option<engine::bake::air::State>, Reaches, Option<u64>, Rain, Held, bool> = Save21 { version: 20, seed, planet_n, moon_n, blocks, edits, players, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: mantle };
            let back = load(&postcard::to_allocvec(&v20).unwrap()).expect("version 20 loads");
            assert_eq!(back, Save21 { version: 20, gen: mantle as u8, ..new.clone() }, "a 20 with the mantle {mantle}");
        }
    }

    /// A save of a generation newer than this build's is refused, not loaded on other ground (the client and
    /// the bot ask the same `engine::world::known_generation` of a welcome).
    #[test]
    fn a_world_of_a_newer_generation_is_refused_with_update_the_game() {
        let newer = engine::world::GENERATION + 1;
        let e = Save::from_bytes(&Save21 { gen: newer, ..save(VERSION, registry()) }.to_bytes()).expect_err("a newer generation refused");
        assert!(e.contains(&format!("generation {newer}")) && e.contains("update the game"), "{e}");
        assert!(engine::world::known_generation(engine::world::GENERATION).is_ok());
    }

    /// A save of a generation before `world::OLDEST` (ADR 0470: its maps are no longer baked) is refused with words, in
    /// this layout and in a 21's, which read as before; the oldest generation played still loads.
    #[test]
    fn a_world_of_a_dropped_generation_is_refused_made_by_an_older_build() {
        use engine::world::OLDEST;
        for s in [Save21 { gen: OLDEST - 1, ..save(VERSION, registry()) }, Save21 { version: 21, gen: 4, ..save(21, registry()) }] {
            let gen = s.gen;
            assert!(load(&s.to_bytes()).is_ok(), "the layout of {} reads", s.version);
            assert_eq!(Save::from_bytes(&s.to_bytes()).unwrap_err(), format!("made by an older build: generation {gen} is no longer played"));
        }
        assert_eq!(Save::from_bytes(&Save21 { gen: OLDEST, ..save(VERSION, registry()) }.to_bytes()).unwrap().gen, OLDEST);
    }

    /// 19 keeps each player's journal (draft ADR journal-data); an 18 loads its players as they were with every
    /// entry unknown, and so does every older path (a 17, a 16, a 12 before slots).
    #[test]
    fn an_18s_players_load_with_an_empty_journal_and_this_version_keeps_it() {
        use engine::journal::State;
        let marks = Marks { death: Vec::new(), home: Some(Block { body: 0, face: 2, pos: IVec3::new(7, 8, 9) }) };
        let p = Saved { name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, slots: items::ape(), water: 5, vitals: Vitals::default(), marks: marks.clone(), journal: () };
        let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = save(18, registry());
        let v18: Was<Saved<Vitals, Marks, ()>> = Save21 { version: 18, seed, planet_n, moon_n, blocks, edits, players: vec![p], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: () };
        let back = load(&postcard::to_allocvec(&v18).unwrap()).expect("version 18 loads");
        assert_eq!((back.version, &back.players[0].marks, back.players[0].water, back.players[0].journal.is_empty()), (18, &marks, 5, true));
        let mut now = back.clone();
        now.version = VERSION;
        now.players[0].journal = vec![("flint".into(), State::Known), ("workbench".into(), State::Noticed)];
        assert_eq!(load(&now.to_bytes()).unwrap().players[0].journal, now.players[0].journal);
        // the older paths
        let p = Saved { name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, slots: items::ape(), water: 5, vitals: Vitals::default(), marks: (), journal: () };
        let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = save(17, registry());
        let v17: Was<Saved<Vitals, (), ()>> = Save21 { version: 17, seed, planet_n, moon_n, blocks, edits, players: vec![p], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: () };
        assert!(load(&postcard::to_allocvec(&v17).unwrap()).unwrap().players[0].journal.is_empty());
        let (old, _) = old_player();
        let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, .. } = save(16, registry());
        let v16: Was<Saved<Vitals16, (), ()>> = Save21 { version: 16, seed, planet_n, moon_n, blocks, edits, players: vec![old], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held, gen: () };
        assert!(load(&postcard::to_allocvec(&v16).unwrap()).unwrap().players[0].journal.is_empty());
        let Save21 { seed, planet_n, moon_n, blocks, edits, water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, .. } = save(12, registry());
        let v12: Old = Save21 { version: 12, seed, planet_n, moon_n, blocks, edits, players: vec![SavedV12 { name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, inv: vec![(2, 5)], water: 0, vitals: Vitals16::default() }], water, made, removed, sea_extra, tick, map, air, reaches, luna, rain, held: (), gen: () };
        assert!(load(&postcard::to_allocvec(&v12).unwrap()).unwrap().players[0].journal.is_empty());
    }
}
