//! Exact bounds on a baked body's ground, for asking whether it stands over or under a height without making it: the
//! map's spline bounds it but for its detail, whose noise is the dear part. Whoever asks keeps the exact answer
//! (`ground_r`) where the bounds leave it open, so nothing made from them differs by a bit.
use super::*;
use rayon::prelude::*;

/// No smaller than the detail's and the jitter's noise ever is, either way: all gradients of OpenSimplex2 aligned give
/// 1.1594 (the sum of |offset| times each corner's falloff, at its largest over the cell); the octaves are a mean of it.
const NOISE: f64 = 1.2;
/// The spline is summed in f32, its bounds too: metres let go for it.
const SLACK: f64 = 0.02;
/// The lowest ceiling `height_unscarred` holds any map's ground under, metres over the sea.
const LEAST_TOP: f64 = 140.0 - SEA_DEPTH - 2.0 - TALLEST as f64;
/// Cells of the map a block of `Reach` is wide.
const BLOCK: usize = 2;

/// The most `detail` adds and takes at roughness `a`.
fn detail_range(a: f64) -> (f64, f64) {
    // (the smooth noise and the crags, mixed: the larger of the two either way)
    (a * NOISE, a * if a <= 1.0 { NOISE } else { 1.6 * (NOISE - 0.25) })
}

/// What the ground may do near a place, by blocks of `BLOCK` map cells: the lowest and the highest it may stand within
/// `far` columns and `up` more (metres over the sea), and the most it may rise in `up` columns from a place that near.
pub(crate) struct Reach {
    side: usize,
    /// Map cells a column.
    s: f64,
    at: Vec<[f32; 3]>,
    /// Map cells a face edge, and a bit per cell: over the spline's patch from its middle to the next cells' the ground is
    /// the spline and the detail alone (no cliff, river, lake or seam near).
    m: usize,
    calm: Vec<u64>,
}

impl Reach {
    /// (lowest, highest, rise) round block-grid point (i, j) of a face.
    pub(crate) fn at(&self, b: &Body, face: usize, i: f64, j: f64) -> (f64, f64, f64) {
        let (x, y) = b.map_xy(self.s, i, j);
        let k = |v: f64| ((v - 0.5).max(0.0) as usize / BLOCK).min(self.side - 1);
        let [lo, hi, rise] = self.at[(face * self.side + k(y)) * self.side + k(x)];
        (lo as f64, hi as f64, rise as f64)
    }
}

impl Body {
    /// (its point on the map's grid in columns, the map's height and roughness there) where the ground is those alone.
    fn calm(&self, o: &Reach, face: usize, i: f64, j: f64) -> Option<(f64, f64, f64, f64)> {
        let b = self.baked.as_ref()?;
        let (i, j) = self.warp_col(i, j);
        let (x, y) = (i * o.s, j * o.s);
        // (under half a cell from the edge no patch: as usize a negative is 0, and the first cells are not calm)
        if x >= o.m as f64 || y >= o.m as f64 {
            return None;
        }
        let c = (face * o.m + (y - 0.5) as usize) * o.m + (x - 0.5) as usize;
        if o.calm.get(c / 64).is_none_or(|w| w & 1 << (c % 64) == 0) {
            return None;
        }
        let (h, a) = b.map.height_rough(face, x, y);
        Some((i, j, h as f64, a as f64))
    }
    /// `ground_r` at a `calm` point: the same sum without what adds nothing there.
    fn calm_r(&self, face: usize, (i, j, h, a): (f64, f64, f64, f64)) -> f64 {
        let b = self.baked.as_ref().unwrap();
        let p = self.dir_tan(face, self.col_tan(i), self.col_tan(j)) * self.radius;
        self.held_ground(b, h + detail(a, b.detail.get_noise_3d(p.x as f32, p.y as f32, p.z as f32) as f64))
    }
    /// `ground_r`, to the bit, by the shorter way where `o` knows one.
    pub(crate) fn ground_by(&self, o: Option<&Reach>, face: usize, i: f64, j: f64) -> f64 {
        match o.and_then(|o| self.calm(o, face, i, j)) {
            Some(c) => self.calm_r(face, c),
            None => self.ground_r(face, i, j),
        }
    }
    /// Whether `ground_r` there is at least `r`: its noise only where the map's height leaves it open.
    pub(crate) fn ground_reaches(&self, o: Option<&Reach>, face: usize, i: f64, j: f64, r: f64) -> bool {
        let Some(c) = o.and_then(|o| self.calm(o, face, i, j)) else { return self.ground_r(face, i, j) >= r };
        let (up, down) = detail_range(c.3);
        let over = r - (self.radius - SEA_DEPTH);
        if (c.2 + up + SLACK).max(-FLOOR) < over {
            return false;
        }
        (c.2 - down - SLACK).min(LEAST_TOP) > over || self.calm_r(face, c) >= r
    }
    /// `Reach` of this ground for a walk of `far` columns that looks `up` columns further; None as `ground_range`'s.
    pub(crate) fn reach(&self, far: f64, up: f64) -> Option<Reach> {
        let b = self.baked.as_ref()?;
        let map = &b.map;
        let (m, s) = (map.m as usize, map.m as f64 / self.n as f64);
        if self.scar_epoch() != 0 || map.rough.is_empty() || s > 0.25 || m < 8 {
            return None;
        }
        // a column's width in cells at the most the warp draws it out
        let cell = s * (1.0 + self.warp * (crate::warp::stretch() - 1.0));
        // (a map cell is at most this wide, metres)
        let cell_m = map.radius() * FRAC_PI_2 / m as f64;
        // a lake raises its shore (`sill`, `sill_face`): the ground there is not bounded
        let mut lake = vec![false; 6 * m * m];
        for &c in map.lines.lake_of.keys() {
            let (f, i, j) = (c as usize / (m * m), (c as usize % m) as i32, (c as usize / m % m) as i32);
            for (di, dj) in (-2..=2).flat_map(|a| (-2..=2).map(move |b| (a, b))) {
                let (f, i, j) = fold(f, i + di, j + dj, m as i32);
                lake[(f * m + j as usize) * m + i as usize] = true;
            }
        }
        // the coast's cliff: `cliff` raises only where the map's blur over `CLIFF_BLUR` is under `CLIFF_LAND`
        let blur = (CLIFF_BLUR * s).log2().round().max(0.0) as usize;
        let side = m.div_ceil(BLOCK);
        // a block's: lowest, highest, its steepest slope (metres a cell), the most its ground is over and under the spline
        const NONE: [f32; 5] = [f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY, f32::INFINITY, f32::INFINITY];
        let patch = |f: usize, i: usize, j: usize| -> [f32; 5] {
            if i < 1 || j < 1 || i + 2 >= m || j + 2 >= m {
                return NONE;
            }
            let row = |a: &'_ [f32], k: usize| -> [f32; 4] { let o = (f * m + j - 1 + k) * m + i - 1; [a[o], a[o + 1], a[o + 2], a[o + 3]] };
            let c = (f * m + j) * m + i;
            if lake[c] || lake[c + 1] || lake[c + m] || lake[c + m + 1] {
                return NONE;
            }
            let (h, a) = ([0, 1, 2, 3].map(|k| row(&map.h, k)), [0, 1, 2, 3].map(|k| row(&map.rough, k)));
            let span = |v: &mut dyn Iterator<Item = f32>| v.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
            // the spline's 16 weights sum to 1, their sizes to 1.25^2 at most: it overshoots its cells by 0.28125 of
            // their range; its slope's to 1 and 1.5 * 1.25 over the 12 steps along one way: by 0.4375 of theirs
            let (h0, h1) = span(&mut h.iter().flatten().copied());
            let (_, a1) = span(&mut a.iter().flatten().copied());
            let a0 = span(&mut a.iter().flatten().copied()).0;
            let (x0, x1) = span(&mut h.iter().flat_map(|r| [r[1] - r[0], r[2] - r[1], r[3] - r[2]]));
            let (y0, y1) = span(&mut (0..3).flat_map(|k| { let (p, q) = (h[k], h[k + 1]); [q[0] - p[0], q[1] - p[1], q[2] - p[2], q[3] - p[3]] }));
            let g = |lo: f32, hi: f32| lo.abs().max(hi.abs()) + 0.4375 * (hi - lo);
            let (h0, h1) = (h0 - 0.28125 * (h1 - h0), h1 + 0.28125 * (h1 - h0));
            let (mut up, mut down) = detail_range((a1 + 0.28125 * (a1 - a0)) as f64);
            if self.gen >= COAST_CLIFFS && h1 > 0.0 {
                let top = [c, c + 1, c + m, c + m + 1].iter().filter_map(|&c| ROCKS.provinces.get(*map.rock.get(c)? as usize)).map(|p| p.cliff as f64).fold(0.0, f64::max);
                if top > 0.0 && self.blur_low(b, f, i, j, blur) < CLIFF_LAND {
                    up += top * (0.7 + 0.3 * NOISE);
                }
            }
            // a river's bed cuts the ground down to it, or holds it up there (`Lines::cut_of`), as near as the patch comes
            let (mid, wide) = (crate::bake::rivers::dir(m as u32, f, i as f64 + 1.0, j as f64 + 1.0) * map.radius(), cell_m * 0.75);
            for c in [c, c + 1, c + m, c + m + 1] {
                for &(_, k) in map.lines.around(c as u32) {
                    if let Some((low, floor)) = map.lines.segs[k as usize].least_cut(mid, wide) {
                        up = up.max((floor - h0) as f64);
                        down = down.max((h1 - low) as f64);
                    }
                }
            }
            let (up, down) = ((up + SLACK) as f32, (down + SLACK) as f32);
            [h0 - down, h1 + up, g(x0, x1).hypot(g(y0, y1)), up, down]
        };
        let calm = |f: usize, i: usize, j: usize| -> bool {
            if i < 1 || j < 1 || i + 2 >= m || j + 2 >= m {
                return false;
            }
            let c = (f * m + j) * m + i;
            let four = [c, c + 1, c + m, c + m + 1];
            if four.iter().any(|&c| lake[c] || map.lines.near_cell(c as u32)) {
                return false;
            }
            let cliffs = self.gen >= COAST_CLIFFS && four.iter().any(|&c| map.rock.get(c).and_then(|&p| ROCKS.provinces.get(p as usize)).is_some_and(|p| p.cliff > 0.0));
            // (a cliff raises only land: not where the smooth ground stays under the sea)
            let h = || (0..4).flat_map(|k| { let o = (f * m + j - 1 + k) * m + i - 1; &map.h[o..o + 4] }).fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &v| (a.min(v), b.max(v)));
            !cliffs || self.blur_low(b, f, i, j, blur) >= CLIFF_LAND || { let (lo, hi) = h(); (hi + 0.28125 * (hi - lo)) as f64 + SLACK <= 0.0 }
        };
        let mut bits = vec![0u64; (6 * m * m).div_ceil(64)];
        bits.par_iter_mut().enumerate().for_each(|(w, o)| *o = (0..64).filter(|k| w * 64 + k < 6 * m * m).filter(|k| { let c = w * 64 + k; calm(c / (m * m), c % m, c / m % m) }).fold(0, |o, k| o | 1 << k));
        let join = |a: [f32; 5], b: [f32; 5]| [a[0].min(b[0]), a[1].max(b[1]), a[2].max(b[2]), a[3].max(b[3]), a[4].max(b[4])];
        let mut blocks = vec![NONE; 6 * side * side];
        blocks.par_chunks_mut(side).enumerate().for_each(|(r, out)| {
            let (f, y) = (r / side, r % side);
            for (x, o) in out.iter_mut().enumerate() {
                *o = (y * BLOCK..((y + 1) * BLOCK).min(m)).flat_map(|j| (x * BLOCK..((x + 1) * BLOCK).min(m)).map(move |i| (i, j))).map(|(i, j)| patch(f, i, j)).reduce(join).unwrap();
            }
        });
        // each block's and its neighbours' as far as the walk and its looks go, one way and then the other
        let k = ((far + up + 1.0) * cell / BLOCK as f64).ceil() as usize;
        let mut rows = vec![NONE; blocks.len()];
        rows.par_chunks_mut(side).zip(blocks.par_chunks(side)).for_each(|(out, row)| {
            for (x, o) in out.iter_mut().enumerate() {
                *o = row[x.saturating_sub(k)..(x + k + 1).min(side)].iter().copied().reduce(join).unwrap();
            }
        });
        let mut at = vec![[0.0; 3]; blocks.len()];
        at.par_chunks_mut(side).enumerate().for_each(|(r, out)| {
            let (f, y) = (r / side, r % side);
            for (x, o) in out.iter_mut().enumerate() {
                let [lo, hi, g, u, d] = (y.saturating_sub(k)..(y + k + 1).min(side)).map(|y| rows[(f * side + y) * side + x]).reduce(join).unwrap();
                *o = [lo.clamp(-FLOOR as f32, LEAST_TOP as f32), hi.max(-FLOOR as f32), g * (up * cell) as f32 + u + d];
            }
        });
        Some(Reach { side, s, at, m, calm: bits })
    }
    /// The lowest `cliff`'s blur (mip `k`) may be over the spline's patch from cell (i, j)'s middle to the next ones'.
    fn blur_low(&self, b: &Baked, f: usize, i: usize, j: usize, k: usize) -> f64 {
        let k = k.min(b.map.mips.len());
        let (h, m) = if k == 0 { (&b.map.h, b.map.m as usize) } else { (&b.map.mips[k - 1], b.map.m as usize >> k) };
        let w = (1usize << k) as f64;
        let cells = |i: usize| ((i as f64 + 0.5) / w - 0.5).floor() as i32 - 1..=((i as f64 + 1.5) / w - 0.5).floor() as i32 + 2;
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for y in cells(j) {
            for x in cells(i) {
                let (f, x, y) = fold(f, x, y, m as i32);
                let v = h[(f * m + y as usize) * m + x as usize];
                (lo, hi) = (lo.min(v), hi.max(v));
            }
        }
        (lo - 0.28125 * (hi - lo)) as f64 - SLACK
    }
    /// The blocks' bounds and the points' against the ground made, at `count` places of each face drawn by `seed`:
    /// how many are `calm`.
    #[cfg(test)]
    pub(crate) fn check_bounds(&self, count: u64, seed: u64) -> usize {
        let (far, up) = (48.0, 10.0);
        let all = self.reach(far, up).expect("a baked body's bounds");
        let sea = self.radius - SEA_DEPTH;
        let n = self.n as f64;
        // a point's: the ground by the shorter way, and whether it reaches a height at, near and far from it
        let point = |f: usize, x: f64, y: f64| -> bool {
            let g = self.ground_r(f, x, y);
            assert_eq!(self.ground_by(Some(&all), f, x, y).to_bits(), g.to_bits(), "face {f} ({x}, {y})");
            for over in [-30.0, -8.0, -1.0, -0.01, 0.0, 0.01, 1.0, 8.0, 30.0] {
                assert_eq!(self.ground_reaches(Some(&all), f, x, y, g + over), g >= g + over, "face {f} ({x}, {y}): {g} and {over}");
            }
            self.calm(&all, f, x, y).is_some()
        };
        // (the rivers and the lakes are too few for places drawn anywhere: along each of their segments)
        let segs = &self.baked.as_ref().unwrap().map.lines.segs;
        assert!(!segs.is_empty());
        segs.par_iter().enumerate().for_each(|(k, g)| (0..32).for_each(|q| {
            let r = |c: u64| unit(mix(seed ^ (k as u64) << 16 ^ q << 8 ^ c)) as f64;
            let (f, i, j) = self.locate((g.a + (g.b - g.a) * r(0)).normalize());
            point(f, (i + 24.0 * (r(1) - 0.5)).clamp(0.0, n), (j + 24.0 * (r(2) - 0.5)).clamp(0.0, n));
        }));
        (0..6 * count).into_par_iter().map(|q| {
            let f = (q % 6) as usize;
            let r = |k: u64| unit(mix(seed ^ q << 8 ^ k)) as f64;
            let (i, j) = (64.0 + r(0) * (n - 128.0), 64.0 + r(1) * (n - 128.0));
            let (lo, hi, rise) = all.at(self, f, i, j);
            // a place of the walk, and one it looks at from there
            let (t, d, t2, d2) = (r(2) * std::f64::consts::TAU, r(3) * far, r(4) * std::f64::consts::TAU, r(5) * up);
            let (x, y) = (i + d * t.cos(), j + d * t.sin());
            let (x2, y2) = (x + d2 * t2.cos(), y + d2 * t2.sin());
            let (a, c) = (self.ground_r(f, x, y) - sea, self.ground_r(f, x2, y2) - sea);
            assert!(a >= lo && c >= lo && a <= hi && c <= hi && c - a <= rise, "face {f} ({x}, {y}): {a} and {c} of {lo} to {hi}, rise {rise}");
            point(f, x, y) as usize
        }).sum()
    }
}
