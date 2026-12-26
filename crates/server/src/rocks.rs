//! Ships and the rocks between the worlds and in the rings ([draft] solid rocks, `engine::rocks`): one flown by hand or left to drift strikes them, bounces off and
//! is damaged; on a crossing its computer goes round them (`Server::cross`). It is never broken up by one and nobody aboard dies of it: out there no one could
//! dig the pieces up, or walk home. As with the other dangers of space nothing is damaged while someone aboard is logged off.
use super::ships::Ship;
use super::*;
use engine::dangers::{self as dg, Broken, Strain, DANGERS};
use engine::notice::{Notice, Tone};
use engine::rigid::Rigid;
use engine::vitals;
use glam::IVec3;

/// Slower than `TOUCH` m/s nothing is said of it; from `HOLES` on it holes the hull, once more for each `MORE` m/s, and from `HARD` on its engines leak.
const TOUCH: f64 = 2.0;
const HOLES: f64 = 6.0;
const MORE: f64 = 20.0;
const HARD: f64 = 25.0;
/// The walls it holes lie within this of where it struck, m, and as much farther for each m/s.
const ROUND_IT: (f64, f64) = (3.0, 0.05);
/// The pilot is told of a rock this many seconds ahead, again after so many ticks, when it would strike faster than `HOLES`.
const AHEAD_S: f64 = 8.0;
const AGAIN: u64 = 3 * TICK_HZ as u64;

impl Server {
    /// Where ship body `b` going at `v` is and how it goes, against the stars.
    fn among_stars(&self, b: &Rigid, v: DVec3) -> (DVec3, DVec3, glam::DQuat) {
        let w = &self.world;
        let f = w.frame_at(b.pos);
        let rot = w.pose(f, w.time).rot;
        (w.to_inertial(b.pos), rot * v + w.frame_vel(f, b.pos), rot)
    }

    /// Ship k put `m` before a rock of the asteroid belt with nothing else about it, going at it at `speed` m/s (`/stage rock`, and the tests); those aboard are
    /// moved along by the first of what is given back, in the frame the ship is then in; the second is the way to the rock there, level and with the sun behind. None: this world has no such belt.
    pub(super) fn before_rock(&mut self, k: usize, m: f64, speed: f64) -> Option<(DVec3, DVec3)> {
        let w = &self.world;
        let row = &engine::belts::BELTS[0];
        let f = engine::belts::Frame::of(w, 0, w.time)?;
        let (r, turn) = ((row.inner + row.outer) / 2.0 * w.sky.sun_dist, 40f64.to_radians());
        let place = f.to_inertial(DVec3::new(turn.cos(), turn.sin(), 0.0) * r);
        let about = |v: DVec3| {
            let mut l = Vec::new();
            engine::rocks::along(w, place, v, |_, _| [1500.0; 3], &mut l);
            l
        };
        // (first how they go there, then those really there, as seen by one who goes with them)
        let after = engine::belts::Frame::of(w, 0, w.time + 1.0)?;
        let near = about(after.to_inertial(f.from_inertial(place)) - place);
        let clear = |r: &engine::rocks::Near| near.iter().all(|o| o.id == r.id || o.off.distance(r.off) > 250.0);
        let rock = near.iter().filter(|r| (12.0..30.0).contains(&r.radius) && clear(r)).min_by(|a, b| a.off.length().total_cmp(&b.off.length()))?;
        let (at, f) = w.locate(place + rock.off);
        let rot = w.pose(f, w.time).rot;
        let level = phys::tangent(rot.inverse() * (place - w.sky.sun(w.time)), phys::up(w, at), DVec3::X);
        let way = rot * level;
        let (p, f) = w.locate(place + rock.off - way * m);
        let going = w.pose(f, w.time).rot.inverse() * (rock.vel + way * speed - w.frame_vel(f, p));
        let b = self.world.rigid.get_mut(self.ships[k].body)?;
        let by = p - std::mem::replace(&mut b.pos, p);
        let s = &mut self.ships[k];
        (s.cross, s.ends, s.auto, s.to, s.mark, s.landing) = (None, None, None, None, None, false);
        s.flight.v = going;
        Some((by, level))
    }

    /// Ship `s`, its `body` moved this tick: stopped at a rock it met on the way.
    pub(super) fn meet_rocks(&self, s: &mut Ship, body: &mut Rigid) {
        let (x, v, rot) = self.among_stars(body, s.flight.v);
        let hull = body.reach();
        // (the cells are turned only with a rock there)
        if !engine::rocks::any(&self.world, x, v, hull, self.dt) {
            return;
        }
        let cells: Vec<DVec3> = s.shell.iter().map(|c| rot * (body.to_world(*c) - body.pos)).collect();
        let Some(hit) = engine::rocks::strike(&self.world, x, v, &cells, hull, self.dt) else { return };
        let back = rot.inverse();
        body.pos += back * hit.by;
        s.flight.v += back * hit.dv;
        s.hurts.rock = Some((hit.knock, s.shell[hit.cell].floor().as_ivec3()));
    }

    /// What the rock that ship k struck this tick did to it and those aboard.
    pub(super) fn rock_struck(&mut self, k: usize) {
        let Some((knock, at)) = self.ships[k].hurts.rock.take().filter(|r| r.0 >= TOUCH) else { return };
        let s = &self.ships[k];
        let Some(b) = self.world.rigid.get(s.body).filter(|_| self.watched(s)) else { return };
        if knock < HOLES {
            self.tell_aboard(s, Tone::Info, "rock", "You touched a rock: no damage.");
            return;
        }
        let armour = [*dg::SHIELD_ID, *dg::NACRE_ID];
        let far = |c: IVec3| (c - at).as_dvec3().length();
        let wall = |c: &IVec3| b.solid(*c) && !armour.contains(&b.cell(*c)) && !s.hurts.holes.contains(&c.to_array()) && far(*c) < ROUND_IT.0 + knock * ROUND_IT.1;
        let mut walls: Vec<IVec3> = if armour.contains(&b.cell(at)) { Vec::new() } else { s.cabin.iter().flat_map(|c| engine::pipes::FACES.iter().map(move |d| *c + *d)).filter(wall).collect() };
        // (the cabin's cells come in no order)
        walls.sort_by(|a, b| far(*a).total_cmp(&far(*b)).then(a.to_array().cmp(&b.to_array())));
        walls.dedup();
        let room = DANGERS.leak.most.saturating_sub(s.hurts.holes.len());
        walls.truncate((1 + ((knock - HOLES) / MORE) as usize).min(room));
        let (was, holes) = (s.hurts.faults.len(), walls.len());
        self.ships[k].hurts.holes.extend(walls.iter().map(|c| c.to_array()));
        if knock >= HARD {
            let seed = self.tick0.wrapping_add(self.tick).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            self.breaks(k, &Strain { at: 0.0, roll: 0.0, seed }, Some(Broken::Coolant));
        }
        let broke = self.ships[k].hurts.faults.len() > was;
        let riders = &self.ships[k].riders;
        for c in self.clients.iter_mut().filter(|c| riders.contains_key(&c.player.name) && !c.creative && c.avatar.is_none() && !c.spectator && c.vitals.dead.is_none()) {
            let most = c.vitals.health.saturating_sub(1).min(vitals::impact_damage(knock));
            c.vitals.hurt(most, String::new);
        }
        let todo = match (holes, broke) {
            (0, false) => "The hull held",
            (0, true) => "The hull held, but the engines leak coolant: mend it",
            (1, _) => "It made a hole: use a hull patch on it",
            _ => "It made holes: use a hull patch on each",
        };
        let s = &self.ships[k];
        for c in self.clients.iter().filter(|c| s.pilot == Some(c.player.id) || s.riders.contains_key(&c.player.name)) {
            c.tell(Notice::new(if holes == 0 && !broke { Tone::Care } else { Tone::Bad }, "rock", format!("You hit a rock at {knock:.0} m/s"), todo));
        }
        self.tell_dangers(k, Some(at));
    }

    /// The pilot of ship k told of a rock it goes to strike, while there is time to steer.
    pub(super) fn rock_ahead(&mut self, k: usize) {
        let s = &self.ships[k];
        if !self.tick.is_multiple_of(TICK_HZ as u64 / 4) || s.cross.is_some() || s.aboard.is_some() || self.tick < s.hurts.rock_told || self.bags.contains_key(&s.body) {
            return;
        }
        let Some((c, b)) = s.pilot.and_then(|p| self.clients.iter().find(|c| c.player.id == p)).zip(self.world.rigid.get(s.body)) else { return };
        let (x, v, _) = self.among_stars(b, s.flight.v);
        let Some(secs) = engine::rocks::ahead(&self.world, x, v, b.reach(), HOLES, AHEAD_S) else { return };
        c.tell(Notice::new(Tone::Bad, "rock", "Rock ahead", format!("You hit it in {:.0} s: steer away or brake", secs.ceil().max(1.0))));
        self.ships[k].hurts.rock_told = self.tick + AGAIN;
    }
}
