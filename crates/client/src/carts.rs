//! The carts on the rails (ADR 0402) as this client sees them: each between the last two places the server told, its wheels turned by the way it went; who
//! rides one sees from it. What a cart does is `engine::rail`, on the server.

use crate::app::App;
use crate::menu::Menu;
use engine::net::ToServer;
use engine::rail::{self, Cart};
use engine::world::Block;
use glam::DVec3;
use std::time::Instant;

/// A wheel's way round, m (8 px across).
const ROUND: f64 = 0.25 * std::f64::consts::PI;
/// Told further off than this, m, or than two ticks at its speed, it is there at once.
const LEAP: f64 = 3.0;

pub(crate) struct Seen {
    pub cart: Cart,
    /// Where it was drawn and which way it faced when last told, where it is now, and when that was.
    from: (DVec3, DVec3),
    to: (DVec3, DVec3),
    at: Instant,
    /// The metres it had gone at `from`.
    went: f64,
}

impl Seen {
    fn share(&self, now: Instant) -> f64 {
        (now.saturating_duration_since(self.at).as_secs_f64() * engine::net::TICK_HZ).min(1.0)
    }

    /// How loud it rolls, 0 to 1. The server tells of a cart every tick it moves: one not told of for `QUIET` stands.
    pub(crate) fn rolls(&self, now: Instant) -> f32 {
        let told = now.saturating_duration_since(self.at).as_secs_f64() < QUIET;
        if told { (self.cart.v.abs() / LOUD).min(1.0) as f32 } else { 0.0 }
    }

    /// Where it is drawn, which way it faces, and how often its wheels went round.
    pub fn shown(&self, now: Instant) -> (DVec3, DVec3, f64) {
        let k = self.share(now);
        let by = (self.to.0 - self.from.0).dot(self.to.1) * k;
        (self.from.0.lerp(self.to.0, k), self.from.1.lerp(self.to.1, k).normalize_or(self.to.1), (self.went + by) / ROUND)
    }
}

/// The sound of a cart's wheels on the rails, how far off it is gone, m, and the pace it is loudest at, m/s.
pub(crate) const ROLL: &str = "cart.roll";
pub(crate) const HEARD: f32 = 45.0;
const LOUD: f64 = 8.0;
const QUIET: f64 = 0.4;

impl App {
    /// The carts rolling round `ear`, each as loud as it is quick.
    pub(crate) fn carts_heard(&self, ear: DVec3, now: Instant, hall: &mut crate::models::Hall) {
        for s in self.carts.values() {
            hall.add_at(ROLL, s.shown(now).0 - ear, HEARD, s.rolls(now));
        }
    }

    /// What the server told of the carts (`ToClient::Carts`); a wheel over a joint between two rails clacks.
    pub(crate) fn told_carts(&mut self, seen: Vec<Cart>, gone: Vec<u32>) {
        self.tell_carts(seen, gone, true);
    }

    /// `told_carts`; `fresh` when told now (a cart with no rail yet goes on as it was); late ones not retried.
    fn tell_carts(&mut self, seen: Vec<Cart>, gone: Vec<u32>, fresh: bool) {
        let now = Instant::now();
        for id in gone {
            self.carts.remove(&id);
            self.carts_late.retain(|c| c.id != id);
        }
        for cart in seen {
            let Some(to) = rail::place(&self.world, cart.at, cart.s) else {
                // (its rail is not in here yet: on the way it went, until it is; its rider with it)
                self.carts_late.retain(|c| c.id != cart.id);
                self.carts_late.push(cart);
                if let Some(s) = self.carts.get_mut(&cart.id).filter(|_| fresh) {
                    let (p, way, turns) = s.shown(now);
                    let step = s.to.0 - s.from.0;
                    let rider = cart.rider;
                    (s.from, s.to, s.at, s.went) = ((p, way), (s.to.0 + step, s.to.1), now, turns * ROUND);
                    s.cart.rider = rider;
                }
                continue;
            };
            self.carts_late.retain(|c| c.id != cart.id);
            let was = self.carts.get(&cart.id).map(|s| (s.shown(now), s.cart.at));
            let leap = LEAP.max(2.0 * cart.v.abs() / engine::net::TICK_HZ);
            let Some(((p, way, turns), b)) = was.filter(|w| w.0 .0.distance(to.0) < leap) else {
                self.carts.insert(cart.id, Seen { cart, from: to, to, at: now, went: 0.0 });
                continue;
            };
            // (a rail's own way may be against the last one's: the cart does not turn round)
            let to = (to.0, if to.1.dot(way) < 0.0 { -to.1 } else { to.1 });
            if b != cart.at && cart.v.abs() > 0.5 {
                let k = (cart.v.abs() / 8.0).min(1.0) as f32;
                self.audio.play("cart.clack", Some(to.0), 0.35 + 0.65 * k, 0.85 + 0.3 * k, false);
            }
            self.carts.insert(cart.id, Seen { cart, from: (p, way), to, at: now, went: turns * ROUND });
        }
    }

    /// The cart this player rides.
    pub(crate) fn rides(&self) -> Option<&Seen> {
        self.seat?;
        self.carts.values().find(|s| s.cart.rider == Some(self.globe.id))
    }

    /// Each frame: this player where its cart is drawn, its look turned as far as the cart turned.
    pub(crate) fn ride(&mut self) {
        if !self.carts_late.is_empty() {
            let late = std::mem::take(&mut self.carts_late);
            self.tell_carts(late, Vec::new(), false);
        }
        let Some((p, way, _)) = self.rides().map(|s| s.shown(Instant::now())) else {
            self.ride_way = None;
            return;
        };
        let up = engine::phys::up(&self.world, p);
        let way = way.reject_from(up).normalize_or_zero();
        if let Some(was) = self.ride_way.replace(way) {
            self.turn += was.cross(way).dot(up).atan2(was.dot(way));
        }
        let p = rail::seat(&self.world, p);
        (self.me.pos, self.prev, self.smooth, self.seat) = (p, p, DVec3::ZERO, Some((p, p)));
    }

    /// The cart looked at within reach, nothing but its own rail and no animal before it, not the one ridden.
    pub(crate) fn cart_aimed(&self, eye: DVec3, fwd: DVec3) -> Option<u32> {
        if self.dead.is_some() || self.spectator || self.hammer && self.creative {
            return None;
        }
        let now = Instant::now();
        let beast = self.aim_animal.and_then(|id| self.animal_at(id, now)).map_or(f64::MAX, |p| p.distance(eye));
        self.carts.values().filter(|s| s.cart.rider != Some(self.globe.id)).filter_map(|s| {
            let p = s.shown(now).0;
            let d = engine::herds::ray_hit(eye, fwd, p + engine::phys::up(&self.world, p) * 0.5, 0.5)?;
            let before = self.aim.filter(|(b, _)| rail::ends(self.world.block(*b)).is_none()).map_or(f64::MAX, |(b, _)| self.world.block_centre(b).distance(eye) - 0.5);
            (d < before.min(beast) && p.distance(self.me.pos) <= engine::items::BENCH_REACH).then_some((d, s.cart.id))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    }

    /// The name of the cart looked at.
    pub(crate) fn cart_name(&self) -> Option<&'static str> {
        self.aim_cart.and_then(|id| self.carts.get(&id)).map(|s| if s.cart.ore { "Ore cart" } else { "Minecart" })
    }

    /// The rail looked at with a cart in hand: where it goes.
    pub(crate) fn cart_goes(&self) -> Option<Block> {
        let (hit, _) = self.aim.filter(|_| self.dead.is_none() && !self.hammer)?;
        let item = self.inv.get(self.slot).copied().flatten()?.item;
        let cart = engine::items::ITEMS.get(item).is_some_and(|d| d.name == rail::RIDE || d.name == rail::ORE);
        (cart && rail::ends(self.world.block(hit)).is_some() && self.world.block_centre(hit).distance(self.me.pos) <= engine::items::BENCH_REACH).then_some(hit)
    }

    /// The cart in hand put on the rail at `b`.
    pub(crate) fn put_cart(&mut self, b: Block) {
        // (the slot in hand first, as a strike's)
        if self.hand_sent != Some(self.slot) {
            self.link.send(ToServer::Hand(self.slot as u8));
            self.hand_sent = Some(self.slot);
        }
        self.link.send(ToServer::Strike(b));
        self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Place);
        self.audio.play("cart.clack", Some(self.world.block_centre(b)), 1.0, 0.7, false);
    }

    /// The dig or the place button on cart `id`: taken up; ridden, or what it carries opened.
    pub(crate) fn use_cart(&mut self, id: u32, take: bool) {
        let Some(cart) = self.carts.get(&id).map(|s| s.cart) else { return };
        self.link.send(ToServer::Cart { id, take });
        if take {
            self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Strike);
        } else if cart.ore {
            self.doing = None;
            self.chest = Some((cart.at, vec![None; engine::items::CHEST_SLOTS]));
            self.lifted = None;
            self.set_menu(Some(Menu::Inventory));
        }
    }

    /// Whether an ore cart stands on the rail at `b`: its window is a chest's.
    pub(crate) fn ore_cart_at(&self, b: Block) -> bool {
        self.carts.values().any(|s| s.cart.ore && s.cart.at == b)
    }

    /// The carts to draw (`Models::carts`).
    pub(crate) fn carts_shown(&self) -> Vec<(usize, bool, DVec3, DVec3, f64)> {
        let now = Instant::now();
        self.carts.values().map(|s| (s, s.shown(now))).map(|(s, (p, way, turns))| (s.cart.at.body as usize, s.cart.ore, p, way, turns)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cart is as loud as it is quick, and falls silent when the server tells no more of it: it stands.
    #[test]
    fn a_cart_rolls_as_loud_as_it_is_quick() {
        let now = Instant::now();
        let at = engine::world::Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
        let seen = |v: f64| Seen { cart: Cart { id: 1, ore: false, at, s: 0.0, v, rider: None }, from: (DVec3::ZERO, DVec3::X), to: (DVec3::X, DVec3::X), at: now, went: 0.0 };
        let after = |s: f64| now + std::time::Duration::from_secs_f64(s);
        assert_eq!(seen(0.0).rolls(now), 0.0);
        assert_eq!(seen(-4.0).rolls(after(0.05)), 0.5, "backwards too");
        assert_eq!(seen(20.0).rolls(after(0.05)), 1.0);
        assert_eq!(seen(4.0).rolls(after(0.2)), 0.5, "a late word does not cut it off");
        assert_eq!(seen(4.0).rolls(after(1.0)), 0.0);
    }
}
