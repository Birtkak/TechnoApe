//! Server: a landing got ready on the way there ([draft], the developer, 2026-12-26: "nothing to do during spaceflights"). From the helm of any ship
//! between two worlds its pilot points at the ground of the one ahead on the map: that is scanned (`[scan]` in data/voyage.toml: its ores go on the
//! map), can be made the landing place, also when another was picked before, and there a blueprint can be laid out.
use super::*;
use engine::notice::{Notice, Tone};
use engine::ship::Goal;
use engine::site::Told;
use engine::voyage::VOYAGE;

/// The places scanned that are kept for each pilot, the newest.
const KEPT: usize = 64;
/// A scan its pilot's map has not asked about for so long is let go, s (it asks once a second).
const LEFT_S: f64 = 3.0;

/// A place being scanned: on body `to`, at `dir` from its middle as the client named it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Scan {
    to: u16,
    dir: [f64; 3],
    held: f64,
    asked: f64,
}

impl Server {
    /// The ship client i flies, when it is between two worlds and body `to` is the one ahead.
    pub(super) fn bound_ahead(&self, i: usize, to: u16) -> Option<usize> {
        let id = self.clients[i].player.id;
        self.ships.iter().position(|s| s.pilot == Some(id) && s.cross.is_some_and(|c| c.from != c.to && c.to == to))
    }

    /// Ship k, on its way, is to land at `dir` from the middle of the world ahead. Early on it comes in over that place; later it goes round to it
    /// once it is there, as any ship does that lands elsewhere than under it.
    pub(super) fn aim_ahead(&mut self, i: usize, k: usize, dir: DVec3) {
        let Some(c) = self.ships[k].cross else { return };
        if self.ships[k].craft.orbit || self.ships[k].to.is_some_and(|t| Goal::of(t).docks()) {
            let line = if self.ships[k].craft.orbit { "Land with the small ship on it" } else { "Pick a landing spot after that" };
            return self.clients[i].tell(Notice::new(Tone::Care, "ship", if self.ships[k].craft.orbit { "This ship is too big to land" } else { "The ship docks first" }, line));
        }
        let s = &mut self.ships[k];
        (s.aim, s.to, s.mark) = (Some((c.to, dir)), Some(c.to), None);
        if let Some(e) = self.ships[k].ends.filter(|e| e.came != DVec3::ZERO && engine::transfer::leaving(c.gone, c.all)) {
            let new = self.arrival(&self.ships[k], c.from as usize, c.to as usize, self.world.time + c.all - c.gone);
            self.ships[k].ends = Some(engine::transfer::Ends { go: e.go, ..new });
        }
    }

    /// Client i's map shows the place `dir` on body `to` ahead: its scan begins, or goes on.
    pub(super) fn scans(&mut self, i: usize, to: u16, dir: [f64; 3]) {
        let now = self.tick as f64 * self.dt;
        let c = &mut self.clients[i];
        match &mut c.scan {
            Some(s) if (s.to, s.dir) == (to, dir) => s.asked = now,
            s => *s = Some(Scan { to, dir, held: 0.0, asked: now }),
        }
    }

    /// A tick of all scans.
    pub(super) fn scan_ahead(&mut self) {
        let now = self.tick as f64 * self.dt;
        for i in 0..self.clients.len() {
            let Some(s) = self.clients[i].scan else { continue };
            if now - s.asked > LEFT_S || self.bound_ahead(i, s.to).is_none() {
                self.clients[i].scan = None;
                continue;
            }
            // (its ground is still being made: the scan waits)
            if !self.world.loaded(s.to as usize) || s.held >= VOYAGE.scan.scan_s {
                continue;
            }
            let held = s.held + self.dt;
            self.clients[i].scan = Some(Scan { held, ..s });
            if held < VOYAGE.scan.scan_s {
                continue;
            }
            let d = DVec3::from_array(s.dir).normalize();
            let b = &self.world.bodies[s.to as usize];
            let near = (VOYAGE.scan.reach(b.radius) / b.radius).min(std::f64::consts::PI).cos();
            let big = |kind: u16| engine::ore::MINERALS.kinds[kind as usize].blocks as f64 >= VOYAGE.scan.blocks;
            let ores: Vec<u32> = b.ores.iter().enumerate().filter(|(_, o)| big(o.kind) && o.middle(b).normalize().dot(d) > near).map(|(k, _)| k as u32).collect();
            for k in ores {
                self.tell_ore(s.to, k, "ship's scan");
            }
            let c = &mut self.clients[i];
            c.scanned.push((s.to, d));
            if c.scanned.len() > KEPT {
                c.scanned.remove(0);
            }
            c.link.send(ToClient::Site(Told::Scanned(s.dir)));
        }
    }

    /// Whether client i may lay out a blueprint held over cell `b` though it is not there yet: it flies a ship in flight on its way to that world, or
    /// round it, and has scanned that place.
    pub(super) fn may_lay(&self, i: usize, b: Block) -> bool {
        let c = &self.clients[i];
        let flies = |s: &crate::ships::Ship| s.pilot == Some(c.player.id) && !s.launch.stands() && s.cross.map_or_else(|| self.world.near(c.phys.pos) as u16, |x| x.to) == b.body;
        if c.avatar.is_some() || !self.exists(b) || !self.world.loaded(b.body as usize) || !self.ships.iter().any(flies) {
            return false;
        }
        let body = &self.world.bodies[b.body as usize];
        let d = (self.world.block_centre(b) - body.centre).normalize();
        c.scanned.iter().any(|s| s.0 == b.body && s.1.angle_between(d) * body.radius <= VOYAGE.scan.reach(body.radius))
    }
}
