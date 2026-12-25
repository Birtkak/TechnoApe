//! The walk's ceiling (ADR 0344; LOD report item 3): over each chunk footprint at every level, a layer that
//! nothing generated (ground, plants, the far canopy, water) reaches over, so the streamer's walk never makes slots in
//! the air above it. Estimated once from the baked map with `MARGIN`, and raised by every height tile a worker builds
//! (`HeightCache::tile`), so an estimate that was too low mends itself the next walk.
use super::*;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// Metres over a footprint's highest map cell (lakes at their level, the sea at 0) that its columns may still
/// reach: the detail noise, the coast's cliffs, a lake's lip, the tallest plant, the water on a river. Measured on the
/// 4 km planet (`the_map_ceiling_holds_the_built_tiles`); a tile over it raises its own footprint.
pub const MARGIN: f64 = 24.0 + TALLEST as f64;

pub struct Ceiling {
    /// Per level, (face * e + y) * e + x for e footprints a face edge: the highest layer anything reaches, plus one.
    levels: Vec<(usize, Vec<AtomicI32>)>,
}

impl Ceiling {
    pub fn new(b: &Body) -> Ceiling {
        let e0 = (b.n / CS) as usize;
        // (a city stands on the ground the map tells)
        let city = if b.city.is_some() { super::city::TALL as f64 } else { 0.0 };
        let top = |r: f64| b.layer_of(r + city).ceil() as i32 + 1;
        let unbounded = i32::MAX;
        let l0: Vec<i32> = match &b.baked {
            Some(bk) => {
                let map = &bk.map;
                let m = map.m as usize;
                // each cell's highest point: its ground, or the lake over it
                let mut hc: Vec<f32> = map.h.iter().map(|h| h.max(0.0)).collect();
                for &(c, lv) in &map.lakes {
                    hc[c as usize] = hc[c as usize].max(lv);
                }
                let s = map.m as f64 / b.n as f64;
                let mut v = vec![0; 6 * e0 * e0];
                for f in 0..6 {
                    for fy in 0..e0 {
                        for fx in 0..e0 {
                            // the footprint's corners and edges' middles where the map is read (the warp bends it)
                            let (i0, j0) = ((fx as i32 * CS) as f64, (fy as i32 * CS) as f64);
                            let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
                            for (a, c) in [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (0.0, 0.5), (1.0, 0.5), (0.0, 1.0), (0.5, 1.0), (1.0, 1.0)] {
                                let (x, y) = b.map_xy(s, i0 + a * CS as f64, j0 + c * CS as f64);
                                (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
                            }
                            // two cells round it: the spline's reach and a lip's look at its neighbours
                            let cl = |a: f64| (a.floor() as i64).clamp(0, m as i64 - 1) as usize;
                            let mut hi = 0f32;
                            for y in cl(y0 - 2.0)..=cl(y1 + 2.0) {
                                for x in cl(x0 - 2.0)..=cl(x1 + 2.0) {
                                    hi = hi.max(hc[(f * m + y) * m + x]);
                                }
                            }
                            v[(f * e0 + fy) * e0 + fx] = top(b.radius - SEA_DEPTH + hi as f64 + MARGIN);
                        }
                    }
                }
                v
            }
            // no map (the noise land, a stub): `generate`'s own bound, nothing generated over AMP
            None => vec![top(b.radius + AMP); 6 * e0 * e0],
        };
        let mut levels = vec![(e0, l0.into_iter().map(AtomicI32::new).collect::<Vec<_>>())];
        for _ in 0..b.root_level {
            let (pe, prev) = levels.last().unwrap();
            let e = (pe / 2).max(1);
            let mut v = Vec::with_capacity(6 * e * e);
            for f in 0..6 {
                for y in 0..e {
                    for x in 0..e {
                        let at = |dx: usize, dy: usize| prev.get((f * pe + (2 * y + dy).min(pe - 1)) * pe + (2 * x + dx).min(pe - 1)).map_or(unbounded, |a| a.load(Relaxed));
                        v.push(AtomicI32::new(at(0, 0).max(at(1, 0)).max(at(0, 1)).max(at(1, 1))));
                    }
                }
            }
            levels.push((e, v));
        }
        let c = Ceiling { levels };
        if let Some(m) = &b.monolith {
            // (its columns a footprint to spare on each side: a coarse cell of it is wider)
            let w = 64;
            for (x, y) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x * w, y * w))) {
                c.raise(m.face, 0, (m.i + x).div_euclid(CS), (m.j + y).div_euclid(CS), top(m.top));
            }
        }
        c
    }

    fn at(&self, face: u8, level: u8, x: i32, y: i32) -> Option<&AtomicI32> {
        let (e, v) = self.levels.get(level as usize)?;
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        (x < *e && y < *e).then(|| &v[(face as usize * e + y) * e + x])
    }

    /// The layer over footprint (face, level, x, y) that nothing generated reaches; unbounded off the grid.
    pub fn layer(&self, face: u8, level: u8, x: i32, y: i32) -> i32 {
        self.at(face, level, x, y).map_or(i32::MAX, |a| a.load(Relaxed))
    }

    /// A built tile's footprint reaches layer `l`: it and every footprint over it hold at least that. True when
    /// that raised one (the estimate was low there).
    pub fn raise(&self, face: u8, level: u8, x: i32, y: i32, l: i32) -> bool {
        let mut raised = false;
        let (mut lv, mut x, mut y) = (level, x, y);
        while let Some(a) = self.at(face, lv, x, y) {
            if a.fetch_max(l, Relaxed) >= l {
                break;
            }
            raised = true;
            (lv, x, y) = (lv + 1, x >> 1, y >> 1);
        }
        raised
    }
}
