//! Server: blueprints ([draft], `engine::blueprint`): copying what is built, laying it out as ghosts, building over what stands there, taking it
//! back, and swapping things for their better kind. All of it lays out cells for the robots (`robots`): what a cell is to become lies there, what
//! goes with it here (`Marks`). A cell laid out over something is swapped in one go, so a chest keeps what is in it. With no robots near the
//! ghosts wait, and a player fills them by hand; for one in creative they are built at once.
use super::*;
use crate::robots::Want;
use engine::blueprint::{self, Blueprint, Cell, Order, Sets, CELLS, SIDE};
use engine::notice::{Notice, Tone};
use engine::recipes::RECIPES;
use engine::robots::{self, Chest};
use engine::stores::{self, is_chest};

/// How many times a player can take back, and over how many cells together.
const ACTS: usize = 30;
const ACTS_CELLS: usize = 1 << 17;
/// The most cells built a tick for one in creative, and how often one that cannot go down yet is tried again.
const QUICK: usize = 1000;
const TRIES: u8 = 4;
/// The things and lines still owed that are looked at twice a second.
const PAID: usize = 128;

/// What a cell is to hold: a block (`AIR`: nothing) and what it is set to.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Goal {
    pub block: u16,
    pub sets: Option<Box<Sets>>,
}

const NOTHING: Goal = Goal { block: AIR, sets: None };

/// One thing a player did with blueprints: each cell's goal before and the block it asked for, and the pole lines there were.
#[derive(Default, Debug)]
struct Act {
    cells: Vec<(Block, Goal, u16)>,
    lines: Vec<(Block, Block)>,
}

/// What a player has in hand, and what they can take back and do again.
#[derive(Default)]
pub(super) struct Hand {
    print: Option<Blueprint>,
    /// The settings copied last, and the block they came from (`Order::Sets`).
    pub(super) sets: Option<(u16, Box<Sets>)>,
    undo: Vec<Act>,
    redo: Vec<Act>,
    /// The tick its orders so far are worked off by, at `PACE`.
    until: f64,
}

/// Something still owed to a block: slots to be filled, and who asked for them (`piles::mark_of`): out of their pack alone, or for nothing
/// for one in creative (`FREE`).
type Owed = (u16, Vec<(u8, Stack)>, u64);
const FREE: u64 = 0;

/// A pole line to be strung: its poles, who asked for it (as `Owed`), and how often it did not fit.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct Line {
    ends: (Block, Block),
    by: u64,
    tries: u8,
}

/// The cells a player lays out or takes back in a tick on the long run, and for how many ticks ahead: hands work far under it.
const PACE: f64 = 2048.0;
const AHEAD: f64 = 32.0;

/// What is known of laid-out cells beside the block each is to become.
#[derive(Default)]
pub(super) struct Marks {
    /// Cells where what stands is to be replaced.
    pub over: BTreeSet<PileKey>,
    /// What each is to be set to once that block stands, and who asked for it (as `Owed`).
    pub sets: BTreeMap<PileKey, (u16, Box<Sets>, u64)>,
    owed: BTreeMap<PileKey, Owed>,
    /// Pole lines to be strung once both poles stand.
    lines: Vec<Line>,
    pub(super) hands: BTreeMap<u32, Hand>,
    quick: VecDeque<(PileKey, u8)>,
    /// Cells no longer laid out: built, or let go.
    done: Vec<PileKey>,
}

/// The marks as a save holds them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Saved {
    over: Vec<Block>,
    sets: Vec<(Block, u16, Sets, u64)>,
    owed: Vec<(Block, u16, Vec<(u8, Stack)>, u64)>,
    lines: Vec<Line>,
}

impl Saved {
    /// Every stack in it, for a load that gives items new ids: false drops that one.
    pub fn stacks(&mut self, mut keep: impl FnMut(&mut Stack) -> bool) {
        self.sets.iter_mut().for_each(|s| s.2.items.retain_mut(|t| keep(&mut t.1)));
        for g in self.sets.iter_mut().filter_map(|s| s.2.signal.as_mut()) {
            g.goods.retain_mut(|g| {
                let mut t = Stack::new(g.0, 1);
                let kept = keep(&mut t);
                g.0 = t.item;
                kept
            });
        }
        self.owed.iter_mut().for_each(|o| o.2.retain_mut(|t| keep(&mut t.1)));
    }
    /// Only what lies on a cell and fits the block it is for.
    pub fn check(&mut self, on: impl Fn(&Block) -> bool) {
        self.over.retain(&on);
        self.sets.retain(|s| on(&s.0) && blueprint::sets_fit(s.1, &s.2));
        self.owed.retain(|o| on(&o.0) && blueprint::sets_fit(o.1, &Sets { items: o.2.clone(), ..Default::default() }));
        self.lines.retain(|l| on(&l.ends.0) && on(&l.ends.1));
    }
}

impl Marks {
    pub fn save(&self) -> Saved {
        Saved {
            over: self.over.iter().map(|k| unkey(*k)).collect(),
            sets: self.sets.iter().map(|(k, s)| (unkey(*k), s.0, (*s.1).clone(), s.2)).collect(),
            owed: self.owed.iter().map(|(k, o)| (unkey(*k), o.0, o.1.clone(), o.2)).collect(),
            lines: self.lines.clone(),
        }
    }
    pub fn restore(&mut self, s: &Saved) {
        self.over = s.over.iter().map(|b| key(*b)).collect();
        self.sets = s.sets.iter().map(|s| (key(s.0), (s.1, Box::new(s.2.clone()), s.3))).collect();
        self.owed = s.owed.iter().map(|o| (key(o.0), (o.1, o.2.clone(), o.3))).collect();
        self.lines = s.lines.clone();
        // (each looked at once: one built in the tick before the save is set now)
        self.done = self.sets.keys().copied().collect();
    }
    /// The cell at `k` is laid out no more.
    pub fn freed(&mut self, k: PileKey) {
        self.over.remove(&k);
        if self.sets.contains_key(&k) {
            self.done.push(k);
        }
    }
}

/// What came of laying cells out.
#[derive(Default)]
struct Done {
    laid: Vec<Block>,
    /// Cells marked to be emptied, ghosts let go, and cells where something is in the way.
    clear: usize,
    dropped: usize,
    blocked: usize,
    /// Cells the robots of the player drone it was laid out through do not reach.
    far: usize,
    need: BTreeMap<u16, u32>,
    before: Act,
}

/// What settings `s` come to, for a card's line.
fn said(s: &Sets) -> String {
    let line = match s {
        Sets { make: Some(c), .. } => format!("Makes: {c}"),
        Sets { signal: Some(_), .. } => "When the switch turns, not what it is linked to".into(),
        Sets { items, .. } if !items.is_empty() => format!("For: {}", short(&items.iter().fold(BTreeMap::new(), |mut m, t| { *m.entry(t.1.item).or_default() += t.1.n as u32; m }))),
        _ => "What is written on it".into(),
    };
    line.chars().take(engine::notice::TODO).collect()
}

/// "12 conveyor, 3 chest and more", short enough for one line.
fn short(need: &BTreeMap<u16, u32>) -> String {
    let mut v: Vec<(u16, u32)> = need.iter().map(|n| (*n.0, *n.1)).collect();
    v.sort_by_key(|n| std::cmp::Reverse(n.1));
    let mut s = String::new();
    for (k, (item, n)) in v.iter().enumerate() {
        let one = format!("{}{n} {}", if k > 0 { ", " } else { "" }, ITEMS.name(*item));
        if k > 0 && s.len() + one.len() > 42 {
            return s + " and more";
        }
        s += &one;
    }
    s
}

impl Server {
    /// Where client i works from: its own feet, those of the player drone it works through (`avatars`), or the camera drone it looks through.
    fn works_at(&self, i: usize) -> DVec3 {
        self.clients[i].drone.map_or(self.clients[i].phys.pos, |d| d.pos)
    }

    /// Whether client i may lay out or change cell `b`: on a world that is there, within a blueprint's reach, and
    /// of a player drone's robots.
    fn may_plan(&self, i: usize, b: Block, far: f64) -> bool {
        self.avatar_reaches(i, b) && self.exists(b) && self.world.loaded(b.body as usize) && self.world.block_centre(b).distance(self.works_at(i)) <= far
    }

    /// Told to client i: what happened, and what to do about it.
    fn plan_says(&self, i: usize, title: &str, line: &str) {
        self.clients[i].tell(Notice::new(Tone::Care, "blueprint", title, line));
    }
    fn plan_done(&self, i: usize, title: &str, line: &str) {
        self.clients[i].tell(Notice::new(Tone::Info, "blueprint", title, line));
    }

    /// Client i's order.
    pub(super) fn blueprint(&mut self, i: usize, o: Order, changed: &mut Vec<(Block, u16)>) {
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.spectator {
            return;
        }
        // (a camera drone has no hands: it lays out what others build)
        if c.drone.is_some() && matches!(o, Order::Fill(_) | Order::Sets { .. }) {
            return;
        }
        let id = c.player.id;
        // (the largest ones as fast as a hand asks for them; a flood of them is let go)
        let now = self.tick as f64;
        if self.bots.marks.hands.get(&id).is_some_and(|h| h.until > now + AHEAD) {
            if matches!(o, Order::Hold(_)) {
                self.bots.marks.hands.entry(id).or_default().print = None;
            }
            if !self.clients[i].busy(self.tick, TICK_HZ as u64) {
                self.plan_says(i, "That was a lot at once", "Wait a second, then click again.");
            }
            return;
        }
        match o {
            Order::Copy { a, b, cut } => {
                let Some((a, b)) = self.plan_box(i, a, b) else { return };
                let Some(p) = self.copied(a, b) else {
                    return self.plan_says(i, "Nothing built there", "");
                };
                if p.cells.len() > CELLS {
                    return self.plan_says(i, "Too much for one blueprint", &format!("It holds at most {CELLS} blocks."));
                }
                self.clients[i].link.send(ToClient::Plan(p.clone()));
                self.bots.marks.hands.entry(id).or_default().print = Some(p);
                if cut {
                    self.clear_box(i, a, b, true);
                }
            }
            Order::Clear { a, b } => {
                if let Some((a, b)) = self.plan_box(i, a, b) {
                    self.clear_box(i, a, b, false);
                }
            }
            Order::Upgrade { a, b, down } => {
                if let Some((a, b)) = self.plan_box(i, a, b) {
                    self.upgrade_box(i, a, b, down);
                }
            }
            Order::Hold(p) => {
                self.worked(i, p.cells.len());
                // (one that is not: nothing is in hand then, not the one before)
                self.bots.marks.hands.entry(id).or_default().print = Some(p).filter(|p| p.sound());
            }
            Order::Stamp { to, turn, flip, lift, force } => self.stamp(i, to, turn, flip, lift, force),
            Order::Fill(b) => self.fill_ghost(i, b, changed),
            Order::Drop(b) => {
                if self.bots.plans.contains_key(&key(b)) && self.may_plan(i, b, blueprint::REACH) {
                    let goal = self.built_goal(b);
                    let d = self.lay_cells(i, vec![(b, goal)], &[], false);
                    self.keep_act(id, d.before);
                }
            }
            Order::Sets { at, put } => {
                // (on the ground of a world: a machine aboard is another's cell)
                if self.may_plan(i, at, REACH) {
                    if put { self.put_sets(i, at) } else { self.copy_sets(i, at) }
                }
            }
            Order::Undo | Order::Redo => self.take_back(i, o == Order::Undo),
        }
    }

    /// What the machine or ghost at `at` is set to, kept for client i to give to others.
    fn copy_sets(&mut self, i: usize, at: Block) {
        let g = self.goal_of(at);
        let mut s = g.sets.and_then(|s| if is_chest(g.block) { s.unnamed() } else { Some(s) }).map_or(Sets::default(), |s| *s);
        // (what it still waits for is what it is set to as well)
        for t in self.bots.marks.owed.get(&key(at)).filter(|o| o.0 == g.block && !self.bots.plans.contains_key(&key(at))).iter().flat_map(|o| &o.1) {
            if s.items.iter().all(|o| o.0 != t.0) {
                s.items.push(*t);
            }
        }
        if s.none() {
            let line = if blueprint::settable(g.block) { "Set it first, then copy it" } else { "Look at a machine, a sorter, a chest or a sign" };
            return self.plan_says(i, "No settings to copy", line);
        }
        self.plan_done(i, "Settings copied", &said(&s));
        self.bots.marks.hands.entry(self.clients[i].player.id).or_default().sets = Some((g.block, Box::new(s)));
    }

    /// The settings client i copied given to the machine or ghost at `at`. The things that set it before go to the player, as far as there
    /// is room; those it needs now come out of the pack or the robots' chests, as a blueprint's do.
    fn put_sets(&mut self, i: usize, at: Block) {
        let Some((from, s)) = self.bots.marks.hands.get(&self.clients[i].player.id).and_then(|h| h.sets.clone()) else {
            return self.plan_says(i, "No settings copied yet", "Copy them from a machine first");
        };
        let (g, k, mut s) = (self.goal_of(at), key(at), *s);
        if !blueprint::alike(from, g.block, &s) {
            return self.plan_says(i, "These settings don't fit here", &format!("They are of: {}", ITEMS.name(robots::made_of(from))));
        }
        self.worked(i, 1);
        // (what a switch is linked to stands beside that one alone: this one keeps its own)
        if let Some(new) = s.signal.as_mut() {
            new.links = g.sets.as_ref().and_then(|s| s.signal.as_ref()).map_or(Vec::new(), |s| s.links.clone());
        }
        if is_chest(g.block) {
            s.text = g.sets.as_ref().map_or(Vec::new(), |s| s.text.clone());
        }
        // (a recipe out of a text of another version)
        if let Some(c) = s.make.take() {
            let c = RECIPES.choice_now(c);
            if !RECIPES.assembly.contains_key(&c) {
                return self.plan_says(i, "That recipe is not known", "");
            }
            s.make = Some(c);
        }
        let line = said(&s);
        if self.bots.plans.contains_key(&k) {
            // (over another block that is to go for it, too)
            let over = self.bots.marks.over.contains(&k);
            let d = self.lay_cells(i, vec![(at, Goal { block: g.block, sets: Some(Box::new(s)) })], &[], over);
            if !d.laid.is_empty() {
                self.plan_done(i, "Settings pasted", &line);
            }
            return;
        }
        // what it was set to with real things goes to the pack first, all of it or none
        let held = |j: usize| self.chests.get(&k).and_then(|v| v.get(j).copied()).flatten();
        let old: Vec<(usize, Stack)> = if s.signal.is_some() {
            (0..items::CHEST_SLOTS).filter_map(|j| Some((j, held(j)?))).filter(|t| !engine::signal::is_mark(&t.1)).collect()
        } else if !s.items.is_empty() {
            (0..blueprint::set_slots(g.block)).filter_map(|j| Some((j, held(j)?))).filter(|t| !s.items.contains(&(t.0 as u8, t.1))).collect()
        } else {
            Vec::new()
        };
        if !old.is_empty() {
            let mut pack = self.clients[i].slots.clone();
            if old.iter().any(|t| items::give(&mut pack, t.1) > 0) {
                return self.plan_says(i, "No room in your pack", "What it is set to now has to go there first");
            }
            self.clients[i].slots = pack;
            self.clients[i].inv_dirty = true;
            let v = self.chests.get_mut(&k).expect("just read");
            old.iter().for_each(|t| v[t.0] = None);
        }
        if let Some(c) = s.make.take() {
            // (by its own way: what lies in it for the old recipe goes to the player)
            self.choose_at(i, at, Some(c));
        }
        if !s.text.is_empty() {
            for t in self.chests.get_mut(&k).into_iter().flatten() {
                *t = t.filter(|t| !engine::signs::is_text(t));
            }
        }
        let mut need: BTreeMap<u16, u32> = BTreeMap::new();
        if !s.items.is_empty() {
            self.bots.marks.owed.remove(&k);
            for t in s.items.iter().filter(|t| self.chests.get(&k).and_then(|v| v.get(t.0 as usize).copied()).flatten().is_none()) {
                *need.entry(t.1.item).or_default() += t.1.n as u32;
            }
        }
        self.piles_changed.push(at);
        let free = self.clients[i].creative;
        let by = if free { FREE } else { piles::mark_of(&self.clients[i].player.name).max(1) };
        self.set_as(at, g.block, s, by);
        let missing = if free || need.is_empty() { BTreeMap::new() } else { self.missing(i, need, &[at]) };
        if missing.is_empty() {
            self.plan_done(i, "Settings pasted", &line);
        } else {
            self.plan_says(i, "Pasted, but it waits", &format!("Missing: {}", short(&missing)));
        }
    }

    /// Client i's orders took work for `n` cells.
    fn worked(&mut self, i: usize, n: usize) {
        let h = self.bots.marks.hands.entry(self.clients[i].player.id).or_default();
        h.until = h.until.max(self.tick as f64) + n as f64 / PACE;
    }

    /// The box between two corners client i named, if it may: its low and its high corner.
    fn plan_box(&mut self, i: usize, a: Block, b: Block) -> Option<(Block, Block)> {
        // (one of the two is where it stands and looks: the other was marked on the way)
        let near = self.may_plan(i, a, blueprint::REACH) || self.may_plan(i, b, blueprint::REACH);
        if !near || !self.exists(a) || !self.exists(b) || (a.body, a.face) != (b.body, b.face) || self.clients[i].busy(self.tick, 4) {
            return None;
        }
        let (lo, hi) = (a.pos.min(b.pos), a.pos.max(b.pos));
        if (hi - lo).max_element() >= SIDE {
            self.plan_says(i, "Too big", &format!("At most {SIDE} blocks a side."));
            return None;
        }
        Some((Block { pos: lo, ..a }, Block { pos: hi, ..a }))
    }

    /// What is laid out from `lo` to `hi`.
    fn plans_between(&self, lo: Block, hi: Block) -> Vec<PileKey> {
        let (p, q) = (lo.pos, hi.pos);
        let row = |x: i32| ((lo.body, lo.face, x, p.y, p.z), (lo.body, lo.face, x, q.y, q.z));
        (p.x..=q.x).flat_map(|x| self.bots.plans.range(row(x).0..=row(x).1)).map(|e| *e.0).filter(|k| (p.z..=q.z).contains(&k.4)).collect()
    }

    /// What block `m` standing at `b` is set to.
    fn sets_at(&self, b: Block, m: u16) -> Option<Box<Sets>> {
        let k = key(b);
        let make = self.furnaces.get(&k).and_then(|f| f.choice.clone()).filter(|_| RECIPES.furnace(m).is_some_and(|f| f.assembles));
        let slots = self.chests.get(&k).map_or(&[][..], |v| v);
        let stacks = || slots.iter().enumerate().filter_map(|(k, s)| Some((k as u8, (*s)?)));
        let text = if blueprint::written(m) { stacks().filter(|s| engine::signs::is_text(&s.1)).map(|s| (s.0, s.1.payload)).collect() } else { self.labels.cells.get(&k).filter(|_| is_chest(m)).map_or(Vec::new(), |n| stores::letters(n)) };
        let n = blueprint::set_slots(m);
        let items = stacks().take_while(|s| (s.0 as usize) < n).filter(|s| !engine::signs::is_text(&s.1)).collect();
        let signal = engine::signal::of(m).map(|_| engine::signal::Signal::read(slots)).filter(|s| !s.is_default());
        let s = Sets { make, text, items, signal };
        (!s.none() && blueprint::sets_fit(m, &s)).then(|| Box::new(s))
    }

    /// What someone built in cell `b`, as a goal, also what no plan holds (gravel); nothing where only ground or nothing is.
    fn built_goal(&self, b: Block) -> Goal {
        match self.world.edit(b).filter(|m| *m != AIR) {
            Some(m) => Goal { block: robots::planned(m), sets: self.sets_at(b, m) },
            None => NOTHING,
        }
    }

    /// What cell `b` is to be: what is laid out there, else what stands.
    fn goal_of(&self, b: Block) -> Goal {
        let k = key(b);
        match self.bots.plans.get(&k) {
            Some(w) => {
                let sets = self.bots.marks.sets.get(&k).map(|s| s.1.clone());
                Goal { block: w.block, sets: sets.or_else(|| w.choice.clone().map(|c| Box::new(Sets { make: Some(c), ..Default::default() }))) }
            }
            None => self.built_goal(b),
        }
    }

    /// The pole lines strung or to be strung on any of `cells`.
    fn lines_on(&self, cells: &std::collections::HashSet<Block>) -> Vec<(Block, Block)> {
        let on = |l: &(Block, Block)| cells.contains(&l.0) || cells.contains(&l.1);
        self.span_list().into_iter().chain(self.bots.marks.lines.iter().map(|l| l.ends)).filter(on).collect()
    }

    /// What is built from `lo` to `hi`, and laid out there still to be built; None where there is nothing.
    pub(super) fn copied(&self, lo: Block, hi: Block) -> Option<Blueprint> {
        let mut all: BTreeMap<PileKey, Goal> = self.world.built_between(lo, hi).into_iter().filter(|c| robots::holds(robots::planned(c.1))).map(|(b, m)| (key(b), Goal { block: robots::planned(m), sets: self.sets_at(b, m) })).collect();
        for k in self.plans_between(lo, hi) {
            all.insert(k, self.goal_of(unkey(k)));
        }
        all.retain(|_, g| g.block != AIR);
        if all.is_empty() {
            return None;
        }
        let at: HashMap<Block, u32> = all.keys().enumerate().map(|(n, k)| (unkey(*k), n as u32)).collect();
        // (a switch is linked to what is copied with it: elsewhere something else stands there)
        for (k, g) in &mut all {
            let b = unkey(*k);
            if let Some(s) = g.sets.as_mut().and_then(|s| s.signal.as_mut()) {
                s.links.retain(|o| at.contains_key(&Block { pos: b.pos + *o, ..b }));
            }
        }
        let lines = self.span_list().into_iter().chain(self.bots.marks.lines.iter().map(|l| l.ends)).filter_map(|(a, b)| Some((*at.get(&a)?, *at.get(&b)?))).collect();
        let cells = all.into_iter().map(|(k, g)| Cell { at: (unkey(k).pos - lo.pos).to_array().map(|v| v as i16), block: g.block, sets: g.sets }).collect();
        let mut p = Blueprint::of("", cells, lines);
        p.name = blueprint::named(ITEMS.name(p.icon()));
        Some(p)
    }

    /// `cells` laid out for client i as their goals say, and `lines` strung once their poles stand. Where something else stands it stays, unless
    /// `force`: then it goes for it. shortcut: rock is never cleared for a blueprint, or robots would mine it by laying out over it.
    fn lay_cells(&mut self, i: usize, cells: Vec<(Block, Goal)>, lines: &[(Block, Block)], force: bool) -> Done {
        let by = if self.clients[i].creative { FREE } else { piles::mark_of(&self.clients[i].player.name).max(1) };
        self.worked(i, cells.len());
        let mut d = Done::default();
        let mut quick = Vec::new();
        for (b, mut g) in cells {
            if !self.avatar_reaches(i, b) {
                d.far += 1;
                continue;
            }
            if !self.exists(b) || self.world.closed_floor(b) {
                d.blocked += 1;
                continue;
            }
            let (k, was) = (key(b), self.world.block(b));
            let mut before = self.goal_of(b);
            // (a chest that stands keeps the name it has, by its cell, whatever chest comes there)
            if is_chest(was) && is_chest(g.block) {
                (g.sets, before.sets) = (g.sets.and_then(|s| s.unnamed()), before.sets.and_then(|s| s.unnamed()));
            }
            let built = self.world.edit(b).is_some_and(|m| m != AIR);
            if g.block == AIR {
                let ghost = self.bots.plans.get(&k).is_some_and(|w| w.block != AIR);
                self.bots.unplan(k);
                if built && !engine::cut::is(was) && BLOCKS.get(was).is_some_and(|d| d.below.is_none()) {
                    self.bots.plan(k, Want { block: AIR, choice: None });
                    quick.push(k);
                    d.clear += 1;
                } else if ghost {
                    d.dropped += 1;
                } else {
                    continue;
                }
                d.before.cells.push((b, before, AIR));
                continue;
            }
            if robots::planned(was) == g.block {
                // (it stands already: only what it is set to)
                let waited = self.bots.plans.contains_key(&k);
                self.bots.unplan(k);
                if before != g {
                    if let Some(s) = g.sets {
                        self.set_as(b, g.block, *s, by);
                    }
                    d.before.cells.push((b, before, g.block));
                }
                d.dropped += waited as usize;
                continue;
            }
            if !robots::holds(g.block) {
                // (gravel that stood here and is gone: no robot brings it back)
                continue;
            }
            if was != AIR {
                let row = BLOCKS.get(was);
                // (grass and flowers are in nobody's way)
                let weed = !built && row.is_some_and(|r| !r.solid);
                let rock = !built && row.is_none_or(|r| r.tool.as_deref() == Some("pick"));
                if !weed && (!force || rock || engine::cut::is(was)) {
                    d.blocked += 1;
                    continue;
                }
            }
            *d.need.entry(robots::made_of(g.block)).or_default() += 1;
            for (_, s) in g.sets.iter().flat_map(|s| &s.items) {
                *d.need.entry(s.item).or_default() += s.n as u32;
            }
            self.bots.plan(k, Want { block: g.block, choice: g.sets.as_ref().and_then(|s| s.make.clone()) });
            if was != AIR {
                self.bots.marks.over.insert(k);
            }
            if let Some(s) = g.sets {
                self.bots.marks.sets.insert(k, (g.block, s, by));
            }
            quick.push(k);
            d.laid.push(b);
            d.before.cells.push((b, before, g.block));
        }
        if !lines.is_empty() {
            let known: std::collections::HashSet<(Block, Block)> = self.bots.marks.lines.iter().map(|l| l.ends).collect();
            self.bots.marks.lines.extend(lines.iter().filter(|l| !known.contains(l)).map(|l| Line { ends: *l, by, tries: 0 }));
        }
        if by == FREE {
            // (what goes from the top, what comes from the bottom)
            quick.sort_by_key(|k| { let go = self.bots.plans[k].block == AIR; (!go, if go { -k.4 } else { k.4 }) });
            self.bots.marks.quick.extend(quick.into_iter().map(|k| (k, 0)));
        }
        d
    }

    /// Kept for client `id` to take back.
    fn keep_act(&mut self, id: u32, a: Act) {
        if a.cells.is_empty() {
            return;
        }
        let here: Vec<u32> = self.clients.iter().map(|c| c.player.id).collect();
        self.bots.marks.hands.retain(|h, _| here.contains(h) || *h == id);
        let h = self.bots.marks.hands.entry(id).or_default();
        h.redo.clear();
        push_act(&mut h.undo, a);
    }

    fn take_back(&mut self, i: usize, undo: bool) {
        let id = self.clients[i].player.id;
        let h = self.bots.marks.hands.entry(id).or_default();
        let Some(act) = (if undo { h.undo.pop() } else { h.redo.pop() }) else {
            return self.plan_says(i, if undo { "Nothing to undo" } else { "Nothing to redo" }, "");
        };
        let new = act.cells.iter().filter(|c| !self.bots.plans.contains_key(&key(c.0))).count();
        if self.laid_room(new).is_err() {
            let h = self.bots.marks.hands.entry(id).or_default();
            if undo { h.undo.push(act) } else { h.redo.push(act) }
            return self.plan_says(i, "Too much is laid out", "Let robots build some of it first.");
        }
        if act.cells.iter().any(|c| !self.avatar_reaches(i, c.0)) {
            let h = self.bots.marks.hands.entry(id).or_default();
            if undo { h.undo.push(act) } else { h.redo.push(act) }
            return self.plan_says(i, "Out of robot coverage", "Leave the drone, or fly nearer first");
        }
        // (a cell someone changed since is left as it is now)
        let cells: Vec<(Block, Goal)> = act.cells.into_iter().filter(|(b, _, to)| self.goal_of(*b).block == *to).map(|(b, g, _)| (b, g)).collect();
        let at: std::collections::HashSet<Block> = cells.iter().map(|c| c.0).collect();
        let lines = self.lines_on(&at);
        let mut d = self.lay_cells(i, cells, &act.lines, true);
        d.before.lines = lines;
        let n = d.before.cells.len();
        let h = self.bots.marks.hands.entry(id).or_default();
        push_act(if undo { &mut h.redo } else { &mut h.undo }, d.before);
        self.plan_done(i, &format!("{}: {n} blocks", if undo { "Undone" } else { "Redone" }), "");
    }

    /// All built or laid out from `lo` to `hi` to go; `copied`: only what the copy of it holds.
    fn clear_box(&mut self, i: usize, lo: Block, hi: Block, copied: bool) {
        let mut cells: BTreeSet<PileKey> = self.world.built_between(lo, hi).into_iter().filter(|c| c.1 != AIR && (!copied || robots::holds(robots::planned(c.1)))).map(|c| key(c.0)).collect();
        cells.extend(self.plans_between(lo, hi));
        // (ghosts let go make room)
        if self.laid_room(cells.iter().filter(|k| !self.bots.plans.contains_key(k)).count()).is_err() {
            return self.plan_says(i, "Too much is laid out", "Let robots build some of it first.");
        }
        let at: std::collections::HashSet<Block> = cells.iter().map(|k| unkey(*k)).collect();
        let lines = self.lines_on(&at);
        let mut d = self.lay_cells(i, cells.into_iter().map(|k| (unkey(k), NOTHING)).collect(), &[], true);
        d.before.lines = lines;
        let (n, dropped) = (d.clear, d.dropped);
        let line = self.unreached(i, d.before.cells.iter().map(|c| c.0));
        self.keep_act(self.clients[i].player.id, d.before);
        match (n, dropped) {
            (0, 0) => self.plan_says(i, "Nothing built there", ""),
            (0, _) => self.plan_done(i, &format!("{dropped} ghosts taken back"), ""),
            _ => self.plan_done(i, &format!("{n} blocks will be taken away"), line),
        }
    }

    /// What is built or laid out from `lo` to `hi` swapped for its better kind.
    fn upgrade_box(&mut self, i: usize, lo: Block, hi: Block, down: bool) {
        let mut cells: BTreeSet<PileKey> = self.world.built_between(lo, hi).into_iter().map(|c| key(c.0)).collect();
        cells.extend(self.plans_between(lo, hi));
        let goals: Vec<(Block, Goal)> = cells.into_iter().map(unkey).filter_map(|b| {
            let g = self.goal_of(b);
            Some((b, Goal { block: blueprint::better(g.block, down)?, ..g }))
        }).collect();
        if goals.is_empty() {
            return self.plan_says(i, if down { "Nothing here has a plainer kind" } else { "Nothing here has a better kind" }, "");
        }
        if self.laid_room(goals.len()).is_err() {
            return self.plan_says(i, "Too much is laid out", "Let robots build some of it first.");
        }
        let d = self.lay_cells(i, goals, &[], true);
        self.report(i, d, "to swap");
    }

    fn stamp(&mut self, i: usize, to: Block, turn: u8, flip: bool, lift: i32, force: bool) {
        // (or on the world ahead of the ship it flies, where it was scanned: `ahead`)
        if !self.may_plan(i, to, blueprint::REACH + 8.0) && !self.may_lay(i, to) || lift.unsigned_abs() > blueprint::LIFT as u32 {
            return;
        }
        let id = self.clients[i].player.id;
        let Some(p) = self.bots.marks.hands.get(&id).and_then(|h| h.print.as_ref()).map(|p| p.turned(turn, flip)) else { return };
        if self.laid_room(p.cells.len()).is_err() {
            return self.plan_says(i, "Too much is laid out", "Let robots build some of it first.");
        }
        let o = p.corner(to, lift);
        let lines: Vec<(Block, Block)> = p.lines.iter().map(|l| (Blueprint::place(o, &p.cells[l.0 as usize]), Blueprint::place(o, &p.cells[l.1 as usize]))).collect();
        let cells = p.cells.into_iter().map(|c| (Blueprint::place(o, &c), Goal { block: c.block, sets: c.sets })).collect();
        let mut d = self.lay_cells(i, cells, &lines, force);
        if let Some(coil) = ITEMS.named(engine::power::COIL).filter(|_| !lines.is_empty() && !d.laid.is_empty()) {
            *d.need.entry(coil).or_default() += lines.len() as u32;
        }
        self.report(i, d, "laid out");
    }

    /// Tells client i what came of what it laid out, and keeps it to be taken back.
    fn report(&mut self, i: usize, d: Done, what: &str) {
        let (n, blocked, far) = (d.laid.len(), d.blocked, d.far);
        let missing = if self.clients[i].creative { BTreeMap::new() } else { self.missing(i, d.need, &d.laid) };
        let line = if far > 0 {
            format!("{far} are out of robot coverage.")
        } else if blocked > 0 {
            format!("{blocked} in the way. Shift+click builds over them.")
        } else if !missing.is_empty() {
            format!("Missing: {}", short(&missing))
        } else {
            self.unreached(i, d.laid.iter().copied()).to_string()
        };
        // (a single ghost that went down is seen: nothing is said)
        if n == 1 && (blocked > 0 || missing.is_empty()) && what == "laid out" {
        } else if n == 0 && far > 0 {
            self.plan_says(i, "Out of robot coverage", "Build a robot station nearer first");
        } else if n == 0 && blocked > 0 {
            self.plan_says(i, "Something is in the way", "Shift+click builds over it. Rock has to be dug.");
        } else if n == 0 {
            self.plan_says(i, "It stands there already", "");
        } else {
            self.plan_done(i, &format!("{n} blocks {what}"), &line);
        }
        self.keep_act(self.clients[i].player.id, d.before);
    }

    /// What to know when no robot comes to some of `cells`.
    fn unreached(&mut self, i: usize, cells: impl Iterator<Item = Block>) -> &'static str {
        if self.clients[i].creative {
            return "";
        }
        self.robot_nets();
        // (a big one's far ends count too, by every so many)
        let cells: Vec<Block> = cells.collect();
        let step = cells.len() / 256 + 1;
        let out = cells.iter().step_by(step).filter(|b| self.net_of(**b).is_none()).count();
        match out {
            0 => "",
            n if n == cells.len().div_ceil(step) => "No robot comes here. Build it by hand.",
            _ => "Some of it is out of reach of robots.",
        }
    }

    /// What of `need` neither the robots' chests in reach of `cells` nor client i's own slots, when they are there themselves, hold.
    fn missing(&mut self, i: usize, mut need: BTreeMap<u16, u32>, cells: &[Block]) -> BTreeMap<u16, u32> {
        self.robot_nets();
        let mut chests: BTreeSet<PileKey> = BTreeSet::new();
        for b in cells.iter().step_by(cells.len() / 64 + 1) {
            chests.extend(self.chests_for(*b).into_iter().map(key));
        }
        for s in chests.iter().filter_map(|k| self.chests.get(k)).flatten().flatten() {
            if let Some(n) = need.get_mut(&s.item) {
                *n = n.saturating_sub(s.n as u32);
            }
        }
        // (and what lies in the ship it flies comes along)
        let hold = self.ships.iter().filter(|s| s.pilot == Some(self.clients[i].player.id)).flat_map(|s| &s.chests);
        for s in hold.flat_map(|c| &c.1).flatten() {
            if let Some(n) = need.get_mut(&s.item) {
                *n = n.saturating_sub(s.n as u32);
            }
        }
        // (who looks through a camera drone has their pack far away)
        if self.clients[i].drone.is_none() {
            for (item, n) in &mut need {
                *n = n.saturating_sub(items::count(&self.clients[i].slots, *item));
            }
        }
        need.retain(|_, n| *n > 0);
        need
    }

    /// The chests robots take from for cell `b`.
    fn chests_for(&self, b: Block) -> Vec<Block> {
        self.net_of(b).map_or(Vec::new(), |n| n.chests.iter().filter(|c| c.2 != Chest::Request).map(|c| c.0).collect())
    }

    /// The ghost at `b` built by client i's own hands, out of its slots.
    fn fill_ghost(&mut self, i: usize, b: Block, changed: &mut Vec<(Block, u16)>) {
        let Some(w) = self.bots.plans.get(&key(b)).cloned().filter(|w| w.block != AIR) else { return };
        if !self.may_plan(i, b, REACH) {
            return;
        }
        let (item, free) = (robots::made_of(w.block), self.clients[i].creative);
        if !free && items::count(&self.clients[i].slots, item) == 0 {
            if !self.clients[i].busy(self.tick, TICK_HZ as u64) {
                self.plan_says(i, &format!("No {} with you", ITEMS.name(item)), "Robots can bring it, or make one.");
            }
            return;
        }
        // (what the ground holds is dug, not swapped away)
        let was = self.world.block(b);
        if was != AIR && BLOCKS.get(was).is_some_and(|d| d.solid) && !self.world.edit(b).is_some_and(robots::holds) {
            return;
        }
        let Some(got) = self.build_at(b, w.block, free, changed) else { return };
        self.tallied(i, |t| t.placed += 1);
        let c = &mut self.clients[i];
        if !free {
            items::take(&mut c.slots, item, 1);
            *self.item_made.entry(item).or_default() -= 1;
        }
        let over: Vec<Stack> = got.into_iter().filter_map(|s| Some(items::give(&mut c.slots, s)).filter(|n| *n > 0).map(|n| Stack { n, ..s })).collect();
        c.inv_dirty = true;
        c.swing = c.swing.wrapping_add(1);
        if !over.is_empty() {
            self.lay(b, over, (0, 0));
        }
    }

    /// Whether block `m` can take the place of what stands in cell `b`.
    pub(super) fn can_swap(&mut self, b: Block, m: u16) -> bool {
        let was = self.world.block(b);
        if was == AIR {
            return self.can_set(b, m);
        }
        if self.pipes_join_badly(&[(b, m)]) {
            return false;
        }
        let halves = [was, m].iter().any(|m| BLOCKS.get(*m).is_some_and(|d| d.above.is_some() || d.below.is_some()));
        let w = &self.world;
        if w.closed_floor(b) || !halves && engine::fall::hangs_unheld(w, b, m) || engine::lines::pole(m) && self.holds_anyone(&engine::lines::pole_pieces(w, b)) {
            return false;
        }
        let w = &self.world;
        let stood_on = !BLOCKS.solid(was) && BLOCKS.solid(m) && self.clients.iter().any(|c| !c.spectator && phys::holds(w, &c.phys, b));
        !stood_on
    }

    /// Block `m` set in cell `b`, in the place of what stands there: what that gives back (nothing with `free`), or None when it cannot go there now.
    /// The one that goes in is the caller's to pay for.
    pub(super) fn build_at(&mut self, b: Block, m: u16, free: bool, changed: &mut Vec<(Block, u16)>) -> Option<Vec<Stack>> {
        let was = self.world.block(b);
        if was == AIR {
            if !self.can_set(b, m) {
                return None;
            }
            self.robot_sets(b, m, changed);
            return Some(Vec::new());
        }
        if !self.can_swap(b, m) {
            return None;
        }
        let got = if free { Vec::new() } else { self.robot_gets(b, was) };
        // (what it holds stays only in a block of the same kind; else it is laid down first, as from any that is broken, and the ghost waits a tick)
        let holds = self.furnaces.contains_key(&key(b)) || self.chests.get(&key(b)).is_some_and(|v| v.iter().flatten().any(|s| !engine::signs::is_text(s)));
        let spills = holds && !blueprint::akin(was, m);
        if spills || [was, m].iter().any(|m| BLOCKS.get(*m).is_some_and(|d| d.above.is_some() || d.below.is_some())) {
            // (two cells: the old goes first. What finds no room then waits as a ghost)
            self.robot_puts(b, AIR, changed);
            if spills || !self.can_set(b, m) {
                // (the one that was to go in goes back with what stood there: the caller has paid for it)
                let mut got = got;
                if !free {
                    *self.item_made.entry(robots::made_of(m)).or_default() += 1;
                    got.push(Stack::new(robots::made_of(m), 1));
                }
                return Some(got);
            }
        }
        self.robot_sets(b, m, changed);
        Some(got)
    }

    /// Block `m`, standing at `b`, set to `s`; the things in it are owed, `by` whose pack.
    fn set_as(&mut self, b: Block, m: u16, s: Sets, by: u64) {
        let k = key(b);
        if let Some(c) = s.make.filter(|_| RECIPES.furnace(m).is_some_and(|d| d.assembles)) {
            if let Some(c) = Some(RECIPES.choice_now(c)).filter(|c| RECIPES.assembly.contains_key(c)) {
                self.furnaces.entry(k).or_default().choice = Some(c);
            }
        }
        if is_chest(m) {
            let name = stores::spelt(&s.text);
            if !name.is_empty() {
                self.labels.cells.insert(k, name);
            }
        } else if !s.text.is_empty() {
            let item = self.world.block(b);
            let v = self.chests.entry(k).or_insert_with(|| vec![None; items::CHEST_SLOTS]);
            for (j, payload) in s.text {
                if let Some(slot) = v.get_mut(j as usize).filter(|s| s.is_none_or(|s| engine::signs::is_text(&s))) {
                    *slot = Some(Stack { item, n: 1, payload });
                }
            }
            self.piles_changed.push(b);
        }
        if let Some(g) = s.signal.filter(|_| engine::signal::of(m).is_some()) {
            self.chests.insert(k, g.slots());
            self.piles_changed.push(b);
        }
        if !s.items.is_empty() {
            self.bots.marks.owed.insert(k, (m, s.items, by));
        }
    }

    /// The ghosts' tick: those of players in creative built, what is built set as it was copied, what is owed paid.
    pub(super) fn blueprints(&mut self, changed: &mut Vec<(Block, u16)>) {
        let mut again = Vec::new();
        for _ in 0..QUICK {
            let Some((k, tries)) = self.bots.marks.quick.pop_front() else { break };
            let Some(want) = self.bots.plans.get(&k).map(|w| w.block) else { continue };
            let b = unkey(k);
            if want == AIR {
                self.robot_sets(b, AIR, changed);
            } else if self.world.block(b) == AIR || self.bots.marks.over.contains(&k) {
                self.build_at(b, want, true, changed);
                // (no room now, or what stood there goes first)
                if tries < TRIES && self.bots.plans.contains_key(&k) {
                    again.push((k, tries + 1));
                }
            }
        }
        self.bots.marks.quick.extend(again);
        for k in std::mem::take(&mut self.bots.marks.done) {
            if self.bots.plans.contains_key(&k) {
                continue;
            }
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) {
                self.bots.marks.done.push(k);
                continue;
            }
            if let Some((m, s, by)) = self.bots.marks.sets.remove(&k) {
                if robots::planned(self.world.block(b)) == m {
                    self.set_as(b, m, *s, by);
                }
            }
        }
        if self.tick.is_multiple_of(TICK_HZ as u64 / 2) {
            self.pay_owed();
            self.string_lines();
        }
    }

    /// The things that say what a sorter, a switch or a request chest is for, out of the robots' chests or the pack of who asked, while near.
    fn pay_owed(&mut self) {
        if self.bots.marks.owed.is_empty() {
            return;
        }
        self.robot_nets();
        let n = self.bots.marks.owed.len();
        // (others each time, where there are many)
        let first = (self.tick / 10) as usize * PAID % n;
        let keys: Vec<PileKey> = self.bots.marks.owed.keys().copied().cycle().skip(first).take(n.min(PAID)).collect();
        for k in keys {
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            let Some((m, mut left, by)) = self.bots.marks.owed.remove(&k) else { continue };
            if robots::planned(self.world.block(b)) != m {
                continue;
            }
            left.retain(|&(j, s)| {
                let open = self.chests.get(&k).and_then(|v| v.get(j as usize).copied()).flatten().is_none();
                if !open {
                    return false;
                }
                let got = if by == FREE { *self.item_made.entry(s.item).or_default() += s.n as i64; Some(s) } else { self.one_of(b, s, by) };
                let Some(got) = got else { return true };
                self.chests.entry(k).or_insert_with(|| vec![None; items::CHEST_SLOTS])[j as usize] = Some(got);
                self.piles_changed.push(b);
                got.n < s.n
            });
            if !left.is_empty() {
                self.bots.marks.owed.insert(k, (m, left, by));
            }
        }
    }

    /// `s` taken for cell `b` out of a robots' chest, or the slots of `by`, while near.
    fn one_of(&mut self, b: Block, s: Stack, by: u64) -> Option<Stack> {
        for c in self.chests_for(b) {
            if let Some(got) = self.robot_takes(c, s, s.n) {
                return Some(got);
            }
        }
        let p = self.world.block_centre(b);
        let c = self.clients.iter_mut().find(|c| !c.spectator && c.vitals.dead.is_none() && c.phys.pos.distance(p) <= REACH && piles::mark_of(&c.player.name).max(1) == by)?;
        // (one stack that is the very same: a full can is not an empty one)
        let slot = c.slots.iter_mut().find(|t| t.is_some_and(|t| t.item == s.item && t.payload == s.payload && t.n >= s.n))?;
        *slot = slot.map(|t| Stack { n: t.n - s.n, ..t }).filter(|t| t.n > 0);
        c.inv_dirty = true;
        Some(s)
    }

    /// The pole lines whose poles both stand.
    fn string_lines(&mut self) {
        let lines = std::mem::take(&mut self.bots.marks.lines);
        if lines.is_empty() {
            return;
        }
        self.robot_nets();
        let strung: std::collections::HashSet<(Block, Block)> = self.span_list().into_iter().flat_map(|l| [l, (l.1, l.0)]).collect();
        // (those looked at now go behind the rest, so none waits for ever)
        let (mut wait, mut seen) = (Vec::new(), Vec::new());
        let (mut tried, mut strung_any) = (0, false);
        for l in lines {
            let (a, b) = l.ends;
            if tried >= PAID || !self.world.loaded(a.body as usize) {
                wait.push(l);
                continue;
            }
            let ends = [a, b].map(|p| (engine::power::is_pole(self.world.block(p)), self.bots.plans.get(&key(p)).map(|w| engine::power::is_pole(w.block))));
            // (gone, or strung by hand meanwhile)
            if strung.contains(&(a, b)) || ends.iter().any(|(stands, laid)| laid.map_or(!stands, |pole| !pole)) {
                continue;
            }
            if ends.iter().any(|e| !e.0 || e.1.is_some()) {
                wait.push(l);
                continue;
            }
            tried += 1;
            let Some(coil) = ITEMS.named(engine::power::COIL) else { continue };
            if self.span_fits(a, b).is_err() {
                // (someone stands in it, a wall still to go: two minutes)
                if l.tries < 240 {
                    seen.push(Line { tries: l.tries + 1, ..l });
                }
                continue;
            }
            if l.by != FREE {
                if self.one_of(a, Stack::new(coil, 1), l.by).is_none() {
                    seen.push(l);
                    continue;
                }
                *self.item_made.entry(coil).or_default() -= 1;
            }
            self.elec.spans.insert((key(a).min(key(b)), key(a).max(key(b))));
            strung_any = true;
        }
        self.bots.marks.lines = wait;
        self.bots.marks.lines.extend(seen);
        if strung_any {
            self.spans_changed();
        }
    }
}

/// Kept as the newest of `v`, the oldest let go past the limits.
fn push_act(v: &mut Vec<Act>, a: Act) {
    if a.cells.is_empty() {
        return;
    }
    v.push(a);
    while v.len() > 1 && (v.len() > ACTS || v.iter().map(|a| a.cells.len()).sum::<usize>() > ACTS_CELLS) {
        v.remove(0);
    }
}
