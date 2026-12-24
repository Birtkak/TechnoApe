//! Server: mission control on the map (ADR 0657, `engine::launches`, the developer, 2026-12-23): what every gantry holds, lacks and flies to, told once a second
//! to whoever looks, and set from there: by a player at a lit mission control beside it, or from anywhere once a relay satellite flies over its world.
use super::*;
use crate::space::{Ready, CONTROL_M, WAIT_S};
use engine::launches::{Can, Flight, Gantry, Goal, Overview, Pad, Route, Set, State, MOST};
use engine::orbit::{self, Does, Sat, Way};

/// An answer beside the one a second is no sooner after the last than this, ticks.
const ANSWER: u64 = 4;

impl Server {
    /// Client i looks at the launches, at the gantry `at` of them if any; or no longer.
    pub(super) fn see_launches(&mut self, i: usize, open: bool, at: Option<Block>) {
        let at = at.filter(|b| self.space.gantries.contains(&key(*b)));
        self.clients[i].launches = open.then_some(at);
        if open && self.tick >= self.clients[i].launches_told + ANSWER {
            let all = self.all_gantries();
            self.tell_launches(i, &all);
        } else {
            self.clients[i].launches_due = open;
        }
    }

    /// Once a second, to everyone who looks; and to who asked too soon after the last, as soon as may be.
    pub(super) fn launches(&mut self) {
        let second = self.tick.is_multiple_of(TICK_HZ as u64);
        let due: Vec<usize> = (0..self.clients.len()).filter(|&i| { let c = &self.clients[i]; c.launches.is_some() && (second || c.launches_due && self.tick >= c.launches_told + ANSWER) }).collect();
        if due.is_empty() {
            return;
        }
        let all = self.all_gantries();
        for i in due {
            self.tell_launches(i, &all);
        }
    }

    /// Every gantry, as one who can set none sees it, with the mission controls by it.
    fn all_gantries(&self) -> Vec<(Gantry, Vec<Block>)> {
        let mut n: BTreeMap<u16, u16> = BTreeMap::new();
        let mut all = Vec::new();
        for k in self.space.gantries.iter().take(MOST) {
            let at = unkey(*k);
            let n = n.entry(at.body).or_default();
            *n += 1;
            let asleep = !self.world.loaded(at.body as usize);
            let holds = self.chests.get(k).is_some_and(|v| v.iter().any(Option::is_some));
            let ready = if asleep { Ready::Lacks(self.gantry_load(at), Vec::new()) } else { self.ready(at) };
            let (load, lacks) = match &ready {
                Ready::Go(p) => (Some(*p), Vec::new()),
                Ready::Lacks(p, why) => (*p, why.clone()),
            };
            let state = match &ready {
                _ if self.space.kept.paused.contains(k) => State::Paused,
                _ if asleep => State::Asleep,
                Ready::Lacks(..) if !holds => State::Empty,
                Ready::Lacks(..) => State::Lacks,
                Ready::Go(_) => match (self.space.count.get(k), self.space.waited.get(k)) {
                    (Some(n), _) => State::Counts(*n as u8),
                    (_, Some(n)) if !self.space.hand.contains(k) => State::Fills(WAIT_S.saturating_sub(*n) as u16),
                    _ => State::Ready,
                },
            };
            let to = self.bound_for(at);
            // (a methane rocket holds its own fuel)
            let own = load.is_some_and(|p| p.kind == Does::Supply) && self.chests.get(k).is_some_and(|v| crate::space::on_methane(v));
            let trip = self.leg(self.sends(load), at.body, to).map(|t| (t.0 as f32, if own { 0 } else { t.1 }));
            let route = self.space.routes.get(k).map(|r| Route { since: r.0, stopped: r.1 });
            let burns = load.map(|p| if own { 0 } else { self.course(at, p).2 });
            all.push((Gantry { at, n: *n, state, load: load.map(|p| p.kind), lacks: if state == State::Empty { Vec::new() } else { lacks }, to, trip, burns, shape: self.space.kept.shapes.get(k).copied(), route, pad: self.space.kept.to_pad.get(k).copied(), can: Can::Far }, self.controls_by(at)));
        }
        all
    }

    /// Every landing pad.
    fn all_pads(&self) -> Vec<Pad> {
        let mut n: BTreeMap<u16, u16> = BTreeMap::new();
        let kept = &self.space.kept;
        let on_the_way = |at: Block| {
            let to = |f: &&crate::space::Flight| f.kind == Does::Supply && f.to == at.body && kept.to_pad.get(&key(f.gantry)).is_none_or(|p| *p == at);
            kept.flights.iter().filter(to).count().min(255) as u8
        };
        self.space.pads.iter().take(MOST).map(|k| {
            let at = unkey(*k);
            let n = n.entry(at.body).or_default();
            *n += 1;
            Pad { at, n: *n, free: self.pad_free(*k).min(255) as u8, coming: on_the_way(at) }
        }).collect()
    }

    /// The payload that says how long and dear the trips of a gantry holding `load` are: its own, or a supply pod.
    fn sends(&self, load: Option<&'static orbit::Payload>) -> &'static orbit::Payload {
        load.filter(|p| p.way == Way::Luna).unwrap_or(orbit::of(Does::Supply))
    }

    /// The mission controls that set the gantry at `g`.
    fn controls_by(&self, g: Block) -> Vec<Block> {
        let at = self.world.block_centre(g);
        self.space.controls.iter().map(|k| unkey(*k)).filter(|b| b.body == g.body && self.world.block_centre(*b).distance(at) < CONTROL_M).collect()
    }

    /// Whether client i can set the gantry at `g`, `by` its mission controls, or why not.
    fn can_launch(&self, i: usize, g: Block, by: &[Block]) -> Can {
        let mut lit = by.iter().filter(|b| self.elec.share(key(**b)) > 0.0).peekable();
        let c = &self.clients[i];
        if by.is_empty() {
            Can::Alone
        } else if lit.peek().is_none() {
            Can::Dark
        } else if c.vitals.dead.is_none() && !c.spectator && (self.relayed(g.body) || lit.any(|b| self.world.block_centre(*b).distance(c.phys.pos) <= items::BENCH_REACH)) {
            Can::Set
        } else {
            Can::Far
        }
    }

    fn tell_launches(&mut self, i: usize, all: &[(Gantry, Vec<Block>)]) {
        let Some(at) = self.clients[i].launches else { return };
        let gantries = all.iter().map(|(g, by)| Gantry { can: self.can_launch(i, g.at, by), ..g.clone() }).collect();
        let mut o = Overview { gantries, of: at, ..Default::default() };
        o.pads = self.all_pads();
        let now = self.world.time;
        o.flights = self.space.kept.flights.iter().take(MOST).map(|f| {
            let p = orbit::of(f.kind);
            let home = f.to == f.gantry.body && matches!(f.kind, Does::Probe | Does::Lab);
            let all = self.leg(p, f.gantry.body, if home { self.bound_for(f.gantry) } else { f.to }).map_or(p.trip, |l| l.0);
            Flight { kind: f.kind, from: f.gantry, to: f.to, lands: f.lands, all: all as f32, stacks: f.cargo.iter().filter(|s| !crate::space::is_flown(s)).count().min(255) as u8 }
        }).collect();
        if let Some(g) = at.filter(|g| self.space.gantries.contains(&key(*g))) {
            let load = self.gantry_load(g);
            let p = self.sends(load);
            o.goals = (0..self.world.bodies.len() as u16).filter_map(|to| self.leg(p, g.body, to).map(|(secs, fuel)| Goal { to, secs: secs as f32, fuel })).collect();
            // (with no satellite in it the orbit set is shown for one that surveys)
            let sat = load.filter(|p| matches!(p.way, Way::Polar | Way::Still)).or_else(|| self.space.kept.shapes.get(&key(g)).map(|_| orbit::of(Does::Survey)));
            o.plan = sat.map(|p| Sat { id: orbit::PLANNED, kind: p.kind, orbit: self.orbit_of(g, p), up: now, until: f64::INFINITY });
        }
        // (the one over Terra: there is one)
        if let Some((s, _)) = self.space.kept.station.as_ref().and_then(|s| self.outpost(s.gantry.body)) {
            let crew = self.clients.iter().filter(|c| self.in_station(c.phys.pos).is_some_and(|s| s.0)).count();
            o.station = vec![format!("{} of {} modules, {crew} aboard", s.modules, crate::station::MODULES)];
            for d in &engine::ship::SHIPS.depot {
                let kg = self.space.kept.fuel.get(&d.engine).copied().unwrap_or(0.0);
                if kg > 0.0 {
                    o.station.push(format!("{} t of {} fuel", (kg / 100.0).round() / 10.0, d.engine));
                }
            }
        }
        if self.weather_watch() {
            o.weather = self.space_weather().into_iter().map(|w| (w.0, w.1 > 0)).collect();
        }
        (self.clients[i].launches_told, self.clients[i].launches_due) = (self.tick, false);
        self.clients[i].link.send(ToClient::Launches(o));
    }

    /// What lies in the gantry at `b` to be launched.
    fn gantry_load(&self, b: Block) -> Option<&'static orbit::Payload> {
        self.chests.get(&key(b))?.iter().flatten().find_map(|s| orbit::payload(s.item))
    }

    /// Client i sets the gantry at `g` from the map; it sees soon what that gives.
    pub(super) fn set_gantry(&mut self, i: usize, g: Block, set: Set) {
        if !self.space.gantries.contains(&key(g)) || self.clients[i].busy(self.tick, 2) || self.can_launch(i, g, &self.controls_by(g)) != Can::Set {
            return;
        }
        match set {
            Set::Goal(to) => self.aim_gantry(g, to),
            Set::Knob(k) => {
                if let Some(k) = orbit::KNOBS.get(k as usize) {
                    self.turn_knob(g, k);
                }
            }
            Set::Pause(true) => {
                self.space.kept.paused.insert(key(g));
            }
            Set::Pause(false) => {
                self.space.kept.paused.remove(&key(g));
            }
            Set::Pad(p) => self.pick_pad(g, p),
            // (only one that waits for its load: said a second too late it would send the next one off empty)
            Set::Now => {
                if self.space.waited.contains_key(&key(g)) && matches!(self.ready(g), Ready::Go(_)) {
                    self.space.hand.insert(key(g));
                }
            }
        }
        self.clients[i].launches_due = true;
    }
}
