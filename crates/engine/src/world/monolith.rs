//! The monolith (`docs/design/lore.md`): one tower a kilometre tall a few kilometres from the start, generated from the seed and
//! stored nowhere. It is ground of its own: its columns' heights are its top (`Body::height_at`), so physics, water, weather and
//! the far chunks take it as they take a cliff, and its blocks are its own down to the grid's floor. Nothing digs or edits it
//! (`World::closed_floor`).
use crate::same::Same;
use super::*;

/// How tall it is over the ground at its middle and how wide, m: a sixteenth by 220 of the cinematic's.
pub const TALL: f64 = 1000.0;
pub const WIDE: f64 = 72.0;
/// The lit seam down the middle of each side, half its width in columns; the lit bands round it, one every so many metres, how
/// thick, and every third.
const SEAM: f64 = 2.0;
const BAND_M: f64 = 1000.0 / 12.0;
const BAND: f64 = 2.0;
const THICK: f64 = 6.0;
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
    /// The block its cell (i, j, z) of `level` is, z's middle at radius r (a cell `height` holds).
    fn block(&self, i: i32, j: i32, r: f64, level: u8) -> u16 {
        if level >= FAR {
            return *AFAR;
        }
        let s = (1i32 << level) as f64;
        let mid = |v: i32, c: i32| (v as f64 + 0.5) * s - c as f64;
        let (x, y) = (mid(i, self.i), mid(j, self.j));
        // (one cell of the coarse levels, not the two that touch the middle)
        let seam = |v: f64| if level < 2 { v.abs() < SEAM } else { (0.0..s).contains(&v) };
        let up = r - self.foot;
        let k = (up / BAND_M).round();
        let third = k % 3.0 == 0.0;
        let thick = if third { THICK } else { BAND };
        // (a thin band is less than a cell from level 2 on: only the thick ones are drawn there)
        let band = k >= 1.0 && (level < 2 || third) && (up - k * BAND_M).abs() < (thick * 0.5).max(s * 0.5) || self.top - r < BAND.max(s);
        // its inside is all metal, and nobody sees it
        let shell = x.abs().max(y.abs()) + 2.0 * s >= self.half / r;
        if shell && up > -s && (seam(x) || seam(y) || band) { *LIT } else { *HULL }
    }
}

impl Body {
    /// The monolith's top over face point (i, j) in a cell of `level`, where it stands there.
    pub(super) fn monolith_height(&self, face: usize, i: f64, j: f64, level: u8) -> Option<f64> {
        self.monolith.as_ref()?.height(face, i, j, level)
    }
    /// The monolith's block at layer z of level-0 column (face, i, j); None where it is not.
    pub fn monolith_at(&self, face: u8, p: IVec3) -> Option<u16> {
        let m = self.monolith.as_ref()?;
        let h = m.height(face as usize, p.x as f64 + 0.5, p.y as f64 + 0.5, 0)?;
        let r = self.layer_r(p.z as f64 + 0.5);
        (r <= h).then(|| m.block(p.x, p.y, r, 0))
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
        let (b, s) = (k.base(), 1 << k.level);
        // (a coarse cell half its own width over its side)
        let at = |v: i32, c: i32, w: i32| c + w + 2 * s > v && c - w - 2 * s < v + CS * s;
        self.monolith.is_some_and(|m| {
            let w = (m.half / m.foot).ceil() as i32;
            m.face == k.face && at(b.x, m.i, w) && at(b.y, m.j, w) && self.layer_r((b.z - s) as f64) < m.top
        })
    }
    /// The monolith's blocks over a chunk's generated cells: each that is ground in a column of its.
    pub(super) fn put_monolith(&self, k: Key, cells: &mut [u16; P * P * P]) {
        let Some(m) = self.monolith.filter(|_| self.monolith_in(k)) else { return };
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
                    *c = m.block(i, j, self.layer_r((c0.z as f64 + z as f64 + 0.5) * s), k.level);
                }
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
        let m = Monolith { face, i, j, foot, top: foot + TALL, low: self.layers, half };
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
                    dry &= h > sea + 3.0 && self.water_at(f as u8, i + di, j + dj).is_none_or(|w| self.layer_r(w.0) < h);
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
            let (lo, hi) = (((high - reach) / EVERY).floor().max(0.0) as i32, ((high + reach).min(TALL) / EVERY).ceil() as i32);
            for up in (lo..hi).map(|k| m.foot + (k as f64 + 0.5) * EVERY) {
                let w = m.half / up + 1.0;
                for (di, dj) in [(w, 0.0), (-w, 0.0), (0.0, w), (0.0, -w)] {
                    out.push((bi as u16, b.centre + b.dir(m.face as usize, m.i as f64 + di, m.j as f64 + dj) * up, light));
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
            // its middle column's face is lit, a corner's is not
            let at = |i: i32, j: i32| w.block(Block { body: 0, face: m.face, pos: IVec3::new(i, j, z) });
            assert_eq!((at(on[0], m.j), at(on[0], m.j + 12)), (*LIT, *HULL), "{up}");
            assert_eq!(at(on[0] - 1, m.j), AIR);
        }
    }

    /// The mesher's chunks hold the blocks the physics asks, near its foot, up its side and at its top; and each coarser level shows it.
    #[test]
    fn its_chunks_are_its_blocks_and_every_level_shows_it() {
        let w = tower();
        let b = &w.bodies[0];
        let m = b.monolith.unwrap();
        for up in [-20.0, 0.0, 500.0, 998.0] {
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
