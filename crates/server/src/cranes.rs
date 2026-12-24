//! Server: a yard's cranes build a ship from a saved plan (ADR 0626, over ADR 0616). A building plan used on a cockpit over the berth draws
//! that ship, however big; a drawn plan used on the yard lays its ship out in the berth, across the middle, where nothing stands; and the cranes
//! put it down block by block from the lowest up, out of the yard's store, `Stage::cranes` a second and one more for each builder robot that lies in
//! the store. What the store lacks the elevator brings by itself out of its hold, no more of it than the plan takes. In creative it costs nothing.
//! shortcut: one plan at a time in a yard; the robots are drawn going to and fro by the client, and are no bodies here.
use engine::notice::{Notice, Tone};
use super::*;
use crate::robots::{listed, Plan, Want};
use crate::yard::{berths, corner, own, store, take};
use engine::blocks::AIR;
use engine::rigid::Rigid;
use engine::robots::{self, Tool};
use engine::ship::{self, Dock};
use engine::tether::{RULES, YARD_HIGH, YARD_PORCH as PORCH, YARD_WIDE};
use glam::IVec3;
use std::collections::VecDeque;

/// Ticks between two goes of the cranes: many blocks set at once cost no more than one.
const EVERY: u64 = 10;
/// The most builder robots in the store that work along.
const ROBOTS: u32 = 32;
/// How far from the yard's box its players are told of the work, m.
const TOLD: f64 = 200.0;

/// Where a plan's ship is built: the plan, how it is turned, the yard's cell of its first corner, whether it costs nothing, and whether the
/// cranes are at it still.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Slip {
    pub plan: u64,
    pub turn: u8,
    pub at: IVec3,
    pub free: bool,
    pub on: bool,
}

/// The ships the cranes of each yard built, or that were drawn there, by its anchor, the last one last: as saved.
pub type CranesFile = Vec<(Block, Vec<Slip>)>;
/// How many of them a yard remembers, to make them whole again.
const PAST: usize = 16;

/// What keeps the cranes from the next block.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Wait {
    #[default]
    Store,
    Docked,
    Someone,
}

/// The cranes of a yard.
#[derive(Clone, Debug)]
pub(super) struct Cranes {
    slip: Slip,
    /// The cells to go, by the item each is built of, the lowest first; and how many there are, and were.
    left: BTreeMap<u16, VecDeque<(IVec3, u16)>>,
    n: usize,
    of: usize,
    /// The box it is built in, from its first cell to its last.
    lo: IVec3,
    hi: IVec3,
    /// The blocks they could have put down by now, and the ticks they have waited for what the store has not.
    owed: f64,
    waited: u64,
    why: Wait,
    /// The things that lay in the store before: one of each stays there, asking for more.
    kept: BTreeSet<u16>,
}

/// The cells of `plan` turned `turn`, its first corner in cell `at`, but what a yard has for itself or no crane lifts; the lowest first.
fn cells(plan: &Plan, turn: u8, at: IVec3) -> Vec<(IVec3, u16)> {
    let desk = BLOCKS.id("elevator control desk");
    let mut twins: HashMap<u16, u16> = HashMap::new();
    let ours = plan.cells.iter().filter(|c| robots::holds(c.1.block) && c.1.block != desk && c.1.block != *ship::PAD_ID);
    let mut v: Vec<(IVec3, u16)> = ours.map(|(o, w)| (at + robots::turned_step((*o).into(), turn), *twins.entry(w.block).or_insert_with(|| robots::turned(w.block, turn)))).collect();
    v.sort_by_key(|c| (c.0.z, c.0.x, c.0.y));
    v
}

/// The box round `v`, its first cell and its last, a door's upper half in it.
fn span(v: &[(IVec3, u16)]) -> (IVec3, IVec3) {
    v.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), c| {
        let other = other_half(c.0, c.1).map_or(c.0, |o| o.0);
        (lo.min(c.0).min(other), hi.max(c.0).max(other))
    })
}

/// Where block `m` in cell `c` has its other half (a door, a bed), and which block that is.
pub(super) fn other_half(c: IVec3, m: u16) -> Option<(IVec3, u16)> {
    let d = BLOCKS.get(m)?;
    let (s, half) = d.above.map(|a| (1, a)).or(d.below.map(|u| (-1, u)))?;
    let step = if d.lie { IVec3::new(edit::TURNS[d.turn as usize][0], edit::TURNS[d.turn as usize][1], 0) } else { IVec3::Z };
    Some((c + step * s, half))
}

/// How many of `item` in `slots`.
fn held(slots: &[Slot], item: u16) -> u32 {
    slots.iter().flatten().filter(|s| s.item == item).map(|s| s.n as u32).sum()
}

fn meet(a: (IVec3, IVec3), b: (IVec3, IVec3)) -> bool {
    a.0.cmple(b.1).all() && b.0.cmple(a.1).all()
}

/// Which quarter turn a way along a yard's floor is nearest.
fn quarter(fwd: DVec3) -> u8 {
    (0..4).max_by(|&a, &b| { let d = |t: usize| edit::TURNS[t][0] as f64 * fwd.x + edit::TURNS[t][1] as f64 * fwd.y; d(a).total_cmp(&d(b)) }).unwrap_or(0) as u8
}

impl Cranes {
    /// The cranes at `slip` of a yard whose body is `r`, its corner at `o`: what is still to go down. None: nothing is.
    fn at(slip: Slip, plan: &Plan, r: &Rigid, o: IVec3) -> Option<Cranes> {
        let all = cells(plan, slip.turn, slip.at);
        if all.is_empty() {
            return None;
        }
        let ((lo, hi), of) = (span(&all), all.len());
        let mut left: BTreeMap<u16, VecDeque<(IVec3, u16)>> = BTreeMap::new();
        for (c, m) in all.into_iter().filter(|c| r.cell(o + c.0) == AIR && other_half(c.0, c.1).is_none_or(|h| r.cell(o + h.0) == AIR)) {
            left.entry(robots::made_of(m)).or_default().push_back((c, m));
        }
        let n = left.values().map(VecDeque::len).sum();
        (n > 0).then_some(Cranes { slip, left, n, of, lo, hi, owed: 0.0, waited: 0, why: Wait::Store, kept: BTreeSet::new() })
    }

    fn need(&self) -> BTreeMap<u16, u32> {
        self.left.iter().filter(|l| !l.1.is_empty()).map(|(item, l)| (*item, l.len() as u32)).collect()
    }

    /// The whole ship as the clients draw it, on the yard's body `body`.
    fn told(&self, body: u32) -> ToClient {
        let d = self.hi - self.lo + 1;
        let mut cells = vec![AIR; (d.x * d.y * d.z) as usize];
        for (c, m) in self.left.values().flatten() {
            let l = *c - self.lo;
            cells[((l.z * d.y + l.y) * d.x + l.x) as usize] = *m;
        }
        ToClient::Slipway { body, lo: self.lo.to_array(), dims: d.to_array(), cells }
    }
}

impl Server {
    /// Client i's place button on cell `at` of the yard at `k` with a plan in hand; what is told. None: no plan is in hand.
    pub(super) fn plan_in_yard(&mut self, i: usize, k: PileKey, at: IVec3) -> Option<String> {
        let c = &self.clients[i];
        let slot = c.hand as usize;
        let (held, tool) = c.slots.get(slot).copied().flatten().and_then(|s| Some((s, robots::tool(s)?)))?;
        if self.clients[i].busy(self.tick, 4) {
            return Some(String::new());
        }
        let y = self.lifters.yards.get(&k)?;
        let (id, long) = (y.body, y.long);
        let r = self.world.rigid.get(id)?;
        let c = at - corner(r)?;
        let look = quarter(r.rot.inverse() * self.clients[i].phys.fwd);
        Some(match tool {
            Tool::Draw if ship::is_helm(r.cell(at)) => self.draw_in_yard(i, slot, k, at, look),
            Tool::Draw => "Use the building plan on a ship's cockpit: it saves the whole ship.".into(),
            // (a cockpit takes its ship out, whatever is in hand)
            Tool::Lay if ship::is_helm(r.cell(at)) => return None,
            Tool::Lay if at - corner(r)? == crate::yard::DESK => self.stop_cranes(k),
            Tool::Lay if !berths(c.with_z(1), long) => "Use the plan on the berth: the ship is built where you point.".into(),
            Tool::Lay => self.lay_in_yard(i, k, held.payload, look, c.x).unwrap_or_else(|e| e),
            Tool::Clear => "That plan is for the ground: take ships out of the yard by their cockpit.".into(),
        })
    }

    /// The ship round the cockpit in cell `at` of yard `k` drawn on the plan in client i's slot `slot`.
    pub(super) fn draw_in_yard(&mut self, i: usize, slot: usize, k: PileKey, at: IVec3, look: u8) -> String {
        let y = &self.lifters.yards[&k];
        let Some((r, o)) = self.world.rigid.get(y.body).and_then(|r| Some((r, corner(r)?))) else { return String::new() };
        if !berths(at - o, y.long) {
            return "This cockpit is not over the berth.".into();
        }
        let ours = crate::yard::joined(r, o, y.long, at);
        let low = ours.iter().map(|c| c.z).min().unwrap_or(at.z);
        let mut built: Vec<([i32; 3], Want)> = ours.iter().filter(|c| robots::holds(r.cell(**c))).map(|c| ((*c - at.with_z(low)).to_array(), Want { block: robots::planned(r.cell(*c)), choice: None })).collect();
        built.sort_by_key(|c| (c.0[2], c.0[1], c.0[0]));
        let mut need = BTreeMap::new();
        for (_, w) in &built {
            *need.entry(robots::made_of(w.block)).or_insert(0u32) += 1;
        }
        let from = at.with_z(low) - o;
        let plan = match self.draw_wants(i, slot, built, look, robots::YARD_CELLS) {
            Ok(plan) => plan,
            Err(why) => return why,
        };
        // (the plan used while part of this ship is gone makes it whole where it stands)
        self.remember(k, Slip { plan, turn: 0, at: from, free: false, on: false });
        format!("The ship is saved on the plan: {}. Use the plan on an empty berth, and the cranes build it again.", listed(need))
    }

    /// Yard `k` remembers where `slip` stands.
    fn remember(&mut self, k: PileKey, slip: Slip) {
        let v = self.lifters.slips.entry(k).or_default();
        v.retain(|s| (s.plan, s.turn, s.at) != (slip.plan, slip.turn, slip.at));
        v.push(slip);
        v.drain(..v.len().saturating_sub(PAST));
    }

    /// How many blocks the cranes of yard `k` have still to put down; None: they stand still.
    #[cfg(test)]
    pub(super) fn cranes_left(&self, k: PileKey) -> Option<usize> {
        self.lifters.cranes.get(&k).map(|c| c.n)
    }

    /// Plan `id` laid out in yard `k`, about `x` along it, for its cranes to build.
    pub(super) fn lay_in_yard(&mut self, i: usize, k: PileKey, id: u64, look: u8, x: i32) -> Result<String, String> {
        if let Some(c) = self.lifters.cranes.get(&k) {
            return Err(format!("The cranes are building already: {} blocks to go. Use a drawn plan on the control desk to stop them.", c.n));
        }
        let plan = self.bots.drawn.get(&id).cloned().ok_or("Nothing is drawn on this plan.")?;
        let y = self.lifters.yards.get(&k).ok_or("The yard is gone.")?;
        let (body, long) = (y.body, y.long);
        let r = self.world.rigid.get(body).ok_or("The yard is gone.")?;
        let o = corner(r).ok_or("The yard's desk is gone.")?;
        let free = self.clients[i].creative;
        // (the ship of this plan that stands where the player points, begun or with blocks gone: made whole there; another built in its place is not it)
        let stands = |s: &Slip| {
            let all = cells(&plan, s.turn, s.at);
            let there: Vec<bool> = all.iter().filter(|c| r.cell(o + c.0) != AIR).map(|c| robots::planned(r.cell(o + c.0)) == c.1).collect();
            let (lo, hi) = if all.is_empty() { (s.at, s.at) } else { span(&all) };
            (lo.x - 2..=hi.x + 2).contains(&x) && !there.is_empty() && there.iter().filter(|t| **t).count() * 10 >= there.len() * 9
        };
        let past = self.lifters.slips.get(&k).into_iter().flatten().rev().filter(|s| s.plan == id);
        let again = past.copied().filter(stands).map(|s| Slip { free, on: true, ..s }).find(|s| Cranes::at(*s, &plan, r, o).is_some());
        let slip = match again {
            Some(s) => s,
            None => {
                let first = (4 + look % 4 - plan.look % 4) % 4;
                if cells(&plan, 0, IVec3::ZERO).is_empty() {
                    return Err("There is nothing to build of this plan.".into());
                }
                let fits = |t: u8| {
                    let (lo, hi) = span(&cells(&plan, t, IVec3::ZERO));
                    let d = hi - lo + 1;
                    (d.cmpgt(IVec3::ZERO).all() && d.x <= long && d.y <= YARD_WIDE && d.z <= YARD_HIGH).then_some((t, lo, d))
                };
                let (turn, lo, d) = [0, 2, 1, 3].into_iter().find_map(|t| fits((first + t) % 4)).ok_or_else(|| format!("This ship does not fit: the berth is {long} m long, {YARD_WIDE} wide and {YARD_HIGH} high."))?;
                let from = self.slip_room(k, r, o, long, d.x, x - d.x / 2).ok_or("There is no room in the berth for this ship beside what stands there: take a ship out first.")?;
                Slip { plan: id, turn, at: IVec3::new(from, 1 + (YARD_WIDE - d.y) / 2, 1) - lo, free, on: true }
            }
        };
        let mut c = Cranes::at(slip, &plan, r, o).ok_or("There is nothing to build of this plan.")?;
        c.kept = self.chests.get(&key(store(&self.world, unkey(k)))).into_iter().flatten().flatten().map(|s| s.item).collect();
        let (n, mut need) = (c.n, c.need());
        let grows = !(o + c.hi).cmplt(r.dims).all();
        if !self.world.rigid.get_mut(body).is_some_and(|r| make_room(r, c.hi)) {
            return Err("The yard has no more room.".into());
        }
        if grows {
            self.world.rigid.changed(body);
        }
        self.tell_all(&c.told(body));
        self.lifters.cranes.insert(k, c);
        self.remember(k, slip);
        let begun = if again.is_some() { "The cranes make this ship whole" } else { "The cranes build this ship" };
        if free {
            return Ok(format!("{begun}: {n} blocks to go."));
        }
        let slots = self.chests.get(&key(store(&self.world, unkey(k)))).cloned().unwrap_or_default();
        for (item, n) in &mut need {
            *n = n.saturating_sub(held(&slots, *item));
        }
        need.retain(|_, n| *n > 0);
        let lacks = if need.is_empty() { "The yard's store has all of it.".into() } else { format!("Put this in the elevator's hold, and it comes up by itself: {}.", listed(need)) };
        Ok(format!("{begun}: {n} blocks to go. {lacks}"))
    }

    /// Where along the berth of `long` in yard `k` a ship `d` long goes, as near `x` as may be: past what stands there and the ships docked there,
    /// and, where it can, past the places of those that are out. A row of cells stays free on both sides: what touches is one ship.
    fn slip_room(&self, k: PileKey, r: &Rigid, o: IVec3, long: i32, d: i32, x: i32) -> Option<i32> {
        let mut taken: Vec<u8> = (PORCH..PORCH + long).map(|x| (1..=YARD_HIGH).any(|z| (1..=YARD_WIDE).any(|y| r.cell(o + IVec3::new(x, y, z)) != AIR)) as u8 * 2).collect();
        for s in &self.ships {
            let Some((m, b)) = s.yard.filter(|m| key(m.at) == k).and_then(|m| Some((m, self.world.rigid.get(s.body)?))) else { continue };
            for x in m.place.x..m.place.x + b.dims.x {
                if let Some(t) = usize::try_from(x - PORCH).ok().and_then(|j| taken.get_mut(j)) {
                    *t = (*t).max(if s.dock == Dock::Away { 1 } else { 2 });
                }
            }
        }
        [1, 2].into_iter().find_map(|bad| (0..=long - d).filter(|f| taken[(f - 1).max(0) as usize..(f + d + 1).min(long) as usize].iter().all(|t| *t < bad)).map(|f| f + PORCH).min_by_key(|f| (f - x).abs()))
    }

    /// The cranes of yard `k` leave off: what they built stays.
    pub(super) fn stop_cranes(&mut self, k: PileKey) -> String {
        let Some(Cranes { slip, n, .. }) = self.lifters.cranes.remove(&k) else { return "The cranes stand still. Use a drawn plan on the berth, and they build its ship.".into() };
        self.remember(k, Slip { on: false, ..slip });
        self.cranes_still(k);
        format!("The cranes stop: {n} blocks were still to go. The same plan used on the berth again goes on with it.")
    }

    fn cranes_still(&self, k: PileKey) {
        if let Some(y) = self.lifters.yards.get(&k) {
            self.tell_all(&ToClient::Slipway { body: y.body, lo: [0; 3], dims: [0; 3], cells: Vec::new() });
        }
    }

    fn tell_all(&self, m: &ToClient) {
        self.clients.iter().for_each(|c| c.link.send(m.clone()));
    }

    /// Client i, joining, is told what the cranes build.
    pub(super) fn tell_cranes(&self, i: usize) {
        for (k, c) in &self.lifters.cranes {
            if let Some(y) = self.lifters.yards.get(k) {
                self.clients[i].link.send(c.told(y.body));
            }
        }
    }

    /// Why the ship of cells `ours` of yard `k` cannot leave: the cranes are at it.
    pub(super) fn cranes_hold(&self, k: PileKey, lo: IVec3, hi: IVec3) -> Option<String> {
        let c = self.lifters.cranes.get(&k).filter(|c| meet((c.lo, c.hi), (lo, hi)))?;
        Some(format!("the cranes are still building it, {} blocks to go: wait, or stop them with a drawn plan on the control desk", c.n))
    }

    /// The block the plan has in cell `at` of yard `id`, when it is built of `item`: one put there by hand goes in turned as it is drawn.
    pub(super) fn slip_at(&self, id: u32, at: IVec3, item: u16) -> Option<u16> {
        let (k, _) = self.lifters.yards.iter().find(|y| y.1.body == id)?;
        let c = at - corner(self.world.rigid.get(id)?)?;
        self.lifters.cranes.get(k)?.left.get(&item)?.iter().find(|p| p.0 == c).map(|p| p.1)
    }

    /// The things yard `k`'s store asks the elevator for by itself, for its cranes, and how many more of each. `asked`: what it asks for as any pad
    /// does, brought down to what the plan takes.
    pub(super) fn cranes_ask(&self, k: PileKey, slots: &[Slot], asked: Vec<(Stack, u32)>) -> Vec<(Stack, u32)> {
        let Some(c) = self.lifters.cranes.get(&k).filter(|c| !c.slip.free) else { return asked };
        let need = c.need();
        let have = |item: u16| held(slots, item);
        // (what the plan takes none of fills the stacks it has, no more: the slots are the plan's)
        let more = |s: Stack, n: u32| match need.get(&s.item) {
            Some(m) => n.min((m + c.kept.contains(&s.item) as u32).saturating_sub(have(s.item))),
            None => n.min(have(s.item).next_multiple_of(ITEMS.stack(s.item) as u32) - have(s.item)),
        };
        let mut out: Vec<(Stack, u32)> = asked.into_iter().map(|(s, n)| (s, more(s, n))).collect();
        let mut room = slots.iter().filter(|s| s.is_none()).count() as u32;
        // (the kinds the lowest cells wait for first)
        let mut kinds: Vec<(u16, u32, i32)> = need.iter().filter(|n| have(*n.0) == 0).map(|(item, n)| (*item, *n, c.left[item][0].0.z)).collect();
        kinds.sort_by_key(|x| (x.2, x.0));
        let each = (slots.len() as u32 / kinds.len().max(1) as u32).clamp(1, 4);
        for (item, n, _) in kinds {
            let full = ITEMS.stack(item) as u32;
            let n = n.min(each.min(room) * full);
            if n > 0 {
                room -= n.div_ceil(full);
                out.push((Stack::new(item, 1), n));
            }
        }
        out
    }

    /// The cranes of every yard, `EVERY` ticks on.
    pub(super) fn cranes(&mut self) {
        if !self.tick.is_multiple_of(EVERY) || self.lifters.cranes.is_empty() {
            return;
        }
        let at_it: Vec<PileKey> = self.lifters.cranes.keys().copied().collect();
        for k in at_it {
            let mut c = self.lifters.cranes.remove(&k).expect("listed above");
            let said = self.cranes_build(k, &mut c);
            if c.n == 0 {
                self.remember(k, Slip { on: false, ..c.slip });
                self.cranes_still(k);
            } else {
                self.lifters.cranes.insert(k, c);
            }
            if let Some(line) = said {
                let near: Vec<usize> = self.lifters.yards.get(&k).and_then(|y| self.world.rigid.get(y.body)).map_or(Vec::new(), |r| {
                    (0..self.clients.len()).filter(|&i| { let l = r.to_local(self.clients[i].phys.pos); (l - l.clamp(DVec3::ZERO, r.dims.as_dvec3())).length() < TOLD }).collect()
                });
                near.into_iter().for_each(|i| self.clients[i].tell(Notice::told(Tone::Info, "cranes", &line)));
            }
        }
    }

    /// One go of the cranes `c` of yard `k`; what the players there are told of it.
    fn cranes_build(&mut self, k: PileKey, c: &mut Cranes) -> Option<String> {
        let y = self.lifters.yards.get(&k)?;
        let (id, long) = (y.body, y.long);
        let rate = self.lifters.list.get(&k).and_then(|e| RULES.stages.get((e.stage as usize).checked_sub(1)?)).map_or(0.0, |s| s.cranes);
        // (a ship that lies docked in its way is let be)
        let docked = self.ships.iter().any(|s| s.dock != Dock::Away && s.yard.is_some_and(|m| key(m.at) == k && self.world.rigid.get(s.body).is_some_and(|b| meet((c.lo, c.hi), (m.place, m.place + b.dims - 1)))));
        let r = self.world.rigid.get(id)?;
        let o = corner(r)?;
        if docked {
            c.why = Wait::Docked;
            return self.cranes_wait(k, c);
        }
        let to = key(store(&self.world, unkey(k)));
        let empty = Vec::new();
        let slots = self.chests.get(&to).unwrap_or(&empty);
        let builders = held(slots, robots::item_of(robots::Kind::Builder)).min(ROBOTS);
        c.owed = (c.owed + (rate + builders as f64) * EVERY as f64 / TICK_HZ).min(256.0);
        let mut stock: BTreeMap<u16, u32> = c.left.keys().map(|item| (*item, if c.slip.free { u32::MAX } else { held(slots, *item).saturating_sub(c.kept.contains(item) as u32) })).collect();
        // (no block goes down in someone)
        let bodies: Vec<DVec3> = self.clients.iter().filter(|c| !c.spectator).map(|p| r.to_local(p.phys.pos) - o.as_dvec3()).collect();
        let stands = |q: IVec3| bodies.iter().any(|p| { let d = *p - q.as_dvec3(); (-0.35..1.35).contains(&d.x) && (-0.35..1.35).contains(&d.y) && (-1.85..1.05).contains(&d.z) });
        let (mut set, mut used, mut n): (Vec<(IVec3, u16)>, BTreeMap<u16, u32>, usize) = (Vec::new(), BTreeMap::new(), 0);
        let mut put: std::collections::HashSet<IVec3> = Default::default();
        c.why = Wait::Store;
        while n < c.owed as usize {
            // the lowest cell there is a block for
            let next = c.left.iter().filter(|l| stock[l.0] > 0).filter_map(|(item, l)| Some((l.front()?.0, *item))).min_by_key(|x| (x.0.z, x.0.x, x.0.y));
            let Some((_, item)) = next else { break };
            let (q, m) = c.left.get_mut(&item).expect("a kind of it").pop_front().expect("not empty");
            let half = other_half(q, m);
            // (built by hand, or something else in its place)
            if r.cell(o + q) != AIR || put.contains(&q) || half.is_some_and(|h| r.cell(o + h.0) != AIR || put.contains(&h.0)) || !berths(q, long) || q.z > YARD_HIGH || own(q, long).is_some() {
                continue;
            }
            if stands(q) || half.is_some_and(|h| stands(h.0)) {
                // (later, when they have moved on)
                c.left.get_mut(&item).expect("a kind of it").push_back((q, m));
                stock.insert(item, 0);
                c.why = Wait::Someone;
                continue;
            }
            for (q, m) in std::iter::once((q, m)).chain(half) {
                put.insert(q);
                set.push((o + q, m));
            }
            n += 1;
            if !c.slip.free {
                *stock.get_mut(&item).expect("counted above") -= 1;
                *used.entry(item).or_default() += 1;
            }
        }
        c.owed -= n as f64;
        c.left.retain(|_, l| !l.is_empty());
        c.n = c.left.values().map(VecDeque::len).sum();
        for (item, n) in used {
            take(self.chests.get_mut(&to).expect("counted in it"), item, n);
            *self.item_made.entry(item).or_default() -= n as i64;
        }
        if n > 0 {
            c.waited = 0;
            self.world.rigid.set_cells(id, &set);
            self.settle_aboard(id, set.iter().map(|s| s.0).collect(), None);
        }
        if c.n == 0 {
            // (what somebody put in the way, or the hull that stood there, is not the plan's)
            let r = self.world.rigid.get(id)?;
            let wrong = self.bots.drawn.get(&c.slip.plan).map_or(0, |p| cells(p, c.slip.turn, c.slip.at).iter().filter(|w| robots::planned(r.cell(o + w.0)) != w.1).count());
            let but = if wrong > 0 { format!(" {wrong} are left out: something else stands there.") } else { String::new() };
            return Some(format!("The cranes have built the ship: {} blocks.{but} Its cockpit takes it out of the yard.", c.of - wrong.min(c.of)));
        }
        if n == 0 { self.cranes_wait(k, c) } else { None }
    }

    /// The cranes `c` of yard `k` had nothing to do this time: what is told when that lasts ten seconds.
    fn cranes_wait(&self, k: PileKey, c: &mut Cranes) -> Option<String> {
        // (nothing saved up while they wait)
        c.owed = c.owed.min(1.0);
        c.waited += EVERY;
        (c.waited == 10 * TICK_HZ as u64).then(|| format!("The cranes wait, {} blocks to go. {}", c.n, self.cranes_lack(k, c)))
    }

    /// What the cranes `c` of yard `k` wait for, in words.
    fn cranes_lack(&self, k: PileKey, c: &Cranes) -> String {
        let full = self.chests.get(&key(store(&self.world, unkey(k)))).is_some_and(|s| s.iter().all(Option::is_some));
        match c.why {
            Wait::Docked => "A ship lies docked in the way: fly it out.".into(),
            Wait::Someone => "Somebody stands where the next block goes.".into(),
            Wait::Store if full => format!("The yard's store is full of other things: take some out. They need: {}.", listed(c.need())),
            Wait::Store => format!("The elevator's hold has to bring: {}.", listed(c.need())),
        }
    }

    /// What the desk says of the cranes of yard `k`.
    pub(super) fn cranes_say(&self, k: PileKey) -> String {
        match self.lifters.cranes.get(&k) {
            Some(c) if c.waited > 0 => format!("The cranes wait, {} of the ship's {} blocks to go. {}", c.n, c.of, self.cranes_lack(k, c)),
            Some(c) => format!("The cranes build a ship: {} of its {} blocks to go, {}.", c.n, c.of, listed(c.need())),
            None => "The cranes stand still: a drawn plan used on the berth has them build its ship.".into(),
        }
    }

    pub(super) fn cranes_file(&self) -> CranesFile {
        self.lifters.slips.iter().map(|(k, v)| (unkey(*k), v.clone())).collect()
    }

    /// The cranes of a save, after its yards and its plans.
    pub(super) fn load_cranes(&mut self, f: &CranesFile) {
        for (at, slips) in f {
            let k = key(*at);
            for slip in slips {
                let slip = Slip { turn: slip.turn % 4, ..*slip };
                let near = -crate::yard::FAR..=crate::yard::FAR;
                let Some((plan, y)) = self.bots.drawn.get(&slip.plan).zip(self.lifters.yards.get(&k)).filter(|_| slip.at.to_array().iter().all(|x| near.contains(x))) else { continue };
                let (body, long) = (y.body, y.long);
                let all = cells(plan, slip.turn, slip.at);
                let (lo, hi) = if all.is_empty() { continue } else { span(&all) };
                // (one that is not over the berth was never laid out)
                if !berths(lo, long) || !berths(hi, long) || hi.z > YARD_HIGH {
                    continue;
                }
                let c = self.world.rigid.get(body).and_then(|r| Cranes::at(slip, plan, r, corner(r)?)).filter(|_| slip.on && !self.lifters.cranes.contains_key(&k));
                let on = c.is_some_and(|c| {
                    let there = self.world.rigid.get_mut(body).is_some_and(|r| make_room(r, c.hi));
                    if there {
                        self.lifters.cranes.insert(k, c);
                    }
                    there
                });
                self.remember(k, Slip { on, ..slip });
            }
        }
    }

    /// Whether some yard remembers a ship of plan `id`: the plan is kept.
    pub(super) fn on_slip(&self, id: u64) -> bool {
        self.lifters.slips.values().flatten().any(|s| s.plan == id)
    }
}

/// The box of yard body `r` grown to take in cell `hi` of the yard's, at once, all in it left as it was; false: it has no more room.
fn make_room(r: &mut Rigid, hi: IVec3) -> bool {
    let Some(far) = corner(r).map(|o| o + hi) else { return false };
    if far.cmplt(r.dims).all() {
        return true;
    }
    if !r.set_cell(far, BLOCKS.id("steel")) {
        return false;
    }
    r.set_cells([(far, AIR)]);
    r.asleep = true;
    true
}
