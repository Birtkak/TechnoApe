//! Server: the space elevator ([draft], `data/elevator.toml`, `engine::tether`): a megaproject in stages. Its anchor is a multiblock with a hold
//! (a chest any belt fills through any of its walls); it takes what its next stage asks out of the hold until the stage is up, each
//! stronger than the last, and works at the one it has all the while. Standing, it lifts what `pod pad`s ask for: a pad keeps one of each
//! thing put in it and asks for more of them. On its own body a pod falls to its pad from low on the tether; from the `escape` stages on
//! the far end slings pods to pads on other bodies, with no fuel. Each lift takes the real work of the climb, by wire. The cabin takes a
//! player up to the balance height and back.
//! The tether is kept by its anchor's cell: an anchor taken apart stops, and goes on where it was when it is whole again.
use engine::notice::{Notice, Tone};
use super::*;
use engine::pods::{self, Away, What};
use engine::tether::{self, Reach, Tether, RULES};

/// How long a pod is on its way, s ([draft], play times: the real way to another planet takes days of play): down to its own body, between
/// a planet and its moon or two moons of one, and to any other.
const DOWN_S: f64 = pods::CLIMB_S + pods::FALL_S;
const MOON_S: f64 = 8.0 * 60.0;
const FAR_S: f64 = 30.0 * 60.0;
/// The stacks of a thing a pad fills up to, less when it asks for many kinds (`asks`).
const ASKS: usize = 4;
/// How many pods' lifts its flywheels hold: it draws until they are full.
const HOLDS: f64 = 2.0;
/// The cabin's top speed and what it gains a second, m/s; how long it stands at the top, s; and how far off it a floating player is still
/// taken in, m.
const FAST: f64 = tether::CLIMBS;
const EASE: f64 = 6.0;
const STAYS_S: f64 = 120.0;
const NEAR_M: f64 = 8.0;
/// What a rider weighs, kg.
const RIDER_KG: f64 = 80.0;

/// An elevator as saved: its anchor's cell, the stages up, what of the next one's bill it has taken (in the bill's order), the energy in its
/// flywheels, J, and the seconds until its next pod may leave.
pub type SavedElevator = (Block, u8, Vec<u32>, f64, f64);
/// A pod under way: the pad it goes to, the seconds left and what it brings.
pub type Pod = (Block, f64, Vec<Stack>);
/// What a save keeps of the elevators.
pub type Saves = (Vec<SavedElevator>, Vec<Pod>);

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Elevator {
    pub(super) stage: u8,
    pub(super) got: Vec<u32>,
    pub(super) charge: f64,
    pub(super) wait: f64,
}

/// A cabin under way: whose, the anchor it is on, how high it is over the ground, how fast it goes (down below 0) and how long it has
/// stood at the top.
#[derive(Clone, Debug)]
pub(super) struct Ride {
    pub(super) rider: u32,
    at: Block,
    pub(super) up: f64,
    speed: f64,
    stood: Option<f64>,
    down: bool,
    /// Where its rider got in, and is let out.
    from: DVec3,
}

#[derive(Default)]
pub(super) struct Elevators {
    /// Every anchor ever built, by its heart's cell.
    pub(super) list: BTreeMap<PileKey, Elevator>,
    pub(super) pads: BTreeSet<PileKey>,
    pub(super) pods: Vec<Pod>,
    pub(super) rides: Vec<Ride>,
    /// The yards in orbit, by their anchor (`yard`).
    pub(super) yards: BTreeMap<PileKey, crate::yard::Yard>,
    /// What their cranes build (`cranes`).
    pub(super) cranes: BTreeMap<PileKey, crate::cranes::Cranes>,
    /// The ships of plans each yard remembers.
    pub(super) slips: BTreeMap<PileKey, Vec<crate::cranes::Slip>>,
    /// What the clients were last told of the tethers.
    told: Vec<tether::Hung>,
}

fn formed_console(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("elevator control desk"));
    m == *ID
}

fn formed_cabin(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("elevator cabin door"));
    m == *ID
}

fn pod_item() -> u16 {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| ITEMS.named("cargo pod").expect("cargo pod"));
    *ID
}

/// How long a pod from body `a` to body `b` is on its way, s.
fn trip(w: &World, a: u16, b: u16) -> f64 {
    let home = |i: u16| match w.bodies[i as usize].parent {
        engine::world::INERTIAL => i as usize,
        p => p,
    };
    if a == b {
        DOWN_S
    } else if home(a) == home(b) {
        MOON_S
    } else {
        FAR_S
    }
}

/// The things a pad with `slots` asks for and how many more of each: one of each kind in it is kept there to ask with, up to `ASKS` stacks a
/// kind, fewer when many kinds share its slots.
fn asks(slots: &[Slot]) -> Vec<(Stack, u32)> {
    let mut kinds: Vec<(Stack, u32)> = Vec::new();
    for s in slots.iter().flatten() {
        match kinds.iter_mut().find(|k| k.0.item == s.item && k.0.payload == s.payload) {
            Some(k) => k.1 += s.n as u32,
            None => kinds.push((*s, s.n as u32)),
        }
    }
    let each = ASKS.min(slots.len() / kinds.len().max(1)).max(1) as u32;
    kinds.into_iter().map(|(s, n)| (s, (each * ITEMS.stack(s.item) as u32).saturating_sub(n))).collect()
}

/// How far apart two anchors stand on one body, m: the longest yard and the porch, brought down to the ground, with room between.
const APART: f64 = 64.0;

impl Server {
    /// What the edits did to the anchors and the pads. An anchor gone is kept: its tether waits for it.
    pub(super) fn note_elevators(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            let k = key(b);
            if tether::is_pad(m) {
                self.lifters.pads.insert(k);
            } else {
                self.lifters.pads.remove(&k);
            }
            if tether::is_elevator(m) {
                self.lifters.list.entry(k).or_default();
            }
        }
    }

    pub(super) fn restore_elevators(&mut self, edits: &[(Block, u16)], saved: &Saves) {
        self.note_elevators(edits);
        for (b, stage, got, charge, wait) in &saved.0 {
            if self.exists(*b) && charge.is_finite() && wait.is_finite() {
                self.lifters.list.insert(key(*b), Elevator { stage: (*stage).min(RULES.stages.len() as u8), got: got.clone(), charge: charge.max(0.0), wait: wait.clamp(0.0, 3600.0) });
            }
        }
        self.lifters.pods = saved.1.iter().filter(|p| self.exists(p.0) && p.1.is_finite()).cloned().collect();
        // (seen again on their way: one for a yard's store has no fall)
        let falls = self.lifters.pods.iter().filter(|p| p.1 > 0.0 && self.lifters.pads.contains(&key(p.0)));
        let list: Vec<_> = falls.map(|p| (Away { what: What::Pod, from: None, pad: p.0, secs: p.1, left: p.1 }, self.tick + (p.1 * TICK_HZ) as u64)).collect();
        self.aways.list.extend(list);
    }

    pub(super) fn elevators_file(&self) -> Saves {
        // (an anchor nothing was brought to is found again from its block)
        let list = self.lifters.list.iter().filter(|e| *e.1 != Elevator::default());
        (list.map(|(k, e)| (unkey(*k), e.stage, e.got.clone(), e.charge, e.wait)).collect(), self.lifters.pods.clone())
    }

    /// The tether of the anchor at `b`, or why none can stand there.
    pub(super) fn stands(&self, b: Block) -> Result<Tether, String> {
        let t = Tether::of(&self.world, b.body as usize)?;
        let up = (self.world.block_centre(b) - self.world.bodies[b.body as usize].centre).normalize();
        let (deg, way) = tether::off(&self.world, b.body as usize, up);
        if deg <= RULES.latitude {
            // (the yards of two hang side by side only when their anchors stand apart; one that has its tether keeps it)
            let mid = self.world.block_centre(b);
            let risen = |k: &PileKey| self.lifters.list.get(k).is_some_and(|e| e.stage > 0);
            if !risen(&key(b)) && self.lifters.list.keys().any(|k| *k != key(b) && risen(k) && unkey(*k).body == b.body && self.world.block_centre(unkey(*k)).distance(mid) < APART) {
                return Err(format!("another elevator's yard hangs there: build at least {APART:.0} m from its anchor"));
            }
            return Ok(t);
        }
        // (which way that is by the sky: +z is north, east the way it turns)
        let north = (DVec3::Z - up * up.z).normalize_or_zero();
        let east = north.cross(up);
        let (n, e) = (way.dot(north), way.dot(east));
        let to = if n.abs() >= e.abs() { if n > 0.0 { "north" } else { "south" } } else if e > 0.0 { "east" } else { "west" };
        let far = (deg - RULES.latitude).to_radians() * t.radius;
        let what = if tether::foot(&self.world, b.body as usize).is_some() { "the middle of the side facing its planet" } else { "the equator" };
        Err(format!("a tether hangs over {what}: build at least {:.0} m further {to}", far.ceil()))
    }

    /// `/elevator [stage]`, creative's: the one on this body raised to that stage as if fed, or one built where a tether can hang; the asker stands in
    /// its yard. What to tell them.
    pub(super) fn elevator_command(&mut self, i: usize, stage: Option<&str>, changed: &mut Vec<(Block, u16)>) -> String {
        let most = RULES.stages.len() as u8;
        let Some(stage) = stage.map_or(Some(most), |s| s.parse::<u8>().ok()).filter(|n| (1..=most).contains(n)) else { return format!("usage: /elevator [1 to {most}]") };
        if !self.clients[i].creative || self.clients[i].vitals.dead.is_some() {
            return "an elevator out of nothing is creative's: /playmode creative first".into();
        }
        let p = self.clients[i].phys.pos;
        let body = self.world.near(p);
        let t = match Tether::of(&self.world, body) {
            Ok(t) => t,
            Err(e) => return e,
        };
        // (one dug away since, or where no tether can hang, is none; of several the nearest)
        let far = |b: &Block| self.world.block_centre(*b).distance(p);
        let old = self.lifters.list.keys().map(|k| unkey(*k)).filter(|b| b.body as usize == body && tether::is_elevator(self.world.block(*b)) && self.stands(*b).is_ok()).min_by(|a, b| far(a).total_cmp(&far(b)));
        let Some(at) = old.or_else(|| self.elevator_site(body, p)) else { return "nowhere near her equator is dry and free enough for an anchor".into() };
        if let Err(e) = self.stands(at) {
            return e;
        }
        if old.is_none() {
            let plan = engine::multiblocks::MULTIBLOCKS.named("space elevator").expect("the elevator's shape");
            let by = Some(self.clients[i].player.id);
            let put: Vec<(Block, u16)> = plan
                .cells(0)
                .map(|(d, _)| {
                    let what = match (d.x, d.y, d.z) {
                        (0, 0, 0) => "space elevator",
                        (0, 1, 0) => "elevator control desk",
                        (0, -1, 0) => "elevator cabin door",
                        _ => "anchor wall",
                    };
                    (Block { pos: at.pos + d, ..at }, BLOCKS.id(what))
                })
                .collect();
            for &(b, m) in &put {
                let was = self.world.block(b);
                self.world.set_block(b, m);
                changed.push((b, m));
                self.events.push(Event::Edit { at: b, was, now: m, by });
            }
            self.note_elevators(&put);
        }
        let e = self.lifters.list.entry(key(at)).or_default();
        if stage > e.stage {
            (e.stage, e.got) = (stage, Vec::new());
        }
        let stage = e.stage;
        self.grow_yard(at, &t);
        if let Some((to, look)) = self.yard_stand(at) {
            self.put(i, to, look);
        }
        format!("the space elevator at face {} {} {}, stage {stage}: this is its yard, for ships up to {} m long", at.face, at.pos.x, at.pos.y, RULES.stages[stage as usize - 1].yard)
    }

    /// Where an anchor's heart can go on `body`, as near under `p` as it is dry, level and unbuilt.
    fn elevator_site(&self, body: usize, p: DVec3) -> Option<Block> {
        let b = &self.world.bodies[body];
        let from = tether::foot(&self.world, body).unwrap_or_else(|| {
            let d = p - b.centre;
            DVec3::new(d.x, d.y, 0.0).try_normalize().unwrap_or(DVec3::X)
        });
        let plan = engine::multiblocks::MULTIBLOCKS.named("space elevator")?;
        // (to both sides by turns, 8 m a step, within the latitudes a tether hangs over on Luna too)
        let step = 8.0 / b.radius;
        let most = if tether::foot(&self.world, body).is_some() { (RULES.latitude.to_radians() / step) as i32 } else { (std::f64::consts::PI / step) as i32 };
        (0..2 * most).map(|k| if k % 2 == 0 { k / 2 } else { -(k + 1) / 2 }).find_map(|k| {
            let d = glam::DQuat::from_rotation_z(k as f64 * step) * from;
            let under = self.world.block_at(b.centre + d * (b.height(d) - 0.01));
            let at = Block { pos: under.pos + glam::IVec3::Z, ..under };
            let level = plan.cells(0).all(|(d, _)| {
                let c = Block { pos: at.pos + d, ..at };
                if c.pos.x < 0 || c.pos.y < 0 || c.pos.x >= b.n || c.pos.y >= b.n {
                    return false;
                }
                let up = b.dir(c.face as usize, c.pos.x as f64 + 0.5, c.pos.y as f64 + 0.5);
                let z = self.world.block_at(b.centre + up * (b.height(up) - 0.01)).pos.z;
                (z - under.pos.z).abs() <= 1 && b.water_at(c.face, c.pos.x, c.pos.y).is_none_or(|v| v.0 <= z as f64) && !BLOCKS.solid(self.world.block(Block { pos: glam::IVec3::new(c.pos.x, c.pos.y, c.pos.z.max(z + 1)), ..c }))
            });
            level.then_some(at)
        })
    }

    /// The most the elevator at `b` draws now, as a share of its row's watts in data/power.toml; None when it wants none.
    pub(super) fn elevator_draw(&self, b: Block) -> Option<f64> {
        let e = self.lifters.list.get(&key(b))?;
        let stage = RULES.stages.get((e.stage as usize).checked_sub(1)?)?;
        let charge = e.charge;
        let t = self.stands(b).ok()?;
        let top = RULES.stages.last().map_or(1.0, |s| s.watts);
        (charge < HOLDS * RULES.lift_j(&t, stage.load)).then_some(stage.watts / top)
    }

    /// Once a second: every elevator takes what its next stage asks, charges, and sends its pods; the pods come down.
    pub(super) fn elevators(&mut self) {
        self.rides();
        if !self.tick.is_multiple_of(TICK_HZ as u64) || self.lifters.list.is_empty() && self.lifters.pods.is_empty() {
            return;
        }
        let dt = TICK_HZ * self.dt;
        for k in self.lifters.list.keys().copied().collect::<Vec<_>>() {
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) || !tether::is_elevator(self.world.block(b)) {
                continue;
            }
            let Ok(t) = self.stands(b) else { continue };
            self.raise(b, &t);
            self.grow_yard(b, &t);
            let share = self.elec.share(k) as f64;
            let draw = self.elevator_draw(b);
            let top = RULES.stages.last().map_or(0.0, |s| s.watts);
            let e = self.lifters.list.get_mut(&k).unwrap();
            e.wait = (e.wait - dt).max(0.0);
            if let Some(d) = draw {
                e.charge += share * d * top * dt;
            }
            self.send_pod(b, &t);
        }
        self.pods_down(dt);
        let now = self.hung();
        if now != self.lifters.told {
            for c in &self.clients {
                c.link.send(ToClient::Tethers(now.clone()));
            }
            self.world.set_frames(&now);
            self.lifters.told = now;
        }
    }

    /// Every tether that hangs, for the clients to draw.
    pub(super) fn hung(&self) -> Vec<tether::Hung> {
        let cabin = |b: Block| self.lifters.rides.iter().find(|r| r.at == b).map(|r| tether::Cabin { rider: r.rider, from: r.from.to_array(), up: r.up, speed: if r.down { -r.speed } else { r.speed } });
        let up = self.lifters.list.iter().filter(|e| e.1.stage > 0);
        up.map(|(k, e)| (unkey(*k), e.stage)).map(|(at, stage)| tether::Hung { at, stage, cabin: cabin(at) }).collect()
    }

    /// Client i, joining, is told of the tethers that hang.
    pub(super) fn tell_tethers(&self, i: usize) {
        self.clients[i].link.send(ToClient::Tethers(self.hung()));
    }

    /// The anchor at `b` takes what its next stage still asks out of its hold; with all of it the stage goes up.
    fn raise(&mut self, b: Block, t: &Tether) {
        let k = key(b);
        let e = self.lifters.list.get_mut(&k).unwrap();
        let bill = RULES.bill(t, e.stage as usize);
        if bill.is_empty() {
            return;
        }
        e.got.resize(bill.len(), 0);
        if let Some(slots) = self.chests.get_mut(&k) {
            for (i, &(item, n)) in bill.iter().enumerate() {
                for s in slots.iter_mut().filter(|s| s.is_some_and(|s| s.item == item)) {
                    let st = s.as_mut().unwrap();
                    let take = (st.n as u32).min(n - e.got[i].min(n));
                    e.got[i] += take;
                    st.n -= take as u16;
                    // (built in: the items' ledger counts it as used)
                    *self.item_made.entry(item).or_default() -= take as i64;
                    *self.matter_out.entry("elevators").or_default() += engine::recipes::mass(item) * take as f64;
                    if st.n == 0 {
                        *s = None;
                    }
                }
            }
        }
        if bill.iter().zip(&e.got).all(|(b, g)| *g >= b.1) {
            e.stage += 1;
            e.got.clear();
            let s = &RULES.stages[e.stage as usize - 1];
            let body = self.world.bodies[b.body as usize].name.clone();
            let gives = match (e.stage, s.reach) {
                (1, _) => "Ride its cabin up to build ships in orbit",
                (2, Reach::Escape) => "It can now send pods to other worlds",
                _ => "It lifts more, faster",
            };
            self.announce(Notice::new(Tone::Good, "elevator", format!("{body}'s elevator: {} done", s.name), gives));
        }
    }

    /// What of `like` lies in the hold at `k`.
    fn in_hold(&self, k: PileKey, like: &Stack) -> u32 {
        self.chests.get(&k).map_or(0, |v| v.iter().flatten().filter(|s| s.item == like.item && s.payload == like.payload).map(|s| s.n as u32).sum())
    }

    /// Takes `n` of `like` out of the hold at `k`; how many it had.
    fn from_hold(&mut self, k: PileKey, like: &Stack, n: u32) -> u32 {
        let mut left = n;
        for s in self.chests.get_mut(&k).into_iter().flatten() {
            let Some(st) = s.as_mut().filter(|s| s.item == like.item && s.payload == like.payload) else { continue };
            let take = (st.n as u32).min(left);
            st.n -= take as u16;
            left -= take;
            if st.n == 0 {
                *s = None;
            }
        }
        n - left
    }

    /// A pod loaded and sent up, when one may leave: to the pad within its reach that asks for the most stacks of what its hold has.
    fn send_pod(&mut self, b: Block, t: &Tether) {
        let k = key(b);
        let e = &self.lifters.list[&k];
        let Some(stage) = (e.stage as usize).checked_sub(1).and_then(|s| RULES.stages.get(s)) else { return };
        let empty = Stack::new(pod_item(), 1);
        if e.wait > 0.0 || e.charge < RULES.lift_j(t, 0.0) || self.in_hold(k, &empty) == 0 {
            return;
        }
        let mut best: Option<(f64, Block, Vec<(Stack, u32)>)> = None;
        for &p in &self.lifters.pads {
            let pad = unkey(p);
            if pad.body != b.body && stage.reach != Reach::Escape || !self.world.loaded(pad.body as usize) {
                continue;
            }
            // (a yard is its own elevator's to fill)
            let up = self.is_store(pad);
            if up && (pad.pos.x, pad.pos.y, pad.face, pad.body) != (b.pos.x, b.pos.y, b.face, b.body) {
                continue;
            }
            // (one with nothing in it asks for nothing, but what a yard's cranes need)
            let bare = [None; items::CHEST_SLOTS];
            let Some(slots) = self.chests.get(&p).map(|v| &v[..]).or(up.then_some(&bare[..])) else { continue };
            let (mut load, mut stacks) = (Vec::new(), 0.0);
            let asked = asks(slots);
            for (like, more) in if up { self.cranes_ask(k, slots, asked) } else { asked } {
                // (less what is on its way there)
                let coming: u32 = self.lifters.pods.iter().filter(|q| q.0 == pad).flat_map(|q| &q.2).filter(|s| s.item == like.item && s.payload == like.payload).map(|s| s.n as u32).sum();
                // (its own next pod is not cargo)
                let have = self.in_hold(k, &like).saturating_sub((like.item == empty.item) as u32);
                let n = more.saturating_sub(coming).min(have);
                if n > 0 {
                    stacks += n as f64 / ITEMS.stack(like.item) as f64;
                    load.push((like, n));
                }
            }
            if stacks > best.as_ref().map_or(0.0, |b| b.0) {
                best = Some((stacks, pad, load));
            }
        }
        let Some((_, pad, load)) = best else { return };
        // as many stacks as the pod takes, as heavy as the flywheels lift now
        let (mut kg, mut room) = (0.0, stage.stacks);
        let mut take: Vec<Stack> = Vec::new();
        let most = e.charge * RULES.efficiency / t.climb - RULES.car_kg;
        for (like, mut n) in load {
            let each = engine::recipes::mass(like.item).max(0.001);
            while n > 0 && room > 0 {
                let mut fits = (((most.min(stage.load) - kg) / each).max(0.0) as u32).min(n).min(ITEMS.stack(like.item) as u32);
                // (one heavier than the ribbon bears goes up in parts, alone: it holds the ribbon as long, and its work is owed)
                if fits == 0 && take.is_empty() && each > stage.load {
                    (fits, room) = (1, 1);
                }
                if fits == 0 {
                    break;
                }
                take.push(Stack { n: fits as u16, ..like });
                (kg, room, n) = (kg + fits as f64 * each, room - 1, n - fits);
            }
        }
        if take.is_empty() {
            return;
        }
        for s in &take {
            self.from_hold(k, s, s.n as u32);
        }
        self.from_hold(k, &empty, 1);
        *self.item_made.entry(empty.item).or_default() -= 1;
        *self.matter_out.entry("elevators").or_default() += engine::recipes::mass(empty.item);
        let secs = if self.is_store(pad) { (t.balance - t.radius) / tether::CLIMBS } else { trip(&self.world, b.body, pad.body) };
        let e = self.lifters.list.get_mut(&k).unwrap();
        e.charge -= RULES.lift_j(t, kg);
        e.wait = stage.every * (kg / stage.load).ceil().max(1.0);
        let what = if self.is_store(pad) { What::Lift } else { What::Pod };
        self.set_out(Away { what, from: Some(b), pad, secs, left: secs });
        self.lifters.pods.push((pad, secs, take));
    }

    /// The pods `dt` s further: one that is there goes into its pad, as far as it has room (the rest waits over it); with its pad gone it
    /// lies where the pad stood.
    fn pods_down(&mut self, dt: f64) {
        for (pad, left, mut load) in std::mem::take(&mut self.lifters.pods) {
            let left = left - dt;
            if left > 0.0 || !self.world.loaded(pad.body as usize) {
                self.lifters.pods.push((pad, left.max(0.0), load));
                continue;
            }
            if !tether::is_pad(self.world.block(pad)) && !self.is_store(pad) {
                self.lay(pad, load, (0, 0));
                continue;
            }
            load.retain_mut(|s| {
                s.n = self.fill(pad, *s);
                s.n > 0
            });
            if !load.is_empty() {
                self.lifters.pods.push((pad, 0.0, load));
            }
        }
    }

    /// The pod pad's slot `k` as it may be drawn from: the last of each thing stays, asking for more.
    pub(super) fn pad_keeps(slots: &[Slot], k: usize) -> bool {
        let Some(s) = slots[k] else { return true };
        slots.iter().flatten().filter(|o| o.item == s.item && o.payload == s.payload).map(|o| o.n as u32).sum::<u32>() <= 1
    }

    /// Client i uses a piece of an anchor that is more than wall: the desk opens its panel, the door takes it aboard. Whether it was one.
    pub(super) fn use_elevator(&mut self, i: usize, at: Block) -> bool {
        let m = self.world.block(at);
        if !formed_console(m) && !formed_cabin(m) {
            return false;
        }
        let c = &mut self.clients[i];
        if c.vitals.dead.is_some() || c.spectator || c.seat.is_some() || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH {
            return true;
        }
        if formed_console(m) {
            c.screen = Some(at);
            let reading = self.screen_reading(at);
            self.clients[i].link.send(ToClient::Screen { at, open: true, reading });
        } else if let Err(why) = self.board_cabin(i, at) {
            self.clients[i].tell(Notice::told(Tone::Care, "elevator", &why));
        }
        true
    }

    /// Client i gets into the cabin of the anchor the block at `at` is of, and up it goes.
    fn board_cabin(&mut self, i: usize, at: Block) -> Result<(), String> {
        let b = engine::multiblocks::of(&self.world, at).ok_or("The anchor is not whole. Look at its interface: it says what is missing")?;
        let t = self.stands(b).map_err(|e| format!("No tether: {e}."))?;
        let k = key(b);
        let e = self.lifters.list.get_mut(&k).filter(|e| e.stage > 0).ok_or("There is no tether yet: the desk says what its first stage takes.")?;
        if self.lifters.rides.iter().any(|r| r.at == b) {
            return Err("The cabin is up on the tether: wait for it.".into());
        }
        let need = RULES.lift_j(&t, RIDER_KG);
        if e.charge < need {
            return Err(format!("The cabin's flywheels are at {:.0} %: bring the anchor power by wire.", 100.0 * e.charge / need));
        }
        e.charge -= need;
        let c = &mut self.clients[i];
        c.rides = true;
        self.lifters.rides.push(Ride { rider: c.player.id, at: b, up: 0.0, speed: 0.0, stood: None, down: false, from: c.phys.pos });
        let high = (t.balance - t.radius) / 1000.0;
        c.tell(Notice::new(Tone::Info, "elevator", "Going up", format!("{high:.0} km, to the yard in orbit")));
        self.rides();
        Ok(())
    }

    /// Client i, at the cabin's door in the yard over the anchor at `b`, taken down.
    pub(super) fn go_down(&mut self, i: usize, b: Block) -> Result<(), String> {
        let t = self.stands(b).map_err(|e| format!("No tether: {e}."))?;
        if self.lifters.rides.iter().any(|r| r.at == b) {
            return Err("The cabin is on the tether: wait for it.".into());
        }
        let foot = self.world.loaded(b.body as usize).then(|| self.free_ground(b.body as usize, self.world.block_centre(b))).flatten().ok_or("There is no free ground beside the anchor to set you down on.")?;
        let from = self.world.block_centre(foot) - phys::up(&self.world, self.world.block_centre(foot)) * 0.49;
        let c = &mut self.clients[i];
        c.rides = true;
        self.lifters.rides.push(Ride { rider: c.player.id, at: b, up: t.balance - t.radius, speed: 0.0, stood: None, down: true, from });
        c.tell(Notice::new(Tone::Info, "elevator", "Going down", ""));
        self.rides();
        Ok(())
    }

    /// The riders the cabins hold, for `carts`, whose seats these are not.
    pub(super) fn cabin_riders(&self) -> impl Iterator<Item = u32> + '_ {
        self.lifters.rides.iter().map(|r| r.rider)
    }

    /// Every cabin a tick on: up to the balance height, a while there (a rider may let go, and float), and down to where it got in.
    fn rides(&mut self) {
        let mut rides = std::mem::take(&mut self.lifters.rides);
        rides.retain_mut(|r| {
            let Ok(t) = Tether::of(&self.world, r.at.body as usize) else { return false };
            let Some(i) = self.clients.iter().position(|c| c.player.id == r.rider && !c.spectator && c.vitals.dead.is_none()) else { return false };
            let up = (self.world.block_centre(r.at) - self.world.bodies[r.at.body as usize].centre).normalize();
            let foot = r.from;
            let high = t.balance - t.radius;
            let seat = |r: &Ride| foot + up * r.up;
            let c = &mut self.clients[i];
            if let Some(s) = r.stood.as_mut() {
                *s += self.dt;
                let out = c.seat.is_none();
                if *s >= STAYS_S {
                    r.stood = None;
                    r.down = true;
                    if out && c.phys.pos.distance(seat(r)) > NEAR_M {
                        c.tell(Notice::new(Tone::Care, "elevator", "The cabin left without you", ""));
                        c.rides = false;
                        c.aboard = None;
                        return false;
                    }
                } else if out {
                    // (let go: it floats beside the cabin, breathing its own suit)
                    c.rides = false;
                    c.aboard = None;
                    return true;
                }
            } else {
                // moved off it (a teleport, a death): it goes on alone
                if r.up > 0.0 && !r.down && c.phys.pos.distance(seat(r)) > 50.0 {
                    c.rides = false;
                    c.aboard = None;
                    return false;
                }
                let left = if r.down { r.up } else { high - r.up };
                r.speed = (r.speed + EASE * self.dt).min(FAST).min((2.0 * EASE * left).sqrt().max(0.5));
                r.up = (r.up + if r.down { -r.speed } else { r.speed } * self.dt).clamp(0.0, high);
                if r.down && r.up <= 0.0 {
                    (c.phys.pos, c.phys.vel, c.seat, c.rides) = (foot, DVec3::ZERO, None, false);
                    c.player.pos = foot.to_array();
                    c.aboard = None;
                    return false;
                }
                if !r.down && r.up >= high {
                    // (into the yard, for one in a suit: it is open to space)
                    let suited = items::suit_worn(&c.slots).is_some() || c.creative;
                    if let Some((to, look)) = self.yard_stand(r.at).filter(|_| suited) {
                        self.put(i, to, look);
                        let c = &mut self.clients[i];
                        c.aboard = None;
                        c.tell(Notice::new(Tone::Good, "elevator", "You are at the yard", "Build a ship over the launch pads. The door goes down"));
                        return false;
                    }
                    let c = &mut self.clients[i];
                    r.stood = Some(0.0);
                    r.speed = 0.0;
                    c.tell(if suited { Notice::new(Tone::Info, "elevator", "Jump to let go", "Stay near: the cabin goes down in two minutes") } else { Notice::new(Tone::Bad, "elevator", "No air outside: stay in", "Come back in a space suit. It goes down in two minutes") });
                }
            }
            let p = seat(r);
            let c = &mut self.clients[i];
            // (its stand is its seat: a jump under way only sits down again)
            (c.seat, c.rides, c.aboard) = (Some((p, p)), true, Some(foot));
            (c.phys.pos, c.phys.vel) = (p, DVec3::ZERO);
            c.player.pos = p.to_array();
            true
        });
        // (one no cabin holds any more, dead or gone elsewhere, is out in the open)
        for c in self.clients.iter_mut().filter(|c| c.aboard.is_some() && !rides.iter().any(|r| r.rider == c.player.id)) {
            c.aboard = None;
        }
        self.lifters.rides = rides;
    }

    /// What the desk at `at` says, in a line the screens have room for; None for any other block.
    pub(super) fn elevator_panel(&self, at: Block) -> Option<String> {
        if !formed_console(self.world.block(at)) {
            return None;
        }
        let Some(b) = engine::multiblocks::of(&self.world, at) else { return Some("The anchor is not whole: look at its interface, it says what is missing.".into()) };
        let t = match self.stands(b) {
            Ok(t) => t,
            Err(e) => return Some(format!("No elevator here: {e}.")),
        };
        let e = self.lifters.list.get(&key(b)).cloned().unwrap_or_default();
        let bill = RULES.bill(&t, e.stage as usize);
        let all = RULES.stages.len();
        let now = match (e.stage as usize).checked_sub(1).map(|s| &RULES.stages[s]) {
            None => "No tether yet.".to_string(),
            Some(s) => {
                let full = HOLDS * RULES.lift_j(&t, s.load);
                format!("Stage {} of {all}, {}: a pod of {} stacks every {:.0} s. Charge {:.0} %.", e.stage, s.name, s.stacks, s.every, (100.0 * e.charge / full).min(100.0))
            }
        };
        let left: Vec<String> = bill.iter().enumerate().map(|(i, &(item, n))| (item, n.saturating_sub(e.got.get(i).copied().unwrap_or(0)))).filter(|x| x.1 > 0).map(|(item, n)| format!("{n} {}", ITEMS.name(item))).collect();
        let next = RULES.stages.get(e.stage as usize).map_or(String::new(), |s| format!(" The {} still takes {}.", s.name, left.join(", ")));
        let mut line = format!("{now}{next}");
        // (by the letter: a cut inside one would stop the server)
        if let Some((end, _)) = line.char_indices().nth(200) {
            line.truncate(end);
        }
        Some(line)
    }
}
