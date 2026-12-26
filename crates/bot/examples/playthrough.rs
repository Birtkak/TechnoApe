//! The Steam Age played by a bot, from bare hands, by the survival rules on the player protocol (roadmap "Next" 3):
//!   playthrough seed=1337 planet=6144          as fast as the PC goes, a JSON line a milestone in game time
//!   playthrough keep=1, then from=out/playthrough-5   saves after each stage, and carries on after the fifth
//!   playthrough survey=1 ...                   how far what the age needs lies from the spawn
//!   playthrough watch=1 [port=7790]            at the pace of the clock, in a window through the bot's eyes
//! It knows where everything lies (no searching), and headless a way over `HOP` m is a teleport charged at walking
//! speed; both are counted in its last line. Nothing is given: `need` gathers, crafts and smelts.

// the engine's prints, which outlive their reader (std's abort the process when the pipe closes)
#[macro_use(eprintln, println)]
extern crate engine;

use bot::{Bot, Cmd};
use engine::blocks::BLOCKS;
use engine::furnace::{CRUCIBLE, FUEL, IN, IN2, MOULD, OUT};
use engine::items::{CRAFT_AT, HOTBAR, WORN};
use engine::net::TICK_HZ;
use engine::phys;
use engine::recipes::{Recipe, Work, RECIPES};
use engine::clutter::{self, CLUTTER};
use engine::items::ITEMS;
use engine::world::{Block, World};
use glam::{DVec3, IVec3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// The columns within `r` metres of `p` on the home, nearest first: each one's first cell over the generated ground.
fn columns(w: &World, p: DVec3, r: i32) -> Vec<Block> {
    let b = &w.bodies[0];
    let up = (p - b.centre).normalize();
    let (e, f) = up.any_orthonormal_pair();
    let mut at: Vec<(i32, i32)> = (-r..=r).flat_map(|x| (-r..=r).map(move |y| (x, y))).filter(|(x, y)| x * x + y * y <= r * r).collect();
    at.sort_by_key(|(x, y)| x * x + y * y);
    let mut seen = HashSet::new();
    at.into_iter()
        .map(|(x, y)| {
            let c = w.block_at(b.centre + (up * b.radius + e * x as f64 + f * y as f64).normalize() * b.radius);
            Block { pos: IVec3::new(c.pos.x, c.pos.y, 0), ..c }
        })
        .filter(|c| seen.insert(*c))
        .map(|c| ground(w, c))
        .collect()
}

/// The first cell over the generated ground of `c`'s column (a trunk may stand in it).
fn ground(w: &World, c: Block) -> Block {
    let b = &w.bodies[0];
    let z = b.layer_of(b.col_height(c.face, c.pos.x, c.pos.y) + 0.1).floor() as i32;
    let mut c = Block { pos: IVec3::new(c.pos.x, c.pos.y, z), ..c };
    for _ in 0..3 {
        if ["air", "log"].iter().any(|n| name(w.block(c)).ends_with(n)) {
            break;
        }
        c.pos.z += 1;
    }
    c
}

/// A dry cell to stand in: three of air over solid ground.
fn open(w: &World, c: Block) -> bool {
    (0..3).all(|z| w.block(Block { pos: c.pos + IVec3::Z * z, ..c }) == 0) && BLOCKS.solid(w.block(Block { pos: c.pos - IVec3::Z, ..c })) && w.water_surface(w.block_centre(c)).is_none()
}

fn name(m: u16) -> &'static str {
    if m == 0 { "air" } else { ITEMS.name(m) }
}

/// Metres over the ground from `a` to `b`.
fn over(w: &World, a: DVec3, b: DVec3) -> f64 {
    let t = &w.bodies[0];
    (a - t.centre).angle_between(b - t.centre) * t.radius
}

/// How far the things the Steam Age needs lie from `p`: the nearest, and how many within 100 m.
fn survey(w: &World, p: DVec3, t: f64) {
    let mut near: BTreeMap<String, (f64, u32)> = BTreeMap::new();
    let mut see = |n: String, d: f64| {
        let e = near.entry(n).or_insert((d, 0));
        e.0 = e.0.min(d);
        e.1 += (d < 100.0) as u32;
    };
    for c in columns(w, p, 400) {
        let d = over(w, p, w.block_centre(c));
        if let Some(th) = clutter::thing_at(w, c, t, 1.0, false, |_, _| true) {
            if let Some((item, _)) = CLUTTER[th.row].item() {
                see(format!("loose {}", name(item)), d);
            }
        }
        for dz in 0..4 {
            let m = w.block(Block { pos: c.pos - IVec3::Z * dz, ..c });
            if m != 0 && (dz == 1 || ["clay", "sand", "limestone", "copper gravel", "tin gravel", "bog iron", "malachite"].contains(&name(m)) || name(m).ends_with("log")) {
                see(name(m).into(), d);
                break;
            }
        }
    }
    let b = &w.bodies[0];
    let mut ores: HashMap<u16, (f64, f64)> = HashMap::new();
    for o in &b.ores {
        let m = o.middle(b);
        let d = over(w, p, b.centre + m);
        let depth = b.height(m.normalize()) - m.length() - if o.at.z < 5.0 { 0.0 } else { o.h };
        let e = ores.entry(o.kind).or_insert((d, depth));
        if d < e.0 {
            *e = (d, depth);
        }
    }
    let ores: BTreeMap<&str, String> = ores.iter().filter_map(|(k, (d, z))| Some((engine::ore::MINERALS.kinds.get(*k as usize)?.name.as_str(), format!("{d:.0} m away, top {z:.0} m down")))).collect();
    let f = b.locate(p);
    println!("{{\"survey\":{:?},\"season\":{:?},\"biome\":{:?}}}", near.iter().map(|(n, (d, k))| format!("{n} {d:.0} m ({k})")).collect::<Vec<_>>(), engine::sky::season_name((p - b.centre).normalize(), t, w.sky.year), b.biome_at(f.0, f.1, f.2, (p - b.centre).normalize()).map(|k| &engine::biomes::ROWS.biomes[k as usize].name));
    println!("{{\"ores\":{ores:?}}}");
    // (every biome of the planet, by its nearest ground: 64 ways out, a look every 100 m)
    let up = (p - b.centre).normalize();
    let (e, n) = up.any_orthonormal_pair();
    let mut lands: BTreeMap<&str, f64> = BTreeMap::new();
    for m in (0..(std::f64::consts::PI * b.radius) as usize).step_by(100) {
        for k in 0..64 {
            let (s, c) = (k as f64 / 64.0 * std::f64::consts::TAU).sin_cos();
            let (sa, ca) = (m as f64 / b.radius).sin_cos();
            let d = up * ca + (e * c + n * s) * sa;
            let f = b.locate(b.centre + d * b.radius);
            if let Some(k) = b.biome_at(f.0, f.1, f.2, d) {
                lands.entry(&engine::biomes::ROWS.biomes[k as usize].name).or_insert(m as f64);
            }
        }
    }
    println!("{{\"lands\":{lands:?}}}");
    // every rock within 6 m of the open ground, over the whole planet: a column in 48 each way
    let (mut rocks, mut land): (BTreeMap<&str, (u32, f64)>, u32) = Default::default();
    for (f, i, j) in (0..6).flat_map(|f| (0..b.n / 48).flat_map(move |i| (0..b.n / 48).map(move |j| (f, i * 48 + 24, j * 48 + 24)))) {
        let c = ground(w, Block { body: 0, face: f, pos: IVec3::new(i, j, 0) });
        if w.water_surface(w.block_centre(c)).is_some() {
            continue;
        }
        land += 1;
        let seen: HashSet<&str> = (1..=6).filter_map(|z| BLOCKS.get(w.block(Block { pos: c.pos - IVec3::Z * z, ..c }))).filter(|d| d.rubble.is_some()).map(|d| d.name.as_str()).collect();
        for n in seen {
            let (e, d) = (rocks.entry(n).or_insert((0, f64::MAX)), over(w, p, w.block_centre(c)));
            *e = (e.0 + 1, e.1.min(d));
        }
    }
    println!("{{\"rocks\":{:?}}}", rocks.iter().map(|(n, (k, d))| format!("{n} {:.1} % of the land, {d:.0} m", *k as f64 * 100.0 / land as f64)).collect::<Vec<_>>());
}


/// Headless, a longer way than this (m) is a teleport charged at walking speed.
const HOP: f64 = 60.0;

/// Where the bot gets what nothing makes.
enum Raw {
    /// Lying or growing on the ground.
    Thing,
    /// Dug from the ground's top cell or a trunk: the blocks that give it.
    Dug(&'static [&'static str]),
    /// In the nearest ore body of that kind (data/minerals.toml).
    Ore(&'static str),
}

/// The machines it runs on its boiler's line.
const MACHINES: &[&str] = &["trip hammer", "wire drawer", "vacuum pump"];

/// `net::Animal::act` of one that charges.
const CHARGE: u8 = 5;

/// The bedrock the land is made of (data/rocks.toml).
const ROCKS: &[&str] = &["stone", "granite", "gneiss", "sandstone", "shale", "limestone", "slate", "marble", "quartzite", "schist", "tuff", "andesite", "basalt", "gabbro"];

const LOGS: &[&str] = &["log", "oak log", "birch log", "pine log", "willow log"];

fn raw(item: &str) -> Option<Raw> {
    Some(match item {
        "shells" | "flint" | "twig" | "loose stone" | "plant fibre" | "berries" => Raw::Thing,
        "log" => Raw::Dug(LOGS),
        "clay" => Raw::Dug(&["clay"]),
        "sand" => Raw::Dug(&["sand"]),
        "copper gravel" => Raw::Dug(&["copper gravel"]),
        "tin gravel" => Raw::Dug(&["tin gravel"]),
        "limestone rubble" => Raw::Dug(&["limestone"]),
        "stone rubble" => Raw::Dug(ROCKS),
        "malachite rubble" => Raw::Ore("copper cap"),
        "cassiterite rubble" => Raw::Ore("tin vein"),
        "bog iron" => Raw::Ore("bog iron"),
        "galena rubble" => Raw::Ore("lead pocket"),
        _ => return None,
    })
}

struct Run {
    s: server::Server,
    b: Bot,
    ticks: u64,
    watch: bool,
    /// Ticks a wall clock tick, watched: over 1 in a long wait.
    rate: f64,
    next: Instant,
    window: Option<std::process::Child>,
    /// Cells taken, dug or given up on.
    done: HashSet<Block>,
    /// Cells the way it walks now turned out not to go through.
    walls: HashSet<Block>,
    stations: HashMap<&'static str, Block>,
    /// The boiler's cell; its line runs along the grid's +i from it.
    line: Option<Block>,
    hops: u32,
    hopped: f64,
    climbed: u32,
    waited: f64,
    /// Seconds spent warming at a fire, and whether it looks after itself now.
    warmed: f64,
    caring: bool,
    deaths: u32,
    health: u8,
    last: f64,
    /// The stages done, and whether each is saved (`keep=1`).
    stage: usize,
    keep: bool,
    /// The save it carried on from (`from=`), and whether a watched run's time ran faster than the clock.
    from: Option<String>,
    sped: bool,
}

type Res<T = ()> = Result<T, String>;

impl Run {
    fn secs(&self) -> f64 {
        self.ticks as f64 / TICK_HZ
    }

    fn tick(&mut self) {
        self.b.tick();
        self.s.tick();
        self.ticks += 1;
        // a biter that charges is hit back with what is in hand, as fast as hits count
        if self.ticks % 11 == 0 && self.b.animals.values().any(|a| a.act == CHARGE && DVec3::from_array(a.pos).distance(self.b.pos) < engine::herds::HIT_REACH) {
            self.b.exec(&Cmd::Hit);
        }
        if let Some(why) = self.b.died.take() {
            self.deaths += 1;
            println!("{{\"t\":{:.0},\"died\":{why:?},\"hunger\":{}}}", self.secs(), self.b.vitals.1);
        }
        if self.b.vitals.0 < self.health {
            println!("{{\"t\":{:.0},\"health\":{},\"breath\":{},\"hunger\":{},\"core\":{:.1},\"felt\":{:.1},\"animals\":{}}}", self.secs(), self.b.vitals.0, self.b.vitals.2, self.b.vitals.1, self.b.core as f64 / 10.0, self.w().felt(self.b.pos + self.up() * engine::world::FELT_AT, None).temp, self.b.animals_json());
        }
        self.health = self.b.vitals.0;
        if self.watch {
            if self.window.as_mut().is_some_and(|w| w.try_wait().is_ok_and(|e| e.is_some())) {
                println!("{{\"watch\":\"the window was closed\",\"t\":{:.0}}}", self.secs());
                std::process::exit(0);
            }
            self.next += Duration::from_secs_f64(1.0 / TICK_HZ / self.rate);
            let now = Instant::now();
            // (a late tick is not caught up in a burst)
            self.next = self.next.max(now - Duration::from_millis(100));
            std::thread::sleep(self.next.saturating_duration_since(now));
        }
    }

    fn wait(&mut self, s: f64) {
        (0..(s * TICK_HZ).ceil() as u64).for_each(|_| self.tick());
    }

    /// A long wait: watched, the whole server's time runs faster, and the chat says so.
    fn long(&mut self, s: f64, why: &str) {
        self.waited += s;
        if self.watch && s > 12.0 {
            self.say(&format!("{why}: {s:.0} s, time runs 8x"));
            self.fast(s);
        } else {
            self.wait(s);
        }
    }

    /// `s` seconds at 8x when watched (headless it runs as fast as the PC goes anyway).
    fn fast(&mut self, s: f64) {
        (self.rate, self.sped) = (8.0, true);
        self.wait(s);
        self.rate = 1.0;
    }

    fn say(&mut self, line: &str) {
        println!("{{\"t\":{:.0},\"say\":{line:?}}}", self.secs());
        if self.watch {
            self.b.exec(&Cmd::Say(line.into()));
        }
    }

    fn act(&mut self, c: Cmd) {
        self.b.exec(&c);
        self.tick();
        while self.b.busy() {
            self.tick();
        }
        self.wait(0.1);
    }

    fn w(&self) -> &World {
        self.b.world.as_ref().expect("welcomed")
    }
    fn at(&self, b: Block) -> DVec3 {
        self.w().block_centre(b) - self.b.pos
    }
    fn up(&self) -> DVec3 {
        phys::up(self.w(), self.b.pos)
    }
    /// Metres along the ground to `b`.
    fn flat(&self, b: Block) -> f64 {
        self.at(b).reject_from(self.up()).length()
    }
    fn look(&mut self, b: Block) {
        self.act(Cmd::Look(self.at(b)));
    }

    /// How many of the items `any` names it holds.
    fn have_of(&self, ok: impl Fn(u16) -> bool) -> u32 {
        self.b.slots.iter().flatten().filter(|s| ok(s.item)).map(|s| s.n as u32).sum()
    }
    fn have(&self, item: &str) -> u32 {
        self.have_of(|i| is(item, i))
    }

    /// Foot path to within `gap` m of `to`, round walls and steps; nearest reachable cell if `STEPS` run out.
    // shortcut: one face of the planet only: over a seam it goes straight, and hops when that fails
    fn path(&self, to: Block, gap: f64) -> Vec<Block> {
        const STEPS: usize = 30_000;
        let w = self.w();
        let from = w.block_at(self.b.pos + self.up() * 0.3);
        if from.face != to.face {
            return vec![to];
        }
        let solid = |b: Block, z: i32| BLOCKS.solid(w.block(Block { pos: b.pos + IVec3::Z * z, ..b }));
        let stands = |b: Block| !solid(b, 0) && !solid(b, 1) && solid(b, -1) && !self.walls.contains(&b) && !name(w.block(b)).contains("fire");
        let far = |b: Block| { let d = (b.pos - to.pos).as_dvec3(); d.x.hypot(d.y) };
        let mut cells = vec![(from, usize::MAX, 0.0f64)];
        let mut known: HashMap<Block, usize> = [(from, 0)].into();
        let mut heap = std::collections::BinaryHeap::from([(std::cmp::Reverse((far(from) * 100.0) as u64), 0usize)]);
        let (mut best, mut n) = (0, 0);
        while let Some((_, k)) = heap.pop() {
            let (b, _, g) = cells[k];
            if far(b) < far(cells[best].0) {
                best = k;
            }
            n += 1;
            if far(b) <= gap.max(0.5) || n > STEPS {
                break;
            }
            for (x, y) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let side = |x: i32, y: i32, z: i32| Block { pos: b.pos + IVec3::new(x, y, z), ..b };
                let diagonal = x != 0 && y != 0;
                // (a corner is cut only over level open cells)
                if diagonal && !(stands(side(x, 0, 0)) && stands(side(0, y, 0))) {
                    continue;
                }
                let Some(c) = (if diagonal { &[0][..] } else { &[0, 1, -1, -2, -3] }).iter().map(|&z| side(x, y, z)).find(|&c| stands(c) && (c.pos.z <= b.pos.z && !solid(c, b.pos.z - c.pos.z + 1) || c.pos.z > b.pos.z && !solid(b, 2))) else { continue };
                let wet = w.water_surface(w.block_centre(c)).is_some();
                let cost = g + if diagonal { 1.41 } else { 1.0 } + if wet { 8.0 } else { 0.0 } + (c.pos.z - b.pos.z).abs() as f64 * 0.5;
                match known.get(&c) {
                    Some(&k) if cells[k].2 <= cost => continue,
                    _ => {}
                }
                known.insert(c, cells.len());
                heap.push((std::cmp::Reverse(((cost + far(c)) * 100.0) as u64), cells.len()));
                cells.push((c, k, cost));
            }
        }
        let mut way = Vec::new();
        let mut k = best;
        while k != usize::MAX {
            way.push(cells[k].0);
            k = cells[k].1;
        }
        way.reverse();
        // only where it turns or climbs
        let turn = |i: usize| i + 1 == way.len() || way[i].pos - way[i - 1].pos != way[i + 1].pos - way[i].pos;
        (1..way.len()).filter(|&i| turn(i)).map(|i| way[i]).collect()
    }

    /// Walks to within `gap` m of `b` along the ground; far headless ways hop, and so does one it cannot walk.
    fn go(&mut self, b: Block, gap: f64) -> Res {
        for _ in 0..12 + (self.flat(b) / 20.0) as u32 {
            let left = self.flat(b);
            if left <= gap + 0.5 {
                return Ok(());
            }
            if left > HOP && !self.watch {
                self.hop(b);
                continue;
            }
            // (a far way in legs: the plan reaches some 60 m)
            let leg = if left > 80.0 {
                let w = self.w();
                ground(w, w.block_at(self.b.pos + self.at(b).reject_from(self.up()).normalize() * 60.0))
            } else {
                b
            };
            let way = self.path(leg, if leg == b { gap } else { 3.0 });
            let last = way.len().saturating_sub(1);
            if way.is_empty() {
                break;
            }
            'way: for (k, &c) in way.iter().enumerate() {
                self.b.exec(&Cmd::Walk(self.at(c).reject_from(self.up())));
                let (mut from, mut n) = (self.flat(c), 0);
                while self.b.busy() && (k == last || self.flat(c) > 0.45) {
                    self.tick();
                    n += 1;
                    if n % 30 == 0 {
                        if from - self.flat(c) < 0.4 {
                            // something stands there the plan did not see: round it
                            self.walls.insert(c);
                            break 'way;
                        }
                        from = self.flat(c);
                    }
                }
            }
            // (no nearer than it was: it is cut off)
            if self.flat(b) > left - 1.0 {
                break;
            }
        }
        self.walls.clear();
        if self.flat(b) > gap + 0.5 {
            self.hop(b);
        }
        Ok(())
    }

    /// A teleport to dry open ground 2 m or more from `b`, its way charged at walking speed before it.
    fn hop(&mut self, b: Block) {
        let w = self.w();
        let to = w.block_centre(b);
        // (level with it first: beside a cliff the nearest open cell can be 60 m over it)
        let land = |dz: i32| columns(w, to, 12).into_iter().find(|&c| open(w, c) && (c.pos.z - b.pos.z).abs() <= dz && w.block_centre(c).distance(to) > 2.0 && !self.done.contains(&c));
        let c = land(2).or_else(|| land(5)).or_else(|| land(i32::MAX)).unwrap_or(b);
        let p = w.block_centre(c) - phys::up(w, to) * 0.45;
        let d = over(w, self.b.pos, p);
        let up = phys::up(w, to);
        println!("{{\"t\":{:.0},\"hop\":{d:.0},\"left_to_go\":{:.1},\"up\":{:.1},\"to\":{:?},\"wet\":{}}}", self.secs(), self.flat(b), (to - self.b.pos).dot(up), name(w.block(b)), w.water_surface(to + up).is_some());
        (self.hops, self.hopped) = (self.hops + 1, self.hopped + d);
        if self.watch {
            self.say(&format!("the way is blocked: the time to walk {d:.0} m at 8x, then a skip"));
        }
        self.fast(d / phys::WALK);
        self.b.exec(&Cmd::Spawn(p));
        self.wait(0.2);
        self.b.exec(&Cmd::Walk(DVec3::ZERO));
        self.wait(0.5);
    }

    /// Stands some 3 m from fire `b`: within reach of it, and out of the heat that kills in a minute or two at arm's length.
    fn beside(&mut self, b: Block) -> Res {
        self.by(b, 2.8..4.0)
    }
    fn by(&mut self, b: Block, off: std::ops::Range<f64>) -> Res {
        let w = self.w();
        let far = |c: Block| w.block_centre(c).distance(w.block_centre(b));
        let c = columns(w, w.block_centre(b), 5).into_iter().filter(|&c| open(w, c) && off.contains(&far(c))).min_by(|&x, &y| {
            let d = |c| w.block_centre(c).distance(self.b.pos);
            d(x).total_cmp(&d(y))
        });
        self.go(c.unwrap_or(b), if c.is_some() { 0.3 } else { 1.6 })
    }

    /// The nearest cell `pick` finds in the columns round the bot.
    fn nearest(&self, pick: impl Fn(&World, Block) -> Option<Block>) -> Option<Block> {
        let w = self.w();
        [12, 40, 130, 400].iter().find_map(|&r| columns(w, self.b.pos, r).into_iter().filter_map(|c| pick(w, c)).find(|b| !self.done.contains(b)))
    }

    /// The slot brought to the hotbar and in hand; None the first empty hotbar slot or the last.
    fn hold(&mut self, slot: Option<usize>) {
        let k = match slot {
            Some(k) if k < HOTBAR => k,
            Some(k) => {
                let to = (0..HOTBAR).find(|&h| self.b.slots[h].is_none()).unwrap_or(HOTBAR - 1);
                let n = self.b.slots[k].map_or(0, |s| s.n);
                self.act(Cmd::Shift(k as u16, to as u16, n));
                to
            }
            None => (0..HOTBAR).find(|&h| self.b.slots[h].is_none()).unwrap_or(0),
        };
        self.act(Cmd::Hold(k as u8));
    }
    fn slot(&self, ok: impl Fn(u16) -> bool) -> Option<usize> {
        self.b.slots.iter().position(|s| s.is_some_and(|s| ok(s.item)))
    }

    /// Digs `b` with the best tool held, standing beside it, and picks up what falls.
    fn dig(&mut self, b: Block) -> Res {
        let m = self.w().block(b);
        let d = BLOCKS.get(m).ok_or("nothing to dig")?;
        let time = |k: usize| engine::edit::block_time(d, engine::items::tool_at(&self.b.slots, k));
        let best = (0..self.b.slots.len().min(CRAFT_AT)).min_by(|&a, &c| time(a).total_cmp(&time(c))).filter(|&k| time(k) < d.hardness);
        self.hold(best);
        let held = self.have_of(|_| true);
        self.look(b);
        self.act(Cmd::Dig(self.at(b)));
        if self.w().block(b) == m {
            self.done.insert(b);
            return Err(format!("digging {} did nothing", d.name));
        }
        // rock breaks to rubble where it was, or where that fell: that is dug in turn
        if let Some(r) = d.rubble {
            self.wait(0.3);
            let lies = (0..6).map(|z| Block { pos: b.pos - IVec3::Z * z, ..b }).find(|&c| self.w().block(c) == r);
            return lies.map_or(Ok(()), |c| self.dig(c));
        }
        for _ in 0..30 {
            if self.have_of(|_| true) > held {
                return Ok(());
            }
            self.tick();
        }
        // it lies out of reach: over to it
        self.b.exec(&Cmd::Walk(self.at(b).reject_from(self.up())));
        self.wait(1.5);
        Ok(())
    }

    /// Gathers until it holds `n` of the raw `item`.
    fn gather(&mut self, item: &str, n: u32) -> Res {
        let from = raw(item).ok_or(format!("no source known for {item}"))?;
        let mut misses = 0;
        let mut said = 0;
        while self.have(item) < n {
            self.care()?;
            self.tidy(3, |i| is(item, i));
            let have = self.have(item);
            if have >= said {
                self.say(&format!("gathering {item} {have}/{n}"));
                said = have + (n / 3).max(3);
            }
            let got = match &from {
                Raw::Thing => {
                    let t = self.w().time;
                    let b = self.nearest(|w, c| clutter::thing_at(w, c, t, 1.0, false, |_, _| true).and_then(|th| CLUTTER[th.row].item()).filter(|g| is(item, g.0)).map(|_| c)).ok_or(format!("no {item} within 400 m"))?;
                    self.go(b, 0.6)?;
                    self.done.insert(b);
                    self.look(b);
                    self.act(Cmd::Pick(self.at(b)));
                    // (a cut plant's fibre lies a second before it is picked up)
                    for _ in 0..30 {
                        if self.have(item) > have {
                            break;
                        }
                        self.tick();
                    }
                    self.have(item) > have
                }
                Raw::Dug(blocks) => {
                    let b = self.nearest(|w, c| {
                        // (a trunk stands in the column's first cell over the ground; all else is the ground's top, dry)
                        let top = Block { pos: c.pos - IVec3::Z, ..c };
                        let is = |b: Block| blocks.contains(&name(w.block(b)));
                        if item == "stone rubble" {
                            // (bedrock: under the soil, as deep as a pit a player digs for it)
                            return (0..6).map(|z| Block { pos: top.pos - IVec3::Z * z, ..top }).find(|&b| is(b)).filter(|_| open(w, c));
                        }
                        if item == "clay" {
                            // (under a metre or two of a bed's sand, waded to)
                            let waded = w.block(c) == 0 && w.water_surface(w.block_centre(Block { pos: c.pos + IVec3::Z, ..c })).is_none();
                            return (0..3).map(|z| Block { pos: top.pos - IVec3::Z * z, ..top }).find(|&b| is(b)).filter(|_| waded);
                        }
                        if is(c) { Some(c) } else { (is(top) && w.block(c) == 0 && w.water_surface(w.block_centre(Block { pos: c.pos + IVec3::Z, ..c })).is_none()).then_some(top) }
                    }).ok_or(format!("no {item} within 400 m"))?;
                    self.go(b, 1.0)?;
                    self.done.insert(b);
                    // (the soil over it first, from the top)
                    for z in (1..7).rev() {
                        let over = Block { pos: b.pos + IVec3::Z * z, ..b };
                        if !LOGS.contains(&name(self.w().block(b))) && BLOCKS.solid(self.w().block(over)) {
                            self.dig(over)?;
                        }
                    }
                    let mut ok = self.dig(b).is_ok();
                    // the trunk over it, as far as an arm reaches
                    for dz in 1..5 {
                        let up = Block { pos: b.pos + IVec3::Z * dz, ..b };
                        if blocks.contains(&name(self.w().block(up))) && name(self.w().block(up)).ends_with("log") {
                            ok |= self.dig(up).is_ok();
                        }
                    }
                    ok && self.have(item) > have
                }
                Raw::Ore(kind) => {
                    self.mine(kind, item, n)?;
                    self.have(item) > have
                }
            };
            misses = if got { 0 } else { misses + 1 };
            if misses > 40 {
                return Err(format!("40 tries in a row gave no {item}: {}/{n}", self.have(item)));
            }
        }
        Ok(())
    }

    /// In a flooded shaft (ore lies under the ground water): down with the down key held, and up for air in time (it rises 0.6 m/s: good for some 8 m of water).
    fn dive(&mut self) -> bool {
        let wet = |r: &Run| r.w().water_surface(r.b.pos + r.up() * 0.3).is_some();
        if !wet(self) {
            self.b.exec(&Cmd::Crouch(false));
            return false;
        }
        if self.b.vitals.2 <= 9 {
            self.b.exec(&Cmd::Crouch(false));
            for _ in 0..60 {
                if self.b.vitals.2 >= 20 {
                    break;
                }
                self.wait(0.5);
            }
        }
        self.b.exec(&Cmd::Crouch(true));
        self.wait(0.6);
        true
    }

    /// Room in the pack: a pick-up that does not fit is refused. Sorted, then what no later stage needs is thrown.
    fn tidy(&mut self, room: usize, wanted: impl Fn(u16) -> bool) {
        const JUNK: &[&str] = &["dirt", "grass", "flint", "copper gravel", "gravel", "mud", "silt", "flint pick", "pick head mould", "saw blade mould", "pebbles", "fallen leaves", "dolomite", "bamboo", "glass"];
        let free = |r: &Run| engine::items::usable(&r.b.slots).filter(|&k| r.b.slots[k].is_none()).count();
        if free(self) >= room {
            return;
        }
        self.act(Cmd::Sort);
        self.wait(0.2);
        for k in 0..CRAFT_AT {
            let Some(st) = self.b.slots[k] else { continue };
            let n = name(st.item);
            let ore = ["malachite rubble", "cassiterite rubble", "galena rubble"].contains(&n);
            if !wanted(st.item) && (JUNK.contains(&n) || n.ends_with(" grass") || n.ends_with(" leaves") || n.ends_with(" rubble") && !ore) {
                self.act(Cmd::Drop(k as u16, st.n));
            }
        }
        self.wait(0.3);
        self.say(&format!("the pack was full: {} slots free now", free(self)));
    }

    /// Digs a shaft into the nearest body of `kind` and takes its ore from there until it holds `n` of `item`.
    fn mine(&mut self, kind: &str, item: &str, n: u32) -> Res {
        self.need("copper pick", 1)?;
        if self.b.slots[WORN].is_none() {
            // seven fibre open more rows for what a shaft gives
            self.need("basket", 1)?;
            let k = self.slot(|i| is("basket", i)).ok_or("the basket is lost")?;
            self.act(Cmd::Shift(k as u16, WORN as u16, 1));
            self.wait(0.3);
            self.say(&format!("a basket worn: {} slots", engine::items::usable(&self.b.slots).count()));
        }
        let w = self.w();
        let t = &w.bodies[0];
        let block = engine::ore::MINERALS.kinds.iter().find(|k| k.name == kind).ok_or("no such ore")?.block;
        let mut bodies: Vec<&engine::ore::OreBody> = t.ores.iter().filter(|o| engine::ore::MINERALS.kinds[o.kind as usize].name == kind).collect();
        bodies.sort_by(|a, b| over(w, self.b.pos, t.centre + a.middle(t)).total_cmp(&over(w, self.b.pos, t.centre + b.middle(t))));
        // the body's shallowest cell still there
        let Some((depth, b)) = bodies.iter().find_map(|o| {
            o.columns().filter_map(|(i, j)| {
                let h = t.col_height(o.face, i, j);
                let (lo, hi) = o.span(t, i, j, h)?;
                let top = t.layer_of(h).floor() as i32;
                (lo..hi.min(top + 1)).rev().map(|z| Block { body: 0, face: o.face, pos: IVec3::new(i, j, z) }).find(|&c| w.block(c) == block && !self.done.contains(&c)).map(|c| (top - c.pos.z, c))
            }).min_by_key(|c| c.0)
        }) else { return Err(format!("no {kind} left")) };
        let d = over(w, self.b.pos, w.block_centre(b));
        self.say(&format!("to the {kind}, {d:.0} m away and {depth} m down"));
        // (rubble that does not fit in the pack is not dug, and what is thrown in a shaft comes back: room for it now)
        self.tidy(9, |_| false);
        self.go(b, 0.3)?;
        // (a hop lands beside it: the last steps on foot)
        self.b.exec(&Cmd::Walk(self.at(b).reject_from(self.up())));
        self.wait(1.5);
        let top = self.w().block_at(self.b.pos + self.up() * 0.1).pos.z;
        let (mut low, mut since) = (i32::MAX, self.secs());
        loop {
            let feet = self.w().block_at(self.b.pos + self.up() * 0.1);
            if feet.pos.z < low {
                (low, since) = (feet.pos.z, self.secs());
            } else if self.secs() - since > 120.0 {
                break;
            }
            if feet.pos.z <= b.pos.z + 1 || self.w().block_centre(b).distance(self.b.pos) < 3.5 {
                break;
            }
            let wet = self.dive();
            // (all its feet rest on: half over the shaft it would stand on the rim)
            let (up, w) = (self.up(), self.w());
            let (e, f) = up.any_orthonormal_pair();
            let rest: HashSet<Block> = [(0.0, 0.0), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].iter().map(|(x, y)| w.block_at(self.b.pos + (e * *x + f * *y) * 0.35 - up * 0.3)).filter(|&c| BLOCKS.solid(w.block(c))).collect();
            if rest.is_empty() && !wet {
                // (hung on a stump's edge: on toward the ore's column)
                let to = self.at(b).reject_from(up);
                self.b.exec(&Cmd::Walk(if to.length() > 0.2 { to } else { e }));
            }
            for c in rest {
                if BLOCKS.solid(self.w().block(c)) {
                    self.dig(c).or_else(|e| if BLOCKS.solid(self.w().block(c)) { Err(e) } else { Ok(()) })?;
                }
            }
            self.wait(0.4);
        }
        let down = top - self.w().block_at(self.b.pos + self.up() * 0.1).pos.z;
        let off = self.at(b);
        println!("{{\"t\":{:.0},\"shaft_m\":{down},\"ore_below_m\":{:.1},\"ore_beside_m\":{:.1}}}", self.secs(), -off.dot(self.up()), off.reject_from(self.up()).length());
        // all the ore an arm reaches, nearest first (the shaft stops up to 3.5 m over it: four or five cells under the eye)
        let rubble = BLOCKS.get(block).and_then(|d| d.rubble);
        for _ in 0..60 {
            if self.have(item) >= n {
                break;
            }
            let w = self.w();
            let eye = w.block_at(self.b.pos + self.up() * 1.2);
            let near = (-4..=4).flat_map(|x| (-4..=4).flat_map(move |y| (-5..=3).map(move |z| IVec3::new(x, y, z)))).map(|d| Block { pos: eye.pos + d, ..eye }).filter(|&c| (w.block(c) == block || Some(w.block(c)) == rubble) && !self.done.contains(&c) && w.block_centre(c).distance(self.b.pos) < 4.5).min_by(|a, b| w.block_centre(*a).distance(self.b.pos).total_cmp(&w.block_centre(*b).distance(self.b.pos)));
            let Some(c) = near else { break };
            self.done.insert(c);
            self.dive();
            if let Err(e) = self.dig(c) {
                println!("{{\"t\":{:.0},\"ore_dig\":{e:?}}}", self.secs());
            }
        }
        self.b.exec(&Cmd::Crouch(false));
        self.done.insert(b);
        if down > 1 {
            // shortcut: out by a teleport charged 2 s a metre (pillaring up its own rubble); dig stairs when a watcher minds
            self.say(&format!("out of the shaft, {down} m"));
            self.wait(down as f64 * 2.0);
            self.climbed += down as u32;
            let w = self.w();
            let me = w.block_at(self.b.pos);
            if let Some(c) = columns(w, self.b.pos, 10).into_iter().find(|&c| open(w, c) && c.pos.z > me.pos.z) {
                let p = self.w().block_centre(c) - self.up() * 0.45;
                self.b.exec(&Cmd::Spawn(p));
                self.wait(0.2);
                self.b.exec(&Cmd::Walk(DVec3::ZERO));
                self.wait(0.5);
            }
        }
        Ok(())
    }

    /// Stands `item` as a station on open level ground nearby.
    fn station(&mut self, item: &'static str) -> Res<Block> {
        if let Some(&b) = self.stations.get(item) {
            if name(self.w().block(b)) == item {
                self.go(b, 1.6)?;
                return Ok(b);
            }
        }
        self.need(item, 1)?;
        let (t, level) = (self.w().time, self.b.pos);
        let up = self.up();
        for _ in 0..4 {
            let b = self.nearest(|w, c| {
                let d = w.block_centre(c) - level;
                (open(w, c) && d.length() > 1.6 && d.dot(up).abs() < 1.2 && clutter::thing_at(w, c, t, 1.0, false, |_, _| true).is_none()).then_some(c)
            }).ok_or("no level ground")?;
            self.go(b, 1.6)?;
            let k = self.slot(|i| is(item, i));
            self.hold(k);
            self.look(b);
            self.act(Cmd::Place(self.at(b), ITEMS.named(item).unwrap()));
            self.wait(0.3);
            self.done.insert(b);
            if name(self.w().block(b)) == item {
                self.stations.insert(item, b);
                return Ok(b);
            }
        }
        Err(format!("{item} could not be placed"))
    }

    /// `item` stood in cell `b`, from where it stands now.
    fn place(&mut self, item: &str, b: Block) -> Res {
        let k = self.slot(|i| is(item, i)).ok_or(format!("no {item} to place"))?;
        self.hold(Some(k));
        self.look(b);
        self.act(Cmd::Place(self.at(b), ITEMS.named(item).unwrap()));
        self.wait(0.3);
        if self.stands(b) == item { Ok(()) } else { Err(format!("{item} could not be placed on its line: {} there", self.stands(b))) }
    }
    /// What stands in `b`, a turned twin by its own name.
    fn stands(&self, b: Block) -> &'static str {
        name(engine::edit::turned_of(self.w().block(b)))
    }
    fn on_line(&self, k: i32) -> Block {
        let b = self.line.expect("a line");
        Block { pos: b.pos + IVec3::X * k, ..b }
    }

    /// The boiler with `parts` in a row after it, whatever else stood there taken up; the bot behind the boiler.
    fn line_of(&mut self, parts: &[&'static str]) -> Res {
        for p in parts {
            if !(1..4).any(|k| self.line.is_some() && self.stands(self.on_line(k)) == *p) {
                self.need(p, 1)?;
            }
        }
        if self.line.is_none() {
            self.need("portable boiler", 1)?;
            // open level ground, a cell to stand in behind it, along the grid's +i (an axle turns along the look)
            let row = |w: &World, c: Block| (-2..4).all(|k| open(w, Block { pos: c.pos + IVec3::X * k, ..c }));
            let b = self.nearest(|w, c| row(w, c).then_some(c)).ok_or("no level ground for the line")?;
            self.line = Some(b);
        }
        self.go(self.on_line(-2), 0.0)?;
        if self.stands(self.on_line(0)) != "portable boiler" {
            self.place("portable boiler", self.on_line(0))?;
        }
        for (k, p) in parts.iter().enumerate() {
            let b = self.on_line(k as i32 + 1);
            if self.stands(b) == *p {
                continue;
            }
            if self.w().block(b) != 0 {
                self.dig(b)?;
                self.go(self.on_line(-2), 0.0)?;
            }
            if self.slot(|i| is(p, i)).is_none() {
                // (it stood further along the line)
                let at = (1..4).map(|k| self.on_line(k)).find(|&c| self.stands(c) == *p).ok_or(format!("{p} is lost"))?;
                self.dig(at)?;
                self.go(self.on_line(-2), 0.0)?;
            }
            self.place(p, b)?;
        }
        Ok(())
    }

    /// Water in the boiler and fire under it.
    fn steam(&mut self) -> Res {
        let b = self.on_line(0);
        self.act(Cmd::Use(self.at(b)));
        self.wait(0.3);
        let f = self.fire(b).ok_or("the boiler's window did not open")?.clone();
        if f.slots[IN].is_none() {
            if let Some(st) = f.slots[OUT] {
                self.take(b, OUT, st.n)?;
            }
            self.act(Cmd::Close);
            self.water()?;
            self.need("log", 3)?;
            self.go(self.on_line(-2), 0.0)?;
            self.act(Cmd::Use(self.at(b)));
            self.wait(0.3);
            self.put(ITEMS.named("water bucket").unwrap(), b, IN, 1)?;
        } else if !f.burning() {
            self.need("log", 1)?;
            self.go(self.on_line(-2), 0.0)?;
            self.act(Cmd::Use(self.at(b)));
            self.wait(0.3);
        }
        self.light(b, "log")?;
        self.act(Cmd::Close);
        Ok(())
    }

    /// A full water bucket in the pack.
    fn water(&mut self) -> Res {
        if self.have("water bucket") > 0 {
            return Ok(());
        }
        self.need("bucket", 1)?;
        for _ in 0..4 {
            let b = self.nearest(|w, c| w.water_surface(w.block_centre(c)).map(|_| c)).ok_or("no water within 400 m")?;
            self.say("to the water with the bucket");
            self.go(b, 1.5)?;
            let k = self.slot(|i| is("bucket", i));
            self.hold(k);
            self.look(b);
            self.act(Cmd::Bucket(self.at(b), true));
            self.wait(0.3);
            if self.have("water bucket") > 0 {
                return Ok(());
            }
            self.done.insert(b);
        }
        Err("the bucket does not fill".into())
    }

    /// Runs the machine work `k` `times` times on the line.
    fn run(&mut self, k: &Work, times: u32) -> Res {
        let machine = MACHINES.iter().find(|m| Some(**m) == k.machine.map(name)).unwrap();
        let parts: &[&'static str] = if *machine == "vacuum pump" { &["step gear", "dynamo", "vacuum pump"] } else { std::slice::from_ref(machine) };
        self.need(plain(name(k.input.0)), k.input.1 as u32 * times)?;
        self.line_of(parts)?;
        self.steam()?;
        // (its boiler's water or wood may have cost some of it)
        self.need(plain(name(k.input.0)), k.input.1 as u32 * times)?;
        self.go(self.on_line(-2), 0.0)?;
        let b = self.on_line(parts.len() as i32);
        self.say(&format!("{} x{times} at the {machine}", k.name));
        self.look(b);
        self.act(Cmd::Use(self.at(b)));
        self.wait(0.3);
        let goal = self.have_of(|i| i == k.out.0) + times * k.out.1 as u32;
        let mut fed = times.min(batch(k));
        self.put(k.input.0, b, IN, k.input.1 as u32 * fed)?;
        let mut idle = 0;
        while self.have_of(|i| i == k.out.0) < goal {
            let had = self.have_of(|i| i == k.out.0);
            self.long(5.0, &k.name);
            if let Some(st) = self.fire(b).ok_or(format!("the {machine}'s window closed"))?.slots[OUT] {
                self.take(b, OUT, st.n)?;
            }
            if fed < times && self.fire(b).is_some_and(|f| f.slots[IN].is_none()) {
                let n = (times - fed).min(batch(k));
                self.put(k.input.0, b, IN, k.input.1 as u32 * n)?;
                fed += n;
            }
            idle = if self.have_of(|i| i == k.out.0) > had { 0 } else { idle + 1 };
            if idle == 24 {
                // two minutes without one: the fire or the water is out
                self.act(Cmd::Close);
                self.steam()?;
                self.act(Cmd::Use(self.at(b)));
            }
            if idle > 60 {
                return Err(format!("the {machine} stands still: {:?}", self.fire(b).map(|f| (&f.slots, f.work))));
            }
        }
        self.act(Cmd::Close);
        Ok(())
    }

    /// Crafts `r` until `times` makes are done, at the workbench if it takes one.
    fn craft(&mut self, r: &Recipe, times: u32) -> Res {
        self.tidy(3, |i| r.cells.iter().flatten().any(|c| c.contains(&i)));
        if r.bench() {
            let b = self.station("workbench")?;
            self.look(b);
            self.act(Cmd::Use(self.at(b)));
        }
        self.say(&format!("crafting {} {}", times * r.out.1 as u32, name(r.out.0)));
        let mut left = times;
        while left > 0 {
            let n = left.min(ITEMS.stack(r.out.0) as u32 / r.out.1 as u32).clamp(1, 16);
            for (k, cell) in r.cells.iter().enumerate().filter_map(|(k, c)| Some((k, c.as_ref()?))) {
                let to = CRAFT_AT + k / r.w * 3 + k % r.w;
                let kept = r.kept[k];
                let mut want = if kept { 1 } else { n };
                while want > 0 {
                    let from = (0..CRAFT_AT).find(|&s| self.b.slots[s].is_some_and(|s| cell.contains(&s.item))).ok_or(format!("{} short for {}", name(cell[0]), r.name))?;
                    // (one cell holds one kind: a second kind of log waits for the next make)
                    let st = self.b.slots[from].unwrap();
                    let k = want.min(st.n as u32);
                    self.act(Cmd::Shift(from as u16, to as u16, k as u16));
                    want -= k;
                }
            }
            let before = self.have_of(|i| i == r.out.0);
            self.act(Cmd::Craft(n as u16));
            let made = (self.have_of(|i| i == r.out.0) - before) / r.out.1 as u32;
            self.act(Cmd::Close);
            if made == 0 {
                return Err(format!("the grid made no {}", r.name));
            }
            left = left.saturating_sub(made);
            if r.bench() && left > 0 {
                let b = self.station("workbench")?;
                self.act(Cmd::Use(self.at(b)));
            }
        }
        Ok(())
    }

    fn fire(&self, b: Block) -> Option<&engine::furnace::Furnace> {
        self.b.furnace.as_ref().filter(|f| f.0 == b).map(|f| &f.1)
    }

    /// Works `k` at its fire `times` times: crucible, mould, what goes in, fuel, light, wait, take out.
    fn smelt(&mut self, mut k: &Work, times: u32) -> Res {
        let (kind, fuel) = if k.heat > 1100.0 || k.heat > 600.0 && !k.crucible { ("bloomery", "charcoal") } else { ("campfire", "log") };
        self.need(fuel, 1 + (times as f32 * k.secs / 230.0) as u32)?;
        if k.crucible {
            self.need("crucible", 1)?;
        }
        let b = self.station(kind)?;
        self.beside(b)?;
        self.look(b);
        self.act(Cmd::Use(self.at(b)));
        self.wait(0.3);
        self.say(&format!("{} x{times} at the {kind}", k.name));
        let goal = self.have_of(|i| i == k.out.0) + times * k.out.1 as u32;
        let mut waited = 0.0;
        loop {
            let left = goal.saturating_sub(self.have_of(|i| i == k.out.0)).div_ceil(k.out.1 as u32);
            if left == 0 {
                break;
            }
            let f = self.fire(b).ok_or(format!("the {kind}'s window did not open"))?.clone();
            let held = |s: usize| f.slots[s].map(|s| s.item);
            // what stands in a slot and is not this work's comes out
            let pot = ITEMS.named("crucible").unwrap();
            for (s, want) in [(CRUCIBLE, k.crucible.then_some(pot)), (MOULD, k.mould), (IN, Some(k.input.0)), (IN2, k.with.map(|w| w.0)), (OUT, None)] {
                if let Some(st) = f.slots[s].filter(|st| Some(st.item) != want) {
                    self.take(b, s, st.n)?;
                }
            }
            if f.slots[OUT].is_some() {
                continue;
            }
            // (charcoal has a work for each kind of log: the one whose log is in the pack)
            if f.slots[IN].is_none() && self.have_of(|i| i == k.input.0) < k.input.1 as u32 {
                let like = |w: &&Work| w.out.0 == k.out.0 && plain(name(w.input.0)) == plain(name(k.input.0)) && self.have_of(|i| i == w.input.0) >= w.input.1 as u32;
                k = RECIPES.works.iter().find(like).unwrap_or(k);
            }
            let held_n = self.have_of(|i| i == k.input.0) / k.input.1 as u32;
            let n = left.min(batch(k)).min(held_n.max(1));
            let puts = [(CRUCIBLE, k.crucible.then_some((pot, 1))), (MOULD, k.mould.map(|m| (m, 1))), (IN, Some((k.input.0, k.input.1 as u32 * n))), (IN2, k.with.map(|w| (w.0, w.1 as u32 * n)))];
            for (s, want) in puts {
                let Some((item, n)) = want else { continue };
                if held(s) != Some(item) {
                    self.put(item, b, s, n)?;
                }
            }
            self.light(b, fuel)?;
            let secs = 5.0f64.max(k.secs as f64 * n as f64 / 2.0);
            self.long(secs, &k.name);
            waited += secs;
            if let Some(st) = self.fire(b).and_then(|f| f.slots[OUT]).filter(|s| s.item == k.out.0) {
                self.take(b, OUT, st.n)?;
            }
            if waited > 300.0 + 3.0 * k.secs as f64 * times as f64 {
                return Err(format!("{} stands still: heat {:.0} of {}, {:?}", k.name, self.fire(b).map_or(0.0, |f| f.heat), k.heat, self.fire(b).map(|f| &f.slots)));
            }
        }
        // (the crucible and the mould back into the pack, for the next fire)
        for s in [CRUCIBLE, MOULD] {
            if self.fire(b).is_some_and(|f| f.slots[s].is_some()) {
                self.take(b, s, 1)?;
            }
        }
        self.act(Cmd::Close);
        Ok(())
    }

    /// The fire `b`, its window open, burning: fuel in it, lit with the bow drill.
    fn light(&mut self, b: Block, fuel: &str) -> Res {
        if self.fire(b).is_some_and(|f| f.slots[FUEL].is_none() && !f.burning()) {
            let log = self.slot(|i| is(fuel, i)).and_then(|s| self.b.slots[s]).ok_or(format!("no {fuel} left"))?.item;
            self.put(log, b, FUEL, 1)?;
        }
        self.wait(0.2);
        if !self.fire(b).is_some_and(|f| f.burning()) {
            self.need("tinder", 1)?;
            self.need("bow drill", 1)?;
            self.beside(b)?;
            let drill = self.slot(|i| is("bow drill", i));
            self.hold(drill);
            self.look(b);
            self.act(Cmd::Strike(self.at(b)));
            self.act(Cmd::Use(self.at(b)));
            self.wait(0.5);
            if !self.fire(b).is_some_and(|f| f.burning()) {
                return Err(format!("the fire does not light: {:?}", self.fire(b).map(|f| &f.slots)));
            }
        }
        Ok(())
    }

    /// What a player does for itself between two jobs: eats when hungry, warms at its campfire when the cold bites.
    fn care(&mut self) -> Res {
        if self.caring {
            return Ok(());
        }
        self.caring = true;
        let r = self.cared();
        self.caring = false;
        r
    }
    fn cared(&mut self) -> Res {
        if self.b.vitals.0 == 0 {
            return Err("the bot is dead".into());
        }
        if self.b.vitals.1 <= 8 {
            self.need("berries", 5)?;
            while let Some(k) = self.slot(|i| is("berries", i)).filter(|_| self.b.vitals.1 < 19) {
                self.hold(Some(k));
                self.act(Cmd::Eat);
                self.wait(1.0);
            }
        }
        if self.b.core >= 355 {
            return Ok(());
        }
        let Some(&b) = self.stations.get("campfire") else { return Ok(()) };
        self.need("log", 1)?;
        self.say(&format!("cold ({:.1} C): to the campfire", self.b.core as f64 / 10.0));
        self.beside(b)?;
        self.look(b);
        self.act(Cmd::Use(self.at(b)));
        self.wait(0.3);
        self.light(b, "log")?;
        self.act(Cmd::Close);
        // (in frost 3 m off warms nobody; a metre off holds, and the heat hurts only at half that)
        self.by(b, 1.0..1.8)?;
        let from = self.secs();
        while self.b.core < 368 && self.b.vitals.0 > 0 && self.secs() - from < 600.0 {
            self.long(20.0, "warming at the campfire");
        }
        self.warmed += self.secs() - from;
        Ok(())
    }

    fn put(&mut self, item: u16, b: Block, slot: usize, n: u32) -> Res {
        let mut left = n;
        while left > 0 {
            let from = (0..CRAFT_AT).find(|&s| self.b.slots[s].is_some_and(|s| s.item == item)).ok_or(format!("{} short: {left} of {n}", name(item)))?;
            let k = left.min(self.b.slots[from].unwrap().n as u32);
            let (had, refused) = (self.have_of(|i| i == item), self.b.refused);
            self.act(Cmd::Put(from as u16, self.at(b), slot as u16, k as u16));
            self.wait(0.1);
            if self.have_of(|i| i == item) == had || self.b.refused > refused {
                return Err(format!("{k} {} refused in slot {slot}", name(item)));
            }
            left -= k;
        }
        Ok(())
    }

    fn take(&mut self, b: Block, slot: usize, n: u16) -> Res {
        let item = self.fire(b).and_then(|f| f.slots[slot]).map(|s| s.item);
        self.tidy(1, |_| false);
        let to = (0..CRAFT_AT).find(|&s| self.b.slots[s].is_some_and(|t| Some(t.item) == item && t.n + n <= ITEMS.stack(t.item))).or_else(|| engine::items::usable(&self.b.slots).find(|&s| self.b.slots[s].is_none())).ok_or("the pack is full")?;
        self.act(Cmd::Take(self.at(b), slot as u16, to as u16, n));
        self.wait(0.1);
        Ok(())
    }

    /// Has `n` of `item`: what it lacks gathered, crafted or smelted, and what that takes first.
    fn need(&mut self, item: &str, n: u32) -> Res {
        let have = self.have(item);
        if have >= n {
            return Ok(());
        }
        if raw(item).is_some() {
            return self.gather(item, n);
        }
        let id = ITEMS.named(item).ok_or(format!("no item {item}"))?;
        let short = n - have;
        // (a work in a fire before the grid: nine nuggets also make an ingot cold)
        let mined = |w: &&Work| ["malachite", "cassiterite", "galena"].iter().any(|o| w.name.ends_with(&format!("from {o}")));
        let works = || RECIPES.works.iter().filter(|w| w.out.0 == id && w.machine.is_none_or(|m| MACHINES.contains(&name(m))));
        // (more than two copper ingots are worth the walk to the malachite: one a rubble, not nine gravel each)
        let work = works().find(|w| mined(w) && (item != "copper ingot" || short > 2) || w.name == "glass with shells").or_else(|| works().next());
        let grid = RECIPES.making(id);
        let mut parts: Vec<(String, u32)> = Vec::new();
        let mut add = |i: u16, n: u32| {
            let i = plain(name(i)).to_string();
            match parts.iter_mut().find(|p| p.0 == i) {
                Some(p) => p.1 += n,
                None => parts.push((i, n)),
            }
        };
        let times = match (work, grid) {
            (Some(w), _) => {
                let t = short.div_ceil(w.out.1 as u32);
                add(w.input.0, w.input.1 as u32 * t);
                if let Some(x) = w.with { add(x.0, x.1 as u32 * t) }
                if let Some(m) = w.mould { add(m, 1) }
                t
            }
            (None, Some(r)) => {
                let t = short.div_ceil(r.out.1 as u32);
                r.cells.iter().zip(&r.kept).for_each(|(c, kept)| if let Some(c) = c { add(c[0], if *kept { 1 } else { t }) });
                t
            }
            _ => return Err(format!("nothing makes {item}")),
        };
        // making one part may use up another: round again till all are there
        for _ in 0..8 {
            let Some((i, k)) = parts.iter().find(|p| self.have(&p.0) < p.1).cloned() else { break };
            self.need(&i, k)?;
        }
        match (work, grid) {
            (Some(w), _) if w.machine.is_some() => self.run(w, times),
            (Some(w), _) => self.smelt(w, times),
            (_, Some(r)) => self.craft(r, times),
            _ => unreachable!(),
        }
    }

    /// For the lines that carry times: a run carried on from a save is not one unbroken run.
    fn resumed(&self) -> String {
        self.from.as_ref().map_or(String::new(), |f| format!(",\"resumed_from\":{f:?},\"failed_tries_counted\":false"))
    }

    /// A stage done, its game time, against the design's.
    fn milestone(&mut self, what: &str, design_min: f64) {
        let m = self.secs() / 60.0;
        println!("{{\"milestone\":{what:?},\"min\":{m:.1},\"{}\":{design_min},\"took\":{:.1},\"vitals\":{:?},\"deaths\":{},\"hops\":{},\"hopped_m\":{:.0}{}}}", if [30.0, 240.0].contains(&design_min) { "design_min" } else { "spaced_min" }, m - self.last, self.b.vitals, self.deaths, self.hops, self.hopped, self.resumed());
        self.last = m;
        if self.watch {
            self.say(&format!("MILESTONE: {what}, {m:.1} min"));
        }
    }

    fn play(&mut self) -> Res {
        for (k, (what, design_min, stage)) in STAGES.iter().enumerate().skip(self.stage) {
            stage(self)?;
            self.milestone(what, *design_min);
            self.stage = k + 1;
            if self.keep {
                self.save()?;
            }
        }
        Ok(())
    }

    /// The world and what the bot remembers of it, to carry on from (`from=`) when a later stage failed.
    fn save(&mut self) -> Res {
        let file = format!("out/playthrough-{}", self.stage);
        std::fs::create_dir_all("out").map_err(|e| e.to_string())?;
        self.s.autosave = Some((format!("{file}.sav").into(), u64::MAX));
        self.s.save_now();
        self.s.autosave = None;
        let cell = |b: &Block| format!("{} {} {} {}", b.face, b.pos.x, b.pos.y, b.pos.z);
        let mut t = format!("{} {} {} {} {} {} {} {} {}\n{}\n", self.stage, self.ticks, self.last, self.hops, self.hopped, self.climbed, self.waited, self.warmed, self.deaths, self.line.as_ref().map_or("-".into(), cell));
        self.stations.iter().for_each(|(n, b)| t += &format!("{n}:{}\n", cell(b)));
        self.done.iter().for_each(|b| t += &format!("done:{}\n", cell(b)));
        std::fs::write(format!("{file}.txt"), t).map_err(|e| e.to_string())
    }

    fn remember(&mut self, text: &str) -> Option<()> {
        let mut l = text.lines();
        let n: Vec<f64> = l.next()?.split(' ').map(|v| v.parse().ok()).collect::<Option<_>>()?;
        let [stage, ticks, last, hops, hopped, climbed, waited, warmed, deaths] = n[..] else { return None };
        (self.stage, self.ticks, self.last, self.hops, self.hopped) = (stage as usize, ticks as u64, last, hops as u32, hopped);
        (self.climbed, self.waited, self.warmed, self.deaths) = (climbed as u32, waited, warmed, deaths as u32);
        let cell = |t: &str| {
            let v: Vec<i32> = t.split(' ').filter_map(|v| v.parse().ok()).collect();
            (v.len() == 4).then(|| Block { body: 0, face: v[0] as u8, pos: IVec3::new(v[1], v[2], v[3]) })
        };
        self.line = cell(l.next()?);
        for line in l {
            let (n, c) = line.split_once(':')?;
            if n == "done" {
                self.done.insert(cell(c)?);
                continue;
            }
            let n = ["workbench", "campfire", "bloomery"].into_iter().find(|s| *s == n)?;
            self.stations.insert(n, cell(c)?);
        }
        Some(())
    }
}

type Stage = (&'static str, f64, fn(&mut Run) -> Res);
/// The age's stages: the name, the design's minutes (docs/design/progression.md: copper at about half an hour, the
/// first circuit at about four; the rest laid between them here), and how the bot gets there.
const STAGES: &[Stage] = &[
    ("workbench", 5.0, |r| {
        r.gather("flint", 12)?;
        r.gather("twig", 8)?;
        r.gather("plant fibre", 8)?;
        r.station("workbench").map(|_| ())
    }),
    ("flint tools", 10.0, |r| ["flint axe", "flint shovel", "flint pick"].iter().try_for_each(|t| r.need(t, 1))),
    ("fire and crucible", 20.0, |r| {
        r.gather("log", 6)?;
        r.need("bow drill", 1)?;
        r.need("tinder", 4)?;
        r.need("crucible", 1)
    }),
    ("first copper", 30.0, |r| r.need("copper ingot", 1)),
    ("copper pick", 35.0, |r| r.need("copper pick", 1)),
    ("saw and planks", 50.0, |r| r.need("planks", 12)),
    ("ore for the age", 70.0, |r| {
        // in one round: copper 3 for the bucket, 12 for bronze, 9 for plates; tin 5
        r.gather("malachite rubble", 25)?;
        r.gather("cassiterite rubble", 5)?;
        r.gather("stone rubble", 4)
    }),
    ("first bronze", 80.0, |r| {
        r.need("bucket", 1)?;
        r.need("bronze ingot", 4)
    }),
    ("first iron", 95.0, |r| {
        // (three an ingot)
        r.gather("bog iron", 51)?;
        r.need("iron ingot", 4)
    }),
    ("boiler lit", 120.0, |r| {
        r.need("portable boiler", 1)?;
        r.need("trip hammer", 1)?;
        r.line_of(&["trip hammer"])?;
        r.steam()
    }),
    ("plates and wire", 150.0, |r| {
        r.need("iron plate", 2)?;
        r.need("wire drawer", 1)?;
        r.need("copper wire", 2)
    }),
    ("vacuum pump", 180.0, |r| r.need("vacuum pump", 1)),
    ("dynamo", 200.0, |r| {
        r.need("step gear", 1)?;
        r.need("dynamo", 1)
    }),
    ("vacuum tubes", 220.0, |r| r.need("vacuum tube", 2)),
    ("first circuit", 240.0, |r| r.need("circuit", 1)),
];

/// How many makes of `w` its slots hold at once: a stack of what goes in and of what comes out.
fn batch(w: &Work) -> u32 {
    let of = |(i, n): (u16, u16)| (ITEMS.stack(i) / n) as u32;
    of(w.input).min(of(w.out)).min(w.with.map_or(u32::MAX, of)).max(1)
}

/// `log` stands for any tree's, `stone rubble` (in `is`) for any bedrock's.
fn plain(n: &str) -> &str {
    if LOGS.contains(&n) { "log" } else { n }
}
fn is(item: &str, i: u16) -> bool {
    plain(name(i)) == item || item == "stone rubble" && name(i).strip_suffix(" rubble").is_some_and(|r| ROCKS.contains(&r))
}

fn main() {
    let args: HashMap<String, String> = std::env::args().skip(1).filter_map(|a| a.split_once('=').map(|(k, v)| (k.into(), v.into()))).collect();
    let num = |k: &str, d: i32| args.get(k).map_or(d, |v| v.parse().unwrap_or_else(|_| panic!("{k}= takes a number")));
    let (planet, seed, watch) = (num("planet", 6144), num("seed", 1337), num("watch", 0) == 1);
    if num("survey", 0) == 1 {
        // (Terra alone: the other worlds' maps wait)
        let w = World::baked_lazy(planet, engine::bodies::moon_columns(planet), seed, 0.0, engine::world::GENERATION, true);
        return survey(&w, w.bodies[0].spawn_point(), 0.0);
    }
    let (tx, rx) = channel();
    let from = args.get("from");
    let mut s = match from {
        Some(f) => server::Server::from_save(server::save::Save::read(format!("{f}.sav").as_ref()).unwrap_or_else(|e| panic!("{f}.sav: {e}")), rx),
        None => server::Server::baked(planet, engine::bodies::moon_columns(planet), seed, rx),
    };
    s.air_ready = true;
    let (c, l) = engine::net::local();
    tx.send(l).unwrap();
    let mut b = Bot::new("bot", c);
    b.turn = Some(4.0);
    let mut r = Run { s, b, ticks: 0, watch, rate: 1.0, next: Instant::now(), window: None, done: HashSet::new(), walls: HashSet::new(), stations: HashMap::new(), line: None, hops: 0, hopped: 0.0, climbed: 0, waited: 0.0, warmed: 0.0, caring: false, deaths: 0, health: 20, last: 0.0, stage: 0, keep: num("keep", 0) == 1, from: from.cloned(), sped: false };
    while r.b.world.is_none() || r.b.slots.is_empty() {
        r.tick();
    }
    r.act(Cmd::Say("/playmode survival".into()));
    r.act(Cmd::Walk(DVec3::ZERO));
    if watch {
        let port = num("port", 7790);
        let listener = std::net::TcpListener::bind(("127.0.0.1", port as u16)).unwrap_or_else(|e| panic!("port {port}: {e}"));
        let seen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let joined = seen.clone();
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let link = match engine::net::tcp(s) {
                    Ok(l) => l,
                    Err(e) => {
                        eprintln!("[playthrough] a watcher's link failed: {e}");
                        continue;
                    }
                };
                if tx.send(link).is_err() {
                    break;
                }
                joined.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        });
        // the client beside this build's: target/play/examples/playthrough.exe, target/play/technoape.exe
        let me = std::env::current_exe().unwrap();
        let exe = me.parent().and_then(|p| p.parent()).unwrap().join(format!("technoape{}", std::env::consts::EXE_SUFFIX));
        let mut cmd = std::process::Command::new(&exe);
        // (a window of its own size, not the player's own settings file)
        let settings = "out/watch-settings.txt";
        std::fs::create_dir_all("out").and_then(|_| std::fs::write(settings, "display=windowed\nwidth=1600\nheight=900\n")).expect(settings);
        cmd.args(["run=play", "save=0", "name=eyes", "watch=bot"]).arg(format!("settings={settings}")).arg(format!("connect=127.0.0.1:{port}")).arg(format!("onscreen={}", num("onscreen", 1)));
        // (whatever else the client should have: `client=seconds=60,sheet=out/x.png`)
        cmd.args(args.get("client").map_or("", |c| c.as_str()).split(',').filter(|a| !a.is_empty()));
        let w = cmd.spawn().unwrap_or_else(|e| panic!("{}: {e}; build it: cargo build --profile play -p client", exe.display()));
        println!("{{\"watch\":\"127.0.0.1:{port}\",\"server_pid\":{},\"client_pid\":{}}}", std::process::id(), w.id());
        r.window = Some(w);
        while !seen.load(std::sync::atomic::Ordering::Relaxed) {
            r.tick();
        }
        r.say("the bot starts in 20 s: the window is loading");
        r.wait(20.0);
    }
    (r.ticks, r.next) = (0, Instant::now());
    if let Some(f) = from {
        let t = std::fs::read_to_string(format!("{f}.txt")).unwrap_or_else(|e| panic!("{f}.txt: {e}"));
        r.remember(&t).unwrap_or_else(|| panic!("{f}.txt is not this build's"));
        println!("{{\"carried_on_from\":{f:?},\"min\":{:.1}}}", r.secs() / 60.0);
    }
    let end = r.play();
    if let Err(e) = &end {
        r.say(&format!("stopped: {e}"));
        let held: Vec<String> = r.b.slots.iter().flatten().map(|s| format!("{} {}", s.n, name(s.item))).collect();
        println!("{{\"holds\":{held:?}}}");
    }
    println!("{{\"end\":{:?},\"min\":{:.1},\"deaths\":{},\"shortcuts\":{{\"faster_than_the_clock\":{},\"teleports\":{},\"teleported_m\":{:.0},\"climbed_out_m\":{},\"knows_where_everything_is\":true,\"waited_s\":{:.0},\"warming_s\":{:.0}}}{}}}", end.err().unwrap_or("done".into()), r.secs() / 60.0, r.deaths, !watch || r.sped, r.hops, r.hopped, r.climbed, r.waited, r.warmed, r.resumed());
    if watch {
        r.say("that is as far as the bot gets; close the window to end");
        r.wait(3.0 * 3600.0);
        if let Some(mut w) = r.window.take() {
            let _ = w.kill();
        }
    }
}
