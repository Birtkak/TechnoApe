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

/// A save of 21 or older holds a world of a generation no longer played (ADR 0470): refused unread, by its version.
/// A save keeps the version it was read as until it is written again. 22 keeps every body's columns and map as a list
/// in `data/bodies.toml`'s row order (0163-n-bodies).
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

/// A save of this version (27, and 26).
/// `Save<[u8; 2]>` is 25, `Save<[u8; 2], ()>` 24, `Save<[u8; 1], ()>` 23, `Save<(), ()>` 22 (`()` is no bytes).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Save<P = [u8; 4], H = DevHeat> {
    pub version: u32,
    pub seed: i32,
    /// Every body's columns per face edge and the hash of the baked map it stands on (None: noise alone), in row order.
    pub bodies: Vec<(i32, Option<u64>)>,
    /// The empty lists of a broken planet's pieces: 0s, the bytes older builds read and wrote.
    pub pieces: P,
    /// Every registered block as (id, name) when saved: ids must keep their names (ADR 0013).
    pub blocks: Vec<(u16, String)>,
    /// Every edited cell, sorted, so one state always gives the same file.
    pub edits: Vec<(Block, u16)>,
    /// Sorted by name.
    pub players: Vec<Saved>,
    /// Every stored column's water, sorted, and what creative put in and took out (ADR 0020).
    pub water: Vec<ColWater>,
    pub made: i64,
    pub removed: i64,
    /// What the open sea took in (`Liquids::sea_extra`).
    pub sea_extra: i64,
    /// The world's age in ticks: the sky's clock (ADR 0022).
    pub tick: u64,
    /// The live air grid's state (W3, `engine::weather`); None on the noise land.
    pub air: Option<engine::bake::air::State>,
    /// The river reaches' open water (W5).
    pub reaches: Reaches,
    pub rain: Rain,
    pub held: Held,
    /// The world's generation (`Body::gen`).
    pub gen: u8,
    /// The dev heat gun's heat by cell, J over the place's rest, and the fluid its melts still owe by kind, units
    /// (`Server::dev_heat`, `Server::dev_owed`; ADR 0361 amended); none before 25.
    pub dev_heat: H,
    /// Heat of stored fluids off their rest and what froze (lava basics, draft): bytes after the layout, written only
    /// when there is any.
    #[serde(skip)]
    pub heat: Heat,
    /// What reactions boiled off and edits pushed out of a full gap, by fluid, and frozen blocks awaiting their cell
    /// (liquids.md step 4, draft): a second tail, written only when there is any.
    #[serde(skip)]
    pub booked: Booked,
    /// The fluid of each heat, in order (water's phases share a floor): a third tail, written only when there is any.
    #[serde(skip)]
    pub kinds: Vec<u8>,
    /// The volcanoes' chambers and the lava they poured (`Liquids::chambers`, `Liquids::erupted`; draft): a fourth
    /// tail, written only when there is any.
    #[serde(skip)]
    pub chambers: Chambers,
    /// Frozen rock short of a block held by a column (`Liquids::crust`: (column, fluid, floor, units)): a fifth tail,
    /// written (with the four before it) only when there is any.
    #[serde(skip)]
    pub crust: Vec<(engine::liquid::Col, u8, i32, i64)>,
    /// Snow in eighths (ADR 0189, `engine::snow::State`: live columns, packed blocks, what it still owes the air): a
    /// sixth tail, written only when there is any.
    #[serde(skip)]
    pub snow: engine::snow::State,
    /// Ground water off its rest (ADR 0190: `Liquids::ground_extra`, `Liquids::rim`, touched cells): a seventh tail,
    /// written only when there is any.
    #[serde(skip)]
    pub ground: GroundTail,
    /// Each stored water column's generated share as counted (`Liquids::gens`, in `water`'s order): an eighth tail,
    /// written only when columns are stored.
    #[serde(skip)]
    pub gens: Vec<i64>,
    /// Every player's look by name (ADR 0212: `ape <species> <colour>`), sorted: a ninth tail, written only when there
    /// is any; each player gets its first look again on join.
    #[serde(skip)]
    pub looks: Vec<(String, String)>,
    /// The rigid bodies (ADR 0226): a tenth tail, written only when there is any.
    #[serde(skip)]
    pub rigid: engine::rigid::Bodies,
    /// The water cycle's coarse land (ADR 0236 stage 3, `hydro::State`: ground water, river cell stores, lake volume):
    /// an eleventh tail, written only in a water-cycle world.
    #[serde(skip)]
    pub land: Option<engine::hydro::State>,
    /// Scars on the bodies' land (ADR 0351): after the rigid bodies and loose stacks, flagged by `SCARS_BIT`.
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
    /// The electric stores' charge (ADR 0438), J by cell, flagged by `CHARGE_BIT`; written only when a store holds any.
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
    /// Each casing's heat (C) by cell, and each vacuum pump's pressure (Pa) ([draft], `server::cooling`), flagged by
    /// `COOLING_BIT`; without it casings start at the air's heat.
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

/// The rain each reach holds (`Liquids::rain_held`), an air job back but not shown (`Weather::pending`), and the
/// water's steps (`Liquids::steps`, once a second, as a running server).
pub type Rain = (Vec<(u32, i64)>, Option<(u64, engine::weather::View)>, u64);

/// The rain brought into the reaches, and what each reach's open water took in (`Liquids::rained`,
/// `Liquids::reach_extra`).
pub type Reaches = (i64, Vec<(u32, i64)>);

/// What a save keeps of items: the (id, name) of every item that is not a block when saved, and
/// every pile on the ground, sorted by cell.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Held {
    pub items: Vec<(u16, String)>,
    /// The piles on the ground, then the chests' slots (lane C: a list `items::CHEST_SLOTS` long is a chest's, one
    /// `PILE_SLOTS` long a pile's; so a save kept its layout and version).
    pub piles: Vec<(Block, Vec<Slot>)>,
    /// The pick-ups taken (ADR 0082): the cell each lay in and the year, sorted by cell.
    pub taken: Vec<(Block, u32)>,
    /// The furnaces (ADR 0141), sorted by cell.
    pub furnaces: Vec<(Block, engine::furnace::Furnace)>,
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

/// A player the save remembers, found again by name on `Hello`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Saved {
    pub name: String,
    pub pos: [f64; 3],
    pub fwd: [f32; 3],
    pub creative: bool,
    /// Its slots (`items::SLOTS`; `Server::from_save` packs again what no longer fits).
    pub slots: Vec<Slot>,
    /// Units in the bucket.
    pub water: u32,
    /// Health and hunger (ADR 0040), and how it died if it is dead; on disk with thirst too (`vitals::OnDisk`).
    pub vitals: Vitals,
    pub marks: Marks,
    /// Its journal (ADR 0150): the entries it has done, by name (the ticks, ADR 0405).
    pub journal: Vec<(String, engine::journal::State)>,
}

pub fn registry() -> Vec<(u16, String)> {
    BLOCKS.placeable().map(|d| (d.id, d.name.clone())).collect()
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
            // The loose stacks (ADR 0341) right after the bodies, when any: the top flag says so (with which sleeping
            // bodies fell asleep in a liquid, `Bodies::wet`; and the contacts' warm starts and deep pairs).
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
        Save::parse(b, Vec::new())
    }

    /// `from_bytes` with `regions`' edits (a region save's, `Regions`) added before the edits are checked.
    fn parse(b: &[u8], regions: Vec<(Block, u16)>) -> Result<Save, String> {
        if let Ok((version @ 1..22, _)) = postcard::take_from_bytes::<u32>(b) {
            return Err(format!("made by an older build: a save of version {version} is no longer played"));
        }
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
            None => return Err(format!("not a save of version 22 to {VERSION}")),
        };
        s.edits.extend(regions);
        engine::world::known_generation(s.gen)?;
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
        use engine::blocks::{AIR, DELETED};
        for (id, name) in s.blocks.iter().filter(|b| !DELETED.contains(&(b.0, b.1.as_str()))) {
            if !BLOCKS.get(*id).is_some_and(|d| &d.name == name || d.was.contains(name)) {
                return Err(format!("block {id} was '{name}' in the save; data/blocks.toml no longer has it so"));
            }
        }
        // (a deleted block's cells are air, its stacks below empty slots)
        let deleted = |id: u16| DELETED.iter().any(|d| d.0 == id);
        s.edits.iter_mut().filter(|e| deleted(e.1)).for_each(|e| e.1 = AIR);
        // Items' ids by name (ADR 0074): a deleted item (`items::DELETED`) becomes none, its stacks empty slots; an
        // item now a block (the copper pipe, ADR 0418) becomes that block.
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
        Save::parse(rest, edits)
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

/// An incremental save (ADR 0466): the header (`<save>`), the regions written now, and every region with edits by the
/// number of the save that wrote its file (`<save stem>.regions/`). Written regions first, the header last, then
/// unnamed files swept: a crash leaves the last whole save.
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

    /// 22 keeps every body in a list (0163-n-bodies): three bodies read back as written; its bytes are not a 21's.
    #[test]
    fn a_save_of_three_bodies_reads_back() {
        let s = Save { bodies: vec![(256, Some(0x5eed)), (64, Some(0x1a2a)), (32, None)], ..save(registry()) };
        assert_eq!(Save::from_bytes(&s.to_bytes()).unwrap(), s);
    }

    /// A save that names a cell on no body, a face it has not or a column past its edge is refused with words,
    /// not left to index past the world when it loads; a cell on it still reads.
    #[test]
    fn a_save_that_names_a_cell_off_its_body_is_refused() {
        let base = || save(registry());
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
        let s = Save { looks: vec![("anna".into(), "ape yeti grey".into())], ..save(registry()) };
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
        let s = Save { dev_heat, looks: vec![("anna".into(), "ape yeti grey".into())], ..save(registry()) };
        assert_eq!((VERSION, Save::from_bytes(&s.to_bytes()).unwrap()), (28, s.clone()));
        let old = Save { version: 24, ..s.clone() }.with([0u8; 2], ());
        assert_eq!(Save::from_bytes(&old.to_bytes()).unwrap(), Save { version: 24, dev_heat: DevHeat::default(), ..s });
    }

    /// A body id past 2^20 (some 20 h of belts) saves and loads as it was, its tails with it (the review, 2026-12-18:
    /// the tails' flags were bits of `next`, and a save past them panicked).
    #[test]
    fn a_save_with_body_ids_past_the_old_flags_round_trips() {
        let mut s = save(registry());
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
        let mut s = Save { version: 27, looks: vec![("anna".into(), "ape yeti grey".into())], ..save(registry()) };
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
        let s = Save { dev_heat: (cells, Vec::new()), ..save(registry()) };
        assert_eq!(Save::from_bytes(&s.to_bytes()).unwrap().dev_heat.0, vec![(ok, 5.0)]);
    }

    /// The bug hunt of 2026-12-02 (S9): a save is checked as the wire is. What the melts owe of no fluid, or no number,
    /// is dropped (it indexed past the fluids' rows).
    #[test]
    fn a_save_is_checked_as_the_wire_is() {
        let fluids = engine::fluids::FLUIDS.now().rows.len() as u8;
        let owed = vec![(2, 0.5), (fluids, 0.5), (3, f64::NAN), (1, f64::INFINITY)];
        let s = Save { dev_heat: (Vec::new(), owed), ..save(registry()) };
        assert_eq!(Save::from_bytes(&s.to_bytes()).unwrap().dev_heat.1, vec![(2, 0.5)]);
    }

    fn save(blocks: Vec<(u16, String)>) -> Save {
        let b = Block { body: 0, face: 1, pos: IVec3::new(3, 4, 5) };
        let held = Held { items: ITEMS.table(), ..Held::default() };
        Save { version: VERSION, seed: 9, bodies: vec![(256, Some(0x5eed)), (32, None)], blocks, edits: vec![(b, 0)], tick: 7, held, gen: engine::world::GENERATION, ..Save::default() }
    }

    /// Everything a save keeps of the world and its players reads back as written; one of 21 or older is refused, and
    /// says why.
    #[test]
    fn a_save_reads_back_and_an_older_one_is_refused() {
        use engine::journal::State;
        let cell = |face: u8, x: i32| Block { body: 0, face, pos: IVec3::new(x, 8, 9) };
        let mut s = save(registry());
        s.bodies[1].1 = Some(0x1a2a);
        s.air = Some(engine::bake::air::State { t: 12.5, theta: vec![1.0; 8], vap: vec![2; 8], cloud: vec![0; 8], dirt: vec![0; 8], wind: vec![0.5; 4], tg: vec![3.0; 2], soil: vec![4; 2], snow: vec![0; 2], dirt_down: vec![0; 2], sea: 99 });
        s.reaches = (5, vec![(3, -40), (17, 12)]);
        s.rain = (vec![(3, 40), (9, -2)], None, 1234);
        s.held.taken = vec![(cell(2, 1), 3)];
        s.players = vec![Saved {
            name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, slots: items::ape(), water: 5,
            vitals: Vitals { health: 3, hunger: 0.25, clock: 17, dead: Some("ape fell 30 m".into()) },
            marks: Marks { death: vec![cell(3, 4), cell(3, 5)], home: Some(cell(2, 7)) },
            journal: vec![("flint".into(), State::Known), ("workbench".into(), State::Noticed)],
        }];
        assert_eq!(Save::from_bytes(&s.to_bytes()).unwrap(), s);
        for version in [3, 12, 21] {
            let e = Save::from_bytes(&Save { version, ..s.clone() }.to_bytes()).unwrap_err();
            assert_eq!(e, format!("made by an older build: a save of version {version} is no longer played"));
        }
    }

    /// The reed block is gone (2026-12-07): a save that holds one loads, air in its cell, its stacks gone.
    #[test]
    fn a_save_with_a_deleted_block_loads_it_as_air() {
        let b = Block { body: 0, face: 2, pos: IVec3::new(5, 6, 7) };
        let mut blocks = registry();
        blocks.push((21, "reed".into()));
        let mut s = save(blocks);
        s.edits = vec![(b, 21)];
        s.held.piles = vec![(b, vec![Some(items::Stack::new(21, 3)); items::PILE_SLOTS])];
        let back = Save::from_bytes(&s.to_bytes()).unwrap();
        assert!(back.held.piles[0].1.iter().all(|s| s.is_none()));
        assert_eq!(back.edits, vec![(b, 0)]);
        // the bodies' too (the review, 2026-12-07): its cell of a body air, a body of it alone and its loose stack gone, and
        // a loose item mapped by its name, one the table does not name gone
        let stone = engine::blocks::BLOCKS.id("stone");
        let flint = ITEMS.named("flint").unwrap();
        let (at, rot) = (glam::DVec3::X * 100.0, glam::DQuat::IDENTITY);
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
        let mut s = save(blocks);
        s.edits = vec![(a, 754), (b, 776)];
        s.held.piles = vec![(a, vec![Some(items::Stack::new(776, 1)); items::PILE_SLOTS])];
        let back = Save::from_bytes(&s.to_bytes()).unwrap();
        assert_eq!(back.edits, vec![(a, 0), (b, 0)]);
        assert!(back.held.piles[0].1.iter().all(|s| s.is_none()));
    }

    /// A block renamed in data (moon dust became regolith, W0) keeps its id: a save under the old name loads.
    #[test]
    fn a_save_with_a_renamed_block_loads() {
        let old: Vec<(u16, String)> = registry().into_iter().map(|(id, n)| (id, if n == "regolith" { "moon dust".into() } else { n })).collect();
        assert!(old.iter().any(|b| b.1 == "moon dust"));
        assert!(Save::from_bytes(&save(old).to_bytes()).is_ok());
        assert!(Save::from_bytes(&save(vec![(7, "cheese".to_string())]).to_bytes()).is_err(), "an unknown name is still refused");
    }

    /// 13 keeps slots, the items' names and the piles (ADR 0074): an item's id is mapped by its name, so a save
    /// whose items had other ids loads; an unknown name is refused.
    #[test]
    fn slots_and_piles_are_kept_and_items_are_found_by_name() {
        use items::Stack;
        let (stone, basket) = (BLOCKS.id("snow"), ITEMS.named("basket").unwrap());
        let p = |slots: Vec<Slot>| Saved { name: "ape".into(), pos: [1.0, 2.0, 3.0], fwd: [1.0, 0.0, 0.0], creative: false, slots, water: 0, vitals: Vitals::default(), marks: Marks::default(), journal: Vec::new() };
        let mut slots = items::ape();
        (slots[0], slots[1]) = (Some(Stack::new(stone, 5)), Some(Stack::new(basket + 7, 1)));
        let cell = Block { body: 0, face: 2, pos: IVec3::new(1, 2, 3) };
        let held = Held { items: vec![(basket + 7, "basket".into())], piles: vec![(cell, vec![Some(Stack::new(basket + 7, 1)), None, None, None])], taken: vec![(cell, 3)], furnaces: Vec::new() };
        let s = Save { players: vec![p(slots)], held, ..save(registry()) };
        let back = Save::from_bytes(&s.to_bytes()).expect("loads");
        assert_eq!((back.players[0].slots[1], back.held.piles[0].1[0]), (Some(Stack::new(basket, 1)), Some(Stack::new(basket, 1))));
        assert_eq!(back.held.items, ITEMS.table());
        let gone = Save { held: Held { items: vec![(basket + 7, "sledge".into())], ..s.held.clone() }, ..s.clone() };
        assert!(Save::from_bytes(&gone.to_bytes()).unwrap_err().contains("sledge"));
    }

    /// The furnaces (ADR 0141) are kept, their items mapped by name as the slots'.
    #[test]
    fn the_furnaces_are_kept() {
        let (cell, ingot) = (Block { body: 0, face: 2, pos: IVec3::new(1, 2, 3) }, ITEMS.named("copper ingot").unwrap());
        let mut s = save(registry());
        let mut f = engine::furnace::Furnace { heat: 900.5, burn: 3.25, flame: 1150.0, work: 1.5, doing: Some("copper from gravel".into()), choice: Some("cast pick head".into()), ..Default::default() };
        f.slots[3] = Some(items::Stack::new(ingot, 2));
        s.held.furnaces = vec![(cell, f)];
        assert_eq!(Save::from_bytes(&s.to_bytes()).expect("loads"), s);
    }

    /// [draft] several inputs and outputs: a save's furnace of six slots (before the third input and the two more outputs)
    /// loads with nine, all it held where it was, and runs its work into the new out slot.
    #[test]
    fn a_six_slot_furnace_loads_with_nine_and_works() {
        let (cell, id) = (Block { body: 0, face: 2, pos: IVec3::new(1, 2, 3) }, |n: &str| ITEMS.named(n).unwrap());
        let mut s = save(registry());
        let old = vec![Some(items::Stack::new(id("water bucket"), 1)), None, None, None, Some(items::Stack::new(id("crushed galena"), 2)), None];
        s.held.furnaces = vec![(cell, engine::furnace::Furnace { slots: old.clone(), ..Default::default() })];
        let mut back = Save::from_bytes(&s.to_bytes()).expect("it loads");
        let f = &mut back.held.furnaces[0].1;
        assert_eq!((f.slots.len(), &f.slots[..6]), (engine::furnace::SLOTS, &old[..]));
        let reactor = engine::recipes::RECIPES.furnace(BLOCKS.id("chemical reactor")).unwrap();
        (0..20 * 80).for_each(|_| drop(f.step(reactor, &engine::recipes::RECIPES, 0.05, 1.0)));
        assert_eq!(f.slots[engine::furnace::OUT2], Some(items::Stack::new(id("lead ingot"), 1)), "{f:?}");
    }

    /// A save of a generation newer than this build's is refused, not loaded on other ground (the client and
    /// the bot ask the same `engine::world::known_generation` of a welcome).
    #[test]
    fn a_world_of_a_newer_generation_is_refused_with_update_the_game() {
        let newer = engine::world::GENERATION + 1;
        let e = Save::from_bytes(&Save { gen: newer, ..save(registry()) }.to_bytes()).expect_err("a newer generation refused");
        assert!(e.contains(&format!("generation {newer}")) && e.contains("update the game"), "{e}");
        assert!(engine::world::known_generation(engine::world::GENERATION).is_ok());
    }

    /// A save of a generation before `world::OLDEST` (ADR 0470: its maps are no longer baked) is refused with words; the oldest generation played still loads.
    #[test]
    fn a_world_of_a_dropped_generation_is_refused_made_by_an_older_build() {
        use engine::world::OLDEST;
        let e = Save::from_bytes(&Save { gen: OLDEST - 1, ..save(registry()) }.to_bytes()).unwrap_err();
        assert_eq!(e, format!("made by an older build: generation {} is no longer played", OLDEST - 1));
        assert_eq!(Save::from_bytes(&Save { gen: OLDEST, ..save(registry()) }.to_bytes()).unwrap().gen, OLDEST);
    }

}
