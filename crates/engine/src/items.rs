//! Items and slots (ADR 0074, docs/design/items.md steps 1 to 3). Every block kind is an item with its block
//! id; the rest come from `data/items.toml`, with ids from `ITEM_BASE` up. An inventory is a list of slots and
//! everything that holds things is one: the ape (the hotbar's 9, the worn pack's slot, the rows it opens) and
//! a pile on the ground (4). One rule moves a stack between any two slots (`shift`), on the server and in the
//! client's prediction alike.
use crate::notice::{Notice, Tone};
use crate::blocks::BLOCKS;
use crate::world::Block;
use serde::{Deserialize, Serialize};

/// The first id of an item that is not a block: far over any block id (the shader's 8 bits, ADR 0062's 16).
pub const ITEM_BASE: u16 = 0x8000;
/// Items whose rows were deleted (the developer, 2026-11-30): a save naming one loads its stacks as empty slots. The
/// clay mould became a mould a shape (ADR 0323); the hand axe went for tools of one kind each (ADR 0331).
pub const DELETED: &[&str] = &["water pouch", "full water pouch", "unfired pot", "clay pot", "pot of water", "damp fibre", "clay mould", "hand axe"];
/// A full slot of a block, and of an item whose row names no `stack`.
pub const STACK: u16 = 64;
/// The ape's slots: the hotbar's 9, then the worn pack's, then its own two rows (`BASE_ROWS`, ADR 0288), then the
/// rows the pack opens past them (at most a frame pack's 27).
pub const HOTBAR: usize = 9;
pub const WORN: usize = 9;
pub const ROWS_AT: usize = 10;
pub const BASE_ROWS: usize = 18;
pub const APE_SLOTS: usize = ROWS_AT + BASE_ROWS + 27;
/// The ape's slots before `BASE_ROWS` (a save of then): 37, the grid's cells after them.
pub const OLD_APE_SLOTS: usize = ROWS_AT + 27;
/// Crafting grid cells (ADR 0140): 9 slots, 3 x 3 row by row (`CRAFT_AT + k`, row k / 3, column k % 3); the inventory's
/// 2 x 2 is its top left. Real slots, changed only by a move or a make; `give`, `count`, `take` keep to `APE_SLOTS` and
/// the offhand.
pub const CRAFT_AT: usize = APE_SLOTS;
pub const CRAFT: usize = 9;
/// Worn clothes (ADR 0298): one slot per body part in `WEAR`'s order (`wear_slot`): the four clothes after the grid's
/// cells, the two armour slots (ADR 0479) after the offhand. A slot takes only an item whose `wear` names its part.
pub const WEAR_AT: usize = CRAFT_AT + CRAFT;
pub const WEAR: [&str; 8] = ["head", "chest", "legs", "feet", "chest armour", "legs armour", "head armour", "feet armour"];
/// Offhand (bugs/2026-11-30_18-41-54, ADR 0321): the left hand's item, after the clothes; takes any item.
pub const OFFHAND: usize = WEAR_AT + 4;
/// The armour's four slots (ADR 0479, 0481: chest, legs, then head and feet, in `WEAR`'s order), after the offhand so a save of before
/// keeps its offhand where it was.
pub const ARMOUR_AT: usize = OFFHAND + 1;
/// Every slot a player has.
pub const SLOTS: usize = ARMOUR_AT + 4;

/// The slot of `WEAR`'s part k.
pub const fn wear_slot(k: usize) -> usize {
    if k < 4 { WEAR_AT + k } else { ARMOUR_AT + k - 4 }
}
/// Every worn slot, in `WEAR`'s order.
pub fn worn_slots() -> [usize; WEAR.len()] {
    std::array::from_fn(wear_slot)
}

/// Reach from feet to a workbench's cell middle, for use and its 3 x 3; the server's rule, kept by the client.
pub const BENCH_REACH: f64 = 6.0;

/// A pile can be opened, or a thing put down into one, from this far (m): the server's rule, which the client keeps too.
pub const PILE_REACH: f64 = 4.0;

/// Whether grid cell k (0..9) is in the inventory's 2 x 2.
pub fn in_two(k: usize) -> bool {
    k % 3 < 2 && k / 3 < 2
}
/// A pile's slots (items.md: up to 4 stacks a cell).
pub const PILE_SLOTS: usize = 4;
/// A chest's slots (lane C, the developer's call: two rows of nine).
pub const CHEST_SLOTS: usize = 18;
/// The creative screen's categories (ADR 0075, 0424): the blocks' by what they are for, then the items'.
pub const TABS: [&str; 12] = ["nature", "plants", "rocks", "ores", "building", "decoration", "lights", "machines", "tools", "food", "gear", "materials"];
/// The first of `TABS` hold blocks, the rest items.
pub const BLOCK_TABS: usize = 8;

/// A stack: item, count, and 8 bytes its kind gives meaning (none yet). shortcut: no kind uses the payload yet
/// (items.md steps 4 and 6); equal payloads merge.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Stack {
    pub item: u16,
    pub n: u16,
    pub payload: u64,
}

impl Stack {
    pub fn new(item: u16, n: u16) -> Stack {
        Stack { item, n, payload: 0 }
    }
}

pub type Slot = Option<Stack>;

/// What holds slots: the ape, a cell's pile, creative's endless grid (slot = item id; a stack put there is gone), or
/// the ground ahead (a new pile). A furnace's four slots by its block (ADR 0141: `furnace::Furnace`, `furnace::IN`); a
/// chest's by its block (`CHEST_SLOTS`).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Holder {
    Ape,
    Pile(Block),
    Grid,
    Ground,
    Furnace(Block),
    Chest(Block),
    /// The player's bin ([draft]), one slot: what lies in it is gone as something else goes in, or as the player leaves.
    Bin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    #[serde(default = "full")]
    stack: u16,
    #[serde(default)]
    pack: u8,
    look: String,
    tool: Option<String>,
    head: Option<String>,
    leaves: Option<String>,
    /// Hunger points one of it fills, eaten (ADR 0210); 0 or left out: not food.
    #[serde(default)]
    feeds: u8,
    /// A bucket (ADR 0217): the heat its metal melts at, C.
    melts: Option<f32>,
    /// A full bucket: its fluid's name and the empty bucket it was.
    full: Option<(String, String)>,
    /// The tooltip's lines under its name (`tip_line`): a description, stats; none by default.
    #[serde(default)]
    tip: Vec<String>,
    /// What one weighs, kg (lane C's matter, `recipes::mass`); left out: what its grid recipe or cast takes.
    #[serde(default)]
    mass: f64,
    /// Density of what it is made of, kg/m3, for floating on a liquid (`recipes::density_of`); else its `look` block's.
    #[serde(default)]
    density: f64,
    /// A crop's seed (simple farming, ADR 0285): its blocks, the seasons it grows best in, the air it grows in.
    crop: Option<CropRow>,
    /// Clothes (ADR 0298): its `WEAR` part, and degrees C off the cold end of `vitals::COMFORT`.
    wear: Option<String>,
    #[serde(default)]
    warmth: f32,
    /// Armour (ADR 0402): the share of a bite or a falling rock this piece keeps off, worn; at most a quarter each.
    #[serde(default)]
    armour: f32,
    /// A pressure suit (worn on the chest): its tank and battery (`Suit`).
    suit: Option<Suit>,
    /// Steam worn on the back, in the pack's slot (`Steam`).
    steam: Option<Steam>,
    /// The area of the wings it is, m2, worn in the pack's slot (`phys::soar`); left out, none.
    #[serde(default)]
    wings: f32,
    /// A battery pack ([draft]): the joules it holds full (`charge_left`).
    battery: Option<f64>,
    #[serde(default)]
    grapple: bool,
    /// A tank of oxygen a suit is filled from (`refill`): the empty one it leaves and the kg it holds.
    breathes: Option<(String, f64)>,
}

/// A pressure suit (Luna's water, air and suit, [number at merge, 2026-12-02]): its air tank and its battery, which
/// runs the heater. The stack's payload keeps what was used, as a tool's its digs (`suit_left`), so one made is full.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Suit {
    /// Seconds a full tank is breathed from (out of air: in no air, under water, buried), and the oxygen it holds, kg.
    pub air_s: f64,
    pub air_kg: f64,
    /// The battery, J.
    pub battery_j: f64,
    /// Heater draw, W per kelvin below `warm` (C), holding the body while charged (`vitals::suit_power_draw`).
    pub heater: f64,
    pub warm: f64,
    /// Its filters keep out a dust storm (`duststorm`).
    #[serde(default)]
    pub sealed: bool,
    /// The pressure outside its joints hold, Pa: over it the air (or the water) crushes the one in it. A soft suit's if left out.
    #[serde(default = "soft_joints")]
    pub holds: f64,
    /// Cooler draw, W per kelvin over `vitals::SUIT_COOL`, holding the body while charged (0: it has none).
    #[serde(default)]
    pub cooler: f64,
    /// What its shell stops of radiation, g/cm2 (`radiation::rate`; 0: next to nothing, as cloth does).
    #[serde(default)]
    pub shield: f64,
    /// It runs on helium-3 instead of a battery (`Drive`), and flies.
    #[serde(default)]
    pub drive: Option<Drive>,
}

/// What a soft suit's joints hold, Pa: 20 bar.
fn soft_joints() -> f64 {
    2.0e6
}

/// A suit's helium-3 drive ([draft], the lunar armour): what `battery_j` is made of, and the flight it gives (`flown`).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Drive {
    /// Helium-3 that fills it: each gives its share of `battery_j` (`refuel`).
    pub helium: u16,
    /// The fastest it flies, m/s, and what it draws while off the ground, W.
    pub speed: f64,
    pub watts: f64,
    /// It lifts no higher than this over the nearest body's sea level, m: no way round a rocket.
    pub ceiling: f64,
}

/// Steam carried on the back (ADR 0402), in the pack's slot: fly or carry more. The stack's payload counts the physics steps of
/// steam used, so one made is full.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Steam {
    /// Seconds a full tank pushes a jetpack (or runs a steam tool).
    pub seconds: f64,
    /// It has nozzles: a jetpack.
    #[serde(default)]
    pub jet: bool,
}

impl Steam {
    /// The share left, 0 to 1, in a stack of payload `used`.
    pub fn left(&self, used: u64) -> f64 {
        (1.0 - used as f64 * crate::phys::DT / self.seconds).clamp(0.0, 1.0)
    }
}

/// The steam worn, if any: its row and the share of it left, 0 to 1.
pub fn steam_worn(slots: &[Slot]) -> Option<(Steam, f64)> {
    let st = slots.get(WORN).copied().flatten()?;
    let s = ITEMS.get(st.item)?.steam?;
    Some((s, s.left(st.payload)))
}

/// What a player is seen wearing (`net::Player::wear`): the item on its head, chest, legs and feet (armour over the clothes under it),
/// then the pack or steam gear on its back; 0 none. A suit is one piece from helmet to boots, over the clothes: seen wherever no armour covers it.
pub fn seen_worn(slots: &[Slot]) -> [u16; 5] {
    let at = |k: usize| slots.get(k).copied().flatten().map_or(0, |s| s.item);
    // (part k's armour: the head's, chest's, legs' and feet's in `WEAR`)
    let suit = Some(at(wear_slot(1))).filter(|i| ITEMS.get(*i).is_some_and(|d| d.suit.is_some()));
    let over = |k: usize| Some(at(wear_slot([6, 4, 5, 7][k]))).filter(|i| *i != 0).or(suit).unwrap_or(at(wear_slot(k)));
    std::array::from_fn(|k| if k < 4 { over(k) } else { at(WORN) })
}

/// The slot `item` is worn in: a piece of clothing's, or the back's for a pack and steam gear.
pub fn worn_at(item: u16) -> Option<usize> {
    let d = ITEMS.get(item)?;
    d.wear.map(|p| wear_slot(p as usize)).or((d.pack > 0 || d.steam.is_some() || d.wings > 0.0).then_some(WORN))
}

/// The slots the server told, on to the client's own time: less the steam of the `n` steps its jetpack pushed in that the server has not
/// answered yet, so both run dry in the same step.
pub fn jetted_since(told: &mut [Slot], n: usize) {
    if let Some((s, _)) = steam_worn(told) {
        use_steam(told, n as f64 * crate::phys::DT / s.seconds);
    }
}

/// A jetpack worn with steam in it (`phys::Input::jet`).
pub fn jets(slots: &[Slot]) -> bool {
    steam_worn(slots).is_some_and(|(s, left)| s.jet && left > 0.0)
}

/// The area of the wings worn, m2 (`phys::Input::wings`); 0: none.
pub fn wings(slots: &[Slot]) -> f32 {
    slots.get(WORN).copied().flatten().and_then(|s| ITEMS.get(s.item)).map_or(0.0, |d| d.wings)
}

/// A grapple gun in slot `k`.
pub fn grapple_at(slots: &[Slot], k: usize) -> bool {
    slots.get(k).copied().flatten().and_then(|s| ITEMS.get(s.item)).is_some_and(|d| d.grapple)
}

/// `share` of a full tank out of the steam worn (under 0: into it). True when the percent shown changed.
pub fn use_steam(slots: &mut [Slot], share: f64) -> bool {
    let Some((s, was)) = steam_worn(slots) else { return false };
    let full = s.seconds / crate::phys::DT;
    let st = slots[WORN].as_mut().unwrap();
    st.payload = (st.payload as f64 + share * full).round().clamp(0.0, full.ceil()) as u64;
    let pct = |x: f64| (x * 100.0).ceil() as u32;
    steam_worn(slots).is_some_and(|(_, now)| pct(now) != pct(was))
}

/// A worn suit's air left, s, and charge left, J, from its stack's payload: the low 32 bits the share of the air
/// used, the high 32 the share of the charge used, each out of 2^32 - 1 (a step's few joules count).
pub fn suit_left(s: &Suit, payload: u64) -> (f64, f64) {
    let share = |u: u64| 1.0 - u as f64 / FULL32;
    (s.air_s * share(payload & 0xffff_ffff), s.battery_j * share(payload >> 32))
}
const FULL32: f64 = 0xffff_ffffu32 as f64;

/// The payload of suit `s` with `air` s and `charge` J left (`suit_left`'s other way).
pub fn suit_payload(s: &Suit, air: f64, charge: f64) -> u64 {
    let used = |left: f64, all: f64| ((1.0 - (left / all).clamp(0.0, 1.0)) * FULL32).round() as u64;
    used(air, s.air_s) | (used(charge, s.battery_j) << 32)
}

/// The suit worn, if one is: its slot (the chest's) and its row.
pub fn suit_worn(slots: &[Slot]) -> Option<(usize, Suit)> {
    let k = WEAR_AT + 1;
    slots.get(k).copied().flatten().and_then(|s| ITEMS.get(s.item)?.suit).map(|s| (k, s))
}

/// The food among the ape's own `slots` that fits a body `missing` hunger points under full best: the one that feeds most without waste, else
/// the one that wastes least; of two alike the smaller stack, so places come free. What can be sown goes last: a farm's seed is not eaten
/// while there is anything else. The offhand's counts too. None without food.
pub fn meal(slots: &[Slot], missing: u8) -> Option<usize> {
    let own = (0..APE_SLOTS).chain([OFFHAND]).filter_map(|k| slots.get(k).copied().flatten().map(|s| (k, s.n, s.item)));
    let food = own.filter_map(|(k, n, item)| ITEMS.get(item).filter(|d| d.feeds > 0).map(|d| (k, n, d)));
    food.min_by_key(|&(k, n, d)| (d.crop.is_some(), d.feeds.saturating_sub(missing), std::cmp::Reverse(d.feeds), n, k)).map(|f| f.0)
}

/// The worn suit's tank filled from the oxygen tank in slot `hand` (its row's `breathes`): what the suit lacks drawn
/// from what is left in the tank (its payload the grams drawn), and a tank drawn dry is its empty one. Returns the kg
/// moved and whether the tank emptied; None without a suit worn and short of air, or a tank with some in hand.
pub fn refill(slots: &mut [Slot], hand: usize) -> Option<(f64, bool)> {
    let (k, s) = suit_worn(slots)?;
    let t = slots.get(hand).copied().flatten()?;
    let (empty, holds) = ITEMS.get(t.item)?.breathes?;
    let (air, charge) = suit_left(&s, slots[k].unwrap().payload);
    let left = holds - t.payload as f64 / 1000.0;
    let kg = ((s.air_s - air) / s.air_s * s.air_kg).min(left);
    if kg <= 0.0 {
        return None;
    }
    let st = slots[k].as_mut().unwrap();
    st.payload = suit_payload(&s, air + kg / s.air_kg * s.air_s, charge);
    // (a tank short of a gram is empty)
    let dry = left - kg < 1e-3;
    slots[hand] = Some(if dry { Stack::new(empty, 1) } else { Stack { payload: t.payload + (kg * 1000.0).round() as u64, ..t } });
    Some((kg, dry))
}

/// The drive of the suit worn, while it has helium-3 in it.
pub fn drives(slots: &[Slot]) -> Option<Drive> {
    let (k, s) = suit_worn(slots)?;
    s.drive.filter(|_| suit_left(&s, slots[k].unwrap().payload).1 > 0.0)
}

/// The input of a player `p` who is not in creative, its flight (`Input::fly`) held to what the worn suit's drive gives: none without one or
/// high over its ceiling, none along the ground (a jump takes off), no climb at the ceiling. The server and the client's own steps both go through it.
pub fn flown(world: &crate::world::World, p: &crate::phys::Player, slots: &[Slot], inp: crate::phys::Input) -> crate::phys::Input {
    if inp.fly <= 0.0 {
        return inp;
    }
    let Some(d) = drives(slots) else { return crate::phys::Input { fly: 0.0, ..inp } };
    let over = world.altitude(p.pos) - d.ceiling;
    // (some room over it: a flight along the ceiling does not flicker off)
    let fly = if over > 20.0 || p.on_ground && !inp.jump { 0.0 } else { inp.fly.min(d.speed as f32) };
    crate::phys::Input { fly, jump: inp.jump && over < 0.0, ..inp }
}

/// The worn suit's helium-3 burnt by `dt` s of flight; true when a percent of it went, or the last.
pub fn burn(slots: &mut [Slot], dt: f64) -> bool {
    let Some((k, s, d)) = suit_worn(slots).and_then(|(k, s)| Some((k, s, s.drive?))) else { return false };
    let st = slots[k].as_mut().unwrap();
    let (air, was) = suit_left(&s, st.payload);
    let now = (was - d.watts * dt).max(0.0);
    st.payload = suit_payload(&s, air, now);
    let pct = |j: f64| (j / s.battery_j * 100.0).ceil() as u32;
    pct(now) != pct(was)
}

/// The worn suit's drive filled from the helium-3 in slot `hand`, by whole ones, none wasted: how many it took; None when it takes none.
pub fn refuel(slots: &mut [Slot], hand: usize) -> Option<u16> {
    let (k, s) = suit_worn(slots)?;
    let d = s.drive?;
    let t = slots.get(hand).copied().flatten().filter(|t| Some(t.item) == ITEMS.named("helium-3"))?;
    let (air, charge) = suit_left(&s, slots[k].unwrap().payload);
    let one = s.battery_j / d.helium as f64;
    // (a hair of rounding in the payload is no helium short)
    let n = (((s.battery_j - charge) / one + 1e-6) as u16).min(t.n);
    if n == 0 {
        return None;
    }
    slots[k].as_mut().unwrap().payload = suit_payload(&s, air, charge + n as f64 * one);
    slots[hand] = (t.n > n).then_some(Stack { n: t.n - n, ..t });
    Some(n)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CropRow {
    stages: Vec<String>,
    seasons: Vec<String>,
    air: [f32; 2],
}

/// What an item planted on farmland grows into (simple farming, ADR 0285; `farm`).
#[derive(Clone, Debug, PartialEq)]
pub struct Crop {
    /// Its blocks from planted to ripe (the last), each a block that is not solid.
    pub stages: Vec<u16>,
    /// A bit per season it grows at full speed in (`sky::SEASONS`'s order); in the others slower (`farm::OFF_SEASON`).
    pub seasons: u8,
    /// The air it grows in, C, coldest and hottest; outside it waits.
    pub air: [f32; 2],
}

fn full() -> u16 {
    STACK
}

/// A tool head's material (items.md "Tools", ADR 0110): what every tool of it digs like.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Material {
    name: String,
    speed: f32,
    grade: u8,
    uses: u16,
    #[serde(default)]
    prospect: f32,
    /// The only kinds of ore body it finds (`ore::Kind::name`); empty: every one.
    #[serde(default)]
    seeks: Vec<String>,
    /// Seconds of the steam worn a block dug takes (a steam drill's); 0: it needs none.
    #[serde(default)]
    draws: f64,
    /// W a battery tool draws from the pack carried while it digs ([draft]); 0: it needs none.
    #[serde(default)]
    watts: f64,
    /// It fits only blocks heard as metal (`sound = "metal"`: machines, metal blocks), whatever tool they name ([draft]).
    #[serde(default)]
    metal: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    /// A tab of `TABS` and the blocks or items it lists, in the order shown.
    #[serde(default)]
    tabs: std::collections::BTreeMap<String, Vec<String>>,
    /// Blocks that are no item to take, though they drop no other block: a crop's stages, the bare cut shape.
    #[serde(default)]
    hidden: Vec<String>,
    #[serde(default)]
    material: Vec<Material>,
    #[serde(default)]
    item: Vec<Row>,
}

/// A tool (ADR 0110): kind (`blocks::TOOLS`, `FIRE`, `HOE`; ADR 0331) and its head's numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub kind: Option<String>,
    /// Dig time is `hardness / speed` on a block whose `tool` is its kind.
    pub speed: f32,
    /// It takes a block that is not loose when this is at least the block's grade.
    pub grade: u8,
    /// Digs before it is worn away (each costs one); a stack's payload counts those it has had.
    pub uses: u16,
    /// How far a prospecting strike hears ore, metres (ADR 0138); 0: it does not prospect.
    pub prospect: f32,
    /// The only kinds of ore body a strike with it finds (`ore::Kind::name`); empty: every one.
    pub seeks: Vec<String>,
    /// What its last use leaves in its slot (a metal tool's stick); None: nothing.
    pub leaves: Option<u16>,
    /// Seconds of the steam worn a block dug takes (ADR 0402); out of steam it is no tool (`tool_at`).
    pub draws: f64,
    /// W it draws from a battery pack carried while it digs ([draft]); with every pack empty it is no tool (`tool_at`).
    pub watts: f64,
    /// It fits only blocks heard as metal ([draft], the angle grinder).
    pub metal: bool,
}

/// The kind of a fire tool (ADR 0283): no block names it, so it digs nothing faster and wears on no dig.
pub const FIRE: &str = "fire";
/// The kind of a spark tool (the flint and steel, 2026-12-09): a fire tool that needs no tinder.
pub const SPARK: &str = "spark";
/// The kind of a hoe (simple farming, ADR 0285): no block names it either; the place button tills with it.
pub const HOE: &str = "hoe";
/// The kind of a tool that digs what every kind digs (`Tool::kind` None).
pub const ALL: &str = "all";
/// The item a fire tool's light uses up.
pub const TINDER: &str = "tinder";

/// The longest a material's `prospect` may reach, metres.
pub const PROSPECT_MAX: f32 = 64.0;
/// How many times its head's `prospect` a hammer hears (ADR 0242).
pub const HAMMER_REACH: f32 = 1.5;
/// Seconds between two prospecting strikes that are answered.
pub const PROSPECT_WAIT_S: f64 = 1.0;
/// Seconds between two taps of a rubber tree that give latex (the developer, 2026-12-09). A taste default.
pub const TAP_WAIT_S: f64 = 2.0;

impl Tool {
    /// A prospecting strike's range with it, metres: a hammer's (the prospector's tool) `HAMMER_REACH` times its head's
    /// within `PROSPECT_MAX` (ADR 0242), and the first grade's pick, for the copper the first hammer is made of; None for any
    /// other, a better pick too (bugs/2026-12-25_06-49-26).
    pub fn prospects(&self) -> Option<f64> {
        let r = match self.kind.as_deref() {
            Some("hammer") => (self.prospect * HAMMER_REACH).min(PROSPECT_MAX),
            Some("pick") if self.grade == 1 => self.prospect,
            _ => 0.0,
        };
        (r > 0.0).then_some(r as f64)
    }

    /// It lights fires (the bow drill, ADR 0283): the place button on a furnace with fuel kindles it.
    pub fn kindles(&self) -> bool {
        matches!(self.kind.as_deref(), Some(FIRE | SPARK))
    }

    /// Its own spark lights the fire (the flint and steel): no tinder is used.
    pub fn sparks(&self) -> bool {
        self.kind.as_deref() == Some(SPARK)
    }

    /// It tills dirt and grass into farmland (a hoe, `farm::tills`).
    pub fn tills(&self) -> bool {
        self.kind.as_deref() == Some(HOE)
    }

    /// It is the kind of tool block `d` names; a steam drill fits rubble too, so it goes on through the rock it broke.
    pub fn fits(&self, d: &crate::blocks::Def) -> bool {
        // (a drill, steam or battery, takes the rubble its rock leaves as fast: [draft])
        if self.powered() && !self.metal && self.kind.as_deref() == Some("pick") && d.rubble_of.is_some() {
            return true;
        }
        if self.metal {
            return d.tool.is_some() && d.sound == "metal";
        }
        d.tool.is_some() && self.kind.as_ref().is_none_or(|k| d.tool.as_ref() == Some(k))
    }

    /// It takes block `d` whole when `d` is not loose: the right kind, of at least its grade. A flame that is not
    /// loose (a burning cell, fire that spreads) is never taken: digging it puts it out.
    pub fn takes(&self, d: &crate::blocks::Def) -> bool {
        self.fits(d) && self.grade >= d.grade && !d.flame
    }

    /// A motor in hand, on steam worn or a battery pack carried: it shakes against what it digs, and sounds as a drill.
    pub fn powered(&self) -> bool {
        self.draws > 0.0 || self.watts > 0.0
    }
}

pub struct Def {
    pub id: u16,
    pub name: String,
    pub stack: u16,
    /// Slots it opens worn: 0 for anything that is not a pack.
    pub pack: u8,
    /// The block it is drawn as.
    pub look: u16,
    pub tool: Option<Tool>,
    /// Hunger points one of it fills, eaten (ADR 0210); 0: not food.
    pub feeds: u8,
    /// An empty bucket (ADR 0217): the heat its metal melts at, C.
    pub melts: Option<f32>,
    /// A full bucket: a block of this fluid (`data/fluids.toml` name) in the empty bucket `.1`.
    pub full: Option<(String, u16)>,
    /// The tooltip's lines under its name, each plain or `colour: text` (`tip_line`).
    pub tip: Vec<String>,
    /// Its row's mass, kg; 0: its recipe's (`recipes::mass` is what it weighs).
    pub mass: f64,
    /// Its row's density, kg/m3; 0: its look block's (`recipes::density_of`).
    pub density: f64,
    /// Planted on farmland it grows (simple farming, ADR 0285).
    pub crop: Option<Crop>,
    /// Clothes (ADR 0298): its part of the body (an index of `WEAR`), and the degrees it lowers the band's cold end.
    pub wear: Option<u8>,
    pub warmth: f32,
    /// Armour: the share of a blow it keeps off, worn (`armoured`).
    pub armour: f32,
    /// A pressure suit's tank and battery.
    pub suit: Option<Suit>,
    /// Steam worn on the back: how much, and whether it flies.
    pub steam: Option<Steam>,
    /// The wings' area, m2 (0: it is no wings).
    pub wings: f32,
    /// A grapple gun: the place button fires its hook (`phys::hooked`), on the steam worn.
    pub grapple: bool,
    /// A battery pack: the joules it holds full ([draft]).
    pub battery: Option<f64>,
    /// A tank of oxygen: the empty one it leaves and the kg it holds (`refill`).
    pub breathes: Option<(u16, f64)>,
}

/// A bucket kind's payload ([draft]): `units` of fluid `kind` at `heat` C (bits 0..32 the units, 32..40 the kind, 40..56 the heat
/// plus 300, whole degrees). A payload of 0 is an empty bucket.
pub fn bucket_payload(kind: u8, units: i64, heat: f32) -> u64 {
    units.clamp(0, u32::MAX as i64) as u64 | (kind as u64) << 32 | ((heat + 300.0).clamp(0.0, 65535.0) as u64) << 40
}

impl Items {
    /// What a bucket holds ([draft]): fluid kind, units, heat C. A `melts` bucket holds its payload's
    /// (`bucket_payload`); a full bucket's own row (the water bucket) its fluid at pour heat; else none.
    pub fn held_fluid(&self, st: Stack) -> Option<(u8, i64, f32)> {
        let d = self.get(st.item)?;
        if let Some((f, _)) = &d.full {
            let fluids = crate::fluids::FLUIDS.now();
            let k = fluids.kind(f)?;
            return Some((k, st.payload as i64, fluids.get(k).heat.as_ref().map_or(15.0, |h| h.pour)));
        }
        let units = (st.payload & 0xFFFF_FFFF) as i64;
        d.melts.filter(|_| units > 0).map(|_| ((st.payload >> 32) as u8, units, ((st.payload >> 40) & 0xFFFF) as f32 - 300.0))
    }

    /// Stacks of one thing ([draft]): the same item holding the same fluid, or none (a sorter's filter); a tool's wear is no matter.
    pub fn alike(&self, a: Stack, b: Stack) -> bool {
        a.item == b.item && self.held_fluid(a).map(|h| h.0) == self.held_fluid(b).map(|h| h.0)
    }

    /// The bucket `empty` full of `fluid`, if a row makes one (none: it holds no such fluid).
    pub fn filled(&self, empty: u16, fluid: &str) -> Option<u16> {
        self.defs.iter().find(|d| d.full.as_ref().is_some_and(|f| f.1 == empty && f.0 == fluid)).map(|d| d.id)
    }
}

/// Seconds between two strikes the client sends (a light, a till): holding or hammering the button strikes no faster.
pub const STRIKE_WAIT_S: f64 = 0.4;

/// Hard rock for prospecting: a block a pick digs that bare hands do not (not soil, wood, gravel or rubble).
pub fn hard_rock(d: &crate::blocks::Def) -> bool {
    d.tool.as_deref() == Some("pick") && !d.loose
}

/// Whether a stack is built into what holds it (the player drone's arm, `avatar`): it never leaves its slot, nor wears.
pub fn fixed(s: Slot) -> bool {
    static ARM: std::sync::LazyLock<Option<u16>> = std::sync::LazyLock::new(|| ITEMS.named(crate::avatar::ARM));
    s.is_some_and(|s| Some(s.item) == *ARM)
}

/// The tool a stack is, if it is one.
pub fn tool(s: Option<Stack>) -> Option<&'static Tool> {
    ITEMS.get(s?.item)?.tool.as_ref()
}

/// The tool in slot `k` as it digs now: a steam tool only with steam worn (ADR 0402), a battery tool only with a charged pack
/// carried ([draft]), else it is as good as a bare hand.
pub fn tool_at(slots: &[Slot], k: usize) -> Option<&'static Tool> {
    tool(slots.get(k).copied().flatten()).filter(|t| t.draws == 0.0 || steam_worn(slots).is_some_and(|s| s.1 > 0.0)).filter(|t| t.watts == 0.0 || pack_carried(slots).is_some())
}

/// What to tell of the powered tool in slot `k` that has nothing to run on (`tool_at` takes it for a bare hand); None: it runs, or needs nothing.
pub fn spent(slots: &[Slot], k: usize) -> Option<Notice> {
    let t = tool(slots.get(k).copied().flatten()).filter(|_| tool_at(slots, k).is_none())?;
    let (title, todo) = if t.draws > 0.0 { ("The drill has no steam", "Wear a steam tank filled beside a running boiler") } else { ("The tool has no charge", "Carry a battery pack filled at a charging bench") };
    Some(Notice::new(Tone::Care, "tool", title, todo))
}

/// What the blocks `dug` with `t` take: a steam tool's seconds of the steam worn a block, a battery tool's watts for each
/// block's dig time out of the packs carried ([draft]).
pub fn drew(slots: &mut [Slot], t: &Tool, dug: &[&crate::blocks::Def]) {
    if let Some((s, _)) = steam_worn(slots).filter(|_| t.draws > 0.0) {
        use_steam(slots, dug.len() as f64 * t.draws / s.seconds);
    }
    if t.watts > 0.0 {
        let mut j = t.watts * dug.iter().map(|d| crate::edit::block_time(d, Some(t)) as f64).sum::<f64>();
        // (a pack run dry part way: the rest from the next)
        while j > 0.0 {
            let Some(k) = pack_carried(slots) else { break };
            let moved = charge_pack(slots[k].as_mut().unwrap(), -j);
            // (under half a joule left to take: none)
            if moved == 0.0 {
                break;
            }
            j += moved;
        }
    }
}

/// A battery pack's charge left, J ([draft]): its row's full charge less its payload, the whole joules drawn; None for any other stack.
pub fn charge_left(s: Stack) -> Option<f64> {
    ITEMS.get(s.item)?.battery.map(|full| (full - s.payload as f64).max(0.0))
}

/// Up to `j` J into battery pack `s` (under 0: out of it), never past full or empty, in whole joules: in, those `j` holds whole
/// (the caller keeps the rest); out, a part taken as a whole one, so nothing is ever free. The joules moved (out: under 0).
pub fn charge_pack(s: &mut Stack, j: f64) -> f64 {
    let (Some(full), Some(left)) = (ITEMS.get(s.item).and_then(|d| d.battery), charge_left(*s)) else { return 0.0 };
    let moved = if j >= 0.0 { j.min(full - left).floor() } else { -(-j).min(left).ceil() };
    s.payload = (full - left - moved) as u64;
    moved
}

/// The suit stack `s` is, while its battery is one that power fills (the lunar armour runs on helium-3, `refuel`).
fn wired_suit(s: Stack) -> Option<Suit> {
    ITEMS.get(s.item)?.suit.filter(|x| x.drive.is_none())
}

/// How full the battery a charging bench can fill in `s` is, 0 to 1: a pack's or a suit's; None for any other stack.
pub fn battery_share(s: Stack) -> Option<f64> {
    match wired_suit(s) {
        Some(x) => Some(suit_left(&x, s.payload).1 / x.battery_j),
        None => Some(charge_left(s)? / ITEMS.get(s.item)?.battery?),
    }
}

/// Up to `j` J from a charging bench into the pack or the suit `s`, never past full: the joules it took.
pub fn charge(s: &mut Stack, j: f64) -> f64 {
    let Some(x) = wired_suit(*s) else { return charge_pack(s, j) };
    let (air, have) = suit_left(&x, s.payload);
    let took = j.max(0.0).min(x.battery_j - have);
    s.payload = suit_payload(&x, air, have + took);
    took
}

/// `s` with its battery's charge told to the kilojoule: what an open window need be sent again for.
pub fn by_the_kilojoule(s: Stack) -> Stack {
    match wired_suit(s) {
        Some(x) => {
            let (air, have) = suit_left(&x, s.payload);
            Stack { payload: suit_payload(&x, air, (have / 1000.0).floor() * 1000.0), ..s }
        }
        None if charge_left(s).is_some() => Stack { payload: s.payload / 1000, ..s },
        None => s,
    }
}

/// The battery pack a battery tool draws on ([draft]): the first with charge left in the hotbar, the ape's rows or the offhand.
pub fn pack_carried(slots: &[Slot]) -> Option<usize> {
    usable(slots).chain([OFFHAND]).find(|&k| slots.get(k).copied().flatten().and_then(charge_left).is_some_and(|j| j > 0.0))
}

/// The digs a tool's stack has left: its uses less the payload (the digs it has had); None for any other stack.
pub fn left(s: Option<Stack>) -> Option<u16> {
    Some(tool(s)?.uses.saturating_sub(s?.payload.min(u16::MAX as u64) as u16))
}

/// One dig's wear on the tool in `slot`: true when that was its last and it is gone (ADR 0047), leaving in the
/// slot one of what its row `leaves` (a metal tool's stick), else nothing; the caller's ledger counts both.
pub fn wear(slot: &mut Slot) -> bool {
    // (a drone's own arm does not wear)
    if fixed(*slot) {
        return false;
    }
    let Some(s) = slot.as_mut().filter(|s| tool(Some(**s)).is_some()) else { return false };
    s.payload += 1;
    if left(Some(*s)) == Some(0) {
        *slot = tool(Some(*s)).and_then(|t| t.leaves).map(|l| Stack::new(l, 1));
        return true;
    }
    false
}

pub struct Items {
    pub defs: Vec<Def>,
    /// Each of `TABS` and the items it shows, blocks in id order, then the items in their rows' order.
    pub tabs: Vec<Vec<u16>>,
    /// What the tabs hold together, in id order: each thing there is to take, once. Searches and the recipe
    /// viewer list these (`all` has every state of a block too: an open door, a bed's halves).
    pub shown: Vec<u16>,
    /// Over the file's text and the blocks' hash: a client of another build refuses to play (`Welcome`).
    pub hash: u64,
}

impl Items {
    /// Reads and checks the items: names unique and no block's, a stack of 1..64, a pack of 9, 18 or 27 slots
    /// and a stack of one, a known `look` and `made` blocks.
    pub fn parse(text: &str) -> Result<Items, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let block = |n: &str| BLOCKS.placeable().find(|d| d.name == n).map(|d| d.id);
        // names are looked up folded (`named`): `Stick` and `stick` are one name, and a name with '_' can never
        // be written, so those are refused here rather than left a row no lookup can reach
        let name_key = |n: &str| n.replace('_', " ").to_lowercase();
        let block_names: std::collections::HashSet<String> = BLOCKS.placeable().map(|d| name_key(&d.name)).collect();
        let mut item_names: std::collections::HashSet<String> = std::collections::HashSet::new();
        // (the id is ITEM_BASE + the row's place: past the u16 space it would wrap into the block ids)
        if f.item.len() > ITEM_BASE as usize {
            return Err(format!("items: {} rows, over the {} ids an item may have", f.item.len(), ITEM_BASE));
        }
        let mut defs = Vec::new();
        for (k, r) in f.item.iter().enumerate() {
            if r.name.contains('_') {
                return Err(format!("item '{}': a name is written with spaces, not '_' (a lookup rewrites them)", r.name));
            }
            let key = name_key(&r.name);
            if block_names.contains(&key) {
                return Err(format!("item '{}': the name is a block's", r.name));
            }
            if !item_names.insert(key) {
                return Err(format!("item '{}': the name is another item's (a name is used twice, by case)", r.name));
            }
            if !(1..=STACK).contains(&r.stack) {
                return Err(format!("item '{}': stack outside 1..64", r.name));
            }
            if r.pack != 0 && (![9, 18, 27].contains(&r.pack) || r.stack != 1) {
                return Err(format!("item '{}': a pack opens 9, 18 or 27 slots and stacks by one", r.name));
            }
            if r.wings != 0.0 && (!(0.5..=50.0).contains(&r.wings) || r.stack != 1 || r.pack > 0 || r.steam.is_some() || r.wear.is_some()) {
                return Err(format!("item '{}': wings are 0.5 to 50 m2, stack by one and are no pack, steam gear or clothes", r.name));
            }
            let look = block(&r.look).ok_or(format!("item '{}': no block '{}' to look like", r.name, r.look))?;
            let tool = match (&r.tool, &r.head) {
                (None, None) => None,
                (Some(kind), Some(head)) => {
                    let m = f.material.iter().find(|m| &m.name == head).ok_or(format!("item '{}': no material '{head}' for its head", r.name))?;
                    if !(crate::blocks::TOOLS.contains(&kind.as_str()) || kind == FIRE || kind == SPARK || kind == HOE || kind == ALL) || r.stack != 1 {
                        return Err(format!("item '{}': a tool is one of {:?}, \"{FIRE}\", \"{SPARK}\", \"{HOE}\" or \"{ALL}\", and stacks by one", r.name, crate::blocks::TOOLS));
                    }
                    Some(Tool { kind: Some(kind.clone()).filter(|k| k != ALL), speed: m.speed, grade: m.grade, uses: m.uses, prospect: m.prospect, seeks: m.seeks.clone(), leaves: None, draws: m.draws, watts: m.watts, metal: m.metal })
                }
                _ => return Err(format!("item '{}': a tool names both its kind and its head", r.name)),
            };
            if !(r.density >= 0.0 && r.density < 30_000.0) {
                return Err(format!("item '{}': a density is kg/m3, 0 (its look's) to 30,000", r.name));
            }
            if r.feeds > crate::vitals::MAX {
                return Err(format!("item '{}': feeds 0 to {} hunger points", r.name, crate::vitals::MAX));
            }
            // a crop grows through blocks that are not solid, of two stages or more, in a season at least, and
            // grows in some span of air
            let crop = match &r.crop {
                None => None,
                Some(c) => {
                    let stages = c.stages.iter().map(|n| block(n).filter(|&b| !BLOCKS.solid(b)).ok_or(format!("item '{}': crop stage '{n}' is no block that is not solid", r.name))).collect::<Result<Vec<_>, _>>()?;
                    let mut seasons = 0u8;
                    for n in &c.seasons {
                        seasons |= 1 << crate::sky::SEASONS.iter().position(|s| s == n).ok_or(format!("item '{}': no season '{n}'", r.name))?;
                    }
                    if stages.len() < 2 || seasons == 0 || c.air[0] >= c.air[1] {
                        return Err(format!("item '{}': a crop grows through two stages or more, in a season at least, and from a colder air to a warmer", r.name));
                    }
                    Some(Crop { stages, seasons, air: c.air })
                }
            };
            // clothes are worn on one part, stack by one and keep some warmth; nothing else keeps any
            let wear = r.wear.as_ref().map(|w| WEAR.iter().position(|p| p == w).map(|p| p as u8).ok_or(format!("item '{}': worn on one of {WEAR:?}", r.name))).transpose()?;
            if wear.is_some() != (r.warmth > 0.0) || !(0.0..=20.0).contains(&r.warmth) || (wear.is_some() && r.stack != 1) {
                return Err(format!("item '{}': clothes name their part and a warmth of 0 to 20 C and stack by one; nothing else keeps warm", r.name));
            }
            if !(0.0..=0.25).contains(&r.armour) || (r.armour > 0.0 && wear.is_none()) {
                return Err(format!("item '{}': armour is worn and keeps off 0 to 0.25 of a blow", r.name));
            }
            if r.steam.is_some_and(|s| !(s.seconds > 0.0 && s.seconds <= 600.0) || r.stack != 1 || r.pack > 0 || wear.is_some() || tool.is_some()) {
                return Err(format!("item '{}': steam is worn in the pack's slot: no pack, clothes or tool, one a slot, 0 to 600 seconds", r.name));
            }
            // a suit is worn on the chest, its numbers over 0
            if let Some(s) = &r.suit {
                let ok = [s.air_s, s.air_kg, s.battery_j, s.heater, s.holds].iter().all(|v| *v > 0.0 && v.is_finite()) && (-50.0..=50.0).contains(&s.warm) && s.cooler >= 0.0 && s.cooler.is_finite() && (0.0..=200.0).contains(&s.shield);
                if !ok || wear != Some(1) {
                    return Err(format!("item '{}': a suit is worn on the chest, its air_s, air_kg, battery_j, heater and holds over 0, its cooler 0 or more, its shield 0 to 200 g/cm2, warm -50 to 50 C", r.name));
                }
                // (its speed is one a wall or the ground stops without harm: `vitals::SAFE_FALL`)
                if s.drive.is_some_and(|d| d.helium == 0 || !(d.speed > 0.0 && crate::vitals::impact_damage(d.speed) == 0) || !(d.watts > 0.0) || !(d.ceiling > 0.0)) {
                    return Err(format!("item '{}': a drive takes helium, draws watts, has a ceiling and flies no faster than a hit without harm", r.name));
                }
            }
            defs.push(Def { id: ITEM_BASE + k as u16, name: r.name.clone(), stack: r.stack, pack: r.pack, look, tool, feeds: r.feeds, melts: r.melts, full: None, tip: r.tip.clone(), mass: r.mass, density: r.density, crop, wear, warmth: r.warmth, armour: r.armour, suit: r.suit, steam: r.steam, wings: r.wings, grapple: r.grapple, breathes: None, battery: r.battery });
        }
        for m in &f.material {
            if !(m.speed > 1.0 && m.speed <= 32.0) || !(1..=4).contains(&m.grade) || !(1..=10000).contains(&m.uses) || f.material.iter().filter(|o| o.name == m.name).count() > 1 {
                return Err(format!("material '{}': speed over 1 to 32, grade 1..4, uses 1..10000, a name used once", m.name));
            }
            if !(0.0..=PROSPECT_MAX).contains(&m.prospect) {
                return Err(format!("material '{}': prospect 0 to {PROSPECT_MAX} m", m.name));
            }
        }
        for (k, r) in f.item.iter().enumerate() {
            if let Some(l) = &r.leaves {
                let to = block(l).or_else(|| defs.iter().find(|d| &d.name == l).map(|d| d.id)).ok_or(format!("item '{}': leaves no item '{l}'", r.name))?;
                let t = defs[k].tool.as_mut().ok_or(format!("item '{}': only a tool leaves something when worn", r.name))?;
                t.leaves = Some(to);
            }
            // a full bucket: of a known fluid, in an empty bucket that survives its heat, both by ones
            if let Some((fluid, empty)) = &r.full {
                let (id, melts, stack) = defs.iter().find(|d| &d.name == empty).and_then(|d| Some((d.id, d.melts?, d.stack))).ok_or(format!("item '{}': full in no bucket '{empty}' (a row with `melts`)", r.name))?;
                let fluids = crate::fluids::FLUIDS.now();
                let kind = fluids.kind(fluid).ok_or(format!("item '{}': no fluid '{fluid}'", r.name))?;
                let heat = fluids.get(kind).heat.as_ref().map_or(15.0, |h| h.pour);
                if heat >= melts || r.stack != 1 || stack != 1 {
                    return Err(format!("item '{}': '{empty}' melts at {melts} C, under {fluid}'s {heat} C, or a bucket stacks by more than one", r.name));
                }
                defs[k].full = Some((fluid.clone(), id));
            }
            // a tank of oxygen: by ones, some kg in it, leaving an item of this file
            if let Some((empty, kg)) = &r.breathes {
                let to = defs.iter().find(|d| &d.name == empty).map(|d| d.id).ok_or(format!("item '{}': breathes leaves no item '{empty}'", r.name))?;
                if !(*kg > 0.0 && kg.is_finite()) || r.stack != 1 {
                    return Err(format!("item '{}': a tank breathes some kg over 0 and stacks by one", r.name));
                }
                defs[k].breathes = Some((to, *kg));
            }
        }
        if let Some(n) = f.hidden.iter().find(|n| !BLOCKS.placeable().any(|d| d.name == **n && d.drops.is_none())) {
            return Err(format!("hidden: no block '{n}' that would be listed"));
        }
        let tab = |n: &str| TABS.iter().position(|t| *t == n);
        // a block or an item the file lists is in that tab, in the list's order, after the tab's derived ones
        let mut listed: Vec<(u16, usize)> = Vec::new();
        for (name, list) in &f.tabs {
            let t = tab(name).ok_or(format!("tabs: '{name}' is no tab ({TABS:?})"))?;
            for n in list {
                // (a block that drops another is no item to take, as below)
                let id = BLOCKS.placeable().find(|d| d.name == *n && d.drops.is_none()).map(|d| d.id).or_else(|| defs.iter().find(|d| d.name == *n).map(|d| d.id));
                let id = id.filter(|id| listed.iter().all(|l| l.0 != *id)).ok_or(format!("tabs.{name}: no block or item '{n}' to take, or it is listed twice"))?;
                listed.push((id, t));
            }
        }
        // a mineral's sample lies on the ground as an item of this file (the minerals' rows read before these)
        for k in &crate::ore::MINERALS.kinds {
            if let Some(s) = k.sample.as_ref().filter(|s| !defs.iter().any(|d| &d.name == *s)) {
                return Err(format!("kind '{}' (data/minerals.toml): sample '{s}' is no item", k.name));
            }
        }
        let ores: Vec<u16> = crate::ore::MINERALS.kinds.iter().map(|k| k.block).collect();
        let rocks: Vec<u16> = crate::rock::ROCKS.provinces.iter().flat_map(|p| p.layers.iter().map(|l| l.0)).collect();
        let mut tabs = vec![Vec::new(); TABS.len()];
        // (a block that drops another, an open door or a door's top half, is no item to take: never listed)
        for d in BLOCKS.placeable().filter(|d| d.drops.is_none() && !f.hidden.contains(&d.name) && listed.iter().all(|l| l.0 != d.id)) {
            // (a rock's or an ore's rubble stands with what it fell from)
            let of = d.rubble_of.unwrap_or(d.id);
            let t = if d.light != [0.0; 3] {
                "lights"
            } else if ores.contains(&of) {
                "ores"
            } else if rocks.contains(&of) || d.rubble_of.is_some() {
                "rocks"
            } else {
                "nature"
            };
            tabs[tab(t).unwrap()].push(d.id);
        }
        // the items by what they are: a tool, food, a thing worn or carried on the body, else a material
        for d in defs.iter().filter(|d| listed.iter().all(|l| l.0 != d.id)) {
            let t = if d.tool.is_some() {
                "tools"
            } else if d.feeds > 0 {
                "food"
            } else if d.wear.is_some() || d.pack > 0 || d.suit.is_some() || d.steam.is_some() || d.wings > 0.0 || d.breathes.is_some() || d.grapple {
                "gear"
            } else {
                "materials"
            };
            tabs[tab(t).unwrap()].push(d.id);
        }
        for (id, t) in listed {
            if f.hidden.iter().any(|n| *n == BLOCKS.get(id).map_or("", |d| d.name.as_str())) {
                return Err(format!("tabs.{}: a hidden block is listed", TABS[t]));
            }
            tabs[t].push(id);
        }
        let mut shown = tabs.concat();
        shown.sort_unstable();
        Ok(Items { defs, tabs, shown, hash: crate::blocks::text_hash(BLOCKS.hash, text) })
    }

    /// An item's row; None for a block or an unknown id.
    pub fn get(&self, id: u16) -> Option<&Def> {
        self.defs.get(id.checked_sub(ITEM_BASE)? as usize)
    }

    /// A placeable block or an item of this build.
    pub fn known(&self, id: u16) -> bool {
        self.get(id).is_some() || (id != crate::blocks::AIR && id < ITEM_BASE && BLOCKS.get(id).is_some())
    }

    /// The tooltip's lines of an item or a block (its row's `tip`), none for most.
    pub fn tip(&self, id: u16) -> &[String] {
        match self.get(id) {
            Some(d) => &d.tip,
            None => BLOCKS.get(id).map_or(&[], |d| d.tip.as_slice()),
        }
    }

    pub fn name(&self, id: u16) -> &str {
        match self.get(id) {
            Some(d) => &d.name,
            None => BLOCKS.get(id).filter(|_| id != crate::blocks::AIR).map_or("?", |d| d.name.as_str()),
        }
    }

    /// The block or item of this name, any case; `_` stands for a space (`/give flint_pick`).
    pub fn named(&self, name: &str) -> Option<u16> {
        let name = &name.replace('_', " ");
        BLOCKS.placeable().find(|d| d.name.eq_ignore_ascii_case(name)).map(|d| d.id).or_else(|| self.defs.iter().find(|d| d.name.eq_ignore_ascii_case(name)).map(|d| d.id))
            // (a block's name before a rename: a favourites file or a command may still say it)
            .or_else(|| BLOCKS.placeable().find(|d| d.was.iter().any(|w| w.eq_ignore_ascii_case(name))).map(|d| d.id))
    }

    pub fn stack(&self, id: u16) -> u16 {
        self.get(id).map(|d| d.stack).or(BLOCKS.get(id).map(|d| d.stack)).unwrap_or(STACK)
    }

    /// The block an item is drawn as; a block is itself.
    pub fn look(&self, id: u16) -> u16 {
        self.get(id).map_or(id, |d| d.look)
    }

    /// Every block, in all its states, then every item. A list to pick from is `shown`.
    pub fn all(&self) -> impl Iterator<Item = u16> + '_ {
        BLOCKS.placeable().map(|d| d.id).chain(self.defs.iter().map(|d| d.id))
    }

    /// The items' (id, name) table a save keeps (blocks have their own, `Save::blocks`).
    pub fn table(&self) -> Vec<(u16, String)> {
        self.defs.iter().map(|d| (d.id, d.name.clone())).collect()
    }
}

/// The item rows in force, made over the blocks in force (`live::apply`, ADR 0134).
pub static ITEMS: crate::live::Live<Items> = crate::live::Live::new(|| Items::parse(crate::live::ITEMS_TOML).unwrap_or_else(|e| panic!("data/items.toml: {e}")));

/// A fresh ape's slots, the grid's cells with them: all empty.
pub fn ape() -> Vec<Slot> {
    vec![None; SLOTS]
}

/// The slots past the worn one an ape may fill now: its own rows and those its pack opens.
pub fn open(slots: &[Slot]) -> usize {
    ROWS_AT + BASE_ROWS + slots.get(WORN).copied().flatten().and_then(|s| ITEMS.get(s.item)).map_or(0, |d| d.pack as usize)
}

/// The ape's slots things go into, in order: the hotbar, then the open rows.
pub fn usable(slots: &[Slot]) -> impl Iterator<Item = usize> + Clone + use<> {
    (0..HOTBAR.min(slots.len())).chain(ROWS_AT..open(slots).min(slots.len()))
}

/// Turns the hotbar and the open rows one on ([draft]): the first row comes into the hotbar, each row takes the next one's place and the
/// hotbar goes to the last (`back`: the other way). A column with a stack that never leaves its slot (`fixed`) stays as it is. Whether anything moved.
pub fn turn_rows(slots: &mut [Slot], back: bool) -> bool {
    let was = slots.to_vec();
    let rows = open(slots).min(APE_SLOTS).min(slots.len()).saturating_sub(ROWS_AT) / HOTBAR;
    for x in 0..HOTBAR.min(slots.len()) {
        let column: Vec<usize> = std::iter::once(x).chain((0..rows).map(|r| ROWS_AT + r * HOTBAR + x)).collect();
        if column.iter().any(|&k| fixed(was[k])) {
            continue;
        }
        let n = column.len();
        for (k, &to) in column.iter().enumerate() {
            slots[to] = was[column[if back { k + n - 1 } else { k + 1 } % n]];
        }
    }
    *slots != was
}

#[test]
fn the_packs_rows_turn_through_the_hotbar() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let s = |n: &str, k: u16| Some(Stack::new(id(n), k));
    let row = |r: usize, x: usize| ROWS_AT + r * HOTBAR + x;
    let mut slots = ape();
    assert!(!turn_rows(&mut slots, false), "nothing to turn");
    assert_eq!(open(&slots) - ROWS_AT, 2 * HOTBAR, "a bare ape has two rows");
    // the same thing twice in a column, one a full stack, changes places like any other
    (slots[0], slots[row(0, 0)], slots[row(1, 0)]) = (s("torch", 5), s("torch", ITEMS.stack(id("torch"))), s("flint", 3));
    (slots[4], slots[row(1, 7)]) = (s("log", 2), s("log", 7));
    let was = slots.clone();
    assert!(turn_rows(&mut slots, false) && ape_fits(&slots));
    assert_eq!((slots[0], slots[row(0, 0)], slots[row(1, 0)]), (was[row(0, 0)], was[row(1, 0)], was[0]));
    assert_eq!((slots[4], slots[row(1, 4)], slots[row(0, 7)]), (None, was[4], was[row(1, 7)]));
    turn_rows(&mut slots, true);
    assert_eq!(slots, was, "back again");
    (0..3).for_each(|_| _ = turn_rows(&mut slots, false));
    assert_eq!(slots, was, "round once");
    // the drone's arm keeps its slot, and its column with it
    slots[4] = Some(Stack::new(id(crate::avatar::ARM), 1));
    let was = slots.clone();
    turn_rows(&mut slots, false);
    assert_eq!((slots[4], slots[row(0, 4)], slots[row(1, 4)], slots[0]), (was[4], was[row(0, 4)], was[row(1, 4)], was[row(0, 0)]));
}

/// Whatever says it is worn on the back goes on there, and nothing else does (wings were refused until 2026-12-26).
#[test]
fn what_is_worn_on_the_back_fits_there() {
    for name in ["basket", "steam tank", "steam jetpack", "wings", "raw meat"] {
        let id = ITEMS.now().named(name).unwrap();
        let mut slots = ape();
        slots[WORN] = Some(Stack::new(id, 1));
        assert_eq!(ape_fits(&slots), name != "raw meat", "{name}");
        assert_eq!(worn_at(id) == Some(WORN), name != "raw meat", "{name}");
    }
}

/// Whether an ape's slots keep the rules: known items, 1 to stack size; worn slot a pack, steam gear, wings or nothing; clothes slot its
/// part's clothes or nothing (ADR 0298); offhand anything; nothing in unopened rows (grid cells take anything).
pub fn ape_fits(slots: &[Slot]) -> bool {
    let worn = slots.get(WORN).copied().flatten();
    slots.len() == SLOTS && stacks_fit(slots) && worn.is_none_or(|s| ITEMS.get(s.item).is_some_and(|d| d.pack > 0 || d.steam.is_some() || d.wings > 0.0)) && slots[open(slots)..APE_SLOTS].iter().all(Option::is_none)
        && worn_slots().iter().enumerate().all(|(k, &i)| slots[i].is_none_or(|s| ITEMS.get(s.item).is_some_and(|d| d.wear == Some(k as u8))))
}

/// The warmth of the clothes worn, C: what they lower the comfortable band's cold end by (ADR 0298).
pub fn warmth(slots: &[Slot]) -> f64 {
    worn(slots).map(|d| d.warmth as f64).sum()
}

/// The share of a blow the armour worn keeps off (ADR 0402), 0 to 1.
pub fn armour(slots: &[Slot]) -> f64 {
    worn(slots).map(|d| d.armour as f64).sum::<f64>().min(1.0)
}

/// The rows of what is worn.
fn worn(slots: &[Slot]) -> impl Iterator<Item = &Def> + '_ {
    worn_slots().into_iter().filter_map(|k| slots.get(k).copied().flatten()).filter_map(|s| ITEMS.get(s.item))
}

/// What a blow of `n` points (a bite, a falling rock; not a fall or a fire) costs in the armour worn. Blows are a few whole points, so
/// the part of one kept off is carried in `kept` to the next: over many, each piece takes its share.
pub fn armoured(slots: &[Slot], n: u8, kept: &mut f64) -> u8 {
    *kept += n as f64 * armour(slots);
    let off = (*kept + 1e-6).floor().min(n as f64);
    *kept = (*kept - off).max(0.0);
    n - off as u8
}

/// Every stack of a known item, 1 to its stack size.
pub fn stacks_fit(slots: &[Slot]) -> bool {
    slots.iter().flatten().all(|s| ITEMS.known(s.item) && (1..=ITEMS.stack(s.item)).contains(&s.n))
}

/// Puts `s` into `slots` at `at`: onto matching stacks first, then empty slots. Returns how many did not fit.
pub fn add(slots: &mut [Slot], at: impl Iterator<Item = usize> + Clone, s: Stack) -> u16 {
    let (mut left, max) = (s.n, ITEMS.stack(s.item));
    for k in at.clone() {
        if let Some(t) = slots[k].as_mut().filter(|t| t.item == s.item && t.payload == s.payload) {
            let put = left.min(max.saturating_sub(t.n));
            (t.n, left) = (t.n + put, left - put);
        }
    }
    for k in at {
        if left > 0 && slots[k].is_none() {
            let put = left.min(max);
            slots[k] = Some(Stack { n: put, ..s });
            left -= put;
        }
    }
    left
}

/// Puts `s` into an ape's usable slots (`add`); how many did not fit. The offhand's stack of the same item is
/// topped up first; an empty offhand is never filled (ADR 0321, the developer 2026-12-01).
pub fn give(slots: &mut [Slot], mut s: Stack) -> u16 {
    if let Some(t) = slots.get_mut(OFFHAND).and_then(Option::as_mut).filter(|t| t.item == s.item && t.payload == s.payload) {
        let put = s.n.min(ITEMS.stack(s.item).saturating_sub(t.n));
        (t.n, s.n) = (t.n + put, s.n - put);
    }
    if s.n == 0 {
        return 0;
    }
    let at = usable(slots);
    add(slots, at, s)
}

/// How many of `item` the slots hold (an ape's grid cells not counted).
pub fn count(slots: &[Slot], item: u16) -> u32 {
    slots.iter().take(APE_SLOTS).chain(slots.get(OFFHAND)).flatten().filter(|s| s.item == item).map(|s| s.n as u32).sum()
}

/// Takes `n` of `item` from the slots, the first slots first; all of it or nothing.
pub fn take(slots: &mut [Slot], item: u16, n: u32) -> bool {
    if count(slots, item) < n {
        return false;
    }
    let mut left = n;
    // (the ape's own slots, then the offhand: ADR 0321)
    let off = slots.len() > OFFHAND;
    let (own, rest) = slots.split_at_mut(APE_SLOTS.min(slots.len()));
    for s in own.iter_mut().chain(rest.get_mut(OFFHAND - APE_SLOTS).filter(|_| off)) {
        if let Some(t) = s.as_mut().filter(|t| t.item == item && left > 0) {
            let k = left.min(t.n as u32) as u16;
            (t.n, left) = (t.n - k, left - k as u32);
            if t.n == 0 {
                *s = None;
            }
        }
    }
    true
}

/// A whole number of full stacks (and one less) of `item`, `n` of it: what a dig or a /give hands out.
pub fn stacks(item: u16, n: u32) -> impl Iterator<Item = Stack> {
    let max = ITEMS.stack(item) as u32;
    (0..n.div_ceil(max)).map(move |k| Stack::new(item, (n - k * max).min(max) as u16))
}

/// The move rule (Minecraft's): `n` of the stack in `from` go to `to`. Into an empty slot they go; onto the
/// same item as many as it has room for (the rest stay); a whole stack onto another item swaps the two. False
/// when nothing moved: an empty `from`, `n` of 0 or more than it holds, a part onto another item, a full stack.
pub fn rule(from: &mut Slot, to: &mut Slot, n: u16) -> bool {
    if fixed(*from) || fixed(*to) {
        return false;
    }
    let Some(f) = *from else { return false };
    if n == 0 || n > f.n {
        return false;
    }
    let moved = match *to {
        None => {
            *to = Some(Stack { n, ..f });
            n
        }
        Some(t) if t.item == f.item && t.payload == f.payload => {
            let k = n.min(ITEMS.stack(t.item).saturating_sub(t.n));
            if k == 0 {
                return false;
            }
            *to = Some(Stack { n: t.n + k, ..t });
            k
        }
        Some(t) if n == f.n => {
            (*from, *to) = (Some(t), Some(f));
            return true;
        }
        Some(_) => return false,
    };
    *from = (f.n > moved).then_some(Stack { n: f.n - moved, ..f });
    true
}

/// `rule` between slot `i` of `a` and slot `j` of `b`, or of `a` itself when `b` is None. Indices out of range
/// move nothing. The caller checks the holders' own rules after it (`ape_fits`).
pub fn shift(a: &mut [Slot], i: usize, b: Option<&mut [Slot]>, j: usize, n: u16) -> bool {
    match b {
        None if i == j || i >= a.len() || j >= a.len() => false,
        None => {
            let (mut x, mut y) = (a[i], a[j]);
            let ok = rule(&mut x, &mut y, n);
            (a[i], a[j]) = (x, y);
            ok
        }
        Some(b) if i < a.len() && j < b.len() => rule(&mut a[i], &mut b[j], n),
        Some(_) => false,
    }
}

/// Sort (2026-11-30): (from, to, n) moves tidying the pack's open rows (not the hotbar): stacks merged, then laid from
/// the first row in `ItemDefs::all` order, fuller first. Plain `rule` moves. A slot whose bit is in `locked` stays as it is.
pub fn sort_moves(slots: &[Slot], locked: u64) -> Vec<(usize, usize, u16)> {
    sort_moves_in(slots, (ROWS_AT..open(slots).min(APE_SLOTS).min(slots.len())).filter(|k| locked & 1 << k == 0).collect())
}

/// Sort's moves within the slots `pack` of `slots` (the pack's open rows, or a chest's every slot).
pub fn sort_moves_in(slots: &[Slot], pack: Vec<usize>) -> Vec<(usize, usize, u16)> {
    let (mut s, mut moves) = (slots.to_vec(), Vec::new());
    // merge: each stack onto an earlier one of the same item with room
    for (a, &j) in pack.iter().enumerate() {
        for &i in &pack[..a] {
            let Some(f) = s[j] else { break };
            if s[i].is_some_and(|t| t.item == f.item && t.payload == f.payload && t.n < ITEMS.stack(t.item)) {
                let n = f.n.min(ITEMS.stack(f.item) - s[i].unwrap().n);
                if shift(&mut s, j, None, i, n) {
                    moves.push((j, i, n));
                }
            }
        }
    }
    // Order: each slot's target contents, then the stack that belongs there brought in (a swap or a move).
    let rank: std::collections::HashMap<u16, usize> = ITEMS.all().enumerate().map(|(k, i)| (i, k)).collect();
    let mut want: Vec<Stack> = pack.iter().filter_map(|&k| s[k]).collect();
    want.sort_by_key(|t| (rank.get(&t.item).copied().unwrap_or(usize::MAX), t.item, t.payload, std::cmp::Reverse(t.n)));
    for (a, &p) in pack.iter().enumerate() {
        let w = want.get(a).copied();
        if s[p] == w {
            continue;
        }
        let Some(w) = w else { break };
        let Some(&q) = pack[a + 1..].iter().find(|&&q| s[q] == Some(w)) else { break };
        if !shift(&mut s, q, None, p, w.n) || s[p] != Some(w) {
            break;
        }
        moves.push((q, p, w.n));
    }
    moves
}

/// Quick-stack (2026-11-30): (ape slot, container slot, n) moves taking from the pack's open rows every item the
/// container `into` already holds: matching stacks first, then empty slots. Plain moves. A slot whose bit is in `locked` stays.
pub fn stack_moves(ape: &[Slot], into: &[Slot], locked: u64) -> Vec<(usize, usize, u16)> {
    let (mut a, mut c, mut moves) = (ape.to_vec(), into.to_vec(), Vec::new());
    for j in (ROWS_AT..open(ape).min(APE_SLOTS).min(ape.len())).filter(|j| locked & 1 << j == 0) {
        let Some(st) = a[j].filter(|st| into.iter().flatten().any(|t| t.item == st.item && t.payload == st.payload)) else { continue };
        let same = |t: &Slot| t.is_some_and(|t| t.item == st.item && t.payload == st.payload && t.n < ITEMS.stack(t.item));
        // its stacks with room first, then the empty slots, until the slot is emptied or the container full
        let to: Vec<usize> = (0..c.len()).filter(|&k| same(&c[k])).chain((0..c.len()).filter(|&k| c[k].is_none())).collect();
        for k in to {
            let Some(left) = a[j] else { break };
            let n = c[k].map_or(left.n, |t| left.n.min(ITEMS.stack(t.item) - t.n));
            if n > 0 && shift(&mut a, j, Some(&mut c), k, n) {
                moves.push((j, k, n));
            }
        }
    }
    moves
}

/// Drag of a lifted stack over slots (2026-11-30): how many of `held` (n lifted) each of `over` gets. Left (`one`
/// false) spreads evenly, rest kept lifted; right gives one each while they last. Another item or no room: none.
pub fn spread(held: Stack, n: u16, over: &[Slot], one: bool) -> Vec<u16> {
    let max = ITEMS.stack(held.item);
    let room = |t: &Slot| match t {
        None => max,
        Some(t) if t.item == held.item && t.payload == held.payload => max.saturating_sub(t.n),
        Some(_) => 0,
    };
    let takers = over.iter().filter(|t| room(t) > 0).count() as u16;
    let each = if one || takers == 0 { 1 } else { (n / takers).max(1) };
    let mut left = n;
    over.iter()
        .map(|t| {
            let k = each.min(room(t)).min(left);
            left -= k;
            k
        })
        .collect()
}

/// Double-click (the developer, 2026-11-30): the moves, (from, to, n), that gather into slot `at` every other
/// stack of its item from the ape's usable slots, up to a full stack; the fullest last, so small ones go first.
pub fn gather_moves(slots: &[Slot], at: usize) -> Vec<(usize, usize, u16)> {
    let Some(st) = slots.get(at).copied().flatten().filter(|_| slots.len() >= APE_SLOTS) else { return Vec::new() };
    let mut from: Vec<usize> = usable(slots).filter(|&k| k != at && slots[k].is_some_and(|t| t.item == st.item && t.payload == st.payload)).collect();
    from.sort_by_key(|&k| slots[k].map_or(0, |t| t.n));
    let (mut want, mut moves) = (ITEMS.stack(st.item).saturating_sub(st.n), Vec::new());
    for k in from {
        let n = slots[k].map_or(0, |t| t.n).min(want);
        if n == 0 {
            break;
        }
        moves.push((k, at, n));
        want -= n;
    }
    moves
}

/// Auto-pick the tool (2026-11-30; off by default): the hotbar slot whose tool digs fastest by `time` (`None` for bare
/// hand or a non-tool); `cur` kept unless another is strictly faster. Never past the hotbar.
pub fn best_tool(slots: &[Slot], cur: usize, time: impl Fn(Option<&Tool>) -> f32) -> usize {
    let t = |k: usize| time(tool_at(slots, k));
    let (mut best, mut fastest) = (cur, t(cur));
    for k in 0..HOTBAR.min(slots.len()) {
        if t(k) < fastest {
            (best, fastest) = (k, t(k));
        }
    }
    best
}

/// An old save's counts of each block (before slots, ADR 0014) as stacks in block id order: the server puts
/// them into the slots and lays what does not fit at the player's feet.
pub fn from_counts(counts: &[(u16, u32)]) -> Vec<Slot> {
    let mut c = counts.to_vec();
    c.sort_unstable();
    c.into_iter().flat_map(|(m, n)| stacks(m, n)).map(Some).collect()
}

/// The tooltip's line colours (`tip_line`): a line `name: text` is drawn in that colour, any other plain.
pub const TIP_COLOURS: [(&str, [f32; 3]); 8] = [
    ("grey", [0.62, 0.68, 0.75]),
    ("white", [0.95, 0.95, 0.95]),
    ("green", [0.45, 0.9, 0.5]),
    ("red", [1.0, 0.45, 0.4]),
    ("yellow", [1.0, 0.85, 0.35]),
    ("gold", [1.0, 0.7, 0.2]),
    ("blue", [0.45, 0.7, 1.0]),
    ("purple", [0.8, 0.55, 1.0]),
];

/// A tooltip line's colour and text: `green: Grows by water` is green, a line with no colour's name before its
/// colon (`Note: x`) is plain grey and kept whole.
pub fn tip_line(line: &str) -> ([f32; 3], &str) {
    line.split_once(':')
        .and_then(|(c, t)| TIP_COLOURS.iter().find(|k| k.0 == c.trim()).map(|k| (k.1, t.trim_start())))
        .unwrap_or((TIP_COLOURS[0].1, line))
}

#[cfg(test)]
mod tests {
    /// Any liquid in a bucket ([draft]): a bucket kind (a row with `melts`) holds the fluid, the units and their heat its payload
    /// names, nothing with a payload of 0; the water bucket's own row holds water at its pour heat; a tool's payload is no fluid.
    #[test]
    fn a_bucket_holds_the_fluid_its_payload_names() {
        let fluids = crate::fluids::FLUIDS.now();
        let (steel, tin) = (ITEMS.named("steel bucket").unwrap(), fluids.kind("molten tin").unwrap());
        assert_eq!(ITEMS.get(steel).and_then(|d| d.melts), Some(1480.0), "steel's melting point, as data/fluids.toml's freeze");
        assert_eq!(ITEMS.held_fluid(Stack::new(steel, 1)), None, "empty");
        let st = Stack { payload: bucket_payload(tin, 1000, 310.5), ..Stack::new(steel, 1) };
        assert_eq!(ITEMS.held_fluid(st), Some((tin, 1000, 310.0)));
        assert_eq!(ITEMS.held_fluid(Stack { payload: bucket_payload(0, 7, -20.0), ..Stack::new(steel, 1) }), Some((0, 7, -20.0)), "ice-cold water");
        let water = ITEMS.named("water bucket").unwrap();
        assert_eq!(ITEMS.held_fluid(Stack { payload: 9, ..Stack::new(water, 1) }), Some((crate::fluids::WATER, 9, 15.0)));
        assert_eq!(ITEMS.held_fluid(Stack { payload: 9, ..Stack::new(ITEMS.named("flint axe").unwrap(), 1) }), None);
        // alike: the same item holding the same fluid (a sorter's filter)
        let water_in_steel = Stack { payload: bucket_payload(0, 50, 15.0), ..Stack::new(steel, 1) };
        assert!(ITEMS.alike(Stack::new(steel, 1), Stack::new(steel, 1)) && ITEMS.alike(water_in_steel, Stack { payload: bucket_payload(0, 900, 40.0), ..water_in_steel }));
        assert!(!ITEMS.alike(Stack::new(steel, 1), water_in_steel) && !ITEMS.alike(st, water_in_steel));
        let axe = ITEMS.named("flint axe").unwrap();
        assert!(ITEMS.alike(Stack { payload: 3, ..Stack::new(axe, 1) }, Stack::new(axe, 1)), "a tool's wear is no matter");
    }

    /// The offhand's stack counts and is paid from, after the ape's own slots (a torch placed from it, ADR 0321).
    #[test]
    fn the_offhand_counts_and_pays() {
        let torch = ITEMS.named("torch").unwrap();
        let mut s = ape();
        s[OFFHAND] = Some(Stack::new(torch, 2));
        assert_eq!(count(&s, torch), 2);
        assert!(take(&mut s, torch, 1) && s[OFFHAND] == Some(Stack::new(torch, 1)));
        assert!(ape_fits(&s), "anything may be held there");
        // (2026-12-01) A pick-up tops up the offhand's matching stack first; an empty offhand is never filled.
        s[OFFHAND] = Some(Stack::new(torch, 60));
        assert_eq!(give(&mut s, Stack::new(torch, 6)), 0);
        assert_eq!((s[OFFHAND], count(&s, torch)), (Some(Stack::new(torch, 64)), 66), "four onto it, the rest in the slots");
        s[OFFHAND] = None;
        give(&mut s, Stack::new(torch, 3));
        assert!(s[OFFHAND].is_none(), "an empty offhand stays empty");
        // (the review) clothes held there warm nobody
        s[OFFHAND] = Some(Stack::new(ITEMS.named("leather chestpiece").unwrap(), 1));
        assert_eq!(warmth(&s), 0.0);
    }

    #[test]
    fn a_tip_line_takes_its_colour_from_a_known_name_only() {
        assert_eq!(super::tip_line("green: Grows by water"), ([0.45, 0.9, 0.5], "Grows by water"));
        assert_eq!(super::tip_line("Note: plain"), (super::TIP_COLOURS[0].1, "Note: plain"));
        assert_eq!(super::tip_line("plain"), (super::TIP_COLOURS[0].1, "plain"));
    }

    #[test]
    fn an_items_or_blocks_row_gives_its_tooltip_lines() {
        let text = crate::live::ITEMS_TOML.replace("\r\n", "\n") + "\n[[item]]\nname = \"thing\"\nlook = \"stone\"\ntip = [\"A thing\", \"gold: rare\"]\n";
        let d = super::Items::parse(&text).unwrap();
        assert_eq!(d.tip(d.named("thing").unwrap()), ["A thing", "gold: rare"]);
        let flint = super::ITEMS.named("flint").unwrap();
        assert!(!super::ITEMS.tip(flint).is_empty(), "flint's row says what it is");
        let stone = super::ITEMS.named("stone").unwrap();
        assert!(!super::ITEMS.tip(stone).is_empty(), "a block's row's tip is shown too");
    }

    use super::*;

    /// A block of full stacks of 64 (stone stacks by 16 since ADR 0093).
    fn stone() -> u16 {
        BLOCKS.id("snow")
    }

    /// Decoration by age (the developer, 2026-12-26): each age has walls, a seat and a light of its own, every one of them made at
    /// the workbench, and an age's
    /// things take something of that age (red bricks and the checkered floor go by their look alone: coal-fired clay and laid marble).
    #[test]
    fn every_age_has_a_look_of_its_own() {
        let make = |id: u16| crate::recipes::RECIPES.rows.iter().find(|r| r.out.0 == id);
        for (from, news) in [
            (1800, &["plant fibre", "clay", "hide", "loose stone", "stone rubble"][..]),
            (1900, &["bronze ingot", "bronze plate", "bronze cog", "iron ingot", "iron plate", "copper pipe", "charcoal", "marble rubble"]),
            (2000, &["copper wire", "steel plate", "steel ingot", "plastic", "porcelain insulator", "copper cable"]),
            (2100, &["aluminium plate", "aluminium ingot"]),
            (2200, &["titanium plate", "duralumin plate", "duralumin tube", "composite panel", "gold nugget", "sintered regolith", "chip"]),
        ] {
            let of: Vec<_> = BLOCKS.placeable().filter(|d| (from..from + 100).contains(&d.id) && d.turn == 0).collect();
            assert!(of.len() >= 12 && of.iter().all(|d| d.decor), "{from}: {}", of.len());
            assert!(of.iter().filter(|d| d.model.is_none()).count() >= 3, "{from}: its walls and floors");
            assert!(of.iter().any(|d| d.seat) && of.iter().any(|d| d.light != [0.0; 3]), "{from}: a seat and a light");
            for d in of {
                let r = make(d.id).unwrap_or_else(|| panic!("no recipe makes {}", d.name));
                let takes = |n: &str| r.cells.iter().flatten().any(|any| any.contains(&ITEMS.named(n).unwrap()));
                assert!(news.iter().any(|n| takes(n)), "{} takes nothing of its age", d.name);
            }
        }
    }

    #[test]
    fn every_block_is_an_item_and_names_and_ids_are_unique() {
        let all: Vec<u16> = ITEMS.all().collect();
        assert!(BLOCKS.placeable().all(|d| all.contains(&d.id) && ITEMS.name(d.id) == d.name && ITEMS.stack(d.id) == d.stack));
        let mut names: Vec<&str> = all.iter().map(|&i| ITEMS.name(i)).collect();
        names.sort_unstable();
        let n = names.len();
        names.dedup();
        assert_eq!(names.len(), n, "a name twice");
        assert!(ITEMS.defs.iter().all(|d| d.id >= ITEM_BASE && (1..=STACK).contains(&d.stack) && BLOCKS.get(d.look).is_some()));
        // every block and item is in exactly one tab
        let mut tabbed: Vec<u16> = ITEMS.tabs.concat();
        tabbed.sort_unstable();
        assert_eq!(tabbed, ITEMS.shown);
        // what is left out is a state of something that is in: it drops that, or is a crop growing from what is planted
        // (and the cells of a balloon in flight, the [draft] hydrogen balloon: it packs whole into its block; and the monolith, which nobody can take)
        let out: Vec<&str> = all.iter().filter(|i| !tabbed.contains(i)).filter(|&&i| BLOCKS.get(i).is_none_or(|d| d.drops.is_none())).map(|&i| ITEMS.name(i)).collect();
        assert_eq!(out, ["potato sprout", "young potato", "grown potato", "ripe potato", "carrot sprout", "young carrot", "grown carrot", "ripe carrot", "dead crop", "cut block", "balloon envelope", "balloon basket", "wheat sprout", "young wheat", "grown wheat", "ripe wheat", "corn sprout", "young corn", "grown corn", "ripe corn", "turnip sprout", "young turnip", "grown turnip", "ripe turnip", "pumpkin sprout", "young pumpkin", "grown pumpkin", "ripe pumpkin", "large fuel tank interface", "tank plate", "rocket engine", "rocket stage", "rocket nose", "monolith", "monolith seam", "monolith afar", "monolith inlay"]);
        assert!(tabbed.iter().all(|&i| BLOCKS.get(i).is_none_or(|d| d.drops.is_none())), "a state of a block listed beside it");
        // one wooden door in the lists (bug 2026-11-25_20-00-42): its open twin and its top half are not
        let door: Vec<&str> = tabbed.iter().map(|&i| ITEMS.name(i)).filter(|n| n.ends_with(" door")).collect();
        assert_eq!(door, ["wooden door", "iron door", "sliding door"]);
        assert!(ITEMS.tabs.iter().all(|t| !t.is_empty()), "an empty tab");
        // the tabs sort the blocks by what they are for (the developer, 2026-12-09: 218 blocks stood under nature)
        let tab_of = |n: &str| TABS[ITEMS.tabs.iter().position(|t| t.contains(&ITEMS.named(n).unwrap())).unwrap()];
        for (n, t) in [("grass", "nature"), ("oak log", "plants"), ("cactus", "plants"), ("granite", "rocks"), ("malachite", "ores"), ("planks", "building"), ("iron door", "building"), ("armchair", "decoration"), ("electric lamp", "lights"), ("torch", "lights"), ("crusher", "machines"), ("stick", "materials"), ("copper ingot", "materials"), ("flint pick", "tools"), ("bucket", "tools"), ("berries", "food"), ("hide pack", "gear"), ("copper helmet", "gear"), ("oxygen tank", "gear")] {
            assert_eq!(tab_of(n), t, "{n}");
        }
        // a block with a model is a made thing or a plant: one left out of the lists would stand under nature
        let stray: Vec<&str> = ITEMS.tabs[0].iter().filter(|&&i| BLOCKS.get(i).is_some_and(|d| d.model.is_some())).map(|&i| ITEMS.name(i)).collect();
        assert!(stray.is_empty(), "in no tab of data/items.toml's [tabs]: {stray:?}");
        assert_eq!(ITEMS.named("Hide Pack").and_then(|i| ITEMS.get(i)).map(|d| d.pack), Some(18));
    }

    /// Everything there is to take has a look of its own (ADR 0452): a model, or a painting of its block. Left to the
    /// shader: the glass, which is clear, and fire, which is drawn moving.
    #[test]
    fn everything_listed_has_a_model_or_a_painting() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let there = |f: String| dir.join(f).exists();
        let bare: Vec<&str> = (ITEMS.shown.iter())
            .filter(|&&i| match BLOCKS.get(i) {
                Some(d) if i < ITEM_BASE => d.model.is_none() && d.rubble_of.is_none() && d.see != crate::blocks::See::Glass && !["", "_top", "_side"].iter().any(|s| there(format!("textures/{}{s}.png", d.name)) || there(format!("textures/hd/{}{s}.png", d.name))),
                _ => !there(format!("models/{}.toml", ITEMS.name(i))),
            })
            .map(|&i| ITEMS.name(i))
            .collect();
        assert_eq!(bare, ["fire"]);
        // (and none is a state of another: "rail 1", a turned twin)
        let states: Vec<&str> = ITEMS.shown.iter().map(|&i| ITEMS.name(i)).filter(|n| n.rsplit(' ').next().is_some_and(|w| w.parse::<u8>().is_ok())).collect();
        assert!(states.is_empty(), "{states:?}");
    }

    /// A row's name is looked up folded in case and with '_' for a space (`named`), so rows that fold to one name
    /// are refused here: a second row another case could never be found, and one named `foo_bar` no spelling could.
    #[test]
    fn item_names_that_the_lookup_folds_to_one_are_refused() {
        let add = |row: &str| Items::parse(&format!("{}\n{row}", crate::live::ITEMS_TOML));
        for (row, says) in [
            ("[[item]]\nname = \"Stick\"\nlook = \"stone\"\n", "used twice"),
            ("[[item]]\nname = \"Stone\"\nlook = \"stone\"\n", "block"),
            ("[[item]]\nname = \"foo_bar\"\nlook = \"stone\"\n", "spaces"),
        ] {
            let e = add(row).err().unwrap_or_else(|| panic!("{row} loaded"));
            assert!(e.contains(says), "{row}: {e}");
        }
    }

    /// Slots a thing goes into are those the list has (a bot's may be short): `give` never indexes past it.
    #[test]
    fn a_short_slot_list_takes_nothing_and_does_not_panic() {
        let pick = ITEMS.named("flint pick").unwrap();
        let mut short = vec![None; 3];
        assert_eq!(give(&mut short, Stack::new(pick, 5)), 2, "three one-stack tools fit, two do not");
    }

    #[test]
    fn bad_rows_are_refused_with_their_name() {
        for (row, says) in [
            ("[[item]]\nname='stone'\nlook='stone'", "block's"),
            ("[[item]]\nname='x'\nstack=65\nlook='stone'", "stack"),
            ("[[item]]\nname='x'\npack=10\nstack=1\nlook='stone'", "pack"),
            ("[[item]]\nname='x'\npack=9\nlook='stone'", "pack"),
            ("[[item]]\nname='x'\nlook='nothing'", "look"),
            ("[tabs]\nbuilding=['nothing']", "tabs.building"),
            ("[tabs]\nitems=['stone']", "no tab"),
            ("[tabs]\nmade=['stone']", "no tab"),
            ("[tabs]\nbuilding=['stone']\ndecoration=['stone']", "twice"),
            ("[tabs]\nbuilding=['open wooden door']", "to take"),
            ("[[item]]\nname='x'\nlook='stone'\n[tabs]\ntools=['x']\nfood=['x']", "twice"),
            ("[[item]]\nname='x'\nstack=1\nlook='stone'\ntool='pick'\nhead='bone'", "material"),
            ("[[material]]\nname='m'\nspeed=2\ngrade=1\nuses=9\n[[item]]\nname='x'\nlook='stone'\ntool='pick'\nhead='m'", "stacks by one"),
            ("[[material]]\nname='m'\nspeed=2\ngrade=1\nuses=9\n[[item]]\nname='x'\nstack=1\nlook='stone'\ntool='spoon'\nhead='m'", "tool"),
            ("[[material]]\nname='m'\nspeed=2\ngrade=9\nuses=9", "grade"),
            ("[[material]]\nname='m'\nspeed=2\ngrade=1\nuses=9\n[[material]]\nname='m'\nspeed=3\ngrade=1\nuses=9", "once"),
            ("[[item]]\nname='x'\nstack=1\nlook='stone'\ntool='pick'", "both"),
            // (ADR 0217: a copper bucket full of lava melts; a full one needs a bucket row and a fluid)
            ("[[item]]\nname='b'\nstack=1\nlook='copper'\nmelts=1085.0\n[[item]]\nname='x'\nstack=1\nlook='copper'\nfull=['lava', 'b']", "melts at"),
            ("[[item]]\nname='x'\nstack=1\nlook='copper'\nfull=['water', 'stick']", "no bucket"),
            ("[[item]]\nname='b'\nstack=1\nlook='copper'\nmelts=1085.0\n[[item]]\nname='x'\nstack=1\nlook='copper'\nfull=['mud', 'b']", "no fluid"),
            ("[[material]]\nname='m'\nspeed=2\ngrade=1\nuses=9\nprospect=-1", "prospect"),
            ("[[material]]\nname='m'\nspeed=2\ngrade=1\nuses=9\nprospect=500", "prospect"),
            ("[[material]]\nname='m'\nspeed=2\ngrade=1\nuses=9\n[[item]]\nname='x'\nstack=1\nlook='stone'\ntool='pick'\nhead='m'\nleaves='nothing'", "leaves"),
            ("[[item]]\nname='x'\nlook='stone'\nleaves='stone'", "leaves"),
            ("[[item]]\nname='x'\nlook='stone'\nfeeds=21", "feeds"),
        ] {
            let e = Items::parse(row).err().unwrap_or_default();
            assert!(e.contains(says), "{row}: {e}");
        }
        // a mineral's sample (data/minerals.toml) names an item of this file
        let text = include_str!("../../../data/items.toml").replace("\r\n", "\n").replace("name = \"gold nugget\"", "name = \"gold flake\"");
        let e = Items::parse(&text).err().unwrap_or_default();
        assert!(e.contains("sample 'gold nugget'"), "{e}");
    }

    /// Range by head (ADR 0242): a hammer prospects, further the better its metal, up to `PROSPECT_MAX`; no pick does
    /// (bugs/2026-12-25_06-49-26) but the flint one, which is all there is to find the first copper with.
    #[test]
    fn a_hammer_prospects_further_with_a_better_head_and_of_the_picks_only_the_flint_one() {
        let reach = |n: &str| ITEMS.get(ITEMS.named(n).unwrap()).unwrap().tool.as_ref().unwrap().prospects();
        assert_eq!(["copper pick", "bronze pick", "flint axe", "flint shovel"].map(reach), [None; 4]);
        assert_eq!(reach("flint pick"), Some(16.0));
        assert_eq!(["copper hammer", "bronze hammer"].map(reach), [Some(36.0), Some(48.0)]);
        let far = Tool { kind: Some("hammer".into()), speed: 2.0, grade: 1, uses: 1, prospect: PROSPECT_MAX, seeks: Vec::new(), leaves: None, draws: 0.0, watts: 0.0, metal: false };
        assert_eq!(far.prospects(), Some(PROSPECT_MAX as f64));
    }

    /// ADR 0110: every non-loose block names a tool of its kind (or every kind) at its grade, or says it waits for a
    /// `later` one; every named kind is in `blocks::TOOLS`.
    #[test]
    fn every_block_that_is_not_loose_has_a_tool_that_takes_it_or_waits() {
        let tools: Vec<&Tool> = ITEMS.defs.iter().filter_map(|d| d.tool.as_ref()).collect();
        assert!(!tools.is_empty(), "no tool in data/items.toml");
        for d in BLOCKS.placeable().filter(|d| !d.loose) {
            assert!(d.tool.as_deref().is_some_and(|t| crate::blocks::TOOLS.contains(&t)), "{} names no tool", d.name);
            // a flame is never taken (`Tool::takes`): digging it puts it out
            let reached = d.flame || tools.iter().any(|t| t.takes(d));
            assert!(reached != d.later, "{}: a tool takes it {reached}, later {}", d.name, d.later);
        }
        // every tool but the player drone's own is of one kind (ADR 0331: the hand axe, every kind at once, is gone), so none digs faster
        // a block that names another kind; the first tools, of flint, are grade 1 and faster than hands
        assert!(ITEMS.defs.iter().filter(|d| d.name != crate::avatar::ARM).filter_map(|d| d.tool.as_ref()).all(|t| t.kind.is_some()), "a tool of every kind");
        assert!(ITEMS.named("hand axe").is_none());
        for n in ["flint pick", "flint axe", "flint shovel", "flint knife"] {
            let t = ITEMS.get(ITEMS.named(n).unwrap()).unwrap().tool.as_ref().unwrap();
            assert!(t.grade == 1 && t.speed > 1.0, "{n}");
        }
        let (shovel, log) = (ITEMS.get(ITEMS.named("flint shovel").unwrap()).unwrap().tool.as_ref().unwrap(), BLOCKS.get(BLOCKS.id("log")).unwrap());
        assert_eq!(crate::edit::block_time(log, Some(shovel)), log.hardness, "a shovel digs a log as bare hands");
    }

    #[test]
    fn a_meal_wastes_the_least_and_frees_places() {
        let feeds = |i: &&Def| i.feeds;
        let foods = || ITEMS.defs.iter().filter(|d| d.feeds > 0 && d.crop.is_none());
        let (small, big) = (foods().min_by_key(feeds).unwrap(), foods().max_by_key(feeds).unwrap());
        assert!(small.feeds < big.feeds);
        let st = |d: &Def, n| Some(Stack::new(d.id, n));
        let slots = [Some(Stack::new(ITEMS.named("stick").unwrap(), 3)), st(small, 9), st(big, 4), None, st(small, 2)];
        assert_eq!(meal(&slots, crate::vitals::MAX), Some(2), "very hungry: the filling one");
        assert_eq!(meal(&slots, big.feeds - 1), Some(4), "the filling one kept, the smaller pile first");
        assert_eq!(meal(&slots, 1), Some(4), "all of them waste some: the least");
        assert_eq!(meal(&slots[..1], 20), None);
        let mut far = vec![None; SLOTS];
        far[CRAFT_AT] = st(big, 1);
        assert_eq!(meal(&far, 20), None, "not off the crafting grid");
        far[OFFHAND] = st(small, 1);
        assert_eq!(meal(&far, 20), Some(OFFHAND));
        let seed = ITEMS.defs.iter().find(|d| d.feeds > 0 && d.crop.is_some()).unwrap();
        assert_eq!(meal(&[st(seed, 1), st(small, 60)], 20), Some(1), "the seed kept");
        assert_eq!(meal(&[st(seed, 1)], 20), Some(0), "but eaten when there is nothing else");
    }

    /// The first foods (ADR 0210): what is found on the ground feeds; a block or a tool does not.
    #[test]
    fn foraged_food_feeds_and_other_things_do_not() {
        let feeds = |n: &str| ITEMS.get(ITEMS.named(n).unwrap()).unwrap().feeds;
        assert!(feeds("berries") > 0 && feeds("mushroom") > 0);
        assert_eq!((feeds("flint"), feeds("flint pick")), (0, 0));
    }

    /// ADR 0402: steam is worn in the pack's slot, a jetpack flies only while it has some, a tank alone never; it fills again.
    #[test]
    fn a_jetpack_flies_while_its_steam_lasts() {
        let mut s = vec![None; SLOTS];
        assert!(!jets(&s) && !use_steam(&mut s, 0.5));
        s[WORN] = Some(Stack::new(ITEMS.named("steam tank").unwrap(), 1));
        assert_eq!((worn_at(s[WORN].unwrap().item), worn_at(ITEMS.named("fibre cap").unwrap()), worn_at(ITEMS.named("stick").unwrap())), (Some(WORN), Some(WEAR_AT), None));
        assert!(ape_fits(&s) && !jets(&s) && steam_worn(&s).unwrap().1 == 1.0);
        s[WORN] = Some(Stack::new(ITEMS.named("steam jetpack").unwrap(), 1));
        let secs = steam_worn(&s).unwrap().0.seconds;
        let one = crate::phys::DT / secs;
        let mut n = 0;
        while jets(&s) {
            use_steam(&mut s, one);
            n += 1;
        }
        assert!((n as f64 * crate::phys::DT - secs).abs() < 0.1, "{n} steps");
        assert!(use_steam(&mut s, -0.25) && jets(&s) && (steam_worn(&s).unwrap().1 - 0.25).abs() < 0.01);
        use_steam(&mut s, -5.0);
        assert_eq!(s[WORN].unwrap().payload, 0, "never over full");
        // the client's own steps ahead of what it is told
        jetted_since(&mut s, 7);
        assert_eq!(s[WORN].unwrap().payload, 7);
        s[WORN] = None;
        jetted_since(&mut s, 7);
        assert_eq!(s[WORN], None, "taken off");
    }

    /// ADR 0402: a steam drill digs faster than a steel pick while steam is worn, and is no tool without.
    #[test]
    fn a_steam_drill_digs_on_steam() {
        let it = |n: &str| Some(Stack::new(ITEMS.named(n).unwrap(), 1));
        let mut s = vec![None; SLOTS];
        (s[0], s[1]) = (it("steam drill"), it("steel pick"));
        assert!(tool_at(&s, 0).is_none() && tool_at(&s, 1).is_some(), "no steam worn");
        assert_eq!(spent(&s, 0).unwrap().title, "The drill has no steam", "and it is said");
        s[WORN] = it("steam tank");
        assert!(spent(&s, 0).is_none() && spent(&s, 1).is_none());
        let (drill, pick) = (tool_at(&s, 0).unwrap(), tool_at(&s, 1).unwrap());
        let rubble = BLOCKS.get(BLOCKS.id("granite rubble")).unwrap();
        assert!(drill.fits(rubble) && !pick.fits(rubble) && !drill.fits(BLOCKS.get(BLOCKS.id("log")).unwrap()));
        assert!(drill.speed > 1.5 * pick.speed && drill.grade == pick.grade && drill.kind == pick.kind);
        assert_eq!(best_tool(&s, 1, |t| t.map_or(9.0, |t| 1.0 / t.speed)), 0);
        drew(&mut s, pick, &[rubble; 50]);
        assert_eq!(steam_worn(&s).unwrap().1, 1.0, "a pick takes none");
        let mut n = 0;
        while tool_at(&s, 0).is_some() {
            drew(&mut s, drill, &[rubble]);
            n += 1;
        }
        assert!((150..=250).contains(&n), "{n} blocks a tank");
        assert_eq!(best_tool(&s, 1, |t| t.map_or(9.0, |t| 1.0 / t.speed)), 1);
    }

    /// [draft] Battery tools: an electric drill digs granite faster than a steel pick while a charged battery pack is carried,
    /// takes its watts for the dig's seconds out of the pack, and with every pack empty digs as a bare hand.
    #[test]
    fn an_electric_drill_digs_on_its_pack() {
        let it = |n: &str| Some(Stack::new(ITEMS.named(n).unwrap(), 1));
        let mut s = vec![None; SLOTS];
        (s[0], s[1]) = (it("electric drill"), it("steel pick"));
        assert!(tool_at(&s, 0).is_none(), "no pack: no tool");
        s[ROWS_AT + 3] = it("battery pack");
        let full = charge_left(s[ROWS_AT + 3].unwrap()).unwrap();
        assert!((200e3..=400e3).contains(&full), "{full} J");
        let granite = BLOCKS.get(BLOCKS.id("granite")).unwrap();
        let (drill, pick) = (tool_at(&s, 0).unwrap(), tool_at(&s, 1).unwrap());
        let t = crate::edit::block_time(granite, Some(drill)) as f64;
        assert!(t < 0.5 * crate::edit::block_time(granite, Some(pick)) as f64, "{t} s against the pick's");
        drew(&mut s, pick, &[granite]);
        assert_eq!(charge_left(s[ROWS_AT + 3].unwrap()), Some(full), "a pick takes none");
        drew(&mut s, drill, &[granite]);
        let used = full - charge_left(s[ROWS_AT + 3].unwrap()).unwrap();
        assert!((used - drill.watts * t).abs() < 1.0, "{used} J for {t} s at {} W", drill.watts);
        let mut n = 1;
        while tool_at(&s, 0).is_some() {
            drew(&mut s, drill, &[granite]);
            n += 1;
        }
        assert_eq!(charge_left(s[ROWS_AT + 3].unwrap()), Some(0.0));
        assert!((full / used - n as f64).abs() < 2.0, "{n} blocks a pack");
        assert_eq!(crate::edit::block_time(granite, tool_at(&s, 0)), granite.hardness, "an empty pack: a bare hand");
        // a pack in a row no pack worn opens is not carried (the review)
        s[ROWS_AT + BASE_ROWS + 2] = it("battery pack");
        assert!(tool_at(&s, 0).is_none(), "a closed row's pack");
        // another pack carried is the next one drawn
        s[OFFHAND] = it("battery pack");
        assert!(tool_at(&s, 0).is_some());
        // the chainsaw takes wood, the grinder only what is metal
        let (saw, grinder) = (tool(it("chainsaw")).unwrap(), tool(it("angle grinder")).unwrap());
        let get = |n: &str| BLOCKS.get(BLOCKS.id(n)).unwrap();
        assert!(drill.fits(get("granite rubble")) && !saw.fits(get("granite rubble")) && !grinder.fits(get("granite rubble")), "the drill takes the rubble too");
        assert!(saw.fits(get("log")) && !saw.fits(granite) && saw.watts > drill.watts);
        assert!(grinder.fits(get("steel")) && grinder.fits(get("electric furnace")) && !grinder.fits(granite) && !grinder.fits(get("log")));
        assert!(crate::edit::block_time(get("steel"), Some(grinder)) < 0.5 * crate::edit::block_time(get("steel"), Some(pick)));
    }

    /// [draft] A battery pack charged: what it lacks taken, never over full; the joules it took.
    #[test]
    fn a_battery_pack_charges_to_full() {
        let mut st = Stack { payload: 1000, ..Stack::new(ITEMS.named("battery pack").unwrap(), 1) };
        let full = ITEMS.get(st.item).unwrap().battery.unwrap();
        assert_eq!(charge_left(st), Some(full - 1000.0));
        assert_eq!(charge_pack(&mut st, 400.0), 400.0);
        assert_eq!(charge_pack(&mut st, 5000.0), 600.0);
        assert_eq!((charge_left(st), charge_pack(&mut st, 1.0)), (Some(full), 0.0));
        // whole joules only (the review): under one in moves none, a draw of a part takes a whole one
        st.payload = 10;
        assert_eq!((charge_pack(&mut st, 0.7), charge_left(st)), (0.0, Some(full - 10.0)));
        assert_eq!((charge_pack(&mut st, 2.9), charge_left(st)), (2.0, Some(full - 8.0)));
        assert_eq!((charge_pack(&mut st, -0.4), charge_left(st)), (-1.0, Some(full - 9.0)));
        assert_eq!(charge_left(Stack::new(ITEMS.named("steel pick").unwrap(), 1)), None);
    }

    /// ADR 0402: a whole copper set keeps a third off a blow, worn and not carried; never all of one.
    #[test]
    fn armour_worn_takes_its_share_off_a_blow() {
        let mut s = vec![None; SLOTS];
        let mut kept = 0.0;
        assert_eq!((armoured(&s, 3, &mut kept), armoured(&s, 0, &mut kept)), (3, 0));
        for (k, n) in ["copper helmet", "copper chestplate", "copper leggings", "copper boots"].iter().enumerate() {
            s[k] = Some(Stack::new(ITEMS.named(n).unwrap(), 1));
        }
        assert_eq!(armour(&s), 0.0, "carried, it keeps nothing off");
        (0..4).for_each(|k| s.swap(k, wear_slot([6, 4, 5, 7][k])));
        assert!(ape_fits(&s) && (0.30..0.36).contains(&armour(&s)), "{}", armour(&s));
        // a hundred bites of 2: a third off with the set, and a helmet alone its 7 %
        let hundred = |s: &[Slot]| {
            let mut kept = 0.0;
            (0..100).map(|_| armoured(s, 2, &mut kept) as u32).sum::<u32>()
        };
        assert_eq!(hundred(&s), 134);
        [4, 5, 7].iter().for_each(|&k| s[wear_slot(k)] = None);
        assert_eq!(hundred(&s), 186);
        // ADR 0480: iron's set keeps off 45 %, steel's 55 %, each piece more than copper's
        for (set, all) in [("iron", 0.45), ("steel", 0.55)] {
            let mut t = ape();
            for (k, n) in [(6, "helmet"), (4, "chestplate"), (5, "leggings"), (7, "boots")] {
                let n = format!("{set} {n}");
                t[wear_slot(k)] = Some(Stack::new(ITEMS.named(&n).unwrap(), 1));
                let copper = ITEMS.get(ITEMS.named(&n.replace(set, "copper")).unwrap()).unwrap().armour;
                assert!(ITEMS.get(t[wear_slot(k)].unwrap().item).unwrap().armour > copper, "{n}");
            }
            assert!(ape_fits(&t) && (armour(&t) - all).abs() < 1e-6, "{set}: {}", armour(&t));
        }
    }

    /// [draft] The lunar armour: helium-3 flies it for its ten minutes and no faster than its drive, fills it by whole ones, and no charger does.
    #[test]
    fn lunar_armour_flies_while_its_helium_lasts() {
        let it = |n: &str, k: u16| Some(Stack::new(ITEMS.named(n).unwrap(), k));
        let world = crate::world::World::new(256, 32, 1);
        let up = |h: f64| crate::phys::Player::at(world.bodies[0].centre + glam::DVec3::Z * (world.bodies[0].radius + h), glam::DVec3::X);
        let p = up(50.0);
        let inp = crate::phys::Input { fly: 500.0, jump: true, ..Default::default() };
        let mut s = ape();
        assert_eq!(flown(&world, &p, &s, inp).fly, 0.0, "nothing worn");
        s[WEAR_AT + 1] = it("space suit", 1);
        assert_eq!(flown(&world, &p, &s, inp).fly, 0.0, "a plain suit flies not");
        s[WEAR_AT + 1] = it("lunar armour", 1);
        assert!(ape_fits(&s));
        let d = drives(&s).unwrap();
        let f = flown(&world, &p, &s, inp);
        assert_eq!((f.fly, f.jump), (d.speed as f32, true));
        let at = |h: f64| flown(&world, &up(h), &s, inp);
        assert_eq!((at(d.ceiling + 5.0).jump, at(d.ceiling + 5.0).fly), (false, d.speed as f32), "no higher");
        assert_eq!(at(d.ceiling + 50.0).fly, 0.0);
        let mut n = 0;
        while drives(&s).is_some() {
            burn(&mut s, 1.0);
            n += 1;
        }
        assert!((599..=601).contains(&n), "{n} s");
        assert_eq!(charge(s[WEAR_AT + 1].as_mut().unwrap(), 1e6), 0.0, "no battery");
        s[0] = it("helium-3", 40);
        assert_eq!((refuel(&mut s, 0), s[0]), (Some(40), None));
        s[0] = it("helium-3", 40);
        assert_eq!((refuel(&mut s, 0), s[0].unwrap().n), (Some(d.helium - 40), 80 - d.helium));
        assert_eq!(refuel(&mut s, 0), None, "full");
        s[1] = it("stick", 1);
        burn(&mut s, 60.0);
        assert_eq!(refuel(&mut s, 1), None, "a stick is no fuel");
    }

    /// A tool's payload counts its digs (ADR 0110): it wears one a dig and is gone at its last, leaving its twig.
    #[test]
    fn a_tool_wears_one_use_a_dig_and_is_gone_at_its_last() {
        let axe = ITEMS.named("flint pick").unwrap();
        let uses = ITEMS.get(axe).unwrap().tool.as_ref().unwrap().uses;
        let mut slot = Some(Stack::new(axe, 1));
        assert_eq!(left(slot), Some(uses));
        for k in 1..uses {
            assert!(!wear(&mut slot), "gone after {k}");
            assert_eq!(left(slot), Some(uses - k));
        }
        assert!(wear(&mut slot) && slot == Some(Stack::new(ITEMS.named("twig").unwrap(), 1)));
        // a stack that is no tool wears nothing
        let mut stone = Some(Stack::new(BLOCKS.id("stone"), 3));
        assert!(!wear(&mut stone) && stone == Some(Stack::new(BLOCKS.id("stone"), 3)) && left(stone).is_none());
        // the block it digs: its own kind only; stone is the flint pick's to take, copper waits for grade 2
        let t = tool(Some(Stack::new(axe, 1))).unwrap();
        let get = |n: &str| BLOCKS.get(BLOCKS.id(n)).unwrap();
        assert!(t.takes(get("stone")) && !t.fits(get("log")) && t.fits(get("copper")) && !t.takes(get("copper")));
        assert!(hard_rock(get("granite")) && !hard_rock(get("gravel")) && !hard_rock(get("dirt")) && !hard_rock(get("log")) && !hard_rock(get("stone rubble")));
    }

    /// Copper (draft ADR recipe-list-and-copper-tools): hafted copper tools are their kind at speed 4, grade 2, 160
    /// uses, leave a stick at last use; the hammer fits no block yet; the pick only digs.
    #[test]
    fn copper_tools_take_grade_two_of_their_kind_and_leave_a_stick() {
        let stick = ITEMS.named("stick").unwrap();
        for (name, kind) in [("copper pick", "pick"), ("copper axe", "axe"), ("copper shovel", "shovel"), ("copper knife", "knife"), ("copper hammer", "hammer")] {
            let id = ITEMS.named(name).unwrap_or_else(|| panic!("no {name}"));
            let t = tool(Some(Stack::new(id, 1))).unwrap();
            assert_eq!((t.kind.as_deref(), t.speed, t.grade, t.uses, t.leaves), (Some(kind), 4.0, 2, 160, Some(stick)), "{name}");
            let of_kind: Vec<_> = BLOCKS.placeable().filter(|d| d.tool.as_deref() == Some(kind)).collect();
            assert_eq!(of_kind.is_empty(), kind == "hammer", "{name}");
            assert!(of_kind.iter().all(|d| t.fits(d) && t.takes(d) == (d.grade <= 2 && !d.flame)), "{name}");
            let mut slot = Some(Stack::new(id, 1));
            for k in 1..t.uses {
                assert!(!wear(&mut slot), "{name} gone after {k}");
            }
            assert!(wear(&mut slot) && slot == Some(Stack::new(stick, 1)), "{name}: {slot:?}");
        }
        let pick = tool(Some(Stack::new(ITEMS.named("copper pick").unwrap(), 1))).unwrap();
        assert!(pick.takes(BLOCKS.get(BLOCKS.id("copper")).unwrap()) && pick.prospects().is_none());
    }

    /// ADR 0479, 0481: armour goes in its own four slots, over the cap, shirt, trousers and boots, never in theirs.
    /// Copper keeps far less cold off than the cloth under it; seen, the armour hides what it is worn over.
    #[test]
    fn armour_goes_over_clothes_in_its_own_slots() {
        let it = |n: &str| ITEMS.named(n).unwrap_or_else(|| panic!("{n}"));
        let one = |n: &str| Some(Stack::new(it(n), 1));
        let mut s = ape();
        (s[WEAR_AT], s[WEAR_AT + 1], s[WEAR_AT + 2], s[WEAR_AT + 3]) = (one("leather cap"), one("leather chestpiece"), one("leather pants"), one("leather boots"));
        (s[ARMOUR_AT], s[ARMOUR_AT + 1], s[ARMOUR_AT + 2], s[ARMOUR_AT + 3]) = (one("copper chestplate"), one("copper leggings"), one("copper helmet"), one("copper boots"));
        assert!(ape_fits(&s));
        assert_eq!(["copper chestplate", "copper leggings", "copper helmet", "steel boots", "fibre shirt"].map(|n| worn_at(it(n))), [ARMOUR_AT, ARMOUR_AT + 1, ARMOUR_AT + 2, ARMOUR_AT + 3, WEAR_AT + 1].map(Some));
        for (k, n) in [(WEAR_AT + 1, "copper chestplate"), (ARMOUR_AT, "fibre shirt"), (ARMOUR_AT + 1, "copper chestplate"), (WEAR_AT, "iron helmet"), (ARMOUR_AT + 3, "leather boots")] {
            let mut t = s.clone();
            t[k] = one(n);
            assert!(!ape_fits(&t), "{n} in slot {k}");
        }
        let w = |n: &str| ITEMS.get(it(n)).unwrap().warmth;
        assert!(w("copper chestplate") * 4.0 <= w("leather chestpiece") && w("copper leggings") * 4.0 <= w("leather pants") && w("copper helmet") * 2.0 <= w("leather cap"));
        assert_eq!(seen_worn(&s)[..4], [it("copper helmet"), it("copper chestplate"), it("copper leggings"), it("copper boots")]);
        (s[ARMOUR_AT], s[ARMOUR_AT + 2]) = (None, None);
        assert_eq!(seen_worn(&s)[..2], [it("leather cap"), it("leather chestpiece")]);
        // a suit is seen from head to feet, but for the armour over it
        let mut suited = s.clone();
        (suited[WEAR_AT + 1], suited[ARMOUR_AT]) = (one("space suit"), one("steel chestplate"));
        assert_eq!(seen_worn(&suited)[..4], [it("space suit"), it("steel chestplate"), it("copper leggings"), it("copper boots")]);
        // the back's: a pack is seen as steam gear is (F9, 2026-12-23: "I cannot see the pack on my back")
        assert_eq!(seen_worn(&s)[4], 0);
        for n in ["basket", "hide pack", "frame pack", "steam jetpack"] {
            s[WORN] = one(n);
            assert_eq!(seen_worn(&s)[4], it(n), "{n}");
        }
    }

    #[test]
    fn clothes_go_only_on_their_part_and_keep_warm() {
        let it = |n: &str| ITEMS.named(n).unwrap_or_else(|| panic!("{n}"));
        let mut s = ape();
        assert!(ape_fits(&s) && warmth(&s) == 0.0);
        s[WEAR_AT] = Some(Stack::new(it("fibre cap"), 1));
        s[WEAR_AT + 1] = Some(Stack::new(it("leather chestpiece"), 1));
        s[WEAR_AT + 3] = Some(Stack::new(it("fibre boots"), 1));
        assert!(ape_fits(&s));
        let w = |n: &str| ITEMS.get(it(n)).unwrap().warmth as f64;
        assert!((warmth(&s) - (w("fibre cap") + w("leather chestpiece") + w("fibre boots"))).abs() < 1e-9);
        // a shirt on the head, a stone on the legs, two boots in one: refused
        for (k, st) in [(0, Stack::new(it("fibre shirt"), 1)), (2, Stack::new(stone(), 1))] {
            let mut t = s.clone();
            t[WEAR_AT + k] = Some(st);
            assert!(!ape_fits(&t), "slot {k}");
        }
        // clothes in the rows are only carried: no warmth
        let mut t = ape();
        t[0] = Some(Stack::new(it("leather pants"), 1));
        assert_eq!(warmth(&t), 0.0);
        // the leather set is warmer than the fibre one
        let set = |m: &str, top: &str| [format!("{m} cap"), format!("{m} {top}"), format!("{m} pants"), format!("{m} boots")].iter().map(|n| w(n)).sum::<f64>();
        assert!(set("leather", "chestpiece") > set("fibre", "shirt") && set("fibre", "shirt") > 0.0);
    }

    #[test]
    fn stacks_merge_up_to_their_size_then_fill_empty_slots() {
        let mut s = ape();
        assert_eq!(give(&mut s, Stack::new(stone(), 50)), 0);
        assert_eq!(give(&mut s, Stack::new(stone(), 30)), 0);
        assert_eq!((s[0], s[1]), (Some(Stack::new(stone(), 64)), Some(Stack::new(stone(), 16))));
        // the hotbar and the ape's two rows and no pack: 1728 fit, the rest is handed back
        assert_eq!(give(&mut s, Stack::new(stone(), 1800)), 1800 - (1728 - 80));
        assert!(s[WORN].is_none() && s[ROWS_AT + BASE_ROWS..].iter().all(Option::is_none) && ape_fits(&s));
        assert!(take(&mut s, stone(), 100) && count(&s, stone()) == 1628 && s[0].is_none());
        assert!(!take(&mut s, stone(), 1629) && count(&s, stone()) == 1628, "all or nothing");
    }

    #[test]
    fn the_move_rule_moves_merges_swaps_or_refuses() {
        let (d, st) = (BLOCKS.id("dirt"), stone());
        let mut a: Vec<Slot> = vec![Some(Stack::new(st, 10)), None, Some(Stack::new(d, 60)), Some(Stack::new(d, 10))];
        assert!(shift(&mut a, 0, None, 1, 4), "a part into an empty slot");
        assert_eq!((a[0].unwrap().n, a[1].unwrap().n), (6, 4));
        assert!(shift(&mut a, 3, None, 2, 10), "onto the same item: what has room");
        assert_eq!((a[2].unwrap().n, a[3].unwrap().n), (64, 6));
        assert!(!shift(&mut a, 3, None, 2, 6), "onto a full stack: nothing");
        assert!(!shift(&mut a, 3, None, 0, 3), "a part onto another item: nothing");
        assert!(shift(&mut a, 3, None, 0, 6), "a whole stack onto another: a swap");
        assert_eq!((a[0].unwrap().item, a[3].unwrap().item), (d, st));
        assert!(!shift(&mut a, 0, None, 0, 1) && !shift(&mut a, 9, None, 0, 1) && !shift(&mut a, 1, None, 0, 0) && !shift(&mut a, 1, None, 0, 5));
        // between two holders
        let mut pile: Vec<Slot> = vec![None; PILE_SLOTS];
        assert!(shift(&mut a, 2, Some(&mut pile), 3, 64) && a[2].is_none() && pile[3].unwrap().n == 64);
    }

    /// bugs/2026-11-28_22-33-58: a fresh ape has two rows past the hotbar without a pack; packs open rows past those.
    #[test]
    fn a_fresh_ape_has_two_rows_and_a_pack_opens_more() {
        let s = ape();
        assert_eq!((open(&s), usable(&s).count()), (ROWS_AT + 18, HOTBAR + 18));
        assert_eq!(give(&mut ape(), Stack::new(stone(), 64 * 27 + 5)), 5);
    }

    #[test]
    fn a_pack_opens_its_rows_and_cannot_leave_while_they_hold_things() {
        let basket = ITEMS.named("basket").unwrap();
        let mut s = ape();
        s[0] = Some(Stack::new(basket, 1));
        // into the worn slot: the rows open
        assert!(shift(&mut s, 0, None, WORN, 1) && ape_fits(&s) && open(&s) == ROWS_AT + BASE_ROWS + 9);
        assert_eq!(give(&mut s, Stack::new(stone(), 64 * 36)), 0);
        assert!(s[ROWS_AT + BASE_ROWS + 8].is_some());
        // taken off with its rows full: the slots break the rule, so the server refuses the move
        let mut t = s.clone();
        t[0] = None;
        assert!(shift(&mut t, WORN, None, 0, 1) && !ape_fits(&t), "rows full and no pack");
        // stone in the worn slot breaks the rule too
        let mut v = ape();
        v[WORN] = Some(Stack::new(stone(), 1));
        assert!(!ape_fits(&v));
    }

    #[test]
    fn old_counts_become_stacks_in_block_id_order() {
        let (d, st) = (BLOCKS.id("dirt"), stone());
        let s = from_counts(&[(st, 70), (d, 3)]);
        let want = if d < st { vec![Stack::new(d, 3), Stack::new(st, 64), Stack::new(st, 6)] } else { vec![Stack::new(st, 64), Stack::new(st, 6), Stack::new(d, 3)] };
        assert_eq!(s, want.into_iter().map(Some).collect::<Vec<_>>());
    }
    #[test]
    fn sort_merges_the_pack_and_lays_it_in_the_lists_order_leaving_the_hotbar() {
        use super::*;
        let id = |n: &str| ITEMS.named(n).unwrap();
        let (flint, stick) = (id("flint"), id("stick"));
        let rank = |i: u16| ITEMS.all().position(|j| j == i).unwrap();
        let (first, second) = if rank(flint) < rank(stick) { (flint, stick) } else { (stick, flint) };
        let mut s = ape();
        s[2] = Some(Stack::new(second, 3));
        s[ROWS_AT + 1] = Some(Stack::new(second, 10));
        s[ROWS_AT + 4] = Some(Stack::new(first, 2));
        s[ROWS_AT + 9] = Some(Stack::new(second, 4));
        s[ROWS_AT + 17] = Some(Stack::new(first, 5));
        let before = (count(&s, first), count(&s, second));
        let moves = sort_moves(&s, 0);
        assert!(!moves.is_empty(), "an untidy pack moves");
        for (a, b, n) in moves {
            assert!(shift(&mut s, a, None, b, n) && ape_fits(&s), "each move is a plain one: {a} {b} {n}");
        }
        assert_eq!((count(&s, first), count(&s, second)), before, "nothing made or lost");
        assert_eq!(s[2], Some(Stack::new(second, 3)), "the hotbar is not the pack's");
        assert_eq!(&s[ROWS_AT..ROWS_AT + 3], &[Some(Stack::new(first, 7)), Some(Stack::new(second, 14)), None], "merged, in order");
        assert!(s[ROWS_AT + 3..APE_SLOTS].iter().all(Option::is_none));
        assert!(sort_moves(&s, 0).is_empty(), "sorted already: nothing to move");
    }

    #[test]
    fn a_locked_slot_stays_when_the_pack_is_sorted_or_put_away() {
        use super::*;
        let id = |n: &str| ITEMS.named(n).unwrap();
        let (flint, stick) = (id("flint"), id("stick"));
        let mut s = ape();
        s[ROWS_AT + 1] = Some(Stack::new(flint, 3));
        s[ROWS_AT + 6] = Some(Stack::new(flint, 4));
        s[ROWS_AT + 7] = Some(Stack::new(stick, 5));
        // the first place, empty, and the flint of the seventh
        let locked = 1 << ROWS_AT | 1 << (ROWS_AT + 6);
        let chest = vec![Some(Stack::new(flint, 1)), None];
        assert_eq!(stack_moves(&s, &chest, locked), [(ROWS_AT + 1, 0, 3)]);
        for (a, b, n) in sort_moves(&s, locked) {
            assert!(shift(&mut s, a, None, b, n));
        }
        assert_eq!((s[ROWS_AT], s[ROWS_AT + 6]), (None, Some(Stack::new(flint, 4))));
        assert!(s[ROWS_AT + 1].is_some() && s[ROWS_AT + 2].is_some() && s[ROWS_AT + 7].is_none(), "the rest is tidied round them");
        const { assert!(APE_SLOTS <= 64) }; // a bit each
    }

    /// A chest sorts as the pack does, all its slots (bugs/2026-11-30_20-24-43).
    #[test]
    fn a_chest_sorts_all_its_slots() {
        use super::*;
        let id = |n: &str| ITEMS.named(n).unwrap();
        let (flint, stick) = (id("flint"), id("stick"));
        let rank = |i: u16| ITEMS.all().position(|j| j == i).unwrap();
        let (first, second) = if rank(flint) < rank(stick) { (flint, stick) } else { (stick, flint) };
        let mut c: Vec<Slot> = vec![None; CHEST_SLOTS];
        c[0] = Some(Stack::new(second, 3));
        c[5] = Some(Stack::new(first, 2));
        c[17] = Some(Stack::new(second, 4));
        let moves = sort_moves_in(&c, (0..CHEST_SLOTS).collect());
        for (a, b, n) in moves {
            assert!(shift(&mut c, a, None, b, n), "{a} {b} {n}");
        }
        assert_eq!(&c[..3], &[Some(Stack::new(first, 2)), Some(Stack::new(second, 7)), None]);
    }

    #[test]
    fn quick_stack_moves_from_the_pack_what_the_container_holds() {
        use super::*;
        let id = |n: &str| ITEMS.named(n).unwrap();
        let (flint, stick, fibre) = (id("flint"), id("stick"), id("plant fibre"));
        let mut s = ape();
        s[0] = Some(Stack::new(flint, 4));
        s[ROWS_AT] = Some(Stack::new(flint, 6));
        s[ROWS_AT + 3] = Some(Stack::new(stick, ITEMS.stack(stick)));
        s[ROWS_AT + 5] = Some(Stack::new(fibre, 2));
        let mut chest = vec![None; CHEST_SLOTS];
        chest[2] = Some(Stack::new(flint, 1));
        chest[7] = Some(Stack::new(stick, ITEMS.stack(stick) - 1));
        for (a, k, n) in stack_moves(&s, &chest, 0) {
            assert!(shift(&mut s, a, Some(&mut chest), k, n), "a plain move: {a} {k} {n}");
        }
        assert_eq!((s[0], s[ROWS_AT], s[ROWS_AT + 3], s[ROWS_AT + 5]), (Some(Stack::new(flint, 4)), None, None, Some(Stack::new(fibre, 2))), "the hotbar and what the chest lacks stay");
        assert_eq!(chest[2], Some(Stack::new(flint, 7)));
        assert_eq!(chest[7].map(|t| t.n), Some(ITEMS.stack(stick)), "onto its stack first");
        assert_eq!(count(&chest, stick), ITEMS.stack(stick) as u32 * 2 - 1, "the rest into an empty slot");
        assert_eq!(count(&chest, fibre), 0);
    }

    #[test]
    fn a_drag_spreads_a_lifted_stack_evenly_or_one_each() {
        use super::*;
        let id = |n: &str| ITEMS.named(n).unwrap();
        let (flint, stick) = (Stack::new(id("flint"), 1), Stack::new(id("stick"), 1));
        let max = ITEMS.stack(flint.item);
        let over = [None, Some(Stack::new(flint.item, max - 1)), Some(stick), None, None];
        // 10 over five: the stick's slot none, the near-full one its room, the empties 10 / 4 each
        assert_eq!(spread(flint, 10, &over, false), vec![2, 1, 0, 2, 2]);
        // right: one each while they last
        assert_eq!(spread(flint, 10, &over, true), vec![1, 1, 0, 1, 1]);
        assert_eq!(spread(flint, 2, &over, true), vec![1, 1, 0, 0, 0]);
        // fewer than the slots: one each to the first
        assert_eq!(spread(flint, 2, &[None, None, None], false), vec![1, 1, 0]);
    }

    #[test]
    fn a_double_click_gathers_the_item_up_to_a_full_stack() {
        use super::*;
        let id = |n: &str| ITEMS.named(n).unwrap();
        let flint = id("flint");
        let max = ITEMS.stack(flint);
        let mut s = ape();
        s[ROWS_AT + 2] = Some(Stack::new(flint, 3));
        s[1] = Some(Stack::new(flint, max - 2));
        s[ROWS_AT + 7] = Some(Stack::new(flint, 1));
        s[ROWS_AT + 9] = Some(Stack::new(id("stick"), 2));
        s[CRAFT_AT] = Some(Stack::new(flint, 5));
        for (a, b, n) in gather_moves(&s, ROWS_AT + 2) {
            assert_eq!(b, ROWS_AT + 2);
            assert!(shift(&mut s, a, None, b, n), "a plain move: {a} {b} {n}");
        }
        assert_eq!(s[ROWS_AT + 2], Some(Stack::new(flint, max)), "full");
        assert_eq!((s[ROWS_AT + 7], s[1].map(|t| t.n)), (None, Some(max - 2 - (max - 4))), "the small one first, then from the big one");
        assert_eq!(s[CRAFT_AT], Some(Stack::new(flint, 5)), "the grid is not gathered from");
        // a short list of slots (a bot before its first inventory): nothing, no panic (the review)
        let short = vec![Some(Stack::new(flint, 1)), None, Some(Stack::new(flint, 2))];
        assert!(gather_moves(&short, 0).is_empty() && sort_moves(&short, 0).is_empty());
    }

    #[test]
    fn the_tool_picked_is_the_hotbars_fastest_and_the_hand_kept_on_a_tie() {
        use super::*;
        let id = |n: &str| ITEMS.named(n).unwrap();
        let granite = crate::blocks::BLOCKS.get(crate::blocks::BLOCKS.id("granite")).unwrap();
        let time = |t: Option<&Tool>| crate::edit::block_time(granite, t);
        let mut s = ape();
        s[0] = Some(Stack::new(id("stick"), 3));
        s[2] = Some(Stack::new(id("flint pick"), 1));
        s[6] = Some(Stack::new(id("copper pick"), 1));
        s[ROWS_AT] = Some(Stack::new(id("copper pick"), 1));
        let pick = tool(s[6]);
        assert!(time(pick) < time(tool(s[2])) && time(tool(s[2])) < time(None), "the pick is the fastest on granite");
        assert_eq!(best_tool(&s, 0, time), 6, "the pick, from the hotbar");
        s[6] = None;
        assert_eq!(best_tool(&s, 0, time), 2, "never the pack's pick");
        // nothing faster than what is in hand: the hand kept
        assert_eq!(best_tool(&s, 2, time), 2);
        let dirt = |_: Option<&Tool>| 1.0;
        assert_eq!(best_tool(&s, 4, dirt), 4, "a tie keeps the hand");
    }

}
