//! Server: what a long trip is spent with (`engine::voyage` and data/voyage.toml have the numbers). Any seat or bed aboard a ship in flight is
//! used as on the ground; with everyone aboard in a sleeping pod the ship's own time runs faster (`ship_dt`), the world's does not, so nobody
//! elsewhere notices; a garden bed grows crops; and the star telescope aboard puts ores of the world ahead on the map.
//! Things that go by a ship's own time ask `ship_dt`: its way (`cross`), what comes at it, breaks and is mended (`dangers`), its garden.
//! Breath, hunger and the walk of who is awake go by the clock.
use super::*;
use crate::ships::{gaze, Airs, Ship};
use engine::boost::{Boost, Shown, Shut};
use engine::farm;
use engine::notice::{Notice, Tone};
use engine::rigid::Rigid;
use engine::ship;
use engine::voyage::{self, Berth, VOYAGE};
use glam::{DQuat, IVec3};

/// How a ship's trip goes by (none of it saved: a crew asleep at a restart falls asleep anew).
#[derive(Clone, Debug)]
pub(super) struct Trip {
    /// How many times faster than the clock the ship's own time runs.
    pub(super) pace: f64,
    /// How far it came on its crossing this tick, in the crossing's seconds.
    pub(super) step: f64,
    /// Its engine boost, whether the key was let go since the crossing began (it is held on from a burn by hand), why it does nothing now, whether the engines
    /// gave up this tick, and whether there was enough on this trip for the way back (it is told once
    /// when there no longer is).
    pub(super) boost: Boost,
    free: bool,
    pub(super) shut: Option<Shut>,
    pub(super) burst: bool,
    returns: bool,
    /// Of those aboard who are in the game, how many lie in a pod, and all.
    pub(super) pods: [u8; 2],
    /// Oxygen gone through the holes in its hull since its life support last ran, kg.
    pub(super) leaked: f64,
    /// Its own seconds since the garden was last looked at.
    grown: f64,
    /// Told why the crew in their pods does not sleep.
    told: bool,
}

impl Default for Trip {
    fn default() -> Trip {
        Trip { pace: 1.0, step: 0.0, boost: Boost::default(), free: false, shut: None, burst: false, returns: false, pods: [0, 0], leaked: 0.0, grown: 0.0, told: false }
    }
}

/// A player's seat or bed aboard a ship in flight: the ship's body, the cell used, and whether the keys that get up were let go since.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lies {
    pub(super) body: u32,
    pub(super) at: IVec3,
    free: bool,
}

/// A player's look through a star telescope aboard: the ship's body, the telescope's cell, the seconds it was held on the world ahead, and
/// whether it was told there is nothing more to see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Gazes {
    pub(super) body: u32,
    pub(super) at: IVec3,
    held: f64,
    told: bool,
}

/// A card on the trip, its crew or its garden: a new one takes the place of the last.
fn card(tone: Tone, title: &str, todo: &str) -> ToClient {
    ToClient::Notice(Notice::new(tone, "voyage", title, todo))
}

/// How far from the sight, on the world ahead, an ore body is still found, radians.
const SIGHT: f64 = 1.0;

impl Server {
    /// The seconds of its own time ship k goes through this tick.
    pub(super) fn ship_dt(&self, k: usize) -> f64 {
        self.dt * self.ships[k].trip.pace
    }

    /// The engine boost of ship `s` a tick on, on its crossing `c` between two worlds; `ahead`: the change of speed the rest of the way and the landing take,
    /// m/s; `back`: what the way back takes, kg, and whether that must stay in the tanks, for nothing fills them there. It lets go by itself while nobody is at the helm, or its pilot works through a drone.
    pub(super) fn boost_ship(&self, s: &mut Ship, c: &ship::Crossing, ahead: f64, (back, keep): (f64, bool)) {
        let pilot = s.pilot.and_then(|p| self.clients.iter().find(|c| c.player.id == p)).filter(|c| c.avatar.is_none() && c.drone.is_none());
        let asks = pilot.is_some_and(|c| c.last.jump);
        s.trip.free |= !asks;
        let asks = asks && s.trip.free;
        if !asks && s.trip.boost.over() {
            s.trip.shut = None;
            return;
        }
        let (left, ve) = (c.all - c.gone, s.craft.thrust / s.craft.flow.max(1e-9));
        // (what is in the tanks once it has landed)
        let mass = s.craft.dry + s.flight.fuel;
        let lands = |mass: f64| mass * (-ahead / ve).exp() - s.craft.dry;
        let spare = lands(mass) - if keep { back } else { 0.0 };
        let t = &mut s.trip;
        t.shut = if t.boost.rest > 0.0 {
            Some(Shut::Rests)
        } else if s.hurts.slow() < 1.0 {
            Some(Shut::Leaks)
        } else if !Boost::may(left) {
            Some(Shut::Near)
        } else if spare <= 0.0 {
            Some(Shut::Dry)
        } else {
            None
        };
        let holds = asks && t.shut.is_none() && t.pace == 1.0 && self.world.loaded(c.to as usize);
        let thrust = s.craft.thrust / ((s.craft.dry + s.craft.tank) * 9.81);
        t.burst = t.boost.step(self.dt, holds, thrust);
        t.boost.brake(left);
        let burnt = (mass * (1.0 - (-VOYAGE.boost.spend * t.boost.flow * self.dt / ve).exp())).min(spare.max(0.0));
        s.flight.fuel -= burnt;
        // (told once a trip, as it happens: what is left was enough to come back on, and is no longer)
        t.returns |= back > 0.0 && lands(mass) >= back;
        if t.returns && !keep && lands(mass - burnt) < back {
            t.returns = false;
            if let Some(p) = pilot {
                p.link.send(card(Tone::Care, "No fuel left for the way back", "Let go, or fill up there"));
            }
        }
    }

    /// What the pilot of ship `s` is shown of its boost, wherever there may be one: not on the way to a station or down, nor to a world not made yet.
    pub(super) fn boosts(&self, s: &Ship) -> Option<Shown> {
        let b = &s.trip.boost;
        s.cross.filter(|c| c.from != c.to && (!b.over() || s.trip.shut.is_some() || Boost::may(c.all - c.gone) && self.world.loaded(c.to as usize)))?;
        Some(Shown { heat: b.heat as f32, red: b.red() as f32, pace: b.pace as f32, shut: s.trip.shut })
    }

    /// The real seconds ship `s` still has to go on crossing `c`, as fast as it goes now.
    pub(super) fn left_s(&self, s: &Ship, c: &ship::Crossing) -> f64 {
        s.trip.boost.takes(c.all - c.gone) / s.hurts.slow()
    }

    /// The way ship `s` is on between two worlds: its own, or that of the ship it stands on.
    pub(super) fn crossing(&self, s: &Ship) -> Option<ship::Crossing> {
        let on = s.aboard.and_then(|a| self.ships.iter().find(|h| h.body == a.host)).unwrap_or(s);
        on.cross.filter(|c| c.from != c.to)
    }

    /// Client i's place button on cell `at` of ship k: a free seat or bed taken, its own let go. True when that was what the press did.
    pub(super) fn sit_aboard(&mut self, i: usize, k: usize, at: IVec3) -> bool {
        let s = &self.ships[k];
        let Some(b) = self.world.rigid.get(s.body) else { return false };
        let Some(berth) = Berth::of(b, at, s.flip) else { return false };
        if let Some(l) = self.clients[i].berth {
            if l.body == s.body && Berth::of(b, l.at, s.flip) == Some(Berth { cell: l.at.to_array(), ..berth }) {
                let mid = b.to_world(l.at.as_dvec3() + 0.5);
                self.stand_by(i, mid);
            }
            return true;
        }
        if self.clients[i].seat.is_some() {
            return true;
        }
        let taken = self.clients.iter().filter_map(|c| c.berth).any(|l| l.body == s.body && Berth::of(b, l.at, s.flip).is_some_and(|o| o.seat == berth.seat));
        if taken {
            self.clients[i].link.send(card(Tone::Care, "Somebody is in it", "Take another one"));
            return true;
        }
        let pod = voyage::is_pod(b.cell(at));
        let crossing = self.crossing(s).is_some();
        let c = &mut self.clients[i];
        c.berth = Some(Lies { body: s.body, at, free: false });
        c.rides = true;
        c.link.send(ToClient::Berth(Some(berth)));
        if pod && !crossing {
            c.link.send(card(Tone::Info, "The pod waits for the trip", "Between two worlds it makes the time go by quickly"));
        }
        self.hold_berths(k, None);
        true
    }

    /// The copilots of ship `s` with its `body`: those in a copilot's seat of it, and the seat's place in its cells.
    pub(super) fn mates(&self, s: &Ship, body: &Rigid) -> Vec<(usize, [f64; 3])> {
        let seat = |c: &Client| c.berth.filter(|l| l.body == s.body && ship::is_mate(body.cell(l.at))).and_then(|l| Berth::of(body, l.at, s.flip)).map(|o| o.seat);
        self.clients.iter().enumerate().filter_map(|(i, c)| Some((i, seat(c)?))).collect()
    }

    /// The ship player `id` reads the instruments of, as its pilot or a copilot. (What flies it asks `Ship::pilot`.)
    pub(super) fn at_controls(&self, id: u32) -> Option<usize> {
        let mate = || {
            let l = self.clients.iter().find(|c| c.player.id == id)?.berth?;
            self.world.rigid.get(l.body).filter(|b| ship::is_mate(b.cell(l.at)))?;
            self.ships.iter().position(|s| s.body == l.body)
        };
        self.ships.iter().position(|s| s.pilot == Some(id)).or_else(mate)
    }

    /// Those who sit in a copilot's seat on the ground, by the seat's block, of whom one of `blocks` is taken into a ship.
    pub(super) fn seated_mates(&self, blocks: &HashSet<Block>) -> Vec<(usize, Block)> {
        let sits = |c: &Client| c.seat.filter(|s| s.1.is_finite() && !c.rides).map(|s| self.world.block_at(s.0)).filter(|b| blocks.contains(b) && ship::is_mate(self.world.block(*b)));
        self.clients.iter().enumerate().filter_map(|(i, c)| Some((i, sits(c)?))).collect()
    }

    /// Client i, who sat in the copilot's seat that is now cell `at` of ship k, stays in it.
    pub(super) fn stay_seated(&mut self, i: usize, k: usize, at: IVec3) {
        (self.clients[i].seat, self.clients[i].rides) = (None, false);
        self.sit_aboard(i, k, at);
    }

    /// Those in a seat or bed of ship k held there where the ship is now; who asks to get up, or whose seat is gone, stands beside it.
    /// `was`: how the ship was turned a tick ago: flown by hand, a copilot's look goes round with it as its pilot's does.
    pub(super) fn hold_berths(&mut self, k: usize, was: Option<DQuat>) {
        let (id, flip) = (self.ships[k].body, self.ships[k].flip);
        let was = was.filter(|_| self.ships[k].steer.is_some());
        for i in 0..self.clients.len() {
            let Some(l) = self.clients[i].berth.filter(|l| l.body == id) else { continue };
            let Some(b) = self.world.rigid.get(id) else { return };
            let mid = b.to_world(l.at.as_dvec3() + 0.5);
            let at = Berth::of(b, l.at, flip).map(|o| b.to_world(DVec3::from_array(o.seat)));
            let asks = self.clients[i].last.down || self.clients[i].last.jump;
            let turn = was.filter(|_| ship::is_mate(b.cell(l.at))).map(|w| (b.rot * w.inverse(), b.rot * DVec3::Z));
            let c = &mut self.clients[i];
            if let Some((turn, up)) = turn {
                c.phys.fwd = phys::tangent(turn * c.phys.fwd, up, c.phys.fwd);
            }
            if let Some(at) = at {
                c.seat = Some((at, DVec3::INFINITY));
                (c.phys.pos, c.phys.vel) = (at, DVec3::ZERO);
                c.player.pos = at.to_array();
            }
            c.berth = Some(Lies { free: l.free || !asks, ..l });
            if at.is_none() || asks && l.free {
                // (told once a press when there is no room)
                c.berth = Some(Lies { free: false, ..l });
                self.stand_by(i, mid);
            }
        }
    }

    /// Once a tick, before the ships move: a berth whose player was taken out of it (moved, dead, a spectator) or whose ship is gone is let go.
    pub(super) fn loose_berths(&mut self) {
        for c in self.clients.iter_mut() {
            let Some(l) = c.berth else { continue };
            let there = self.ships.iter().any(|s| s.body == l.body);
            if !there || c.seat.is_none() || !c.rides || c.spectator || c.vitals.dead.is_some() {
                if c.rides {
                    (c.seat, c.rides) = (None, false);
                }
                c.berth = None;
                c.link.send(ToClient::Helm(None));
                c.link.send(ToClient::Berth(None));
            }
        }
    }

    /// Those who are in the game aboard ship k, and aboard a small one that stands on it.
    pub(super) fn hands(&self, k: usize) -> Vec<usize> {
        let id = self.ships[k].body;
        let on = |c: &Client| self.ships.iter().filter(|s| s.body == id || s.aboard.is_some_and(|a| a.host == id)).any(|s| s.riders.contains_key(&c.player.name));
        self.clients.iter().enumerate().filter(|(_, c)| c.vitals.dead.is_none() && !c.spectator && on(c)).map(|(i, _)| i).collect()
    }

    /// Whether client i lies in a sleeping pod.
    fn in_pod(&self, i: usize) -> bool {
        self.clients[i].berth.is_some_and(|l| self.world.rigid.get(l.body).is_some_and(|b| voyage::is_pod(b.cell(l.at))))
    }

    /// Ship k's own time for the next tick: fast while its whole crew sleeps on a crossing, at the clock's as soon as something aboard needs
    /// hands or the end is near. (Who is logged off does not wake the others: nothing breaks or strikes then either.)
    pub(super) fn sleep_away(&mut self, k: usize) {
        let s = &self.ships[k];
        let id = s.body;
        if s.aboard.is_some_and(|a| self.ships.iter().any(|h| h.body == a.host)) {
            // (it goes by the time of the ship it stands on, set below)
            return;
        }
        let Some(c) = s.cross.filter(|c| c.from != c.to) else {
            for s in self.ships.iter_mut().filter(|s| s.body == id || s.aboard.is_some_and(|a| a.host == id)) {
                (s.trip.pace, s.trip.pods, s.trip.told) = (1.0, [0, 0], false);
                (s.trip.boost, s.trip.free, s.trip.shut, s.trip.returns) = Default::default();
            }
            return;
        };
        let crew = self.hands(k);
        let lie = crew.iter().filter(|i| self.in_pod(**i)).count();
        let (was, all) = (s.trip.pace, !crew.is_empty() && lie == crew.len());
        // (looked at only when it matters, and in the ships that stand on this one too)
        let airless = |s: &Ship| s.craft.air && s.airs.is_some_and(|a| a != Airs::Good) && s.riders.keys().any(|n| crew.iter().any(|i| self.clients[*i].player.name == *n));
        let wakes = if all { self.wakes(k) } else { None }.or_else(|| (all && self.ships.iter().filter(|s| s.body == id || s.aboard.is_some_and(|a| a.host == id)).any(airless)).then_some(("No sleep without air", "Give the life support an oxygen tank")));
        // (its goal's ground is still being made: a crew that slept on would be there before it)
        let to = if all && wakes.is_none() && self.world.loaded(c.to as usize) { voyage::asleep(&c) } else { 1.0 };
        let pace = voyage::ramp(was, to, self.dt);
        let near = c.all - c.gone <= VOYAGE.pods.wake_s;
        if was == 1.0 && pace > 1.0 {
            self.tell_crew(&crew, Tone::Good, "Everybody sleeps", "The trip goes by quickly now");
        } else if was > 1.0 && pace == 1.0 && near {
            self.tell_crew(&crew, Tone::Info, "Good morning", &format!("{} is right ahead", self.world.rows[c.to as usize].name));
        } else if let Some(why) = wakes.filter(|_| all && !s.trip.told) {
            self.tell_crew(&crew, Tone::Care, why.0, why.1);
        }
        let t = &mut self.ships[k].trip;
        t.told = all && (t.told || wakes.is_some());
        let pods = [lie, crew.len()].map(|n| n.min(255) as u8);
        (t.pace, t.pods) = (pace, pods);
        for s in self.ships.iter_mut().filter(|s| s.aboard.is_some_and(|a| a.host == id)) {
            (s.trip.pace, s.trip.pods) = (pace, pods);
        }
    }

    fn tell_crew(&self, crew: &[usize], tone: Tone, title: &str, todo: &str) {
        crew.iter().for_each(|i| self.clients[*i].link.send(card(tone, title, todo)));
    }

    /// The garden beds of ship k, looked at every `farm::EVERY_S` of its own time: what grows on one in the cabin's air is so much further.
    pub(super) fn grow_aboard(&mut self, k: usize) {
        self.ships[k].trip.grown += self.ship_dt(k);
        let secs = self.ships[k].trip.grown;
        if secs < farm::EVERY_S {
            return;
        }
        self.ships[k].trip.grown = 0.0;
        let s = &self.ships[k];
        let Some(b) = self.world.rigid.get(s.body) else { return };
        let mut set: Vec<(IVec3, u16)> = Vec::new();
        for c in s.cabin.iter().filter(|c| farm::is_bed(b.cell(**c - IVec3::Z))) {
            let roll = farm::roll(self.seed as u64 ^ (s.body as u64) << 20, Block { body: 0, face: 0, pos: *c }, self.tick0.wrapping_add(self.tick));
            set.extend(farm::grow_in_bed(b.cell(*c), roll, secs).map(|m| (*c, m)));
        }
        // (the cabin's cells come in no order, and the news of them is recorded)
        set.sort_by_key(|c| c.0.to_array());
        self.world.rigid.set_cells(s.body, &set);
    }

    /// Client i's place button on garden bed `at` of ship k: what is ripe on it picked and its first one sown again, or the crop in hand
    /// planted on an empty one. True when it is a garden bed.
    pub(super) fn garden(&mut self, i: usize, k: usize, at: IVec3) -> bool {
        let id = self.ships[k].body;
        let Some(b) = self.world.rigid.get(id).filter(|b| farm::is_bed(b.cell(at))) else { return false };
        let (over, m) = (at + IVec3::Z, b.cell(at + IVec3::Z));
        if self.clients[i].busy(self.tick, 4) {
            return true;
        }
        let c = &mut self.clients[i];
        let set = if let Some((item, stage, crop)) = farm::crop_of(m) {
            if stage + 1 < crop.stages.len() {
                c.link.send(card(Tone::Info, "It is still growing", "Pick it when it is ripe: it is sown again by itself"));
                return true;
            }
            // (one of them goes back into the soil)
            let h = farm::hash(self.seed as u64 ^ (id as u64) << 20, Block { body: 0, face: 0, pos: over }, self.tick0.wrapping_add(self.tick));
            let n = farm::drops(m, h).map_or(1, |d| d.len()).saturating_sub(1).max(1) as u16;
            let left = items::give(&mut c.slots, Stack::new(item, n));
            c.inv_dirty = true;
            *self.item_made.entry(item).or_default() += n as i64;
            if left > 0 {
                let p = c.phys.pos;
                self.let_go(p, self.ships[k].flight.v, vec![Stack::new(item, left)], (0, 0), 0);
            }
            crop.stages[0]
        } else if m != AIR {
            return true;
        } else {
            let held = c.slots.get(c.hand as usize).copied().flatten().filter(|s| ITEMS.get(s.item).is_some_and(|d| d.crop.is_some()));
            let Some(st) = held else {
                c.link.send(card(Tone::Care, "Nothing grows here yet", "Take a potato or another crop in your hand to plant it"));
                return true;
            };
            // (in the open nothing would ever come of it, and over the ship's topmost blocks there is no cell to plant in)
            if !self.ships[k].cabin.contains(&over) {
                c.link.send(card(Tone::Care, "No air over this bed", "Crops grow in a closed cabin with life support"));
                return true;
            }
            if !c.creative {
                items::take(&mut c.slots, st.item, 1);
                c.inv_dirty = true;
                *self.item_made.entry(st.item).or_default() -= 1;
            }
            ITEMS.get(st.item).and_then(|d| d.crop.as_ref()).map_or(AIR, |c| c.stages[0])
        };
        let c = &mut self.clients[i];
        c.swing = c.swing.wrapping_add(1);
        self.world.rigid.set_cells(id, &[(over, set)]);
        true
    }

    /// Client i holds the star telescope in cell `at` of ship `id` on what it looks at (`ToServer::Sight`), or lets go.
    pub(super) fn sight(&mut self, i: usize, held: Option<(u32, [i32; 3])>) {
        let c = &mut self.clients[i];
        c.gazes = held.map(|(body, at)| Gazes { body, at: IVec3::from_array(at), held: 0.0, told: false });
    }

    /// Those who hold a star telescope aboard on the world their ship is bound for: every `telescope.find_s` the nearest ore body to the sight
    /// that nobody knows of yet is on everyone's map, the big ones from far off, the smaller ones nearer.
    pub(super) fn gaze_ahead(&mut self) {
        for i in 0..self.clients.len() {
            let Some(g) = self.clients[i].gazes else { continue };
            let Some((to, d, least)) = self.sighted(i, &g) else {
                self.clients[i].gazes = Some(Gazes { held: 0.0, ..g });
                continue;
            };
            let held = g.held + self.dt;
            if held < VOYAGE.telescope.find_s {
                self.clients[i].gazes = Some(Gazes { held, ..g });
                continue;
            }
            let b = &self.world.bodies[to];
            let size = |kind: u16| engine::ore::MINERALS.kinds[kind as usize].blocks;
            let mut near: Vec<(f64, u32, u16)> = b.ores.iter().enumerate().filter(|(_, o)| size(o.kind) as f64 >= least).map(|(k, o)| (o.middle(b).normalize().dot(d), k as u32, o.kind)).filter(|o| o.0 > SIGHT.cos() && !self.space.kept.told.contains(&(to as u16, o.1))).collect();
            near.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            // (some lie where a hole over them finds nothing: the next one then)
            let found = near.into_iter().take(8).find(|o| self.tell_ore(to as u16, o.1, "star telescope"));
            let line = match found {
                Some((_, _, kind)) => Some(card(Tone::Good, &format!("Found: {}", engine::ore::MINERALS.kinds[kind as usize].name), "It is on your map now")),
                None if g.told => None,
                None => Some(card(Tone::Info, "Nothing more to see here", "Look at another side, or again when you are nearer")),
            };
            let c = &mut self.clients[i];
            c.gazes = Some(Gazes { held: 0.0, told: found.is_none(), ..g });
            line.into_iter().for_each(|l| c.link.send(l));
        }
    }

    /// The world client i looks at through the telescope of `g`, where on it, and how big an ore body must be to be seen from there; None when
    /// that telescope, its ship's trip or the aim is not right.
    pub(super) fn sighted(&self, i: usize, g: &Gazes) -> Option<(usize, DVec3, f64)> {
        let c = &self.clients[i];
        let s = self.ships.iter().find(|s| s.body == g.body)?;
        let cross = self.crossing(s)?;
        let b = self.world.rigid.get(g.body)?;
        let near = b.to_world(g.at.as_dvec3() + 0.5).distance(c.phys.pos) <= items::BENCH_REACH;
        if !near || b.cell(g.at) != *voyage::TELESCOPE_ID || c.vitals.dead.is_some() || c.spectator || !self.world.loaded(cross.to as usize) {
            return None;
        }
        let up = phys::up(&self.world, c.phys.pos);
        let d = engine::telescope::ahead_hit(&self.world, c.phys.pos + up * phys::EYE, gaze(c, up), cross.to as usize)?;
        Some((cross.to as usize, d, voyage::makes_out(&cross)))
    }

    /// Whether ship `s` has a builder robot in a robot station aboard.
    pub(super) fn has_robot(&self, s: &Ship) -> bool {
        let builder = engine::robots::item_of(engine::robots::Kind::Builder);
        self.world.rigid.get(s.body).is_some_and(|b| s.chests.iter().any(|c| engine::robots::is_station(b.cell(c.0)) && items::count(&c.1, builder) > 0))
    }

    /// Whether another life support of ship `s` than the one in cell `but` runs, with oxygen in it, and keeps the same rooms in air.
    pub(super) fn spare_air(&self, s: &Ship, but: [i32; 3]) -> bool {
        let broken = |c: IVec3| s.hurts.faults.iter().any(|f| f.at == c.to_array());
        self.world.rigid.get(s.body).is_some_and(|b| {
            let rooms = ship::cabin(b, IVec3::from_array(but), luna::ROOM_MAX);
            let mut left = s.chests.iter().filter(|c| ship::is_air(b.cell(c.0)) && c.0.to_array() != but && !broken(c.0) && luna::has_oxygen(&c.1));
            left.any(|c| rooms.is_subset(&ship::cabin(b, c.0, luna::ROOM_MAX)))
        })
    }
}
