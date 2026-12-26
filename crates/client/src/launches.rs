//! Mission control on the map (ADR 0657, the developer, 2026-12-23: one screen, so that players need no ten; `engine::launches`): the Launches view
//! has every launch gantry, what flies and the satellites; a card says what a gantry lacks and sets where it flies. A mission control
//! used in the world opens the map here, on its own gantry.
use crate::app::App;
use crate::menu::Menu;
use crate::places::{line, Act, Card, Line, Pick, Row, Sign, View, AMBER, GREEN, GREY, WHITE};
use crate::hud::Paint;
use crate::{hud, ways};
use engine::launches::{Can, Flight, Gantry, Overview, Pad, Set, State, LANDS};
use engine::net::ToServer;
use engine::orbit::{self, Does, Sat, KNOBS, SEEN_BLOCKS};
use engine::ship::What;
use engine::world::{Block, World};
use std::collections::BTreeMap;

/// How far from a mission control the gantry it opens the map on is, m (`server::space`'s `CONTROL_M`).
const CONTROL_M: f64 = 96.0;
/// The most of what a gantry lacks that its card names, and beside an orbit's lines and keys.
const LACKS: [usize; 2] = [4, 2];
const GANTRY: [f32; 3] = [1.0, 0.62, 0.2];
const POD: [f32; 3] = [0.95, 0.96, 0.98];
const PAD: [f32; 3] = [0.45, 0.95, 0.55];

/// What the client knows of the launches.
#[derive(Default)]
pub(crate) struct Launches {
    pub(crate) told: Option<Overview>,
    /// What the server was last asked for: the gantry looked at; none: the view is closed.
    asked: Option<Option<Block>>,
    /// Whether it was asked since the map opened if there is anything to see.
    looked: bool,
    /// The mission control the map was opened at, until its gantry is known.
    from: Option<Block>,
    /// The gantry whose destination is being picked: the list has the worlds it reaches.
    pub(crate) choosing: Option<Block>,
}

/// `s` seconds, in minutes or hours.
fn span(s: f64) -> String {
    let m = (s / 60.0).ceil().max(1.0) as u64;
    if m < 60 { format!("{m} min") } else { format!("{} h {:02} min", m / 60, m % 60) }
}

/// How a gantry is doing, in a word or two for its row.
fn note(g: &Gantry) -> (String, [f32; 4]) {
    match g.state {
        State::Lacks if g.route.is_some_and(|r| r.stopped) => ("held up".into(), AMBER),
        State::Empty => ("empty".into(), GREY),
        State::Lacks => (format!("needs {}", g.lacks.len()), AMBER),
        State::Ready => ("ready".into(), GREEN),
        State::Fills(_) => ("filling".into(), GREEN),
        State::Counts(n) => (format!("in {n} s"), GREEN),
        State::Paused => ("stopped".into(), GREY),
        State::Asleep => ("far away".into(), GREY),
    }
}

/// What gantry `g` holds: a satellite, which goes into an orbit.
fn holds_sat(g: &Gantry) -> bool {
    g.load.is_some_and(|k| matches!(orbit::of(k).way, orbit::Way::Polar | orbit::Way::Still))
}

/// Whether what gantry `g` holds goes to another world, as an empty one's load may.
fn travels(g: &Gantry) -> bool {
    g.load.is_none_or(|k| orbit::of(k).way == orbit::Way::Luna)
}

/// The orbit set at `g`, planned as `plan`, in lines.
fn orbit_lines(w: &World, g: &Gantry, plan: &Sat) -> Vec<Line> {
    let i = g.at.body as usize;
    let path = g.shape.map_or("The satellite's own path", |s| s.name(w, i).unwrap_or("A path of your own"));
    let (low, high) = plan.orbit.ends(w);
    let height = if high - low < 1.0 { format!("{low:.0} m high") } else { format!("{low:.0} to {high:.0} m high") };
    let mut lines = vec![line(Sign::Do, path, WHITE)];
    // (its keys say it, where there are any)
    if g.can != Can::Set || g.shape.is_none() {
        lines.push(line(Sign::Bare, height, GREY));
    }
    lines.push(line(Sign::Time, format!("Once round in {}", ways::clock(plan.orbit.period as f32)), GREY));
    let (p, r) = (orbit::of(plan.kind), w.bodies[i].radius);
    if p.swath > 0.0 {
        let (north, south) = plan.orbit.reach(w, |h| p.sees(h, r));
        lines.push(line(Sign::Bare, format!("Sees {:.0} % of the ground", (north.sin() + south.sin()) * 50.0), GREY));
    }
    if p.kind == Does::Survey {
        lines.push(line(Sign::Bare, format!("Finds ore of {} blocks", p.makes_out(low, SEEN_BLOCKS)), GREY));
    }
    lines
}

/// The lines and keys of gantry `g`'s card, `pads` the landing pads where it flies to; `name` names a world.
fn card(w: &World, g: &Gantry, plan: Option<&Sat>, pads: &[&Pad], name: impl Fn(u16) -> String) -> (Vec<Line>, Vec<(Act, String)>) {
    let mut lines = Vec::new();
    if let Some(k) = g.load {
        lines.push(line(Sign::Do, orbit::of(k).name.as_str(), WHITE));
    }
    match g.state {
        State::Empty => lines.push(line(Sign::Do, "Empty", GREY)),
        State::Lacks => {
            let most = LACKS[holds_sat(g) as usize];
            lines.extend(g.lacks.iter().take(most).map(|l| line(Sign::Warn, l.as_str(), AMBER)));
            if g.lacks.len() > most {
                lines.push(line(Sign::Bare, format!("and {} more", g.lacks.len() - most), AMBER));
            }
        }
        State::Ready => lines.push(line(Sign::Time, "Leaves when its window is closed", GREEN)),
        State::Fills(s) => lines.push(line(Sign::Time, format!("Leaves full, or in {}", ways::clock(s as f32)), GREEN)),
        State::Counts(n) => lines.push(line(Sign::Time, format!("Lift-off in {n} s"), GREEN)),
        State::Paused => lines.push(line(Sign::Warn, "Its launches are stopped", AMBER)),
        State::Asleep => lines.push(line(Sign::Bare, "Nobody is there to see it", GREY)),
    }
    if let (true, Some((secs, fuel))) = (travels(g), g.trip) {
        lines.push(line(Sign::Spot, format!("To {}, {}", name(g.to), ways::clock(secs)), WHITE));
        lines.push(line(Sign::Fuel, burns(fuel), GREY));
    } else if let Some(n) = g.burns {
        lines.push(line(Sign::Fuel, burns(n), GREY));
    }
    // (a satellite's own lines need the room)
    if let Some(r) = g.route.filter(|r| r.stopped || !holds_sat(g)) {
        lines.push(if r.stopped { line(Sign::Warn, "Its cargo route is held up", AMBER) } else { line(Sign::Time, format!("Last launch {} ago", ways::clock(r.since as f32)), GREY) });
    }
    if let Some(p) = plan.filter(|_| holds_sat(g)) {
        lines.extend(orbit_lines(w, g, p));
    }
    match g.can {
        Can::Set => {}
        Can::Alone => lines.push(line(Sign::Warn, "Needs a mission control beside it", AMBER)),
        Can::Dark => lines.push(line(Sign::Warn, "Its mission control has no power", AMBER)),
        Can::Far => lines.push(line(Sign::Bare, "Set from here with a relay satellite", GREY)),
    }
    let mut keys = Vec::new();
    if g.can == Can::Set {
        let knob = |k: &str| Act::Knob(KNOBS.iter().position(|n| *n == k).expect("a knob") as u8);
        if matches!(g.state, State::Fills(_)) {
            keys.push((Act::Now, "Launch now".into()));
        }
        if travels(g) {
            keys.push((Act::Choose, "Fly somewhere else".into()));
        }
        // (one pad needs no picking)
        if travels(g) && pads.len() > 1 {
            keys.push((Act::Pad, pads.iter().find(|p| Some(p.at) == g.pad).map_or("Land on any pad".into(), |p| format!("Land on pad {}", p.n))));
        }
        if g.state == State::Paused {
            keys.push((Act::Pause, "Launch again".into()));
        } else if !holds_sat(g) {
            keys.push((Act::Pause, "Stop its launches".into()));
        }
        if holds_sat(g) && g.state != State::Paused {
            keys.push((knob("path"), "Another path".into()));
            if let Some(s) = g.shape {
                keys.push((knob("low"), format!("Low point: {:.0} m", s.low)));
                keys.push((knob("high"), format!("High point: {:.0} m", s.high)));
                keys.push((knob("tilt"), format!("Tilt: {:.0} degrees", s.tilt)));
                if s.high - s.low >= 1.0 {
                    keys.push((knob("linger"), if s.linger { "Slowest over here" } else { "Fastest over here" }.into()));
                }
            }
        }
    }
    (lines, keys)
}

/// What a launch burns: a methane rocket none.
fn burns(n: u16) -> String {
    if n == 0 { "Its rocket holds its own fuel".into() } else { format!("{n} canisters a launch") }
}

/// How landing pad `p` is doing, for its row.
fn pad_note(p: &Pad) -> (String, [f32; 4]) {
    match p.coming {
        _ if (p.free as usize) < LANDS => ("full".into(), AMBER),
        0 => ("free".into(), GREEN),
        n => (format!("{n} coming"), GREEN),
    }
}

/// What flies, by its kind and where from: home from another world it is a capsule.
fn flies(f: &Flight) -> &'static str {
    if f.to == f.from.body && f.kind == Does::Probe { "Capsule" } else { orbit::of(f.kind).name.as_str() }
}

/// Whether `f` is the flight picked by its gantry and its landing's bits.
fn same(f: &Flight, from: Block, lands: u64) -> bool {
    f.from == from && f.lands.to_bits() == lands
}

impl App {
    fn launches(&self) -> Option<&Overview> {
        self.launches.told.as_ref()
    }

    /// Whether there is anything for the Launches view to show.
    pub(crate) fn has_launches(&self) -> bool {
        self.creative || !self.globe.sats.is_empty() || self.launches().is_some_and(|o| !o.gantries.is_empty() || !o.flights.is_empty())
    }

    /// A frame of it: the server asked while the view is open, and once as the map opens, for whether there is anything to see.
    pub(crate) fn launches_frame(&mut self) {
        let map = self.menu == Some(Menu::Globe);
        let open = map && self.globe.page == View::Launches;
        let at = self.launches.choosing.or(if let Some(Pick::Gantry(b)) = self.globe.picked { Some(b) } else { None });
        let want = open.then_some(at);
        if map && !self.launches.looked {
            self.globe.console = self.crosses() || self.avatar.as_ref().is_some_and(|a| a.console) || !engine::drone::consoles(&self.world, self.me.pos).is_empty();
        }
        let l = &mut self.launches;
        if map && !open && !l.looked {
            // (the answer comes even though the view closes at once)
            self.link.send(ToServer::Launches { open: true, at: None });
            self.link.send(ToServer::Launches { open: false, at: None });
        } else if want != l.asked {
            self.link.send(ToServer::Launches { open, at: at.filter(|_| open) });
            l.asked = want;
        }
        l.looked = map;
        if !open {
            (l.choosing, l.from) = (None, None);
            self.globe.sats.retain(|s| s.id != orbit::PLANNED);
        }
    }

    /// The server's word on it; the planned orbit is drawn among the satellites.
    pub(crate) fn launches_told(&mut self, o: Overview) {
        self.globe.sats.retain(|s| s.id != orbit::PLANNED);
        self.globe.sats.extend(o.plan);
        // (what is gone, or cannot be set any more, is let go)
        let set = |b: &Block| o.gantries.iter().any(|g| g.at == *b && g.can == Can::Set);
        self.launches.choosing = self.launches.choosing.filter(set);
        let there = match self.globe.picked {
            Some(Pick::Gantry(b)) => o.gantries.iter().any(|g| g.at == b),
            Some(Pick::Pad(b)) => o.pads.iter().any(|p| p.at == b),
            Some(Pick::Flight(b, t)) => o.flights.iter().any(|f| same(f, b, t)),
            _ => true,
        };
        if !there {
            self.globe.picked = None;
        }
        if let Some(c) = self.launches.from.take() {
            let far = |b: &Block| self.world.block_centre(*b).distance(self.world.block_centre(c));
            let near = o.gantries.iter().map(|g| g.at).filter(|b| b.body == c.body && far(b) < CONTROL_M).min_by(|a, b| far(a).total_cmp(&far(b)));
            if let Some(b) = near {
                self.globe.picked = Some(Pick::Gantry(b));
            }
        }
        self.launches.told = Some(o);
    }

    /// The map opened by using the mission control at `b`.
    pub(crate) fn launches_open(&mut self, b: Block) {
        self.globe_open();
        self.globe_view(View::Launches);
        self.launches.from = Some(b);
        // (asked anew, so that its gantry is known at once)
        self.launches.asked = None;
    }

    fn gantry(&self, b: Block) -> Option<&Gantry> {
        self.launches()?.gantries.iter().find(|g| g.at == b)
    }

    /// Where the gantry at `b` stands, from its world's centre.
    pub(crate) fn launches_spot(&self, b: Block) -> Option<(usize, glam::DVec3)> {
        let body = self.world.bodies.get(b.body as usize)?;
        Some((b.body as usize, self.world.block_centre(b) - body.centre))
    }

    /// The cargo routes and what flies, over the system view: a dotted line from world to world, amber where all of its routes are held up, and a dot for
    /// each trip as far as it is; `at` says where a world is drawn.
    pub(crate) fn launches_draw(&self, p: &mut Paint, at: impl Fn(usize) -> Option<(f32, f32)>) {
        let Some(o) = self.launches().filter(|_| self.globe.page == View::Launches) else { return };
        let picked = |b: Block| self.globe.picked == Some(Pick::Gantry(b));
        let mut lines: BTreeMap<(u16, u16), (bool, bool)> = BTreeMap::new();
        for g in o.gantries.iter().filter(|g| travels(g) && g.to != g.at.body && (g.route.is_some() || g.load == Some(Does::Supply) || g.state == State::Paused || picked(g.at))) {
            let l = lines.entry((g.at.body, g.to)).or_insert((true, false));
            *l = (l.0 && (g.state == State::Paused || g.route.is_some_and(|r| r.stopped)), l.1 || picked(g.at));
        }
        for f in o.flights.iter().filter(|f| f.to != f.from.body) {
            lines.entry((f.from.body, f.to)).or_insert((false, false)).0 = false;
        }
        for ((a, b), (held, bright)) in lines {
            let Some(((x, y), (u, v))) = at(a as usize).zip(at(b as usize)) else { continue };
            let n = ((u - x).hypot(v - y) / 8.0).ceil().clamp(1.0, 400.0);
            let c = if held { AMBER } else { GREEN };
            for k in 0..n as usize {
                let t = k as f32 / n;
                p.rect(x + (u - x) * t - 1.5, y + (v - y) * t - 1.5, 3.0, 3.0, [c[0], c[1], c[2], if bright { 1.0 } else { 0.55 }], 0);
            }
        }
        for f in o.flights.iter().filter(|f| f.to != f.from.body) {
            let Some(((x, y), (u, v))) = at(f.from.body as usize).zip(at(f.to as usize)) else { continue };
            let t = 1.0 - (self.left(f) / f.all.max(1.0)).clamp(0.0, 1.0);
            let (x, y) = (x + (u - x) * t, y + (v - y) * t);
            p.rect(x - 5.0, y - 5.0, 10.0, 10.0, [0.0, 0.0, 0.0, 0.9], 0);
            p.rect(x - 4.0, y - 4.0, 8.0, 8.0, [POD[0], POD[1], POD[2], 1.0], 0);
        }
    }

    /// The seconds flight `f` still takes.
    fn left(&self, f: &Flight) -> f32 {
        (f.lands - self.world.time).max(0.0) as f32
    }

    /// The list's rows of world `b` in this view: its gantries and what flies from or to it.
    pub(crate) fn launches_things(&self, b: usize) -> Vec<Row> {
        let Some(o) = self.launches() else { return Vec::new() };
        let row = |pick, name: String, note, c, icon, at| Row { pick, name, tint: None, note, icon: Some((c, icon)), depth: 1, at };
        let gantries = o.gantries.iter().filter(|g| g.at.body as usize == b).map(|g| row(Pick::Gantry(g.at), format!("Gantry {}", g.n), note(g), GANTRY, 0, self.launches_spot(g.at).map(|s| s.1)));
        let flights = o.flights.iter().filter(|f| f.to as usize == b || f.from.body as usize == b).map(|f| row(Pick::Flight(f.from, f.lands.to_bits()), flies(f).to_string(), (ways::clock(self.left(f)), GREY), POD, 2, None));
        let pads = o.pads.iter().filter(|p| p.at.body as usize == b).map(|p| row(Pick::Pad(p.at), format!("Landing pad {}", p.n), pad_note(p), PAD, 0, self.launches_spot(p.at).map(|s| s.1)));
        gantries.chain(pads).chain(flights).collect()
    }

    /// The word beside world `b`: how many gantries it has.
    pub(crate) fn launches_note(&self, b: usize) -> (String, [f32; 4]) {
        match self.launches().map_or(0, |o| o.gantries.iter().filter(|g| g.at.body as usize == b).count()) {
            0 => Default::default(),
            1 => ("1 gantry".into(), GREY),
            n => (format!("{n} gantries"), GREY),
        }
    }

    /// The worlds with a gantry or a landing pad.
    pub(crate) fn launches_worlds(&self) -> Vec<usize> {
        self.launches().map_or(Vec::new(), |o| o.gantries.iter().map(|g| g.at).chain(o.pads.iter().map(|p| p.at)).map(|b| b.body as usize).collect())
    }

    /// The worlds the gantry whose destination is picked reaches, the nearest in time first, a moon with its planet's name; none: nothing is being picked.
    pub(crate) fn launches_goals(&self) -> Option<Vec<Row>> {
        let g = self.gantry(self.launches.choosing?)?;
        // (none until the server has looked at this one)
        let o = self.launches()?;
        let goals = if o.of == Some(g.at) { o.goals.as_slice() } else { &[] };
        let mut goals: Vec<_> = goals.iter().filter(|x| (x.to as usize) < self.world.bodies.len()).collect();
        goals.sort_by(|a, b| a.secs.total_cmp(&b.secs));
        Some(goals.into_iter().map(|to| {
            let b = to.to as usize;
            let note = if to.to == g.to { ("now".into(), hud::CYAN) } else { (ways::clock(to.secs), GREY) };
            Row { pick: Pick::World(b), name: far_name(&self.world, b), tint: None, note, icon: None, depth: 0, at: None }
        }).collect())
    }

    /// World `b` clicked while a destination is picked: the gantry flies there from now on. False: nothing is being picked.
    pub(crate) fn launches_chosen(&mut self, b: usize) -> bool {
        let Some(g) = self.launches.choosing.filter(|_| self.globe.page == View::Launches) else { return false };
        if self.launches().is_some_and(|o| o.of == Some(g) && o.goals.iter().any(|x| x.to as usize == b)) {
            self.link.send(ToServer::Gantry(g, Set::Goal(b as u16)));
            self.launches.choosing = None;
            self.globe.picked = Some(Pick::Gantry(g));
        }
        true
    }

    /// The card of this view: of what is picked, or of the sky's weather.
    pub(crate) fn launches_card(&self) -> Option<Card> {
        let name = |b: u16| self.world.bodies.get(b as usize).map_or(String::new(), |b| b.name.clone());
        if let Some(g) = self.launches.choosing.and_then(|b| self.gantry(b)) {
            let mut lines = vec![line(Sign::Bare, format!("Gantry {} on {}", g.n, name(g.at.body)), WHITE), line(Sign::Bare, "Pick a world", GREY)];
            // (once the server has looked at this one)
            if let Some(o) = self.launches().filter(|o| o.of == Some(g.at)) {
                lines.extend(too_far(&self.world, g.at.body, &o.goals));
            }
            return Some(Card { title: "Fly where?".into(), lines, acts: vec![(Act::Back, "Back".into())], pic: None });
        }
        let o = self.launches()?;
        match self.globe.picked {
            Some(Pick::Gantry(b)) => {
                let g = self.gantry(b)?;
                let (lines, acts) = card(&self.world, g, o.plan.as_ref().filter(|_| o.of == Some(b)), &o.pads.iter().filter(|p| p.at.body == g.to).collect::<Vec<_>>(), name);
                Some(Card { title: format!("Gantry {} on {}", g.n, name(b.body)), lines, acts, pic: None })
            }
            Some(Pick::Pad(b)) => {
                let p = o.pads.iter().find(|p| p.at == b)?;
                let mut lines = vec![if (p.free as usize) < LANDS { line(Sign::Warn, format!("Full: {} slots free", p.free), AMBER) } else if (p.free as usize) < engine::items::CHEST_SLOTS { line(Sign::Spot, "Room for a carrier rocket", GREEN) } else { line(Sign::Spot, "Clear: room for any rocket", GREEN) }];
                if p.coming > 0 {
                    lines.push(line(Sign::Time, format!("{} on the way", p.coming), GREY));
                }
                // (the routes that may land here)
                let from = o.gantries.iter().filter(|g| g.to == b.body && travels(g) && g.pad.is_none_or(|p| p == b) && (g.route.is_some() || g.pad.is_some()));
                lines.extend(from.take(6).map(|g| line(Sign::Do, format!("From gantry {} on {}", g.n, name(g.at.body)), WHITE)));
                Some(Card { title: format!("Landing pad {} on {}", p.n, name(b.body)), lines, ..Default::default() })
            }
            Some(Pick::Flight(b, t)) => {
                let f = o.flights.iter().find(|f| same(f, b, t))?;
                let port = matches!(f.kind, Does::Station | Does::Fuel | Does::Crew);
                let there = if port { "the station".into() } else { name(f.to) };
                let mut lines = vec![line(Sign::Spot, format!("From {} to {there}", if f.to == f.from.body && !port { "space".into() } else { name(f.from.body) }), WHITE), line(Sign::Time, format!("There in {}", ways::clock(self.left(f))), GREEN)];
                if f.stacks > 0 {
                    lines.push(line(Sign::Do, if f.stacks == 1 { "1 stack aboard".into() } else { format!("{} stacks aboard", f.stacks) }, GREY));
                }
                Some(Card { title: flies(f).into(), lines, ..Default::default() })
            }
            None => {
                let mut lines: Vec<Line> = o.weather.iter().map(|(t, near)| if *near { line(Sign::Warn, t.as_str(), AMBER) } else { line(Sign::Time, t.as_str(), GREY) }).collect();
                if o.gantries.is_empty() {
                    lines.push(line(Sign::Do, "Build a launch gantry", WHITE));
                }
                (!lines.is_empty()).then(|| Card { title: "Launches".into(), lines, ..Default::default() })
            }
            _ => None,
        }
    }

    /// What the server says of the space station, for its card in this view.
    pub(crate) fn launches_station(&self) -> Vec<Line> {
        self.launches().map_or(Vec::new(), |o| o.station.iter().map(|t| line(Sign::Bare, t.as_str(), GREY)).collect())
    }

    /// Whether the map's list has the station and the satellites now.
    pub(crate) fn launches_place(&self, what: What) -> bool {
        self.globe.page == View::Launches && what == What::Station
    }

    /// A key of a gantry's card.
    pub(crate) fn launches_do(&mut self, a: Act) {
        let gantry = if let Some(Pick::Gantry(b)) = self.globe.picked { Some(b) } else { None };
        match (a, gantry) {
            (Act::Back, _) => self.globe.picked = self.launches.choosing.take().map(Pick::Gantry),
            (Act::Choose, Some(b)) => (self.launches.choosing, self.globe.list) = (Some(b), 0),
            (Act::Knob(k), Some(b)) => self.link.send(ToServer::Gantry(b, Set::Knob(k))),
            (Act::Pause, Some(b)) => {
                let on = self.gantry(b).is_some_and(|g| g.state == State::Paused);
                self.link.send(ToServer::Gantry(b, Set::Pause(!on)));
            }
            (Act::Pad, Some(b)) => {
                let Some((o, g)) = self.launches().zip(self.gantry(b)) else { return };
                // (round and round: any, then each pad)
                let pads: Vec<Block> = o.pads.iter().filter(|p| p.at.body == g.to).map(|p| p.at).collect();
                let k = g.pad.and_then(|p| pads.iter().position(|b| *b == p)).map_or(0, |k| k + 1);
                self.link.send(ToServer::Gantry(b, Set::Pad(pads.get(k).copied())));
            }
            (Act::Now, Some(b)) => self.link.send(ToServer::Gantry(b, Set::Now)),
            _ => {}
        }
    }

    /// How long the satellites of `kind` over world `b` still work: until the first of them comes down.
    pub(crate) fn launches_until(&self, kind: Does, b: usize) -> Option<Line> {
        let first = self.globe.sats.iter().filter(|s| s.kind == kind && s.orbit.body as usize == b && s.id != orbit::PLANNED).map(|s| s.until).fold(f64::INFINITY, f64::min);
        let left = first - self.world.time;
        first.is_finite().then(|| line(Sign::Time, format!("Works another {}", span(left)), if left < 900.0 { AMBER } else { GREY }))
    }
}

/// What a gantry's destinations say on a world no rocket reaches home from: what does bring cargo there.
fn too_far(w: &World, from: u16, goals: &[engine::launches::Goal]) -> Vec<Line> {
    if from == 0 || goals.iter().any(|g| g.to == 0) {
        return Vec::new();
    }
    let thrown = w.gases.get(from as usize).copied().flatten().or(w.rows[from as usize].gases).is_none_or(|g| g.pa < engine::cooling::FAB_PA);
    vec![line(Sign::Warn, format!("No rocket reaches {} from here", w.bodies[0].name), AMBER), line(Sign::Do, if thrown { "Use a mass driver or your ship" } else { "Take cargo home in your ship" }, GREY)]
}

/// World `b`'s name in a list of all worlds: a moon's with its planet's, so that nobody has to know where Dione is.
fn far_name(w: &World, b: usize) -> String {
    let b = &w.bodies[b];
    match w.bodies.get(b.parent) {
        Some(p) => format!("{} ({})", b.name, p.name),
        None => b.name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every world has its own name in the list of destinations, moons with their planet's, short enough for its row beside the longest trip.
    #[test]
    fn every_destination_is_told_apart_and_fits_its_row() {
        let w = World::new(768, 64, 1);
        let names: Vec<String> = (0..w.bodies.len()).map(|b| far_name(&w, b)).collect();
        assert!(names.iter().any(|n| n == "Luna (Terra)") && names.iter().any(|n| n == "Mars"));
        assert_eq!(names.iter().collect::<std::collections::BTreeSet<_>>().len(), names.len());
        for n in &names {
            // (the list in a narrow window is 336 wide, its row's edges 24 and the gap 8)
            assert!(hud::text_width(n) + hud::text_width("33:00") <= 336.0 - 32.0, "{n}");
        }
    }

    use crate::places::{self, BRIEF, Shown};
    use engine::launches::Route;

    fn gantry(state: State, load: Option<Does>, can: Can) -> Gantry {
        let at = Block { body: 0, face: 0, pos: glam::IVec3::ONE };
        Gantry { at, n: 1, state, load, lacks: vec!["A probe or a landing pad on Callisto".into(); 4], to: 1, trip: Some((1200.0, 48)), burns: Some(12), shape: Some(orbit::SHAPES[4].1), pad: None, route: Some(Route { since: 3000, stopped: false }), can }
    }

    fn pad(n: u16) -> Pad {
        Pad { at: Block { body: 1, face: 0, pos: glam::IVec3::splat(n as i32) }, n, free: 18, coming: 0 }
    }

    /// In every state a card's lines are short, its keys fit, and it has keys only where the player can set it; those for what it holds.
    #[test]
    fn a_gantrys_card_is_short_and_has_the_keys_that_work() {
        let w = World::new(768, 64, 1);
        let plan = Sat { id: orbit::PLANNED, kind: Does::Survey, orbit: orbit::Orbit::polar(&w, 0, w.bodies[0].spawn_point(), 1800.0, 0.0), up: 0.0, until: f64::INFINITY };
        for state in [State::Empty, State::Lacks, State::Ready, State::Fills(299), State::Counts(10), State::Paused, State::Asleep] {
            for load in std::iter::once(None).chain(orbit::PAYLOADS.iter().map(|p| Some(p.kind))) {
                for can in [Can::Set, Can::Alone, Can::Dark, Can::Far] {
                    let mut g = gantry(state, load, can);
                    if holds_sat(&g) {
                        g.lacks = ["propellant canister: 24 of 48", "A carrier rocket", "Open sky: clear what is over the gantry"].map(String::from).to_vec();
                    }
                    let (lines, keys) = card(&w, &g, Some(&plan), &[&pad(1), &pad(2)], |_| "Callisto".into());
                    assert!(lines.iter().all(|l| l.text.chars().count() <= BRIEF), "{lines:?}");
                    assert!(keys.iter().all(|k| hud::text_width(&k.1) <= 260.0), "{keys:?}");
                    assert!(keys.is_empty() || can == Can::Set);
                    // (and all of it is read in the smallest window)
                    for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
                        let shown = Shown { views: View::ALL.to_vec(), view: View::Launches, card: Some(Card { title: "Gantry 12 on Callisto".into(), lines: lines.clone(), acts: keys.clone(), pic: None }), ..Default::default() };
                        assert!(!places::sheet(&shown, w, h).cut, "{w} x {h}: {lines:?} {keys:?}");
                    }
                    let has = |a: Act| keys.iter().any(|k| k.0 == a);
                    assert_eq!((has(Act::Choose), has(Act::Knob(0)), has(Act::Now)), (can == Can::Set && travels(&g), can == Can::Set && holds_sat(&g) && state != State::Paused, can == Can::Set && state == State::Fills(299)), "{g:?}");
                }
            }
        }
    }

    /// Where no rocket reaches home, who picks a destination reads what brings cargo there: a mass driver only where there is no air.
    #[test]
    fn a_gantry_too_far_from_home_says_what_brings_cargo_there() {
        let w = World::new(768, 64, 1);
        let goal = |to| engine::launches::Goal { to, secs: 300.0, fuel: 24 };
        let said = |name: &str, to: u16| too_far(&w, w.bodies.iter().position(|b| b.name == name).unwrap() as u16, &[goal(to)]).into_iter().map(|l| l.text).collect::<Vec<_>>();
        assert!(said("Terra", 1).is_empty() && said("Mars", 0).is_empty());
        assert_eq!(said("Ganymede", 2), ["No rocket reaches Terra from here", "Use a mass driver or your ship"]);
        assert_eq!(said("Titan", 2)[1], "Take cargo home in your ship");
        assert!(["Io", "Titan"].iter().flat_map(|n| said(n, 2)).all(|t| t.chars().count() <= BRIEF));
    }

    #[test]
    fn a_gantrys_row_says_how_it_is() {
        let g = |s| note(&gantry(s, None, Can::Far)).0;
        assert_eq!([State::Empty, State::Lacks, State::Counts(7)].map(g), ["empty", "needs 4", "in 7 s"]);
    }
}
