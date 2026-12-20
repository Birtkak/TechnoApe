//! Pipes (ADR 0418; `docs/design/networks.md` "Pipes"): counted water in pipe blocks on the water's own scheme
//! (`liquid.rs`, ADR 0020), every pipe block a node (`prototypes/pipe-links`, the cells way). A node holds units of
//! water; its head is its height and its fill, rising steeply once it is over full (the water's stiffness `K`). Each
//! half-link to a pipe on a face holds a speed that is never negative; every flow is taken from the old state and
//! then moved, one scaling a node so none goes under zero. Integers only and the cells sorted: the same cells in any
//! order give the same steps, and no unit is made or lost. A pressure tank is a node too (ADR 0421): a block of
//! water a block high, joined to its neighbours through a pipe's bore.
//!
//! Steam (ADR 0425) is the same water counted finer: `GRAIN` grains a unit. A cell's steam fills the room its water
//! leaves, its pressure the grains over that room; each step a cell gives each neighbour an eighth of what would level
//! them, and once a second (`cool`) a cell's steam condenses a 128th, into dew and then whole units of water. Steam only
//! ever enters in whole units (`add_steam` of n x `GRAIN`), so the grains of all the cells and `loose` stay a multiple
//! of `GRAIN` and `held` counts them exactly.
//!
//! Any liquid ([draft], the developer 2026-12-18: "any liquid can go through pipes"): a network, the cells joined face to
//! face, holds one liquid of `data/fluids.toml` at a time, its kind; an empty one takes the first that comes. Its density
//! sets its pressure and its viscosity its drag. Steam is water's alone.
use crate::blocks::BLOCKS;
use crate::fluids::{FLUIDS, WATER};
use crate::liquid::{CG, K, U, UB, VF, VMAX, VSTOP};
use crate::world::Block;
use glam::IVec3;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Units in a full block of pipe: its bore a quarter block high and wide, a sixteenth of a block's face.
pub const FULL: i64 = U / 16;
/// The head of a full pipe over its own floor, units.
const BORE_H: i64 = U / 4;
/// A link loses 1/2^DRAG of its speed a step: a narrow bore drags its water far more than open water does (`FRICTION`,
/// 9). At the water's own a column fed at 10 blocks of head rang up past 11 (a ram) and held it there.
const DRAG: u32 = 4;

struct Link {
    to: u32,
    v: i32,
    frac: i32,
    out: i32,
    /// The heat its `out` carries (ADR 0445).
    hout: i64,
}

/// The pipes of a world and the water in them.
#[derive(Default)]
pub struct Pipes {
    cells: Vec<Block>,
    water: Vec<i64>,
    /// Each cell's water's heat, the sum over its units of their C (ADR 0445): its temperature is heat / water, an empty
    /// cell's 0.
    heat: Vec<i64>,
    /// Whether each cell is a tank rather than a pipe, and whether a lagged pipe.
    tank: Vec<bool>,
    lagged: Vec<bool>,
    head: Vec<i64>,
    /// Cell a's half-links are `links[first[a]..first[a + 1]]`.
    first: Vec<u32>,
    links: Vec<Link>,
    at: HashMap<Block, usize>,
    /// Each cell's steam and its dew (condensed, short of a whole unit), grains.
    steam: Vec<i64>,
    dew: Vec<i64>,
    /// The most room each cell had for steam since the last `cool`, units: steam water squeezed since condenses (ADR 0427).
    /// shortcut: steam that left again before the water came back counts as squeezed too, so a sloshing cell condenses some too much; condense each step if a wet line's pressure matters.
    was: Vec<i64>,
    /// What went through each cell since it was last asked (`flow`), along the grid's i, j and up, in grains of water (`GRAIN` a unit, `FULL` a bore):
    /// its water's, or its steam's where that fills more of it.
    through: Vec<[i64; 3]>,
    /// All the cells' steam, grains: none skips the steam's step.
    hot: i64,
    /// Grains of cells taken away short of a whole unit (always under `GRAIN`).
    pub loose: i64,
    /// Each cell's network: the cells joined to it face to face, numbered from 0.
    comp: Vec<u32>,
    /// Each network's liquid (a `fluids` kind), read only while it holds some (`kind`), and its drag, times water's.
    liquid: Vec<u8>,
    visc: Vec<i64>,
    /// Whether each network holds anything, worked out on the first ask after a change (`changed`): `kind` per cell was a scan of every cell.
    held: std::sync::OnceLock<Vec<bool>>,
}

/// Grains of steam in a unit of water.
pub const GRAIN: i64 = 256;
/// A cell gives a neighbour 1/SPREAD of the grains that would level their pressures, a step.
const SPREAD: i64 = 8;

/// Units in a full pressure tank: a block of water, standing a block high.
pub const TANK: i64 = U;

/// The pressure a copper pipe and a pressure tank burst at, hundredths of a bar (ADR 0427): taste numbers, so a steel
/// boiler with no safety valve (20 bar) bursts its pipes first, and one held at its valve's 13 bar never does.
/// shortcut: two kinds, two constants; a field of the block's row when a third pipe comes.
pub const BURST_PIPE: i64 = 1600;
pub const BURST_TANK: i64 = 2500;
/// The welded steel tank's ([draft], the arc welder's): no rivet seam to give, so 60 bar, the pressure of a welded receiver of the
/// 1930s on. A default waiting on play.
pub const BURST_WELDED: i64 = 6000;
/// The pressure a safety valve on a line lets steam out over, hundredths of a bar (ADR 0445): the steel boiler's valve's,
/// `boiler::bar(boiler::VALVE)` (1.9^4 bar), under a pipe's 16.
pub const VALVE_BAR: i64 = 1303;

/// The six faces of a cell.
pub const FACES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

/// The pipe blocks, bare and lagged (ADR 0445), the pressure tank, the clear pipe a wrench makes, the radiator, a pipe in fins
/// ([draft], the cooling loop), and the welded pressure tank.
static KINDS: LazyLock<[u16; 6]> = LazyLock::new(|| [BLOCKS.id("copper pipe"), BLOCKS.id("lagged pipe"), BLOCKS.id("pressure tank"), BLOCKS.id("clear copper pipe"), BLOCKS.id("radiator"), BLOCKS.id("welded pressure tank")]);

/// The hottest liquid a cell of the pipes takes, C ([draft], any liquid in the pipes): a copper pipe's, where copper has lost
/// about half its strength (well under its 1085 C melt, over the 201 C of steam at a pipe's 16 bar), and a steel tank's, where
/// carbon steel starts to creep. A liquid hotter than its line's coolest cell takes is refused (lava, every molten metal by
/// copper). shortcut: no cold limit; carbon steel turns brittle under about -30 C, when a cryogenic tank comes.
pub const HOT_COPPER: i64 = 250;
pub const HOT_STEEL: i64 = 450;

/// The hottest liquid the cell `m` of the pipes takes, C: a copper pipe's or a steel tank's (a boiler's inlet too).
pub fn hot(m: u16) -> i64 {
    if is_pipe(m) { HOT_COPPER } else { HOT_STEEL }
}

/// The pressure the cell `m` of the pipes bursts at, hundredths of a bar: a pipe's, the riveted tank's or the welded one's.
pub fn burst(m: u16) -> i64 {
    if is_pipe(m) {
        BURST_PIPE
    } else if m == KINDS[5] {
        BURST_WELDED
    } else {
        BURST_TANK
    }
}

/// The C water enters at from a pump or `add` (ADR 0445). A default waiting on play.
pub const COLD: i64 = 20;

/// Whether `m` is a pipe: the copper pipe, the lagged one, the clear one or the radiator.
pub fn is_pipe(m: u16) -> bool {
    m == KINDS[0] || m == KINDS[1] || m == KINDS[3] || m == KINDS[4]
}

/// Whether `m` is a radiator ([draft]): a pipe whose fins give its water's heat to the air (`server::cooling`).
pub fn is_radiator(m: u16) -> bool {
    m == KINDS[4]
}

/// Whether `m` is a clear pipe: the same cell as a copper pipe, its bore seen.
pub fn is_clear(m: u16) -> bool {
    m == KINDS[3]
}

/// Whether `m` is a lagged pipe.
pub fn is_lagged(m: u16) -> bool {
    m == KINDS[1]
}

/// Whether `m` is a cell of the pipes a player lays: a pipe or a pressure tank (not a boiler's inlet).
pub fn is_cell(m: u16) -> bool {
    KINDS.contains(&m)
}

/// Joined cells move 1/MIX of their heat apart a second (`mix`). A default waiting on play.
const MIX: i64 = 4;

/// A lagged pipe loses 1/LAGGED of a bare pipe's heat (ADR 0445). A default waiting on play.
pub const LAGGED: i64 = 4;
/// Steam that much hotter than its air, C, loses 1/128 of itself a second in a bare pipe: 10 bar (178 C) in 20 C air
/// loses about what every pipe lost before (ADR 0425, 0445). A default waiting on play.
const DT_REF: i64 = 160;
/// Water in a bare pipe moves 1/WARM of the way to its air's temperature a second (ADR 0445). A default waiting on play.
const WARM: i64 = 128;

/// The whole C steam boils at under `bar` hundredths of a bar: `boiler::heat_of` in integers, 100 x bar^(1/4).
fn boils_at(bar: i64) -> i64 {
    (bar.max(0) * 1_000_000).isqrt().isqrt()
}

/// The head of `w` units in the pipe or tank at `b`: its height and its fill, units (`U` a block).
fn head(b: Block, w: i64, tank: bool) -> i64 {
    let (full, h) = if tank { (TANK, U) } else { (FULL, BORE_H) };
    b.pos.z as i64 * U + if w <= full { w * h / full } else { h + (w - full) * K * U / full }
}

impl Pipes {
    /// The pipes and tanks at `cells`, each holding its units, whether it is a tank and its grains of steam (each cell once); a
    /// cell joins those on its six faces, a tank through a pipe's bore on each.
    pub fn new(cells: &[(Block, i64, bool, i64)]) -> Pipes {
        let mut cells = cells.to_vec();
        cells.sort_unstable_by_key(|(b, ..)| (b.body, b.face, b.pos.to_array()));
        let at: HashMap<Block, usize> = cells.iter().enumerate().map(|(k, c)| (c.0, k)).collect();
        let (mut first, mut links) = (vec![0u32], Vec::new());
        for (b, ..) in &cells {
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                if let Some(&j) = at.get(&Block { pos: b.pos + d, ..*b }) {
                    links.push(Link { to: j as u32, v: 0, frac: 0, out: 0, hout: 0 });
                }
            }
            first.push(links.len() as u32);
        }
        let head = cells.iter().map(|c| head(c.0, c.1, c.2)).collect();
        let steam: Vec<i64> = cells.iter().map(|c| c.3).collect();
        // (the networks: each cell's, by a walk along the links from the first cell not yet reached)
        let mut comp = vec![u32::MAX; cells.len()];
        let mut nets = 0;
        for s in 0..cells.len() {
            if comp[s] != u32::MAX {
                continue;
            }
            let mut todo = vec![s];
            comp[s] = nets;
            while let Some(a) = todo.pop() {
                for l in &links[first[a] as usize..first[a + 1] as usize] {
                    if comp[l.to as usize] == u32::MAX {
                        comp[l.to as usize] = nets;
                        todo.push(l.to as usize);
                    }
                }
            }
            nets += 1;
        }
        let was = cells.iter().map(|c| ((if c.2 { TANK } else { FULL }) - c.1).max(0)).collect();
        Pipes {
            was,
            water: cells.iter().map(|c| c.1).collect(),
            heat: cells.iter().map(|c| c.1 * COLD).collect(),
            tank: cells.iter().map(|c| c.2).collect(),
            lagged: vec![false; cells.len()],
            cells: cells.into_iter().map(|c| c.0).collect(),
            head,
            first,
            links,
            at,
            dew: vec![0; steam.len()],
            through: vec![[0; 3]; steam.len()],
            hot: steam.iter().sum(),
            steam,
            loose: 0,
            comp,
            liquid: vec![WATER; nets as usize],
            visc: vec![1; nets as usize],
            held: Default::default(),
        }
    }

    /// The pipe at `b` lagged (ADR 0445): it loses a `LAGGED`th of what a bare pipe does.
    pub fn lag(&mut self, b: Block) {
        if let Some(&k) = self.at.get(&b) {
            self.lagged[k] = true;
        }
    }

    /// Takes over from `old`, the network before it was built again, the room each cell's steam had and what went through it: steam
    /// squeezed since the last `cool` still condenses at the next.
    /// Its liquid too: a network keeps the liquid its cells held.
    /// shortcut: two networks of two liquids joined take one of them; `Server::edit` refuses the cell that would join them.
    pub fn carry(&mut self, old: &Pipes) {
        let mut liquids = Vec::new();
        for (b, &k) in &self.at {
            if let Some(&j) = old.at.get(b) {
                (self.was[k], self.through[k]) = (old.was[j], old.through[j]);
                if old.liquid[old.comp[j] as usize] != WATER && old.water[j] + old.steam[j] + old.dew[j] > 0 {
                    liquids.push((k, old.liquid[old.comp[j] as usize]));
                }
            }
        }
        liquids.sort_unstable();
        for (k, kind) in liquids {
            self.set_kind(self.cells[k], kind);
        }
    }

    /// Whether network `c` holds anything: water or another liquid, steam or dew.
    fn holds(&self, c: u32) -> bool {
        self.held.get_or_init(|| {
            let mut held = vec![false; self.liquid.len()];
            for k in (0..self.cells.len()).filter(|&k| self.water[k] + self.steam[k] + self.dew[k] > 0) {
                held[self.comp[k] as usize] = true;
            }
            held
        })[c as usize]
    }

    /// After any change to a cell's water, steam or dew: `holds` works it out again.
    fn changed(&mut self) {
        self.held.take();
    }

    /// The liquid the network of the cell at `b` holds; None where there is no cell or it holds nothing.
    pub fn kind(&self, b: Block) -> Option<u8> {
        let c = self.comp[*self.at.get(&b)?];
        self.holds(c).then_some(self.liquid[c as usize])
    }

    /// Whether the network of the cell at `b` takes liquid `kind`: empty, or holding that one. Never two in one (mixing is not
    /// modelled: a line holds one liquid until it is drained).
    pub fn takes(&self, b: Block, kind: u8) -> bool {
        self.at.contains_key(&b) && self.kind(b).is_none_or(|k| k == kind)
    }

    /// The network of the cell at `b` set to hold `kind` (a save's, or a liquid that came into it empty).
    pub fn set_kind(&mut self, b: Block, kind: u8) {
        if let Some(&k) = self.at.get(&b) {
            let c = self.comp[k] as usize;
            self.liquid[c] = kind;
            self.visc[c] = FLUIDS.now().get(kind).viscosity.max(1) as i64;
        }
    }

    /// The cells of the network of the cell at `b`, in their order; none where there is no cell.
    pub fn net(&self, b: Block) -> Vec<Block> {
        let Some(&k) = self.at.get(&b) else { return Vec::new() };
        (0..self.cells.len()).filter(|&j| self.comp[j] == self.comp[k]).map(|j| self.cells[j]).collect()
    }

    /// The units of liquid in the network of the cell at `b` (not its steam).
    pub fn net_units(&self, b: Block) -> i64 {
        let Some(&k) = self.at.get(&b) else { return 0 };
        (0..self.cells.len()).filter(|&j| self.comp[j] == self.comp[k]).map(|j| self.water[j]).sum()
    }

    /// Up to `units` of liquid `kind` at `temp` C poured into the network of the cell at `b` (a bucket's, a tap's), each of its
    /// cells in turn filled to its head at `top` (as `room`), so none stands higher than it is poured: the units it took, 0 where
    /// it holds another liquid.
    pub fn put(&mut self, b: Block, units: i64, kind: u8, temp: i64, top: i64) -> i64 {
        if !self.takes(b, kind) {
            return 0;
        }
        let mut left = units;
        for c in self.net(b) {
            let k = self.at[&c];
            let r = self.room(c, top).unwrap_or(0).min(left);
            (self.water[k], self.heat[k]) = (self.water[k] + r, self.heat[k] + r * temp);
            left -= r;
        }
        if left < units {
            self.set_kind(b, kind);
        }
        self.changed();
        units - left
    }

    /// Up to `units` of the liquid in the network of the cell at `b` taken out (not its steam), from its cells in turn, each with its
    /// share of their heat: the units and their heat (units x C).
    pub fn drain(&mut self, b: Block, units: i64) -> (i64, i64) {
        let (mut got, mut heat) = (0, 0);
        for c in self.net(b) {
            let k = self.at[&c];
            let t = self.water[k].min(units - got);
            if t <= 0 {
                continue;
            }
            let h = self.heat[k] * t / self.water[k];
            (self.water[k], self.heat[k]) = (self.water[k] - t, self.heat[k] - h);
            (got, heat) = (got + t, heat + h);
        }
        self.changed();
        (got, heat)
    }

    /// The units of water the cell at `b` holds (what a boiler drinks): 0 where its network holds another liquid; None where
    /// there is no cell.
    pub fn water(&self, b: Block) -> Option<i64> {
        let &k = self.at.get(&b)?;
        Some(if self.liquid[self.comp[k] as usize] == WATER { self.water[k] } else { 0 })
    }

    /// The density of the liquid the cell at `b` holds, kg/m3 (water's where it holds none).
    pub fn density(&self, b: Block) -> Option<f64> {
        let &k = self.at.get(&b)?;
        Some(FLUIDS.now().get(self.liquid[self.comp[k] as usize]).density as f64)
    }

    /// The pressure of the liquid in the cell at `b` over its own floor, hundredths of a bar: its head at 0.098 bar a block of
    /// water, times its density over water's.
    pub fn pressure(&self, b: Block) -> Option<i64> {
        let &k = self.at.get(&b)?;
        let rho = FLUIDS.now().get(self.liquid[self.comp[k] as usize]).density as i64;
        Some((head(b, self.water[k], self.tank[k]) - b.pos.z as i64 * U) * 98 * rho / (10 * U * 1000))
    }

    /// The units of steam the cell `k` has room for: what its water leaves of full, never under 0.
    fn room_of(&self, k: usize) -> i64 {
        ((if self.tank[k] { TANK } else { FULL }) - self.water[k]).max(0)
    }

    /// One step of 1/60 s.
    pub fn step(&mut self) {
        for (((h, b), w), t) in self.head.iter_mut().zip(&self.cells).zip(&self.water).zip(&self.tank) {
            *h = head(*b, *w, *t);
        }
        if self.hot > 0 {
            for k in 0..self.cells.len() {
                self.was[k] = self.was[k].max(self.room_of(k));
            }
        }
        // every flow from the old state
        for a in 0..self.cells.len() {
            let (ha, wa, drag) = (self.head[a], self.water[a], self.visc[self.comp[a] as usize]);
            let mine = &mut self.links[self.first[a] as usize..self.first[a + 1] as usize];
            let mut total = 0i64;
            for l in mine.iter_mut() {
                let mut v = l.v as i64 + (((ha - self.head[l.to as usize]) * CG) >> UB);
                // (a viscous liquid drags more: its viscosity times water's)
                v -= ((v * drag) >> DRAG).max(1);
                v = if v < VSTOP { 0 } else { v.min(VMAX) };
                let flow = v * FULL + l.frac as i64;
                (l.v, l.out, l.frac) = (v as i32, (flow >> VF) as i32, (flow & ((1 << VF) - 1)) as i32);
                total += l.out as i64;
            }
            if total > wa {
                for l in mine.iter_mut() {
                    l.out = (l.out as i64 * wa / total) as i32;
                }
            }
            // (each its share of the old heat, taken in turn of what is left, so water that all leaves takes all of it)
            let (mut w, mut h) = (wa, self.heat[a]);
            for l in mine.iter_mut() {
                l.hout = if w > 0 { h * l.out as i64 / w } else { 0 };
                (w, h) = (w - l.out as i64, h - l.hout);
            }
        }
        // then moved
        for a in 0..self.cells.len() {
            for l in &self.links[self.first[a] as usize..self.first[a + 1] as usize] {
                if l.out > 0 {
                    let d = self.cells[l.to as usize].pos - self.cells[a].pos;
                    for k in [a, l.to as usize].into_iter().filter(|&k| self.steam[k] == 0 || self.water[k] * 2 >= FULL) {
                        (0..3).for_each(|x| self.through[k][x] += d[x] as i64 * l.out as i64 * GRAIN);
                    }
                }
                self.water[a] -= l.out as i64;
                self.water[l.to as usize] += l.out as i64;
                self.heat[a] -= l.hout;
                self.heat[l.to as usize] += l.hout;
            }
        }
        if self.hot > 0 {
            self.spread();
        }
        self.changed();
    }

    /// The steam's step: each cell gives each neighbour 1/`SPREAD` of the grains that would level their pressures, every
    /// flow from the old steam. shortcut: steam does not push the water; until something needs steam to drive water.
    fn spread(&mut self) {
        let mut give = vec![0i64; self.cells.len()];
        for a in 0..self.cells.len() {
            let (sa, ra) = (self.steam[a], self.room_of(a));
            if sa == 0 {
                continue;
            }
            for l in &self.links[self.first[a] as usize..self.first[a + 1] as usize] {
                let b = l.to as usize;
                let rb = self.room_of(b);
                // (the grains that would level their pressures; at most an eighth of a's a link, six links: never under 0)
                let x = if ra + rb == 0 { 0 } else { (sa * rb - self.steam[b] * ra) / (ra + rb) };
                if x > 0 {
                    give[a] -= x / SPREAD;
                    give[b] += x / SPREAD;
                    let d = self.cells[b].pos - self.cells[a].pos;
                    for k in [a, b].into_iter().filter(|&k| !self.tank[k] && self.water[k] * 2 < FULL) {
                        (0..3).for_each(|i| self.through[k][i] += d[i] as i64 * (x / SPREAD) * FULL * GRAIN / sa);
                    }
                }
            }
        }
        for (s, g) in self.steam.iter_mut().zip(give) {
            *s += g;
        }
    }

    /// Once a second: a cell's steam squeezed by the water that came in since the last condenses down to its pressure then
    /// (ADR 0427), and then a share of every cell's (all of it where its water leaves no room), into dew and then whole
    /// units of its water. The share follows how much hotter the steam is than `air` at the cell (whole C; asked only of
    /// cells that hold steam or water warmer than `COLD`), 1/128 at `DT_REF` C hotter, a lagged pipe a `LAGGED`th of it
    /// (ADR 0445). Dew joins the water as each whole unit, at its steam's temperature (`COLD` at least); then water warmer
    /// than its air and `COLD` cools 1/`WARM` of the way to the warmer of them, a lagged pipe's a `LAGGED`th of that, at
    /// least 1 of heat while a degree or more over.
    /// shortcut: a pressure tank loses as a bare pipe, though it is bigger; when tanks of other sizes come.
    pub fn cool(&mut self, air: impl Fn(Block) -> i64) {
        for k in 0..self.cells.len() {
            let (room, was) = (self.room_of(k), self.was[k]);
            self.was[k] = room;
            let s = self.steam[k];
            // (the air asked only of steam, or of water warmer than `COLD`: cold water does not change)
            if s == 0 && self.heat[k] <= COLD * self.water[k] {
                continue;
            }
            let lag = if self.lagged[k] { LAGGED } else { 1 };
            let t_air = air(self.cells[k]);
            if s > 0 {
                // (its pressure in the room it had, where it has none left)
                let r = if room > 0 { room } else { was };
                let t = if r > 0 { boils_at(s * 125 / (4 * r)) } else { 100 };
                // (down to the pressure it had, in the room that the water it becomes leaves it)
                let squeezed = if room < was { s - s * (room * GRAIN - s).max(0) / (was * GRAIN - s).max(1) } else { 0 }.clamp(0, s);
                let lost = if t > t_air { ((s - squeezed) * (t - t_air) / (DT_REF * 128 * lag)).max(1) } else { 0 };
                let c = if room == 0 { s } else { (squeezed + lost).min(s) };
                self.steam[k] -= c;
                self.hot -= c;
                self.dew[k] += c;
                let n = self.dew[k] / GRAIN;
                (self.water[k], self.heat[k]) = (self.water[k] + n, self.heat[k] + n * t.max(COLD));
                self.dew[k] %= GRAIN;
            }
            // shortcut: the boiler warms water, the air only cools it, never under `COLD`; no freezing in a pipe, until frost matters
            let (w, d) = (self.water[k], self.heat[k] - t_air.max(COLD) * self.water[k]);
            if w > 0 && d >= w {
                // (at least 1 of heat, so it never stalls a degree or more over its air; 1 a unit would be a degree a second, faster
                // than the rule itself under 128 C apart)
                self.heat[k] -= (d / (WARM * lag)).max(1);
            }
        }
        self.changed();
    }

    /// The steam pressure in the pipe or tank at `b`, hundredths of a bar; None where there is none.
    pub fn steam_bar(&self, b: Block) -> Option<i64> {
        let &k = self.at.get(&b)?;
        let r = self.room_of(k);
        Some(if r == 0 { 0 } else { self.steam[k] * 125 / (4 * r) })
    }

    /// Whether the pipe or tank at `b` is at or over its bursting pressure (ADR 0427): the greater of its steam's and its
    /// water's, the water's its head over its own floor at 0.098 bar a block: how far over, hundredths of a bar.
    pub fn over(&self, b: Block) -> Option<i64> {
        let &k = self.at.get(&b)?;
        self.over_at(b, if self.tank[k] { BURST_TANK } else { BURST_PIPE })
    }

    /// As `over`, against `burst` (hundredths of a bar): the cell's own, `burst(m)`.
    pub fn over_at(&self, b: Block, burst: i64) -> Option<i64> {
        let water = self.pressure(b)?;
        let steam = self.steam_bar(b).unwrap_or(0);
        Some(water.max(steam) - burst).filter(|&x| x >= 0)
    }

    /// The grains of steam the pipe or tank at `b` takes before its pressure reaches `bar` (hundredths), 0 at or past it.
    pub fn steam_room(&self, b: Block, bar: i64) -> Option<i64> {
        let &k = self.at.get(&b)?;
        Some((bar * 4 * self.room_of(k) / 125 - self.steam[k]).max(0))
    }

    /// `grains` of steam put into the pipe or tank at `b`; false where there is none. Only whole units (n x `GRAIN`), so
    /// `held` stays exact.
    pub fn add_steam(&mut self, b: Block, grains: i64) -> bool {
        let Some(&k) = self.at.get(&b) else { return false };
        self.wet(k, grains);
        self.steam[k] += grains;
        self.hot += grains;
        self.changed();
        true
    }

    /// The steam over `bar` (hundredths) in the pipe or tank at `b` let out through a safety valve (ADR 0445), every grain of it,
    /// into `loose`: the whole units `loose` then holds, taken out of it (the rest kept, as a dug cell's), so `held` stays exact.
    pub fn vent(&mut self, b: Block, bar: i64) -> i64 {
        let Some(&k) = self.at.get(&b) else { return 0 };
        let over = (self.steam[k] - bar * 4 * self.room_of(k) / 125).max(0);
        self.steam[k] -= over;
        self.hot -= over;
        let n = (self.loose + over) / GRAIN;
        self.loose = (self.loose + over) % GRAIN;
        self.changed();
        n
    }

    /// The steam and dew of the pipe or tank at `b`, grains; None where there is none.
    pub fn steam(&self, b: Block) -> Option<i64> {
        self.at.get(&b).map(|&k| self.steam[k] + self.dew[k])
    }

    /// All the water, steam and dew of the pipe or tank at `b` taken out, in whole units; the grains short of a unit
    /// join `loose`.
    pub fn take(&mut self, b: Block) -> i64 {
        let Some(&k) = self.at.get(&b) else { return 0 };
        let grains = self.steam[k] + self.dew[k] + self.loose;
        let w = self.water[k] + grains / GRAIN;
        self.hot -= self.steam[k];
        (self.water[k], self.heat[k], self.steam[k], self.dew[k], self.loose) = (0, 0, 0, 0, grains % GRAIN);
        self.changed();
        w
    }

    /// How fast what is in the pipe at `b` moved along the grid's i, j and up over the `secs` since this was last asked, m/s:
    /// what passed its faces over a full bore, halved where it passed two of them.
    pub fn flow(&mut self, b: Block, secs: f32) -> [f32; 3] {
        let Some(&k) = self.at.get(&b) else { return [0.0; 3] };
        let mut ends = [0; 3];
        for l in &self.links[self.first[k] as usize..self.first[k + 1] as usize] {
            let d = self.cells[l.to as usize].pos - self.cells[k].pos;
            (0..3).for_each(|x| ends[x] += d[x].abs());
        }
        let t = std::mem::take(&mut self.through[k]);
        [0, 1, 2].map(|x| t[x] as f32 / (FULL * GRAIN) as f32 / ends[x].max(1) as f32 / secs)
    }

    /// The units the pipe at `b` holds; None where there is none.
    pub fn units(&self, b: Block) -> Option<i64> {
        self.at.get(&b).map(|&k| self.water[k])
    }

    /// The head of the pipe or tank at `b` now, units (`U` a block over the body's layer 0).
    pub fn head(&self, b: Block) -> Option<i64> {
        self.at.get(&b).map(|&k| head(b, self.water[k], self.tank[k]))
    }

    /// The units the pipe or tank at `b` holds full (`FULL` or `TANK`); None where there is none.
    pub fn full(&self, b: Block) -> Option<i64> {
        self.at.get(&b).map(|&k| if self.tank[k] { TANK } else { FULL })
    }

    /// The units the pipe or tank at `b` takes before its head reaches `top` (0 at or past it); None where there is none. A
    /// unit over full is a sixteenth of a block of head in a pipe, so a feed tops up to its head rather than pour a dose past it.
    pub fn room(&self, b: Block, top: i64) -> Option<i64> {
        let &k = self.at.get(&b)?;
        let (full, h) = if self.tank[k] { (TANK, U) } else { (FULL, BORE_H) };
        let f = top - b.pos.z as i64 * U;
        // (saturating: a pour with no head to it passes a top near i64::MAX)
        let w = if f <= h { f * full / h } else { full.saturating_add((f - h).saturating_mul(full) / (K * U)) };
        Some((w - self.water[k]).max(0))
    }

    /// `units` put into the pipe at `b` at `COLD` (taken out, below 0, with their share of its heat); false where there is none.
    pub fn add(&mut self, b: Block, units: i64) -> bool {
        let Some(&k) = self.at.get(&b) else { return false };
        self.wet(k, units);
        let w = self.water[k];
        self.heat[k] += if units >= 0 { units * COLD } else if w > 0 { self.heat[k] * units.max(-w) / w } else { 0 };
        self.water[k] += units;
        self.changed();
        true
    }

    /// The heat of the water in the pipe or tank at `b`, units x C; None where there is none.
    pub fn heat(&self, b: Block) -> Option<i64> {
        self.at.get(&b).map(|&k| self.heat[k])
    }

    /// The heat of the water in the pipe or tank at `b` set (a save's, the network built again); false where there is none.
    pub fn set_heat(&mut self, b: Block, heat: i64) -> bool {
        let Some(&k) = self.at.get(&b) else { return false };
        self.heat[k] = if self.water[k] > 0 { heat } else { 0 };
        true
    }

    /// The temperature of the water in the pipe or tank at `b`, whole C; None where there is none or it holds no water.
    pub fn temp(&self, b: Block) -> Option<i64> {
        let &k = self.at.get(&b)?;
        (self.water[k] > 0).then(|| self.heat[k].div_euclid(self.water[k]))
    }

    /// A second of the water's own stirring ([draft], the cooling loop), on the networks of the `seeds` cells: each pair of joined cells holding water moves `1/MIX` of
    /// the heat that would bring them to one temperature, warm water rising and cold sinking in a loop with no pump (a thermosiphon).
    /// The heat is kept: what one gives the other takes.
    pub fn mix(&mut self, seeds: &[Block]) {
        // (only the networks a seed is on: a boiler's line apart from any cooling keeps its own heat where it is)
        let on = self.on(seeds);
        for a in (0..self.cells.len()).filter(|a| on[*a]) {
            for l in self.first[a]..self.first[a + 1] {
                let b = self.links[l as usize].to as usize;
                let (wa, wb) = (self.water[a], self.water[b]);
                if b <= a || wa <= 0 || wb <= 0 {
                    continue;
                }
                // (heat that levels them: a's over the shared temperature, times b's share of the two)
                let q = (self.heat[a] * wb - self.heat[b] * wa) / (wa + wb) / MIX;
                self.heat[a] -= q;
                self.heat[b] += q;
            }
        }
    }

    /// Which cells, in their order, are on a network one of the `seeds` cells is on.
    fn on(&self, seeds: &[Block]) -> Vec<bool> {
        let mut on = vec![false; self.cells.len()];
        let mut todo: Vec<usize> = seeds.iter().filter_map(|b| self.at.get(b).copied()).collect();
        while let Some(a) = todo.pop() {
            if !std::mem::replace(&mut on[a], true) {
                todo.extend((self.first[a]..self.first[a + 1]).map(|l| self.links[l as usize].to as usize));
            }
        }
        on
    }

    /// The cells on a network one of the `seeds` cells is on.
    pub fn joined(&self, seeds: &[Block]) -> std::collections::HashSet<Block> {
        self.on(seeds).into_iter().zip(&self.cells).filter(|x| x.0).map(|x| *x.1).collect()
    }

    /// Water (or steam) coming into the cell `k`: an empty network that last held another liquid holds water again.
    fn wet(&mut self, k: usize, n: i64) {
        let c = self.comp[k];
        if n > 0 && self.liquid[c as usize] != WATER && !self.holds(c) {
            self.set_kind(self.cells[k], WATER);
        }
    }

    /// The units of water all the pipes hold, their steam and dew counted with `loose` (the water ledger's): `held` less the
    /// networks of other liquids.
    pub fn held_water(&self) -> i64 {
        (0..self.cells.len()).filter(|&k| self.liquid[self.comp[k] as usize] == WATER).map(|k| self.water[k]).sum::<i64>() + self.grains() / GRAIN
    }

    /// Every pipe and the units it holds, in their order.
    pub fn cells(&self) -> impl Iterator<Item = (Block, i64)> + '_ {
        self.cells.iter().copied().zip(self.water.iter().copied())
    }

    /// The units all the pipes hold, their steam and dew counted in whole units with `loose`.
    pub fn held(&self) -> i64 {
        self.water.iter().sum::<i64>() + self.grains() / GRAIN
    }

    /// The grains of all the steam, all the dew and `loose`: a multiple of `GRAIN`.
    fn grains(&self) -> i64 {
        self.steam.iter().sum::<i64>() + self.dew.iter().sum::<i64>() + self.loose
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32, z: i32) -> Block {
        Block { body: 0, face: 0, pos: IVec3::new(x, y, z) }
    }

    /// Water that sloshes back within the second, onto steam that came in behind it, condenses that steam: a feed line nearly full beside
    /// a boiler at its valve's pressure burst by it (2026-12-14).
    #[test]
    fn steam_let_in_by_a_slosh_does_not_burst_its_pipe() {
        let at = |j: i32| Block { body: 0, face: 0, pos: IVec3::new(5, j, 9) };
        let mut p = Pipes::new(&[(at(0), FULL * 9 / 10, false, 0), (at(1), FULL, true, 0)]);
        p.cool(|_| 20);
        // out, the steam in at 13 bar, and back
        p.add(at(0), -FULL / 2);
        let room = p.steam_room(at(0), 1300).unwrap();
        p.add_steam(at(0), room / GRAIN * GRAIN);
        (0..2).for_each(|_| p.step());
        let w = p.units(at(0)).unwrap();
        p.add(at(0), FULL * 9 / 10 - w);
        p.cool(|_| 20);
        assert_eq!(p.over(at(0)), None, "{:?} hundredths of a bar", p.steam_bar(at(0)));
    }

    /// The flow a clear pipe shows: water let run from a full end to an empty one moves that way in the middle, by the units that
    /// passed, and asked again at once it is none.
    #[test]
    fn a_pipes_flow_is_what_passed_it() {
        let at = |j: i32| Block { body: 0, face: 0, pos: IVec3::new(5, j, 9) };
        let mut p = Pipes::new(&[(at(0), FULL, false, 0), (at(1), FULL, false, 0), (at(2), FULL, false, 0), (at(3), 0, false, 0)]);
        (0..60).for_each(|_| p.step());
        let passed = FULL - p.units(at(0)).unwrap() + FULL - p.units(at(1)).unwrap();
        let v = p.flow(at(2), 1.0);
        assert!(passed > 0 && v[1] > 0.0 && v[0] == 0.0 && v[2] == 0.0, "{passed} {v:?}");
        // (into it from 1 and out of it to 3, halved: the mean of the two)
        let out = p.units(at(3)).unwrap();
        let want = (passed + out) as f32 / 2.0 / FULL as f32;
        assert!((v[1] - want).abs() < 1e-3, "{} {want}", v[1]);
        assert_eq!(p.flow(at(2), 1.0), [0.0; 3]);
        // a trickle in a pipe under half full, no steam in it, moves too
        let mut p = Pipes::new(&[(at(0), FULL / 3, false, 0), (at(1), FULL / 3, false, 0), (at(2), 0, false, 0)]);
        (0..60).for_each(|_| p.step());
        assert!(p.flow(at(1), 1.0)[1] > 0.0);
        // and slow steam, under a grain in 256 of the cell's a step
        let mut p = Pipes::new(&[(at(0), 0, false, 100 * GRAIN), (at(1), 0, false, 99 * GRAIN)]);
        p.step();
        assert!(p.flow(at(1), 1.0)[1] > 0.0);
    }

    /// A clear pipe is a pipe, a cell of the network and the same bore as the copper one: the wrench only changes
    /// what is seen.
    #[test]
    fn a_clear_pipe_is_the_same_pipe_cell() {
        let clear = BLOCKS.id("clear copper pipe");
        assert!(is_clear(clear) && is_pipe(clear) && is_cell(clear));
        assert!(!is_lagged(clear));
        assert!(crate::links::linked(BLOCKS.id("copper pipe"), clear, IVec3::X));
        assert!(crate::links::linked(clear, BLOCKS.id("copper pipe"), IVec3::NEG_X));
    }

    /// A tangle of pipes, some over full, steps thousands of times: no unit made or lost, no pipe under empty.
    #[test]
    fn no_unit_is_made_or_lost() {
        let mut cells = Vec::new();
        for x in 0..6 {
            for z in 0..4 {
                cells.push((at(x, (x * z) % 3, z), (x as i64 * 97 + z as i64 * 31) % (3 * FULL), false, 0));
            }
        }
        cells.push((at(0, 0, -1), 5 * FULL, false, 0));
        // (and a tank three times over full beside it)
        cells.push((at(1, 0, -1), 3 * TANK, true, 0));
        let mut p = Pipes::new(&cells);
        let before = p.held();
        let mut moved = false;
        for _ in 0..5000 {
            let was: Vec<i64> = p.cells().map(|c| c.1).collect();
            p.step();
            moved |= p.cells().zip(&was).any(|(c, w)| c.1 != *w);
            assert_eq!(p.held(), before);
            assert!(p.cells().all(|c| c.1 >= 0));
        }
        assert!(moved, "the water moved");
    }

    /// `kind`'s kept answer (`held`) is the scan of every cell it replaced, through pours, steps, steam, drains and takes on two lines.
    #[test]
    fn kind_is_the_scan_of_every_cell() {
        let scan = |p: &Pipes, b: Block| {
            let c = p.comp[p.at[&b]];
            (0..p.cells.len()).any(|k| p.comp[k] == c && p.water[k] + p.steam[k] + p.dew[k] > 0).then_some(p.liquid[c as usize])
        };
        let cells: Vec<_> = (0..8).map(|x| (at(x, 0, 0), 0, false, 0)).chain((0..8).map(|x| (at(x, 0, 5), 0, false, 0))).collect();
        let mut p = Pipes::new(&cells);
        let oil = crate::fluids::FLUIDS.now().kind("oil").unwrap();
        for i in 0..200 {
            let b = cells[(i * 7) % cells.len()].0;
            match i % 6 {
                0 => drop(p.put(b, FULL, oil, 20, 10)),
                1 => drop(p.add_steam(b, GRAIN)),
                2 => drop(p.drain(b, FULL / 2)),
                3 => drop(p.take(b)),
                4 => drop(p.add(b, 3)),
                _ => p.cool(|_| 20),
            }
            p.step();
            for c in &cells {
                assert_eq!(p.kind(c.0), scan(&p, c.0), "step {i}");
            }
        }
    }

    /// Water put in one end of a level line of ten arrives at the other.
    #[test]
    fn water_runs_along_a_level_line() {
        let cells: Vec<(Block, i64, bool, i64)> = (0..10).map(|x| (at(x, 0, 3), if x == 0 { 10 * FULL } else { 0 }, false, 0)).collect();
        let mut p = Pipes::new(&cells);
        for _ in 0..60 * 30 {
            p.step();
        }
        let far = p.units(at(9, 0, 3)).unwrap();
        assert!(far > FULL / 2, "{far} of {FULL} at the far end");
    }

    /// A column fed at its foot while its head is under 10 blocks: one 8 tall fills its top, one 12 tall never does.
    #[test]
    fn ten_blocks_of_head_lift_water_eight_blocks_not_twelve() {
        for (tall, fills) in [(8, true), (12, false)] {
            let mut p = Pipes::new(&(0..tall).map(|z| (at(0, 0, z), 0, false, 0)).collect::<Vec<_>>());
            let (foot, top) = (at(0, 0, 0), at(0, 0, tall - 1));
            for _ in 0..60 * 60 {
                let dose = p.room(foot, 10 * U).unwrap().min(FULL / 8);
                p.add(foot, dose);
                p.step();
            }
            let got = p.units(top).unwrap();
            assert_eq!(got >= FULL, fills, "{tall} tall: its top holds {got} of {FULL}");
            assert!(fills || got == 0, "{got}");
        }
    }

    /// Two tanks on a level, one full, a pipe between: they level out, the same in each, and no unit is made or lost.
    #[test]
    fn two_tanks_level_out() {
        let (a, b) = (at(0, 0, 3), at(2, 0, 3));
        let mut p = Pipes::new(&[(a, TANK, true, 0), (at(1, 0, 3), 0, false, 0), (b, 0, true, 0)]);
        for _ in 0..60 * 120 {
            p.step();
            assert_eq!(p.held(), TANK);
        }
        let (wa, wb) = (p.units(a).unwrap(), p.units(b).unwrap());
        assert!((wa - wb).abs() <= 16 && wb > TANK / 2 - FULL, "{wa} and {wb} of {TANK}");
    }

    /// A tank two blocks over another, joined by pipes, drains into the lower one.
    #[test]
    fn a_high_tank_drains_into_a_low_one() {
        let (high, low) = (at(0, 0, 5), at(2, 0, 3));
        let mut p = Pipes::new(&[(high, TANK, true, 0), (at(1, 0, 5), 0, false, 0), (at(1, 0, 4), 0, false, 0), (at(1, 0, 3), 0, false, 0), (low, 0, true, 0)]);
        for _ in 0..60 * 120 {
            p.step();
        }
        let (wh, wl) = (p.units(high).unwrap(), p.units(low).unwrap());
        assert!(wh < FULL && wl > TANK - 3 * FULL, "high {wh}, low {wl} of {TANK}");
        assert_eq!(p.held(), TANK);
    }

    /// Still water in a loop stirs its heat along (the cooling loop, [draft]): a hot cell's neighbours warm, the heat is kept,
    /// and a line comes to one temperature; an empty cell takes none.
    #[test]
    fn still_water_stirs_its_heat_along_a_line() {
        let cells: Vec<(Block, i64, bool, i64)> = (0..4).map(|k| (at(k, 0, 0), if k == 3 { 0 } else { FULL }, false, 0)).collect();
        let mut p = Pipes::new(&cells);
        p.set_heat(at(0, 0, 0), FULL * 80);
        let all = |p: &Pipes| (0..4).map(|k| p.heat(at(k, 0, 0)).unwrap()).sum::<i64>();
        let before = all(&p);
        p.mix(&[at(2, 0, 0)]);
        assert!(p.temp(at(1, 0, 0)).unwrap() > COLD && p.temp(at(0, 0, 0)).unwrap() < 80, "{:?}", p.temp(at(1, 0, 0)));
        for _ in 0..200 {
            p.mix(&[at(2, 0, 0)]);
        }
        assert_eq!(all(&p), before, "the heat is kept");
        let t = [0, 1, 2].map(|k| p.temp(at(k, 0, 0)).unwrap());
        assert!(t.iter().all(|x| (x - t[0]).abs() <= 1) && t[0] > COLD, "{t:?}");
        assert_eq!(p.heat(at(3, 0, 0)), Some(0));
    }

    /// Only the networks a seed cell is on are stirred: a boiler's line apart from the cooling loop keeps its heat where it is.
    #[test]
    fn only_the_seeded_networks_stir() {
        let cells: Vec<(Block, i64, bool, i64)> = [at(0, 0, 0), at(1, 0, 0), at(0, 5, 0), at(1, 5, 0)].map(|b| (b, FULL, false, 0)).to_vec();
        let mut p = Pipes::new(&cells);
        p.set_heat(at(0, 0, 0), FULL * 80);
        p.set_heat(at(0, 5, 0), FULL * 80);
        let cold = p.heat(at(1, 5, 0));
        p.mix(&[at(1, 0, 0)]);
        assert!(p.temp(at(0, 0, 0)).unwrap() < 80 && p.temp(at(0, 5, 0)) == Some(80) && p.heat(at(1, 5, 0)) == cold);
    }

    /// A tank's room at a head: a block of head a block of water, then as stiff as a pipe's over full.
    #[test]
    fn a_tanks_room_at_a_head() {
        let b = at(0, 0, 2);
        let p = Pipes::new(&[(b, U / 4, true, 0)]);
        assert_eq!(p.full(b), Some(TANK));
        assert_eq!(p.room(b, 2 * U), Some(0));
        assert_eq!(p.room(b, 2 * U + U / 2), Some(U / 4));
        assert_eq!(p.room(b, 3 * U + K * U), Some(2 * TANK - U / 4));
    }

    /// The same cells given in another order step to the same water.
    #[test]
    fn the_order_of_the_cells_does_not_matter() {
        // (cell 5 a tank; every third cell holding steam)
        let cells: Vec<(Block, i64, bool, i64)> = (0..12).map(|k| (at(k % 4, k / 4, k / 8), (k as i64 * 53) % (2 * FULL), k == 5, if k % 3 == 0 { (k as i64 + 1) * 9 * GRAIN } else { 0 })).collect();
        let mut back = cells.clone();
        back.reverse();
        back.swap(2, 7);
        let (mut a, mut b) = (Pipes::new(&cells), Pipes::new(&back));
        let all = |p: &Pipes| p.cells().map(|c| (c.0, c.1, p.steam(c.0).unwrap())).collect::<Vec<_>>();
        let moved = all(&a);
        for k in 0..600 {
            a.step();
            b.step();
            if k % 60 == 0 {
                a.cool(|_| 20);
                b.cool(|_| 20);
            }
        }
        assert_ne!(all(&a), moved, "the water and steam moved");
        assert_eq!(all(&a), all(&b));
    }

    /// The pressure of each cell of `line`, hundredths of a bar.
    fn bars(p: &Pipes, line: &[Block]) -> Vec<i64> {
        line.iter().map(|b| p.steam_bar(*b).unwrap()).collect()
    }

    /// Steam put in one end of a level line spreads along it; over thousands of steps, cooled once a second, no unit is
    /// made or lost and the grains stay a multiple of `GRAIN`.
    #[test]
    fn steam_spreads_and_no_grain_is_made_or_lost() {
        let line: Vec<Block> = (0..12).map(|x| at(x, 0, 3)).collect();
        let mut p = Pipes::new(&line.iter().map(|b| (*b, 0, false, 0)).collect::<Vec<_>>());
        assert!(p.add_steam(line[0], 40 * GRAIN));
        let before = p.held();
        assert_eq!(before, 40);
        for k in 0..6000 {
            p.step();
            if k % 60 == 59 {
                p.cool(|_| 20);
            }
            assert_eq!(p.held(), before);
            assert_eq!(p.grains() % GRAIN, 0);
            assert!(p.steam.iter().chain(&p.dew).chain(&p.water).all(|&x| x >= 0));
        }
        assert!(p.steam_bar(line[11]).unwrap() > 0, "{:?}", bars(&p, &line));
        assert!(p.water.iter().sum::<i64>() > 0, "some has condensed");
    }

    /// A level line `n` long fed steam at its first cell up to 10.00 bar once a second for `secs`, as the server does:
    /// the pressures along it and the units fed in. In 20 C air, bare.
    fn fed_line(n: i32, secs: u32) -> (Pipes, Vec<Block>, i64) {
        fed_line_in(n, secs, 20, false)
    }

    /// `fed_line` in `air` C, every pipe `lagged` or none.
    fn fed_line_in(n: i32, secs: u32, air: i64, lagged: bool) -> (Pipes, Vec<Block>, i64) {
        let line: Vec<Block> = (0..n).map(|x| at(x, 0, 3)).collect();
        let mut p = Pipes::new(&line.iter().map(|b| (*b, 0, false, 0)).collect::<Vec<_>>());
        if lagged {
            line.iter().for_each(|b| p.lag(*b));
        }
        let mut fed = 0;
        for _ in 0..secs {
            p.cool(|_| air);
            let units = p.steam_room(line[0], 1000).unwrap() / GRAIN;
            p.add_steam(line[0], units * GRAIN);
            fed += units;
            for _ in 0..60 {
                p.step();
            }
        }
        (p, line, fed)
    }

    /// Fed at 10 bar for five minutes, a line 30 long holds well over a fifth of that at its far end, one 90 long under a
    /// twentieth; what condensed lies in the cells as water, every unit fed in still there.
    #[test]
    fn steam_cools_along_a_line() {
        for (n, holds) in [(30, true), (90, false)] {
            let (p, line, fed) = fed_line(n, 300);
            let (src, far) = (p.steam_bar(line[0]).unwrap(), p.steam_bar(line[n as usize - 1]).unwrap());
            eprintln!("{n} long: source {src}, far end {far} hundredths of a bar; {fed} units fed, {} condensed", p.water.iter().sum::<i64>());
            // (read a second's steps after its feed)
            assert!(src > 800, "{src}");
            assert_eq!(if holds { far * 5 > src } else { far * 20 < src }, true, "{n} long: far end {far} of {src}: {:?}", bars(&p, &line));
            assert_eq!(p.held(), fed);
            assert!(p.water.iter().sum::<i64>() > fed / 2, "most of it condensed into water");
        }
    }

    /// ADR 0445: a line 30 long in colder air keeps less steam at its far end, in hotter air more, lagged more than bare; every unit
    /// fed in still there.
    #[test]
    fn steam_cools_with_its_air_and_less_lagged() {
        let far = |air: i64, lagged: bool| {
            let (p, line, fed) = fed_line_in(30, 300, air, lagged);
            assert_eq!(p.held(), fed, "{air} C, lagged {lagged}");
            p.steam_bar(line[29]).unwrap()
        };
        let (cold, mild, hot, lagged) = (far(-20, false), far(20, false), far(100, false), far(20, true));
        eprintln!("far end at -20 C {cold}, 20 C {mild}, 100 C {hot}, lagged at 20 C {lagged}");
        assert!(cold < mild && mild < hot, "{cold} {mild} {hot}");
        assert!(lagged > mild, "{lagged} {mild}");
    }

    /// ADR 0445: at one cell, 10 bar in 20 C air, a bare pipe loses about today's 128th a second, a lagged one a quarter of that,
    /// steam in hotter air none; no unit made or lost.
    #[test]
    fn a_lagged_pipe_loses_a_quarter() {
        let b = at(0, 0, 3);
        let lost = |lag: bool, air: i64| {
            let mut p = Pipes::new(&[(b, 0, false, 32 * GRAIN)]);
            if lag {
                p.lag(b);
            }
            p.cool(|_| air);
            assert_eq!(p.held(), 32);
            32 * GRAIN - p.steam[0]
        };
        let (bare, lagged) = (lost(false, 20), lost(true, 20));
        assert!((bare - 32 * GRAIN / 128).abs() <= 3, "{bare}");
        assert!((bare - 4 * lagged).abs() <= 4 && lagged > 0, "{bare} {lagged}");
        assert_eq!(lost(false, 200), 0);
    }

    /// ADR 0445: 10 units at 100 C fall into a pipe holding 10 at 20 C: it ends near 60 C, the empty one holds no heat, and the
    /// heat's sum is the same every step.
    #[test]
    fn hot_water_mixes_with_cold() {
        let (high, low) = (at(0, 0, 4), at(0, 0, 3));
        let mut p = Pipes::new(&[(high, 10, false, 0), (low, 10, false, 0)]);
        assert!(p.set_heat(high, 1000));
        for _ in 0..600 {
            p.step();
            assert_eq!(p.heat.iter().sum::<i64>(), 1200);
        }
        assert_eq!((p.units(high), p.heat(high)), (Some(0), Some(0)));
        let t = p.temp(low).unwrap();
        assert!((58..=62).contains(&t), "{t} C");
    }

    /// ADR 0445: a tangle of pipes with water at many temperatures sloshes for thousands of steps: no heat made or lost.
    #[test]
    fn no_heat_is_made_or_lost() {
        let cells: Vec<(Block, i64, bool, i64)> = (0..24).map(|k| (at(k % 6, (k * k) % 3, k / 6), (k as i64 * 97) % (3 * FULL), k == 7, 0)).collect();
        let mut p = Pipes::new(&cells);
        for (k, c) in cells.iter().enumerate() {
            p.set_heat(c.0, c.1 * (k as i64 * 37 % 160 + COLD));
        }
        let before: i64 = p.heat.iter().sum();
        let mut moved = false;
        for _ in 0..5000 {
            let was = p.heat.clone();
            p.step();
            moved |= p.heat != was;
            assert_eq!(p.heat.iter().sum::<i64>(), before);
            assert!(p.water.iter().zip(&p.heat).all(|(w, h)| *w > 0 || *h == 0), "an empty cell holds no heat");
        }
        assert!(moved, "the heat moved");
    }

    /// ADR 0445: water at 100 C in 20 C air cools toward it, lagged slower, never under it, and reaches it.
    #[test]
    fn hot_water_cools_toward_its_air() {
        let b = at(0, 0, 3);
        let after = |lag: bool, secs: u32| {
            let mut p = Pipes::new(&[(b, 100, false, 0)]);
            p.set_heat(b, 100 * 100);
            if lag {
                p.lag(b);
            }
            for _ in 0..secs {
                p.cool(|_| 20);
                assert!(p.temp(b).unwrap() >= 20);
            }
            p.temp(b).unwrap()
        };
        let (bare, lagged) = (after(false, 60), after(true, 60));
        assert!(bare < 80 && lagged > bare && lagged < 100, "bare {bare}, lagged {lagged}");
        assert_eq!(after(false, 3000), 20);
    }

    /// ADR 0445: water at 90 C in -20 C air cools to `COLD` and no lower.
    #[test]
    fn water_is_never_colder_than_cold() {
        let b = at(0, 0, 3);
        let mut p = Pipes::new(&[(b, 100, false, 0)]);
        p.set_heat(b, 100 * 90);
        for _ in 0..3000 {
            p.cool(|_| -20);
            assert!(p.temp(b).unwrap() >= COLD);
        }
        assert_eq!(p.temp(b), Some(COLD));
    }

    /// ADR 0445: a network of cold water and no steam asks the air of no cell; one cell of hot water asks it once.
    #[test]
    fn cold_water_asks_no_air() {
        let cells: Vec<(Block, i64, bool, i64)> = (0..50).map(|x| (at(x, 0, 3), FULL / 2, x == 7, 0)).collect();
        let mut p = Pipes::new(&cells);
        let asked = std::cell::Cell::new(0);
        p.cool(|_| {
            asked.set(asked.get() + 1);
            20
        });
        assert_eq!(asked.get(), 0);
        p.set_heat(at(3, 0, 3), FULL / 2 * 60);
        p.cool(|_| {
            asked.set(asked.get() + 1);
            20
        });
        assert_eq!(asked.get(), 1);
    }

    /// ADR 0445: half a unit of steam squeezed over 13 bar in a nearly full pipe, with a valve: it drops to the valve's pressure
    /// and is not over its burst, the grains let out kept in `loose` until they are a whole unit; no unit made or lost.
    #[test]
    fn a_valve_lets_out_the_grains_over_its_pressure() {
        let b = at(0, 0, 3);
        let mut p = Pipes::new(&[(b, FULL - 2, false, GRAIN / 2)]);
        assert!(p.over(b).is_some(), "{:?}", p.steam_bar(b));
        let held = p.held();
        assert_eq!(p.vent(b, VALVE_BAR), 0);
        let bar = p.steam_bar(b).unwrap();
        assert!(bar <= VALVE_BAR && bar > VALVE_BAR - 125 / 8, "{bar}");
        assert!(p.over(b).is_none());
        assert_eq!(p.held(), held);
    }

    /// ADR 0445: a unit of steam a second into a pipe with room for four, vented each second: the pipe stays at the valve's
    /// pressure, and the units let out and those held are every unit fed.
    #[test]
    fn small_vents_lose_no_unit() {
        let b = at(0, 0, 3);
        let mut p = Pipes::new(&[(b, FULL - 4, false, 0)]);
        let (mut fed, mut out) = (0, 0);
        for _ in 0..300 {
            p.add_steam(b, GRAIN);
            fed += 1;
            out += p.vent(b, VALVE_BAR);
            assert!(p.steam_bar(b).unwrap() >= VALVE_BAR - 125 / 16 && p.over(b).is_none(), "{:?}", p.steam_bar(b));
            assert_eq!(p.held() + out, FULL - 4 + fed);
        }
        assert!(out > 0);
    }

    /// ADR 0445: the water steam condenses into is as hot as the steam was.
    #[test]
    fn condensed_steam_is_hot_water() {
        let b = at(0, 0, 3);
        let mut p = Pipes::new(&[(b, 0, false, 32 * GRAIN)]);
        for _ in 0..20 {
            p.cool(|_| 20);
        }
        assert!(p.units(b).unwrap() > 0);
        assert!(p.temp(b).unwrap() > 150, "{:?} C", p.temp(b));
    }

    /// ADR 0445: water taken out takes its share of the heat; water put in comes at `COLD`.
    #[test]
    fn water_taken_takes_its_heat() {
        let b = at(0, 0, 3);
        let mut p = Pipes::new(&[(b, 100, false, 0)]);
        p.set_heat(b, 100 * 80);
        p.add(b, -50);
        assert_eq!((p.units(b), p.temp(b)), (Some(50), Some(80)));
        p.add(b, 50);
        assert_eq!(p.temp(b), Some(50));
        assert_eq!(p.take(b), 100);
        assert_eq!(p.heat(b), Some(0));
        p.add(b, 10);
        assert_eq!(p.temp(b), Some(COLD));
    }

    /// ADR 0445: a closed line fed at its first cell as a boiler with no valve feeds it (91 units a second, up to 20 bar) passes
    /// its bursting pressure; with a valve on that cell, letting out what is over 13 bar each second before the look, it never
    /// does, and what is in the pipes and what was let out is every unit fed. Fed only to 10 bar, the valve lets nothing out.
    #[test]
    fn a_valve_keeps_a_line_under_its_burst() {
        let line: Vec<Block> = (0..10).map(|x| at(x, 0, 3)).collect();
        for (top, valve) in [(2000, false), (2000, true), (1000, true)] {
            let mut p = Pipes::new(&line.iter().map(|b| (*b, 0, false, 0)).collect::<Vec<_>>());
            let (mut fed, mut out, mut over) = (0, 0, false);
            for _ in 0..120 {
                p.cool(|_| 20);
                let units = (p.steam_room(line[0], top).unwrap() / GRAIN).min(91);
                p.add_steam(line[0], units * GRAIN);
                fed += units;
                if valve {
                    out += p.vent(line[0], VALVE_BAR);
                }
                over |= line.iter().any(|b| p.over(*b).is_some());
                assert_eq!(p.held() + out, fed);
                for _ in 0..60 {
                    p.step();
                }
            }
            assert_eq!(over, top == 2000 && !valve, "{top} bar, valve {valve}");
            assert_eq!(out > 0, top == 2000 && valve, "{top} bar, valve {valve}: {out} let out");
        }
        assert_eq!(VALVE_BAR, (crate::boiler::bar(crate::boiler::VALVE) * 100.0).round() as i64);
    }

    /// A pipe full of water takes no steam; steam in a cell whose water rises to full all condenses.
    #[test]
    fn a_full_pipe_holds_no_steam() {
        let b = at(0, 0, 3);
        let p = Pipes::new(&[(b, FULL, false, 0)]);
        assert_eq!(p.steam_room(b, 1000), Some(0));
        let mut p = Pipes::new(&[(b, 0, false, 30 * GRAIN)]);
        assert_eq!(p.steam_bar(b), Some(30 * GRAIN * 125 / (4 * FULL)));
        assert!(p.add(b, FULL));
        p.cool(|_| 20);
        assert_eq!((p.steam(b), p.units(b)), (Some(0), Some(FULL + 30)));
    }

    /// A level steam line with a pipe going down from its middle to a tank: the water it condenses ends up in the tank,
    /// the line's cells nearly empty of water.
    #[test]
    fn a_drip_leg_drains_a_steam_line() {
        let line: Vec<Block> = (0..10).map(|x| at(x, 0, 3)).collect();
        let (leg, tank) = (at(5, 0, 2), at(5, 0, 1));
        let mut cells: Vec<(Block, i64, bool, i64)> = line.iter().map(|b| (*b, 0, false, 0)).collect();
        cells.extend([(leg, 0, false, 0), (tank, 0, true, 0)]);
        let mut p = Pipes::new(&cells);
        for _ in 0..600 {
            p.cool(|_| 20);
            let units = p.steam_room(line[0], 1000).unwrap() / GRAIN;
            p.add_steam(line[0], units * GRAIN);
            for _ in 0..60 {
                p.step();
            }
        }
        let water: i64 = p.water.iter().sum();
        let in_line: Vec<i64> = line.iter().map(|b| p.units(*b).unwrap()).collect();
        eprintln!("condensed {water}, the tank {}, the line {in_line:?}", p.units(tank).unwrap());
        assert!(water > 2 * FULL, "{water}");
        assert!(p.units(tank).unwrap() > water * 3 / 4, "the tank {} of {water}; the line {in_line:?}", p.units(tank).unwrap());
        assert!(in_line.iter().all(|&w| w < FULL / 4), "{in_line:?}");
    }

    /// `take` gives all of a cell's water, steam and dew back in whole units, the rest kept in `loose`; `held` stays exact.
    #[test]
    fn take_gives_whole_units() {
        let (a, b) = (at(0, 0, 3), at(1, 0, 3));
        let mut p = Pipes::new(&[(a, 7, false, 0), (b, 0, false, 0)]);
        p.add_steam(a, 50 * GRAIN);
        for k in 0..600 {
            p.step();
            if k % 60 == 0 {
                p.cool(|_| 20);
            }
        }
        let before = p.held();
        assert!(p.steam(a).unwrap() % GRAIN != 0 && p.steam(b).unwrap() % GRAIN != 0, "grains short of a unit in each");
        let got = p.take(a);
        assert!(got > 7);
        assert_eq!((p.units(a), p.steam(a)), (Some(0), Some(0)));
        assert!(p.loose > 0 && p.loose < GRAIN, "{}", p.loose);
        assert_eq!(p.held() + got, before);
        let got = got + p.take(b);
        assert_eq!((p.held(), p.loose, got), (0, 0, before));
    }

    /// ADR 0427: a pipe of steam bursts at 16 bar, not a grain under; a tank at 25, not at 20; a pipe of water at the
    /// head of 170 blocks over its floor (16.66 bar) too.
    #[test]
    fn a_pipe_or_tank_over_its_pressure_is_over() {
        let b = at(0, 0, 3);
        // (an empty pipe's 16 bar: 1600 x 4 x FULL / 125 = 13107.2 grains)
        assert_eq!(Pipes::new(&[(b, 0, false, 13108)]).over(b), Some(0));
        assert_eq!(Pipes::new(&[(b, 0, false, 13107)]).over(b), None);
        // (an empty tank's 20 bar is 1024 units of steam, 25 bar 1280)
        assert_eq!(Pipes::new(&[(b, 0, true, 1024 * GRAIN)]).over(b), None);
        assert_eq!(Pipes::new(&[(b, 0, true, 1280 * GRAIN)]).over(b), Some(0));
        // (170 blocks of head: a quarter block full, then 256 units of head a unit over full, so FULL + 2716 units: 16.66 bar)
        let mut p = Pipes::new(&[(b, 0, false, 0)]);
        assert_eq!(p.over(b), None);
        p.add(b, FULL + 2716);
        assert_eq!(p.head(b), Some(3 * U + 170 * U));
        assert_eq!(p.over(b), Some(66));
    }

    /// ADR 0427: steam squeezed by water coming in condenses rather than rise in pressure; no unit or grain made or lost.
    #[test]
    fn steam_squeezed_by_water_condenses() {
        let b = at(0, 0, 3);
        // (10.00 bar in an empty pipe: 1000 x 4 x FULL / 125 = 8192 grains, 32 units)
        let mut p = Pipes::new(&[(b, 0, false, 32 * GRAIN)]);
        assert_eq!(p.steam_bar(b), Some(1000));
        p.add(b, 250);
        let held = p.held();
        p.cool(|_| 20);
        assert!(p.steam_bar(b).unwrap() <= 1000, "{:?}", p.steam_bar(b));
        assert_eq!(p.held(), held);
        assert_eq!(p.grains() % GRAIN, 0);
    }

    /// Timing, by hand: 10,000 cells in a line, the ns a cell a step with and without steam.
    #[test]
    #[ignore]
    fn time_a_long_line() {
        for steam in [0, 8 * GRAIN] {
            let mut p = Pipes::new(&(0..10_000).map(|x| (at(x, 0, 3), 0, false, steam)).collect::<Vec<_>>());
            let t = std::time::Instant::now();
            for _ in 0..600 {
                p.step();
            }
            eprintln!("steam {steam}: {:.1} ns a cell a step", t.elapsed().as_nanos() as f64 / 600.0 / 10_000.0);
            // (and its second's cooling, every cell holding water, ADR 0445)
            p.add(at(0, 0, 3), 10 * FULL);
            (0..10_000).for_each(|x| _ = p.add(at(x, 0, 3), FULL / 2));
            let t = std::time::Instant::now();
            for _ in 0..60 {
                p.cool(|_| 20);
            }
            eprintln!("steam {steam}: cool {:.1} ns a cell a second", t.elapsed().as_nanos() as f64 / 60.0 / 10_000.0);
        }
    }

    /// [draft] A welded steel tank holds more than the riveted pressure tank, which holds more than a copper pipe; it is a tank of the line.
    #[test]
    fn a_welded_tank_holds_more_than_a_riveted_one() {
        let (pipe, tank, welded) = (BLOCKS.id("copper pipe"), BLOCKS.id("pressure tank"), BLOCKS.id("welded pressure tank"));
        assert!(burst(welded) > burst(tank) && burst(tank) > burst(pipe), "{} {} {}", burst(welded), burst(tank), burst(pipe));
        assert!(is_cell(welded) && !is_pipe(welded));
    }

    fn oil() -> u8 {
        crate::fluids::FLUIDS.now().kind("oil").unwrap()
    }

    /// [draft] Any liquid in the pipes: a line holds one at a time. Oil poured into an empty line is its liquid; water is
    /// refused while it holds any; drained dry it takes water again.
    #[test]
    fn a_line_holds_one_liquid_at_a_time() {
        let line: Vec<Block> = (0..4).map(|x| at(x, 0, 3)).collect();
        let mut p = Pipes::new(&line.iter().map(|b| (*b, 0, false, 0)).collect::<Vec<_>>());
        assert_eq!(p.kind(line[0]), None, "an empty line holds nothing");
        assert!(p.takes(line[0], WATER) && p.takes(line[0], oil()));
        let top = 4 * U;
        let put = p.put(line[0], 2 * FULL, oil(), 20, top);
        assert_eq!(put, 2 * FULL, "the line takes it all, spread along it");
        assert_eq!(p.kind(line[3]), Some(oil()), "the whole line holds oil");
        assert!(!p.takes(line[2], WATER) && p.put(line[2], FULL, WATER, 20, top) == 0, "water is refused");
        assert_eq!(p.water(line[0]), Some(0), "oil is no water to a boiler");
        assert_eq!(p.held_water(), 0);
        let (got, heat) = p.drain(line[1], 10 * FULL);
        assert_eq!((got, heat), (2 * FULL, 2 * FULL * 20), "drained, with its heat");
        assert_eq!(p.kind(line[0]), None, "drained, it is free again");
        assert!(p.takes(line[0], WATER));
        assert!(p.add(line[0], FULL));
        assert_eq!((p.kind(line[0]), p.water(line[0])), (Some(WATER), Some(FULL)), "water fills it now");
    }

    /// [draft] A pour fills a line only up to the head it is poured at: cells above it take none.
    #[test]
    fn a_pour_fills_no_higher_than_it_is_poured() {
        let col: Vec<Block> = (0..6).map(|z| at(0, 0, z)).collect();
        let mut p = Pipes::new(&col.iter().map(|b| (*b, 0, false, 0)).collect::<Vec<_>>());
        let put = p.put(col[0], U, oil(), 20, 3 * U);
        assert!(put > 0 && put < U, "{put}");
        assert!(p.units(col[2]).unwrap() >= FULL && p.units(col[3]) == Some(0), "{:?}", col.iter().map(|b| p.units(*b)).collect::<Vec<_>>());
    }

    /// [draft] Oil, more viscous than water (`data/fluids.toml`), runs slower along a level line.
    #[test]
    fn oil_runs_slower_than_water() {
        let far = |kind: u8| {
            let line: Vec<Block> = (0..10).map(|x| at(x, 0, 3)).collect();
            let mut p = Pipes::new(&line.iter().map(|b| (*b, if b.pos.x == 0 { 10 * FULL } else { 0 }, false, 0)).collect::<Vec<_>>());
            p.set_kind(line[0], kind);
            (0..60 * 5).for_each(|_| p.step());
            p.units(line[9]).unwrap()
        };
        let (water, oil) = (far(WATER), far(oil()));
        assert!(water > oil, "water {water}, oil {oil} at the far end");
    }

    /// [draft] A liquid's pressure is its head times its density: a column of oil (850 kg/m3) presses less than one of water.
    #[test]
    fn pressure_follows_density() {
        let col: Vec<Block> = (0..4).map(|z| at(0, 0, z)).collect();
        let full: Vec<(Block, i64, bool, i64)> = col.iter().map(|b| (*b, FULL, false, 0)).collect();
        let (mut w, mut o) = (Pipes::new(&full), Pipes::new(&full));
        o.set_kind(col[0], oil());
        (0..600).for_each(|_| {
            w.step();
            o.step();
        });
        let (pw, po) = (w.pressure(col[0]).unwrap(), o.pressure(col[0]).unwrap());
        // (pressure is whole hundredths of a bar: a short column rounds to within one)
        assert!(pw > 0 && (po - pw * 850 / 1000).abs() <= 1, "water {pw}, oil {po}");
    }

    /// [draft] The hottest liquid a cell takes: copper well under lava's 1150 C, steel more than copper.
    #[test]
    fn copper_takes_no_lava() {
        let lava = crate::fluids::FLUIDS.now().get(crate::fluids::FLUIDS.now().kind("lava").unwrap()).heat.as_ref().unwrap().pour as i64;
        let (pipe, tank) = (BLOCKS.id("copper pipe"), BLOCKS.id("pressure tank"));
        assert!(hot(pipe) < lava && hot(pipe) < 1085 && hot(tank) > hot(pipe));
        assert!(hot(pipe) > 201, "steam at a pipe's 16 bar (201 C) condenses to water it holds");
    }
}
