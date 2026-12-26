//! Server: the camera drones ([draft], `engine::drone`). Each drone dock keeps one drone. `Use` on a drone console with power hands
//! its user a free one, on whatever body: the pilot's client flies it and tells each place, checked here against its speed, its
//! range and the blocks in its way; what is near the drone is sent to the pilot as if they stood there (`Client::watching`), the water,
//! gas and snow round it run, and the pilot's body stays where it is. A body with a dock is loaded from the start (`lazy.rs`), so
//! the base there runs with nobody on it.
//! shortcut: where each drone hangs and its battery are not saved: after a load each waits full over its dock.
use engine::notice::{Notice, Tone};
use super::*;
use engine::drone::{self, Feed, Order, Told};

/// The share of its power a console needs to work, and a dock to charge.
pub(super) const WORKS: f32 = 0.2;
/// Ticks between two answers that put a drone back.
const PUT_BACK: u64 = 5;
/// How many ticks apart those near a drone are told where it is.
const TOLD_EVERY: u64 = 2;

/// A dock's drone: where it hangs (none: over its dock) and how it looks, its battery's seconds, the player who flies it.
pub(super) struct Craft {
    pub(super) at: Option<(DVec3, DVec3, f32)>,
    pub(super) battery: f64,
    pub(super) pilot: Option<u32>,
}

/// The docks and what is remembered of them.
#[derive(Default)]
pub(super) struct Drones {
    pub(super) docks: BTreeMap<PileKey, Craft>,
    /// The dock whose drone each console last flew.
    last: BTreeMap<PileKey, PileKey>,
    /// The dock or pad of the drone each client had last, by its id.
    pub(super) mine: BTreeMap<u32, PileKey>,
    /// The drones each client was last told are near it, by its id.
    told: BTreeMap<u32, Vec<drone::Seen>>,
}

/// A drone being flown, its pilot's side.
#[derive(Clone, Copy)]
pub(super) struct Flown {
    /// None: looked through from the map over a relay satellite, or by the radio of a ship on its way (`remote`).
    pub(super) console: Option<Block>,
    pub(super) dock: Block,
    pub(super) pos: DVec3,
    /// Metres it may still move now: grows by its top speed.
    allow: f64,
    /// The tick it was last put back.
    put: u64,
    /// The pilot's health as last seen: a loss gives the pilot their own eyes back.
    health: u8,
}

/// Whether block `m` is a console or a dock, which draw their power always.
pub(super) fn draws(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.window.as_deref() == Some("drone") || d.name == drone::DOCK)
}

pub(super) fn console(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.window.as_deref() == Some("drone"))
}

impl Server {
    /// This tick's edits: the docks put down and taken up.
    pub(super) fn note_drones(&mut self, changed: &[(Block, u16)]) {
        let dock = BLOCKS.id(drone::DOCK);
        for &(b, m) in changed {
            if m == dock {
                self.drones.docks.entry(key(b)).or_insert(Craft { at: None, battery: drone::BATTERY_S, pilot: None });
            } else {
                self.drones.docks.remove(&key(b));
            }
        }
    }

    /// Where the drone of dock `k` is and looks.
    pub(super) fn craft_at(&self, k: PileKey) -> (DVec3, DVec3, f32) {
        let dock = unkey(k);
        self.drones.docks.get(&k).and_then(|c| c.at).unwrap_or_else(|| {
            let p = drone::home(&self.world, dock);
            (p, phys::tangent(DVec3::Z, phys::up(&self.world, p), DVec3::X), -0.3)
        })
    }

    /// The place button on a drone console: its user flies the drone it flew last, else the first free one, another body's before
    /// this one's; or is told why not.
    pub(super) fn use_console(&mut self, i: usize, at: Block) {
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.spectator || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        let id = c.player.id;
        // (with no camera drone anywhere it calls a player drone)
        if self.drones.docks.is_empty() {
            let mut free = self.avatars.iter().filter(|a| a.1.is_none()).map(|a| *a.0);
            // (one its robots hold before one they do not: that one says what it lacks)
            let held = free.clone().filter(|k| self.pad_covered(*k)).collect::<Vec<_>>();
            if let Some(k) = held.iter().find(|k| k.0 != at.body).or(held.first()).copied().or_else(|| free.next()) {
                return self.go_through(i, k);
            }
        }
        let free: Vec<PileKey> = self.drones.docks.iter().filter(|(_, c)| c.pilot.is_none_or(|p| p == id)).map(|d| *d.0).collect();
        let why = if self.elec.share(key(at)) < WORKS {
            "The drone console has no power: it needs 150 W by wire"
        } else if self.drones.docks.is_empty() && !self.avatars.is_empty() {
            "Every player drone is in use"
        } else if self.drones.docks.is_empty() {
            "No drone yet: place a drone dock or a player drone at a base"
        } else if free.is_empty() {
            "Every camera drone is being flown"
        } else {
            let last = self.drones.last.get(&key(at)).filter(|k| free.contains(k)).copied();
            let to = last.or_else(|| free.iter().find(|k| k.0 != at.body).copied()).unwrap_or(free[0]);
            return self.link_drone(i, Some(at), to);
        };
        c.tell(Notice::told(Tone::Care, "drone", why));
    }

    /// The number dock `k` has on the map (`ship::Place::id`).
    pub(super) fn drone_id(k: &PileKey) -> u64 {
        // (one bit off what a ship's helm in the same cell would have)
        engine::world::fnv(engine::world::FNV0, &postcard::to_allocvec(k).unwrap()) >> 2 | 1 << 62
    }

    /// Client i looks from the map through the drone that is place `id` there: at a drone console with power, or from anywhere with a relay satellite over the
    /// drone's world; or is told why not.
    pub(super) fn look_through(&mut self, i: usize, id: u64) {
        if let Some(k) = self.avatars.keys().find(|k| Self::drone_id(k) == id).copied() {
            return self.go_through(i, k);
        }
        let (tick, c) = (self.tick, &mut self.clients[i]);
        if c.vitals.dead.is_some() || c.spectator || c.busy(tick, 2) {
            return;
        }
        let me = c.player.id;
        // (who works through a player drone: from where their body is, let go of only for another)
        let at = self.body_at(i);
        let Some((k, pilot)) = self.drones.docks.iter().find(|d| Self::drone_id(d.0) == id).map(|d| (*d.0, d.1.pilot)) else { return };
        let near = drone::consoles(&self.world, at);
        let lit = near.iter().find(|b| self.elec.share(key(**b)) >= WORKS).copied();
        let radio = self.ship_radio(i);
        let why = if pilot.is_some_and(|p| p != me) {
            "Somebody else looks through it"
        } else if !radio && self.ships.iter().any(|s| s.pilot == Some(me)) {
            "Leave the helm first"
        } else if self.rovers.list.iter().any(|r| r.seats[0] == Some(me)) {
            "Get out of the rover first"
        } else if self.drones.docks[&k].battery <= 0.0 {
            "Its battery is empty"
        } else if lit.is_some() || radio || self.relayed(k.0) {
            self.drop_avatar(i, None);
            return self.link_drone(i, lit, k);
        } else if near.is_empty() {
            "Stand by a drone console, or send up a relay satellite"
        } else {
            "The drone console has no power: it needs 150 W by wire"
        };
        self.clients[i].tell(Notice::told(Tone::Care, "drone", why));
    }

    /// Client i flies the drone of dock `k` from console `at`, or over a relay satellite.
    fn link_drone(&mut self, i: usize, at: Option<Block>, k: PileKey) {
        let id = self.clients[i].player.id;
        for c in self.drones.docks.values_mut().filter(|c| c.pilot == Some(id)) {
            c.pilot = None;
        }
        let (pos, fwd, pitch) = self.craft_at(k);
        let nth = |k: PileKey| self.drones.docks.keys().position(|d| *d == k).unwrap_or(0) as u16 + 1;
        let here = self.drones.docks.keys().filter(|d| d.0 == k.0).position(|d| *d == k).unwrap_or(0) + 1;
        let craft = &self.drones.docks[&k];
        let feed = Feed {
            console: at,
            dock: unkey(k),
            name: format!("{} {here}", self.world.bodies[k.0 as usize].name),
            nth: (nth(k), self.drones.docks.len() as u16),
            pos: pos.to_array(),
            fwd: fwd.as_vec3().to_array(),
            pitch,
            battery: (craft.battery / drone::BATTERY_S) as f32,
        };
        self.drones.docks.get_mut(&k).expect("a dock").pilot = Some(id);
        if let Some(at) = at {
            self.drones.last.insert(key(at), k);
        }
        self.drones.mine.insert(id, k);
        // (its pilot's hands are off the ship meanwhile: it flies itself, `remote`)
        if self.ships.iter().any(|s| s.pilot == Some(id)) {
            self.clients[i].link.send(ToClient::Helm(None));
        }
        let c = &mut self.clients[i];
        c.drone = Some(Flown { console: at, dock: unkey(k), pos, allow: 0.0, put: 0, health: c.vitals.health });
        c.link.send(ToClient::Drone(Told::Link(feed)));
    }

    /// Client i's own eyes back, told why when it was not the pilot who left; its drone hangs where it is.
    pub(super) fn drop_drone(&mut self, i: usize, why: Option<&str>) {
        let c = &mut self.clients[i];
        let Some(f) = c.drone.take() else { return };
        c.link.send(ToClient::Drone(Told::Off(why.map(String::from))));
        if let Some(d) = self.drones.docks.get_mut(&key(f.dock)) {
            d.pilot = None;
        }
        // (a pilot's helm is theirs again at once: the next click is not one on the cockpit's blocks)
        if let Some(k) = (0..self.ships.len()).find(|&k| self.steers(i, k)) {
            self.show_helm(k);
        }
    }

    /// What client i, a pilot, asks of its drone.
    pub(super) fn drone_order(&mut self, i: usize, o: Order) {
        if let Order::Look(id) = o {
            return self.look_through(i, id);
        }
        if o == Order::Call {
            return self.call_drone(i);
        }
        if o == Order::Leave && self.clients[i].avatar.is_some() {
            return self.drop_avatar(i, None);
        }
        let Some(f) = self.clients[i].drone else { return };
        let k = key(f.dock);
        match o {
            Order::Leave => self.drop_drone(i, None),
            Order::Look(_) | Order::Call => {}
            Order::Next(on) => {
                let id = self.clients[i].player.id;
                let free: Vec<PileKey> = self.drones.docks.iter().filter(|(_, c)| c.pilot.is_none_or(|p| p == id)).map(|d| *d.0).filter(|d| f.console.is_some() || self.relayed(d.0) || self.on_trip(i).is_some()).collect();
                let n = free.len();
                if let Some(now) = free.iter().position(|d| *d == k).filter(|_| n > 1) {
                    self.link_drone(i, f.console, free[(now + if on { 1 } else { n - 1 }) % n]);
                }
            }
            Order::Home => {
                if let Some(d) = self.drones.docks.get_mut(&k) {
                    d.at = None;
                }
                self.put_drone(i);
            }
            // (one told of the drone flown before it, still on its way as the pilot changed)
            Order::Fly { dock, .. } if dock != f.dock => {}
            Order::Fly { pos, fwd, pitch, .. } => {
                let (to, look) = (DVec3::from_array(pos), DVec3::from_array(fwd.map(f64::from)));
                if !to.is_finite() || !look.is_finite() || !pitch.is_finite() || !self.world.loaded(k.0 as usize) {
                    return;
                }
                let far = to.distance(f.pos);
                let base = self.world.block_centre(f.dock);
                // (past its reach once its relay satellite is down it may still come nearer)
                let reach = (drone::reach(self.relayed(f.dock.body)) + 1.0).max(f.pos.distance(base) + 1e-6);
                let held = far <= f.allow && to.distance(base) <= reach && drone::clear(&self.world, f.pos, to);
                if held {
                    let look = phys::tangent(look, phys::up(&self.world, to), DVec3::X);
                    if let Some(d) = self.drones.docks.get_mut(&k) {
                        d.at = Some((to, look, pitch.clamp(-1.55, 1.55)));
                    }
                    let c = self.clients[i].drone.as_mut().expect("flown");
                    (c.pos, c.allow) = (to, f.allow - far);
                } else if self.tick >= f.put + PUT_BACK {
                    self.put_drone(i);
                }
            }
        }
    }

    /// Client i's drone put where the server has it, its client told.
    fn put_drone(&mut self, i: usize) {
        let Some(f) = self.clients[i].drone else { return };
        let (pos, fwd, _) = self.craft_at(key(f.dock));
        let tick = self.tick;
        let c = &mut self.clients[i];
        c.drone = Some(Flown { pos, put: tick, ..f });
        c.link.send(ToClient::Drone(Told::At { dock: f.dock, pos: pos.to_array(), fwd: fwd.as_vec3().to_array() }));
    }

    /// The drones' tick: a pilot who cannot fly on gets their own eyes back, batteries run down and fill, and those near a drone are
    /// told where it is.
    pub(super) fn drones(&mut self) {
        if self.drones.docks.is_empty() && self.avatars.is_empty() && self.clients.iter().all(|c| c.drone.is_none()) && self.drones.told.is_empty() {
            return;
        }
        let dt = 1.0 / TICK_HZ;
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let Some(f) = c.drone else { continue };
            let k = key(f.dock);
            let why = if c.vitals.dead.is_some() || c.spectator {
                Some("")
            } else if c.vitals.health < f.health {
                Some("You are being hurt: these are your own eyes")
            } else if f.console.is_none() && !self.relayed(k.0) && self.on_trip(i).is_none() {
                Some("No relay satellite over it any more")
            } else if f.console.is_some_and(|b| !console(self.world.block(b)) || self.world.block_centre(b).distance(c.phys.pos) > items::BENCH_REACH) {
                Some("Away from the drone console")
            } else if f.console.is_some_and(|b| self.elec.share(key(b)) < WORKS) {
                Some("The drone console lost its power")
            } else if !self.drones.docks.contains_key(&k) {
                Some("The drone's dock is gone")
            } else if self.drones.docks[&k].battery <= 0.0 {
                Some("The drone's battery ran out: it is back at its dock")
            } else {
                None
            };
            if let Some(why) = why {
                // (an empty one is taken home by its dock's radio, to charge there)
                if let Some(d) = self.drones.docks.get_mut(&k).filter(|d| d.battery <= 0.0) {
                    d.at = None;
                }
                self.drop_drone(i, Some(why).filter(|w| !w.is_empty()));
                continue;
            }
            // (a body still loading: the drone waits, its battery with it, and is put over its dock as the ground is in)
            if !self.world.loaded(k.0 as usize) {
                continue;
            }
            let d = self.drones.docks.get_mut(&k).expect("a dock");
            d.battery -= dt;
            let left = (d.battery / drone::BATTERY_S).max(0.0) as f32;
            let c = &mut self.clients[i];
            let health = c.vitals.health;
            if let Some(f) = c.drone.as_mut() {
                f.allow = (f.allow + drone::FAST * 1.2 * dt).min(drone::FAST * 1.2);
                f.health = health;
            }
            if self.tick.is_multiple_of(TICK_HZ as u64) {
                c.link.send(ToClient::Drone(Told::Battery(left)));
            }
        }
        // the ones nobody flies charge at a dock with power (a pilot who left the game flies none)
        let elec = &self.elec;
        for (k, d) in &mut self.drones.docks {
            d.pilot = d.pilot.filter(|p| self.clients.iter().any(|c| c.player.id == *p && c.drone.is_some_and(|f| key(f.dock) == *k)));
            if d.pilot.is_none() && elec.share(*k) >= WORKS {
                d.battery = (d.battery + drone::CHARGE * dt).min(drone::BATTERY_S);
            }
        }
        if !self.tick.is_multiple_of(TOLD_EVERY) {
            return;
        }
        let all: Vec<(DVec3, drone::Seen)> = self
            .drones
            .docks
            .keys()
            .filter(|k| self.world.loaded(k.0 as usize))
            .map(|&k| {
                let (p, fwd, _) = self.craft_at(k);
                (p, drone::Seen { dock: unkey(k), player: false, pos: p.to_array(), fwd: fwd.as_vec3().to_array() })
            })
            .chain(self.avatars_seen())
            .collect();
        let mut told = std::mem::take(&mut self.drones.told);
        told.retain(|id, _| self.clients.iter().any(|c| c.player.id == *id));
        for c in &self.clients {
            let seen: Vec<drone::Seen> = all.iter().filter(|(p, s)| c.near(*p, engine::net::SEE) && c.drone.is_none_or(|f| f.dock != s.dock) && c.avatar.as_ref().is_none_or(|a| a.pad != s.dock)).map(|d| d.1).collect();
            let was = told.entry(c.player.id).or_default();
            if *was != seen {
                c.link.send(ToClient::Drones(seen.clone()));
                *was = seen;
            }
        }
        told.retain(|_, v| !v.is_empty());
        self.drones.told = told;
    }
}
