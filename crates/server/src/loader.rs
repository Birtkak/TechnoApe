//! Server: the fuel loader ([draft], `engine::ship`): a chest beside a launch pad that fills the tanks of whatever stands over the pad, so a
//! factory's belts fuel a ship. Belts and chutes bring it fuel alone (`put_into`) and take the empties alone (`draw_of`); it pours what
//! goes into the tanks there, kerosene or fusion, by the rules of a hand's canister (`pour`).
//! shortcut: two ships on one pad are filled as one, tank after tank.
use super::*;
use crate::ships::{level, step, SIDES};
use engine::blocks::AIR;
use engine::items::Stack;
use engine::ship::{self, SHIPS};
use glam::IVec3;

/// The slots of its chest belts leave free for the empties.
pub(super) const EMPTIES: usize = 6;
/// Ticks between pours, one canister each: four a second, 27 t in as many seconds.
const EVERY: u64 = TICK_HZ as u64 / 4;
/// Ticks between looks at what stands over the pad.
const LOOK: u64 = TICK_HZ as u64;

/// Where fuel is loaded: each loader with the tanks over its pad as last looked at, and every tank block that stands.
#[derive(Default)]
pub(super) struct Fuelling {
    pub(super) loaders: BTreeMap<PileKey, Vec<PileKey>>,
    pub(super) tanks: BTreeSet<PileKey>,
}

/// Whether `item` fills a ship's tank.
pub(super) fn is_fuel(item: u16) -> bool {
    SHIPS.fuel_of(item).is_some()
}

pub(super) fn fuel_in(s: &Slot) -> bool {
    s.is_some_and(|s| is_fuel(s.item))
}

/// `s` put into `slots` whole, or not at all.
fn stow(slots: &[Slot], mut s: Stack) -> Option<Vec<Slot>> {
    let (mut new, full) = (slots.to_vec(), ITEMS.stack(s.item));
    for o in new.iter_mut().flatten().filter(|o| o.item == s.item && o.payload == s.payload) {
        let d = s.n.min(full.saturating_sub(o.n));
        (o.n, s.n) = (o.n + d, s.n - d);
    }
    for o in new.iter_mut().filter(|o| o.is_none()) {
        if s.n == 0 {
            break;
        }
        let d = s.n.min(full);
        (*o, s.n) = (Some(Stack { n: d, ..s }), s.n - d);
    }
    (s.n == 0).then_some(new)
}

impl Server {
    /// The loaders and tanks the edits add or take (`changed`, or a save's edits).
    pub(super) fn note_loaders(&mut self, changed: &[(Block, u16)]) {
        for (b, _) in changed {
            // (as it stands now: a cell may change twice in a tick; and as edited, for a body whose ground is not in yet reads as air)
            let (k, m) = (key(*b), self.world.edit(*b).unwrap_or(AIR));
            if ship::is_loader(m) {
                self.fuelling.loaders.entry(k).or_default();
            } else {
                self.fuelling.loaders.remove(&k);
            }
            if SHIPS.of(m).is_some_and(|p| p.fuel > 0.0) {
                self.fuelling.tanks.insert(k);
            } else {
                self.fuelling.tanks.remove(&k);
            }
        }
    }

    /// The cells of launch pad the loader at `b` touches: beside it, or beside the ground it stands on.
    fn pads_by(&self, b: Block) -> Vec<Block> {
        let near = SIDES.iter().filter(|s| s.z == 0).flat_map(|s| [*s, *s - IVec3::Z]);
        near.filter_map(|s| step(&self.world, b, s)).filter(|p| self.world.block(*p) == *ship::PAD_ID).collect()
    }

    /// The tanks over the pads `by` a loader, lowest first.
    fn tanks_over(&self, by: &[Block]) -> Vec<PileKey> {
        let mut out: Vec<Block> = Vec::new();
        let mut seen: Vec<(Block, BTreeSet<(i32, i32)>)> = Vec::new();
        for &p in by {
            if seen.iter().any(|(q, over)| q.pos.z == p.pos.z && (q.body, q.face) == (p.body, p.face) && over.contains(&(p.pos.x, p.pos.y))) {
                continue;
            }
            let over = self.pad_from(p);
            let up = |t: &Block| (t.body, t.face) == (p.body, p.face) && (1..=ship::LONGEST).contains(&(t.pos.z - p.pos.z)) && over.contains(&(t.pos.x, t.pos.y));
            out.extend(self.fuelling.tanks.iter().map(|k| unkey(*k)).filter(up));
            seen.push((p, over));
        }
        out.sort_by_key(|t| (t.pos.z, key(*t)));
        let mut out: Vec<PileKey> = out.into_iter().map(key).collect();
        out.dedup();
        out
    }

    /// Those of `tanks` that still stand and hold fuel for engines of `kind`, each with what it holds at most, kg.
    fn of_kind(&self, tanks: &[PileKey], kind: &str) -> Vec<(PileKey, f64)> {
        tanks.iter().filter_map(|k| SHIPS.of(self.world.block(unkey(*k))).filter(|p| p.feeds() == Some(kind)).map(|p| (*k, p.fuel))).collect()
    }

    /// Four times a second: each loader with fuel pours one canister or cell of it into the tanks over its pad that have room.
    pub(super) fn fuel_loaders(&mut self) {
        if !self.tick.is_multiple_of(EVERY) || self.fuelling.loaders.is_empty() {
            return;
        }
        let mut loaders = std::mem::take(&mut self.fuelling.loaders);
        for (k, tanks) in &mut loaders {
            let b = unkey(*k);
            let Some(slots) = self.chests.get(k).filter(|s| self.world.loaded(b.body as usize) && s.iter().any(fuel_in)) else {
                continue;
            };
            if self.tick.is_multiple_of(LOOK) {
                *tanks = self.tanks_over(&self.pads_by(b));
            }
            if tanks.is_empty() {
                continue;
            }
            // the first fuel in it that a tank there has room for, if its empties have room here
            let next = (0..slots.len()).find_map(|j| {
                let s = slots[j]?;
                let f = SHIPS.fuel_of(s.item)?;
                let to = self.of_kind(tanks, &f.engine);
                let (has, whole) = level(&self.tanks, &to);
                let mut new = slots.clone();
                new[j] = (s.n > 1).then_some(Stack { n: s.n - 1, ..s });
                let new = f.empties(1).map_or(Some(new.clone()), |e| stow(&new, e))?;
                (has < whole - 1.0).then_some((s.item, f, to, new))
            });
            let Some((item, f, to, new)) = next else { continue };
            self.pour(&to, f, item, 1);
            self.chests.insert(*k, new);
            let (has, whole) = level(&self.tanks, &to);
            if has >= whole - 1.0 {
                self.near(b, &format!("Fuel loader: the ship on the launch pad is full, {whole:.0} kg"));
            }
        }
        self.fuelling.loaders = loaders;
    }

    /// What the loader at `b` says to who opens it: how full the ship is, or what is missing.
    pub(super) fn loader_line(&self, b: Block) -> String {
        let by = self.pads_by(b);
        if by.is_empty() {
            return "Fuel loader: no launch pad beside it. Put it against the edge of one".into();
        }
        let tanks = self.tanks_over(&by);
        let slots = self.chests.get(&key(b)).cloned().unwrap_or_default();
        let mut lines = Vec::new();
        for f in SHIPS.fuel.iter().enumerate().filter(|(k, f)| SHIPS.fuel[k + 1..].iter().all(|g| g.engine != f.engine)).map(|(_, f)| f) {
            let (has, whole) = level(&self.tanks, &self.of_kind(&tanks, &f.engine));
            if whole <= 0.0 {
                continue;
            }
            let fits = |s: &&Stack| SHIPS.fuel_of(s.item).is_some_and(|g| g.engine == f.engine);
            lines.push(format!("{has:.0} of {whole:.0} kg aboard{}", if has >= whole - 1.0 {
                ", full".into()
            } else if !slots.iter().flatten().any(|s| fits(&s)) {
                format!(". Bring {}s by belt, chute or hand", f.item)
            } else if slots.iter().flatten().filter(fits).all(|s| s.n > 1 && SHIPS.fuel_of(s.item).and_then(|g| g.empties(1)).is_some_and(|e| stow(&slots, e).is_none())) {
                ". No room for the empties: take them out by belt, chute or hand".into()
            } else {
                ", filling".into()
            }));
        }
        if lines.is_empty() { "Fuel loader: no fuel tank stands over the launch pad".into() } else { format!("Fuel loader: {}", lines.join("; ")) }
    }
}
