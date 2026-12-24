//! Server: the ground a ship comes down on when its pilot picked the place on the map (ADR 0641, `ToServer::Land`, the developer, 2026-12-23).
//! `ships::bound_at` flies it there (`Ship::aim`); here that place is moved to the nearest even ground (`engine::site`), and its pilot
//! is told where it is and what the way there takes.
use super::*;
use engine::site::{self, Search, Told, NEW};

/// The work a tick does looking for even ground, for all ships: by count, so a recorded server finds it on the same tick.
const WORK: usize = 100 * NEW;
/// The share of a hop in which it has not begun to turn to where it ends (`Crossing::round`).
const STILL_UP: f64 = 0.2;
/// The ticks between two answers of what the way to a place takes.
const ASK: u64 = 4;

/// The look for even ground by the place a ship flies to: that place, and the look until it is done.
/// Not saved: a ship of a save looks again, from the even ground it had, and finds that.
pub(super) struct Site {
    aim: (u16, DVec3),
    search: Option<Search>,
}

impl Server {
    /// Client i, at a ship's helm, picked a place to land: at `dir` from the middle of body `to`. Flies there with `go`; else its pilot is told what it takes.
    pub(super) fn land_at(&mut self, i: usize, to: u16, dir: [f64; 3], go: bool) {
        let raw = DVec3::from_array(dir);
        if !raw.is_finite() || !(0.5..2.0).contains(&raw.length()) || self.world.bodies.get(to as usize).is_none_or(|b| b.gas) {
            return;
        }
        if go {
            return self.bound_at(i, to, raw);
        }
        // (not `Client::busy`, which would swallow the click that comes with it)
        if self.tick < self.clients[i].site_asked {
            return;
        }
        self.clients[i].site_asked = self.tick + ASK;
        if let Some(way) = self.way_at(i, to, raw.normalize()) {
            self.clients[i].link.send(ToClient::Site(Told::Way(dir, way)));
        }
    }

    /// A tick of it, before the ships fly.
    pub(super) fn sites(&mut self) {
        let ships = &self.ships;
        self.sites.retain(|body, _| ships.iter().any(|s| s.body == *body && s.aim.is_some()));
        let n = self.ships.iter().filter(|s| s.aim.is_some()).count();
        for k in 0..self.ships.len() {
            let s = &self.ships[k];
            let (Some(aim), Some(b)) = (s.aim, self.world.rigid.get(s.body)) else { continue };
            let new = || Site { aim, search: Some(Search::new(aim.0 as usize, aim.1, site::reach(b.dims))) };
            let a = self.sites.entry(s.body).or_insert_with(new);
            if a.aim != aim {
                *a = new();
            }
            let Some(look) = a.search.as_mut().filter(|_| self.world.loaded(aim.0 as usize)) else { continue };
            let Some((d, _)) = look.step(&self.world, WORK / n) else { continue };
            a.search = None;
            // (once its hop turns it goes where it was going)
            let hop = s.cross.filter(|c| c.from == aim.0 && c.to == aim.0);
            if hop.is_none_or(|c| c.gone < c.all * STILL_UP) {
                a.aim.1 = d;
                let s = &mut self.ships[k];
                s.aim = Some((aim.0, d));
                if hop.is_some() {
                    s.spot = None;
                }
            }
        }
        for c in &mut self.clients {
            let aim = self.ships.iter().find(|s| s.pilot == Some(c.player.id)).and_then(|s| s.aim);
            if c.site_told != aim {
                c.site_told = aim;
                c.link.send(ToClient::Site(Told::Aim(aim.map(|(b, d)| (b, d.to_array())))));
            }
        }
    }
}
