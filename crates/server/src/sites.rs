//! Server: the ground a ship comes down on when its pilot picked the place on the map (ADR 0641, `ToServer::Land`, the developer, 2026-12-23).
//! `ships::bound_at` flies it there (`Ship::aim`); here that place is moved to the nearest even ground (`engine::site`), and its pilot
//! is told where it is and what the way there takes.
use super::*;
use engine::landing::Spot;
use engine::site::{self, Search, Told, NEW};

/// The work a tick does looking for even ground, for all ships: by count, so a recorded server finds it on the same tick.
const WORK: usize = 100 * NEW;
/// The share of a hop in which it has not begun to turn to where it ends (`Crossing::round`).
const STILL_UP: f64 = 0.2;
/// Under this height a ship no longer goes over to a place that is not even either, m.
const LATE: f64 = 600.0;
/// The ticks between two answers of what the way to a place takes.
const ASK: u64 = 4;

/// The look for even ground by the place a ship flies to: that place, and the look until it is done.
/// Not saved: a ship of a save looks again, from the even ground it had, and finds that.
pub(super) struct Site {
    aim: (u16, DVec3),
    search: Option<Search>,
}

/// How far beside a probe a ship is sent, m.
const OFF_PROBE: f64 = 24.0;

/// Where each pilot last set off from on each body, as the way there from its middle in its own frame.
pub(super) type Left = BTreeMap<(String, u16), DVec3>;

impl Server {
    /// The ship flown by player `name` at `p` sets off: a later trip back to this body on which nobody picks a place ends here.
    pub(super) fn sets_off(&mut self, name: String, p: DVec3) {
        let here = self.world.near(p);
        if let Some(d) = (p - self.world.bodies[here].centre).try_normalize().filter(|_| !self.world.bodies[here].gas) {
            self.left.insert((name, here as u16), d);
        }
    }

    /// The place on body `to` that client i means by naming the body alone, and what that place is: where it last set off from there (its base), else
    /// beside the probe, where the supply pods come down.
    pub(super) fn known_place(&self, i: usize, to: u16) -> Option<(DVec3, &'static str)> {
        let back = self.left.get(&(self.clients[i].player.name.clone(), to)).map(|d| (*d, "Lands where you left from."));
        // (a hull's room off it, so that where nothing round is even the ship does not come down on the probe itself)
        let probe = || {
            let b = self.beacon(to)?;
            let d = self.world.block_centre(b) - self.world.bodies[to as usize].centre;
            Some(((d + d.normalize().any_orthonormal_vector() * OFF_PROBE).normalize(), "Lands beside the probe."))
        };
        back.or_else(probe)
    }

    pub(super) fn left_file(&self) -> Vec<(String, u16, DVec3)> {
        self.left.iter().map(|((n, b), d)| (n.clone(), *b, *d)).collect()
    }

    pub(super) fn load_left(&mut self, f: &[(String, u16, DVec3)]) {
        // (kept to the bit; a damaged save's place is none)
        self.left = f.iter().filter(|x| (x.1 as usize) < self.world.bodies.len() && x.2.is_normalized()).map(|(n, b, d)| ((n.clone(), *b), *d)).collect();
    }

    /// Client i, at a ship's helm, picked a place to land: at `dir` from the middle of body `to`. Flies there with `go`; else its pilot is told what it takes.
    pub(super) fn land_at(&mut self, i: usize, to: u16, dir: [f64; 3], go: bool) {
        let raw = DVec3::from_array(dir);
        if !raw.is_finite() || !(0.5..2.0).contains(&raw.length()) || self.world.bodies.get(to as usize).is_none_or(|b| b.gas) {
            return;
        }
        if let Some(k) = self.bound_ahead(i, to) {
            return if go { self.aim_ahead(i, k, raw.normalize()) } else { self.scans(i, to, dir) };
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
        let n = self.ships.iter().filter(|s| s.aim.is_some() && s.goes.is_none()).count();
        for k in 0..self.ships.len() {
            let s = &self.ships[k];
            // (on a cargo run it goes back to its pad, whatever is even beside it)
            let (Some(aim), Some(b)) = (s.aim.filter(|_| s.goes.is_none()), self.world.rigid.get(s.body)) else { continue };
            let new = || Site { aim, search: Some(Search::new(aim.0 as usize, aim.1, site::reach(b.dims))) };
            let a = self.sites.entry(s.body).or_insert_with(new);
            if a.aim != aim {
                *a = new();
            }
            let Some(look) = a.search.as_mut().filter(|_| self.world.loaded(aim.0 as usize)) else { continue };
            let Some((d, what)) = look.step(&self.world, WORK / n) else { continue };
            a.search = None;
            // (looked for again after a load, round the least uneven place there was a less uneven one may lie: not gone over to with the ground near)
            if what != Spot::Even && s.cross.is_none() && self.world.altitude(b.pos) < LATE {
                continue;
            }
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
        for i in 0..self.clients.len() {
            // (a copilot sees where it goes too)
            let aim = self.at_controls(self.clients[i].player.id).and_then(|k| self.ships[k].aim);
            let c = &mut self.clients[i];
            if c.site_told != aim {
                c.site_told = aim;
                c.link.send(ToClient::Site(Told::Aim(aim.map(|(b, d)| (b, d.to_array())))));
            }
        }
    }
}
