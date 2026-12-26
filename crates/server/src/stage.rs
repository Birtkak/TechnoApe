//! `/stage` ([draft]): a ship put straight into a flight that takes minutes to reach by hand, to look at or to film: over the air on its path, turned by hand,
//! bound for another world just before its burn or on its way there, or falling to its crash. A developer's tool, as `/windmill`.
use super::*;
use crate::ships::trip;
use engine::blocks::{AIR, BLOCKS};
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
/// How far off its place before the station's door it begins, m (from further off a trip of a minute begins first, `ships::NEAR`), how full its tanks are, and what the station's hold for it when there was none yet, kg.
const TO_PORT: f64 = 40.0;
const LOW: f64 = 0.3;
const DEPOT: f64 = 60_000.0;
/// How far before an asteroid one is that drifts at it, m.
const ROCK: f64 = 400.0;
/// How far on its trip one is that is on its way to another world, s.
const OUT_S: f64 = 60.0;

/// Coming in through the air: how high and how fast it begins with somebody in it, and how it crosses the sky of who looks on: how far ahead, how high, m,
/// and how fast, m/s.
const ENTRY: (f64, f64) = (1700.0, 260.0);
const STREAK: (f64, f64, f64) = (260.0, 760.0, 240.0);
/// `/stage arrive` begins this long before the trip's end, s.
const ALMOST_S: f64 = 5.0;
/// A huge ship on its way to breaking up: how far ahead, how high over the ground's datum, m, and how fast, m/s.
const HUGE: (f64, f64, f64) = (330.0, 1280.0, 130.0);

impl Server {
    /// `/stage pad` puts client i (in creative) in the ready-made ship's seat on its pad, `orbit`, `fall` or `hand` in it up there, `entry` as it comes in through the air, `burn`
    /// going round just before the place to burn for the next world, by hand, `auto` the same with the autopilot; `trip` [a world] in one with pods, a garden and a
    /// telescope aboard, on its way there, `arrive` [a world] the same at the end of its trip; `dock` in one that
    /// flies the last way to the space station, its tanks low; `rock` [m/s] in one that drifts at an asteroid; `crash` [m/s] lets one fall ahead of it, `streak` [m/s] burn across its sky, `huge` one too big to land break up there.
    pub(super) fn stage(&mut self, i: usize, what: &str, speed: Option<&str>, changed: &mut Vec<(Block, u16)>) -> String {
        const USAGE: &str = "usage: /stage pad   in a ship ready to lift off; /stage orbit, fall, hand, burn, auto or entry   in a ship high up; /stage dock   just before the space station; /stage rock [m/s]   on its way into an asteroid; /stage trip or arrive [Mars]   on its way there, or almost there; /stage crash or streak [m/s], or huge   one that comes down ahead of you";
        // (the world it goes to: Mars, a trip long enough for all there is to do on it)
        let to = ["trip", "arrive"].contains(&what).then(|| self.world.rows.iter().position(|r| r.name.eq_ignore_ascii_case(speed.unwrap_or("Mars"))));
        if to == Some(None) {
            return USAGE.into();
        }
        let speed = match speed.filter(|_| to.is_none()).map(|s| s.parse::<f64>()) {
            None if what == "streak" => STREAK.2,
            None => HARD,
            Some(Ok(v)) if (1.0..=300.0).contains(&v) => v,
            _ => return USAGE.into(),
        };
        if !["pad", "orbit", "fall", "hand", "burn", "auto", "trip", "arrive", "entry", "rock", "crash", "streak", "huge", "dock"].contains(&what) {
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
        if what == "huge" {
            return self.stage_huge(feet, look);
        }
        // (before the ship is built: over a world that turns slowly no station stands)
        if what == "dock" {
            if self.berth_taken(u32::MAX) {
                return "a ship has the station's door already: fly it off first".into();
            }
            if self.port().is_none() {
                let said = self.dock(self.world.block_at(feet));
                if self.port().is_none() {
                    return said;
                }
                self.space.kept.fuel.insert("chemical".into(), DEPOT);
            }
        }
        let seen = ["crash", "streak"].contains(&what);
        // built as `/structure` builds it, its pilot beside the cockpit; one that is to crash well behind who looks on, or its pad is in the way
        let old = changed.len();
        if seen {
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
        if what == "pad" {
            return "on the pad: tap jump to start the count".into();
        }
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
        if what == "dock" {
            let port = self.world.rigid.get(body).and_then(|b| self.berth(&self.ships[k], b));
            let Some((b, m)) = self.world.rigid.get_mut(body).zip(port) else { return "the ship did not fly".into() };
            (b.pos, b.rot) = (m.off + (m.off - m.at).normalize() * TO_PORT, m.rot);
            let s = &mut self.ships[k];
            (s.flight.v, s.flight.fuel, s.to) = (DVec3::ZERO, s.craft.tank * LOW, Some(ship::STATION));
            self.sit_helm(i, k);
            return "almost at the space station: it docks by itself".into();
        }
        let Some(b) = self.world.rigid.get_mut(body) else { return "the ship did not fly".into() };
        let ahead = phys::tangent(look, up, DVec3::X);
        let s = &mut self.ships[k];
        (s.launch, s.flew) = (Default::default(), true);
        if seen {
            s.pilot = None;
            s.flight.fuel = 0.0;
        }
        if what == "streak" {
            // (from one side to the other, steeply down)
            let way = (ahead.cross(up) * 0.75 - up * 0.65).normalize();
            b.pos = feet + ahead * STREAK.0 + up * STREAK.1 - ahead.cross(up) * 740.0;
            s.flight.v = way * speed;
            self.put(i, feet, look);
            self.clients[i].link.send(ToClient::Helm(None));
            return format!("it crosses the sky ahead of you at {speed:.0} m/s");
        }
        if what == "crash" {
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
            (s.to, s.cross) = (Some(to as u16), Some(ship::Crossing { from: near as u16, to: to as u16, off, gone: if what == "arrive" { all - ALMOST_S } else { OUT_S.min(all / 4.0) }, all }));
            s.flight.fuel = s.craft.tank;
            if let Some(n) = unit {
                let tank = ITEMS.named("oxygen tank").expect("an item");
                let left = items::give(&mut s.chests[n].1, Stack::new(tank, 1));
                *self.item_made.entry(tank).or_default() += 1 - left as i64;
            }
            self.sit_helm(i, k);
            return format!("on the way to {}: the crouch key gets you up", self.world.rows[to].name);
        }
        if what == "rock" {
            let Some((_, way)) = self.before_rock(k, ROCK, speed) else { return "this world has no asteroid belt".into() };
            // (its nose at the rock, upright)
            let up = phys::up(&self.world, self.world.rigid.get(body).map_or(feet, |b| b.pos));
            if let Some(b) = self.world.rigid.get_mut(body) {
                b.rot = DQuat::from_rotation_arc(b.rot * DVec3::Z, up) * b.rot;
                let nose = b.rot * self.ships[k].nose;
                b.rot = (DQuat::from_rotation_arc(nose, way) * b.rot).normalize();
                let at = b.pos;
                self.put(i, at, way);
            }
            self.sit_helm(i, k);
            return format!("an asteroid {ROCK:.0} m ahead, at {speed:.0} m/s");
        }
        let entry = what == "entry";
        b.pos = mid + (b.pos - mid).normalize() * (self.world.bodies[near].radius + if entry { ENTRY.0 } else { HIGH });
        let p = b.pos;
        // (going round is a speed against the stars: the ground's turning is taken off)
        let round = (self.world.gravity(p).length() * p.distance(mid)).sqrt() * if what == "orbit" { 1.05 } else { 0.5 };
        let v = if entry { (ahead * 0.6 - up * 0.8) * ENTRY.1 } else { ahead * round - self.ship_frame(p) };
        let s = &mut self.ships[k];
        s.flight.v = v;
        if what == "hand" {
            s.steer = Some(engine::attitude::Hold::Still);
        }
        self.sit_helm(i, k);
        format!("in flight, {:.0} m up at {:.0} m/s", if entry { ENTRY.0 } else { HIGH }, v.length())
    }

    /// A ship too big to land, its tanks empty, falling into the air ahead of who stands at `feet` and looks `look`.
    fn stage_huge(&mut self, feet: DVec3, look: DVec3) -> String {
        let up = phys::up(&self.world, feet);
        let (ahead, d) = (phys::tangent(look, up, DVec3::X), glam::IVec3::new(110, 25, 18));
        let id = |n: &str| BLOCKS.id(n);
        let (hull, dark, glass, frame) = (id("ship hull"), id("dark ship hull"), id("ship window"), id("titanium plating"));
        // three round rooms on a spine, between them a neck: where it will part
        let cell = |c: glam::IVec3| {
            let (y, z, x) = (c.y as f64 - 12.0, c.z as f64 - 8.5, c.x % 38);
            let wide = if x > 33 { 3.0 } else { 8.5 };
            let off = (y * y + z * z).sqrt();
            let wing = c.x < 24 && (c.z == 8 || c.z == 9) && y.abs() < 12.5 - c.x as f64 * 0.12;
            if (wide - 1.2..wide).contains(&off) || off < wide && [0, 33].contains(&x) {
                if off < wide - 1.2 || x == 0 || x == 33 { frame } else if x % 6 == 3 { dark } else if (-1.0..1.5).contains(&z) && x % 3 == 1 { glass } else { hull }
            } else if wing {
                if c.x % 7 == 0 { dark } else { hull }
            } else {
                AIR
            }
        };
        let mut cells: Vec<u16> = (0..d.x * d.y * d.z).map(|k| cell(glam::IVec3::new(k % d.x, k / d.x % d.y, k / (d.x * d.y)))).collect();
        let helm = glam::IVec3::new(100, 12, 8);
        cells[((helm.z * d.y + helm.y) * d.x + helm.x) as usize] = id("cockpit");
        let craft = ship::Craft { orbit: true, ..ship::Craft::of(&cells) };
        let side = ahead.cross(up);
        // (seen from its side, its nose where it goes)
        let rot = glam::DQuat::from_mat3(&glam::DMat3::from_cols(side, up.cross(side), up));
        let mid = self.world.bodies[self.world.nearest(feet)].centre;
        let from = feet + ahead * HUGE.0 - side * 260.0;
        let at = mid + (from - mid).normalize() * (self.world.bodies[self.world.nearest(feet)].radius + HUGE.1);
        let body = self.world.rigid.spawn(d, cells, at, rot, false);
        self.world.rigid.decks.push(body);
        let Some(b) = self.world.rigid.get_mut(body) else { return "no room".into() };
        b.shape();
        let mut s = ships::Ship::new(b, craft, 0.0, helm, DVec3::X, false);
        (s.doomed, s.flew, s.flight.v) = (true, true, (side * 0.45 - up * 0.9).normalize() * HUGE.2);
        self.ships.push(s);
        "a huge ship with empty tanks falls ahead of you".into()
    }
}
