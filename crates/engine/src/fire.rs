//! Fire that spreads (ADR 0286): a burning cell keeps its block (a log stays a log, the flames on it; bugs
//! 2026-11-29_15-09-43), kept here with till when it burns and in `World::fires`, what the clients are told. Only
//! burning cells are stepped, each once a second on its own tick of the second, and never more than `CAP` burn at
//! once. A burning cell sets a neighbour that burns (`Def::catches`) alight by chance, three times likelier upwards
//! and less downwards, more downwind; burnt out it leaves its fuel's ash (or air), water beside it or rain on it
//! open to the sky puts it out and gives the fuel back. Every chance is a hash of the seed, the tick and the cell, so
//! a replay and a save carried on burn alike.
use crate::blocks::{AIR, BLOCKS};
use crate::world::{mix, Block, World};
use glam::{DVec3, IVec3};
use std::collections::BTreeMap;

/// The most cells that burn at once: a forest fire burns on, a new cell catching only as an old one goes out.
pub const CAP: usize = 2048;
/// Ticks a step: each burning cell is stepped once in that many ticks, on its own one (a second at 20 Hz).
pub const STEP: u64 = crate::net::TICK_HZ as u64;
/// How much likelier the cell over a fire catches than one beside it, and the one under it.
pub const UP: f64 = 3.0;
pub const DOWN: f64 = 0.3;
/// Beside a fire: each m/s of wind along the way to the neighbour adds this share, the least share `LEE`.
pub const WIND: f64 = 0.15;
pub const LEE: f64 = 0.25;
/// Rain, mm an hour, that puts a burning cell open to the sky out with a chance of one a second.
pub const RAIN_OUT: f64 = 8.0;
/// Cells looked up over a burning one for a roof that keeps the rain off (an opaque block; leaves do not).
pub const ROOF: i32 = 32;
/// A cell that burnt when a save was loaded, or a fire placed by hand: what it burns is not known, so it burns this
/// long more, to air.
pub const LOADED_S: f64 = 30.0;
/// Ticks a cell put out by water or rain cannot catch again (ten seconds).
pub const DAMP: u64 = 10 * STEP;
/// The least oxygen in the air a fire burns in, atmospheres (`Gas::o2_share`: at the ground its share by moles): wood's limiting oxygen, about 14 % (Terra's air holds
/// 21 %, Mars's 0.2 %, Luna none). bugs/2026-11-29_15-25-59.
pub const MIN_O2: f64 = 0.14;
/// A burning cell's heat release, W: its flaming faces' (about 3 m2 of wood at 150 to 200 kW/m2), not its whole mass over
/// its burn time (the game burns a log in a minute and a quarter).
pub const HRR: f64 = 500e3;
/// Heat a kilogram of oxygen gives burnt, J, whatever the fuel (Thornton's rule): what a fire breathes is its heat over it.
pub const J_PER_KG_O2: f64 = 13.1e6;
/// Smoke a fire gives for each kg of oxygen it breathes (ADR 0335): wood's soot and carbon monoxide, about 5 % of the
/// fuel's mass in a room short of air, over the 1.33 kg of oxygen a kilogram of wood takes.
pub const SMOKE_PER_O2: f64 = 0.05 / 1.332;

/// A burning cell: its fuel (the block a doused one is again) and the tick it burns out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burn {
    pub fuel: u16,
    pub until: u64,
}

type K = (u16, u8, i32, i32, i32);
fn key(b: Block) -> K {
    (b.body, b.face, b.pos.x, b.pos.y, b.pos.z)
}
fn unkey(k: K) -> Block {
    Block { body: k.0, face: k.1, pos: IVec3::new(k.2, k.3, k.4) }
}

/// A number in 0..1 from the seed, the tick, a cell and what is asked of it.
fn roll(seed: i32, tick: u64, b: Block, what: u64) -> f64 {
    let h = mix(seed as u32 as u64 ^ mix(tick ^ mix(key_hash(key(b)) ^ mix(what))));
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// The `fire` block's id.
pub fn id() -> u16 {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("fire"));
    *ID
}

/// The chance a second block `m` catches beside a fire, 0 for one that does not burn.
pub fn catches(m: u16) -> f64 {
    BLOCKS.get(m).map_or(0.0, |d| d.catches as f64)
}

/// The six cells beside b on its face (none across a face's edge, none under layer 0), +z (up) first.
pub fn beside(w: &World, b: Block) -> impl Iterator<Item = Block> {
    let n = w.bodies[b.body as usize].n;
    [IVec3::Z, IVec3::NEG_Z, IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y]
        .into_iter()
        .map(move |d| Block { pos: b.pos + d, ..b })
        .filter(move |c| c.pos.x >= 0 && c.pos.y >= 0 && c.pos.x < n && c.pos.y < n && c.pos.z >= 0)
}

/// The cells that burn now.
#[derive(Default, Debug)]
pub struct Fires {
    burning: BTreeMap<K, Burn>,
    /// Cells that caught (true) or went out (false) since the server last took them: what the clients are told
    /// (`ToClient::Fires`, as a furnace's fire).
    pub news: Vec<(Block, bool)>,
    /// Whether the world's fire blocks were taken in (once, at the first step: a loaded save's fires burn on).
    scanned: bool,
    /// Cells put out by water or rain, and the tick until which they cannot catch.
    damp: BTreeMap<K, u64>,
    /// The cells a player stands in, set by the server each tick: none of them catches (a fire is solid).
    pub held: Vec<Block>,
}

impl Fires {
    pub fn len(&self) -> usize {
        self.burning.len()
    }
    pub fn is_empty(&self) -> bool {
        self.burning.is_empty()
    }
    pub fn get(&self, b: Block) -> Option<Burn> {
        self.burning.get(&key(b)).copied()
    }
    /// The cells that burn, in order.
    pub fn cells(&self) -> impl Iterator<Item = Block> + '_ {
        self.burning.keys().map(|&k| unkey(k))
    }

    /// Sets cell b alight if what it holds burns, it does not burn yet, fewer than `CAP` burn, no player stands in it
    /// and it was not put out in the last `DAMP` ticks; a door's other half catches with it (a dig takes both, so does
    /// a fire). The block stays; the cells set alight.
    pub fn light(&mut self, w: &mut World, b: Block, seed: i32, tick: u64) -> Vec<Block> {
        let m = w.block(b);
        let Some(d) = BLOCKS.get(m).filter(|d| d.burns > 0.0) else { return Vec::new() };
        if self.burning.contains_key(&key(b)) || self.burning.len() >= CAP || !w.loaded(b.body as usize) || self.held.contains(&b) || self.damp.get(&key(b)).is_some_and(|&u| tick < u) {
            return Vec::new();
        }
        let other = crate::edit::partner(w, b, m);
        // its time, a quarter either way
        let secs = d.burns as f64 * (0.75 + 0.5 * roll(seed, 0, b, 1));
        self.burning.insert(key(b), Burn { fuel: m, until: tick + (secs * crate::net::TICK_HZ).round() as u64 });
        self.news.push((b, true));
        w.fires.insert(b);
        let mut out = vec![b];
        if let Some(o) = other {
            out.extend(self.light(w, o, seed, tick));
        }
        out
    }

    /// Takes in a fire block that is not burning yet (a loaded save's from before fire kept its block, or placed by
    /// hand): it burns `LOADED_S` more, to air; over the cap it goes out at once, the edit returned.
    pub fn adopt(&mut self, w: &mut World, b: Block, seed: i32, tick: u64) -> Option<(Block, u16, u16)> {
        if self.burning.contains_key(&key(b)) || w.block(b) != id() {
            return None;
        }
        if self.burning.len() >= CAP {
            w.set_block(b, AIR);
            return Some((b, id(), AIR));
        }
        let secs = LOADED_S * (0.75 + 0.5 * roll(seed, 0, b, 1));
        self.burning.insert(key(b), Burn { fuel: id(), until: tick + (secs * crate::net::TICK_HZ).round() as u64 });
        self.news.push((b, true));
        w.fires.insert(b);
        None
    }

    /// Each of `cells` that burns set alight by the chance `heat` times its `catches` (a second's: lava beside
    /// it, a campfire under it).
    pub fn heat(&mut self, w: &mut World, cells: &[Block], heat: f64, seed: i32, tick: u64) -> Vec<Block> {
        let mut out = Vec::new();
        for &c in cells {
            let p = catches(w.block(c)) * heat;
            if p > 0.0 && roll(seed, tick, c, 2) < p {
                out.extend(self.light(w, c, seed, tick));
            }
        }
        out
    }

    /// One tick of the fires: the cells whose tick of the second this is are stepped (burnt out, put out, or
    /// spreading). `air(b)` is the rain on cell b, mm an hour, and the wind there, world m/s; `breath(b)` the share of
    /// oxygen by moles in the air cell b draws on (`MIN_O2`): under it a fire goes out, its fuel left, and a cell does
    /// not catch. The edits, as (cell, was, now), in the order made.
    pub fn step(&mut self, w: &mut World, seed: i32, tick: u64, air: &dyn Fn(&World, Block) -> (f64, DVec3), breath: &dyn Fn(&World, Block) -> f64) -> Vec<(Block, u16, u16)> {
        let fire = id();
        let mut out = Vec::new();
        if !self.scanned {
            self.scanned = true;
            let mut found: Vec<Block> = w.edits.iter().flat_map(|(k, cells)| cells.iter().filter(|(_, m)| **m == fire).map(move |(p, _)| Block { body: k.body, face: k.face, pos: *p })).collect();
            found.sort_by_key(|b| key(*b));
            for b in found {
                out.extend(self.adopt(w, b, seed, tick));
            }
        }
        if tick.is_multiple_of(STEP) {
            self.damp.retain(|_, u| *u > tick);
        }
        let due: Vec<(K, Burn)> = self.burning.iter().filter(|(k, _)| key_hash(**k) % STEP == tick % STEP).map(|(k, b)| (*k, *b)).collect();
        let mut catch = Vec::new();
        for (k, burn) in due {
            let b = unkey(k);
            if !w.loaded(b.body as usize) {
                continue;
            }
            // dug or built over: no longer a fire
            if w.block(b) != burn.fuel {
                self.burning.remove(&k);
                self.news.push((b, false));
                w.fires.remove(&b);
                continue;
            }
            let wet = beside(w, b).filter(|c| c.pos.z >= b.pos.z).any(|c| w.water_surface(w.block_centre(c)).is_some());
            let (rain, wind) = air(w, b);
            let rained = !wet && rain > 0.0 && roll(seed, tick, b, 3) < rain / RAIN_OUT && open_sky(w, b);
            let choked = !wet && !rained && breath(w, b) < MIN_O2;
            if wet || rained || choked || tick >= burn.until {
                self.burning.remove(&k);
                self.news.push((b, false));
                w.fires.remove(&b);
                if wet || rained || choked {
                    self.damp.insert(k, tick + DAMP);
                }
                // put out its fuel is left (a hand-placed fire, which is its own fuel, goes); burnt out its ash or air
                let out_now = if !(tick >= burn.until && !wet && !rained && !choked) { (burn.fuel == fire).then_some(AIR) } else { Some(BLOCKS.get(burn.fuel).and_then(|d| d.ash).unwrap_or(AIR)) };
                if let Some(now) = out_now {
                    w.set_block(b, now);
                    out.push((b, burn.fuel, now));
                }
                continue;
            }
            let at = w.block_centre(b);
            for (n, c) in beside(w, b).enumerate() {
                let p = catches(w.block(c));
                if p == 0.0 {
                    continue;
                }
                let way = match c.pos.z - b.pos.z {
                    1 => UP,
                    -1 => DOWN,
                    _ => (1.0 + WIND * wind.dot((w.block_centre(c) - at).normalize_or_zero())).max(LEE),
                };
                if roll(seed, tick, b, 8 + n as u64) < p * way && breath(w, c) >= MIN_O2 {
                    catch.push(c);
                }
            }
        }
        for c in catch {
            self.light(w, c, seed, tick);
        }
        out
    }
}

fn key_hash(k: K) -> u64 {
    mix(crate::liquid::body_word(k.0) ^ (k.1 as u64) << 48 ^ (k.2 as u32 as u64)) ^ mix((k.3 as u32 as u64) << 32 ^ k.4 as u32 as u64)
}

/// Whether rain reaches cell b: no opaque block in the `ROOF` cells over it.
pub fn open_sky(w: &World, b: Block) -> bool {
    (1..=ROOF).all(|dz| {
        let m = w.block(Block { pos: b.pos + IVec3::Z * dz, ..b });
        !(BLOCKS.solid(m) && BLOCKS.opaque(m))
    })
}

#[cfg(test)]
#[path = "fire_tests.rs"]
mod tests;
