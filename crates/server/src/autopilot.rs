//! The autopilot's way to another world, flown as real ships go (ADR draft, "Trips go by way of orbits"): up and sideways into an orbit, round to the place to leave from
//! (the side away from the goal, where the burn is cheapest), a burn along the way it goes, the crossing (`engine::transfer`), a burn against its way that lets
//! the goal catch it, some way round, and down. Its burns are the real engines' and the real propellant's; the orbits before the crossing come out of
//! the trip's minutes. From and to a world too small to go round it goes straight up and straight down, as before.
use crate::ships::{left, turning, Ship};
use crate::Server;
use engine::notice::Tone;
use engine::orbit::mu;
use engine::rigid::Rigid;
use engine::same::Same;
use engine::ship::{self, Craft, Crossing, Leg, Mark, Stick};
use engine::transfer::{self, Ends};
use glam::{DQuat, DVec3};

/// How high its orbits are, m over the datum: clear of the air, as low as its climb out of it carries it anyway.
const PARK: f64 = 2500.0;
/// Over this it tips over as it climbs, m over the ground under it, and all the way at the air's end; in air denser than `THIN` it goes straight up, kg/m3.
const TIPS: f64 = 400.0;
const THIN: f64 = 3.0;
/// The share of a trip and the seconds it waits for its place at most, and the least share the crossing keeps.
const WAIT: f64 = 0.5;
const WAIT_S: f64 = 150.0;
const CROSS: f64 = 0.45;
/// The seconds of a trip that the lift-off takes that is in its minutes already, and those from the end of the crossing to where its landing begins.
const LIFT_S: f64 = 20.0;
const TAIL_S: f64 = 30.0;
/// The seconds a burn is given; then the rest of it is taken at once (a heavy ship on weak engines).
const BURN_S: f64 = 45.0;
/// The seconds it goes round before it comes down, and the angle its way in turns round the goal before it is caught there, radians.
const ROUND_S: f64 = 20.0;
const IN: f64 = 2.6;
/// Its engines light once they point within this of the way they burn, radians; the seconds it turns ahead of the burn.
const TRUE: f64 = 0.35;
const TURNS_S: f64 = 10.0;
/// This near the place to leave from, or right over from it, a ship takes off to either side, as the sine of that angle.
const FAR_SIDE: f64 = 0.2;

/// By hand: how far to either side of the best place the burn may be, radians; the share of the speed that may lack once the engines are off, and the
/// angle its way may be off the level then, as a cosine (its computer mends both, at what that costs); the share of a trip the crossing then takes.
const NEAR: f64 = 0.6;
const LACKS: f64 = 0.04;
const LEVEL: f64 = 0.94;
const BY_HAND: f64 = 0.7;

/// Its engines off, whatever its height: only its pull is on it.
const DRIFTS: Stick = Stick { fwd: 0.0, right: 0.0, rise: 0.0, look: DVec3::ZERO, hold: None, burn: Some((DVec3::Z, 0.0)) };

/// What the autopilot is at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Auto {
    pub(super) leg: Leg,
    /// The seconds of this leg and of all since it began, and how high its orbit is to be.
    secs: f64,
    all: f64,
    high: f64,
    /// The seconds to its burn, or till it comes down.
    pub(super) left: f64,
    /// The way its engines are to point.
    pub(super) want: Option<DVec3>,
}

impl Auto {
    pub(super) fn new(leg: Leg, high: f64) -> Auto {
        Auto { leg, secs: 0.0, all: 0.0, high, left: 0.0, want: None }
    }

    fn turn_to(&mut self, leg: Leg) {
        (self.leg, self.secs, self.left) = (leg, 0.0, 0.0);
    }
}

/// How a ship stands to the body it goes round, in that body's axes: from its middle, the way up, its velocity against the stars, and that level.
struct Stand {
    r: f64,
    up: DVec3,
    v: DVec3,
    level: DVec3,
    /// The speed that goes round here.
    round: f64,
    /// The most its engines give, m/s².
    most: f64,
}

impl Server {
    fn stands_to(&self, s: &Ship, p: DVec3, near: usize) -> Stand {
        let w = &self.world;
        let from = p - w.bodies[near].centre;
        let (r, up) = (from.length(), from.normalize_or(DVec3::Z));
        let v = s.flight.v + turning(w, near).cross(from);
        let most = if s.flight.fuel > 0.0 { (s.craft.thrust / (s.craft.dry + s.flight.fuel)).min(ship::HARD) } else { 0.0 };
        Stand { r, up, v, level: v.reject_from(up), round: (mu(w, near) / r).sqrt(), most }
    }

    /// The way from body `a` to `b` at time `t`, in the axes of `a`, and how far that is.
    fn way_to(&self, a: usize, b: usize, t: f64) -> (DVec3, f64) {
        let (x, y) = (self.world.pose(a, t), self.world.pose(b, t));
        let way = y.centre - x.centre;
        (x.rot.inverse() * way.normalize_or(DVec3::X), way.length())
    }

    /// Whether the autopilot takes a ship at `p` over body `near` to another by way of an orbit.
    pub(super) fn orbits(&self, near: usize, p: DVec3) -> bool {
        transfer::rounds(&self.world, near) && self.world.frame_at(p) == near
    }

    /// Ship `s` at `p` over body `near`, `ground` m over what is under it and in air of density `rho`, a tick on its way to body `t`, whose whole trip
    /// takes `trip` seconds: what its engines are to do. When its burn is done its crossing begins (`Ship::cross`).
    pub(super) fn legs(&self, s: &mut Ship, body: &Rigid, (near, t): (usize, usize), (ground, rho): (f64, f64), trip: f64) -> Stick {
        let (w, dt, p) = (&self.world, self.dt, body.pos);
        let high = w.altitude(p);
        let k = self.stands_to(s, p, near);
        let stays = self.path(p, s.flight.v).is_some_and(|o| o.stays());
        let mut a = *s.auto.get_or_insert_with(|| {
            // (one that goes round already waits for its place at once; one cast off up there clears what it was docked at first)
            let round = stays && (k.level.length() / k.round - 1.0).abs() < 0.2;
            Auto::new(if round { Leg::Round } else { Leg::Rise }, if high > ship::LOW { high + if round { 0.0 } else { 300.0 } } else { PARK })
        });
        if s.flight.fuel <= 0.0 && a.leg != Leg::Round {
            return self.gives_up(s);
        }
        a.secs += dt;
        a.all += dt;
        // (pushed out of its orbit, or never quite in one: up again)
        if a.leg == Leg::Round && !stays {
            a.turn_to(Leg::Rise);
        }
        let (way, far) = self.way_to(near, t, w.time + (trip - a.all).max(0.0));
        // (straight up and level: the push that holds it up while it goes slower than round)
        let held = (k.round * k.round - k.level.length_squared()) / k.r;
        // the way round: the one it goes, else the shorter one to the far side
        // (at the far side already every way is as short: it keeps to the one it goes, or it would turn back at each step and never get round)
        let back = (-way).reject_from(k.up);
        let ahead = if k.level.length() > 0.5 * k.round || back.length() < FAR_SIDE && k.level.length() > 1.0 { k.level.normalize() } else { back.try_normalize().unwrap_or(k.up.any_orthonormal_vector()) };
        let stick = match a.leg {
            // (engines that push less than it weighs, of a ship too big to land: its speed across first, borne by the air's end)
            Leg::Rise if s.craft.orbit && k.most < 1.3 * k.round * k.round / k.r && k.level.length() < k.round - 2.0 => {
                let (way, share) = self.catch_burn(s, near, p);
                a.want = way.try_normalize();
                Stick { burn: Some((way, share)), ..Default::default() }
            }
            Leg::Rise if high < ship::LOW => {
                a.want = None;
                let tip = if rho > THIN { 0.0 } else { ((ground - TIPS) / (ship::LOW - TIPS)).clamp(0.0, 1.0) };
                Stick { rise: 1.0, fwd: tip, look: ahead, ..Default::default() }
            }
            Leg::Rise => {
                if clear_of(&k, a.high <= PARK || high > a.high - 150.0) && stays {
                    a.turn_to(Leg::Round);
                }
                let clear = a.high <= PARK || high > a.high - 150.0;
                let climb = ((a.high - high) / 6.0).clamp(-30.0, ship::FASTEST);
                let lift = (climb - k.v.dot(k.up)) + held;
                let up = k.up * lift.clamp(-k.most, k.most);
                let left = (k.most * k.most - up.length_squared()).max(0.0).sqrt();
                let across = if clear { (ahead * k.round - k.level).clamp_length_max(left) } else { DVec3::ZERO };
                let push = up + across;
                // (what slows it on its way up pushes down, by its small thrusters: its nose never goes under the horizon for it)
                a.want = if lift < 0.0 { across } else { push }.try_normalize().or(Some(ahead));
                Stick { burn: Some((push.normalize_or_zero(), push.length() / k.most.max(1e-9))), ..Default::default() }
            }
            Leg::Round => {
                let need = transfer::speed(mu(w, near), k.r, far, way.dot(k.up));
                let turn = transfer::round(k.up, ahead, way);
                // (half the burn before the place, half after; just past it is as good as there)
                let left = (turn * k.r / k.round - 0.5 * (need - k.round).abs() / k.most.max(1e-9)).max(0.0);
                let past = turn > std::f64::consts::TAU - 0.8;
                a.left = if past || left > (WAIT * trip - (a.all - LIFT_S)).min(WAIT_S - a.secs) { 0.0 } else { left };
                a.want = (a.left < TURNS_S).then_some(ahead);
                if a.left <= 0.0 {
                    a.turn_to(Leg::Burn);
                }
                DRIFTS
            }
            _ => {
                let across = way.reject_from(k.up).normalize_or(ahead);
                // (out of the plane it goes round in the goal is reached by turning its way, unless that is most of its speed)
                let go = if across.dot(ahead) > 0.7 { across } else { ahead };
                let more = go * transfer::speed(mu(w, near), k.r, far, way.dot(k.up)) - k.v;
                // (as in `Leg::Rise`: the little left at the burn's end may point down, the nose does not)
                a.want = if more.dot(k.up) < 0.0 { more.reject_from(k.up) } else { more }.try_normalize().or(Some(go));
                let points = a.want.is_none_or(|n| (body.rot * DVec3::Z).dot(n) > TRUE.cos_same());
                if ship::reach(&s.craft, s.flight.fuel) < more.length() {
                    return self.gives_up(s);
                }
                if more.length() <= k.most * dt || a.secs > BURN_S {
                    self.burnt_off(s, p, (near, t), (go, more), (trip + LIFT_S - TAIL_S - a.all).max(trip * CROSS).max(20.0));
                    return DRIFTS;
                }
                Stick { burn: Some((more.normalize(), if points || a.secs > TURNS_S { 1.0 } else { 0.0 })), ..Default::default() }
            }
        };
        s.auto = Some(a);
        stick
    }

    /// Ship `s` has not enough to get there: it lands where it is, as far as what is left goes.
    fn gives_up(&self, s: &mut Ship) -> Stick {
        self.tell_aboard(s, Tone::Care, "ship", "Too little fuel to go on: the trip is off.");
        (s.to, s.landing, s.aim, s.auto) = (None, true, None, None);
        DRIFTS
    }

    /// Ship `s` at `p` off from its orbit round body `near` to `t`, `all` seconds, going level along `go` once `more` is added to its velocity.
    fn burnt_off(&self, s: &mut Ship, p: DVec3, (near, t): (usize, usize), (go, more): (DVec3, DVec3), all: f64) {
        let w = &self.world;
        let share = self.pay(s, more.length());
        s.flight.v += more * share;
        let rot = w.pose(near, w.time).rot;
        let ends = Ends { go: rot * go, ..self.arrival(s, near, t, w.time + all) };
        (s.cross, s.ends, s.auto) = (Some(Crossing { from: near as u16, to: t as u16, off: rot * (p - w.bodies[near].centre), gone: 0.0, all }), Some(ends), None);
    }

    /// What it takes ship `c` weighing `mass` to be caught by body `t` and land there, m/s.
    pub(super) fn arrives(&self, c: &Craft, mass: f64, t: usize) -> f64 {
        let (g, r) = (self.world.surface_g(t), self.world.bodies[t].radius);
        let away = ship::away(g, r);
        away + if self.world.bodies[t].gas || c.orbit { 0.0 } else { ship::sink(c, left(c, mass, away), (g, r), 0.0, ship::CLEAR) }
    }

    /// How ship `s` at `p` gets from its orbit to body `t`, flown by hand or waiting to burn; None where it goes round nothing.
    pub(super) fn mark(&self, s: &Ship, p: DVec3, t: usize) -> Option<Mark> {
        let near = self.world.near(p);
        if near == t || s.cross.is_some() || self.world.altitude(p) < ship::LOW || !self.orbits(near, p) {
            return None;
        }
        let k = self.stands_to(s, p, near);
        let ahead = k.level.try_normalize()?;
        let (way, far) = self.way_to(near, t, self.world.time);
        let turn = transfer::round(k.up, ahead, way);
        // (past the best place it may still burn for a while)
        let there = turn > std::f64::consts::TAU - NEAR;
        // (what it costs where it is, or at the best place of this orbit)
        let place = if there { k.up } else { DQuat::from_axis_angle(k.up.cross(ahead).normalize(), turn) * k.up };
        let more = transfer::speed(mu(&self.world, near), k.r, far, way.dot(place)) - k.level.length();
        // (half the burn before the place, half after)
        let left = if there { 0.0 } else { (turn * k.r / k.level.length().max(1.0) - 0.5 * more.max(0.0) / k.most.max(1e-9)).max(0.0) };
        let enough = ship::reach(&s.craft, s.flight.fuel) >= more.max(0.0) + self.arrives(&s.craft, s.craft.dry + s.flight.fuel, t);
        Some(Mark { to: t as u16, left: left as f32, at: place.as_vec3().to_array(), more: more as f32, enough })
    }

    /// Ship `s`, flown by hand at `p` over body `near` to body `t`, its engines at `burn` of their most: off on its crossing once its own way leads there. What
    /// it is off that way its computer mends, and burns for; what it goes too fast it is braked for as well.
    pub(super) fn thrown(&self, s: &mut Ship, p: DVec3, (near, t): (usize, usize), burn: f64, trip: f64) {
        if self.world.altitude(p) < ship::LOW || !self.orbits(near, p) {
            return;
        }
        let k = self.stands_to(s, p, near);
        let Some(go) = k.level.try_normalize() else { return };
        let (way, far) = self.way_to(near, t, self.world.time);
        if (NEAR..=std::f64::consts::TAU - NEAR).contains(&transfer::round(k.up, go, way)) {
            return;
        }
        let need = transfer::speed(mu(&self.world, near), k.r, far, way.dot(k.up));
        let level = k.level.length() / k.v.length().max(1e-9);
        if level < LEVEL || k.level.length() < need * if burn > 0.0 { 1.0 } else { 1.0 - LACKS } {
            return;
        }
        // (nothing left to mend it with: it goes where it goes)
        if ship::reach(&s.craft, s.flight.fuel) < (go * need - k.v).length() {
            return;
        }
        self.burnt_off(s, p, (near, t), (go, go * need - k.v), (trip * BY_HAND).max(20.0));
    }

    /// Where the way of ship `s` from body `from` to `t` ends at time `at`: beside an orbit that takes it over the place it lands on. A world too small to go
    /// round it comes to from above.
    pub(super) fn arrival(&self, s: &Ship, from: usize, t: usize, at: f64) -> Ends {
        let w = &self.world;
        let here = w.pose(t, at);
        let way = (w.pose(from, at).centre - here.centre).normalize_or(DVec3::X);
        let r = w.bodies[t].radius;
        if !transfer::rounds(w, t) {
            let over = if s.craft.orbit && !w.bodies[t].gas { self.ring(t).1 } else { ship::CLEAR };
            return Ends { go: DVec3::ZERO, to: way * (r + over), came: DVec3::ZERO };
        }
        let round = (mu(w, t) / (r + PARK)).sqrt() / (r + PARK) * ROUND_S;
        let aim = s.aim.filter(|a| a.0 as usize == t).map(|a| here.rot * a.1);
        // (round the way the world turns, when nothing asks for another)
        let east = (here.rot * DVec3::Z).cross(way).try_normalize().unwrap_or(way.any_orthonormal_vector());
        let (side, turn) = match aim {
            Some(d) => {
                let (off, side) = (engine::same::angle(way, d), d.reject_from(way).try_normalize().unwrap_or(east));
                // (its way in comes round behind the world: the place must lie past where it is caught)
                if off - round > IN { (side, off - round) } else { (-side, IN.max((std::f64::consts::TAU - off - round).min(std::f64::consts::PI))) }
            }
            None => (east, IN),
        };
        let (sin, cos) = turn.sin_cos_same();
        let high = if s.craft.orbit { self.ring(t).1.max(PARK) } else { PARK };
        Ends { go: DVec3::ZERO, to: (way * cos + side * sin) * (r + high), came: way * sin - side * cos }
    }

    /// Ship `s` at the end of its crossing, over body `near`: braked until it goes round there, and then `ROUND_S` seconds of that. None: it is done.
    pub(super) fn caught(&self, s: &mut Ship, body: &Rigid, near: usize) -> Option<Stick> {
        let mut a = s.auto?;
        let k = self.stands_to(s, body.pos, near);
        a.secs += self.dt;
        let ahead = k.level.try_normalize().unwrap_or(k.up.any_orthonormal_vector());
        let stick = if a.leg == Leg::Catch {
            let more = ahead * k.round - k.v;
            a.want = more.try_normalize();
            let points = a.want.is_none_or(|n| (body.rot * DVec3::Z).dot(n) > TRUE.cos_same());
            if more.length() <= k.most * self.dt || a.secs > BURN_S || k.most <= 0.0 {
                let share = self.pay(s, more.length());
                s.flight.v += more * share;
                a.turn_to(Leg::Down);
                (a.want, a.left) = (None, ROUND_S);
                s.ends = None;
            }
            Stick { burn: Some((more.normalize_or_zero(), if points || a.secs > TURNS_S { 1.0 } else { 0.0 })), ..Default::default() }
        } else {
            a.left = ROUND_S - a.secs;
            DRIFTS
        };
        // (one that stays up there, or goes on to a berth, is where it is to be)
        let done = a.leg == Leg::Down && (a.left <= 0.0 || !s.landing);
        s.auto = (!done).then_some(a);
        (!done).then_some(stick)
    }

    /// The propellant of ship `s` that a change of speed of `dv` m/s takes, burnt; the share of it that its tanks held.
    fn pay(&self, s: &mut Ship, dv: f64) -> f64 {
        let has = ship::reach(&s.craft, s.flight.fuel);
        let mass = s.craft.dry + s.flight.fuel;
        s.flight.fuel = (s.flight.fuel - mass * (1.0 - (-dv * s.craft.flow / s.craft.thrust.max(1.0)).exp_same())).max(0.0);
        if dv > has { has / dv } else { 1.0 }
    }

    /// The ends of the crossings under way, and of those just done and not caught yet, as saved: each ship's body's id with them.
    pub(super) fn ends_file(&self) -> Vec<(u32, Ends)> {
        self.ships.iter().filter_map(|s| Some((s.body, s.ends?))).collect()
    }

    pub(super) fn load_ends(&mut self, f: &[(u32, Ends)]) {
        // (a damaged save's: straight up and down, as one without)
        let whole = |e: &Ends| e.to.is_finite() && e.to.abs().max_element() < 1e9 && e.to.length() > 1.0 && [e.go, e.came].iter().all(|d| *d == DVec3::ZERO || d.is_normalized());
        for (id, e) in f.iter().filter(|e| whole(&e.1)) {
            if let Some(s) = self.ships.iter_mut().find(|s| s.body == *id) {
                let caught = s.cross.is_none() && e.came != DVec3::ZERO;
                s.ends = Some(*e).filter(|_| s.cross.is_some() || caught);
                s.auto = caught.then(|| Auto::new(Leg::Catch, PARK));
            }
        }
    }
}

/// Whether a ship standing so in its orbit, `there` as high as it is to be, goes as fast as round takes.
fn clear_of(k: &Stand, there: bool) -> bool {
    there && k.level.length() > k.round - 2.0 && k.v.dot(k.up).abs() < 5.0
}

/// Whether body `t` catches a ship in an orbit at the end of its way.
pub(super) fn catches(e: &Option<Ends>) -> bool {
    e.is_some_and(|e| e.came != DVec3::ZERO)
}
