//! The monolith (`docs/design/lore.md`): one tower a kilometre tall a few kilometres from the start, generated from the seed and
//! stored nowhere. It is ground of its own: its columns' heights are its top (`Body::height_at`), so physics, water, weather and
//! the far chunks take it as they take a cliff, and its blocks are its own down to the grid's floor. Nothing digs or edits it
//! (`World::closed_floor`). Its sides are carved (`face`): cells of air under its columns' heights, as a cave's are.
mod face;

use super::*;
use crate::same::Same;
use face::{Face, Skin};

/// How tall it is over the ground at its middle and how wide, m: a sixteenth by 220 of the cinematic's.
pub const TALL: f64 = 1000.0;
pub const WIDE: f64 = 72.0;
/// The least height over its foot a ring of its columns is made for, m.
const LEAST_M: f64 = 24.0;
/// How many columns round it blocks may be built as high as its top.
const BESIDE: i32 = 10;
/// From this level on a cell is as wide as half of it: one block stands for its metal and its light.
const FAR: u8 = 5;
/// How far from the start it may stand, m along the ground, and how far it does if the land lets it.
const NEAR_M: f64 = 1900.0;
const FAR_M: f64 = 3100.0;
const BEST_M: f64 = 2500.0;
/// The smallest planet that has one, columns a face edge (a quarter of the 4 km planet's radius).
const LEAST_N: i32 = 6144;
/// Its middle lies this far into a cell of 64 columns, so the coarse levels' cells lie evenly round it.
const GRID: i32 = 64;

static HULL: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("monolith"));
static LIT: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("monolith seam"));
static INLAY: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("monolith inlay"));
static AFAR: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("monolith afar"));

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monolith {
    pub face: u8,
    /// Its middle, a corner of four columns.
    pub i: i32,
    pub j: i32,
    /// The ground's radius at its middle, and its top's.
    pub foot: f64,
    pub top: f64,
    /// The layers its body's grid had without it: blocks are built up to there, and higher only on it (`Body::built_to`).
    low: i32,
    /// Half its width in columns at a radius of 1 m: columns widen with the radius, so it takes fewer the higher.
    half: f64,
    /// Its foot's layer, the first storey's over it (a multiple of 16, so the coarse levels' cells fit its signs), and the layer
    /// coordinate of its top (`face::Face`).
    zfoot: i32,
    zbase: i32,
    ztop: f64,
}

impl Monolith {
    /// How far a cell of `level` round face point (i, j) lies from its middle in columns, the wider way; 0 for the one it is in.
    fn off(&self, i: f64, j: f64, level: u8) -> f64 {
        let s = (1i32 << level) as f64;
        let one = |v: f64, c: i32| {
            let a = (v / s).floor() * s;
            if level > 0 && a < c as f64 && (c as f64) < a + s { 0.0 } else { (a + s * 0.5 - c as f64).abs() }
        };
        one(i, self.i).max(one(j, self.j))
    }
    /// The radius its cells of `level` at face point (i, j) reach up to; None beside it.
    pub fn height(&self, face: usize, i: f64, j: f64, level: u8) -> Option<f64> {
        if face != self.face as usize {
            return None;
        }
        let off = self.off(i, j, level);
        let h = if off == 0.0 { self.top } else { self.top.min(self.half / off) };
        // (a ring of columns that ends just over the ground would be a trench on a slope: left out)
        (h > self.foot + LEAST_M).then_some(h)
    }
    /// How many cells of `level` in from its sides across i and across j a cell (i, j) of its is, at radius r.
    fn deep_in(&self, i: i32, j: i32, r: f64, level: u8) -> (i32, i32) {
        // how many a side's half is wide there
        let w = self.wide(r, level);
        let one = |v: i32| w - 1 - if v < 0 { -v - 1 } else { v };
        // (its middle is a corner of cells at every level under `FAR`)
        (one(i - (self.i >> level)), one(j - (self.j >> level)))
    }
    fn wide(&self, r: f64, level: u8) -> i32 {
        ((self.half / r).min(self.half / (self.foot + LEAST_M)) / (1i32 << level) as f64 + 0.5).floor() as i32
    }
    /// The block its cell (i, j, z) of `level` is, z's middle at radius r (a cell `height` holds): AIR where it is carved away.
    fn block(&self, i: i32, j: i32, z: i32, r: f64, level: u8) -> u16 {
        if level >= FAR {
            return *AFAR;
        }
        let s = 1i32 << level;
        let (x, y) = (i - (self.i >> level), j - (self.j >> level));
        let (w, (kx, ky)) = (self.wide(r, level), self.deep_in(i, j, r, level));
        let last = (self.ztop / s as f64 - 0.5).floor() as i32;
        if kx.min(ky) > face::DEEP {
            // its inside is all metal, and nobody sees it but on its top
            return if z == last && level < 3 && face::roof(x * s + s / 2, y * s + s / 2) { *LIT } else { *HULL };
        }
        // (its head keeps them: over a corner open to its foot the snow would lie on nothing)
        if z * s >= self.zbase && (last - z) * s >= face::HEAD && face::off_corner(kx, ky, level) {
            return AIR;
        }
        let mut skin = Skin::Hull;
        for (k, u, side) in [(kx, y, (x < 0) as i32), (ky, x, 2 + (y < 0) as i32)] {
            if k > face::DEEP {
                continue;
            }
            let (deep, shows) = Face { side, foot: self.zfoot, base: self.zbase, top: self.ztop }.at(u, z, level, w);
            match k.cmp(&(deep >> level)) {
                std::cmp::Ordering::Less => return AIR,
                std::cmp::Ordering::Equal if skin != Skin::Lit => skin = shows,
                _ => {}
            }
        }
        match skin {
            Skin::Hull => *HULL,
            Skin::Inlay => *INLAY,
            Skin::Lit => *LIT,
        }
    }
}

impl Body {
    /// The monolith's top over face point (i, j) in a cell of `level`, where it stands there.
    pub(super) fn monolith_height(&self, face: usize, i: f64, j: f64, level: u8) -> Option<f64> {
        self.monolith.as_ref()?.height(face, i, j, level)
    }
    /// The monolith's block at layer z of level-0 column (face, i, j), AIR where its side is carved away; None where it is not.
    pub fn monolith_at(&self, face: u8, p: IVec3) -> Option<u16> {
        let m = self.monolith.as_ref()?;
        let h = m.height(face as usize, p.x as f64 + 0.5, p.y as f64 + 0.5, 0)?;
        let r = self.layer_r(p.z as f64 + 0.5);
        (r <= h).then(|| m.block(p.x, p.y, p.z, r, 0))
    }
    /// The rock's own top in a column whose surface is at radius `h`: under the monolith the ground it stands on.
    pub fn rock_top(&self, face: u8, i: i32, j: i32, h: f64) -> f64 {
        match &self.monolith {
            Some(m) if m.height(face as usize, i as f64 + 0.5, j as f64 + 0.5, 0).is_some() => h.min(m.foot),
            _ => h,
        }
    }
    /// Whether column (face, i, j) is the monolith's.
    pub fn in_monolith(&self, face: u8, i: i32, j: i32) -> bool {
        self.monolith_height(face as usize, i as f64 + 0.5, j as f64 + 0.5, 0).is_some()
    }
    /// The layer blocks end under in column (face, i, j): the grid's top on the monolith and close by, and elsewhere where it would
    /// be without it. So nothing stands in the sky where fliers and ships are not stopped (`phys::step`), nor is it looked through.
    pub fn built_to(&self, face: u8, i: i32, j: i32) -> i32 {
        self.monolith.filter(|_| !self.by_monolith(face, i, j, BESIDE)).map_or(self.layers, |m| m.low)
    }
    /// Whether column (face, i, j) is the monolith's or within `by` columns of it.
    pub fn by_monolith(&self, face: u8, i: i32, j: i32, by: i32) -> bool {
        self.monolith.is_some_and(|m| m.face == face && (i - m.i).abs().max((j - m.j).abs()) as f64 <= m.half / m.foot + by as f64)
    }
    /// Whether chunk `k`'s padded cells may hold some of it.
    pub(super) fn monolith_in(&self, k: Key) -> bool {
        self.monolith_within(k, 0)
    }
    /// Whether it is in chunk `k` or within `by` columns of it.
    fn monolith_within(&self, k: Key, by: i32) -> bool {
        let (b, s) = (k.base(), 1 << k.level);
        // (a coarse cell half its own width over its side)
        let at = |v: i32, c: i32, w: i32| c + w + 2 * s + by > v && c - w - 2 * s - by < v + CS * s;
        self.monolith.is_some_and(|m| {
            let w = (m.half / m.foot).ceil() as i32;
            m.face == k.face && at(b.x, m.i, w) && at(b.y, m.j, w) && self.layer_r((b.z - s) as f64) < m.top
        })
    }
    /// Whether chunk `k`'s padded cells may hold some of it that is carved: air under the height of its columns.
    pub(super) fn carved_in(&self, k: Key) -> bool {
        self.monolith.is_some_and(|m| (k.pos.z + 1) * CS + 1 > m.zfoot >> k.level) && self.monolith_in(k)
    }
    /// How many times nearer than it is chunk `k` counts for its level of detail: the tower stands over the horizon where cells of 16 m
    /// make a heap of it, so it keeps cells of 4 m four times as far. (Nearer in it is as any ground.) The land beside it goes half
    /// as far, so no two chunks that touch are two levels apart: a skirt covers one.
    pub(super) fn monolith_near(&self, k: Key) -> f64 {
        if k.level < 3 || self.monolith.is_none_or(|m| (k.pos.z + 2) * CS < m.zfoot >> k.level) {
            1.0
        } else if self.carved_in(k) {
            4.0
        } else if k.level > 3 && self.monolith_within(k, CS << k.level) {
            2.0
        } else {
            1.0
        }
    }
    /// The monolith's blocks over a chunk's generated cells: each that is ground in a column of its. Whether some became air.
    pub(super) fn put_monolith(&self, k: Key, cells: &mut [u16; P * P * P]) -> bool {
        let Some(m) = self.monolith.filter(|_| self.monolith_in(k)) else { return false };
        let mut carved = false;
        let s = (1i32 << k.level) as f64;
        let c0 = k.pos * CS - 1;
        for (y, x) in (0..P).flat_map(|y| (0..P).map(move |x| (y, x))) {
            let (i, j) = (c0.x + x as i32, c0.y + y as i32);
            if m.height(k.face as usize, (i as f64 + 0.5) * s, (j as f64 + 0.5) * s, k.level).is_none() {
                continue;
            }
            for z in 0..P {
                let c = &mut cells[pidx(x, y, z)];
                if *c != 0 {
                    let z = c0.z + z as i32;
                    *c = m.block(i, j, z, self.layer_r((z as f64 + 0.5) * s), k.level);
                    carved |= *c == 0;
                }
            }
        }
        carved
    }
    /// The chunk's own ends along the monolith's sides (after `skirt`): the next chunk may be of another level, whose cells are cut
    /// less or more, and a wall has no air over it for a skirt. The padding near its sides becomes air, so they are drawn.
    pub fn monolith_ends(&self, k: Key, cells: &mut [u16; P * P * P]) {
        let Some(m) = self.monolith.filter(|_| k.level < FAR && self.carved_in(k)) else { return };
        let s = 1i32 << k.level;
        let c0 = k.pos * CS - 1;
        for (z, y, x) in (0..P).flat_map(|z| (0..P).flat_map(move |y| (0..P).map(move |x| (z, y, x)))) {
            let pad = [x, y, z].iter().any(|&v| v == 0 || v == P - 1);
            let (i, j) = (c0.x + x as i32, c0.y + y as i32);
            let mid = |v: i32| (v as f64 + 0.5) * s as f64;
            if !pad || cells[pidx(x, y, z)] == 0 || m.height(k.face as usize, mid(i), mid(j), k.level).is_none() {
                continue;
            }
            let (kx, ky) = m.deep_in(i, j, self.layer_r(mid(c0.z + z as i32)), k.level);
            if kx.min(ky) * s <= face::DEEP + s && (c0.z + z as i32) * s >= m.zfoot {
                cells[pidx(x, y, z)] = 0;
            }
        }
    }
    /// The body with its monolith, on a map with its spawn, caves and ores in: on the flattest dry ground some 2.5 km from the
    /// start. Its caves that would run into it are filled. None on a small planet, the flat world, or where all round is sea.
    pub(super) fn with_monolith(self) -> Self {
        if self.n < LEAST_N || self.flat() || self.baked.is_none() {
            return self;
        }
        match self.monolith_site() {
            Some(at) => self.monolith_on(at),
            None => self,
        }
    }
    /// The body with its monolith's middle on column corner `(face, i, j)`.
    fn monolith_on(mut self, (face, i, j): (u8, i32, i32)) -> Self {
        let foot = self.ground_r(face as usize, i as f64 + 0.5, j as f64 + 0.5);
        let half = WIDE * 0.5 * self.radius / self.col_m(face as usize, i as f64, j as f64);
        let zfoot = self.layer_of(foot).floor() as i32;
        let m = Monolith { face, i, j, foot, top: foot + TALL, low: self.layers, half, zfoot, zbase: (zfoot + face::PLINTH + 15) & !15, ztop: self.layer_of(foot + TALL) };
        let w = half / foot + 4.0;
        let mut caves = std::mem::take(&mut self.caves);
        caves.retain(|c| c.face != face || (c.at.x - i as f64).abs().max((c.at.y - j as f64).abs()) > w + c.r);
        self.set_caves(caves);
        self.monolith = Some(m);
        // the grid goes up to it, with room to build on its top
        self.layers = self.layers.max(self.layer_of(m.top + BUILD_HEADROOM).ceil() as i32);
        // (made while the ground there was bare)
        self.tiles = HeightCache::default();
        self.baked.as_ref().unwrap().spots.lock().unwrap().clear();
        self
    }
    /// Where it stands: its middle's column. Heights are weighed in whole metres, so every machine picks the same.
    fn monolith_site(&self) -> Option<(u8, i32, i32)> {
        let up = self.spawn;
        let a = up.any_orthonormal_vector();
        let b = up.cross(a);
        let sea = self.radius - SEA_DEPTH;
        let mut best: Option<(i64, (u8, i32, i32))> = None;
        for far in 0..=6 {
            let far = NEAR_M + (FAR_M - NEAR_M) * far as f64 / 6.0;
            for turn in 0..48 {
                let (s, c) = (turn as f64 / 48.0 * std::f64::consts::TAU).sin_cos_same();
                let (sa, ca) = (far / self.radius).sin_cos_same();
                let (f, x, y) = self.locate(up * ca + (a * c + b * s) * sa);
                let snap = |v: f64| (v / GRID as f64).floor() as i32 * GRID + GRID / 2;
                let (i, j) = (snap(x), snap(y));
                // clear of the face's edges: its columns are one face's
                if i.min(j) < 4 * GRID || i.max(j) > self.n - 4 * GRID {
                    continue;
                }
                let (mut lo, mut hi, mut dry) = (f64::MAX, f64::MIN, true);
                for (di, dj) in (-2..=2).flat_map(|p| (-2..=2).map(move |q| (p * 24, q * 24))) {
                    let h = self.ground_r(f, (i + di) as f64 + 0.5, (j + dj) as f64 + 0.5);
                    dry &= h > sea + 3.0 && self.rest_water_at(f as u8, i + di, j + dj).is_none_or(|w| self.layer_r(w.0) < h);
                    if !dry {
                        break;
                    }
                    (lo, hi) = (lo.min(h), hi.max(h));
                }
                let fire = self.craters().iter().any(|k| k.face as usize == f && (k.at.0 - i as f64).hypot_same(k.at.1 - j as f64) < k.v.radius as f64 + 100.0);
                if !dry || fire {
                    continue;
                }
                // a metre of relief is worth 40 m of walk
                let cost = ((hi - lo) as i64) * 4 + ((far - BEST_M).abs() / 10.0) as i64;
                if best.is_none_or(|b| cost < b.0) {
                    best = Some((cost, (f as u8, i, j)));
                }
            }
        }
        best.map(|b| b.1)
    }
}

impl World {
    /// Whether something at `p` may meet the home's monolith, or what is built on it, within `reach` m: over the peaks nothing else is
    /// in a flier's way.
    pub fn near_monolith(&self, p: DVec3, reach: f64) -> bool {
        self.over_monolith(p, reach).is_some_and(|h| h < BUILD_HEADROOM + reach)
    }
    /// How far `p` is over the monolith's top, m (less than 0 beside it), where it is over it or within `reach` m of that.
    pub fn over_monolith(&self, p: DVec3, reach: f64) -> Option<f64> {
        self.bodies.iter().find_map(|b| {
            let m = b.monolith?;
            let q = p - b.centre;
            let up = b.dir(m.face as usize, m.i as f64, m.j as f64);
            (q.dot(up) > 0.0 && q.reject_from(up).length() < WIDE + reach).then(|| q.length() - m.top)
        })
    }
    /// The middle of the home's monolith at its foot and at its top.
    pub fn monolith_line(&self) -> Option<(DVec3, DVec3)> {
        let b = &self.bodies[0];
        let m = b.monolith?;
        let up = b.dir(m.face as usize, m.i as f64, m.j as f64);
        Some((b.centre + up * m.foot, b.centre + up * m.top))
    }
    /// The home's monolith's two pairs of sides, those across i and those across j: which way one looks, and how far it is from
    /// the middle, m.
    pub fn monolith_sides(&self) -> Option<[(DVec3, f64); 2]> {
        let b = &self.bodies[0];
        let m = b.monolith?;
        let at = |i: f64, j: f64| b.dir(m.face as usize, m.i as f64 + i, m.j as f64 + j);
        let (up, w) = (at(0.0, 0.0), m.half / m.foot);
        let across = |edge: DVec3, along: DVec3| {
            let n = along.cross(up).normalize();
            let far = edge.dot(n) * m.foot;
            (n * far.signum(), far.abs())
        };
        // (the faces' columns do not meet at right angles everywhere)
        Some([across(at(w, 0.0), at(0.0, 1.0) - at(0.0, -1.0)), across(at(0.0, w), at(1.0, 0.0) - at(-1.0, 0.0))])
    }
    /// How far `p` is from the home's monolith, m, to its nearest side or its top; infinite where there is none.
    pub fn monolith_off(&self, p: DVec3) -> f64 {
        let b = &self.bodies[0];
        b.monolith.map_or(f64::INFINITY, |m| {
            let q = p - b.centre;
            let up = b.dir(m.face as usize, m.i as f64, m.j as f64);
            let high = q.dot(up);
            (q - up * high.clamp(m.foot, m.top)).length().max(WIDE * 0.5) - WIDE * 0.5
        })
    }
    /// The monolith's own light on what is near it: a lamp before each side's seam every few metres within `reach` of the
    /// body's camera, as `fluid_lamps`.
    pub(super) fn monolith_lamps(&self, cams: &[DVec3], reach: f64, out: &mut Vec<(u16, DVec3, [f32; 3])>) {
        const EVERY: f64 = 5.0;
        for (bi, b) in self.bodies.iter().enumerate() {
            let (Some(m), Some(&cam)) = (b.monolith, cams.get(bi)) else { continue };
            if !self.near_monolith(cam, reach) {
                continue;
            }
            let light = BLOCKS.get(*LIT).map_or([0.0; 3], |d| d.light);
            let high = (cam - b.centre).length() - m.foot;
            let (lo, hi) = (((high - reach) / EVERY).floor() as i32, ((high + reach).min(TALL) / EVERY).ceil() as i32);
            for up in (lo..hi).map(|k| m.foot + (k as f64 + 0.5) * EVERY) {
                let w = m.half / up.max(m.foot + LEAST_M) + 1.0;
                for (di, dj) in [(w, 0.0), (-w, 0.0), (0.0, w), (0.0, -w)] {
                    let at = b.centre + b.dir(m.face as usize, m.i as f64 + di, m.j as f64 + dj) * up;
                    // (under the ground only where somebody dug to it)
                    if up > m.foot || (at - cam).length() < reach && !BLOCKS.solid(self.block(self.block_at(at))) {
                        out.push((bi as u16, at, light));
                    }
                }
            }
        }
    }
}

/// The block its metal is.
pub(super) fn hull() -> u16 {
    *HULL
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small worlds have none of their own: one put on a baked small planet, as `with_monolith` puts it on a big one.
    /// Made once: the bake is most of these tests' time.
    fn tower() -> World {
        static W: std::sync::LazyLock<World> = std::sync::LazyLock::new(raise);
        W.fresh()
    }
    fn raise() -> World {
        // (the world's own body: its grid is warped, as a played world's is)
        let mut w = World::with_grid(1536, 32, 1, Some(crate::bake::get(1, 1536)), None, 0.0, MONOLITH);
        let b = std::mem::replace(w.body_mut(0), Body::new(DVec3::ZERO, 256, 1));
        assert!(b.warp > 0.0 && b.monolith.is_none());
        let (f, x, y) = b.locate(b.spawn);
        let snap = |v: f64| ((v / 64.0).floor() as i32 * 64 + 32).clamp(256, 1536 - 256);
        let b = b.monolith_on((f as u8, snap(x), snap(y)));
        *w.body_mut(0) = b;
        w
    }

    /// It stands a kilometre over its ground, as wide at its top as at its foot, and every reader of the ground agrees on it.
    #[test]
    fn a_kilometre_of_its_own_blocks_as_wide_at_the_top_as_at_the_foot() {
        let w = tower();
        let b = &w.bodies[0];
        let m = b.monolith.unwrap();
        assert!((m.top - m.foot - TALL).abs() < 1e-6 && b.layer_r(b.layers as f64) > m.top);
        for up in [5.0, 300.0, 700.0, 990.0] {
            let z = b.layer_of(m.foot + up).floor() as i32;
            let on: Vec<i32> = (m.i - 60..m.i + 60).filter(|&i| b.monolith_at(m.face, IVec3::new(i, m.j, z)).is_some()).collect();
            let wide = (b.dir(m.face as usize, on[0] as f64, m.j as f64) - b.dir(m.face as usize, (on[on.len() - 1] + 1) as f64, m.j as f64)).length() * b.layer_r(z as f64);
            assert!((wide - WIDE).abs() < 3.5, "{wide} m wide at {up} m");
            assert_eq!(w.block(Block { body: 0, face: m.face, pos: IVec3::new(on[0] - 1, m.j, z) }), AIR);
        }
        // its roof is whole: every column's height has its block, the stepped corners' too
        let z = m.ztop.round() as i32 - 1;
        let roof = (-60..60).flat_map(|i| (-60..60).map(move |j| IVec3::new(m.i + i, m.j + j, z))).filter_map(|p| b.monolith_at(m.face, p));
        assert!(roof.map(|b| (b != AIR) as i32).inspect(|&ok| assert_eq!(ok, 1)).sum::<i32>() > 100);
    }

    /// The mesher's chunks hold the blocks the physics asks, near its foot, up its side and at its top; and each coarser level shows it.
    #[test]
    fn its_chunks_are_its_blocks_and_every_level_shows_it() {
        let w = tower();
        let b = &w.bodies[0];
        let m = b.monolith.unwrap();
        for up in [-20.0, 0.0, 40.0, 120.0, 200.0, 500.0, 998.0] {
            let z = b.layer_of(m.foot + up) as i32;
            for (di, dj) in [(-40, 0), (30, 30), (0, 0)] {
                let k = Block { body: 0, face: m.face, pos: IVec3::new(m.i + di, m.j + dj, z) }.chunk();
                let g = generate_raw(b, k, &[]);
                for (x, y, z) in (1..=CS as usize).step_by(3).flat_map(|z| (1..=CS as usize).flat_map(move |y| (1..=CS as usize).map(move |x| (x, y, z)))) {
                    let pos = k.pos * CS + IVec3::new(x as i32, y as i32, z as i32) - 1;
                    let mine = w.block(Block { body: 0, face: m.face, pos });
                    match &g {
                        Gen::Cells(c) => assert_eq!(c[pidx(x, y, z)], mine, "{pos} at {up}"),
                        Gen::Empty => assert_eq!(mine, AIR, "{pos} at {up}"),
                        Gen::Solid => assert!(BLOCKS.solid(mine), "{pos} at {up}"),
                    }
                }
            }
        }
        for level in 1..=b.root_level {
            let z = b.layer_of(m.foot + 600.0) as i32;
            let k = Key { body: 0, face: m.face, level, pos: IVec3::new(m.i, m.j, z).div_euclid(IVec3::splat(CS << level)) };
            let Gen::Cells(c) = generate_raw(b, k, &[]) else { panic!("level {level} shows nothing") };
            assert!(c.iter().any(|m| [*HULL, *LIT, *AFAR].contains(m)), "level {level}");
            assert!(b.ceiling().layer(k.face, level, k.pos.x, k.pos.y) > z, "the walk goes up to it at level {level}");
        }
        // a chunk of its side draws its own ends: the next level's cells are cut otherwise
        let edge = m.i - (m.half / m.foot) as i32 + 1;
        for level in 0..3 {
            let z = m.zbase + 2 * face::STOREY + 40;
            let k = Key { body: 0, face: m.face, level, pos: IVec3::new(edge, m.j + 8, z).div_euclid(IVec3::splat(CS << level)) };
            let Gen::Cells(mut c) = generate_raw(b, k, &[]) else { panic!("level {level} shows nothing") };
            let was = c.clone();
            b.monolith_ends(k, &mut c);
            let mut opened = 0;
            for (i, (now, was)) in c.iter().zip(was.iter()).enumerate() {
                let pad = [i % P, i / P % P, i / P / P].iter().any(|&v| v == 0 || v == P - 1);
                assert!(now == was || pad && *now == 0, "level {level}");
                opened += (now != was) as i32;
            }
            assert!(opened > 10, "level {level}: {opened}");
        }
    }

    /// Its sides are carved, never deeper than a player's few steps, and a cut cell is air to the physics and yet closed to every edit.
    #[test]
    fn its_sides_are_cut_and_the_cuts_are_closed() {
        let mut w = tower();
        let m = w.bodies[0].monolith.unwrap();
        let (mut cut, mut lit, mut inlay) = ([0; face::DEEP as usize + 1], 0, 0);
        for z in m.zfoot..m.zbase + 3 * face::STOREY {
            let on: Vec<i32> = (m.i - 60..m.i).filter(|&i| w.bodies[0].monolith_at(m.face, IVec3::new(i, m.j, z)).is_some()).collect();
            for j in m.j - 20..m.j + 20 {
                let at = |k: i32| Block { body: 0, face: m.face, pos: IVec3::new(on[0] + k, j, z) };
                let deep = (0..=face::DEEP + 1).find(|&k| w.block(at(k)) != AIR).expect("a wall behind the cut");
                cut[deep as usize] += 1;
                lit += (w.block(at(deep)) == *LIT) as i32;
                inlay += (w.block(at(deep)) == *INLAY) as i32;
                for k in 0..=face::DEEP {
                    let b = at(k);
                    assert_eq!(w.generated_solid_under(b, w.column_height(b)), k >= deep, "{b:?}");
                    assert!(w.closed_floor(b));
                }
            }
        }
        assert!(cut.iter().all(|&n| n > 500), "cut {cut:?}");
        assert!(lit > 1500 && inlay > 1500, "{lit} lit, {inlay} dark");
        let z = m.zbase + 40;
        let edge = (m.i - 60..m.i).find(|&i| w.bodies[0].monolith_at(m.face, IVec3::new(i, m.j, z)).is_some()).unwrap();
        let b = Block { body: 0, face: m.face, pos: IVec3::new(edge, m.j, z) };
        assert_eq!(w.block(b), AIR);
        w.set_block(b, BLOCKS.id("stone"));
        assert_ne!(w.block(b), BLOCKS.id("stone"));
    }

    /// Under the ground it is whole and written over: no cell is cut, and any 20 m by 20 m of a panel shows a sign's light.
    /// Its lamps are there only where it is dug free.
    #[test]
    fn it_is_written_over_under_the_ground() {
        let mut w = tower();
        let m = w.bodies[0].monolith.unwrap();
        // (its side is another column's at another depth: the columns narrow downwards)
        let body = w.bodies[0].clone();
        let at = |j: i32, z: i32| {
            let edge = (m.i - 60..m.i).find(|&i| body.monolith_at(m.face, IVec3::new(i, m.j, z)).is_some()).unwrap();
            Block { body: 0, face: m.face, pos: IVec3::new(edge, m.j + j, z) }
        };
        for z0 in (m.zfoot - 400..m.zfoot - 40).step_by(20) {
            let (mut lit, mut all) = (0, 0);
            for (j, z) in (6..26).chain(-26..-6).flat_map(|j| (z0..z0 + 20).map(move |z| (j, z))) {
                let b = w.block(at(j, z));
                assert!([*HULL, *INLAY, *LIT].contains(&b), "{j}, {z}: {b}");
                lit += (b == *LIT) as i32;
                all += 1;
            }
            assert!(lit > 12 && lit < all * 3 / 4, "{lit} lit of {all} at {}", z0 - m.zfoot);
        }
        let mine = at(0, m.zfoot - 100);
        let cam = w.block_centre(Block { pos: mine.pos - IVec3::X * 3, ..mine });
        let lamps = |w: &World| {
            let mut v = Vec::new();
            w.monolith_lamps(&[cam, cam], 20.0, &mut v);
            v.len()
        };
        assert_eq!(lamps(&w), 0);
        for (i, j, z) in (-6..0).flat_map(|i| (-3..3).flat_map(move |j| (-4..4).map(move |z| (i, j, z)))) {
            w.set_block(Block { pos: mine.pos + IVec3::new(i, j, z), ..mine }, AIR);
        }
        assert!((1..4).contains(&lamps(&w)));
    }

    /// Its chunks keep cells of 4 m four times as far as the land's do, so it is no heap of 16 m cells from the start.
    #[test]
    fn it_keeps_its_detail_farther() {
        let w = tower();
        let b = &w.bodies[0];
        let m = b.monolith.unwrap();
        let near = |level: u8, di: i32, z: i32| b.bounds(Key { body: 0, face: m.face, level, pos: IVec3::new(m.i + di, m.j, z).div_euclid(IVec3::splat(CS << level)) }).near;
        let z = m.zfoot + 500;
        assert_eq!([near(0, 0, z), near(2, 0, z), near(3, 0, z), near(4, 0, z)], [1.0, 1.0, 4.0, 4.0]);
        assert_eq!([near(3, 600, z), near(3, 0, m.zfoot - 600)], [1.0, 1.0]);
        // the land beside it a step between, and past that as ever
        let out = |level: u8| {
            let mut v: Vec<f64> = (0..6).map(|c| near(level, c * (CS << level), z)).collect();
            v.dedup();
            v
        };
        assert_eq!([out(3), out(4)], [vec![4.0, 1.0], vec![4.0, 2.0, 1.0]]);
        // its sides lie where its blocks end
        for (n, far) in w.monolith_sides().unwrap() {
            let up = b.dir(m.face as usize, m.i as f64, m.j as f64);
            assert!(n.dot(up).abs() < 1e-9 && (far - WIDE * 0.5).abs() < 3.0, "{far}");
        }
    }

    /// A great sign reads the same from a kilometre off as from its foot, each side has its own, and no sign is blank or drawn twice.
    #[test]
    fn its_signs_read_from_afar() {
        let f = |side: i32| Face { side, foot: 100, base: 128, top: 1100.0 };
        let big = |side: i32, level: u8| -> Vec<bool> {
            let s = 1 << level;
            (128 + 88..128 + 152).step_by(8).flat_map(|z| (-24..24).step_by(8).map(move |u| (u, z))).map(|(u, z)| f(side).at((u + 4) / s - ((u + 4) % s < 0) as i32, (z + 4) / s, level, 36 / s).1 == Skin::Lit).collect()
        };
        for side in 0..4 {
            let near = big(side, 0);
            assert!((12..40).contains(&near.iter().filter(|x| **x).count()), "side {side}");
            for level in 1..4 {
                assert_eq!(big(side, level), near, "side {side} at level {level}");
            }
            assert!((0..side).all(|o| big(o, 0) != near));
            // and at the start, 2.5 km off, something of it still shows
            let far = (128 / 16 + 5..128 / 16 + 10).flat_map(|z| (-2..2).map(move |u| (u, z))).filter(|&(u, z)| f(side).at(u, z, 4, 2).1 == Skin::Lit).count();
            assert!((3..18).contains(&far), "{far}");
        }
        assert!(face::signs_differ());
    }

    fn b_layer(w: &World, r: f64) -> i32 {
        w.bodies[0].layer_of(r) as i32
    }

    /// No strike throws its blocks or pours its melt on its top.
    #[test]
    fn a_strike_over_it_leaves_it_alone() {
        let w = tower();
        let b = &w.bodies[0];
        let m = b.monolith.unwrap();
        let up = b.dir(m.face as usize, m.i as f64, m.j as f64 + 45.0);
        let scar = Scar { dir: up, radius: 150.0, depth: 30.0, rim: 5.0 };
        let pool = crate::impact::scar_pool(&w, 0, &scar, 100_000.0);
        assert!(pool.len() > 1000 && pool.iter().all(|(c, _)| !b.in_monolith(c.face, c.pos.x, c.pos.y)));
        let s = crate::impact::Strike { size: 20.0, speed: 2000.0, angle: 45.0 };
        let hit = w.air_over_ground(0, up);
        let thrown: Vec<u16> = (0..20).flat_map(|k| crate::impact::scar_ejecta(&w, hit, &s, up.any_orthonormal_vector(), 100.0, k)).map(|t| t.block).collect();
        assert!(!thrown.is_empty() && !thrown.iter().any(|t| [*HULL, *LIT].contains(t)));
    }

    /// Nothing takes it: an edit, a dig, a strike's hole; and what is built beside it stays.
    #[test]
    fn nothing_breaks_it() {
        let mut w = tower();
        let m = w.bodies[0].monolith.unwrap();
        let at = Block { body: 0, face: m.face, pos: IVec3::new(m.i, m.j, w.bodies[0].layer_of(m.foot + 50.0) as i32) };
        let was = w.block(at);
        w.set_block(at, AIR);
        assert_eq!((w.block(at), w.closed_floor(at)), (was, true));
        assert!(crate::edit::changes(&w, &crate::edit::Shape::one(at), AIR, |_| false).is_empty());
        // blocks are built up to its top beside it, and no higher than ever elsewhere
        let high = b_layer(&w, m.foot + 900.0);
        let wall = (m.half / m.foot).ceil() as i32;
        for (di, up) in [(-wall - 5, true), (-wall - 30, false)] {
            let c = Block { pos: IVec3::new(m.i + di, m.j, high), ..at };
            w.set_block(c, BLOCKS.id("stone"));
            assert_eq!(w.block(c) != AIR, up, "{di} columns off");
        }
        let side = Block { pos: at.pos + IVec3::X * 60, ..at };
        w.set_block(side, BLOCKS.id("stone"));
        assert_eq!(w.block(side), BLOCKS.id("stone"));
    }

    /// A walker is stopped by its side, and the rock under a player beside it is no hotter for the kilometre over it.
    #[test]
    fn it_is_a_wall_and_does_not_heat_the_ground() {
        let w = tower();
        let b = &w.bodies[0];
        let m = b.monolith.unwrap();
        let d = b.dir(m.face as usize, m.i as f64, m.j as f64);
        assert!(crate::phys::blocked(&w, d * (m.foot + 900.0)) && !crate::phys::blocked(&w, d * (m.top + 1.0)));
        assert!(w.near_monolith(d * (m.top + 5.0), 10.0) && !w.near_monolith(d * (m.top + 50.0), 10.0));
        assert!((w.monolith_off(d * (m.top + 5.0)) - 0.0).abs() < 1e-6 && (w.monolith_off(d * (m.top + 136.0)) - 100.0).abs() < 1e-6);
        let z = b.layer_of(m.foot - 1.0);
        let (in_it, by_it) = (b.heat(m.face, m.i, m.j, z).unwrap(), b.heat(m.face, m.i + 60, m.j, z).unwrap());
        assert!((in_it - by_it).abs() < 5.0, "{in_it} C under it, {by_it} beside it");
        assert!(b.candidate(m.face as usize, m.i.div_euclid(SPACING), m.j.div_euclid(SPACING)).is_none());
    }

    /// The planet players start on (slow: a whole bake), or one of `MONOLITH_N` columns, of each of `MONOLITH_SEEDS`: where it stands.
    #[test]
    #[ignore = "bakes the 8 km planet"]
    fn a_new_world_has_one_a_walk_from_the_start() {
        for seed in std::env::var("MONOLITH_SEEDS").unwrap_or("1".into()).split(',').map(|s| s.parse::<i32>().unwrap()) {
            let n = std::env::var("MONOLITH_N").map_or(crate::bodies::NEW_TERRA, |s| s.parse().unwrap());
            let map = crate::bake::get_at(seed, n, MONOLITH);
            let w = World::with_grid_lazy(n, 64, seed, Some(map), None, 0.0, MONOLITH, true);
            let b = &w.bodies[0];
            let m = b.monolith.expect("a site");
            let up = b.dir(m.face as usize, m.i as f64, m.j as f64);
            let far = up.angle_between(b.spawn) * b.radius;
            println!("seed {seed}: {far:.0} m from the start, foot {:.0} m over the sea, dir {up:?}, start {:?}", m.foot - b.radius + SEA_DEPTH, b.spawn);
            assert!((1500.0..3500.0).contains(&far));
        }
    }
}
