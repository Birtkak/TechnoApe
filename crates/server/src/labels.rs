//! Server: the names players give their chests (`ToServer::Name`, `engine::stores::name`), by cell, and by ship and cell for one aboard. A name goes
//! with its chest up and down again on a ship, into a yard and out of it, and ends with it.
use super::*;
use engine::stores::is_chest;
use serde::{Deserialize, Serialize};

/// As saved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Labels {
    pub cells: BTreeMap<PileKey, String>,
    /// By the ship's rigid body and the cell in it.
    pub aboard: BTreeMap<(u32, [i32; 3]), String>,
    /// Of a ship set down in its yard, by the yard's anchor and the cell from the yard's corner, as `yard::Laid` has what is in them.
    pub yards: BTreeMap<(PileKey, [i32; 3]), String>,
}

impl Labels {
    /// Read from a save: only names a player could have given, in cells there are.
    pub fn sound(mut self, exists: impl Fn(Block) -> bool) -> Labels {
        let ok = |n: &String| !n.is_empty() && *n == engine::stores::name(n);
        self.cells.retain(|k, n| ok(n) && exists(unkey(*k)));
        self.aboard.retain(|_, n| ok(n));
        self.yards.retain(|k, n| ok(n) && exists(unkey(k.0)));
        self
    }
}

impl Server {
    /// Client i names the chest whose window it has open; empty: it has no name any more.
    pub(super) fn name_chest(&mut self, i: usize, at: Block, text: &str) {
        let c = &self.clients[i];
        if c.chest != Some(at) || c.vitals.dead.is_some() || c.spectator || !self.reaches_chest(at, c.phys.pos) {
            return;
        }
        let name = engine::stores::name(text);
        if let Some((k, cell)) = self.aboard_at(at, c.phys.pos) {
            let id = self.ships[k].body;
            if self.world.rigid.get(id).is_some_and(|b| is_chest(b.cell(cell))) {
                put(&mut self.labels.aboard, (id, cell.to_array()), name);
            }
        } else if is_chest(self.world.block(at)) {
            put(&mut self.labels.cells, key(at), name);
        }
        // (everyone at it reads it at once)
        let open: Vec<usize> = (0..self.clients.len()).filter(|&j| self.clients[j].chest == Some(at)).collect();
        self.tell_doing(&open);
    }

    /// The name of the chest that client i calls `at`; empty: none.
    pub(super) fn label(&self, i: usize, at: Block) -> String {
        match self.aboard_at(at, self.clients[i].phys.pos) {
            Some((k, c)) => self.labels.aboard.get(&(self.ships[k].body, c.to_array())),
            None => self.labels.cells.get(&key(at)),
        }
        .cloned()
        .unwrap_or_default()
    }

    /// Every tick: the names of chests that are gone go too.
    pub(super) fn sweep_labels(&mut self) {
        let w = &self.world;
        // (a body not loaded yet reads as air)
        self.labels.cells.retain(|k, _| !w.loaded(unkey(*k).body as usize) || is_chest(w.block(unkey(*k))));
        self.labels.aboard.retain(|k, _| w.rigid.get(k.0).is_some_and(|b| is_chest(b.cell(glam::IVec3::from_array(k.1)))));
        // (a yard's corner is looked for through all its cells: once a second)
        if self.labels.yards.is_empty() || !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let mut corners: BTreeMap<PileKey, Option<(u32, glam::IVec3)>> = BTreeMap::new();
        let (w, yards) = (&self.world, &self.lifters.yards);
        self.labels.yards.retain(|k, _| {
            let found = corners.entry(k.0).or_insert_with(|| yards.get(&k.0).and_then(|y| Some((y.body, yard::corner(w.rigid.get(y.body)?)?))));
            found.is_some_and(|(id, o)| w.rigid.get(id).is_some_and(|b| is_chest(b.cell(o + glam::IVec3::from_array(k.1)))))
        });
    }

    /// The ship that is body `id` stands in yard `k` now, its first cell at `place` from the yard's corner.
    pub(super) fn labels_set_down(&mut self, id: u32, k: PileKey, place: glam::IVec3) {
        let mine: Vec<[i32; 3]> = self.labels.aboard.keys().filter(|c| c.0 == id).map(|c| c.1).collect();
        for c in mine {
            if let Some(n) = self.labels.aboard.remove(&(id, c)) {
                self.labels.yards.insert((k, (glam::IVec3::from_array(c) + place).to_array()), n);
            }
        }
    }

    /// The ship taken out of yard `k` is body `id` now; `mine`: whether a cell from the yard's corner is its.
    pub(super) fn labels_taken_out(&mut self, id: u32, k: PileKey, place: glam::IVec3, mine: impl Fn(&glam::IVec3) -> bool) {
        let all: Vec<[i32; 3]> = self.labels.yards.keys().filter(|c| c.0 == k && mine(&glam::IVec3::from_array(c.1))).map(|c| c.1).collect();
        for c in all {
            if let Some(n) = self.labels.yards.remove(&(k, c)) {
                self.labels.aboard.insert((id, (glam::IVec3::from_array(c) - place).to_array()), n);
            }
        }
    }
}

fn put<K: Ord>(map: &mut BTreeMap<K, String>, k: K, name: String) {
    if name.is_empty() { map.remove(&k) } else { map.insert(k, name) };
}
