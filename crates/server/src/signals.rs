//! Server: simple signals ([draft], `engine::signal`): once a second each automatic switch looks at what it hangs on and opens or closes. Closed it is
//! a wire, as it was; open, what it is linked to stands still too, wire or not (`Signals::held`, asked where machines draw, shafts turn, belts load and
//! gantries launch). Hung on a launch gantry it also keeps the rocket there until its cargo is complete, and lets it go then.
use super::*;
use std::collections::HashSet;
use engine::furnace::OUTS;
use engine::power::{Kind, MACHINES};
use engine::recipes::RECIPES;
use engine::signal::{self, Ask, Signal, Told};

/// The shares of a battery's charge at which it counts as empty and as full.
const LOW: f64 = 0.2;
const HIGH: f64 = 0.9;
/// How near a player stands to a switch to set it: as far as its links reach, for they are made at the machines.
const SET_M: f64 = 1.8 * signal::FAR as f64;
/// Each machine is looked at for a roof once in this many seconds of a dust storm.
const JAM_SHARES: i32 = 5;
/// The kinds of thing offered to pick from.
const HAS: usize = items::CHEST_SLOTS;

/// What the switches say, looked over once a second; not saved (the settings are, under each switch).
#[derive(Default)]
pub(super) struct Signals {
    /// What stands still because an open switch is linked to it.
    pub held: HashSet<PileKey>,
    /// What stands still because a dust storm jams it (`jammed_now`).
    jammed: HashSet<PileKey>,
    /// What the clients were last told stands still (`Server::still`).
    told: HashSet<PileKey>,
    /// What the switches on a launch gantry count, by the gantry: one that counts nothing leaves its rockets alone.
    cargo: HashMap<PileKey, Vec<Signal>>,
}

/// What a switch hangs on.
enum Watched {
    /// The share of what it waits for that is there.
    Goods(f64),
    Battery(f64),
    /// A dial, and whether its rule holds.
    Dial(bool),
    Nothing,
}

/// The share there of what `set` counts in `slots`, of the kind with the least; of a machine (`furnace`) what comes out of it, not what waits in it.
pub(super) fn counted(set: &Signal, slots: &[Slot], furnace: bool) -> f64 {
    let there = |item: u16| slots.iter().enumerate().filter(|(k, _)| !furnace || OUTS.contains(k)).filter_map(|(_, s)| s.filter(|s| s.item == item)).map(|s| s.n as u32).sum::<u32>();
    set.goods.iter().map(|&(item, n)| there(item) as f64 / (n as f64 * ITEMS.stack(item) as f64)).fold(f64::MAX, f64::min)
}

/// The step from a switch `m` to the cell at its back, which it hangs on.
pub(super) fn back_step(m: u16) -> glam::IVec3 {
    let t = engine::edit::TURNS[BLOCKS.get(m).map_or(0, |d| d.turn as usize) % 4];
    glam::IVec3::new(t[0], t[1], 0)
}

impl Server {
    /// Whether a signal tells the machine, belt, funnel or gantry at `k` to stand still, or a dust storm jams it, or acid stopped it.
    pub(super) fn told_to_wait(&self, k: PileKey) -> bool {
        !self.signals.held.is_empty() && self.signals.held.contains(&k) || self.jammed(k) || !self.acid.eaten.is_empty() && self.acid.eaten.contains(&k)
    }

    /// All that stands still for a switch, dust or acid, for the clients' lamps.
    fn still(&self) -> HashSet<PileKey> {
        self.signals.held.iter().chain(&self.signals.jammed).chain(&self.acid.eaten).copied().collect()
    }

    /// Whether a dust storm jams the machine at `k`.
    pub(super) fn jammed(&self, k: PileKey) -> bool {
        !self.signals.jammed.is_empty() && self.signals.jammed.contains(&k)
    }

    /// The machines a dust storm jams now, on each world loaded (`factory::outdoors`, `duststorm::roofed`): one in `JAM_SHARES` of them is looked at anew each
    /// second, so a great factory costs the tick little and stops machine by machine; the rest stay as they were.
    fn jammed_now(&self) -> HashSet<PileKey> {
        let blows = |b: usize| self.world.loaded(b) && engine::duststorm::jams(&self.world, b, self.world.time);
        let mut out = HashSet::new();
        for b in (0..self.world.bodies.len()).filter(|&b| blows(b)) {
            let (lo, hi) = ((b as u16, 0, i32::MIN, i32::MIN, i32::MIN), (b as u16, u8::MAX, i32::MAX, i32::MAX, i32::MAX));
            // (cables, by the thousand, are told by their row)
            let wired = self.elec.machines.range(lo..=hi).filter(|m| super::factory::outdoors(*m.1)).map(|m| *m.0);
            for k in wired.chain(self.shafts.cells().filter(|k| k.0 == b as u16)) {
                let turn = (k.2 + 3 * k.3 + 7 * k.4).rem_euclid(JAM_SHARES) as u64 == self.tick / TICK_HZ as u64 % JAM_SHARES as u64;
                let at = unkey(k);
                if if turn { super::factory::outdoors(self.world.block(at)) && !engine::duststorm::roofed(&self.world, at) } else { self.jammed(k) } {
                    out.insert(k);
                }
            }
        }
        out
    }

    /// The cell a link goes to for the block at `b`: a multiblock's heart, a run of elevators' foot.
    fn link_to(&self, b: Block) -> Block {
        let b = engine::multiblocks::of(&self.world, b).unwrap_or(b);
        if goods::is_elevator(self.world.block(b)) { self.elevator_run(b).0 } else { b }
    }

    /// What the switch at `b` hangs on: the cell at its back.
    fn signal_back(&self, b: Block) -> Block {
        let c = Block { pos: b.pos + back_step(self.world.block(b)), ..b };
        engine::multiblocks::of(&self.world, c).unwrap_or(c)
    }

    pub(super) fn signal_at(&self, b: Block) -> Signal {
        self.chests.get(&key(b)).map_or_else(Signal::default, |s| Signal::read(s))
    }

    /// How much of what `set` waits for is in the holder at `back`: of the kinds it counts the one with the least there; with none, how full the
    /// holder is, a gantry by a rocket's full load.
    fn waits_on(&self, back: Block, set: &Signal) -> Watched {
        let m = self.world.block(back);
        if let Some(holds) = self.dial_holds(back) {
            return Watched::Dial(holds);
        }
        if let Some(Kind::Store { capacity, .. }) = MACHINES.of(m).map(|r| r.kind) {
            return Watched::Battery(self.elec.stored.get(&key(back)).copied().unwrap_or(0.0) / capacity);
        }
        let furnace = RECIPES.furnace(m).is_some();
        if !furnace && !self.chest_at(back) {
            return Watched::Nothing;
        }
        let slots: &[Slot] = if furnace { self.furnaces.get(&key(back)).map_or(&[], |f| &f.slots) } else { self.chests.get(&key(back)).map_or(&[], |v| v) };
        let full = if !set.goods.is_empty() {
            counted(set, slots, furnace)
        } else if goods::is_silo(m) {
            slots.first().copied().flatten().map_or(0.0, |s| s.n as f64 / goods::SILO as f64)
        } else if furnace {
            OUTS.iter().filter_map(|&k| slots.get(k).copied().flatten()).map(|s| s.n as f64 / ITEMS.stack(s.item) as f64).fold(0.0, f64::max)
        } else if let Some((has, most)) = self.gantry_full(back) {
            has as f64 / most as f64
        } else {
            slots.iter().flatten().count() as f64 / items::CHEST_SLOTS as f64
        };
        Watched::Goods(full.min(1.0))
    }

    /// Whether a switch hanging on `back`, closed or not (`on`), is closed now. A battery is full at nine tenths and empty at a fifth; on a dial with a rule
    /// (ADR 0615, `dials`) it is closed while that holds, or else while it does not.
    /// None: it watches nothing, and holds nothing.
    fn signal_wants(&self, back: Block, set: &Signal, on: bool) -> Option<bool> {
        Some(match self.waits_on(back, set) {
            Watched::Nothing => return None,
            Watched::Dial(holds) => holds != set.starts,
            Watched::Battery(c) if set.starts => if on { c > LOW } else { c >= HIGH },
            Watched::Battery(c) => if on { c < HIGH } else { c <= LOW },
            // (what feeds a gantry its cargo may bring its propellant too: it is stopped with nothing else lacking)
            Watched::Goods(full) => set.runs(full, on) || on && !set.starts && space::is_gantry(self.world.block(back)) && self.gantry_lacks(back),
        })
    }

    /// Once a second each automatic switch opens or closes by what it hangs on: an edit; and what the open ones hold is gathered anew.
    pub(super) fn auto_switches(&mut self, changed: &mut Vec<(Block, u16)>) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let jammed = self.jammed_now();
        if self.autos.is_empty() && self.signals.held.is_empty() && self.signals.cargo.is_empty() && self.signals.jammed.is_empty() && jammed.is_empty() && self.acid.eaten.is_empty() && self.signals.told.is_empty() {
            return;
        }
        let was = std::mem::take(&mut self.signals);
        let before = was.told;
        let mut now = Signals { jammed, ..Signals::default() };
        let (on_id, off_id) = (BLOCKS.id("automatic switch"), BLOCKS.id("automatic switch off"));
        for k in self.autos.iter().copied().collect::<Vec<_>>() {
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            let m = self.world.block(b);
            let Some(on) = signal::of(m) else {
                self.autos.remove(&k);
                continue;
            };
            let set = self.signal_at(b);
            let back = self.signal_back(b);
            let wants = self.signal_wants(back, &set, on);
            if wants.is_some_and(|w| w != on) {
                let to = m - if on { on_id } else { off_id } + if on { off_id } else { on_id };
                self.world.set_block(b, to);
                changed.push((b, to));
            }
            if wants == Some(false) {
                now.held.extend(set.links.iter().map(|o| Block { pos: b.pos + *o, ..b }).filter(|c| self.exists(*c)).map(key));
            }
            if !set.goods.is_empty() && space::is_gantry(self.world.block(back)) {
                now.cargo.entry(key(back)).or_default().push(set);
            }
        }
        // (a machine's look says why it stands: told as it changes)
        self.signals = now;
        let still = self.still();
        let mut news: Vec<(Block, bool)> = still.difference(&before).map(|k| (unkey(*k), true)).chain(before.difference(&still).map(|k| (unkey(*k), false))).collect();
        self.signals.told = still;
        if !news.is_empty() {
            news.sort_unstable_by_key(|n| key(n.0));
            self.clients.iter().for_each(|c| drop(c.link.send(ToClient::Held(news.clone()))));
        }
        for i in 0..self.clients.len() {
            self.tell_signal(i, None);
        }
    }

    /// What stands still by a signal now, for one who joins.
    pub(super) fn held_told(&self) -> Option<ToClient> {
        let mut all: Vec<(Block, bool)> = self.signals.told.iter().map(|k| (unkey(*k), true)).collect();
        all.sort_unstable_by_key(|n| key(n.0));
        (!all.is_empty()).then_some(ToClient::Held(all))
    }

    /// Client i's place button on the switch at `at`: its page opens.
    pub(super) fn use_signal(&mut self, i: usize, at: Block) {
        self.clients[i].signal = Some((at, None));
        self.tell_signal(i, Some(true));
    }

    /// Client i told of the switch whose page it last opened, if anything changed or `anew` (whether its page opens); one gone or far off is let go.
    fn tell_signal(&mut self, i: usize, anew: Option<bool>) {
        let c = &self.clients[i];
        let Some((at, _)) = c.signal else { return };
        if signal::of(self.world.block(at)).is_none() || self.world.block_centre(at).distance(c.phys.pos) > SET_M {
            self.clients[i].signal = None;
            return;
        }
        let (set, back) = (self.signal_at(at), self.signal_back(at));
        let m = self.world.block(back);
        let (on, full) = match self.waits_on(back, &set) {
            Watched::Nothing => (AIR, 0.0),
            Watched::Goods(f) | Watched::Battery(f) => (BLOCKS.get(m).map_or(m, |d| d.upright()), f),
            Watched::Dial(holds) => (BLOCKS.get(m).map_or(m, |d| d.upright()), holds as u8 as f64),
        };
        let slots: Vec<Slot> = if RECIPES.furnace(m).is_some() { self.furnaces.get(&key(back)).map_or(Vec::new(), |f| OUTS.iter().filter_map(|&k| f.slots.get(k).copied()).collect()) } else { self.chests.get(&key(back)).cloned().unwrap_or_default() };
        // (a gauge's rule kept under it is no thing to count)
        let mut has: Vec<u16> = slots.iter().flatten().filter(|s| !engine::signs::is_text(s)).map(|s| s.item).collect();
        has.sort_unstable();
        has.dedup();
        let gantry = space::is_gantry(m);
        has.retain(|i| !set.goods.iter().any(|g| g.0 == *i) && !(gantry && engine::orbit::launch_part(*i)));
        has.truncate(HAS);
        let told = Told { at, on, set, full: (full * 100.0).floor() as f32 / 100.0, runs: signal::of(self.world.block(at)) == Some(true), has, opens: false };
        let c = &mut self.clients[i];
        if anew.is_some() || c.signal.as_ref().is_none_or(|s| s.1.as_ref() != Some(&told)) {
            c.link.send(ToClient::Signal(Told { opens: anew == Some(true), ..told.clone() }));
            c.signal = Some((at, Some(told)));
        }
    }

    /// Client i sets the switch at `at` (`ToServer::Signal`).
    pub(super) fn set_signal(&mut self, i: usize, at: Block, ask: Ask) {
        let pos = self.clients[i].phys.pos;
        let c = &self.clients[i];
        if !self.exists(at) || c.vitals.dead.is_some() || c.spectator || signal::of(self.world.block(at)).is_none() || self.world.block_centre(at).distance(pos) > SET_M || self.clients[i].busy(self.tick, 2) {
            return;
        }
        if !self.avatar_reaches(i, at) {
            return self.out_of_reach(i);
        }
        let mut set = self.signal_at(at);
        // (why not: what is the matter, and what to do about it)
        let mut say: Option<(&str, String)> = None;
        match ask {
            Ask::Starts(on) => set.starts = on,
            Ask::Count(item, n) => {
                if !ITEMS.known(item) {
                    return;
                }
                let gantry = space::is_gantry(self.world.block(self.signal_back(at)));
                let most = self.chests.get(&key(self.signal_back(at))).map_or(engine::orbit::POD, |v| space::pod_on(v));
                let mut new = set.clone();
                let sum = |s: &Signal| s.goods.iter().map(|g| g.1 as usize).sum::<usize>();
                if gantry && n > 0 && engine::orbit::launch_part(item) {
                    say = Some(("That is no cargo", "The rocket's own parts and propellant go in anyway".into()));
                } else if !new.count(item, n) {
                    say = Some(("The switch counts enough", format!("{} kinds of thing at most: take one off first", signal::GOODS)));
                } else if gantry && sum(&new) > most.max(sum(&set)) {
                    say = Some(("Too much for one supply pod", format!("It carries {most} stacks: count fewer")));
                } else {
                    set = new;
                }
            }
            Ask::Unlink => set.links.clear(),
            Ask::Link(to) => {
                if !self.exists(to) || self.world.block_centre(to).distance(pos) > items::BENCH_REACH + 2.0 {
                    return;
                }
                if !self.avatar_reaches(i, to) {
                    return self.out_of_reach(i);
                }
                let to = self.link_to(to);
                let m = self.world.block(to);
                let step = to.pos - at.pos;
                if (to.body, to.face) == (at.body, at.face) && set.links.contains(&step) {
                    set.links.retain(|o| *o != step);
                } else if to == self.signal_back(at) && space::is_gantry(m) {
                    // (it would keep the rocket there once its cargo is complete)
                    say = Some(("Its rocket waits already", "Pick its cargo on the switch's page".into()));
                } else if !signal::stops(m) {
                    let fire = RECIPES.furnace(m).is_some_and(|d| !d.powered && !d.driven && !d.generates);
                    say = Some(if fire { ("A fire cannot be stopped", "Link the belt or funnel that feeds it".into()) } else { ("A switch cannot stop this", "Link a machine, a belt, a funnel or a launch gantry".into()) });
                } else if (to.body, to.face) != (at.body, at.face) || !signal::reaches(step) {
                    say = Some(("Too far from its switch", format!("Links reach {} m: hang a switch nearer", signal::FAR)));
                } else if !set.link(step) {
                    say = Some(("The switch has all its links", "Link the belt that feeds the rest instead".into()));
                }
            }
        }
        // (a real stack under it, a setting of before there were links, goes back to whoever changes that)
        let real: Vec<Stack> = self.chests.get(&key(at)).into_iter().flatten().flatten().filter(|s| !engine::signs::is_text(s)).copied().collect();
        if set.is_default() { self.chests.remove(&key(at)) } else { self.chests.insert(key(at), set.slots()) };
        self.piles_changed.push(at);
        for s in real {
            let over = items::give(&mut self.clients[i].slots, s);
            self.clients[i].inv_dirty = true;
            if over > 0 {
                self.lay(at, vec![Stack { n: over, ..s }], (0, 0));
            }
        }
        if let Some((what, line)) = say {
            self.clients[i].tell(engine::notice::Notice::new(engine::notice::Tone::Care, "signal", what, line));
        }
        self.clients[i].signal = Some((at, None));
        self.tell_signal(i, Some(false));
    }

    /// Whether every switch on the gantry at `b` that counts something sees that complete; None: none does, or what flies has no cargo.
    pub(super) fn cargo_complete(&self, b: Block, kind: engine::orbit::Does) -> Option<bool> {
        use engine::orbit::Does;
        self.signals.cargo.get(&key(b)).filter(|_| matches!(kind, Does::Supply | Does::Fuel)).map(|sets| sets.iter().all(|set| matches!(self.waits_on(b, set), Watched::Goods(f) if f >= 1.0)))
    }

    /// Why a signal keeps the rocket with payload `kind` on the gantry at `b`; None: it does not.
    pub(super) fn signal_lack(&self, b: Block, kind: engine::orbit::Does) -> Option<String> {
        if self.told_to_wait(key(b)) {
            return Some("A switch holds its rockets back".into());
        }
        if self.cargo_complete(b, kind)? {
            return None;
        }
        let slots = self.chests.get(&key(b)).map_or(&[][..], |v| v);
        let short: Vec<String> = self.signals.cargo[&key(b)].iter().flat_map(|s| &s.goods).filter_map(|&(item, n)| {
            let (has, want) = (slots.iter().flatten().filter(|s| s.item == item).map(|s| s.n as u32).sum::<u32>(), n as u32 * ITEMS.stack(item) as u32);
            (has < want).then(|| format!("{} {has} of {want}", ITEMS.name(item)))
        }).collect();
        Some(format!("The rest of its cargo: {}", short.join(", ")))
    }

    /// The most stacks of `item` belts bring to the gantry at `b`, where a switch there counts its cargo: none of what is not counted.
    pub(super) fn cargo_most(&self, b: PileKey, item: u16) -> Option<usize> {
        let sets = self.signals.cargo.get(&b).filter(|_| !engine::orbit::launch_part(item))?;
        Some(sets.iter().flat_map(|s| &s.goods).filter(|g| g.0 == item).map(|g| g.1 as usize).max().unwrap_or(0))
    }
}
