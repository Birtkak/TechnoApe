//! What is carved in the monolith's four sides: at every cell of a side how deep it is cut and what shows there. It is cut into
//! the tower and never stands out of it, so its outline is the same whatever is carved. The signs are nobody's writing: they
//! were drawn for the game.

/// What a cell of a side shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skin {
    Hull,
    /// The dark ground of a panel, that its signs stand out on.
    Inlay,
    Lit,
}
use Skin::*;

/// A side is carved the same way every so many layers, over a plinth at least so high.
pub const STOREY: i32 = 80;
pub const PLINTH: i32 = 14;
/// The deepest cut, columns, and how much of each corner is stepped away.
pub const DEEP: i32 = 3;
const CORNER: i32 = 3;
/// Its plain head under the roof, layers.
pub const HEAD: i32 = 10;
/// The seam's half width, and where the panels beside it begin and the signs on them end, columns from the middle.
const SEAM: i32 = 2;
const RIB: i32 = 4;
const SIGN: i32 = 24;
/// The plain corner piers, columns wide.
const PIER: i32 = 5;
/// From this level on a cut is less than a cell: the sides are flat, and only what is lit shows.
const FLAT: u8 = 2;

/// The great signs, 6 squares by 8 of 8 cells each: what fell, what watches, the tower, the waking, the wait.
const GREAT: [[&str; 8]; 5] = [
    ["..##..", "..##..", "......", "..##..", "#....#", "#.##.#", "#....#", "######"],
    [".####.", "#....#", "#.##.#", "#.##.#", "#....#", ".####.", "......", "######"],
    ["######", "#....#", "#.##.#", "#.##.#", "#.##.#", "#.##.#", "..##..", "..##.."],
    ["#.##.#", "#....#", "..##..", ".####.", "..##..", "#....#", "#.##.#", "......"],
    ["######", "#....#", "#.##.#", "#.#..#", "#.####", "#.....", "######", "......"],
];
/// The lesser signs, 5 squares by 7: 4 cells a square on the panels, one on the plinth and the first storey.
const SMALL: [[&str; 7]; 14] = [
    ["..#..", "..#..", ".....", "#...#", "#.#.#", "#...#", "#####"],
    ["#####", "#...#", "#.#.#", "#...#", "#####", ".....", "#.#.#"],
    ["#.#.#", "#.#.#", ".###.", ".....", ".###.", "#.#.#", "#.#.#"],
    ["#####", "....#", "###.#", "#.#.#", "#.###", "#....", "#####"],
    ["..#..", ".###.", "#.#.#", "..#..", "..#..", ".....", "#####"],
    ["#.#.#", "#.#.#", "#.#.#", "..#..", "#####", ".....", "..#.."],
    [".###.", "#.#.#", "#.#.#", "..#..", "#.#.#", "#...#", ".###."],
    [".###.", "#...#", ".....", "#####", ".....", "#...#", ".###."],
    ["#...#", "#...#", "#####", ".....", "..#..", ".###.", "..#.."],
    ["##.##", "#...#", "..#..", ".###.", "..#..", "#...#", "##.##"],
    ["#####", ".....", "####.", "...#.", ".#.#.", ".#...", ".####"],
    ["..#..", ".#.#.", "#...#", "#.#.#", "#...#", ".#.#.", "..#.."],
    ["#####", ".....", ".###.", "#...#", "#.#.#", "#...#", ".###."],
    [".#.#.", ".#.#.", "#...#", ".....", "#...#", ".###.", "..#.."],
];

fn hash(a: i32, b: i32, c: i32) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x9e37_79b1) ^ (b as u32).wrapping_mul(0x85eb_ca77) ^ (c as u32).wrapping_mul(0xc2b2_ae3d);
    h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
    h ^ h >> 15
}

/// Whether square (x, y from its foot) of a sign is cut.
fn cut<const H: usize>(sign: &[&str; H], x: i32, y: i32) -> bool {
    x >= 0 && (0..H as i32).contains(&y) && sign[H - 1 - y as usize].as_bytes().get(x as usize) == Some(&b'#')
}

/// The same with its squares `scale` cells wide, at cell (x, y).
fn drawn<const H: usize>(sign: &[&str; H], scale: i32, x: i32, y: i32) -> bool {
    cut(sign, x.div_euclid(scale), y.div_euclid(scale))
}

/// A stroke of a sign: its bed a column deep, the light at the bottom of it, and a great one's edge a
/// step on the way down. Coarse cells take no step.
fn stroke<const H: usize>(sign: &[&str; H], scale: i32, x: i32, y: i32, level: u8) -> (i32, Skin) {
    let on = |dx: i32, dy: i32| drawn(sign, scale, x + dx, y + dy);
    if !on(0, 0) {
        (1, Inlay)
    } else if scale < 8 {
        (2, Lit)
    } else if level == 0 && !(on(-1, 0) && on(1, 0) && on(0, -1) && on(0, 1)) {
        (2, Inlay)
    } else {
        (3, Lit)
    }
}

/// One side of the tower. `side` is which, `foot` its lowest carved layer, `base` the first storey's (a multiple of 16) and `top`
/// the layer coordinate it ends at.
#[derive(Clone, Copy)]
pub struct Face {
    pub side: i32,
    pub foot: i32,
    pub base: i32,
    pub top: f64,
}

impl Face {
    /// How deep the side is cut at cell (u, z) of `level`, in columns, and what shows there. u counts from the side's middle, z from
    /// the grid's floor, both in cells; `w` is how many cells the side's half is wide there.
    pub fn at(&self, u: i32, z: i32, level: u8, w: i32) -> (i32, Skin) {
        let s = 1i32 << level;
        // the cell's middle, in columns from the side's and layers over the first storey's foot
        let (x, y) = (u * s + s / 2, z * s + s / 2 - self.base);
        let a = if x < 0 { -x - 1 } else { x };
        let w = w * s;
        if z * s + s <= self.foot {
            return (0, self.under(x, y, a, w, level, if level < FLAT { a < SEAM } else { u == 0 }));
        }
        // the lit rim, over a plain head
        let down = (self.top / s as f64 - 0.5).floor() as i32 - z;
        if down * s < HEAD {
            return (0, if down == 0 || down * s < 3 && level < FLAT { Lit } else { Hull });
        }
        let seam = if level < FLAT { a < SEAM } else { u == 0 };
        if y < 0 {
            return self.plinth(x, y + self.base - self.foot, a, w, level, seam);
        }
        let (n, v) = (y.div_euclid(STOREY), y.rem_euclid(STOREY));
        // each storey's ledge with its band, every third a thick one; from far off only those, a cell high
        let thick = n % 3 == 0;
        let ledge = if thick { 8 } else { 4 };
        if v < ledge || thick && v < s {
            let lit = match level {
                0 | 1 if thick => (2..6).contains(&v),
                0 | 1 => (1..3).contains(&v),
                _ => thick && v / s == 0,
            };
            return (lit as i32, if lit { Lit } else { Hull });
        }
        let whole = (self.base + (n + 1) * STOREY) as f64 + 10.0 < self.top;
        if whole && n % 3 == 1 && w - PIER >= SIGN {
            if let Some(c) = self.great(n, x, v, a, level) {
                return c;
            }
        } else if seam {
            return (1, Lit);
        }
        if a < RIB || a >= w - PIER {
            // the ribs beside the seam and the piers, notched where the plates meet
            return (if level == 0 && a >= RIB && v % 24 == 20 { 1 } else { 0 }, Hull);
        }
        if whole && a < SIGN && n % 3 != 1 {
            if let Some(c) = self.signs(n, x, v, level) {
                return c;
            }
        }
        self.plate(n, a, v, level)
    }

    /// Under the ground, down to the grid's floor: the sides are flat there, as a cut would be a hollow in the rock, but written over
    /// from pier to pier, so that a cave dug at it of some 20 m has a sign in sight.
    fn under(&self, x: i32, y: i32, a: i32, w: i32, level: u8, seam: bool) -> Skin {
        let (n, v) = (y.div_euclid(STOREY), y.rem_euclid(STOREY));
        // (from cells of 4 m on only the seam is left)
        if seam || level < FLAT && (1..3).contains(&v) {
            return Lit;
        }
        let wide = w - PIER - RIB;
        if level >= FLAT || v < 4 || a < RIB || a >= RIB + wide {
            return Hull;
        }
        let half = (x >= 0) as i32;
        // from the panel's left edge
        let q = if x < 0 { wide - 1 - (a - RIB) } else { a - RIB };
        let on = |scale: i32, line: i32, q: i32, t: i32| {
            // as many as fit, in the panel's middle: how many columns it is wide goes with where on the planet it stands
            let pitch = 6 * scale;
            let fit = (wide + scale) / pitch;
            let q = q - (wide + scale - fit * pitch) / 2;
            let h = hash(self.side * 2 + half + 80, n * 16 + line, q.div_euclid(pitch));
            (0..fit * pitch).contains(&q) && (scale > 1 || h % 11 != 0) && drawn(&SMALL[(h / 11 % 14) as usize], scale, q % pitch, t)
        };
        let lit = if n.rem_euclid(3) == 0 {
            // two lines of signs 20 cells wide
            on(4, (v - 4) / 38, q, (v - 4) % 38 - 5)
        } else {
            // four lines, each one of 10 cells or two of 5
            let (line, t) = ((v - 4) / 18, (v - 4) % 18);
            if line > 3 {
                return Hull;
            }
            if hash(self.side + 90, n, line) % 2 == 0 { on(2, line, q, t - 2) } else { level == 0 && on(1, line * 2 + 8 + t / 9, q, t % 9 - 1) }
        };
        if lit { Lit } else { Inlay }
    }

    /// The foot: plain, with a row of small signs at a player's eye.
    fn plinth(&self, x: i32, p: i32, a: i32, w: i32, level: u8, seam: bool) -> (i32, Skin) {
        if seam {
            return (0, Lit);
        }
        let row = (w - 3 - RIB) / 7 * 7;
        if level == 0 && (RIB..RIB + row).contains(&a) && (3..10).contains(&p) {
            // from the row's left end, or from the seam
            let q = if x < 0 { x + RIB + row } else { x - RIB };
            let h = hash(self.side, (x >= 0) as i32, q / 7 - 9);
            if h % 7 != 0 && drawn(&SMALL[(h / 7 % 14) as usize], 1, q % 7 - 1, p - 3) {
                return (1, Lit);
            }
        }
        (0, Hull)
    }

    /// A great sign over the whole storey, and the groove round it.
    fn great(&self, n: i32, x: i32, v: i32, a: i32, level: u8) -> Option<(i32, Skin)> {
        let sign = &GREAT[(self.side + n / 3).rem_euclid(5) as usize];
        if level > 3 {
            // (a cell is four squares: lit where half of them are)
            let on = [(-4, -4), (3, -4), (-4, 3), (3, 3)].iter().filter(|d| drawn(sign, 8, x + d.0 + SIGN, v + d.1 - 8)).count();
            return Some((0, if on >= 2 { Lit } else { Hull }));
        }
        if a < SIGN && (8..72).contains(&v) {
            return Some(stroke(sign, 8, x + SIGN, v - 8, level));
        }
        (level == 0 && a <= SIGN && (7..=72).contains(&v)).then_some((2, Inlay))
    }

    /// The panels' signs: lines of small ones on the first storey, bigger ones here and there higher up.
    fn signs(&self, n: i32, x: i32, v: i32, level: u8) -> Option<(i32, Skin)> {
        // from the panel's left edge
        let half = (x >= 0) as i32;
        let q = if x < 0 { x + SIGN } else { x - RIB };
        if n == 0 {
            if level > 0 || !(9..72).contains(&v) {
                return None;
            }
            let (row, line) = ((v - 9) / 9, (v - 9) % 9 - 1);
            let h = hash(self.side * 2 + half, row, q / 6 + 100);
            // (a panel holds three and two columns to spare; a line may end early)
            let on = q < 18 && h % 9 != 0 && drawn(&SMALL[(h / 9 % 14) as usize], 1, q % 6, line);
            return Some((1, if on { Lit } else { Inlay }));
        }
        let slot = [8, 44].into_iter().find(|&f| (f..f + 28).contains(&v))?;
        let h = hash(self.side * 2 + half, n, slot);
        if h % 5 < 2 {
            return None;
        }
        // (4 cells a square: nothing of it is left in cells of 8)
        if level > 2 {
            return None;
        }
        Some(stroke(&SMALL[(h / 5 % 14) as usize], 4, q, v - slot, level))
    }

    /// The plates between: each at its own depth, a gap round it, some with a slit of light or slats.
    fn plate(&self, n: i32, a: i32, v: i32, level: u8) -> (i32, Skin) {
        let (k, row) = ((a - RIB) / 10, v / 12);
        let (p, q) = ((a - RIB) % 10, v % 12);
        let h = hash(self.side + 40, n * 8 + row, k);
        let deep = 1 + (h & 1) as i32;
        if level > 0 {
            return (deep, Hull);
        }
        if p == 9 || q == 11 {
            return (3, Inlay);
        }
        match h / 2 % 8 {
            0 if p == 4 && (2..9).contains(&q) => (deep, Lit),
            1 if (1..8).contains(&p) && q % 2 == 1 => (deep + 1, Inlay),
            2 if (2..7).contains(&p) && (3..8).contains(&q) => (deep - 1, Hull),
            _ => (deep, Hull),
        }
    }
}

/// How much of the corner is stepped away at a cell so many cells in from both sides.
pub fn off_corner(kx: i32, ky: i32, level: u8) -> bool {
    (kx + ky + 1) << level <= CORNER
}

/// The sign on the roof, seen by who flies over it: whether it is lit at column (x, y) from the middle.
pub fn roof(x: i32, y: i32) -> bool {
    drawn(&GREAT[1], 6, x + 18, y + 24)
}

#[cfg(test)]
pub fn signs_differ() -> bool {
    let whole = |rows: &[&str], wide: usize| rows.iter().all(|r| r.len() == wide) && rows.iter().any(|r| r.contains('#'));
    GREAT.iter().all(|g| whole(g, 6)) && SMALL.iter().all(|g| whole(g, 5)) && (0..SMALL.len()).all(|k| !SMALL[..k].contains(&SMALL[k])) && (0..5).all(|k| !GREAT[..k].contains(&GREAT[k]))
}
