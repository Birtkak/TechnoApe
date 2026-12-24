//! Server: rails turned to meet each other, and the carts on them (ADR 0402; `engine::rail` steps them). An ore cart is a chest wherever it stands:
//! its slots are kept in `chests` under its cell and go with it, so chutes, conveyors and the chest's window all find it.
use super::*;
use engine::rail::{self, Cart};
use engine::recipes::mass;

/// A rider's push at the ground, and a walker's at a cart: m/s2, and the most m/s it gives.
const SHOVE: f64 = 3.0;
const WALK: f64 = 3.0;
/// An electric rail at full power pulls a cart to this, m/s; a station sends an ore cart on once nothing went in or out of it for this long, s ([draft]).
const ELECTRIC: f64 = 14.0;
const STILL: f64 = 5.0;

/// A cart in a station rail's middle ([draft]; not saved: a load starts the wait again).
#[derive(Default)]
pub(super) struct Stop {
    at: Option<Block>,
    /// What it held when that last changed, and since when nothing did, s.
    held: Vec<Slot>,
    still: f64,
    /// Let go: held no more until it is off this rail.
    go: bool,
}

impl Server {
    /// Whether the cell `b` holds a chest's slots: a chest, a silo, or a rail with an ore cart on it.
    pub(super) fn chest_at(&self, b: Block) -> bool {
        BLOCKS.get(self.world.block(b)).is_some_and(|d| d.window.as_deref() == Some("chest")) || crate::goods::is_silo(self.world.block(b)) || self.carts.iter().any(|c| c.ore && c.at == b) || self.is_store(b) || self.is_rack(b)
    }

    /// The rails of this tick's edits turned to meet the ones beside them, edits too.
    pub(super) fn rails(&mut self, changed: &mut Vec<(Block, u16)>) {
        let way = |w: &World, c: &Cart| rail::place(w, c.at, c.s).map(|p| p.1);
        let was: Vec<Option<DVec3>> = self.carts.iter().map(|c| way(&self.world, c)).collect();
        let turned = rail::settle(&mut self.world, changed);
        // (a cart on a rail that turned goes on the way it went, and is told again: its place is another)
        for (c, was) in self.carts.iter_mut().zip(was).filter(|(c, _)| turned.iter().any(|t| t.0 == c.at)) {
            if let (Some(was), Some(now)) = (was, way(&self.world, c)) {
                if was.dot(now) < 0.0 {
                    (c.s, c.v) = (1.0 - c.s, -c.v);
                }
            }
            self.carts_sent.iter_mut().filter(|o| o.id == c.id).for_each(|o| o.s = -1.0);
        }
        changed.extend(turned);
    }

    /// Client i puts the cart in hand on the rail at `at`; whether there was one in hand and a rail there.
    pub(super) fn put_cart(&mut self, i: usize, at: Block) -> bool {
        let c = &self.clients[i];
        let k = c.hand as usize;
        let Some(item) = c.slots.get(k).copied().flatten().map(|s| s.item) else { return false };
        let ore = match ITEMS.get(item).map(|d| d.name.as_str()) {
            Some(rail::RIDE) => false,
            Some(rail::ORE) => true,
            _ => return false,
        };
        if !self.exists(at) {
            return false;
        }
        let Some((p, _)) = rail::place(&self.world, at, 0.5) else { return false };
        let near = c.phys.pos.distance(p) <= items::BENCH_REACH && c.vitals.dead.is_none();
        if !near || !rail::room(&self.world, &self.carts, at) {
            return true;
        }
        if !c.creative {
            let c = &mut self.clients[i];
            c.slots[k] = None;
            c.inv_dirty = true;
            self.cart_matter(item, -1);
        }
        self.cart_next += 1;
        self.carts.push(Cart { id: self.cart_next, ore, at, s: 0.5, v: 0.0, rider: None });
        self.clients[i].swing = self.clients[i].swing.wrapping_add(1);
        true
    }

    /// `n` carts came back as an item (or, negative, went on the rails): booked, so the items' ledger and the matter's hold.
    fn cart_matter(&mut self, item: u16, n: i64) {
        *self.item_made.entry(item).or_default() += n;
        *self.matter_out.entry("carts").or_default() -= mass(item) * n as f64;
    }

    /// Cart k off the rails, as its item where it was, with what it held (at once: another may roll into its cell this tick).
    fn lift(&mut self, k: usize) {
        let c = self.carts.remove(k);
        let item = ITEMS.named(if c.ore { rail::ORE } else { rail::RIDE }).expect("the carts are items");
        self.cart_matter(item, 1);
        let held = if c.ore { self.chests.remove(&key(c.at)) } else { None };
        self.lay(c.at, std::iter::once(Stack::new(item, 1)).chain(held.into_iter().flatten().flatten()).collect(), (0, 0));
    }

    /// Client i uses cart `id` (`ToServer::Cart`): takes it up, or rides it, or opens what it carries.
    pub(super) fn use_cart(&mut self, i: usize, id: u32, take: bool) {
        let Some(k) = self.carts.iter().position(|c| c.id == id) else { return };
        let cart = self.carts[k];
        let Some((p, _)) = rail::place(&self.world, cart.at, cart.s) else { return };
        let c = &mut self.clients[i];
        if c.vitals.dead.is_some() || c.phys.pos.distance(p) > items::BENCH_REACH {
            return;
        }
        if take {
            if cart.rider.is_none() {
                c.swing = c.swing.wrapping_add(1);
                self.lift(k);
            }
        } else if cart.ore {
            (c.chest, c.sent_chest) = (Some(cart.at), None);
        } else if cart.rider.is_none() && c.seat.is_none() {
            let seat = rail::seat(&self.world, p);
            c.seat = Some((seat, p));
            c.rides = true;
            (c.phys.pos, c.phys.vel) = (seat, DVec3::ZERO);
            c.player.pos = seat.to_array();
            let id = c.player.id;
            self.carts.iter_mut().filter(|o| o.rider == Some(id)).for_each(|o| o.rider = None);
            self.carts[k].rider = Some(id);
        }
    }

    /// The carts standing in a station a tick on ([draft]): an ore cart is let go when nothing went in or out for `STILL`, a minecart when its rider
    /// pushes off.
    fn stops(&mut self, carts: &[Cart]) {
        self.stops.retain(|id, s| carts.iter().any(|c| c.id == *id && Some(c.at) == s.at));
        for c in carts.iter().filter(|c| c.s == 0.5 && c.v == 0.0 && rail::station(self.world.block(c.at))) {
            let s = self.stops.entry(c.id).or_insert_with(|| Stop { at: Some(c.at), ..Stop::default() });
            if c.ore {
                let holds = self.chests.get(&key(c.at)).map_or(&[][..], |v| v);
                if holds != &s.held[..] {
                    (s.held, s.still) = (holds.to_vec(), 0.0);
                }
                s.still += self.dt;
                s.go |= s.still >= STILL;
            } else {
                s.go |= c.rider.is_some_and(|r| self.clients.iter().any(|p| p.player.id == r && p.last.mv[0] > 0.0));
            }
        }
    }

    /// Every cart a tick on, its slots and its rider with it; one whose rail is gone lies there as its item. Then what changed told to everyone.
    pub(super) fn carts(&mut self) {
        while let Some(k) = self.carts.iter().position(|c| self.world.loaded(c.at.body as usize) && rail::ends(self.world.block(c.at)).is_none()) {
            self.lift(k);
        }
        let mut carts = std::mem::take(&mut self.carts);
        let was: Vec<Block> = carts.iter().map(|c| c.at).collect();
        for cart in &mut carts {
            let rider = cart.rider.and_then(|r| self.clients.iter().find(|c| c.player.id == r && c.rides && c.seat.is_some() && !c.spectator && c.vitals.dead.is_none()));
            cart.rider = rider.map(|c| c.player.id);
            let Some((p, way)) = rail::place(&self.world, cart.at, cart.s) else { continue };
            let by = SHOVE * self.dt;
            if let Some(c) = rider {
                // forward pushes off the way it looks, back brakes
                let to = WALK * c.phys.fwd.dot(way).signum();
                if c.last.mv[0] > 0.0 && cart.v * to.signum() < WALK {
                    cart.v = rail::towards(cart.v, to, by);
                } else if c.last.mv[0] < 0.0 {
                    cart.v = rail::towards(cart.v, 0.0, 2.0 * by);
                }
            }
            // who walks against it pushes it on
            for c in self.clients.iter().filter(|c| c.seat.is_none() && !c.spectator && c.vitals.dead.is_none() && c.last.fly == 0.0) {
                let (to, v) = (p - c.phys.pos, c.phys.vel.dot(way).clamp(-WALK, WALK));
                if to.length() < 1.0 && to.dot(way) * v > 0.0 && v.abs() > 0.5 && cart.v * v.signum() < v.abs() {
                    cart.v = rail::towards(cart.v, v, 4.0 * by);
                }
            }
        }
        self.stops(&carts);
        let pull = |b: Block, id: u32| {
            let share = self.elec.share(key(b)) as f64;
            let held = rail::station(self.world.block(b)) && (share == 0.0 || !self.stops.get(&id).is_some_and(|s| s.at == Some(b) && s.go));
            (!held).then_some(ELECTRIC * share)
        };
        rail::step(&self.world, &mut carts, self.dt, pull);
        // (all taken out before any is put back: one goes where another was)
        let moved: Vec<(usize, Option<Vec<Slot>>)> = (0..carts.len()).filter(|k| carts[*k].ore && carts[*k].at != was[*k]).map(|k| (k, self.chests.remove(&key(was[k])))).collect();
        for (k, slots) in moved {
            if let Some(s) = slots {
                self.chests.insert(key(carts[k].at), s);
            }
        }
        // (a balloon's rider rides too, [draft]: its basket holds it, `balloons`; and a crew capsule's, `station`; and an elevator cabin's; and one in a seat or bed of a ship in flight, `voyage`)
        let aloft: Vec<u32> = self.balloons.iter().filter_map(|b| b.rider).chain(self.space.riding.iter().map(|r| r.0)).chain(self.ships.iter().filter_map(|s| s.pilot)).chain(self.cabin_riders()).chain(self.rover_riders()).chain(self.clients.iter().filter(|c| c.berth.is_some()).map(|c| c.player.id)).collect();
        for c in self.clients.iter_mut().filter(|c| c.rides && !aloft.contains(&c.player.id)) {
            let at = carts.iter().find(|k| k.rider == Some(c.player.id)).and_then(|k| rail::place(&self.world, k.at, k.s));
            let Some((p, _)) = at else {
                (c.rides, c.seat) = (false, None);
                continue;
            };
            let seat = rail::seat(&self.world, p);
            c.seat = Some((seat, p));
            c.phys.pos = seat;
            c.player.pos = seat.to_array();
        }
        self.carts = carts;
        if self.carts != self.carts_sent {
            let gone: Vec<u32> = self.carts_sent.iter().map(|c| c.id).filter(|id| self.carts.iter().all(|c| c.id != *id)).collect();
            let seen: Vec<Cart> = self.carts.iter().filter(|c| !self.carts_sent.contains(c)).copied().collect();
            // shortcut: every cart that moves to every client; by distance, when there are hundreds
            for c in &self.clients {
                c.link.send(ToClient::Carts { seen: seen.clone(), gone: gone.clone() });
            }
            self.carts_sent = self.carts.clone();
        }
    }
}
