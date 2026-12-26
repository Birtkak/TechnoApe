//! Electricity (research features 7 and 8, the smallest true network): machines of `data/power.toml` that touch
//! face to face (copper cable between them) are one network. Each second its panels make the sunlight on them, its
//! dynamos what their shafts turn out of them (ADR 0402), its
//! lamps take what they need first, what is left charges its stores, and when the panels give too little the stores
//! give it back; what no store can take is not made (a panel with nowhere to send it idles). Each network is a graph of
//! its cable runs (`Graph`, ADR 0438): a flow a run at one voltage, and copper's loss a demand beside the machines'.
//! Energy is conserved: made + drawn = used + lost + charged + spilled. Two voltages ([draft], the transformer and the power poles):
//! a pole line's 11 kV, joined to the 240 V cables only through a transformer, its loss its copper's referred to 240 V.
//! shortcut: no overloads, no network across a face seam of the grid; both when wires are a game of their own
//! (progression.md "Power, quite real").
use crate::same::Same;
use crate::blocks::{Registry, BLOCKS};
use crate::world::{Block, World};
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;

/// What a machine does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Cells of `area` m2 and `efficiency`; `tracks`: turned to face the sun.
    Panel { area: f64, efficiency: f64, tracks: bool },
    /// Makes `watts` while its shaft turns it at its full rate, less in proportion below it (ADR 0402).
    Dynamo { watts: f64 },
    /// Holds up to `capacity` J, taking or giving `rate` W at most.
    Store { capacity: f64, rate: f64 },
    /// Draws `watts` (a machine with works, a furnace row: while it has work); `lit`: the blocks it is while it has power,
    /// from dimmest to full (ADR 0442; none for a furnace row).
    Use { watts: f64, lit: &'static [u16] },
    /// A cable: `ohm` a metre (copper's resistivity over its area, a high line's referred to 240 V) and the most it `carries`, W
    /// (ADR 0438); its `tier` ([draft]). `body`: a wall of a large machine, one piece with all it touches like any machine: a body of
    /// sixty cells would else close more rings than are solved (`RINGS`), and cables side by side near it no longer share their load.
    Wire { ohm: f64, carries: f64, tier: Tier, body: bool },
}

/// A wire's voltage ([draft], the transformer and the power poles): the cables' 240 V, a pole line's `HIGH_VOLTS`, or a transformer's
/// both. A high cell joins by touch only another high one or a transformer (`joins`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tier {
    Low,
    High,
    Steps,
}

/// A pole line's voltage ([draft]): 11 kV, a distribution line's. The same power at it is 240 / 11000 the current, so its copper loses
/// (240 / 11000)^2 of what it would at 240 V: the line's resistance is kept referred to 240 V, as a transformer's books do.
pub const HIGH_VOLTS: f64 = 11000.0;
/// How high over its cell's centre a pole's line hangs, m (its model's crossarm; [draft]).
pub const LINE_UP: f64 = 4.4;

/// Whether machines of kinds `a` and `b` touching face to face are joined ([draft]): any two, but a high wire and a low one (any other
/// machine is low) only through a transformer.
pub fn joins(a: Kind, b: Kind) -> bool {
    let tier = |k: Kind| match k {
        Kind::Wire { tier, .. } => tier,
        _ => Tier::Low,
    };
    !matches!((tier(a), tier(b)), (Tier::Low, Tier::High) | (Tier::High, Tier::Low))
}

/// The item a pole line is strung with ([draft], the developer, 2026-12-18): used on one pole and then on another within reach, one
/// coil a span; used again on a strung pair (or the pick on a pole) it takes the line down and gives the coil back.
pub const COIL: &str = "line coil";

/// Whether block `m` is a power pole ([draft]): a high wire with a reach.
pub fn is_pole(m: u16) -> bool {
    MACHINES.of(m).is_some_and(|r| r.reach.is_some())
}

/// Whether poles of reaches `ra` and `rb`, `d` m apart (between their cells' centres), may be strung ([draft]): any two cells apart, out
/// to the shorter reach.
pub fn spannable(d: f64, ra: f64, rb: f64) -> bool {
    d > 0.5 && d <= ra.min(rb)
}

/// Each cell's spans ([draft]), by index into the cells: the other pole and the metres.
fn spans_by(n: usize, spans: &[(usize, usize, f64)]) -> Vec<Vec<(usize, f64)>> {
    let mut by = vec![Vec::new(); n];
    for &(a, b, m) in spans.iter().filter(|s| s.2 > 0.0) {
        by[a].push((b, m));
        by[b].push((a, m));
    }
    by
}

/// The one voltage of every network (ADR 0438, research E3's taste default), never shown: a run's current is its watts over it.
pub const VOLTS: f64 = 240.0;
/// Copper's resistivity, ohm m: the crucible's (cast from nuggets or smelted ore, with a percent or so of iron, arsenic and
/// sulfur in it: about 80 % of pure copper's conductance) and refined copper's, plated out of an acid bath (step 6 of the
/// Electric age, [draft]): the 1.72e-8 of the annealed copper standard (IACS).
pub const CRUDE: f64 = 1.72e-8 / 0.8;
pub const REFINED: f64 = 1.72e-8;
/// What a wet metre of bare copper leaks to ground, ohm ([draft], Electric step 2): in rain, through the wet surface it lies on,
/// about a kilohm a metre; touching standing water, a metre of it in the water's 50 ohm m or so, about 60 ohm (a rod's
/// resistance to earth, rho / (2 pi L) ln(4 L / d)). At the one voltage, the watts each takes.
/// shortcut: sea water (about 0.2 ohm m, a dead short) leaks as fresh water does; until salt matters to a wire.
pub const LEAK_OHM: f64 = 1000.0;
pub const SHORT_OHM: f64 = 60.0;
pub const LEAK_W: f64 = VOLTS * VOLTS / LEAK_OHM;
pub const SHORT_W: f64 = VOLTS * VOLTS / SHORT_OHM;

/// A network's power as a screen shows it ([draft], `ToClient::Screen`): made and drawn now (the machines' use and the cables'
/// loss), W; its stores' energy and room, J, and what goes into them now, W (out of them, less than 0); the biggest users and
/// sources by machine name (how many, W), at most `TOP` each; and the made and drawn of the last `HISTORY` samples, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub made: f32,
    pub drawn: f32,
    pub stored: f32,
    pub capacity: f32,
    pub charging: f32,
    pub users: Vec<(String, u16, f32)>,
    pub sources: Vec<(String, u16, f32)>,
    pub history: Vec<(f32, f32)>,
    /// The instruments on the network ([draft]: weather stations, air liquefiers), each a panel, at most `PANELS`; with `own`, the one
    /// machine used, shown alone (a station's, a well's or a liquefier's own panel: the network's numbers are none).
    pub panels: Vec<crate::instruments::Panel>,
    pub own: bool,
}

/// How many users and sources a reading names, how many samples its history keeps, and the seconds between two.
pub const TOP: usize = 5;
pub const HISTORY: usize = 120;
pub const SAMPLE_S: u64 = 5;
pub const PANELS: usize = 4;

impl Reading {
    /// Whether a reading off the wire is one a server makes: every number finite, the lists within their bounds.
    pub fn fits(&self) -> bool {
        let fin = |x: &f32| x.is_finite();
        let list = |v: &Vec<(String, u16, f32)>| v.len() <= TOP && v.iter().all(|(n, _, w)| n.len() <= 64 && fin(w));
        [self.made, self.drawn, self.stored, self.capacity, self.charging].iter().all(fin) && list(&self.users) && list(&self.sources) && self.history.len() <= HISTORY && self.history.iter().all(|(a, b)| fin(a) && fin(b)) && self.panels.len() <= PANELS && self.panels.iter().all(|p| p.fits())
    }
}

/// The `TOP` biggest of `each` (a machine's block name and its W), summed by name: (name, how many, W), the biggest first, none of 0 W.
pub fn top(each: &[(String, f64)]) -> Vec<(String, u16, f32)> {
    let mut by: Vec<(String, u16, f64)> = Vec::new();
    for (n, w) in each {
        match by.iter_mut().find(|b| &b.0 == n) {
            Some(b) => (b.1, b.2) = (b.1.saturating_add(1), b.2 + w),
            None => by.push((n.clone(), 1, *w)),
        }
    }
    by.retain(|b| b.2 > 0.0);
    by.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
    by.into_iter().take(TOP).map(|(n, k, w)| (n, k, w as f32)).collect()
}

/// What a `use` does with its power beside drawing it ([draft]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Does {
    /// Warms the air beside it by what it draws (the electric heater).
    Heat,
    /// Pushes the air behind it out of its front (the vent fan).
    Vent,
    /// Fills the battery packs and suits in its slots (the charging bench, [draft]); it draws only while one is short of full.
    Charge,
    /// Turns its own belt (the conveyor and the sorter, `belt`, ADR 0559): it runs, and draws, always.
    Carry,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub block: u16,
    pub kind: Kind,
    /// A wire that trips ([draft], the circuit breaker): past these W through it at a step it becomes this block (no machine).
    pub trips: Option<(f64, u16)>,
    /// What a `use` does ([draft]).
    pub does: Option<Does>,
    /// A wire of bare copper, no coat ([draft], Electric step 2): wet, it leaks to ground (`LEAK_W`, `SHORT_W`).
    pub bare: bool,
    /// A pole's reach, m ([draft]): how far a line may be strung from it (`spannable`).
    pub reach: Option<f64>,
    /// A dynamo that gives its watts always, turned by nothing ([draft], the radioisotope generator).
    pub steady: bool,
    /// A panel that loses nothing by its own heat (the solar dish, [draft]); silicon does (`heat_share`).
    pub heatproof: bool,
}

/// What a silicon panel still gives of its rated power, 0 to 1, with `sun` W/m2 on its face ([draft]): it takes in some 0.8 of the light and
/// glows it away from both sides, and loses 0.45 % a degree. Rated at the 60 C one in Terra's orbit runs at, so nothing changes there or
/// farther out; near the sun it cooks (some 240 C and a fifth left at Mercury).
pub fn heat_share(sun: f64) -> f64 {
    let t = (sun.max(0.0) * 0.8 / (2.0 * 0.9 * crate::world::SIGMA)).powf_same(0.25) - 273.15;
    (1.0 - 0.0045 * (t - 60.0).max(0.0)).clamp(0.0, 1.0)
}

impl Machine {
    /// A panel's power, W, under sunlight of `flux` W/m2 at `cos` from its face (`sunlight`), `seen` or in shadow:
    /// the flux times its area and efficiency, times the cosine unless it tracks, less what its heat costs (`heat_share`); 0 in shadow or for any other kind.
    pub fn watts(&self, flux: f64, cos: f64, seen: bool) -> f64 {
        match self.kind {
            Kind::Panel { area, efficiency, tracks } if seen => {
                let on = flux * if tracks { 1.0 } else { cos.max(0.0) };
                on * area * efficiency * if self.heatproof { 1.0 } else { heat_share(on) }
            }
            _ => 0.0,
        }
    }
}

pub struct Machines {
    pub rows: Vec<Machine>,
    by: crate::blocks::Rows,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    block: String,
    kind: String,
    area: Option<f64>,
    efficiency: Option<f64>,
    #[serde(default)]
    tracks: bool,
    capacity: Option<f64>,
    rate: Option<f64>,
    watts: Option<f64>,
    lit: Option<Vec<String>>,
    copper: Option<f64>,
    carries: Option<f64>,
    trips: Option<f64>,
    tripped: Option<String>,
    does: Option<String>,
    #[serde(default)]
    bare: bool,
    #[serde(default)]
    refined: bool,
    #[serde(default)]
    high: bool,
    #[serde(default)]
    steps: bool,
    #[serde(default)]
    body: bool,
    reach: Option<f64>,
    #[serde(default)]
    heatproof: bool,
    #[serde(default)]
    steady: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    machine: Vec<Row>,
}

impl Machines {
    /// The rows of `text` against the blocks of `reg`: every block known and a machine once (its `lit` block too),
    /// each kind with its own numbers and no other's, every number finite and over 0 (an efficiency at most 1).
    pub fn parse(text: &str, reg: &Registry) -> Result<Machines, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let block = |who: &str, n: &str| reg.placeable().find(|d| d.name == n).map(|d| d.id).ok_or(format!("{who}: no block '{n}'"));
        let mut rows: Vec<Machine> = Vec::new();
        for r in f.machine {
            let who = format!("machine '{}'", r.block);
            let pos = |v: Option<f64>, what: &str| match v {
                Some(x) if x.is_finite() && x > 0.0 => Ok(x),
                _ => Err(format!("{who}: {what} is a number over 0")),
            };
            let none = |v: &[bool]| v.iter().all(|x| !x);
            let (area, eff, cap, rate, watts) = (r.area.is_some(), r.efficiency.is_some(), r.capacity.is_some(), r.rate.is_some(), r.watts.is_some());
            let wired = r.copper.is_some() || r.carries.is_some();
            let kind = match r.kind.as_str() {
                "panel" if none(&[cap, rate, watts, r.lit.is_some(), wired]) => {
                    let efficiency = pos(r.efficiency, "efficiency")?;
                    if efficiency > 1.0 {
                        return Err(format!("{who}: an efficiency is at most 1"));
                    }
                    Kind::Panel { area: pos(r.area, "area")?, efficiency, tracks: r.tracks }
                }
                "dynamo" if none(&[area, eff, r.tracks, cap, rate, r.lit.is_some(), wired]) => Kind::Dynamo { watts: pos(r.watts, "watts")? },
                "store" if none(&[area, eff, r.tracks, watts, r.lit.is_some(), wired]) => Kind::Store { capacity: pos(r.capacity, "capacity")?, rate: pos(r.rate, "rate")? },
                "use" if none(&[area, eff, r.tracks, cap, rate, wired]) => {
                    let lit = r.lit.as_deref().unwrap_or_default().iter().map(|n| block(&who, n)).collect::<Result<Vec<u16>, String>>()?;
                    if r.lit.is_some() && lit.is_empty() {
                        return Err(format!("{who}: lit names at least one block"));
                    }
                    // (a few rows, read once: kept for the program's life so a kind stays Copy)
                    Kind::Use { watts: pos(r.watts, "watts")?, lit: Box::leak(lit.into_boxed_slice()) }
                }
                "wire" if none(&[area, eff, r.tracks, cap, rate, watts, r.lit.is_some()]) => {
                    // (a high line's resistance referred to 240 V: the same power is VOLTS / HIGH_VOLTS the current)
                    let (tier, by) = match (r.high, r.steps) {
                        (false, false) => (Tier::Low, 1.0),
                        (true, false) => (Tier::High, (VOLTS / HIGH_VOLTS).powi_same(2)),
                        (false, true) => (Tier::Steps, 1.0),
                        (true, true) => return Err(format!("{who}: high or steps, not both")),
                    };
                    Kind::Wire { ohm: if r.refined { REFINED } else { CRUDE } / (pos(r.copper, "copper")? * 1e-6) * by, carries: pos(r.carries, "carries")?, tier, body: r.body }
                }
                "panel" | "dynamo" | "store" | "use" | "wire" => return Err(format!("{who}: a number another kind of machine has")),
                k => return Err(format!("{who}: no kind '{k}' (panel, dynamo, store, use, wire)")),
            };
            // a wire's trip ([draft]): its W and the block it trips into, both or neither; a use's deed
            let trips = match (&r.trips, &r.tripped, kind) {
                (None, None, _) => None,
                (Some(_), Some(t), Kind::Wire { .. }) => Some((pos(r.trips, "trips")?, block(&who, t)?)),
                _ => return Err(format!("{who}: trips and tripped go together, on a wire")),
            };
            let does = match (r.does.as_deref(), kind) {
                (None, _) => None,
                (Some("heat"), Kind::Use { .. }) => Some(Does::Heat),
                (Some("vent"), Kind::Use { .. }) => Some(Does::Vent),
                (Some("charge"), Kind::Use { .. }) => Some(Does::Charge),
                (Some("carry"), Kind::Use { .. }) => Some(Does::Carry),
                (Some(d), _) => return Err(format!("{who}: does '{d}' is heat, vent, charge or carry, on a use")),
            };
            if (r.bare || r.refined) && !matches!(kind, Kind::Wire { .. }) {
                return Err(format!("{who}: bare and refined go on a wire"));
            }
            if r.body && !matches!(kind, Kind::Wire { tier: Tier::Low, .. }) {
                return Err(format!("{who}: a body is a wire of 240 V"));
            }
            if (r.high || r.steps) && !matches!(kind, Kind::Wire { .. }) || r.high != r.reach.is_some() {
                return Err(format!("{who}: high and steps go on a wire, and a reach with high"));
            }
            if r.steady && !matches!(kind, Kind::Dynamo { .. }) {
                return Err(format!("{who}: steady goes on a dynamo"));
            }
            let reach = r.reach.map(|x| pos(Some(x), "reach")).transpose()?;
            if r.heatproof && !matches!(kind, Kind::Panel { .. }) {
                return Err(format!("{who}: heatproof goes on a panel"));
            }
            let m = Machine { block: block(&who, &r.block)?, kind, trips, does, bare: r.bare, reach, steady: r.steady, heatproof: r.heatproof };
            let mine: Vec<u16> = m.blocks().collect();
            if rows.iter().any(|o| o.blocks().any(|b| mine.contains(&b))) || (1..mine.len()).any(|i| mine[..i].contains(&mine[i])) {
                return Err(format!("{who}: a block that is a machine twice"));
            }
            rows.push(m);
        }
        let by = crate::blocks::Rows::new(rows.iter().enumerate().flat_map(|(k, m)| m.blocks().map(move |b| (b, k))));
        Ok(Machines { rows, by })
    }

    /// The machine block `id` is (its own or one of its lit blocks).
    pub fn of(&self, id: u16) -> Option<&Machine> {
        // (a turned twin is its row's machine, as in `shaft::Parts::of`: the electric motor turned)
        let id = BLOCKS.get(id).map_or(id, |d| d.upright());
        self.by.get(id).map(|k| &self.rows[k])
    }
}

impl Machine {
    /// Its block and its lit blocks.
    pub fn blocks(&self) -> impl Iterator<Item = u16> {
        let lit: &'static [u16] = match self.kind {
            Kind::Use { lit, .. } => lit,
            _ => &[],
        };
        std::iter::once(self.block).chain(lit.iter().copied())
    }
}

pub static MACHINES: LazyLock<Machines> = LazyLock::new(|| Machines::parse(include_str!("../../../data/power.toml"), &BLOCKS).unwrap_or_else(|e| panic!("data/power.toml: {e}")));

/// The sunlight on the top face of block b now: its flux, W/m2 (`world::S0` at the home's distance from the sun, by
/// the inverse square to b's body), the cosine of the sun from b's up, and whether the sun is seen from the face: no
/// water over it, no solid or opaque block along the ray within 48 m, then no ground over it (the body's height) out to 2 km.
pub fn sunlight(w: &World, b: Block) -> (f64, f64, bool) {
    sunlight_at(w, b, w.time)
}

/// `sunlight` at world time t (a time warp's step looks at the sun through it: the server's `power`).
pub fn sunlight_at(w: &World, b: Block, t: f64) -> (f64, f64, bool) {
    let (s, flux) = sun_at(w, b.body as usize, t);
    let up = up_of(w, b);
    (flux, s.dot(up), sees(w, b, s))
}

/// The sun from body bi at world time t, in the body's frame: its direction and its flux, W/m2. One for every panel
/// on the body (a time warp's sub-steps work it out once each).
pub fn sun_at(w: &World, bi: usize, t: f64) -> (DVec3, f64) {
    let (pose, sun) = (w.pose(bi, t), w.sky.sun(t));
    let to = pose.rot.inverse() * (sun - pose.centre);
    // (less what its clouds and a dust storm over it take)
    let flux = crate::world::S0 * ((w.pose(0, t).centre - sun).length() / to.length()).powi_same(2) * through(w, bi, t);
    (to.normalize(), flux)
}

/// The share of the sun's light that comes through the air of body `bi` to its ground at time `t`: its clouds (`bodies::Row::sunlight`) and dust storms.
pub fn through(w: &World, bi: usize, t: f64) -> f64 {
    w.rows.get(bi).map_or(1.0, |r| r.sunlight) * crate::duststorm::light(w, bi, t)
}

/// What a panel at `b` that gets too little sun is waiting for: by night the sunrise, in how long.
pub fn no_sun(w: &World, b: Block) -> String {
    night(w, b).map_or_else(|| "Needs more sun".into(), |s| format!("Night: sun in {}", crate::notice::wait(s)))
}

/// Seconds until the sun rises over level ground at `b`; None by day, and where the next day of that world brings none.
pub fn night(w: &World, b: Block) -> Option<f64> {
    let (bi, up, t) = (b.body as usize, up_of(w, b), w.time);
    let high = |s: f64| sun_at(w, bi, t + s).0.dot(up);
    if high(0.0) > 0.0 {
        return None;
    }
    // (its day by how fast its sun's hour runs; a tumbling moon's hour runs unevenly, and its night may last some turns)
    let body = &w.bodies[bi];
    let rate = ((w.local_hour(bi, t + 60.0, up) - w.local_hour(bi, t, up) + 12.0).rem_euclid(24.0) - 12.0) / 60.0;
    let (step, looks) = match body.tumble {
        Some([_, round]) => (body.day.abs().min(round) / 96.0, 96 * 8),
        None => ((rate.abs() > 1e-9).then(|| 24.0 / rate.abs() / 48.0)?, 48),
    };
    let k = (1..=looks).find(|k| high(step * *k as f64) > 0.0)?;
    let (mut lo, mut hi) = (step * (k - 1) as f64, step * k as f64);
    while hi - lo > 1.0 {
        let mid = 0.5 * (lo + hi);
        if high(mid) > 0.0 { hi = mid } else { lo = mid }
    }
    Some(hi)
}

/// Block b's up, in its body's frame.
pub fn up_of(w: &World, b: Block) -> DVec3 {
    (w.block_centre(b) - w.bodies[b.body as usize].centre).normalize()
}

/// Whether the sun in direction s is seen from block b's top face (`sunlight`'s rule): the ray march, the costly part.
pub fn sees(w: &World, b: Block, s: DVec3) -> bool {
    let body = &w.bodies[b.body as usize];
    let p = w.block_centre(b);
    let up = (p - body.centre).normalize();
    let top = p + up * 0.51;
    // (bug hunt S16) what a block lets through: no row says, so a solid one takes the sun (glass, leaves), and water
    // over the panel does. shortcut: only the cell over the panel is asked for fluid.
    if w.fluid_at(top).is_some() {
        return false;
    }
    let mut d = 0.25;
    while d < 48.0 {
        let c = w.block_at(top + s * d);
        let m = w.block(c);
        if c != b && (BLOCKS.opaque(m) || BLOCKS.solid(m)) {
            return false;
        }
        d += 0.25;
    }
    while d < 2000.0 {
        let x = top + s * d - body.centre;
        if body.height(x.normalize()) > x.length() {
            return false;
        }
        d *= 1.1;
    }
    true
}

/// A store's charge: J held, of `capacity`, at most `rate` W in or out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Store {
    pub energy: f64,
    pub capacity: f64,
    pub rate: f64,
}

/// One step's energy, J: made by the panels and drawn from the stores, used by the machines, lost in the cables,
/// charged into the stores and spilled (made with nowhere to go). made + drawn = used + lost + charged + spilled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ledger {
    pub made: f64,
    pub drawn: f64,
    pub used: f64,
    pub lost: f64,
    pub charged: f64,
    pub spilled: f64,
}

/// Up to `joules` into the stores over `dt` s, each at most its rate and room, in turn: what went in.
fn charge(stores: &mut [Store], joules: f64, dt: f64) -> f64 {
    let mut left = joules;
    for s in stores {
        let take = left.min(s.rate * dt).min(s.capacity - s.energy).max(0.0);
        s.energy += take;
        left -= take;
    }
    joules - left
}

/// The charge API (a suit's battery, a charger): up to `joules` taken from the stores over `dt` s, each at most its
/// rate and what it holds, in turn: what was given.
pub fn draw(stores: &mut [Store], joules: f64, dt: f64) -> f64 {
    let mut left = joules.max(0.0);
    for s in stores {
        let take = left.min(s.rate * dt).min(s.energy).max(0.0);
        s.energy -= take;
        left -= take;
    }
    joules.max(0.0) - left
}

/// One network's step of `dt` s: panels make `made_w`, machines want `want_w`, cables lose `lost_w` (ADR 0438).
/// Machines and cables first, the rest into stores; short, all share alike. Returns the share served (1 with no want)
/// and the ledger.
pub fn step(made_w: f64, want_w: f64, lost_w: f64, stores: &mut [Store], dt: f64) -> (f64, Ledger) {
    let (made, want, lost) = (made_w * dt, want_w * dt, lost_w * dt);
    if made >= want + lost {
        let charged = charge(stores, made - want - lost, dt);
        return (1.0, Ledger { made, drawn: 0.0, used: want, lost, charged, spilled: made - want - lost - charged });
    }
    let drawn = draw(stores, want + lost - made, dt);
    let share = ((made + drawn) / (want + lost)).min(1.0);
    // (the cables' part is what is left of the machines', so the ledger holds exactly)
    let used = (share * want).min(made + drawn);
    (share, Ledger { made, drawn, used, lost: made + drawn - used, charged: 0.0, spilled: 0.0 })
}

/// The networks of `cells` (the cells of machines): groups that touch face to face, on one body's face, as indices
/// into `cells`, each sorted, in the order of their first cell.
pub fn networks(cells: &[Block]) -> Vec<Vec<usize>> {
    networks_of(cells, &[], &[])
}

/// `networks`, a high wire and a low cell touching apart ([draft], `joins`; `kinds` as long as `cells`, or empty for all low) and the
/// pole line's `spans` (`spans`, by index into `cells`) joining.
pub fn networks_of(cells: &[Block], kinds: &[Kind], spans: &[(usize, usize, f64)]) -> Vec<Vec<usize>> {
    let near = touching(cells, kinds, spans);
    let by = spans_by(cells.len(), spans);
    let mut seen = vec![false; cells.len()];
    let mut out = Vec::new();
    for k in 0..cells.len() {
        if seen[k] {
            continue;
        }
        seen[k] = true;
        let (mut net, mut todo) = (vec![k], vec![k]);
        while let Some(i) = todo.pop() {
            for j in near[i].iter().copied().chain(by[i].iter().map(|s| s.0)) {
                if !seen[j] {
                    seen[j] = true;
                    net.push(j);
                    todo.push(j);
                }
            }
        }
        net.sort_unstable();
        out.push(net);
    }
    out
}

/// Each cell's neighbours face to face that it `joins`, in the order of the six sides (`kinds` empty: all of them).
/// Two of `spans` with no metres between them touch though they lie apart: a belt tunnel's ends.
fn touching(cells: &[Block], kinds: &[Kind], spans: &[(usize, usize, f64)]) -> Vec<Vec<usize>> {
    let at: HashMap<Block, usize> = cells.iter().enumerate().map(|(k, &b)| (b, k)).collect();
    let sides = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
    let ok = |i: usize, j: usize| kinds.is_empty() || joins(kinds[i], kinds[j]);
    let mut near: Vec<Vec<usize>> = cells.iter().enumerate().map(|(i, c)| sides.iter().filter_map(|d| at.get(&Block { pos: c.pos + *d, ..*c }).copied()).filter(|&j| ok(i, j)).collect()).collect();
    for &(a, b, _) in spans.iter().filter(|s| s.2 == 0.0) {
        // (one beside the other touches already)
        if !near[a].contains(&b) {
            near[a].push(b);
            near[b].push(a);
        }
    }
    near
}

/// The most rings a network solves (`Graph`), in their fixed order; a ring's cable past them carries nothing.
/// shortcut: the setup after an edit grows with the rings cubed (prototypes/wire-rings: 10 rings 0.3 ms, 100 rings
/// 3 ms, 1000 rings 0.2 s), so a mesh of cable solves only its first 64; a sparse or incremental factor when players
/// build bigger meshes.
pub const RINGS: usize = 64;

/// Where a cell of a network lies in its graph: in a node, in the run that is an edge, or in no edge (a run from a
/// node back to itself, or a loop of cable with no node on it: they carry nothing).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    Node(usize),
    Run(usize),
    Idle,
}

/// A cable run between two nodes: its resistance, ohm, the least of its cells' limits, W, and its cells (indices
/// into the network's cells, from `a` to `b`).
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
    pub ohm: f64,
    pub carries: f64,
    pub cells: Vec<usize>,
    /// Its weak cell (ADR 0440, an index as `cells`'): the first cable cell, in the order end a, its run, end b, whose limit
    /// is the edge's; where it heats and melts. None only for an edge with no cable cell, which never has a limit.
    pub weak: Option<usize>,
}

impl Edge {
    /// Power lost carrying `flow` W: current squared times resistance, the current capped at the limit (a fixed voltage
    /// would book more than the supply; overheating is a later rule).
    pub fn loss(&self, flow: f64) -> f64 {
        (flow.abs().min(self.carries) / VOLTS).powi_same(2) * self.ohm
    }
}

/// One network's cables as a graph (ADR 0438), kept between edits: nodes (machines touching are one; dead ends and
/// junctions are nodes), edges (cable runs), a spanning tree, and the rings others close, factored once
/// (`prototypes/wire-rings`): a solve is two tree passes and a triangular solve.
#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    /// Each cell's place.
    pub at: Vec<At>,
    pub nodes: usize,
    pub edges: Vec<Edge>,
    /// The nodes, each after its parent; each node's tree edge up and its parent (a root: None, itself).
    order: Vec<usize>,
    up: Vec<Option<usize>>,
    parent: Vec<usize>,
    /// The edges whose rings are solved, and the factor L of their matrix, row by row.
    pub rings: Vec<usize>,
    l: Vec<f64>,
}

impl Graph {
    /// The graph of one network's `cells` (sorted, as `networks` gives) and machine kinds. A cable with exactly two
    /// neighbours is in a run, one edge, 1 m a cell; a node cable gives half its metre to each edge (a machine none).
    /// Two node cells side by side are an edge of their halves. Fixed order.
    pub fn new(cells: &[Block], kinds: &[Kind]) -> Graph {
        Graph::tapped(cells, kinds, &[], &[])
    }

    /// `new`, each cable cell with `taps` true a node of its own ([draft]: a wet bare cell, where its leak is drawn); `taps`
    /// as long as `cells`, or empty for none. Each of `spans` ([draft], the pole line: two cells and the metres between) an edge of
    /// its metres of the two poles' line, each pole a node; a high cell and a low one touching are apart (`joins`).
    pub fn tapped(cells: &[Block], kinds: &[Kind], taps: &[bool], spans: &[(usize, usize, f64)]) -> Graph {
        let n = cells.len();
        let near = touching(cells, kinds, spans);
        let wire = |i: usize| match kinds[i] {
            Kind::Wire { ohm, carries, body: false, .. } => Some((ohm, carries)),
            _ => None,
        };
        let by = spans_by(n, spans);
        let spanned = |i: usize| !by[i].is_empty();
        let run = |i: usize| wire(i).is_some() && near[i].len() == 2 && !taps.get(i).copied().unwrap_or(false) && !spanned(i);
        // the nodes: touching machines one, each cable cell that is not in a run its own
        let mut node = vec![usize::MAX; n];
        let mut nodes = 0;
        for i in 0..n {
            if run(i) || node[i] != usize::MAX {
                continue;
            }
            node[i] = nodes;
            let mut todo = vec![i];
            while let Some(k) = todo.pop() {
                if wire(k).is_some() {
                    continue;
                }
                for &j in &near[k] {
                    if wire(j).is_none() && node[j] == usize::MAX {
                        node[j] = nodes;
                        todo.push(j);
                    }
                }
            }
            nodes += 1;
        }
        let mut at: Vec<At> = node.iter().map(|&k| if k == usize::MAX { At::Idle } else { At::Node(k) }).collect();
        let half = |i: usize| wire(i).map_or(0.0, |w| 0.5 * w.0);
        let limit = |i: usize| wire(i).map_or(f64::INFINITY, |w| w.1);
        // (end a, the run, end b: the first cable cell at the edge's limit)
        let weak = |order: &[usize], carries: f64| order.iter().copied().find(|&k| wire(k).is_some_and(|w| w.1 == carries));
        let mut edges = Vec::new();
        let mut walked = vec![false; n];
        for i in (0..n).filter(|&i| node[i] != usize::MAX) {
            for &j in &near[i] {
                if node[j] != usize::MAX {
                    if i < j && node[i] != node[j] {
                        let carries = limit(i).min(limit(j));
                        edges.push(Edge { a: node[i], b: node[j], ohm: half(i) + half(j), carries, cells: Vec::new(), weak: weak(&[i, j], carries) });
                    }
                    continue;
                }
                if walked[j] {
                    continue;
                }
                // a run, walked from i to the node at its other end
                let (mut prev, mut cur) = (i, j);
                let (mut ohm, mut carries, mut run_cells) = (half(i), limit(i), Vec::new());
                while node[cur] == usize::MAX {
                    walked[cur] = true;
                    run_cells.push(cur);
                    let (o, c) = wire(cur).expect("a run is cable");
                    (ohm, carries) = (ohm + o, carries.min(c));
                    let next = if near[cur][0] == prev { near[cur][1] } else { near[cur][0] };
                    (prev, cur) = (cur, next);
                }
                if node[cur] == node[i] {
                    continue;
                }
                for &c in &run_cells {
                    at[c] = At::Run(edges.len());
                }
                let carries = carries.min(limit(cur));
                let w = weak(&[&[i][..], &run_cells, &[cur]].concat(), carries);
                edges.push(Edge { a: node[i], b: node[cur], ohm: ohm + half(cur), carries, cells: run_cells, weak: w });
            }
        }
        // the pole line's spans: its metres of the two poles' line (each pole's ohm a metre, their mean), and their halves
        for &(i, j, m) in spans.iter().filter(|s| s.2 > 0.0) {
            let carries = limit(i).min(limit(j));
            let line = m * 0.5 * (wire(i).map_or(0.0, |w| w.0) + wire(j).map_or(0.0, |w| w.0));
            edges.push(Edge { a: node[i], b: node[j], ohm: half(i) + line + half(j), carries, cells: Vec::new(), weak: weak(&[i, j], carries) });
        }
        Graph::link(at, nodes, edges)
    }

    /// The graph of `nodes` and `edges` (none from a node to itself, every resistance over 0): its spanning tree, a
    /// breadth-first walk from node 0 (and from each node it misses), the edges in their order; every other edge closes a
    /// ring, the first `RINGS` solved; their matrix set up and factored.
    pub fn link(at: Vec<At>, nodes: usize, edges: Vec<Edge>) -> Graph {
        let mut by: Vec<Vec<usize>> = vec![Vec::new(); nodes];
        for (e, x) in edges.iter().enumerate() {
            by[x.a].push(e);
            by[x.b].push(e);
        }
        let (mut order, mut up, mut parent, mut tree) = (Vec::with_capacity(nodes), vec![None; nodes], (0..nodes).collect::<Vec<_>>(), vec![false; edges.len()]);
        let mut seen = vec![false; nodes];
        for r in 0..nodes {
            if seen[r] {
                continue;
            }
            seen[r] = true;
            order.push(r);
            let mut q = order.len() - 1;
            while q < order.len() {
                let u = order[q];
                q += 1;
                for &e in &by[u] {
                    let v = if edges[e].a == u { edges[e].b } else { edges[e].a };
                    if !seen[v] {
                        (seen[v], parent[v], up[v], tree[e]) = (true, u, Some(e), true);
                        order.push(v);
                    }
                }
            }
        }
        let rings: Vec<usize> = (0..edges.len()).filter(|&e| !tree[e]).take(RINGS).collect();
        let mut g = Graph { at, nodes, edges, order, up, parent, rings, l: Vec::new() };
        // A[d][c]: the potential across ring d's edge (b less a) from a unit current round ring c through the tree, plus
        // ring c's own resistance on the diagonal; then its Cholesky factor
        let k = g.rings.len();
        let mut a = vec![0.0; k * k];
        let (mut w, mut phi) = (vec![0.0; nodes], vec![0.0; nodes]);
        for c in 0..k {
            w.fill(0.0);
            let e = &g.edges[g.rings[c]];
            (w[e.b], w[e.a]) = (w[e.b] + 1.0, w[e.a] - 1.0);
            g.sum_up(&mut w);
            g.down(&w, &mut phi);
            for d in 0..k {
                let x = &g.edges[g.rings[d]];
                a[d * k + c] = phi[x.b] - phi[x.a];
            }
            a[c * k + c] += e.ohm;
        }
        for j in 0..k {
            for i in j..k {
                let mut s = a[i * k + j];
                for m in 0..j {
                    s -= a[i * k + m] * a[j * k + m];
                }
                a[i * k + j] = if i == j { s.max(f64::MIN_POSITIVE).sqrt() } else { s / a[j * k + j] };
            }
        }
        g.l = a;
        g
    }

    /// In place: w[v] becomes the flow from node v to its parent along the tree, all that is put in at v and beyond
    /// it (a root keeps what is left over).
    fn sum_up(&self, w: &mut [f64]) {
        for &v in self.order.iter().rev() {
            if self.up[v].is_some() {
                w[self.parent[v]] += w[v];
            }
        }
    }

    /// Each node's potential from the tree's flows, each root at 0: a flow runs from high to low.
    fn down(&self, w: &[f64], phi: &mut [f64]) {
        for &v in &self.order {
            phi[v] = match self.up[v] {
                Some(e) => phi[self.parent[v]] + self.edges[e].ohm * w[v],
                None => 0.0,
            };
        }
    }

    /// Each edge's flow, W, from its `a` to its `b`, for each node's `power`, W (made less used; what does not sum
    /// to 0 ends at the root): the tree's pass, the rings' flows from the potentials round them, the pass again with
    /// those put in. An edge whose ring is past `RINGS` carries nothing.
    pub fn solve(&self, power: &[f64]) -> Vec<f64> {
        let mut w = power.to_vec();
        let mut phi = vec![0.0; self.nodes];
        self.sum_up(&mut w);
        self.down(&w, &mut phi);
        let k = self.rings.len();
        let mut x: Vec<f64> = self.rings.iter().map(|&e| phi[self.edges[e].a] - phi[self.edges[e].b]).collect();
        let l = &self.l;
        for i in 0..k {
            let s = x[i] - (0..i).map(|m| l[i * k + m] * x[m]).sum::<f64>();
            x[i] = s / l[i * k + i];
        }
        for i in (0..k).rev() {
            x[i] /= l[i * k + i];
            for m in 0..i {
                x[m] -= l[i * k + m] * x[i];
            }
        }
        w.copy_from_slice(power);
        for (c, &e) in self.rings.iter().enumerate() {
            (w[self.edges[e].a], w[self.edges[e].b]) = (w[self.edges[e].a] - x[c], w[self.edges[e].b] + x[c]);
        }
        self.sum_up(&mut w);
        let mut flow = vec![0.0; self.edges.len()];
        for v in 0..self.nodes {
            if let Some(e) = self.up[v] {
                flow[e] = if self.edges[e].a == v { w[v] } else { -w[v] };
            }
        }
        for (c, &e) in self.rings.iter().enumerate() {
            flow[e] = x[c];
        }
        flow
    }
}

/// The sun's direction in body `bi`'s frame now (for a test to stand a panel under it).
pub fn to_sun(w: &World, bi: usize) -> DVec3 {
    let (pose, sun) = (w.pose(bi, w.time), w.sky.sun(w.time));
    (pose.rot.inverse() * (sun - pose.centre)).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::AIR;

    fn id(n: &str) -> u16 {
        BLOCKS.id(n)
    }

    /// [draft] A screen's lists: summed by name, the biggest first, none of 0 W, at most `TOP`; a reading off the wire with a
    /// list too long or a number not finite is refused.
    #[test]
    fn a_reading_names_the_biggest_by_name_and_refuses_odd_ones() {
        let each: Vec<(String, f64)> = [("lamp", 60.0), ("heater", 2000.0), ("lamp", 60.0), ("fan", 0.0), ("a", 1.0), ("b", 2.0), ("c", 3.0), ("d", 4.0)].iter().map(|(n, w)| (n.to_string(), *w)).collect();
        let t = top(&each);
        assert_eq!(t[..2], [("heater".to_string(), 1, 2000.0), ("lamp".to_string(), 2, 120.0)]);
        assert_eq!(t.len(), TOP);
        assert!(!t.iter().any(|x| x.0 == "fan"));
        let r = Reading { users: t.clone(), ..Reading::default() };
        assert!(r.fits());
        let long = Reading { users: [t.clone(), t].concat(), ..Reading::default() };
        assert!(!long.fits());
        assert!(!Reading { made: f32::NAN, ..Reading::default() }.fits());
    }

    /// A panel in the dark says when the sun is back, on every world at every hour: right to a few seconds, and nothing by day.
    #[test]
    fn a_night_ends_when_it_says() {
        let mut w = World::new(256, crate::bodies::moon_columns(256), 1);
        for t in [100.0, 5000.0, 7300.0, 40000.0] {
            for bi in 0..w.bodies.len() {
                w.time = t;
                let mut nights = 0;
                for d in [DVec3::X, DVec3::NEG_X, DVec3::Y, DVec3::NEG_Y, DVec3::new(1.0, 1.0, 1.0).normalize()] {
                    let b = w.block_at(w.bodies[bi].centre + d * (w.bodies[bi].radius + 2.0));
                    let high = |s: f64| sun_at(&w, bi, t + s).0.dot(up_of(&w, b));
                    match night(&w, b) {
                        None => assert!(high(0.0) > 0.0 || no_sun(&w, b) == "Needs more sun"),
                        Some(s) => {
                            nights += 1;
                            assert!(high(0.0) <= 0.0 && high(s) > 0.0 && high(s - 2.0) <= 0.0, "{}: {s}", w.bodies[bi].name);
                            assert!((1..400).all(|k| high((s - 2.0) * k as f64 / 400.0) <= 0.0), "{}: an earlier one than {s}", w.bodies[bi].name);
                            assert!(no_sun(&w, b).starts_with("Night: sun in "));
                        }
                    }
                }
                assert!(nights > 0 || w.rows[bi].tilt_at(w.bodies[bi].gen) > 60.0, "{} at {t}", w.bodies[bi].name);
            }
        }
    }

    /// The tables' rows by block are what a walk over their rows finds, for every block: the machines', the shafts' and the furnaces'; and a machine's
    /// works are the ones that name it, in order.
    #[test]
    fn a_blocks_row_is_the_first_that_names_it() {
        use crate::{recipes::RECIPES, shaft::SHAFTS};
        for d in BLOCKS.placeable() {
            let up = d.upright();
            assert_eq!(MACHINES.of(d.id), MACHINES.rows.iter().find(|m| m.blocks().any(|b| b == up)), "{}", d.name);
            assert_eq!(SHAFTS.of(d.id).map(|p| p.block), SHAFTS.rows.iter().find(|p| p.block == up).map(|p| p.block), "{}", d.name);
            assert_eq!(RECIPES.furnace(d.id).map(|f| f.block), RECIPES.furnaces.iter().find(|f| f.block == up).map(|f| f.block), "{}", d.name);
            for m in [None, Some(d.id)] {
                assert!(RECIPES.works_of(m).map(|w| &w.name).eq(RECIPES.works.iter().filter(|w| w.machine == m).map(|w| &w.name)), "{}", d.name);
            }
            assert_eq!(BLOCKS.id(&d.name), d.id);
        }
    }

    /// The shipped rows: two panels (one tracking), the flywheel, the lamp and its lit block, the cable.
    #[test]
    fn the_data_file_reads_and_bad_rows_are_refused() {
        let m = &*MACHINES;
        assert_eq!(m.of(id("solar panel")).map(|m| m.kind), Some(Kind::Panel { area: 1.0, efficiency: 0.2, tracks: false }));
        assert_eq!(m.of(id("solar tracker")).map(|m| m.kind), Some(Kind::Panel { area: 1.0, efficiency: 0.2, tracks: true }));
        assert_eq!(m.of(id("electric flywheel")).map(|m| m.kind), Some(Kind::Store { capacity: 9.0e6, rate: 1.0e4 }));
        // the lamp's lit blocks from dimmest to full (ADR 0442), each the lamp's
        let lamp = m.of(id("electric lamp lit")).unwrap();
        assert!(lamp.block == id("electric lamp") && matches!(lamp.kind, Kind::Use { watts, lit } if watts == 60.0 && lit == [id("electric lamp dim"), id("electric lamp lit")]), "{lamp:?}");
        assert_eq!(m.of(id("electric lamp dim")), Some(lamp));
        // the dim block gives about half the lit one's light
        let (dim, full) = (BLOCKS.get(id("electric lamp dim")).unwrap().light, BLOCKS.get(id("electric lamp lit")).unwrap().light);
        assert!((0..3).all(|k| (dim[k] / full[k] - 0.5).abs() < 0.1), "{dim:?} {full:?}");
        // a list of one block reads; the old single name does not, nor an empty list
        assert!(Machines::parse("[[machine]]\nblock = \"stone\"\nkind = \"use\"\nwatts = 1.0\nlit = [\"granite\"]\n", &BLOCKS).is_ok_and(|m| matches!(m.rows[0].kind, Kind::Use { lit, .. } if lit == [id("granite")])));
        // the thin cable: 1.5 mm2 of copper, 3.6 kW
        assert_eq!(m.of(id("copper cable")).map(|m| m.kind), Some(Kind::Wire { ohm: CRUDE / (1.5 * 1e-6), carries: 3600.0, tier: Tier::Low, body: false }));
        assert!(m.of(id("stone")).is_none() && m.of(AIR).is_none());
        // ([draft]) the breaker trips past 20 kW into its tripped block, which is no machine; the switch open is none either;
        // the heater heats, the vent fan vents
        assert_eq!(m.of(id("circuit breaker")).and_then(|m| m.trips), Some((20000.0, id("circuit breaker tripped"))));
        assert!(m.of(id("circuit breaker tripped")).is_none() && m.of(id("switch off")).is_none() && matches!(m.of(id("switch")).map(|m| m.kind), Some(Kind::Wire { .. })));
        // turned to their wall they part the circuit too: a twin is a turn of its own row, not of what it drops
        assert!(m.of(id("switch off 1")).is_none() && m.of(id("circuit breaker tripped 1")).is_none());
        assert!(matches!(m.of(id("switch 1")).map(|m| m.kind), Some(Kind::Wire { .. })) && m.of(id("circuit breaker 3")).is_some());
        assert_eq!((m.of(id("electric heater")).and_then(|m| m.does), m.of(id("vent fan")).and_then(|m| m.does)), (Some(Does::Heat), Some(Does::Vent)));
        // the lamp gives light only lit
        assert!(BLOCKS.get(id("electric lamp lit")).unwrap().light != [0.0; 3] && BLOCKS.get(id("electric lamp")).unwrap().light == [0.0; 3]);
        let row = |kind: &str, more: &str| format!("[[machine]]\nblock = \"stone\"\nkind = \"{kind}\"\n{more}\n");
        for (text, says) in [
            (row("panel", "area = 1.0"), "efficiency"),
            (row("panel", "area = 1.0\nefficiency = 1.5"), "at most 1"),
            (row("panel", "area = 1.0\nefficiency = 0.2\nwatts = 3.0"), "another kind"),
            (row("store", "capacity = 1.0"), "rate"),
            (row("store", "capacity = -1.0\nrate = 1.0"), "capacity"),
            (row("use", "watts = 1.0\nlit = [\"spoon\"]"), "no block 'spoon'"),
            (row("use", "watts = 1.0\nlit = \"granite\""), "sequence"),
            (row("use", "watts = 1.0\nlit = []"), "at least one"),
            (row("use", "watts = 1.0\nlit = [\"granite\", \"granite\"]"), "twice"),
            (row("wire", "rate = 1.0"), "another kind"),
            (row("wire", ""), "copper"),
            (row("wire", "copper = 1.5"), "carries"),
            (row("wire", "copper = 0.0\ncarries = 3600.0"), "copper"),
            (row("panel", "area = 1.0\nefficiency = 0.2\ncopper = 1.5"), "another kind"),
            (row("motor", ""), "no kind 'motor'"),
            (row("wire", "copper = 1.5\ncarries = 1.0\ntrips = 1.0"), "go together"),
            (row("use", "watts = 1.0\ntrips = 1.0\ntripped = \"granite\""), "go together"),
            (row("wire", "copper = 1.5\ncarries = 1.0\ntrips = 0.0\ntripped = \"granite\""), "trips"),
            (row("use", "watts = 1.0\ndoes = \"sing\""), "heat, vent, charge or carry"),
            (row("wire", "copper = 1.5\ncarries = 1.0\ndoes = \"heat\""), "heat, vent, charge or carry"),
            (row("use", "watts = 1.0\nbare = true"), "on a wire"),
            (row("use", "watts = 1.0\nrefined = true"), "on a wire"),
            (format!("{}{}", row("wire", "copper = 1.5\ncarries = 1.0"), row("wire", "copper = 1.5\ncarries = 1.0")), "twice"),
            ("[[machine]]\nblock = \"spoon\"\nkind = \"wire\"\ncopper = 1.5\ncarries = 1.0\n".to_string(), "no block 'spoon'"),
        ] {
            let e = Machines::parse(&text, &BLOCKS).err().unwrap_or_default();
            assert!(e.contains(says), "{text}: {e}");
        }
    }

    /// A panel under the sun gives the sunlight's flux times its area and efficiency, a flat one less by the cosine
    /// of the sun from its face, a tracker all of it; under a roof, nothing.
    #[test]
    fn a_panel_gives_nothing_in_shadow_and_full_power_facing_the_sun() {
        let mut w = World::new(256, crate::bodies::moon_columns(256), 1);
        let s = to_sun(&w, 1);
        let (panel, tracker) = (MACHINES.of(id("solar panel")).unwrap().clone(), MACHINES.of(id("solar tracker")).unwrap().clone());
        // under the sun (Luna at Terra's distance: about the solar constant)
        let b = w.air_over_ground(1, s);
        w.set_block(b, panel.block);
        let (flux, cos, seen) = sunlight(&w, b);
        assert!(seen && (1300.0..1420.0).contains(&flux) && cos > 0.99, "flux {flux}, cos {cos}, seen {seen}");
        assert!((panel.watts(flux, cos, seen) - 0.2 * flux).abs() < 0.01 * flux, "{}", panel.watts(flux, cos, seen));
        // 60 degrees round: a flat panel half, a tracker all
        let tilt = s.any_orthonormal_vector();
        let b2 = w.air_over_ground(1, (s * 0.5 + tilt * 0.75f64.sqrt()).normalize());
        w.set_block(b2, panel.block);
        let (f2, c2, s2) = sunlight(&w, b2);
        assert!(s2 && (c2 - 0.5).abs() < 0.08, "cos {c2}");
        assert!((panel.watts(f2, c2, s2) / (0.2 * f2) - c2).abs() < 1e-9 && tracker.watts(f2, c2, s2) == 0.2 * f2);
        // a roof of stone between it and the sun: nothing
        let over = w.block_at(w.block_centre(b) + s * 3.0);
        w.set_block(over, id("stone"));
        let (f3, c3, s3) = sunlight(&w, b);
        assert!(!s3 && panel.watts(f3, c3, s3) == 0.0 && tracker.watts(f3, c3, s3) == 0.0);
        // and on the night side, nothing
        let night = w.air_over_ground(1, -s);
        let (f4, c4, s4) = sunlight(&w, night);
        assert!(!s4 && c4 < -0.99 && panel.watts(f4, c4, s4) == 0.0, "{f4} {c4} {s4}");
        // (bug hunt S16) glass and leaves overhead shade it too: a block that is solid takes the sun
        for roof in ["glass", "oak leaves"] {
            w.set_block(over, id(roof));
            assert!(!sunlight(&w, b).2, "under {roof}");
        }
        w.set_block(over, AIR);
        assert!(sunlight(&w, b).2, "the roof gone");
    }

    /// (bug hunt S16) A panel on the sea floor under the sun sees none of it: the water over it takes the light.
    #[test]
    fn a_panel_under_water_sees_no_sun() {
        let w = World::new(256, crate::bodies::moon_columns(256), 1);
        let (s, body) = (to_sun(&w, 0), &w.bodies[0]);
        let sea = body.layer_r(body.sea.expect("Terra has a sea"));
        let d = (0..4000)
            .map(|k| {
                let z = 1.0 - 2.0 * (k as f64 + 0.5) / 4000.0;
                let t = k as f64 * 2.4;
                DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
            })
            .find(|&d| d.dot(s) > 0.9 && body.height(d) < sea - 4.0)
            .expect("sea under the sun");
        let b = w.air_over_ground(0, d);
        assert!(w.fluid_at(w.block_centre(b)).is_some(), "the panel's cell is under water");
        assert!(!sunlight(&w, b).2, "the sea takes the sun");
    }

    /// A flat panel on Luna's equator over three days (28,800 s each, half night) with a lamp: with a flywheel the lamp
    /// runs every night after the first day; without, none at night. Every second's ledger balances.
    #[test]
    fn a_store_carries_the_night_and_energy_is_conserved() {
        let day = crate::sky::MONTH;
        let panel = MACHINES.of(id("solar panel")).unwrap().clone();
        let lamp = match MACHINES.of(id("electric lamp")).unwrap().kind {
            Kind::Use { watts, .. } => watts,
            _ => unreachable!(),
        };
        let Kind::Store { capacity, rate } = MACHINES.of(id("electric flywheel")).unwrap().kind else { unreachable!() };
        for with in [true, false] {
            let mut stores = if with { vec![Store { energy: 0.0, capacity, rate }] } else { Vec::new() };
            let (mut sum, mut worst_night) = (Ledger::default(), 1f64);
            for k in 0..(3.0 * day) as usize {
                // the sun from noon at t = 0
                let cos = (std::f64::consts::TAU * k as f64 / day).cos();
                let (share, l) = step(panel.watts(1361.0, cos, cos > 0.0), lamp, 0.0, &mut stores, 1.0);
                assert!((l.made + l.drawn - l.used - l.lost - l.charged - l.spilled).abs() < 1e-6, "second {k}: {l:?}");
                for (a, b) in [(&mut sum.made, l.made), (&mut sum.drawn, l.drawn), (&mut sum.used, l.used), (&mut sum.charged, l.charged), (&mut sum.spilled, l.spilled)] {
                    *a += b;
                }
                if k as f64 > day && cos <= 0.0 {
                    worst_night = worst_night.min(share);
                }
            }
            let held: f64 = stores.iter().map(|s| s.energy).sum();
            assert!((held - (sum.charged - sum.drawn)).abs() < 1e-3, "held {held}, {sum:?}");
            assert!((sum.made + sum.drawn - sum.used - sum.charged - sum.spilled).abs() < 1e-3);
            eprintln!("with a flywheel {with}: {sum:?}, held {held:.0} J, the worst night's share {worst_night:.3}");
            if with {
                assert!(worst_night == 1.0, "the lamp short at night: {worst_night}");
            } else {
                assert!(worst_night == 0.0 && sum.drawn == 0.0);
            }
        }
        // the charge API: a suit takes what a store holds, no more than its rate a second
        let mut s = [Store { energy: 5000.0, capacity, rate: 1000.0 }];
        assert_eq!((draw(&mut s, 3000.0, 1.0), s[0].energy), (1000.0, 4000.0));
        assert_eq!((draw(&mut s, 9000.0, 10.0), s[0].energy), (4000.0, 0.0));
    }

    /// Luna's own resources (research feature 8) and the machines' recipes: every one keeps matter (a grid exactly, a
    /// melt never making any), and its yields are the rows' (rare earths 0.3 % of merrillite's pocket rock, thorium a
    /// hundredth of them, helium-3 10 ppb of the mare dust).
    #[test]
    fn lunas_recipes_and_the_machines_keep_matter() {
        use crate::items::ITEMS;
        use crate::recipes::{mass, RECIPES};
        let it = |n: &str| ITEMS.named(n).unwrap_or_else(|| id(n));
        let m = |n: &str| mass(it(n));
        let work = |name: &str| RECIPES.works.iter().find(|w| w.name == name).unwrap_or_else(|| panic!("no work '{name}'"));
        let kg = |(i, n): (u16, u16)| mass(i) * n as f64;
        for name in ["rare earths from merrillite", "thorium from rare earths", "rare earth magnet", "helium-3 from mare regolith"] {
            let w = work(name);
            let (takes, gives) = (kg(w.input) + w.with.map_or(0.0, kg), kg(w.out) + w.leaves.map_or(0.0, mass));
            assert!(gives > 0.0 && gives <= takes, "{name}: {gives} kg of {takes} kg");
        }
        let ree = work("rare earths from merrillite");
        assert_eq!((ree.input, ree.with, ree.out), ((it("merrillite rubble"), 1), Some((it("charcoal"), 1)), (it("rare earth oxide"), 8)));
        assert!((kg(ree.out) / m("merrillite rubble") - 0.003).abs() < 0.0005 && ree.heat <= RECIPES.furnace(id("bloomery")).unwrap().top);
        let th = work("thorium from rare earths");
        assert!((kg(th.out) / kg(th.with.unwrap()) - 0.01).abs() < 1e-9 && th.leaves == Some(it("bucket")));
        let he = work("helium-3 from mare regolith");
        assert!((kg(he.out) / m("mare regolith") - 1e-8).abs() < 1e-10 && he.input.0 == id("mare regolith"));
        // the tracker is the panel and the magnet; the cable a coil of wire and a third of a rubber
        assert!((m("solar tracker") - m("solar panel") - m("rare earth magnet")).abs() < 1e-9);
        assert!((m("solar panel") - 3.0 * m("glass") - m("silicon") - 3.0 * m("copper ingot")).abs() < 1e-9);
        assert!((m("electric flywheel") - 8.0 * m("iron plate") - m("copper ingot")).abs() < 1e-9 && (m("copper cable") - m("copper wire") - m("rubber") / 3.0).abs() < 1e-9);
        // every machine can be made, the lit lamp only by its network; one that drops another (formed in a multiblock, the boiler's generator; a
        // form placed of another, the motor stood up) as what it drops
        for r in &MACHINES.rows {
            let made = BLOCKS.get(r.block).and_then(|d| d.drops).unwrap_or(r.block);
            // (the dev generator is creative's alone)
            assert!(r.block == id("dev generator") || RECIPES.rows.iter().any(|x| x.out.0 == made), "no recipe makes '{}'", BLOCKS.get(r.block).unwrap().name);
        }
    }

    /// Machines touching face to face are one network, a gap two, on another face another.
    #[test]
    fn touching_machines_are_one_network() {
        let b = |x: i32, y: i32, z: i32| Block { body: 1, face: 0, pos: IVec3::new(x, y, z) };
        let cells = [b(0, 0, 0), b(1, 0, 0), b(1, 1, 0), b(3, 0, 0), b(1, 1, 1), Block { face: 1, ..b(2, 0, 0) }];
        assert_eq!(networks(&cells), vec![vec![0, 1, 2, 4], vec![3], vec![5]]);
    }

    /// A network's cells on one face, at (x, y), each a machine by name: the cells and the graph.
    fn graph_of(at: &[(i32, i32, &str)]) -> (Vec<Block>, Graph) {
        let cells: Vec<Block> = at.iter().map(|&(x, y, _)| Block { body: 1, face: 0, pos: IVec3::new(x, y, 0) }).collect();
        let kinds: Vec<Kind> = at.iter().map(|a| MACHINES.of(id(a.2)).unwrap().kind).collect();
        let g = Graph::new(&cells, &kinds);
        (cells, g)
    }

    /// The thin cable's ohm a metre.
    fn thin() -> f64 {
        match MACHINES.of(id("copper cable")).unwrap().kind {
            Kind::Wire { ohm, .. } => ohm,
            k => panic!("{k:?}"),
        }
    }

    /// How far each node is from the current law: what it puts in less what its edges carry away.
    fn unbalanced(g: &Graph, power: &[f64], flow: &[f64]) -> Vec<f64> {
        let mut left = power.to_vec();
        for (e, f) in g.edges.iter().zip(flow) {
            (left[e.a], left[e.b]) = (left[e.a] - f, left[e.b] + f);
        }
        left
    }

    /// The cables' loss is a demand beside the machines': with enough it is booked whole, short it gets the machines'
    /// share; the ledger holds exactly either way.
    #[test]
    fn a_step_books_the_cables_loss() {
        let (share, l) = step(100.0, 60.0, 10.0, &mut [], 1.0);
        assert_eq!((share, l.used, l.lost, l.spilled), (1.0, 60.0, 10.0, 30.0));
        let (share, l) = step(50.0, 60.0, 15.0, &mut [], 2.0);
        assert!((share - 50.0 / 75.0).abs() < 1e-12 && (l.used - 80.0).abs() < 1e-9 && (l.lost - 20.0).abs() < 1e-9, "{share} {l:?}");
        for l in [l, step(10.0, 60.0, 15.0, &mut [Store { energy: 1e5, capacity: 1e6, rate: 30.0 }], 1.0).1] {
            assert_eq!(l.made + l.drawn, l.used + l.lost + l.charged + l.spilled, "{l:?}");
        }
    }

    /// A line with a junction: each run carries what lies beyond it, and is the sum of its cells' metres plus half the
    /// junction's.
    #[test]
    fn a_line_sums_what_lies_beyond_each_run() {
        let c = "copper cable";
        let (_, g) = graph_of(&[(0, 0, "solar panel"), (1, 0, c), (2, 0, c), (3, 0, c), (4, 0, c), (5, 0, c), (6, 0, "electric lamp"), (4, 1, c), (4, 2, c), (4, 3, "electric lamp")]);
        assert_eq!((g.nodes, g.edges.len(), g.rings.len()), (4, 3, 0));
        assert_eq!((g.at[0], g.at[2], g.at[4], g.at[8]), (At::Node(0), At::Run(0), At::Node(1), At::Run(2)));
        let r = thin();
        for (e, m) in g.edges.iter().zip([3.5, 1.5, 2.5]) {
            assert!((e.ohm - m * r).abs() < 1e-15 && e.carries == 3600.0, "{e:?}");
        }
        assert_eq!(g.edges[0].cells, vec![1, 2, 3]);
        let flow = g.solve(&[120.0, 0.0, -60.0, -60.0]);
        for (f, want) in flow.iter().zip([120.0, 60.0, 60.0]) {
            assert!((f - want).abs() < 1e-9, "{flow:?}");
        }
    }

    /// Two paths of 3 m and 7 m between a panel and a lamp share 100 W as 70 and 30, by their resistance.
    #[test]
    fn two_paths_share_the_flow_by_their_resistance() {
        let c = "copper cable";
        let mut at = vec![(0, 0, "solar panel"), (4, 0, "electric lamp"), (1, 0, c), (2, 0, c), (3, 0, c)];
        at.extend([(0, 1), (0, 2), (1, 2), (2, 2), (3, 2), (4, 2), (4, 1)].map(|(x, y)| (x, y, c)));
        let (_, g) = graph_of(&at);
        assert_eq!((g.nodes, g.edges.len(), g.rings.len()), (2, 2, 1));
        let flow = g.solve(&[100.0, -100.0]);
        let (short, long) = if g.edges[0].cells.len() == 3 { (flow[0], flow[1]) } else { (flow[1], flow[0]) };
        assert!((short - 70.0).abs() < 1e-9 && (long - 30.0).abs() < 1e-9, "{flow:?}");
    }

    /// The dense node equations (node 0 at 0 V, Gaussian elimination): each edge's flow, the spike's reference.
    fn dense(g: &Graph, power: &[f64]) -> Vec<f64> {
        let m = g.nodes - 1;
        let mut a = vec![vec![0.0; m + 1]; m];
        for e in &g.edges {
            let y = 1.0 / e.ohm;
            for (p, q) in [(e.a, e.b), (e.b, e.a)] {
                if p > 0 {
                    a[p - 1][p - 1] += y;
                    if q > 0 {
                        a[p - 1][q - 1] -= y;
                    }
                }
            }
        }
        for i in 0..m {
            a[i][m] = power[i + 1];
        }
        for c in 0..m {
            let p = (c..m).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs())).unwrap();
            a.swap(c, p);
            for r in c + 1..m {
                let f = a[r][c] / a[c][c];
                for k in c..=m {
                    a[r][k] -= f * a[c][k];
                }
            }
        }
        let mut phi = vec![0.0; g.nodes];
        for c in (0..m).rev() {
            let s: f64 = (c + 1..m).map(|k| a[c][k] * phi[k + 1]).sum();
            phi[c + 1] = (a[c][m] - s) / a[c][c];
        }
        g.edges.iter().map(|e| (phi[e.a] - phi[e.b]) / e.ohm).collect()
    }

    fn rnd(s: &mut u64) -> f64 {
        *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*s >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A random graph of 40 nodes with 15 rings agrees with the dense node equations to 1e-9.
    #[test]
    fn a_graph_with_rings_agrees_with_the_node_equations() {
        let mut s = 7u64;
        let n = 40;
        let mut edges = Vec::new();
        let edge = |a: usize, b: usize, s: &mut u64| {
            let (a, b) = if rnd(s) < 0.5 { (a, b) } else { (b, a) };
            Edge { a, b, ohm: 0.01 + rnd(s) * 0.3, carries: f64::INFINITY, cells: Vec::new(), weak: None }
        };
        for i in 1..n {
            let p = (rnd(&mut s) * i as f64) as usize;
            edges.push(edge(i, p, &mut s));
        }
        while edges.len() < n - 1 + 15 {
            let (a, b) = ((rnd(&mut s) * n as f64) as usize, (rnd(&mut s) * n as f64) as usize);
            if a != b {
                edges.push(edge(a, b, &mut s));
            }
        }
        // (the edges shuffled, so the tree is not the order they were made in)
        for i in (1..edges.len()).rev() {
            edges.swap(i, (rnd(&mut s) * (i + 1) as f64) as usize);
        }
        let g = Graph::link(Vec::new(), n, edges);
        assert_eq!(g.rings.len(), 15);
        let power: Vec<f64> = (0..n).map(|_| rnd(&mut s) * 2000.0 - 1000.0).collect();
        let (got, want) = (g.solve(&power), dense(&g, &power));
        let big = want.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        for (e, (a, b)) in got.iter().zip(&want).enumerate() {
            assert!((a - b).abs() <= 1e-9 * big, "edge {e}: {a} against {b}");
        }
    }

    /// A field of touching panels is one node, not a mesh of rings.
    #[test]
    fn touching_machines_are_one_node() {
        let mut at: Vec<(i32, i32, &str)> = (0..9).map(|k| (k % 3, k / 3, "solar panel")).collect();
        at.extend([(3, 1, "copper cable"), (4, 1, "electric lamp")]);
        let (_, g) = graph_of(&at);
        assert_eq!((g.nodes, g.edges.len(), g.rings.len()), (2, 1, 0));
        assert!(g.at[..9].iter().all(|a| *a == At::Node(0)) && g.at[9] == At::Run(0));
    }

    /// A 12 x 12 mesh of cable closes more rings than are solved: nothing panics, the first `RINGS` are solved, the
    /// rest carry nothing, and the current law holds at every node.
    #[test]
    fn more_rings_than_the_cap_still_balance() {
        let mut at: Vec<(i32, i32, &str)> = (0..144).map(|k| (k % 12, k / 12, "copper cable")).collect();
        (at[0].2, at[143].2) = ("solar panel", "electric lamp");
        let (_, g) = graph_of(&at);
        assert!(g.edges.len() + 1 - g.nodes > RINGS && g.rings.len() == RINGS, "{} edges, {} nodes", g.edges.len(), g.nodes);
        let mut s = 3u64;
        let mut power: Vec<f64> = (0..g.nodes).map(|_| rnd(&mut s) * 200.0 - 100.0).collect();
        power[0] -= power.iter().sum::<f64>();
        let flow = g.solve(&power);
        let worst = unbalanced(&g, &power, &flow).iter().fold(0.0f64, |m, x| m.max(x.abs()));
        assert!(worst < 1e-9, "{worst} W unbalanced");
        let solved: std::collections::BTreeSet<usize> = g.rings.iter().copied().collect();
        let idle = (0..g.edges.len()).filter(|e| !solved.contains(e) && !g.up.contains(&Some(*e))).count();
        assert!(idle > 0 && (0..g.edges.len()).filter(|e| !solved.contains(e) && !g.up.contains(&Some(*e))).all(|e| flow[e] == 0.0));
    }

    /// Two cables side by side share their load however many rings a machine's walls close beside them: a chip fab's body and a machine
    /// works' walls alone close more than are solved.
    #[test]
    fn a_doubled_cable_shares_its_load_beside_a_machines_walls() {
        // (the walls first in the cells' order, as their rings would be solved; two lines of cable from them to three lamps in a row)
        let mut at: Vec<(i32, i32, &str)> = (0..100).map(|k| (k % 10, k / 10, "chip fab body")).collect();
        at.push((0, 10, "steam plant"));
        at.extend((10..14).flat_map(|x| [(x, 4, "copper cable"), (x, 6, "copper cable")]));
        at.extend((4..7).map(|y| (14, y, "electric lamp")));
        let (_, g) = graph_of(&at);
        assert_eq!((g.nodes, g.edges.len(), g.rings.len()), (2, 2, 1), "the walls and what touches them, the lamps, and the two lines");
        let (from, to) = (g.edges[0].a, g.edges[0].b);
        let mut power = vec![0.0; 2];
        (power[from], power[to]) = (6000.0, -6000.0);
        let flow = g.solve(&power);
        assert!(flow.iter().all(|f| (f.abs() - 3000.0).abs() < 1e-6), "each half: {flow:?}");
    }

    /// 100 m of thin cable carrying 3 kW loses about 224 W (7.5 %; research E3's 6 % in refined copper); far past its limit no more than at it.
    #[test]
    fn a_hundred_metres_of_thin_cable_lose_seven_and_a_half_percent() {
        let mut at = vec![(0, 0, "solar panel"), (101, 0, "electric lamp")];
        at.extend((1..=100).map(|x| (x, 0, "copper cable")));
        let (_, g) = graph_of(&at);
        assert_eq!((g.nodes, g.edges.len()), (2, 1));
        let flow = g.solve(&[3000.0, -3000.0]);
        let loss = g.edges[0].loss(flow[0]);
        eprintln!("100 m at {:.0} W: {loss:.1} W lost", flow[0]);
        assert!((flow[0] - 3000.0).abs() < 1e-9 && (loss - 224.0).abs() < 0.5, "{loss} W");
        assert_eq!(g.edges[0].loss(-10_000.0), g.edges[0].loss(3600.0));
    }

    /// Thick cable (16 mm2, 18 kW) and the bus bar (150 mm2, 72 kW) are wires like the thin one, of the same copper.
    #[test]
    fn thick_cable_and_the_bus_bar_are_wires() {
        for (n, mm2, w) in [("thick cable", 16.0, 18000.0), ("bus bar", 150.0, 72000.0)] {
            assert_eq!(MACHINES.of(id(n)).map(|m| m.kind), Some(Kind::Wire { ohm: CRUDE / (mm2 * 1e-6), carries: w, tier: Tier::Low, body: false }), "{n}");
        }
    }

    /// 100 m carrying 3 kW: about 224 W lost in thin cable, 21 W (0.7 %) in thick, 2.2 W in the bus bar.
    #[test]
    fn a_hundred_metres_lose_less_in_thicker_copper() {
        for (n, want) in [("copper cable", 224.0), ("thick cable", 21.0), ("bus bar", 2.24)] {
            let mut at = vec![(0, 0, "solar panel"), (101, 0, "electric lamp")];
            at.extend((1..=100).map(|x| (x, 0, n)));
            let (_, g) = graph_of(&at);
            let flow = g.solve(&[3000.0, -3000.0]);
            let loss = g.edges[0].loss(flow[0]);
            assert!((loss - want).abs() < 0.05 * want, "{n}: {loss} W");
        }
    }

    /// Thin, thick and bus bar cells in one line are one edge: its limit the thinnest's, its resistance the cells' sum.
    #[test]
    fn a_mixed_run_has_the_thinnest_limit_and_the_summed_resistance() {
        let names = ["copper cable", "thick cable", "bus bar", "thick cable", "copper cable", "bus bar"];
        let mut at = vec![(0, 0, "solar panel"), (7, 0, "electric lamp")];
        at.extend(names.iter().enumerate().map(|(k, n)| (k as i32 + 1, 0, *n)));
        let (_, g) = graph_of(&at);
        assert_eq!((g.nodes, g.edges.len()), (2, 1));
        let ohm: f64 = names.iter().map(|n| CRUDE / (match *n { "copper cable" => 1.5, "thick cable" => 16.0, _ => 150.0 } * 1e-6)).sum();
        assert_eq!(g.edges[0].carries, 3600.0);
        assert!((g.edges[0].ohm - ohm).abs() < 1e-12 * ohm, "{} vs {ohm}", g.edges[0].ohm);
    }

    /// ADR 0440: every edge with a limit has a weak cell: the first cable in order end a, its run, end b whose limit is
    /// the edge's. A thin junction's lamp edges have the junction itself.
    #[test]
    fn every_edge_has_its_weak_cell() {
        let (cells, g) = graph_of(&[(0, 0, "electric lamp"), (1, 0, "copper cable"), (1, 1, "electric lamp"), (2, 0, "electric lamp")]);
        assert_eq!(g.edges.len(), 3);
        assert!(g.edges.iter().all(|e| e.cells.is_empty() && e.weak.map(|i| cells[i]) == Some(cells[1])), "{:?}", g.edges);
        let at = [(0, 0, "solar panel"), (1, 0, "thick cable"), (2, 0, "thick cable"), (3, 0, "copper cable"), (4, 0, "electric lamp"), (3, 1, "electric lamp"), (3, -1, "electric lamp")];
        let (cells, g) = graph_of(&at);
        let run = g.edges.iter().find(|e| e.cells.len() == 2).expect("the thick run");
        assert_eq!((run.carries, run.weak.map(|i| cells[i])), (3600.0, Some(cells[3])));
        assert!(g.edges.iter().all(|e| e.weak.is_some()));
    }

    /// Electric step 2 and 6 ([draft]): the bare wire and the bus bar are bare copper, every cable in its coat is not; a cable of
    /// refined copper (1.72e-8 ohm m) has the crucible's copper's resistance times 0.8 (80 % of its conductance) and carries the
    /// square root of 1/0.8 more for the same heat (I^2 R).
    #[test]
    fn bare_copper_is_bare_and_refined_copper_carries_more_and_loses_less() {
        let m = &*MACHINES;
        for (n, bare) in [("bare wire", true), ("bus bar", true), ("copper cable", false), ("thick cable", false), ("refined cable", false)] {
            assert_eq!(m.of(id(n)).map(|r| r.bare), Some(bare), "{n}");
        }
        let wire = |n: &str| match m.of(id(n)).unwrap().kind {
            Kind::Wire { ohm, carries, .. } => (ohm, carries),
            k => panic!("{k:?}"),
        };
        let ((crude, crude_w), (fine, fine_w)) = (wire("thick cable"), wire("refined cable"));
        assert!((fine / crude - REFINED / CRUDE).abs() < 1e-12 && (REFINED / CRUDE - 0.8).abs() < 1e-12, "{fine} {crude}");
        assert!((fine_w / crude_w - (CRUDE / REFINED).sqrt()).abs() < 0.01, "{fine_w} {crude_w}");
        assert_eq!(wire("copper cable").0, CRUDE / 1.5e-6);
    }

    /// A tapped cell of a run (a wet bare one, where it leaks to ground) is a node: the run is two edges at it whose
    /// resistances sum to the run's, and what leaks there is carried from the source through the first only.
    #[test]
    fn a_tap_splits_a_run_and_carries_its_leak() {
        let mut at = vec![(0, 0, "solar panel"), (11, 0, "electric lamp")];
        at.extend((1..=10).map(|x| (x, 0, "bare wire")));
        let (cells, g) = graph_of(&at);
        let kinds: Vec<Kind> = at.iter().map(|a| MACHINES.of(id(a.2)).unwrap().kind).collect();
        let tap = cells.iter().position(|c| c.pos.x == 4).unwrap();
        let taps: Vec<bool> = (0..cells.len()).map(|i| i == tap).collect();
        let t = Graph::tapped(&cells, &kinds, &taps, &[]);
        assert_eq!((g.edges.len(), t.nodes, t.edges.len()), (1, 3, 2));
        assert!((t.edges.iter().map(|e| e.ohm).sum::<f64>() - g.edges[0].ohm).abs() < 1e-15);
        let node = |i: usize| match t.at[i] {
            At::Node(n) => n,
            a => panic!("{a:?}"),
        };
        let mut p = vec![0.0; t.nodes];
        (p[node(0)], p[node(1)], p[node(tap)]) = (1060.0, -60.0, -1000.0);
        let flow = t.solve(&p);
        let from_panel = t.edges.iter().position(|e| e.a == node(0) || e.b == node(0)).unwrap();
        assert!((flow[from_panel].abs() - 1060.0).abs() < 1e-9 && (flow[1 - from_panel].abs() - 60.0).abs() < 1e-9, "{flow:?}");
        assert!(LEAK_W > 10.0 && LEAK_W < 200.0 && SHORT_W > 5.0 * LEAK_W, "{LEAK_W} {SHORT_W}");
    }

    /// The loss, W, of `w` W carried 200 m, through cells along x on one face from a solar panel at 0 to a lamp at the end: each one's
    /// name, and the spans of the line by index into them.
    fn loss_over(at: &[(i32, &str)], spans: &[(usize, usize, f64)], w: f64) -> f64 {
        let cells: Vec<Block> = at.iter().map(|&(x, _)| Block { body: 1, face: 0, pos: IVec3::new(x, 0, 0) }).collect();
        let kinds: Vec<Kind> = at.iter().map(|a| MACHINES.of(id(a.1)).unwrap().kind).collect();
        assert_eq!(networks_of(&cells, &kinds, spans).len(), 1, "one network");
        let g = Graph::tapped(&cells, &kinds, &[], spans);
        let node = |i: usize| match g.at[i] {
            At::Node(n) => n,
            a => panic!("{a:?}"),
        };
        let mut p = vec![0.0; g.nodes];
        (p[node(0)], p[node(at.len() - 1)]) = (w, -w);
        let flow = g.solve(&p);
        g.edges.iter().zip(&flow).map(|(e, f)| e.loss(*f)).sum()
    }

    /// [draft] The transformer and the power poles: 10 kW over 200 m loses about 470 W in thick cable at 240 V (and 3 kW about 450 W in
    /// thin), but some 19 W stepped up to 11 kV through a transformer at each end and a pole line of 200 m between (the transformers'
    /// windings nearly all of it): the same copper at 46 times the voltage carries 1/46 the current, and loses 1/2100.
    #[test]
    fn a_long_high_line_through_transformers_loses_far_less_than_cable() {
        let mut low = vec![(0, "solar panel")];
        low.extend((1..=200).map(|x| (x, "thick cable")));
        low.push((201, "electric lamp"));
        let cable = loss_over(&low, &[], 10_000.0);
        let mut thin = vec![(0, "solar panel")];
        thin.extend((1..=200).map(|x| (x, "copper cable")));
        thin.push((201, "electric lamp"));
        let thin = loss_over(&thin, &[], 3_000.0);
        // panel, transformer, pole | 200 m | pole, transformer, lamp; a pole every 20 m in the line's reach
        let mut high = vec![(0, "solar panel"), (1, "pole transformer")];
        high.extend((0..=10).map(|k| (2 + 20 * k, "wooden power pole")));
        high.extend([(203, "pole transformer"), (204, "electric lamp")]);
        // strung pole to pole
        let spans: Vec<(usize, usize, f64)> = (2..12).map(|i| (i, i + 1, 20.0)).collect();
        let line = loss_over(&high, &spans, 10_000.0);
        eprintln!("200 m: thin cable 3 kW {thin:.1} W lost, thick cable 10 kW {cable:.1} W, 11 kV line 10 kW {line:.2} W");
        assert!((cable - 467.0).abs() < 5.0 && (thin - 448.0).abs() < 5.0, "{cable} {thin}");
        assert!(line < cable / 20.0 && line > 0.0, "{line} W against {cable} W");
    }

    /// [draft] A pole touching a cable or a machine is not joined to it; through a transformer it is.
    #[test]
    fn a_pole_joins_the_cables_only_through_a_transformer() {
        let cells: Vec<Block> = (0..3).map(|x| Block { body: 1, face: 0, pos: IVec3::new(x, 0, 0) }).collect();
        let nets = |names: [&str; 3]| networks_of(&cells, &names.map(|n| MACHINES.of(id(n)).unwrap().kind), &[]).len();
        assert_eq!(nets(["electric lamp", "copper cable", "wooden power pole"]), 2);
        assert_eq!(nets(["electric lamp", "wooden power pole", "steel power pole"]), 2);
        assert_eq!(nets(["copper cable", "pole transformer", "wooden power pole"]), 1);
        assert_eq!(nets(["electric lamp", "copper cable", "thick cable"]), 1);
    }

    /// [draft] A span is strung out to the shorter reach of its two poles (24 m for a wooden one, 48 for a steel one), and at any
    /// distance from touching (side by side or across a corner) up to it; never a pole to itself.
    #[test]
    fn a_pole_spans_only_within_its_reach() {
        assert!(spannable(20.0, 24.0, 24.0) && spannable(24.0, 24.0, 24.0) && !spannable(25.0, 24.0, 24.0), "a wooden pole's 24 m");
        assert!(!spannable(25.0, 48.0, 24.0) && spannable(45.0, 48.0, 48.0), "the shorter reach of the two");
        assert!(spannable(1.0, 24.0, 24.0) && spannable(2f64.sqrt(), 24.0, 24.0) && !spannable(0.0, 24.0, 24.0), "side by side, across a corner");
        let m = &*MACHINES;
        assert_eq!((m.of(id("wooden power pole")).and_then(|p| p.reach), m.of(id("steel power pole")).and_then(|p| p.reach)), (Some(24.0), Some(48.0)));
        assert!(is_pole(id("steel power pole")) && !is_pole(id("pole transformer")) && !is_pole(id("copper cable")));
        assert!(matches!(m.of(id("pole transformer")).map(|p| p.kind), Some(Kind::Wire { tier: Tier::Steps, .. })));
    }

    /// [draft] Two rows of poles side by side, each strung along itself, are two networks: touching poles join (a pole beside a pole),
    /// but rows a few metres apart join only where a span is strung across.
    #[test]
    fn pole_rows_side_by_side_join_only_where_strung() {
        let cells: Vec<Block> = (0..6).map(|k| Block { body: 1, face: 0, pos: IVec3::new(10 * (k % 3), 3 * (k / 3), 0) }).collect();
        let kinds = vec![MACHINES.of(id("wooden power pole")).unwrap().kind; 6];
        let rows = [(0, 1, 10.0), (1, 2, 10.0), (3, 4, 10.0), (4, 5, 10.0)];
        assert_eq!(networks_of(&cells, &kinds, &rows).len(), 2);
        let across = [&rows[..], &[(2, 5, 3.0)]].concat();
        assert_eq!(networks_of(&cells, &kinds, &across).len(), 1);
    }

    /// [draft] The cost of a long pole line (docs/perf-debt.md): 2,000 poles strung in a chain and a lamp beside every tenth, the network
    /// found and its graph set up once per edit, by each cell's own span list. Printed.
    #[test]
    fn a_line_of_2000_poles_costs_what_perf_debt_says() {
        let mut at: Vec<(i32, i32, &str)> = (0..2000).map(|x| (x * 20, 0, "wooden power pole")).collect();
        at.extend((0..200).map(|k| (k * 200, 1, "pole transformer")));
        let cells: Vec<Block> = at.iter().map(|&(x, y, _)| Block { body: 1, face: 0, pos: IVec3::new(x, y, 0) }).collect();
        let kinds: Vec<Kind> = at.iter().map(|a| MACHINES.of(id(a.2)).unwrap().kind).collect();
        let spans: Vec<(usize, usize, f64)> = (0..1999).map(|i| (i, i + 1, 20.0)).collect();
        let t = std::time::Instant::now();
        let nets = networks_of(&cells, &kinds, &spans);
        let found = t.elapsed().as_secs_f64() * 1e6;
        let t = std::time::Instant::now();
        let g = Graph::tapped(&cells, &kinds, &[], &spans);
        let built = t.elapsed().as_secs_f64() * 1e6;
        eprintln!("2,000 poles, 1,999 spans, 200 transformers: {found:.0} us found, {built:.0} us the graph ({} nodes, {} edges)", g.nodes, g.edges.len());
        assert!(nets.len() == 1 && g.edges.len() == 2199 && built < 200_000.0);
    }

    /// The cost of a network of about 1,000 cable cells with rings (docs/perf-debt.md): ten lines of 100 m joined by
    /// five rungs, a lamp at every tenth metre, a panel at the corner: found, its graph set up, one solve. Printed.
    #[test]
    fn a_network_of_1000_cables_costs_what_perf_debt_says() {
        let mut at: Vec<(i32, i32, &str)> = Vec::new();
        for y in (0..20).step_by(2) {
            at.extend((0..100).map(|x| (x, y, if x % 10 == 5 { "electric lamp" } else { "copper cable" })));
        }
        for y in (1..19).step_by(2) {
            at.extend([0, 24, 49, 74, 99].map(|x| (x, y, "copper cable")));
        }
        at[0].2 = "solar panel";
        let cells: Vec<Block> = at.iter().map(|&(x, y, _)| Block { body: 1, face: 0, pos: IVec3::new(x, y, 0) }).collect();
        let kinds: Vec<Kind> = at.iter().map(|a| MACHINES.of(id(a.2)).unwrap().kind).collect();
        let t = std::time::Instant::now();
        let nets = networks(&cells);
        let found = t.elapsed().as_secs_f64() * 1e6;
        let t = std::time::Instant::now();
        let g = Graph::new(&cells, &kinds);
        let built = t.elapsed().as_secs_f64() * 1e6;
        let power: Vec<f64> = (0..g.nodes).map(|k| if k == 0 { 6000.0 } else { -60.0 }).collect();
        let t = std::time::Instant::now();
        let flow = g.solve(&power);
        let solved = t.elapsed().as_secs_f64() * 1e6;
        let lost: f64 = g.edges.iter().zip(&flow).map(|(e, f)| e.loss(*f)).sum();
        eprintln!("{} cells, {} nodes, {} edges, {} rings: {found:.0} us found, {built:.0} us the graph, {solved:.0} us a solve, {lost:.1} W lost", cells.len(), g.nodes, g.edges.len(), g.rings.len());
        assert!(nets.len() == 1 && g.rings.len() == 36 && built < 200_000.0);
    }

    /// The cost of a field of 200 trackers on Luna (docs/perf-debt.md): each one's look at the sun, and their network
    /// found. Printed; held only loosely here (a test build).
    #[test]
    fn a_field_of_200_panels_costs_what_perf_debt_says() {
        let mut w = World::new(256, crate::bodies::moon_columns(256), 1);
        let s = to_sun(&w, 1);
        let at = w.air_over_ground(1, s);
        let cells: Vec<Block> = (0..200).map(|i| Block { pos: at.pos + IVec3::new(i % 20, i / 20, 0), ..at }).collect();
        for &c in &cells {
            w.set_block(c, id("solar tracker"));
        }
        let t = std::time::Instant::now();
        let lit = cells.iter().filter(|&&c| sunlight(&w, c).2).count();
        let look = t.elapsed().as_secs_f64() * 1e6;
        let t = std::time::Instant::now();
        let nets = networks(&cells).len();
        let net = t.elapsed().as_secs_f64() * 1e6;
        eprintln!("200 panels: {look:.0} us to look at the sun ({:.1} us each, {lit} lit), {net:.0} us for their {nets} network(s)", look / 200.0);
        assert!(lit > 0 && nets == 1 && look < 200_000.0, "{look} us");
    }

    /// Silicon gives all it is rated for in Terra's sun and cooks near the sun, so at Mercury (6.7 times the light) a panel is hardly
    /// better than at home; the solar dish takes all of it.
    #[test]
    fn silicon_cooks_near_the_sun_and_the_solar_dish_does_not() {
        let of = |n: &str| MACHINES.of(BLOCKS.id(n)).unwrap();
        let (home, near) = (crate::world::S0, crate::world::S0 / 0.387f64.powi(2));
        let gain = |n: &str| of(n).watts(near, 1.0, true) / of(n).watts(home, 1.0, true);
        assert!(heat_share(home) == 1.0 && heat_share(0.0) == 1.0 && (0.1..0.3).contains(&heat_share(near)), "{}", heat_share(near));
        assert!((0.7..1.6).contains(&gain("solar tracker")), "{}", gain("solar tracker"));
        assert!((gain("solar dish") - 6.68).abs() < 0.05, "{}", gain("solar dish"));
        assert!((8000.0..10_000.0).contains(&of("solar dish").watts(near, 0.1, true)), "it turns to the sun");
    }
}
