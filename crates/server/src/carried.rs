//! Small ships that stand on a huge one (ADR 0628): a ship too big to land has `docking clamp`s on its hull; a small ship picks it on the
//! map as it does the station, comes in from above, is held on a clamp and goes wherever the huge one goes, its tanks filled from there. Jump,
//! or another goal, takes it off again.
//! shortcut: what stands on a huge ship weighs nothing for its engines, and on its way in a small one passes through whatever is there.
use engine::notice::Tone;
use super::ships::{bring, kind_of, minutes, Berth, Not, Plan, Ship};
use super::*;
use engine::rigid::Rigid;
use engine::ship::{self, Dock, Goal, SHIPS};
use glam::{DQuat, IVec3};

/// How far over the hull a ship waits before it comes down on its clamp, and from where it is let go, m.
const OVER: f64 = 10.0;
const LEAVE: f64 = 25.0;
/// Where the way there ends, over the clamp, m.
const ARRIVE: f64 = 30.0;
/// It turns to the huge ship's nose at most this fast, rad/s, and is moved on or off at most this fast, m/s.
const TURN: f64 = 0.6;
const PACE: f64 = 6.0;
/// A huge ship keeps this share of its tanks for itself.
const KEEPS: f64 = 0.25;
/// Tanks fill in this many seconds, whatever their size, as at the station.
const FILL_S: f64 = 15.0;
/// The most clamps of one ship that are looked at.
const CLAMPS: usize = 32;

/// A ship on another's clamp, or on its last metres to or from it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Aboard {
    /// The huge ship's body, and the clamp's cell in it.
    pub host: u32,
    pub at: IVec3,
    /// Where its middle stands on it, in the huge ship's cells, and how it is turned against that ship there. (Kept: a door swung in its hull does not move it.)
    pub mid: DVec3,
    pub to: DQuat,
    /// How far it still is from there, m, and how it is turned now.
    pub off: DVec3,
    pub turn: DQuat,
    /// On its way off.
    pub leaves: bool,
    /// How its tanks stand (`Away`: it is not down yet; saved as such, it is found anew).
    pub fuel: Dock,
}

/// The ships carried, as saved: each one's body and what holds it.
pub type CarriedFile = Vec<(u32, Aboard)>;

/// The cells of `body` that are docking clamps.
pub(super) fn clamps(body: &Rigid) -> Vec<IVec3> {
    let d = body.dims;
    let at = |j: usize| IVec3::new(j as i32 % d.x, j as i32 / d.x % d.y, j as i32 / (d.x * d.y));
    body.cells.iter().enumerate().filter(|c| *c.1 == *ship::CLAMP_ID).map(|c| at(c.0)).take(CLAMPS).collect()
}

/// The box of the hull `shell`, its cells' outsides, turned by `turn` with its middle of mass `com` at `at`.
fn hull_box(shell: &[DVec3], com: DVec3, turn: DQuat, at: DVec3) -> (DVec3, DVec3) {
    shell.iter().map(|c| at + turn * (*c - com)).fold((DVec3::MAX, DVec3::MIN), |(a, b), c| (a.min(c - 0.5), b.max(c + 0.5)))
}

/// Where a ship of `shell` with its middle of mass at `com` and its nose along `nose` stands on the clamp at `at` of `host`: its turn against that ship, nose to its nose, and
/// its middle of mass in that ship's cells. The two ships' cells line up.
fn stand(shell: &[DVec3], com: DVec3, nose: DVec3, host_nose: DVec3, at: IVec3) -> (DQuat, DVec3) {
    let turn = DQuat::from_rotation_z(host_nose.y.atan2(host_nose.x) - nose.y.atan2(nose.x));
    let (lo, hi) = hull_box(shell, com, turn, DVec3::ZERO);
    let mid = at.as_dvec3() + DVec3::new(0.5, 0.5, 1.0) - DVec3::new((lo.x + hi.x) * 0.5, (lo.y + hi.y) * 0.5, lo.z);
    // (a hull an even number of cells wide stands half a cell aside)
    let c = shell.first().map_or(mid, |c| mid + turn * (*c - com));
    let snap = |x: f64| (x - 0.5 + 1e-6).floor() + 0.5 - x;
    let aside = |x: f64| { let d = snap(x); if d < -0.5 { d + 1.0 } else { d } };
    (turn, mid + DVec3::new(aside(c.x), aside(c.y), 0.0))
}

impl Server {
    /// The huge ship that goal number `n` is.
    pub(super) fn host(&self, n: u16) -> Option<&Ship> {
        self.ships.iter().find(|h| h.craft.orbit && Goal::host(h.body) == Goal::Host(n))
    }

    /// The clamp of huge ship `h` where ship `s`, `b` its body, fits, its turn there and its middle in that ship's cells.
    fn clamp_for(&self, s: &Ship, b: &Rigid, h: &Ship) -> Result<(IVec3, DQuat, DVec3), Not> {
        let gone = || Not::new("Gone", "");
        let (hb, com) = (self.world.rigid.get(h.body).ok_or_else(gone)?, b.shape.as_ref().ok_or_else(gone)?.com);
        let others: Vec<(IVec3, (DVec3, DVec3))> = self.ships.iter().filter(|o| o.body != s.body).filter_map(|o| {
            let a = o.aboard.filter(|a| a.host == h.body)?;
            Some((a.at, hull_box(&o.shell, self.world.rigid.get(o.body)?.shape.as_ref()?.com, a.to, a.mid)))
        }).collect();
        let whole = h.clamps.iter().filter(|c| hb.cell(**c) == *ship::CLAMP_ID);
        let (mut any, mut free) = (false, false);
        for at in whole.copied() {
            any = true;
            if others.iter().any(|o| o.0 == at) {
                continue;
            }
            free = true;
            let (turn, mid) = stand(&s.shell, com, s.nose, h.nose, at);
            let (lo, hi) = hull_box(&s.shell, com, turn, mid);
            let meets = |o: &(DVec3, DVec3)| (lo + 0.1).cmplt(o.1).all() && (o.0 + 0.1).cmplt(hi).all();
            if !others.iter().any(|o| meets(&o.1)) && !s.shell.iter().any(|c| hb.solid((mid + turn * (*c - com)).floor().as_ivec3())) {
                return Ok((at, turn, mid));
            }
        }
        Err(match (any, free) {
            (false, _) => Not::new("No docking clamp", "Put one on top of that ship's hull."),
            (_, false) => Not::new("Clamps taken", "Every docking clamp has a ship."),
            _ => Not::new("No room", "That ship's hull, or another ship, is in the way at its clamps."),
        })
    }

    /// Where ship `s`, `b` its body, is bound that it docks: its clamp on a huge ship, or its berth at the station or the yard (`berth`).
    pub(super) fn goal_berth(&self, s: &Ship, b: &Rigid) -> Option<Berth> {
        let Some(Goal::Host(n)) = s.to.map(Goal::of) else { return self.berth(s, b) };
        let h = self.host(n).filter(|h| h.cross.is_none())?;
        let (_, turn, mid) = self.clamp_for(s, b, h).ok()?;
        let hb = self.world.rigid.get(h.body)?;
        let (at, rot) = (hb.to_world(mid), (hb.rot * turn).normalize());
        Some(Berth { over: self.world.near(hb.pos), at, rot, turn: rot, clear: 0.0, off: at + hb.rot * DVec3::Z * ARRIVE })
    }

    /// The propellant for `kind` engines that huge ship `h` has to give, kg: over what it keeps of its own, and in its chests.
    pub(super) fn host_fuel(&self, host: u32, kind: &str) -> f64 {
        let Some((h, hb)) = self.ships.iter().find(|h| h.body == host).zip(self.world.rigid.get(host)) else { return 0.0 };
        // (what it burns on its way to another world is its own)
        let own = if h.cross.is_none() && h.auto.is_none() && kind_of(&hb.cells) == kind { (h.flight.fuel - h.craft.tank * KEEPS).max(0.0) } else { 0.0 };
        let fuels = SHIPS.fuel.iter().filter(|f| f.engine == kind).filter_map(|f| Some((ITEMS.named(&f.item)?, f.kg)));
        own + fuels.map(|(item, kg)| h.chests.iter().flat_map(|c| c.1.iter().flatten()).filter(|x| x.item == item).map(|x| x.n as f64 * kg).sum::<f64>()).sum::<f64>()
    }

    /// Up to `kg` for `kind` engines out of the huge ship `host`: its tanks first, then the canisters or cells in its chests, whole ones; what they held.
    fn take_host_fuel(&mut self, host: u32, kind: &str, kg: f64) -> f64 {
        let same = self.world.rigid.get(host).is_some_and(|b| kind_of(&b.cells) == kind);
        let Some(h) = self.ships.iter_mut().find(|h| h.body == host) else { return 0.0 };
        let mut got = if same && h.cross.is_none() && h.auto.is_none() { (h.flight.fuel - h.craft.tank * KEEPS).clamp(0.0, kg) } else { 0.0 };
        h.flight.fuel -= got;
        for f in SHIPS.fuel.iter().filter(|f| f.engine == kind) {
            let Some(item) = ITEMS.named(&f.item) else { continue };
            for slots in h.chests.iter_mut().map(|c| &mut c.1) {
                for j in 0..slots.len() {
                    let Some(x) = slots[j].filter(|x| x.item == item && got < kg - 1e-6) else { continue };
                    let n = (((kg - got) / f.kg).ceil() as u16).clamp(1, x.n);
                    got += n as f64 * f.kg;
                    slots[j] = (x.n > n).then_some(Stack { n: x.n - n, ..x });
                    *self.item_made.entry(item).or_default() -= n as i64;
                    let mut out = engine::recipes::mass(item) * n as f64;
                    // (the empties stay there, as far as it has room)
                    if let Some(e) = f.empties(n) {
                        let kept = e.n - items::give(slots, e);
                        *self.item_made.entry(e.item).or_default() += kept as i64;
                        out -= engine::recipes::mass(e.item) * kept as f64;
                    }
                    *self.matter_out.entry("ships").or_default() += out;
                }
            }
        }
        got
    }

    /// Whether ship k at `p` can go and stand on huge ship `h`, and what its pilot is told.
    pub(super) fn to_host(&self, s: &Ship, h: &Ship, creative: bool, b: &Rigid) -> Result<Plan, Not> {
        let Some(hb) = self.world.rigid.get(h.body) else { return Err(Not::new("Gone", "")) };
        if h.cross.is_some() {
            return Err(Not::new("Under way", "Wait until that ship is there."));
        }
        self.clamp_for(s, b, h)?;
        let (kind, here, over) = (kind_of(&b.cells), self.world.near(b.pos), self.world.near(hb.pos));
        let far = if here == over { Some(0.0) } else { ships::trip(&self.world, &b.cells, here, over, s.craft.orbit) };
        let Some(far) = far else { return Err(Not::new("Too far", "Needs better engines.")) };
        let near = b.pos.distance(hb.pos) < 500.0;
        let need = if near { 0.0 } else { self.cost_up(&s.craft, s.craft.dry + s.flight.fuel, b.pos, over, hb.pos) };
        if ship::reach(&s.craft, s.flight.fuel) < need {
            return Err(Not::new("Too little fuel", Self::short(&s.craft, need)));
        }
        let say = if creative || self.host_fuel(h.body, kind) >= 1.0 { "It carries you wherever it goes." } else { "No fuel for this ship there." };
        Ok(Plan { to: Some(Goal::host(h.body).code()), landing: false, back: true, short: minutes(far + ship::hop(kind) + 25.0), say: say.into() })
    }

    /// The pilot, client i, of ship k picks the huge ship of goal number `n`; what the pilot is told.
    pub(super) fn bind_host(&self, i: usize, s: &mut Ship, n: u16) -> String {
        let plan = match self.host(n).zip(self.world.rigid.get(s.body)) {
            Some(_) if s.craft.orbit => Err(Not::new("Too big", "Only small ships dock on another.")),
            Some((h, b)) => self.to_host(s, h, self.clients[i].creative, b),
            None => Err(Not::new("Gone", "")),
        };
        s.bind("Big ship", plan)
    }

    /// The huge ships that small ship `s` can go and stand on, or why not, as its pilot's map lists them.
    pub(super) fn host_ways(&self, s: &Ship, creative: bool) -> Vec<ship::Way> {
        let Some(b) = self.world.rigid.get(s.body).filter(|_| !s.craft.orbit) else { return Vec::new() };
        let all = self.ships.iter().filter(|h| h.craft.orbit && h.body != s.body);
        all.map(|h| {
            let to = Goal::host(h.body).code();
            if s.aboard.is_some_and(|a| a.host == h.body) {
                return ship::Way { to, can: ship::Can::Here, back: true, short: "You are docked here".into(), say: "Jump casts off.".into() };
            }
            match self.to_host(s, h, creative, b) {
                Ok(p) => ship::Way { to, can: ship::Can::Go, back: p.back, short: p.short, say: p.say },
                Err(n) => ship::Way { to, can: ship::Can::No, back: true, short: n.short, say: n.say },
            }
        }).collect()
    }

    /// Ship `s` with its `body`, bound for a huge ship and near it, is held by that ship from now on.
    pub(super) fn catch(&self, s: &mut Ship, body: &Rigid) {
        let Some(Goal::Host(n)) = s.to.map(Goal::of) else { return };
        let Some(h) = self.host(n) else { return };
        let (Ok((at, to, mid)), Some(hb)) = (self.clamp_for(s, body, h), self.world.rigid.get(h.body)) else { return };
        s.dock = Dock::Away;
        s.aboard = Some(Aboard { host: h.body, at, mid, to, off: hb.to_local(body.pos) - mid, turn: (hb.rot.inverse() * body.rot).normalize(), leaves: false, fuel: Dock::Away });
    }

    /// Ship `s`, at `at`, let go of: it flies on beside the ship that held it.
    fn let_off(&self, s: &mut Ship, at: DVec3, line: &str) {
        s.aboard = None;
        // (its people came to this world on the big one: the way down is where they arrive)
        let near = self.world.near(at);
        if near != 0 {
            self.came(s, near);
        }
        s.dock = Dock::Away;
        if matches!(s.to.map(Goal::of), Some(Goal::Host(_))) {
            // (nobody at the helm: it lands by itself)
            (s.to, s.landing) = (None, s.pilot.is_none());
        }
        self.tell_aboard(s, Tone::Info, "ship", line);
    }

    /// Ship `s` with its `body` a tick on while a huge ship holds it, `rise` its pilot's jump: it goes where that one goes, comes down on its clamp or
    /// rises off it, and its tanks fill. False: nothing holds it.
    pub(super) fn go_along(&mut self, s: &mut Ship, body: &mut Rigid, rise: bool) -> bool {
        let Some(mut a) = s.aboard else { return false };
        let held = self.ships.iter().find(|h| h.body == a.host).zip(self.world.rigid.get(a.host)).filter(|(_, hb)| hb.cell(a.at) == *ship::CLAMP_ID);
        let Some((h, hb)) = held else {
            self.let_off(s, body.pos, "The docking clamp is gone: the ship flies by itself.");
            return false;
        };
        let goal = s.to.map(Goal::of);
        // off it: a jump, or a goal elsewhere once the tanks are as full as they get; between two bodies nothing leaves
        let on = goal != Some(Goal::host(a.host)) && !(matches!(goal, Some(Goal::Via(_))) && matches!(a.fuel, Dock::Away | Dock::Filling));
        if h.cross.is_none() && h.auto.is_none() {
            a.leaves |= rise || on;
        } else {
            // (one on its way off comes down again, and where it was to go is asked anew over there)
            if on || a.leaves || rise && self.tick.is_multiple_of(TICK_HZ as u64) {
                self.tell_aboard(s, Tone::Info, "ship", "The big ship is under way: this ship stays on it until it is there.");
            }
            (a.leaves, s.to, s.landing) = (false, Some(Goal::host(a.host).code()), false);
        }
        // turned nose to nose, high over the hull until it is over its clamp, then down
        let d = a.to * a.turn.inverse();
        let d = if d.w < 0.0 { -d } else { d }.to_scaled_axis();
        a.turn = (DQuat::from_scaled_axis(d.clamp_length_max(TURN * self.dt)) * a.turn).normalize();
        let flat = a.off.x.hypot(a.off.y);
        let to = match a.leaves {
            true => DVec3::new(a.off.x, a.off.y, LEAVE),
            _ if flat < 0.05 && d.length() < 0.02 => DVec3::ZERO,
            _ if flat < 0.05 || a.off.z > OVER - 0.5 => DVec3::Z * OVER,
            _ => DVec3::new(a.off.x, a.off.y, OVER),
        };
        let way = to - a.off;
        a.off += way.clamp_length_max((way.length() * 0.5 + 0.5).min(PACE) * self.dt);
        body.rot = (hb.rot * a.turn).normalize();
        body.pos = hb.to_world(a.mid + a.off);
        (body.v, body.w, body.asleep, body.idle) = (hb.v, DVec3::ZERO, false, 0.0);
        (s.flight.v, s.flight.burn, s.still, s.flew, s.landing) = (h.flight.v, 0.0, 0.0, true, s.landing && a.leaves);
        s.aboard = Some(a);
        if a.leaves {
            if a.off.z > LEAVE - 0.1 {
                self.let_off(s, body.pos, "Clear of the big ship.");
            }
            return true;
        }
        if a.off.length() > 0.05 || !self.tick.is_multiple_of(TICK_HZ as u64) {
            return true;
        }
        let kind = kind_of(&body.cells);
        let creative = s.pilot.is_some_and(|p| self.clients.iter().any(|c| c.player.id == p && c.creative));
        let room = s.craft.tank - s.flight.fuel;
        let store = if creative { room } else { self.host_fuel(a.host, kind) };
        let mut kg = room.min(store).min(s.craft.tank / FILL_S).max(0.0);
        if !creative && kg > 0.0 {
            kg = self.take_host_fuel(a.host, kind, kg).min(room);
        }
        s.flight.fuel += kg;
        let fuel = if s.craft.tank - s.flight.fuel < 1.0 { Dock::Full } else if store - kg < 1.0 { Dock::Dry } else { Dock::Filling };
        if a.fuel != fuel {
            a.fuel = fuel;
            s.aboard = Some(a);
            let line = match fuel {
                Dock::Filling => "Docked on the big ship, tanks filling.".to_string(),
                Dock::Full => "Docked on the big ship, tanks full. Jump casts off.".into(),
                _ => format!("Docked on the big ship. {} Jump casts off.", FUEL_THERE[(kind != ship::CHEMICAL) as usize]),
            };
            self.tell_aboard(s, Tone::Info, "ship", &line);
        }
        let Some(Goal::Via(t)) = s.to.map(Goal::of).filter(|_| fuel != Dock::Filling) else { return true };
        // (as asked now: that ship may have given less than was reckoned on)
        s.to = Some(Goal::host(a.host).code());
        let line = s.bind(&self.world.rows[t as usize].name, self.to_body(s, body, t as usize, s.aim.filter(|a| a.0 == t).map(|a| a.1), creative));
        self.tell_aboard(s, Tone::Info, "ship", &line);
        true
    }

    /// The carried ship each client is aboard, before any ship moves this tick: that one alone takes it along, and it nobody else. Empty: none is carried.
    pub(super) fn on_carried(&self) -> Vec<Option<u32>> {
        let held: Vec<&Rigid> = self.ships.iter().filter(|s| s.aboard.is_some()).filter_map(|s| self.world.rigid.get(s.body)).collect();
        if held.is_empty() {
            return Vec::new();
        }
        self.clients.iter().map(|c| held.iter().find(|b| b.aboard(b.to_local(c.phys.pos))).map(|b| b.id)).collect()
    }

    /// Whether ships stand on huge ship `body`, or are on their last metres to or from it.
    pub(super) fn carries(&self, body: u32) -> bool {
        self.ships.iter().any(|o| o.aboard.is_some_and(|a| a.host == body))
    }

    pub(super) fn carried_file(&self) -> CarriedFile {
        self.ships.iter().filter_map(|s| Some((s.body, Aboard { fuel: Dock::Away, ..s.aboard? }))).collect()
    }

    /// The carried ships of a save, after its ships and yards; one whose huge ship is not there flies by itself.
    pub(super) fn load_carried(&mut self, f: &CarriedFile) {
        for (id, a) in f {
            let whole = a.off.is_finite() && a.off.abs().max_element() < 1000.0 && a.turn.is_finite() && (0.1..10.0).contains(&a.turn.length()) && a.to.is_finite() && (0.1..10.0).contains(&a.to.length()) && a.mid.is_finite() && a.mid.abs().max_element() < 1000.0;
            let host = self.ships.iter().any(|h| h.body == a.host && h.craft.orbit) && self.world.rigid.get(a.host).is_some_and(|b| b.cell(a.at) == *ship::CLAMP_ID);
            if let Some(s) = self.ships.iter_mut().find(|s| s.body == *id && s.body != a.host && !s.craft.orbit).filter(|_| whole && host) {
                s.aboard = Some(Aboard { turn: a.turn.normalize(), to: a.to.normalize(), fuel: Dock::Away, ..*a });
                (s.cross, s.landing) = (None, false);
            }
        }
    }
}

/// What a huge ship lacks for a small one's engines, kerosene and fusion.
const FUEL_THERE: [&str; 2] = ["Put propellant canisters in one of its chests to fill these tanks.", "Put fusion cells in one of its chests to fill these tanks."];

/// What a ship at a station, a yard or on a huge ship lacks, in words.
pub(super) fn bring_to(s: &Ship, kind: &str) -> &'static str {
    if s.aboard.is_some() { FUEL_THERE[(kind != ship::CHEMICAL) as usize] } else { bring(s.yard.is_some(), kind) }
}
