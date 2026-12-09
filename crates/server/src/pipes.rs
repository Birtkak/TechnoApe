//! Server: the copper pipes and the counted water in them (ADR 0418; `engine::pipes`): the pipes found again from the
//! edits as the machines are (`note_power`), their network built again only when an edit made it stale, each pipe's
//! units carried across, stepped as often as the water. A pump puts what it lifts into a pipe on its faces (`pumps`), a
//! boiler beside a pipe drinks from it once a second, a pipe dug pours its water out where it lay; everyone is told how
//! full each pipe is and its pressure. A pressure tank (ADR 0421) is a cell of the same network holding a block
//! of water, and does all a pipe does.
use super::*;
use engine::liquid::U;
use engine::pipes::{self, FULL};
use glam::IVec3;

/// The head a pump drives water up to, blocks over its own cell. A taste default: water lifted 10 blocks up a pipe.
pub(super) const PUMP_HEAD: i64 = 10;
/// The pressure of a block of head of water, bar.
const BAR_A_BLOCK: f64 = 0.098;
/// The six faces of a cell.
pub(super) const FACES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

#[derive(Default)]
pub(super) struct Pipes {
    /// Every pipe and pressure tank, by its cell, found as the machines are: whether it is a tank.
    cells: BTreeMap<PileKey, bool>,
    /// Their network and its water; built again before its next use once `stale`.
    pub(super) net: pipes::Pipes,
    stale: bool,
    /// Each pipe's fill, percent, and its pressure, hundredths of a bar, as everyone was last told it (`ToClient::Pipes`).
    pub(super) told: BTreeMap<PileKey, (u8, u16)>,
}

impl Server {
    /// What the edits did to the pipes (`changed`, or a save's edits): one put down joins, one taken away or built over
    /// leaves and pours out what it held.
    pub(super) fn note_pipes(&mut self, changed: &[(Block, u16)]) {
        let (pipe, tank) = (BLOCKS.id("copper pipe"), BLOCKS.id("pressure tank"));
        for &(b, m) in changed {
            let k = key(b);
            if m == pipe || m == tank {
                // (a cell that changes kind keeps its units)
                self.pipes.stale |= self.pipes.cells.insert(k, m == tank) != Some(m == tank);
            } else if self.pipes.cells.remove(&k).is_some() {
                self.pipes.stale = true;
                let units = self.pipes.net.units(b).unwrap_or(0);
                self.pipes.net.add(b, -units);
                self.spill(b, units);
            }
        }
    }

    /// `units` of water poured out into the world at `b`; booked as removed where the water there takes none.
    fn spill(&mut self, b: Block, units: i64) {
        if units <= 0 {
            return;
        }
        let World { bodies, edits, water, sky, time, .. } = &mut self.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        if !water.pour_kind(&g, World::col(b), b.pos.z, units, engine::fluids::WATER) {
            self.removed += units;
        }
    }

    /// The network, built again when an edit made it stale, each pipe keeping its units.
    pub(super) fn pipe_net(&mut self) {
        if !self.pipes.stale {
            return;
        }
        let p = &mut self.pipes;
        let cells: Vec<(Block, i64, bool)> = p.cells.iter().map(|(&k, &tank)| (unkey(k), p.net.units(unkey(k)).unwrap_or(0), tank)).collect();
        (p.net, p.stale) = (pipes::Pipes::new(&cells), false);
    }

    /// A save's pipes' water put back (after `note_pipes` of its edits); water of a pipe no longer there is booked removed.
    pub(super) fn restore_pipes(&mut self, saved: &[(Block, i64)]) {
        self.pipe_net();
        for &(b, u) in saved.iter().filter(|p| p.1 > 0) {
            if !self.pipes.net.add(b, u) {
                self.removed += u;
            }
        }
    }

    /// A pipe on a face of the pump at `b` whose head is under the pump's own height and `PUMP_HEAD`, and the units it takes
    /// before it reaches that: where its water goes.
    pub(super) fn pipe_to_fill(&self, b: Block) -> Option<(Block, i64)> {
        let top = (b.pos.z as i64 + PUMP_HEAD) * U;
        FACES.iter().map(|d| Block { pos: b.pos + *d, ..b }).find_map(|n| self.pipes.net.room(n, top).filter(|&r| r > 0).map(|r| (n, r)))
    }

    /// Every tick the pipes step as often as the water (`steps`); once a second each thirsty boiler beside a pipe drinks
    /// from it, and everyone is told the pipes whose fill or pressure changed.
    pub(super) fn pipes(&mut self, steps: u32) {
        if self.pipes.cells.is_empty() && self.pipes.told.is_empty() {
            return;
        }
        self.pipe_net();
        for _ in 0..steps {
            self.pipes.net.step();
        }
        if self.tick % TICK_HZ as u64 != 0 {
            return;
        }
        let cells: Vec<(Block, i64)> = self.pipes.net.cells().filter(|c| c.1 > 0).collect();
        for (b, _) in cells {
            let Some((at, room)) = self.thirsty(b, &FACES) else { continue };
            let take = self.pipes.net.units(b).unwrap_or(0).min(room);
            if take > 0 {
                self.pipes.net.add(b, -take);
                self.top_up(at, take);
            }
        }
        let mut now = BTreeMap::new();
        for (b, u) in self.pipes.net.cells() {
            let fill = (u * 100 / self.pipes.net.full(b).unwrap_or(FULL)).clamp(0, 100) as u8;
            let bar = (self.pipes.net.head(b).unwrap_or(0) - b.pos.z as i64 * U) as f64 / U as f64 * BAR_A_BLOCK;
            let seen = (fill, (bar * 100.0).round().clamp(0.0, u16::MAX as f64) as u16);
            if seen != (0, 0) {
                now.insert(key(b), seen);
            }
        }
        let mut news: Vec<(Block, u8, u16)> = now.iter().filter(|(k, s)| self.pipes.told.get(k) != Some(s)).map(|(k, s)| (unkey(*k), s.0, s.1)).collect();
        news.extend(self.pipes.told.keys().filter(|k| !now.contains_key(k)).map(|k| (unkey(*k), 0, 0)));
        self.pipes.told = now;
        if !news.is_empty() {
            for c in &self.clients {
                c.link.send(ToClient::Pipes(news.clone()));
            }
        }
    }
}
