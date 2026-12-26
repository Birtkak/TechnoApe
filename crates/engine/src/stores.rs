//! What the chests hold, asked for from the inventory (`ToServer::Stores`): everything on a world together, or where one item lies.
use crate::items::ITEMS;
use crate::world::Block;
use serde::{Deserialize, Serialize};

/// The most chests named for one item, the nearest first.
pub const SPOTS: usize = 16;

/// How far off chests are that a pack is put away into at once (`ToServer::Stash`), m.
pub const STASH_M: f64 = 16.0;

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
