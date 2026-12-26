//! Server: factories worked from a ship on its way ([draft]; the developer, 2026-12-26: "we still don't really have anything to do during
//! spaceflights"). Between two worlds a ship's own radio reaches every base: whoever is aboard, the pilot in the seat too, works through a
//! player drone (`avatars`) or looks through a camera drone (`drones`) with no console and no relay satellite. The ship flies itself
//! meanwhile. They are told a minute before the world ahead, and are back aboard when it is near or when something new breaks.
use super::*;
use crate::drones::WORKS;
use engine::drone::LEAST_S;
use engine::notice::{Notice, Tone};

/// How long before the end of the crossing they are told of it, and how long before it they are back aboard, seconds (taste defaults).
pub(super) const WARN_S: f64 = 60.0;
pub(super) const BACK_S: f64 = 20.0;
/// How long after they were called back the place button asks for no drone, ticks: a click meant for the block they were at.
const CLICKS: u64 = 2 * TICK_HZ as u64;

/// Someone aboard a ship on its way who is at a drone: the holes and faults there were in it, whether they were told the end is near,
/// and until which tick, called back, no click takes them there again.
#[derive(Clone, Copy)]
pub(super) struct Remote {
    hurts: usize,
    told: bool,
    shut: u64,
}

impl Server {
    /// The ship on its way between two worlds that the body of client i is in, and the seconds until it is there.
    pub(super) fn on_trip(&self, i: usize) -> Option<(usize, f64)> {
        // (riders are known by name: who has none may be any of them)
        let name = Some(&self.clients[i].player.name).filter(|n| !n.is_empty())?;
        let k = self.ships.iter().position(|s| s.riders.contains_key(name))?;
        let c = self.crossing(&self.ships[k])?;
        let host = self.ships[k].aboard.and_then(|a| self.ships.iter().find(|h| h.body == a.host)).unwrap_or(&self.ships[k]);
        Some((k, (c.all - c.gone) / (host.hurts.slow() * host.trip.pace).max(1e-6)))
    }

    /// Whether the radio of the ship client i is in reaches the bases: on its way, with time enough left.
    pub(super) fn ship_radio(&self, i: usize) -> bool {
        self.on_trip(i).is_some_and(|t| t.1 > LEAST_S)
    }

    /// Whether client i sits at the helm of ship k.
    pub(super) fn steers(&self, i: usize, k: usize) -> bool {
        self.ships[k].pilot == Some(self.clients[i].player.id)
    }

    /// Client i, aboard a ship on its way, asks for a drone, whichever fits (`drone::Order::Call`): the one it had last, else a player drone before a
    /// camera drone, of the world it left before another's.
    pub(super) fn call_drone(&mut self, i: usize) {
        let Some((k, left)) = self.on_trip(i) else { return };
        if self.clients[i].remote.is_some_and(|r| r.shut > self.tick) {
            return;
        }
        if left <= LEAST_S {
            return self.clients[i].tell(Notice::new(Tone::Info, "drone", "Too late for the factories", "Stay aboard: you are nearly there"));
        }
        let me = self.clients[i].player.id;
        let from = self.crossing(&self.ships[k]).map_or(0, |c| c.from);
        let last = self.drones.mine.get(&me).copied();
        let free = |p: Option<u32>| p.is_none_or(|p| p == me);
        let pads: Vec<PileKey> = self.avatars.iter().filter(|a| free(*a.1)).map(|a| *a.0).collect();
        let player: Vec<_> = pads.into_iter().filter(|k| self.has_room(*k)).map(|k| (k, false)).collect();
        let camera = self.drones.docks.iter().filter(|d| free(d.1.pilot) && d.1.battery > 0.0).map(|d| (*d.0, true));
        let best = player.into_iter().chain(camera).min_by_key(|(k, camera)| (Some(*k) != last, *camera, k.0 != from, *k));
        if let Some((k, _)) = best {
            return self.look_through(i, Self::drone_id(&k));
        }
        let (what, todo) = if self.avatars.is_empty() && self.drones.docks.is_empty() {
            ("No drone at your bases", "Place a drone dock at one before you fly")
        } else {
            ("No drone is free", "In use, empty, built over or no robots there")
        };
        self.clients[i].tell(Notice::new(Tone::Care, "drone", what, todo));
    }

    /// Those at a drone while their ship is on its way, once a tick: told that the world ahead is near, and brought back in time, or when
    /// something breaks that no robot aboard sees to.
    pub(super) fn call_back(&mut self) {
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let trip = if c.avatar.is_some() || c.drone.is_some() { self.on_trip(i) } else { None };
            let Some((k, left)) = trip else {
                self.clients[i].remote = self.clients[i].remote.filter(|r| r.shut > self.tick);
                continue;
            };
            let s = &self.ships[k];
            let hurts = s.hurts.holes.len() + s.hurts.faults.len();
            // (what was broken already as they went is theirs to leave)
            let was = c.remote.filter(|r| r.shut == 0).unwrap_or(Remote { hurts, told: false, shut: 0 });
            let next = self.world.rows[self.crossing(s).map_or(0, |c| c.to) as usize].name.clone();
            let why = if hurts > was.hurts && self.wakes(k).is_some() {
                Some((Tone::Bad, "The ship needs you".to_string(), "Something broke aboard: mend it"))
            } else if left < BACK_S && self.wanted_back(i, k) {
                Some((Tone::Info, format!("{next} is right ahead"), "You are back aboard"))
            } else {
                None
            };
            if let Some((tone, what, todo)) = why {
                self.clients[i].remote = Some(Remote { hurts, told: true, shut: self.tick + CLICKS });
                self.drop_drone(i, None);
                self.drop_avatar(i, None);
                self.clients[i].tell(Notice::new(tone, "drone", what, todo));
                continue;
            }
            let near = left < WARN_S;
            if near && !was.told && self.wanted_back(i, k) {
                self.clients[i].tell(Notice::new(Tone::Info, "drone", format!("{next} in a minute"), "Finish up: you go back aboard by yourself"));
            }
            self.clients[i].remote = Some(Remote { hurts: hurts.min(was.hurts), told: was.told || near, shut: 0 });
        }
    }

    /// Whether client i, at a drone, must be back in ship k as it arrives: its pilot, and who has no other radio than the ship's.
    fn wanted_back(&self, i: usize, k: usize) -> bool {
        let c = &self.clients[i];
        let lit = |b: Option<Block>| b.is_some_and(|b| self.elec.share(key(b)) >= WORKS);
        if let Some(a) = &c.avatar {
            return a.helm.is_some() || !lit(a.console) && !self.relayed(a.pad.body);
        }
        self.steers(i, k) || c.drone.is_some_and(|f| !lit(f.console) && !self.relayed(f.dock.body))
    }

    /// Client i back at the helm of the ship whose body is `id`, which it left to work through a player drone; false when it is no longer there or
    /// another sits in it.
    pub(super) fn helm_again(&mut self, i: usize, id: u32) -> bool {
        let name = &self.clients[i].player.name;
        let Some(k) = self.ships.iter().position(|s| s.body == id && s.pilot.is_none() && s.riders.contains_key(name)) else { return false };
        self.sit_helm(i, k);
        self.show_helm(k);
        true
    }

    /// Client i back in the copilot's seat at cell `at` of the ship whose body is `id`, left the same way; false when it is gone or taken.
    pub(super) fn mate_again(&mut self, i: usize, (id, at): (u32, glam::IVec3)) -> bool {
        let name = &self.clients[i].player.name;
        let there = self.world.rigid.get(id).is_some_and(|b| engine::ship::is_mate(b.cell(at))) && !self.clients.iter().any(|c| c.berth.is_some_and(|l| (l.body, l.at) == (id, at)));
        let Some(k) = self.ships.iter().position(|s| there && s.body == id && s.riders.contains_key(name)) else { return false };
        self.stay_seated(i, k, at);
        self.show_helm(k);
        true
    }
}
