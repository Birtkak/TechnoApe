//! Server: chutes (the first machines, ADR 0374): every half second the top chute of each
//! run of chutes stacked one on another passes one item from the holder over it to the holder under the run. A
//! holder is a chest (any slot, in order) or a furnace (what comes out of it); it gives to a chest (onto a stack of
//! the item, else an empty slot) or a furnace (a fuel to the fuel slot, else an input that takes it, by the
//! furnace's own rules, `furnace::fits`). Nothing is made or lost, so the items' ledger does not move.
//! shortcut: down only, one item a pass, no world piles taken or dropped; the chutes are found again among the edits,
//! as the crops are.
//! The conveyors' ends too (ADR 0402): a belt that moves takes items one by one from the holder behind it wherever its lanes have room (`engine::belt`
//! carries them), and what it brings to the holder at its end goes in; the sorters' choices; and what they tell the clients.
//! What only stores (`engine::belt::stores`: chests, a fridge, a silo) gives and takes by a funnel alone (ADR 0613, the developer 2026-12-23),
//! on the belt or in line with it; a machine as before. A save of before gets its funnels by itself (`fit_funnels`).
use super::*;
use engine::belt::{funnel, runs, stores, Belts, Change, Item, END, GAP, GATE};
use engine::furnace;
use engine::recipes::RECIPES;
use engine::items::Stack;

/// Ticks between passes: two a second.
const EVERY: u64 = TICK_HZ as u64 / 2;
/// The longest run of chutes passed through.
const RUN: usize = 64;

/// The longest belt followed to its end.
const LONG: usize = 256;
/// Ticks between looks at where belts start and at what lies loose on them.
const LOOK: u64 = TICK_HZ as u64 / 4;
/// The tick of a `LOOK` it is done at.
const LATE: u64 = 3;
/// Up to so many ticks more than one a thing waits at the end of a belt before what had no room for it is asked again.
const AGAIN: u64 = TICK_HZ as u64 / 5;
/// Ticks between tellings of all that is near.
const TELL: u64 = 2 * TICK_HZ as u64;
/// Ticks a sorter's way on stands, where its end is not one holder, before what comes is surplus (`no_way_on`).
const STOOD: u64 = 3 * TICK_HZ as u64;
/// How far from a player belts are told, m: further than a pile is drawn.
const TOLD_M: f64 = 80.0;

/// The chute's block (kept: asked at every belt's end every tick).
fn chute_id() -> u16 {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("chute"));
    *ID
}

/// What puts things on a belt, the start of one behind a machine or a funnel: the belt's cell, the holders it takes from in order, the one the belt's
/// end brings to.
pub(super) struct Loader {
    at: Block,
    from: [Option<Block>; 2],
    /// Where on the belt, from which side (`Item::from`), and the one lane it fills (None: both).
    s: f32,
    side: i8,
    lane: Option<usize>,
    to: Option<Block>,
    /// Where that is an assembler or a machine that mixes, how many of each part it may still bring until the next look (`Furnace::wants_brought`).
    may: Option<Vec<(u16, u16)>>,
    /// Found nothing to bring: waits for the next look.
    idle: bool,
}

/// A funnel that takes things off a belt: the belt's cell, how far along they are taken, and the holders they go into.
pub(super) struct Taker {
    at: Block,
    s: f32,
    /// On a sorter: only what its gate let past.
    gate: bool,
    to: [Option<Block>; 2],
    /// What did not fit: not tried again until the next look, while all else is.
    full: Vec<Stack>,
}

/// What a funnel stands between.
struct Served {
    fills: bool,
    back: glam::IVec3,
    /// The holders at its back; on a belt the one at the belt's level comes first, as a belt's start took them.
    holders: [Option<Block>; 2],
    /// The belt under it (true) or before it; with none, the cell before it.
    belt: Option<(Block, bool)>,
    front: Block,
}

/// The belts of a save of before funnels that gave to or took from what only stores: the belt, and whether it is its start. Each works on as it did
/// until its funnel stands on it (`fit_funnels`).
pub(super) type OldEnds = std::collections::BTreeSet<(PileKey, bool)>;

/// What a tick did to the belts besides moving them, for the clients (`ToClient::Belts`).
#[derive(Default)]
struct Did(Vec<(Block, u8, Change)>);

impl Did {
    fn put(&mut self, belts: &mut Belts, b: Block, lane: usize, i: Item) -> bool {
        let on = belts.put(b, lane, i);
        if on {
            self.0.push((b, lane as u8, Change::Put(i.told())));
        }
        on
    }
    fn take(&mut self, belts: &mut Belts, b: Block, lane: usize, k: usize) {
        if let Some(i) = belts.take(b, lane, k) {
            self.0.push((b, lane as u8, Change::Gone(i.at())));
        }
    }
}

/// What a cell holds items as.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Holds {
    Chest,
    Furnace,
    /// A shredder: it has no slots, and what goes in is gone.
    Shredder,
}

impl Server {
    /// What the edits did to the chutes: one put down joins, one gone leaves.
    pub(super) fn note_chutes(&mut self, changed: &[(Block, u16)]) {
        let chute = chute_id();
        for &(b, m) in changed {
            if m == chute {
                self.chutes.insert(key(b));
            } else {
                self.chutes.remove(&key(b));
            }
            if funnel(m).is_some() {
                self.funnels.insert(key(b));
            } else {
                self.funnels.remove(&key(b));
            }
            // (and the automatic switches: `signals`)
            if engine::signal::of(m).is_some() {
                self.autos.insert(key(b));
            }
        }
    }

    /// The holder at b, if any.
    fn holds(&self, b: Block) -> Option<Holds> {
        let m = self.world.block(b);
        if RECIPES.furnace(m).is_some() {
            Some(Holds::Furnace)
        } else if self.chest_at(b) {
            Some(Holds::Chest)
        } else if engine::belt::shreds(m) {
            Some(Holds::Shredder)
        } else {
            None
        }
    }

    /// The first slots of the holder at b that say what a request chest asks for (`robots::asks`): nothing goes in or out there but by hand.
    fn asks(&self, b: Block) -> usize {
        engine::robots::asks(self.world.block(b))
    }

    /// Whether the holder at `b` is a fuel loader: its fuel is for the ship, and only the empties come out by belt, chute or bucket elevator.
    fn keeps_fuel(&self, b: Block) -> bool {
        engine::ship::is_loader(self.world.block(b))
    }

    /// Whether the holder at `to` takes one of `s`.
    pub(super) fn takes_one(&self, to: Block, s: Stack) -> bool {
        self.holds(to).is_some_and(|z| self.put_into(z, to, Stack { n: 1, ..s }).is_some())
    }

    /// The holder under the run of chutes from `b` down, or `b` itself where no chute is.
    pub(super) fn down_chutes(&self, mut b: Block) -> Block {
        let chute = chute_id();
        for _ in 0..RUN {
            if self.world.block(b) != chute {
                break;
            }
            b.pos -= glam::IVec3::Z;
        }
        // (any cell of a steel boiler is the boiler)
        engine::multiblocks::of(&self.world, b).unwrap_or(b)
    }

    /// As many of stack `s` as fit into the holder at `to` put in, one by one; how many are left.
    pub(super) fn fill(&mut self, to: Block, s: Stack) -> u16 {
        self.fill_by(to, s, false)
    }

    /// As `fill`, for what a flight brings home: a launch gantry's shares (`shared`) are for belts and chutes alone.
    pub(super) fn fill_home(&mut self, to: Block, s: Stack) -> u16 {
        self.fill_by(to, s, true)
    }

    fn fill_by(&mut self, to: Block, s: Stack, home: bool) -> u16 {
        let Some(z) = self.holds(to) else { return s.n };
        if z == Holds::Shredder {
            return if self.shred(to, s) { 0 } else { s.n };
        }
        for left in (1..=s.n).rev() {
            let one = Stack { n: 1, ..s };
            let new = if home { self.put_onto(z, to, self.slots_at(z, to), one) } else { self.put_into(z, to, one) };
            let Some(new) = new else { return left };
            match z {
                Holds::Chest => drop(self.chests.insert(key(to), new)),
                Holds::Furnace => self.furnaces.entry(key(to)).or_default().slots = new,
                Holds::Shredder => {}
            }
        }
        0
    }

    /// Stack `s` gone for good in the shredder at `b` ([draft]), counted as used; whether it took it: not without power.
    fn shred(&mut self, b: Block, s: Stack) -> bool {
        let turns = self.shredder_turns(b);
        if turns {
            *self.matter_out.entry("shredded").or_default() += engine::recipes::mass(s.item) * s.n as f64;
            *self.item_made.entry(s.item).or_default() -= s.n as i64;
            self.factory.note(self.tick, key(b), self.world.block(b), &[(s.item, -(s.n as i64))]);
        }
        turns
    }

    /// Whether the shredder at `b` turns: on a fifth of its power or more (as a lamp goes dark), and nothing holds it.
    fn shredder_turns(&self, b: Block) -> bool {
        !self.told_to_wait(key(b)) && self.elec.share(key(b)) >= 0.2
    }

    /// The first stack the holder at `from` gives that `to` takes (any, with no holder there), at most `most` of it, out of it. (Not an engine's: the
    /// empty bucket in a boiler is for its pump.)
    #[cfg(test)]
    pub(super) fn draw(&mut self, from: Block, most: u16, to: Option<Block>) -> Option<Stack> {
        self.draw_of(from, most, to, None)
    }

    /// The filled slots of the holder at `from` that a funnel, a chute or a bucket elevator may draw from: a furnace's out slots and the containers it
    /// gave back (`Furnace::given_back`); none
    /// of a space elevator's hold (what is in it goes up); not what a request chest asks for, a fuel loader's fuel, or the last of
    /// a thing on a pod pad.
    pub(super) fn may_leave(&self, from: Block) -> Vec<usize> {
        let m = self.world.block(from);
        if engine::tether::is_elevator(m) {
            return Vec::new();
        }
        let (pad, kept) = (engine::tether::is_pad(m), self.keeps_fuel(from));
        match self.holds(from) {
            Some(Holds::Chest) => self.chests.get(&key(from)).map_or_else(Vec::new, |v| (self.asks(from)..v.len()).filter(|&k| v[k].is_some() && !(pad && Server::pad_keeps(v, k)) && !(kept && crate::loader::fuel_in(&v[k]))).collect()),
            Some(Holds::Furnace) => self.furnaces.get(&key(from)).map_or_else(Vec::new, |f| {
                let made = furnace::OUTS.into_iter().filter(|&k| f.slots.get(k).is_some_and(Option::is_some));
                made.chain(RECIPES.furnace(m).into_iter().flat_map(|d| f.given_back(d, &RECIPES))).collect()
            }),
            Some(Holds::Shredder) | None => Vec::new(),
        }
    }

    /// As `draw`, and of what `may` names alone, where it is given.
    fn draw_of(&mut self, from: Block, most: u16, to: Option<Block>, may: Option<&[(u16, u16)]>) -> Option<Stack> {
        // (nor a belt or a funnel a steam engine's: a chute under one still takes its empty buckets, as it did)
        if engine::shaft::SHAFTS.of(self.world.block(from)).is_some_and(|p| matches!(p.kind, engine::shaft::Kind::Engine { .. })) {
            return None;
        }
        let ks = self.may_leave(from);
        let slots: &[Slot] = match self.holds(from)? {
            Holds::Chest => self.chests.get(&key(from))?,
            Holds::Furnace => &self.furnaces.get(&key(from))?.slots,
            Holds::Shredder => return None,
        };
        let takes = |s: &Stack| may.is_none_or(|m| s.payload == 0 && m.iter().any(|p| p.0 == s.item && p.1 > 0)) && to.is_none_or(|t| self.holds(t).is_some_and(|z| self.put_into(z, t, Stack { n: 1, ..*s }).is_some()));
        let k = ks.into_iter().find(|&k| slots.get(k).and_then(|s| s.as_ref()).is_some_and(takes))?;
        let slot = match self.holds(from)? {
            Holds::Chest => &mut self.chests.get_mut(&key(from))?[k],
            Holds::Furnace => &mut self.furnaces.get_mut(&key(from))?.slots[k],
            Holds::Shredder => return None,
        };
        let s = slot.as_mut()?;
        let out = Stack { n: s.n.min(most), ..*s };
        s.n -= out.n;
        if s.n == 0 {
            *slot = None;
        }
        Some(out)
    }

    /// What the funnel in cell `b` stands between; None where none is.
    fn served(&self, b: Block) -> Option<Served> {
        let f = funnel(self.world.block(b))?;
        let cell = |d: glam::IVec3| Block { pos: b.pos + d, ..b };
        // (nothing goes through a tunnel's lid, nor out of its way in: what is under the ground lies in there)
        let belt = |c: Block| runs(self.world.block(c)).is_some();
        let (under, front) = (cell(-glam::IVec3::Z), cell(-f.back));
        let on = belt(under) && engine::belt::tunnel(self.world.block(under)).is_none();
        let holder = |c: Block| Some(if f.fills { self.down_chutes(c) } else { engine::multiblocks::of(&self.world, c).unwrap_or(c) }).filter(|c| self.holds(*c).is_some());
        let holders = if on { [holder(cell(f.back - glam::IVec3::Z)), holder(cell(f.back))] } else { [holder(cell(f.back)), None] };
        Some(Served { fills: f.fills, back: f.back, holders, belt: if on { Some((under, true)) } else { (belt(front) && !(f.fills && engine::belt::tunnel(self.world.block(front)) == Some(false))).then_some((front, false)) }, front })
    }

    /// The holders the last belt of a line, at `b` running `d`, brings to by itself: the cell ahead of it and the one over that, or under their
    /// chutes. None that only stores: that takes a funnel.
    fn ahead(&self, b: Block, d: glam::IVec3) -> impl Iterator<Item = Block> + '_ {
        let old = self.old_ends.contains(&(key(b), false));
        [0, 1].into_iter().map(move |z| Block { pos: b.pos + d + glam::IVec3::Z * z, ..b }).filter(move |c| old || !stores(self.world.block(*c))).map(|c| self.down_chutes(c))
    }

    /// The holder the belt at `b`, running `d`, brings things to, belt after belt; None for a ring, for none there, and where a sorter or a funnel on
    /// the way may send them elsewhere.
    fn belt_end(&self, b: Block, d: glam::IVec3) -> Option<Block> {
        self.line_end(b, d, 0).map(|e| e.0)
    }

    /// `belt_end`, and the last belt before it with the lane there that `lane` of the first runs into.
    fn line_end(&self, b: Block, d: glam::IVec3, mut lane: usize) -> Option<(Block, Block, usize)> {
        let (mut c, mut d) = (b, d);
        for _ in 0..LONG {
            if self.shows(c) > 0 {
                return None;
            }
            let takes = |f: Block, on: bool| self.served(f).filter(|s| s.fills && s.belt == Some((c, on))).and_then(|s| s.holders.into_iter().flatten().next());
            let over = takes(Block { pos: c.pos + glam::IVec3::Z, ..c }, true);
            // (a tunnel with no way out brings nothing anywhere)
            let (next, _) = engine::belt::onto(&self.world, c, d)?;
            let Some(n) = self.world.turning.get(&next).and_then(|_| runs(self.world.block(next))) else {
                let ahead = takes(next, false).or_else(|| self.ahead(c, d).find(|h| self.holds(*h).is_some()));
                // (a funnel over it and something before it: either may take)
                return if over.is_some() && ahead.is_some() && over != ahead { None } else { over.or(ahead) }.map(|h| (h, c, lane));
            };
            if over.is_some() {
                return None;
            }
            lane = engine::belt::joins(&self.world, next, n, d).and_then(|o| o.1).unwrap_or(lane);
            (c, d) = (next, n);
        }
        None
    }

    /// Whether what stands at the middle of the sorter `s.at`, running `d`, has no room further on ([draft]; only then does a shredder get it): the holder
    /// at the line's end takes no more of what waits there. A line that only stands, for power, for a gap where another joins or at a slower belt, has room. Where
    /// the end is not one holder (another sorter, a funnel on the way) it is full once nothing has gone on for `STOOD`, its next belt running.
    fn no_way_on(&mut self, belts: &Belts, s: &engine::belt::Stop, d: glam::IVec3) -> bool {
        let (now, at) = (self.tick, (s.at, s.lane));
        let Some((next, _)) = engine::belt::onto(&self.world, s.at, d) else { return false };
        let runs_on = runs(self.world.block(next));
        let end = match runs_on {
            Some(n) => self.line_end(next, n, engine::belt::joins(&self.world, next, n, d).and_then(|o| o.1).unwrap_or(s.lane)),
            None => self.ahead(s.at, d).find(|h| self.holds(*h).is_some()).map(|h| (h, s.at, s.lane)),
        };
        if let Some((end, last, lane)) = end {
            return belts.cells.get(&last).and_then(|c| c[lane].first()).is_some_and(|i| !self.takes_one(end, i.stack));
        }
        let e = self.stood.entry(at).or_insert((now, now));
        // (the next takes a moment to come up behind one that went aside)
        if now > e.1 + TICK_HZ as u64 {
            *e = (now, now);
        }
        e.1 = now;
        now - e.0 >= STOOD && (runs_on.is_none() || engine::belt::speed(&self.world, next).is_some_and(|v| v > 0.0))
    }

    /// Whether the belt off a sorter's side at `side`, running `d`, ends in a shredder; looked for twice a second.
    fn to_shredder(&mut self, side: Block, d: glam::IVec3) -> bool {
        let now = self.tick;
        if let Some(e) = self.drains.get(&side).filter(|e| now < e.1) {
            return e.0;
        }
        let is = self.belt_end(side, d).is_some_and(|h| engine::belt::shreds(self.world.block(h)));
        self.drains.insert(side, (is, now + EVERY));
        is
    }

    /// How many of each part the belt from `at` may still bring the assembler or the machine that mixes at `to` from the holders `from`; None where that is none.
    fn may_bring(&self, belts: &Belts, at: Block, d: glam::IVec3, from: [Option<Block>; 2], to: Block) -> Option<Vec<(u16, u16)>> {
        let def = RECIPES.furnace(self.world.block(to)).filter(|f| f.assembles || (f.driven || f.powered) && RECIPES.machine(f.block))?;
        let (mut coming, mut b, mut d) = (Vec::new(), at, d);
        for _ in 0..LONG {
            coming.extend(belts.cells.get(&b).into_iter().flatten().flatten().map(|i| i.stack));
            let Some((next, _)) = engine::belt::onto(&self.world, b, d) else { break };
            b = next;
            let Some(n) = engine::belt::runs(self.world.block(b)) else { break };
            d = n;
        }
        let stock: Vec<Stack> = from.iter().flatten().filter_map(|c| match self.holds(*c)? {
            Holds::Chest => self.chests.get(&key(*c)).map(|s| s.iter().flatten().copied().collect::<Vec<_>>()),
            Holds::Furnace => self.furnaces.get(&key(*c)).map(|f| furnace::OUTS.iter().filter_map(|&k| f.slots.get(k).copied().flatten()).collect()),
            Holds::Shredder => None,
        }).flatten().collect();
        match self.furnaces.get(&key(to)) {
            Some(f) => f.wants_brought(def, &RECIPES, &coming, &stock),
            // (an assembler with no recipe chosen wants nothing; a machine nothing was ever in is empty)
            None if def.assembles => Some(Vec::new()),
            None => furnace::Furnace::default().wants_brought(def, &RECIPES, &coming, &stock),
        }
    }

    /// The holder at `b` or in the cell over it, or under their chutes.
    fn holder_by(&self, b: Block) -> Option<Block> {
        [0, 1].map(|z| self.down_chutes(Block { pos: b.pos + glam::IVec3::Z * z, ..b })).into_iter().find(|c| self.holds(*c).is_some())
    }

    /// The belts a tick on: moved, emptied into what stands at their ends, sorted, and loaded from what stands behind them.
    pub(super) fn conveyors(&mut self) {
        let mut did = Did::default();
        if !self.world.turning.is_empty() || !self.world.belts.is_empty() {
            let mut belts = std::mem::take(&mut self.world.belts);
            // (off the ticks at which the power, the furnaces and all else that goes by the second are stepped)
            if self.tick % LOOK == LATE {
                self.look_at_belts(&mut belts, &mut did);
            }
            let told = std::cell::RefCell::new(&mut did);
            self.works_line(&mut belts, |w, b, lane, i| told.borrow_mut().put(w, b, lane, i), |w, b, lane, k| told.borrow_mut().take(w, b, lane, k));
            // (from the last of a lane, so those before it keep their places)
            for s in belts.step(&self.world, (1.0 / TICK_HZ) as f32).into_iter().rev() {
                let i = belts.cells[&s.at][s.lane][s.k];
                let Some(d) = engine::belt::runs(self.world.block(s.at)) else { continue };
                if engine::belt::tunnel(self.world.block(s.at)) == Some(false) {
                    continue;
                }
                if s.gate {
                    self.sort(&mut belts, &mut did, s, i, d);
                } else {
                    // (hundreds stand at the ends of a big factory, and each asking costs what the holder has slots)
                    if self.full_ends.get(&(s.at, s.lane)).is_some_and(|e| e.0 == i.stack && self.tick < e.1) {
                        continue;
                    }
                    let ahead: Vec<Block> = self.ahead(s.at, d).collect();
                    if ahead.into_iter().any(|h| self.fill(h, i.stack) == 0) {
                        did.take(&mut belts, s.at, s.lane, s.k);
                    } else {
                        // (each its own while, another every time: not all on one tick, and of two at one holder neither always first)
                        let wait = 2 + cell_hash(s.at, 2 * self.tick + s.lane as u64) % AGAIN;
                        self.full_ends.insert((s.at, s.lane), (i.stack, self.tick + wait));
                    }
                }
            }
            let mut takers = std::mem::take(&mut self.takers);
            for t in takers.iter_mut() {
                self.take_off(&mut belts, &mut did, t);
            }
            self.takers = takers;
            let mut loaders = std::mem::take(&mut self.loaders);
            for l in loaders.iter_mut().filter(|l| !l.idle) {
                for lane in (0..2).filter(|k| l.lane.is_none_or(|l| l == *k)) {
                    // (asked before anything leaves the holder)
                    let at = belts.start(&self.world, l.at, lane, l.s, (1.0 / TICK_HZ) as f32);
                    if !belts.room(l.at, lane, at) {
                        continue;
                    }
                    let Some(s) = l.from.into_iter().flatten().find_map(|c| self.draw_of(c, 1, l.to, l.may.as_deref())) else {
                        l.idle = true;
                        break;
                    };
                    if let Some(p) = l.may.iter_mut().flatten().find(|p| p.0 == s.item) {
                        p.1 -= 1;
                    }
                    did.put(&mut belts, l.at, lane, Item::new(s, at, l.side));
                }
            }
            self.loaders = loaders;
            self.world.belts = belts;
        }
        self.tell_belts(did);
    }

    /// An item at a sorter's middle ([draft]): what its filter picks goes off its left side, into a holder there or onto a belt, and waits while that is
    /// full or gone; the rest straight on. With no filter it sends one aside and one on by turns, and where one way is full the other; with nothing
    /// at its side it is a plain belt. With no filter and a shredder at its side, or at the end of the belt there ([draft]), all goes on and only
    /// what has no room further on aside.
    fn sort(&mut self, belts: &mut Belts, did: &mut Did, s: engine::belt::Stop, i: Item, d: glam::IVec3) {
        let left = glam::IVec3::new(-d.y, d.x, 0);
        let side = Block { pos: s.at.pos + left, ..s.at };
        let belt = engine::belt::runs(self.world.block(side)).and_then(|sd| engine::belt::joins(&self.world, side, sd, left));
        let holder = if belt.is_some() { None } else { self.holder_by(side) };
        let filter = self.chests.get(&key(s.at)).and_then(|f| f[0]);
        // (room for it past the middle, before the one ahead; on a fast belt it is asked for before the middle, and one ahead that moves makes room)
        let clear = s.k == 0 || belts.cells[&s.at][s.lane][s.k - 1].s >= if s.full { GATE } else { i.s.min(GATE) } + GAP - 1e-3;
        let surplus = filter.is_none() && match (belt, holder) {
            (Some(_), _) => engine::belt::runs(self.world.block(side)).is_some_and(|sd| self.to_shredder(side, sd)),
            (_, h) => h.is_some_and(|h| engine::belt::shreds(self.world.block(h))),
        };
        let picks = filter.map(|f| ITEMS.alike(f, i.stack));
        let ways: &[bool] = match picks {
            Some(p) => if p { &[true] } else { &[false] },
            None if belt.is_none() && holder.is_none() => &[false],
            None if surplus => if !clear && s.full && self.no_way_on(belts, &s, d) { &[true] } else { &[false] },
            None => if self.split.contains(&key(s.at)) { &[true, false] } else { &[false, true] },
        };
        for &aside in ways {
            let went = if !aside {
                clear
            } else if let Some((from, lane)) = belt {
                let lane = lane.unwrap_or(s.lane);
                let at = belts.start(&self.world, side, lane, 0.0, (1.0 / TICK_HZ) as f32);
                did.put(belts, side, lane, Item::new(i.stack, at, from))
            } else {
                holder.is_some_and(|h| self.fill(h, i.stack) == 0)
            };
            if !went {
                continue;
            }
            if aside {
                did.take(belts, s.at, s.lane, s.k);
            } else {
                self.stood.remove(&(s.at, s.lane));
                belts.cells.get_mut(&s.at).unwrap()[s.lane][s.k].past = true;
                did.0.push((s.at, s.lane as u8, Change::Past(i.at())));
            }
            if picks.is_none() && !surplus {
                if aside { self.split.remove(&key(s.at)) } else { self.split.insert(key(s.at)) };
            }
            return;
        }
    }

    /// Now and then: what lies on a belt that is gone falls, what lies loose on a turning one goes onto its lanes, and which belts start at a holder.
    fn look_at_belts(&mut self, belts: &mut Belts, did: &mut Did) {
        let mut lost: Vec<Block> = belts.cells.keys().copied().filter(|b| self.world.loaded(b.body as usize) && engine::belt::runs(self.world.block(*b)).is_none()).collect();
        lost.sort_unstable_by_key(|b| key(*b));
        for b in lost {
            let long = belts.cells[&b].iter().map(Vec::len).sum();
            let mut slots: Vec<Slot> = vec![None; long];
            for i in belts.cells.remove(&b).unwrap().iter().flatten() {
                items::give(&mut slots, i.stack);
            }
            self.split.remove(&key(b));
            self.lay(b, slots.into_iter().flatten().collect(), (0, 0));
        }
        let mut rigid = std::mem::take(&mut self.world.rigid);
        let (mut none, mut less) = (Vec::new(), Vec::new());
        for r in rigid.list.iter_mut() {
            // (what a player died with lies as it is, for them)
            let Some(l) = r.loose.as_mut().filter(|l| l.mark == 0) else { continue };
            let b = self.world.block_at(r.pos - phys::up(&self.world, r.pos) * 0.35);
            let Some(d) = self.world.turning.get(&b).and_then(|_| engine::belt::runs(self.world.block(b))) else { continue };
            // (not onto the way out, whose lanes begin under the ground)
            if engine::belt::tunnel(self.world.block(b)) == Some(true) {
                continue;
            }
            let (s, across) = engine::belt::along(&self.world, b, d, r.pos);
            let s = (s as f32).clamp(0.0, if self.shows(b) > 0 { GATE } else { 0.9 });
            let lane = (across < 0.5) as usize;
            let was = l.stack.n;
            for lane in [lane, 1 - lane] {
                if l.stack.n > 0 && did.put(belts, b, lane, Item::new(l.stack, s, 0)) {
                    l.stack.n -= 1;
                }
            }
            match l.stack.n {
                0 => none.push(r.id),
                n if n < was => less.push(r.id),
                _ => {}
            }
        }
        none.into_iter().for_each(|id| drop(rigid.remove(id)));
        less.into_iter().for_each(|id| rigid.changed(id));
        self.world.rigid = rigid;
        if self.tick % (2 * LOOK) != LATE {
            return;
        }
        self.full_ends.retain(|_, e| e.1 > self.tick);
        self.drains.retain(|_, e| e.1 > self.tick);
        self.stood.retain(|_, e| e.1 + TICK_HZ as u64 >= self.tick);
        // (a tunnel's way out starts at its way in, whatever stands behind it)
        let begins = |m: u16| runs(m).filter(|_| engine::belt::tunnel(m) != Some(true));
        let loader = |at: Block, d: glam::IVec3, from: [Option<Block>; 2], (s, side, lane): (f32, i8, Option<usize>)| {
            from.iter().flatten().next()?;
            let to = self.belt_end(at, d);
            Some(Loader { at, from, s, side, lane, to, may: to.and_then(|t| self.may_bring(belts, at, d, from, t)), idle: false })
        };
        // (what stands behind it first, air or a belt behind most: few are left to put in order)
        let mut starts: Vec<(Block, glam::IVec3, [Option<Block>; 2])> = (self.world.turning.keys())
            .filter_map(|&at| {
                let d = begins(self.world.block(at))?;
                let old = || self.old_ends.contains(&(key(at), true));
                let from = [0, 1].map(|z| Block { pos: at.pos - d + glam::IVec3::Z * z, ..at }).map(|c| {
                    let m = self.world.block(c);
                    let some = m != AIR && runs(m).is_none() && (!stores(m) || old());
                    some.then(|| engine::multiblocks::of(&self.world, c).unwrap_or(c)).filter(|c| self.holds(*c).is_some())
                });
                from.iter().any(Option::is_some).then_some((at, d, from))
            })
            .collect();
        // (in the same order on every run)
        starts.sort_unstable_by_key(|b| key(b.0));
        let mut loaders: Vec<Loader> = starts.into_iter().filter_map(|(at, d, from)| loader(at, d, from, (0.0, 0, None))).collect();
        let mut takers = Vec::new();
        for k in &self.funnels {
            // (one a signal holds lets all by, and gives nothing)
            if self.told_to_wait(*k) {
                continue;
            }
            let Some(f) = self.served(unkey(*k)) else { continue };
            let Some((at, on)) = f.belt.filter(|b| self.world.turning.contains_key(&b.0)) else { continue };
            let Some(d) = runs(self.world.block(at)) else { continue };
            let gate = self.shows(at) > 0;
            if f.fills {
                // (off the end of the belt that runs into it; else as it comes by)
                // (on a fast one a step before its end, as `Belts::step` asks there)
                let soon = if engine::belt::quick(&self.world, at) { (engine::belt::FAST / TICK_HZ) as f32 } else { 0.0 };
                let s = if gate || on || d != f.back { GATE } else { END - soon };
                takers.push(Taker { at, s, gate, to: f.holders, full: Vec::new() });
                continue;
            }
            // (at the start of the belt under it, where it runs away from the holder; beside it, onto the lane on its side. Before it, as a belt that
            // runs into it)
            let place = match on {
                true if gate || d == -f.back => Some((0.0, 0, None)),
                true => Some((GATE, 0, (d != f.back).then(|| (f.back != glam::IVec3::new(-d.y, d.x, 0)) as usize))),
                false => engine::belt::joins(&self.world, at, d, -f.back).map(|(side, lane)| (0.0, side, lane)),
            };
            loaders.extend(place.and_then(|p| loader(at, d, f.holders, p)));
        }
        (self.loaders, self.takers) = (loaders, takers);
    }

    /// What has come to a funnel that fills, into its holders; what does not fit is let by.
    fn take_off(&mut self, belts: &mut Belts, did: &mut Did, t: &mut Taker) {
        for lane in 0..2 {
            for k in (0..belts.cells.get(&t.at).map_or(0, |c| c[lane].len())).rev() {
                let i = belts.cells[&t.at][lane][k];
                if i.s < t.s || t.gate && !i.past || t.full.contains(&i.stack) {
                    continue;
                }
                if t.to.into_iter().flatten().any(|h| self.fill(h, i.stack) == 0) {
                    did.take(belts, t.at, lane, k);
                } else {
                    t.full.push(i.stack);
                }
            }
        }
    }

    /// The belts of a save of before funnels (ADR 0613): every start and end of one that may have stood at a chest.
    pub(super) fn find_old_ends(&mut self, edits: &[(Block, u16)]) {
        let stored: std::collections::HashSet<Block> = edits.iter().filter(|e| stores(e.1)).map(|e| e.0).collect();
        for &(b, m) in edits {
            let Some(d) = runs(m) else { continue };
            for start in [true, false] {
                let c = Block { pos: b.pos + if start { -d } else { d }, ..b };
                if stored.contains(&c) || stored.contains(&Block { pos: c.pos + glam::IVec3::Z, ..c }) {
                    self.old_ends.insert((key(b), start));
                }
            }
        }
    }

    /// Now and then: each old end of a belt gets its funnel, once the cell over it is free; one no more at a chest is forgotten.
    pub(super) fn fit_funnels(&mut self, changed: &mut Vec<(Block, u16)>) {
        if self.old_ends.is_empty() || !self.tick.is_multiple_of(2 * LOOK) {
            return;
        }
        for (k, start) in self.old_ends.clone() {
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            let back = runs(self.world.block(b)).map(|d| if start { -d } else { d });
            let at = |c: glam::IVec3| self.world.block(Block { pos: b.pos + c, ..b });
            let Some(back) = back.filter(|k| (stores(at(*k)) || stores(at(*k + glam::IVec3::Z))) && (start || runs(at(*k)).is_none())) else {
                self.old_ends.remove(&(k, start));
                continue;
            };
            let over = Block { pos: b.pos + glam::IVec3::Z, ..b };
            if at(glam::IVec3::Z) != AIR || !self.exists(over) || self.clients.iter().any(|c| !c.spectator && phys::holds(&self.world, &c.phys, over)) {
                continue;
            }
            let m = engine::belt::funnel_block(back, !start);
            self.world.set_block(over, m);
            changed.push((over, m));
            self.old_ends.remove(&(k, start));
        }
    }

    /// The place button on a conveyor ([draft]): what lies on it into client `i`'s slots, as much as fits.
    pub(super) fn take_belt(&mut self, i: usize, at: Block) {
        let c = &mut self.clients[i];
        if c.vitals.dead.is_some() || c.spectator || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        let (mut did, mut belts) = (Did::default(), std::mem::take(&mut self.world.belts));
        for lane in 0..2 {
            for k in (0..belts.cells.get(&at).map_or(0, |b| b[lane].len())).rev() {
                if items::give(&mut c.slots, belts.cells[&at][lane][k].stack) == 0 {
                    did.take(&mut belts, at, lane, k);
                    c.inv_dirty = true;
                }
            }
        }
        self.world.belts = belts;
        self.tell_belts(did);
    }

    /// Tells each client what `did` near it, and every `TELL` ticks all that lies on the belts there.
    fn tell_belts(&mut self, did: Did) {
        let all = self.tick.is_multiple_of(TELL) && (self.belts_told || !self.world.belts.is_empty());
        // (told of any since the last telling of all: the next says so, even of none)
        self.belts_told = if all { !self.world.belts.is_empty() } else { self.belts_told || !did.0.is_empty() };
        if !all && did.0.is_empty() {
            return;
        }
        for c in &self.clients {
            let near = |b: Block| c.near(self.world.block_centre(b), TOLD_M);
            // (all of it holds what this tick did)
            let all = all.then(|| self.world.belts.lanes(near));
            let changed: Vec<_> = if all.is_some() { Vec::new() } else { did.0.iter().copied().filter(|t| near(t.0)).collect() };
            if all.is_some() || !changed.is_empty() {
                c.link.send(ToClient::Belts { all, changed });
            }
        }
    }

    /// Every half second each run of chutes passes one item down (`pass`).
    pub(super) fn chutes(&mut self) {
        if self.chutes.is_empty() && self.funnels.is_empty() || !self.tick.is_multiple_of(EVERY) {
            return;
        }
        // (a funnel with no belt but a holder before it passes as a chute does)
        // (most stand on a belt: those are passed over at the first look)
        let on_belt = |b: Block| Some(self.world.block(Block { pos: b.pos - glam::IVec3::Z, ..b })).is_some_and(|m| runs(m).is_some() && engine::belt::tunnel(m).is_none());
        let alone = self.funnels.iter().filter(|k| !self.told_to_wait(**k)).map(|k| unkey(*k)).filter(|b| self.world.loaded(b.body as usize) && !on_belt(*b));
        let between: Vec<Served> = alone.filter_map(|b| self.served(b).filter(|f| f.belt.is_none())).collect();
        for f in between {
            let Some(back) = f.holders[0] else { continue };
            let (from, to) = if f.fills { (engine::multiblocks::of(&self.world, f.front).unwrap_or(f.front), back) } else { (back, self.down_chutes(f.front)) };
            // (as the start of a belt draws: a pod pad keeps its last, an elevator's hold all)
            if let Some(one) = self.draw_of(from, 1, Some(to), None) {
                self.fill(to, one);
            }
        }
        let chute = chute_id();
        for k in self.chutes.clone() {
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            if self.world.block(b) != chute {
                self.chutes.remove(&k);
                continue;
            }
            let up = Block { pos: b.pos + glam::IVec3::Z, ..b };
            // (only the run's top chute passes; the rest are its trough)
            if self.world.block(up) == chute {
                continue;
            }
            // (a signal at any chute of the run stops it)
            if !self.signals.held.is_empty() && (0..RUN as i32).map(|d| Block { pos: b.pos - glam::IVec3::Z * d, ..b }).take_while(|c| self.world.block(*c) == chute).any(|c| self.told_to_wait(key(c))) {
                continue;
            }
            self.pass(up, self.down_chutes(b));
        }
    }

    /// One item from the holder at `from` into the holder at `to`, the first that fits; whether one went.
    pub(super) fn pass(&mut self, from: Block, to: Block) -> bool {
        // (any cell of a steel boiler is the boiler)
        let [from, to] = [from, to].map(|b| engine::multiblocks::of(&self.world, b).unwrap_or(b));
        let (Some(a), Some(z)) = (self.holds(from), self.holds(to)) else { return false };
        let (fk, tk) = (key(from), key(to));
        let src: Vec<Slot> = match a {
            Holds::Chest => self.chests.get(&fk).cloned().unwrap_or_default(),
            Holds::Furnace => self.furnace_slots(from),
            Holds::Shredder => return false,
        };
        for i in self.may_leave(from) {
            let Some(s) = src.get(i).copied().flatten() else { continue };
            let one = Stack { n: 1, ..s };
            let Some(new) = self.put_into(z, to, one) else { continue };
            let mut left = src.clone();
            left[i] = (s.n > 1).then_some(Stack { n: s.n - 1, ..s });
            match a {
                Holds::Chest => {
                    self.chests.insert(fk, left);
                }
                Holds::Furnace => self.furnaces.entry(fk).or_default().slots = left,
                Holds::Shredder => {}
            }
            match z {
                Holds::Chest => {
                    self.chests.insert(tk, new);
                }
                Holds::Furnace => self.furnaces.entry(tk).or_default().slots = new,
                Holds::Shredder => drop(self.shred(to, one)),
            }
            return true;
        }
        false
    }

    /// Whether a holder stands at `b`.
    pub(super) fn holds_goods(&self, b: Block) -> bool {
        self.holds(b).is_some()
    }

    /// Whether `pass` would move something from the holder at `from` into the one at `to`.
    pub(super) fn passes(&self, from: Block, to: Block) -> bool {
        let (Some(a), Some(z)) = (self.holds(from), self.holds(to)) else { return false };
        let slots = match a {
            Holds::Chest => self.chests.get(&key(from)),
            Holds::Furnace => self.furnaces.get(&key(from)).map(|f| &f.slots),
            Holds::Shredder => None,
        };
        slots.is_some_and(|v| self.may_leave(from).into_iter().filter_map(|k| v[k]).any(|s| self.put_into(z, to, Stack { n: 1, ..s }).is_some()))
    }

    /// Whether `to` has no holder and no packed belt, or one with room for `n` of `item` (a mining drill stops when it has none, ADR 0488: what
    /// did not fit would pile up beside it).
    pub(super) fn room_for(&self, to: Block, (item, n): (u16, u16)) -> bool {
        let packed = |c: &[Vec<Item>; 2]| c.iter().all(|l| l.iter().any(|i| (i.s - GATE).abs() < GAP));
        if self.world.belts.cells.get(&to).is_some_and(packed) {
            return false;
        }
        let Some(z) = self.holds(to) else { return true };
        let one = Stack::new(item, 1);
        let mut slots = self.slots_at(z, to);
        for _ in 0..n {
            let Some(after) = self.shared(to, &slots, one).then(|| self.put_onto(z, to, slots, one)).flatten() else { return false };
            slots = after;
        }
        true
    }

    /// The slots of the holder at `to`.
    fn slots_at(&self, z: Holds, to: Block) -> Vec<Slot> {
        match z {
            Holds::Chest => self.chests.get(&key(to)).cloned().unwrap_or_else(|| vec![None; items::CHEST_SLOTS]),
            Holds::Furnace => self.furnace_slots(to),
            Holds::Shredder => Vec::new(),
        }
    }

    /// Whether belts and chutes may bring one more of `one` to `to`, that holds `slots`: a launch gantry takes no more of each thing than its
    /// share, or a belt of rockets leaves its propellant no slot; of what a switch on it counts, that many stacks.
    fn shared(&self, to: Block, slots: &[Slot], one: Stack) -> bool {
        crate::space::gantry_stacks(self.world.block(to), slots, one.item).map(|most| self.cargo_most(key(to), one.item).unwrap_or(most)).is_none_or(|most| slots.iter().flatten().filter(|s| s.item == one.item && s.n >= ITEMS.stack(one.item)).count() < most)
    }

    /// The slots of the holder at `to` with `one` put in by a belt, a chute or a machine, or None where it does not fit.
    fn put_into(&self, z: Holds, to: Block, one: Stack) -> Option<Vec<Slot>> {
        let slots = self.slots_at(z, to);
        self.shared(to, &slots, one).then(|| self.put_onto(z, to, slots, one)).flatten()
    }

    /// `slots`, the holder's at `to`, with `one` put in, or None where it does not fit: a chest onto a stack of the
    /// item with room, else the first empty slot; a furnace's fuel slot for a fuel, else the input slot that holds the
    /// item, else the first empty one where it goes with what the others hold (`Furnace::agrees`), by its rules.
    fn put_onto(&self, z: Holds, to: Block, mut slots: Vec<Slot>, one: Stack) -> Option<Vec<Slot>> {
        let merge = |slots: &mut Vec<Slot>, ks: &[usize]| -> bool {
            let full = ITEMS.stack(one.item);
            if let Some(k) = ks.iter().copied().find(|&k| slots[k].is_some_and(|s| s.item == one.item && s.payload == one.payload && s.n < full)) {
                slots[k].as_mut().unwrap().n += 1;
                return true;
            }
            if let Some(k) = ks.iter().copied().find(|&k| slots[k].is_none()) {
                slots[k] = Some(one);
                return true;
            }
            false
        };
        match z {
            Holds::Chest => {
                // (a silo: one kind, in its first slot; nothing that carries something of its own, as a tool its wear)
                if crate::goods::is_silo(self.world.block(to)) {
                    let had = slots[0].map_or(0, |s| s.n);
                    let fits = one.payload == 0 && ITEMS.stack(one.item) > 1 && slots[0].is_none_or(|s| s.item == one.item) && had < crate::goods::SILO;
                    slots[0] = Some(Stack { n: had + 1, ..one });
                    return fits.then_some(slots);
                }
                // (a fuel loader: fuel alone, and never into the slots its empties need)
                let most = if engine::ship::is_loader(self.world.block(to)) {
                    if !crate::loader::is_fuel(one.item) {
                        return None;
                    }
                    slots.len() - crate::loader::EMPTIES
                } else {
                    slots.len()
                };
                let all: Vec<usize> = (self.asks(to)..most).collect();
                merge(&mut slots, &all).then_some(slots)
            }
            Holds::Shredder => self.shredder_turns(to).then_some(slots),
            Holds::Furnace => {
                let def = RECIPES.furnace(self.world.block(to))?;
                let old = slots;
                let choice = self.furnaces.get(&key(to)).and_then(|f| f.choice.clone());
                let fits = |new: Vec<Slot>| furnace::fits(&new, &old, &RECIPES, def, &choice).then_some(new);
                if def.fuel(&RECIPES, one.item).is_some() {
                    let mut new = old.clone();
                    return merge(&mut new, &[furnace::FUEL]).then_some(new).and_then(fits);
                }
                if let Some(k) = furnace::INS.into_iter().find(|&k| old[k].is_some_and(|s| s.item == one.item)) {
                    let mut new = old.clone();
                    return merge(&mut new, &[k]).then_some(new).and_then(fits);
                }
                furnace::INS.into_iter().filter(|&k| old[k].is_none()).find_map(|k| {
                    let mut new = old.clone();
                    new[k] = Some(one);
                    let now = furnace::Furnace { slots: new, choice: choice.clone(), ..Default::default() };
                    now.agrees(def, &RECIPES).then_some(now.slots).and_then(fits)
                })
            }
        }
    }
}
