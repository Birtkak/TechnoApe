//! Server: what the chests hold (`engine::stores`), told to a player who asks from the inventory.
use super::*;
use engine::notice::{Notice, Tone, TODO};
use engine::stores::{Found, Told, SPOTS, STASH_M};
use std::collections::BTreeMap;

/// The things in `slots` of a chest that is block `m`: not what a request chest asks for (its first slots), nor a sign's text or a switch's settings,
/// kept as slots too.
pub(super) fn things(m: u16, slots: &[Slot]) -> impl Iterator<Item = &Stack> {
    slots.iter().skip(engine::robots::asks(m)).flatten().filter(|s| !engine::signs::is_text(s))
}

impl Server {
    /// The chests in the world, and the shelves, racks and stands that show what lies on them, the block each is and its slots: not the stores of yards and racks of rovers, whose cells are no places to walk
    /// to. (A world not loaded has no blocks to look at: what a request chest there asks for counts as in it.)
    fn chests_in_world(&self) -> impl Iterator<Item = (Block, u16, &[Slot])> {
        self.chests.iter().map(|(k, v)| (unkey(*k), v)).filter_map(|(b, v)| {
            let other = engine::rover::of_rack(b).is_some() || self.is_store(b) || self.world.loaded(b.body as usize) && !self.chest_at(b) && self.shows(b) == 0;
            (!other).then(|| (b, self.world.block(b), v.as_slice()))
        })
    }

    /// Client i asks what the chests of its world hold, or where `item` lies.
    pub(super) fn tell_stores(&mut self, i: usize, item: Option<u16>) {
        // (every chest there is looked through: a few times a second at most, and a press that falls between is asked again by its client)
        if self.clients[i].busy(self.tick, 4) {
            return;
        }
        let (here, me) = self.world.whereabouts(self.clients[i].phys.pos);
        let here = here as u16;
        let told = match item {
            None => {
                let mut n: BTreeMap<u16, u32> = BTreeMap::new();
                for (_, m, v) in self.chests_in_world().filter(|s| s.0.body == here) {
                    things(m, v).for_each(|s| *n.entry(s.item).or_default() += s.n as u32);
                }
                let mut items: Vec<(u16, u32)> = n.into_iter().collect();
                items.sort_by_key(|i| (std::cmp::Reverse(i.1), i.0));
                Told::All { body: here, items }
            }
            Some(item) if ITEMS.known(item) => {
                let count = |m: u16, v: &[Slot]| things(m, v).filter(|s| s.item == item).map(|s| s.n as u32).sum::<u32>();
                let mut away: BTreeMap<u16, u32> = BTreeMap::new();
                let mut spots: Vec<(Block, u32)> = Vec::new();
                // (what lies in a machine, its fuel too, is as lost to one who looks for it as what lies in a chest)
                let held = |v: &[Slot]| v.iter().flatten().filter(|s| s.item == item).map(|s| s.n as u32).sum::<u32>();
                let machines = self.furnaces.iter().map(|(k, f)| (unkey(*k), held(&f.slots)));
                for (b, n) in self.chests_in_world().map(|(b, m, v)| (b, count(m, v))).chain(machines).filter(|s| s.1 > 0) {
                    if b.body == here { spots.push((b, n)) } else { *away.entry(b.body).or_default() += n }
                }
                let far = |b: &Block| (self.world.block_centre(*b) - self.world.bodies[here as usize].centre).distance_squared(me);
                spots.sort_by(|a, b| far(&a.0).total_cmp(&far(&b.0)));
                let (chests, n) = (spots.len() as u32, spots.iter().map(|s| s.1).sum());
                spots.truncate(SPOTS);
                let aboard = self.ships.iter().flat_map(|s| s.chests.iter().map(|c| (self.world.rigid.get(s.body).map_or(engine::blocks::AIR, |b| b.cell(c.0)), &c.1))).map(|(m, v)| count(m, v)).sum::<u32>()
                    + self.ships.iter().flat_map(|s| &s.furnaces).map(|f| held(&f.1.slots)).sum::<u32>();
                Told::Found(Found { item, spots, chests, n, away: away.into_iter().collect(), aboard })
            }
            Some(_) => return,
        };
        self.clients[i].link.send(ToClient::Stores(told));
    }

    /// The plain chests within `STASH_M` of client i, the nearest first: no request chest, nor a machine's window, whose slots ask for something.
    fn near_chests(&self, i: usize) -> Vec<Block> {
        let feet = self.clients[i].phys.pos;
        let plain = |m: u16| engine::stores::is_chest(m) && engine::robots::chest(m) != Some(engine::robots::Chest::Request);
        let mut near: Vec<(f64, Block)> = self.chests_in_world().filter(|c| plain(c.1)).map(|c| (self.world.block_centre(c.0).distance(feet), c.0)).filter(|c| c.0 <= STASH_M && self.avatar_reaches(i, c.1)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter().map(|c| c.1).collect()
    }

    /// Client i's pack gets what it lacks for one make of the grid recipe called `recipe` out of `near_chests`: all of it, or nothing and
    /// a card with what is missing.
    pub(super) fn fetch(&mut self, i: usize, recipe: &str) {
        self.clients[i].inv_dirty = true;
        if self.tick < self.clients[i].fetch_to || self.clients[i].vitals.dead.is_some() {
            return;
        }
        self.clients[i].fetch_to = self.tick + 4;
        let Some(r) = engine::recipes::RECIPES.named(recipe).filter(|r| !r.assembler) else { return };
        // (the client lays it out by the same plan, so what this one lacks is what that one marks)
        let mut pack = self.clients[i].slots.clone();
        let lack = |slots: &[Slot]| engine::recipes::fill_plan(slots, r, true).map_or(Vec::new(), |p| p.1);
        let cells = lack(&pack);
        let mut full = cells.iter().any(|k| pack[items::CRAFT_AT + k].is_some());
        let near = self.near_chests(i);
        let mut moves: Vec<(Block, usize, usize)> = Vec::new();
        let mut missing: Vec<(u16, u32)> = Vec::new();
        for any in cells.iter().filter(|_| !full).filter_map(|k| r.cells[k / 3 * r.w + k % 3].as_ref()) {
            // (a stack partly used makes nothing: `recipes::make`)
            let fits = |s: &Stack| any.contains(&s.item) && (s.payload == 0 || items::tool(Some(*s)).is_some());
            let left = |b: Block, k: usize, s: &Stack| s.n as usize > moves.iter().filter(|m| (m.0, m.1) == (b, k)).count();
            let found = near.iter().find_map(|&b| self.chests.get(&key(b))?.iter().enumerate().find_map(|(k, s)| s.filter(|s| fits(s) && left(b, k, s)).map(|s| (b, k, s))));
            let Some((b, k, s)) = found else {
                match missing.iter_mut().find(|m| m.0 == any[0]) {
                    Some(m) => m.1 += 1,
                    None => missing.push((any[0], 1)),
                }
                continue;
            };
            let room = |t: &Slot| t.is_some_and(|t| t.item == s.item && t.payload == s.payload && t.n < ITEMS.stack(t.item));
            if let Some(j) = items::usable(&pack).find(|&j| room(&pack[j])).or_else(|| items::usable(&pack).find(|&j| pack[j].is_none())) {
                pack[j] = Some(pack[j].map_or(Stack { n: 1, ..s }, |t| Stack { n: t.n + 1, ..t }));
                moves.push((b, k, j));
            }
        }
        if !missing.is_empty() {
            return self.clients[i].tell(Notice::new(Tone::Care, "stash", "Not in the chests near you", put_line(&missing)));
        }
        // (all of it here, and what lies in the grid still has a place to go back to)
        full |= !lack(&pack).is_empty();
        if full {
            return self.clients[i].tell(Notice::new(Tone::Care, "stash", "Your pack is full", "Make room for what the recipe takes"));
        }
        let mut got: Vec<(u16, u32)> = Vec::new();
        for (b, k, j) in moves {
            let Some(item) = self.chests.get(&key(b)).and_then(|v| v[k]).map(|s| s.item) else { continue };
            if self.items_to(i, (Holder::Chest(b), k as u16), (Holder::Ape, j as u16), 1, true) {
                match got.iter_mut().find(|g| g.0 == item) {
                    Some(g) => g.1 += 1,
                    None => got.push((item, 1)),
                }
            }
        }
        if !got.is_empty() {
            self.clients[i].tell(Notice::new(Tone::Info, "stash", "Out of the chests near you", put_line(&got)));
        }
    }

    /// Client i's rows turn through its hotbar, all at once, by the slots the server has: a block dug or put down meanwhile splits nothing.
    pub(super) fn turn_rows(&mut self, i: usize, back: bool) {
        let c = &mut self.clients[i];
        if c.vitals.dead.is_none() && !c.spectator && items::turn_rows(&mut c.slots, back) {
            c.inv_dirty = true;
        }
    }

    /// Client i's hotbar filled up: each stack in it that has room for more gets it out of `near_chests`, the nearest first.
    pub(super) fn restock(&mut self, i: usize) {
        self.clients[i].inv_dirty = true;
        if self.tick < self.clients[i].restock_to || self.clients[i].vitals.dead.is_some() {
            return;
        }
        self.clients[i].restock_to = self.tick + 4;
        let near = self.near_chests(i);
        let short = |s: &Slot| s.is_some_and(|s| s.n < ITEMS.stack(s.item));
        let wanted = self.clients[i].slots[..items::HOTBAR].iter().any(short);
        let mut got: Vec<(u16, u32)> = Vec::new();
        for b in near {
            for to in 0..items::HOTBAR {
                for from in 0..self.chests.get(&key(b)).map_or(0, |v| v.len()) {
                    let Some(s) = self.clients[i].slots[to].filter(|s| short(&Some(*s))) else { break };
                    let Some(have) = self.chests.get(&key(b)).and_then(|v| v[from]).filter(|h| (h.item, h.payload) == (s.item, s.payload)) else { continue };
                    let n = have.n.min(ITEMS.stack(s.item) - s.n);
                    if self.items_to(i, (Holder::Chest(b), from as u16), (Holder::Ape, to as u16), n, true) {
                        match got.iter_mut().find(|g| g.0 == s.item) {
                            Some(g) => g.1 += n as u32,
                            None => got.push((s.item, n as u32)),
                        }
                    }
                }
            }
        }
        self.clients[i].tell(if !got.is_empty() {
            Notice::new(Tone::Good, "stash", "Out of the chests near you", put_line(&got))
        } else if wanted {
            Notice::new(Tone::Info, "stash", "Nothing to fill up with", format!("No chest within {STASH_M:.0} m holds what your hotbar does"))
        } else {
            Notice::new(Tone::Info, "stash", "Nothing to fill up", "No stack in your hotbar has room for more")
        });
    }

    /// Client i puts its pack away: what its rows hold goes into the plain chests within `STASH_M` that hold the same already, the nearest
    /// first; its hotbar stays. Not into a request chest, nor a machine's window, whose slots ask for something.
    pub(super) fn stash(&mut self, i: usize) {
        self.clients[i].inv_dirty = true;
        if self.tick < self.clients[i].stash_to || self.clients[i].vitals.dead.is_some() {
            return;
        }
        self.clients[i].stash_to = self.tick + 4;
        let near = self.near_chests(i);
        let (mut put, mut into): (Vec<(u16, u32)>, u32) = (Vec::new(), 0);
        let mut full = false;
        for b in near {
            let Some(held) = self.chests.get(&key(b)) else { continue };
            let mut some = false;
            full |= self.clients[i].slots[items::ROWS_AT..].iter().take(items::open(&self.clients[i].slots) - items::ROWS_AT).flatten().any(|s| held.iter().flatten().any(|t| t.item == s.item && t.payload == s.payload));
            for (from, to, n) in items::stack_moves(&self.clients[i].slots, held) {
                let Some(item) = self.clients[i].slots[from].map(|s| s.item) else { continue };
                if self.items_to(i, (Holder::Ape, from as u16), (Holder::Chest(b), to as u16), n, true) {
                    some = true;
                    match put.iter_mut().find(|p| p.0 == item) {
                        Some(p) => p.1 += n as u32,
                        None => put.push((item, n as u32)),
                    }
                }
            }
            into += some as u32;
        }
        let card = if put.is_empty() {
            let why = if full { "The chests near you that hold the same are full".into() } else { format!("No chest within {STASH_M:.0} m holds what your pack does") };
            Notice::new(Tone::Info, "stash", "Nothing put away", why)
        } else {
            Notice::new(Tone::Good, "stash", format!("Put into {into} chest{}", if into == 1 { "" } else { "s" }), put_line(&put))
        };
        self.clients[i].tell(card);
    }
}

/// Things on a card's line: as many kinds as it has room for, the most first, then how many kinds more.
fn put_line(put: &[(u16, u32)]) -> String {
    let mut v = put.to_vec();
    v.sort_by_key(|p| std::cmp::Reverse(p.1));
    let all: Vec<String> = v.iter().map(|(i, n)| format!("{n} {}", ITEMS.name(*i))).collect();
    (1..=all.len()).rev().map(|k| match all.len() - k {
        0 => all.join(", "),
        more => format!("{} and {more} more", all[..k].join(", ")),
    }).find(|s| s.chars().count() <= TODO).unwrap_or_else(|| all[0].chars().take(TODO).collect())
}
