//! Server: a ship brought down on the place its pilot picked on the map ([draft], `ToServer::Land`, the developer, 2026-12-23). The autopilot flies as it
//! does (`ships`): here is where it is to come down (`engine::site`: the nearest even ground), and the hop from where it is over that world to there.
use super::*;
use engine::rigid::Rigid;
use engine::ship::{self, Crossing, Dock, Goal};
use engine::site::{self, Search};
use std::time::Duration;

/// The time a tick spends on looking for even ground, for all ships.
const BUDGET: Duration = Duration::from_micros(500);
/// Nearer to its place than this a ship comes straight down, m.
const THERE: f64 = 6.0;
/// The lowest a ship goes from place to place, m over the datum: over the peaks and the monolith.
const LOWEST: f64 = 1200.0;
/// The seconds a hop takes at the least and at the most, and the metres a second that it goes on between them.
const HOP_S: (f64, f64) = (20.0, 100.0);
const HOP_V: f64 = 60.0;

/// Where a ship is to come down.
/// shortcut: not saved, a ship under way as the world is saved comes down under it.
pub(super) struct Site {
    to: u16,
    search: Search,
    /// What the hop under way burns, m/s, and how often it has set out for the place: no more than twice.
    burn: f64,
    hops: u8,
}

/// What a hop through `angle` round a body of pull `g` and radius `r` takes, m/s: thrown as it takes the least, and braked again unless there is
/// `air` to do it.
fn hop(g: f64, r: f64, angle: f64, air: bool) -> f64 {
    let s = (angle / 2.0).sin();
    (2.0 * g * r * s / (1.0 + s)).sqrt() * if air { 1.0 } else { 2.0 }
}

impl Server {
    /// Client i, at a ship's helm, picked where on body `to` it is to land: at `dir` from its middle.
    pub(super) fn land_at(&mut self, i: usize, to: u16, dir: [f64; 3]) {
        let (t, dir) = (to as usize, DVec3::from_array(dir));
        if !dir.is_finite() || !(0.5..2.0).contains(&dir.length()) || t >= self.world.bodies.len() || self.world.bodies[t].gas {
            return;
        }
        let id = self.clients[i].player.id;
        let Some(k) = self.ships.iter().position(|s| s.pilot == Some(id)) else { return };
        let s = &self.ships[k];
        let Some(b) = self.world.rigid.get(s.body) else { return };
        // (one that never lands, and an airship, are told so)
        if s.craft.orbit || self.bags.contains_key(&s.body) {
            return self.bound(i, Some(to));
        }
        let (body, wide) = (s.body, site::reach(b.dims));
        let site = Site { to, search: Search::new(t, dir, wide), burn: 0.0, hops: 0 };
        let on_it = |s: &ships::Ship| s.landing || s.to.map(Goal::of).and_then(Goal::body) == Some(to);
        let line = match s.cross {
            // (under way there: only where it comes down changes, until it goes down)
            Some(c) if c.to == to && c.from != to && on_it(s) => "Landing spot changed.".to_string(),
            None if self.world.nearest(b.pos) == t && s.dock == Dock::Away => {
                let need = self.cost(&s.craft, s.craft.dry + s.flight.fuel, b.pos, t) + self.hop_cost(b, t, dir) * 1.3;
                if !self.clients[i].creative && ship::reach(&s.craft, s.flight.fuel) < need {
                    "Too little fuel to go there.".into()
                } else if self.clients[i].busy(self.tick, 2) {
                    return;
                } else {
                    (self.ships[k].to, self.ships[k].landing) = (Some(to), false);
                    "On the way to your landing spot.".into()
                }
            }
            _ => {
                self.bound(i, Some(to));
                String::new()
            }
        };
        if self.ships.get(k).is_some_and(|s| s.body == body && on_it(s)) {
            self.sites.insert(body, site);
        }
        if !line.is_empty() {
            self.clients[i].link.send(ToClient::Chat(line));
        }
    }

    /// Client i picks another way for its ship: no place it is to come down on any more. (A click too soon after the last is not heard: `bound`.)
    pub(super) fn forget_site(&mut self, i: usize) {
        let id = self.clients[i].player.id;
        if let Some(s) = self.ships.iter().find(|s| s.pilot == Some(id) && s.cross.is_none() && self.tick >= self.clients[i].busy_to) {
            self.sites.remove(&s.body);
        }
    }

    /// What it takes the ship of body `b` to go over body `t` from where it is to over `dir`, m/s.
    fn hop_cost(&self, b: &Rigid, t: usize, dir: DVec3) -> f64 {
        let angle = (b.pos - self.world.bodies[t].centre).angle_between(dir);
        hop(self.world.surface_g(t), self.world.bodies[t].radius, angle, self.world.bodies[t].air)
    }

    /// Every ship with a place to come down on a tick further towards it, before it flies (`ships`).
    pub(super) fn sites(&mut self) {
        if self.sites.is_empty() {
            return;
        }
        let budget = BUDGET / self.sites.len() as u32;
        let mut sites = std::mem::take(&mut self.sites);
        sites.retain(|body, a| self.to_site(*body, a, budget));
        self.sites = sites;
    }

    /// Ship `body` towards `a`; false once it needs it no more: it is down, or goes elsewhere.
    fn to_site(&mut self, body: u32, a: &mut Site, budget: Duration) -> bool {
        let t = a.to as usize;
        let Some(k) = self.ships.iter().position(|s| s.body == body) else { return false };
        let Some(b) = self.world.rigid.get(body) else { return false };
        let s = &self.ships[k];
        let goal = s.to.map(Goal::of);
        if !(s.landing || s.cross.is_some() && s.to.is_none() || goal.and_then(Goal::body) == Some(a.to)) {
            return false;
        }
        let found = if self.world.loaded(t) { a.search.step(&self.world, budget).map(|f| f.0) } else { None };
        let (g, centre) = (self.world.surface_g(t), self.world.bodies[t].centre);
        if let Some(c) = s.cross {
            // (down from the station, or on its hop: to its place from the start)
            if c.from == a.to && c.to == a.to && !goal.is_some_and(Goal::docks) {
                if let Some(d) = found.filter(|_| c.gone <= self.dt * 1.5 && a.hops == 0) {
                    self.ships[k].spot = Some(centre + d * (self.world.bodies[t].radius + ship::CLEAR));
                }
                let (now, s) = ((c.gone + self.dt).min(c.all), &mut self.ships[k]);
                let dv = a.burn * (c.burnt(now) - c.burnt(c.gone));
                let mass = s.craft.dry + s.flight.fuel;
                s.flight.fuel = (s.flight.fuel - mass * (1.0 - (-dv * s.craft.flow / s.craft.thrust).exp())).max(0.0);
            }
            return true;
        }
        // (up at the station it casts off first; on the ground its count comes first)
        if s.dock != Dock::Away || s.launch.stands() || s.launch.rising() || self.world.nearest(b.pos) != t {
            return s.dock != Dock::Away || !s.landing || self.world.nearest(b.pos) == t;
        }
        let Some(d) = found else { return true };
        let up = b.pos - centre;
        let angle = up.angle_between(d);
        let far = angle * self.world.bodies[t].radius;
        if s.landing && (far < THERE || a.hops >= 2) {
            return true;
        }
        let high = self.world.altitude(b.pos);
        if high < (far * 0.5).clamp(LOWEST, ship::CLEAR - 100.0) && !s.landing {
            return true;
        }
        let burn = hop(g, self.world.bodies[t].radius, angle, self.world.bodies[t].air);
        let need = burn + self.cost(&s.craft, s.craft.dry + s.flight.fuel, b.pos, t);
        if ship::reach(&s.craft, s.flight.fuel) < need && !self.free_fire(s) {
            let pilot = s.pilot;
            (self.ships[k].to, self.ships[k].landing) = (None, true);
            if let Some(c) = self.clients.iter().find(|c| Some(c.player.id) == pilot) {
                c.link.send(ToClient::Chat("Too little fuel for your spot: landing here.".into()));
            }
            return false;
        }
        let (over, off) = (high.clamp(LOWEST, ship::CLEAR), self.world.to_inertial(b.pos) - self.world.pose(t, self.world.time).centre);
        let spot = centre + d * (self.world.bodies[t].radius + over);
        (a.burn, a.hops) = (burn, a.hops + 1);
        let s = &mut self.ships[k];
        s.cross = Some(Crossing { from: a.to, to: a.to, off, gone: 0.0, all: (HOP_S.0 + far / HOP_V).min(HOP_S.1) });
        (s.spot, s.to, s.landing) = (Some(spot), None, true);
        true
    }
}
