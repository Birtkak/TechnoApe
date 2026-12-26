//! A furnace placed in the world (ADR 0141): its five slots (what goes in, the fuel, the mould, what
//! comes out, and a second input for an alloy: ADR 0142), its heat and the fire burning in it. The server steps it every tick; a client draws the same
//! struct in its window. The rows it works by are `recipes::RECIPES`' `melt`, `cast`, `fuel` and `furnace`.
use crate::items::{Slot, Stack, ITEMS};
use crate::recipes::{FurnaceDef, Recipes, Work};
use serde::{Deserialize, Serialize};

/// The slots, by index.
pub const IN: usize = 0;
pub const FUEL: usize = 1;
pub const MOULD: usize = 2;
pub const OUT: usize = 3;
/// The second input, beside the first (ADR 0142): last, so the first four keep their numbers on
/// the wire and in recordings.
pub const IN2: usize = 4;
/// A fire's crucible (ADR 0324): in a campfire, the metals' melts and the casts are worked, and only they.
pub const CRUCIBLE: usize = 5;
/// A work's third input and its second and third outputs ([draft]: several inputs and outputs), last so the first six
/// keep their numbers in saves and recordings.
pub const IN3: usize = 6;
pub const OUT2: usize = 7;
pub const OUT3: usize = 8;
/// An assembler's fourth to sixth inputs ([draft]: a grid recipe takes up to six kinds), last for the same reason.
pub const IN4: usize = 9;
pub const IN5: usize = 10;
pub const IN6: usize = 11;
pub const SLOTS: usize = 12;
/// The input slots, and the out slots: a work's `inputs()` go in any of the first, its `outputs()` each in its own of the second.
pub const INS: [usize; 6] = [IN, IN2, IN3, IN4, IN5, IN6];
pub const OUTS: [usize; 3] = [OUT, OUT2, OUT3];
/// The air's heat (C), what a furnace with no fire falls back to. shortcut: one number, not the weather's air
/// where it stands; a cold planet's furnace would cool to its own air.
pub const AIR_C: f32 = 20.0;

/// Whether the fire of `f` burns with no work in it: an open fire for its warmth (ADR 0251), a steel boiler for the water its inlets hold
/// (ADR 0430).
fn bare(f: &FurnaceDef) -> bool {
    f.open || crate::boiler::formed(f.block)
}

/// Why a furnace with no work whole does not work (`Furnace::stuck`).
#[derive(Clone, Debug, PartialEq)]
pub enum Stuck {
    /// Nothing in its input slots.
    Empty,
    /// The same item in two input slots, which no work takes.
    Twice,
    /// No work it can run takes these together.
    Apart,
    /// This lies in an input slot and no work it can run takes it.
    Alien(u16),
    /// This one burns in it and lies in an input slot.
    Fuel(u16),
    /// A work of these needs a crucible in the fire.
    Crucible,
    /// A work of these needs more heat than it stands: the coolest fire that reaches it.
    Hotter(u16),
    /// This one is only partly full (a bucket) or partly used.
    Part(u16),
    /// A cast's metal with no mould.
    Mould,
    /// So many more of each needed.
    Short(Vec<(u16, u16)>),
    /// Everything is there; what comes out has no room.
    Full,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Furnace {
    pub slots: Vec<Slot>,
    /// C.
    pub heat: f32,
    /// Seconds the fuel item burning now has left, and its fire's heat (C).
    pub burn: f32,
    pub flame: f32,
    /// Seconds the current work has had at its heat, and that work's name (a change of it starts again).
    pub work: f32,
    pub doing: Option<String>,
    /// The grid recipe an assembler makes (`ToServer::Choose`, [draft]); aboard a huge ship the work any machine does again and again
    /// (`again`); read in no other furnace (it was the cast chosen, until ADR 0323).
    pub choice: Option<String>,
}

impl Default for Furnace {
    fn default() -> Furnace {
        Furnace { slots: vec![None; SLOTS], heat: AIR_C, burn: 0.0, flame: 0.0, work: 0.0, doing: None, choice: None }
    }
}

/// Whether `out` can take `s` whole (one stack of its item).
/// Whether a work only empties a full bucket (a boiler's): its output is the empty bucket its input is the full row of.
pub fn empties(w: &Work) -> bool {
    ITEMS.get(w.input.0).and_then(|d| d.full.as_ref()).is_some_and(|f| f.1 == w.out.0)
}

/// Whether a work takes a full bucket, for which any bucket kind that holds the fluid stands (`is_input`).
pub fn of_a_bucket(w: &Work) -> bool {
    ITEMS.get(w.input.0).is_some_and(|d| d.full.is_some())
}

/// Whether `s` is a work's input `item` ([draft], the review: no batch from a part-full bucket). A full bucket's row (the water
/// bucket, the crude oil bucket) that a work takes whole (`whole`: not one that `empties` it as it goes) is only a full one (or one a
/// /give made, whose units are not counted, payload 0); and any bucket kind holding a full bucket of the row's fluid stands for it
/// (a steel bucket of crude), emptied where it stands when the work is done.
fn is_input(s: Stack, item: u16, whole: bool) -> bool {
    match ITEMS.get(item).and_then(|d| d.full.as_ref()) {
        Some(f) if whole => {
            let u = crate::liquid::U;
            if s.item == item {
                s.payload == 0 || s.payload as i64 >= u
            } else {
                let fluid = crate::fluids::FLUIDS.now().kind(&f.0);
                ITEMS.get(s.item).is_some_and(|d| d.melts.is_some()) && ITEMS.held_fluid(s).is_some_and(|h| Some(h.0) == fluid && h.1 >= u)
            }
        }
        _ => s.item == item,
    }
}

/// How many makes' worth of each part a belt keeps at an assembler and on its way there, at most a stack ([draft]).
const AHEAD: u16 = 4;

/// Whether `s` may be the input `item` of the work `w`. An assembler's is the whole item, none partly used, as in the crafting
/// grid (`recipes::make`).
fn feeds(w: &Work, s: Stack, item: u16) -> bool {
    if w.assembled { s.item == item && s.payload == 0 } else { is_input(s, item, !empties(w)) }
}

/// Whether stack `s` out of a chest serves as `item` for a work: a container of it full, nothing half used in an assembler.
pub fn serves(s: Stack, item: u16, assembles: bool) -> bool {
    if assembles { s.item == item && s.payload == 0 } else { is_input(s, item, true) }
}

fn room(out: Slot, s: (u16, u16)) -> bool {
    out.map_or(s.1 <= ITEMS.stack(s.0), |o| o.item == s.0 && o.payload == 0 && o.n + s.1 <= ITEMS.stack(s.0))
}

impl Furnace {
    /// A furnace as sent by a server or saved from before the second input (four slots), the crucible (five) or the third
    /// input and outputs (six), its slots made up to today's: everything indexes them all (ADR 0142's review).
    pub fn whole(mut self) -> Furnace {
        self.slots.resize(self.slots.len().max(SLOTS), None);
        self
    }

    /// A crucible sits in its crucible slot, and `f` takes one (ADR 0324).
    pub fn crucible(&self, f: &FurnaceDef) -> bool {
        f.crucible.is_some_and(|(c, _)| self.slots.get(CRUCIBLE).copied().flatten().is_some_and(|s| s.item == c))
    }

    /// The heat its fire is held to: `f`'s top, or its crucible's while a crucible is in it (ADR 0324).
    pub fn top(&self, f: &FurnaceDef) -> f32 {
        if self.crucible(f) { f.crucible.unwrap().1 } else { f.top }
    }

    /// The works `f` can run as it is now (ADR 0324): at most its top, a crucible's only with one in it and then
    /// no other.
    fn runnable<'a>(&self, f: &FurnaceDef, r: &'a Recipes) -> impl Iterator<Item = &'a Work> {
        let (top, crucible, assembles, generates) = (self.top(f), self.crucible(f), f.assembles, f.generates);
        // a machine runs its own works and they run nowhere else: water is split in the electrolyser, ore is not
        // smelted in it
        let machine = r.machine(f.block).then_some(f.block);
        // an assembler makes the recipe chosen in it and no other, nothing before one is
        let chosen = self.choice.as_ref().filter(|_| assembles).and_then(|c| r.assembly.get(c));
        let own = (!assembles && !generates).then(|| r.works_of(machine));
        chosen.into_iter().flatten().chain(own.into_iter().flatten()).filter(move |w| !generates && w.heat <= top && w.crucible == crucible)
    }

    /// Whether a work it can run mixes two inputs (glass: sand and limestone); `of`: these two among its inputs.
    pub fn mixes(&self, f: &FurnaceDef, r: &Recipes, of: Option<(u16, u16)>) -> bool {
        let has = |w: &Work, i: u16| w.inputs().any(|p| p.0 == i);
        self.runnable(f, r).any(|w| w.with.is_some() && of.is_none_or(|(a, b)| a != b && has(w, a) && has(w, b)))
    }

    /// The most inputs and the most outputs of a work `f` can run as it is now ([draft]: what its window shows).
    pub fn needs(&self, f: &FurnaceDef, r: &Recipes) -> (usize, usize) {
        self.runnable(f, r).fold((1, 1), |(i, o), w| (i.max(w.inputs().count()), o.max(w.outputs().count())))
    }

    /// Whether `item` may go in an input slot of `f` as it is now (ADR 0325): a work it can run takes it.
    pub fn takes(&self, f: &FurnaceDef, r: &Recipes, s: Stack) -> bool {
        self.runnable(f, r).any(|w| w.inputs().any(|p| feeds(w, s, p.0)))
    }

    /// Why `f` as it is now lets no `s` into an input slot, as `stuck` would say it of `s` alone in there; None where it does.
    pub fn refuses(&self, f: &FurnaceDef, r: &Recipes, s: Stack) -> Option<Stuck> {
        if self.takes(f, r, s) {
            return None;
        }
        let mut g = self.clone();
        for k in INS {
            if let Some(slot) = g.slots.get_mut(k) {
                *slot = None;
            }
        }
        g.slots[IN] = Some(s);
        Some(g.stuck(f, r))
    }

    /// Whether a work `f` can run makes something of `s` by itself: a log chars, a coal lump cokes.
    pub fn works_alone(&self, f: &FurnaceDef, r: &Recipes, s: Stack) -> bool {
        self.runnable(f, r).any(|w| w.inputs().count() == 1 && feeds(w, s, w.input.0))
    }

    /// Whether what lies in its input slots is all inputs of one work `f` can run, no item in two slots ([draft]): what a
    /// chute or a shift-click may leave there without stalling it (copper gravel beside tin gravel works nothing).
    pub fn agrees(&self, f: &FurnaceDef, r: &Recipes) -> bool {
        let held: Vec<Stack> = INS.iter().filter_map(|&k| self.slots.get(k).copied().flatten()).collect();
        (1..held.len()).all(|i| !held[..i].iter().any(|h| h.item == held[i].item))
            && self.runnable(f, r).any(|w| held.iter().all(|&h| w.inputs().any(|p| feeds(w, h, p.0))))
    }

    /// What lies in its input slots, the same item in two of them as one stack (bugs/2026-12-23_13-57-42); a thing partly used
    /// (a bucket's units, a tool's wear) stays its own.
    fn inside(&self) -> Vec<Stack> {
        let mut held: Vec<Stack> = Vec::new();
        for s in INS.iter().filter_map(|&k| self.slots.get(k).copied().flatten()) {
            match held.iter_mut().find(|h| h.item == s.item && h.payload == 0 && s.payload == 0) {
                Some(h) => h.n = h.n.saturating_add(s.n),
                None => held.push(s),
            }
        }
        held
    }

    /// The input slot that holds `item`, if one does.
    fn holds(&self, item: u16) -> Option<usize> {
        INS.into_iter().find(|&k| self.slots[k].is_some_and(|s| s.item == item || is_input(s, item, true)))
    }

    /// Whether the mould `item` may go in the mould slot of `f` as it is now (ADR 0325): it casts there.
    pub fn casts(&self, f: &FurnaceDef, r: &Recipes, item: u16) -> bool {
        self.runnable(f, r).any(|w| w.mould == Some(item))
    }

    /// The work its slots hold now, whatever the heat: of the works `f` reaches (a crucible's only with one in it, and
    /// then no other: ADR 0324), its inputs there (enough of them, in any slots and any order, nothing
    /// else in the input slots; a work of one input runs only with the others empty), for a cast its mould there (ADR
    /// 0323: the mould is the shape), and room for every output, each in its own out slot (`OUTS`, [draft]).
    pub fn wants<'a>(&self, f: &FurnaceDef, r: &'a Recipes) -> Option<&'a Work> {
        self.ready(f, r).find(|w| self.blocks(w).is_none())
    }

    /// The works its slots hold everything for, whether or not what they give has room.
    fn ready<'a>(&self, f: &FurnaceDef, r: &'a Recipes) -> impl Iterator<Item = &'a Work> {
        let held = self.inside();
        let mould = self.slots[MOULD].map(|s| s.item);
        self.runnable(f, r).filter(move |w| {
            held.len() == w.inputs().count() && w.inputs().all(|(item, n)| held.iter().any(|s| feeds(w, *s, item) && s.n >= n)) && w.mould.is_none_or(|m| mould == Some(m))
        })
    }

    /// What lies in an out slot that work `w` needs room in; None: it has room for all it gives.
    fn blocks(&self, w: &Work) -> Option<u16> {
        w.outputs().zip(OUTS).find(|(o, k)| !room(self.slots[*k], *o)).map(|(o, k)| self.slots[k].map_or(o.0, |s| s.item))
    }

    /// What has no room to come out (the factory overview): what lies in the way of a work it holds everything for, else a full slot of
    /// something it makes. Asked of one that `wants` nothing.
    pub fn full(&self, f: &FurnaceDef, r: &Recipes) -> Option<u16> {
        let made = |w: &Work| w.outputs().zip(OUTS).any(|(o, k)| self.slots[k].is_some_and(|s| s.item == o.0));
        self.ready(f, r).find_map(|w| self.blocks(w)).or_else(|| self.runnable(f, r).filter(|w| made(w)).find_map(|w| self.blocks(w)))
    }

    /// What its next fuel would leave, when that has no room (a reactor full of spent rods): it does not light.
    pub fn choked_by(&self, f: &FurnaceDef, r: &Recipes) -> Option<u16> {
        let l = self.slots[FUEL].and_then(|s| f.fuel(r, s.item)?.leaves)?;
        (!self.burning() && !room(self.slots[OUT], (l, 1))).then_some(l)
    }

    /// How hot its fire can get it, C: the fuel burning now, else the next, blown by `blast` of its bellows' full rate.
    pub fn reaches(&self, f: &FurnaceDef, r: &Recipes, blast: f32) -> f32 {
        let fire = if self.burning() { self.flame } else { self.slots[FUEL].and_then(|s| f.fuel(r, s.item)).map_or(0.0, |x| x.heat) };
        (fire + f.blast.map_or(0.0, |b| b.1 * blast.clamp(0.0, 1.0))).min(self.top(f))
    }

    /// The heat it settles at by wire or sun at share `drive`, C.
    pub fn settles(&self, f: &FurnaceDef, drive: f32) -> f32 {
        AIR_C + (self.top(f) - AIR_C) * drive.clamp(0.0, 1.0)
    }

    /// What it waits for, where that is one thing: an assembler's recipe, what a work it holds a part of lacks, or its only work's input.
    pub fn short_of(&self, f: &FurnaceDef, r: &Recipes) -> Option<u16> {
        let begun = INS.iter().any(|&k| self.slots[k].is_some());
        (f.assembles || begun || self.runnable(f, r).nth(1).is_none()).then(|| self.lacks(f, r).first().map(|l| l.0)).flatten()
    }

    /// What an assembler still needs for one make of its recipe: each input it holds too few of, and how many a make takes. (Of a
    /// recipe that takes one of several items, the first it could still make with what it holds.)
    pub fn lacks(&self, f: &FurnaceDef, r: &Recipes) -> Vec<(u16, u16)> {
        let held = self.inside();
        let w = self.runnable(f, r).find(|w| held.iter().all(|&h| w.inputs().any(|p| feeds(w, h, p.0)))).or(self.runnable(f, r).next());
        w.map_or(Vec::new(), |w| w.inputs().filter(|p| !held.iter().any(|&h| feeds(w, h, p.0) && h.n >= p.1)).collect())
    }

    /// What it needs beside what it holds for one more of the work named in its `choice`, what lies in it being that work's: a machine that
    /// fetches for itself (a huge ship's) asks it. One list for each way to make it; none while it can work, or holds something else.
    pub fn again(&self, f: &FurnaceDef, r: &Recipes) -> Vec<Vec<(u16, u16)>> {
        let Some(name) = self.choice.as_ref().filter(|_| self.wants(f, r).is_none()) else { return Vec::new() };
        let held = self.inside();
        let of = |w: &&Work| (f.assembles || w.name == *name) && self.blocks(w).is_none() && held.iter().all(|&h| w.inputs().any(|p| feeds(w, h, p.0)));
        let short = |w: &Work| w.inputs().map(|(i, n)| (i, n.saturating_sub(held.iter().find(|&&h| feeds(w, h, i)).map_or(0, |h| h.n)))).filter(|p| p.1 > 0).collect::<Vec<_>>();
        self.runnable(f, r).filter(of).map(short).filter(|l| !l.is_empty()).collect()
    }

    /// Puts `s` in its input slots, on its like or in an empty one; false, and nothing done, when it has no room.
    pub fn load(&mut self, s: Stack) -> bool {
        let like = |o: &Slot| o.is_some_and(|o| o.item == s.item && o.payload == s.payload && o.n + s.n <= ITEMS.stack(s.item));
        let Some(k) = INS.into_iter().find(|&k| like(&self.slots[k])).or_else(|| INS.into_iter().find(|&k| self.slots[k].is_none())) else { return false };
        self.slots[k] = Some(Stack { n: s.n + self.slots[k].map_or(0, |o| o.n), ..s });
        true
    }

    /// What keeps it from working while `wants` finds no work whole: for its window, so a player knows what to do next.
    pub fn stuck(&self, f: &FurnaceDef, r: &Recipes) -> Stuck {
        let held = self.inside();
        if held.is_empty() {
            return Stuck::Empty;
        }
        if (1..held.len()).any(|i| held[..i].iter().any(|h| h.item == held[i].item)) {
            return Stuck::Twice;
        }
        if let Some(s) = self.misplaced(f, r, &held) {
            return s;
        }
        // (a container a work gave back empty where it stood, a bucket not full, or meat in a fire a crucible went into)
        if let Some(s) = held.iter().find(|&&h| !self.runnable(f, r).any(|w| w.inputs().any(|p| feeds(w, h, p.0)))) {
            let part = self.runnable(f, r).any(|w| w.inputs().any(|p| p.0 == s.item));
            return if part { Stuck::Part(s.item) } else { Stuck::Alien(s.item) };
        }
        let fit: Vec<&Work> = self.runnable(f, r).filter(|w| held.iter().all(|&h| w.inputs().any(|p| feeds(w, h, p.0)))).collect();
        let short = |w: &Work| -> Vec<(u16, u16)> {
            w.inputs().map(|(i, n)| (i, n.saturating_sub(held.iter().find(|h| feeds(w, **h, i)).map_or(0, |h| h.n)))).filter(|p| p.1 > 0).collect()
        };
        let mould = self.slots.get(MOULD).copied().flatten().map(|s| s.item);
        if mould.is_none() && fit.iter().any(|w| w.mould.is_some()) {
            return Stuck::Mould;
        }
        // (the work the fewest things are missing of, the first of those)
        match fit.into_iter().filter(|w| w.mould.is_none_or(|m| mould == Some(m))).map(short).min_by_key(Vec::len) {
            None => Stuck::Apart,
            Some(s) if s.is_empty() => Stuck::Full,
            Some(s) => Stuck::Short(s),
        }
    }

    /// What a fire that a hand feeds holds for another fire or another slot: fuel among its inputs, or all of a work's inputs where the work needs a
    /// crucible or more heat than this one has. (Iron alone in a bloomery is a try at steel, not a magnet short of its oxide.) None where a work
    /// it can run takes just these.
    fn misplaced(&self, f: &FurnaceDef, r: &Recipes, held: &[Stack]) -> Option<Stuck> {
        if f.driven || f.powered || f.suns > 0.0 || r.machine(f.block) {
            return None;
        }
        let whole = |w: &Work| w.inputs().count() == held.len() && held.iter().all(|&h| w.inputs().any(|p| feeds(w, h, p.0)));
        if self.runnable(f, r).any(whole) {
            return None;
        }
        let fires = || r.furnaces.iter().filter(|d| !d.driven && !d.powered && d.suns <= 0.0 && !r.machine(d.block));
        // the coolest work of a fire that `fits`, and what this fire lacks for it
        let elsewhere = |fits: &dyn Fn(&Work) -> bool| {
            let mut works: Vec<&Work> = r.works_of(None).filter(|w| fits(w)).collect();
            works.sort_by(|a, b| a.heat.total_cmp(&b.heat));
            works.into_iter().find_map(|w| {
                if w.crucible {
                    return (!self.crucible(f) && fires().any(|d| d.crucible.is_some_and(|c| c.1 >= w.heat))).then_some(Stuck::Crucible);
                }
                // (its bellows' heat is in its top)
                let hot = fires().filter(|d| d.top >= w.heat && d.top > f.top).min_by(|a, b| a.top.total_cmp(&b.top))?;
                (w.heat > f.top).then_some(Stuck::Hotter(hot.block))
            })
        };
        // two things that go together come before one of them as fuel (merrillite and charcoal)
        if let Some(s) = (held.len() > 1).then(|| elsewhere(&whole)).flatten() {
            return Some(s);
        }
        // a fuel that no work here takes along with the rest (charcoal beside iron, though merrillite takes charcoal)
        let along = |h: &Stack| self.runnable(f, r).any(|w| w.inputs().any(|p| p.0 == h.item) && held.iter().any(|o| o.item != h.item && w.inputs().any(|p| p.0 == o.item)));
        if let Some(h) = held.iter().find(|h| f.fuel(r, h.item).is_some() && !along(h)) {
            return Some(Stuck::Fuel(h.item));
        }
        elsewhere(&whole).or_else(|| {
            // a part of a work no work here has a use for: sand in a campfire
            let alien = held.iter().any(|h| !self.runnable(f, r).any(|w| w.inputs().any(|p| p.0 == h.item)));
            alien.then(|| elsewhere(&|w| held.iter().all(|&h| w.inputs().any(|p| feeds(w, h, p.0))))).flatten()
        })
    }

    /// What a belt may still bring an assembler: of each part of its recipe up to `AHEAD` makes' worth, less what it holds and what is on its
    /// way (`coming`), so no part fills the line while another is wanted. Of a recipe that takes one of several items, the one most of which
    /// is there or in `stock`. A machine of its own works ([draft]) is brought the inputs of the one it is nearest to in the same way; None, no bound, where
    /// that takes one input, or a bucket (any that holds the fluid does), or where nothing of a work's is there.
    pub fn wants_brought(&self, f: &FurnaceDef, r: &Recipes, coming: &[Stack], stock: &[Stack]) -> Option<Vec<(u16, u16)>> {
        let part = |s: &Stack| self.runnable(f, r).any(|w| w.inputs().any(|p| feeds(w, *s, p.0)));
        let has: Vec<Stack> = INS.iter().filter_map(|&k| self.slots.get(k).copied().flatten()).chain(coming.iter().copied()).filter(part).collect();
        let of = |v: &[Stack], i: u16| v.iter().filter(|s| s.item == i && s.payload == 0).map(|s| s.n as u32).sum::<u32>();
        let fit = self.runnable(f, r).filter(|w| has.iter().all(|&h| w.inputs().any(|p| feeds(w, h, p.0))));
        // (a machine's works share few items: one with none of its inputs here is not what this belt is for)
        let fit = fit.filter(|w| f.assembles || w.inputs().any(|p| of(&has, p.0) + of(stock, p.0) > 0));
        // (the first of the best)
        let best = fit.min_by_key(|w| w.inputs().filter(|p| of(&has, p.0) + of(stock, p.0) < p.1 as u32).count());
        if !f.assembles && best.is_none_or(|w| w.with.is_none() || of_a_bucket(w)) {
            return None;
        }
        Some(best.map_or(Vec::new(), |w| w.inputs().map(|(i, n)| (i, ((n * AHEAD).min(ITEMS.stack(i)) as u32).saturating_sub(of(&has, i)) as u16)).filter(|p| p.1 > 0).collect()))
    }

    /// The input slots that hold a container a work gave back (`Work::leaves`), which a belt may take with what was made ([draft]): one that feeds no work of
    /// this machine, since any other may just have been brought.
    pub fn given_back<'a>(&'a self, f: &'a FurnaceDef, r: &'a Recipes) -> impl Iterator<Item = usize> + 'a {
        // (of a steel bucket of crude the steel bucket)
        let bucket = |s: Stack| ITEMS.get(s.item).is_some_and(|d| d.melts.is_some());
        let left = move |w: &Work, s: Stack| w.leaves.is_some_and(|l| l == s.item || of_a_bucket(w) && bucket(s));
        let back = move |s: Stack| s.payload == 0 && self.runnable(f, r).any(|w| left(w, s)) && !self.runnable(f, r).any(|w| w.inputs().any(|p| feeds(w, s, p.0)));
        INS.into_iter().filter(move |&k| self.slots.get(k).copied().flatten().is_some_and(back))
    }

    /// Takes `n` of `item` from the input slots that hold it, the first one first (`wants` found it there).
    fn take(&mut self, (item, mut n): (u16, u16)) {
        while n > 0 {
            let k = self.holds(item).expect("the work's input is in it");
            let s = self.slots[k].unwrap();
            let some = s.n.min(n);
            self.slots[k] = (s.n > some).then_some(Stack { n: s.n - some, ..s });
            n -= some;
        }
    }

    /// Lights the next fuel item when the fire is out and there is one (the ledger's -1 in `moved`): it burns its energy at the
    /// fire's power (ADR 0414).
    fn light(&mut self, f: &FurnaceDef, r: &Recipes, moved: &mut Vec<(u16, i64)>) {
        if self.burning() {
            return;
        }
        if let Some((s, fuel)) = self.slots[FUEL].and_then(|s| Some((s, f.fuel(r, s.item)?))) {
            // (what it leaves needs room, else it is not lit: [draft], a reactor full of spent rods stops)
            if let Some(l) = fuel.leaves {
                if !room(self.slots[OUT], (l, 1)) {
                    return;
                }
                self.slots[OUT] = Some(Stack::new(l, self.slots[OUT].map_or(0, |o| o.n) + 1));
                moved.push((l, 1));
            }
            self.slots[FUEL] = (s.n > 1).then_some(Stack { n: s.n - 1, ..s });
            (self.burn, self.flame) = ((fuel.energy / f.hrr) as f32, fuel.heat);
            moved.push((s.item, -1));
        }
    }

    /// Its fire burns.
    pub fn burning(&self) -> bool {
        self.burn > 0.0
    }

    /// The share of its watts the generator `f` can give now ([draft]): none cold or out, all from nine tenths of its fire's heat on.
    pub fn gives(&self, f: &FurnaceDef) -> f64 {
        let to = self.flame.min(f.top);
        if !f.generates || !self.burning() || to <= AIR_C { 0.0 } else { (((self.heat - AIR_C) / (to - AIR_C)) as f64 / 0.9).clamp(0.0, 1.0) }
    }

    /// A work is under way: what it wants is in it, and it is hot enough for it.
    pub fn working(&self, f: &FurnaceDef, r: &Recipes) -> bool {
        self.wants(f, r).is_some_and(|w| self.heat >= w.heat)
    }

    /// Its fire burns, or its embers are still warmer than the air: fuel put in catches without a spark
    /// (ADR 0283). Cold, it is out. (A furnace saved burning from before fires needed a light is lit.)
    pub fn lit(&self) -> bool {
        self.burning() || self.heat > AIR_C
    }

    /// Whether a spark lights it: unlit, with fuel, and with work unless it is an open fire (`kindle`).
    pub fn kindles(&self, f: &FurnaceDef, r: &Recipes) -> bool {
        let fuel = self.slots[FUEL].is_some_and(|s| f.fuel(r, s.item).is_some());
        fuel && !(f.driven || f.powered || f.generates || self.lit()) && (bare(f) || self.wants(f, r).is_some())
    }

    /// A spark caught (ADR 0283, the bow drill's light): an unlit furnace with fuel, and with work unless it is an open
    /// fire, lights its next fuel item now (the ledger's -1 in `moved`). False, and nothing used, otherwise.
    pub fn kindle(&mut self, f: &FurnaceDef, r: &Recipes, moved: &mut Vec<(u16, i64)>) -> bool {
        if !self.kindles(f, r) {
            return false;
        }
        self.light(f, r, moved);
        self.burning()
    }

    /// Water over it (an open fire, which water can reach): the fire is out and its embers cold, its fuel kept, so it
    /// needs a spark again.
    pub fn douse(&mut self) {
        (self.burn, self.flame, self.heat) = (0.0, 0.0, AIR_C);
    }

    /// Nothing in it, nothing chosen, cold and no fire: no different from a fresh one.
    pub fn idle(&self) -> bool {
        self.choice.is_none() && self.slots.iter().all(Option::is_none) && !self.burning() && self.heat <= AIR_C
    }

    /// One step of `dt` seconds: a fuel item is lit when the fire is out and there is work (none is burned with
    /// nothing to work, but in an open fire, which burns for its warmth: ADR 0251); the heat rises toward the fire's own heat held to the furnace's top, or falls toward the
    /// air without a fire; the work counts its seconds while the heat is at its own, then takes its input and
    /// gives its output. A driven machine (`FurnaceDef::driven`) has no fire: its work counts `drive` (its shaft's
    /// share of its full rate, 0..1) of each second; a powered one's (`FurnaceDef::powered`) heat heads for that share of its top; a blown furnace's (`FurnaceDef::blast`) fire burns hotter by that share
    /// of its blast; every other furnace ignores `drive`. Returns each item it used
    /// (-) or made (+), for the items' ledger.
    pub fn step(&mut self, f: &FurnaceDef, r: &Recipes, dt: f32, drive: f32) -> Vec<(u16, i64)> {
        let mut moved = Vec::new();
        if f.generates {
            // ([draft]) it lights its own fuel when power is asked of it, burns it at the share asked (a tenth, ticking over) and is hot
            // whatever it is asked: its heat says how much it can give (`gives`)
            let ask = drive.clamp(0.0, 1.0);
            if ask > 0.0 {
                self.light(f, r, &mut moved);
            }
            if self.burning() {
                let to = self.flame.min(f.top);
                self.heat = if self.heat < to { (self.heat + f.rise * dt).min(to) } else { (self.heat - f.fall * dt).max(to) };
                self.burn = (self.burn - dt * ask.max(0.1)).max(0.0);
                if ask > 0.0 {
                    self.light(f, r, &mut moved);
                }
            } else {
                self.heat = (self.heat - f.fall * dt).max(AIR_C);
            }
            return moved;
        }
        let want = self.wants(f, r);
        // a cold fire waits for a spark (`kindle`, ADR 0283); a driven machine has none
        let blown = f.blast.map_or(0.0, |b| b.1 * drive.clamp(0.0, 1.0));
        // a blown furnace whose bellows stand lights no fuel that would burn too cold for its work: the review, a chest of
        // charcoal burned for nothing when the boiler ran dry
        let next = self.slots[FUEL].and_then(|s| f.fuel(r, s.item)).map_or(0.0, |x| x.heat);
        let reaches = f.blast.is_none() || want.is_some_and(|w| next + blown >= w.heat);
        let lights = !f.driven && !f.powered && (want.is_some() || bare(f)) && self.lit() && reaches;
        if lights {
            self.light(f, r, &mut moved);
        }
        // a work the burning fuel is too cold for, and one hot enough laid by: that takes the fire over, what is left of the first lost with its
        // embers (a log lit under iron held the charcoal back its whole eight minutes)
        if lights && self.burning() && want.is_some_and(|w| self.flame + blown < w.heat && next + blown >= w.heat) {
            let left = std::mem::replace(&mut self.burn, 0.0);
            self.light(f, r, &mut moved);
            if !self.burning() {
                self.burn = left;
            }
        }
        if f.powered {
            // (no fire: its power's share of the way from the air's heat to its top)
            let to = self.settles(f, drive);
            self.heat = if self.heat < to { (self.heat + f.rise * dt).min(to) } else { (self.heat - f.fall * dt).max(to) };
        } else if self.burning() {
            let to = (self.flame + blown).min(self.top(f));
            self.heat = if self.heat < to { (self.heat + f.rise * dt).min(to) } else { (self.heat - f.fall * dt).max(to) };
            self.burn = (self.burn - dt).max(0.0);
            // the next fuel item catches as this one burns out, so the fire is never out a step between them
            if lights {
                self.light(f, r, &mut moved);
            }
        } else {
            self.heat = (self.heat - f.fall * dt).max(AIR_C);
        }
        let Some(w) = want else {
            (self.work, self.doing) = (0.0, None);
            return moved;
        };
        if self.doing.as_deref() != Some(w.name.as_str()) {
            (self.work, self.doing) = (0.0, Some(w.name.clone()));
        }
        if self.heat >= w.heat {
            self.work += if f.driven { dt * drive.clamp(0.0, 1.0) * f.speed } else { dt };
            // a work that only empties a full bucket (a boiler's) takes its fluid as it goes, a block's worth in the
            // work's seconds, so what is taken out early is as empty as it was boiled
            // (one `/give` or creative made holds no counted units: it boils for the work's seconds as any work)
            let k = self.holds(w.input.0).expect("the work's input is in it");
            let done = if empties(w) && self.slots[k].is_some_and(|s| s.payload > 0) {
                let unit = w.secs / crate::liquid::U as f32;
                let due = (self.work / unit).floor();
                self.work -= due * unit;
                let s = self.slots[k].as_mut().unwrap();
                s.payload = s.payload.saturating_sub(due as u64);
                s.payload == 0
            } else {
                // (a whole number of ticks makes the seconds; the sum of f32 steps lands a hair either side)
                self.work >= w.secs - 1e-3
            };
            if done {
                for i in w.inputs() {
                    let at = self.holds(i.0).expect("the work's input is in it");
                    if let Some(s) = self.slots[at].filter(|s| s.item != i.0) {
                        // (another bucket kind holding the row's fluid: emptied where it stands, the bucket kept)
                        self.slots[at] = Some(Stack { payload: 0, ..s });
                    } else {
                        self.take(i);
                        moved.push((i.0, -(i.1 as i64)));
                    }
                }
                // (a container given back, emptied, where it stood)
                if let Some(l) = w.leaves.filter(|_| self.slots[k].is_none()) {
                    self.slots[k] = Some(Stack::new(l, 1));
                    moved.push((l, 1));
                }
                for ((item, n), o) in w.outputs().zip(OUTS) {
                    self.slots[o] = Some(Stack::new(item, self.slots[o].map_or(0, |s| s.n) + n));
                    moved.push((item, n as i64));
                }
                self.work = 0.0;
            }
        }
        moved
    }
}

/// Whether a move leaves the slots `new` (were `old`) as a furnace keeps them: `SLOTS` of them (any input slot any item); the fuel slot a fuel or
/// nothing (nothing in a driven machine), the mould slot a mould or nothing, the crucible slot one of the crucible `f` takes
/// (`FurnaceDef::crucible`; none takes nothing there) or nothing; nothing put into what comes out (only taken from it).
/// What is put in an input slot a work of `f` can run with the new slots takes, and a mould put in casts there
/// (ADR 0325: no tin in a campfire without a crucible, no dirt in a bloomery); what already lay there stays. `choice`: its
/// `Furnace::choice`, for what an assembler takes.
pub fn fits(new: &[Slot], old: &[Slot], r: &Recipes, f: &FurnaceDef, choice: &Option<String>) -> bool {
    if new.len() != SLOTS || old.len() != SLOTS {
        return false;
    }
    let now = Furnace { slots: new.to_vec(), choice: choice.clone(), ..Furnace::default() };
    // (more of an item, or another item, than lay there: put in)
    let put = |k: usize| new[k].filter(|s| old[k].is_none_or(|o| o.item != s.item || o.n < s.n));
    new[FUEL].is_none_or(|s| f.fuel(r, s.item).is_some())
        && new[MOULD].is_none_or(|s| r.mould(s.item))
        && new[CRUCIBLE].is_none_or(|s| Some(s.item) == f.crucible.map(|c| c.0) && s.n == 1)
        && INS.iter().all(|&k| put(k).is_none_or(|s| now.takes(f, r, s)))
        && put(MOULD).is_none_or(|s| now.casts(f, r, s.item))
        && OUTS.iter().all(|&k| new[k].is_none_or(|s| old[k].is_some_and(|o| o.item == s.item && s.n <= o.n)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::RECIPES;

    fn id(n: &str) -> u16 {
        ITEMS.named(n).unwrap_or_else(|| panic!("no item {n}"))
    }

    /// One work's input laid in two slots is one input (bugs/2026-12-23_13-57-42: two copper ingots, a slot each, beside a
    /// saw blade's mould): it works, and takes from both.
    #[test]
    fn the_same_thing_in_two_slots_is_one_input() {
        let fire = RECIPES.furnace(crate::blocks::BLOCKS.id("campfire")).unwrap();
        let mut f = Furnace::default();
        let mould = id("saw blade mould");
        for (k, i) in [(CRUCIBLE, id("crucible")), (MOULD, mould), (IN, id("copper ingot"))] {
            f.slots[k] = Some(Stack::new(i, 1));
        }
        let n = f.runnable(fire, &RECIPES).find(|w| w.mould == Some(mould) && w.input.0 == id("copper ingot")).expect("a saw blade is cast").input.1;
        assert!(n > 1, "a blade takes more than one ingot");
        assert!(f.wants(fire, &RECIPES).is_none(), "one is too few");
        f.slots[IN2] = Some(Stack::new(id("copper ingot"), n));
        assert!(f.wants(fire, &RECIPES).is_some(), "{:?}", f.stuck(fire, &RECIPES));
        f.take((id("copper ingot"), n));
        assert_eq!((f.slots[IN], f.slots[IN2].map(|s| s.n)), (None, Some(1)), "taken from the first, then the second");
    }

    /// The window's words for a machine that stands still: a full Out slot and too few of an input both read "Nothing to work" in a
    /// furnace, and both "Out is full" in a machine.
    #[test]
    fn a_furnace_says_what_keeps_it_from_working() {
        let def = |n: &str| RECIPES.furnace(crate::blocks::BLOCKS.id(n)).unwrap_or_else(|| panic!("no furnace {n}"));
        let with = |v: &[(usize, &str, u16)]| {
            let mut f = Furnace::default();
            for &(k, n, c) in v {
                f.slots[k] = Some(Stack::new(id(n), c));
            }
            f
        };
        let (fire, bloomery) = (def("campfire"), def("bloomery"));
        let is = |f: &Furnace, d: &FurnaceDef| {
            assert!(f.wants(d, &RECIPES).is_none(), "{f:?} works");
            f.stuck(d, &RECIPES)
        };
        assert_eq!(is(&with(&[]), bloomery), Stuck::Empty);
        assert_eq!(is(&with(&[(IN, "iron pebble", 3)]), bloomery), Stuck::Short(vec![(id("iron pebble"), 1)]));
        let full = ITEMS.stack(id("iron ingot"));
        assert_eq!(is(&with(&[(IN, "bog iron", 1), (OUT, "iron ingot", full)]), bloomery), Stuck::Full);
        // (the same thing in two slots counts together: here the bloomery's only trouble is what it is short of)
        assert_eq!(is(&with(&[(IN, "iron pebble", 2), (IN2, "iron pebble", 1)]), bloomery), Stuck::Short(vec![(id("iron pebble"), 1)]));
        assert_eq!(is(&with(&[(CRUCIBLE, "crucible", 1), (IN, "copper ingot", 5)]), fire), Stuck::Mould);
        assert_eq!(is(&with(&[(CRUCIBLE, "crucible", 1), (IN, "copper gravel", 1), (IN2, "tin gravel", 1)]), fire), Stuck::Apart);
        // (the crucible went in over the meat; a bucket the reactor gave back)
        assert_eq!(is(&with(&[(CRUCIBLE, "crucible", 1), (IN, "raw meat", 1)]), fire), Stuck::Alien(id("raw meat")));
        // the right thing in the wrong fire or slot: what to do, not a rare thing that would go with it hours later
        let hotter = |n: &str| Stuck::Hotter(crate::blocks::BLOCKS.id(n));
        assert_eq!(is(&with(&[(IN, "iron ingot", 5)]), bloomery), hotter("blast furnace"));
        assert_eq!(is(&with(&[(IN, "bog iron", 5)]), fire), hotter("bloomery"));
        assert_eq!(is(&with(&[(IN, "malachite rubble", 5)]), fire), Stuck::Crucible);
        assert_eq!(is(&with(&[(IN, "copper ingot", 3), (IN2, "tin ingot", 1)]), bloomery), Stuck::Crucible);
        assert_eq!(is(&with(&[(IN, "iron ingot", 5), (IN2, "coke", 5)]), def("blast furnace")), Stuck::Fuel(id("coke")));
        assert_eq!(is(&with(&[(IN, "coal lump", 5)]), fire), Stuck::Fuel(id("coal lump")));
        // (charcoal is an input of one work too, and is told as fuel all the same; with that work's other half it is no fuel)
        assert_eq!(is(&with(&[(IN, "iron pebble", 5), (IN2, "charcoal", 5)]), bloomery), Stuck::Fuel(id("charcoal")));
        assert_eq!(is(&with(&[(IN, "charcoal", 5)]), bloomery), Stuck::Fuel(id("charcoal")));
        assert_eq!(is(&with(&[(IN, "iron ingot", 5), (IN2, "coal lump", 5)]), def("blast furnace")), Stuck::Fuel(id("coal lump")));
        assert_eq!(is(&with(&[(IN, "merrillite rubble", 5), (IN2, "charcoal", 5)]), fire), hotter("bloomery"));
        // (half of a work is told the fire too)
        assert_eq!(is(&with(&[(IN, "sand", 4)]), fire), hotter("bloomery"));
        assert_eq!(is(&with(&[(IN, "tin ingot", 1)]), fire), Stuck::Crucible);
        // a magnet begun, and glass short of its lime, are short as before
        assert_eq!(is(&with(&[(IN, "rare earth oxide", 1), (IN2, "iron ingot", 1)]), bloomery), Stuck::Short(vec![(id("iron ingot"), 1)]));
        assert!(matches!(is(&with(&[(IN, "sand", 4)]), bloomery), Stuck::Short(_)));
        assert_eq!(is(&with(&[(IN, "bucket", 1)]), def("chemical reactor")), Stuck::Alien(id("bucket")));
        let mut half = with(&[(IN, "water bucket", 1)]);
        half.slots[IN].as_mut().unwrap().payload = 1;
        assert_eq!(is(&half, def("chemical reactor")), Stuck::Part(id("water bucket")));
        // (a machine on a shaft the same way)
        let drawer = def("wire drawer");
        assert_eq!(is(&with(&[(IN, "copper plate", 1), (OUT, "stick", 1)]), drawer), Stuck::Full);
    }

    /// A thing a fire lets in no slot is told why, or the click just does nothing (malachite with no crucible in the fire).
    #[test]
    fn a_furnace_says_why_it_refuses_a_thing() {
        let def = |n: &str| RECIPES.furnace(crate::blocks::BLOCKS.id(n)).unwrap_or_else(|| panic!("no furnace {n}"));
        let of = |f: &Furnace, d: &str, i: &str| f.refuses(def(d), &RECIPES, Stack::new(id(i), 1));
        let empty = Furnace::default();
        assert_eq!(of(&empty, "campfire", "malachite rubble"), Some(Stuck::Crucible));
        assert_eq!(of(&empty, "campfire", "bog iron"), Some(Stuck::Hotter(crate::blocks::BLOCKS.id("bloomery"))));
        assert_eq!(of(&empty, "blast furnace", "coke"), Some(Stuck::Fuel(id("coke"))));
        // (what lies in it already is not what is asked about, and what goes in is refused by nothing)
        let mut meat = Furnace::default();
        meat.slots[IN] = Some(Stack::new(id("raw meat"), 1));
        assert_eq!(of(&meat, "campfire", "malachite rubble"), Some(Stuck::Crucible));
        assert_eq!(of(&meat, "campfire", "raw meat"), None);
        let mut pot = Furnace::default();
        pot.slots[CRUCIBLE] = Some(Stack::new(id("crucible"), 1));
        assert_eq!(of(&pot, "campfire", "malachite rubble"), None);
        assert_eq!(of(&empty, "trip hammer", "stick"), Some(Stuck::Alien(id("stick"))));
        // the server's own rule (`fits`), for every fire and machine and every thing: refused with a reason, or let in
        for d in RECIPES.furnaces.iter().filter(|d| !d.assembles) {
            for f in [&empty, &pot] {
                for i in ITEMS.all() {
                    let s = Stack::new(i, 1);
                    let mut new = f.slots.clone();
                    new[IN] = Some(s);
                    if f.slots[CRUCIBLE].is_none() || d.crucible.is_some() {
                        assert_eq!(f.refuses(d, &RECIPES, s).is_none(), fits(&new, &f.slots, &RECIPES, d, &None), "{} in {}", ITEMS.name(i), d.block);
                    }
                }
            }
        }
    }

    /// ADR 0414: a fuel is an energy, and a fire burns it at its own power: a twig lasts its joules over the fire's watts, so
    /// four times as long in the campfire's small fire as in the bloomery's, and no charcoal gives more heat than the log it
    /// was charred from.
    #[test]
    fn a_fuel_lasts_its_energy_over_the_fires_power() {
        let fire = |n: &str| RECIPES.furnace(crate::blocks::BLOCKS.id(n)).unwrap_or_else(|| panic!("no furnace {n}"));
        let (twig, log, coal) = (RECIPES.fuel(id("twig")).unwrap(), RECIPES.fuel(id("oak log")).unwrap(), RECIPES.fuel(id("charcoal")).unwrap());
        assert!(coal.energy <= log.energy, "charcoal's {} J of a log's {} J", coal.energy, log.energy);
        // (a closed fire lights only for a work of its own)
        let burns = |def: &FurnaceDef, work: &str| {
            let mut f = holding(&[(FUEL, "twig", 1), (IN, work, 1)]);
            assert!(f.kindle(def, &RECIPES, &mut Vec::new()));
            let lit = f.burn;
            let steps = (0..).take_while(|_| {
                f.step(def, &RECIPES, 0.05, 0.0);
                f.burning()
            });
            (lit, steps.count() as f32 * 0.05)
        };
        // (a steel boiler has no work: it burns for its inlets' water, ADR 0430; a bucket in it is only an item)
        for (n, work) in [("campfire", "raw fish"), ("bloomery", "bog iron"), ("steel boiler", "water bucket")] {
            let def = fire(n);
            let (lit, burned) = burns(def, work);
            let secs = (twig.energy / def.hrr) as f32;
            assert!((lit - secs).abs() < 1e-3 && (burned - secs).abs() <= 0.25, "{n}: a twig lit for {lit} s, burned {burned} s, of {secs} s");
        }
        assert!((burns(fire("campfire"), "raw fish").0 / burns(fire("bloomery"), "bog iron").0 - 75.0 / 40.0).abs() < 1e-3);
    }

    /// Bellows at about a third of their rate (a line with two crushers on it too) still make steel; with them standing no
    /// coke is lit for it, and while it is warm it goes on by itself when they turn again.
    #[test]
    fn a_blast_furnace_lights_no_fuel_its_bellows_cannot_make_hot_enough() {
        let def = RECIPES.furnace(id("blast furnace")).unwrap();
        let mut f = Furnace { heat: 1000.0, ..Default::default() };
        f.slots[IN] = Some(Stack::new(id("iron ingot"), 2));
        f.slots[FUEL] = Some(Stack::new(id("coke"), 32));
        let run = |f: &mut Furnace, secs: u32, drive: f32| (0..secs * 20).for_each(|_| drop(f.step(def, &RECIPES, 0.05, drive)));
        run(&mut f, 20, 0.0);
        assert!(f.slots[FUEL].unwrap().n == 32 && f.lit(), "{f:?}");
        run(&mut f, 120, 0.36);
        assert!(f.slots[OUT].is_some_and(|s| s.item == id("steel ingot") && s.n == 2), "{f:?}");
    }

    /// A machine (the electrolyser) runs only the works that name it, however hot: it is no better bloomery; and
    /// its works run nowhere else.
    #[test]
    fn a_machine_runs_only_its_own_works() {
        let e = RECIPES.furnace(crate::blocks::BLOCKS.id("electrolyser")).expect("the electrolyser is a furnace");
        assert!(e.powered && !bloomery().powered, "the electrolyser is heated by wire and needs no oxygen (ADR 0488)");
        let c = Furnace::default();
        assert!(c.takes(e, &RECIPES, Stack::new(id("water tank"), 1)), "water is split in it");
        let fire_works: Vec<&str> = RECIPES.works.iter().filter(|w| w.machine.is_none() && w.heat <= e.top && !w.crucible).map(|w| w.name.as_str()).collect();
        assert!(!fire_works.is_empty());
        assert!(c.runnable(e, &RECIPES).all(|w| w.machine == Some(e.block)), "a fire's work in the electrolyser among {fire_works:?}");
        assert!(c.runnable(bloomery(), &RECIPES).all(|w| w.machine.is_none()));
    }

    /// ADR 0251, ADR 0283: the cooking fire is an open furnace: fuel in it waits unlit until a spark lights it, then a
    /// twig burns with nothing to work (for its warmth), and raw meat in it cooks into cooked meat at its 600 C top,
    /// the ledger's moves exact.
    #[test]
    fn a_campfire_lit_burns_on_its_own_and_cooks_meat() {
        let f = RECIPES.furnace(crate::blocks::BLOCKS.id("campfire")).expect("the campfire is a furnace");
        assert!(f.open && f.top == 600.0 && !bloomery().open);
        let mut c = Furnace::default();
        c.slots[FUEL] = Some(Stack::new(id("oak log"), 2));
        assert!(c.step(f, &RECIPES, 0.05, 1.0).is_empty() && !c.burning(), "unlit: nothing burns");
        let mut moved = Vec::new();
        assert!(c.kindle(f, &RECIPES, &mut moved) && c.burning() && moved == [(id("oak log"), -1)], "lit: {moved:?}");
        assert!(!c.kindle(f, &RECIPES, &mut moved), "a lit fire is not lit again");
        c.slots[IN] = Some(Stack::new(id("raw meat"), 1));
        let mut all = Vec::new();
        for _ in 0..(40.0 / 0.05) as u32 {
            all.extend(c.step(f, &RECIPES, 0.05, 1.0));
        }
        assert_eq!(c.slots[OUT], Some(Stack::new(id("cooked meat"), 1)), "cooked");
        assert!(all.contains(&(id("raw meat"), -1)) && all.contains(&(id("cooked meat"), 1)), "{all:?}");
        assert!(ITEMS.get(id("cooked meat")).unwrap().feeds >= 2 * ITEMS.get(id("raw meat")).unwrap().feeds);
        // two logs burn back to back: the second is lit the step the first burns out, so the fire never goes out
        // between them (the review: each gap told every client the fire went out and came back)
        let mut two = Furnace::default();
        two.slots[FUEL] = Some(Stack::new(id("oak log"), 2));
        two.kindle(f, &RECIPES, &mut Vec::new());
        let steps = (60.0 / 0.05) as u32; // (60 s of the two logs' 80)
        let lit = (0..steps).filter(|_| { two.step(f, &RECIPES, 0.05, 1.0); two.burning() }).count() as u32;
        assert_eq!(lit, steps, "out a step between two logs");
        let mut idle = Furnace::default();
        idle.slots[FUEL] = Some(Stack::new(id("oak log"), 1));
        assert!(!idle.kindle(bloomery(), &RECIPES, &mut Vec::new()) && idle.slots[FUEL].is_some(), "a closed furnace with nothing to work does not catch");
        idle.step(bloomery(), &RECIPES, 0.05, 1.0);
        assert!(!idle.burning(), "a closed furnace still burns nothing with nothing to work");
        let mut empty = Furnace::default();
        assert!(!empty.kindle(f, &RECIPES, &mut Vec::new()), "no fuel: no fire");
    }

    /// ADR 0283: a fire out of fuel stays lit while its embers are warmer than the air (fuel put in then catches);
    /// once cold it is out, and fuel put in waits for a spark again.
    #[test]
    fn a_fire_goes_out_when_its_fuel_ends_and_it_cools() {
        let f = RECIPES.furnace(crate::blocks::BLOCKS.id("campfire")).unwrap();
        let mut c = holding(&[(FUEL, "twig", 1)]);
        assert!(c.kindle(f, &RECIPES, &mut Vec::new()));
        let twig = (RECIPES.fuel(id("twig")).unwrap().energy / f.hrr) as f32;
        for _ in 0..((twig + 2.0) / 0.05) as u32 {
            c.step(f, &RECIPES, 0.05, 1.0);
        }
        assert!(!c.burning() && c.lit() && c.heat > AIR_C, "embers: {c:?}");
        c.slots[FUEL] = Some(Stack::new(id("twig"), 1));
        c.step(f, &RECIPES, 0.05, 1.0);
        assert!(c.burning(), "fuel on warm embers catches");
        for _ in 0..((twig + 60.0) / 0.05) as u32 {
            c.step(f, &RECIPES, 0.05, 1.0);
        }
        assert!(!c.lit() && c.heat == AIR_C && c.idle(), "out and cold: {c:?}");
        c.slots[FUEL] = Some(Stack::new(id("twig"), 1));
        for _ in 0..100 {
            c.step(f, &RECIPES, 0.05, 1.0);
        }
        assert!(!c.burning() && c.slots[FUEL].is_some(), "cold: it waits for a spark");
    }

    /// Logs lit under iron never get hot enough; charcoal put in takes the fire over at once, not when the log has burnt its eight minutes. The
    /// same fuel, or one no better, waits its turn.
    #[test]
    fn a_hotter_fuel_takes_over_a_fire_too_cold_for_its_work() {
        let f = RECIPES.furnace(crate::blocks::BLOCKS.id("bloomery")).unwrap();
        let lit = |fuel| Furnace { heat: 900.0, burn: 400.0, flame: 1150.0, ..holding(&[(IN, "hematite rubble", 1), (FUEL, fuel, 3)]) };
        let (mut hot, mut cold) = (lit("charcoal"), lit("coal lump"));
        let mut led = Ledger::new();
        for _ in 0..(60.0 / 0.05) as u32 {
            for (k, d) in hot.step(f, &RECIPES, 0.05, 1.0) {
                *led.entry(k).or_default() += d;
            }
            assert!(cold.step(f, &RECIPES, 0.05, 1.0).is_empty(), "coal does no better: {cold:?}");
        }
        assert_eq!(led, [(id("charcoal"), -1), (id("hematite rubble"), -1), (id("iron ingot"), 1)].into_iter().collect::<Ledger>(), "{hot:?}");
    }

    /// ADR 0283: a furnace saved burning (from before fires needed a light) carries on lit: its next fuel catches.
    #[test]
    fn a_furnace_saved_burning_stays_lit() {
        let f = RECIPES.furnace(crate::blocks::BLOCKS.id("campfire")).unwrap();
        let mut c = Furnace { heat: 500.0, burn: 0.1, flame: 1150.0, ..holding(&[(FUEL, "oak log", 1)]) };
        for _ in 0..10 {
            c.step(f, &RECIPES, 0.05, 1.0);
        }
        assert!(c.burning() && c.slots[FUEL].is_none(), "{c:?}");
    }

    /// ADR 0284: a log of any kind worked in a lit fire turns into a charcoal at 400 C, the ledger exact; charcoal
    /// is a fuel hotter than coal, past a bloomery's 1400 C (a log's fire is not).
    #[test]
    fn a_log_in_a_fire_turns_to_charcoal_and_charcoal_burns_past_a_bloomerys_heat() {
        let coal = id("charcoal");
        for log in ["log", "birch log", "oak log", "pine log", "willow log", "palm log", "rubber log"] {
            let w = RECIPES.works.iter().find(|w| w.input.0 == id(log) && w.mould.is_none()).unwrap_or_else(|| panic!("no charcoal from {log}"));
            assert_eq!((w.input.1, w.with, w.out, w.heat), (1, None, (coal, 1), 400.0), "{log}");
        }
        let f = RECIPES.furnace(crate::blocks::BLOCKS.id("campfire")).unwrap();
        let mut c = holding(&[(IN, "oak log", 1), (FUEL, "twig", 4)]);
        let mut led = Ledger::new();
        let mut sparked = Vec::new();
        assert!(c.kindle(f, &RECIPES, &mut sparked));
        for (k, d) in sparked.into_iter().chain((0..(40.0 / 0.05) as u32).flat_map(|_| c.step(f, &RECIPES, 0.05, 1.0))) {
            *led.entry(k).or_default() += d;
        }
        assert_eq!((c.slots[IN], c.slots[OUT]), (None, Some(Stack::new(coal, 1))), "{c:?}");
        // (one twig's fire outlasts the charring: ADR 0414)
        assert_eq!(led, [(id("twig"), -1), (id("oak log"), -1), (coal, 1)].into_iter().collect::<Ledger>());
        let (char, log, lump) = (RECIPES.fuel(coal).expect("charcoal burns"), RECIPES.fuel(id("oak log")).unwrap(), RECIPES.fuel(id("coal lump")).unwrap());
        assert!(char.heat >= 1400.0 && char.heat > lump.heat && log.heat < 1400.0, "{} {} {}", char.heat, lump.heat, log.heat);
        // not in a crucible (ADR 0324: it works only the metals)
        let mut k = holding(&[(IN, "pine log", 1), (FUEL, "oak log", 1)]);
        run(&mut k, 30.0, &mut Ledger::new());
        assert_eq!(k.slots[OUT], None, "{k:?}");
    }

    #[test]
    fn a_four_slot_furnace_from_an_older_server_is_made_whole() {
        let f = Furnace { slots: vec![None; 4], ..Default::default() }.whole();
        assert!(f.wants(crucible(), &RECIPES).is_none() && f.slots.len() == SLOTS);
    }

    fn reactor() -> &'static FurnaceDef {
        RECIPES.furnace(crate::blocks::BLOCKS.id("chemical reactor")).expect("the chemical reactor is a furnace")
    }

    /// Galena roasted over water (the chemical reactor's acid) for `secs` at full power, from `slots`; what it used and made.
    fn roast(slots: &[(usize, &str, u16)], secs: f32) -> (Furnace, Ledger) {
        let mut f = holding(slots);
        let mut led = Ledger::new();
        for _ in 0..(secs * 20.0) as u32 {
            for (k, d) in f.step(reactor(), &RECIPES, 0.05, 1.0) {
                *led.entry(k).or_default() += d;
            }
        }
        (f, led)
    }

    /// [draft] several outputs: the galena roast gives its acid and its lead at once, each in its own out slot, the
    /// bucket back where the water was; the ledger counts all of it.
    #[test]
    fn a_work_of_two_outputs_gives_both_at_once() {
        let (f, led) = roast(&[(IN, "water bucket", 1), (IN2, "crushed galena", 2)], 80.0);
        assert_eq!((f.slots[OUT], f.slots[OUT2], f.slots[IN], f.slots[IN2]), (Some(Stack::new(id("sulfuric acid"), 2)), Some(Stack::new(id("lead ingot"), 1)), Some(Stack::new(id("bucket"), 1)), None), "{f:?}");
        assert_eq!((led[&id("sulfuric acid")], led[&id("lead ingot")], led[&id("crushed galena")]), (2, 1, -2));
        // and a crusher's two: gold quartz gives its gold and its quartz
        let crusher = RECIPES.furnace(crate::blocks::BLOCKS.id("crusher")).unwrap();
        let mut c = holding(&[(IN, "gold quartz rubble", 3)]);
        (0..20 * 40).for_each(|_| drop(c.step(crusher, &RECIPES, 0.05, 1.0)));
        assert_eq!((c.slots[OUT], c.slots[OUT2]), (Some(Stack::new(id("gold nugget"), 4)), Some(Stack::new(id("quartz"), 4))), "{c:?}");
    }

    /// [draft] A work runs only if every output fits: one out slot holding something else, it waits, taking nothing; emptied, it runs.
    #[test]
    fn a_work_waits_while_one_of_its_outputs_has_no_room() {
        let (mut f, led) = roast(&[(IN, "water bucket", 1), (IN2, "crushed galena", 2), (OUT2, "stick", 1)], 80.0);
        assert!(led.is_empty() && f.slots[OUT].is_none() && f.slots[IN2].is_some(), "{f:?} {led:?}");
        f.slots[OUT2] = None;
        (0..20 * 80).for_each(|_| drop(f.step(reactor(), &RECIPES, 0.05, 1.0)));
        assert_eq!(f.slots[OUT2], Some(Stack::new(id("lead ingot"), 1)), "{f:?}");
    }

    /// A furnace saved with six slots (before the third input and the two more outputs) is made up to today's and works.
    #[test]
    fn a_six_slot_furnace_is_made_whole_and_works() {
        let mut f = Furnace { slots: holding(&[(IN, "water bucket", 1), (IN2, "crushed galena", 2)]).slots[..6].to_vec(), ..Default::default() }.whole();
        assert_eq!(f.slots.len(), SLOTS);
        (0..20 * 80).for_each(|_| drop(f.step(reactor(), &RECIPES, 0.05, 1.0)));
        assert_eq!(f.slots[OUT2], Some(Stack::new(id("lead ingot"), 1)), "{f:?}");
    }

    /// The fire a crucible goes in (ADR 0324): the campfire.
    fn crucible() -> &'static FurnaceDef {
        RECIPES.furnace(crate::blocks::BLOCKS.id("campfire")).expect("the campfire is a furnace")
    }

    /// The heat a fire with a crucible in it is held to.
    fn crucible_top() -> f32 {
        crucible().crucible.expect("the campfire takes a crucible").1
    }

    /// Steps `f` for `secs` at the server's tick in a campfire with a crucible in it (put in when none is),
    /// adding up what it used and made. A spark first, as a player's (`kindle` does nothing to a fire lit).
    fn run(f: &mut Furnace, secs: f32, ledger: &mut std::collections::BTreeMap<u16, i64>) {
        f.slots[CRUCIBLE].get_or_insert(Stack::new(id("crucible"), 1));
        run_in(crucible(), f, secs, ledger);
    }

    /// `run` in the furnace `def`.
    fn run_in(def: &FurnaceDef, f: &mut Furnace, secs: f32, ledger: &mut std::collections::BTreeMap<u16, i64>) {
        let mut sparked = Vec::new();
        f.kindle(def, &RECIPES, &mut sparked);
        for (k, d) in sparked {
            *ledger.entry(k).or_default() += d;
        }
        for _ in 0..(secs * 20.0).round() as u32 {
            for (k, d) in f.step(def, &RECIPES, 0.05, 1.0) {
                *ledger.entry(k).or_default() += d;
            }
        }
    }

    fn bloomery() -> &'static FurnaceDef {
        RECIPES.furnace(crate::blocks::BLOCKS.id("bloomery")).expect("the bloomery is a furnace")
    }

    /// The crusher (ADR 0374): no fire, no fuel slot, no spark; a rubble block becomes two
    /// crushed ore in its work's seconds at full drive, twice that at half, never standing still; and the crushed
    /// ore melts in a crucible as the rubble did, an ingot each.
    #[test]
    fn a_crusher_crushes_at_its_shafts_rate_and_burns_nothing() {
        let def = RECIPES.furnace(crate::blocks::BLOCKS.id("crusher")).expect("the crusher is a furnace");
        assert!(def.driven && RECIPES.machine(def.block));
        let secs = RECIPES.works.iter().find(|w| w.name == "crush chalcopyrite").unwrap().secs;
        let rubble = || Furnace { slots: { let mut s = vec![None; SLOTS]; s[IN] = Some(Stack::new(id("chalcopyrite rubble"), 3)); s }, ..Default::default() };
        let ticks = |drive: f32| {
            let mut f = rubble();
            let mut moved = Vec::new();
            assert!(!f.kindle(def, &RECIPES, &mut moved), "no spark catches in a crusher");
            (1..=4000).find(|_| { moved.extend(f.step(def, &RECIPES, 0.05, drive)); f.slots[OUT].is_some() }).map(|n| (n, f, moved))
        };
        let (full, f, moved) = ticks(1.0).expect("crushed at full drive");
        assert!((full as f32 * 0.05 - secs).abs() < 0.06, "{full} ticks for {secs} s");
        assert_eq!(f.slots[OUT], Some(Stack::new(id("crushed chalcopyrite"), 4)));
        assert!(f.slots[IN].is_none() && !f.burning() && f.heat == AIR_C);
        assert_eq!(moved, vec![(id("chalcopyrite rubble"), -3), (id("crushed chalcopyrite"), 4)]);
        let (half, ..) = ticks(0.5).unwrap();
        assert!((half as i32 - 2 * full as i32).abs() <= 1, "half drive {half}, full {full}");
        assert!(ticks(0.0).is_none(), "a crusher whose shaft stands crushes nothing");
        // no fuel goes in it; the rubble does; ore goes in no other furnace's crush
        let mut put = rubble().slots;
        put[FUEL] = Some(Stack::new(id("charcoal"), 1));
        assert!(!fits(&put, &rubble().slots, &RECIPES, def, &None));
        assert!(fits(&rubble().slots, &vec![None; SLOTS], &RECIPES, def, &None));
        assert!(!Furnace::default().takes(bloomery(), &RECIPES, Stack::new(id("chalcopyrite rubble"), 1)) || RECIPES.works.iter().filter(|w| w.input.0 == id("chalcopyrite rubble")).all(|w| w.machine != Some(bloomery().block)));
        // a crushed sack in the crucible is an ingot, as the rubble was
        let mut c = Furnace::default();
        (c.slots[IN], c.slots[FUEL]) = (Some(Stack::new(id("crushed chalcopyrite"), 1)), Some(Stack::new(id("charcoal"), 8)));
        let mut ledger = std::collections::BTreeMap::new();
        run(&mut c, 120.0, &mut ledger);
        assert_eq!(c.slots[OUT], Some(Stack::new(id("copper ingot"), 1)), "{ledger:?}");
    }

    /// ADR 0284: bog iron (three nuggets, the developer, 2026-12-26), haematite rubble or four iron pebbles give iron at 1400 C, so only in the
    /// closed bloomery and only on charcoal: a log's fire (1150 C) falls short and the crucible never gets there.
    /// The ledger exact.
    #[test]
    fn iron_comes_out_of_the_bloomery_as_ingots_only_at_its_heat() {
        let b = bloomery();
        assert!(b.top == 1400.0 && !b.open && crucible_top() < 1400.0 && b.crucible.is_none());
        for (n, k, (fe, made)) in [("bog iron", 1, (id("iron nugget"), 3)), ("iron nugget", 9, (id("iron ingot"), 1)), ("hematite rubble", 1, (id("iron ingot"), 1)), ("iron pebble", 4, (id("iron ingot"), 1))] {
            let w = RECIPES.works.iter().find(|w| w.input.0 == id(n)).unwrap_or_else(|| panic!("no melt of {n}"));
            assert_eq!((w.input.1, w.with, w.out, w.heat), (k, None, (fe, made), 1400.0), "{n}");
            let mut f = holding(&[(IN, n, 2 * k), (FUEL, "charcoal", 3)]);
            let mut led = Ledger::new();
            run_in(b, &mut f, 60.0, &mut led);
            assert_eq!((f.slots[IN], f.slots[OUT]), (None, Some(Stack::new(fe, 2 * made))), "{n}: {f:?}");
            assert_eq!(led, [(id("charcoal"), -1), (id(n), -2 * k as i64), (fe, 2 * made as i64)].into_iter().collect::<Ledger>(), "{n}");
            // a log's fire: hot, but not hot enough
            let mut l = holding(&[(IN, n, k), (FUEL, "oak log", 1)]);
            run_in(b, &mut l, 40.0, &mut Ledger::new());
            assert!(l.slots[OUT].is_none() && l.slots[IN].is_some(), "{n} on a log: {l:?}");
            // the crucible on charcoal: held to its 1100
            let mut c = holding(&[(IN, n, k), (FUEL, "charcoal", 1)]);
            run(&mut c, 30.0, &mut Ledger::new());
            assert!(c.slots[OUT].is_none() && c.heat <= crucible_top(), "{n} in a crucible: {c:?}");
        }
    }

    /// ADR 0284: the iron tools are made from ingots and sticks under a hammer at the workbench (iron does not melt in a bloomery,
    /// so it is not cast), weigh what made them, and beat bronze: grade 3, more uses, faster; an iron pick takes
    /// the grade 3 rock.
    #[test]
    fn iron_tools_come_from_ingots_at_the_bench_and_beat_bronze() {
        let tool = |n: &str| ITEMS.get(id(n)).unwrap().tool.clone().unwrap();
        let bronze = tool("bronze pick");
        for (n, ingots) in [("iron pick", 3), ("iron axe", 3), ("iron shovel", 1), ("iron knife", 2), ("iron hammer", 5)] {
            let r = RECIPES.named(n).unwrap_or_else(|| panic!("no recipe {n}"));
            let count = |i: &str| r.cells.iter().flatten().filter(|c| c.contains(&id(i))).count();
            let sticks = count("stick");
            assert!(r.bench() && r.out == (id(n), 1) && count("iron ingot") == ingots && sticks > 0, "{n}");
            // (and a hammer that stays, the developer 2026-12-09)
            let taken = r.cells.iter().zip(&r.kept).filter(|(c, k)| c.is_some() && !**k).count();
            assert_eq!(taken, ingots + sticks, "{n}: only ingots and sticks are taken");
            let t = tool(n);
            assert!(t.grade == 3 && t.uses > bronze.uses && t.speed > bronze.speed && t.leaves == Some(id("stick")), "{n}: {t:?}");
            let m = crate::recipes::mass;
            assert!((m(id(n)) - (ingots as f64 * m(id("iron ingot")) + sticks as f64 * m(id("stick")))).abs() < 1e-9, "{n} weighs what made it");
        }
        // the lower mantle and the core stay out of reach: core mining is a late megaproject (draining it weakens
        // the planet's field), so they wait for a grade 4 tool
        for n in ["bridgmanite", "iron-nickel"] {
            let deep = crate::blocks::BLOCKS.get(crate::blocks::BLOCKS.id(n)).unwrap();
            assert!(!tool("iron pick").takes(deep) && deep.grade > 3 && deep.later, "{n}");
        }
    }

    fn with(slots: [(usize, &str, u16); 2]) -> Furnace {
        let mut f = Furnace::default();
        for (k, n, c) in slots {
            if c > 0 {
                f.slots[k] = Some(Stack::new(id(n), c));
            }
        }
        f
    }

    fn holding(slots: &[(usize, &str, u16)]) -> Furnace {
        let mut f = Furnace::default();
        for &(k, n, c) in slots {
            f.slots[k] = Some(Stack::new(id(n), c));
        }
        f
    }

    type Ledger = std::collections::BTreeMap<u16, i64>;

    /// Draft ADR tin-and-bronze: 3 copper ingots with 1 tin, one in each input slot either way round, melt into
    /// 4 bronze ingots, taking exactly those; the copper left over alone works nothing.
    #[test]
    fn bronze_needs_both_inputs_either_way_round_and_takes_exactly_three_and_one() {
        let (cu, sn, bz, log) = (id("copper ingot"), id("tin ingot"), id("bronze ingot"), id("oak log"));
        let w = RECIPES.works.iter().find(|w| w.out.0 == bz && w.mould.is_none()).expect("a bronze melt");
        assert_eq!((w.input, w.with, w.out.1, w.heat, w.secs), ((cu, 3), Some((sn, 1)), 4, 1085.0, 6.0));
        for (a, b) in [(IN, IN2), (IN2, IN)] {
            let mut f = holding(&[(a, "copper ingot", 7), (b, "tin ingot", 1), (FUEL, "oak log", 1)]);
            let mut led = Ledger::new();
            run(&mut f, 60.0, &mut led);
            assert_eq!((f.slots[a], f.slots[b], f.slots[OUT]), (Some(Stack::new(cu, 4)), None, Some(Stack::new(bz, 4))), "{a}, {b}: {f:?}");
            assert_eq!(led, [(log, -1), (cu, -3), (sn, -1), (bz, 4)].into_iter().collect::<Ledger>(), "{a}, {b}");
        }
    }

    /// Draft ADR tin-and-bronze: one of an alloy's inputs alone, too little of one, or a one-input melt beside
    /// another item works nothing, burns nothing and loses nothing; a one-input melt works from either slot.
    #[test]
    fn one_input_of_an_alloy_alone_does_nothing_and_one_input_melts_never_share() {
        for slots in [
            vec![(IN, "copper ingot", 3)],
            vec![(IN2, "copper ingot", 3)],
            vec![(IN, "tin ingot", 5)],
            vec![(IN, "copper ingot", 2), (IN2, "tin ingot", 1)],
            vec![(IN, "copper ingot", 3), (IN2, "tin pebble", 4)],
            vec![(IN, "copper gravel", 2), (IN2, "tin gravel", 2)],
        ] {
            let mut f = holding(&[slots.as_slice(), &[(FUEL, "oak log", 1)]].concat());
            let mut led = Ledger::new();
            run(&mut f, 60.0, &mut led);
            // (the open fire burns its log for its own sake)
            assert!(f.slots[OUT].is_none() && led.into_iter().collect::<Vec<_>>() == [(id("oak log"), -1)], "{slots:?}: {f:?}");
            assert!(slots.iter().all(|&(k, n, c)| f.slots[k] == Some(Stack::new(id(n), c))), "{slots:?}: {f:?}");
        }
        let mut f = holding(&[(IN2, "copper gravel", 1), (FUEL, "oak log", 1)]);
        run(&mut f, 40.0, &mut Ledger::new());
        assert_eq!((f.slots[IN2], f.slots[OUT]), (None, Some(Stack::new(id("copper nugget"), 1))), "{f:?}");
    }

    /// Draft ADR tin-and-bronze: tin melts at 232 C in 4 s from 4 pebbles, 2 gravel or 1 cassiterite rubble; a
    /// twig's fire is enough.
    #[test]
    fn tin_melts_from_pebbles_gravel_and_rubble_on_a_stick_fire() {
        let sn = id("tin ingot");
        for (n, k) in [("tin pebble", 4), ("tin gravel", 2), ("cassiterite rubble", 1)] {
            let w = RECIPES.works.iter().find(|w| w.input.0 == id(n)).unwrap_or_else(|| panic!("no melt of {n}"));
            assert_eq!((w.input.1, w.with, w.out, w.heat, w.secs), (k, None, (sn, 1), 232.0, 2.0), "{n}");
            let mut f = holding(&[(IN, n, k), (FUEL, "twig", 1)]);
            let mut led = Ledger::new();
            run(&mut f, 8.0, &mut led);
            assert_eq!((f.slots[IN], f.slots[OUT]), (None, Some(Stack::new(sn, 1))), "{n}: {f:?}");
            assert_eq!(led, [(id("twig"), -1), (id(n), -(k as i64)), (sn, 1)].into_iter().collect::<Ledger>());
        }
    }

    /// ADR 0323: the pick head's mould casts bronze from bronze ingots and copper from copper, with nothing chosen.
    #[test]
    fn a_bronze_cast_is_the_moulds_shape_and_the_metal_picks_the_row() {
        assert_eq!(RECIPES.casts(crucible_top()).count(), 13);
        for (metal, head) in [("bronze ingot", "bronze pick head"), ("copper ingot", "copper pick head")] {
            let mut f = holding(&[(IN, metal, 5), (MOULD, "pick head mould", 1), (FUEL, "oak log", 1)]);
            let mut led = Ledger::new();
            run(&mut f, 30.0, &mut led);
            // a head stacks 1 (the developer, 2026-12-01): one cast fills the out slot and the crucible stops
            assert_eq!((f.slots[IN], f.slots[OUT]), (Some(Stack::new(id(metal), 3)), Some(Stack::new(id(head), 1))), "{metal}: {f:?}");
            assert_eq!(led.get(&id(metal)), Some(&-2));
        }
        let w = RECIPES.work_making(id("bronze hammer head")).unwrap();
        assert_eq!((w.input, w.heat, w.mould), ((id("bronze ingot"), 3), 950.0, Some(id("hammer head mould"))));
    }

    /// ADR 0323: a raw mould in a campfire's In fires into its mould, a raw one a fired one, the ledger exact.
    #[test]
    fn a_raw_mould_fires_into_its_mould_at_a_campfire() {
        let fire = RECIPES.furnace(crate::blocks::BLOCKS.id("campfire")).unwrap();
        let mut f = holding(&[(IN, "raw pick head mould", 1), (FUEL, "oak log", 1)]);
        let mut led = Ledger::new();
        run_in(fire, &mut f, 30.0, &mut led);
        assert_eq!((f.slots[IN], f.slots[OUT]), (None, Some(Stack::new(id("pick head mould"), 1))), "{f:?}");
        assert_eq!((led.get(&id("raw pick head mould")), led.get(&id("pick head mould"))), (Some(&-1), Some(&1)));
    }

    #[test]
    fn heat_rises_with_fuel_to_the_cap_and_falls_without() {
        let c = crucible();
        assert_eq!((c.top, crucible_top()), (600.0, 1100.0));
        // a log's fire is hotter than the cap: the heat stops at 1100
        let mut f = with([(IN, "copper gravel", 64.min(crate::items::ITEMS.stack(id("copper gravel")))), (FUEL, "oak log", 1)]);
        let mut led = Default::default();
        run(&mut f, 1.0, &mut led);
        assert!(f.burning() && f.heat > AIR_C && f.heat < crucible_top(), "{f:?}");
        let rising = f.heat;
        run(&mut f, 1.0, &mut led);
        assert!(f.heat > rising);
        run(&mut f, 25.0, &mut led);
        assert_eq!(f.heat, crucible_top(), "held to the crucible's top");
        // a coal lump is hotter still: still 1100
        assert!(RECIPES.fuel(id("coal lump")).unwrap().heat > crucible_top() && RECIPES.fuel(id("oak log")).unwrap().heat >= 1100.0);
        // a twig's fire is cool: the heat heads for its own and no further
        let twig = RECIPES.fuel(id("twig")).unwrap();
        assert!(twig.heat < 1085.0 && twig.energy < RECIPES.fuel(id("oak log")).unwrap().energy);
        let mut s = with([(IN, "copper gravel", 4), (FUEL, "twig", 1)]);
        run(&mut s, (twig.energy / crucible().hrr) as f32 - 0.1, &mut led);
        assert!(s.heat <= twig.heat && s.heat > AIR_C);
        assert_eq!(s.slots[OUT], None, "a twig never melts copper");
        // no fire: back down to the air's
        f.slots[FUEL] = None;
        f.slots[IN] = None;
        run(&mut f, (RECIPES.fuel(id("oak log")).unwrap().energy / crucible().hrr) as f32 + 60.0, &mut led);
        assert!(!f.burning() && f.heat == AIR_C, "{f:?}");
        assert!(f.idle() || f.slots[OUT].is_some());
    }

    #[test]
    fn a_melt_happens_only_at_its_heat_takes_its_seconds_and_counts_every_item() {
        // a copper gravel melts into one nugget, nine of which are an ingot (the developer, 2026-12-01)
        let (gravel, nugget, ingot, log) = (id("copper gravel"), id("copper nugget"), id("copper ingot"), id("oak log"));
        let melt = RECIPES.works.iter().find(|w| w.input.0 == gravel).unwrap();
        assert_eq!((melt.input.1, melt.out, melt.heat, melt.mould), (1, (nugget, 1), 1085.0, None));
        let mut f = with([(IN, "copper gravel", 4), (FUEL, "oak log", 2)]);
        let mut led = std::collections::BTreeMap::new();
        // until the heat reaches 1085 nothing counts
        let c = crucible();
        let warm = (melt.heat - AIR_C) / c.rise;
        run(&mut f, warm - 0.5, &mut led);
        assert!(f.heat < melt.heat && f.work == 0.0 && f.slots[OUT].is_none(), "{f:?}");
        // then its seconds, and one nugget from one gravel
        run(&mut f, 0.5 + melt.secs - 0.2, &mut led);
        assert!(f.slots[OUT].is_none(), "not yet: {f:?}");
        run(&mut f, 0.3, &mut led);
        assert_eq!((f.slots[OUT], f.slots[IN]), (Some(Stack::new(nugget, 1)), Some(Stack::new(gravel, 3))));
        run(&mut f, melt.secs + 0.1, &mut led);
        assert_eq!((f.slots[OUT], f.slots[IN]), (Some(Stack::new(nugget, 2)), Some(Stack::new(gravel, 2))));
        // the ledger: 4 gravel used, 4 nuggets made, both logs burned (an open fire burns on with nothing to work)
        run(&mut f, 2.0 * (RECIPES.fuel(log).unwrap().energy / c.hrr) as f32, &mut led);
        assert_eq!(led, [(log, -2), (gravel, -4), (nugget, 4)].into_iter().collect::<std::collections::BTreeMap<_, _>>(), "{f:?}");
        // the other melts: nine nuggets, and the two ores' rubble
        for (n, k) in [("copper nugget", 9), ("malachite rubble", 1), ("chalcopyrite rubble", 1)] {
            let w = RECIPES.works.iter().find(|w| w.input.0 == id(n)).unwrap_or_else(|| panic!("no melt of {n}"));
            assert_eq!((w.input.1, w.out, w.heat), (k, (ingot, 1), 1085.0), "{n}");
        }
    }

    #[test]
    fn nothing_is_worked_that_it_cannot_work() {
        let fire = |n: &str| (id(n), -1);
        // too little to melt, nothing it melts, or a full output: only the fire's fuel goes
        for mut f in [with([(FUEL, "oak log", 1), (IN, "copper nugget", 8)]), with([(FUEL, "oak log", 1), (IN, "flint", 5)])] {
            let mut led = Ledger::new();
            run(&mut f, 30.0, &mut led);
            assert!(f.slots[OUT].is_none() && led.into_iter().collect::<Vec<_>>() == [fire("oak log")], "{f:?}");
        }
        let mut full = with([(FUEL, "oak log", 1), (IN, "copper gravel", 2)]);
        full.slots[OUT] = Some(Stack::new(id("copper nugget"), ITEMS.stack(id("copper nugget"))));
        let mut led = Ledger::new();
        run(&mut full, 30.0, &mut led);
        assert_eq!(led.into_iter().collect::<Vec<_>>(), [fire("oak log")]);
        // ingots with no mould, or too few for the mould's cast: they stay
        let mut ingots = with([(FUEL, "oak log", 2), (IN, "copper ingot", 2)]);
        run(&mut ingots, 30.0, &mut Ledger::new());
        ingots.slots[MOULD] = Some(Stack::new(id("hammer head mould"), 1));
        run(&mut ingots, 30.0, &mut Ledger::new());
        assert!(ingots.slots[IN] == Some(Stack::new(id("copper ingot"), 2)) && ingots.slots[OUT].is_none());
    }

    /// ADR 0324: a campfire melts the metals and casts only with a crucible in its crucible slot, which holds its
    /// fire to 1100 C, and then it works nothing else (meat does not cook in the pot); without one, no metal melts,
    /// tin's 232 C as little as copper's. The crucible is kept.
    #[test]
    fn a_campfire_melts_metal_only_with_a_crucible_in_it() {
        let fire = crucible();
        let pot = Some(Stack::new(id("crucible"), 1));
        let mut bare = holding(&[(IN, "tin pebble", 4), (FUEL, "oak log", 1)]);
        run_in(fire, &mut bare, 30.0, &mut Ledger::new());
        assert!(bare.slots[OUT].is_none() && bare.heat <= fire.top, "no crucible, no tin: {bare:?}");
        let mut cast = holding(&[(IN, "copper ingot", 2), (MOULD, "pick head mould", 1), (FUEL, "oak log", 2)]);
        run_in(fire, &mut cast, 40.0, &mut Ledger::new());
        assert!(cast.slots[OUT].is_none(), "no crucible, no cast: {cast:?}");
        let mut tin = holding(&[(IN, "tin pebble", 4), (FUEL, "oak log", 1)]);
        tin.slots[CRUCIBLE] = pot;
        run_in(fire, &mut tin, 30.0, &mut Ledger::new());
        assert_eq!((tin.slots[OUT], tin.slots[CRUCIBLE]), (Some(Stack::new(id("tin ingot"), 1)), pot), "{tin:?}");
        let mut cu = holding(&[(IN, "copper gravel", 1), (FUEL, "oak log", 1)]);
        cu.slots[CRUCIBLE] = pot;
        run_in(fire, &mut cu, 40.0, &mut Ledger::new());
        assert_eq!(cu.slots[OUT], Some(Stack::new(id("copper nugget"), 1)), "{cu:?}");
        let mut meat = holding(&[(IN, "raw meat", 1), (FUEL, "oak log", 1)]);
        meat.slots[CRUCIBLE] = pot;
        run_in(fire, &mut meat, 40.0, &mut Ledger::new());
        assert!(meat.slots[OUT].is_none(), "meat in the crucible: {meat:?}");
        // the bloomery takes no crucible: one put there does nothing
        let mut b = holding(&[(IN, "copper gravel", 2), (FUEL, "charcoal", 1)]);
        b.slots[CRUCIBLE] = pot;
        run_in(bloomery(), &mut b, 40.0, &mut Ledger::new());
        assert!(b.slots[OUT].is_none(), "{b:?}");
    }

    /// ADR 0325: a furnace takes into its inputs only what a work it can run now takes (by its heat and its crucible),
    /// and a mould only when it can cast with it: no tin or ingots in a campfire without a crucible, no dirt in a
    /// bloomery, no meat in a crucible. What already lies there stays (only what is put in is held to it), so the
    /// crucible may be taken out with ore beside it.
    #[test]
    fn a_furnace_takes_only_what_it_can_work() {
        let pot = Some(Stack::new(id("crucible"), 1));
        let put = |def: &FurnaceDef, crucible: bool, k: usize, n: &str| {
            let mut old = vec![None; SLOTS];
            old[CRUCIBLE] = pot.filter(|_| crucible);
            let mut new = old.clone();
            new[k] = Some(Stack::new(id(n), 1));
            fits(&new, &old, &RECIPES, def, &None)
        };
        let (fire, bloom) = (crucible(), bloomery());
        for (def, pot_in, k, n, ok) in [
            (fire, false, IN, "raw meat", true),
            (fire, false, IN, "oak log", true),
            (fire, false, IN, "raw pick head mould", true),
            (fire, false, IN, "tin pebble", false),
            (fire, false, IN2, "copper ingot", false),
            (fire, false, IN, "dirt", false),
            (fire, false, MOULD, "pick head mould", false),
            (fire, true, IN, "tin pebble", true),
            (fire, true, IN2, "copper ingot", true),
            (fire, true, IN, "malachite rubble", true),
            (fire, true, MOULD, "pick head mould", true),
            (fire, true, IN, "raw meat", false),
            (fire, true, IN, "hematite rubble", false),
            (bloom, false, IN, "hematite rubble", true),
            (bloom, false, IN, "dirt", false),
            (bloom, false, IN, "copper gravel", false),
            (bloom, false, MOULD, "pick head mould", false),
        ] {
            assert_eq!(put(def, pot_in, k, n), ok, "{} {}a crucible: {n} in slot {k}", ITEMS.name(def.block), if pot_in { "with " } else { "without " });
        }
        // what lies there stays: the crucible taken out beside tin, and a move of the tin within the inputs
        let mut old = vec![None; SLOTS];
        (old[IN], old[CRUCIBLE]) = (Some(Stack::new(id("tin pebble"), 4)), pot);
        let mut new = old.clone();
        new[CRUCIBLE] = None;
        assert!(fits(&new, &old, &RECIPES, fire, &None), "the crucible taken out");
        let mut fewer = new.clone();
        fewer[IN] = Some(Stack::new(id("tin pebble"), 2));
        assert!(fits(&fewer, &new, &RECIPES, fire, &None), "some of what lies there taken");
    }

    /// ADR 0324: a raw crucible fires into the crucible in a campfire, as a raw mould does.
    #[test]
    fn a_raw_crucible_fires_into_a_crucible() {
        let mut f = holding(&[(IN, "raw crucible", 1), (FUEL, "oak log", 1)]);
        let mut led = Ledger::new();
        run_in(crucible(), &mut f, 40.0, &mut led);
        assert_eq!((f.slots[IN], f.slots[OUT]), (None, Some(Stack::new(id("crucible"), 1))), "{f:?}");
        assert!(RECIPES.crucible(id("crucible")) && !RECIPES.crucible(id("raw crucible")));
    }

    #[test]
    fn a_cast_is_its_moulds_shape_and_keeps_the_mould() {
        let (ingot, head, mould) = (id("copper ingot"), id("copper pick head"), id("pick head mould"));
        // ADR 0323: one mould a shape, each copper cast its own
        let casts: Vec<(&str, u16, &str)> = RECIPES.casts(crucible_top()).filter(|w| w.input.0 == ingot).map(|w| (ITEMS.name(w.out.0), w.input.1, ITEMS.name(w.mould.unwrap()))).collect();
        assert_eq!(casts, [("copper pick head", 2, "pick head mould"), ("copper axe head", 2, "axe head mould"), ("copper shovel head", 1, "shovel head mould"), ("copper knife blade", 1, "knife blade mould"), ("copper hammer head", 3, "hammer head mould"), ("copper saw blade", 2, "saw blade mould"), ("copper hoe head", 1, "hoe head mould")]);
        let mut led = std::collections::BTreeMap::new();
        let mut f = with([(IN, "copper ingot", 5), (FUEL, "oak log", 1)]);
        run(&mut f, 30.0, &mut led);
        assert!(f.slots[OUT].is_none(), "no mould: nothing");
        f.slots[MOULD] = Some(Stack::new(mould, 1));
        run(&mut f, 40.0, &mut led);
        assert_eq!((f.slots[OUT], f.slots[IN], f.slots[MOULD]), (Some(Stack::new(head, 1)), Some(Stack::new(ingot, 3)), Some(Stack::new(mould, 1))), "{f:?}");
        assert_eq!((led.get(&ingot), led.get(&head), led.get(&mould)), (Some(&-2), Some(&1), None));
        // the moves a furnace keeps: fuel only in the fuel slot, a mould only in the mould slot, nothing put into
        // the output; taking from the output is a move like any other
        let old = f.slots.clone();
        let mut s = old.clone();
        s[FUEL] = Some(Stack::new(ingot, 1));
        assert!(!fits(&s, &old, &RECIPES, crucible(), &None));
        let mut s = old.clone();
        s[MOULD] = Some(Stack::new(id("stick"), 1));
        assert!(!fits(&s, &old, &RECIPES, crucible(), &None));
        let mut s = old.clone();
        s[OUT] = Some(Stack::new(ingot, 1));
        assert!(!fits(&s, &old, &RECIPES, crucible(), &None));
        s[OUT] = None;
        assert!(fits(&s, &old, &RECIPES, crucible(), &None));
        s[OUT] = None;
        s[CRUCIBLE] = Some(Stack::new(id("stick"), 1));
        assert!(!fits(&s, &old, &RECIPES, crucible(), &None), "only a crucible in the crucible slot");
        s[CRUCIBLE] = Some(Stack::new(id("crucible"), 2));
        assert!(!fits(&s, &old, &RECIPES, crucible(), &None), "one crucible");
        s[CRUCIBLE] = Some(Stack::new(id("crucible"), 1));
        assert!(!fits(&s, &old, &RECIPES, bloomery(), &None), "a furnace that takes no crucible (the bloomery) refuses one");
        s[FUEL] = Some(Stack::new(id("twig"), 4));
        s[IN] = Some(Stack::new(id("flint"), 4));
        assert!(!fits(&s, &old, &RECIPES, crucible(), &None), "nothing works flint (ADR 0325)");
        s[IN] = Some(Stack::new(id("copper gravel"), 4));
        assert!(fits(&s, &old, &RECIPES, crucible(), &None));
    }

    /// Electric heat ([draft]): the electric furnace has no fire. Its heat heads for its top by the share of its power it gets
    /// (`drive`): none, it stays at the air's; half, half way; all, its top, where hematite rubble smelts to iron. It takes no fuel and no
    /// spark, and burns nothing. Steel is not made in it: its carbon is the blast furnace's coke, which a wire's heat lacks.
    #[test]
    fn an_electric_furnace_heats_by_its_power_share_and_burns_nothing() {
        let def = RECIPES.furnace(crate::blocks::BLOCKS.id("electric furnace")).expect("the electric furnace is a furnace");
        assert!(def.powered && !def.driven, "{def:?}");
        let with = |item: &str| {
            let mut f = Furnace::default();
            f.slots[IN] = Some(Stack::new(id(item), 1));
            f
        };
        let iron = || with("hematite rubble");
        let run_with = |item: &str, drive: f32| {
            let mut f = with(item);
            let mut moved = Vec::new();
            assert!(!f.kindle(def, &RECIPES, &mut moved), "no spark catches in it");
            for _ in 0..20 * 120 {
                moved.extend(f.step(def, &RECIPES, 0.05, drive));
            }
            (f, moved)
        };
        let run = |drive: f32| run_with("hematite rubble", drive);
        let (cold, moved) = run(0.0);
        assert!(cold.heat == AIR_C && cold.slots[IN].is_some() && moved.is_empty(), "unpowered: {cold:?}");
        let (half, _) = run(0.5);
        assert!((half.heat - (AIR_C + 0.5 * (def.top - AIR_C))).abs() < 1.0 && half.slots[IN].is_some(), "half: {half:?}");
        let (hot, moved) = run(1.0);
        assert!(hot.slots[OUT] == Some(Stack::new(id("iron ingot"), 1)) && !hot.burning(), "full: {hot:?}");
        assert_eq!(moved, vec![(id("hematite rubble"), -1), (id("iron ingot"), 1)]);
        let (ingot, moved) = run_with("iron ingot", 1.0);
        assert!(ingot.slots[OUT].is_none() && moved.is_empty(), "no steel without coke: {ingot:?}");
        let mut fuelled = iron().slots;
        fuelled[FUEL] = Some(Stack::new(id("charcoal"), 1));
        assert!(!fits(&fuelled, &iron().slots, &RECIPES, def, &None), "no fuel goes in");
    }

    /// [draft] An assembler makes the grid recipe chosen in it, by wire: nothing before one is chosen, then only that recipe's
    /// items go in, a make takes what the grid's cells would and the recipe's seconds at full power, and the ledger holds.
    #[test]
    fn an_assembler_makes_the_recipe_chosen_in_it() {
        let def = RECIPES.furnace(crate::blocks::BLOCKS.id("assembler")).expect("the assembler is a furnace");
        assert!(def.driven && def.assembles && RECIPES.machine(def.block));
        let r = RECIPES.named("conveyor").unwrap();
        let mut need = std::collections::BTreeMap::<u16, u16>::new();
        r.cells.iter().flatten().for_each(|c| *need.entry(c[0]).or_default() += 1);
        let mut f = Furnace::default();
        let one = |i: u16| Stack::new(i, 1);
        assert!(need.keys().all(|&i| !f.takes(def, &RECIPES, one(i))) && f.wants(def, &RECIPES).is_none(), "nothing chosen");
        f.choice = Some("conveyor".into());
        assert!(!f.idle(), "a choice is kept with nothing in it");
        assert!(need.keys().all(|&i| f.takes(def, &RECIPES, one(i))) && !f.takes(def, &RECIPES, one(id("dirt"))));
        assert_eq!(f.lacks(def, &RECIPES).into_iter().collect::<std::collections::BTreeMap<_, _>>(), need);
        for (&k, (&i, &n)) in INS.iter().zip(&need) {
            f.slots[k] = Some(Stack::new(i, 2 * n));
        }
        assert!(f.lacks(def, &RECIPES).is_empty());
        let secs = r.secs;
        let mut led = std::collections::BTreeMap::<u16, i64>::new();
        let mut run = |f: &mut Furnace, secs: f32, drive: f32| (0..(secs * 20.0).round() as u32).for_each(|_| f.step(def, &RECIPES, 0.05, drive).into_iter().for_each(|(i, d)| *led.entry(i).or_default() += d));
        run(&mut f, 60.0, 0.0);
        assert!(f.slots[OUT].is_none(), "no power");
        run(&mut f, secs, 0.5);
        assert!(f.slots[OUT].is_none(), "half power, half way");
        run(&mut f, secs, 0.5);
        assert_eq!(f.slots[OUT], Some(Stack::new(r.out.0, r.out.1)), "{f:?}");
        run(&mut f, secs * 3.0, 1.0);
        assert!(f.slots[OUT] == Some(Stack::new(r.out.0, 2 * r.out.1)) && INS.iter().all(|&k| f.slots[k].is_none()), "two makes' worth, two made: {f:?}");
        let mut want: std::collections::BTreeMap<u16, i64> = need.iter().map(|(&i, &n)| (i, -2 * n as i64)).collect();
        want.insert(r.out.0, 2 * r.out.1 as i64);
        assert_eq!(led, want);
    }

    /// Every grid recipe but one that keeps a tool is an assembler's, each way of its alternatives a work of its own; a partly used
    /// item is refused, as in the grid.
    #[test]
    fn an_assembler_knows_every_recipe_without_a_tool() {
        for r in &RECIPES.rows {
            let ws = RECIPES.assembly.get(&r.name);
            assert_eq!(ws.is_some(), !r.kept.contains(&true), "{}", r.name);
            for w in ws.into_iter().flatten() {
                let n: usize = w.inputs().map(|p| p.1 as usize).sum();
                assert!(n == r.cells.iter().flatten().count() && w.out == r.out && w.inputs().count() <= INS.len(), "{w:?}");
            }
        }
        assert!(RECIPES.assembly["workbench"].len() > 1, "a workbench of any wood");
        // (a rocket takes its own time, all else by its cells)
        let secs = |n: &str| RECIPES.assembly[n][0].secs;
        assert_eq!((secs("carrier rocket"), secs("guidance unit"), secs("conveyor")), (240.0, 60.0, 12.0));
        let def = RECIPES.furnace(crate::blocks::BLOCKS.id("assembler")).unwrap();
        let f = Furnace { choice: Some("rocket propellant".into()), ..Default::default() };
        let tank = Stack::new(id("oxygen tank"), 1);
        assert!(f.takes(def, &RECIPES, tank) && !f.takes(def, &RECIPES, Stack { payload: 5, ..tank }), "a tank drawn from is no whole tank");
    }

    /// The industrial assembler ([draft]) makes a recipe four times as fast as the assembler, and at half its power half as fast.
    #[test]
    fn an_industrial_assembler_is_four_assemblers() {
        let made = |name: &str, drive: f32| {
            let def = RECIPES.furnace(crate::blocks::BLOCKS.id(name)).unwrap();
            let mut f = Furnace { choice: Some("turbine wheel".into()), ..Default::default() }.whole();
            f.slots[INS[0]] = Some(Stack::new(ITEMS.named("turbine blade").unwrap(), 64));
            f.slots[INS[1]] = Some(Stack::new(ITEMS.named("true shaft").unwrap(), 64));
            for _ in 0..(RECIPES.assembly["turbine wheel"][0].secs * 4.0 * 20.0) as u32 + 2 {
                f.step(def, &RECIPES, 0.05, drive);
            }
            f.slots[OUTS[0]].map_or(0, |s| s.n)
        };
        assert_eq!([made("assembler", 1.0), made("industrial assembler", 0.5), made("industrial assembler", 1.0)], [4, 8, 8], "8 wheels are all 64 blades make");
        assert_eq!(made("industrial assembler", 0.25), 4);
    }

    /// A belt takes the container a work gave back, of whichever bucket kind it was; not one that may just have been brought for another work.
    #[test]
    fn what_is_given_back_may_go() {
        let back = |m: &str, item: &str, payload: u32| {
            let mut f = Furnace::default();
            f.slots[IN2] = Some(Stack { payload: payload as _, ..Stack::new(ITEMS.named(item).unwrap(), 1) });
            let def = RECIPES.furnace(crate::blocks::BLOCKS.id(m)).unwrap();
            f.given_back(def, &RECIPES).collect::<Vec<_>>()
        };
        for (m, item) in [("electrolyser", "oxygen tank"), ("refinery column", "bucket"), ("refinery column", "steel bucket"), ("chemical reactor", "empty tank")] {
            assert_eq!(back(m, item, 0), [IN2], "{item} out of the {m}");
        }
        for (m, item) in [("electrolyser", "empty tank"), ("chemical reactor", "methane tank"), ("refinery column", "crude oil bucket")] {
            assert!(back(m, item, 0).is_empty(), "{item} stays in the {m}");
        }
        assert!(back("refinery column", "steel bucket", 1000).is_empty(), "a full one");
    }
}
