//! Airships (ADR 0612; the developer, 2026-12-23, after Create: Aeronautics): a bag of a player's own blocks, closed at its top and sides and
//! open below, with a burner under the opening and a deck joined to it. It flies as a ship does (crates/server/src/ships.rs: one body, gathered
//! by its wheel, settling back into blocks); this is what differs: how much air the bag holds (`bag`), and how that lifts it (`Float::step`).
//! Hot air rises, so a bag fills from its top down: a cell holds it when no way sideways or up leads out from it. A few holes only leak.
//! The numbers are data/airships.toml's. The pilot asks for up, down or neither, and the burner does the rest.
use crate::same::Same;
use crate::blocks::BLOCKS;
use crate::rigid::Rigid;
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::LazyLock;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub block: String,
    #[serde(default)]
    pub heats: f64,
    #[serde(default)]
    pub fills: bool,
    #[serde(default)]
    pub pushes: f64,
    #[serde(default)]
    pub turns: u32,
    #[serde(default)]
    pub draws: f64,
    #[serde(default)]
    pub wire: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Airships {
    pub hot: f64,
    pub hydrogen: f64,
    pub heat: f64,
    pub loses: f64,
    pub hole: f64,
    pub sinks: f64,
    pub climbs: f64,
    pub drag: f64,
    pub tank: f64,
    pub part: Vec<Part>,
}

impl Airships {
    pub fn parse(text: &str) -> Result<Airships, String> {
        let a: Airships = toml::from_str(text).map_err(|e| e.to_string())?;
        if [a.hot, a.hydrogen, a.heat, a.loses, a.hole, a.sinks, a.climbs, a.drag, a.tank].iter().any(|v| !(v.is_finite() && *v > 0.0)) {
            return Err("every number is over 0".into());
        }
        for (k, p) in a.part.iter().enumerate() {
            if BLOCKS.placeable().all(|d| d.name != p.block) || a.part[..k].iter().any(|q| q.block == p.block) {
                return Err(format!("airship part '{}': a known block, once", p.block));
            }
            if [p.heats, p.pushes, p.draws].iter().any(|v| !v.is_finite() || *v < 0.0) || (p.turns > 0) != (p.draws > 0.0) || p.wire && p.turns == 0 {
                return Err(format!("airship part '{}': its numbers are 0 or more, and what turns propellers draws power for it", p.block));
            }
        }
        Ok(a)
    }

    /// Block `m`'s row, whichever way it is turned.
    pub fn of(&self, m: u16) -> Option<&Part> {
        let name = &BLOCKS.get(BLOCKS.get(m)?.upright())?.name;
        self.part.iter().find(|p| p.block == *name)
    }
}

pub static AIRSHIPS: LazyLock<Airships> = LazyLock::new(|| Airships::parse(include_str!("../../../data/airships.toml")).unwrap_or_else(|e| panic!("data/airships.toml: {e}")));

/// The lines of an airship's checklist about the whole of it and about its bag. No ship's list has either and every airship's has one, so the
/// client knows whose list it is.
pub const WHOLE: &str = "Airship";
pub const BAG: &str = "Bag";

/// The seat an airship is flown from: a ship's helm (data/ships.toml) that asks for a bag, not for engines and a launch pad.
pub const WHEEL: &str = "airship wheel";

pub fn is_wheel(m: u16) -> bool {
    static IDS: LazyLock<Vec<u16>> = LazyLock::new(|| BLOCKS.placeable().filter(|d| BLOCKS.get(d.upright()).is_some_and(|u| u.name == WHEEL)).map(|d| d.id).collect());
    IDS.contains(&m)
}

/// Whether `m` is balloon cloth, of any colour: it is sewn to the cloth it touches corner to corner too, as a round bag's steps do.
pub fn is_cloth(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.name.ends_with("balloon cloth"))
}

/// The steps to the cells that touch one along an edge.
pub const EDGES: [IVec3; 12] = [
    IVec3::new(1, 1, 0), IVec3::new(1, -1, 0), IVec3::new(-1, 1, 0), IVec3::new(-1, -1, 0),
    IVec3::new(1, 0, 1), IVec3::new(1, 0, -1), IVec3::new(-1, 0, 1), IVec3::new(-1, 0, -1),
    IVec3::new(0, 1, 1), IVec3::new(0, 1, -1), IVec3::new(0, -1, 1), IVec3::new(0, -1, -1),
];

/// Whether `m` keeps its place in a chest of fuel or tanks that whoever is aboard may fill in flight.
pub fn is_fed(m: u16) -> bool {
    AIRSHIPS.of(m).is_some_and(|p| p.heats > 0.0 || p.fills || p.turns > 0 && !p.wire)
}

/// Whether hot air stays behind block `m`: a whole cell of something solid. (A fence, a door or a machine lets it by.)
fn wall(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.solid && d.model.is_none())
}

/// Terra's air at the sea's level, kg/m3: what the numbers of data/airships.toml hold in.
const AIR_KG: f64 = 1.225;
/// Air thicker than this many times Terra's lifts no more (Venus's is fifty times as thick).
const THICKEST: f64 = 1.5;
/// A bag whose holes are more than this share of its cloth holds nothing. A hole in its top counts `TOP` times.
const HOLES: f64 = 0.08;
const TOP: f64 = 3.0;
/// The bag ends over the layers whose holes are more than this share of their walls: there its side is shorter, and air runs out under it.
const EDGE: f64 = 0.2;
/// The share of the bag's air its vent lets out, or its valve in, a second.
const VENT: f64 = 0.15;
const FILL: f64 = 0.1;
/// The seconds the pilot's computer takes to come to an asked speed, and the hardest it pushes for it, m/s2.
const EASE: f64 = 1.0;
const HARD: f64 = 2.0;
/// Asked up it climbs at most this fast, and down at that, slower the nearer the ground, m/s.
pub const RISE: f64 = 5.0;
pub const SINK: f64 = 3.5;
/// Backwards a propeller pushes this share of its push.
const BACK: f64 = 0.6;
/// An airship lifts this much more than it weighs, or it does not take off.
pub const SPARE: f64 = 1.08;

/// What the closed top of a craft holds: its cells of air over a burner or a valve, m3, and its holes, m2 (one in the top `TOP` times).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bag {
    pub volume: f64,
    pub leaks: f64,
}

/// The air held by the closed tops of `body` that have one of `under` below them, straight up through open cells.
pub fn bag(body: &Rigid, under: &[IVec3]) -> Bag {
    let mut out = Bag::default();
    for (cells, leaks) in held(body) {
        let fed = under.iter().any(|u| (1..body.dims.z - u.z).map(|h| *u + IVec3::Z * h).take_while(|c| !wall(body.cell(*c))).any(|c| cells.contains(&c)));
        if fed {
            out.volume += cells.len() as f64;
            out.leaks += leaks;
        }
    }
    out
}

/// Each space of `body` that holds hot air: its cells and its holes.
///
/// From the top layer down, open cells that touch are one space, and it holds while the faces it has to the outside, sideways and up, are few
/// beside its walls. A cell is inside when a wall stands somewhere over it and on its four sides, one of the five let go: so a hole does not
/// make the sky part of the bag. (In a closed one all five are there, whatever its shape.)
pub fn held(body: &Rigid) -> Vec<(HashSet<IVec3>, f64)> {
    let d = body.dims;
    let at = |c: IVec3| (c.x + d.x * (c.y + d.y * c.z)) as usize;
    let within = |c: IVec3| c.cmpge(IVec3::ZERO).all() && c.cmplt(d).all();
    let walls: Vec<bool> = body.cells.iter().map(|m| wall(*m)).collect();
    // how many of the five ways out of each cell meet no wall
    let mut open = vec![0u8; walls.len()];
    for way in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z] {
        let axis = way.abs();
        let long = d.dot(axis);
        let rest = d - axis * (long - 1);
        for i in 0..rest.x * rest.y * rest.z {
            let from = IVec3::new(i % rest.x, i / rest.x % rest.y, i / (rest.x * rest.y));
            let mut met = false;
            for k in 0..long {
                // (from the far end back)
                let k = if way.element_sum() > 0 { long - 1 - k } else { k };
                let c = at(from + axis * k);
                met |= walls[c];
                open[c] += !met as u8;
            }
        }
    }
    let inside = |c: IVec3| within(c) && !walls[at(c)] && open[at(c)] <= 1;
    const SIDES: [IVec3; 5] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z];
    // a cell's holes and walls
    let faces = |c: IVec3| {
        SIDES.iter().fold((0.0, 0.0), |(l, w), s| {
            let (n, one) = (c + *s, if *s == IVec3::Z { TOP } else { 1.0 });
            if within(n) && walls[at(n)] { (l, w + 1.0) } else if inside(n) { (l, w) } else { (l + one, w) }
        })
    };
    // each space so far: its holes, its walls, and the floors down to which its parts hold (a cell of each)
    struct Space {
        up: usize,
        leaks: f64,
        walls: f64,
        holds: Vec<IVec3>,
        /// How well closed it is down to there (`EDGE`).
        best: f64,
    }
    let mut spaces: Vec<Space> = Vec::new();
    let mut of = vec![usize::MAX; walls.len()];
    fn root(s: &mut [Space], mut i: usize) -> usize {
        while s[i].up != i {
            s[i].up = s[s[i].up].up;
            i = s[i].up;
        }
        i
    }
    for z in (0..d.z).rev() {
        let layer: Vec<IVec3> = (0..d.x * d.y).map(|i| IVec3::new(i % d.x, i / d.x, z)).filter(|c| inside(*c)).collect();
        for &c in &layer {
            let (leaks, walls) = faces(c);
            let mut me = spaces.len();
            spaces.push(Space { up: me, leaks, walls, holds: Vec::new(), best: 0.0 });
            of[at(c)] = me;
            for n in [c - IVec3::X, c - IVec3::Y, c + IVec3::Z].into_iter().filter(|n| inside(*n)) {
                let o = root(&mut spaces, of[at(n)]);
                if o != me {
                    let s = std::mem::replace(&mut spaces[me], Space { up: o, leaks: 0.0, walls: 0.0, holds: Vec::new(), best: 0.0 });
                    spaces[o].leaks += s.leaks;
                    spaces[o].walls += s.walls;
                    spaces[o].holds.extend(s.holds);
                    spaces[o].best += s.best;
                    me = o;
                }
            }
        }
        for &c in &layer {
            let r = root(&mut spaces, of[at(c)]);
            let s = &mut spaces[r];
            let closed = EDGE * s.walls - s.leaks;
            if s.leaks <= HOLES * s.walls && closed >= s.best {
                (s.holds, s.best) = (vec![c], closed);
            }
        }
    }
    let floors: Vec<IVec3> = spaces.iter().enumerate().filter(|(i, s)| s.up == *i).flat_map(|(_, s)| s.holds.iter().copied()).collect();
    floors
        .into_iter()
        .map(|from| {
            let (mut cells, mut todo, mut leaks) = (HashSet::from([from]), vec![from], 0.0);
            while let Some(c) = todo.pop() {
                leaks += faces(c).0;
                todo.extend(SIDES.iter().chain([&IVec3::NEG_Z]).map(|s| c + *s).filter(|n| n.z >= from.z && inside(*n) && cells.insert(*n)));
            }
            (cells, leaks)
        })
        .collect()
}

/// What an airship is made of, as it flies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rig {
    pub bag: Bag,
    /// What its blocks weigh, kg.
    pub kg: f64,
    /// What its burners give, W.
    pub heats: f64,
    pub valves: u32,
    /// The propellers along its nose, and the push of all, N.
    pub props: u32,
    pub pushes: f64,
}

/// The share of Terra's air at the sea's level that air of density `rho` lifts as.
pub fn thick(rho: f64) -> f64 {
    (rho / AIR_KG).clamp(0.0, THICKEST)
}

impl Rig {
    /// The most it lifts in air of density `rho`, kg: `hydrogen` in the bag, or hot air.
    pub fn lifts(&self, rho: f64, hydrogen: bool) -> f64 {
        self.bag.volume * thick(rho) * if hydrogen { AIRSHIPS.hydrogen } else { AIRSHIPS.hot }
    }

    /// The watts it takes to keep the bag as hot as holds it up in air of density `rho`.
    pub fn holding(&self, rho: f64) -> f64 {
        (AIRSHIPS.loses * self.bag.volume + self.bag.leaks * AIRSHIPS.hole * AIRSHIPS.heat) * (self.kg / self.lifts(rho, false).max(1.0)).min(1.0)
    }
}

/// What is in the bag: how hot its air is, 0 to 1, and the hydrogen in it and in the valve's opened tank, m3.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Float {
    pub hot: f64,
    pub gas: f64,
    pub store: f64,
}

/// What is asked of it: up or down (1 to -1), and along its nose (1 to -1) with the share of its propellers that something turns.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ask {
    pub rise: f64,
    pub fwd: f64,
    pub turned: f64,
    /// Its fires have fuel and air to burn it in.
    pub fire: bool,
    pub nose: DVec3,
}

impl Float {
    /// `dt` seconds on at velocity `v`, where `a` says it is: the bag heated, filled or let out as far as it takes to come to the asked climb, and what lifts,
    /// drags and pushes it. The heat burnt, J.
    pub fn step(&mut self, r: &Rig, v: &mut DVec3, a: &crate::ship::Around, ask: &Ask, dt: f64) -> f64 {
        let n = &*AIRSHIPS;
        let (g, k, vol) = (a.g.length().max(1e-6), thick(a.rho), r.bag.volume);
        let climb = v.dot(a.up);
        let want = if ask.rise < 0.0 { ask.rise * (0.5 + a.ground.max(0.0) * 0.06).min(SINK) } else { ask.rise * RISE };
        // (its cloth holds back a fall as a parachute, and a climb less: each at its full lift's weight)
        // (a torn bag still hangs over its load as one: at least the load's own weight)
        let whole = (n.hot * vol).max(r.kg) * g;
        // (under 1 m/s as thick air holds a feather, so that a small drift dies away)
        let held = |c: f64| -whole * c * c.abs().max(1.0) / if c < 0.0 { n.sinks * n.sinks } else { n.climbs * n.climbs };
        // (hanging still it is only balanced: what hunts for the last centimetre a second wastes gas)
        let still = ask.rise == 0.0 && climb.abs() < 0.15;
        let need = if still { r.kg } else { r.kg + (r.kg * ((want - climb) / EASE).clamp(-HARD, HARD) - held(climb)) / g };
        self.gas = self.gas.min(vol);
        let mut burnt = 0.0;
        if vol > 0.0 && k > 0.0 {
            let drain = r.bag.leaks * n.hole / vol;
            let room = vol - self.gas;
            if r.heats > 0.0 {
                let to = ((need - n.hydrogen * k * self.gas) / (n.hot * k * room).max(1e-9)).clamp(0.0, 1.0);
                let whole = n.heat * vol;
                let loss = (n.loses * vol + drain * whole) * self.hot;
                let most = if ask.fire { r.heats } else { 0.0 };
                let power = if to > self.hot { (loss + (to - self.hot) * whole / 0.5).min(most) } else { loss.min(most) * (to >= self.hot - 0.01) as u8 as f64 };
                burnt = power * dt;
                self.hot = (self.hot + (power - loss) / whole * dt).clamp(0.0, 1.0);
                if to < self.hot {
                    self.hot = (self.hot - VENT * dt).max(to);
                }
            } else {
                self.hot = (self.hot - (n.loses / n.heat + drain) * self.hot * dt).max(0.0);
                let to = ((need - n.hot * k * self.hot * room) / (n.hydrogen * k)).clamp(0.0, vol);
                // (what is a thousandth off is left)
                if to > self.gas + 1e-3 * vol && r.valves > 0 {
                    let gives = (FILL * vol * dt).min(to - self.gas).min(self.store);
                    (self.gas, self.store) = (self.gas + gives, self.store - gives);
                } else if to < self.gas - 1e-3 * vol {
                    self.gas = (self.gas - VENT * vol * dt).max(to);
                }
            }
            self.gas = (self.gas - drain * self.gas * dt).max(0.0);
        }
        let lift = k * (n.hot * self.hot * (vol - self.gas) + n.hydrogen * self.gas) * g;
        let fall = (climb + (lift - r.kg * g) / r.kg * dt) / (1.0 - held(climb) * climb.signum() / climb.abs().max(1e-6) / r.kg * dt);
        // across, the wind takes it along and the propellers push it through the air
        let level = |d: DVec3| d - a.up * d.dot(a.up);
        let (mut over, wind) = (level(*v), level(a.wind));
        let push = r.pushes * ask.turned * if ask.fwd < 0.0 { ask.fwd * BACK } else { ask.fwd };
        over += level(ask.nose).normalize_or_zero() * (push / r.kg * dt);
        let grip = n.drag * vol.powf_same(2.0 / 3.0) * (a.rho / AIR_KG) * (over - wind).length().max(1.0) / r.kg * dt;
        over = (over + wind * grip) / (1.0 + grip);
        *v = over + a.up * fall;
        burnt
    }
}

/// What the bag tells the pilot beside the helm's numbers (`ship::Helm`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// How full the bag is of what lifts it, percent.
    pub full: u8,
    pub hydrogen: bool,
    /// The seconds its fires burn on what is in them, holding it up; None: nothing to burn.
    pub left: Option<f32>,
    pub leaks: bool,
    /// Its propellers, and how many of them something turns now.
    pub props: u8,
    pub turned: u8,
    pub ground: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ship::Around;

    /// A body of `dims`, each cell by `f`.
    fn craft(dims: IVec3, f: impl Fn(IVec3) -> Option<&'static str>) -> Rigid {
        let cells = (0..dims.x * dims.y * dims.z).map(|i| f(IVec3::new(i % dims.x, i / dims.x % dims.y, i / (dims.x * dims.y))).map_or(0, |n| BLOCKS.id(n))).collect();
        let mut b = crate::rigid::Bodies::default();
        let id = b.spawn(dims, cells, DVec3::ZERO, glam::DQuat::IDENTITY, false);
        b.get(id).unwrap().clone()
    }

    /// A box of cloth 11 x 9 x 8 over a burner, the proposal's 9 x 7 x 7 of air inside, but for the cells `holes`.
    fn boxed(holes: &[IVec3]) -> Rigid {
        craft(IVec3::new(11, 9, 10), |c| {
            if c == IVec3::new(5, 4, 0) {
                return Some("balloon burner");
            }
            let side = c.x == 0 || c.x == 10 || c.y == 0 || c.y == 8 || c.z == 9;
            (c.z >= 2 && side && !holes.contains(&c)).then_some("balloon cloth")
        })
    }
    const BURNER: [IVec3; 1] = [IVec3::new(5, 4, 0)];

    #[test]
    fn a_closed_top_holds_its_air_and_nothing_else() {
        assert_eq!(bag(&boxed(&[]), &BURNER), Bag { volume: 441.0, leaks: 0.0 });
        assert_eq!(bag(&boxed(&[]), &[]).volume, 0.0, "nothing heats it");
        // a side that ends higher lets the air under its edge out
        let short = craft(IVec3::new(11, 9, 10), |c| {
            let side = c.x == 0 || c.x == 10 && c.z >= 5 || c.y == 0 || c.y == 8 || c.z == 9;
            if c == BURNER[0] { Some("balloon burner") } else { (c.z >= 2 && side).then_some("balloon cloth") }
        });
        assert_eq!(bag(&short, &BURNER), Bag { volume: 9.0 * 7.0 * 4.0, leaks: 0.0 });
        // open at the top, or turned over, it holds nothing
        let up = craft(IVec3::new(7, 7, 12), |c| if c == IVec3::new(3, 3, 0) { Some("balloon burner") } else { (c.z >= 2 && (c.x % 6 == 0 || c.y % 6 == 0)).then_some("balloon cloth") });
        assert_eq!(bag(&up, &[IVec3::new(3, 3, 0)]).volume, 0.0);
    }

    /// A ball holds what is over its mouth, every cell of it closed in.
    #[test]
    fn a_round_bag_holds_what_is_over_its_mouth() {
        let mid = DVec3::new(6.5, 6.5, 8.5);
        let r = |c: IVec3| (c.as_dvec3() + 0.5).distance(mid);
        let ball = craft(IVec3::new(13, 13, 15), |c| if c == IVec3::new(6, 6, 0) { Some("balloon burner") } else { (r(c) <= 6.5 && r(c) > 5.4 && c.z >= 4).then_some("balloon cloth") });
        let b = bag(&ball, &[IVec3::new(6, 6, 0)]);
        let air = (0..13 * 13 * 15).map(|i| IVec3::new(i % 13, i / 13 % 13, i / 169)).filter(|c| r(*c) <= 5.4 && c.z >= 4).count();
        assert_eq!((b.volume, b.leaks), (air as f64, 0.0));
    }

    /// A hole or two leak, a torn bag holds nothing.
    #[test]
    fn a_hole_leaks_and_a_tear_lets_go() {
        let side = bag(&boxed(&[IVec3::new(0, 4, 5)]), &BURNER);
        // (the hole's own cell holds air too)
        assert_eq!((side.volume, side.leaks), (442.0, 1.0));
        let top = bag(&boxed(&[IVec3::new(5, 4, 9)]), &BURNER);
        assert_eq!((top.volume, top.leaks), (442.0, 3.0));
        let torn: Vec<IVec3> = (1..10).flat_map(|x| (1..8).map(move |y| IVec3::new(x, y, 9))).filter(|c| (c.x + c.y) % 2 == 0).collect();
        assert_eq!(bag(&boxed(&torn), &BURNER).volume, 0.0);
    }

    fn low(h: f64) -> Around {
        Around { g: DVec3::Z * -19.62, up: DVec3::Z, high: h, ground: h, rho: 1.225, wind: DVec3::ZERO, round: false, rot: glam::DQuat::IDENTITY }
    }
    fn rig() -> Rig {
        Rig { bag: Bag { volume: 441.0, leaks: 0.0 }, kg: 34e3, heats: 2e6, valves: 0, props: 0, pushes: 0.0 }
    }

    /// From cold it lifts off within half a minute, climbs while asked, hangs when let go, and comes down softly.
    #[test]
    fn it_climbs_hangs_and_lands_by_its_burner() {
        let (r, mut f, mut v, mut h) = (rig(), Float::default(), DVec3::ZERO, 0.0f64);
        let mut fly = |f: &mut Float, rise: f64, s: f64| {
            let mut heat = 0.0;
            for _ in 0..(s * 20.0) as usize {
                heat += f.step(&r, &mut v, &low(h), &Ask { rise, fire: true, ..Default::default() }, 0.05);
                h += v.z * 0.05;
                if h <= 0.0 {
                    (h, v.z) = (0.0, v.z.max(0.0));
                }
            }
            (h, v.z, heat / s)
        };
        let (h0, _, _) = fly(&mut f, 1.0, 30.0);
        assert!(h0 > 1.0, "off the ground: {h0}, {f:?}");
        let (h1, v1, _) = fly(&mut f, 1.0, 30.0);
        assert!(h1 > h0 + 60.0 && (v1 - RISE).abs() < 1.0, "{h1} m, {v1} m/s");
        fly(&mut f, 0.0, 10.0);
        let (h2, ..) = fly(&mut f, 0.0, 1.0);
        let (h3, v3, watts) = fly(&mut f, 0.0, 60.0);
        println!("hangs at {h3:.1} m, {v3:.3} m/s, {:.0} kW: a log lasts {:.0} s", watts / 1e3, 37e6 / watts);
        assert!((h3 - h2).abs() < 1.0 && (watts / r.holding(1.225) - 1.0).abs() < 0.1, "{h2} to {h3}, {watts}");
        let mut last = 0.0;
        while h > 0.0 {
            f.step(&r, &mut v, &low(h), &Ask { rise: -1.0, fire: true, ..Default::default() }, 0.05);
            last = v.z;
            h += v.z * 0.05;
        }
        assert!(last > -1.5, "touches at {last}");
    }

    /// With its fire out it sinks slower than a landing that hurts, holes or not.
    #[test]
    fn with_no_fire_it_sinks_and_never_drops() {
        let r = Rig { bag: Bag { volume: 441.0, leaks: 6.0 }, ..rig() };
        let (mut f, mut v) = (Float { hot: 0.8, ..Default::default() }, DVec3::ZERO);
        let mut worst = 0.0f64;
        for _ in 0..6000 {
            f.step(&r, &mut v, &low(300.0), &Ask::default(), 0.05);
            worst = worst.min(v.z);
        }
        assert!(worst > -5.5 && worst < -3.0, "{worst}");
    }

    /// Hydrogen holds it up on no fuel at all; let down it gives gas up, and climbs again on what its tanks still hold.
    #[test]
    fn hydrogen_holds_it_up_for_nothing() {
        let r = Rig { heats: 0.0, valves: 1, ..rig() };
        let (mut f, mut v, mut h) = (Float { store: 600.0, ..Default::default() }, DVec3::ZERO, 0.0f64);
        let mut fly = |f: &mut Float, rise: f64, s: f64| {
            for _ in 0..(s * 20.0) as usize {
                f.step(&r, &mut v, &low(h), &Ask { rise, ..Default::default() }, 0.05);
                h = (h + v.z * 0.05).max(0.0);
            }
            h
        };
        assert!(fly(&mut f, 1.0, 60.0) > 100.0);
        let was = fly(&mut f, 0.0, 10.0);
        let all = f.gas + f.store;
        let h = fly(&mut f, 0.0, 600.0);
        assert!((h - was).abs() < 30.0 && f.gas + f.store > all - 10.0, "{was} to {h}, {all} to {f:?}");
    }

    /// Still, it goes with the wind; a propeller gives it a speed of its own through that wind.
    #[test]
    fn it_drifts_with_the_wind_and_steers_through_it() {
        let wind = DVec3::new(5.0, 0.0, 0.0);
        let r = Rig { props: 1, pushes: 30e3, ..rig() };
        let run = |ask: Ask| {
            let (mut f, mut v) = (Float { hot: 0.77, ..Default::default() }, DVec3::ZERO);
            for _ in 0..6000 {
                f.step(&r, &mut v, &Around { wind, ..low(300.0) }, &ask, 0.05);
            }
            v
        };
        assert!((run(Ask { fire: true, ..Default::default() }) - wind).length() < 0.6);
        let v = run(Ask { fire: true, fwd: 1.0, turned: 1.0, nose: DVec3::Y, ..Default::default() });
        println!("{v}");
        assert!((v.x - 5.0).abs() < 0.6 && (8.0..14.0).contains(&v.y), "{v}");
        assert!(run(Ask { fire: true, fwd: 1.0, nose: DVec3::Y, ..Default::default() }).y.abs() < 0.1, "nothing turns it");
    }
}
