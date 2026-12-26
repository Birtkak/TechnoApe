//! Server: a ship's lift-off ([0586], the developer, 2026-12-23: "make it a real moment"). A ship gathered on the ground (`ships::gather`) is held there:
//! its pilot reads a pre-flight checklist, and jump or a world picked for the autopilot starts the count, if no line of it says no. The
//! down key, the pick taken back or a line gone wrong stops it. At the end the ship leaves by itself, the pilot flies on from
//! `CLEAR_M` up, and everyone on the server is told of a first flight or a trip to another body.
use engine::notice::{Notice, Tone};
use super::*;
use engine::blocks::BLOCKS;
use engine::liftoff::{Check, Go, Told, Unfit, AGAIN_S, FIRST_S, LIT_S};
use engine::rigid::Rigid;
use engine::ship::{self, Craft, Goal};
use glam::IVec3;
use ships::{Airs, Ship};

/// It climbs by itself until it is this far over where it stood, m.
const CLEAR_M: f64 = 30.0;
/// One that has not moved this long after its count is held fast: it stands before its lift-off again, s.
const STUCK_S: f64 = 3.0;
/// What stands this far over a ship is in its way, m.
pub(super) const SKY_M: i32 = 64;
/// Who is within this of it hears the count, m.
const NEAR_M: f64 = 400.0;
/// Who stands this near a ship but not in it is told of on its list, m from its hull.
const BESIDE_M: f64 = 8.0;
/// A ship that lifts less than this many times its weight is called heavy.
const HEAVY: f64 = 1.3;
/// Less of its tanks than this is called little.
const LITTLE: f64 = 0.25;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    /// In flight, or down again: the lift-off has no say.
    #[default]
    Free,
    Held,
    /// The seconds left, and whether the autopilot's pick began it (else the pilot's jump).
    Count { left: f64, picked: bool },
    /// On its way up, not yet clear: the altitude it left from, m, and the seconds since.
    Rising { from: f64, secs: f64 },
}

/// Where a ship is in its lift-off (not saved: a ship loaded in its count is let go).
#[derive(Clone, Debug, Default)]
pub(super) struct Launch {
    phase: Phase,
    /// Whether its cockpit has never flown.
    pub(super) first: bool,
    list: Vec<Check>,
    /// Whether the pilot held jump the tick before.
    jumped: bool,
    /// Whether the pilot has held jump on since it climbed off the pad.
    pub(super) keeps: bool,
    /// Whether everyone was told of a count since it was gathered (once is enough), and is still to hear if it stops.
    said: bool,
    loud: bool,
    /// How many blocks of what looks like the ship stay behind, off its launch pad (`Server::left_behind`).
    pub(super) left: usize,
}

impl Launch {
    pub(super) fn held(first: bool) -> Launch {
        Launch { phase: Phase::Held, first, ..Default::default() }
    }
    /// Whether it still stands where it was gathered.
    pub(super) fn stands(&self) -> bool {
        matches!(self.phase, Phase::Held | Phase::Count { .. })
    }
    pub(super) fn pad(&self) -> engine::ship::Pad {
        match self.phase {
            Phase::Held => engine::ship::Pad::Stands,
            Phase::Count { .. } => engine::ship::Pad::Count,
            _ => engine::ship::Pad::Off,
        }
    }
    /// What its checklist last said that keeps it on the ground.
    pub(super) fn no(&self) -> Option<String> {
        self.list.iter().find(|c| c.go == Go::No).map(|c| format!("{}: {}", c.name, c.say))
    }
    pub(super) fn rising(&self) -> bool {
        matches!(self.phase, Phase::Rising { .. })
    }
    /// Told each tick whether the pilot holds `jump`.
    pub(super) fn still_held(&mut self, jump: bool) {
        self.keeps = jump && (self.keeps || self.rising());
    }
}

fn engines(c: &Craft, fuel: f64, g: f64) -> Check {
    if c.engines == 0 {
        return Check::new("Engines", Go::No, "none: put a ship engine under the ship, touching it");
    }
    let weight = (c.dry + fuel) * g.max(0.01);
    let (lift, each) = (c.thrust / weight, c.thrust / c.engines as f64);
    let n = format!("{} engine{}", c.engines, if c.engines == 1 { "" } else { "s" });
    let more = ((weight * HEAVY / each).ceil() as usize).saturating_sub(c.engines as usize).max(1);
    match lift {
        l if l < ships::LEAST_LIFT => Check::new("Engines", Go::No, format!("too heavy for {n}: add about {more} more, or make the ship lighter")),
        l if l < HEAVY => Check::new("Engines", Go::Care, format!("{n}, only just strong enough: it climbs slowly")),
        _ => Check::new("Engines", Go::Go, format!("{n}, strong enough to lift off")),
    }
}

fn fuel(c: &Craft, fuel: f64) -> Check {
    if c.tank <= 0.0 {
        return Check::new("Fuel", Go::No, "no fuel tank: put one on the ship, touching it");
    }
    let share = (fuel / c.tank).min(1.0);
    match share {
        s if s <= 0.0 => Check::new("Fuel", Go::No, "the tanks are empty: fill them first"),
        s if s < LITTLE => Check::new("Fuel", Go::Care, format!("tanks {:.0} % full: fill them for a long trip", s * 100.0)),
        s if s > 0.99 => Check::new("Fuel", Go::Go, "tanks full"),
        s => Check::new("Fuel", Go::Go, format!("tanks {:.0} % full", s * 100.0)),
    }
}

/// How its weight stands over its engines: never in the way of a flight.
fn balance(t: &engine::trim::Trim, nose: DVec3) -> Check {
    let n = t.side.iter().filter(|n| **n > 0.0).count();
    let side = match n {
        0 => "no side thrusters: it turns slowly",
        4 => "side thrusters on every side",
        _ => "side thrusters, but not on every side",
    };
    match t.heavy(nose) {
        Some(at) => Check::new("Balance", Go::Care, format!("too heavy on the {at}: move an engine there")),
        None => Check::new("Balance", Go::Go, format!("even; {side}")),
    }
}

/// How many worlds its fuel takes it to, there and back and there alone: which ones they are, the map shows (the developer, 2026-12-25: "remove
/// all the planet name clutter in mission control").
pub(super) fn reach((back, there): (usize, usize)) -> Check {
    let worlds = |n: usize| if n == 1 { "1 world".to_string() } else { format!("{n} worlds") };
    match (back, there) {
        (0, 0) => Check::new("Reach", Go::Care, "no other world on this much fuel"),
        (n, 0) => Check::new("Reach", Go::Go, format!("{} and back", worlds(n))),
        (0, n) => Check::new("Reach", Go::Care, format!("{}, but not back", worlds(n))),
        (n, m) => Check::new("Reach", Go::Go, format!("{} and back, {m} more one way", worlds(n))),
    }
}

/// "Anna", "Anna and Ben", "Anna, Ben and Cas".
pub(super) fn names(v: &[&str]) -> String {
    match v {
        [] => "An empty ship".into(),
        [a] => a.to_string(),
        [rest @ .., z] => format!("{} and {z}", rest.join(", ")),
    }
}

impl Server {
    /// The list of the ship client `i` could not get off the ground from the cockpit at `at`, for `no`: all that is wrong with it, not only
    /// the first thing. With it goes what the ship looks like and where the first fault is.
    pub(super) fn tell_faults(&self, i: usize, at: Block, no: ships::Grounded) {
        let wheel = engine::airship::is_wheel(self.world.block(at));
        let mut list = vec![Check::new(if wheel { engine::airship::WHOLE } else { "Ship" }, Go::No, no.why.as_str())];
        let hull = self.hull(at);
        if wheel {
            let found = hull.as_ref().map(|steps| self.airship_faults(at, steps)).unwrap_or_default();
            // (what is wrong may be none of these: two seats, a pipe that would spill)
            list = if no.listed { found } else { list.into_iter().chain(found).collect() };
        } else if let Ok(steps) = &hull {
            let cells: Vec<Block> = steps.iter().map(|o| Block { pos: at.pos + *o, ..at }).collect();
            let craft = Craft::of(&cells.iter().map(|b| self.world.block(*b)).collect::<Vec<_>>());
            let has = if self.clients[i].creative { craft.tank } else { cells.iter().filter_map(|b| self.tanks.get(&key(*b))).sum::<f64>().min(craft.tank) };
            let g = self.world.gravity(self.world.block_centre(at)).length();
            list.extend([engines(&craft, has, g), fuel(&craft, has)]);
            if no.listed && list[1..].iter().any(|c| c.go == Go::No) {
                let whole = list.remove(0);
                // (it says with what an engine of this kind is filled)
                if let Some(f) = list.iter_mut().find(|c| no.wrong == "No fuel" && c.name == "Fuel") {
                    f.say = whole.say;
                }
            }
            list.push(if craft.air { Check::new("Life support", Go::Go, "on the ship") } else { Check::new("Life support", Go::Care, "none on the ship: wear a space suit") });
        }
        self.clients[i].link.send(ToClient::LiftOff(Told::List(list)));
        // (off a pad it is seen as what is joined to its cockpit, and what it stands on is where the pads go)
        let (steps, wrong, spots) = match hull {
            Ok(steps) => (steps, no.wrong, no.at),
            Err(_) => {
                let Ok(steps) = self.joined(at, true) else { return };
                let low = steps.iter().map(|o| o.z).min().unwrap_or(0);
                let foot = steps.iter().filter(|o| o.z == low).copied().collect();
                (steps, "No pad", foot)
            }
        };
        let flip = engine::rigid::cell_turn(&self.world, at).1;
        let (dims, local) = ships::boxed(&steps, flip);
        // (no side is over `ship::LONGEST`)
        let small = |c: IVec3| c.to_array().map(|v| v as u8);
        let nose = ships::looks(self.world.block(at), flip);
        let craft = Unfit {
            dims: small(dims),
            cells: steps.iter().map(|o| (small(local(*o)), self.world.block(Block { pos: at.pos + *o, ..at }))).collect(),
            nose: [nose.x as i8, nose.y as i8],
            floats: wheel,
            wrong: if spots.is_empty() { String::new() } else { wrong.into() },
            at: spots.iter().map(|o| small(local(*o))).collect(),
        };
        self.clients[i].link.send(ToClient::LiftOff(Told::Unfit(Box::new(craft))));
    }

    /// Those in ship `s`, its pilot too.
    pub(super) fn crew(&self, s: &Ship) -> Vec<&Client> {
        self.clients.iter().filter(|c| !c.spectator && c.vitals.dead.is_none() && (s.pilot == Some(c.player.id) || s.riders.contains_key(&c.player.name))).collect()
    }

    /// What is in the way of a ship's `body` going up: how far over the nearest of it, m, and whether it is inside the hull (earth left there).
    fn over_ship(&self, body: &Rigid) -> Option<(i32, bool)> {
        let d = body.dims;
        let up = phys::up(&self.world, body.pos);
        // (each block with nothing of the ship on it, up to the ship's next one or the open sky)
        let open = (0..d.x * d.y * d.z).map(|i| IVec3::new(i % d.x, i / d.x % d.y, i / (d.x * d.y))).filter(|c| body.solid(*c) && !body.solid(*c + IVec3::Z));
        open.filter_map(|c| {
            let mid = body.to_world(c.as_dvec3() + 0.5);
            let next = (2..d.z - c.z).find(|h| body.solid(c + IVec3::Z * *h));
            // (a crown's leaves give way)
            let h = (1..next.unwrap_or(SKY_M + 1)).find(|h| BLOCKS.get(self.world.block(self.world.block_at(mid + up * *h as f64))).is_some_and(|b| b.solid && b.fluff.is_none()))?;
            Some((h, next.is_some()))
        })
        .min()
    }

    /// The checklist of ship `s`, which stands with its `body`.
    fn checklist(&self, s: &Ship, body: &Rigid) -> Vec<Check> {
        let world = &self.world;
        let here = world.near(body.pos);
        let crew = self.crew(s);
        let mut list = vec![
            Check::new("Destination", Go::Go, s.to.map_or("none picked: you fly it yourself, or pick a world with the map key".into(), |t| self.goal(t))),
            engines(&s.craft, s.flight.fuel, world.gravity(body.pos).length()),
            fuel(&s.craft, s.flight.fuel),
            balance(&s.craft.trim, s.nose()),
        ];
        // (away from home the first thing to know is whether it gets back; "no other world" says no more than that then)
        let creative = crew.iter().any(|c| c.creative && s.pilot == Some(c.player.id));
        let back = self.way_home(s, body).filter(|_| !creative);
        let worlds = self.reaches(s, body, here);
        if back.is_none() || worlds != (0, 0) {
            list.push(reach(worlds));
        }
        list.extend(back);
        if s.launch.left > 0 {
            let n = match s.launch.left {
                1 => "1 block next to it stands".to_string(),
                n if n >= ships::LEFT_MOST => format!("{n} blocks or more next to it stand"),
                n => format!("{n} blocks next to it stand"),
            };
            list.insert(1, Check::new("Whole ship", Go::Care, format!("{n} off the launch pad and will stay here. To take them along, get up, lay pads under them and sit down again")));
        }
        // (a trip with someone aboard who would not live through it is off)
        let bare = crew.iter().any(|c| !c.creative && !items::suit_worn(&c.slots).is_some_and(|(k, w)| c.slots[k].is_some_and(|st| items::suit_left(&w, st.payload).0 > 0.0)));
        let bad = if bare && self.leaves(s, here) { Go::No } else { Go::Care };
        list.push(match s.airs {
            _ if !s.craft.air && !bare && !crew.is_empty() => Check::new("Life support", Go::Care, "none on the ship, but everyone aboard has air for now"),
            _ if !s.craft.air => Check::new("Life support", bad, "none on the ship: wear a space suit with air in it"),
            Some(Airs::Good) => Check::new("Life support", Go::Go, "you can breathe in the cabin"),
            Some(Airs::Leaks) => Check::new("Life support", bad, engine::leak::find(body).map_or("the cabin leaks air: close its hatches and walls".into(), |l| l.says(s.helm, s.nose()))),
            Some(Airs::Broken) => Check::new("Life support", bad, "its wiring burnt out: mend it"),
            Some(Airs::Dry) => Check::new("Life support", bad, "no oxygen: put an oxygen tank in the ship life support"),
            None => Check::new("Life support", Go::Care, "filling the cabin with air: wait a moment"),
        });
        list.push(match self.over_ship(body) {
            Some((_, true)) => Check::new("Way up", Go::No, "a block that is not part of the ship is inside it: dig it out"),
            Some((h, false)) => Check::new("Way up", Go::No, format!("something is in the way {h} m over the ship: take it away")),
            None => Check::new("Way up", Go::Go, "nothing over the ship"),
        });
        let near = body.dims.as_dvec3().length() / 2.0 + BESIDE_M;
        let name = |c: &&Client| -> String { if c.player.name.is_empty() { "a player".into() } else { c.player.name.clone() } };
        let aboard: Vec<String> = crew.iter().map(name).collect();
        let beside: Vec<String> = self.clients.iter().filter(|c| !c.spectator && c.vitals.dead.is_none() && c.phys.pos.distance(body.pos) < near && !crew.iter().any(|k| k.player.id == c.player.id)).map(|c| name(&c)).collect();
        let said = |v: &[String]| names(&v.iter().map(String::as_str).collect::<Vec<_>>());
        list.push(match beside.len() {
            // (on a cargo run it takes nobody along who did not ask for it)
            _ if s.goes.is_some() && s.pilot.is_none() && self.someone_aboard(body) => Check::new("Crew", Go::No, "someone is in the ship, and it flies by itself"),
            0 if aboard.is_empty() => Check::new("Crew", Go::Go, "nobody on the ship: it flies by itself"),
            0 => Check::new("Crew", Go::Go, format!("{} on the ship", said(&aboard))),
            n => Check::new("Crew", Go::Care, format!("{} {} still standing next to the ship", said(&beside), if n == 1 { "is" } else { "are" })),
        });
        list.extend(self.run_check(s));
        // (Luna is mapped by the probe that landed there)
        let moon = self.moon(here);
        if here == 0 && moon != 0 {
            let luna = &world.rows[moon].name;
            list.push(if creative {
                Check::new(&format!("Map of {luna}"), Go::Go, "not needed in creative")
            } else if self.mapped(moon) {
                Check::new(&format!("Map of {luna}"), Go::Go, "the probe there made one")
            } else {
                Check::new(&format!("Map of {luna}"), Go::Care, "none yet: land a Luna probe there before the ship can fly there by itself")
            });
        }
        list
    }

    /// Ship `s` a tick on while it stands before its lift-off; whether it still does.
    pub(super) fn count_down(&self, s: &mut Ship, body: &Rigid) -> bool {
        if !s.launch.stands() {
            return false;
        }
        let pilot = s.pilot.and_then(|p| self.clients.iter().find(|c| c.player.id == p));
        (s.flight.v, s.flight.burn, s.landing) = (DVec3::ZERO, 0.0, false);
        // (left by its pilot with nowhere to go, it turns to blocks again: `ships`)
        s.still = if s.to.is_some() { 0.0 } else { s.still + self.dt };
        let (jump, down) = pilot.map_or((false, false), |c| (c.last.jump, c.last.down));
        let was = std::mem::replace(&mut s.launch.jumped, jump);
        let pressed = jump && !was;
        let held = s.launch.phase == Phase::Held;
        let begin = held && (pressed && !down || s.to.is_some());
        // (and at the end of the count: nothing goes unseen in its last second)
        let last = matches!(s.launch.phase, Phase::Count { left, .. } if left - self.dt <= 1e-9);
        if s.launch.list.is_empty() || begin || last || self.tick.is_multiple_of(TICK_HZ as u64) {
            s.launch.list = self.checklist(s, body);
            for c in pilot.into_iter().chain(self.mates(s, body).iter().map(|m| &self.clients[m.0])) {
                c.link.send(ToClient::LiftOff(Told::List(s.launch.list.clone())));
            }
        }
        let no = s.launch.no();
        if held {
            match no {
                Some(no) if begin => {
                    (s.to, s.aim) = (None, None);
                    if let Some(c) = pilot {
                        c.link.send(ToClient::LiftOff(Told::Stopped { body: s.body, why: no }));
                    }
                }
                None if begin => {
                    let left = if s.launch.first { FIRST_S } else { AGAIN_S };
                    s.launch.phase = Phase::Count { left: left as f64, picked: s.to.is_some() };
                    self.tell_near(s, body, Told::Count { body: s.body, left });
                    if self.news(s, body) && !std::mem::replace(&mut s.launch.said, true) {
                        s.launch.loud = true;
                        self.tell_far(body, Notice::new(Tone::Info, "liftoff", format!("Lift-off from {} soon", self.world.rows[self.world.near(body.pos)].name), format!("In {left} s, with {} aboard", self.crew_names(s))));
                    }
                }
                _ => {}
            }
            return true;
        }
        let Phase::Count { left, picked } = s.launch.phase else { return true };
        let stop = if down {
            Some("the pilot stopped it".to_string())
        } else if picked && s.to.is_none() {
            Some("the trip was called off".into())
        } else if pilot.is_none() && s.goes.is_none() {
            Some("nobody is at the helm".into())
        } else {
            no
        };
        if let Some(why) = stop {
            (s.launch.phase, s.to, s.aim) = (Phase::Held, None, None);
            if std::mem::take(&mut s.launch.loud) {
                self.tell_far(body, Notice::new(Tone::Info, "liftoff", "The countdown is stopped", why.as_str()));
            }
            self.tell_near(s, body, Told::Stopped { body: s.body, why });
            return true;
        }
        let now = left - self.dt;
        if now > 1e-9 {
            // (the engines light and come up to full thrust while the pad holds it; those seconds' propellant is not counted)
            s.flight.burn = (1.0 - now / LIT_S as f64).max(0.0);
            s.launch.phase = Phase::Count { left: now, picked };
            if now.ceil() < left.ceil() {
                self.tell_near(s, body, Told::Count { body: s.body, left: now.ceil() as u8 });
            }
            return true;
        }
        s.launch.phase = Phase::Rising { from: self.world.altitude(body.pos), secs: 0.0 };
        s.still = 0.0;
        for c in pilot.into_iter().chain(self.mates(s, body).iter().map(|m| &self.clients[m.0])) {
            c.link.send(ToClient::LiftOff(Told::List(Vec::new())));
        }
        let from = &self.world.rows[self.world.near(body.pos)].name;
        let way = s.to.map_or(String::new(), |t| format!(" for {}", self.goal(t)));
        let line = format!("{} left {from}{way}{}", self.crew_names(s), if s.launch.first { " on the ship's first flight" } else { "" });
        let off = Told::Off { body: s.body, line: line.clone() };
        if self.news(s, body) {
            self.clients.iter().for_each(|c| c.link.send(ToClient::LiftOff(off.clone())));
        } else if !self.plies(s) {
            self.tell_near(s, body, off);
        }
        false
    }

    /// Whether ship `s`'s lift-off is everyone's business: its first, or a trip to another body.
    fn news(&self, s: &Ship, body: &Rigid) -> bool {
        !self.plies(s) && (s.launch.first || self.leaves(s, self.world.near(body.pos)))
    }

    /// Whether ship `s`'s autopilot is to take it away from body `here`: to another, or up to the space station.
    fn leaves(&self, s: &Ship, here: usize) -> bool {
        s.to.is_some_and(|t| Goal::of(t) != Goal::Body(here as u16))
    }

    /// The name of the goal `code` (`Goal::code`).
    fn goal(&self, code: u16) -> String {
        let goal = Goal::of(code);
        match goal.body().and_then(|b| self.world.rows.get(b as usize)) {
            Some(r) if goal.docks() => format!("{}, by way of the space station", r.name),
            Some(r) => r.name.clone(),
            None if matches!(goal, Goal::Host(_)) => "the big ship".into(),
            None => "the space station".into(),
        }
    }

    fn crew_names(&self, s: &Ship) -> String {
        names(&self.crew(s).iter().map(|c| if c.player.name.is_empty() { "a player" } else { &c.player.name }).collect::<Vec<_>>())
    }

    /// A card to those too far from the ship to see its count.
    fn tell_far(&self, body: &Rigid, n: Notice) {
        self.clients.iter().filter(|c| c.phys.pos.distance(body.pos) >= NEAR_M).for_each(|c| c.tell(n.clone()));
    }

    /// (A ship that plies comes and goes all day: its count is for who stands beside it, others see and hear its engines light.)
    fn tell_near(&self, s: &Ship, body: &Rigid, t: Told) {
        let beside = if self.plies(s) { body.dims.as_dvec3().length() / 2.0 + BESIDE_M } else { NEAR_M };
        for c in self.clients.iter() {
            match c.phys.pos.distance(body.pos) {
                d if d < beside => c.link.send(ToClient::LiftOff(t.clone())),
                d if d < NEAR_M && matches!(t, Told::Count { left: LIT_S, .. }) => c.link.send(ToClient::LiftOff(Told::Lit { body: s.body })),
                _ => {}
            }
        }
    }
}

/// What the stick asks of ship `s` as it leaves, `high` m up: to climb, until it is clear, dry, told to land or its pilot asks for down. One that
/// does not come off the ground stands before its lift-off again.
pub(super) fn leave(s: &mut Ship, stick: Option<ship::Stick>, high: f64, dt: f64) -> Option<ship::Stick> {
    let Phase::Rising { from, secs } = s.launch.phase else { return stick };
    let let_go = stick.is_none_or(|k| k.rise < 0.0) && s.to.is_none();
    if !s.flew && (let_go || secs > STUCK_S) {
        (s.launch.phase, s.launch.jumped, s.to, s.aim) = (Phase::Held, true, None, None);
        return stick;
    }
    if high - from > CLEAR_M || let_go || s.landing || s.flight.fuel <= 0.0 {
        s.launch.phase = Phase::Free;
        return stick;
    }
    s.launch.phase = Phase::Rising { from, secs: secs + dt };
    stick.map(|k| ship::Stick { rise: 1.0, ..k })
}
