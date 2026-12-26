//! What a player did in a world, in numbers ([draft], the developer 2026-12-26: "More menu's"): counted and saved by the server under their name, shown
//! in the menu.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Tally {
    /// Seconds in the world.
    pub secs: f64,
    /// Blocks dug and put down.
    pub dug: u64,
    pub placed: u64,
    /// Times something was made by hand or at a workbench.
    pub made: u64,
    /// Walked on foot, m.
    pub walked: f64,
    pub deaths: u32,
}
