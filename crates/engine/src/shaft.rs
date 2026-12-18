//! Shafts (networks.md "Shafts and cogs: one speed per network"; ADR 0374): the parts of
//! `data/shafts.toml` joined along their axles are one network, rigid, so it has one unknown, its speed. Each tick
//! its wheels' torque at that speed (the stream pushing their paddles) and its boilers' (ADR 0384), less its
//! working loads' and every part's
//! friction, over its inertia, is the change in speed. An overloaded line slows everything on it; a flywheel is
//! inertia. Work is conserved: in = used + friction + the change in spin energy.
//! A step gear (ADR 0402) turns one end of its line faster than the other, so each part has a `ratio` to the network's speed
//! and gives its torque and inertia through it; a ring of gears that cannot agree is jammed.
//! shortcut: networks are found again by a flood after an edit (as `power`'s are), not the shared graph of
//! networks.md; no network across a face seam; it never turns backwards.
use crate::blocks::{Registry, BLOCKS};
use crate::world::Block;
use glam::IVec3;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Water's density, kg/m3.
const RHO: f64 = 1000.0;
/// Manning's roughness of a natural channel, s/m^(1/3) (clean, winding: 0.03 to 0.04).
const MANNING_N: f64 = 0.035;
/// The flattest fall a stream's speed is worked out for (a lake's outflow reads 0).
const MIN_FALL: f64 = 1e-4;

/// What a part does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Paddles of `width` m, reaching at most `dip` m into the stream, at `radius` m from the axle.
    Wheel { radius: f64, width: f64, dip: f64 },
    Shaft,
    /// A shaft that stands: joins up and down.
    Upright,
    /// Toothed wheels in a frame (ADR 0398): joins shafts on its six sides, all at one speed.
    Gearbox,
    /// A step gear: the end its turn points to turns `ratio` times as fast as the other, with so much less torque.
    Step { ratio: f64 },
    /// A conveyor (`belt`): joins on its four sides, all at one speed, and carries what is on it.
    Belt,
    /// A driven rail (`rail`): joins on its four sides, and pulls the carts on it.
    Rail,
    /// A portable boiler's piston: with steam up, `torque` N m standing, falling evenly to nothing at `speed` rad/s.
    Engine { torque: f64, speed: f64 },
    /// Takes `torque` N m while it works; full rate at `speed` rad/s. One that `follows` its speed (a generator's back-EMF, ADR 0434)
    /// takes its torque times its rate, nothing standing.
    Load { torque: f64, speed: f64, follows: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub block: u16,
    pub kind: Kind,
    pub inertia: f64,
    pub friction: f64,
    /// An engine whose axle stands, joining up and down (the electric motor stood up, ADR 0488).
    pub up: bool,
}

impl Part {
    /// An axle (a wheel, a shaft, a boiler with its shaft through it): it joins only along its turn's grid axis.
    pub fn axle(&self) -> bool {
        !matches!(self.kind, Kind::Load { .. } | Kind::Gearbox | Kind::Upright | Kind::Belt | Kind::Rail)
    }

    /// A machine the shaft drives: its model lies along the way it is joined (`links::turn`).
    pub fn load(&self) -> bool {
        matches!(self.kind, Kind::Load { .. })
    }

    /// The wheel's torque at `omega` rad/s in water of speed `v` m/s and depth `depth` m: the force on its paddles in
    /// the stream (rho A (v - u)|v - u|, A its width times the depth up to its dip, u the paddles' speed) times the
    /// radius. Past the stream's speed it brakes. 0 for any other part.
    pub fn torque(&self, omega: f64, v: f64, depth: f64) -> f64 {
        match self.kind {
            Kind::Wheel { radius, width, dip } => {
                let rel = v - omega * radius;
                RHO * width * depth.clamp(0.0, dip) * rel * rel.abs() * radius
            }
            _ => 0.0,
        }
    }
}

pub struct Parts {
    pub rows: Vec<Part>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    block: String,
    kind: String,
    inertia: f64,
    friction: f64,
    radius: Option<f64>,
    width: Option<f64>,
    dip: Option<f64>,
    torque: Option<f64>,
    speed: Option<f64>,
    ratio: Option<f64>,
    follows: Option<bool>,
    upright: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    part: Vec<Row>,
}

impl Parts {
    /// The rows of `text` against the blocks of `reg`: every block known and a part once, each kind with its own
    /// numbers and no other's, every number finite, the inertia and the kind's numbers over 0, the friction 0 or more.
    pub fn parse(text: &str, reg: &Registry) -> Result<Parts, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut rows: Vec<Part> = Vec::new();
        for r in f.part {
            let who = format!("part '{}'", r.block);
            let block = reg.placeable().find(|d| d.name == r.block).map(|d| d.id).ok_or(format!("{who}: no block '{}'", r.block))?;
            let pos = |v: Option<f64>, what: &str| match v {
                Some(x) if x.is_finite() && x > 0.0 => Ok(x),
                _ => Err(format!("{who}: {what} is a number over 0")),
            };
            let (wheel, load) = (r.radius.is_some() || r.width.is_some() || r.dip.is_some(), r.torque.is_some() || r.speed.is_some());
            if r.follows.is_some() && r.kind != "load" {
                return Err(format!("{who}: only a load follows its speed"));
            }
            if r.upright.is_some() && r.kind != "engine" {
                return Err(format!("{who}: only an engine stands upright (an upright shaft is its own kind)"));
            }
            if r.ratio.is_some() != (r.kind == "step") {
                return Err(format!("{who}: a step gear has a ratio, and no other part"));
            }
            let kind = match r.kind.as_str() {
                "wheel" if !load => Kind::Wheel { radius: pos(r.radius, "radius")?, width: pos(r.width, "width")?, dip: pos(r.dip, "dip")? },
                "shaft" if !load && !wheel => Kind::Shaft,
                "upright" if !load && !wheel => Kind::Upright,
                "gearbox" if !load && !wheel => Kind::Gearbox,
                "belt" if !load && !wheel => Kind::Belt,
                "rail" if !load && !wheel => Kind::Rail,
                "step" if !load && !wheel => Kind::Step { ratio: pos(r.ratio, "ratio")? },
                "engine" if !wheel => Kind::Engine { torque: pos(r.torque, "torque")?, speed: pos(r.speed, "speed")? },
                "load" if !wheel => Kind::Load { torque: pos(r.torque, "torque")?, speed: pos(r.speed, "speed")?, follows: r.follows.unwrap_or(false) },
                "wheel" | "shaft" | "upright" | "gearbox" | "belt" | "rail" | "step" | "engine" | "load" => return Err(format!("{who}: a number another kind of part has")),
                k => return Err(format!("{who}: no kind '{k}' (wheel, shaft, upright, gearbox, belt, rail, step, engine, load)")),
            };
            if !(r.friction.is_finite() && r.friction >= 0.0) {
                return Err(format!("{who}: friction is a number, 0 or more"));
            }
            if rows.iter().any(|o| o.block == block) {
                return Err(format!("{who}: a block that is a part twice"));
            }
            rows.push(Part { block, kind, inertia: pos(Some(r.inertia), "inertia")?, friction: r.friction, up: r.upright == Some(true) });
        }
        Ok(Parts { rows })
    }

    /// The part block `id` is: its own row, or the row of the block its turned twin drops.
    pub fn of(&self, id: u16) -> Option<&Part> {
        let base = BLOCKS.get(id).map_or(id, |d| d.upright());
        self.rows.iter().find(|p| p.block == base)
    }
}

pub static SHAFTS: LazyLock<Parts> = LazyLock::new(|| Parts::parse(include_str!("../../../data/shafts.toml"), &BLOCKS).unwrap_or_else(|e| panic!("data/shafts.toml: {e}")));

/// The grid step along block `id`'s axle (its turn's, `edit::TURNS`; a step gear's towards its fast end), for an axle or an
/// upright shaft; None for a load, a belt or a gearbox.
pub fn axis(id: u16) -> Option<IVec3> {
    let p = SHAFTS.of(id)?;
    let turn = BLOCKS.get(id).map_or(0, |d| d.turn as usize);
    let t = crate::edit::TURNS[if matches!(p.kind, Kind::Step { .. }) { turn } else { turn % 2 }];
    match p.kind {
        _ if p.up => Some(IVec3::Z),
        Kind::Upright => Some(IVec3::Z),
        _ => p.axle().then_some(IVec3::new(t[0], t[1], 0)),
    }
}

/// How fast the end of part `id` towards `d` turns, for the part's own speed: 1, but at a step gear's fast end.
fn end(id: u16, d: IVec3) -> f64 {
    match SHAFTS.of(id).map(|p| p.kind) {
        Some(Kind::Step { ratio }) if axis(id) == Some(d) => ratio,
        _ => 1.0,
    }
}

/// Whether part `id` joins a neighbour one grid step `d` away: an axle along its axle, a load or a belt on its four sides, a gearbox on all six.
pub fn joins(id: u16, d: IVec3) -> bool {
    match axis(id) {
        Some(a) => a == d || a == -d,
        None => SHAFTS.of(id).is_some_and(|p| d.z == 0 || p.kind == Kind::Gearbox),
    }
}

/// Whether parts `a` and `b`, one grid step `d` from `a`, are joined: each one joins that way (anything not a part,
/// nothing). The networks' rule, and `links::linked`'s for shafts.
pub fn linked(a: u16, b: u16, d: IVec3) -> bool {
    // (a formed multiblock's engine and its loads, the steel boiler and its generators, are joined inside only, `networks`: no shaft runs
    // on out of them, ADR 0434, 0455)
    let inside = |x: u16| crate::multiblocks::formed(x).is_some() && matches!(SHAFTS.of(x).map(|p| p.kind), Some(Kind::Load { .. } | Kind::Engine { .. }));
    joins(a, d) && joins(b, -d) && !inside(a) && !inside(b)
}

/// The networks of `cells` (each a part's cell and block): groups joined along their axles, on one body's face, as
/// indices into `cells`, each sorted, in the order of their first cell; with each its speed for its network's 1, the first's. A ring
/// whose step gears do not agree cannot turn: 0 for all of it, as one geared more than `GEARED` to one.
pub fn networks(cells: &[(Block, u16)]) -> Vec<Vec<(usize, f64)>> {
    let at: HashMap<Block, usize> = cells.iter().enumerate().map(|(k, &(b, _))| (b, k)).collect();
    // (a formed multiblock's shaft parts turn with its heart wherever they stand on it: its works join them inside, ADR 0452)
    let mut inside: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, &(b, m)) in cells.iter().enumerate() {
        let Some((p, t, true)) = crate::multiblocks::heart(m) else { continue };
        for j in p.cells(t).filter_map(|(d, _)| at.get(&Block { pos: b.pos + d, ..b }).copied()).filter(|&j| j != i && crate::multiblocks::formed(cells[j].1).is_some()) {
            inside.entry(i).or_default().push(j);
            inside.entry(j).or_default().push(i);
        }
    }
    let mut ratio: Vec<Option<f64>> = vec![None; cells.len()];
    let mut out = Vec::new();
    for k in 0..cells.len() {
        if ratio[k].is_some() {
            continue;
        }
        ratio[k] = Some(1.0);
        let (mut net, mut todo, mut jammed) = (vec![k], vec![k], false);
        while let Some(i) = todo.pop() {
            let (b, m) = cells[i];
            let beside = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z].into_iter().filter_map(|d| {
                let &j = at.get(&Block { pos: b.pos + d, ..b })?;
                linked(m, cells[j].1, d).then(|| (j, end(m, d) / end(cells[j].1, -d)))
            });
            for (j, geared) in beside.chain(inside.get(&i).into_iter().flatten().map(|&j| (j, 1.0))) {
                let r = ratio[i].unwrap_or(1.0) * geared;
                // (gears in a row past `GEARED`, up or down: too stiff to turn)
                jammed |= !(1.0 / GEARED..=GEARED).contains(&r);
                match ratio[j] {
                    None => {
                        ratio[j] = Some(r.clamp(1.0 / GEARED, GEARED));
                        net.push(j);
                        todo.push(j);
                    }
                    Some(o) => jammed |= (o / r - 1.0).abs() > 1e-6,
                }
            }
        }
        net.sort_unstable();
        out.push(net.into_iter().map(|j| (j, if jammed { 0.0 } else { ratio[j].unwrap_or(1.0) })).collect());
    }
    out
}

/// A stream's speed and depth, m/s and m, from its flow per metre of width `q` (m2/s) and its surface's fall `fall`
/// (m a metre), by Manning's formula for a wide channel: v = h^(2/3) S^(1/2) / n with q = v h, so
/// h = (q n / S^(1/2))^(3/5). Still water (no flow) is (0, 0).
pub fn stream(q: f64, fall: f64) -> (f64, f64) {
    if !(q > 0.0) {
        return (0.0, 0.0);
    }
    let h = (q * MANNING_N / fall.abs().max(MIN_FALL).sqrt()).powf(0.6);
    (q / h, h)
}

/// What a network's parts are in one step: each wheel's stream (speed and depth), the share of its full steam each engine has (0..1,
/// ADR 0430), and the share of its torque each load takes (0..1: a machine at work all of it, a dynamo the share its network asks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Now {
    Wheel { v: f64, depth: f64 },
    Shaft,
    Engine { steam: f64 },
    Load { share: f64 },
    /// A windmill's rotor on its bearing ([draft], server `wind`): its torque standing, N m, falling evenly to none at its runaway speed
    /// `run`, rad/s; and its own inertia about its axle, kg m2, the line's too. Its drive is taken at the step's end, as a following
    /// load's, so a big rotor on a light line settles at its speed instead of overshooting it.
    Wind { torque: f64, run: f64, inertia: f64 },
}

/// A rotor's drive at `omega` (its own speed): `torque` falling evenly to none at `run`.
fn wind(torque: f64, run: f64, omega: f64) -> f64 {
    if run > 0.0 { torque * (1.0 - omega / run).max(0.0) } else { 0.0 }
}

/// One step's work, J: put in by the wheels and engines, used by the working loads, lost to friction, and gone into the spin
/// (negative as it slows). in = used + friction + spin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ledger {
    pub put: f64,
    pub used: f64,
    pub friction: f64,
    pub spin: f64,
}

impl Ledger {
    pub fn add(&mut self, o: Ledger) {
        (self.put, self.used, self.friction, self.spin) = (self.put + o.put, self.used + o.used, self.friction + o.friction, self.spin + o.spin);
    }
}

/// Each part's drive at `omega`, N m at the line's speed (its torque times its ratio): a wheel's or an engine's, none for the rest.
pub fn drives(omega: f64, parts: &[(&Part, Now, f64)]) -> Vec<f64> {
    parts.iter().map(|(p, n, r)| r * match (p.kind, n) {
        (_, Now::Wheel { v, depth }) => p.torque(omega * r, *v, *depth),
        (Kind::Engine { torque, speed }, Now::Engine { steam }) => torque * steam.clamp(0.0, 1.0) * (1.0 - omega * r / speed).max(0.0),
        (_, Now::Wind { torque, run, .. }) => wind(*torque, *run, omega * r),
        _ => 0.0,
    }).collect()
}

/// One network's step of `dt` s from `omega` rad/s: its parts, what each is now and its ratio to the network's speed (`parts`; all 0,
/// jammed, it stands). The wheels' torque at
/// this speed, less the working loads' and the friction (which hold it still while the wheels give less), over the
/// summed inertia. Returns the new speed and the step's work. The powers are taken at the step's mean speed, so the
/// ledger is exact: (drive - resist) dt times that mean is the change in 1/2 I w^2.
pub fn step(omega: f64, parts: &[(&Part, Now, f64)], dt: f64) -> (f64, Ledger) {
    let inertia: f64 = parts.iter().map(|(p, n, r)| (p.inertia + if let Now::Wind { inertia, .. } = n { *inertia } else { 0.0 }) * r * r).sum();
    if parts.is_empty() || !(inertia > 0.0) {
        return (0.0, Ledger::default());
    }
    let drive: f64 = drives(omega, parts).iter().sum();
    let load: f64 = parts.iter().map(|(p, n, r)| r * match (p.kind, n) {
        (Kind::Load { torque, speed, follows }, Now::Load { share }) => share.clamp(0.0, 1.0) * if follows { torque * (omega * r / speed).min(1.0) } else { torque },
        _ => 0.0,
    }).sum();
    // what the following loads take more for each rad/s gained within the step: taken at its end, so many of them on a light shaft settle
    // instead of throwing it to and fro each step (the review: three generators gave 7500 W out of a boiler's 3000)
    let stiff: f64 = parts.iter().map(|(p, n, r)| match (p.kind, n) {
        (Kind::Load { torque, speed, follows: true }, Now::Load { share }) => r * r * share.clamp(0.0, 1.0) * torque / speed,
        _ => 0.0,
    }).sum();
    // and what a rotor gives less for each rad/s gained: its drive taken at the step's end too (the review: a rotor 23 m across on a
    // bearing's inertia went 0 to 62 rad/s in a tick and gave 370 kW of the wind's 215)
    let slope: f64 = parts.iter().map(|(_, n, r)| match n {
        Now::Wind { torque, run, .. } if *run > 0.0 && omega * r < *run => r * r * torque / run,
        _ => 0.0,
    }).sum();
    let friction: f64 = parts.iter().map(|p| p.0.friction * p.2).sum();
    let resist = load + friction;
    // standing, it starts only once the drive passes what holds it
    if omega <= 0.0 && drive <= resist {
        return (0.0, Ledger::default());
    }
    let next = omega + (drive - resist) / (inertia + (stiff + slope) * dt) * dt;
    if next >= 0.0 {
        let mean = 0.5 * (omega + next);
        let l = Ledger { put: (drive - slope * (next - omega)) * mean * dt, used: (load + stiff * (next - omega)) * mean * dt, friction: friction * mean * dt, spin: 0.5 * inertia * (next * next - omega * omega) };
        return (next, l);
    }
    // it stops within the step: the time to stop, at the mean speed omega / 2 over it; the rest of the step stands
    let t = omega * inertia / (resist - drive);
    let mean = 0.5 * omega;
    (0.0, Ledger { put: drive * mean * t, used: load * mean * t, friction: friction * mean * t, spin: -0.5 * inertia * omega * omega })
}

/// Each part's share of a step's work `l` from `omega` to `next` over `dt`, W: an engine's its drive at the step's mean speed, a
/// rotor's (`Now::Wind`) too, less the drive it gave up within the step (its drive taken at the step's end, `step`), which is its alone;
/// none for the rest. A step that stopped within it is shared by the drives.
pub fn shares(omega: f64, next: f64, parts: &[(&Part, Now, f64)], l: &Ledger, dt: f64) -> Vec<f64> {
    let d = drives(omega, parts);
    let all: f64 = d.iter().sum();
    let mean = 0.5 * (omega + next);
    let wind: f64 = parts.iter().zip(&d).filter(|((_, n, _), _)| matches!(n, Now::Wind { .. })).map(|(_, x)| *x).sum();
    let rest = l.put / dt - all * mean;
    let by = if wind > 0.0 && next > 0.0 { wind } else { all };
    parts.iter().zip(&d).map(|((_, n, _), x)| {
        let ours = if wind > 0.0 && next > 0.0 { matches!(n, Now::Wind { .. }) } else { true };
        if all > 0.0 { x * mean + if ours { rest * x / by } else { 0.0 } } else { 0.0 }
    }).collect()
}

/// How fast the parts of a network turning at `omega` are shown (ADR 0402), in steps of a doubling: 0 stands, `LEVEL1` is as a model's
/// clip was made. `parts`: each one's ratio and its level before. One choice for the whole network, so a part that joins turns with it, kept until
/// the speed is well past the half way to the next, so a line near it does not waver.
pub fn levels(omega: f64, parts: &[(f64, u8)]) -> Vec<u8> {
    let x = (omega / CLIP).log2() + LEVEL1 as f64;
    // (an end of the scale tells nothing of the line's speed)
    let was = parts.iter().find(|p| p.0 > 0.0 && (2..LEVELS).contains(&p.1)).map(|p| p.1 as f64 - p.0.log2());
    let base = was.filter(|k| (x - k).abs() < 0.7).unwrap_or(x.round());
    parts.iter().map(|&(r, _)| if omega * r < SHOWN { 0 } else { (base + r.log2()).round().clamp(1.0, LEVELS as f64) as u8 }).collect()
}

/// The share of its clip's speed level `l` plays at.
pub fn pace(l: u8) -> f64 {
    if l == 0 { 0.0 } else { 2f64.powi(l as i32 - LEVEL1 as i32) }
}

/// The speed a part is drawn turning at, rad/s, or faster; the one a clip is drawn at its own pace for (most machines' full rate).
const SHOWN: f64 = 0.05;
const CLIP: f64 = 0.55;
/// The most one part of a network is geared to another.
const GEARED: f64 = 1024.0;
pub const LEVEL1: u8 = 3;
pub const LEVELS: u8 = 7;

/// The share of its full rate a working load runs at, at `omega`: its speed's share of its own, at most 1.
pub fn rate(p: &Part, omega: f64) -> f64 {
    match p.kind {
        Kind::Load { speed, .. } => (omega / speed).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(n: &str) -> &'static Part {
        SHAFTS.of(BLOCKS.id(n)).unwrap_or_else(|| panic!("no part {n}"))
    }

    /// The shipped rows read, a turned twin is its row's part, and bad rows are refused.
    #[test]
    fn the_data_file_reads_and_bad_rows_are_refused() {
        assert!(matches!(part("water wheel").kind, Kind::Wheel { .. }) && part("water wheel").axle());
        assert_eq!(part("wooden shaft").kind, Kind::Shaft);
        assert!(matches!(part("crusher").kind, Kind::Load { .. }) && !part("crusher").axle());
        assert_eq!(SHAFTS.of(BLOCKS.id("wooden shaft 1")), Some(part("wooden shaft")));
        assert_eq!(SHAFTS.of(BLOCKS.id("water wheel 1")), Some(part("water wheel")));
        assert!(SHAFTS.of(BLOCKS.id("stone")).is_none());
        let row = |kind: &str, more: &str| format!("[[part]]\nblock = \"stone\"\nkind = \"{kind}\"\ninertia = 1.0\nfriction = 0.0\n{more}\n");
        for (text, says) in [
            (row("wheel", "radius = 1.0\nwidth = 1.0"), "dip"),
            (row("wheel", "radius = 1.0\nwidth = 1.0\ndip = 1.0\ntorque = 3.0"), "another kind"),
            (row("load", "torque = 1.0"), "speed"),
            (row("load", "torque = -1.0\nspeed = 1.0"), "torque"),
            (row("shaft", "radius = 1.0"), "another kind"),
            (row("gearbox", "torque = 1.0\nspeed = 1.0"), "another kind"),
            (row("engine", "torque = 1.0"), "speed"),
            (row("engine", "torque = 1.0\nspeed = 1.0\ndip = 1.0"), "another kind"),
            (row("cog", ""), "no kind 'cog'"),
            (format!("{}{}", row("shaft", ""), row("shaft", "")), "twice"),
            (row("shaft", "").replace("inertia = 1.0", "inertia = 0.0"), "inertia"),
            (row("shaft", "").replace("friction = 0.0", "friction = -1.0"), "friction"),
            ("[[part]]\nblock = \"spoon\"\nkind = \"shaft\"\ninertia = 1.0\nfriction = 0.0\n".to_string(), "no block 'spoon'"),
        ] {
            let e = Parts::parse(&text, &BLOCKS).err().unwrap_or_default();
            assert!(e.contains(says), "{text}: {e}");
        }
    }

    /// Manning's speed: a brisk stream (2 m2/s a metre on a fall of 1 in 1000) runs about a metre a second, over a metre
    /// and a half deep; q = v h holds; still water and a flat fall give nothing silly.
    #[test]
    fn a_stream_runs_by_its_flow_and_fall() {
        let (v, h) = stream(2.0, 0.001);
        assert!((1.0..1.6).contains(&v) && (1.3..2.0).contains(&h), "v {v} h {h}");
        assert!((v * h - 2.0).abs() < 1e-9);
        assert_eq!(stream(0.0, 0.01), (0.0, 0.0));
        let (v0, _) = stream(2.0, 0.0);
        assert!(v0.is_finite() && v0 > 0.0 && v0 < v, "a flat fall is the slowest, {v0}");
        // steeper is faster
        assert!(stream(2.0, 0.01).0 > v);
    }

    /// A wheel's torque is greatest standing, nothing at the stream's speed, braking past it; its power peaks near a
    /// third of the stream's speed (an undershot wheel's best).
    #[test]
    fn a_wheel_gives_most_torque_standing_and_most_power_at_a_third() {
        let w = part("water wheel");
        let Kind::Wheel { radius, .. } = w.kind else { unreachable!() };
        let (v, depth) = (1.2, 1.5);
        assert!(w.torque(0.0, v, depth) > w.torque(0.3, v, depth));
        assert!(w.torque(v / radius, v, depth).abs() < 1e-9);
        assert!(w.torque(2.0 * v / radius, v, depth) < 0.0);
        let best = (1..200).map(|k| k as f64 * 0.01 * v / radius).max_by(|a, b| (w.torque(*a, v, depth) * a).total_cmp(&(w.torque(*b, v, depth) * b))).unwrap();
        assert!((best * radius / v - 1.0 / 3.0).abs() < 0.02, "best at {}", best * radius / v);
        // shallow water pushes less; deeper than its dip, no more
        assert!(w.torque(0.0, v, 0.3) < w.torque(0.0, v, 1.0));
        assert_eq!(w.torque(0.0, v, 5.0), w.torque(0.0, v, 1.0));
    }

    fn up(x: i32, y: i32, z: i32, n: &str) -> (Block, u16) {
        (Block { body: 0, face: 0, pos: IVec3::new(x, y, 10 + z) }, BLOCKS.id(n))
    }

    /// A heavy rotor's drive on a light line (a windmill's, `Now::Wind`): it climbs to its runaway speed without passing it, its power in
    /// any step is never more than its best (a quarter of torque x runaway), and the ledger balances; its own inertia slows the climb.
    #[test]
    fn a_rotor_on_a_light_line_never_overshoots_or_gives_more_than_its_best() {
        let (b, g) = (part("windmill bearing"), part("wooden shaft"));
        let climb = |inertia: f64| {
            let parts = [(b, Now::Wind { torque: 120_000.0, run: 7.0, inertia }, 1.0), (g, Now::Shaft, 1.0)];
            let (mut w, mut sum, mut most, mut first) = (0.0f64, Ledger::default(), 0.0f64, 0.0);
            for k in 0..20 * 120 {
                let (o, l) = step(w, &parts, 1.0 / 20.0);
                assert!(o <= 7.0, "past its runaway: {o}");
                most = most.max(l.put * 20.0 / (120_000.0 * 7.0 / 4.0));
                sum.add(l);
                if k == 0 {
                    first = o;
                }
                w = o;
            }
            assert!((sum.put - sum.used - sum.friction - sum.spin).abs() < 1e-6 * sum.put.max(1.0), "{sum:?}");
            assert!(most <= 1.0 + 1e-9, "a step's power {most} of its best");
            (first, w)
        };
        let (light, heavy) = (climb(0.0), climb(20_000.0));
        assert!(light.1 > 6.5 && heavy.1 > 6.5, "it runs up near its runaway: {light:?} {heavy:?}");
        assert!(heavy.0 < light.0 / 10.0, "a heavy rotor climbs slower: {light:?} {heavy:?}");
    }

    /// A steam engine beside a windmill on one line is paid for its own drive only: the rotor's drive taken at the step's end is the
    /// rotor's alone (the review: it was split among the line's engines by their drives).
    #[test]
    fn an_engine_beside_a_rotor_is_paid_for_its_own_drive() {
        let (b, wm) = (part("portable boiler"), part("windmill bearing"));
        let parts = [(b, Now::Engine { steam: 1.0 }, 1.0), (wm, Now::Wind { torque: 120_000.0, run: 7.0, inertia: 20_000.0 }, 1.0)];
        let (w0, dt) = (1.0, 1.0 / 20.0);
        let (w, l) = step(w0, &parts, dt);
        let got = shares(w0, w, &parts, &l, dt);
        let d = drives(w0, &parts);
        assert!((got[0] - d[0] * 0.5 * (w0 + w)).abs() < 1e-9, "the boiler's own: {got:?}");
        assert!((got.iter().sum::<f64>() - l.put / dt).abs() < 1e-6, "all of the step's work: {got:?} {}", l.put / dt);
    }

    /// A step gear's far end turns twice as fast, two of them four times, one set the other way back again; with all the work balanced a
    /// boiler too weak to start a load straight starts it geared down. A ring that asks two speeds of one shaft is jammed.
    #[test]
    fn a_step_gear_trades_speed_for_torque() {
        let t = |x: i32, y: i32| crate::edit::TURNS.iter().position(|t| *t == [x, y]).unwrap();
        let gear = |x: i32, y: i32| match t(x, y) { 0 => "step gear".to_string(), k => format!("step gear {k}") };
        let along = if t(1, 0) % 2 == 0 { "wooden shaft" } else { "wooden shaft 1" };
        let line = [cell(0, 0, along), cell(1, 0, &gear(1, 0)), cell(2, 0, along), cell(3, 0, &gear(1, 0)), cell(4, 0, along), cell(5, 0, &gear(-1, 0)), cell(6, 0, along)];
        // (a step gear's own speed is its slow end's)
        assert_eq!(networks(&line)[0].iter().map(|p| p.1).collect::<Vec<_>>(), [1.0, 1.0, 2.0, 2.0, 4.0, 2.0, 2.0]);
        // two gearboxes at each end, a gear on one side and a shaft on the other
        let ring = |g: String| [cell(0, 0, "gearbox"), cell(1, 0, &g), cell(2, 0, "gearbox"), cell(0, 1, "gearbox"), cell(1, 1, along), cell(2, 1, "gearbox")];
        assert!(networks(&ring(gear(1, 0)))[0].iter().all(|p| p.1 == 0.0), "jammed");
        assert!(networks(&ring(along.into()))[0].iter().all(|p| p.1 == 1.0));
        // a row of gears too long for any number, either way along
        for way in [1, -1] {
            let row: Vec<_> = (0..1200).map(|x| cell(x, 0, &gear(way, 0))).collect();
            assert!(networks(&row)[0].iter().all(|p| p.1 == 0.0));
        }
        let (b, g, c) = (part("portable boiler"), part("step gear"), part("crusher"));
        let run = |r: f64| {
            let mut parts = vec![(b, Now::Engine { steam: 1.0 }, 1.0), (g, Now::Shaft, r.min(1.0))];
            parts.extend([(c, Now::Load { share: 1.0 }, r); 4]);
            let mut sum = Ledger::default();
            let w = (0..20 * 200).fold(0.0, |w, _| {
                let (o, l) = step(w, &parts, 1.0 / 20.0);
                sum.add(l);
                o
            });
            assert!((sum.put - sum.used - sum.friction - sum.spin).abs() < 1e-6 * sum.put.max(1.0), "{sum:?}");
            w * r
        };
        assert!(run(1.0) == 0.0 && run(0.5) > 0.2, "four crushers: straight {}, geared down {}", run(1.0), run(0.5));
        assert_eq!(step(1.0, &[(b, Now::Engine { steam: 1.0 }, 0.0)], 0.05), (0.0, Ledger::default()));
    }

    /// The pace a part is shown at doubles with its speed, and holds near the half way.
    #[test]
    fn a_pace_holds_near_its_edge() {
        let level = |w: f64, was: u8| levels(w, &[(1.0, was)])[0];
        assert_eq!((level(0.0, 3), level(0.55, 0), level(1.1, 0), level(0.27, 0)), (0, LEVEL1, LEVEL1 + 1, LEVEL1 - 1));
        assert_eq!((level(0.8, LEVEL1), level(0.8, LEVEL1 + 1), level(1.0, LEVEL1)), (LEVEL1, LEVEL1 + 1, LEVEL1 + 1));
        // a part that joins takes its line's pace, geared or not, whichever is first
        assert_eq!(levels(0.72, &[(1.0, 0), (1.0, LEVEL1 + 1), (2.0, 0)]), [LEVEL1 + 1, LEVEL1 + 1, LEVEL1 + 2]);
        assert_eq!((level(1e9, 0), pace(LEVEL1), pace(LEVEL1 + 1), pace(0)), (LEVELS, 1.0, 2.0, 0.0));
    }

    fn cell(x: i32, y: i32, n: &str) -> (Block, u16) {
        (Block { body: 0, face: 0, pos: IVec3::new(x, y, 10) }, BLOCKS.id(n))
    }

    /// Axles join along their axle only: a shaft along x joins the wheel and the crusher in line, not a shaft lying
    /// beside it, nor one across it; a crusher takes a shaft on any of its four sides, nothing over it.
    #[test]
    fn parts_join_along_their_axles() {
        let (sx, sy) = ("wooden shaft", "wooden shaft 1");
        let ax = |n: &str| axis(BLOCKS.id(n)).unwrap();
        assert!(ax(sx).y == 0 && ax(sy).x == 0, "turn 0 runs along one grid axis, turn 1 the other");
        // the shaft whose axle runs along x, and the one across
        let (along, across) = if ax(sx).x != 0 { (sx, sy) } else { (sy, sx) };
        let cells = vec![
            cell(0, 0, if ax("water wheel").x != 0 { "water wheel" } else { "water wheel 1" }),
            cell(1, 0, along),
            cell(2, 0, along),
            cell(3, 0, "crusher"),
            cell(1, 1, along),  // beside the line, along x: not joined (a shaft along x has no side)
            cell(3, 1, across), // on the crusher's side, along y: joined
            cell(2, -1, across), // across the line's shaft: not joined
            (Block { body: 0, face: 0, pos: IVec3::new(3, 0, 11) }, BLOCKS.id("crusher")), // on top: not joined
        ];
        let nets = networks(&cells);
        assert_eq!(nets[0], [0, 1, 2, 3, 5].map(|k| (k, 1.0)), "{nets:?}");
        assert_eq!(nets.len(), 4, "{nets:?}");
    }

    /// ADR 0434, 0455: the steel boiler and its generators are joined inside only: no shaft runs on out of either, whichever way it
    /// lies; its outlet takes one on any face, and so does a dynamo, no multiblock's piece, on its four sides.
    #[test]
    fn a_formed_boiler_takes_a_shaft_at_its_outlets_only() {
        let id = |n: &str| BLOCKS.id(n);
        for (d, shaft) in ["wooden shaft", "wooden shaft 1"].map(|n| (axis(id(n)).unwrap(), id(n))) {
            for m in ["steel boiler", "steel boiler 1", "boiler generator"] {
                assert!(part(m).load() || matches!(part(m).kind, Kind::Engine { .. }));
                assert!(!linked(id(m), shaft, d) && !linked(shaft, id(m), -d), "{m}");
            }
            assert!(linked(id("boiler outlet"), shaft, d) && linked(id("dynamo"), shaft, d));
        }
        assert!(SHAFTS.of(id("steel boiler interface")).is_none(), "not formed, no part of a shaft");
    }

    /// The review: any number of generators on one boiler settle and share its power, never more work than its engine gives.
    #[test]
    fn many_generators_share_one_boiler() {
        let (b, g) = (part("steel boiler"), part("boiler generator"));
        for n in 1..=24 {
            let mut parts = vec![(b, Now::Engine { steam: 1.0 }, 1.0)];
            parts.extend((0..n).map(|_| (g, Now::Load { share: 1.0 }, 1.0)));
            let mut w = 0.0;
            for _ in 0..4000 {
                w = step(w, &parts, 0.05).0;
            }
            for _ in 0..40 {
                let (next, l) = step(w, &parts, 0.05);
                assert!(next > 0.0 && (next / w - 1.0).abs() < 1e-3, "{n}: {w} then {next} rad/s");
                assert!(l.used <= l.put && l.put / 0.05 <= 3001.0, "{n}: {l:?}");
                w = next;
            }
        }
    }

    /// ADR 0434: the boiler's generator follows its speed (its torque times its rate, nothing standing), so a boiler at 40 % of its
    /// steam, whose 3200 N m standing never passes a plain load of its 3960 N m, starts it and turns it at a share of its speed.
    #[test]
    fn a_following_load_starts_under_a_weak_engine() {
        let (b, g) = (part("steel boiler"), part("boiler generator"));
        let Kind::Load { torque, speed, .. } = g.kind else { panic!("{g:?}") };
        let plain = Part { kind: Kind::Load { torque, speed, follows: false }, ..g.clone() };
        let run = |load: &Part| {
            let parts = [(b, Now::Engine { steam: 0.4 }, 1.0), (load, Now::Load { share: 1.0 }, 1.0)];
            (0..2000).fold(0.0, |w, _| step(w, &parts, 0.05).0)
        };
        assert_eq!(run(&plain), 0.0, "a plain load holds it still");
        let w = run(g);
        assert!(w > 0.2 && w < speed, "following: {w} rad/s");
    }

    /// A gearbox joins a shaft's end on each of its four sides, so a line goes round a corner and branches: what is
    /// joined to it on either way turns as one network. A shaft lying past its side is not joined. An upright shaft on it goes up to another.
    #[test]
    fn a_gearbox_turns_a_corner_and_branches() {
        let id = |n: &str| BLOCKS.id(n);
        assert_eq!((part("gearbox").kind, axis(id("gearbox"))), (Kind::Gearbox, None));
        let (along, across) = if axis(id("wooden shaft")).unwrap().x != 0 { ("wooden shaft", "wooden shaft 1") } else { ("wooden shaft 1", "wooden shaft") };
        let cells = vec![
            cell(0, 0, along),
            cell(1, 0, "gearbox"),
            cell(1, 1, across),  // round the corner
            cell(1, 2, "crusher"),
            cell(1, -1, across), // the other way
            cell(2, 0, "gearbox"), // straight on, into a second one
            cell(2, 1, along),   // past the second one's side: not joined
            up(1, 0, 1, "upright shaft"),
            up(1, 0, 2, "upright shaft"),
            up(1, 0, 3, "gearbox"),
            up(0, 0, 3, along),
            up(0, 0, 2, "upright shaft"), // under a shaft that lies: not joined
        ];
        let nets: Vec<Vec<usize>> = networks(&cells).into_iter().map(|n| n.into_iter().map(|p| p.0).collect()).collect();
        assert_eq!(nets, [vec![0, 1, 2, 3, 4, 5, 7, 8, 9, 10], vec![6], vec![11]]);
    }

    /// The upright electric motor (ADR 0488) joins up and down only: under an upright shaft it turns the gearbox on top and the crusher beside
    /// that; a crusher beside the motor itself is not joined.
    #[test]
    fn an_upright_electric_motor_drives_a_standing_shaft() {
        let cells = vec![up(0, 0, 0, "electric motor upright"), up(0, 0, 1, "upright shaft"), up(0, 0, 2, "gearbox"), up(1, 0, 2, "crusher"), up(1, 0, 0, "crusher")];
        let nets: Vec<Vec<usize>> = networks(&cells).into_iter().map(|n| n.into_iter().map(|p| p.0).collect()).collect();
        assert_eq!(nets, [vec![0, 1, 2, 3], vec![4]]);
        assert!(matches!(part("electric motor upright").kind, Kind::Engine { .. }));
    }

    /// The portable boiler runs a crusher and a sawmill on one line at about full rate, two machines as it should.
    #[test]
    fn a_boiler_runs_a_crusher_and_a_sawmill() {
        let parts = [(part("portable boiler"), Now::Engine { steam: 1.0 }, 1.0), (part("gearbox"), Now::Shaft, 1.0), (part("crusher"), Now::Load { share: 1.0 }, 1.0), (part("sawmill"), Now::Load { share: 1.0 }, 1.0)];
        let w = (0..20 * 120).fold(0.0, |w, _| step(w, &parts, 1.0 / 20.0).0);
        assert!(rate(part("crusher"), w) == 1.0 && rate(part("sawmill"), w) > 0.9, "{w}");
    }

    /// A wheel in a stream spins a crusher up to where its torque meets the crusher's and the friction, and the work
    /// balances every step: what the wheel put in is what the crusher used, the friction took and the spin holds. A
    /// second crusher on the line slows it; a stream too weak to beat what holds it never starts it.
    #[test]
    fn a_wheel_turns_a_crusher_and_the_work_balances() {
        let (w, s, c) = (part("water wheel"), part("wooden shaft"), part("crusher"));
        let (v, depth) = stream(2.0, 0.002);
        let run = |crushers: usize, v: f64| {
            let mut parts = vec![(w, Now::Wheel { v, depth }, 1.0), (s, Now::Shaft, 1.0), (s, Now::Shaft, 1.0)];
            parts.extend(std::iter::repeat_n((c, Now::Load { share: 1.0 }, 1.0), crushers));
            let (mut omega, mut sum) = (0.0, Ledger::default());
            for _ in 0..60 * 60 {
                let (o, l) = step(omega, &parts, 1.0 / 60.0);
                assert!((l.put - l.used - l.friction - l.spin).abs() < 1e-9 * l.put.abs().max(1.0), "{l:?}");
                sum.add(l);
                omega = o;
            }
            (omega, sum)
        };
        let (one, sum) = run(1, v);
        assert!(one > 0.0 && (sum.put - sum.used - sum.friction - sum.spin).abs() < 1e-6 * sum.put, "{one} {sum:?}");
        // at rest: the wheel's torque is what holds it
        let Kind::Load { torque, .. } = c.kind else { unreachable!() };
        let hold = torque + w.friction + 2.0 * s.friction + c.friction;
        assert!((w.torque(one, v, depth) - hold).abs() < 1.0, "settled at {one}: {} against {hold}", w.torque(one, v, depth));
        let (two, _) = run(2, v);
        assert!(two < one, "two crushers {two}, one {one}");
        assert_eq!(run(1, 0.3).0, 0.0, "a slow stream does not start it");
        // a brisk stream runs it at its full rate; a gentle one (half a cubic metre a second a metre) at a share
        let (gentle, _) = run(1, stream(0.5, 0.001).0);
        assert!(rate(c, one) == 1.0 && (0.05..0.95).contains(&rate(c, gentle)), "{} {}", rate(c, one), rate(c, gentle));
    }

    /// The portable boiler (ADR 0384): with steam up it runs two crushers at full rate and not three, never past
    /// its own speed with none, at half its steam not two, and without steam it starts nothing and brakes nothing but by its friction.
    #[test]
    fn a_boiler_runs_two_crushers_and_never_runs_away() {
        let (b, s, c) = (part("portable boiler"), part("wooden shaft"), part("crusher"));
        assert!(b.axle() && SHAFTS.of(BLOCKS.id("portable boiler 1")) == Some(b), "its shaft runs through it, either way");
        let Kind::Engine { speed, .. } = b.kind else { panic!("{b:?}") };
        let run = |crushers: usize, steam: f64, from: f64| {
            let mut parts = vec![(b, Now::Engine { steam }, 1.0), (s, Now::Shaft, 1.0)];
            parts.extend(std::iter::repeat_n((c, Now::Load { share: 1.0 }, 1.0), crushers));
            (0..20 * 120).fold(from, |w, _| {
                let (o, l) = step(w, &parts, 1.0 / 20.0);
                assert!((l.put - l.used - l.friction - l.spin).abs() < 1e-9 * l.put.abs().max(1.0), "{l:?}");
                assert!(o <= speed.max(from), "{o}");
                o
            })
        };
        assert_eq!(rate(c, run(2, 1.0, 0.0)), 1.0);
        assert!(rate(c, run(3, 1.0, 0.0)) < 1.0);
        // (half its steam, half its torque: two are too many, ADR 0430)
        assert!(rate(c, run(2, 0.5, 0.0)) < 1.0 && run(0, 0.5, 0.0) > 0.0);
        assert!(run(0, 1.0, 0.0) > 0.9 * speed);
        assert_eq!((run(1, 0.0, 0.0), run(0, 0.0, 1.0)), (0.0, 0.0));
    }

    /// Water gone from under a turning wheel: it brakes to a stop, the spin it held lost to the friction and the load,
    /// and the ledger balances through the step it stops in.
    #[test]
    fn a_line_with_no_stream_runs_down_and_stops() {
        let (w, c) = (part("water wheel"), part("crusher"));
        let parts = [(w, Now::Wheel { v: 0.0, depth: 0.0 }, 1.0), (c, Now::Load { share: 1.0 }, 1.0)];
        let mut omega = 1.0;
        let mut steps = 0;
        while omega > 0.0 {
            let (o, l) = step(omega, &parts, 1.0 / 60.0);
            assert!((l.put - l.used - l.friction - l.spin).abs() < 1e-9, "{l:?}");
            omega = o;
            steps += 1;
            assert!(steps < 6000, "never stopped");
        }
    }

    /// Electric motor ([draft]): an engine whose steam is its power share. At full share it runs a crusher, the bellows and a conveyor
    /// at full rate; at half share the line settles where half its torque at that speed meets the crusher's and the friction.
    #[test]
    fn an_electric_motor_turns_a_line_by_its_power_share() {
        let (m, c, b, v) = (part("electric motor"), part("crusher"), part("bellows"), part("conveyor"));
        let Kind::Engine { torque, speed } = m.kind else { panic!("{m:?}") };
        let run = |share: f64, loads: &[&Part]| {
            let mut parts = vec![(m, Now::Engine { steam: share }, 1.0), (v, Now::Shaft, 1.0)];
            parts.extend(loads.iter().map(|p| (*p, Now::Load { share: 1.0 }, 1.0)));
            (0..20 * 120).fold(0.0, |w, _| step(w, &parts, 0.05).0)
        };
        let w = run(1.0, &[c, b]);
        assert!(rate(c, w) == 1.0 && rate(b, w) == 1.0 && w >= CLIP, "full share: {w} rad/s");
        let Kind::Load { torque: load, .. } = c.kind else { panic!() };
        let resist = load + m.friction + c.friction + v.friction;
        let want = speed * (1.0 - resist / (0.5 * torque));
        let w = run(0.5, &[c]);
        assert!((w - want).abs() < 1e-3, "half share: {w} rad/s, the rule's {want}");
    }

    /// [draft] A steel shaft turned true on ball bearings loses a tenth of an oak axle's friction or less.
    #[test]
    fn a_steel_shaft_on_bearings_loses_little() {
        let f = |n: &str| SHAFTS.of(BLOCKS.id(n)).unwrap().friction;
        assert!(f("steel shaft") <= f("wooden shaft") / 10.0 && f("steel shaft 1") == f("steel shaft"));
    }
}
