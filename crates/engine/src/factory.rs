//! The factory overview (ADR 0592, the map's Factory view): what a planet's machines made and used of each item, per minute, and which of them stand still and
//! why. The server counts as its machines work (`Count`) and looks the machines over only while someone has the overview open.
use crate::needs::{Need, NEEDS};
use crate::output::{Graph, Moved, Output, POWER};
use crate::world::Block;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};

/// Why a machine stands still, or works slowly (`Slow`, `Hot`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Why {
    /// Its network gives it nothing, or it is on none; it gets under `SLOW` of its power.
    NoPower,
    Slow,
    /// No shaft turns it, and no wire reaches it.
    NoShaft,
    /// Its fuel is gone; it has fuel and needs a spark.
    NoFuel,
    NotLit,
    /// A boiler's inlets are dry; a fire, by its fuel and its bellows, too cold for the work in it.
    NoWater,
    Cold,
    /// It waits for something to work on (`Stuck::item`, where one is known).
    NoInput,
    /// What it made (`Stuck::item`) has no room.
    Full,
    /// An assembler with no recipe chosen.
    NoRecipe,
    /// Too hot to work at half its speed; waiting on its vacuum; air it cannot work; no sun on it.
    Hot,
    NoVacuum,
    WrongAir,
    NoSun,
    /// Not in the one kind of place it works in (`recipes::Stands`): no methane touches it, no geyser is under it, no hot vent by it.
    NoMethane,
    NoGeyser,
    NoVent,
    /// A drill or a digger with nothing left to dig.
    Done,
    /// A signal ([draft], `signal`) tells it to stand still: no trouble, it has done enough for now.
    Held,
    // The rest only the one looked at says (`Server::by_hand`): what a hand feeds or joins is no trouble of a factory's.
    /// A dynamo, bellows or a pump on a line with no engine.
    NoTurn,
    /// Metal to cast and no mould; `item`: too little of it, no use in this, not whole (a bucket part full).
    NoMould,
    More,
    Wrong,
    Part,
    /// Too little oxygen for a fire.
    NoAir,
    /// Dust in the air spoils more than half of what it makes (a chip fab out of its clean room).
    Dusty,
    /// An end of a belt tunnel with no other end in reach.
    NoEnd,
    /// A dust storm jams it: it has no roof (`duststorm::jammed`).
    Jammed,
    /// Acid rain stopped it (`acidrain`): it waits for a steel plate.
    Eaten,
    /// It is joined to a portable boiler that has no steam up: the boiler wants seeing to, not the shaft.
    NoSteam,
    /// Its boiler has steam up and cannot turn all that is on the line.
    Heavy,
    /// (Only the one looked at too.) A water wheel no river flows through; a pump with no water under its intake.
    NoStream,
    NoIntake,
    /// What it holds is worked in a crucible.
    NoCrucible,
    /// What it holds needs a hotter furnace: `Stuck::item`, that furnace.
    Hotter,
    /// Its fuel lies among what it is to work.
    Misplaced,
    /// A windmill's bearing: its rotor not set turning; too little wind along its axle; a world with no wind; furled in a storm.
    NoRotor,
    Calm,
    Windless,
    Furled,
    /// A flux mast with no giant's field round it, and one with a roof over it.
    NoField,
    Roofed,
    /// A rectenna on a world with no power satellite; one whose satellites are all below its horizon.
    NoBeam,
    Below,
    /// A geothermal well: none bored under its head; one that ends in rock too cool; under a drill head, one that is hot enough for a well head.
    NoBore,
    CoolRock,
    Bored,
}

impl Why {
    /// Told as one row whatever the machines are: one thing mends them all.
    pub fn shared(self) -> bool {
        matches!(self, Why::NoPower | Why::Slow | Why::NoSun)
    }

    /// It stands still because enough was made, or a signal says so: no trouble, and no alarm (`alarms`).
    pub fn rests(self) -> bool {
        matches!(self, Why::Full | Why::Held)
    }

    /// What its signal light shows for this.
    pub fn sign(self) -> Sign {
        match self {
            Why::NoInput | Why::Full | Why::Held | Why::NoRecipe | Why::NoSun | Why::Slow | Why::Dusty | Why::Jammed => Sign::Waits,
            _ => Sign::Stuck,
        }
    }

    /// What the machine needs next, for the panel of the one looked at; `item`: what it waits for or is full of, where that is known.
    /// (No commas: the panel parts its readings by them.)
    pub fn needs(self, item: Option<&str>) -> String {
        match (self, item) {
            (Why::NoPower, _) => "Needs power: bring a cable from a generator".into(),
            (Why::Slow, _) => "Needs more power: a second generator or thicker cable".into(),
            (Why::NoShaft, _) => "Needs a shaft in line from an engine or a cable with power".into(),
            (Why::NoFuel, _) => "Needs fuel".into(),
            (Why::NotLit, _) => "Needs lighting: use a bow drill on it".into(),
            (Why::NoWater, _) => "Needs water: bring a pipe".into(),
            (Why::Cold, Some(i)) => format!("Needs a hotter fire: burn {i}"),
            (Why::Cold, None) => "Needs a hotter fire: drive bellows beside it".into(),
            (Why::NoInput, Some(i)) => format!("Needs {i}"),
            (Why::NoInput, None) => "Needs something to work on".into(),
            (Why::Full, Some(i)) => format!("Needs emptying: it is full of {i}"),
            (Why::Full, None) => "Needs emptying: it is full".into(),
            (Why::NoRecipe, _) => "Needs a recipe: open it and pick one".into(),
            (Why::Hot, _) => "Needs cooling: pipe water from its side to a radiator".into(),
            (Why::NoVacuum, _) => "Needs a vacuum: a vacuum pump with power on its side".into(),
            (Why::WrongAir, _) => "Needs other air than this world has".into(),
            (Why::NoSun, _) => "Needs more sun".into(),
            (Why::NoMethane, _) => "Needs a methane lake beside it".into(),
            (Why::NoGeyser, _) => "Needs to stand on a geyser".into(),
            (Why::NoVent, _) => "Needs a hot vent within two blocks: follow the smoke in Europa's sea".into(),
            (Why::Done, _) => "Needs a new spot: nothing is left to dig here".into(),
            (Why::NoTurn, _) => "Needs turning: join its shaft to an engine".into(),
            (Why::NoMould, _) => "Needs a mould to cast this in".into(),
            (Why::More, i) => format!("Needs more {}", i.unwrap_or("of it")),
            (Why::Wrong, i) => format!("Needs clearing: {} is no use in it", i.unwrap_or("what lies in it")),
            (Why::Part, i) => format!("Needs a full {}", i.unwrap_or("one")),
            (Why::NoAir, _) => "Needs air with more oxygen: nothing burns here".into(),
            (Why::Dusty, _) => "Needs clean air: seal it in a room with an air filter".into(),
            (Why::NoEnd, _) => "Needs its other end: set a second belt tunnel in line with up to 7 blocks between".into(),
            (Why::NoStream, _) => "Needs a flowing river: dig the bed deeper where it is shallow".into(),
            (Why::NoIntake, _) => "Needs water under its intake: stand it at the edge of a shore".into(),
            (Why::NoRotor, _) => "Needs starting: build blades on its end and right click it".into(),
            (Why::Calm, _) => "Needs more wind: set it higher and square to the wind".into(),
            (Why::Windless, _) => "Needs wind: this world has none that would turn it".into(),
            (Why::Furled, _) => "Waits: the storm is too strong for its blades".into(),
            (Why::NoField, _) => "Needs a giant planet's field: set it on Io or Europa".into(),
            (Why::Roofed, _) => "Needs open sky: clear what lies over it".into(),
            (Why::NoBeam, _) => "Needs a power satellite over this world: launch one from a gantry".into(),
            (Why::Below, _) => "Waits: the power satellite is below the horizon".into(),
            (Why::NoBore, _) => "Needs a well under it: bore one with a drill head first".into(),
            (Why::CoolRock, _) => "Needs hotter rock: bore deeper or near a volcano".into(),
            (Why::Bored, _) => "Done: the rock is hot. Set a well head in its place".into(),
            (Why::Jammed, _) => "Jammed by the dust storm: put a roof over it".into(),
            (Why::Eaten, _) => "Stopped by acid: right click it with a steel plate in hand".into(),
            (Why::NoSteam, _) => "Needs steam: see what the boiler on its shaft needs".into(),
            (Why::Heavy, _) => "Needs fewer machines on its shaft or a second boiler".into(),
            (Why::NoCrucible, _) => "Needs a crucible: a campfire has a slot for one".into(),
            (Why::Hotter, i) => format!("Needs a hotter fire: put this in a {}", i.unwrap_or("hotter furnace")),
            (Why::Misplaced, i) => format!("Needs {} moved to its fuel slot", i.unwrap_or("its fuel")),
            (Why::Held, _) => "Waits: a switch tells it to stand still".into(),
        }
    }
}

/// Whether the server is asked how block `m` does while it is looked at: a machine by wire or shaft, what turns a line (a water wheel, a windmill),
/// what a hand feeds, and a chest. A block with a `Why` of its own belongs here, or its words are never seen.
pub fn asks(m: u16) -> bool {
    use crate::{power::Kind, shaft};
    matches!(crate::power::MACHINES.of(m).map(|m| m.kind), Some(Kind::Use { .. } | Kind::Dynamo { .. } | Kind::Panel { .. }))
        || matches!(shaft::SHAFTS.of(m).map(|p| p.kind), Some(shaft::Kind::Load { .. } | shaft::Kind::Engine { .. } | shaft::Kind::Wheel { .. }))
        || crate::blocks::BLOCKS.get(m).is_some_and(|d| d.name == "chip fab body")
        || crate::recipes::RECIPES.furnace(m).is_some()
        || crate::belt::tunnel(m).is_some()
        || crate::boiler::formed(m)
        || crate::multiblocks::formed(m).is_some()
        || crate::stores::is_chest(m)
}

/// What the light on a machine shows, the same on every machine ([draft], one light language): green and still, it works; amber and slowly
/// breathing, it waits its turn (for goods, room, a recipe, the sun, more power); red and blinking, it is stuck until someone comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Sign {
    Works,
    Waits,
    Stuck,
}

/// The share of its power under which a machine at work is `Why::Slow`.
pub const SLOW: f32 = 0.75;

/// Machines of one kind that stand still for one reason: how many, and the one nearest to the player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stuck {
    /// The machine's block, upright; 0 for several kinds (`Why::shared`).
    pub machine: u16,
    pub why: Why,
    /// What it waits for or has no room for; 0: none known.
    pub item: u16,
    pub n: u32,
    pub at: Block,
    /// How many other machines stand still for want of what these give, however far down the line ([draft]); and whether these wait on others themselves.
    pub holds: u32,
    pub held: bool,
}

/// An item's row: how many were made and used a minute.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    pub item: u16,
    pub made: f32,
    pub used: f32,
}

/// The power of a body, all its networks as one: made, used (the cables' loss with it) and asked for, W; its stores' energy and room, J, and what goes
/// into them, W (out of them, less than 0); and the machines that take the most, at most `USERS` kinds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Power {
    pub made: f32,
    pub used: f32,
    pub wants: f32,
    pub stored: f32,
    pub capacity: f32,
    pub charging: f32,
    /// The machine's block, how many, W.
    pub users: Vec<(u16, u32, f32)>,
}

pub const USERS: usize = 5;

impl Power {
    fn fits(&self) -> bool {
        let rate = |x: f32| x.is_finite() && x >= 0.0;
        [self.made, self.used, self.wants, self.stored, self.capacity].into_iter().all(rate) && self.charging.is_finite() && self.users.len() <= USERS && self.users.iter().all(|u| crate::blocks::BLOCKS.get(u.0).is_some() && rate(u.2))
    }
}

/// The machines of one kind that made, or used, an item in the last minutes: how many, their part of what is made (used) a minute, and the one nearest to
/// the player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub machine: u16,
    pub n: u32,
    pub rate: f32,
    pub at: Block,
}

/// Who makes and who uses an item, the most first, at most `PARTS` kinds each.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Parts {
    pub made: Vec<Part>,
    pub used: Vec<Part>,
    /// How many kinds of each there are beside those.
    pub more: (u16, u16),
    /// Every machine that makes it is at work, all of it is used and others still wait for it: only more of them help.
    pub short: bool,
}

pub const PARTS: usize = 2;

impl Parts {
    fn fits(&self) -> bool {
        [&self.made, &self.used].into_iter().all(|v| v.len() <= PARTS && v.iter().all(|p| crate::blocks::BLOCKS.get(p.machine).is_some() && p.rate.is_finite() && p.rate >= 0.0))
    }
    /// The cells it names.
    pub fn cells(&self) -> impl Iterator<Item = &Block> {
        self.made.iter().chain(&self.used).map(|p| &p.at)
    }
}

/// What the overview shows of one body (`ToClient::Factory`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub body: u16,
    /// Machines at work, and all of them.
    pub working: u32,
    pub machines: u32,
    /// What the body's networks draw now, W; and all of their power, while that is asked for (`output::POWER`).
    pub drawn: f32,
    pub power: Option<Power>,
    /// Something there makes, takes or stores power.
    pub grid: bool,
    /// The most made or used first, then what was made once and is not now, at most `ROWS`.
    pub rates: Vec<Rate>,
    /// What others wait for first, then those that wait; of each the most machines first, at most `ROWS`.
    pub stuck: Vec<Stuck>,
    /// Where machines stand still and why, for the map: the nearest to the player, at most `SPOTS`.
    pub spots: Vec<(Block, Why)>,
    /// The body is not loaded (nobody went there since the server started): its machines, if any, wait.
    pub asleep: bool,
    /// The item asked for (`ToServer::Factory`), over time.
    pub graph: Option<Graph>,
    /// Who makes and uses it.
    pub parts: Parts,
    /// What one of it a minute takes, as things are made there now ([draft], `needs`).
    pub needs: Vec<Need>,
}

/// Rows of a list at most, and places.
pub const ROWS: usize = 400;
pub const SPOTS: usize = 300;

impl Overview {
    /// Whether an overview off the wire is one a server makes: numbers finite, lists bounded, items and blocks known. (Its cells are checked
    /// by `net::fits`.)
    pub fn fits(&self) -> bool {
        let item = |i: u16| i == 0 || crate::items::ITEMS.known(i);
        let rate = |x: f32| x.is_finite() && x >= 0.0;
        self.spots.len() <= SPOTS
            && self.rates.len() <= ROWS
            && self.stuck.len() <= ROWS
            && rate(self.drawn)
            && self.power.as_ref().is_none_or(Power::fits)
            && self.rates.iter().all(|r| crate::items::ITEMS.known(r.item) && rate(r.made) && rate(r.used))
            && self.graph.as_ref().is_none_or(Graph::fits)
            && self.parts.fits()
            && self.needs.len() <= NEEDS
            && self.needs.iter().all(Need::fits)
            && self.stuck.iter().all(|s| item(s.item) && (s.machine == 0 || crate::blocks::BLOCKS.get(s.machine).is_some()))
    }
}

/// Seconds a bucket of the count holds, and how many are kept: five minutes.
pub const BUCKET_S: u32 = 5;
const BUCKETS: usize = 60;
/// The buckets of the last minute.
const MINUTE: usize = 12;
/// An item of which fewer than this many moved in all five minutes is told by their average, else by the last minute: a slow line's one
/// ingot in two minutes reads 0.5, not 0 or 1 by turns.
const FEW: u32 = 50;

type Bucket = HashMap<(u16, u16), Moved>;
/// By body, item and machine.
type Kinds = HashMap<(u16, u16, u16), Moved>;

/// What the machines made and used, by body and item, in buckets of `BUCKET_S`, the newest last: not saved, it fills again after a load. `long`
/// is: what they made over hours, and in all.
#[derive(Default)]
pub struct Count {
    now: Bucket,
    past: VecDeque<Bucket>,
    /// The same by the kind of machine as well.
    kinds: (Kinds, VecDeque<Kinds>),
    /// The energy made and used on each body and not in `long` yet, J.
    energy: BTreeMap<u16, (f64, f64)>,
    pub long: Output,
}

impl Count {
    /// A `machine` on `body` moved `n` of `item`: made (+) or used (-).
    pub fn add(&mut self, body: u16, machine: u16, item: u16, n: i64) {
        for e in [self.now.entry((body, item)).or_default(), self.kinds.0.entry((body, item, machine)).or_default()] {
            let to = if n > 0 { &mut e.0 } else { &mut e.1 };
            *to = to.saturating_add(n.unsigned_abs().min(u32::MAX as u64) as u32);
        }
    }

    /// What each kind of machine on `body` made and used of `item` a minute, over the same time as `rates` tells of it.
    pub fn kinds(&self, body: u16, item: u16) -> Vec<(u16, f32, f32)> {
        let mut by: BTreeMap<u16, [(u64, u64); 2]> = BTreeMap::new();
        let first = self.kinds.1.is_empty().then_some(&self.kinds.0);
        for (k, b) in first.into_iter().chain(self.kinds.1.iter().rev()).enumerate() {
            for (&(_, _, machine), n) in b.iter().filter(|(k, _)| k.0 == body && k.1 == item) {
                for t in &mut by.entry(machine).or_default()[if k < MINUTE { 0 } else { 1 }..] {
                    (t.0, t.1) = (t.0 + n.0 as u64, t.1 + n.1 as u64);
                }
            }
        }
        let few = by.values().map(|t| t[1].0 + t[1].1).sum::<u64>() < FEW as u64;
        let (of, most) = if few { (1, BUCKETS) } else { (0, MINUTE) };
        let a_minute = 60.0 / (self.past.len().clamp(1, most) as u32 * BUCKET_S) as f32;
        by.into_iter().map(|(m, t)| (m, t[of].0 as f32 * a_minute, t[of].1 as f32 * a_minute)).collect()
    }

    /// So many J were made and used on `body`.
    pub fn energy(&mut self, body: u16, made: f64, used: f64) {
        let e = self.energy.entry(body).or_default();
        (e.0, e.1) = (e.0 + made.max(0.0), e.1 + used.max(0.0));
    }

    /// The whole kJ of `energy`, as a line of `long` takes them.
    fn whole(&self) -> Vec<((u16, u16), Moved)> {
        self.energy.iter().map(|(b, e)| ((*b, POWER), ((e.0 / 1e3) as u32, (e.1 / 1e3) as u32))).filter(|e| e.1 != (0, 0)).collect()
    }

    /// `BUCKET_S` have gone by: the next bucket.
    pub fn turn(&mut self) {
        let energy = self.whole();
        self.long.turn(BUCKET_S, self.now.iter().map(|(k, n)| (*k, *n)).chain(energy));
        // (what is less than one waits for more: a lamp's 40 W is one in five turns)
        self.energy.values_mut().for_each(|e| (e.0, e.1) = (e.0 % 1e3, e.1 % 1e3));
        self.past.push_back(std::mem::take(&mut self.now));
        self.kinds.1.push_back(std::mem::take(&mut self.kinds.0));
        if self.past.len() > BUCKETS {
            self.past.pop_front();
            self.kinds.1.pop_front();
        }
    }

    /// `long` as it is saved: with what the bucket not yet full holds.
    pub fn file(&self) -> Output {
        let mut o = self.long.clone();
        o.turn(0, self.now.iter().map(|(k, n)| (*k, *n)).chain(self.whole()));
        o.file()
    }

    /// What each item came to on every body (`Output::kept`), up to now.
    pub fn kept(&self) -> BTreeMap<u16, i64> {
        let mut v = self.long.kept();
        for (k, n) in &self.now {
            *v.entry(k.1).or_default() += n.0 as i64 - n.1 as i64;
        }
        v
    }

    /// `rates`, and after them what `body` made or used before and does not now.
    pub fn rows(&self, body: u16) -> Vec<Rate> {
        let mut v = self.rates(body);
        let had: std::collections::HashSet<u16> = v.iter().map(|r| r.item).collect();
        v.extend(self.long.items(body).into_iter().filter(|i| !had.contains(i)).map(|item| Rate { item, made: 0.0, used: 0.0 }));
        v.truncate(ROWS);
        v
    }

    /// The items of `body` per minute, the most moved first. (Whole buckets alone; before the first is full, what there is counts as one.)
    pub fn rates(&self, body: u16) -> Vec<Rate> {
        let mut by: HashMap<u16, [(u32, u32); 2]> = HashMap::new();
        let mut take = |b: &Bucket, minute: bool| {
            for (&(on, item), &(made, used)) in b {
                if on == body {
                    let e = by.entry(item).or_default();
                    for t in &mut e[if minute { 0 } else { 1 }..] {
                        (t.0, t.1) = (t.0.saturating_add(made), t.1.saturating_add(used));
                    }
                }
            }
        };
        for (k, b) in self.past.iter().rev().enumerate() {
            take(b, k < MINUTE);
        }
        if self.past.is_empty() {
            take(&self.now, true);
        }
        let secs = |most: usize| (self.past.len().clamp(1, most) as u32 * BUCKET_S) as f32;
        let mut v: Vec<Rate> = by
            .into_iter()
            .map(|(item, [minute, all])| {
                let (t, s) = if all.0.saturating_add(all.1) < FEW { (all, secs(BUCKETS)) } else { (minute, secs(MINUTE)) };
                Rate { item, made: t.0 as f32 * 60.0 / s, used: t.1 as f32 * 60.0 / s }
            })
            .filter(|r| r.made + r.used > 0.0)
            .collect();
        v.sort_by(|a, b| (b.made.max(b.used)).total_cmp(&a.made.max(a.used)).then(a.item.cmp(&b.item)));
        v.truncate(ROWS);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every machine that says why it stands still when it is looked at is one the server is asked about, either way it is turned.
    #[test]
    fn what_says_why_it_stands_still_is_asked() {
        let id = |n: &str| crate::blocks::BLOCKS.id(n);
        for m in ["water wheel", "water wheel 1", "windmill bearing", "windmill bearing 1", "pump", "electric pump", "geyser turbine", "flux mast", "rectenna", "drill head", "well head", "electric lamp lit", "fridge", "lift", "belt tunnel", "crusher", "solar panel", "campfire"] {
            assert!(asks(id(m)), "{m}");
        }
        for m in ["granite", "wooden shaft", "windmill blade"] {
            assert!(!asks(id(m)), "{m}");
        }
    }

    fn of(c: &Count, item: u16) -> (f32, f32) {
        c.rates(0).iter().find(|r| r.item == item).map_or((0.0, 0.0), |r| (r.made, r.used))
    }

    /// The kinds of machine add up to what is told of the item, in a fast line (the last minute) and in a slow one (all five).
    #[test]
    fn the_kinds_add_up_to_the_item() {
        for (every, stops) in [(1, 20), (15, 60)] {
            let mut c = Count::default();
            for k in 0..60 {
                if k % every == 0 {
                    c.add(0, 1, 7, 2);
                    if k < stops {
                        c.add(0, 2, 7, 1);
                        c.add(0, 2, 7, -1);
                    }
                    c.add(3, 1, 7, 9);
                    c.add(0, 1, 8, 9);
                }
                c.turn();
                let kinds = c.kinds(0, 7);
                let sum = kinds.iter().fold((0.0, 0.0), |s, k| (s.0 + k.1, s.1 + k.2));
                let all = of(&c, 7);
                assert!((sum.0 - all.0).abs() < 0.01 && (sum.1 - all.1).abs() < 0.01, "{k}: {kinds:?} of {all:?}");
            }
            assert_eq!(c.kinds(0, 7)[1].1 > 0.0, every > 1, "one that stopped makes nothing a minute after");
        }
    }

    /// A steady line reads its rate from its first bucket on, and nothing a minute after it stops; bodies are kept apart.
    #[test]
    fn a_steady_line_reads_its_rate_and_stops() {
        let mut c = Count::default();
        for k in 0..100 {
            c.add(0, 1, 7, 5);
            c.add(0, 1, 8, -10);
            c.add(3, 1, 7, 1);
            c.turn();
            assert_eq!((of(&c, 7), of(&c, 8)), ((60.0, 0.0), (0.0, 120.0)), "bucket {k}");
        }
        assert_eq!(c.rates(0)[0].item, 8, "the most moved first");
        assert_eq!(c.rates(3), vec![Rate { item: 7, made: 12.0, used: 0.0 }]);
        for _ in 0..MINUTE {
            c.turn();
        }
        assert_eq!(of(&c, 7), (0.0, 0.0), "stopped a minute ago: not its five minutes' average");
        for _ in 0..BUCKETS {
            c.turn();
        }
        assert_eq!(c.rows(0).iter().map(|r| (r.item, r.made + r.used)).collect::<Vec<_>>(), [(8, 0.0), (7, 0.0)], "what stopped is still listed");
        assert!(c.past.iter().all(HashMap::is_empty), "nothing is kept of what is over");
    }

    /// Power has its own line over time: a small lamp's adds up, no item is called by it, and it is saved with the rest.
    #[test]
    fn power_is_counted_over_time() {
        let mut c = Count::default();
        c.add(2, 1, 7, 1);
        for _ in 0..120 {
            (0..BUCKET_S).for_each(|_| c.energy(2, 5e6, 40.0));
            c.turn();
        }
        let g = c.long.graph(2, POWER);
        assert_eq!(g.ever, (3_000_000, 24));
        assert!(g.fits() && g.spans[0].iter().all(|p| p.0 == 50_000), "{:?}", g.spans[0]);
        assert_eq!(c.rows(2).iter().map(|r| r.item).collect::<Vec<_>>(), [7]);
        c.energy(2, 3e3, 0.0);
        let mut o = c.file();
        o.check(3, Some);
        assert_eq!(o.graph(2, POWER).ever, (3_000_003, 24));
        o.check(3, |_| None);
        assert_eq!((o.graph(2, POWER).ever.0, o.graph(2, 7).ever.0), (3_000_003, 0));
    }

    /// One made every two minutes reads half a one a minute, whenever it is looked at.
    #[test]
    fn a_slow_line_reads_its_average() {
        let mut c = Count::default();
        for k in 0..240 {
            if k % 24 == 0 {
                c.add(0, 1, 7, 1);
            }
            c.turn();
            if k >= BUCKETS {
                assert!((0.4..=0.6).contains(&of(&c, 7).0), "bucket {k}: {:?}", of(&c, 7));
            }
        }
    }
}
