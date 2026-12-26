//! The factory overview (ADR 0592, the map's Factory view): what a planet's machines made and used of each item, per minute, and which of them stand still and
//! why. The server counts as its machines work (`Count`) and looks the machines over only while someone has the overview open.
use crate::output::{Graph, Moved, Output};
use crate::world::Block;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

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
            (Why::NoShaft, _) => "Needs a turning shaft or a cable with power".into(),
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
            (Why::NoMethane, _) => "Needs to touch liquid methane".into(),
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
            (Why::Jammed, _) => "Jammed by the dust storm: put a roof over it".into(),
            (Why::Eaten, _) => "Stopped by acid: right click it with a steel plate in hand".into(),
            (Why::Held, _) => "Waits: a switch tells it to stand still".into(),
        }
    }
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
}

/// An item's row: how many were made and used a minute.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    pub item: u16,
    pub made: f32,
    pub used: f32,
}

/// What the overview shows of one body (`ToClient::Factory`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub body: u16,
    /// Machines at work, and all of them.
    pub working: u32,
    pub machines: u32,
    /// What the body's networks draw now, W.
    pub drawn: f32,
    /// The most made or used first, then what was made once and is not now, at most `ROWS`.
    pub rates: Vec<Rate>,
    /// The most machines first, at most `ROWS`.
    pub stuck: Vec<Stuck>,
    /// Where machines stand still and why, for the map: the nearest to the player, at most `SPOTS`.
    pub spots: Vec<(Block, Why)>,
    /// The body is not loaded (nobody went there since the server started): its machines, if any, wait.
    pub asleep: bool,
    /// The item asked for (`ToServer::Factory`), over time.
    pub graph: Option<Graph>,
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
            && self.rates.iter().all(|r| crate::items::ITEMS.known(r.item) && rate(r.made) && rate(r.used))
            && self.graph.as_ref().is_none_or(Graph::fits)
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

/// What the machines made and used, by body and item, in buckets of `BUCKET_S`, the newest last: not saved, it fills again after a load. `long`
/// is: what they made over hours, and in all.
#[derive(Default)]
pub struct Count {
    now: Bucket,
    past: VecDeque<Bucket>,
    pub long: Output,
}

impl Count {
    /// A machine on `body` moved `n` of `item`: made (+) or used (-).
    pub fn add(&mut self, body: u16, item: u16, n: i64) {
        let e = self.now.entry((body, item)).or_default();
        let to = if n > 0 { &mut e.0 } else { &mut e.1 };
        *to = to.saturating_add(n.unsigned_abs().min(u32::MAX as u64) as u32);
    }

    /// `BUCKET_S` have gone by: the next bucket.
    pub fn turn(&mut self) {
        self.long.turn(BUCKET_S, self.now.iter().map(|(k, n)| (*k, *n)));
        self.past.push_back(std::mem::take(&mut self.now));
        if self.past.len() > BUCKETS {
            self.past.pop_front();
        }
    }

    /// `long` as it is saved: with what the bucket not yet full holds.
    pub fn file(&self) -> Output {
        let mut o = self.long.clone();
        o.turn(0, self.now.iter().map(|(k, n)| (*k, *n)));
        o.file()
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

    fn of(c: &Count, item: u16) -> (f32, f32) {
        c.rates(0).iter().find(|r| r.item == item).map_or((0.0, 0.0), |r| (r.made, r.used))
    }

    /// A steady line reads its rate from its first bucket on, and nothing a minute after it stops; bodies are kept apart.
    #[test]
    fn a_steady_line_reads_its_rate_and_stops() {
        let mut c = Count::default();
        for k in 0..100 {
            c.add(0, 7, 5);
            c.add(0, 8, -10);
            c.add(3, 7, 1);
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

    /// One made every two minutes reads half a one a minute, whenever it is looked at.
    #[test]
    fn a_slow_line_reads_its_average() {
        let mut c = Count::default();
        for k in 0..240 {
            if k % 24 == 0 {
                c.add(0, 7, 1);
            }
            c.turn();
            if k >= BUCKETS {
                assert!((0.4..=0.6).contains(&of(&c, 7).0), "bucket {k}: {:?}", of(&c, 7));
            }
        }
    }
}
