//! `/stage` ([draft]): a ship put straight into a flight that takes minutes to reach by hand, to look at or to film: over the air on its path, turned by hand,
//! bound for another world just before its burn or on its way there, or falling to its crash. A developer's tool, as `/windmill`.
use super::*;
use crate::ships::trip;
use engine::ship;
use glam::DQuat;

/// How high the flights begin, m over the ground's datum: over the air, where the path is drawn.
const HIGH: f64 = 2200.0;
/// Bound for another world: how high it goes round, m, and the seconds to its burn.
const PARKED: f64 = 2500.0;
const WAITS: f64 = 30.0;
/// The crash: how far ahead of who looks on, from how high at most, m, and how fast it strikes when nothing is said, m/s.
const AHEAD: f64 = 45.0;
const DROP: f64 = 60.0;
/// How far behind them it is built, m.
const BEHIND: f64 = 40.0;
const HARD: f64 = 45.0;
/// How far on its trip one is that is on its way to another world, s.
const OUT_S: f64 = 60.0;

impl Server {
    /// `/stage orbit`, `fall` or `hand` puts client i (in creative) in the ready-made ship's seat up there; `trip` [a world] in one with pods, a garden and a
    /// telescope aboard, on its way there; `burn` goes round just before the place to burn for the next world, by hand, `auto` the same with the
    /// autopilot; `crash` [m/s] lets one fall ahead of it.
    pub(super) fn stage(&mut self, i: usize, what: &str, speed: Option<&str>, changed: &mut Vec<(Block, u16)>) -> String {
        const USAGE: &str = "usage: /stage orbit, fall, hand, burn or auto   in a ship over the air; /stage trip [Mars]   on its way there; /stage crash [m/s]   one that falls ahead of you";
        // (the world it goes to: Mars, a trip long enough for all there is to do on it)
        let to = (what == "trip").then(|| self.world.rows.iter().position(|r| r.name.eq_ignore_ascii_case(speed.unwrap_or("Mars"))));
        if to == Some(None) {
            return USAGE.into();
        }
        let speed = match speed.filter(|_| to.is_none()).map(|s| s.parse::<f64>()) {
            None => HARD,
            Some(Ok(v)) if (1.0..=300.0).contains(&v) => v,
            _ => return USAGE.into(),
        };
        if !["orbit", "fall", "hand", "burn", "auto", "trip", "crash"].contains(&what) {
            return USAGE.into();
        }
        let c = &self.clients[i];
        if !c.creative {
            // (it is built from nothing, its tanks full)
            return "/stage is creative's: /playmode creative first".into();
        }
        if c.vitals.dead.is_some() || c.seat.is_some() || c.spectator {
            return "stand on the ground first, alive".into();
        }
        let (feet, look) = (c.phys.pos, c.phys.fwd);
        let near = self.world.nearest(feet);
        if self.world.bodies[near].gas || self.world.altitude(feet) > ship::CLEAR {
            return "stand on the ground first".into();
        }
        // built as `/structure` builds it, its pilot beside the cockpit; one that is to crash well behind who looks on, or its pad is in the way
        let old = changed.len();
        if what == "crash" {
            self.clients[i].phys.pos -= phys::tangent(look, phys::up(&self.world, feet), DVec3::X) * BEHIND;
        }
        let told = self.order(i, if to.is_some() { "structure trip-ship" } else { "structure ship" }, changed);
        self.clients[i].phys.pos = feet;
        let Some(helm) = changed[old..].iter().find(|c| ship::is_helm(c.1)).map(|c| c.0) else { return told };
        let up = phys::up(&self.world, self.world.block_centre(helm));
        self.clients[i].phys.pos = self.world.block_centre(helm);
        self.clients[i].helm_used = 0;
        self.use_helm(i, helm, changed);
        let id = self.clients[i].player.id;
        let Some(k) = self.ships.iter().position(|s| s.pilot == Some(id)) else {
            self.clients[i].phys.pos = feet;
            return "the ship did not fly".into();
        };
        let mid = self.world.bodies[near].centre;
        let body = self.ships[k].body;
        let g = self.world.gravity(feet).length().max(0.1);
        (self.ships[k].launch, self.ships[k].flew) = (Default::default(), true);
        if let "burn" | "auto" = what {
            // (from Terra to Luna, from anywhere else to Terra)
            let to = if near == 0 { 1.min(self.world.bodies.len() - 1) } else { 0 };
            let r = self.world.bodies[near].radius + PARKED;
            let v = (engine::orbit::mu(&self.world, near) / r).sqrt();
            let away = (mid - self.world.from_inertial(near, self.world.pose(to, self.world.time).centre)).normalize_or(up);
            let side = phys::tangent(look, away, DVec3::X);
            let (sin, cos) = (WAITS * v / r).sin_cos();
            let Some(b) = self.world.rigid.get_mut(body) else { return "the ship did not fly".into() };
            b.pos = mid + (away * cos - side * sin) * r;
            let (p, go) = (b.pos, side * cos + away * sin);
            b.rot = DQuat::from_rotation_arc(b.rot * DVec3::Z, go) * b.rot;
            let v = go * v - self.ship_frame(p);
            let s = &mut self.ships[k];
            s.flight.v = v;
            if what == "burn" {
                (s.mark, s.steer) = (Some(to as u16), Some(engine::attitude::Hold::Prograde));
            } else {
                s.to = Some(to as u16);
            }
            self.sit_helm(i, k);
            return format!("{WAITS:.0} s before the burn for {}", self.world.rows[to].name);
        }
        let Some(b) = self.world.rigid.get_mut(body) else { return "the ship did not fly".into() };
        let ahead = phys::tangent(look, up, DVec3::X);
        let s = &mut self.ships[k];
        (s.launch, s.flew) = (Default::default(), true);
        if what == "crash" {
            s.pilot = None;
            s.flight.fuel = 0.0;
            // (thrown down and across the view: it slides on as it strikes, going down at `speed` with what its fall adds)
            let side = ahead.cross(up) * speed * 0.4;
            let drop = DROP.min(speed * speed / (2.0 * g));
            let first = (speed * speed - 2.0 * g * drop).max(0.0).sqrt();
            b.pos = feet + ahead * AHEAD + up * (drop + b.dims.z as f64 / 2.0) - side * (speed - first) / g;
            s.flight.v = side - up * first;
            self.put(i, feet, look);
            self.clients[i].link.send(ToClient::Helm(None));
            return format!("it strikes ahead of you at some {speed:.0} m/s");
        }
        if let Some(to) = to.flatten() {
            let (cells, at) = (b.cells.clone(), b.pos);
            let unit = s.chests.iter().position(|c| ship::is_air(b.cell(c.0)));
            let Some(all) = trip(&self.world, &cells, near, to, s.craft.orbit) else { return "that ship does not get there".into() };
            // (a minute out, with a tank of air)
            let off = self.world.to_inertial(at) - self.world.pose(near, self.world.time).centre;
            let s = &mut self.ships[k];
            (s.to, s.cross) = (Some(to as u16), Some(ship::Crossing { from: near as u16, to: to as u16, off, gone: OUT_S.min(all / 4.0), all }));
            s.flight.fuel = s.craft.tank;
            if let Some(n) = unit {
                let tank = ITEMS.named("oxygen tank").expect("an item");
                let left = items::give(&mut s.chests[n].1, Stack::new(tank, 1));
                *self.item_made.entry(tank).or_default() += 1 - left as i64;
            }
            self.sit_helm(i, k);
            return format!("on the way to {}: the down key gets you up", self.world.rows[to].name);
        }
        b.pos = mid + (b.pos - mid).normalize() * (self.world.bodies[near].radius + HIGH);
        let p = b.pos;
        // (going round is a speed against the stars: the ground's turning is taken off)
        let round = (self.world.gravity(p).length() * p.distance(mid)).sqrt() * if what == "orbit" { 1.05 } else { 0.5 };
        let v = ahead * round - self.ship_frame(p);
        let s = &mut self.ships[k];
        s.flight.v = v;
        if what == "hand" {
            s.steer = Some(engine::attitude::Hold::Still);
        }
        self.sit_helm(i, k);
        format!("in flight, {HIGH:.0} m up at {:.0} m/s", v.length())
    }
}
