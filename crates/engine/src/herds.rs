//! Peaceful animals in the world (ADR 0083, `docs/design/creatures.md`): herds that are a pure function of the
//! seed per site of `SITE` x `SITE` columns until a player comes near, then simulated by the server with the
//! player's own physics, and kept (the delta) once met.
use crate::same::Same;
use crate::blocks::BLOCKS;
use crate::phys::{self, Input, Player};
use crate::world::{fnv, World, FNV0};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Columns a site is wide, on its face.
pub const SITE: i32 = 64;
/// A site wakes when a player is this near (metres, sampled), and sleeps `SLEEP_TICKS` after the last one left.
pub const WAKE: f64 = 96.0;
pub const SLEEP_TICKS: u64 = 200;
/// A player farther than this from the ground, m, wakes no herd (a deep cave is nearer; bugs/2026-12-04_18-48-59).
pub const WAKE_ALT: f64 = 4.0 * WAKE;
/// At most this many animals are stepped a tick: the tick's cost cap.
pub const MAX_AWAKE: usize = 600;
/// A player this near who comes at an animal faster than `SCARE` m/s makes it flee.
pub const FEAR: f64 = 10.0;
pub const SCARE: f64 = 2.5;
/// A herd mate this near one that takes fright runs with it (ADR 0269).
pub const ALARM: f64 = 12.0;
/// A player's dig or place this near startles an animal (ADR 0269).
pub const STARTLE: f64 = 8.0;
/// Farther than this from home a wanderer heads home.
pub const LEASH: f64 = 24.0;

/// What an animal is doing; also its `act` on the wire (the discriminant).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mind {
    Stand,
    Graze,
    Wander,
    Flee,
    Sleep,
    /// Hurt, a kind that bites runs at the nearest player (ADR 0211); last, so older saves read the same.
    Charge,
}

/// The `act` of a bird in the air, after the last `Mind`.
pub const FLYING: u8 = 6;

/// A hurt animal's state (ADR 0211): health taken, the tick last hit, the tick it may bite again.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Wound {
    pub taken: u8,
    pub hit: u64,
    pub bite: u64,
}

/// What a strike did (ADR 0211).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Struck {
    /// No such animal, or one that cannot be hurt.
    Missed,
    Hurt,
    /// Dead and gone: its kind and where it stood, for what it leaves.
    Killed { kind: u16, at: DVec3, fwd: DVec3 },
}

/// Charge 6 s (ticks); bite reach m, one per `BITE_EVERY`; wounds heal after `HEAL_TICKS` (5 min).
pub const CHARGE_TICKS: u64 = 120;
pub const BITE_RANGE: f64 = 1.6;
pub const BITE_EVERY: u64 = 30;
/// A charging biter holds this far from its prey's feet (m), inside `BITE_RANGE`, so it does not run into them.
const HOLD: f64 = 1.2;
pub const HEAL_TICKS: u64 = 6000;
/// How far a charging animal sees a player to run at (m).
pub const CHASE: f64 = 20.0;
/// A fire burning this near a player keeps the hunters off them (m).
pub const FIRE_KEEPS: f64 = 8.0;
/// A player hits an animal whose body's sphere is this near the eye (m), at most one hit every `HIT_WAIT_S`.
pub const HIT_REACH: f64 = 4.0;
pub const HIT_WAIT_S: f64 = 0.5;

/// The ray from `eye` along unit `dir` meets the sphere at `c` of radius `r` this far ahead, if it does.
pub fn ray_hit(eye: DVec3, dir: DVec3, c: DVec3, r: f64) -> Option<f64> {
    let along = (c - eye).dot(dir);
    let off2 = (c - eye).length_squared() - along * along;
    let r2 = r * r;
    (off2 <= r2 && along + (r2 - off2).sqrt() >= 0.0).then(|| (along - (r2 - off2).sqrt()).max(0.0))
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Animal {
    pub id: u32,
    pub kind: u16,
    pub p: Player,
    pub mind: Mind,
    /// The world tick its mind ends.
    pub until: u64,
    /// Where it walks (a tangent), for wander and flee.
    pub go: DVec3,
    /// Counts its calls: a client plays the voice when it changes.
    pub call: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Herd {
    pub home: DVec3,
    pub animals: Vec<Animal>,
    /// The world tick a player was last near.
    pub near: u64,
}

impl Herd {
    fn awake(&self, tick: u64) -> bool {
        tick.saturating_sub(self.near) <= SLEEP_TICKS
    }
}

/// How fast a blow throws the one it hits, m/s: an animal of scale 1 and a bitten player.
pub const KNOCK: f64 = 7.0;

/// A creature kind the server needs: its speeds.
#[derive(Clone, Debug, PartialEq)]
pub struct Kind {
    pub name: String,
    pub walk: f64,
    pub run: f64,
    /// How large it is drawn (its body's sphere, `body`), and ADR 0211's health, meat and bite.
    pub scale: f64,
    pub health: u8,
    pub meat: u8,
    pub bite: u8,
    /// How near a player is hunted at night, metres (ADR 0402); 0: never.
    pub hunts: f64,
    /// The item `meat` is ("raw meat" unless the row names another) and whether it swims (`swim_spot`).
    pub meat_item: String,
    pub swims: bool,
    /// Whether it takes wing (`fly`) and sits on deep water (`float`).
    pub flies: bool,
    pub floats: bool,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub creature: String,
    #[serde(default)]
    pub biomes: Vec<String>,
    /// In water of at least `SWIM_DEPTH`: a school in it, or birds that float on it. A site on such water rolls them
    /// when its land roll put nobody on the shore; one that names biomes is only for the water there (a reef), one that names none for any.
    #[serde(default)]
    pub water: bool,
    /// The chance a site of one of its biomes holds this herd.
    pub share: f32,
    pub size: [u32; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    herd: Vec<Row>,
}

/// A site: (face, x, y) in units of `SITE` columns.
pub type Site = (u8, i32, i32);

pub struct Herds {
    pub kinds: Vec<Kind>,
    /// Per biome id, (kind, share, size) in order; `in_water` the water rows, each with its biomes (none: any).
    by_biome: Vec<Vec<(u16, f32, [u32; 2])>>,
    in_water: Vec<(u16, f32, [u32; 2], Vec<usize>)>,
    seed: i32,
    /// The kept delta: every met site's herd (an empty one too, so it is not made again), and the next id.
    pub sites: BTreeMap<Site, Herd>,
    /// Awake sites and those asleep since last tick: what a tick walks (`sites`); `load` is not kept.
    live: BTreeSet<Site>,
    pub next: u32,
    /// Animals stepped in the last tick, for the stats.
    pub awake: usize,
    /// Herds' clock: ticks stepped; minds count it, not world age (a warp of 20 freezes every `% 20`).
    pub clock: u64,
    /// The hurt animals, by id (ADR 0211); kept with the herds.
    pub wounds: BTreeMap<u32, Wound>,
}

/// The creatures and herds files as compiled in: the rows a server starts with. A server with a `data/` folder
/// beside it reloads changed files live (`Server::watch_defs`, ADR 0134).
pub fn compiled(seed: i32) -> Herds {
    Herds::parse(include_str!("../../../data/creatures.toml"), include_str!("../../../data/herds.toml"), seed).unwrap_or_else(|e| panic!("{e}"))
}

fn h64(parts: &[u64]) -> u64 {
    let h = parts.iter().fold(FNV0, |h, p| fnv(h, &p.to_le_bytes()));
    // a final mix, so nearby inputs give unrelated rolls
    let mut x = h ^ (h >> 33);
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^ (x >> 33)
}
fn unit(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

impl Herds {
    /// `creatures`: `data/creatures.toml`'s text (speeds), `herds`: `data/herds.toml`'s. Refuses an unknown
    /// creature or biome, a share outside 0..1, a size out of order or over 12.
    pub fn parse(creatures: &str, herds: &str, seed: i32) -> Result<Herds, String> {
        let rows = crate::creatures::rows(creatures)?;
        let kinds: Vec<Kind> = rows.iter().map(|c| Kind { name: c.name.clone(), walk: c.walk_speed as f64, run: c.run_speed as f64, scale: c.scale as f64, health: c.health, meat: c.meat, bite: c.bite, hunts: c.hunts as f64, meat_item: if c.meat_item.is_empty() { "raw meat".into() } else { c.meat_item.clone() }, swims: c.swims, flies: c.flies, floats: c.floats }).collect();
        let f: File = toml::from_str(herds).map_err(|e| format!("data/herds.toml: {e}"))?;
        let names = &crate::biomes::ROWS.biomes;
        let mut by_biome = vec![Vec::new(); names.len()];
        let mut in_water = Vec::new();
        for r in &f.herd {
            let k = kinds.iter().position(|k| k.name == r.creature).ok_or(format!("data/herds.toml: no creature '{}' in data/creatures.toml", r.creature))?;
            if !(0.0..=1.0).contains(&r.share) || r.size[0] == 0 || r.size[0] > r.size[1] || r.size[1] > 12 {
                return Err(format!("data/herds.toml: herd '{}': share 0..1 and size [lo, hi] with 1 <= lo <= hi <= 12", r.creature));
            }
            if if r.water { !kinds[k].swims && !kinds[k].floats } else { kinds[k].swims } {
                return Err(format!("data/herds.toml: herd '{}': a water herd is of a creature that swims or floats, a land herd of one that does not swim", r.creature));
            }
            let at = r.biomes.iter().map(|b| names.iter().position(|n| &n.name == b).ok_or(format!("data/herds.toml: herd '{}': no biome '{b}'", r.creature))).collect::<Result<Vec<usize>, String>>()?;
            if r.water {
                in_water.push((k as u16, r.share, r.size, at));
            } else {
                at.iter().for_each(|&i| by_biome[i].push((k as u16, r.share, r.size)));
            }
        }
        Ok(Herds { kinds, by_biome, in_water, seed, sites: BTreeMap::new(), live: BTreeSet::new(), next: 1, awake: 0, clock: 0, wounds: BTreeMap::new() })
    }

    /// Changed files under a running server (ADR 0134): new speeds and shares from now; animals stay. Ok(false) if
    /// nothing changed. Refused, nothing changed, if a kind is gone or moved (an animal is its place in the list).
    pub fn reload(&mut self, creatures: &str, herds: &str) -> Result<bool, String> {
        let new = Herds::parse(creatures, herds, self.seed)?;
        if let Some(k) = self.kinds.iter().enumerate().find(|(i, k)| new.kinds.get(*i).is_none_or(|n| n.name != k.name)) {
            return Err(format!("data/creatures.toml: creature '{}' is gone or moved: a running world may hold it", k.1.name));
        }
        let same = self.kinds == new.kinds && self.by_biome == new.by_biome && self.in_water == new.in_water;
        (self.kinds, self.by_biome, self.in_water) = (new.kinds, new.by_biome, new.in_water);
        Ok(!same)
    }

    /// The site direction `d` (from body 0's centre) lies in.
    pub fn site_of(world: &World, d: DVec3) -> Site {
        let (f, i, j) = world.bodies[0].locate(d);
        (f as u8, (i as i32).div_euclid(SITE), (j as i32).div_euclid(SITE))
    }

    /// The herd the seed puts in a site: its home and its animals (none, most often), ids from `next`.
    fn generate(&self, world: &World, s: Site, next: &mut u32, tick: u64) -> Herd {
        let b = &world.bodies[0];
        let hs = h64(&[self.seed as u64, s.0 as u64, s.1 as u64, s.2 as u64]);
        let (i, j) = ((s.1 * SITE) as f64 + unit(h64(&[hs, 1])) * SITE as f64, (s.2 * SITE) as f64 + unit(h64(&[hs, 2])) * SITE as f64);
        let d = b.dir(s.0 as usize, i, j);
        let home = b.centre + d * b.height(d);
        let mut herd = Herd { home, animals: Vec::new(), near: tick };
        if i >= b.n as f64 || j >= b.n as f64 || i < 0.0 || j < 0.0 {
            return herd;
        }
        // the noise land has no biomes: it counts as grassland
        let biome = b.biome_at(s.0 as usize, i, j, d).unwrap_or(crate::bake::life::GRASSLAND) as usize;
        // Land herd as before (on water: the shore); a site with none on deep water rolls water rows (ADR 0299).
        let deep = swim_spot(world, d).is_some();
        let land: &[(u16, f32, [u32; 2])] = self.by_biome.get(biome).map_or(&[], |r| r.as_slice());
        let water: Vec<(u16, f32, [u32; 2])> = if deep { self.in_water.iter().filter(|r| r.3.is_empty() || r.3.contains(&biome)).map(|r| (r.0, r.1, r.2)).collect() } else { Vec::new() };
        for (rows, salt) in [(land, 0), (&water[..], 100)] {
            if !herd.animals.is_empty() {
                break;
            }
            let mut roll = unit(h64(&[hs, 3 + salt])) as f32;
            let Some(&(kind, _, size)) = rows.iter().find(|r| {
                roll -= r.1;
                roll < 0.0
            }) else {
                continue;
            };
            // one that floats would stand on the water here: that is for the water rows, or the fish lose their roll
            if salt == 0 && deep && self.kinds[kind as usize].floats {
                continue;
            }
            let n = size[0] + (h64(&[hs, 4 + salt]) % (size[1] - size[0] + 1) as u64) as u32;
            let (e1, e2) = (d.any_orthonormal_vector(), d.cross(d.any_orthonormal_vector()));
            for k in 0..n as u64 {
                let (a, r) = (unit(h64(&[hs, 10 + salt + k])) * std::f64::consts::TAU, 1.0 + 5.0 * unit(h64(&[hs, 30 + salt + k])));
                let dk = (d * b.height(d) + (e1 * a.cos_same() + e2 * a.sin_same()) * r).normalize();
                if let Some(feet) = place(world, &self.kinds[kind as usize], dk) {
                    let fwd = phys::tangent(e1 * (a + 1.0).cos_same() + e2 * (a + 1.0).sin_same(), dk, e1);
                    herd.animals.push(Animal { id: *next, kind, p: Player::at(feet, fwd), mind: Mind::Stand, until: tick + 20 + k * 7, go: fwd, call: 0 });
                    *next += 1;
                }
            }
            // a bird over water looks for land at home: that must be land, not the pond its herd was put beside
            let k = &self.kinds[kind as usize];
            if let (true, false, Some(a)) = (k.flies, k.floats, herd.animals.first()) {
                herd.home = a.p.pos;
            }
        }
        herd
    }

    /// Wakes the sites near these feet (body 0's frame), making each from the seed the first time. (The server
    /// also calls it for a spectator, which keeps herds awake but is not one of `tick`'s players.)
    pub fn wake(&mut self, world: &World, feet: DVec3, tick: u64) {
        let b = &world.bodies[0];
        let up = (feet - b.centre).normalize_or(DVec3::Z);
        // only near the ground, where they live: from far under or over it its sites sweep the surface as one moves
        if ((feet - b.centre).length() - b.height(up)).abs() > WAKE_ALT {
            return;
        }
        let (e1, e2) = (up.any_orthonormal_vector(), up.cross(up.any_orthonormal_vector()));
        for x in -2..=2 {
            for y in -2..=2 {
                let p = feet + (e1 * x as f64 + e2 * y as f64) * (WAKE / 2.0);
                let s = Herds::site_of(world, p - b.centre);
                if let Some(h) = self.sites.get_mut(&s) {
                    // asleep: it is found where the time gone took it
                    if !h.awake(tick) {
                        drift(world, h, &self.kinds, self.seed as u64, tick);
                    }
                    h.near = tick;
                } else {
                    let mut next = self.next;
                    let h = self.generate(world, s, &mut next, tick);
                    self.next = next;
                    self.sites.insert(s, h);
                }
                self.live.insert(s);
            }
        }
    }

    /// One tick: wake sites near `players` (feet, velocity; body 0's frame), step awake animals by `dt` (0: no physics)
    /// up to `MAX_AWAKE`. `tick` is the herds' clock (the server passes `clock`), one more after. Bites (ADR 0211): the
    /// biter's place in `players` and kind; `tick_with` says who may be bitten.
    pub fn tick(&mut self, world: &World, players: &[(DVec3, DVec3)], tick: u64, dt: f64) -> Vec<(usize, u16, DVec3)> {
        self.tick_with(world, players, &[], tick, dt)
    }

    /// `tick` where only the players whose `prey` is true can be bitten (alive, in survival; the review of
    /// 0211: a creative or dead one beside took the bite); an empty `prey` is every player.
    pub fn tick_with(&mut self, world: &World, players: &[(DVec3, DVec3)], prey: &[bool], tick: u64, dt: f64) -> Vec<(usize, u16, DVec3)> {
        let mut bites = Vec::new();
        for (feet, _) in players {
            self.wake(world, *feet, tick);
        }
        let sun = world.sky.sun_dir(world.time);
        let centre = world.bodies[0].centre;
        let mut stepped = 0;
        let mut dead: Vec<u32> = Vec::new();
        let seed = self.seed as u64;
        // over the cap, each tick starts at another awake site, so none is left out for good
        self.live.retain(|s| self.sites[s].awake(tick));
        let awake: Vec<Site> = self.live.iter().filter(|s| !self.sites[s].animals.is_empty()).copied().collect();
        let first = if awake.is_empty() { 0 } else { tick as usize % awake.len() };
        // a hunter (ADR 0402) never goes for a player with a fire by them, whatever it was doing
        let hunters = awake.iter().any(|s| self.sites[s].animals.iter().any(|a| self.kinds[a.kind as usize].hunts > 0.0));
        let fire = |feet: DVec3| world.fires.iter().any(|b| (world.block_centre(*b) - feet).length() < FIRE_KEEPS);
        let hunted: Vec<bool> = players.iter().enumerate().filter(|_| hunters).map(|(k, p)| prey.get(k).copied().unwrap_or(true) && !fire(p.0)).collect();
        // those that took fright this tick: where, and which way they run (ADR 0269)
        let mut fright: Vec<(DVec3, DVec3, u16)> = Vec::new();
        for s in awake[first..].iter().chain(&awake[..first]) {
            let herd = self.sites.get_mut(s).expect("an awake site");
            for a in &mut herd.animals {
                let was = a.mind;
                if stepped >= MAX_AWAKE {
                    break;
                }
                stepped += 1;
                let kind = &self.kinds[a.kind as usize];
                let prey = if kind.hunts > 0.0 { &hunted[..] } else { prey };
                if think(world, a, kind, herd.home, players, prey, sun, centre, seed, tick) {
                    dead.push(a.id);
                } else if dt > 0.0 {
                    move_on(world, a, kind, herd.home, dt, tick);
                }
                if was != Mind::Flee && a.mind == Mind::Flee {
                    fright.push((a.p.pos, a.go, a.kind));
                }
                // a charging biter next to a player bites, at most every BITE_EVERY
                if a.mind == Mind::Charge && kind.bite > 0 {
                    let w = self.wounds.entry(a.id).or_default();
                    let near = players.iter().enumerate().filter(|(k, _)| prey.get(*k).copied().unwrap_or(true)).map(|(k, (feet, _))| (k, (*feet - a.p.pos).length())).filter(|(_, d)| *d < BITE_RANGE).min_by(|x, y| x.1.total_cmp(&y.1));
                    if let Some((k, _)) = near.filter(|_| tick >= w.bite) {
                        w.bite = tick + BITE_EVERY;
                        bites.push((k, a.kind, a.p.pos));
                    }
                }
            }
            // Gone: one that did not leave hot ground in its time (`think`), and one in lava (checked once a second).
            if !dead.is_empty() || tick.is_multiple_of(20) {
                herd.animals.retain(|a| !dead.contains(&a.id) && (!tick.is_multiple_of(20) || !world.lava_at(a.p.pos + phys::up(world, a.p.pos) * 0.3)));
                dead.clear();
            }
        }
        // Mates near a fleeing one (its own kind) run with it, the same way, silent, in any site (ADR 0269).
        if !fright.is_empty() {
            for s in &awake {
                for a in self.sites.get_mut(s).expect("an awake site").animals.iter_mut() {
                    if let Some((_, go, _)) = fright.iter().find(|(at, _, k)| *k == a.kind && (a.p.pos - *at).length() < ALARM).filter(|_| !matches!(a.mind, Mind::Flee | Mind::Charge)) {
                        (a.mind, a.until, a.go) = (Mind::Flee, tick + 60 + (a.id as u64 % 41), *go);
                    }
                }
            }
        }
        // a wound left alone heals whole (and one of an animal gone otherwise is forgotten)
        if tick.is_multiple_of(20) {
            self.wounds.retain(|_, w| (w.taken > 0 && tick < w.hit + HEAL_TICKS) || tick < w.bite);
        }
        self.awake = stepped;
        self.clock = tick + 1;
        bites
    }

    /// Noise at `at` (a dig or place, ADR 0269): calm animals within `STARTLE` flee; each herd's nearest cries.
    pub fn startle(&mut self, world: &World, at: DVec3, tick: u64) {
        // (a sleeping site is not stepped: it is left as it is, the review of 0269)
        for s in &self.live {
            let Some(herd) = self.sites.get_mut(s).filter(|h| h.awake(tick)) else { continue };
            let mut first: Option<(usize, f64)> = None;
            for (k, a) in herd.animals.iter_mut().enumerate() {
                let d = (a.p.pos - at).length();
                if d < STARTLE && !matches!(a.mind, Mind::Flee | Mind::Charge) {
                    let up = phys::up(world, a.p.pos);
                    (a.mind, a.until, a.go) = (Mind::Flee, tick + 60 + (a.id as u64 % 41), phys::tangent(a.p.pos - at, up, a.p.fwd));
                    if first.is_none_or(|f| d < f.1) {
                        first = Some((k, d));
                    }
                }
            }
            if let Some((k, _)) = first {
                let a = &mut herd.animals[k];
                a.call = a.call.wrapping_add(1);
            }
        }
    }

    /// Animal `id`, wherever it is.
    pub fn find(&self, id: u32) -> Option<&Animal> {
        self.all().find(|a| a.id == id)
    }

    /// What a client is told animal `a` does (`net::Animal::act`): its mind's number, or `FLYING` in the air.
    pub fn act(&self, a: &Animal) -> u8 {
        if self.kinds.get(a.kind as usize).is_some_and(|k| k.flies) && !a.p.on_ground && a.p.vel.length() > 0.1 { FLYING } else { a.mind as u8 }
    }

    /// The awake animals a tick out of whom they are in (`bump::shove`); a fish swims by its own rule.
    pub fn shoved(&mut self, world: &World, dt: f64) {
        if world.bumps.is_empty() || dt <= 0.0 {
            return;
        }
        let clock = self.clock;
        for s in &self.live {
            let Some(h) = self.sites.get_mut(s).filter(|h| h.awake(clock)) else { continue };
            for a in &mut h.animals {
                let Some(k) = self.kinds.get(a.kind as usize).filter(|k| !k.swims) else { continue };
                if crate::bump::shove(world, &mut a.p, crate::bump::Who::Animal(a.id), crate::bump::animal(k.scale), dt) && a.p.on_ground {
                    // (off a step: it falls at once, not at its next look down)
                    a.p.on_ground = phys::blocked(world, a.p.pos - phys::up(world, a.p.pos) * 0.05);
                }
            }
        }
    }

    /// Animal `a`'s body as a sphere, for aiming and reach: its centre and radius (m).
    pub fn body(&self, world: &World, a: &Animal) -> (DVec3, f64) {
        let s = self.kinds.get(a.kind as usize).map_or(1.0, |k| k.scale);
        (a.p.pos + phys::up(world, a.p.pos) * 0.45 * s, 0.5 * s)
    }

    /// Animal `id` struck for `points`, knocked back (`phys::knock`) from `from` (ADR 0211). At its kind's health it
    /// dies; hurt, a biter charges `CHARGE_TICKS`, others flee; its herd near it flees too.
    pub fn strike(&mut self, world: &World, id: u32, points: u8, from: DVec3, tick: u64) -> Struck {
        let kinds = &self.kinds;
        let Some(herd) = self.sites.values_mut().find(|h| h.animals.iter().any(|a| a.id == id)) else { return Struck::Missed };
        let k = herd.animals.iter().position(|a| a.id == id).unwrap();
        let kind = &kinds[herd.animals[k].kind as usize];
        if kind.health == 0 || points == 0 {
            return Struck::Missed;
        }
        let w = self.wounds.entry(id).or_default();
        (w.taken, w.hit) = (w.taken.saturating_add(points), tick);
        if w.taken >= kind.health {
            self.wounds.remove(&id);
            let a = herd.animals.remove(k);
            return Struck::Killed { kind: a.kind, at: a.p.pos, fwd: a.p.fwd };
        }
        let (bites, pack, struck) = (kind.bite > 0, kind.hunts > 0.0, herd.animals[k].kind);
        let at = herd.animals[k].p.pos;
        for a in herd.animals.iter_mut().filter(|a| a.id == id || (a.mind != Mind::Charge && (a.p.pos - at).length() < CHASE)) {
            if bites && (a.id == id || (pack && a.kind == struck)) {
                (a.mind, a.until) = (Mind::Charge, tick + CHARGE_TICKS);
            } else {
                let up = phys::up(world, a.p.pos);
                (a.mind, a.until, a.go) = (Mind::Flee, tick + 80 + (a.id as u64 % 41), phys::tangent(a.p.pos - from, up, a.p.fwd));
            }
            if a.id == id {
                // its voice: the client plays it when the count changes
                a.call = a.call.wrapping_add(1);
                // thrown off the blow, the larger the less; a fish swims by its own rule
                if !kind.swims {
                    phys::knock(world, &mut a.p, from, KNOCK / kind.scale.max(1.0));
                }
            }
        }
        Struck::Hurt
    }

    /// A real animal of `kind` at `d`, in its site (made first, so the seed's herd is not made again). None on water,
    /// hot ground (`hot`), or for no such kind; a fish only in deep water (`swim_spot`).
    pub fn add(&mut self, world: &World, kind: &str, d: DVec3, fwd: DVec3, tick: u64) -> Option<u32> {
        let k = self.kinds.iter().position(|k| k.name == kind)? as u16;
        let feet = if self.kinds[k as usize].swims || self.kinds[k as usize].floats { place(world, &self.kinds[k as usize], d)? } else { stand(world, d).filter(|_| !hot(world, d))? };
        let b = &world.bodies[0];
        self.wake(world, feet, tick);
        let s = Herds::site_of(world, feet - b.centre);
        let herd = self.sites.get_mut(&s)?;
        let id = self.next;
        self.next += 1;
        let fwd = phys::tangent(fwd, d, d.any_orthonormal_vector());
        herd.animals.push(Animal { id, kind: k, p: Player::at(feet, fwd), mind: Mind::Stand, until: tick + 40, go: fwd, call: 0 });
        Some(id)
    }

    /// Every animal of an awake site.
    pub fn awake_animals(&self, tick: u64) -> impl Iterator<Item = &Animal> {
        self.live.iter().map(|s| &self.sites[s]).filter(move |h| h.awake(tick)).flat_map(|h| h.animals.iter())
    }
    pub fn all(&self) -> impl Iterator<Item = &Animal> {
        self.sites.values().flat_map(|h| h.animals.iter())
    }
    /// Every animal `gone` says taken out (the ones a melting world burnt).
    pub fn remove_where(&mut self, gone: impl Fn(&Animal) -> bool) {
        for h in self.sites.values_mut() {
            h.animals.retain(|a| !gone(a));
        }
    }

    /// The kept delta, for the save and the hash: the next id, the clock, the kinds by name (an animal keeps
    /// its kind when rows of data/creatures.toml move) and every met site.
    /// shortcut: every met site is kept for good, empty ones too (at most the planet's 55k for the 4 km one);
    /// forget empty sites the seed makes again when long-running servers show their size.
    pub fn to_bytes(&self) -> Vec<u8> {
        let names: Vec<&str> = self.kinds.iter().map(|k| k.name.as_str()).collect();
        // No animal hurt: the layout from before ADR 0211, so a world without wounds hashes as before.
        if self.wounds.is_empty() {
            return postcard::to_allocvec(&(self.next, self.clock, names, &self.sites)).expect("herds serialise");
        }
        postcard::to_allocvec(&(self.next, self.clock, names, &self.sites, &self.wounds)).expect("herds serialise")
    }
    pub fn load(&mut self, bytes: &[u8]) -> Result<(), String> {
        // a save from before ADR 0211 has no wounds
        type Old = (u32, u64, Vec<String>, BTreeMap<Site, Herd>);
        let (next, clock, names, mut sites, wounds) = match postcard::from_bytes::<(u32, u64, Vec<String>, BTreeMap<Site, Herd>, BTreeMap<u32, Wound>)>(bytes) {
            Ok(v) => v,
            Err(_) => {
                let (n, c, names, s): Old = postcard::from_bytes(bytes).map_err(|e| format!("herds: {e}"))?;
                (n, c, names, s, BTreeMap::new())
            }
        };
        let map: Vec<Option<u16>> = names.iter().map(|n| self.kinds.iter().position(|k| &k.name == n).map(|i| i as u16)).collect();
        for a in sites.values_mut().flat_map(|h| &mut h.animals) {
            match map.get(a.kind as usize).copied().flatten() {
                Some(k) => a.kind = k,
                None => return Err(format!("herds: an animal of kind '{}', which data/creatures.toml no longer has", names.get(a.kind as usize).map_or("?", |n| n.as_str()))),
            }
        }
        self.live = sites.keys().copied().collect();
        (self.next, self.clock, self.sites, self.wounds) = (next, clock, sites, wounds);
        Ok(())
    }
}

/// A herd asleep since `h.near`, found at `tick` (ADR 0083): computed, not ticked. Each animal grazed to a hashed spot
/// within `LEASH` of home, at an eighth of walk speed, on land of home's biome; none of four tries, it stays.
fn drift(world: &World, h: &mut Herd, kinds: &[Kind], seed: u64, tick: u64) {
    let b = &world.bodies[0];
    let biome = |d: DVec3| {
        let (f, i, j) = b.locate(d);
        b.biome_at(f, i, j, d)
    };
    let up = (h.home - b.centre).normalize();
    let home_biome = biome(up);
    // the herds ran on for SLEEP_TICKS after the last player left
    let away = (tick - h.near - SLEEP_TICKS) as f64 / crate::net::TICK_HZ;
    let (e1, e2) = (up.any_orthonormal_vector(), up.cross(up.any_orthonormal_vector()));
    for a in &mut h.animals {
        let reach = kinds[a.kind as usize].walk * 0.125 * away;
        for k in 0..4 {
            let r = |n: u64| unit(h64(&[seed, a.id as u64, tick, 40 + k * 4 + n]));
            let (ang, rad) = (r(0) * std::f64::consts::TAU, LEASH * r(1).sqrt());
            let spot = h.home + (e1 * ang.cos_same() + e2 * ang.sin_same()) * rad;
            let way = spot - a.p.pos;
            let to = a.p.pos + way * (reach / way.length().max(1e-9)).min(1.0);
            let d = (to - b.centre).normalize();
            if biome(d) != home_biome {
                continue;
            }
            let Some(feet) = place(world, &kinds[a.kind as usize], d) else { continue };
            let fwd = phys::tangent(way, d, a.p.fwd);
            (a.p, a.mind, a.until, a.go) = (Player::at(feet, fwd), Mind::Stand, tick + 20 + (r(2) * 60.0) as u64, fwd);
            break;
        }
    }
}

/// The feet of an animal standing at direction `d` on body 0: the air over the ground, None on water.
fn stand(world: &World, d: DVec3) -> Option<DVec3> {
    let b = &world.bodies[0];
    let c = world.air_over_ground(0, d);
    let up = (world.block_centre(c) - b.centre).normalize();
    let feet = b.centre + up * (b.layer_r(c.pos.z as f64) + 0.02);
    if world.water_surface(feet + up * 0.1).is_some() {
        return None;
    }
    Some(feet)
}

/// Whether direction `d` on body 0 is no ground for an animal (ADR 0205, hot ground): lava on
/// it, or a live volcano's hot ground (`Body::hot_ground`).
pub fn hot(world: &World, d: DVec3) -> bool {
    let b = &world.bodies[0];
    b.hot_ground(d).is_some() || world.lava_at(b.centre + d * (b.layer_r(world.air_over_ground(0, d).pos.z as f64) + 0.12))
}

/// `stand`: an animal's place, body clear of trunks and crowns (ADR 0100), not on hot ground (`hot`).
fn stand_clear(world: &World, d: DVec3) -> Option<DVec3> {
    // (nor on the monolith's top)
    let (f, i, j) = world.bodies[0].locate(d);
    if world.bodies[0].by_monolith(f as u8, i.floor() as i32, j.floor() as i32, 1) {
        return None;
    }
    stand(world, d).filter(|&feet| !phys::blocked(world, feet) && !hot(world, d))
}

/// Water at least this deep (m) holds fish.
pub const SWIM_DEPTH: f64 = 1.5;

/// A fish's feet at `d` on body 0: under half way down water of `SWIM_DEPTH` at least; else None.
pub fn swim_spot(world: &World, d: DVec3) -> Option<DVec3> {
    let b = &world.bodies[0];
    let (floor, water) = ground_at(world, d);
    (water >= SWIM_DEPTH).then(|| b.centre + d * (floor + water * 0.45))
}

/// Water deeper than this (m) is not walked through: a floater sits on it, its feet this far under the top.
const WADE: f64 = 0.7;
const DRAUGHT: f64 = 0.15;

/// An animal of `kind` at `d`: deep water for a swimmer (clear of the bank), the top of it for a floater, else `stand_clear`.
fn place(world: &World, kind: &Kind, d: DVec3) -> Option<DVec3> {
    if kind.swims {
        swim_spot(world, d).filter(|&feet| !phys::blocked(world, feet))
    } else if let Some(feet) = Some(ground_at(world, d)).filter(|g| kind.floats && g.1 > WADE).map(|g| world.bodies[0].centre + d * (g.0 + g.1 - DRAUGHT)) {
        Some(feet).filter(|&feet| !phys::blocked(world, feet))
    } else {
        stand_clear(world, d)
    }
}

/// The ground's floor radius and the water's depth over it at direction `d`.
fn ground_at(world: &World, d: DVec3) -> (f64, f64) {
    let b = &world.bodies[0];
    let c = world.air_over_ground(0, d);
    let floor = b.layer_r(c.pos.z as f64);
    let water = world.water_surface(b.centre + d * (floor + 0.05)).map_or(0.0, |r| (r - floor).max(0.0));
    (floor, water)
}

/// Whether walking `dir` from `a` is safe for `look` m: no drop over 2.5 m, no rise over a block, no water over 0.7 m
/// deep, no lava, no live volcano's hot ground (one on it may walk it, any drop).
pub fn safe(world: &World, feet: DVec3, dir: DVec3, look: f64) -> bool {
    let b = &world.bodies[0];
    let up = (feet - b.centre).normalize();
    let here = (feet - b.centre).dot(up);
    let d = (feet + dir * look - b.centre).normalize();
    let (floor, water) = ground_at(world, d);
    let on_hot = b.hot_ground(up).is_some();
    (here - floor <= 2.5 || on_hot) && floor - here <= 1.05 && water <= WADE && !world.lava_at(b.centre + d * (floor + 0.05)) && (on_hot || b.hot_ground(d).is_none())
}

/// The heading `angle` radians about `up` from `fwd`.
fn turn(fwd: DVec3, up: DVec3, angle: f64) -> DVec3 {
    crate::same::turn(up, angle) * fwd
}

/// The longest a scare's flight lasts, ticks (`think`: 80 + 0..=40).
const SCARE_TICKS: u64 = 120;

/// No solid block between `a` and `b`, looked at every half metre.
fn open(world: &World, a: DVec3, b: DVec3) -> bool {
    let n = ((b - a).length() * 2.0).ceil().max(1.0);
    (1..n as u32).all(|k| !BLOCKS.solid(world.block(world.block_at(a + (b - a) * (k as f64 / n)))))
}

/// One animal's mind this tick. True when it is dead: it did not get off a volcano's hot ground in its time.
fn think(world: &World, a: &mut Animal, kind: &Kind, home: DVec3, players: &[(DVec3, DVec3)], prey: &[bool], sun: DVec3, centre: DVec3, seed: u64, tick: u64) -> bool {
    let up = (a.p.pos - centre).normalize_or(DVec3::Z);
    let r = |k: u64| h64(&[seed, a.id as u64, tick, k]);
    // On a live volcano's hot ground it is no survivor: it flees out from the crater, heading out every 2 s (the
    // look-ahead turns it round a wall), and has thrice its run to the edge plus 2 s; still on it then, it dies. Mind
    // stays Flee.
    if let Some(c) = world.bodies[0].hot_ground(up) {
        let out = phys::tangent(up - c.top.normalize(), up, a.p.fwd);
        if a.mind != Mind::Flee {
            let left = (crate::world::BARE * c.v.crater as f64) - (up - c.top.normalize()).length() * c.top.length();
            (a.mind, a.go, a.until) = (Mind::Flee, out, tick + 40 + (3.0 * crate::net::TICK_HZ * left.max(0.0) / kind.run.max(0.1)) as u64);
        } else if tick >= a.until {
            return true;
        } else if (tick + a.id as u64).is_multiple_of(40) {
            a.go = out;
        }
        return false;
    }
    // Charging (ADR 0211): at the nearest player in sight it may bite until its time is up; no scare turns it. It holds
    // beside them (zero `go`, `move_on`), not running in; with none to bite it calms (bugs/2026-11-30_18-29-34).
    if a.mind == Mind::Charge && tick < a.until {
        let near = players.iter().enumerate().filter(|(k, _)| prey.get(*k).copied().unwrap_or(true)).map(|(_, (feet, _))| *feet - a.p.pos).filter(|d| d.length() < CHASE).min_by(|x, y| x.length().total_cmp(&y.length()));
        match near {
            // (the whole distance: a player on a ledge over it is pressed at, not waited under)
            Some(d) if d.length() < HOLD => a.go = DVec3::ZERO,
            Some(d) => a.go = phys::tangent(d, up, a.p.fwd),
            None => a.until = tick,
        }
        if a.until > tick {
            return false;
        }
    }
    // off the hot ground with that time still running (longer than any scare's): it runs on 2 s, no more
    if a.mind == Mind::Flee && a.until > tick + SCARE_TICKS {
        a.until = tick + 40;
    }
    // a hunter at night (ADR 0402): at a player near that it sees and no fire keeps (`tick_with`), its growl first. Looked at
    // twice a second
    let night = sun.dot(up) < -0.05;
    if kind.hunts > 0.0 && night && (tick + a.id as u64).is_multiple_of(10) && a.mind != Mind::Flee {
        let sees = |(k, (feet, _)): (usize, &(DVec3, DVec3))| prey.get(k).copied().unwrap_or(true) && (*feet - a.p.pos).length() < kind.hunts && open(world, a.p.pos + up * 0.7, *feet + up * phys::EYE);
        if players.iter().enumerate().any(sees) {
            if a.mind != Mind::Charge {
                a.call = a.call.wrapping_add(1);
            }
            (a.mind, a.until, a.go) = (Mind::Charge, tick + CHARGE_TICKS, DVec3::ZERO);
            return false;
        }
    }
    // a player coming at it: flee, away from them
    for (feet, vel) in players {
        let rel = a.p.pos - *feet;
        let dist = rel.length();
        if dist < FEAR && dist > 1e-6 && vel.dot(rel / dist) > SCARE {
            a.go = phys::tangent(rel, up, a.p.fwd);
            if a.mind != Mind::Flee {
                a.until = tick + 80 + r(1) % 41;
                // its alarm call (ADR 0269): the client plays its voice
                a.call = a.call.wrapping_add(1);
            }
            a.mind = Mind::Flee;
            return false;
        }
    }
    if a.mind == Mind::Flee && tick < a.until {
        return false;
    }
    if night && kind.hunts == 0.0 {
        a.mind = Mind::Sleep;
        return false;
    }
    if a.mind == Mind::Sleep || tick >= a.until {
        let roll = r(2) % 10;
        a.mind = match roll {
            0..=2 => Mind::Stand,
            3..=6 => Mind::Graze,
            _ => Mind::Wander,
        };
        a.until = tick + match a.mind {
            Mind::Graze => 80 + r(3) % 121,
            _ => 60 + r(3) % 101,
        };
        if a.mind == Mind::Wander {
            let away = home - a.p.pos;
            a.go = if away.reject_from(up).length() > LEASH {
                phys::tangent(away, up, a.p.fwd)
            } else {
                turn(phys::tangent(a.p.fwd, up, up.any_orthonormal_vector()), up, (unit(r(4)) - 0.5) * std::f64::consts::TAU)
            };
        }
    }
    // a call now and then, about every 30 s
    if r(5) % 600 == 0 {
        a.call = a.call.wrapping_add(1);
    }
    false
}

/// Every 4 ticks a moving animal looks ahead: where `ok(from, heading)` says no, it turns 90 degrees either way,
/// then back. False when it is boxed in. (`ok` takes the heading itself, so the land walk's `safe` sees the very
/// numbers it did before this was shared: replays stay bit for bit.)
fn steer(a: &mut Animal, up: DVec3, tick: u64, ok: impl Fn(DVec3, DVec3) -> bool) -> bool {
    if !(tick + a.id as u64).is_multiple_of(4) || ok(a.p.pos, a.go) {
        return true;
    }
    let side = if h64(&[a.id as u64, tick, 9]).is_multiple_of(2) { 1.0 } else { -1.0 };
    let left = turn(a.go, up, side * std::f64::consts::FRAC_PI_2);
    a.go = if ok(a.p.pos, left) { left } else { turn(a.go, up, -side * std::f64::consts::FRAC_PI_2) };
    if !ok(a.p.pos, a.go) {
        a.go = -turn(a.go, up, -side * std::f64::consts::FRAC_PI_2);
        return ok(a.p.pos, a.go);
    }
    true
}

/// Fish step: no gravity; holds `swim_spot`'s depth, turns at shallows; out of deep water it falls.
fn swim(world: &World, a: &mut Animal, kind: &Kind, dt: f64, tick: u64) {
    let b = &world.bodies[0];
    let d = (a.p.pos - b.centre).normalize();
    let Some(want) = swim_spot(world, d) else {
        phys::step(world, &mut a.p, &Input::default(), dt);
        return;
    };
    let speed = match a.mind {
        Mind::Wander => kind.walk,
        Mind::Charge if a.go == DVec3::ZERO => 0.0,
        Mind::Flee | Mind::Charge => kind.run,
        _ => 0.0,
    };
    let wet = |at: DVec3| swim_spot(world, (at - b.centre).normalize()).is_some();
    let look = (speed * 0.6).max(1.5);
    let speed = if speed > 0.0 && !steer(a, d, tick, |at, dir| wet(at + dir * look)) {
        (a.mind, a.until) = (Mind::Stand, tick + 40);
        0.0
    } else {
        speed
    };
    let go = phys::tangent(a.go, d, a.p.fwd);
    let (r, r_want) = ((a.p.pos - b.centre).length(), (want - b.centre).length());
    let mut to = b.centre + d * (r + (r_want - r) * (dt * 4.0).min(1.0)) + go * speed * dt;
    if !wet(to) {
        // the shore between two looks ahead: it holds
        to = want;
    }
    if phys::blocked(world, to) {
        // its box is wider than its column: a higher bed beside it holds it where it is
        to = a.p.pos;
    }
    a.p.vel = (to - a.p.pos) / dt;
    (a.p.pos, a.p.up, a.p.on_ground) = (to, d, false);
    if speed > 0.0 {
        a.p.fwd = go;
    }
}

/// How high over the ground or water a scared bird climbs (m); one out for a turn stays under it. How fast it climbs and
/// comes down, m/s.
const SCARED_UP: f64 = 9.0;
const CLIMB: f64 = 3.0;
const SINK: f64 = 2.0;
/// With ground this near under it a bird is not flying but landing or hopping up a block: its feet and gravity do it.
const LANDING: f64 = 1.5;

/// Whether a bird means to be in the air: scared, and one wander in three (told by the tick it ends, so it holds for all of it).
fn on_wing(a: &Animal) -> bool {
    a.mind == Mind::Flee || (a.mind == Mind::Wander && h64(&[a.id as u64, a.until, 11]).is_multiple_of(3))
}

/// A bird in the air: no gravity. On the wing it climbs to its height over the ground and flies along its heading, turning
/// where something stands ahead; else it glides down, over deep water (one that does not float) or lava home first.
fn fly(world: &World, a: &mut Animal, kind: &Kind, home: DVec3, dt: f64, tick: u64) {
    let b = &world.bodies[0];
    let (d, r) = ((a.p.pos - b.centre).normalize(), (a.p.pos - b.centre).length());
    let (floor, water) = ground_at(world, d);
    let (up, wing) = (floor + water, on_wing(a));
    let no_landing = (water > WADE && !kind.floats) || world.lava_at(b.centre + d * (floor + 0.05)) || b.hot_ground(d).is_some();
    let high = if a.mind == Mind::Flee { SCARED_UP } else { 4.0 + (a.id % 4) as f64 };
    let climb = if wing || no_landing { ((up + high - r) / dt).clamp(-SINK, CLIMB) } else { -SINK };
    let speed = kind.run * if a.mind == Mind::Flee { 1.0 } else if wing || no_landing { 0.7 } else { 0.5 };
    let look = 1.0 + speed * 0.4;
    let open = |at: DVec3, dir: DVec3| !phys::blocked(world, at + dir * look);
    // the push of a blow is for one on its feet (`phys::step`): it does not wait for the landing
    a.p.push = DVec3::ZERO;
    let mut climb = climb;
    let clear = if no_landing && !wing && (home - a.p.pos).reject_from(d).length() > 4.0 {
        // over a cliff on the way it climbs; under a roof that does not help, so one stretch in four it goes along the wall
        let to_home = phys::tangent(home - a.p.pos, d, a.p.fwd);
        let free = open(a.p.pos, to_home);
        if !free {
            climb = CLIMB;
        }
        if (tick / 32 + a.id as u64).is_multiple_of(4) {
            steer(a, d, tick, open)
        } else {
            a.go = to_home;
            free
        }
    } else {
        steer(a, d, tick, open)
    };
    let go = phys::tangent(a.go, d, a.p.fwd);
    let at = |ahead: f64, rise: f64| b.centre + (a.p.pos + go * ahead - b.centre).normalize() * (r + rise);
    let (ahead, mut rise) = (if clear { speed * dt } else { 0.0 }, climb * dt);
    if kind.floats && climb < 0.0 && water > WADE && r + rise <= up - DRAUGHT {
        let down = b.centre + d * (up - DRAUGHT);
        if !phys::blocked(world, down) {
            (a.p.pos, a.p.vel, a.p.up, a.p.on_ground, a.p.fwd) = (down, DVec3::ZERO, d, true, go);
            return;
        }
        // a bank or a pier beside it: a little further on
        rise = 0.0;
    }
    // what is in its way it slides along or over; shut in on every side it holds
    let to = [at(ahead, rise), at(0.0, rise), at(ahead, 0.0)].into_iter().find(|&to| !phys::blocked(world, to)).unwrap_or(a.p.pos);
    a.p.vel = (to - a.p.pos) / dt;
    (a.p.pos, a.p.up, a.p.on_ground, a.p.fwd) = (to, d, false, go);
}

/// A floater on water too deep to wade: it sits at the top of it and paddles along its heading, turning at the shore. False
/// on land, which it walks.
fn float(world: &World, a: &mut Animal, speed: f64, dt: f64, tick: u64) -> bool {
    let b = &world.bodies[0];
    let deep = |at: DVec3| Some(ground_at(world, (at - b.centre).normalize())).filter(|g| g.1 > WADE).map(|g| g.0 + g.1 - DRAUGHT);
    let Some(top) = deep(a.p.pos).filter(|top| (a.p.pos - b.centre).length() < top + 0.5) else { return false };
    let d = (a.p.pos - b.centre).normalize();
    let clear = speed > 0.0 && steer(a, d, tick, |at, dir| deep(at + dir * 1.5).is_some());
    if speed > 0.0 && !clear {
        (a.mind, a.until) = (Mind::Stand, tick + 40);
    }
    let go = phys::tangent(a.go, d, a.p.fwd);
    let mut to = b.centre + (a.p.pos + go * if clear { speed * dt } else { 0.0 } - b.centre).normalize() * top;
    if deep(to).is_none() || phys::blocked(world, to) {
        to = b.centre + d * top;
        if phys::blocked(world, to) {
            to = a.p.pos;
        }
    }
    (a.p.vel, a.p.push) = (DVec3::ZERO, DVec3::ZERO);
    (a.p.pos, a.p.up, a.p.on_ground) = (to, d, true);
    if clear {
        a.p.fwd = go;
    }
    true
}

fn move_on(world: &World, a: &mut Animal, kind: &Kind, home: DVec3, dt: f64, tick: u64) {
    if kind.swims {
        return swim(world, a, kind, dt, tick);
    }
    let up = phys::up(world, a.p.pos);
    // a block placed on it, or ground grown over it: it climbs out on top, as `air_over_ground` stands it
    if phys::inside(world, &a.p) {
        let feet = stand(world, (a.p.pos - world.bodies[0].centre).normalize());
        // over water there is nowhere to stand: a floater goes up from where it is
        if let Some(feet) = feet.or(kind.floats.then_some(a.p.pos)) {
            (a.p.pos, a.p.vel) = (feet, DVec3::ZERO);
            // under a low limb its body may not fit there: on up a block at a time until it does (ADR 0092)
            for _ in 0..16 {
                if !phys::inside(world, &a.p) {
                    break;
                }
                a.p.pos += phys::up(world, a.p.pos);
            }
        }
        return;
    }
    let landing = kind.flies && !a.p.on_ground;
    if kind.flies && (on_wing(a) || (landing && !phys::blocked(world, a.p.pos - up * LANDING))) {
        return fly(world, a, kind, home, dt, tick);
    }
    let speed = match a.mind {
        Mind::Wander => kind.walk,
        Mind::Charge if a.go == DVec3::ZERO => 0.0,
        Mind::Flee | Mind::Charge => kind.run,
        _ => 0.0,
    };
    if kind.floats && (speed > 0.0 || !a.p.on_ground || (tick + a.id as u64).is_multiple_of(20)) && float(world, a, speed, dt, tick) {
        return;
    }
    if landing && a.p.vel.dot(up) < -SINK {
        // its wings hold it as it comes down
        a.p.vel += up * (-SINK - a.p.vel.dot(up));
    }
    if speed == 0.0 {
        // at rest on the ground: no physics, but once a second, so the ground dug away lets it fall
        if a.p.on_ground && a.p.vel.reject_from(up).length() < 1e-3 && !(tick + a.id as u64).is_multiple_of(20) {
            return;
        }
        phys::step(world, &mut a.p, &Input::default(), dt);
        return;
    }
    // every 4 ticks it looks ahead: a cliff, a wall or deep water turns it, either way
    let look = (speed * 0.6).max(1.5);
    if !steer(a, up, tick, |at, dir| safe(world, at, dir, look)) {
        // boxed in: it stands (on a volcano's hot ground its flight's time runs on: `think`)
        if world.bodies[0].hot_ground(up).is_none() {
            (a.mind, a.until) = (Mind::Stand, tick + 40);
        }
        return;
    }
    let go = phys::tangent(a.go, up, a.p.fwd);
    let mut inp = Input { mv: [(speed / phys::WALK) as f32, 0.0], fwd: go.as_vec3().to_array(), ..Input::default() };
    inp.jump = phys::ledge_ahead(world, &a.p);
    phys::step(world, &mut a.p, &inp, dt);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        World::new(256, 32, 1337)
    }
    fn herds() -> Herds {
        compiled(1337)
    }
    fn spawn(w: &World) -> DVec3 {
        let b = &w.bodies[0];
        stand(w, b.spawn).unwrap()
    }
    /// A tick at noon at the spawn (the clock's 0 is 9 am there): the sky's time is set to it.
    fn noon(w: &mut World) {
        w.time = 1800.0 * 3.0 / 24.0;
    }

    /// Whether `a` is one that is never on or in deep water.
    fn on_land(h: &Herds, a: &Animal) -> bool {
        let k = &h.kinds[a.kind as usize];
        !k.swims && !k.floats
    }

    /// ADR 0134: changed files reload speeds, keep animals; a file taking away or moving a kind is refused.
    #[test]
    fn a_reload_changes_the_speeds_and_keeps_the_animals() {
        let (c, hf) = (include_str!("../../../data/creatures.toml").replace("\r\n", "\n"), include_str!("../../../data/herds.toml"));
        let mut h = herds();
        h.next = 7;
        let boar = h.kinds.iter().position(|k| k.name == "boar").unwrap();
        assert_eq!(h.reload(&c, hf), Ok(false), "the same files are no change");
        let at = c.find("name = \"boar\"").unwrap();
        let faster = format!("{}{}", &c[..at], c[at..].replacen("run_speed = 5.0", "run_speed = 9.5", 1));
        assert_eq!(h.reload(&faster, hf), Ok(true));
        assert_eq!((h.kinds[boar].run, h.next), (9.5, 7), "the new speed, the herds as they were");
        let cut = c.find("[[creature]]\nname = \"boar\"").unwrap();
        let gone = format!("{}{}", &c[..cut], &c[cut + c[cut + 1..].find("[[creature]]").unwrap() + 1..]);
        let e = h.reload(&gone, hf).unwrap_err();
        assert!(e.contains("boar") && h.kinds[boar].run == 9.5, "{e}");
    }

    /// Herds live on the ground: a player far under or high over wakes none (bugs/2026-12-04_18-48-59: 25 herds a tick,
    /// 400 ms, flying near Terra's centre); at ground or in a cave, it wakes those round it.
    #[test]
    fn only_a_player_near_the_ground_wakes_herds() {
        let w = World::new(768, 32, 1337);
        let b = &w.bodies[0];
        let up = (spawn(&w) - b.centre).normalize();
        let ground = b.height(up);
        for (r, wakes) in [(ground + 1.0, true), (ground - 100.0, true), (0.1 * ground, false), (ground + 2000.0, false)] {
            let mut h = herds();
            h.wake(&w, b.centre + up * r, 1);
            assert_eq!(!h.sites.is_empty(), wakes, "{:.0} m from the ground", r - ground);
        }
    }

    #[test]
    fn the_files_parse_and_refuse_by_name() {
        let h = herds();
        assert!(h.kinds.iter().any(|k| k.name == "deer") && h.kinds.iter().any(|k| k.name == "hare"));
        let c = include_str!("../../../data/creatures.toml");
        let bad = |t: &str| Herds::parse(c, t, 1).err().unwrap();
        assert!(bad("[[herd]]\ncreature = \"unicorn\"\nbiomes = [\"grassland\"]\nshare = 0.5\nsize = [1, 2]\n").contains("unicorn"));
        assert!(bad("[[herd]]\ncreature = \"deer\"\nbiomes = [\"moon\"]\nshare = 0.5\nsize = [1, 2]\n").contains("moon"));
        assert!(bad("[[herd]]\ncreature = \"deer\"\nbiomes = [\"grassland\"]\nshare = 1.5\nsize = [1, 2]\n").contains("share"));
        assert!(bad("[[herd]]\ncreature = \"deer\"\nbiomes = [\"grassland\"]\nshare = 0.5\nsize = [3, 2]\n").contains("size"));
    }

    #[test]
    fn herds_come_from_the_seed_alone_and_stand_on_land() {
        let w = world();
        let (mut a, mut b) = (herds(), herds());
        let p = spawn(&w);
        a.tick(&w, &[(p, DVec3::ZERO)], 0, 0.0);
        b.tick(&w, &[(p, DVec3::ZERO)], 0, 0.0);
        assert_eq!(a.to_bytes(), b.to_bytes(), "the same seed, the same herds");
        let n = a.all().count();
        assert!(n >= 3, "25 sites near the spawn hold some animals: {n}");
        for x in a.all().filter(|x| on_land(&a, x)) {
            let c = w.block_at(x.p.pos + phys::up(&w, x.p.pos) * 0.3);
            assert_eq!(w.block(c), crate::blocks::AIR, "animal {} stands in air", x.id);
            assert!(w.water_surface(x.p.pos + phys::up(&w, x.p.pos) * 0.1).is_none());
        }
        let mut other = compiled(99);
        other.tick(&w, &[(p, DVec3::ZERO)], 0, 0.0);
        assert_ne!(other.to_bytes(), a.to_bytes(), "another seed, other herds");
    }

    #[test]
    fn nobody_near_nothing_is_made_or_stepped_and_a_met_herd_keeps() {
        let mut w = world();
        noon(&mut w);
        let mut h = herds();
        h.tick(&w, &[], 0, 0.05);
        assert!(h.sites.is_empty());
        let p = spawn(&w);
        h.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
        let met = h.sites.len();
        for t in 1..400 {
            h.tick(&w, &[(p, DVec3::ZERO)], t, 0.05);
        }
        let seen = h.sites.clone();
        // gone: after SLEEP_TICKS the herds freeze
        for t in 400..400 + SLEEP_TICKS + 1 {
            h.tick(&w, &[], t, 0.05);
        }
        let frozen = h.sites.clone();
        for t in 1000..1400 {
            h.tick(&w, &[], t, 0.05);
        }
        assert_eq!((h.awake, h.sites.len()), (0, met));
        assert_eq!(frozen, h.sites, "a sleeping site does not change");
        assert_ne!(seen, frozen, "the herd moved on in the ticks after the player left, then froze");
        let mut back = herds();
        back.load(&h.to_bytes()).unwrap();
        assert_eq!(back.to_bytes(), h.to_bytes());
        // the rows of data/creatures.toml in another order: each animal is still its own kind
        let text = include_str!("../../../data/creatures.toml").replace("\r\n", "\n");
        let mut rows: Vec<&str> = text.split("[[creature]]").skip(1).collect();
        rows.reverse();
        let mut moved = Herds::parse(&rows.iter().map(|r| format!("[[creature]]{r}")).collect::<String>(), include_str!("../../../data/herds.toml"), 1337).unwrap();
        moved.load(&h.to_bytes()).unwrap();
        let kind = |hs: &Herds| hs.all().map(|a| hs.kinds[a.kind as usize].name.clone()).collect::<Vec<_>>();
        assert_eq!(kind(&moved), kind(&h));
        assert!(h.all().any(|a| moved.kinds[a.kind as usize].name != h.kinds[a.kind as usize].name), "the indices did move");
    }

    #[test]
    fn a_herd_left_alone_is_found_moved_inside_its_range_the_same_each_run() {
        let mut w = world();
        noon(&mut w);
        let p = spawn(&w);
        let run = |away: u64| {
            let mut h = herds();
            for t in 0..100 {
                h.tick(&w, &[(p, DVec3::ZERO)], t, 0.05);
            }
            // the player leaves; the herds run on until they sleep, then freeze
            for t in 100..100 + SLEEP_TICKS + 2 {
                h.tick(&w, &[], t, 0.05);
            }
            let left: BTreeMap<u32, DVec3> = h.all().map(|a| (a.id, a.p.pos)).collect();
            // back after `away` ticks: found where the time gone took them (dt 0: no step on top)
            h.tick(&w, &[(p, DVec3::ZERO)], 100 + SLEEP_TICKS + 2 + away, 0.0);
            (h, left)
        };
        let five_min = 5 * 60 * crate::net::TICK_HZ as u64;
        let (h, left) = run(five_min);
        assert!(left.len() >= 3);
        let moved = h.all().filter(|a| (a.p.pos - left[&a.id]).length() > 1.0).count();
        assert!(moved * 4 >= left.len() * 3, "most drifted in five minutes: {moved} of {}", left.len());
        for herd in h.sites.values() {
            for a in herd.animals.iter().filter(|a| on_land(&h, a)) {
                assert!((a.p.pos - herd.home).length() < LEASH + 3.0, "animal {} drifted {:.1} m from home", a.id, (a.p.pos - herd.home).length());
                let up = phys::up(&w, a.p.pos);
                assert_eq!(w.block(w.block_at(a.p.pos + up * 0.3)), crate::blocks::AIR, "animal {} stands in air", a.id);
                assert!(w.water_surface(a.p.pos + up * 0.1).is_none(), "animal {} on water", a.id);
            }
        }
        assert_eq!(run(five_min).0.to_bytes(), h.to_bytes(), "the same absence, the same drift");
        // a short absence moves them less than a long one
        let (near, _) = run(20 * crate::net::TICK_HZ as u64);
        let far = |h: &Herds| h.all().map(|a| (a.p.pos - left[&a.id]).length()).sum::<f64>();
        assert!(far(&near) < far(&h), "20 s: {:.1} m in all, 5 min: {:.1} m", far(&near), far(&h));
    }

    #[test]
    fn they_graze_and_wander_by_day_and_sleep_at_night() {
        let mut w = world();
        noon(&mut w);
        let mut h = herds();
        let p = spawn(&w);
        let mut minds = std::collections::BTreeSet::new();
        let start: Vec<DVec3> = {
            h.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
            h.all().map(|a| a.p.pos).collect()
        };
        for t in 1..1200 {
            h.tick(&w, &[(p, DVec3::ZERO)], t, 0.05);
            minds.extend(h.all().map(|a| a.mind as u8));
        }
        assert!(minds.contains(&(Mind::Graze as u8)) && minds.contains(&(Mind::Wander as u8)) && !minds.contains(&(Mind::Sleep as u8)), "{minds:?}");
        let moved = h.all().zip(&start).filter(|(a, s)| (a.p.pos - **s).length() > 1.0).count();
        assert!(moved * 2 >= start.len(), "most wandered: {moved} of {}", start.len());
        for a in h.all() {
            let home = h.sites.values().find(|s| s.animals.iter().any(|b| b.id == a.id)).unwrap().home;
            assert!((a.p.pos - home).length() < LEASH + 30.0, "animal {} strayed {:.1} m", a.id, (a.p.pos - home).length());
            assert!(a.p.pos.is_finite());
        }
        // midnight
        w.time += 900.0;
        h.tick(&w, &[(p, DVec3::ZERO)], 1200, 0.05);
        assert!(h.all().all(|a| a.mind == Mind::Sleep));
        let calls: u32 = h.all().map(|a| a.call as u32).sum();
        assert!(calls > 0, "some called in a minute");
    }

    #[test]
    fn a_scared_one_cries_out_and_its_mates_run_with_it() {
        let mut w = world();
        noon(&mut w);
        let mut h = herds();
        let p = spawn(&w);
        h.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
        let id = h.add(&w, "deer", (p - w.bodies[0].centre).normalize(), DVec3::X, 0).unwrap();
        let a = h.find(id).unwrap().clone();
        let up = phys::up(&w, a.p.pos);
        let toward = phys::tangent(DVec3::X, up, DVec3::Y);
        let side = up.cross(toward);
        let mate = h.add(&w, "deer", (a.p.pos + side * 5.0 - w.bodies[0].centre).normalize(), DVec3::X, 0).unwrap();
        let far = h.add(&w, "deer", (a.p.pos + side * 30.0 - w.bodies[0].centre).normalize(), DVec3::X, 0).unwrap();
        // a walk at it, too slow to scare the mate off to the side by itself (ADR 0269)
        let me = a.p.pos - toward * 6.0;
        h.tick(&w, &[(me, toward * 3.0)], 1, 0.05);
        let b = h.find(id).unwrap();
        assert_eq!(b.mind, Mind::Flee);
        assert_eq!(b.call, a.call.wrapping_add(1), "its alarm call");
        assert_eq!(h.find(mate).unwrap().mind, Mind::Flee, "the mate near runs with it");
        assert_ne!(h.find(far).unwrap().mind, Mind::Flee, "one 30 m off does not");
    }

    #[test]
    fn a_dig_near_startles_and_one_far_does_not() {
        let mut w = world();
        noon(&mut w);
        let mut h = herds();
        let p = spawn(&w);
        h.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
        let id = h.add(&w, "deer", (p - w.bodies[0].centre).normalize(), DVec3::X, 0).unwrap();
        let a = h.find(id).unwrap().clone();
        let up = phys::up(&w, a.p.pos);
        let toward = phys::tangent(DVec3::X, up, DVec3::Y);
        h.startle(&w, a.p.pos + toward * (STARTLE + 3.0), 1);
        assert_ne!(h.find(id).unwrap().mind, Mind::Flee);
        h.startle(&w, a.p.pos + toward * 5.0, 2);
        let b = h.find(id).unwrap();
        assert_eq!(b.mind, Mind::Flee);
        assert!(b.go.dot(toward) < -0.9, "away from the noise: {}", b.go);
        assert_eq!(b.call, a.call.wrapping_add(1));
    }

    #[test]
    fn a_player_running_at_one_makes_it_flee_away() {
        let mut w = world();
        noon(&mut w);
        let mut h = herds();
        let p = spawn(&w);
        h.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
        let id = h.add(&w, "deer", (p - w.bodies[0].centre).normalize(), DVec3::X, 0).unwrap();
        let get = |h: &Herds| h.all().find(|a| a.id == id).unwrap().clone();
        let a = get(&h);
        let up = phys::up(&w, a.p.pos);
        let toward = phys::tangent(DVec3::X, up, DVec3::Y);
        let me = a.p.pos - toward * 6.0;
        h.tick(&w, &[(me, toward * 4.3)], 1, 0.05);
        assert_eq!(get(&h).mind, Mind::Flee);
        let d0 = (get(&h).p.pos - me).length();
        for t in 2..40 {
            h.tick(&w, &[(me, DVec3::ZERO)], t, 0.05);
        }
        let b = get(&h);
        assert_eq!(b.mind, Mind::Flee, "it keeps running a while");
        assert!((b.p.pos - me).length() > d0 + 3.0, "ran away: {d0:.1} -> {:.1}", (b.p.pos - me).length());
        // walking past slowly scares nothing
        let mut calm = herds();
        calm.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
        let id = calm.add(&w, "deer", (p - w.bodies[0].centre).normalize(), DVec3::X, 0).unwrap();
        calm.tick(&w, &[(me, toward * 1.0)], 1, 0.05);
        assert_ne!(calm.all().find(|a| a.id == id).unwrap().mind, Mind::Flee);
    }

    /// ADR 0211: hits add up to the kind's health; a hurt deer flees, a killed one is gone and says what it was.
    #[test]
    fn a_struck_animal_flees_and_dies_at_its_health() {
        let mut w = world();
        noon(&mut w);
        let mut h = herds();
        let p = spawn(&w);
        h.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
        let id = h.add(&w, "deer", (p - w.bodies[0].centre).normalize(), DVec3::X, 0).unwrap();
        let deer = h.kinds.iter().find(|k| k.name == "deer").unwrap().clone();
        assert!(deer.health > 4 && deer.meat > 0 && deer.bite == 0, "{deer:?}");
        let at = h.find(id).unwrap().p.pos;
        assert_eq!(h.strike(&w, id, 4, at - DVec3::X, 1), Struck::Hurt);
        assert_eq!(h.find(id).unwrap().mind, Mind::Flee, "a hurt deer flees");
        let mut t = 2;
        let killed = loop {
            match h.strike(&w, id, 4, at - DVec3::X, t) {
                Struck::Hurt => t += 1,
                s => break s,
            }
            assert!(t < 20);
        };
        assert!(matches!(killed, Struck::Killed { kind, .. } if h.kinds[kind as usize].name == "deer"), "{killed:?}");
        assert_eq!(t, (deer.health as u64).div_ceil(4), "health {} in hits of 4 (the first at tick 1)", deer.health);
        assert!(h.find(id).is_none() && h.wounds.is_empty(), "gone, and its wound with it");
        assert_eq!(h.strike(&w, id, 4, at, t), Struck::Missed, "no such animal");
    }

    /// ADR 0402: wolves leave players alone by day, hunt near ones at night; struck by day, the pack charges.
    #[test]
    fn wolves_hunt_at_night_and_keep_off_a_fire() {
        let mut w = world();
        noon(&mut w);
        let day = w.time;
        let p = spawn(&w);
        let c = w.bodies[0].centre;
        let run = |w: &World, prey: bool| {
            let mut h = herds();
            h.tick(w, &[(p, DVec3::ZERO)], 0, 0.05);
            let id = h.add(w, "wolf", (p - c).normalize(), DVec3::X, 0).unwrap();
            let up = phys::up(w, p);
            let me = h.find(id).unwrap().p.pos + phys::tangent(DVec3::X, up, DVec3::Y) * 6.0;
            let bites = (1..200).map(|t| h.tick_with(w, &[(me, DVec3::ZERO)], &[prey], t, 0.05).len()).sum::<usize>();
            (bites, h, id, me)
        };
        assert_eq!(run(&w, true).0, 0, "by day it lets a player be");
        w.time = (0..48).map(|k| day + k as f64 * 1800.0 / 48.0).find(|t| w.sky.sun_dir(*t).dot((p - c).normalize()) < -0.5).expect("a night");
        let (bites, _, _, me) = run(&w, true);
        assert!(bites > 1, "at night it hunts: {bites}");
        assert_eq!(run(&w, false).0, 0, "not one in creative");
        // in a world past the first wounds' healing it bites no faster, and a fire lit in the hunt ends it
        let mut h = herds();
        let t0 = HEAL_TICKS * 2;
        h.tick(&w, &[(p, DVec3::ZERO)], t0, 0.05);
        let id = h.add(&w, "wolf", (p - c).normalize(), DVec3::X, t0).unwrap();
        let calls = h.find(id).unwrap().call;
        let at: Vec<u64> = (t0 + 1..t0 + 400).filter(|t| !h.tick_with(&w, &[(me, DVec3::ZERO)], &[true], *t, 0.05).is_empty()).collect();
        assert!(at.len() > 5 && at.windows(2).all(|p| p[1] - p[0] >= BITE_EVERY), "{at:?}");
        assert_eq!(h.find(id).unwrap().call, calls.wrapping_add(1), "one howl a hunt");
        w.fires.insert(w.block_at(me));
        assert!((t0 + 400..t0 + 500).all(|t| h.tick_with(&w, &[(me, DVec3::ZERO)], &[true], t, 0.05).is_empty()), "a fire lit ends the hunt");
        w.fires.clear();
        // walled in, unseen
        let walls: Vec<crate::world::Block> = {
            let b = w.block_at(me + phys::up(&w, me) * 0.5);
            (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (0..=2).map(move |z| (i, j, z)))).filter(|&(i, j, z)| (i, j) != (0, 0) || z == 2).map(|(i, j, z)| crate::world::Block { pos: b.pos + glam::IVec3::new(i, j, z), ..b }).collect()
        };
        let was: Vec<u16> = walls.iter().map(|b| w.block(*b)).collect();
        walls.iter().for_each(|b| w.set_block(*b, BLOCKS.id("granite")));
        assert_eq!(run(&w, true).0, 0, "not one it cannot see");
        walls.iter().zip(was).for_each(|(b, m)| w.set_block(*b, m));
        w.fires.insert(w.block_at(me));
        assert_eq!(run(&w, true).0, 0, "not one by a fire");
        w.fires.clear();
        w.time = day;
        let (_, mut h, id, me) = run(&w, true);
        let mate = h.add(&w, "wolf", (h.find(id).unwrap().p.pos - c).normalize(), DVec3::X, 200).unwrap();
        assert_eq!(h.strike(&w, id, 1, me, 201), Struck::Hurt);
        assert!([id, mate].iter().all(|i| h.find(*i).unwrap().mind == Mind::Charge), "struck, the pack charges");
    }

    /// ADR 0211: a hurt boar charges, bites every `BITE_EVERY` at most, calms; heals after `HEAL_TICKS` unhit.
    #[test]
    fn a_hurt_boar_charges_and_bites_then_heals() {
        let mut w = world();
        noon(&mut w);
        let mut h = herds();
        let p = spawn(&w);
        h.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
        let id = h.add(&w, "boar", (p - w.bodies[0].centre).normalize(), DVec3::X, 0).unwrap();
        let at = h.find(id).unwrap().p.pos;
        let me = at + phys::tangent(DVec3::X, phys::up(&w, at), DVec3::Y) * 1.0;
        assert_eq!(h.strike(&w, id, 1, me, 1), Struck::Hurt);
        assert_eq!(h.find(id).unwrap().mind, Mind::Charge);
        let boar = h.kinds.iter().position(|k| k.name == "boar").unwrap() as u16;
        let mut bites = Vec::new();
        for t in 2..2 + BITE_EVERY * 2 {
            // the player keeps standing beside it, wherever it went
            let me = h.find(id).unwrap().p.pos + phys::tangent(DVec3::X, phys::up(&w, at), DVec3::Y) * 1.0;
            bites.extend(h.tick(&w, &[(me, DVec3::ZERO)], t, 0.0));
        }
        assert_eq!(bites.iter().map(|b| (b.0, b.1)).collect::<Vec<_>>(), [(0, boar), (0, boar)], "a bite every {BITE_EVERY} ticks");
        let far = at + DVec3::Y * 200.0;
        assert!(h.tick(&w, &[(far, DVec3::ZERO)], 2 + BITE_EVERY * 2, 0.0).is_empty(), "nobody near, no bite");
        // saved and loaded, the wound is there; an old save without wounds still loads
        let mut back = herds();
        back.load(&h.to_bytes()).unwrap();
        assert_eq!(back.wounds, h.wounds);
        let old = postcard::to_allocvec(&(h.next, h.clock, h.kinds.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), &h.sites)).unwrap();
        let mut back = herds();
        back.load(&old).unwrap();
        assert!(back.wounds.is_empty() && back.find(id).is_some());
        // left alone it calms down and the wound heals
        let t0 = 3 + BITE_EVERY * 2;
        for t in t0..t0 + CHARGE_TICKS.max(HEAL_TICKS) + 40 {
            h.tick(&w, &[(far, DVec3::ZERO)], t, 0.0);
        }
        assert_ne!(h.find(id).unwrap().mind, Mind::Charge);
        assert!(h.wounds.is_empty(), "healed");
    }

    /// The review of 0211: a player who cannot be bitten (creative, dead) beside one who can takes no bite.
    #[test]
    fn a_boar_bites_only_its_prey() {
        let mut w = world();
        noon(&mut w);
        let mut h = herds();
        let p = spawn(&w);
        h.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
        let id = h.add(&w, "boar", (p - w.bodies[0].centre).normalize(), DVec3::X, 0).unwrap();
        let at = h.find(id).unwrap().p.pos;
        let side = phys::tangent(DVec3::X, phys::up(&w, at), DVec3::Y);
        assert_eq!(h.strike(&w, id, 1, at + side, 1), Struck::Hurt);
        let bites = h.tick_with(&w, &[(at + side * 0.5, DVec3::ZERO), (at + side, DVec3::ZERO)], &[false, true], 2, 0.0);
        assert_eq!(bites.iter().map(|b| b.0).collect::<Vec<_>>(), vec![1], "the nearer one is not prey: the other is bitten");
    }

    /// bugs/2026-11-30_18-29-34: a charging boar stops short of prey; a creative player near: no charge.
    #[test]
    fn a_charging_boar_stops_short_and_leaves_a_creative_player_be() {
        let mut w = world();
        noon(&mut w);
        let mut h = herds();
        let p = spawn(&w);
        h.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
        let id = h.add(&w, "boar", (p - w.bodies[0].centre).normalize(), DVec3::X, 0).unwrap();
        let at = h.find(id).unwrap().p.pos;
        let side = phys::tangent(DVec3::X, phys::up(&w, at), DVec3::Y);
        let me = at + side * 4.0;
        assert_eq!(h.strike(&w, id, 1, me, 1), Struck::Hurt);
        let mut closest = f64::MAX;
        for t in 2..2 + 100 {
            h.tick_with(&w, &[(me, DVec3::ZERO)], &[true], t, 0.05);
            closest = closest.min((h.find(id).unwrap().p.pos - me).reject_from(phys::up(&w, me)).length());
        }
        assert!((0.9..BITE_RANGE).contains(&closest), "stops beside, within a bite: {closest} m");
        // the same, a creative player: it calms down, not charging them
        let id = h.add(&w, "boar", (p - w.bodies[0].centre).normalize(), DVec3::X, 200).unwrap();
        let at = h.find(id).unwrap().p.pos;
        let me = at + side * 4.0;
        assert_eq!(h.strike(&w, id, 1, me, 201), Struck::Hurt);
        h.tick_with(&w, &[(me, DVec3::ZERO)], &[false], 202, 0.05);
        assert_ne!(h.find(id).unwrap().mind, Mind::Charge, "no prey, no charge");
    }

    /// The aim at an animal: a ray meets its body's sphere, nearest point first; past it or beside it, no.
    #[test]
    fn a_ray_meets_an_animals_body() {
        let c = DVec3::new(5.0, 0.0, 0.0);
        assert!((ray_hit(DVec3::ZERO, DVec3::X, c, 1.0).unwrap() - 4.0).abs() < 1e-9);
        assert!(ray_hit(DVec3::ZERO, -DVec3::X, c, 1.0).is_none(), "behind");
        assert!(ray_hit(DVec3::ZERO, DVec3::Y, c, 1.0).is_none(), "beside");
    }

    #[test]
    fn a_cliff_or_deep_water_ahead_is_not_safe() {
        let mut w = world();
        let p = spawn(&w);
        let up = phys::up(&w, p);
        let ahead = phys::tangent(DVec3::X, up, DVec3::Y);
        assert!(safe(&w, p, ahead, 1.5) || safe(&w, p, -ahead, 1.5), "flat ground at the spawn");
        let dir = if safe(&w, p, ahead, 1.5) { ahead } else { -ahead };
        // dig a pit 4 deep across the way
        let centre = w.bodies[0].centre;
        for k in 0..5 {
            for s in [-1.0, 0.0, 1.0] {
                let q = p + dir * (1.0 + k as f64 * 0.5) + up.cross(dir) * s;
                let c = w.air_over_ground(0, (q - centre).normalize());
                for z in 1..=5 {
                    let mut cell = c;
                    cell.pos.z -= z;
                    w.set_block(cell, crate::blocks::AIR);
                }
            }
        }
        assert!(!safe(&w, p, dir, 1.5), "a pit 5 deep ahead");
    }

    #[test]
    fn a_herd_by_a_pit_never_falls_in() {
        let mut w = world();
        noon(&mut w);
        let p = spawn(&w);
        let centre = w.bodies[0].centre;
        let up = phys::up(&w, p);
        // a moat 4 deep, 2 wide, in a ring 6 m out
        let (e1, e2) = (up.any_orthonormal_vector(), up.cross(up.any_orthonormal_vector()));
        for k in 0..240 {
            let a = k as f64 / 240.0 * std::f64::consts::TAU;
            for r in [6.0, 6.5, 7.0, 7.5] {
                let q = p + (e1 * a.cos() + e2 * a.sin()) * r;
                let c = w.air_over_ground(0, (q - centre).normalize());
                for z in 1..=4 {
                    let mut cell = c;
                    cell.pos.z -= z;
                    w.set_block(cell, crate::blocks::AIR);
                }
            }
        }
        let mut h = herds();
        h.tick(&w, &[(p, DVec3::ZERO)], 0, 0.05);
        h.sites.values_mut().for_each(|s| s.animals.clear());
        let ids: Vec<u32> = (0..6).filter_map(|k| h.add(&w, "deer", (p + e1 * (k as f64 * 0.5 - 1.5) - centre).normalize(), e2, 0)).collect();
        assert_eq!(ids.len(), 6);
        let start: Vec<f64> = h.all().map(|a| (a.p.pos - centre).length()).collect();
        let mut low = f64::MAX;
        for t in 1..2400 {
            h.tick(&w, &[(p + up * 200.0, DVec3::ZERO)], t, 0.05);
            for (a, s0) in h.all().zip(&start) {
                low = low.min((a.p.pos - centre).length() - s0);
            }
        }
        // the moat is 4 deep; the ground around it rolls by a block or two
        assert!(low > -2.5, "one fell in the moat: {low:.2} m");
        assert!(h.all().zip(&start).any(|(a, _)| (a.p.pos - p).reject_from(up).length() > 2.5), "they did wander inside the ring");
    }

    /// Seed 79085's soak put an animal in a tree (ADR 0100); herds now stand clear of trunks.
    #[test]
    fn herds_stand_clear_of_trees() {
        let w = World::baked(256, crate::bodies::moon_columns(256), 79085);
        let b = &w.bodies[0];
        let mut h = compiled(79085);
        let feet: Vec<DVec3> = (0..6).flat_map(|f| (0..4).flat_map(move |i| (0..4).map(move |j| (f, i, j)))).map(|(f, i, j)| b.centre + b.dir(f, 32.0 + 64.0 * i as f64, 32.0 + 64.0 * j as f64) * b.height(b.dir(f, 32.0 + 64.0 * i as f64, 32.0 + 64.0 * j as f64))).collect();
        for p in &feet {
            h.wake(&w, *p, 0);
        }
        assert!(h.all().count() > 20, "herds were made: {}", h.all().count());
        let stuck = |h: &Herds| h.all().filter(|a| phys::inside(&w, &a.p)).map(|a| a.id).collect::<Vec<_>>();
        assert_eq!(stuck(&h), Vec::<u32>::new(), "made inside a block");
        for p in &feet {
            h.wake(&w, *p, 5000);
        }
        assert_eq!(stuck(&h), Vec::<u32>::new(), "drifted inside a block");
    }

    /// The tick's cost with a few hundred animals awake (ADR 0083): players spread over the noise land of the
    /// 4 km planet, each waking its 25 sites. `cargo test --release -p engine herds_tick_cost -- --ignored`.
    #[test]
    #[ignore]
    fn herds_tick_cost() {
        let mut w = World::new(6144, 1664, 1337);
        noon(&mut w);
        let b = &w.bodies[0];
        let mut h = herds();
        let players: Vec<(DVec3, DVec3)> = (0..400).filter_map(|k| stand(&w, (b.spawn + DVec3::new(0.06 * (k % 20) as f64 - 0.6, 0.06 * (k / 20) as f64 - 0.6, 0.0)).normalize()).map(|p| (p, DVec3::ZERO))).step_by(5).take(40).collect();
        for t in 0..200 {
            h.tick(&w, &players, t, 0.05);
        }
        let mut ms = Vec::new();
        for t in 200..800 {
            let s = std::time::Instant::now();
            h.tick(&w, &players, t, 0.05);
            ms.push(s.elapsed().as_secs_f64() * 1000.0);
        }
        ms.sort_by(f64::total_cmp);
        let walking = h.awake_animals(800).filter(|a| matches!(a.mind, Mind::Wander | Mind::Flee)).count();
        println!("{{\"herds_tick\":{{\"players\":{},\"awake\":{},\"walking\":{walking},\"mean_ms\":{:.3},\"p99_ms\":{:.3},\"max_ms\":{:.3}}}}}", players.len(), h.awake, ms.iter().sum::<f64>() / ms.len() as f64, ms[ms.len() * 99 / 100], ms[ms.len() - 1]);
        assert!(h.awake >= 200, "a few hundred awake: {}", h.awake);
    }

    /// The awake list against the slow walk over every site, through leaving, sleeping, coming back and a load.
    #[test]
    fn the_awake_list_is_what_a_walk_over_every_site_finds() {
        let mut w = world();
        noon(&mut w);
        let p = spawn(&w);
        let b = &w.bodies[0];
        let up = (p - b.centre).normalize();
        // (the planet's other side: it is small)
        let far = b.centre - up * b.height(-up);
        let (mut h, mut slept, mut back) = (herds(), false, false);
        for t in 0..4 * SLEEP_TICKS {
            // near the spawn, then far off until the spawn's herds sleep, then back
            let at = if t < 50 || t >= 2 * SLEEP_TICKS { p } else { far };
            // into new herds, as a restart does: with the spawn's awake and nobody there, and with them asleep
            if t == 100 || t == 300 {
                let kept = h.to_bytes();
                h = herds();
                h.load(&kept).unwrap();
            }
            h.tick(&w, &[(at, DVec3::ZERO)], t, 0.05);
            let slow: Vec<Site> = h.sites.iter().filter(|(_, s)| t.saturating_sub(s.near) <= SLEEP_TICKS).map(|(s, _)| *s).collect();
            assert_eq!(h.live.iter().copied().collect::<Vec<_>>(), slow, "tick {t}");
            let ids: Vec<u32> = slow.iter().flat_map(|s| &h.sites[s].animals).map(|a| a.id).collect();
            assert_eq!(h.awake_animals(t).map(|a| a.id).collect::<Vec<_>>(), ids, "tick {t}");
            let home = h.live.contains(&Herds::site_of(&w, up));
            slept |= !home;
            back |= slept && home;
        }
        assert!(slept && back, "the spawn's herds slept ({slept}) and woke again ({back})");
    }

    /// What the sites met long ago cost a tick and a send: one player, 55,000 sleeping sites (a whole 4 km planet).
    /// `cargo test --profile play -p engine old_sites_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn old_sites_cost() {
        let mut w = world();
        noon(&mut w);
        let p = [(spawn(&w), DVec3::ZERO)];
        for old in [0, 55_000] {
            let mut h = herds();
            h.tick(&w, &p, 0, 0.05);
            let herd = h.sites.values().find(|s| !s.animals.is_empty()).unwrap().clone();
            // (faces no planet has: never woken)
            h.sites.extend((0..old).map(|k| ((9, k, 0), herd.clone())));
            let kept = h.to_bytes();
            h.load(&kept).unwrap();
            let t0 = SLEEP_TICKS + 10;
            for t in 1..t0 {
                h.tick(&w, &p, t, 0.05);
            }
            let s = std::time::Instant::now();
            for t in t0..t0 + 400 {
                h.tick(&w, &p, t, 0.05);
                h.startle(&w, -p[0].0, t);
                std::hint::black_box(h.awake_animals(t).count());
            }
            println!("{{\"old_sites\":{old},\"awake\":{},\"ms_a_tick\":{:.4}}}", h.awake, s.elapsed().as_secs_f64() * 1000.0 / 400.0);
        }
    }

    /// A live volcano on the small planet, noon there.
    fn volcano() -> (World, crate::world::Crater) {
        let (seed, map) = crate::bake::volcano::tests::live_seed();
        let mut w = World::with_grid(768, crate::bodies::moon_columns(768), seed, Some(map), None, 0.0, 14);
        let c = w.bodies[0].craters().iter().find(|c| c.lake.is_some()).expect("a live crater with a lake").clone();
        // noon over the crater: the first quarter hour of the day the sun stands highest there
        w.time = (0..96).map(|k| k as f64 * 1800.0 / 96.0).max_by(|a, b| w.sky.sun_dir(*a).dot(c.top).total_cmp(&w.sky.sun_dir(*b).dot(c.top))).unwrap();
        (w, c)
    }
    /// The direction `k` crater radii out from the crater's middle, along its face's i.
    fn out(w: &World, c: &crate::world::Crater, k: f64) -> DVec3 {
        w.bodies[0].dir(c.face as usize, c.at.0 + k * c.v.crater as f64, c.at.1)
    }

    /// Bug 2026-11-24_18-45-16 (hares in a volcano): none is made on or walks onto a live volcano's hot ground.
    #[test]
    fn no_animal_is_made_on_a_live_volcanos_hot_ground_or_walks_onto_it() {
        let (w, c) = volcano();
        let b = &w.bodies[0];
        assert!(b.hot_ground(b.spawn).is_none() && b.hot_ground(out(&w, &c, 30.0)).is_none(), "the land far from it is not hot");
        let mut h = compiled(1);
        for k in [0.0, 0.5, 1.0, 1.5] {
            assert!(b.hot_ground(out(&w, &c, k)).is_some(), "{k} crater radii out is hot ground");
            assert_eq!(h.add(&w, "hare", out(&w, &c, k), DVec3::X, 0), None, "a hare made {k} crater radii out");
        }
        // every herd the seed makes round the cone stands off the hot ground
        for (x, y) in (-6..=6).flat_map(|x| (-6..=6).map(move |y| (x, y))) {
            let d = b.dir(c.face as usize, c.at.0 + x as f64 * 48.0, c.at.1 + y as f64 * 48.0);
            h.wake(&w, b.centre + d * b.height(d), 0);
        }
        let on_hot = |h: &Herds| h.all().filter(|a| b.hot_ground((a.p.pos - b.centre).normalize()).is_some()).count();
        assert_eq!(on_hot(&h), 0, "made on hot ground, of {}", h.all().count());
        // the first cool ground out from the middle, and a look from there back in
        let edge = (10..400).map(|k| k as f64 * 0.1).find(|&k| b.hot_ground(out(&w, &c, k)).is_none()).expect("the hot ground ends");
        let feet = stand(&w, out(&w, &c, edge)).expect("cool ground to stand on");
        let up = phys::up(&w, feet);
        let inward = phys::tangent(b.centre + c.top - feet, up, DVec3::X);
        assert!(!safe(&w, feet, inward, 3.0), "walking onto the hot ground is not safe");
    }

    /// Bug 2026-11-24_18-45-16: an animal on hot ground runs from the crater until off it; one in lava is gone.
    #[test]
    fn an_animal_on_hot_ground_flees_outward_and_one_in_lava_dies() {
        let (w, c) = volcano();
        let b = &w.bodies[0];
        let mut h = compiled(1);
        let edge = (10..400).map(|k| k as f64 * 0.1).find(|&k| b.hot_ground(out(&w, &c, k)).is_none()).expect("the hot ground ends");
        // a site made by a player far over the cone, then a hare set on the hot ground by hand and one in the lake
        let watcher = b.centre + out(&w, &c, edge) * (b.height(out(&w, &c, edge)) + 60.0);
        h.tick(&w, &[(watcher, DVec3::ZERO)], 0, 0.0);
        h.sites.values_mut().for_each(|s| s.animals.clear());
        let hare = h.kinds.iter().position(|k| k.name == "hare").unwrap() as u16;
        let put = |h: &mut Herds, d: DVec3, r: f64, id: u32| {
            let feet = b.centre + d * r;
            let s = Herds::site_of(&w, d);
            h.live.insert(s);
            h.sites.entry(s).or_insert(Herd { home: feet, animals: Vec::new(), near: 0 }).animals.push(Animal { id, kind: hare, p: Player::at(feet, DVec3::X), mind: Mind::Stand, until: 10_000, go: DVec3::X, call: 0 });
        };
        // eight hares round the cone, 4 columns inside the hot ground's edge (ids 10 to 17), and one in the lake (2)
        let ground = |d: DVec3| b.layer_r(w.air_over_ground(0, d).pos.z as f64) + 0.02;
        let reach = edge * c.v.crater as f64 - 4.0;
        for k in 0..8 {
            let az = k as f64 * std::f64::consts::TAU / 8.0;
            let d = b.dir(c.face as usize, c.at.0 + reach * az.cos(), c.at.1 + reach * az.sin());
            assert!(b.hot_ground(d).is_some());
            put(&mut h, d, ground(d), 10 + k);
        }
        // (a column deep enough to hold it: the lake's shallow edge columns are a layer deep)
        let deep = |&(i, j): &(i32, i32)| b.dir(c.face as usize, i as f64 + 0.5, j as f64 + 0.5);
        let lake = c.lake_cols.iter().map(deep).find(|&d| w.lava_at(b.centre + d * b.layer_r(c.lake.unwrap() as f64 - 1.2))).expect("the second hare is in the lake");
        put(&mut h, lake, b.layer_r(c.lake.unwrap() as f64 - 1.5), 2);
        let mut fled = std::collections::BTreeSet::new();
        for t in 1..600 {
            h.sites.values_mut().for_each(|s| s.near = t);
            h.tick(&w, &[], t, 0.05);
            fled.extend(h.all().filter(|a| a.mind == Mind::Flee).map(|a| a.id));
        }
        // (a notch in the cone's blocks can hold one: most get off in half a minute)
        let off = h.all().filter(|a| a.id >= 10 && b.hot_ground((a.p.pos - b.centre).normalize()).is_none()).count();
        assert!((10..18).all(|id| fled.contains(&id)) && off >= 6, "they ran off the hot ground: {off} of 8, fled {fled:?}");
        assert!(h.all().all(|a| a.id != 2), "the hare in the lava is gone");
    }

    /// Volcano review, the developer's case (hares in the crater's bowl): each is off hot ground within thrice its run
    /// to the edge plus 2 s, fled or dead; none circles for good.
    #[test]
    fn hares_in_the_crater_bowl_leave_the_hot_ground_or_die_and_none_flips() {
        let (w, c) = volcano();
        let b = &w.bodies[0];
        let mut h = compiled(1);
        let watcher = b.centre + c.top + c.top.normalize() * 80.0;
        h.tick(&w, &[(watcher, DVec3::ZERO)], 0, 0.0);
        h.sites.values_mut().for_each(|s| s.animals.clear());
        let hare = h.kinds.iter().position(|k| k.name == "hare").unwrap() as u16;
        let mut n = 0;
        for k in 0..16 {
            let az = k as f64 * std::f64::consts::TAU / 16.0;
            let d = out_at(&w, &c, 0.9, az);
            let Some(feet) = stand(&w, d) else { continue };
            if w.lava_at(feet + phys::up(&w, feet) * 0.3) {
                continue;
            }
            assert!(b.hot_ground(d).is_some());
            let s = Herds::site_of(&w, d);
            h.live.insert(s);
            h.sites.entry(s).or_insert(Herd { home: feet, animals: Vec::new(), near: 0 }).animals.push(Animal { id: 10 + k, kind: hare, p: Player::at(feet, DVec3::X), mind: Mind::Stand, until: 10_000, go: DVec3::X, call: 0 });
            n += 1;
        }
        assert!(n >= 6, "hares beside the lake: {n}");
        let mut minds: BTreeMap<u32, (Mind, u32)> = BTreeMap::new();
        // the longest time given: from the middle, 2 crater radii at a hare's run, thrice, and 2 s; and a second more
        let bound = 60 + (60.0 * 2.0 * c.v.crater as f64 / h.kinds[hare as usize].run) as u64;
        for t in 1..=bound {
            h.sites.values_mut().for_each(|s| s.near = t);
            h.tick(&w, &[], t, 0.05);
            // (its mind's changes while it is on the hot ground: the one to Flee and no more)
            for a in h.all().filter(|a| b.hot_ground((a.p.pos - b.centre).normalize()).is_some()) {
                let e = minds.entry(a.id).or_insert((a.mind, 0));
                if e.0 != a.mind {
                    *e = (a.mind, e.1 + 1);
                }
            }
        }
        let left: Vec<u32> = h.all().filter(|a| b.hot_ground((a.p.pos - b.centre).normalize()).is_some()).map(|a| a.id).collect();
        assert_eq!(left, Vec::<u32>::new(), "still on the hot ground after {bound} ticks, of {n}");
        assert!(minds.values().all(|m| m.1 <= 1), "a mind that flips on the hot ground: {minds:?}");
        assert!(h.all().count() < n, "some died in the bowl: {} of {n} live", h.all().count());
    }

    /// The direction `k` crater radii (metres on the ground) from the crater's middle, at azimuth `az` round it.
    fn out_at(w: &World, c: &crate::world::Crater, k: f64, az: f64) -> DVec3 {
        let _ = w;
        let up = c.top.normalize();
        let (e1, e2) = (up.any_orthonormal_vector(), up.cross(up.any_orthonormal_vector()));
        (up + (e1 * az.cos() + e2 * az.sin()) * (k * c.v.crater as f64 / c.top.length())).normalize()
    }

    /// Volcano review: hot ground is measured in metres round the crater's middle, not in face columns (a cone can lie
    /// over a seam): 1.9 crater radii out is hot all round, 2.1 is not.
    #[test]
    fn hot_ground_is_two_crater_radii_in_metres_all_the_way_round() {
        let (w, c) = volcano();
        let b = &w.bodies[0];
        for k in 0..16 {
            let az = k as f64 * std::f64::consts::TAU / 16.0;
            assert!(b.hot_ground(out_at(&w, &c, 1.9, az)).is_some(), "1.9 radii out at azimuth {k}");
            assert!(b.hot_ground(out_at(&w, &c, 2.1, az)).is_none(), "2.1 radii out at azimuth {k}");
        }
    }
    /// Directions over the test world's deep water (`swim_spot`), on a coarse grid of every face.
    fn deep(w: &World) -> Vec<DVec3> {
        let b = &w.bodies[0];
        let mut out = Vec::new();
        for f in 0..6 {
            for i in (4..b.n).step_by(16) {
                for j in (4..b.n).step_by(16) {
                    let d = b.dir(f, i as f64, j as f64);
                    if swim_spot(w, d).is_some() {
                        out.push(d);
                    }
                }
            }
        }
        out
    }

    /// Fish (the developer, 2026-11-29): schools only in deep water; they swim there by day, never leave.
    #[test]
    fn fish_are_made_in_deep_water_and_never_swim_out() {
        let mut w = world();
        noon(&mut w);
        let fish = herds().kinds.iter().position(|k| k.name == "fish").expect("a fish row") as u16;
        assert!(herds().kinds[fish as usize].swims && herds().kinds[fish as usize].meat_item == "raw fish");
        let spots = deep(&w);
        assert!(spots.len() > 20, "the test world has deep water: {}", spots.len());
        let b = &w.bodies[0];
        let mut h = herds();
        let feet: Vec<DVec3> = spots.iter().map(|d| swim_spot(&w, *d).unwrap()).collect();
        let players: Vec<(DVec3, DVec3)> = feet.iter().map(|f| (*f, DVec3::ZERO)).collect();
        h.tick(&w, &players, 0, 0.0);
        let start: BTreeMap<u32, DVec3> = h.all().filter(|a| a.kind == fish).map(|a| (a.id, a.p.pos)).collect();
        assert!(start.len() >= 5, "schools in the deep water: {}", start.len());
        for t in 1..1200 {
            h.tick(&w, &players, t, 0.05);
            if t % 50 == 0 {
                for a in h.all().filter(|a| a.kind == fish) {
                    let r = (a.p.pos - b.centre).length();
                    assert!(w.water_surface(a.p.pos).is_some_and(|s| s > r + 0.1), "fish {} out of the water at tick {t}", a.id);
                    // swimming in the water, not floating at the top nor lying on the bottom
                    let (floor, water) = ground_at(&w, (a.p.pos - b.centre).normalize());
                    assert!(r > floor + 0.2 && r < floor + water - 0.2, "fish {} at {r:.2}, the water {floor:.2} to {:.2} at tick {t}", a.id, floor + water);
                }
            }
        }
        let moved = h.all().filter(|a| start.get(&a.id).is_some_and(|s| (a.p.pos - *s).length() > 1.0)).count();
        assert!(moved * 2 >= start.len(), "most swam in a minute: {moved} of {}", start.len());
        assert!(h.all().filter(|a| on_land(&h, a)).all(|a| w.water_surface(a.p.pos + phys::up(&w, a.p.pos) * 0.1).is_none()), "no land animal in the water");
        // one asked for on land is refused, one in deep water is made
        assert_eq!(h.add(&w, "fish", (spawn(&w) - b.centre).normalize(), DVec3::X, 1200), None);
        assert!(h.add(&w, "fish", spots[0], DVec3::X, 1200).is_some());
    }

    /// A fish easing to depth beside a higher bed never ends inside it (soak, seed 7: sank into gabbro).
    #[test]
    fn a_fish_never_swims_into_the_bed_beside_it() {
        let mut w = world();
        let h = herds();
        let fish = h.kinds.iter().position(|k| k.name == "fish").unwrap();
        let b = w.bodies[0].clone();
        let stone = crate::blocks::BLOCKS.id("stone");
        let mut tried = 0;
        for d in deep(&w) {
            let want = swim_spot(&w, d).unwrap();
            if ground_at(&w, d).1 < 2.5 {
                continue;
            }
            // the eight columns around raised to just over the fish's depth
            let side = d.any_orthonormal_vector();
            let r_want = (want - b.centre).length();
            let mut top = 0.0f64;
            for k in 0..8 {
                let a = k as f64 * std::f64::consts::FRAC_PI_4;
                let s = side * a.cos() + d.cross(side) * a.sin();
                let mut c = w.air_over_ground(0, (want + s * 1.0 - b.centre).normalize());
                while b.layer_r(c.pos.z as f64) < r_want {
                    w.set_block(c, stone);
                    c.pos.z += 1;
                }
                top = top.max(b.layer_r(c.pos.z as f64));
            }
            // a start just over the raised bed, free, whose sink to the fish's depth would put its box in the bed
            let starts = (0..40).flat_map(|k| {
                let a = k as f64 * 0.157;
                let s = side * a.cos() + d.cross(side) * a.sin();
                (0..10).map(move |t| (s * (0.2 + t as f64 * 0.04), s))
            });
            let Some(p0) = starts.map(|(o, _)| (b.centre + d * (top + 0.05) + o, o)).find(|&(p, o)| !phys::blocked(&w, p) && phys::blocked(&w, want + o) && swim_spot(&w, (p - b.centre).normalize()).is_some_and(|q| ((q - b.centre).length() - r_want).abs() < 0.01)).map(|x| x.0) else {
                continue;
            };
            tried += 1;
            let mut a = Animal { id: 0, kind: fish as u16, p: Player::at(p0, side), mind: Mind::Stand, until: u64::MAX, go: side, call: 0 };
            for t in 0..100 {
                swim(&w, &mut a, &h.kinds[fish], 0.05, t);
                assert!(!phys::inside(&w, &a.p), "the fish at {:?} is inside the bed after {t} ticks", a.p.pos);
            }
            if tried >= 3 {
                break;
            }
        }
        assert!(tried > 0, "a deep spot with a start beside the raised bed");
    }

    /// A water herd is of a creature that swims or floats, a land herd of one that does not swim.
    #[test]
    fn a_water_herd_is_of_swimmers() {
        let c = include_str!("../../../data/creatures.toml");
        let bad = |t: &str| Herds::parse(c, t, 1).err().unwrap();
        assert!(bad("[[herd]]
creature = \"deer\"
water = true
share = 0.5
size = [1, 2]
").contains("swim"));
        assert!(bad("[[herd]]
creature = \"fish\"
biomes = [\"grassland\"]
share = 0.5
size = [1, 2]
").contains("swim"));
        assert!(bad("[[herd]]
creature = \"fish\"
water = true
biomes = [\"moon\"]
share = 0.5
size = [1, 2]
").contains("moon"));
    }

    /// The shares of a biome's herds, and of the water's in each biome, leave a site at most full; and every biome of Terra's land
    /// has an animal of its own.
    #[test]
    fn no_biome_is_over_full_and_every_land_has_animals() {
        let h = herds();
        for (b, row) in h.by_biome.iter().enumerate() {
            let name = &crate::biomes::ROWS.biomes[b].name;
            let water: f32 = h.in_water.iter().filter(|r| r.3.is_empty() || r.3.contains(&b)).map(|r| r.1).sum();
            let land: f32 = row.iter().map(|r| r.1).sum();
            assert!(land <= 1.0001 && water <= 1.0001, "{name}: land {land}, water {water}");
        }
        for name in ["ice", "tundra", "cold forest", "temperate forest", "grassland", "dry scrub", "desert", "savanna", "rain forest", "wetland", "alpine", "beach", "bog", "swamp", "mangrove", "dry forest", "steppe", "temperate rain forest", "forest tundra", "montane forest", "oasis", "salt marsh"] {
            let b = crate::biomes::ROWS.biomes.iter().position(|n| n.name == name).unwrap();
            assert!(!h.by_biome[b].is_empty(), "{name} has no animals");
        }
    }

    /// Herds with only the animals the test puts there.
    fn empty() -> Herds {
        Herds::parse(include_str!("../../../data/creatures.toml"), "", 1337).unwrap()
    }

    /// The birds (2026-12-23): one run at takes wing, climbs over the player's head, and is down on its feet again after.
    #[test]
    fn a_scared_bird_flies_up_and_comes_down_again() {
        let mut w = world();
        noon(&mut w);
        let b = w.bodies[0].clone();
        let d = b.spawn;
        for kind in ["robin", "gull", "duck", "parrot", "heron"] {
            let mut h = empty();
            let id = h.add(&w, kind, d, DVec3::X, 0).unwrap();
            let me = h.find(id).unwrap().p.pos;
            for t in 0..60 {
                h.tick(&w, &[(me, DVec3::ZERO)], t, 0.05);
            }
            let start = h.find(id).unwrap().p.pos;
            let side = d.any_orthonormal_vector();
            let over = |p: DVec3| {
                let (floor, water) = ground_at(&w, (p - b.centre).normalize());
                (p - b.centre).length() - floor - water
            };
            let (mut top, mut last) = (0.0f64, start);
            for t in 60..1000 {
                // five metres off, coming at it for the first second
                let run = if t < 80 { side * 5.0 } else { DVec3::ZERO };
                h.tick(&w, &[(start - side * 5.0, run)], t, 0.05);
                let a = h.find(id).unwrap();
                assert!(!phys::blocked(&w, a.p.pos), "{kind} inside a block at tick {t}");
                assert!((a.p.pos - last).length() < 0.7, "{kind} jumped {:.2} m in a tick", (a.p.pos - last).length());
                last = a.p.pos;
                top = top.max(over(a.p.pos));
                if t == 100 {
                    assert_eq!(h.act(a), FLYING, "{kind} is seen flying");
                }
            }
            assert!(top > 5.0 && top < SCARED_UP + 3.0, "{kind} climbed {top:.1} m");
            // seen at rest within a minute: every flight ends on the ground, the water or a tree
            let down = (1000..2200).any(|t| {
                h.tick(&w, &[(start, DVec3::ZERO)], t, 0.05);
                h.find(id).unwrap().p.on_ground
            });
            assert!(down, "{kind} never came down");
        }
    }

    /// A duck sits on deep water, its feet a little under the top, day and night; a robin put there is refused, and one
    /// left in the air over it does not come down on it.
    #[test]
    fn a_duck_floats_and_a_robin_keeps_off_the_water() {
        let mut w = world();
        noon(&mut w);
        let b = w.bodies[0].clone();
        // (the deep water nearest the spawn, where it is noon)
        let d = deep(&w).into_iter().max_by(|x, y| x.dot(b.spawn).total_cmp(&y.dot(b.spawn))).unwrap();
        let top = |p: DVec3| {
            let (floor, water) = ground_at(&w, (p - b.centre).normalize());
            (floor + water, water)
        };
        let mut h = empty();
        assert_eq!(h.add(&w, "robin", d, DVec3::X, 0), None);
        let id = h.add(&w, "duck", d, DVec3::X, 0).unwrap();
        let start = h.find(id).unwrap().p.pos;
        let (mut afloat, mut far) = (0, 0.0f64);
        for t in 0..2400 {
            h.tick(&w, &[(start, DVec3::ZERO)], t, 0.05);
            let a = h.find(id).unwrap();
            far = far.max((a.p.pos - start).length());
            let (r, (surface, water)) = ((a.p.pos - b.centre).length(), top(a.p.pos));
            if a.p.on_ground && water > WADE {
                afloat += 1;
                assert!((r - surface + DRAUGHT).abs() < 0.05, "at tick {t} it sits {:.2} m over the water", r - surface);
            }
            assert!(water <= WADE || r > surface - DRAUGHT - 0.05, "under water at tick {t}");
        }
        assert!(afloat > 600 && far > 1.0, "afloat {afloat} ticks of 2400, {far:.1} m from its start");
        // a robin in the air over the water
        let kind = h.kinds.iter().position(|k| k.name == "robin").unwrap();
        let at = b.centre + d * (top(b.centre + d).0 + 4.0);
        let mut a = Animal { id: 1, kind: kind as u16, p: Player::at(at, DVec3::X), mind: Mind::Stand, until: u64::MAX, go: DVec3::X, call: 0 };
        let home = spawn(&w);
        for t in 0..600 {
            move_on(&w, &mut a, &h.kinds[kind], home, 0.05, t);
            let (surface, water) = top(a.p.pos);
            assert!(water <= WADE || (a.p.pos - b.centre).length() > surface + 1.0, "the robin is down on the water at tick {t}");
        }
    }

    /// A duck with a block set on it comes out on top and goes on.
    #[test]
    fn a_pier_built_on_a_duck_does_not_hold_it() {
        let mut w = world();
        noon(&mut w);
        let b = w.bodies[0].clone();
        let stone = crate::blocks::BLOCKS.id("granite");
        let d = deep(&w).into_iter().max_by(|x, y| x.dot(b.spawn).total_cmp(&y.dot(b.spawn))).unwrap();
        let mut h = empty();
        let id = h.add(&w, "duck", d, DVec3::X, 0).unwrap();
        let start = h.find(id).unwrap().p.pos;
        w.set_block(w.block_at(start + d * 1.0), stone);
        assert!(phys::blocked(&w, start));
        let mut far = 0.0f64;
        for t in 0..2400 {
            h.tick(&w, &[(start, DVec3::ZERO)], t, 0.05);
            let a = h.find(id).unwrap();
            assert!(t == 0 || !phys::blocked(&w, a.p.pos), "the duck is in the block at tick {t}");
            far = far.max((a.p.pos - start).reject_from(d).length());
        }
        assert!(far > 2.0, "the duck never left: {far:.1} m");
    }

    /// Over water a bird on its way home gets onto or over a cliff higher than it flies.
    #[test]
    fn a_cliff_on_the_way_home_does_not_hold_a_bird() {
        let mut w = world();
        let b = w.bodies[0].clone();
        let stone = crate::blocks::BLOCKS.id("granite");
        let h = empty();
        let d = deep(&w)[0];
        let (floor, water) = ground_at(&w, d);
        let top = b.centre + d * (floor + water);
        let side = d.any_orthonormal_vector();
        for k in -30..=30 {
            for deep in 0..6 {
                let at = (top + side * (8.0 + deep as f64 * 0.5) + d.cross(side) * k as f64 * 0.5 - b.centre).normalize();
                let mut c = w.air_over_ground(0, at);
                while b.layer_r(c.pos.z as f64) < floor + water + 12.0 {
                    w.set_block(c, stone);
                    c.pos.z += 1;
                }
            }
        }
        let kind = h.kinds.iter().position(|k| k.name == "robin").unwrap();
        for id in 0..8 {
            let mut a = Animal { id, kind: kind as u16, p: Player::at(top + d * 4.0, DVec3::X), mind: Mind::Stand, until: u64::MAX, go: DVec3::X, call: 0 };
            a.p.push = side * 7.0;
            let home = top + side * 20.0;
            let there = (0..1200).any(|t| {
                move_on(&w, &mut a, &h.kinds[kind], home, 0.05, t);
                // (on the cliff's top it is over land, and may come down there)
                a.p.on_ground || (home - a.p.pos).reject_from(d).length() < 6.0
            });
            assert!(there, "robin {id} stays behind the wall, {:.1} m from home", (home - a.p.pos).reject_from(d).length());
            assert_eq!(a.p.push, DVec3::ZERO, "a blow's push does not wait for the landing");
        }
    }

    /// A herd's roll on deep water is its fishes', and a land bird's home is never the water its herd was put beside.
    #[test]
    fn a_land_birds_home_is_land() {
        let w = world();
        let mut h = herds();
        // every land roll a robin's
        let robin = h.kinds.iter().position(|k| k.name == "robin").unwrap() as u16;
        h.by_biome.iter_mut().for_each(|r| *r = vec![(robin, 1.0, [3, 4])]);
        let b = &w.bodies[0];
        let (mut next, mut beside) = (1, 0);
        for f in 0..6u8 {
            for i in 0..b.n as i32 / SITE {
                for j in 0..b.n as i32 / SITE {
                    let herd = h.generate(&w, (f, i, j), &mut next, 0);
                    if herd.animals.iter().any(|a| a.kind == robin) {
                        let (_, water) = ground_at(&w, (herd.home - b.centre).normalize());
                        assert!(water <= WADE, "site {f} {i} {j}: home under {water:.1} m of water");
                        beside += 1;
                    }
                }
            }
        }
        assert!(beside > 20, "{beside} herds");
    }
}
