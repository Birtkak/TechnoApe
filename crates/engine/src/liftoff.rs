//! A ship's lift-off ([0586]): the pre-flight checklist its pilot reads, the count, and what everyone is told of it
//! (crates/server/src/liftoff.rs runs it, crates/client/src/liftoff.rs shows it).
use serde::{Deserialize, Serialize};

/// The count of a ship's first flight, s, and of every later one.
pub const FIRST_S: u8 = 10;
pub const AGAIN_S: u8 = 5;
/// The engines light this long before it leaves, s.
pub const LIT_S: u8 = 3;

/// How a line of the checklist stands: fine, flown at the pilot's own risk, or in the way of the flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Go {
    Go,
    Care,
    No,
}

/// A line of the checklist: what was looked at, and what was found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub say: String,
    pub go: Go,
}

impl Check {
    pub fn new(name: &str, go: Go, say: impl Into<String>) -> Check {
        Check { name: name.into(), say: say.into(), go }
    }
}

/// The name of the checklist's line that says what the match speed key does on the pad: a ship that knows two launch pads can fly between
/// them by itself (the server's `cargo`).
pub const CARGO: &str = "Cargo run";

/// What a lift-off tells (`net::ToClient::LiftOff`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Told {
    /// The checklist of the ship this player sits in or tried to, once a second; empty: put it away.
    List(Vec<Check>),
    /// The seconds left before the ship that is rigid body `body` leaves, to everyone near, each second.
    Count { body: u32, left: u8 },
    /// The ship that is rigid body `body` flies by itself and lights its engines, `LIT_S` before it leaves: no more is told of it to those not beside it.
    Lit { body: u32 },
    /// Its count was stopped, and why.
    Stopped { body: u32, why: String },
    /// It has left: the line for everyone.
    Off { body: u32, line: String },
    /// It has reached another world, to each aboard: its name, a line, and what waits outside the hatch for that player.
    Arrived { body: u32, world: String, line: String, outside: Vec<Check> },
    /// After the `List` of a craft that cannot fly: what it looks like.
    Unfit(Box<Unfit>),
}

/// A craft that cannot fly, still blocks of the ground: its blocks for its picture, and where on it the fault is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Unfit {
    /// Its box, its blocks in that, and the way its cockpit looks, in cells of it.
    pub dims: [u8; 3],
    pub cells: Vec<([u8; 3], u16)>,
    pub nose: [i8; 2],
    /// Whether it is an airship.
    pub floats: bool,
    /// What is wrong in a word or two, and the blocks that are at fault; none of what is not there.
    pub wrong: String,
    pub at: Vec<[u8; 3]>,
}
