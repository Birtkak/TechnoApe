//! The rovers (ADR 0627, `engine::rover`) as this client sees them. The one this player drives is stepped here each frame and told to the
//! server; the others are drawn between the last two places the server told, those lashed down in a ship with it. Who sits in one sees from
//! its seat, the look turning along. The walk keys drive and steer, jump brakes, the dig button is the lamps, the crouch key
//! gets out, and sprint takes a craft that swims down.
// shortcut: no light or shadow of a rover's own boxes in the traced scene, as the carts; add it to `proxy` when that is missed
use super::*;
use engine::{boat, depths};
use engine::rover::{self as r, Drive, Order, Seen, Stick};

/// How often the server is told where this player's is, seconds.
const TELL_S: f64 = 0.05;
/// A place told further off than this is there at once, m.
const LEAP: f64 = 6.0;
/// Its lamps' light.
const LAMP: [f32; 3] = [2.2, 2.0, 1.65];
/// The searchlight's of one that dives.
const BEAM: [f32; 3] = [12.5, 14.0, 13.5];
/// How far its motors are heard, m.
const HEARD: f64 = 40.0;
/// The sound of a boat under way, and how far off it is gone, m.
pub(crate) const BOAT: &str = "boat.run";
pub(crate) const BOAT_M: f32 = 60.0;

/// A rover near.
pub(crate) struct Near {
    seen: Seen,
    /// Where it was drawn when it was last told of, and when that was (`App::posed_at`, as the ships: side by side they are drawn at one moment).
    from: Drive,
    at: Instant,
    /// Where it was drawn last frame, how fast it goes now (m/s, drawn), and the metres its wheels rolled.
    last: DVec3,
    speed: f64,
    rolled: f64,
    /// The metres a boat went since it last shed foam.
    wake: f64,
}

/// The rover this player drives.
struct Mine {
    id: u32,
    now: Drive,
    prev: Drive,
    debt: f64,
    lamp: bool,
    put: u8,
    told: Instant,
    /// Metres since its wheels last threw dust.
    dust: f64,
}

#[derive(Default)]
pub(crate) struct Rovers {
    near: std::collections::BTreeMap<u32, Near>,
    mine: Option<Mine>,
    /// Which way the one this player sits in faced last frame; when it last asked out.
    way: Option<DVec3>,
    out: Option<Instant>,
    /// In a gas planet, where the server moves it: when it was last told the keys, and the lamps as this player set them.
    told: Option<Instant>,
    lamp: Option<bool>,
    /// Steered by a film's script (`steer:<left>`).
    film: f64,
    /// The one looked at, and whether at its crate.
    aim: Option<(u32, bool)>,
    /// Which way this player looks.
    look: DVec3,
    /// The liquid looked at with a craft that floats in hand.
    wet: Option<Block>,
}

/// A rover to draw: its body, middle on the ground, axes (left, up, ahead), each wheel's place on its spring (m), how far they rolled and
/// are turned (rad), and whether its lamps are lit.
pub struct Shown {
    /// Which of `engine::rover::KINDS` it is.
    pub kind: u8,
    pub body: usize,
    pub at: DVec3,
    pub axes: [DVec3; 3],
    pub wheels: [f32; 4],
    pub rolled: f32,
    pub steer: f32,
    pub lamp: bool,
}

/// Whether the server moves this craft: one that dives in a gas planet.
fn flown(w: &World, s: &Seen) -> bool {
    r::KINDS[s.kind as usize].hold.is_some() && depths::in_gas(w, s.at.pos)
}

fn row(n: &Near) -> &'static r::Kind {
    &r::KINDS[n.seen.kind as usize]
}

fn between(a: &Drive, b: &Drive, k: f64) -> Drive {
    Drive { pos: a.pos.lerp(b.pos, k), vel: b.vel, fwd: a.fwd.lerp(b.fwd, k).normalize_or(b.fwd), up: a.up.lerp(b.up, k).normalize_or(b.up), steer: a.steer + (b.steer - a.steer) * k, on: b.on }
}

/// Where a look from `eye` along `fwd` meets the craft `d` of kind `k`: how far, and whether on its crate.
fn hit(k: &r::Kind, d: &Drive, eye: DVec3, fwd: DVec3) -> Option<(f64, bool)> {
    let (right, up, ahead) = d.axes();
    let to = |v: DVec3| DVec3::new(v.dot(right), v.dot(up), v.dot(ahead));
    let (o, v) = (to(eye - d.pos), to(fwd));
    let (lo, hi) = (DVec3::new(-k.hull[0], 0.0, -k.hull[2]), DVec3::from(k.hull));
    let (mut near, mut far) = (0.0f64, f64::MAX);
    for i in 0..3 {
        if v[i].abs() < 1e-9 {
            if o[i] < lo[i] || o[i] > hi[i] {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo[i] - o[i]) / v[i], (hi[i] - o[i]) / v[i]);
        (near, far) = (near.max(a.min(b)), far.min(a.max(b)));
    }
    (near <= far).then(|| (near, (o + v * near).z < k.rack))
}

impl App {
    /// What the server told of the rovers (`ToClient::Rovers`).
    pub(crate) fn told_rovers(&mut self, seen: Vec<Seen>, gone: Vec<u32>) {
        let me = Some(self.globe.id);
        for id in gone {
            self.rovers.near.remove(&id);
            self.rovers.mine.take_if(|m| m.id == id);
        }
        for s in seen {
            let was = self.rovers.near.get(&s.id);
            let drawn = was.and_then(|n| self.rover_at(n));
            // (the air of a gas planet carries it some 20 m a tick, and after a late frame it is seconds on)
            let on = s.at.vel.length() * if flown(&self.world, &s) { 2.0 } else { 3.0 / engine::net::TICK_HZ };
            let from = drawn.filter(|d| s.aboard.is_none() && d.pos.distance(s.at.pos) < LEAP + on).unwrap_or(s.at);
            let (last, speed, rolled, wake) = was.map_or((from.pos, 0.0, 0.0, 0.0), |n| (n.last, n.speed, n.rolled, n.wake));
            self.rovers.near.insert(s.id, Near { seen: s, from, at: self.posed_at, last, speed, rolled, wake });
            if s.seats[0] == me && s.aboard.is_none() && !flown(&self.world, &s) {
                if self.rovers.mine.as_ref().is_none_or(|m| m.id != s.id || m.put != s.put) {
                    self.rovers.mine = Some(Mine { id: s.id, now: s.at, prev: s.at, debt: 0.0, lamp: s.lamp, put: s.put, told: Instant::now(), dust: 0.0 });
                }
            } else {
                self.rovers.mine.take_if(|m| m.id == s.id);
            }
        }
    }

    /// Where a rover is drawn now; None in a ship not told of yet.
    fn rover_at(&self, n: &Near) -> Option<Drive> {
        if let Some(m) = self.rovers.mine.as_ref().filter(|m| m.id == n.seen.id) {
            return Some(between(&m.prev, &m.now, (m.debt / phys::DT).min(1.0)));
        }
        if let Some(ship) = n.seen.aboard {
            let s = self.rigid.get(&ship)?;
            let (at, rot) = s.pose(self.posed_at);
            let com = s.body.shape.as_ref().map_or(DVec3::ZERO, |s| s.com);
            return Some(n.seen.at.moved(at + rot * (n.seen.at.pos - com), rot));
        }
        Some(between(&n.from, &n.seen.at, (self.posed_at.duration_since(n.at).as_secs_f64() * engine::net::TICK_HZ).min(1.0)))
    }

    /// Whom this player bumps into, as they are drawn (`engine::bump`; the server's own list is `Server::note_bumps`).
    pub(crate) fn note_bumps(&mut self) {
        use engine::bump::Bump;
        self.world.bumps_me = self.globe.id;
        // (dead, looking on or working a drone it bumps into nobody)
        if self.dead.is_some() || self.spectator || self.avatar.is_some() {
            return self.world.bumps.clear();
        }
        let (now, me, w) = (Instant::now(), self.globe.id, &self.world);
        let near = |p: &DVec3| p.distance_squared(self.me.pos) < 144.0;
        let feet = |o: &engine::net::Player| self.seen.get(&o.id).map_or(DVec3::from_array(o.pos), |s| s.at(now).0);
        let alive = |id: u32| self.seen.get(&id).is_none_or(|s| s.hurt < 255);
        let mut v: Vec<Bump> = self.globe.others.iter().filter(|o| o.id != me && alive(o.id) && self.rover_seat(o.id).is_none()).map(|o| (o.id, feet(o))).filter(|o| near(&o.1)).map(|(id, p)| Bump::player(w, id, p)).collect();
        v.extend(self.rovers.near.values().filter(|n| n.seen.aboard.is_none()).filter_map(|n| Some(Bump::craft(n.seen.id, n.seen.kind, &self.rover_at(n)?))).filter(|b| near(&b.pos)));
        for (id, (a, _, _)) in self.animals.iter().filter(|(id, _)| engine::people::of(**id).is_none()) {
            let Some(p) = self.animal_at(*id, now).filter(near).filter(|_| !self.swimmers.contains(&a.kind)) else { continue };
            v.push(Bump::animal(w, *id, p, self.kinds.get(a.kind as usize).cloned().flatten().map_or(1.0, |k| k.2 as f64)));
        }
        self.world.bumps = v;
    }

    /// The rover this player sits in, and in which seat.
    pub(crate) fn rover_in(&self) -> Option<(u32, usize)> {
        self.seat?;
        self.rover_seat(self.globe.id).map(|(n, k)| (n.seen.id, k))
    }

    fn rover_seat(&self, player: u32) -> Option<(&Near, usize)> {
        self.rovers.near.values().find_map(|n| Some((n, n.seen.seats.iter().position(|s| *s == Some(player))?)))
    }

    /// The seat point, the way ahead and the up of the rover `player` sits in, and whether it drives.
    pub(crate) fn rover_sits(&self, player: u32) -> Option<(DVec3, DVec3, DVec3, bool)> {
        let (n, k) = self.rover_seat(player)?;
        let d = self.rover_at(n)?;
        Some((d.point(row(n).seats[k]), d.axes().2, d.up, k == 0))
    }

    /// Each frame: this player's rover driven on by the keys and told to the server; the player where its seat is drawn, its look
    /// turned as far as the rover turned.
    pub(crate) fn rover_ride(&mut self, dt: f64) {
        let Some((id, _)) = self.rover_in() else {
            (self.rovers.mine, self.rovers.way, self.rovers.out, self.rovers.lamp) = (None, None, None, None);
            return;
        };
        let k = |a: Act| self.settings.held(&self.keys, a) as i32 as f64;
        let still = self.menu.is_some() || self.typing.is_some();
        let empty = self.rovers.near.get(&id).is_some_and(|n| n.seen.empty);
        let row = self.rovers.near.get(&id).map_or(&r::KINDS[0], row);
        // (in a menu a boat holds its brake while a hurricane would take it along)
        let blown = still && row.floats && self.rovers.near.get(&id).and_then(|n| self.rover_at(n)).is_some_and(|d| engine::hurricane::wind(&self.world, d.pos) != DVec3::ZERO);
        let stick = if still { Stick { brake: blown, ..Stick::default() } } else { Stick { go: k(Act::Forward) - k(Act::Back) + self.act_walk as i32 as f64, left: k(Act::Left) - k(Act::Right) + self.rovers.film, rise: k(Act::Jump) + self.act_jump as i32 as f64 - self.settings.sinks(&self.keys, true) as i32 as f64, brake: self.settings.held(&self.keys, Act::Jump) || self.act_jump, empty } };
        if let Some(n) = self.rovers.near.get(&id).filter(|n| flown(&self.world, &n.seen) && n.seen.seats[0] == Some(self.globe.id)) {
            self.rovers.mine = None;
            let lamp = self.rovers.lamp.unwrap_or(n.seen.lamp);
            if self.rovers.told.is_none_or(|t| t.elapsed().as_secs_f64() >= TELL_S) {
                self.rovers.told = Some(Instant::now());
                let part = |x: f64| (x.clamp(-1.0, 1.0) * 100.0) as i8;
                self.link.send(ToServer::Rover(Order::Steer { id, go: part(stick.go), left: part(stick.left), rise: part(stick.rise), lamp }));
            }
        }
        let (mut knock, mut dust) = (None, None);
        let kind = self.rovers.near.get(&id).map_or(0, |n| n.seen.kind);
        if let Some(m) = self.rovers.mine.as_mut().filter(|m| self.world.loaded(self.world.block_at(m.now.pos).body as usize)) {
            m.debt += dt.min(0.1);
            while m.debt >= phys::DT {
                m.debt -= phys::DT;
                m.prev = m.now;
                let up = phys::up(&self.world, m.now.pos);
                let (fell, flew) = (-m.now.vel.dot(up), !m.now.on);
                let struck = (row.step)(&self.world, &mut m.now, stick, phys::DT).1;
                let struck = struck.max(engine::bump::halt(&self.world, m.id, kind, &m.prev, &mut m.now, phys::DT));
                let hard = struck.max(if flew && m.now.on { fell } else { 0.0 });
                if hard > 1.5 {
                    knock = Some(hard);
                }
                if m.now.on && row.rolls {
                    m.dust += m.now.speed().abs() * phys::DT;
                }
            }
            // (dust off the back wheels, a puff every metre or so, only at some speed)
            if m.dust > 1.2 {
                m.dust = 0.0;
                dust = (m.now.speed().abs() > 4.0).then(|| [-1.0, 1.0].map(|s| m.now.point([s * r::TRACK, 0.05, -r::BASE * m.now.speed().signum()])));
            }
            if m.told.elapsed().as_secs_f64() >= TELL_S {
                m.told = Instant::now();
                self.link.send(ToServer::Rover(Order::Drive { id, at: m.now, lamp: m.lamp, up: stick.rise > 0.0 }));
            }
        }
        let Some((seat, way, _, _)) = self.rover_sits(self.globe.id) else { return };
        if let Some(hard) = knock {
            self.audio.play("rover.knock", Some(seat), (hard / 8.0).clamp(0.15, 1.0) as f32, 1.0, true);
        }
        for p in dust.into_iter().flatten() {
            self.wheel_dust(p);
        }
        let up = phys::up(&self.world, seat);
        let way = way.reject_from(up).normalize_or_zero();
        let was = self.rovers.way.replace(way).unwrap_or_else(|| {
            // (just got in: the look goes ahead)
            self.pitch = -0.1;
            phys::tangent(self.me.fwd, up, self.me.fwd)
        });
        self.turn += was.cross(way).dot(up).atan2(was.dot(way));
        // (nowhere to stand up to: the server puts who leaves beside it)
        (self.me.pos, self.prev, self.smooth, self.seat) = (seat, seat, DVec3::ZERO, Some((seat, DVec3::INFINITY)));
        self.seat_told = self.seat;
    }

    /// Asks the server to let this player out, not more often than twice a second.
    pub(crate) fn rover_out(&mut self) {
        if self.rovers.out.is_none_or(|t| t.elapsed().as_secs_f64() > 0.5) {
            self.rovers.out = Some(Instant::now());
            self.link.send(ToServer::Rover(Order::Leave));
        }
    }

    /// Whether this player sits in a craft that dives.
    pub(crate) fn dives(&self) -> bool {
        self.rover_in().and_then(|m| self.rovers.near.get(&m.0)).is_some_and(|n| row(n).hold.is_some())
    }

    /// The buttons in a rover, or on one looked at, or with one in hand (`put`: the uses that go first have passed); false: not its.
    pub(crate) fn rover_act(&mut self, a: &str) -> bool {
        if self.menu.is_some() || self.typing.is_some() {
            return false;
        }
        if let Some(x) = a.strip_prefix("steer:").and_then(|x| x.parse().ok()) {
            self.rovers.film = x;
            return true;
        }
        if self.rover_in().is_some() {
            match a {
                // (a diving craft's claws take what grows down there)
                "L" if self.aim_thing.is_some() => {
                    if let Some((b, _)) = self.aim_thing {
                        self.take(b);
                    }
                }
                "L" => {
                    if let Some(m) = self.rovers.mine.as_mut() {
                        m.lamp = !m.lamp;
                    } else if let Some(n) = self.rover_in().filter(|r| r.1 == 0).and_then(|r| self.rovers.near.get(&r.0)) {
                        self.rovers.lamp = Some(!self.rovers.lamp.unwrap_or(n.seen.lamp));
                    }
                }
                "R" | "l" | "r" | "b" | "q" | "fly" => {}
                _ => return false,
            }
            return true;
        }
        // (one that dives in hand, over nothing but a gas planet: let go into the air ahead)
        if a == "R" && self.rovers.aim.is_none() && self.rover_launches() {
            if self.hand_sent != Some(self.slot) {
                self.link.send(ToServer::Hand(self.slot as u8));
                self.hand_sent = Some(self.slot);
            }
            self.link.send(ToServer::Rover(Order::Launch { fwd: self.rovers.look }));
            self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Place);
            return true;
        }
        let (Some((id, crate_)), "L" | "R") = (self.rovers.aim, a) else { return false };
        self.link.send(ToServer::Rover(if a == "L" { Order::Take(id) } else if crate_ { Order::Open(id) } else { Order::Ride(id) }));
        self.swung(self.start.elapsed().as_secs_f64(), if a == "L" { engine::hand::Swing::Strike } else { engine::hand::Swing::Place });
        true
    }

    /// Whether the craft in hand is one that dives, and this player in a gas planet's air.
    fn rover_launches(&self) -> bool {
        let kind = self.inv.get(self.slot).copied().flatten().and_then(|s| r::kind_of(s.item));
        let open = self.aim.is_none() && self.aim_body.is_none() && self.aim_thing.is_none();
        open && self.dead.is_none() && !self.hammer && self.seat.is_none() && kind.is_some_and(|k| r::KINDS[k as usize].hold.is_some()) && depths::in_gas(&self.world, self.me.pos)
    }

    /// Each frame: the rover looked at within reach, nothing before it.
    pub(crate) fn rover_aimed(&mut self, eye: DVec3, fwd: DVec3, idle: bool) {
        let before = self.aim.map_or(f64::MAX, |(b, _)| self.world.block_centre(b).distance(eye) - 0.5);
        let aim = if idle || self.hammer && self.creative {
            None
        } else {
            let hits = self.rovers.near.values().filter_map(|n| {
                let d = self.rover_at(n)?;
                let (t, c) = hit(row(n), &d, eye, fwd)?;
                // (one that hangs on a ship from farther, and by where both are drawn)
                let hangs = n.seen.aboard.is_some() && row(n).hold.is_some();
                let reach = if hangs { depths::REACH } else { engine::items::BENCH_REACH };
                (t < before.min(reach) && (hangs || d.pos.distance(self.me.pos) <= reach)).then_some((t, n.seen.id, c))
            });
            hits.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| (x.1, x.2))
        };
        self.rovers.aim = aim;
        self.rovers.look = fwd;
        // (with one that floats in hand: the liquid looked at)
        let floats = !idle && self.inv.get(self.slot).copied().flatten().and_then(|s| r::kind_of(s.item)).is_some_and(|k| r::KINDS[k as usize].floats);
        self.rovers.wet = if floats { r::liquid_aimed(&self.world, eye, fwd, engine::items::BENCH_REACH + 1.0) } else { None };
    }

    /// What is written over the rover looked at.
    pub(crate) fn rover_name(&self) -> Option<String> {
        let (id, crate_) = self.rovers.aim?;
        let n = self.rovers.near.get(&id)?;
        let name = row(n).name;
        Some(if crate_ { format!("{name}'s crate") } else { format!("{name}, battery {}%", n.seen.battery) })
    }

    /// What kind of craft rover `id` is, by name.
    pub(crate) fn rover_named(&self, id: u32) -> Option<&'static str> {
        self.rovers.near.get(&id).map(|n| row(n).name)
    }

    /// The block looked at with a rover in hand: it goes on it.
    pub(crate) fn rover_goes(&self) -> Option<Block> {
        let kind = r::kind_of(self.inv.get(self.slot).copied().flatten()?.item).filter(|_| self.dead.is_none() && !self.hammer)?;
        let reach = engine::items::BENCH_REACH + 1.0;
        let hit = self.rovers.wet.filter(|_| r::KINDS[kind as usize].floats).or(self.aim.map(|a| a.0))?;
        (self.world.block_centre(hit).distance(self.me.pos) <= reach).then_some(hit)
    }

    /// The rover in hand put on the block `b`.
    pub(crate) fn put_rover(&mut self, b: Block) {
        // (the slot in hand first, as a strike's)
        if self.hand_sent != Some(self.slot) {
            self.link.send(ToServer::Hand(self.slot as u8));
            self.hand_sent = Some(self.slot);
        }
        self.link.send(ToServer::Strike(b));
        self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Place);
    }

    /// A picture's craft (`run=stand craft=<item>,<m ahead>`): lying there as it does after two seconds at rest;
    /// with `,<share of full power>` behind it going round and round there.
    pub(crate) fn film_craft(&mut self, eye: &Pose, dt: f64) {
        let Some((name, far)) = self.args.0.get("craft").and_then(|c| c.split_once(',')).map(|(n, m)| (n.to_string(), m.split(',').filter_map(|m| m.parse::<f64>().ok()).collect::<Vec<_>>())) else { return };
        let (Some(&far), go) = (far.first(), far.get(1).copied().unwrap_or(0.0)) else { return };
        let Some(kind) = r::KINDS.iter().position(|k| k.item == name) else { return };
        if let Some(n) = self.rovers.near.get_mut(&1).filter(|n| go != 0.0 && n.last.distance(eye.pos) < WAKE_M) {
            for _ in 0..(dt * 60.0).ceil() as usize {
                (r::KINDS[kind].step)(&self.world, &mut n.seen.at, Stick { go, left: 1.0, ..Stick::default() }, dt / (dt * 60.0).ceil());
            }
            (n.from, n.at) = (n.seen.at, Instant::now());
            return;
        }
        let up = phys::up(&self.world, eye.pos);
        let ahead = phys::tangent(eye.fwd, up, eye.fwd);
        let body = &self.world.bodies[self.world.frame_at(eye.pos)];
        let d = (eye.pos + ahead * far - body.centre).normalize();
        // (on the ground there, or on the liquid over it)
        let at = body.centre + d * body.height(d);
        let top = body.lakes.map_or(0.0, |l| body.layer_r(l.0) + self.world.heave(self.world.frame_at(eye.pos), d));
        let at = body.centre + d * (at - body.centre).length().max(top);
        let nose = (ahead + ahead.cross(up) * 0.9).normalize();
        let Some(mut now) = (r::KINDS[kind].put)(&self.world, at, nose) else { return };
        for _ in 0..120 {
            (r::KINDS[kind].step)(&self.world, &mut now, Stick::default(), 1.0 / 60.0);
        }
        let seen = Seen { id: 1, kind: kind as u8, at: now, seats: [None; 2], battery: 100, empty: false, filling: false, lamp: true, strain: 0, put: 0, aboard: None };
        self.rovers.near.insert(1, Near { seen, from: now, at: Instant::now(), last: now.pos, speed: 0.0, rolled: 0.0, wake: 0.0 });
    }

    /// The rovers to draw (`Models::rovers`) for a view from `eye`, their wheels rolled on by the way they went since the last frame.
    pub(crate) fn rovers_shown(&mut self, eye: DVec3, dt: f64) -> Vec<Shown> {
        let mut near = std::mem::take(&mut self.rovers.near);
        self.rovers.near = Default::default();
        let mut out = Vec::new();
        for n in near.values_mut() {
            let Some(d) = self.rover_at(n) else { continue };
            let (right, up, ahead) = d.axes();
            let went = d.pos - n.last;
            n.last = d.pos;
            // (in a gas planet by its own way through the air)
            let went = if flown(&self.world, &n.seen) { depths::own(&self.world, &n.seen.at) * dt } else { went };
            let went = if went.length() > LEAP || n.seen.aboard.is_some() { 0.0 } else { went.dot(ahead) };
            n.rolled += went;
            n.speed += (went / dt.max(1e-3) - n.speed) * (dt * 8.0).min(1.0);
            if row(n).floats && row(n).hold.is_none() && n.seen.aboard.is_none() && d.pos.distance(eye) < WAKE_M && sheds(&mut n.wake, went, n.speed) {
                self.wake(&d, n.speed);
            }
            let mine = self.rovers.mine.as_ref().filter(|m| m.id == n.seen.id);
            out.push(Shown {
                kind: n.seen.kind,
                body: self.world.frame_at(d.pos),
                at: d.pos,
                axes: [-right, up, ahead],
                wheels: if n.seen.aboard.is_some() || !row(n).rolls { [0.0; 4] } else { r::wheels(&self.world, &d).map(|h| h as f32) },
                rolled: (n.rolled / r::WHEEL).rem_euclid(std::f64::consts::TAU) as f32,
                steer: d.steer as f32,
                lamp: mine.map_or(n.seen.lamp, |m| m.lamp),
            });
        }
        self.rovers.near = near;
        out.extend(self.film_dive());
        out
    }

    /// The foam a boat at `d` going `speed` m/s leaves on the liquid it lies in, off either side of its stern, and at speed the drops off its bow.
    fn wake(&mut self, d: &Drive, speed: f64) {
        let up = d.axes().1;
        let body = self.world.frame_at(d.pos);
        let c = self.world.bodies[body].centre;
        for (name, off, v) in trails(d.axes(), speed) {
            // (its keel hangs in the liquid, so a point a hand over it is under the surface)
            // shortcut: foam lies still where the swell was as it was shed; move it with `World::heave` when that shows in Titan's storms
            let p = d.pos + off + up * 0.1;
            let Some((r, kind)) = self.world.fluid_surface(p) else { continue };
            let r = r + 0.03;
            let p = (p - c).normalize() * r;
            let of = if engine::fluids::FLUIDS.kind("methane") == Some(kind) { [name, "methane.wake", "methane.bow spray"][1 + usize::from(name != "wake")] } else { name };
            self.fx.play_named(of, &crate::fx::At::point(body as u16, p, v, r));
        }
    }

    /// A film's diving craft (`craft=ahead,right,up;..`, as `path=` from where the eye stands at the start), its lamps lit.
    fn film_dive(&self) -> Option<Shown> {
        let spec = self.args.s("craft", "");
        let s = crate::bench::move_share(self.world.time - self.time0, self.args.get("warmup", 0.0), self.args.get("length", 1.0), self.args.get("ease", 0) == 1);
        crate::ocean::way(&spec, s)?;
        let (from, ahead, up) = crate::bench::stand_from(&self.args, &self.world);
        let side = ahead.cross(up);
        let at = |s: f64| crate::ocean::way(&spec, s).map_or(from, |p| from + ahead * p.x + side * p.y + up * p.z);
        let fwd = (at(s + 0.01) - at(s - 0.01)).normalize_or(ahead);
        // (it noses down no steeper than one that is driven)
        let fwd = (fwd - up * (fwd.dot(up) * 0.6)).normalize_or(ahead);
        let right = fwd.cross(up).normalize_or(side);
        Some(Shown { kind: self.args.get("craft_kind", 3), body: self.args.get("body", 0), at: at(s), axes: [-right, right.cross(fwd), fwd], wheels: [0.0; 4], rolled: 0.0, steer: 0.0, lamp: true })
    }

    /// The light of the rovers' lamps, ahead of each and short of a wall.
    pub(crate) fn rover_lamps(&self) -> Vec<(u16, DVec3, [f32; 3])> {
        let lit = self.models.rovers.iter().filter(|s| s.lamp && s.body < self.world.bodies.len());
        lit.map(|s| {
            let at = |d: f64| s.at + s.axes[1] * 0.9 + s.axes[2] * (r::LONG + d);
            let open = |d: &f64| !BLOCKS.solid(self.world.block(self.world.block_at(at(*d))));
            (s.body as u16, at([2.5, 1.5, 0.7].into_iter().find(open).unwrap_or(0.1)), LAMP)
        }).collect()
    }

    /// The searchlights of the lit ones that dive: from where, whither and their light.
    pub(crate) fn rover_beams(&self) -> Vec<(DVec3, DVec3, [f32; 3])> {
        let lit = self.models.rovers.iter().filter(|s| s.lamp && s.body < self.world.bodies.len() && r::KINDS[s.kind as usize].floats);
        lit.map(|s| (s.at + s.axes[1] * 0.9 + s.axes[2] * (r::LONG * 0.5 + 0.3), (s.axes[2] - s.axes[1] * 0.16).normalize(), BEAM)).collect()
    }

    /// How deep the hull of rover `id` holds, m of Europa's sea; none of one that does not dive.
    pub(crate) fn rover_holds(&self, id: u32) -> Option<f64> {
        self.rovers.near.get(&id).and_then(|n| row(n).hold)
    }

    /// How loud the rovers' motors are at `ear`, `air` the share of sound the air carries: one's own is felt through its seat.
    pub(crate) fn rover_hum(&self, ear: DVec3, air: f32) -> f32 {
        let mine = self.rover_in().map(|m| m.0);
        let one = |n: &Near| {
            if row(n).floats && row(n).hold.is_none() {
                return 0.0; // (a boat: `boats_heard`)
            }
            let far = (1.0 - n.last.distance(ear) / HEARD).max(0.0) as f32;
            let pace = (n.speed.abs() / row(n).fast).min(1.0) as f32;
            pace.sqrt() * far * far * if mine == Some(n.seen.id) { air.max(0.5) } else { air }
        };
        self.rovers.near.values().map(one).fold(0.0, f32::max)
    }

    /// The share of its full speed that the boat this player sits in makes; 0 in none.
    pub(crate) fn boat_pace(&self) -> f32 {
        let mine = self.rover_in().and_then(|m| self.rovers.near.get(&m.0));
        mine.filter(|n| row(n).floats && row(n).hold.is_none()).map_or(0.0, |n| (n.speed.abs() / row(n).fast).min(1.0) as f32)
    }

    /// The boats under way round `ear`: the water along each hull and its motor, louder the faster it goes.
    pub(crate) fn boats_heard(&self, ear: DVec3, hall: &mut crate::models::Hall) {
        for n in self.rovers.near.values().filter(|n| row(n).floats && row(n).hold.is_none()) {
            let pace = (n.speed.abs() / row(n).fast).min(1.0) as f32;
            hall.add_at(BOAT, n.last - ear, BOAT_M, pace);
        }
    }
}

/// How far off a boat's wake is drawn, m, and the speeds it leaves one and throws drops from, m/s.
const WAKE_M: f64 = 96.0;
const WAKES: f64 = 1.0;
const SPRAYS: f64 = 5.0;

/// What a boat with these axes (right, up, ahead) sheds at `speed` m/s: the effect, where from its middle, and how it moves. Foam off either side
/// of the end it leaves behind, drifting apart; drops off the end it goes to.
fn trails((right, up, ahead): (DVec3, DVec3, DVec3), speed: f64) -> Vec<(&'static str, DVec3, DVec3)> {
    let (way, fast) = (speed.signum(), speed.abs());
    let mut out = Vec::new();
    for side in [-1.0, 1.0] {
        let from = |along: f64| ahead * (along * boat::LONG * way) + right * (side * boat::WIDE * 0.8);
        out.push(("wake", from(-0.95), right * (side * (0.3 + fast * 0.06))));
        if fast > SPRAYS {
            out.push(("bow spray", from(0.7), right * (side * fast * 0.16) + ahead * (speed * 0.5) + up * (fast * 0.12)));
        }
    }
    out
}

/// Whether a boat that went `went` m on at `speed` m/s sheds foam now, `run` the metres since it last did: each half metre, and no more than
/// twenty times a second.
fn sheds(run: &mut f64, went: f64, speed: f64) -> bool {
    *run += went.abs();
    if speed.abs() < WAKES || *run < (speed.abs() * 0.05).max(0.5) {
        return false;
    }
    *run = 0.0;
    true
}

/// How wide that dial is.
const DIAL_W: f32 = 384.0;
/// And how far its top stands over the foot of the view.
const DIAL_UP: f32 = 194.0;
/// What is said over it when the battery is empty: on wheels, afloat.
const EMPTY: [&str; 2] = ["It still crawls. The sun fills it, or a rover charger.", "It drops its ballast and rises. A rover charger fills it."];

/// What stands beside the battery of a craft with `battery` percent of `range` m left: how far it still goes, and how fast it goes now (`speed`
/// m/s, back or ahead).
fn dial(battery: u8, range: f64, empty: bool, filling: bool, speed: f64) -> [String; 2] {
    let left = match () {
        _ if empty => "Empty".to_string(),
        _ if filling => format!("{:.1} km +", range * f64::from(battery) / 100_000.0),
        _ => format!("{:.1} km left", range * f64::from(battery) / 100_000.0),
    };
    // (its wheels creep on a slope: that is no speed)
    let pace = if speed.abs() < 0.2 { 0.0 } else { speed.abs() * 3.6 };
    [left, format!("{pace:.0} km/h")]
}

/// How far a craft of kind `k` goes on a full battery, m: in a gas planet the way costs it less.
fn range(k: &r::Kind, gas: bool) -> f64 {
    if gas { k.range / depths::GAS_PAYS } else { k.range }
}

/// How fast a craft of kind `k` going `vel` goes for its dial, m/s: one that dives also up and down.
fn pace(k: &r::Kind, vel: DVec3, fwd: DVec3) -> f64 {
    if k.hold.is_some() { vel.length() } else { vel.dot(fwd) }
}

/// Where the dial begins across a view `w` wide and how far over its foot it ends, with the line over it when the battery is `empty`.
fn dial_at(w: f32, empty: bool) -> (f32, f32) {
    if empty { ((w - DIAL_W.max(EMPTY.map(hud::text_width).into_iter().fold(0.0, f32::max))) / 2.0, DIAL_UP + 20.0) } else { ((w - DIAL_W) / 2.0, DIAL_UP) }
}

impl App {
    /// That for the craft this player sits in: the cards and the chat at the left stand over it.
    pub(crate) fn dial_box(&self, w: f32) -> Option<(f32, f32)> {
        let (id, _) = self.rover_in()?;
        self.rovers.near.get(&id).map(|n| dial_at(w, n.seen.empty))
    }
}

/// Its battery, how far that goes and its speed over the hotbar while this player sits in one (its keys stand at the left: `modes`).
pub(crate) fn draw(app: &App, paint: &mut hud::Paint) {
    let Some((id, _)) = app.rover_in() else { return };
    let Some(n) = app.rovers.near.get(&id) else { return };
    let (w, cx) = (DIAL_W, paint.w / 2.0);
    let (x, y) = (cx - w / 2.0, paint.h - DIAL_UP);
    let left = n.seen.battery as f32 / 100.0;
    let low = left < 0.15;
    hud::glass(paint, x, y, w, 26.0);
    // a battery: its case, its pole and what is in it
    let (bx, by, bw, bh) = (x + 10.0, y + 7.0, 104.0, 12.0);
    paint.rect(bx, by, bw, bh, [0.10, 0.14, 0.19, 0.95], 0);
    paint.rect(bx + bw, by + 3.0, 3.0, bh - 6.0, [0.6, 0.68, 0.75, 0.9], 0);
    let ink = if low { [0.95, 0.36, 0.26, 1.0] } else { [0.36, 0.85, 0.48, 1.0] };
    paint.rect(bx + 1.0, by + 1.0, (bw - 2.0) * left, bh - 2.0, ink, 0);
    // (as its driver steers it here; what another drives as the server told it, which comes in steps too uneven to measure)
    let gas = flown(&app.world, &n.seen);
    let at = app.rovers.mine.as_ref().filter(|m| m.id == id && !gas).map_or(n.seen.at, |m| m.now);
    let vel = if gas { depths::own(&app.world, &at) } else { at.vel };
    let [far, pace] = dial(n.seen.battery, range(row(n), gas), n.seen.empty, n.seen.filling, pace(row(n), vel, at.axes().2));
    paint.text_px(bx + bw + 14.0, y + 8.0, &far, [0.92, 0.96, 1.0, 1.0], hud::SMALL);
    paint.text_px(x + w - 10.0 - hud::text_width(&pace), y + 8.0, &pace, [0.92, 0.96, 1.0, 1.0], hud::SMALL);
    let mid = |paint: &mut hud::Paint, y: f32, s: &str, c: [f32; 4]| paint.text_px(cx - hud::text_width(s) / 2.0, y, s, c, hud::SMALL);
    if n.seen.empty {
        mid(paint, y - 20.0, EMPTY[row(n).floats as usize], [1.0, 0.85, 0.7, 0.95]);
    }
    if let Some(hold) = row(n).hold {
        depth_gauge(app, paint, hold, n.seen.strain as f32 / 100.0);
    }
}

/// The gauge's height and its pane on a screen of `w` x `h`: left, top, right and foot.
const GAUGE_H: f32 = 190.0;
pub(crate) fn gauge(w: f32, h: f32) -> [f32; 4] {
    let (x, y) = (w / 2.0 - 268.0, h / 2.0 - GAUGE_H / 2.0 - 26.0);
    [x, y, x + 86.0, y + GAUGE_H + 38.0]
}

/// How deep a diving craft is on a scale of what its hull holds, left of the middle: green, amber where it creaks, red and blinking past it.
fn depth_gauge(app: &App, paint: &mut hud::Paint, hold: f64, strain: f32) {
    let p = depths::press(&app.world, app.me.pos + engine::phys::up(&app.world, app.me.pos) * 0.5, hold);
    let p = p.unwrap_or(depths::Press { depth: 0.0, hold, creaks: hold * depths::CREAKS, gives: hold, gas: None });
    let (depth, hold, creaks) = (p.depth.max(0.0), p.hold, p.creaks);
    let pane = gauge(paint.w, paint.h);
    let (x, y, h) = (pane[0] + 8.0, pane[1] + 26.0, GAUGE_H);
    // (the strongest hulls go deeper than any place there is: their scale ends at the floor of the deepest trench, or at the planet's bed)
    let most = (hold * 1.25).min(p.gas.map_or(depths::DEEPEST, |g| g.0));
    let at = |d: f64| y + h * (d / most).clamp(0.0, 1.0) as f32;
    hud::glass(paint, pane[0], pane[1], pane[2] - pane[0], pane[3] - pane[1]);
    paint.rect(x, y, 6.0, h, [0.10, 0.14, 0.19, 0.95], 0);
    paint.rect(x, y, 6.0, at(creaks) - y, [0.20, 0.52, 0.46, 0.9], 0);
    if hold < most {
        paint.rect(x, at(creaks), 6.0, at(hold) - at(creaks), [0.86, 0.62, 0.20, 0.95], 0);
        paint.rect(x, at(hold), 6.0, y + h - at(hold), [0.80, 0.20, 0.16, 0.95], 0);
        paint.text_px(x + 14.0, at(hold) - 5.0, &format!("{hold:.0}"), [0.95, 0.55, 0.45, 0.95], hud::SMALL);
    }
    let blink = depth <= hold || app.start.elapsed().as_millis() / 250 % 2 == 0;
    let ink = if depth > hold { [1.0, 0.34, 0.26, 1.0] } else if depth > creaks { [1.0, 0.80, 0.38, 1.0] } else { [0.92, 0.96, 1.0, 1.0] };
    paint.rect(x - 3.0, at(depth) - 1.0, 12.0, 3.0, ink, 0);
    if blink {
        paint.text_px(x, y - 19.0, &format!("{depth:.0} m deep"), ink, hud::SMALL);
    }
    if depth > hold {
        let s = if strain > 0.5 { "The hull is giving way! Go up" } else { "Too deep for this hull. Go up" };
        paint.text_px(paint.w / 2.0 - hud::text_width(s) / 2.0, paint.h / 2.0 + 60.0, s, ink, hud::SMALL);
    }
}

#[test]
fn a_crafts_dial_says_how_far_and_how_fast() {
    assert_eq!(dial(100, 12_000.0, false, false, 0.0), ["12.0 km left", "0 km/h"]);
    assert_eq!(dial(50, 12_000.0, false, true, -5.0), ["6.0 km +", "18 km/h"]);
    assert_eq!(dial(0, 12_000.0, true, false, 0.1), ["Empty", "0 km/h"]);
    // a diver sinking straight down goes at a speed, a rover falling does not drive
    let kind = |dives: bool| r::KINDS.iter().find(|k| k.hold.is_some() == dives).unwrap();
    let down = DVec3::new(3.0, 0.0, -4.0);
    assert_eq!((pace(kind(true), down, DVec3::X), pace(kind(false), down, DVec3::X)), (5.0, 3.0));
    assert_eq!(range(kind(true), true).round(), kind(true).range * 10.0, "through gas ten times as far");
    assert_eq!(range(kind(true), false), kind(true).range);
    // cards end over it where it reaches under them, with its line when it is empty too
    let (x, up) = dial_at(1024.0, false);
    assert!(crate::notices::clear_of(Some((x, up)), crate::notices::card_right()) > DIAL_UP);
    assert!(dial_at(1024.0, true).0 < x && dial_at(1024.0, true).1 > up);
    // (the widest of every kind stand apart on it)
    for k in r::KINDS.iter() {
        let [far, pace] = dial(100, range(k, k.hold.is_some()), false, false, k.fast * 1.5);
        assert!(10.0 + 104.0 + 14.0 + hud::text_width(&far) + 12.0 + hud::text_width(&pace) + 10.0 <= DIAL_W, "{far}, {pace}");
    }
}

#[test]
fn the_look_finds_a_rover_and_its_crate() {
    let d = Drive { pos: DVec3::ZERO, vel: DVec3::ZERO, fwd: DVec3::X, up: DVec3::Z, steer: 0.0, on: true };
    let eye = DVec3::new(0.8, 3.0, 1.4);
    let (t, c) = hit(&r::KINDS[0], &d, eye, DVec3::new(0.0, -1.0, -0.2).normalize()).expect("from the side at its nose");
    assert!((2.0..2.3).contains(&t) && !c);
    let behind = DVec3::new(-3.5, 0.0, 1.4);
    assert_eq!(hit(&r::KINDS[0], &d, behind, DVec3::new(1.0, 0.0, -0.2).normalize()).map(|h| h.1), Some(true), "its crate from behind");
    assert!(hit(&r::KINDS[0], &d, eye, DVec3::Y).is_none() && hit(&r::KINDS[0], &d, eye, DVec3::Z).is_none());
}

/// A boat at rest or drifting leaves the water alone; one under way leaves foam all along its way, and at full speed no more than twenty times a second.
#[test]
fn a_boat_under_way_leaves_foam_along_its_way() {
    let dt = 1.0 / 60.0;
    let shed = |speed: f64| {
        let mut run = 0.0;
        (0..600).filter(|_| sheds(&mut run, speed * dt, speed)).count()
    };
    assert_eq!((shed(0.0), shed(0.5)), (0, 0));
    // (ten seconds at 3 m/s: 30 m, a trace each half metre or a frame's way more)
    assert!((50..=60).contains(&shed(3.0)), "{}", shed(3.0));
    assert!((150..=200).contains(&shed(boat::FAST)), "{}", shed(boat::FAST));
    let axes = (DVec3::X, DVec3::Y, DVec3::Z);
    for (speed, names) in [(3.0, vec!["wake"; 2]), (-3.0, vec!["wake"; 2]), (boat::FAST, vec!["wake", "bow spray", "wake", "bow spray"])] {
        let all = trails(axes, speed);
        assert_eq!(all.iter().map(|t| t.0).collect::<Vec<_>>(), names);
        for (name, at, v) in all {
            let astern = at.z * speed < 0.0;
            assert_eq!(astern, name == "wake", "{name} at {at}, going {speed}");
            assert!(at.x * v.x > 0.0, "{name} from {at} moves {v}: off the hull, not across its bow");
        }
    }
    for name in ["wake", "bow spray", "methane.wake", "methane.bow spray"] {
        crate::fx::id(name);
    }
}
