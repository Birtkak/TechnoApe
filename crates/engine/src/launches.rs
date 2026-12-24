//! Mission control on the map (ADR 0657, the developer, 2026-12-23: one screen, so that players need no ten): every launch gantry with what it holds, lacks
//! and flies to, and every flight under way. The server works it out once a second for whoever has the view open (`ToClient::Launches`).
use crate::orbit::{Does, Sat, Shape};
use crate::world::Block;
use serde::{Deserialize, Serialize};

/// The most gantries, flights, worlds and lines an overview holds.
pub const MOST: usize = 200;
/// The slots of a landing pad a supply pod with its rocket and its cargo fills.
pub const LANDS: usize = 11;
/// The most letters of a line in it.
pub const BRIEF: usize = 40;

/// How far a gantry is with its launch.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Neither a rocket nor anything for one in it.
    Empty,
    /// Something is missing (`Gantry::lacks`).
    Lacks,
    /// All of it there: it goes once its window is closed.
    Ready,
    /// A route's rocket, which leaves full or after this many seconds.
    Fills(u16),
    /// Lift-off in so many seconds.
    Counts(u8),
    /// Its launches are stopped by hand (`Gantry::paused`).
    Paused,
    /// Its land is not looked after now: nobody is there.
    Asleep,
}

/// Whether the one looking can set a gantry, or why not.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Can {
    Set,
    /// No mission control stands by it.
    Alone,
    /// Its mission control has no power.
    Dark,
    /// From here only by way of a relay satellite.
    Far,
}

/// What a gantry's launches have carried on: a cargo route.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    /// Seconds since its last launch, and whether it has stopped for want of something.
    pub since: u32,
    pub stopped: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Gantry {
    pub at: Block,
    /// Its number among those of its world.
    pub n: u16,
    pub state: State,
    pub load: Option<Does>,
    pub lacks: Vec<String>,
    /// Where its pods and probes go, the seconds that takes and the canisters; none: nowhere it reaches.
    pub to: u16,
    pub trip: Option<(f32, u16)>,
    /// The canisters the launch of what it holds burns.
    pub burns: Option<u16>,
    /// The orbit set for its satellites; none: each its own.
    pub shape: Option<Shape>,
    pub route: Option<Route>,
    /// The landing pad its supply pods go to; none: the one with the most room.
    pub pad: Option<Block>,
    pub can: Can,
}

/// A landing pad: its number among those of its world, its free slots and the rockets on their way to it, or to any on its world.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Pad {
    pub at: Block,
    pub n: u16,
    pub free: u8,
    pub coming: u8,
}

/// A trip under way: what flies, from which gantry's cell and world, where to, when it lands by the world's clock, the seconds the trip takes, and
/// the stacks it carries.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub kind: Does,
    pub from: Block,
    pub to: u16,
    pub lands: f64,
    pub all: f32,
    pub stacks: u8,
}

/// A world the gantry looked at can send to: the seconds and the canisters that takes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    pub to: u16,
    pub secs: f32,
    pub fuel: u16,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Overview {
    pub gantries: Vec<Gantry>,
    pub flights: Vec<Flight>,
    pub pads: Vec<Pad>,
    /// The gantry looked at, and of it: where it can send to, and the orbit of what it holds or is set to (`orbit::PLANNED`).
    pub of: Option<Block>,
    pub goals: Vec<Goal>,
    pub plan: Option<Sat>,
    /// The space station's modules, crew and tanks, a line each; none: there is none.
    pub station: Vec<String>,
    /// What a weather satellite sees coming, a line each, and whether it is near.
    pub weather: Vec<(String, bool)>,
}

/// What a player sets at a gantry from the map.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    /// Its pods and probes go to this body.
    Goal(u16),
    /// The next step of a knob of its satellites' orbit, by its place in `orbit::KNOBS`.
    Knob(u8),
    /// It goes now, not when it is full.
    Now,
    /// Its launches stop, or go on.
    Pause(bool),
    /// Its supply pods land on this pad, or on the one with the most room.
    Pad(Option<Block>),
}

impl Overview {
    /// Whether one off the wire is one a server makes, `n` the bodies there are.
    pub fn fits(&self, n: usize) -> bool {
        let t = |x: f32| x.is_finite() && x >= 0.0;
        let brief = |s: &String| s.len() <= 200;
        let orbit = |s: &Sat| s.orbit.whole() && (s.orbit.body as usize) < n && s.up.is_finite();
        [self.gantries.len(), self.flights.len(), self.pads.len(), self.goals.len(), self.weather.len(), self.station.len()].iter().all(|k| *k <= MOST)
            && self.gantries.iter().all(|g| (g.to as usize) < n && g.trip.is_none_or(|x| t(x.0)) && g.lacks.len() <= MOST && g.lacks.iter().all(brief) && g.shape.is_none_or(|s| [s.low, s.high, s.tilt].iter().all(|x| x.is_finite())))
            && self.flights.iter().all(|f| (f.to as usize) < n && f.lands.is_finite() && t(f.all))
            && self.goals.iter().all(|g| (g.to as usize) < n && t(g.secs))
            && self.weather.iter().map(|w| &w.0).chain(&self.station).all(brief)
            && self.plan.as_ref().is_none_or(orbit)
    }
}
