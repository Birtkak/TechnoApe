//! Electricity (research features 7 and 8, the smallest true network): machines of `data/power.toml` that touch
//! face to face (copper cable between them) are one network. Each second its panels make the sunlight on them, its
//! dynamos what their shafts turn out of them (ADR 0402), its
//! lamps take what they need first, what is left charges its stores, and when the panels give too little the stores
//! give it back; what no store can take is not made (a panel with nowhere to send it idles). Energy is conserved:
//! made + drawn = used + charged + spilled. No voltage tiers (ADR 0303).
//! shortcut: no wire losses or overloads, no network across a face seam of the grid; both when wires are a game of
//! their own (progression.md "Power, quite real").
use crate::blocks::{Registry, BLOCKS};
use crate::world::{Block, World};
use glam::{DVec3, IVec3};
use serde::Deserialize;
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
    /// Draws `watts` (a machine with works, a furnace row: while it has work); `lit`: the block it is while it has its full power.
    Use { watts: f64, lit: Option<u16> },
    Wire,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub block: u16,
    pub kind: Kind,
}

impl Machine {
    /// A panel's power, W, under sunlight of `flux` W/m2 at `cos` from its face (`sunlight`), `seen` or in shadow:
    /// the flux times its area and efficiency, times the cosine unless it tracks; 0 in shadow or for any other kind.
    pub fn watts(&self, flux: f64, cos: f64, seen: bool) -> f64 {
        match self.kind {
            Kind::Panel { area, efficiency, tracks } if seen => flux * area * efficiency * if tracks { 1.0 } else { cos.max(0.0) },
            _ => 0.0,
        }
    }
}

pub struct Machines {
    pub rows: Vec<Machine>,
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
    lit: Option<String>,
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
            let kind = match r.kind.as_str() {
                "panel" if none(&[cap, rate, watts, r.lit.is_some()]) => {
                    let efficiency = pos(r.efficiency, "efficiency")?;
                    if efficiency > 1.0 {
                        return Err(format!("{who}: an efficiency is at most 1"));
                    }
                    Kind::Panel { area: pos(r.area, "area")?, efficiency, tracks: r.tracks }
                }
                "dynamo" if none(&[area, eff, r.tracks, cap, rate, r.lit.is_some()]) => Kind::Dynamo { watts: pos(r.watts, "watts")? },
                "store" if none(&[area, eff, r.tracks, watts, r.lit.is_some()]) => Kind::Store { capacity: pos(r.capacity, "capacity")?, rate: pos(r.rate, "rate")? },
                "use" if none(&[area, eff, r.tracks, cap, rate]) => Kind::Use { watts: pos(r.watts, "watts")?, lit: r.lit.as_ref().map(|n| block(&who, n)).transpose()? },
                "wire" if none(&[area, eff, r.tracks, cap, rate, watts, r.lit.is_some()]) => Kind::Wire,
                "panel" | "dynamo" | "store" | "use" | "wire" => return Err(format!("{who}: a number another kind of machine has")),
                k => return Err(format!("{who}: no kind '{k}' (panel, dynamo, store, use, wire)")),
            };
            let m = Machine { block: block(&who, &r.block)?, kind };
            let lit = match kind {
                Kind::Use { lit, .. } => lit,
                _ => None,
            };
            if rows.iter().any(|o| [Some(o.block), o.lit()].contains(&Some(m.block)) || lit.is_some_and(|l| [Some(o.block), o.lit()].contains(&Some(l)))) || lit == Some(m.block) {
                return Err(format!("{who}: a block that is a machine twice"));
            }
            rows.push(m);
        }
        Ok(Machines { rows })
    }

    /// The machine block `id` is (its own or its lit block).
    pub fn of(&self, id: u16) -> Option<&Machine> {
        self.rows.iter().find(|m| m.block == id || m.lit() == Some(id))
    }
}

impl Machine {
    fn lit(&self) -> Option<u16> {
        match self.kind {
            Kind::Use { lit, .. } => lit,
            _ => None,
        }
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
    let flux = crate::world::S0 * ((w.pose(0, t).centre - sun).length() / to.length()).powi(2);
    (to.normalize(), flux)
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
    // (bug hunt S16) what a block lets through: no block row says, so a solid one takes the sun (glass, leaves), and
    // water over the panel does. shortcut: only the cell over the panel is asked for a fluid (one look-up, not one a
    // cell of the ray); water the slanting ray crosses beside it lets the sun through.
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

/// One step's energy, J: made by the panels and drawn from the stores, used by the machines, charged into the stores
/// and spilled (made with nowhere to go). made + drawn = used + charged + spilled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ledger {
    pub made: f64,
    pub drawn: f64,
    pub used: f64,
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

/// One network's step of `dt` s: its panels making `made_w`, its machines wanting `want_w`. The machines first, the
/// rest into the stores; short, the stores make up what they can. Returns the share of the want served (1 with none)
/// and the ledger.
pub fn step(made_w: f64, want_w: f64, stores: &mut [Store], dt: f64) -> (f64, Ledger) {
    let (made, want) = (made_w * dt, want_w * dt);
    if made >= want {
        let charged = charge(stores, made - want, dt);
        return (1.0, Ledger { made, drawn: 0.0, used: want, charged, spilled: made - want - charged });
    }
    let drawn = draw(stores, want - made, dt);
    (((made + drawn) / want).min(1.0), Ledger { made, drawn, used: made + drawn, charged: 0.0, spilled: 0.0 })
}

/// The networks of `cells` (the cells of machines): groups that touch face to face, on one body's face, as indices
/// into `cells`, each sorted, in the order of their first cell.
pub fn networks(cells: &[Block]) -> Vec<Vec<usize>> {
    let at: HashMap<Block, usize> = cells.iter().enumerate().map(|(k, &b)| (b, k)).collect();
    let mut seen = vec![false; cells.len()];
    let mut out = Vec::new();
    for k in 0..cells.len() {
        if seen[k] {
            continue;
        }
        seen[k] = true;
        let (mut net, mut todo) = (vec![k], vec![k]);
        while let Some(i) = todo.pop() {
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                if let Some(&j) = at.get(&Block { pos: cells[i].pos + d, ..cells[i] }) {
                    if !seen[j] {
                        seen[j] = true;
                        net.push(j);
                        todo.push(j);
                    }
                }
            }
        }
        net.sort_unstable();
        out.push(net);
    }
    out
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

    /// The shipped rows: two panels (one tracking), the flywheel, the lamp and its lit block, the cable.
    #[test]
    fn the_data_file_reads_and_bad_rows_are_refused() {
        let m = &*MACHINES;
        assert_eq!(m.of(id("solar panel")).map(|m| m.kind), Some(Kind::Panel { area: 1.0, efficiency: 0.2, tracks: false }));
        assert_eq!(m.of(id("solar tracker")).map(|m| m.kind), Some(Kind::Panel { area: 1.0, efficiency: 0.2, tracks: true }));
        assert_eq!(m.of(id("electric flywheel")).map(|m| m.kind), Some(Kind::Store { capacity: 9.0e6, rate: 1.0e4 }));
        let lamp = m.of(id("electric lamp lit")).unwrap();
        assert_eq!((lamp.block, lamp.kind), (id("electric lamp"), Kind::Use { watts: 60.0, lit: Some(id("electric lamp lit")) }));
        assert_eq!(m.of(id("copper cable")).map(|m| m.kind), Some(Kind::Wire));
        assert!(m.of(id("stone")).is_none() && m.of(AIR).is_none());
        // the lamp gives light only lit
        assert!(BLOCKS.get(id("electric lamp lit")).unwrap().light != [0.0; 3] && BLOCKS.get(id("electric lamp")).unwrap().light == [0.0; 3]);
        let row = |kind: &str, more: &str| format!("[[machine]]\nblock = \"stone\"\nkind = \"{kind}\"\n{more}\n");
        for (text, says) in [
            (row("panel", "area = 1.0"), "efficiency"),
            (row("panel", "area = 1.0\nefficiency = 1.5"), "at most 1"),
            (row("panel", "area = 1.0\nefficiency = 0.2\nwatts = 3.0"), "another kind"),
            (row("store", "capacity = 1.0"), "rate"),
            (row("store", "capacity = -1.0\nrate = 1.0"), "capacity"),
            (row("use", "watts = 1.0\nlit = \"spoon\""), "no block 'spoon'"),
            (row("wire", "rate = 1.0"), "another kind"),
            (row("motor", ""), "no kind 'motor'"),
            (format!("{}{}", row("wire", ""), row("wire", "")), "twice"),
            ("[[machine]]\nblock = \"spoon\"\nkind = \"wire\"\n".to_string(), "no block 'spoon'"),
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

    /// A flat panel on Luna's equator through three of her days (28,800 s each, half of it night) with a lamp: with a
    /// flywheel the lamp has its full power through every night after the first day; without, none at night. Every
    /// second's ledger balances, and the store holds what was charged less what was drawn.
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
                let (share, l) = step(panel.watts(1361.0, cos, cos > 0.0), lamp, &mut stores, 1.0);
                assert!((l.made + l.drawn - l.used - l.charged - l.spilled).abs() < 1e-6, "second {k}: {l:?}");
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
        // every machine can be made, the lit lamp only by its network; one formed in a multiblock (the boiler's generator) of the piece it drops
        for r in &MACHINES.rows {
            let made = if crate::multiblocks::formed(r.block).is_some() { BLOCKS.get(r.block).and_then(|d| d.drops).unwrap_or(r.block) } else { r.block };
            assert!(RECIPES.rows.iter().any(|x| x.out.0 == made), "no recipe makes '{}'", BLOCKS.get(r.block).unwrap().name);
        }
    }

    /// Machines touching face to face are one network, a gap two, on another face another.
    #[test]
    fn touching_machines_are_one_network() {
        let b = |x: i32, y: i32, z: i32| Block { body: 1, face: 0, pos: IVec3::new(x, y, z) };
        let cells = [b(0, 0, 0), b(1, 0, 0), b(1, 1, 0), b(3, 0, 0), b(1, 1, 1), Block { face: 1, ..b(2, 0, 0) }];
        assert_eq!(networks(&cells), vec![vec![0, 1, 2, 4], vec![3], vec![5]]);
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
}
