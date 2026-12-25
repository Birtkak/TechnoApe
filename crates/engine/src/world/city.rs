//! The Indigenti's city (`docs/design/indigenti-world.md`, "The first piece"): the world of generation `CITY` is flat ground that was all
//! city once. What stands on it is a pure function of the place (`City::cell`), given to every reader of the world as its plants are
//! (`Body::plants_with`), so physics, light, water and the far chunks take it as they take a tree, and nothing of it is stored.
//!
//! One street has people. Its places (`homes`, `posts`, `works`) are worked out here too, and so is what a first delivery mends
//! (`mending`): the same cells asked with `mended` true, which the server lays as edits.
use super::*;
use crate::same::Same;

/// A plot's edge, columns: a house and half the street on each of its sides.
pub const LOT: i32 = 48;
/// Half a street, columns.
const HALF: i32 = 5;
/// A house's edge.
const WIDE: i32 = LOT - 2 * HALF;
/// Every so many plots, an avenue across and one along.
const BLOCK: i32 = 8;
/// The hall's middle from the face's, columns: the avenue's middle.
pub const HALL: (i32, i32) = (24, 24);
/// Where one arrives: on the avenue, the hall before and the sunset behind.
pub const ARRIVE: (i32, i32) = (258, 24);
/// The hall's square's radius and its height.
const SQUARE: f64 = 120.0;
const CROWN: f64 = 118.0;
/// The works' corner from the face's middle, and how long and wide they are.
pub const WORKS: (i32, i32) = (144, 96);
pub const WORKS_SIZE: (i32, i32) = (96, 38);
/// The row of the works its belt runs along, and the first of its cells and the one past the last.
const LINE: i32 = 16;
const LINE_ENDS: (i32, i32) = (4, WORKS_SIZE.0 - 4);
/// The old launch rail's arches: their radius, and how far apart they stand along the avenue.
const ARCH: f64 = 250.0;
const ARCH_EVERY: f64 = 384.0;
/// Nothing stands higher over the ground, m.
pub const TALL: i32 = 360;
/// How far from the hall the streets are swept and may be lit, columns.
const LIVED: f64 = 330.0;

/// What a cell of the city is made of; `block` says of which of the game's blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuff {
    Air,
    Pave,
    Kerb,
    Wall,
    Band,
    Glass,
    Lit,
    Floor,
    Iron,
    Rubble,
    /// A lamp that burns, and one that does not.
    Lamp,
    Dead,
    Grass,
    Leaf,
    Wood,
    Copper,
    Seam,
    Patch,
    Bed,
    Table,
    /// The works' line, and what drives it, under its middle.
    Belt,
    Drive,
}
use Stuff::*;

impl Stuff {
    pub fn block(self) -> u16 {
        static IDS: std::sync::LazyLock<[u16; 22]> = std::sync::LazyLock::new(|| {
            [
                "air", "tessera rock", "slate", "dolomite", "iron-stained rock", "glass", "lamp", "planks", "iron", "breccia", "lamp", "amber glass", "meadow grass", "oak leaves", "oak log", "bronze", "monolith seam", "copper-stained rock", "cut wool",
                "table", "conveyor", "dev generator",
            ]
            .map(|n| if n == "cut wool" { BLOCKS.id("red balloon cloth") } else { BLOCKS.id(n) })
        });
        IDS[self as usize]
    }
}

fn hash(a: i32, b: i32, c: i32) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ (c as u32).wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}
/// 0 to 1, of three whole numbers.
fn roll(a: i32, b: i32, c: i32) -> f64 {
    hash(a, b, c) as f64 / u32::MAX as f64
}
/// Smooth noise, 0 to 1, a metre a unit.
fn noise(p: [f64; 3]) -> f64 {
    let f = p.map(f64::floor);
    let [x, y, z] = f.map(|v| v as i32);
    let [a, b, c] = std::array::from_fn(|k| {
        let v: f64 = p[k] - f[k];
        v * v * (3.0 - 2.0 * v)
    });
    let l = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let g = |dx, dy, dz| roll(x + dx, y + dy, z + dz);
    l(l(l(g(0, 0, 0), g(1, 0, 0), a), l(g(0, 1, 0), g(1, 1, 0), a), b), l(l(g(0, 0, 1), g(1, 0, 1), a), l(g(0, 1, 1), g(1, 1, 1), a), b), c)
}
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One plot.
#[derive(Clone, Copy, Debug)]
struct Lot {
    /// An avenue's.
    open: bool,
    /// Its house's height, and which of the five shapes it has.
    h: i32,
    kind: u32,
    /// The share that is gone, the share of its windows with a light, and whether it was mended.
    dmg: f64,
    lit: f64,
    fixed: bool,
    /// Somebody lives there: it has doors, and its ground floor is whole.
    home: bool,
}

/// The plots people live in, (a, b): along the avenue, in two rows.
pub const HOMES: [(i32, i32); 7] = [(3, 1), (4, 1), (5, 1), (6, 1), (4, -1), (5, -1), (6, -1)];
/// The houses the first delivery mends, in order.
pub const MENDED: [(i32, i32); 3] = [(4, -1), (5, -1), (4, 1)];
/// How many beds a home has.
pub const BEDS: usize = 5;

/// The city of a planet of `n` columns a face.
#[derive(Clone, Copy, Debug)]
pub struct City {
    pub n: i32,
}

impl City {
    /// The face it stands round the middle of.
    pub const FACE: u8 = 0;

    fn lot(&self, face: i32, a: i32, b: i32, mended: bool) -> Lot {
        let (u, v) = ((a as f64 + 0.5) * LOT as f64, (b as f64 + 0.5) * LOT as f64);
        let hall = if face == Self::FACE as i32 { (u - HALL.0 as f64).hypot_same(v - HALL.1 as f64) } else { f64::MAX };
        let open = b.rem_euclid(BLOCK) == 0 || a.rem_euclid(BLOCK) == 0;
        let here = face == Self::FACE as i32;
        let home = here && HOMES.contains(&(a, b));
        let fixed = mended && here && MENDED.contains(&(a, b));
        // the old city's middles, where it was tall: some 600 m across, and the one round the hall
        let core = noise([u / 560.0 + 9.0, v / 560.0 + 2.0, face as f64 * 7.0 + 5.5]).max(if hall < 2500.0 { 0.93 - hall / 3000.0 } else { 0.0 });
        let q = roll(a, b, face + 10);
        let mut h = 10.0 + 24.0 * q + 330.0 * smooth(0.45, 0.95, core).powf_same(1.6) * (0.25 + 0.75 * roll(a, b, face + 20).powf_same(1.5));
        if hall < 420.0 {
            h = h.min(24.0 + 46.0 * q);
        }
        if home {
            h = 16.0 + 16.0 * q;
        }
        let h = h.min(TALL as f64 - 4.0);
        // (they save what they have: a room here and there)
        let lit = if home { 0.2 } else if hall < 260.0 { 0.06 } else { 0.0 };
        let near = hall < LIVED;
        let lit = if mended && near { 1.4 } else { lit };
        let dmg = if fixed { 0.0 } else { (0.32 + 0.55 * roll(a, b, face + 40)) * if near { 0.55 } else { 1.0 } };
        // (a round house with a court has no room for beds)
        let kind = match hash(a, b, face + 50) % 5 {
            2 if home => 0,
            k => k,
        };
        Lot { open, h: if open { 0 } else { (h / 4.0).round() as i32 * 4 }, kind, dmg, lit, fixed, home }
    }

    /// Face point (i, j)'s columns from the face's middle.
    fn from_mid(&self, i: i32, j: i32) -> (i32, i32) {
        (i - self.n / 2, j - self.n / 2)
    }
    /// The face's column of a place given from its middle.
    pub fn column(&self, u: i32, v: i32) -> (i32, i32) {
        (u + self.n / 2, v + self.n / 2)
    }

    /// What stands in cell k (0: the first over the ground, under 0: the street itself) of column (i, j).
    pub fn cell(&self, face: u8, i: i32, j: i32, k: i32, mended: bool) -> Stuff {
        let (u, v) = self.from_mid(i, j);
        self.in_lot(self.lot(face as i32, u.div_euclid(LOT), v.div_euclid(LOT), mended), face as i32, u, v, k, mended)
    }
    /// What stands in column (i, j) over the street, whose first air is layer `street`, in cells `s` layers high (1, or a far chunk's): each
    /// that is not air, from the ground up, its place in such cells and its block. A far cell is what stands at its middle.
    pub fn over(&self, face: u8, i: i32, j: i32, s: i32, street: i32, mut put: impl FnMut(i32, u16)) {
        let (u, v) = self.from_mid(i, j);
        let l = self.lot(face as i32, u.div_euclid(LOT), v.div_euclid(LOT), false);
        for z in street.div_euclid(s)..=(street + self.top(l, face as i32, u, v)).div_euclid(s) {
            let k = z * s + s / 2 - street;
            let m = if k < 0 { Air } else { self.in_lot(l, face as i32, u, v, k, false) };
            if m != Air {
                put(z, m.block());
            }
        }
    }
    /// The three blocks of the ground under column (i, j): the street, what it lies on and the rock.
    pub fn ground(&self, face: u8, i: i32, j: i32) -> [u16; 3] {
        [self.cell(face, i, j, -1, false).block(), Kerb.block(), BLOCKS.id("stone")]
    }
    /// The highest layer anything stands at in a column, a bound.
    fn top(&self, l: Lot, face: i32, u: i32, v: i32) -> i32 {
        let mut t = if l.open { 21 } else { l.h + 1 }.max(8);
        if face == Self::FACE as i32 {
            let (x, y) = ((u - HALL.0) as f64, (v - HALL.1) as f64);
            if x.hypot_same(y) <= SQUARE {
                t = t.max(CROWN as i32);
            }
            if Self::in_works(u, v) {
                t = t.max(30);
            }
            if arch_at(u as f64 + 0.5).is_some() && y.abs() < ARCH + 10.0 {
                t = t.max(ARCH as i32 + 10);
            }
        }
        t.min(TALL)
    }
    fn in_works(u: i32, v: i32) -> bool {
        (0..WORKS_SIZE.0).contains(&(u - WORKS.0)) && (0..WORKS_SIZE.1).contains(&(v - WORKS.1))
    }

    fn in_lot(&self, l: Lot, face: i32, i: i32, j: i32, k: i32, mended: bool) -> Stuff {
        let (a, b) = (i.div_euclid(LOT), j.div_euclid(LOT));
        let (u, v, z) = (i as f64 + 0.5, j as f64 + 0.5, k as f64 + 0.5);
        if face == Self::FACE as i32 {
            if let Some(m) = hall(u - HALL.0 as f64, v - HALL.1 as f64, z) {
                return m;
            }
            if Self::in_works(i, j) {
                return works(i - WORKS.0, j - WORKS.1, k, mended);
            }
            if let Some(m) = arch(u, v - HALL.1 as f64, z).filter(|_| k >= 0) {
                return m;
            }
        }
        let (x, y) = (i.rem_euclid(LOT), j.rem_euclid(LOT));
        if k < 0 {
            if l.open {
                let e = if b.rem_euclid(BLOCK) == 0 { y } else { x };
                if e == 13 || e == 34 {
                    // (what the first delivery sends out runs under the kerbs, seen through them)
                    let (d, s) = (u.hypot_same(v), x + y - e);
                    return if mended && face == Self::FACE as i32 && d < LIVED && s % 4 == 0 { Seam } else { Kerb };
                }
            }
            return Pave;
        }
        // (a street is swept where people live)
        let hall = u.hypot_same(v);
        let swept = face == Self::FACE as i32 && hall < LIVED + LOT as f64;
        if l.open {
            return self.avenue(l, face, (i, j, k), swept, mended);
        }
        let (bx, by) = (x - HALF, y - HALF);
        // cells in from the plot's side
        let e = bx.min(by).min(WIDE - 1 - bx).min(WIDE - 1 - by);
        if e < 0 {
            let heap = l.dmg * 6.0 * noise([u / 5.0, v / 5.0, 3.0]) - 1.6 + (e as f64 + 1.0) * 0.45;
            if !swept && z < heap {
                return Rubble;
            }
            // posts along the kerb: one at each home burns, and the first delivery lights the rest
            if swept && k < 5 && (x + 1) % 12 == 0 && (y + 1) % 12 == 0 && e == -2 {
                return if k < 4 { Iron } else if mended || l.home && (x == 23 || y == 23) { Lamp } else { Dead };
            }
            return Air;
        }
        if k > l.h {
            return Air;
        }
        self.house(l, face, (i, j, k), (bx, by), (a, b))
    }

    /// The house of plot (a, b), at cell (bx, by) from its corner.
    fn house(&self, l: Lot, face: i32, (i, j, k): (i32, i32, i32), (bx, by): (i32, i32), (a, b): (i32, i32)) -> Stuff {
        let (u, v, z) = (i as f64 + 0.5, j as f64 + 0.5, k as f64 + 0.5);
        let t = z / l.h as f64;
        let half = WIDE as f64 / 2.0;
        let (cx, cy) = (bx as f64 + 0.5 - half, by as f64 + 0.5 - half);
        let e = bx.min(by).min(WIDE - 1 - bx).min(WIDE - 1 - by) as f64;
        let rad = cx.hypot_same(cy);
        // how deep the cell lies inside the house's skin
        let deep = match l.kind {
            0 => half - rad - 2.0 * (t * 3.0).floor(),
            1 => e - 4.0 * (t * 4.0).floor(),
            2 => (half - rad).min(rad - 7.0),
            3 => e - if t > 0.55 { 7.0 } else { 0.0 } - if t > 0.85 { 4.0 } else { 0.0 },
            _ => (half - rad - half * 0.55 * t * t).min(half),
        };
        if deep < 0.0 {
            return Air;
        }
        // a door in the side that looks on the avenue, and a way through to it
        if l.home && k < 3 && (bx == WIDE / 2 || bx == WIDE / 2 - 1) && deep < 2.0 && (if b > 0 { cy < 0.0 } else { cy > 0.0 }) {
            return Air;
        }
        // what is gone: bites out of it, the more the higher
        if l.dmg > 0.02 && !(l.home && k < 4) {
            let bite = noise([u / 13.0, v / 13.0, z / 15.0]) * 0.7 + noise([u / 4.0, v / 4.0, z / 4.0]) * 0.3;
            if bite < l.dmg * (0.30 + 0.62 * t) {
                let heap = l.dmg * 9.0 * noise([u / 6.0, v / 6.0, 3.0]) - 1.0;
                return if z < heap { Rubble } else { Air };
            }
        }
        let storey = k.rem_euclid(4);
        if deep >= 1.0 {
            if storey == 3 {
                return Floor;
            }
            if l.home && k == 0 {
                // (a house over the avenue is the other one's mirror: its door is on the other side)
                let y0 = if b > 0 { by } else { WIDE - 1 - by };
                for n in 0..BEDS {
                    let (x, y) = bed(n);
                    match (bx - x, y0 - y) {
                        (0, 0 | 1) => return Bed,
                        (1, 0) => return Table,
                        _ => {}
                    }
                }
            }
            if l.home && k == 2 && matches!((bx, by), (10 | 27, 10 | 27)) {
                return Lamp;
            }
            return if bx % 9 == 4 && by % 9 == 4 { Iron } else { Air };
        }
        if k >= l.h - 1 || storey == 3 {
            return Band;
        }
        let s = if matches!(l.kind, 0 | 2 | 4) { ((cy.atan2_same(cx) * half).floor() as i32).rem_euclid(3) } else { (bx + by).rem_euclid(3) };
        if s == 0 || storey == 0 {
            return if !l.fixed && roll(i.div_euclid(3), j.div_euclid(3), k / 4 + 7) < 0.13 { Patch } else { Wall };
        }
        let room = hash(i.div_euclid(4) + a, j.div_euclid(4) + b, k / 4 + face * 97);
        if ((room % 1000) as f64) < l.lit * 260.0 { Lit } else { Glass }
    }

    fn avenue(&self, l: Lot, face: i32, (i, j, k): (i32, i32, i32), swept: bool, mended: bool) -> Stuff {
        let (a, b) = (i.div_euclid(LOT), j.div_euclid(LOT));
        let (x, y) = (i.rem_euclid(LOT), j.rem_euclid(LOT));
        let along = b.rem_euclid(BLOCK) == 0;
        if along && a.rem_euclid(BLOCK) == 0 {
            return Air;
        }
        // (s along it, t across)
        let (s, t) = if along { (i, y) } else { (j, x) };
        let c = s.div_euclid(24);
        // a raised railway down the middle of the avenues across
        if !along {
            let gone = roll(c, a, face + 60) < 0.45;
            if !gone && (20..28).contains(&t) {
                match k {
                    18 => return Band,
                    17 if t == 20 || t == 27 => return Band,
                    19 if t == 20 || t == 27 => return Iron,
                    0..=17 if s.rem_euclid(24) < 2 && (t == 22 || t == 25) => return Wall,
                    _ => {}
                }
            }
            if gone && !swept && (17..31).contains(&t) && (k as f64) < 5.0 * noise([i as f64 / 5.0, j as f64 / 5.0, 1.0]) - 1.6 {
                return Rubble;
            }
        }
        // trees, long dead
        let (p, q) = (s.rem_euclid(12) - 6, if t < 24 { t - 10 } else { t - 37 });
        let luck = roll(s.div_euclid(12), if t < 24 { 1 } else { 2 }, a * 31 + b);
        let high = 5 + (luck * 4.0) as i32;
        if luck > 0.25 && k <= high {
            if p == 0 && q == 0 && k < high {
                return Wood;
            }
            let up = k - high + 3;
            if up >= 0 && (p == up && q == 0 || q == -up && p == 0) {
                return Wood;
            }
        }
        if swept && s.rem_euclid(12) == 0 && (t == 13 || t == 34) && k < 5 {
            // (along the homes one in four burns)
            let on = along && i > 2 * LOT && i < 7 * LOT && s.rem_euclid(48) == 24;
            return if k < 4 { Iron } else if mended || on { Lamp } else { Dead };
        }
        if !swept && (k as f64) < l.dmg * 7.0 * noise([i as f64 / 6.0, j as f64 / 6.0, 9.0]) - 2.3 {
            return Rubble;
        }
        Air
    }
}

/// Bed n's place in a home, cells from the house's corner (its foot; its head is the next cell of j).
fn bed(n: usize) -> (i32, i32) {
    let m = WIDE / 2;
    [(m - 10, m - 4), (m - 10, m + 3), (m + 9, m - 4), (m + 9, m + 3), (m - 1, m + 11)][n]
}

/// The number of the arch a place along the avenue is under, and how far from its middle.
fn arch_at(u: f64) -> Option<(i32, f64)> {
    let k = (u / ARCH_EVERY).round();
    let x = u - k * ARCH_EVERY;
    (k != 0.0 && x.abs() <= 9.0).then_some((k as i32, x))
}

/// The hall where the people vote: a ring of ribs under an open crown, on steps, on a round square. None: not there.
fn hall(x: f64, y: f64, z: f64) -> Option<Stuff> {
    let d = x.hypot_same(y);
    if d > SQUARE {
        return None;
    }
    if z < 0.0 {
        return Some(if (d / 9.0) as i32 % 2 == 0 { Pave } else { Kerb });
    }
    let an = y.atan2_same(x);
    let steps = ((66.0 - d) / 2.0).floor();
    if d > 58.0 && z < steps {
        return Some(Band);
    }
    if d <= 58.0 && z < 4.0 {
        // (a lamp a few cells wide: a floor of them drowns the hall in light)
        return Some(if d < 1.6 && z > 3.0 { Lamp } else { Band });
    }
    // ribs that lean in and rise to the crown
    let round = an / std::f64::consts::TAU * 16.0;
    let rib = (round.rem_euclid(1.0) - 0.5).abs() * std::f64::consts::TAU / 16.0 * d;
    let line = 54.0 * (1.0 - (z / CROWN).powi_same(2)).max(0.0).sqrt() + 5.0;
    let nth = round.rem_euclid(16.0) as i32;
    if matches!(nth, 3 | 4 | 10) && z > 40.0 + 9.0 * nth as f64 {
        return Some(Air);
    }
    let off = d - line;
    Some(if rib < 1.8 && off.abs() < 2.6 && z < CROWN - 2.0 {
        if off < -1.6 && z as i32 % 6 < 4 { Seam } else { Wall }
    } else if (z - 30.0).abs() < 1.5 && off.abs() < 2.0 {
        Band
    } else if (z - 72.0).abs() < 1.0 && off.abs() < 2.0 {
        Copper
    } else {
        Air
    })
}

/// The works: a long hall with a gallery to watch from, the line down its middle.
fn works(i: i32, j: i32, k: i32, on: bool) -> Stuff {
    let (x, y, z) = (i as f64 + 0.5, j as f64 + 0.5, k as f64 + 0.5);
    let (long, wide) = WORKS_SIZE;
    if k < 0 {
        return if on && k == -1 && (i, j) == (long / 2, LINE) { Drive } else if (15..18).contains(&j) { Kerb } else { Pave };
    }
    let roof = 27.0 - ((y - 19.0) / 19.0).powi_same(2) * 9.0;
    if z > roof + 1.0 {
        return Air;
    }
    if z > roof - 1.0 {
        return if i % 12 < 2 {
            Iron
        } else if !on && noise([x / 9.0, y / 9.0, 2.0]) < 0.46 {
            Air
        } else if i % 12 == 6 || j % 6 == 0 {
            Band
        } else {
            Glass
        };
    }
    let end = i == 0 || i == long - 1;
    if j == 0 || j == wide - 1 || end {
        return if end && (12..24).contains(&j) && k < 9 { Air } else if (i + j) % 6 < 2 || k < 3 || k % 9 == 0 { Wall } else { Glass };
    }
    // the gallery along one side, and the stair up to it
    if j <= 5 {
        if k == 8 && i > 10 {
            return Floor;
        }
        if (2..=4).contains(&j) && (2..=10).contains(&i) && k <= i - 2 {
            return Band;
        }
        if j == 5 && i > 10 && (k == 9 && i % 2 == 0 || k < 8 && i % 12 == 0) {
            return Iron;
        }
    }
    // the line: once it is mended, a belt that runs
    if (15..18).contains(&j) && k == 0 && (LINE_ENDS.0..LINE_ENDS.1).contains(&i) {
        return if on && j == LINE { Belt } else { Iron };
    }
    // the furnaces behind it, each with a mouth that glows and a flue
    let dead = !on && (i / 16) % 3 != 1;
    let (a, b) = (i.rem_euclid(16) - 3, j - 25);
    if (0..10).contains(&a) && (0..9).contains(&b) {
        let h = 9 - b / 3;
        if k < h {
            if b == 0 && (3..7).contains(&a) && (1..4).contains(&k) {
                return if dead { Dead } else { Lamp };
            }
            if dead && noise([x / 3.0, y / 3.0, z / 3.0]) < 0.35 {
                return if k < 2 { Rubble } else { Air };
            }
            return if k == h - 1 || a == 0 || a == 9 { Iron } else if k % 4 == 3 { Copper } else { Wall };
        }
        if (4..6).contains(&a) && (4..6).contains(&b) {
            return if k % 5 == 0 { Copper } else { Iron };
        }
    }
    // the benches and presses before it
    let (a, b) = (i.rem_euclid(12) - 2, j - 9);
    if (0..6).contains(&a) && (0..4).contains(&b) && k < 5 {
        return if k == 4 {
            Copper
        } else if k == 0 || a == 0 || a == 5 {
            Band
        } else if on && k == 2 && b == 3 {
            Seam
        } else if k < 3 {
            Iron
        } else {
            Air
        };
    }
    // lamps hung from the ribs
    if i % 12 == 1 && j == 19 && k > 18 {
        return if k > 19 { Iron } else if on || i / 12 == 2 { Lamp } else { Dead };
    }
    Air
}

/// The old launch rail: arches a quarter of a kilometre high over the avenue, most of them broken. y: across from its middle.
fn arch(u: f64, y: f64, z: f64) -> Option<Stuff> {
    let (k, x) = arch_at(u)?;
    let d = y.hypot_same(z);
    if (d - ARCH).abs() > 9.0 {
        return None;
    }
    let an = z.atan2_same(y);
    let (lo, hi) = (0.55 + 0.9 * roll(k, 1, 70), 2.0 + 0.8 * roll(k, 2, 70));
    let rag = 0.07 * noise([u / 6.0, y / 6.0, z / 6.0]);
    if k.rem_euclid(3) != 1 && an > lo + rag && an < hi + rag || noise([u / 9.0, y / 9.0, z / 9.0]) < 0.2 {
        return None;
    }
    Some(if (d - ARCH).abs() < 2.0 && x.abs() > 8.0 {
        Copper
    } else if d < ARCH - 7.5 {
        Iron
    } else if (an * 60.0) as i32 % 5 == 0 {
        Copper
    } else {
        Wall
    })
}

/// A step of the mending: which cell becomes what.
pub type Mend = (IVec3, u16);
/// One with its place in the order.
type Step = ([i32; 4], Mend);

impl City {
    /// What a first delivery mends, in the order it is done: the lamps and windows from the hall outward, so the light runs down the
    /// streets, then the works, then `MENDED` house by house, its rubble first and then storey by storey. Each a cell of `FACE`, its layer
    /// from the ground's. And how many steps there are by the end of the light, of the works and of each house.
    pub fn mending(&self) -> (Vec<Mend>, Vec<usize>) {
        let far = ((LIVED + 2.0 * LOT as f64) as i32).min(self.n / 2);
        // (a quarter of the rows a thread, some 5 s of one core together; the sorting after puts them in the one order)
        let parts: Vec<[Vec<Step>; 2 + MENDED.len()]> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..4).map(|part| s.spawn(move || self.mending_of((-far..far).filter(|v| v.rem_euclid(4) == part), far))).collect();
            jobs.into_iter().map(|j| j.join().expect("the mending's rows")).collect()
        });
        let (mut out, mut ends) = (Vec::new(), Vec::new());
        for k in 0..2 + MENDED.len() {
            let mut all: Vec<&Step> = parts.iter().flat_map(|p| &p[k]).collect();
            all.sort_unstable_by_key(|m| m.0);
            out.extend(all.into_iter().map(|m| m.1));
            ends.push(out.len());
        }
        (out, ends)
    }

    /// The cells that give light as the city is made, where people live: along the homes, in their rooms, at the hall and in the works. Kept for
    /// the last size asked, as the server and the client of one game both want them.
    pub fn lamps(&self) -> &'static [Mend] {
        static MADE: std::sync::Mutex<Vec<(i32, &'static [Mend])>> = std::sync::Mutex::new(Vec::new());
        let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(m) = made.iter().find(|m| m.0 == self.n) {
            return m.1;
        }
        let (face, far) = (Self::FACE as i32, ((LIVED + LOT as f64) as i32).min(self.n / 2));
        let mut out = Vec::new();
        for (u, v) in (-far..far).flat_map(|v| (-far..far).map(move |u| (u, v))) {
            let l = self.lot(face, u.div_euclid(LOT), v.div_euclid(LOT), false);
            // (a dark plot has none; a street's stand on posts, the hall's in its floor and up its ribs)
            let near = ((u - HALL.0) as f64).hypot_same((v - HALL.1) as f64) <= SQUARE;
            let high = if near { 40 } else if Self::in_works(u, v) { 24 } else if l.lit > 0.0 { l.h } else if l.open { 5 } else { continue };
            for k in 0..=high {
                let m = self.in_lot(l, face, u, v, k, false);
                if matches!(m, Lit | Lamp | Seam) {
                    let (i, j) = self.column(u, v);
                    out.push((IVec3::new(i, j, k), m.block()));
                }
            }
        }
        // (a handful of sizes a run at most: never freed)
        made.push((self.n, Vec::leak(out)));
        made.last().expect("just made").1
    }

    /// The steps on these rows, those of the light, the works and each house apart, each with its place in the order.
    fn mending_of(&self, rows: impl Iterator<Item = i32>, far: i32) -> [Vec<Step>; 2 + MENDED.len()] {
        let mut out: [Vec<Step>; 2 + MENDED.len()] = Default::default();
        for (u, v) in rows.flat_map(|v| (-far..far).map(move |u| (u, v))) {
            let (a, b) = (u.div_euclid(LOT), v.div_euclid(LOT));
            let (was, now) = (self.lot(Self::FACE as i32, a, b, false), self.lot(Self::FACE as i32, a, b, true));
            let house = MENDED.iter().position(|&m| m == (a, b));
            // (from the street itself: what drives the line lies in it)
            for k in -1..=self.top(was, Self::FACE as i32, u, v) {
                let (x, y) = (self.in_lot(was, Self::FACE as i32, u, v, k, false), self.in_lot(now, Self::FACE as i32, u, v, k, true));
                if x == y {
                    continue;
                }
                let (i, j) = self.column(u, v);
                let m = (IVec3::new(i, j, k), y.block());
                let inside = |c: i32| (HALF..LOT - HALF).contains(&c.rem_euclid(LOT));
                if Self::in_works(u, v) {
                    out[1].push(([(y != Air) as i32, u, k, v], m));
                } else if let Some(n) = house.filter(|_| inside(u) && inside(v)) {
                    // (its rubble goes first, from the top)
                    if y == Air || x == Rubble {
                        out[2 + n].push(([0, -k, v, u], (m.0, AIR)));
                    }
                    if y != Air {
                        out[2 + n].push(([1, k, v, u], m));
                    }
                } else {
                    out[0].push(([(u as f64 - HALL.0 as f64).hypot_same(v as f64 - HALL.1 as f64) as i32, k, v, u], m));
                }
            }
        }
        out
    }
}

impl City {
    /// The works' belt from its start to its end: cells of `FACE`, layers from the ground's.
    pub fn line(&self) -> impl Iterator<Item = IVec3> + '_ {
        (LINE_ENDS.0..LINE_ENDS.1).map(|i| {
            let (x, y) = self.column(WORKS.0 + i, WORKS.1 + LINE);
            IVec3::new(x, y, 0)
        })
    }
}

impl Body {
    /// The layer the city's cells count from: the first air over its ground.
    pub fn street(&self) -> i32 {
        self.first_air(self.col_height(City::FACE, self.n / 2, self.n / 2))
    }
    /// A place in the city, columns from the hall's face's middle, at the feet of who stands on the street there.
    pub fn in_city(&self, u: f64, v: f64) -> DVec3 {
        let h = self.n as f64 / 2.0;
        self.centre + self.dir(City::FACE as usize, h + u, h + v) * self.layer_r(self.street() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let n = 1536;
        World::with_grid(n, crate::bodies::moon_columns(n), 1, Some(crate::bake::get_at(1, n, CITY)), None, 0.0, CITY)
    }

    /// Every reader of the ground agrees on the city: the mesher's cells, the physics' and the plants the water and light read.
    #[test]
    fn the_city_is_the_same_for_every_reader() {
        let w = world();
        let b = &w.bodies[0];
        let street = b.street();
        let h = b.n / 2;
        let mut seen = std::collections::BTreeSet::new();
        // (the hall, the works, a home, an avenue, and another face)
        for (face, u, v, z) in [(0u8, 24, 24, 0), (0, 40, 70, 1), (0, 150, 100, 0), (0, 160, 60, 0), (0, 390, 10, 0), (0, 384, 270, 0), (3, 10, 10, 0)] {
            let pos = IVec3::new((h + u).div_euclid(CS), (h + v).div_euclid(CS), street.div_euclid(CS) + z);
            let Gen::Cells(cells) = generate_raw(b, Key { body: 0, face, level: 0, pos }, &[]) else { panic!("cells at {u} {v}") };
            for (x, y, z) in (1..P - 1).flat_map(|x| (1..P - 1).flat_map(move |y| (1..P - 1).map(move |z| (x, y, z)))) {
                let p = pos * CS + IVec3::new(x as i32 - 1, y as i32 - 1, z as i32 - 1);
                let at = Block { body: 0, face, pos: p };
                let m = cells[pidx(x, y, z)];
                assert_eq!(m, w.generated_block(at), "{at:?}");
                assert_eq!(BLOCKS.solid(m), w.generated_solid_under(at, w.column_height(at)), "{at:?}");
                if p.z >= street {
                    let over = b.col_plants(face, p.x, p.y).iter().find(|o| o.0 == p.z).map_or(AIR, |o| o.1);
                    assert_eq!(m, over, "{at:?}");
                    seen.insert(m);
                }
            }
        }
        assert!(seen.len() > 12, "a city of many blocks: {}", seen.len());
    }

    /// The sun stands on the horizon at the end of the avenue and the wreck over the hall, today as next year.
    #[test]
    fn its_sky_stands_still() {
        let w = world();
        let at = |t: f64| {
            let p = w.pose(0, t);
            let to = |x: DVec3| p.rot.inverse() * (x - p.centre).normalize();
            (to(w.sky.sun(t)), to(w.pose(1, t).centre))
        };
        let (sun, moon) = at(0.0);
        assert_eq!((sun, moon), at(1.0e6));
        let up = w.bodies[0].dir(0, 768.0, 768.0);
        let along = (w.bodies[0].dir(0, 900.0, 768.0) - up).normalize();
        let high = |d: DVec3| 90.0 - d.dot(up).acos().to_degrees();
        assert!((3.0..7.0).contains(&high(sun)) && sun.dot(along) > 0.98, "sun {} high, {}", high(sun), sun.dot(along));
        assert!((25.0..55.0).contains(&high(moon)) && moon.dot(along) < -0.5, "wreck {} high, {}", high(moon), moon.dot(along));
    }

    /// The street's own lamps are among the world's lights, go dark where they are dug, and burn again when the hole is undone.
    #[test]
    fn the_lamps_it_is_made_with_give_light() {
        let mut w = world();
        let from = std::time::Instant::now();
        let all = City { n: w.bodies[0].n + 768 }.lamps().len();
        println!("{all} lamps in {:.2} s, {} lights", from.elapsed().as_secs_f64(), w.lights.len());
        assert!(w.lights.len() > 200);
        let street = w.bodies[0].street();
        let b = *w.lights.keys().find(|b| b.pos.z == street + 4).expect("a street lamp");
        w.set_block(b, AIR);
        assert!(!w.lights.contains_key(&b));
        w.put_edit(b, None);
        assert!(w.lights.contains_key(&b));
        let n = w.lights.len();
        w.refresh_defs();
        assert_eq!(w.lights.len(), n);
        assert_eq!(w.fresh().lights.len(), n);
    }

    /// The first delivery's light comes first and from the hall outward, and when all of it is laid the three houses are whole.
    #[test]
    fn a_delivery_lights_the_streets_and_then_mends_the_houses() {
        let c = City { n: 6144 };
        let from = std::time::Instant::now();
        let (all, ends) = c.mending();
        println!("worked out in {:.2} s", from.elapsed().as_secs_f64());
        let light = ends[0];
        assert_eq!((ends.len(), ends.last()), (2 + MENDED.len(), Some(&all.len())));
        println!("{} steps, {light} of them light", all.len());
        assert!(light > 300 && all.len() > light + 1000, "{light} of {}", all.len());
        let far = |m: &Mend| ((m.0.x - 3072 - HALL.0) as f64).hypot((m.0.y - 3072 - HALL.1) as f64) as i32;
        assert!(all[..light].is_sorted_by_key(far));
        let mut done: std::collections::BTreeMap<(i32, i32, i32), u16> = Default::default();
        for (p, m) in &all {
            done.insert((p.x, p.y, p.z), *m);
        }
        for (a, b) in MENDED {
            for (x, y, k) in (0..LOT).flat_map(|x| (0..LOT).flat_map(move |y| (0..30).map(move |k| (x, y, k)))) {
                let (i, j) = c.column(a * LOT + x, b * LOT + y);
                let now = done.get(&(i, j, k)).copied().unwrap_or(c.cell(0, i, j, k, false).block());
                assert_eq!(now, c.cell(0, i, j, k, true).block(), "plot {a} {b} at {x} {y} {k}");
            }
        }
    }

    /// Where to stand for pictures of it, as `run=stand` takes them: `N=6144 cargo test -p engine --lib city_views -- --ignored --nocapture`,
    /// with `VIEWS="u,v,u2,v2;..."` for places of one's own, from the first looking at the second.
    #[test]
    #[ignore]
    fn city_views() {
        let n: i32 = std::env::var("N").ok().and_then(|v| v.parse().ok()).unwrap_or(1536);
        let w = World::with_grid(n, crate::bodies::moon_columns(n), 1, Some(crate::bake::get_at(1, n, CITY)), None, 0.0, CITY);
        let b = &w.bodies[0];
        let all = std::env::var("VIEWS").unwrap_or("258,24,24,24;258,24,400,24;147,113,240,113;200,60,150,100;24,24,258,24".into());
        for v in all.split(';') {
            let p: Vec<f64> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            let up = (b.in_city(p[0], p[1]) - b.centre).normalize();
            let to = ((b.in_city(p[2], p[3]) - b.centre).normalize() - up).normalize();
            let r = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
            let ahead = (r - up * r.dot(up)).normalize();
            println!("at={:.7},{:.7},{:.7} yaw={:.1}", up.x, up.y, up.z, to.dot(up.cross(ahead)).atan2(to.dot(ahead)).to_degrees());
        }
    }
}
