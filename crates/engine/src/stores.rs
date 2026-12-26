//! What the chests hold, asked for from the inventory (`ToServer::Stores`): everything on a world together, or where one item lies.
use crate::blocks::BLOCKS;
use crate::items::{Slot, ITEMS};
use crate::world::Block;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::LazyLock;

/// The most chests and machines named for one item, the nearest first.
pub const SPOTS: usize = 48;

/// How far off chests are that a pack is put away into at once (`ToServer::Stash`), m.
pub const STASH_M: f64 = 16.0;

/// How many kinds the panel of a chest looked at shows, each its picture and how many.
pub const KINDS: usize = 10;

/// The longest name a chest is given (`ToServer::Name`), letters.
pub const NAME: usize = 20;

/// A chest's name from what a player typed: plain letters, no space round it, cut at `NAME`; empty: none.
pub fn name(text: &str) -> String {
    let plain: String = text.trim().chars().filter(|c| (' '..='~').contains(c)).take(NAME).collect();
    plain.trim().to_string()
}

/// A chest's name as a blueprint holds it (`blueprint::Sets::text`): eight letters a slot, as a sign's text.
pub fn letters(name: &str) -> Vec<(u8, u64)> {
    let eight = |c: &[u8]| u64::from_le_bytes(std::array::from_fn(|k| c.get(k).copied().unwrap_or(0)));
    name.as_bytes().chunks(8).enumerate().map(|(k, c)| (k as u8, eight(c))).collect()
}

/// The name those slots hold, as `name` would give it again.
pub fn spelt(slots: &[(u8, u64)]) -> String {
    let mut slots = slots.to_vec();
    slots.sort_unstable();
    name(&slots.iter().flat_map(|s| s.1.to_le_bytes()).map(|b| b as char).collect::<String>())
}

#[test]
fn a_chests_name_comes_back_from_its_slots() {
    for n in ["", "Ore", "Iron & tin", "sixteen letters!", "a name that is far t"] {
        let l = letters(n);
        assert!(l.len() <= NAME.div_ceil(8) && l.iter().all(|s| s.1 != 0), "{n}");
        assert_eq!(spelt(&l), n);
    }
    assert_eq!(spelt(&[(0, u64::from_le_bytes(*b"ok\x07\xff!\0zz"))]), "ok!zz");
}

#[test]
fn a_chests_name_is_cleaned_and_cut() {
    assert_eq!(name("  Iron & tin \n"), "Iron & tin");
    assert_eq!(name("a name that is far too long to read"), "a name that is far t");
    assert_eq!((name("caf\u{e9}\t!"), name(" \u{1f600} ")), ("caf!".to_string(), String::new()));
    let odd = name("a very long name is it");
    assert!(odd == name(&odd), "clean once, clean ever after");
}

/// Whether block `m` is a chest one keeps things in, a request chest too; not a machine that only opens a chest's window.
pub fn is_chest(m: u16) -> bool {
    // (asked of every named one each tick)
    static CHESTS: LazyLock<HashSet<u16>> = LazyLock::new(|| (0..=u16::MAX).filter(|m| BLOCKS.get(*m).is_some_and(|d| d.name == "chest" || d.name.ends_with(" chest"))).collect());
    CHESTS.contains(&m)
}

/// What a chest holds at a glance ([draft]): the `KINDS` it has most of, how many kinds more, and its empty slots.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Inside {
    pub items: Vec<(u16, u32)>,
    pub more: u16,
    pub free: u16,
    /// What a player named it; empty: nothing.
    pub name: String,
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
        Inside { items, more, free: free as u16, name: String::new() }
    }

    pub fn fits(&self) -> bool {
        self.name.len() <= NAME && self.items.len() <= KINDS && self.items.iter().all(|i| ITEMS.known(i.0))
    }

    /// The look-at panel's line under the pictures: the room left.
    pub fn room(&self) -> String {
        match self.free {
            _ if self.items.is_empty() => "Empty".into(),
            0 => "Full".into(),
            1 => "1 slot free".into(),
            n => format!("{n} slots free"),
        }
    }
}

#[test]
fn a_chest_says_what_it_holds_at_a_glance() {
    use crate::items::{Stack, CHEST_SLOTS};
    let id = |n: &str| ITEMS.named(n).unwrap();
    let chest = BLOCKS.id("chest");
    assert!(is_chest(chest) && is_chest(BLOCKS.id("iron chest")) && is_chest(BLOCKS.id("request chest")) && !is_chest(BLOCKS.id("fridge")) && !is_chest(BLOCKS.id("workbench")));
    assert_eq!((Inside::of(chest, &[]).room(), Inside::of(chest, &[]).free as usize), ("Empty".into(), CHEST_SLOTS));
    let mut slots = vec![None; CHEST_SLOTS];
    for (k, (n, c)) in [("flint", 3), ("log", 40), ("flint", 9), ("stick", 2)].into_iter().enumerate() {
        slots[k] = Some(Stack::new(id(n), c));
    }
    let i = Inside::of(chest, &slots);
    assert_eq!((i.items.clone(), i.room()), (vec![(id("log"), 40), (id("flint"), 12), (id("stick"), 2)], format!("{} slots free", CHEST_SLOTS - 4)));
    for (k, n) in ITEMS.table().into_iter().filter(|t| !["flint", "log", "stick"].contains(&t.1.as_str())).take(KINDS - 1).enumerate() {
        slots[4 + k] = Some(Stack::new(n.0, 1));
    }
    let i = Inside::of(chest, &slots);
    assert!(i.fits() && i.items.len() == KINDS && i.more == 2, "{i:?}");
    slots.fill(Some(Stack::new(id("log"), 64)));
    assert!(Inside::of(chest, &slots).room() == "Full");
    // what a request chest asks for is not in it
    let mut asked = vec![None; CHEST_SLOTS];
    asked[0] = Some(Stack::new(id("log"), 5));
    assert_eq!(Inside::of(BLOCKS.id("request chest"), &asked).room(), "Empty");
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
    /// The nearest chests and machines on the player's world that hold it, and how many each holds.
    pub spots: Vec<(Block, u32)>,
    /// How many of them there hold it, and how many of it they hold.
    pub chests: u32,
    pub n: u32,
    /// How many those of each other world hold.
    pub away: Vec<(u16, u32)>,
    /// How many those aboard ships in flight hold.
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
