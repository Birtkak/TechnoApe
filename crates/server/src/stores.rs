//! Server: what the chests hold (`engine::stores`), told to a player who asks from the inventory.
use super::*;
use engine::stores::{Found, Told, SPOTS};
use std::collections::BTreeMap;

/// The things in `slots` of a chest that is block `m`: not what a request chest asks for (its first slots), nor a sign's text or a switch's settings,
/// kept as slots too.
pub(super) fn things(m: u16, slots: &[Slot]) -> impl Iterator<Item = &Stack> {
    slots.iter().skip(engine::robots::asks(m)).flatten().filter(|s| !engine::signs::is_text(s))
}

impl Server {
    /// The chests in the world, the block each is and its slots: not the stores of yards and racks of rovers, whose cells are no places to walk
    /// to. (A world not loaded has no blocks to look at: what a request chest there asks for counts as in it.)
    fn chests_in_world(&self) -> impl Iterator<Item = (Block, u16, &[Slot])> {
        self.chests.iter().map(|(k, v)| (unkey(*k), v)).filter_map(|(b, v)| {
            let other = engine::rover::of_rack(b).is_some() || self.is_store(b) || self.world.loaded(b.body as usize) && !self.chest_at(b);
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
                for (b, n) in self.chests_in_world().map(|(b, m, v)| (b, count(m, v))).filter(|s| s.1 > 0) {
                    if b.body == here { spots.push((b, n)) } else { *away.entry(b.body).or_default() += n }
                }
                let far = |b: &Block| (self.world.block_centre(*b) - self.world.bodies[here as usize].centre).distance_squared(me);
                spots.sort_by(|a, b| far(&a.0).total_cmp(&far(&b.0)));
                let (chests, n) = (spots.len() as u32, spots.iter().map(|s| s.1).sum());
                spots.truncate(SPOTS);
                let aboard = self.ships.iter().flat_map(|s| s.chests.iter().map(|c| (self.world.rigid.get(s.body).map_or(engine::blocks::AIR, |b| b.cell(c.0)), &c.1))).map(|(m, v)| count(m, v)).sum();
                Told::Found(Found { item, spots, chests, n, away: away.into_iter().collect(), aboard })
            }
            Some(_) => return,
        };
        self.clients[i].link.send(ToClient::Stores(told));
    }
}
