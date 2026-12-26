//! Server: the dangers of a ship's crossing (ADR 0610, `engine::dangers` and data/dangers.toml have the schedule and the numbers). A meteoroid
//! is told ahead with the side it comes to, and holes the first block of the hull it meets: in the cabin's own wall it leaks the life
//! support's oxygen until it is patched, by hand or by a builder robot aboard; a meteor shield, or any wall outside the cabin's, takes it.
//! A solar storm reaches those aboard through what the ship weighs round them.
//! Nothing of it comes to a ship while anyone aboard is logged off, nor to one that flies with nobody (`watched`): what was on its way
//! then misses, and what leaks waits.
//! shortcut: down on the ground the holes are closed for nothing; carry them in the grid's blocks when landed ships should need repairs.
use engine::notice::{Notice, Tone};
use super::*;
use crate::ships::Ship;
use engine::dangers::{self as dg, Broken, Fault, Told, DANGERS};
use engine::ship;
use glam::IVec3;

/// What ails a ship in flight.
#[derive(Clone, Debug, Default)]
pub(super) struct Hurts {
    /// The cells of its hull with a hole (saved).
    pub(super) holes: BTreeSet<[i32; 3]>,
    /// What broke aboard (saved).
    pub(super) faults: Vec<Fault>,
    /// The meteoroid on its way.
    /// shortcut: not saved, nor is a robot's work on a hole: one on its way at a restart misses.
    coming: Option<Coming>,
    /// The players told of its hurts, so told once more when there are none, or they are no longer aboard.
    told: BTreeSet<u32>,
    /// Seconds a robot has worked on a hole or a fault.
    mending: f64,
    /// The rock it struck this tick (`rocks`), how hard, m/s, and the cell; and the tick its pilot was last told of one ahead.
    pub(super) rock: Option<(f64, IVec3)>,
    pub(super) rock_told: u64,
    /// Told that the oxygen runs out within a minute.
    short: bool,
}

impl Hurts {
    /// The share of its speed the ship still makes.
    pub(super) fn slow(&self) -> f64 {
        if self.faults.iter().any(|f| f.what == Broken::Coolant) { DANGERS.fault.slow } else { 1.0 }
    }

    /// Whether a short circuit has stopped the life support in cell `at` by now.
    pub(super) fn burnt(&self, at: IVec3) -> bool {
        self.faults.iter().any(|f| f.what == Broken::Short && f.at == at.to_array() && f.age >= DANGERS.fault.air_s)
    }
}

/// A meteoroid on its way: the seconds until it strikes, the place it is aimed at, and the side and the cell it was told for.
#[derive(Clone, Copy, Debug)]
struct Coming {
    m: dg::Meteoroid,
    left: f64,
    aim: DVec3,
    side: u8,
    at: IVec3,
}

/// The holes of the ships in flight as saved, by body.
pub type HolesFile = Vec<(u32, Vec<[i32; 3]>)>;
/// What is broken aboard them as saved, alike.
pub type FaultsFile = Vec<(u32, Vec<Fault>)>;

/// Of the storm a player aboard ship at `eye` gets, and of the cosmic rays: the shares through the ship, and whether it is out between
/// bodies. None: not in a ship in flight; one that still stands on its pad is on the ground as its blocks were.
pub(super) fn aboard(ships: &[Ship], world: &World, eye: DVec3) -> Option<([f64; 2], bool)> {
    // (of a small ship on a huge one that one's own hull, and both are where the huge one is)
    let out = |s: &Ship| s.cross.is_some_and(|c| c.from != c.to);
    let inner = ships.iter().rev().filter(|s| !s.launch.stands());
    inner.map(|s| (s, s.aboard.and_then(|a| ships.iter().find(|h| h.body == a.host)).map_or(out(s), out))).find_map(|(s, out)| {
        let b = world.rigid.get(s.body)?;
        let p = b.to_local(eye);
        b.aboard(p).then(|| (dg::shade(b, p, if s.craft.tank > 0.0 { s.flight.fuel / s.craft.tank } else { 0.0 }), out))
    })
}

impl Server {
    /// Whether everyone aboard ship `s` is in the game, and someone is. (One with no name can't come back to it, so isn't waited for.)
    pub(super) fn watched(&self, s: &Ship) -> bool {
        let here = |n: &String| self.clients.iter().any(|c| c.player.name == *n);
        s.riders.keys().any(here) && s.riders.keys().all(|n| n.is_empty() || here(n))
    }

    /// `watched` of a huge ship and the small ones on it together: everyone in them is in the game, and someone is.
    pub(super) fn watched_all(&self, s: &Ship) -> bool {
        let here = |n: &String| self.clients.iter().any(|c| c.player.name == *n);
        let on = || self.ships.iter().filter(|o| o.aboard.is_some_and(|a| a.host == s.body)).flat_map(|o| o.riders.keys()).chain(s.riders.keys());
        on().any(here) && on().all(|n| n.is_empty() || here(n))
    }

    /// Ship k's dangers a tick on.
    pub(super) fn endanger(&mut self, k: usize) {
        let s = &self.ships[k];
        if s.cross.is_none() && s.hurts.coming.is_none() && s.hurts.holes.is_empty() && s.hurts.faults.is_empty() && s.hurts.told.is_empty() {
            return;
        }
        let (dt, step) = (self.ship_dt(k), s.trip.step);
        let watched = self.watched(s);
        // one whose warning is due now
        let due = s.cross.filter(|_| watched && s.hurts.coming.is_none()).and_then(|c| {
            let warn = DANGERS.meteoroid.warn_s;
            dg::met(self.seed, &c).find(|m| (c.gone - step..c.gone).contains(&(m.at - warn))).map(|m| (m, warn))
        });
        if let Some(d) = due {
            self.meteoroid_comes(k, d);
        }
        if !self.ships[k].hurts.holes.is_empty() {
            self.ships[k].trip.leaked += self.leaks(&self.ships[k], &self.ships[k].cabin) * dt;
        }
        let mut struck = None;
        if let Some(c) = self.ships[k].hurts.coming {
            if !watched {
                self.ships[k].hurts.coming = None;
                self.tell_aboard(&self.ships[k], Tone::Info, "hull", "Someone logged off: the meteoroid passes by.");
            } else if c.left > dt {
                self.ships[k].hurts.coming = Some(Coming { left: c.left - dt, ..c });
            } else {
                self.ships[k].hurts.coming = None;
                struck = self.strike_ship(k, &c);
            }
        }
        let strain = self.ships[k].cross.filter(|_| watched).and_then(|c| dg::strains(self.seed, &c).find(|s| (c.gone - step..c.gone).contains(&s.at)));
        if let Some(s) = strain {
            self.breaks(k, &s, None);
        }
        if watched {
            self.ships[k].hurts.faults.iter_mut().for_each(|f| f.age += dt);
        }
        if std::mem::take(&mut self.ships[k].trip.burst) {
            self.overheats(k, watched);
        }
        self.mend(k);
        if struck.is_some() || self.tick.is_multiple_of(TICK_HZ as u64) {
            self.tell_dangers(k, struck);
        }
    }

    /// Meteoroid `d` sent at ship k, and those aboard told.
    pub(super) fn meteoroid_comes(&mut self, k: usize, d: (dg::Meteoroid, f64)) {
        let s = &self.ships[k];
        let Some((aim, (at, out))) = self.world.rigid.get(s.body).zip(d.0.aim(&s.shell)).and_then(|(b, aim)| Some((aim, d.0.struck(b, aim)?))) else { return };
        let n = dg::side(out, s.nose);
        self.ships[k].hurts.coming = Some(Coming { m: d.0, left: d.1, aim, side: n, at });
        // (the warning over the view says where, when and what to do: no card says it too)
        self.tell_dangers(k, None);
    }

    /// It strikes: the cell it meets.
    fn strike_ship(&mut self, k: usize, c: &Coming) -> Option<IVec3> {
        let s = &self.ships[k];
        let b = self.world.rigid.get(s.body)?;
        let (at, _) = c.m.struck(b, c.aim)?;
        let block = b.cell(at);
        let name = BLOCKS.get(block).map_or("hull", |d| d.name.as_str()).to_string();
        let mid = b.to_world(at.as_dvec3() + 0.5);
        let holed = ![*dg::SHIELD_ID, *dg::NACRE_ID].contains(&block) && engine::pipes::FACES.iter().any(|d| s.cabin.contains(&(at + *d)));
        if !holed {
            let line = if block == *dg::SHIELD_ID { "The meteor shield broke the meteoroid up.".into() } else if block == *dg::NACRE_ID { "The meteoroid bounced off the nacre hull.".into() } else { format!("The meteoroid hit the {name} outside the cabin: no leak.") };
            self.tell_aboard(s, Tone::Info, "hull", &line);
            return Some(at);
        }
        if s.hurts.holes.len() < DANGERS.leak.most {
            self.ships[k].hurts.holes.insert(at.to_array());
        }
        self.ships[k].hurts.short = false;
        // (who stands there is hurt, and lives; only those aboard were warned)
        let riders = &self.ships[k].riders;
        for c in self.clients.iter_mut().filter(|c| riders.contains_key(&c.player.name) && !c.creative && c.avatar.is_none() && !c.spectator && c.vitals.dead.is_none() && c.phys.pos.distance(mid) < DANGERS.meteoroid.near_m) {
            let most = c.vitals.health.saturating_sub(1).min(DANGERS.meteoroid.hurts);
            c.vitals.hurt(most, String::new);
        }
        Some(at)
    }

    /// The oxygen ship `s` loses this second by the holes in the walls of `cells`, kg.
    pub(super) fn leaks(&self, s: &Ship, cells: &std::collections::HashSet<IVec3>) -> f64 {
        if s.hurts.holes.is_empty() || !self.watched(s) {
            return 0.0;
        }
        s.hurts.holes.iter().filter(|h| engine::pipes::FACES.iter().any(|d| cells.contains(&(IVec3::from_array(**h) + *d)))).count() as f64 * DANGERS.leak.kg_s
    }

    /// A builder robot in a robot station aboard ship k, with a hull patch in any chest there, patches its holes one by one.
    fn mend(&mut self, k: usize) {
        let s = &self.ships[k];
        if s.hurts.holes.is_empty() && s.hurts.faults.is_empty() {
            return;
        }
        let robot = self.has_robot(s);
        let patches = s.chests.iter().position(|c| items::count(&c.1, *dg::PATCH_ID) > 0);
        let (hole, fault) = (s.hurts.holes.first().copied(), s.hurts.faults.first().copied());
        let dt = self.ship_dt(k);
        let s = &mut self.ships[k];
        let Some((hole, chest)) = hole.zip(patches).filter(|_| robot) else {
            // (no hole it can close: what is broken, which takes it no part)
            s.hurts.mending = if robot && fault.is_some() { s.hurts.mending + dt } else { 0.0 };
            if let Some(f) = fault.filter(|_| s.hurts.mending >= DANGERS.fault.robot_s) {
                s.hurts.mending = 0.0;
                self.mended(k, f.at, "the builder robot");
            }
            return;
        };
        s.hurts.mending += dt;
        if s.hurts.mending >= DANGERS.leak.robot_s && items::take(&mut s.chests[chest].1, *dg::PATCH_ID, 1) {
            s.hurts.mending = 0.0;
            self.used_aboard(*dg::PATCH_ID);
            self.close_hole(k, hole, "A builder robot");
        }
    }

    /// One `item` used up aboard, for the ledgers.
    fn used_aboard(&mut self, item: u16) {
        *self.item_made.entry(item).or_default() -= 1;
        *self.matter_out.entry("ships").or_default() += engine::recipes::mass(item);
    }

    /// The engines of ship k were boosted too hot for too long: its pilot is told, and a coolant pipe bursts where there is a cabin to mend it from (nothing
    /// breaks while someone aboard is logged off).
    fn overheats(&mut self, k: usize, watched: bool) {
        let had = self.ships[k].hurts.faults.len();
        if watched {
            let seed = (self.seed as u64) << 32 ^ self.tick0.wrapping_add(self.tick);
            self.breaks(k, &dg::Strain { at: 0.0, roll: 0.0, seed }, Some(Broken::Coolant));
        }
        // (what broke stands on the screen with what to do: no card says it too)
        if self.ships[k].hurts.faults.len() == had {
            if let Some(c) = self.clients.iter().find(|c| Some(c.player.id) == self.ships[k].pilot) {
                c.tell(Notice::new(Tone::Care, "danger", "The engines overheated", "They cool down for a while"));
            }
        }
    }

    /// Strain `n` on ship k: with its luck something breaks, `what` or one of the things that can; those aboard are told, and what it takes.
    pub(super) fn breaks(&mut self, k: usize, n: &dg::Strain, what: Option<Broken>) {
        let (s, f) = (&self.ships[k], &DANGERS.fault);
        let Some(b) = self.world.rigid.get(s.body) else { return };
        // (what needs mending from inside: a ship with no cabin of its own air has none of it)
        if s.cabin.is_empty() || s.hurts.faults.len() >= f.most {
            return;
        }
        let free = |c: IVec3| !s.hurts.holes.contains(&c.to_array()) && !s.hurts.faults.iter().any(|f| f.at == c.to_array());
        let units: Vec<IVec3> = s.chests.iter().map(|c| c.0).filter(|c| ship::is_air(b.cell(*c)) && free(*c) && engine::pipes::FACES.iter().any(|d| s.cabin.contains(&(*c + *d)))).collect();
        let what = what.unwrap_or(if n.pick(2, 6) == 0 && !units.is_empty() { Broken::Short } else { Broken::Coolant });
        // (engines that push with half their thrust stay cool)
        let spare = (s.craft.thrust / ((s.craft.dry + s.craft.tank) * 9.81)).clamp(1.0, 4.0);
        if n.roll >= f.chance / if what == Broken::Coolant { spare } else { 1.0 } {
            return;
        }
        let from = match what {
            Broken::Short => units,
            // plain walls beside where one can stand, from the feet to the head
            Broken::Coolant => {
                let wall = |c: IVec3| free(c) && b.solid(c) && !ship::is_helm(b.cell(c)) && BLOCKS.get(b.cell(c)).is_some_and(|d| d.model.is_none() && d.opens.is_none() && d.window.is_none() && !d.seat);
                let stands = s.cabin.iter().filter(|c| b.solid(**c - IVec3::Z) && s.cabin.contains(&(**c + IVec3::Z)));
                let mut v: Vec<IVec3> = stands.flat_map(|c| [0, 1].into_iter().flat_map(move |h| engine::pipes::FACES.iter().filter(|d| d.z == 0).map(move |d| *c + *d + IVec3::Z * h))).filter(|c| wall(*c)).collect();
                // (the cabin's cells come in no order)
                v.sort_by_key(|c| c.to_array());
                v.dedup();
                v
            }
        };
        let Some(at) = from.get(n.pick(from.len(), 7)).copied() else { return };
        // (no card: what is broken stands on the screen with what to do until it is mended, `hud::danger`)
        self.ships[k].hurts.faults.push(Fault { at: at.to_array(), what, work: f.by_hand, age: 0.0 });
        self.tell_dangers(k, None);
    }

    /// Client i's place button on cell `at` of ship k: what is broken there is a press nearer to mended. True when something is.
    pub(super) fn tinker(&mut self, i: usize, k: usize, at: IVec3) -> bool {
        let Some(n) = self.ships[k].hurts.faults.iter().position(|f| f.at == at.to_array()) else { return false };
        if self.clients[i].seat.is_some() {
            self.clients[i].link.send(ToClient::Notice(Notice::new(Tone::Care, "danger", "Get up first", "Then right click it to mend it")));
            return true;
        }
        let c = &mut self.clients[i];
        if c.busy(self.tick, 3) {
            return true;
        }
        c.swing = c.swing.wrapping_add(1);
        let f = &mut self.ships[k].hurts.faults[n];
        let (part, most) = (f.what.part_id(), DANGERS.fault.with_part);
        let used = !c.creative && f.work > most && items::take(&mut c.slots, part, 1);
        if used || c.creative {
            f.work = f.work.min(most);
        }
        c.inv_dirty |= used;
        f.work = f.work.saturating_sub(1);
        let done = f.work == 0;
        if used {
            self.used_aboard(part);
        }
        if done {
            let who = self.clients[i].player.name.clone();
            self.mended(k, at.to_array(), if who.is_empty() { "You" } else { &who });
        } else {
            self.tell_dangers(k, None);
        }
        true
    }

    /// Those aboard ship `s` told of something that just happened to it.
    fn card_aboard(&self, s: &Ship, title: &str, line: &str) {
        for c in self.clients.iter().filter(|c| s.pilot == Some(c.player.id) || s.riders.contains_key(&c.player.name)) {
            c.link.send(ToClient::Notice(Notice::new(Tone::Good, "danger", title, line)));
        }
    }

    fn mended(&mut self, k: usize, at: [i32; 3], who: &str) {
        let faults = &mut self.ships[k].hurts.faults;
        let Some(n) = faults.iter().position(|f| f.at == at) else { return };
        let what = faults.remove(n).what;
        self.card_aboard(&self.ships[k], if what == Broken::Coolant { "The leak is mended" } else { "The wiring is mended" }, &format!("Thanks to {}", if who == "You" { "you" } else { who }));
        self.tell_dangers(k, None);
    }

    /// Why the crew of ship k can't sleep now: a hole, a fault or a meteoroid on its way that nothing aboard sees to by itself.
    pub(super) fn wakes(&self, k: usize) -> Option<(&'static str, &'static str)> {
        let s = &self.ships[k];
        let (h, b) = (&s.hurts, self.world.rigid.get(s.body)?);
        let robot = self.has_robot(s);
        let patches = robot && s.chests.iter().any(|c| items::count(&c.1, *dg::PATCH_ID) > 0);
        if !patches && !h.holes.is_empty() {
            return Some(("No sleep: the hull leaks", "Patch the hole first"));
        }
        if !patches && h.coming.is_some_and(|c| b.cell(c.at) != *dg::SHIELD_ID && engine::pipes::FACES.iter().any(|d| s.cabin.contains(&(c.at + *d)))) {
            return Some(("No sleep: a meteoroid comes", "Wait until it has struck"));
        }
        (!robot && h.faults.iter().any(|f| f.what == Broken::Coolant || !self.spare_air(s, f.at))).then_some(("No sleep: something is broken", "Mend it first"))
    }

    fn close_hole(&mut self, k: usize, hole: [i32; 3], who: &str) {
        self.ships[k].hurts.holes.remove(&hole);
        self.ships[k].hurts.short = false;
        let more = match self.ships[k].hurts.holes.len() {
            0 => "the hull is whole again".to_string(),
            1 => "one more to go".into(),
            n => format!("{n} more to go"),
        };
        self.tell_aboard(&self.ships[k], Tone::Good, "hull", &format!("{who} patched a hole: {more}."));
        self.tell_dangers(k, None);
    }

    /// Client i's place button on cell `at` of ship k: a hole there is patched. True when that is all the press did: a door or a cockpit with a
    /// hole works as ever for one with no patch, and so does the seat one sits in.
    pub(super) fn patch(&mut self, i: usize, k: usize, at: IVec3) -> bool {
        let (hole, s) = (at.to_array(), &self.ships[k]);
        if !s.hurts.holes.contains(&hole) || self.clients[i].seat.is_some() {
            return false;
        }
        let m = self.world.rigid.get(s.body).map_or(0, |b| b.cell(at));
        let c = &mut self.clients[i];
        let has = c.creative || items::count(&c.slots, *dg::PATCH_ID) > 0;
        if !has && (ship::is_helm(m) || BLOCKS.get(m).is_some_and(|d| d.opens.is_some())) {
            return false;
        }
        if c.busy(self.tick, 4) {
            return true;
        }
        if !has {
            c.tell(Notice::new(Tone::Bad, "leak", "Air leaks out here", "Use a hull patch on it: rubber and a hull panel"));
            return true;
        }
        if !c.creative && items::take(&mut c.slots, *dg::PATCH_ID, 1) {
            c.inv_dirty = true;
            self.used_aboard(*dg::PATCH_ID);
        }
        let who = self.clients[i].player.name.clone();
        self.close_hole(k, hole, if who.is_empty() { "You" } else { &who });
        true
    }

    /// How the air of holed ship `s` stands: the least any of its leaking cabins has left, each by the life supports that stand in it.
    fn air_left(&self, s: &Ship) -> dg::Air {
        let Some(b) = self.world.rigid.get(s.body).filter(|_| self.watched(s)) else { return dg::Air::Waits };
        let mut cabins: Vec<(std::collections::HashSet<IVec3>, f64)> = Vec::new();
        for (at, slots) in s.chests.iter().filter(|c| ship::is_air(b.cell(c.0))) {
            let kg = luna::oxygen(slots).max(0.0);
            match cabins.iter_mut().find(|c| engine::pipes::FACES.iter().any(|d| c.0.contains(&(*at + *d)))) {
                Some(c) => c.1 += kg,
                None => cabins.push((ship::cabin(b, *at, luna::ROOM_MAX), kg)),
            }
        }
        let least = cabins.iter().map(|(cells, kg)| (kg, self.leaks(s, cells))).filter(|c| c.1 > 0.0).map(|(kg, lost)| kg / lost).fold(f64::INFINITY, f64::min);
        match least {
            t if t < 1.0 => dg::Air::Gone,
            t if t.is_finite() => dg::Air::Lasts(t as f32),
            _ => dg::Air::Shut,
        }
    }

    /// Those aboard ship k told how it stands, while anything ails it, and once after; and who left it, that it is theirs no more.
    pub(super) fn tell_dangers(&mut self, k: usize, struck: Option<IVec3>) {
        let s = &self.ships[k];
        let any = !s.hurts.holes.is_empty() || !s.hurts.faults.is_empty() || s.hurts.coming.is_some() || struck.is_some();
        if !any && s.hurts.told.is_empty() {
            return;
        }
        let air = if s.hurts.holes.is_empty() { dg::Air::Shut } else { self.air_left(s) };
        let told = Told {
            body: s.body,
            holes: s.hurts.holes.iter().copied().collect(),
            coming: s.hurts.coming.map(|c| (c.side, c.left as f32, c.at.to_array())),
            struck: struck.map(|c| c.to_array()),
            air,
            faults: s.hurts.faults.clone(),
        };
        let mut now = BTreeSet::new();
        for c in &self.clients {
            if any && s.riders.contains_key(&c.player.name) {
                c.link.send(ToClient::Danger(Some(told.clone())));
                now.insert(c.player.id);
            } else if s.hurts.told.contains(&c.player.id) {
                c.link.send(ToClient::Danger(None));
            }
        }
        let short = matches!(air, dg::Air::Lasts(t) if t < 60.0) && !s.hurts.short;
        if short {
            self.tell_aboard(s, Tone::Bad, "air", "Oxygen for under a minute: patch the hull or put a space suit on.");
        }
        let h = &mut self.ships[k].hurts;
        h.short |= short;
        h.told = now;
    }

    /// Ship `s` comes to rest as blocks: its holes closed, and those aboard told nothing ails it any more.
    pub(super) fn healed(&self, s: &Ship) {
        for c in self.clients.iter().filter(|c| s.hurts.told.contains(&c.player.id)) {
            c.link.send(ToClient::Danger(None));
        }
        if !s.hurts.holes.is_empty() {
            self.tell_aboard(s, Tone::Good, "hull", "Landed: the hull is whole again.");
        } else if !s.hurts.faults.is_empty() {
            self.card_aboard(s, "Landed", "What broke on the way is mended");
        }
    }

    /// What a pilot is told of a trip of `secs` seconds, `say`, and after it a solar storm on now or told of, or one a weather satellite sees
    /// come on the way.
    pub(super) fn storm_ahead(&self, say: String, secs: f64) -> String {
        use engine::radiation::{storm, storm_start, Storm};
        let t = self.world.time;
        let when = match storm(self.seed, t) {
            Storm::On(_) => "now".to_string(),
            Storm::Warn(s) => format!("in {s:.0} s"),
            // (the clock of the storms runs with the world's, the trip's in seconds)
            Storm::Calm if self.weather_watch() => match (0..).map(|k| storm_start(self.seed, k)).find(|s| *s > t).map(|s| s - t) {
                Some(s) if s < secs => format!("in {:.0} min", (s / 60.0).max(1.0)),
                _ => return say,
            },
            Storm::Calm => return say,
        };
        format!("{say}{}Solar storm {when}.", if say.is_empty() { "" } else { " " })
    }

    /// The holes of the ships in flight as saved and hashed.
    pub(super) fn holes_file(&self) -> HolesFile {
        self.ships.iter().filter(|s| !s.hurts.holes.is_empty()).map(|s| (s.body, s.hurts.holes.iter().copied().collect())).collect()
    }

    /// What is broken aboard them, alike.
    pub(super) fn faults_file(&self) -> FaultsFile {
        self.ships.iter().filter(|s| !s.hurts.faults.is_empty()).map(|s| (s.body, s.hurts.faults.clone())).collect()
    }

    pub(super) fn load_faults(&mut self, f: &FaultsFile) {
        for (body, faults) in f {
            let Some(b) = self.world.rigid.get(*body) else { continue };
            if let Some(s) = self.ships.iter_mut().find(|s| s.body == *body) {
                s.hurts.faults = faults.iter().filter(|f| b.solid(IVec3::from_array(f.at)) && f.age.is_finite() && f.work > 0).take(DANGERS.fault.most).copied().collect();
            }
        }
    }

    /// The holes of a save put back, where the hull still has a block.
    pub(super) fn load_holes(&mut self, f: &HolesFile) {
        for (body, holes) in f {
            let Some(b) = self.world.rigid.get(*body) else { continue };
            if let Some(s) = self.ships.iter_mut().find(|s| s.body == *body) {
                s.hurts.holes = holes.iter().filter(|h| b.solid(IVec3::from_array(**h))).take(DANGERS.leak.most).copied().collect();
            }
        }
    }
}
