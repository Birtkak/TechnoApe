//! Shafts (networks.md "Shafts and cogs: one speed per network"; ADR 0374): the parts of
//! `data/shafts.toml` joined along their axles are one network, rigid, so it has one unknown, its speed. Each tick
//! its wheels' torque at that speed (the stream pushing their paddles) and its boilers' (ADR 0384), less its
//! working loads' and every part's
//! friction, over its inertia, is the change in speed. An overloaded line slows everything on it; a flywheel is
//! inertia. Work is conserved: in = used + friction + the change in spin energy.
//! shortcut: networks are found again by a flood after an edit (as `power`'s are), not the shared graph of
//! networks.md; a gearbox turns a corner but has no ratio (one speed), no vertical shafts, no network across a face seam; it never turns
//! backwards.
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
    /// Toothed wheels in a frame (ADR 0398): joins shafts on its four sides, all at one speed.
    Gearbox,
    /// A portable boiler's piston: with steam up, `torque` N m standing, falling evenly to nothing at `speed` rad/s.
    Engine { torque: f64, speed: f64 },
    /// Takes `torque` N m while it works; full rate at `speed` rad/s.
    Load { torque: f64, speed: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub block: u16,
    pub kind: Kind,
    pub inertia: f64,
    pub friction: f64,
}

impl Part {
    /// An axle (a wheel, a shaft, a boiler with its shaft through it): it joins only along its turn's grid axis.
    pub fn axle(&self) -> bool {
        !matches!(self.kind, Kind::Load { .. } | Kind::Gearbox)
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
            let kind = match r.kind.as_str() {
                "wheel" if !load => Kind::Wheel { radius: pos(r.radius, "radius")?, width: pos(r.width, "width")?, dip: pos(r.dip, "dip")? },
                "shaft" if !load && !wheel => Kind::Shaft,
                "gearbox" if !load && !wheel => Kind::Gearbox,
                "engine" if !wheel => Kind::Engine { torque: pos(r.torque, "torque")?, speed: pos(r.speed, "speed")? },
                "load" if !wheel => Kind::Load { torque: pos(r.torque, "torque")?, speed: pos(r.speed, "speed")? },
                "wheel" | "shaft" | "gearbox" | "engine" | "load" => return Err(format!("{who}: a number another kind of part has")),
                k => return Err(format!("{who}: no kind '{k}' (wheel, shaft, gearbox, engine, load)")),
            };
            if !(r.friction.is_finite() && r.friction >= 0.0) {
                return Err(format!("{who}: friction is a number, 0 or more"));
            }
            if rows.iter().any(|o| o.block == block) {
                return Err(format!("{who}: a block that is a part twice"));
            }
            rows.push(Part { block, kind, inertia: pos(Some(r.inertia), "inertia")?, friction: r.friction });
        }
        Ok(Parts { rows })
    }

    /// The part block `id` is: its own row, or the row of the block its turned twin drops.
    pub fn of(&self, id: u16) -> Option<&Part> {
        let base = BLOCKS.get(id).and_then(|d| d.drops.filter(|_| d.turn != 0)).unwrap_or(id);
        self.rows.iter().find(|p| p.block == base)
    }
}

pub static SHAFTS: LazyLock<Parts> = LazyLock::new(|| Parts::parse(include_str!("../../../data/shafts.toml"), &BLOCKS).unwrap_or_else(|e| panic!("data/shafts.toml: {e}")));

/// The grid step along block `id`'s axle (its turn's, `edit::TURNS`), for an axle; None for a load or a gearbox.
pub fn axis(id: u16) -> Option<IVec3> {
    let p = SHAFTS.of(id)?;
    let t = crate::edit::TURNS[BLOCKS.get(id).map_or(0, |d| d.turn as usize) % 2];
    p.axle().then_some(IVec3::new(t[0], t[1], 0))
}

/// Whether part `id` joins a neighbour one grid step `d` away: an axle along its axle, a load or a gearbox on its four sides.
fn joins(id: u16, d: IVec3) -> bool {
    d.z == 0 && axis(id).is_none_or(|a| a == d || a == -d)
}

/// Whether parts `a` and `b`, one grid step `d` from `a`, are joined: each one joins that way (anything not a part,
/// nothing). The networks' rule, and `links::linked`'s for shafts.
pub fn linked(a: u16, b: u16, d: IVec3) -> bool {
    SHAFTS.of(a).is_some() && SHAFTS.of(b).is_some() && joins(a, d) && joins(b, -d)
}

/// The networks of `cells` (each a part's cell and block): groups joined along their axles, on one body's face, as
/// indices into `cells`, each sorted, in the order of their first cell.
pub fn networks(cells: &[(Block, u16)]) -> Vec<Vec<usize>> {
    let at: HashMap<Block, usize> = cells.iter().enumerate().map(|(k, &(b, _))| (b, k)).collect();
    let mut seen = vec![false; cells.len()];
    let mut out = Vec::new();
    for k in 0..cells.len() {
        if seen[k] {
            continue;
        }
        seen[k] = true;
        let (mut net, mut todo) = (vec![k], vec![k]);
        while let Some(i) = todo.pop() {
            let (b, m) = cells[i];
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y] {
                let Some(&j) = at.get(&Block { pos: b.pos + d, ..b }) else { continue };
                if !seen[j] && linked(m, cells[j].1, d) {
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

/// What a network's parts are in one step: each wheel's stream (speed and depth), whether each engine has steam up,
/// and whether each load works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Now {
    Wheel { v: f64, depth: f64 },
    Shaft,
    Engine { steam: bool },
    Load { working: bool },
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

/// One network's step of `dt` s from `omega` rad/s: its parts and what each is now (`parts`). The wheels' torque at
/// this speed, less the working loads' and the friction (which hold it still while the wheels give less), over the
/// summed inertia. Returns the new speed and the step's work. The powers are taken at the step's mean speed, so the
/// ledger is exact: (drive - resist) dt times that mean is the change in 1/2 I w^2.
pub fn step(omega: f64, parts: &[(&Part, Now)], dt: f64) -> (f64, Ledger) {
    let inertia: f64 = parts.iter().map(|p| p.0.inertia).sum();
    if parts.is_empty() || !(inertia > 0.0) {
        return (0.0, Ledger::default());
    }
    let drive: f64 = parts.iter().map(|(p, n)| match (p.kind, n) {
        (_, Now::Wheel { v, depth }) => p.torque(omega, *v, *depth),
        (Kind::Engine { torque, speed }, Now::Engine { steam: true }) => torque * (1.0 - omega / speed).max(0.0),
        _ => 0.0,
    }).sum();
    let load: f64 = parts.iter().map(|(p, n)| match (p.kind, n) {
        (Kind::Load { torque, .. }, Now::Load { working: true }) => torque,
        _ => 0.0,
    }).sum();
    let friction: f64 = parts.iter().map(|p| p.0.friction).sum();
    let resist = load + friction;
    // standing, it starts only once the drive passes what holds it
    if omega <= 0.0 && drive <= resist {
        return (0.0, Ledger::default());
    }
    let next = omega + (drive - resist) / inertia * dt;
    if next >= 0.0 {
        let mean = 0.5 * (omega + next);
        let l = Ledger { put: drive * mean * dt, used: load * mean * dt, friction: friction * mean * dt, spin: 0.5 * inertia * (next * next - omega * omega) };
        return (next, l);
    }
    // it stops within the step: the time to stop, at the mean speed omega / 2 over it; the rest of the step stands
    let t = omega * inertia / (resist - drive);
    let mean = 0.5 * omega;
    (0.0, Ledger { put: drive * mean * t, used: load * mean * t, friction: friction * mean * t, spin: -0.5 * inertia * omega * omega })
}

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

    fn cell(x: i32, y: i32, n: &str) -> (Block, u16) {
        (Block { body: 0, face: 0, pos: IVec3::new(x, y, 10) }, BLOCKS.id(n))
    }

    /// Axles join along their axle only: a shaft along x joins the wheel and the crusher in line, not a shaft lying
    /// beside it, nor one across it; a crusher takes a shaft on any of its four sides; nothing joins up or down.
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
        assert_eq!(nets[0], vec![0, 1, 2, 3, 5], "{nets:?}");
        assert_eq!(nets.len(), 4, "{nets:?}");
    }

    /// A gearbox joins a shaft's end on each of its four sides, so a line goes round a corner and branches: what is
    /// joined to it on either way turns as one network. A shaft lying past its side is not joined, nor anything over it.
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
            (Block { body: 0, face: 0, pos: IVec3::new(1, 0, 11) }, id("gearbox")),
        ];
        assert_eq!(networks(&cells), [vec![0, 1, 2, 3, 4, 5], vec![6], vec![7]]);
    }

    /// The portable boiler runs a crusher and a sawmill on one line at about full rate, two machines as it should.
    #[test]
    fn a_boiler_runs_a_crusher_and_a_sawmill() {
        let parts = [(part("portable boiler"), Now::Engine { steam: true }), (part("gearbox"), Now::Shaft), (part("crusher"), Now::Load { working: true }), (part("sawmill"), Now::Load { working: true })];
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
            let mut parts = vec![(w, Now::Wheel { v, depth }), (s, Now::Shaft), (s, Now::Shaft)];
            parts.extend(std::iter::repeat_n((c, Now::Load { working: true }), crushers));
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
    /// its own speed with none, and without steam it starts nothing and brakes nothing but by its friction.
    #[test]
    fn a_boiler_runs_two_crushers_and_never_runs_away() {
        let (b, s, c) = (part("portable boiler"), part("wooden shaft"), part("crusher"));
        assert!(b.axle() && SHAFTS.of(BLOCKS.id("portable boiler 1")) == Some(b), "its shaft runs through it, either way");
        let Kind::Engine { speed, .. } = b.kind else { panic!("{b:?}") };
        let run = |crushers: usize, steam: bool, from: f64| {
            let mut parts = vec![(b, Now::Engine { steam }), (s, Now::Shaft)];
            parts.extend(std::iter::repeat_n((c, Now::Load { working: true }), crushers));
            (0..20 * 120).fold(from, |w, _| {
                let (o, l) = step(w, &parts, 1.0 / 20.0);
                assert!((l.put - l.used - l.friction - l.spin).abs() < 1e-9 * l.put.abs().max(1.0), "{l:?}");
                assert!(o <= speed.max(from), "{o}");
                o
            })
        };
        assert_eq!(rate(c, run(2, true, 0.0)), 1.0);
        assert!(rate(c, run(3, true, 0.0)) < 1.0);
        assert!(run(0, true, 0.0) > 0.9 * speed);
        assert_eq!((run(1, false, 0.0), run(0, false, 1.0)), (0.0, 0.0));
    }

    /// Water gone from under a turning wheel: it brakes to a stop, the spin it held lost to the friction and the load,
    /// and the ledger balances through the step it stops in.
    #[test]
    fn a_line_with_no_stream_runs_down_and_stops() {
        let (w, c) = (part("water wheel"), part("crusher"));
        let parts = [(w, Now::Wheel { v: 0.0, depth: 0.0 }), (c, Now::Load { working: true })];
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
}
