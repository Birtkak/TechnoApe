//! Server: alarms from far factories ([draft], `engine::alarms`). Calm on purpose: a trouble is told only once it lasts, only of what did work before,
//! and only its root: a smelter that waits for ore whose drills stopped is no line of its own, nor is anything on a body that has no power.
//! One body is looked over at a time, every `EVERY_S`; machines that finish something note it as they do (`made`), a hash each.
use super::*;
use crate::factory::Does;
use engine::alarms::{Alarm, What, A_BODY, MOST};
use engine::factory::{Why, SLOW};
use engine::power::{Kind, MACHINES};
use engine::recipes::RECIPES;
use std::collections::BTreeSet;

/// Seconds between two looks, each at one body.
const EVERY_S: u64 = 2;
/// How long power is out before it is told, and how long a trouble is over before its line goes, so one that comes and goes is one line.
const POWER_S: u64 = 60;
const OVER_S: u64 = 30;
/// How long a machine made nothing before it stands idle, and before it has stopped: half as long again as the longest pause it is known for (a rocket
/// brings its ore every ten minutes), no more than the second.
const STOPPED_S: (u64, u64) = (180, 1800);
/// A pause this short is none, s; and after how long a longest pause no longer counts.
const PAUSE_S: u64 = 30;
const KNOWN_S: u64 = 7200;
/// A machine that made more than fits in it with no hand near it since is a line's; and at least this many.
const FEWEST: u32 = 10;
/// A thing from a drill counts from this many on.
const DUG: u32 = 30;

/// A machine that makes an item.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Maker {
    /// What it used most of to make it, 0: nothing.
    used: u16,
    /// How many it made since a hand last put anything in it.
    made: u32,
    /// The tick it last made one.
    last: u64,
    /// Up to this tick its rest was another's fault (no power, what it uses stopped too): its own begins there.
    excused: u64,
    /// Its longest pause, in ticks, and when that was.
    pause: (u64, u64),
}

impl Maker {
    fn new(now: u64, used: u16, made: u32, pause: u64) -> Maker {
        Maker { used, made, last: now, excused: now, pause: (pause, now) }
    }
    /// Whether it works by itself, in a line.
    fn steady(&self, item: u16) -> bool {
        self.made > ITEMS.stack(item).max(FEWEST as u16) as u32 || self.used == 0 && self.made >= DUG
    }
    fn idle(&self, now: u64) -> bool {
        now.saturating_sub(self.last) > STOPPED_S.0 * TICK_HZ as u64
    }
    fn stopped(&self, now: u64) -> bool {
        let hz = TICK_HZ as u64;
        now.saturating_sub(self.last.max(self.excused)) > (self.pause.0 * 3 / 2).clamp(STOPPED_S.0 * hz, STOPPED_S.1 * hz)
    }
}

/// A trouble found: since when, when it was last seen, and whether it is told.
#[derive(Clone, Copy, Debug)]
struct Case {
    alarm: Alarm,
    since: u64,
    seen: u64,
    told: bool,
}

#[derive(Default)]
pub(super) struct Alarms {
    /// By machine and item: a drill in mixed ground makes several.
    makers: BTreeMap<(PileKey, u16), Maker>,
    /// Every machine that had power once: one just put down with no cable yet is no trouble.
    powered: BTreeSet<PileKey>,
    cases: BTreeMap<(u16, u16), Case>,
    /// Those a player let go of, with the tick, until the thing works again.
    hushed: BTreeMap<(u16, u16), u64>,
    /// The body looked at last.
    turn: u16,
    /// What the players were last told.
    told: Vec<Alarm>,
}

/// What a save keeps of it, so a line that stopped before is still known to have stopped: the steady makers with what each makes, uses, made and its longest
/// pause; the machines that had power; and what was let go of (`Alarm::id`).
pub type AlarmsFile = (Vec<(Block, u16, u16, u32, u64)>, Vec<Block>, Vec<(u16, u16)>);

fn makers_of(body: u16) -> std::ops::RangeInclusive<(PileKey, u16)> {
    let all = all_of(body);
    (*all.start(), 0)..=(*all.end(), u16::MAX)
}

fn all_of(body: u16) -> std::ops::RangeInclusive<PileKey> {
    (body, 0, i32::MIN, i32::MIN, i32::MIN)..=(body, u8::MAX, i32::MAX, i32::MAX, i32::MAX)
}

impl Alarms {
    /// The machine at `at` made or used `moved` at tick `now`.
    pub fn made(&mut self, now: u64, at: PileKey, moved: &[(u16, i64)]) {
        let Some(&(most, _)) = moved.iter().filter(|m| m.1 > 0).max_by_key(|m| m.1) else { return };
        let used = moved.iter().filter(|m| m.1 < 0).min_by_key(|m| m.1).map_or(0, |m| m.0);
        // (what else falls out of the same work is not what it is for)
        let n: i64 = moved.iter().filter(|m| m.0 == most).map(|m| m.1).sum();
        let m = self.makers.entry((at, most)).or_insert(Maker::new(now, used, 0, 0));
        let (paused, hz) = (now.saturating_sub(m.last.max(m.excused)), TICK_HZ as u64);
        // (one as long as a real stop is no habit)
        if (PAUSE_S * hz..=STOPPED_S.1 * hz).contains(&paused) && (paused >= m.pause.0 || now.saturating_sub(m.pause.1) > KNOWN_S * hz) {
            m.pause = (paused, now);
        }
        (m.last, m.made) = (now, m.made.saturating_add(n.clamp(0, u32::MAX as i64) as u32));
        if used != 0 {
            m.used = used;
        }
    }

    /// A player's hand was in the machine at `at`: it is in no line until it shows it again.
    pub fn touched(&mut self, at: PileKey) {
        while let Some(k) = self.makers.range((at, 0)..=(at, u16::MAX)).next().map(|m| *m.0) {
            self.makers.remove(&k);
        }
    }

    /// Cells set to other blocks: a machine taken away is forgotten.
    pub fn changed(&mut self, cells: &[(Block, u16)]) {
        for (b, _) in cells.iter().filter(|c| !makes(c.1)) {
            self.touched(key(*b));
        }
    }
}

impl Server {
    /// The next body's look when it is time, and every player told when what is wrong changed. After `power`, whose shares it reads.
    pub(super) fn alarms(&mut self) {
        if !self.tick.is_multiple_of(EVERY_S * TICK_HZ as u64) {
            return;
        }
        // (the next body with anything on it, round and round)
        let next = |from: u16| {
            let one = self.alarms.makers.range(((from, 0, i32::MIN, i32::MIN, i32::MIN), 0)..).next().map(|m| m.0 .0 .0);
            let two = self.alarms.powered.range((from, 0, i32::MIN, i32::MIN, i32::MIN)..).next().map(|k| k.0);
            let new = self.elec.machines.range((from, 0, i32::MIN, i32::MIN, i32::MIN)..).next().map(|m| m.0 .0);
            [one, two, new].into_iter().flatten().min()
        };
        if let Some(body) = self.alarms.turn.checked_add(1).and_then(next).or_else(|| next(0)) {
            self.alarms.turn = body;
            if self.world.loaded(body as usize) {
                self.look_for_trouble(body);
            }
        }
        // (over, on a body with nothing left on it too)
        let (now, hz) = (self.tick, TICK_HZ as u64);
        let bodies = self.world.bodies.len() as u64;
        self.alarms.cases.retain(|_, c| now.saturating_sub(c.seen) <= (OVER_S + EVERY_S * bodies) * hz);
        self.tell_alarms();
    }

    fn tell_alarms(&mut self) {
        let mut v: Vec<Alarm> = Vec::new();
        for c in self.alarms.cases.values().filter(|c| c.told) {
            if v.len() < MOST && v.iter().filter(|a| a.body == c.alarm.body).count() < A_BODY {
                v.push(c.alarm);
            }
        }
        if v != self.alarms.told {
            for c in &self.clients {
                c.link.send(ToClient::Alarms(v.clone()));
            }
            self.alarms.told = v;
        }
    }

    /// What is wrong now, for one who joins.
    pub(super) fn alarms_now(&self) -> Option<ToClient> {
        (!self.alarms.told.is_empty()).then(|| ToClient::Alarms(self.alarms.told.clone()))
    }

    /// Trouble (`body`, `item`) is let go of (`Alarm::id`): it is told again only after what it is about has worked.
    pub(super) fn hush(&mut self, body: u16, item: u16) {
        if self.alarms.cases.remove(&(body, item)).is_some() {
            self.alarms.hushed.insert((body, item), self.tick);
            self.tell_alarms();
        }
    }

    /// Body `body`'s troubles now: new ones begin their wait, those seen before go on.
    fn look_for_trouble(&mut self, body: u16) {
        let (now, hz) = (self.tick, TICK_HZ as u64);
        let mut found: Vec<(Alarm, u64)> = Vec::new();
        let (power, runs) = self.power_trouble(body);
        found.extend(power.map(|a| (a, POWER_S * hz)));
        // (with no power nothing is made: that is said once, nor does a line of before stay beside it)
        if found.iter().any(|f| f.0.what == What::Dark) {
            self.alarms.makers.range_mut(makers_of(body)).for_each(|m| m.1.excused = now);
            self.alarms.cases.retain(|id, _| id.0 != body || id.1 == 0);
        } else {
            found.extend(self.stopped_lines(body).into_iter().map(|a| (a, 0)));
        }
        // (what was let go of and works again may be told again)
        let makers = &self.alarms.makers;
        self.alarms.hushed.retain(|&(b, item), t| b != body || if item == 0 { power.is_some() || !runs } else { !makers.range(makers_of(body)).any(|((_, i), m)| *i == item && m.last > *t) });
        found.retain(|f| !self.alarms.hushed.contains_key(&f.0.id()));
        for (alarm, wait) in found {
            let c = self.alarms.cases.entry(alarm.id()).or_insert(Case { alarm, since: now, seen: now, told: false });
            (c.alarm, c.seen) = (alarm, now);
            c.told |= now - c.since >= wait;
        }
        self.alarms.cases.retain(|id, c| id.0 != body || now.saturating_sub(c.seen) <= if c.told { OVER_S * hz } else { 0 });
    }

    /// What is wrong with the power of `body`, of the machines that had some before; and whether any runs on it now.
    fn power_trouble(&mut self, body: u16) -> (Option<Alarm>, bool) {
        let (mut asking, mut got, mut dark) = (0u32, 0.0f32, Vec::new());
        let mut lit = Vec::new();
        for (&k, &m) in self.elec.machines.range(all_of(body)) {
            let Some(share) = self.elec.shares_at(k) else { continue };
            // (one a shaft turns needs no wire)
            if !crate::factory::counted(m) || share < SLOW && self.shafts.drive(k) > 0.0 {
                continue;
            }
            // (its network's share: what its own heat or a missing vacuum takes off is no fault of the power)
            let b = unkey(k);
            let share = if share < SLOW { self.net_share(b, self.world.block(b)).unwrap_or(share) } else { share };
            let had = self.alarms.powered.contains(&k);
            if share > 0.0 && !had {
                lit.push(k);
            }
            if share > 0.0 || had {
                asking += 1;
                got += share.min(1.0);
            }
            if share <= 0.0 && had {
                dark.push(k);
            }
        }
        let machines = &self.elec.machines;
        let gone: Vec<PileKey> = self.alarms.powered.range(all_of(body)).filter(|k| !machines.contains_key(k)).copied().collect();
        gone.iter().for_each(|k| _ = self.alarms.powered.remove(k));
        self.alarms.powered.extend(lit);
        let n = dark.len() as u32;
        let what = match () {
            _ if n > 0 && n * 2 >= asking => What::Dark,
            _ if n > 0 => What::Partly,
            _ if asking > 0 && got < asking as f32 * 0.5 => What::Weak,
            _ => return (None, asking > 0),
        };
        let (why, at) = match self.why_no_power(body) {
            Some((why, at)) => (why, at),
            None => match dark.first().or(self.alarms.powered.range(all_of(body)).next()) {
                Some(k) => (Why::NoPower, unkey(*k)),
                None => return (None, true),
            },
        };
        (Some(Alarm { body, what, why, item: 0, n: if what == What::Weak { asking } else { n }, at }), true)
    }

    /// Why the generators of `body` give nothing, the reason most of them have, and where one of those is; None: none of them says.
    pub(super) fn why_no_power(&self, body: u16) -> Option<(Why, Block)> {
        let mut by: BTreeMap<Why, (u32, PileKey)> = BTreeMap::new();
        let mut says = |why: Why, k: PileKey| by.entry(why).or_insert((0, k)).0 += 1;
        for &k in self.furnaces.range(all_of(body)).map(|f| f.0) {
            let m = self.world.block(unkey(k));
            if RECIPES.furnace(m).is_some_and(|d| d.generates || engine::boiler::formed(d.block)) || crate::luna::is_reactor(m) {
                if let Some(Does::Waits(why, _)) = self.does(unkey(k)) {
                    says(why, k);
                }
            }
        }
        for (&k, &m) in self.elec.machines.range(all_of(body)) {
            if matches!(MACHINES.of(m).map(|r| r.kind), Some(Kind::Panel { .. })) && self.elec.sunless(k) {
                says(Why::NoSun, k);
            }
        }
        // (a fire that could never burn there gave nothing before either: it is to blame only where nothing else is)
        by.into_iter().max_by_key(|(why, (n, _))| (*why != Why::NoAir, *n, std::cmp::Reverse(*why))).map(|(why, (_, k))| (why, unkey(k)))
    }

    /// The items `body` made in a line and makes no more, each by the root of it.
    fn stopped_lines(&mut self, body: u16) -> Vec<Alarm> {
        let now = self.tick;
        // each item with its steady makers, all idle: how many, the one that went on longest, and whether all of them stopped
        let mut lines: BTreeMap<u16, Option<(u32, PileKey, Maker, bool)>> = BTreeMap::new();
        for (&(k, item), m) in self.alarms.makers.range(makers_of(body)) {
            if !m.idle(now) {
                lines.insert(item, None);
            } else if m.steady(item) {
                if let Some(l) = lines.entry(item).or_insert(Some((0, k, *m, true))) {
                    l.0 += 1;
                    l.3 &= m.stopped(now);
                    if m.last >= l.2.last {
                        (l.1, l.2) = (k, *m);
                    }
                }
            }
        }
        let mut out: BTreeMap<u16, Alarm> = BTreeMap::new();
        // (what is down for whatever reason, told or not)
        let mut down: BTreeSet<u16> = BTreeSet::new();
        let mut waits_for_time: BTreeSet<u16> = BTreeSet::new();
        for (item, line) in lines {
            let Some((n, k, m, stopped)) = line else { continue };
            let b = unkey(k);
            let (why, waits) = match self.does(b) {
                Some(Does::Works) => continue,
                Some(Does::Waits(why, _)) if why.rests() => continue,
                Some(Does::Waits(Why::NoInput, 0)) | None => (Why::NoInput, m.used),
                Some(Does::Waits(why, i)) => (why, if why == Why::NoInput { i } else { 0 }),
            };
            down.insert(item);
            // (the power's own line says it; and a dust storm was told, and passes)
            if matches!(why, Why::NoPower | Why::Slow | Why::Jammed) {
                self.excuse(body, item);
                continue;
            }
            out.insert(item, Alarm { body, what: What::Stopped(item), why, item: waits, n, at: b });
            if !stopped {
                waits_for_time.insert(item);
            }
        }
        // the roots alone: what waits for a thing that stopped here too is told by that one; of a ring, its first
        let roots = |a: &Alarm| {
            let What::Stopped(me) = a.what else { return true };
            let (mut at, mut seen) = (a.item, vec![me]);
            while at != 0 && down.contains(&at) {
                if seen.contains(&at) {
                    return at == me && seen.iter().min() == Some(&me);
                }
                seen.push(at);
                at = match out.get(&at) {
                    Some(next) if next.item != 0 => next.item,
                    _ => return false,
                };
            }
            seen.len() == 1
        };
        let (kept, others): (Vec<Alarm>, Vec<Alarm>) = out.values().copied().partition(|a| roots(a));
        // (what waited for another begins its own time once that one runs)
        for a in others {
            self.excuse(body, a.id().1);
        }
        kept.into_iter().filter(|a| !waits_for_time.contains(&a.id().1)).collect()
    }

    /// Till now the makers of `item` on `body` stood still by another's fault.
    fn excuse(&mut self, body: u16, item: u16) {
        let now = self.tick;
        self.alarms.makers.range_mut(makers_of(body)).filter(|m| m.0 .1 == item).for_each(|m| m.1.excused = now);
    }

    pub(super) fn alarms_file(&self) -> AlarmsFile {
        let steady = self.alarms.makers.iter().filter(|m| m.1.steady(m.0 .1));
        (steady.map(|((k, item), m)| (unkey(*k), *item, m.used, m.made, m.pause.0)).collect(), self.alarms.powered.iter().map(|k| unkey(*k)).collect(), self.alarms.hushed.keys().copied().collect())
    }

    pub(super) fn restore_alarms(&mut self, f: &AlarmsFile) {
        let now = self.tick;
        self.alarms.makers = f.0.iter().filter(|m| makes(self.world.block(m.0))).map(|&(b, item, used, made, pause)| ((key(b), item), Maker::new(now, used, made, pause))).collect();
        self.alarms.powered = f.1.iter().map(|b| key(*b)).collect();
        self.alarms.hushed = f.2.iter().map(|id| (*id, now)).collect();
    }
}

/// Whether block `m` is a machine that makes a thing of its own: it digs, or works what is put in it (not a generator, a boiler or an open fire, whose
/// ash is not what they are for).
pub(super) fn makes(m: u16) -> bool {
    let digs = || drills::mine_way(m).is_some() || diggers::is_digger(m) || luna::is_harvester(m);
    RECIPES.furnace(m).map_or_else(digs, |d| !d.generates && !d.open && !engine::boiler::formed(d.block))
}
