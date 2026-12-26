//! Server: what the dials show (ADR 0615, `engine::dials`): four times a second the numbers of everything in flight that has one aboard, once a second each
//! dial's on a wall; told to everyone when they change.
use engine::notice::{Notice, Tone};
use super::*;
use engine::dials::{self, Kind as Dial, Reading};
use engine::liquid::Ground;
use engine::power::{Kind, MACHINES};
use engine::vitals::{self, Level};

/// Every dial that stands, and what everyone was last told of them (not saved: read anew).
#[derive(Default)]
pub(super) struct Dials {
    pub(super) at: BTreeMap<PileKey, Dial>,
    walls: BTreeMap<PileKey, (f32, u8)>,
    ships: BTreeMap<u32, Reading>,
    /// The dials that keep a rule.
    kept: BTreeMap<Place, Kept>,
}

/// How a dial stands with its rule: whether it holds, the seconds its alarm rings on, and whether a door it should move is still held by someone in it.
#[derive(Clone, Copy, Debug, Default)]
struct Kept {
    on: bool,
    rings: u8,
    owes: bool,
}

/// The tanks walked in one reading, each cell of one with what the whole of it holds and could hold: many gauges on a big tank walk it once.
type Tanks = HashMap<PileKey, (f64, f64)>;

/// Where a dial is: standing in a cell, or in a cell of a rigid body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Wall(PileKey),
    Aboard(u32, [i32; 3]),
}

/// Which rule is kept in `slots`, a dial's (as a sign's text, `signs::is_text`); 0: none.
fn kept(slots: Option<&Vec<Slot>>) -> u8 {
    slots.and_then(|s| s.first().copied().flatten()).map_or(0, |s| s.payload as u8)
}

/// The rule after `n` of dial `m`, as its slots, and in words.
pub(super) fn next(m: u16, d: Dial, n: u8) -> (Option<Vec<Slot>>, String) {
    let n = if dials::rule(d, n + 1).is_some() { n + 1 } else { 0 };
    let slots = (n > 0).then(|| {
        // (as many slots as a chest's: a save holds no other kind of list)
        let mut v = vec![None; items::CHEST_SLOTS];
        v[0] = Some(Stack { item: engine::edit::turned_of(m), n: 1, payload: n as u64 });
        v
    });
    let name = ITEMS.name(engine::edit::turned_of(m));
    (slots, match dials::rule(d, n) {
        Some(r) => format!("{name}: {}. Use again: next.", r.words(d)),
        None => format!("{name}: no rule. Use again: next."),
    })
}

/// `v` to a hundredth, or to three figures: a needle does not show more, and a reading is sent only as it changes.
fn round(v: f64) -> f32 {
    if v.abs() < 1.0 { return ((v * 100.0).round() / 100.0) as f32 }
    let e = 10f64.powf(v.abs().log10().floor() - 2.0);
    ((v / e).round() * e) as f32
}

impl Server {
    /// The dials this tick's edits (or a save's) set or took.
    pub(super) fn note_dials(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            match dials::of(m).filter(|k| *k != Dial::Level) {
                Some(k) => self.dials.at.insert(key(b), k),
                None => self.dials.at.remove(&key(b)),
            };
        }
    }

    /// Everything the dials show now, for one who joins.
    pub(super) fn dials_told(&self) -> Option<ToClient> {
        let d = &self.dials;
        (!d.walls.is_empty() || !d.ships.is_empty()).then(|| ToClient::Dials { ships: d.ships.iter().map(|(b, r)| (*b, Some(*r))).collect(), walls: d.walls.iter().map(|(k, v)| (unkey(*k), Some(*v))).collect() })
    }

    /// The dials read, and what changed told to everyone.
    pub(super) fn read_dials(&mut self, changed: &mut Vec<(Block, u16)>) {
        if !self.tick.is_multiple_of(TICK_HZ as u64 / 4) {
            return;
        }
        let now: BTreeMap<u32, Reading> = self.ships.iter().filter_map(|s| Some((s.body, self.reading(s)?))).collect();
        let mut ships: Vec<(u32, Option<Reading>)> = now.iter().filter(|(b, r)| self.dials.ships.get(b) != Some(r)).map(|(b, r)| (*b, Some(*r))).collect();
        ships.extend(self.dials.ships.keys().filter(|b| !now.contains_key(b)).map(|b| (*b, None)));
        self.dials.ships = now;
        // (a quarter of those on walls each time, so each once a second)
        let turn = self.tick / (TICK_HZ as u64 / 4) % 4;
        let mut tanks = Tanks::new();
        let read: Vec<(PileKey, (f32, u8))> = self.dials.at.iter().filter(|(k, _)| (k.2 + k.3 + k.4).rem_euclid(4) as u64 == turn && self.world.loaded(k.0 as usize)).map(|(k, d)| (*k, (self.wall_dial(unkey(*k), *d, &mut tanks), kept(self.chests.get(k))))).collect();
        let gone: Vec<PileKey> = self.dials.walls.keys().filter(|k| !self.dials.at.contains_key(k) || !self.world.loaded(k.0 as usize)).copied().collect();
        let mut walls: Vec<(Block, Option<(f32, u8)>)> = gone.iter().map(|k| (unkey(*k), None)).collect();
        gone.iter().for_each(|k| { self.dials.walls.remove(k); });
        for (k, v) in read {
            if self.dials.walls.insert(k, v) != Some(v) {
                walls.push((unkey(k), Some(v)));
            }
        }
        if !ships.is_empty() || !walls.is_empty() {
            for c in &self.clients {
                c.link.send(ToClient::Dials { ships: ships.clone(), walls: walls.clone() });
            }
        }
        if self.tick.is_multiple_of(TICK_HZ as u64) {
            self.keep_rules(changed);
        }
    }

    /// Client i's place button on the dial standing at `at`: the next rule for it. False: it is no dial that keeps one.
    pub(super) fn use_dial(&mut self, i: usize, at: Block) -> bool {
        let m = self.world.block(at);
        let Some(d) = dials::of(m).filter(|d| !dials::rules(*d).is_empty()) else { return false };
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.spectator || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH || self.clients[i].busy(self.tick, 4) {
            return true;
        }
        let (slots, line) = next(m, d, kept(self.chests.get(&key(at))));
        // (a rule just set acts at once if it holds already)
        self.dials.kept.insert(Place::Wall(key(at)), Kept::default());
        match slots { Some(s) => self.chests.insert(key(at), s), None => self.chests.remove(&key(at)) };
        self.clients[i].tell(Notice::told(Tone::Info, "dial", &line));
        true
    }

    /// The same on the dial in cell `at` of ship k, in flight; its player is known to reach it.
    pub(super) fn touch_dial(&mut self, i: usize, k: usize, at: glam::IVec3, m: u16) -> bool {
        let Some(d) = dials::of(m).filter(|d| !dials::rules(*d).is_empty()) else { return false };
        if self.clients[i].busy(self.tick, 4) {
            return true;
        }
        let s = &mut self.ships[k];
        let has = s.chests.iter().position(|c| c.0 == at);
        let (slots, line) = next(m, d, kept(has.map(|h| &s.chests[h].1)));
        has.map(|h| s.chests.remove(h));
        s.chests.extend(slots.map(|v| (at, v)));
        self.dials.kept.insert(Place::Aboard(s.body, at.to_array()), Kept::default());
        self.clients[i].tell(Notice::told(Tone::Info, "dial", &line));
        true
    }

    /// Once a second: each dial with a rule does what it says as its number passes the mark.
    fn keep_rules(&mut self, changed: &mut Vec<(Block, u16)>) {
        let mut all: Vec<(Place, Dial, &'static dials::Rule, f32)> = Vec::new();
        for (k, (v, n)) in &self.dials.walls {
            all.extend(self.dials.at.get(k).and_then(|d| Some((Place::Wall(*k), *d, dials::rule(*d, *n)?, *v))));
        }
        for s in &self.ships {
            let (Some(b), Some(r)) = (self.world.rigid.get(s.body), self.dials.ships.get(&s.body)) else { continue };
            for (c, slots) in &s.chests {
                let Some(d) = dials::of(b.cell(*c)) else { continue };
                all.extend(dials::rule(d, kept(Some(slots))).zip(r.number(d)).map(|(rule, v)| (Place::Aboard(s.body, c.to_array()), d, rule, v)));
            }
        }
        // (one first seen, after a load, a lift-off or a landing, is as it was: what holds already is no news)
        let was = std::mem::take(&mut self.dials.kept);
        for (at, d, rule, v) in all {
            let old = was.get(&at).copied();
            let mut k = old.unwrap_or(Kept { on: rule.holds(v, false), ..Default::default() });
            let now = rule.holds(v, k.on);
            let begins = now && !k.on;
            let Some(p) = self.place_of(at) else { continue };
            if begins && rule.act == dials::Act::Alarm {
                k.rings = dials::RINGS;
                let line = format!("Alarm: {} {}", self.alarm_of(at, d), rule.mark(d));
                self.to_near(p, ToClient::Notice(Notice::told(Tone::Bad, format!("alarm:{at:?}"), &line)));
            } else if begins || k.owes && now {
                // (someone in the doorway: again next second, until it has moved once)
                k.owes = !self.swing_beside(at, rule.act == dials::Act::Open, changed);
            }
            if now && k.rings > 0 {
                self.to_near(p, ToClient::Alarm(p.to_array()));
            }
            self.dials.kept.insert(at, if now { Kept { on: true, rings: k.rings.saturating_sub(1), ..k } } else { Kept::default() });
        }
    }

    /// What the alarm of dial `d` is about: a gauge on a wall says what it hangs on.
    fn alarm_of(&self, at: Place, d: Dial) -> String {
        let on = match at {
            Place::Wall(k) if d == Dial::Fuel => self.hangs_on(unkey(k)).map(|b| self.world.block(b)).filter(|m| *m != AIR),
            _ => None,
        };
        on.map_or_else(|| dials::name(d).to_lowercase(), |m| engine::multiblocks::formed(m).map_or_else(|| ITEMS.name(engine::edit::turned_of(m)).to_string(), |p| p.name.clone()))
    }

    fn place_of(&self, at: Place) -> Option<DVec3> {
        match at {
            Place::Wall(k) => Some(self.world.block_centre(unkey(k))),
            Place::Aboard(id, c) => self.world.rigid.get(id).map(|b| b.to_world(glam::IVec3::from_array(c).as_dvec3() + 0.5)),
        }
    }

    /// `m` to every player who hears an alarm at `p`.
    fn to_near(&self, p: DVec3, m: ToClient) {
        for c in self.clients.iter().filter(|c| c.phys.pos.distance(p) < dials::HEARD) {
            c.link.send(m.clone());
        }
    }

    /// The doors and hatches that touch the dial at `at`, a corner too, opened or shut; false when one is held by someone in it.
    fn swing_beside(&mut self, at: Place, open: bool, changed: &mut Vec<(Block, u16)>) -> bool {
        // (a door has a swing's sound, which a switch, a breaker and a clutch do not; an open one is named so)
        let turns = |m: u16| BLOCKS.get(m).filter(|d| d.swing.is_some() && d.name.starts_with("open ") != open).and_then(|d| d.opens);
        let mut all = true;
        for k in 0..27 {
            let o = glam::IVec3::new(k % 3, k / 3 % 3, k / 9) - 1;
            match at {
                Place::Wall(w) => {
                    let Some(b) = ships::step(&self.world, unkey(w), o) else { continue };
                    if let Some(to) = turns(self.world.edit(b).unwrap_or(AIR)) {
                        all &= self.swing(None, b, to, changed);
                    }
                }
                Place::Aboard(id, c) => {
                    let c = glam::IVec3::from_array(c) + o;
                    let Some(to) = self.world.rigid.get(id).and_then(|b| turns(b.cell(c))) else { continue };
                    if let Some(k) = self.ships.iter().position(|s| s.body == id) {
                        all &= self.swing_aboard(k, c, to);
                    }
                }
            }
        }
        all
    }

    #[cfg(test)]
    pub(super) fn swing_beside_test(&mut self, b: Block, open: bool) {
        self.swing_beside(Place::Wall(key(b)), open, &mut Vec::new());
    }

    /// Whether the rule of the dial at `b` holds, for a switch that hangs on it; None: it is no dial with a rule.
    pub(super) fn dial_holds(&self, b: Block) -> Option<bool> {
        self.dials.kept.get(&Place::Wall(key(b))).map(|k| k.on)
    }

    /// What the dials aboard `s` read; None: it has none.
    fn reading(&self, s: &ships::Ship) -> Option<Reading> {
        let b = self.world.rigid.get(s.body)?;
        b.cells.iter().any(|m| dials::of(*m).is_some()).then(|| Reading {
            high: round(self.world.altitude(b.pos)),
            speed: round(s.flight.v.length()),
            fuel: (s.craft.tank > 0.0).then(|| round(s.flight.fuel / s.craft.tank)),
            air: Some(match s.airs {
                // (life support that keeps the cabin: what is left in its tanks)
                Some(ships::Airs::Good) => luna::oxygen_share(s.cargo_of(|c| engine::ship::is_air(b.cell(c)))),
                _ => self.fit_air(b.pos),
            }),
            to: Some(s.to.unwrap_or(self.world.near(b.pos) as u16)),
        })
    }

    /// What dial `d` on the wall at `b` reads: the height it hangs at, the wind there, how full the thing it hangs on is, the air.
    fn wall_dial(&self, b: Block, d: Dial, tanks: &mut Tanks) -> f32 {
        match d {
            Dial::Height => round(self.world.altitude(self.world.block_centre(b))),
            // (whole metres a second: the wind is never still, and each change is told)
            Dial::Speed => self.wind_on(b).0.length().round() as f32,
            Dial::Fuel => self.full(b, tanks),
            Dial::Air => match self.rooms.iter().find(|r| r.1.contains(&b)) {
                Some((unit, _)) => luna::oxygen_share(self.chests.get(unit).into_iter()),
                None => self.fit_air(self.world.block_centre(b)),
            },
            Dial::Globe | Dial::Level => b.body as f32,
        }
    }

    /// The cell the dial at `b` hangs on, at its back.
    fn hangs_on(&self, b: Block) -> Option<Block> {
        let t = engine::edit::TURNS[BLOCKS.get(self.world.block(b)).map_or(0, |d| d.turn as usize) % 4];
        ships::step(&self.world, b, glam::IVec3::new(t[0], t[1], 0))
    }

    /// How full what the gauge at `b` hangs on is, 0 to 1: a ship's tanks, a pipe or tank of a liquid, a battery, or a chest by its slots.
    fn full(&self, b: Block, tanks: &mut Tanks) -> f32 {
        let Some(on) = self.hangs_on(b) else { return 0.0 };
        let share = |has: f64, most: f64| if most > 0.0 { round((has / most).clamp(0.0, 1.0)) } else { 0.0 };
        if !tanks.contains_key(&key(on)) {
            if let Some((cells, level)) = self.tank_level(on) {
                tanks.extend(cells.into_iter().map(|c| (c, level)));
            }
        }
        if let Some((has, most)) = tanks.get(&key(on)) {
            return share(*has, *most);
        }
        if let Some(units) = self.pipes.net.units(on) {
            return share(units as f64, self.pipes.net.full(on).unwrap_or(engine::pipes::FULL) as f64);
        }
        if let Some(Kind::Store { capacity, .. }) = MACHINES.of(self.world.block(on)).map(|m| m.kind) {
            return share(self.elec.stored.get(&key(on)).copied().unwrap_or(0.0), capacity);
        }
        let on = engine::multiblocks::of(&self.world, on).unwrap_or(on);
        self.chests.get(&key(on)).map_or(0.0, |s| share(s.iter().map(|s| s.map_or(0.0, |s| s.n as f64 / engine::items::ITEMS.stack(s.item).max(1) as f64)).sum(), s.len() as f64))
    }

    /// The open air at `p` over a world's ground: Pa, its mix and the smoke in it, kg/m3.
    pub(super) fn open_air(&self, p: DVec3) -> (f64, [f64; 4], f64) {
        let at = self.world.block_at(p);
        let (col, z) = (World::col(at), at.pos.z as f64 + 0.5);
        let g = self.world.ground();
        let rest = || (g.air(col, z).1, g.gases(col.body()).map_or([0.0; 4], |g| g.mix), 0.0);
        self.gas.breath_at(col, at.pos.z).unwrap_or_else(rest)
    }

    /// How fit the open air at `p` is to breathe: 1 fine, 0 deadly or none.
    fn fit_air(&self, p: DVec3) -> f32 {
        // (a gas planet's has no oxygen anywhere)
        if self.world.over_air(p) > engine::world::AIR_TOP_M || self.world.deep_at(p).is_some() {
            return 0.0;
        }
        let (pa, mix, smoke) = self.open_air(p);
        match vitals::harms(pa, mix, smoke, true).iter().map(|h| h.1).max() {
            None | Some(Level::Fine) => 1.0,
            Some(Level::Hard) => dials::LOW,
            Some(Level::Deadly) => 0.0,
        }
    }
}
