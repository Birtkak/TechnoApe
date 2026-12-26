//! Server: airships (ADR 0612, the developer, 2026-12-23, after Create: Aeronautics; `engine::airship` has how a bag lifts). An airship is a ship
//! (`ships`): blocks joined to its wheel, gathered into one body, flown, and set back as blocks where it comes down. Here is what a bag
//! asks more: whether it lifts what hangs under it, the fuel its fires burn and the gas its valve lets in, what turns its propellers, and
//! hydrogen that meets a fire. It needs no launch pad, counts no countdown and has no autopilot: while someone is aboard and nobody at the wheel it hangs in
//! the wind, and left by all it comes down.
//! shortcut: what is built onto an airship from a floor it stands on goes along with it, but for the floor it came down on (`Moor::shore`).
use engine::notice::{Notice, Tone};
use super::*;
use engine::airship::{self, Ask, Float, Reading, Rig, AIRSHIPS};
use engine::blocks::{AIR, BLOCKS};
use engine::liftoff::{Check, Go};
use engine::recipes::RECIPES;
use engine::rigid::Rigid;
use engine::ship::{self, Around, Craft, Stick};
use glam::IVec3;
use ships::Ship;

/// It turns its nose at most this fast, rad/s: as far to the side as its pilot's look then leads it (`ships::fly`).
const LEAD: f64 = 0.2;
/// The gas share of a bag from which a fire aboard may set it alight, and the odds of it: one in so many seconds with a burner, or a steam engine.
const CATCHES: f64 = 0.02;
const ODDS: [u64; 2] = [3, 40];
/// One in this many cells of cloth burns with its gas.
const BURNT: u64 = 20;
/// Its pilot is told when its fires burn for less than this, s.
const LOW_S: f64 = 60.0;

/// What of a bag is kept: what is in it, and the heat left in the fuel its burners and its engines have lit, J.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Kept {
    pub float: Float,
    pub fire: f64,
    pub steam: f64,
}

/// An airship that stands as blocks: what is in its bag, and what it touches that is none of it.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Moor {
    pub kept: Kept,
    pub shore: Vec<Block>,
}

/// The airships as saved: what is in the bags of those in flight, by body, and in those that stand, by their wheel.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AirshipsFile {
    pub aloft: Vec<(u32, Kept)>,
    pub moored: Vec<(Block, Moor)>,
}

impl AirshipsFile {
    /// Only what the world loaded can hold (a damaged save): cells `on` it, and numbers.
    pub fn check(&mut self, on: impl Fn(&Block) -> bool) {
        self.moored.retain(|m| on(&m.0));
        for m in &mut self.moored {
            m.1.shore.retain(|b| on(b));
        }
        for k in self.aloft.iter_mut().map(|a| &mut a.1).chain(self.moored.iter_mut().map(|m| &mut m.1.kept)) {
            let f = &mut k.float;
            for (v, most) in [(&mut f.hot, 1.0), (&mut f.gas, 1e6), (&mut f.store, 1e6), (&mut k.fire, 1e12), (&mut k.steam, 1e12)] {
                *v = if v.is_finite() { v.clamp(0.0, most) } else { 0.0 };
            }
        }
    }
}

/// A flying airship's bag and what drives it (a `Ship` besides).
#[derive(Clone, Debug, Default)]
pub(super) struct Aloft {
    pub(super) kept: Kept,
    pub(super) rig: Rig,
    /// The cells of its burners, its steam engines and its valves, and how many propellers its steam engines and its motors turn.
    fires: Vec<IVec3>,
    engines: Vec<IVec3>,
    valves: Vec<IVec3>,
    steam: u32,
    wired: u32,
    /// What draws the power of one propeller, W: a steam engine, a motor.
    draws: [f64; 2],
    /// The share of its propellers that turn now, and whether its burner and its steam engines burn.
    pub(super) turned: f64,
    pub(super) lit: [bool; 2],
    /// How hard its burner burns, 0 to 1, and what everyone was last told of it (`ToClient::Airship`).
    burn: f64,
    /// The height of its keel over what is under it, m.
    ground: f64,
    told: (u8, bool),
    low: bool,
}

/// The cells of `body` that hold anything.
fn cells(body: &Rigid) -> impl Iterator<Item = (IVec3, u16)> + '_ {
    let d = body.dims;
    body.cells.iter().enumerate().filter(|c| *c.1 != AIR).map(move |(i, m)| { let i = i as i32; (IVec3::new(i % d.x, i / d.x % d.y, i / (d.x * d.y)), *m) })
}

/// What `item` gives in a burner or a small steam engine, J; none: it does not burn there.
fn heat(item: u16) -> Option<f64> {
    RECIPES.fuel(item).filter(|f| f.only.is_empty() && f.leaves.is_none()).map(|f| f.energy)
}

fn tank() -> (u16, u16) {
    static T: std::sync::LazyLock<(u16, u16)> = std::sync::LazyLock::new(|| (ITEMS.named("hydrogen tank").unwrap(), ITEMS.named("empty tank").unwrap()));
    *T
}

/// The heat in the fuel of the chests at `of`, J.
fn stocked(chests: &[(IVec3, Vec<Slot>)], of: &[IVec3]) -> f64 {
    chests.iter().filter(|c| of.contains(&c.0)).flat_map(|c| c.1.iter().flatten()).filter_map(|s| Some(heat(s.item)? * s.n as f64)).sum()
}

/// One of what `is` names taken out of the chests at `of`, and `leaves` put in its place.
fn take(chests: &mut [(IVec3, Vec<Slot>)], of: &[IVec3], is: impl Fn(u16) -> bool, leaves: Option<u16>) -> Option<u16> {
    let slot = chests.iter_mut().filter(|c| of.contains(&c.0)).flat_map(|c| c.1.iter_mut()).find(|s| s.is_some_and(|s| is(s.item)))?;
    let s = (*slot)?;
    *slot = (s.n > 1).then_some(Stack { n: s.n - 1, ..s }).or(leaves.map(|l| Stack::new(l, 1)));
    Some(s.item)
}

/// `n` things of `kind`, in words.
fn count(n: usize, kind: &str) -> String {
    format!("{n} {kind}{}", if n == 1 { "" } else { "s" })
}

impl Aloft {
    /// The bag and the parts of `body`, whose wheel stands at `helm`, with `kept` in them.
    pub(super) fn of(body: &Rigid, helm: IVec3, kept: Kept) -> Aloft {
        let mut a = Aloft { kept, ..Default::default() };
        let way = |m: u16| BLOCKS.get(m).map_or(0, |d| d.turn % 2);
        let nose = way(body.cell(helm));
        for (c, m) in cells(body) {
            a.rig.kg += ship::weighs(m);
            let Some(p) = AIRSHIPS.of(m) else { continue };
            if p.heats > 0.0 {
                a.fires.push(c);
                a.rig.heats += p.heats;
            }
            if p.fills {
                a.valves.push(c);
                a.rig.valves += 1;
            }
            // (one that stands across pushes nowhere)
            if p.pushes > 0.0 && way(m) == nose {
                a.rig.props += 1;
                a.rig.pushes += p.pushes;
            }
            if p.wire {
                a.wired += p.turns;
                a.draws[1] = p.draws;
            } else if p.turns > 0 {
                a.engines.push(c);
                a.steam += p.turns;
                a.draws[0] = p.draws;
            }
        }
        let under: Vec<IVec3> = a.fires.iter().chain(&a.valves).copied().collect();
        a.rig.bag = airship::bag(body, &under);
        a
    }

    /// Whether it floats on hydrogen: it has a valve, and no fire that has fuel.
    fn gas(&self, chests: &[(IVec3, Vec<Slot>)]) -> bool {
        self.rig.valves > 0 && self.kept.fire <= 0.0 && stocked(chests, &self.fires) <= 0.0
    }

    /// A tick on for ship `s`: its fires fed and its valve's tanks opened (`made`: the items used up and left), what turns its propellers
    /// drawn, and its speed, as `stick` asks (None: down) along `nose` in the air `a`, which `burns` when a fire has something to breathe.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step(&mut self, s: &mut Ship, stick: Option<Stick>, nose: DVec3, a: &Around, burns: bool, creative: bool, dt: f64, made: &mut Vec<(u16, i64)>) {
        self.ground = a.ground;
        let gas = if creative { self.rig.heats <= 0.0 } else { self.gas(&s.chests) };
        let mut rig = self.rig;
        let mut feed = |chests: &mut [(IVec3, Vec<Slot>)], of: &[IVec3], left: &mut f64, want: f64| {
            while *left < want {
                let Some(item) = take(chests, of, |i| heat(i).is_some(), None) else { return *left > 0.0 };
                *left += heat(item).unwrap_or(0.0);
                made.push((item, -1));
            }
            true
        };
        // what turns its propellers: motors first, off the batteries aboard, then steam
        let k = stick.unwrap_or_default();
        let hard = k.fwd.abs().max(k.right.abs() * 0.5).min(1.0);
        let (mut turned, mut steam) = (0, false);
        if hard > 0.0 && rig.props > 0 {
            let n = self.wired.min(rig.props);
            let j = n as f64 * self.draws[1] * hard * dt;
            if n > 0 && (creative || s.charge.iter().map(|c| c.1).sum::<f64>() >= j) {
                let mut left = if creative { 0.0 } else { j };
                for c in &mut s.charge {
                    let d = c.1.min(left);
                    (c.1, left) = (c.1 - d, left - d);
                }
                turned = n;
            }
            let n = self.steam.min(rig.props - turned);
            let j = n as f64 * self.draws[0] * hard * dt;
            if n > 0 && burns && (creative || feed(&mut s.chests, &self.engines, &mut self.kept.steam, j)) {
                if !creative {
                    self.kept.steam = (self.kept.steam - j).max(0.0);
                }
                (turned, steam) = (turned + n, true);
            }
        }
        self.turned = turned as f64 / rig.props.max(1) as f64;
        let mut fire = burns;
        if gas {
            rig.heats = 0.0;
            let (full, empty) = tank();
            if self.kept.float.store < 0.01 * rig.bag.volume && self.kept.float.gas < rig.bag.volume {
                if creative {
                    self.kept.float.store += AIRSHIPS.tank;
                } else if take(&mut s.chests, &self.valves, |i| i == full, Some(empty)).is_some() {
                    self.kept.float.store += AIRSHIPS.tank;
                    made.extend([(full, -1), (empty, 1)]);
                }
            }
        } else if burns && !creative {
            fire = feed(&mut s.chests, &self.fires, &mut self.kept.fire, rig.heats * dt);
        }
        let ask = Ask { rise: stick.map_or(-1.0, |k| k.rise), fwd: k.fwd, turned: self.turned, fire, nose };
        let burnt = self.kept.float.step(&rig, &mut s.flight.v, a, &ask, dt);
        if !creative {
            self.kept.fire = (self.kept.fire - burnt).max(0.0);
        }
        self.lit = [burnt > 0.0, steam];
        self.burn = burnt / (rig.heats * dt).max(1.0);
        s.flight.burn = self.burn;
    }

    /// What its pilot reads, `rho` the air's density about it, which `burns` when a fire has something to breathe.
    pub(super) fn reading(&self, s: &Ship, rho: f64, burns: bool, creative: bool) -> Reading {
        let f = self.kept.float;
        let hydrogen = f.gas > 0.01 * self.rig.bag.volume || self.rig.heats <= 0.0;
        let full = if hydrogen { f.gas / self.rig.bag.volume.max(1.0) } else { f.hot };
        let wired = if creative || s.charge.iter().any(|c| c.1 > 0.0) { self.wired } else { 0 };
        let steam = if burns && (creative || self.kept.steam > 0.0 || stocked(&s.chests, &self.engines) > 0.0) { self.steam } else { 0 };
        let left = (!hydrogen && !creative).then(|| ((self.kept.fire + stocked(&s.chests, &self.fires)) / self.rig.holding(rho).max(1.0)) as f32);
        Reading { full: (full * 100.0).round() as u8, hydrogen, left, leaks: self.rig.bag.leaks > 0.0, props: self.rig.props.min(255) as u8, turned: (wired + steam).min(self.rig.props).min(255) as u8, ground: self.ground as f32 }
    }
}

/// How `stick` turns an airship whose nose points along `nose`: left and right turn it, by `ships::fly`'s look, and only while something turns
/// its propellers.
pub(super) fn steer(stick: Option<Stick>, nose: DVec3, up: DVec3, turned: f64) -> Option<Stick> {
    stick.filter(|k| k.right != 0.0 && turned > 0.0).map(|k| Stick { look: glam::DQuat::from_axis_angle(up, -LEAD * k.right) * nose, ..k })
}

impl Server {
    /// Whether anyone on the server stands aboard ship `s`.
    pub(super) fn manned(&self, s: &Ship) -> bool {
        s.pilot.is_some() || self.clients.iter().any(|c| !c.spectator && c.vitals.dead.is_none() && s.riders.contains_key(&c.player.name))
    }

    /// Whether ship `s` burns no fuel: a creative player flies it, or stands aboard an airship.
    pub(super) fn free_fire(&self, s: &Ship) -> bool {
        self.clients.iter().any(|c| c.creative && (s.pilot == Some(c.player.id) || self.bags.contains_key(&s.body) && s.riders.contains_key(&c.player.name)))
    }

    /// Whether a fire finds oxygen in body `b`'s air.
    pub(super) fn air_burns(&self, b: usize) -> bool {
        self.world.gases.get(b).copied().flatten().map_or(self.world.bodies[b].air, |g| g.pa * g.mix[1] > 5e3)
    }

    /// Whether the airship at whose wheel `at` a hull is gathered came down beside `b`, which is none of it.
    pub(super) fn ashore(&self, at: Block, b: Block) -> bool {
        self.moored.get(&key(at)).is_some_and(|m| m.shore.contains(&b))
    }

    /// The airship of the blocks `steps` round the wheel at `at`, as it would fly.
    fn fitted(&self, at: Block, steps: &[IVec3]) -> (Aloft, Vec<Check>, Option<String>) {
        let (lo, hi) = steps.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), o| (lo.min(*o), hi.max(*o)));
        let d = hi - lo + 1;
        let mut of = vec![AIR; (d.x * d.y * d.z) as usize];
        let mut kinds: BTreeMap<u16, f64> = BTreeMap::new();
        for o in steps {
            let (m, c) = (self.world.block(Block { pos: at.pos + *o, ..at }), *o - lo);
            of[((c.z * d.y + c.y) * d.x + c.x) as usize] = m;
            *kinds.entry(BLOCKS.get(m).map_or(m, |d| d.upright())).or_default() += ship::weighs(m);
        }
        let mut one = engine::rigid::Bodies::default();
        let id = one.spawn(d, of, DVec3::ZERO, glam::DQuat::IDENTITY, false);
        let a = Aloft::of(one.get(id).expect("just spawned"), -lo, self.moored.get(&key(at)).map_or(Kept::default(), |m| m.kept));
        let rho = self.air_at(self.world.block_centre(at)).map_or(0.0, |a| a.rho);
        // (as `step` will choose: gas when no fire has fuel)
        let slots = |of: &[IVec3]| -> Vec<Slot> { of.iter().filter_map(|c| self.chests.get(&key(Block { pos: at.pos + *c + lo, ..at }))).flatten().copied().collect() };
        let burns = slots(&a.fires).iter().flatten().any(|s| heat(s.item).is_some()) || a.kept.fire > 0.0;
        let tanks = slots(&a.valves).iter().flatten().filter(|s| s.item == tank().0).count();
        let gas = !burns && a.rig.valves > 0;
        let (vol, kg, lifts) = (a.rig.bag.volume, a.rig.kg, a.rig.lifts(rho, gas));
        let t = |kg: f64| format!("{:.1} t", kg / 1000.0);
        let bag = if a.fires.is_empty() && a.valves.is_empty() {
            Check::new(airship::BAG, Go::No, "no balloon burner aboard: put one on the deck, under the opening of the bag")
        } else if vol <= 0.0 {
            Check::new(airship::BAG, Go::No, "nothing holds the hot air: build a bag of balloon cloth, closed at its top and sides and open below, right over the burner")
        } else if a.rig.bag.leaks > 0.0 {
            Check::new(airship::BAG, Go::Care, format!("{vol:.0} m3, with holes in it: close them or it burns more fuel"))
        } else {
            Check::new(airship::BAG, Go::Go, format!("{vol:.0} m3, lifts {} here", t(lifts)))
        };
        let weight = if vol > 0.0 && lifts < 1.0 {
            Check::new("Weight", Go::No, "there is too little air here to float in")
        } else if vol > 0.0 && lifts < kg * airship::SPARE {
            let more = (kg * airship::SPARE / lifts - 1.0) * vol;
            let most = kinds.iter().max_by(|a, b| a.1.total_cmp(b.1)).and_then(|(m, kg)| Some(format!(" (most of it is {}, {})", BLOCKS.get(*m)?.name, t(*kg)))).unwrap_or_default();
            Check::new("Weight", Go::No, format!("too heavy: {}{most}, and the bag lifts {}. Make the bag about {more:.0} m3 bigger, or build lighter", t(kg), t(lifts)))
        } else {
            Check::new("Weight", Go::Go, t(kg))
        };
        let fuel = if !gas && !a.fires.is_empty() && !self.air_burns(at.body as usize) {
            Check::new("Air", Go::No, "nothing burns in this air: float on a hydrogen valve and hydrogen tanks")
        } else if burns {
            Check::new("Fuel", Go::Go, "the burner has fuel")
        } else if gas && (tanks > 0 || a.kept.float.gas + a.kept.float.store > 0.0) {
            Check::new("Fuel", Go::Go, "floats on hydrogen")
        } else if a.fires.is_empty() && a.valves.is_empty() {
            Check::new("Fuel", Go::No, "nothing to fuel yet: the burner comes first")
        } else if a.fires.is_empty() {
            Check::new("Fuel", Go::No, "the hydrogen valve has no gas: put a hydrogen tank in it")
        } else {
            Check::new("Fuel", Go::No, "the balloon burner is empty: put wood, charcoal or coal in it")
        };
        let drive = match (a.rig.props, a.steam + a.wired) {
            (0, _) => Check::new("Propellers", Go::Care, "none that look along the nose: it goes with the wind"),
            (n, 0) => Check::new("Propellers", Go::Care, format!("{}, and no engine or motor to turn {}", count(n as usize, "propeller"), if n == 1 { "it" } else { "them" })),
            (n, _) => Check::new("Propellers", Go::Go, count(n as usize, "propeller")),
        };
        let fire = gas.then(|| slots(&a.engines)).filter(|_| !a.engines.is_empty()).map(|_| " Fire can light the hydrogen: use electric motors.".to_string());
        (a, vec![bag, weight, fuel, drive], fire)
    }

    /// What stands wrong with the airship of `steps` round the wheel at `at`, line by line.
    pub(super) fn airship_faults(&self, at: Block, steps: &[IVec3]) -> Vec<Check> {
        self.fitted(at, steps).1
    }

    /// The airship of `steps` round the wheel at `at` allowed off the ground, client i at its wheel: what its pilot is told, if
    /// anything is not as it should be, and what its bag still holds; or why not.
    pub(super) fn airship_ready(&self, i: usize, at: Block, steps: &[IVec3]) -> Result<(Option<String>, Kept), String> {
        let (a, list, fire) = self.fitted(at, steps);
        // (in creative every fire has fuel)
        if let Some(no) = list.iter().find(|c| c.go == Go::No && !(self.clients[i].creative && c.name == "Fuel")) {
            return Err(no.say.clone());
        }
        // (the worst alone: it is a card, of four lines; the list at the wheel has them all)
        let care = fire.or_else(|| list.iter().find(|c| c.go == Go::Care).map(|c| format!(" {}: {}.", c.name, c.say)));
        // (its keys stand at the left of the screen, `modes` in the client)
        Ok((care.map(|c| format!("Aboard:{c}")), a.kept))
    }

    /// Airship k, a tick after it moved: once a second a fire aboard may set its hydrogen alight, and its pilot hears when its fuel runs low.
    pub(super) fn airship_after(&mut self, k: usize) {
        let s = &self.ships[k];
        let Some(a) = self.bags.get_mut(&s.body) else { return };
        // (at most four times a second)
        let now = ((a.burn * 8.0).ceil() as u8, a.turned > 0.0);
        if now != a.told && self.tick.is_multiple_of(5) || self.tick.is_multiple_of(2 * TICK_HZ as u64) {
            a.told = now;
            self.clients.iter().for_each(|c| c.link.send(ToClient::Airship { body: s.body, burn: now.0, turned: now.1 }));
        }
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let (id, helm) = (s.body, s.helm);
        let Some((body, a)) = self.world.rigid.get(id).zip(self.bags.get(&id)) else { return };
        let vol = a.rig.bag.volume.max(1.0);
        // (the same for everyone who runs this world)
        let dice = |n: u64, of: u64| fnv(0xcbf2_9ce4_8422_2325, &[n.to_le_bytes(), (id as u64).to_le_bytes()].concat()).is_multiple_of(of);
        let now = self.tick0.wrapping_add(self.tick) / TICK_HZ as u64;
        let alight = a.kept.float.gas > CATCHES * vol && (0..2).any(|f| a.lit[f] && dice(now, ODDS[f]));
        if alight {
            let cloth: Vec<IVec3> = cells(body).filter(|(c, m)| airship::is_cloth(*m) && dice((c.x + 100 * c.y + 10_000 * c.z) as u64 + now, BURNT)).map(|c| c.0).collect();
            let mut kept = a.kept;
            (kept.float.gas, kept.float.store) = (0.0, 0.0);
            let body = self.world.rigid.get_mut(id).expect("found above");
            for c in &cloth {
                body.set_cell(*c, AIR);
            }
            let (shell, area, all, new) = (ship::shell(body), ship::area(body), Craft::of(&body.cells), Aloft::of(body, helm, kept));
            self.world.rigid.changed(id);
            self.bags.insert(id, new);
            let s = &mut self.ships[k];
            s.shell = shell;
            s.craft = Craft { area, ..all };
            self.tell_aboard(&self.ships[k], Tone::Bad, "fire", &format!("The hydrogen caught fire! It is gone, and {} burnt. The airship sinks.", count(cloth.len(), "block of cloth").replace("block of cloths", "blocks of cloth")));
            return;
        }
        let creative = self.free_fire(s);
        let rho = self.air_at(body.pos).map_or(0.0, |a| a.rho);
        let left = a.reading(s, rho, true, creative).left;
        let low = left.is_some_and(|l| (l as f64) < LOW_S);
        let was = a.low;
        if low && !was && s.flew {
            self.tell_aboard(s, Tone::Care, "fuel", "The burner is almost out of fuel: put wood or coal in it, or land");
        }
        self.bags.get_mut(&id).expect("found above").low = low;
    }

    /// Client i's place button on the burner, engine or valve at cell `at` of flying airship k: the fuel or tank in hand goes in, or it tells
    /// what is in it.
    pub(super) fn feed(&mut self, i: usize, k: usize, at: IVec3, m: u16) {
        if self.clients[i].busy(self.tick, 4) {
            return;
        }
        let fills = AIRSHIPS.of(m).is_some_and(|p| p.fills);
        let name = BLOCKS.get(m).map_or("", |d| d.name.as_str());
        let fits = |item: u16| if fills { item == tank().0 } else { heat(item).is_some() };
        let c = &mut self.clients[i];
        let hand = c.hand as usize;
        let held = c.slots.get(hand).copied().flatten().filter(|s| fits(s.item));
        let chests = &mut self.ships[k].chests;
        let n = chests.iter().position(|c| c.0 == at).unwrap_or_else(|| {
            chests.push((at, vec![None; items::CHEST_SLOTS]));
            chests.len() - 1
        });
        let slots = &mut chests[n].1;
        let line = match held.map(|h| (h, loader::stow(slots, h))) {
            Some((h, Some(new))) => {
                *slots = new;
                c.slots[hand] = None;
                c.inv_dirty = true;
                format!("{} {} into the {name}", h.n, ITEMS.name(h.item))
            }
            Some((_, None)) => format!("The {name} is full"),
            None => {
                let has: u32 = slots.iter().flatten().filter(|s| fits(s.item)).map(|s| s.n as u32).sum();
                format!("The {name} holds {has} {}. Use it with {} in hand to put more in", if fills { "full hydrogen tanks" } else { "pieces of fuel" }, if fills { "a hydrogen tank" } else { "wood, charcoal or coal" })
            }
        };
        c.tell(Notice::told(Tone::Info, "fuel", &line));
    }

    /// The airship of body `id` stands as the blocks `to` round its wheel at `helm`: what its bag holds stays with it, and what it touches is
    /// remembered as none of it.
    pub(super) fn moor_airship(&mut self, id: u32, helm: Block, to: &[Block]) {
        let Some(a) = self.bags.remove(&id) else { return };
        let mine: BTreeSet<PileKey> = to.iter().map(|b| key(*b)).collect();
        let beside = to.iter().flat_map(|b| ships::SIDES.iter().chain(&airship::EDGES).filter_map(|d| ships::step(&self.world, *b, *d))).filter(|b| !mine.contains(&key(*b)) && self.world.edit(*b).is_some_and(|m| m != AIR));
        let shore: BTreeMap<PileKey, Block> = beside.map(|b| (key(b), b)).collect();
        self.moored.insert(key(helm), Moor { kept: a.kept, shore: shore.into_values().collect() });
    }

    /// The bags of the airships that stand, cooling; those of ships that are gone let go. Every tick.
    pub(super) fn cool_airships(&mut self) {
        let ships = &self.ships;
        self.bags.retain(|id, _| ships.iter().any(|s| s.body == *id));
        for m in self.moored.values_mut() {
            m.kept.float.hot *= 1.0 - AIRSHIPS.loses / AIRSHIPS.heat * self.dt;
            if m.kept.float.hot < 1e-3 {
                m.kept.float.hot = 0.0;
            }
        }
    }

    pub(super) fn airships_file(&self) -> AirshipsFile {
        let block = |k: &PileKey| Block { body: k.0, face: k.1, pos: IVec3::new(k.2, k.3, k.4) };
        AirshipsFile { aloft: self.bags.iter().map(|(id, a)| (*id, a.kept)).collect(), moored: self.moored.iter().map(|(k, m)| (block(k), m.clone())).collect() }
    }

    /// The bags of a save put back, after its ships: every ship whose helm is a wheel has one.
    pub(super) fn load_airships(&mut self, f: &AirshipsFile) {
        self.moored = f.moored.iter().map(|(b, m)| (key(*b), m.clone())).collect();
        for s in &mut self.ships {
            let Some(b) = self.world.rigid.get(s.body).filter(|b| airship::is_wheel(b.cell(s.helm))) else { continue };
            s.landing = false;
            self.bags.insert(s.body, Aloft::of(b, s.helm, f.aloft.iter().find(|a| a.0 == s.body).map_or(Kept::default(), |a| a.1)));
        }
    }
}
