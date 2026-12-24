//! The sea's and rivers' quads of a chunk and the chunks water stands in.
use crate::same::Same;
use super::*;

/// Generation's water is drawn at least this far (layers) over a floor right under it, as the client's stored
/// water is (`water.rs` THICK, thicker there): in its plane the two fought for the pixels (bugs/2026-12-03_14-33-41).
pub const THICK: f32 = 0.1;

/// The generated water's heights are kept in this many steps a cell of the chunk's level: at level 0 the stored water's
/// own units, so the two meet.
pub const FINE: u32 = U as u32;

/// The most cells a side of a merged water quad at level `level`. It is a flat chord under the sphere: one wider than
/// the terrain's quads under it would sag below them (120 m for a whole far chunk); merged quads stay within about 90 m,
/// a sag of 0.25 m. At level 0 `vs_sea` draws a piece a column (it has 8 x 8 a quad), so every quad has a corner wherever
/// its neighbour has one: where one's corner lay inside another's edge, dots of the bed showed along it
/// (bug 2026-12-12_09-07-42).
fn merge_cap(body: &Body, level: u8) -> usize {
    (((2.0 * body.radius).sqrt() / BLOCK) as usize >> level).clamp(1, if level == 0 { 8 } else { CS as usize })
}

/// Generate the padded cell grid of a chunk: x, y, z = column i, column j, layer.
/// The cell (at chunk `key`'s level) that holds the sea's mean surface, if it is in this chunk.
pub fn sea_cell(body: &Body, key: Key) -> Option<i32> {
    level_cell(body.sea_level()?, key)
}
/// The cell (at chunk `key`'s level) that holds layer coordinate `level`, if it is in this chunk.
fn level_cell(level: f64, key: Key) -> Option<i32> {
    let cz = (level / (1i32 << key.level) as f64).floor() as i32;
    (cz.div_euclid(CS) == key.pos.z).then_some(cz)
}

/// The generated sea's surface in chunk `key` (ADR 0020): quads in the mesher's format, top faces of the cell
/// that holds the sea level, merged into rectangles; the water shader lays them at the exact level. Columns in
/// a `wet` tile (sorted) are left out: the client's water mesh draws all of those. A quad's material is 1
/// where the (coarse) cell at the sea level is solid: far away a cell is up to 128 m tall, and the shader lays
/// that water on the cell's top instead of inside it.
pub fn sea_quads(body: &Body, key: Key, wet: &[Col], gen: &Gen) -> Vec<[u32; 2]> {
    // a lake or a river over the sea's level is the water there, also where its bed lies under the sea (`river_quads`)
    let inland = inland_near(body, key).is_some();
    let half = (1i32 << key.level) / 2;
    let over = |ci: i32, cj: i32| inland && body.water_at(key.face, ci + half, cj + half).is_some_and(|w| w.1 != crate::liquid::SEA);
    level_quads(body, key, wet, gen, body.sea_level(), |ci, cj| body.sea_top(key.face, ci, cj).is_some() && !over(ci, cj), |solid, _| (4, solid as u32))
}

/// The open lava a melt left in the low ground of chunk `key` (`Body::lava_sea`), as `sea_quads` lays the sea: kind 6
/// with bit 31 set, q.y its level over the chunk's base in 1/`FINE` cell, on top of a coarse cell that is solid there.
/// Where it has crusted over the crust is blocks (`Body::ice_sheet`).
pub fn lava_quads(body: &Body, key: Key, wet: &[Col], gen: &Gen) -> Vec<[u32; 2]> {
    let Some(top) = body.lava_top() else { return Vec::new() };
    let s = (1i32 << key.level) as f64;
    let half = (1i32 << key.level) / 2;
    let open = |ci: i32, cj: i32| body.lava_sea(key.face, ci + half, cj + half) == Some((top, MAGMA));
    level_quads(body, key, wet, gen, Some(top), open, |solid, z| (14, if solid { z * FINE } else { ((top - key.base().z as f64) / s * FINE as f64) as u32 }))
}

/// A lake quad's second word: its level over the chunk's base in 1/`FINE` cell (24 bits, signed), over it the valley it lies in, from 1
/// (`floods`; 0 none), and bit 30: ground that is dry between two floods, drawn while one stands.
fn lake_word(fine: i32, valley: usize, dry: bool) -> u32 {
    fine as u32 & 0xff_ffff | (valley as u32) << 24 | (dry as u32) << 30
}

/// The lakes of chunk `key` (`Body::lakes`, Titan's methane), as `lava_quads` lays a melt's: kind 4 with bit 31 set. A valley that floods
/// has its own, over its low banks too, at the lakes' level: the shader lifts them (`floods`), so no chunk is meshed again for a flood.
pub fn lake_quads(body: &Body, key: Key, wet: &[Col], gen: &Gen) -> Vec<[u32; 2]> {
    let Some((top, _)) = body.lakes.filter(|l| level_cell(l.0, key).is_some()) else { return Vec::new() };
    let s = (1i32 << key.level) as f64;
    let half = (1i32 << key.level) / 2;
    let at = |solid: bool, z: u32| if solid { (z * FINE) as i32 } else { ((top - key.base().z as f64) / s * FINE as f64) as i32 };
    let dir = |ci: i32, cj: i32| body.dir(key.face as usize, (ci + half) as f64 + 0.5, (cj + half) as f64 + 0.5);
    let (mid, wide) = (dir(key.base().x + key.span() / 2, key.base().y + key.span() / 2), key.span() as f64);
    let near: Vec<usize> = body.floods().map_or(Vec::new(), |f| (0..f.valleys.len()).filter(|&k| f.valleys[k].mid.distance(mid) * body.radius < f.valleys[k].reach + wide).collect());
    if near.is_empty() {
        return level_quads(body, key, wet, gen, Some(top), |_, _| true, |solid, z| (12, lake_word(at(solid, z), 0, false)));
    }
    let floods = body.floods().unwrap();
    let n = CS as i64;
    let of: Vec<u8> = (0..n * n).map(|c| floods.valley(dir(key.base().x + ((c % n) as i32) * (1 << key.level), key.base().y + ((c / n) as i32) * (1 << key.level))).map_or(0, |k| k as u8 + 1)).collect();
    let valley = |ci: i32, cj: i32| of[(((cj - key.base().y) >> key.level) as i64 * n + ((ci - key.base().x) >> key.level) as i64) as usize] as usize;
    let mut out = level_quads(body, key, wet, gen, Some(top), |ci, cj| valley(ci, cj) == 0, |solid, z| (12, lake_word(at(solid, z), 0, false)));
    for k in near.into_iter().map(|k| k + 1).filter(|k| of.contains(&(*k as u8))) {
        out.extend(level_quads(body, key, wet, gen, Some(top), |ci, cj| valley(ci, cj) == k, |solid, z| (12, lake_word(at(solid, z), k, false))));
        // (and where the client draws the lake with what was poured in it: the flood over both)
        out.extend(quads_on(body, key, (top, level_cell(top, key).unwrap()), body.layer_r(top) + crate::floods::MOST, |ci, cj, low| {
            (valley(ci, cj) == k && (!low || wet.binary_search(&Col::new(key.body, key.face, ci, cj).tile()).is_ok())).then_some(false)
        }, |_, z| (12, lake_word(at(false, z), k, true))));
    }
    out
}

/// The surface at layer `level` over the columns of chunk `key` that `holds` says (asked of a cell's first column) and
/// whose ground is under it, in merged quads; `code` gives a quad's kind word and its second word from whether its cell is
/// solid and the top of that cell in the chunk.
fn level_quads(body: &Body, key: Key, wet: &[Col], gen: &Gen, level: Option<f64>, holds: impl Fn(i32, i32) -> bool, code: impl Fn(bool, u32) -> (u32, u32)) -> Vec<[u32; 2]> {
    let Some((level, cz)) = level.and_then(|l| Some((l, level_cell(l, key)?))) else { return Vec::new() };
    // (a column's lowest cell is air where its ground stands under that cell's middle, `first_air`: there the level lies over it, however
    // low in the cell it is. The sea at rest lies over the middle)
    let r = body.layer_r(if key.level == 0 { level.max(cz as f64 + 0.5) } else { level });
    let (base, zl) = (key.base(), (cz - key.pos.z * CS) as usize);
    quads_on(body, key, (level, cz), r, |ci, cj, _| {
        if wet.binary_search(&Col::new(key.body, key.face, ci, cj).tile()).is_ok() || !holds(ci, cj) {
            return None;
        }
        let (x, y) = (((ci - base.x) >> key.level) as usize, ((cj - base.y) >> key.level) as usize);
        let solid = match gen {
            Gen::Cells(c) => c[pidx(x + 1, y + 1, zl + 1)] != 0,
            Gen::Solid => true,
            Gen::Empty => false,
        };
        // a block that holds the sea level stands out of it; only a coarse cell stands for shallows
        (!(solid && key.level == 0)).then_some(solid)
    }, code)
}

/// Merged quads in cell layer `cz` of chunk `key` over the columns whose ground lies under radius `r` and that `on` gives (asked of a cell's
/// first column and whether its ground lies under `level`): whether the cell there is solid, which `code` is told.
fn quads_on(body: &Body, key: Key, (level, cz): (f64, i32), r: f64, on: impl Fn(i32, i32, bool) -> Option<bool>, code: impl Fn(bool, u32) -> (u32, u32)) -> Vec<[u32; 2]> {
    let s = 1i32 << key.level;
    let base = key.base();
    let n = CS as usize;
    let zl = (cz - key.pos.z * CS) as usize;
    let rest = body.layer_r(if key.level == 0 { level.max(cz as f64 + 0.5) } else { level });
    // 0 no sea, 1 sea over air, 2 sea in a solid cell
    let mut sea = vec![0u8; n * n];
    let heights = body.tile(key.face, key.level, key.pos.x, key.pos.y);
    for y in 0..n {
        for x in 0..n {
            let (ci, cj) = (base.x + x as i32 * s, base.y + y as i32 * s);
            // the same sample as `generate`: the middle of the (coarse) column
            let h = heights.h[x + 1 + (y + 1) * P];
            if h < r {
                if let Some(solid) = on(ci, cj, h < rest) {
                    sea[y * n + x] = 1 + solid as u8;
                }
            }
        }
    }
    let z = (zl + 1) as u32;
    let cap = merge_cap(body, key.level);
    let mut out = Vec::new();
    for y in 0..n {
        let mut x = 0;
        while x < n {
            let m = sea[y * n + x];
            if m == 0 {
                x += 1;
                continue;
            }
            let mut w = 1;
            while x + w < n && w < cap && sea[y * n + x + w] == m {
                w += 1;
            }
            let mut h = 1;
            while y + h < n && h < cap && (x..x + w).all(|i| sea[(y + h) * n + i] == m) {
                h += 1;
            }
            for v in y..y + h {
                for u in x..x + w {
                    sea[v * n + u] = 0;
                }
            }
            let (kind, word) = code(m == 2, z);
            out.push([x as u32 | (y as u32) << 6 | z << 12 | ((w - 1) as u32) << 18 | ((h - 1) as u32) << 23 | kind << 28, word]);
            x += w;
        }
    }
    out
}

/// The lowest and highest level of the rivers and lakes under chunk `key` and its ring, if any (`Map::wet_near`); None
/// past level 6, where they are not drawn.
fn inland_near(body: &Body, key: Key) -> Option<(f32, f32)> {
    let b = body.baked.as_ref().filter(|_| key.level <= 6)?;
    let s = 1i32 << key.level;
    let base = key.base();
    let cell = |c: f64| (c * b.map.m as f64 / body.n as f64).floor() as i32;
    let (lo, hi) = ((base.x - s) as f64, (base.x + key.span() + s) as f64);
    let (lo_j, hi_j) = ((base.y - s) as f64, (base.y + key.span() + s) as f64);
    let (x0, y0, x1, y1) = if body.warp == 0.0 {
        (cell(lo) - 1, cell(lo_j) - 1, cell(hi) + 1, cell(hi_j) + 1)
    } else {
        // the warp bends the footprint's edges in the map: their points' bounds, 9 an edge
        let (mut a, mut c) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for k in 0..=8 {
            let t = k as f64 / 8.0;
            for (i, j) in [(lo + (hi - lo) * t, lo_j), (lo + (hi - lo) * t, hi_j), (lo, lo_j + (hi_j - lo_j) * t), (hi, lo_j + (hi_j - lo_j) * t)] {
                let (x, y) = body.warp_col(i, j);
                (a, c) = ((a.0.min(x), a.1.min(y)), (c.0.max(x), c.1.max(y)));
            }
        }
        (cell(a.0) - 1, cell(a.1) - 1, cell(c.0) + 1, cell(c.1) + 1)
    };
    b.map.wet_near(key.face as usize, x0, y0, x1, y1)
}

/// The generated rivers' and lakes' surface in chunk `key` (W5, ADR 0059), after the sea's quads: kind 5,
/// its wet columns whose level lies in this chunk. Level columns (a lake) are merged as the sea's are, q.y their level
/// over the chunk's base in 1/`FINE` cell. A river's lies between its corners, each the mean of the columns round it, so
/// its neighbours draw the same (`river_corners`): one quad a column with bit 31 set, q.y the flow at its corners
/// (0, 0) (1, 0) (0, 1) (1, 1), a byte each (4 bits signed along i, then j, in 3/7 m/s), and after it a quad of kind 7,
/// never drawn, that holds their heights in 1/`FINE` cell from a cell under the column's own: 14 bits each, the first
/// two in q.y, the others in q.x.
/// Columns in a `wet` tile are the client's water mesh's; a far coarse cell that is solid at the level has its
/// water on its top. None past level 6, where a river is narrower than a cell.
pub fn river_quads(body: &Body, key: Key, wet: &[Col], gen: &Gen) -> Vec<[u32; 2]> {
    // water stands at most this far over the ground under it (m): a lake over its bed
    const DEEPEST: f64 = 60.0;
    let Some(b) = body.baked.as_ref().filter(|_| key.level <= 6) else { return Vec::new() };
    let s = 1i32 << key.level;
    let (base, n) = (key.base(), CS as usize);
    let heights = body.tile(key.face, key.level, key.pos.x, key.pos.y);
    if body.layer_r(base.z as f64) > heights.max as f64 + DEEPEST || body.layer_r((base.z + key.span()) as f64) < heights.min as f64 {
        return Vec::new();
    }
    // no river line or lake under the chunk and its ring: nothing to look up column by column; nor a level in the
    // chunk's layers: a chunk above or under the water's surface draws none of it
    let Some((lo, hi)) = inland_near(body, key) else { return Vec::new() };
    let layer = |v: f32| body.layer_of(body.radius - SEA_DEPTH + v as f64);
    if layer(hi) < (base.z - 1) as f64 || layer(lo) > (base.z + key.span() + 1) as f64 {
        return Vec::new();
    }
    // the level of every (coarse) column and the ring around it, in layers: rivers' and lakes', not the sea's
    let m = n + 2;
    let ck = (key.face, key.level, key.pos.x, key.pos.y);
    let cached = b.levels.lock().unwrap().get(&ck).cloned();
    let epoch = body.scar_epoch();
    let lv = cached.unwrap_or_else(|| {
        let lv: Arc<Vec<Option<f64>>> = Arc::new(
            (0..m * m)
                .map(|k| {
                    let (ci, cj) = (base.x + (k % m) as i32 * s - s + s / 2, base.y + (k / m) as i32 * s - s + s / 2);
                    if !(0..body.n).contains(&ci) || !(0..body.n).contains(&cj) {
                        return None;
                    }
                    body.land_water(key.face, ci, cj).map(|w| w.0)
                })
                .collect(),
        );
        let mut c = b.levels.lock().unwrap();
        if c.len() >= LEVEL_GRIDS {
            c.clear();
        }
        if body.scar_epoch() == epoch {
            c.insert(ck, lv.clone());
        }
        lv
    });
    // each column's surface as drawn, the ring's too: its height, and the lowest its corners may stand over its floor
    // shortcut: a ring column whose surface lies past the chunk's padded layers is taken as open water, so a corner there
    // can differ from the next chunk's by THICK; read that chunk's cells when it shows
    let drawn: Vec<Option<(f64, f64)>> = (0..m * m)
        .map(|k| {
            // (the levels kept are the rivers' own: where the sea stands over one now, the water is the sea's)
            let at = |a: usize, b: i32| b + (a as i32 - 1) * s + s / 2;
            let l = lv[k].filter(|&l| !body.sea_level().is_some_and(|z| z >= l) || body.sea_top(key.face, at(k % m, base.x), at(k / m, base.y)).is_none())?;
            let cz = (l / s as f64).floor() as i32;
            let solid = |cz: i32| match gen {
                Gen::Cells(c) => usize::try_from(cz - key.pos.z * CS + 1).is_ok_and(|z| z < P && c[pidx(k % m, k / m, z)] != 0),
                Gen::Solid => true,
                Gen::Empty => false,
            };
            let floor = (cz * s) as f64;
            if solid(cz) {
                // a block that holds the level stands out of it; a coarse cell's water lies on its top
                let top = floor + s as f64;
                (key.level > 0).then_some((top, top))
            } else if solid(cz - 1) {
                // a floor right under it: just at its level there is no water; else drawn at least THICK over it, never
                // in its plane
                (key.level > 0 || l - floor >= 1.0 / U as f64).then(|| (l.max(floor + THICK as f64), floor + THICK as f64))
            } else {
                Some((l, f64::MIN))
            }
        })
        .collect();
    let fine = |v: f64| (v - base.z as f64) / s as f64 * FINE as f64;
    let mut code: Vec<Option<(u32, u32)>> = vec![None; n * n];
    let mut sloped = Vec::new();
    for y in 0..n {
        for x in 0..n {
            let Some((own, _)) = drawn[x + 1 + (y + 1) * m] else { continue };
            let cz = (lv[x + 1 + (y + 1) * m].unwrap_or(own) / s as f64).floor() as i32;
            if cz.div_euclid(CS) != key.pos.z || wet.binary_search(&Col::new(key.body, key.face, base.x + x as i32 * s, base.y + y as i32 * s).tile()).is_ok() {
                continue;
            }
            let z = (cz - key.pos.z * CS + 1) as u32;
            let corner = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| {
                let (h, lo, flow) = river_corner([(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| drawn[x + dx + a + (y + dy + b) * m]), own, s as f64);
                (fine(h).round().max(fine(lo).ceil()) as i32, flow)
            });
            if corner.iter().all(|c| c.0 == corner[0].0 && c.1 == 0) {
                code[y * n + x] = Some((corner[0].0.max(0) as u32, z));
                continue;
            }
            let h = corner.map(|c| (c.0 - (z as i32 - 2) * FINE as i32).clamp(0, (1 << 14) - 1) as u32);
            sloped.push([x as u32 | (y as u32) << 6 | z << 12 | 13 << 28, corner.iter().rev().fold(0, |f, c| f << 8 | c.1)]);
            sloped.push([h[2] | h[3] << 14 | 7 << 28, h[0] | h[1] << 14]);
        }
    }
    let cap = merge_cap(body, key.level);
    let mut out = sloped;
    for y in 0..n {
        let mut x = 0;
        while x < n {
            let Some((c, z)) = code[y * n + x] else {
                x += 1;
                continue;
            };
            let (mut w, mut h) = (1, 1);
            while x + w < n && w < cap && code[y * n + x + w] == Some((c, z)) {
                w += 1;
            }
            while y + h < n && h < cap && (x..x + w).all(|i| code[(y + h) * n + i] == Some((c, z))) {
                h += 1;
            }
            for v in y..y + h {
                for u in x..x + w {
                    code[v * n + u] = None;
                }
            }
            out.push([x as u32 | (y as u32) << 6 | z << 12 | ((w - 1) as u32) << 18 | ((h - 1) as u32) << 23 | 5 << 28, c]);
            x += w;
        }
    }
    out
}

/// The surface at a point between four columns of a river (`river_quads`' `drawn`: in (0, 0) (1, 0) (0, 1) (1, 1)'s
/// order, None dry), as the column whose height is `own` has it: their mean, and the lowest it may stand, the same for
/// all four; its own where they stand more than a cell `s` apart, a fall. And the flow there as `river_quads` packs it:
/// downhill, as fast as the client's stored water runs (`Near::lean`).
fn river_corner(at: [Option<(f64, f64)>; 4], own: f64, s: f64) -> (f64, f64, u32) {
    let (mut sum, mut n, mut lo, mut min, mut max) = (0.0, 0.0, f64::MIN, f64::MAX, f64::MIN);
    for (h, l) in at.into_iter().flatten() {
        (sum, n, lo, min, max) = (sum + h, n + 1.0, lo.max(l), min.min(h), max.max(h));
    }
    let fall = |a: usize, b: usize| Some((at[b]?.0 - at[a]?.0) / s);
    let mean = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(a), Some(b)) => (a + b) * 0.5,
        (a, b) => a.or(b).unwrap_or(0.0),
    };
    let d = [mean(fall(0, 1), fall(2, 3)), mean(fall(0, 2), fall(1, 3))];
    let g = d[0].hypot_same(d[1]);
    let speed = if g < 0.002 { 0.0 } else { (60.0 * g).min(0.5 + 30.0 * g).min(3.0) };
    let q = |v: f64| ((-v / g.max(1e-9) * speed * 7.0 / 3.0).round() as i32 & 15) as u32;
    let flow = q(d[0]) | q(d[1]) << 4;
    if max - min > s { (own, f64::MIN, flow) } else { (sum / n, lo, flow) }
}

/// The bit of a cave water quad's level that says it lies under a roof: the wind's waves are not drawn on it.
/// shortcut: stored water (one woken by a dig) has no such bit, so near a coast it takes the sea's waves.
pub const CAVE: u32 = 1 << 30;

/// The surface of generation's water in caves under the table (ADR 0190) in level-0 chunk `key`, after the rivers'
/// quads: kind 5, as a lake's (flat, merged), one a column whose cave water's top lies in the chunk in an open cell;
/// a cave full to its roof shows none. Columns in a `wet` tile are the client's water mesh's.
/// shortcut: level 0 only (cave water is seen from inside the ground, near); each column flat at its own level (the
/// table's slope, a few cm a column at most, in steps).
pub fn cave_quads(body: &Body, key: Key, wet: &[Col], gen: &Gen) -> Vec<[u32; 2]> {
    let (0, Gen::Cells(c)) = (key.level, gen) else { return Vec::new() };
    if !body.cave_cols.contains_key(&(key.face, key.pos.x, key.pos.y)) || body.baked.as_ref().is_none_or(|b| b.map.table.is_empty()) {
        return Vec::new();
    }
    let (base, n) = (key.base(), CS as usize);
    let mut code: Vec<Option<(u32, u32)>> = vec![None; n * n];
    for y in 0..n {
        for x in 0..n {
            let (ci, cj) = (base.x + x as i32, base.y + y as i32);
            for (lo, top, _, _) in body.ground_water_col(key.face, ci, cj) {
                let cz = (top - 1).div_euclid(U) as i32;
                // a surface: the water's top short of its gap's roof, in this chunk, its cell open
                if top <= lo || cz.div_euclid(CS) != key.pos.z || wet.binary_search(&Col::new(key.body, key.face, ci, cj).tile()).is_ok() {
                    continue;
                }
                let zl = (cz - key.pos.z * CS) as usize;
                let roofed = top % U == 0 && c[pidx(x + 1, y + 1, zl + 2)] != 0;
                if c[pidx(x + 1, y + 1, zl + 1)] != 0 || roofed {
                    continue;
                }
                let lvl = (top - base.z as i64 * U) as u32;
                code[y * n + x] = Some((lvl, (zl + 1) as u32));
            }
        }
    }
    let cap = merge_cap(body, 0);
    let mut out = Vec::new();
    for y in 0..n {
        let mut x = 0;
        while x < n {
            let Some((cd, z)) = code[y * n + x] else {
                x += 1;
                continue;
            };
            let (mut w, mut h) = (1, 1);
            while x + w < n && w < cap && code[y * n + x + w] == Some((cd, z)) {
                w += 1;
            }
            while y + h < n && h < cap && (x..x + w).all(|i| code[(y + h) * n + i] == Some((cd, z))) {
                h += 1;
            }
            for v in y..y + h {
                for u in x..x + w {
                    code[v * n + u] = None;
                }
            }
            out.push([x as u32 | (y as u32) << 6 | z << 12 | ((w - 1) as u32) << 18 | ((h - 1) as u32) << 23 | 5 << 28, cd | CAVE]);
            x += w;
        }
    }
    out
}

/// The chunks (levels up to 4) that draw the generated water of tile `t`: the sea's and every river's and
/// lake's level in it. When the tile turns wet or dry they are meshed again (`Streamer::touch_tile`).
pub fn water_keys(body: &Body, t: Col) -> Vec<Key> {
    // the sea's chunks (`sea_cell`)
    let mut tops: Vec<f64> = body.sea_level().into_iter().chain(body.lava_top()).chain(body.lakes.map(|l| l.0)).collect();
    for j in t.j() * TILE..(t.j() + 1) * TILE {
        for i in t.i() * TILE..(t.i() + 1) * TILE {
            if let Some((top, acct, _)) = body.water_at(t.face(), i, j) {
                if acct != crate::liquid::SEA {
                    tops.push(top);
                }
            }
            // and the caves' under the table (ADR 0190)
            tops.extend(body.ground_water_col(t.face(), i, j).iter().map(|w| (w.1 - 1) as f64 / U as f64));
        }
    }
    let mut keys: Vec<Key> = (0..=body.root_level.min(4))
        .flat_map(|l| {
            let span = CS << l;
            tops.iter().map(move |&top| Key { body: t.body(), face: t.face(), level: l, pos: IVec3::new(t.i() * TILE / span, t.j() * TILE / span, ((top / (1i32 << l) as f64).floor() as i32).div_euclid(CS)) })
        })
        .collect();
    keys.sort_unstable_by_key(|k| (k.level, k.pos.z));
    keys.dedup();
    keys
}

/// The liquid metal sea's surface in chunk `key` (draft the metal sea): kind 6, one quad per column of a level-0
/// chunk whose layer-0 cell is open, laid 1/8 of the cell over its bottom (q.y as a lake's level). Seen only down a hole in the mantle's floor.
/// shortcut: level 0 only (a hole is seen from near); one quad a column, unmerged, while holes are small
pub fn metal_quads(body: &Body, key: Key, gen: &Gen) -> Vec<[u32; 2]> {
    let (Some(_), 0, 0, Gen::Cells(c)) = (body.core, key.level, key.pos.z, gen) else { return Vec::new() };
    let n = CS as usize;
    (0..n * n)
        .filter(|k| !BLOCKS.solid(c[pidx(k % n + 1, k / n + 1, 1)]))
        .map(|k| [(k % n) as u32 | ((k / n) as u32) << 6 | 1 << 12 | 6 << 28, FINE / 8])
        .collect()
}
