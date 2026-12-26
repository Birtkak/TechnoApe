//! Spaceships ([draft]): a hull of a player's own blocks with a cockpit, engines and tanks plugged in (data/ships.toml gives each part's
//! numbers). Landed it is ordinary blocks; flying it is one rigid body (`rigid`), which the server moves (crates/server/src/ships.rs) by
//! `Flight::step`: real thrust, propellant burnt at the engines' exhaust speed, the pull of the bodies, the air's drag. The pilot flies by
//! wire: near the ground the stick asks for a speed and the computer holds it against the pull; out in space forward burns along the look
//! and nothing held coasts, and the computer brakes in time over a ground it falls to.
use crate::attitude::Hold;
use crate::same::Same;
use crate::blocks::{AIR, BLOCKS};
use crate::rigid::Rigid;
use crate::trim::{Trim, SWING};
use crate::world::World;
use glam::{DQuat, DVec3, IVec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;

/// What a block does aboard: every number per block placed. `thrust` N and `exhaust` m/s (an engine's), `fuel` kg (a tank's), `kg` its own mass.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub block: String,
    #[serde(default)]
    pub thrust: f64,
    #[serde(default)]
    pub exhaust: f64,
    /// An engine's kind: whose `[[trip]]` its crossings take; of what holds `fuel`, the kind that burns it (none said: `CHEMICAL`).
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub fuel: f64,
    #[serde(default)]
    pub kg: f64,
    /// A side thruster's push the way it points, N (`trim`), on the ship's own propellant.
    #[serde(default)]
    pub side: f64,
    /// The seat it is flown from.
    #[serde(default)]
    pub helm: bool,
    /// A seat that sees all its pilot sees and flies nothing.
    #[serde(default)]
    pub mate: bool,
    /// Holds the air for those aboard (life support).
    #[serde(default)]
    pub air: bool,
}

/// The kind of engine a plain fuel tank feeds.
pub const CHEMICAL: &str = "chemical";
fn chemical() -> String {
    CHEMICAL.into()
}

impl Part {
    /// The kind of engine its fuel is for; None: it holds none.
    pub fn feeds(&self) -> Option<&str> {
        (self.fuel > 0.0).then_some(if self.engine.is_empty() { CHEMICAL } else { &self.engine })
    }
}

/// What fills a tank: an item, the kg of propellant in it and what is left of it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fuel {
    pub item: String,
    /// The kind of engine it is for.
    #[serde(default = "chemical")]
    pub engine: String,
    pub kg: f64,
    #[serde(default)]
    pub leaves: Option<(String, u32)>,
}

/// The space station's tanks for one kind of engine: `kg` of its propellant for each module.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Depot {
    pub engine: String,
    pub kg: f64,
}

impl Fuel {
    /// The empties `n` of it leave.
    pub fn empties(&self, n: u16) -> Option<crate::items::Stack> {
        let (name, each) = self.leaves.as_ref()?;
        Some(crate::items::Stack::new(crate::items::ITEMS.named(name)?, *each as u16 * n))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ships {
    pub part: Vec<Part>,
    pub trip: Vec<Trip>,
    #[serde(default)]
    pub fuel: Vec<Fuel>,
    /// What the space station's tanks hold for ships that dock there.
    #[serde(default)]
    pub depot: Vec<Depot>,
}

impl Ships {
    /// The rows of `text`: every block known and once, every number finite and 0 or more, an engine with an exhaust speed, one helm at least.
    pub fn parse(text: &str) -> Result<Ships, String> {
        let s: Ships = toml::from_str(text).map_err(|e| e.to_string())?;
        for (k, p) in s.part.iter().enumerate() {
            let who = format!("ship part '{}'", p.block);
            if BLOCKS.placeable().all(|d| d.name != p.block) || s.part[..k].iter().any(|q| q.block == p.block) {
                return Err(format!("{who}: a known block, once"));
            }
            if [p.thrust, p.exhaust, p.fuel, p.kg, p.side].iter().any(|v| !v.is_finite() || *v < 0.0) || (p.thrust > 0.0) != (p.exhaust > 0.0) {
                return Err(format!("{who}: its numbers are 0 or more, and an engine has both thrust and exhaust"));
            }
        }
        if s.part.iter().all(|p| !p.helm) {
            return Err("no part is a helm".into());
        }
        if let Some(t) = s.trip.iter().find(|t| t.minutes.values().any(|v| !(v.is_finite() && *v >= 0.5)) || t.minutes.keys().any(|n| crate::bodies::BODIES.iter().all(|r| r.name != *n))) {
            return Err(format!("the trips of '{}': known bodies, half a minute or more each", t.engine));
        }
        if let Some(t) = s.trip.iter().find(|t| t.far.as_ref().is_some_and(|f| !(f.kg.is_finite() && f.kg > 0.0) || [&f.item, &f.leaves].iter().any(|n| crate::items::ITEMS.named(n).is_none_or(|i| crate::items::ITEMS.stack(i) != 1)) || f.minutes.iter().any(|(n, v)| !(v.is_finite() && *v >= 0.5) || t.minutes.contains_key(n) || crate::bodies::BODIES.iter().all(|r| r.name != *n || r.parent.is_some())))) {
            return Err(format!("the far trips of '{}': planets it does not reach already, half a minute or more each, on items that lie one to a slot", t.engine));
        }
        if let Some(t) = s.trip.iter().find(|t| !(t.station.is_finite() && t.station >= 0.5)) {
            return Err(format!("the trips of '{}': half a minute or more to the station", t.engine));
        }
        if s.depot.iter().enumerate().any(|(k, d)| !(d.kg.is_finite() && d.kg > 0.0) || s.fuel.iter().all(|f| f.engine != d.engine) || s.depot[..k].iter().any(|o| o.engine == d.engine)) {
            return Err("a depot holds over 0 kg of a fuel there is, one a kind of engine".into());
        }
        if let Some(p) = s.part.iter().find(|p| p.engine.is_empty() && p.thrust > 0.0 || !p.engine.is_empty() && (p.thrust + p.fuel <= 0.0 || s.trip.iter().all(|t| t.engine != p.engine))) {
            return Err(format!("ship part '{}': an engine is of a kind with trips", p.block));
        }
        if s.fuel.iter().any(|f| !(f.kg.is_finite() && f.kg > 0.0) || s.part.iter().all(|p| p.feeds() != Some(&f.engine))) {
            return Err("a fuel holds over 0 kg, and a part holds it".into());
        }
        Ok(s)
    }

    /// Block `m`'s row, whichever way it is turned.
    pub fn of(&self, m: u16) -> Option<&Part> {
        BY_ID.get(m as usize).copied().flatten().map(|k| &self.part[k as usize])
    }

    /// What `item` fills a tank with; None: it is no fuel.
    pub fn fuel_of(&self, item: u16) -> Option<&Fuel> {
        self.fuel.iter().find(|f| crate::items::ITEMS.named(&f.item) == Some(item))
    }
}

pub static SHIPS: LazyLock<Ships> = LazyLock::new(|| Ships::parse(include_str!("../../../data/ships.toml")).unwrap_or_else(|e| panic!("data/ships.toml: {e}")));

/// Each block's row of `SHIPS`, by its id.
static BY_ID: LazyLock<Vec<Option<u16>>> = LazyLock::new(|| (0..=u16::MAX).map(|m| BLOCKS.get(m).and_then(|d| SHIPS.part.iter().position(|p| p.block == d.name || BLOCKS.get(d.upright()).is_some_and(|u| u.name == p.block))).map(|k| k as u16)).collect());

/// The pad a ship is built on: what stands over its cells is the ship, and nothing beside it.
pub const PAD: &str = "launch pad";
pub static PAD_ID: LazyLock<u16> = LazyLock::new(|| BLOCKS.id(PAD));
/// What a small ship stands on on a huge one's hull (ADR 0628).
pub static CLAMP_ID: LazyLock<u16> = LazyLock::new(|| BLOCKS.id("docking clamp"));

/// The chest that fills the tanks over the pad it stands beside with the fuel put into it.
pub fn is_loader(m: u16) -> bool {
    static ID: LazyLock<u16> = LazyLock::new(|| BLOCKS.id("fuel loader"));
    m == *ID
}

/// The chests beside a launch pad that fill (true) and empty (false) the ship there on a cargo run; None: `m` is neither.
pub fn cargo_loader(m: u16) -> Option<bool> {
    static IDS: LazyLock<[u16; 2]> = LazyLock::new(|| ["cargo loader", "cargo unloader"].map(|n| BLOCKS.id(n)));
    IDS.iter().position(|k| *k == m).map(|k| k == 0)
}

pub fn is_helm(m: u16) -> bool {
    SHIPS.of(m).is_some_and(|p| p.helm)
}

/// Whether `m` is a copilot's seat: who sits in it aboard reads the helm (`Helm::mate`), and flies nothing.
pub fn is_mate(m: u16) -> bool {
    SHIPS.of(m).is_some_and(|p| p.mate)
}

/// Whether `m` is a ship's life support: with oxygen tanks in it, it keeps the sealed cabin it stands in fit to breathe.
pub fn is_air(m: u16) -> bool {
    SHIPS.of(m).is_some_and(|p| p.air)
}

/// Whether a body with `m` in it has a floor whose pull holds those aboard, and moves by its own rules: a ship by its cockpit, a yard in orbit
/// by its launch pads.
pub fn has_floor(m: u16) -> bool {
    m != AIR && (m == *PAD_ID || is_helm(m))
}

/// Whether `m` is one of a yard's own blocks that is used aboard: its desk, its cabin's door or its store.
pub fn is_yards(m: u16) -> bool {
    static IDS: LazyLock<[u16; 3]> = LazyLock::new(|| ["elevator control desk", "elevator cabin door", "pod pad"].map(|n| BLOCKS.id(n)));
    IDS.contains(&m)
}

/// The cells of the closed rooms the faces of the block in cell `from` of `body` open on; one with a way out of the body, or of more than
/// `most` cells, is none. A shut door is a wall.
pub fn cabin(body: &crate::rigid::Rigid, from: IVec3, most: usize) -> std::collections::HashSet<IVec3> {
    closed(body.dims, |c| body.solid(c), from, most)
}

/// `cabin` of a body of `dims` cells whose walls are the cells `solid` says.
pub fn closed(dims: IVec3, solid: impl Fn(IVec3) -> bool, from: IVec3, most: usize) -> std::collections::HashSet<IVec3> {
    let mut rooms = std::collections::HashSet::new();
    for d in crate::pipes::FACES {
        let first = from + d;
        if solid(first) || rooms.contains(&first) {
            continue;
        }
        let (mut seen, mut todo, mut shut) = (std::collections::HashSet::from([first]), vec![first], true);
        while let Some(c) = todo.pop() {
            if c.cmplt(IVec3::ZERO).any() || c.cmpge(dims).any() || seen.len() > most {
                shut = false;
                break;
            }
            todo.extend(crate::pipes::FACES.map(|d| c + d).into_iter().filter(|n| !solid(*n) && seen.insert(*n)));
        }
        if shut {
            rooms.extend(seen);
        }
    }
    rooms
}

/// The most cells of a ship, and the most along one side.
pub const MOST: usize = 4096;
pub const LONGEST: i32 = 64;
/// Within this many metres of a body's datum the computer holds the speed asked for; over it the ship flies free.
pub const LOW: f64 = 1500.0;
/// The fastest the computer climbs, sinks and crosses by, m/s.
pub const FASTEST: f64 = 150.0;
/// The hardest the engines push those aboard, m/s² (3 g, as a crewed rocket's throttled ascent).
pub const HARD: f64 = 30.0;
/// The seconds the computer takes to come to an asked speed.
const EASE: f64 = 0.7;
/// A blunt hull's drag coefficient.
pub const CD: f64 = 0.8;
/// The share of its spare thrust the landing computer counts on, so it starts to brake early.
const SURE: f64 = 0.7;
/// The share of the speed it could still brake from that the computer lands at.
const BRAKES: f64 = 0.9;
/// It touches at no more than this, m/s.
const TOUCHES: f64 = 4.0;

/// A ship as flown: what its blocks weigh empty, push and hold.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Craft {
    pub dry: f64,
    pub thrust: f64,
    /// The kg a second all engines burn at full thrust.
    pub flow: f64,
    pub tank: f64,
    pub engines: u32,
    pub air: bool,
    /// What it covers seen from above, m², for the air's drag (`area`): it climbs and sinks upright.
    pub area: f64,
    /// How its engines and its weight stand to each other (`trim::Trim::of`).
    pub trim: Trim,
    /// Built in orbit and too big or too heavy for the ground: it never lands, it circles.
    pub orbit: bool,
}

/// Dry timber, kg/m3.
const WOOD: f64 = 600.0;

/// What block `m` of a hull weighs, kg: its part's own mass, a block with a model a fifth of its cell (a door, a chest, a machine is mostly
/// air), else its cell of what it is made of.
pub fn weighs(m: u16) -> f64 {
    if let Some(p) = SHIPS.of(m).filter(|p| p.kg > 0.0) {
        return p.kg;
    }
    let d = BLOCKS.get(m);
    // (what is made of wood and says no density of its own is taken for stone elsewhere)
    let of = if d.is_some_and(|d| d.density == 0.0 && d.sound == "wood") { WOOD } else { crate::recipes::density_of(m) };
    of * if d.is_some_and(|d| d.model.is_some()) { 0.2 } else { 1.0 }
}

impl Craft {
    pub fn of(cells: &[u16]) -> Craft {
        let mut c = Craft::default();
        for &m in cells.iter().filter(|m| **m != AIR) {
            c.dry += weighs(m);
            if let Some(p) = SHIPS.of(m) {
                c.tank += p.fuel;
                c.air |= p.air;
                if p.thrust > 0.0 {
                    c.thrust += p.thrust;
                    c.flow += p.thrust / p.exhaust;
                    c.engines += 1;
                }
            }
        }
        c
    }
}

/// What the pilot asks: forward and right (-1 to 1), up and down, and the look it is flown along.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stick {
    pub fwd: f64,
    pub right: f64,
    pub rise: f64,
    pub look: DVec3,
    /// The velocity its computer brings the ship to, whatever else is asked (match speed).
    pub hold: Option<DVec3>,
    /// Flown by hand (`attitude`) or by the autopilot in an orbit: the way its engines point and the share of their thrust they burn, whatever else is asked.
    pub burn: Option<(DVec3, f64)>,
}

/// Where a ship is, as `Flight::step` needs it: the pull (m/s²), up, the height over the datum and over the ground right under it (m), the
/// air's density (kg/m³) and wind.
#[derive(Clone, Copy, Debug)]
pub struct Around {
    pub g: DVec3,
    pub up: DVec3,
    pub high: f64,
    pub ground: f64,
    pub rho: f64,
    pub wind: DVec3,
    /// It goes round: left alone it never comes down into the computer's reach (`Path::stays`).
    pub round: bool,
    /// How the ship is turned: its own cells' axes to these.
    pub rot: DQuat,
}

/// The change of speed `fuel` kg gives a ship of `c`, m/s (the rocket equation).
pub fn reach(c: &Craft, fuel: f64) -> f64 {
    if c.flow > 0.0 && c.dry > 0.0 { c.thrust / c.flow * ((c.dry + fuel) / c.dry).ln_same() } else { 0.0 }
}

/// What climbing to `CLEAR` from the ground of a body of pull `g` takes a ship of `c` weighing `mass` under the computer, m/s: the speed it climbs
/// at, its weight held up meanwhile, and the drag in air of density `rho`.
pub fn well(c: &Craft, mass: f64, g: f64, rho: f64) -> f64 {
    let v = climbs(c, mass, g, rho);
    v + (g + 0.4 * rho * CD * c.area * v * v / mass) * (CLEAR / v + 8.0)
}

/// What landing by itself from `up` m over the ground of a body `r` m in radius that pulls `g` there, in air of density `rho` at the ground, takes a ship
/// of `c` weighing `mass`, m/s: flown here as `Flight::step` lands it, in steps of a quarter of a second (some 10 us from `CLEAR`), its propellant
/// burnt as it goes; what it takes over what it has is reckoned at its weight empty.
pub fn sink(c: &Craft, mass: f64, (g, r): (f64, f64), rho: f64, up: f64) -> f64 {
    const DT: f64 = 0.25;
    let (mut f, mut h, mut dv) = (Flight { fuel: mass - c.dry, ..Default::default() }, up, 0.0);
    for _ in 0..2400 {
        if h <= 0.0 {
            break;
        }
        let k = r / (r + h);
        let a = Around { g: DVec3::Z * (-g * k * k), up: DVec3::Z, high: 0.0, ground: h, rho: rho * crate::world::air_left(h), wind: DVec3::ZERO, round: false, rot: DQuat::IDENTITY };
        // (never quite dry, so its engines go on)
        f.fuel = f.fuel.max(1.0);
        let mass = c.dry + f.fuel;
        f.step(c, &a, None, DT);
        h += f.v.z * DT;
        dv += f.burn * c.thrust / mass * DT;
    }
    // (what it could not brake: one too weak for this ground lands on no propellant at all)
    dv + (-f.v.z - TOUCHES).max(0.0)
}

/// How fast a ship that lands by itself pushes itself down before it lets itself fall, m/s: more where the pull is weak, for there falling takes minutes,
/// and never faster than about what air that slows it to `most` lets it fall.
fn shove(g: f64, most: f64) -> f64 {
    (75.0 - 10.0 * g).min(0.8 * most).max(0.0)
}

/// The fastest the computer climbs a ship of `c` weighing `mass` in air of density `rho`, m/s: in thick air (Venus's) only as fast as costs
/// about the least propellant, its drag one and a half times its weight.
pub fn climbs(c: &Craft, mass: f64, g: f64, rho: f64) -> f64 {
    FASTEST.min((1.5 * g * mass / (0.4 * rho * CD * c.area).max(1e-9)).sqrt())
}

/// Over this the autopilot turns from its climb to the crossing, m; it ends the crossing as high over the goal, and lands from there.
pub const CLEAR: f64 = 3000.0;

/// How long the autopilot's trips take, minutes of the world's clock, everyone's, from lift-off to landing (data/ships.toml `[[trip]]`, the
/// developer, 2026-12-22): for a kind of engine, to each body it reaches, by name; a moon it does not name is as far as its planet, and a
/// planet it does not name out of its reach.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trip {
    pub engine: String,
    pub minutes: std::collections::BTreeMap<String, f64>,
    /// Between a planet that is not home and its moons, or two of them.
    pub moons: f64,
    /// Between the space station and the ground under it, either way.
    pub station: f64,
    /// The planets only a huge ship reaches (`Craft::orbit`), and what that takes.
    #[serde(default)]
    pub far: Option<Far>,
}

/// The way of a huge ship to planets no small one reaches on the same engines (the developer, 2026-12-24): minutes as `Trip::minutes`, and the
/// `item` it burns on the way out of its chests, one for each `kg` it weighs empty, each way; `leaves` is what is left of each.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Far {
    pub minutes: std::collections::BTreeMap<String, f64>,
    /// The least blocks a ship is made of to set out there.
    pub blocks: usize,
    pub item: String,
    pub kg: f64,
    pub leaves: String,
}

impl Far {
    /// How many of its items a ship of `dry` kg burns one way.
    pub fn takes(&self, dry: f64) -> u32 {
        (dry / self.kg).ceil() as u32
    }
    /// Whether the body named `n` is one of its planets, or a moon of one.
    pub fn reaches(&self, n: &str) -> bool {
        planet(n).is_some_and(|p| self.minutes.contains_key(p))
    }
}

/// The planet the body named `n` circles, or itself.
fn planet(n: &str) -> Option<&'static str> {
    let mut r = crate::bodies::BODIES.iter().find(|r| r.name == n)?;
    while let Some(p) = r.parent {
        r = &crate::bodies::BODIES[p];
    }
    Some(r.name.as_str())
}

/// What a huge ship burns beside its propellant between the bodies named `a` and `b` on `engine`s; None: nothing.
pub fn far(engine: &str, a: &str, b: &str) -> Option<&'static Far> {
    let f = SHIPS.trip.iter().find(|t| t.engine == engine)?.far.as_ref()?;
    let (x, y) = (planet(a)?, planet(b)?);
    (x != y && [x, y].iter().any(|n| f.minutes.contains_key(*n))).then_some(f)
}

/// The code of the space station as a goal (`Goal`).
pub const STATION: u16 = u16::MAX;
const HOST: u16 = 0x4000;
/// Added to a body's code: by way of the station.
const VIA: u16 = 0x8000;

/// Where the autopilot is bound: a body, the space station, or a body by way of the station, where it fills its tanks. The save and the
/// wire hold its `code`, which for a body is the body's own number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Body(u16),
    Station,
    Via(u16),
    /// A clamp on a huge ship (ADR 0628, `server::carried`), by the last 14 bits of its body's number.
    Host(u16),
}

impl Goal {
    pub fn of(code: u16) -> Goal {
        match code {
            STATION => Goal::Station,
            c if c & (VIA | HOST) == HOST => Goal::Host(c & !HOST),
            c if c & VIA != 0 => Goal::Via(c & !VIA),
            c => Goal::Body(c),
        }
    }
    pub fn code(self) -> u16 {
        match self {
            Goal::Body(b) => b,
            Goal::Station => STATION,
            Goal::Via(b) => b | VIA,
            Goal::Host(n) => n | HOST,
        }
    }
    /// The huge ship whose body is number `id`.
    /// shortcut: two of them 16,384 bodies apart are one goal, the one found first.
    pub fn host(id: u32) -> Goal {
        Goal::Host(id as u16 & (HOST - 1))
    }
    /// The body it ends at; None: the station, or another ship.
    pub fn body(self) -> Option<u16> {
        match self {
            Goal::Body(b) | Goal::Via(b) => Some(b),
            Goal::Station | Goal::Host(_) => None,
        }
    }
    /// Whether the station is where it goes next.
    pub fn docks(self) -> bool {
        !matches!(self, Goal::Body(_))
    }
}

/// What a trip's minutes hold beside the crossing: the climb to `CLEAR` and the landing from it, s.
const ENDS_S: f64 = 75.0;

/// The seconds a crossing from the body named `a` to `b` takes on `engine`s, `home` the home's name: the farther one's from home, a moon's its
/// planet's where it has none of its own; between a planet and its moons, or two of them, the engine's `moons`. `huge`: of a ship too big to land,
/// which goes to its `far` ones too. None: out of reach.
pub fn crossing(engine: &str, a: &str, b: &str, home: &str, huge: bool) -> Option<f64> {
    let row = SHIPS.trip.iter().find(|t| t.engine == engine)?;
    let far = row.far.as_ref().filter(|_| huge);
    let minutes = |n: &str| row.minutes.get(n).or_else(|| row.minutes.get(planet(n)?)).or_else(|| far?.minutes.get(planet(n)?)).copied();
    let far = match (planet(a), planet(b)) {
        (Some(x), Some(y)) if x == y && x != home => row.moons,
        _ => [a, b].into_iter().filter(|n| *n != home).map(minutes).try_fold(0.0f64, |m, x| Some(m.max(x?)))?,
    };
    Some((far * 60.0 - ENDS_S).max(20.0))
}

/// The seconds of the autopilot's way between `CLEAR` over the ground and the space station with `engine`s.
pub fn hop(engine: &str) -> f64 {
    SHIPS.trip.iter().find(|t| t.engine == engine).map_or(60.0, |t| (t.station * 60.0 - ENDS_S / 2.0).max(20.0))
}

/// A crossing on its way: from which body to which (the same one twice: between the ground and the space station over it, `round`), where it began from the first's middle (against the stars), and the seconds gone of all.
/// It follows the real curves out of the one orbit and into the other (`transfer`), on a faster clock: a real crossing on these engines takes hours, and that it
/// takes minutes is the one thing about a ship that is not real (the developer, 2026-12-22); it stays far under light's speed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crossing {
    pub from: u16,
    pub to: u16,
    pub off: DVec3,
    pub gone: f64,
    pub all: f64,
}

impl Crossing {
    /// The share of the way done after `s` seconds: slow away and slow in.
    fn share(&self, s: f64) -> f64 {
        let k = (s / self.all).clamp(0.0, 1.0);
        k * k * k * (k * (k * 6.0 - 15.0) + 10.0)
    }

    /// Where it is after `s` seconds, with the first body's middle at `a` and the goal's at `b`, of radius `radius`: up from the
    /// first, round to the goal's near side, `CLEAR` over it.
    pub fn at(&self, s: f64, a: DVec3, b: DVec3, radius: f64) -> DVec3 {
        let k = self.share(s);
        let p0 = a + self.off;
        // (and out of the plane the bodies go round in, so with the goal behind the first body it passes over that one, not through)
        let (out, d) = (self.off.normalize_or(DVec3::Z), p0.distance(b));
        let p1 = p0 + out * (d * 0.35) + DVec3::Z.reject_from(out).normalize_or(out.any_orthonormal_vector()) * (d * 0.1);
        let p2 = b + (p1 - b).normalize_or(DVec3::Z) * (radius + CLEAR);
        p0 * ((1.0 - k) * (1.0 - k)) + p1 * (2.0 * k * (1.0 - k)) + p2 * (k * k)
    }

    /// Where it is after `s` seconds on its way to another body, over whose ground it ends `CLEAR` and `over` up: `at`, bent round every body
    /// in its way (from outside, a planet lies before half of its moons; through one, its crew was left behind in its ground).
    /// Between two orbits it goes as `transfer` has it, with their `ends`.
    pub fn way(&self, world: &World, s: f64, over: f64, ends: Option<&crate::transfer::Ends>) -> DVec3 {
        let centre = |b: usize| world.pose(b, world.time).centre;
        let (from, to) = (self.from as usize, self.to as usize);
        let mu = ends.map(|_| (crate::orbit::mu(world, from), crate::orbit::mu(world, to))).unwrap_or_default();
        let at = |s: f64| match ends {
            Some(e) => crate::transfer::at(e, mu, self.off, centre(from), centre(to), s, self.all),
            None => self.at(s, centre(from), centre(to), world.bodies[to].radius + over),
        };
        let (start, end) = (at(0.0), at(self.all));
        world.bodies.iter().enumerate().fold(at(s), |p, (b, body)| {
            let (c, r) = (centre(b), body.radius);
            // (nothing is moved as far out as the way's own ends are, so it begins and ends where it did)
            let far = (2.0 * (r + CLEAR)).min(start.distance(c)).min(end.distance(c));
            let least = (r + CLEAR).min((r + far) * 0.5);
            let d = p.distance(c);
            if d >= far { p } else { c + (p - c).normalize_or(DVec3::Z) * (least + d * (far - least) / far) }
        })
    }

    /// Where it is after `s` seconds on its way round one body with its middle at `a`, to `goal`: never lower than its lower end. Near the
    /// station, going up to it (`rise`) or down from it, it goes straight up or down, so it does not cut through it.
    pub fn round(&self, s: f64, a: DVec3, goal: DVec3, rise: bool) -> DVec3 {
        let turn = self.share(if rise { s * 1.25 } else { s * 1.25 - self.all * 0.25 });
        let (d0, d1) = (self.off.normalize_or(DVec3::Z), (goal - a).normalize_or(DVec3::Z));
        let (r0, r1) = (self.off.length(), goal.distance(a));
        a + DQuat::IDENTITY.slerp(DQuat::from_rotation_arc(d0, d1), turn) * d0 * (r0 + (r1 - r0) * self.share(s))
    }

    /// The share of its burns done after `s` seconds: half in the first fifth, half in the last.
    pub fn burnt(&self, s: f64) -> f64 {
        let k = s / self.all;
        (k / 0.2).clamp(0.0, 1.0) * 0.5 + (1.0 - ((1.0 - k) / 0.2).clamp(0.0, 1.0)) * 0.5
    }
}

/// What a crossing burns beside its climb and its landing, m/s: getting away from `CLEAR` over a body of pull `g` and radius `r`.
pub fn away(g: f64, r: f64) -> f64 {
    escape(g, r, r + CLEAR)
}

/// The speed that gets away from `at` m from the middle of a body of pull `g` and radius `r`, m/s: less the higher it starts.
pub fn escape(g: f64, r: f64, at: f64) -> f64 {
    (2.0 * g * r * r / at.max(1.0)).sqrt()
}

/// The speed that coasts from `low` to `high` m from the middle of a body of pull `g` and radius `r`, or that is braked coming down, m/s.
pub fn lift(g: f64, r: f64, low: f64, high: f64) -> f64 {
    (2.0 * g * r * r * (1.0 / low.max(1.0) - 1.0 / high.max(1.0)).abs()).sqrt()
}

/// The least speed that throws something `turn` rad round a body of pull `g` and radius `r`, from its ground to its ground, m/s: what a hop to another place on
/// the same body burns as it leaves, and again as it comes down where no air brakes it.
pub fn throw(g: f64, r: f64, turn: f64) -> f64 {
    let s = (turn / 2.0).clamp(0.0, std::f64::consts::FRAC_PI_2).sin_same();
    (g * r * 2.0 * s / (1.0 + s)).sqrt()
}

/// How a ship stands at the space station.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dock {
    /// Not docked.
    #[default]
    Away,
    Filling,
    Full,
    /// Docked, its tanks not full, and nothing for its engines left in the station's.
    Dry,
}

/// A ship's flight: its propellant left, kg, its velocity, m/s, and the share of full thrust it burns now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Flight {
    pub fuel: f64,
    pub v: DVec3,
    pub burn: f64,
}

/// The fastest the computer flies `h` m over the ground: slow beside it, 40 m/s and more higher up.
pub fn cruise(h: f64) -> f64 {
    (6.0 + h.max(0.0) * 0.25).min(FASTEST)
}

impl Flight {
    /// `dt` seconds on: the push the stick or the computer asks, as far as the engines and the propellant give it, the pull and the air.
    /// `None` flies itself down (nobody at the helm, or the autopilot landing).
    pub fn step(&mut self, c: &Craft, a: &Around, stick: Option<Stick>, dt: f64) {
        let mass = c.dry + self.fuel;
        let most = if self.fuel > 0.0 { c.thrust / mass } else { 0.0 };
        let pull = a.g.length();
        if let Some((way, share)) = stick.and_then(|s| s.burn) {
            let push = way * most.min(HARD + pull) * share.clamp(0.0, 1.0);
            return self.pushed(c, a, push, mass, dt);
        }
        // (nobody's hand on it: the computer lands it)
        let alone = stick.is_none();
        let (spare, late) = (self.spare(c, a), self.late(c, a, 0.0));
        // (held beside something, it still comes no faster to the ground than a landing does)
        let hold = stick.and_then(|s| s.hold).filter(|_| !late).map(|v| if a.high < LOW { v + a.up * (-(1.0 + a.ground.max(0.0) * 0.25) - v.dot(a.up)).max(0.0) } else { v });
        let want = if let Some(v) = hold {
            (v - self.v) / EASE - a.g
        } else if a.high < LOW || late {
            let s = stick.unwrap_or(Stick { rise: -1.0, ..Default::default() });
            let level = |d: DVec3| (d - a.up * d.dot(a.up)).normalize_or_zero();
            let (f, fast) = (level(s.look), cruise(a.ground));
            let across = (f * s.fwd + f.cross(a.up) * s.right).clamp_length_max(1.0) * fast;
            // (down slower the nearer the ground: a landing touches at under 2 m/s)
            let rise = if s.rise < 0.0 { s.rise * (1.0 + a.ground.max(0.0) * 0.25).min(fast) } else { s.rise * fast.min(climbs(c, mass, pull, a.rho)) };
            // (landing by itself it lets itself fall, and brakes as late as is sure: holding its weight up all the way down is what empties tanks)
            let rise = if alone && spare > 0.0 {
                let room = |m: f64| (2.0 * spare * (a.ground - m).max(0.0)).sqrt();
                -(1.0 + a.ground.max(0.0) * 0.3).min(BRAKES * room(0.0)).max(BRAKES * room(20.0)).min(FASTEST)
            } else {
                rise
            };
            let rise = if late { rise.max(-(2.0 * spare * a.ground.max(0.0)).sqrt() * 0.9) } else { rise };
            (across + a.up * rise - self.v) / EASE - a.g
        } else {
            match stick {
                Some(s) if s.fwd > 0.0 || s.rise != 0.0 || s.right != 0.0 => (s.look * s.fwd + s.look.cross(a.up).normalize_or_zero() * s.right + a.up * s.rise).clamp_length_max(1.0) * HARD,
                // (back: the engines against the way it goes)
                Some(s) if s.fwd < 0.0 => (-self.v / EASE).clamp_length_max(HARD),
                _ => DVec3::ZERO,
            }
        };
        // what holds it up first, the rest with what is left
        let most = most.min(HARD + pull);
        // (and falling as fast as `shove` it no longer pushes itself down)
        let falls = alone && -self.v.dot(a.up) >= shove(pull, climbs(c, mass, pull, a.rho));
        let lift = a.up * want.dot(a.up).clamp(if falls { 0.0 } else { -most }, most);
        // forward its engines push with all that is left; to brake and to slide it leans, and its side thrusters push. The computer flying alone,
        // or shedding much speed, turns it so its engines do that too
        let left = (most * most - lift.length_squared()).max(0.0).sqrt();
        let mut across = if falls { want - a.up * want.dot(a.up) } else { want - lift };
        if stick.is_some() && !late {
            let look = stick.filter(|s| s.fwd > 0.0).map_or(DVec3::ZERO, |s| (s.look - a.up * s.look.dot(a.up)).normalize_or_zero());
            let ahead = look * across.dot(look).clamp(0.0, left * c.trim.even);
            let rest = across - look * across.dot(look).max(0.0);
            // (what a push in free flight has to shed is the way it has, not what is asked at once)
            let shed = if hold.is_none() && a.high >= LOW { if stick.is_some_and(|s| s.fwd < 0.0) { (self.v - a.up * self.v.dot(a.up)).length() } else { 0.0 } } else { rest.length() * EASE };
            across = ahead + if shed < SWING && most > 0.0 { rest.clamp_length_max(c.trim.across(a.rot.inverse() * rest, mass)) } else { rest };
        }
        self.pushed(c, a, lift + across.clamp_length_max(left), mass, dt);
    }

    /// What its engines have over its weight for the landing computer to brake with, m/s².
    fn spare(&self, c: &Craft, a: &Around) -> f64 {
        let most = if self.fuel > 0.0 { c.thrust / (c.dry + self.fuel) } else { 0.0 };
        (most.min(HARD) - a.g.length()).max(0.0) * SURE
    }

    /// Whether it falls so fast that, begun `wait` seconds from now, what its engines have to spare would not stop it before the ground any more.
    pub fn late(&self, c: &Craft, a: &Around, wait: f64) -> bool {
        let down = -self.v.dot(a.up);
        !a.round && down > cruise(a.ground) && down * down > 2.0 * self.spare(c, a) * (a.ground - 20.0 - down * wait).max(1.0)
    }

    /// `dt` seconds of its engines' `push`, m/s², the pull and the air on a ship weighing `mass`.
    fn pushed(&mut self, c: &Craft, a: &Around, push: DVec3, mass: f64, dt: f64) {
        self.burn = if c.thrust > 0.0 { (push.length() * mass / c.thrust).min(1.0) } else { 0.0 };
        self.fuel = (self.fuel - self.burn * c.flow * dt).max(0.0);
        let rel = self.v - a.wind;
        let drag = 0.5 * a.rho * CD * c.area * rel.length() / mass;
        self.v = (self.v + (push + a.g + a.wind * drag) * dt) / (1.0 + drag * dt);
    }
}

/// How many of `b`'s columns hold a block, m²: what the air meets as it climbs.
pub fn area(b: &Rigid) -> f64 {
    let d = b.dims;
    (0..d.x * d.y).filter(|i| (0..d.z).any(|z| b.solid(IVec3::new(i % d.x, i / d.x, z)))).count().max(1) as f64
}

/// What of a ship is drawn up while it flies: each block's twins as a column's topmost (`folded <name>`, where it has one) and under that
/// (`stowed <name>`); and every twin's own block.
type Gear = (HashMap<u16, (Option<u16>, u16)>, HashMap<u16, u16>);
static GEAR: LazyLock<Gear> = LazyLock::new(|| {
    let twin = |kind: &str, name: &str| BLOCKS.placeable().find(|d| d.name.strip_prefix(kind) == Some(name)).map(|d| d.id);
    let up: HashMap<u16, (Option<u16>, u16)> = BLOCKS.placeable().filter_map(|d| Some((d.id, (twin("folded ", &d.name), twin("stowed ", &d.name)?)))).collect();
    let down = up.iter().flat_map(|(m, (f, s))| f.iter().chain([s]).map(|t| (*t, *m)).collect::<Vec<_>>()).collect();
    (up, down)
});

/// Block `m` let down again, if it is a ship's leg or ladder drawn up; else itself.
pub fn let_down(m: u16) -> u16 {
    GEAR.1.get(&m).copied().unwrap_or(m)
}

/// The cells of `b` that change as its landing legs and the ladders hanging under or down it are drawn up, or let down again: the lowest run of
/// legs, or of one ladder, in each column with nothing of the ship under it, two blocks or more, legs only under a block.
pub fn draw_gear(b: &Rigid, up: bool) -> Vec<(IVec3, u16)> {
    let d = b.dims;
    let columns = (0..d.x * d.y).map(|i| IVec3::new(i % d.x, i / d.x, 0));
    if !up {
        return columns.flat_map(|c| (0..d.z).map(move |z| c.with_z(z))).map(|c| (c, b.cell(c))).filter(|c| GEAR.1.contains_key(&c.1)).map(|(c, m)| (c, let_down(m))).collect();
    }
    let mut out = Vec::new();
    for c in columns {
        let Some(low) = (0..d.z).find(|z| b.cell(c.with_z(*z)) != AIR) else { continue };
        let first = b.cell(c.with_z(low));
        let leg = BLOCKS.solid(first);
        let run: Vec<(IVec3, u16, (Option<u16>, u16))> = (low..d.z)
            .map(|z| (c.with_z(z), b.cell(c.with_z(z))))
            .map_while(|(c, m)| Some((c, m, *GEAR.0.get(&m).filter(|_| m == first || leg && BLOCKS.solid(m))?)))
            .collect();
        let Some(&(top, _, (Some(folded), _))) = run.last().filter(|t| run.len() > 1 && (!leg || b.solid(t.0 + IVec3::Z))) else { continue };
        out.extend(run.iter().map(|r| (r.0, if r.0 == top { folded } else { r.2 .1 })));
    }
    out
}

/// The cells of `b` with an open side, in its own coordinates, their middles: what of it can meet the land.
pub fn shell(b: &Rigid) -> Vec<DVec3> {
    let d = b.dims;
    let cells = (0..d.z).flat_map(move |z| (0..d.y).flat_map(move |y| (0..d.x).map(move |x| IVec3::new(x, y, z))));
    cells.filter(|&c| b.solid(c) && [IVec3::X, IVec3::Y, IVec3::Z].iter().any(|&a| !b.solid(c + a) || !b.solid(c - a))).map(|c| c.as_dvec3() + 0.5).collect()
}

/// The cell the things in cell `c` of a flying ship, body `id`, are named by on the wire (ADR 0639): in a layer of the first body where nothing
/// is ever built, each ship's begun elsewhere in it. `aboard_of` is the way back.
pub fn aboard_cell(w: &crate::world::World, id: u32, c: IVec3) -> crate::world::Block {
    let (n, d) = (w.bodies[0].n as i64, box_of(w, id));
    let k = (c.x as i64 + d.x * (c.y as i64 + d.y * c.z as i64) + id as i64 * APART).rem_euclid(6 * n * n);
    crate::world::Block { body: 0, face: (k / (n * n)) as u8, pos: IVec3::new((k % n) as i32, (k / n % n) as i32, w.bodies[0].layers - 2) }
}
const APART: i64 = 7919;

/// The box of body `id` in cells (a huge ship's is well over a hundred long); of one not there, a small ship's at the most.
fn box_of(w: &crate::world::World, id: u32) -> glam::I64Vec3 {
    w.rigid.get(id).map_or(IVec3::splat(64), |r| r.dims).as_i64vec3()
}

/// The cell of ship `id` that `b` names, if it is one's name at all.
pub fn aboard_of(w: &crate::world::World, id: u32, b: crate::world::Block) -> Option<IVec3> {
    let n = w.bodies[0].n as i64;
    if b.body != 0 || b.pos.z != w.bodies[0].layers - 2 {
        return None;
    }
    let d = box_of(w, id);
    let k = (b.face as i64 * n * n + b.pos.y as i64 * n + b.pos.x as i64 - id as i64 * APART).rem_euclid(6 * n * n);
    (k < d.x * d.y * d.z).then(|| IVec3::new((k % d.x) as i32, (k / d.x % d.y) as i32, (k / (d.x * d.y)) as i32))
}

/// Where a ship over `LOW` goes with its engines off: its low and its high point over the datum, m (the high one infinite when it is too fast
/// to come round again), the seconds of one time round, and the sideways speed it lacks to stay up, m/s (0 or less: it stays).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Path {
    pub low: f32,
    pub high: f32,
    pub round: f32,
    pub lacks: f32,
}

impl Path {
    /// Of a ship at `x` from the middle of body `i`, going at `v` there, both in axes that do not turn.
    pub fn of(w: &crate::world::World, i: usize, x: DVec3, v: DVec3) -> Path {
        let (r, d) = (w.bodies[i].radius, x.length());
        let least = r + LOW;
        let across = v.reject_from(x / d).length();
        let mu = crate::orbit::mu(w, i);
        // (as much, with the climb it has, as brings the low point up to `LOW`; close over that, at most what takes it away for good)
        let climb = v.dot(x / d);
        let need = (climb * climb + 2.0 * mu * (1.0 / least - 1.0 / d)) / (d * d / (least * least) - 1.0).max(1e-9);
        let lacks = need.min(2.0 * mu / d).sqrt() - across;
        match crate::orbit::Orbit::through(w, i, x, v, 0.0) {
            // (out of the body's reach at its far end, it does not come back)
            Some(o) if climb >= 0.0 && o.r * (1.0 + o.ecc) > w.soi(i) => Path { low: (d - r) as f32, high: f32::INFINITY, round: 0.0, lacks: 0.0 },
            Some(o) => {
                let (low, high) = o.ends(w);
                Path { low: low as f32, high: high as f32, round: o.period as f32, lacks: if low >= LOW { 0.0 } else { lacks.max(1.0) as f32 } }
            }
            None if v.length_squared() * d < 2.0 * mu => Path { low: -r as f32, high: d as f32 - r as f32, round: 0.0, lacks: lacks.max(1.0) as f32 },
            None if climb >= 0.0 => Path { low: (d - r) as f32, high: f32::INFINITY, round: 0.0, lacks: 0.0 },
            // (too fast to be held, on the way in: it goes by or strikes, by how near it comes, `e` times its speed's energy and `h` its turning)
            None => {
                let (e, h) = ((v.length_squared() - 2.0 * mu / d).max(1e-9), across * d);
                let low = h * h / (mu + (mu * mu + e * h * h).sqrt()) - r;
                Path { low: low as f32, high: f32::INFINITY, round: 0.0, lacks: if low >= LOW { 0.0 } else { (need.sqrt() - across).max(1.0) as f32 } }
            }
        }
    }

    /// Whether it never comes under `LOW` as it goes.
    pub fn stays(&self) -> bool {
        self.lacks <= 0.0 && self.low >= LOW as f32
    }
}

/// What a `Place` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum What {
    /// A ship that stands where it landed, or on its pad.
    Stands,
    /// One in flight, and one docked at the station.
    Flies,
    Docked,
    Station,
    /// A dock's camera drone (ADR 0658, `drone`): its battery, percent in steps of five, and whether it hangs over its dock.
    Drone { battery: u8, home: bool },
    /// A player drone (`avatar`): whether it hangs over its pad, and whether a robot station reaches that.
    Avatar { home: bool, covered: bool },
}

/// One thing the map shows wherever it is, loaded for the client or not (`net::ToClient::Places`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Place {
    /// Its own number while it stays what it is: a ship gets another as it takes off and as it settles.
    pub id: u64,
    pub what: What,
    /// The body it is at and where from that body's centre, in its frame, whole metres.
    pub body: u16,
    pub at: [i32; 3],
    /// Who flies it; empty for nobody (a drone: who looks through it).
    pub pilot: String,
}

/// One place a ship's pilot could fly to, as its helm's screen of worlds shows it (`net::ToClient::Ways`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Way {
    /// Its `Goal`'s code.
    pub to: u16,
    pub can: Can,
    /// Whether the trip leaves the ship propellant to come back on; true where there is no trip, or nothing to come back from.
    pub back: bool,
    /// The minutes there, or why not, in a word or two; and what else matters, a few words, often none.
    pub short: String,
    pub say: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Can {
    Go,
    /// The ship is there.
    Here,
    No,
}

/// What the autopilot is at on its way to another world (`server::autopilot`): into orbit, waiting for the place to leave from, the burn that sends it off, the
/// one that lets the goal catch it, and round there before it lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Leg {
    Rise,
    Round,
    Burn,
    Catch,
    Down,
}

/// How a ship gets from its orbit to another world: burn along its way where the burn is cheapest, the side away from that world.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub to: u16,
    /// The seconds until it is where to burn (0: it is there now), and where that is, from the middle of the body it goes round, in its frame.
    pub left: f32,
    pub at: [f32; 3],
    /// How much faster it has to go, m/s.
    pub more: f32,
    /// Whether its tanks hold enough to burn, be caught and land there.
    pub enough: bool,
}

/// Where a ship is in its lift-off, as its pilot's instruments show it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pad {
    #[default]
    Off,
    Stands,
    Count,
}

/// What the helm's instruments tell its pilot (`net::ToClient::Helm`): the ship's body and the seat in its cells, its propellant and tanks, kg,
/// height, climb and speed, m and m/s, its full thrust over its weight here (0 to 99), and the throttle, percent.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Helm {
    pub body: u32,
    /// Told to a copilot, whose seat this is: the same to read, nothing to fly.
    pub mate: bool,
    pub seat: [f64; 3],
    pub fuel: f32,
    pub tank: f32,
    pub high: f32,
    pub climb: f32,
    pub speed: f32,
    pub lift: f32,
    pub burn: u8,
    /// Where the autopilot flies to (`Some` of its `Goal`'s code), and whether it is landing.
    pub to: Option<u16>,
    pub landing: bool,
    /// Whether it still stands where it was gathered, its lift-off to come.
    pub pad: Pad,
    /// Seconds to there at this speed; before the crossing and after it to its next burn, or its way down.
    pub eta: f32,
    pub leg: Option<Leg>,
    /// The world it is bound for by hand, or waits to burn for by itself.
    pub mark: Option<Mark>,
    /// Whether what is in its tanks is only just enough to land here (nothing told of one that never lands).
    pub last: bool,
    pub dock: Dock,
    /// The propellant for its engines in the space station's tanks, kg; None: there is no station.
    pub station: Option<f32>,
    /// Where it goes with its engines off, over `LOW` alone.
    pub path: Option<Path>,
    /// An airship's bag (ADR 0612, `airship`); None: it is a ship.
    pub bag: Option<crate::airship::Reading>,
    /// How its weight stands over its engines, while it stands on the ground.
    pub trim: Option<crate::trim::Shown>,
    /// What its computer keeps it still beside.
    pub beside: Option<Beside>,
    /// Its station is the yard in orbit it was built in, and whether it never lands (`Craft::orbit`).
    pub yard: bool,
    pub orbit: bool,
    /// Flown by hand (`attitude`): what it holds, and the velocity that goes by, m/s: against the stars over `LOW`, else over the ground.
    pub steer: Option<Hold>,
    pub way: [f32; 3],
    /// The way its cockpit looks, in its own cells.
    pub nose: [f64; 3],
    /// Its engine boost between two worlds, while there is any or its pilot asks for it.
    pub boost: Option<crate::boost::Shown>,
}

/// What match speed keeps a ship still beside: it stands still over the ground, or goes as the station or another ship goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Beside {
    Ground,
    Station,
    Ship,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cell aboard is named by a cell the wire takes, on a small world too, and found again from it.
    #[test]
    fn a_cell_aboard_is_named_and_found_again() {
        let w = crate::world::World::with_grid(256, 32, 1, None, None, 0.0, crate::world::GENERATION);
        for id in [1, 63, 200_000] {
            for c in [IVec3::ZERO, IVec3::new(63, 63, 63), IVec3::new(5, 20, 41)] {
                let b = aboard_cell(&w, id, c);
                assert!(b.face < 6 && b.pos.x < 256 && b.pos.y < 256, "{b:?}");
                assert_eq!(aboard_of(&w, id, b), Some(c));
            }
        }
    }

    fn low(h: f64) -> Around {
        Around { g: DVec3::Z * -9.8, up: DVec3::Z, high: h, ground: h, rho: 1.2, wind: DVec3::ZERO, round: false, rot: DQuat::IDENTITY }
    }

    #[test]
    fn a_goal_is_its_code_and_a_bodys_is_its_number() {
        for g in [Goal::Body(3), Goal::Station, Goal::Via(3), Goal::Host(3), Goal::host(0x1_4003)] {
            assert_eq!(Goal::of(g.code()), g);
        }
        assert_eq!((Goal::Body(3).code(), Goal::Station.body(), Goal::Via(3).body()), (3, None, Some(3)));
    }

    /// Up to a station on the far side of the planet and down again it never goes through the ground, starts and ends where it should, and
    /// is right under the station near it.
    #[test]
    fn the_way_to_the_station_goes_round_the_planet() {
        let (low, high) = (DVec3::new(-11e3, 0.0, 0.0), DVec3::new(30e3, 500.0, 0.0));
        for (from, to, rise) in [(low, high, true), (high, low, false)] {
            let c = Crossing { from: 0, to: 0, off: from, gone: 0.0, all: 80.0 };
            let p = |k: i32| c.round(k as f64, DVec3::ZERO, to, rise);
            assert!(p(0).distance(from) < 1e-3 && p(80).distance(to) < 1e-3, "{} {}", p(0), p(80));
            assert!((0..=80).all(|k| p(k).length() > 10_999.0));
            let near = p(if rise { 66 } else { 14 });
            assert!(near.angle_between(high) < 1e-6 && near.length() < high.length());
        }
    }

    /// 40 t dry with 20 t aboard, an 845 kN engine.
    fn craft() -> Craft {
        Craft { dry: 40e3, thrust: 845e3, flow: 845e3 / 2770.0, tank: 20e3, engines: 1, air: false, area: 25.0, trim: Trim::default(), orbit: false }
    }

    /// Up held it climbs, let go it hovers, burning what its weight needs; down held it comes down and touches slowly.
    #[test]
    fn it_climbs_hovers_and_comes_down_softly() {
        let (c, mut f, mut h) = (craft(), Flight { fuel: 20e3, ..Default::default() }, 0.5);
        let mut fly = |f: &mut Flight, rise: f64, s: f64| {
            for _ in 0..(s * 20.0) as usize {
                f.step(&c, &low(h), Some(Stick { rise, look: DVec3::X, ..Default::default() }), 0.05);
                h += f.v.z * 0.05;
            }
            h
        };
        let up = fly(&mut f, 1.0, 8.0);
        assert!(up > 25.0, "climbed to {up}");
        fly(&mut f, 0.0, 6.0);
        let hung = f.v.length();
        assert!(hung < 0.2, "hovers at {hung} m/s");
        let (was, mass) = (f.fuel, c.dry + f.fuel);
        fly(&mut f, 0.0, 1.0);
        let burnt = was - f.fuel;
        assert!((burnt / (mass * 9.8 / 2770.0) - 1.0).abs() < 0.05, "a hover burns its weight over the exhaust's speed: {burnt} kg/s");
        while fly(&mut f, -1.0, 0.05) > 0.0 {}
        assert!(f.v.z > -2.5, "touches at {} m/s", f.v.z);
    }

    /// Falling fast from space with nothing held, the computer brakes before the ground; dry, it cannot.
    #[test]
    fn the_landing_computer_brakes_in_time() {
        let c = craft();
        let fall = |fuel: f64| {
            let (mut f, mut h) = (Flight { fuel, v: DVec3::Z * -300.0, burn: 0.0 }, 12_000.0);
            while h > 30.0 {
                f.step(&c, &Around { rho: 0.0, ..low(h) }, Some(Stick::default()), 0.05);
                h += f.v.z * 0.05;
                if f.v.z > -1.0 {
                    break;
                }
            }
            (-f.v.z, h)
        };
        let (v, h) = fall(20e3);
        assert!(v < 25.0, "{v} m/s at {h} m");
        assert!(fall(0.0).0 > 300.0);
    }

    /// Landing by itself from any height, on worlds that pull as Terra, Mars, Luna and a rock do, heavy on weak engines or light on strong ones, it touches
    /// softly, and takes no more than `sink` says and not much less.
    #[test]
    fn it_lands_softly_on_what_a_landing_is_reckoned_to_take() {
        let (mut least, mut most) = (f64::MAX, 0.0f64);
        for (g, r, rho) in [(19.6_f64, 8470.0_f64, 1.2_f64), (7.4, 4500.0, 0.02), (3.6, 2290.0, 0.0), (17.7, 8000.0, 65.0), (0.5, 500.0, 0.0)] {
            for lifts in [0.9, 1.01, 1.05, 1.15, 1.5, 2.5, 6.0, 12.0] {
                for up in [150.0, 600.0, 3000.0] {
                    let mass = 48e3;
                    let c = Craft { dry: 24e3, tank: 24e3, thrust: lifts * g * mass, flow: lifts * g * mass / 2770.0, ..craft() };
                    let (mut f, mut h, mut t) = (Flight { fuel: 24e3, ..Default::default() }, up, 0.0);
                    while h > 0.0 && t < 600.0 {
                        let pull = g * (r / (r + h)).powi(2);
                        f.step(&c, &Around { g: DVec3::Z * -pull, high: 0.0, ground: h, rho: rho * crate::world::air_left(h), ..low(h) }, None, 0.05);
                        h += f.v.z * 0.05;
                        t += 0.05;
                    }
                    let of = 2770.0 * (mass / (c.dry + f.fuel)).ln() / sink(&c, mass, (g, r), rho, up);
                    // (one that weighs more than its engines lift comes down softly only from so high that it burns itself light enough)
                    if lifts < 1.0 && f.v.z < -TOUCHES {
                        continue;
                    }
                    assert!(h <= 0.0 && f.v.z > -TOUCHES, "pull {g}, lifts {lifts}, from {up} m: {:.1} m/s at {h:.0} m after {t:.0} s", f.v.z);
                    (least, most) = (least.min(of), most.max(of));
                }
            }
        }
        println!("a landing takes {least:.2} to {most:.2} of what is reckoned");
        assert!(least > 0.85 && most < 1.05, "{least:.2} to {most:.2}");
    }

    /// The sideways speed the helm asks for is what keeps it up, and a little less is not, level, climbing or sinking.
    #[test]
    fn the_helm_asks_for_the_speed_an_orbit_takes() {
        let w = crate::world::World::with_grid(6144, crate::bodies::moon_columns(6144), 1, None, None, 0.0, crate::world::GENERATION);
        let r = w.bodies[0].radius;
        for (high, climb) in [(2000.0, 0.0), (3000.0, 60.0), (3000.0, -60.0), (9000.0, 40.0)] {
            let x = DVec3::X * (r + high);
            let at = |side: f64| Path::of(&w, 0, x, DVec3::X * climb + DVec3::Y * side);
            let p = at(100.0);
            assert!(!p.stays() && p.lacks > 5.0, "{p:?}");
            assert!(at(100.5 + p.lacks as f64).stays() && !at(99.0 + p.lacks as f64).stays(), "{high} {climb}: {p:?}");
        }
        // faster than what holds it, on the way in: it strikes, or goes by over the air, and what it lacks for that is told
        let dives = |side: f64| Path::of(&w, 0, DVec3::X * (r + 5000.0), DVec3::X * -5000.0 + DVec3::Y * side);
        let p = dives(100.0);
        assert!(!p.stays() && p.low < 0.0 && p.lacks > 5.0, "{p:?}");
        assert!(dives(100.5 + p.lacks as f64).stays() && !dives(99.0 + p.lacks as f64).stays(), "{p:?}");
        let gone = Path::of(&w, 0, DVec3::X * (r + 5000.0), DVec3::X * 5000.0);
        assert!(gone.high.is_infinite() && gone.stays());
    }

    /// Coming down fast on a stretched orbit that clears the ground, it is left alone; on a fall that does not, it brakes.
    #[test]
    fn the_landing_computer_leaves_an_orbit_alone() {
        let c = craft();
        let burn = |round: bool| {
            let mut f = Flight { fuel: 20e3, v: DVec3::Z * -300.0 + DVec3::X * 300.0, burn: 0.0 };
            f.step(&c, &Around { rho: 0.0, round, ..low(5000.0) }, Some(Stick::default()), 0.05);
            f.burn
        };
        assert!(burn(false) > 0.5 && burn(true) == 0.0);
    }

    /// Out of the computer's reach a burn adds up to what the rocket equation gives, and nothing held keeps the speed.
    #[test]
    fn in_space_it_follows_the_rocket_equation_and_coasts() {
        let (c, mut f) = (craft(), Flight { fuel: 20e3, ..Default::default() });
        let a = Around { g: DVec3::ZERO, rho: 0.0, ..low(1e5) };
        while f.fuel > 0.0 {
            f.step(&c, &a, Some(Stick { fwd: 1.0, look: DVec3::X, ..Default::default() }), 0.05);
        }
        let ideal = 2770.0 * (60.0f64 / 40.0).ln();
        assert!((f.v.x / ideal - 1.0).abs() < 0.03, "{} against {ideal}", f.v.x);
        let v = f.v;
        f.step(&c, &a, Some(Stick::default()), 0.05);
        assert_eq!(f.v, v);
    }

    /// A crossing leaves straight up from where it began, passes through neither body, slows down at both ends and ends over its goal, wherever
    /// that has gone meanwhile.
    /// The table the developer approved (2026-12-22), a moon as far as its planet, and a short hop between a planet and its moons.
    #[test]
    fn trips_take_what_the_table_says() {
        let min = |e: &str, a: &str, b: &str| crossing(e, a, b, "Terra", false).map(|s| (s + ENDS_S) / 60.0);
        for (engine, table) in [("chemical", [Some(5.0), Some(20.0), None, None]), ("fusion", [Some(2.0), Some(8.0), Some(15.0), Some(30.0)]), ("antimatter", [Some(1.0), Some(3.0), Some(6.0), Some(12.0)])] {
            assert_eq!(["Luna", "Mars", "Jupiter", "Neptune"].map(|b| min(engine, "Terra", b)), table.map(|m| m.map(|m: f64| m.max(95.0 / 60.0))), "{engine}");
        }
        assert_eq!((min("chemical", "Terra", "Phobos"), min("chemical", "Phobos", "Terra"), min("fusion", "Mars", "Triton")), (Some(20.0), Some(20.0), Some(30.0)));
        assert_eq!((min("fusion", "Io", "Europa"), min("fusion", "Pluto", "Charon"), min("chemical", "Mars", "Deimos")), (Some(2.0), Some(2.0), Some(5.0)));
        // Mercury takes no fusion; Jupiter does, but for a huge ship, which burns methane on the way there, and not between her moons
        let huge = |a: &str, b: &str| crossing("chemical", a, b, "Terra", true).map(|s| (s + ENDS_S) / 60.0);
        assert_eq!((min("chemical", "Terra", "Mercury"), min("chemical", "Terra", "Ganymede"), min("chemical", "Io", "Ganymede")), (Some(20.0), None, Some(5.0)));
        assert_eq!((huge("Terra", "Ganymede"), huge("Jupiter", "Mars"), huge("Terra", "Mars"), huge("Terra", "Saturn")), (Some(40.0), Some(40.0), Some(20.0), None));
        let burns = |a: &str, b: &str| far("chemical", a, b).map(|f| f.item.as_str());
        assert_eq!((burns("Mars", "Callisto"), burns("Jupiter", "Terra"), burns("Callisto", "Io"), burns("Terra", "Mars")), (Some("methane tank"), Some("methane tank"), None, None));
        assert!(far("fusion", "Terra", "Jupiter").is_none());
        // every world is in reach of a fusion ship, the farther from the sun beyond Mars the longer
        let mut far: Vec<(f64, f64)> = Vec::new();
        for b in crate::bodies::BODIES.iter().skip(1) {
            let m = min("fusion", "Terra", &b.name).unwrap_or_else(|| panic!("{} is out of reach", b.name));
            if let (Some(sun), Some(size), None) = (b.sun, b.size, b.parent) {
                far.push((sun / size, m));
            }
        }
        far.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(far.windows(2).filter(|w| w[0].0 > 23_500.0).all(|w| w[0].1 < w[1].1), "{far:?}");
    }

    #[test]
    fn a_crossing_leaves_upward_and_ends_over_its_goal() {
        // (setting out from the far side of the first body: the goal is behind it)
        let c = Crossing { from: 0, to: 1, off: DVec3::NEG_X * 10_800.0, gone: 0.0, all: 180.0 };
        let goal = |t: f64| DVec3::new(470e3, t * 36.0, 0.0);
        let at = |t: f64| c.at(t, DVec3::ZERO, goal(t), 2100.0);
        assert!(at(0.0).distance(c.off) < 1e-6);
        let mut t = 0.0;
        while t < 180.0 {
            assert!(at(t).length() > 7822.0 && at(t).distance(goal(t)) > 2100.0, "through a body at {t} s");
            t += 0.05;
        }
        assert!((at(180.0).distance(goal(180.0)) - 2100.0 - CLEAR).abs() < 1.0);
        assert!(at(0.05).distance(at(0.0)) < 1.0 && at(180.0).distance(at(179.95)) < 3.0, "slow at both ends");
        assert_eq!((c.burnt(0.0), c.burnt(90.0), c.burnt(180.0)), (0.0, 0.5, 1.0));
    }

    /// From any world to any other, at several times and from every side of the first, a ship passes through none.
    #[test]
    fn a_crossing_passes_through_no_world() {
        let n = crate::bodies::NEW_TERRA;
        let mut w = World::with_grid(n, crate::bodies::moon_columns(n), 3, None, None, 0.0, crate::world::GENERATION);
        let mut bent = 0;
        for time in [0.0, 5000.0, 77_000.0] {
            w.time = time;
            let at: Vec<(DVec3, f64)> = (0..w.bodies.len()).map(|b| (w.pose(b, w.time).centre, w.bodies[b].radius)).collect();
            for (from, to) in (0..at.len()).flat_map(|a| (0..at.len()).map(move |b| (a, b))).filter(|(a, b)| a != b) {
                for off in [DVec3::X, DVec3::NEG_Y] {
                    let c = Crossing { from: from as u16, to: to as u16, off: off * (at[from].1 + CLEAR), gone: 0.0, all: 600.0 };
                    let plain = |s: f64| c.at(s, at[from].0, at[to].0, at[to].1);
                    let ways: Vec<DVec3> = (0..=600).map(|k| c.way(&w, k as f64, 0.0, None)).collect();
                    assert!(ways[0].distance(plain(0.0)) < 1e-3 && ways[600].distance(plain(600.0)) < 1e-3, "{from} to {to} begins and ends where it did");
                    for (k, p) in ways.iter().enumerate() {
                        let hit = |p: DVec3| (0..at.len()).find(|b| p.distance(at[*b].0) < at[*b].1 + crate::world::AMP);
                        bent += hit(plain(k as f64)).is_some() as usize;
                        assert!(hit(*p).is_none(), "{from} to {to} at {time}, {} s: through {:?}", k, hit(*p).map(|b| &w.bodies[b].name));
                    }
                }
            }
        }
        assert!(bent > 0, "some of them would have");
    }

    /// Legs under the hull and a ladder down its side fold away and come down as they were; a ladder that stands on a floor, a single leg, and
    /// one with nothing over it stay (bugs/2026-12-23_20-13-20).
    #[test]
    fn legs_and_hanging_ladders_are_drawn_up_and_let_down() {
        let dims = IVec3::new(5, 2, 6);
        let id = |n: &str| BLOCKS.id(n);
        let cells: Vec<u16> = (0..60).map(|k| IVec3::new(k % 5, k / 5 % 2, k / 10)).map(|c| match (c.x, c.y, c.z) {
            (0, 0, 0) => id("landing foot"),
            (0, 0, 1 | 2) => id("landing leg"),
            (1, 0, 1..=4) => id("iron ladder 2"),
            (2, 0, 2) => id("landing foot"),
            (3, 0, 0 | 1) => id("landing leg"),
            (3, 1, 4) => id("ladder"),
            (3, 1, 5) => id("ladder"),
            (0 | 2, 0, 3) | (_, 1, 3) => id("ship hull"),
            _ => AIR,
        }).collect();
        let mut all = crate::rigid::Bodies::default();
        let k = all.spawn(dims, cells.clone(), DVec3::ZERO, DQuat::IDENTITY, false);
        let mut b = all.get(k).unwrap().clone();
        let up = draw_gear(&b, true);
        b.set_cells(up.iter().copied());
        let at = |x: i32, z: i32| BLOCKS.get(b.cell(IVec3::new(x, 0, z))).unwrap().name.clone();
        assert_eq!([at(0, 0), at(0, 1), at(0, 2)], ["stowed landing foot", "stowed landing leg", "folded landing leg"]);
        assert_eq!([at(1, 1), at(1, 3), at(1, 4)], ["stowed iron ladder 2", "stowed iron ladder 2", "folded iron ladder 2"]);
        assert_eq!(up.len(), 7, "{up:?}");
        assert!(!b.solid(IVec3::ZERO) && Craft::of(&b.cells).dry == Craft::of(&cells).dry);
        assert!(draw_gear(&b, true).is_empty());
        b.set_cells(draw_gear(&b, false));
        assert_eq!(b.cells, cells);
    }
}
