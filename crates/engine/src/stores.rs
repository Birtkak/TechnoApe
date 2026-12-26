//! What the chests hold, asked for from the inventory (`ToServer::Stores`): everything on a world together, or where one item lies.
use crate::blocks::BLOCKS;
use crate::items::{Slot, ITEMS};
use crate::world::Block;
use serde::{Deserialize, Serialize};

/// The most chests named for one item, the nearest first.
pub const SPOTS: usize = 16;

/// How far off chests are that a pack is put away into at once (`ToServer::Stash`), m.
pub const STASH_M: f64 = 16.0;

/// How many kinds the panel of a chest looked at names.
pub const KINDS: usize = 4;

/// Whether block `m` is a chest one keeps things in, a request chest too; not a machine that only opens a chest's window.
pub fn is_chest(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.name == "chest" || d.name.ends_with(" chest"))
}

/// What a chest holds at a glance ([draft]): the `KINDS` it has most of, how many kinds more, and its empty slots.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Inside {
    pub items: Vec<(u16, u32)>,
    pub more: u16,
    pub free: u16,
}

impl Inside {
    /// Of a chest of block `m` with these slots (none kept yet: an empty one). A request chest's first slots are what it asks for.
    pub fn of(m: u16, slots: &[Slot]) -> Inside {
        let asks = crate::robots::asks(m);
        let slots = slots.get(asks..).unwrap_or_default();
        let mut items: Vec<(u16, u32)> = Vec::new();
        for s in slots.iter().flatten() {
            match items.iter_mut().find(|i| i.0 == s.item) {
                Some(i) => i.1 += s.n as u32,
                None => items.push((s.item, s.n as u32)),
            }
        }
        items.sort_by_key(|i| (std::cmp::Reverse(i.1), i.0));
        let more = items.len().saturating_sub(KINDS) as u16;
        items.truncate(KINDS);
        let free = if slots.is_empty() { crate::items::CHEST_SLOTS - asks } else { slots.iter().filter(|s| s.is_none()).count() };
        Inside { items, more, free: free as u16 }
    }

    pub fn fits(&self) -> bool {
        self.items.len() <= KINDS && self.items.iter().all(|i| ITEMS.known(i.0))
    }

    /// The look-at panel's line, its parts split by ", ".
    pub fn words(&self) -> String {
        if self.items.is_empty() {
            return "Empty".into();
        }
        let mut parts: Vec<String> = self.items.iter().map(|i| format!("{} {}", i.1, ITEMS.name(i.0))).collect();
        if self.more > 0 {
            parts.push(format!("{} more kind{}", self.more, if self.more == 1 { "" } else { "s" }));
        }
        parts.push(match self.free {
            0 => "Full".into(),
            1 => "1 slot free".into(),
            n => format!("{n} slots free"),
        });
        parts.join(", ")
    }
}

#[test]
fn a_chest_says_what_it_holds_at_a_glance() {
    use crate::items::{Stack, CHEST_SLOTS};
    let id = |n: &str| ITEMS.named(n).unwrap();
    let chest = BLOCKS.id("chest");
    assert!(is_chest(chest) && is_chest(BLOCKS.id("iron chest")) && is_chest(BLOCKS.id("request chest")) && !is_chest(BLOCKS.id("fridge")) && !is_chest(BLOCKS.id("workbench")));
    assert_eq!((Inside::of(chest, &[]).words(), Inside::of(chest, &[]).free as usize), ("Empty".into(), CHEST_SLOTS));
    let mut slots = vec![None; CHEST_SLOTS];
    for (k, (n, c)) in [("flint", 3), ("log", 40), ("flint", 9), ("stick", 2)].into_iter().enumerate() {
        slots[k] = Some(Stack::new(id(n), c));
    }
    assert_eq!(Inside::of(chest, &slots).words(), format!("40 log, 12 flint, 2 stick, {} slots free", CHEST_SLOTS - 4));
    for (k, n) in ["birch log", "oak log", "granite rubble"].into_iter().filter_map(|n| ITEMS.named(n)).enumerate() {
        slots[4 + k] = Some(Stack::new(n, 1));
    }
    let i = Inside::of(chest, &slots);
    assert!(i.fits() && i.items.len() == KINDS && i.more >= 1, "{i:?}");
    slots.fill(Some(Stack::new(id("log"), 64)));
    assert!(Inside::of(chest, &slots).words().ends_with("log, Full"));
    // what a request chest asks for is not in it
    let mut asked = vec![None; CHEST_SLOTS];
    asked[0] = Some(Stack::new(id("log"), 5));
    assert_eq!(Inside::of(BLOCKS.id("request chest"), &asked).words(), "Empty");
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Told {
    /// Every item in the chests of the world the player is on and how many, the most first.
    All { body: u16, items: Vec<(u16, u32)> },
    /// Where `item` lies.
    Found(Found),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub item: u16,
    /// The nearest chests on the player's world that hold it, and how many each holds.
    pub spots: Vec<(Block, u32)>,
    /// How many chests there hold it, and how many of it they hold.
    pub chests: u32,
    pub n: u32,
    /// How many the chests of each other world hold.
    pub away: Vec<(u16, u32)>,
    /// How many the chests aboard ships in flight hold.
    pub aboard: u32,
}

impl Told {
    pub fn fits(&self, bodies: usize) -> bool {
        let known = |i: &u16| ITEMS.known(*i);
        match self {
            Told::All { body, items } => (*body as usize) < bodies && items.iter().all(|i| known(&i.0)),
            Told::Found(f) => known(&f.item) && f.spots.len() <= SPOTS && f.away.iter().all(|a| (a.0 as usize) < bodies),
        }
    }
}
