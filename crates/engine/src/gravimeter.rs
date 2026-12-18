//! The gravimeter ([draft]): local gravity read from the real mass field. The pull the world moves by (`World::gravity`) is
//! each body's interior as a sphere; the gravimeter adds what the cells within `REACH` hold more or less than the ground as
//! it formed, each pulling as a point mass by the world's constant (`Interior::k`): an ore body its density
//! (`recipes::density_of`: a block row's own `density`, an ore's real one) less the rock it lies in, a cave the rock it
//! took out, and every edit what it holds less what was generated there (a room dug, a hill mined away, a building,
//! stores). The ground's own layers (soil over rock, what grows on it, the land's shape) are the instrument's model and
//! taken out, as a surveyor's terrain correction takes out the land they can see: so what it reads is what is hidden or
//! changed. shortcut: the felt pull leaves these out (under a thousandth of it); a cave or an ore in the soil band is
//! held against rock, not soil; edits over a face's seam are not counted.
use crate::blocks::BLOCKS;
use crate::ore::Bearing;
use crate::world::{Block, World};
use glam::{DVec3, IVec3};

/// How far the instrument counts cells, m: an ore body some 50 m off still turns the reading towards it.
pub const REACH: i32 = 64;
/// The block it is.
pub const NAME: &str = "gravimeter";

/// What the gravimeter reads where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// The pull there, m/s2: the planet's smooth one (`mean`) and the cells' (`anomaly`, down positive).
    pub g: f64,
    pub mean: f64,
    pub anomaly: f64,
    /// The cells' pull across the ground, m/s2 (its length: towards the mass in excess).
    pub across: DVec3,
}

/// Plain rock's density, kg/m3: what an ore body or a cave is held against.
pub fn rock() -> f64 {
    crate::recipes::density_of(BLOCKS.id("stone"))
}

fn rho(m: u16) -> f64 {
    if BLOCKS.solid(m) {
        crate::recipes::density_of(m)
    } else {
        0.0
    }
}

/// What a column's generated cells weigh more than the ground as it formed, kept between reads (the generated world does
/// not change; edits are asked each read): its direction, and its cave and ore cells from layer `lo` up, in layer order.
/// shortcut: trimmed only by `Cache::MOST`.
struct Col {
    dir: DVec3,
    lo: i32,
    cells: Vec<(i32, f64)>,
}

/// The columns the gravimeters' reads have asked, by (body, face, i, j).
#[derive(Default)]
pub struct Cache {
    cols: crate::world::FxMap<(u16, u8, i32, i32), Col>,
}

impl Cache {
    /// Columns kept at most (some 10 MB): past it the cache starts again.
    const MOST: usize = 200_000;
}

/// Column `top`'s caves and ore from layer `lo` up, under its ground (`generated_under`'s rules): a cave cell less rock,
/// an ore cell its density more.
fn column(w: &World, top: Block, lo: i32, rock: f64) -> Col {
    let body = &w.bodies[top.body as usize];
    let height = w.column_height(top);
    let (f, i, j) = (top.face, top.pos.x, top.pos.y);
    // the layers wholly under the ground
    let under = body.layer_of(height).floor() as i32;
    let mut cells: Vec<(i32, f64)> = body.col_caves(f, i, j).iter().flat_map(|&(a, b)| (a.max(lo)..b.min(under)).map(|z| (z, -rock))).collect();
    for (a, b, _) in body.col_ores(f, i, j, height) {
        cells.extend((a.max(lo)..b.min(under)).filter_map(|z| Some((z, rho(body.ore_block(body.ore_at(f, i, j, z, height)?)) - rock))));
    }
    cells.retain(|c| c.1 != 0.0);
    cells.sort_by_key(|c| c.0);
    cells.dedup_by_key(|c| c.0);
    Col { dir: body.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5), lo, cells }
}

/// The columns of the sphere round `at`: their offsets, rise (layers up and down) and real column (over a face's seam the
/// one on the next face, `block_at`; once each).
fn columns(w: &World, at: Block) -> Vec<(i32, Block)> {
    let body = &w.bodies[at.body as usize];
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for di in -REACH..=REACH {
        for dj in -REACH..=REACH {
            if di * di + dj * dj > REACH * REACH {
                continue;
            }
            let rise = ((REACH * REACH - di * di - dj * dj) as f64).sqrt() as i32;
            let col = at.pos + IVec3::new(di, dj, 0);
            if (0..body.n).contains(&col.x) && (0..body.n).contains(&col.y) {
                out.push((rise, Block { pos: col, ..at }));
                continue;
            }
            let q = body.centre + body.dir(at.face as usize, col.x as f64 + 0.5, col.y as f64 + 0.5) * body.layer_r(at.pos.z as f64 + 0.5);
            let top = w.block_at(q);
            // (another face's column: two over a corner can land on one)
            if top.body == at.body && top.face != at.face && seen.insert((top.face, top.pos.x, top.pos.y)) {
                out.push((rise, Block { pos: IVec3::new(top.pos.x, top.pos.y, at.pos.z), ..top }));
            }
        }
    }
    out
}

/// Fills `cache` with the columns a read at `at` asks, `most` at most; whether it has them all. A server spreads a first
/// read in new ground over ticks so.
pub fn warm(w: &World, cache: &mut Cache, at: Block, most: usize) -> bool {
    // (full, it starts again here, spread over ticks as any warming, not in a read)
    if cache.cols.len() > Cache::MOST {
        cache.cols.clear();
    }
    fill(w, cache, at, &columns(w, at), most)
}

fn fill(w: &World, cache: &mut Cache, at: Block, cols: &[(i32, Block)], most: usize) -> bool {
    let rock = rock();
    let mut made = 0;
    for &(rise, top) in cols {
        let lo = (at.pos.z - rise).max(0);
        let key = (top.body, top.face, top.pos.x, top.pos.y);
        if cache.cols.get(&key).is_none_or(|c| c.lo > lo) {
            if made == most {
                return false;
            }
            // (from the sphere's foot, so the columns round it serve the next read too)
            cache.cols.insert(key, column(w, top, (at.pos.z - REACH).max(0).min(lo), rock));
            made += 1;
        }
    }
    true
}

/// The gravimeter standing in cell `at` (its floor the cell under it): the caves and ore of the columns round it (kept in
/// `cache`), then the edits of the chunks it reaches, each what it holds less what was generated there.
pub fn read(w: &World, cache: &mut Cache, at: Block) -> Reading {
    let body = &w.bodies[at.body as usize];
    let (n, k) = (body.n, body.interior.k);
    let p = w.block_centre(at);
    let up = crate::phys::up(w, p);
    let mut pull = DVec3::ZERO;
    let mut add = |q: DVec3, d: f64| {
        let r = q - p;
        pull += r * (k * d / r.length().powi(3));
    };
    let cols = columns(w, at);
    fill(w, cache, at, &cols, usize::MAX);
    // the layers' radii of the sphere's height, once
    let z0 = at.pos.z - REACH;
    let radius: Vec<f64> = (z0..=at.pos.z + REACH).map(|z| body.layer_r(z as f64 + 0.5)).collect();
    for &(rise, top) in &cols {
        let (lo, hi) = ((at.pos.z - rise).max(0), at.pos.z + rise);
        let c = &cache.cols[&(top.body, top.face, top.pos.x, top.pos.y)];
        let from = c.cells.partition_point(|x| x.0 < lo);
        for &(z, d) in c.cells[from..].iter().take_while(|x| x.0 <= hi) {
            if (top.face, top.pos.x, top.pos.y, z) != (at.face, at.pos.x, at.pos.y, at.pos.z) {
                add(body.centre + c.dir * radius[(z - z0) as usize], d);
            }
        }
    }
    // the edits in the face's chunks it reaches
    let cs = crate::world::CS;
    let (a, b) = ((at.pos - REACH).max(IVec3::ZERO).div_euclid(IVec3::splat(cs)), (at.pos + REACH).min(IVec3::new(n - 1, n - 1, i32::MAX)).div_euclid(IVec3::splat(cs)));
    for x in a.x..=b.x {
        for y in a.y..=b.y {
            for z in a.z..=b.z {
                let key = crate::world::Key { body: at.body, face: at.face, level: 0, pos: IVec3::new(x, y, z) };
                for (pos, &m) in w.edits.get(&key).into_iter().flatten() {
                    let d = *pos - at.pos;
                    if d == IVec3::ZERO || d.x * d.x + d.y * d.y > REACH * REACH || d.z.abs() > ((REACH * REACH - d.x * d.x - d.y * d.y) as f64).sqrt() as i32 {
                        continue;
                    }
                    let c = Block { pos: *pos, ..at };
                    let e = rho(m) - rho(w.generated_under(c, w.column_height(c)));
                    if e != 0.0 {
                        add(w.block_centre(c), e);
                    }
                }
            }
        }
    }
    let mean = w.gravity(p).length();
    let anomaly = -pull.dot(up);
    Reading { g: mean + anomaly, mean, anomaly, across: pull + up * anomaly }
}

impl Reading {
    /// The line the instrument shows: the pull, its mean, the difference in mm/s2 and which way the ground pulls more.
    pub fn line(&self, p: DVec3, up: DVec3) -> String {
        let mm = |a: f64| a * 1000.0;
        let way = if mm(self.across.length()) >= SURE_MM {
            crate::ore::bearing(p, p + self.across.normalize() - up * up.dot(self.across.normalize()), 2).map(|b| Bearing { tilt: None, ..b }.text())
        } else {
            None
        };
        // in plain words what it means and what to do next (the developer, 2026-12-18: not clear how to use it)
        let a = mm(self.anomaly);
        let what = if a >= SURE_MM {
            "heavier than plain rock, dense ore is near"
        } else if a <= -SURE_MM {
            "lighter than plain rock, caves or loose ground under it"
        } else {
            "plain rock under it"
        };
        let next = match way {
            Some(w) => format!("the heavy ground lies to the {w}: set it down some 20 steps that way and read again"),
            None if a >= SURE_MM => "no pull to any side: the ore is right under it, dig here".to_string(),
            None => "no pull to any side: nothing dense within 64 m, try elsewhere".to_string(),
        };
        format!("Gravimeter: {a:+.3} mm/s2 against the planet's pull here ({what}); {next}")
    }
}

/// The least difference, mm/s2, the instrument's line calls heavier or lighter, and the least pull across it names a way for.
const SURE_MM: f64 = 0.005;

#[test]
fn the_line_says_what_the_reading_means_and_what_to_do() {
    let p = DVec3::new(1000.0, 200.0, 300.0);
    let up = p.normalize();
    let r = |anomaly: f64, across: DVec3| Reading { g: 9.81 + anomaly, mean: 9.81, anomaly, across }.line(p, up);
    let north = (DVec3::Z - up * up.z).normalize();
    assert_eq!(r(2e-5, DVec3::ZERO), "Gravimeter: +0.020 mm/s2 against the planet's pull here (heavier than plain rock, dense ore is near); no pull to any side: the ore is right under it, dig here");
    assert_eq!(r(1e-5, north * 1e-5), "Gravimeter: +0.010 mm/s2 against the planet's pull here (heavier than plain rock, dense ore is near); the heavy ground lies to the N: set it down some 20 steps that way and read again");
    assert_eq!(r(-3e-5, DVec3::ZERO), "Gravimeter: -0.030 mm/s2 against the planet's pull here (lighter than plain rock, caves or loose ground under it); no pull to any side: nothing dense within 64 m, try elsewhere");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `read` by every cell of the sphere, inside the face (its test's reference): a cell's block less the ground as it
    /// formed, rock for a generated cave or ore cell under the ground, the generated block for any other.
    fn read_slow(w: &World, at: Block) -> Reading {
        let body = &w.bodies[at.body as usize];
        let (n, k, rock) = (body.n, body.interior.k, rock());
        let p = w.block_centre(at);
        let up = crate::phys::up(w, p);
        let mut pull = DVec3::ZERO;
        for di in -REACH..=REACH {
            for dj in -REACH..=REACH {
                let col = at.pos + IVec3::new(di, dj, 0);
                if !(0..n).contains(&col.x) || !(0..n).contains(&col.y) || di * di + dj * dj > REACH * REACH {
                    continue;
                }
                let height = w.column_height(Block { pos: col, ..at });
                let rise = ((REACH * REACH - di * di - dj * dj) as f64).sqrt() as i32;
                for dz in -rise..=rise {
                    let c = Block { pos: col + IVec3::Z * dz, ..at };
                    if c.pos.z < 0 || c == at {
                        continue;
                    }
                    let generated = w.generated_under(c, height);
                    let under = body.layer_r(c.pos.z as f64 + 1.0) <= height;
                    let cave = body.col_caves(c.face, c.pos.x, c.pos.y).iter().any(|&(a, b)| (a..b).contains(&c.pos.z));
                    let ore = body.ore_at(c.face, c.pos.x, c.pos.y, c.pos.z, height).is_some();
                    let formed = if under && (cave || ore) { rock } else { rho(generated) };
                    let d = rho(w.edit(c).unwrap_or(generated)) - formed;
                    if d != 0.0 {
                        let r = w.block_centre(c) - p;
                        pull += r * (k * d / r.length().powi(3));
                    }
                }
            }
        }
        let mean = w.gravity(p).length();
        let anomaly = -pull.dot(up);
        Reading { g: mean + anomaly, mean, anomaly, across: pull + up * anomaly }
    }

    /// `read`, held to `read_slow` as it goes.
    fn both(w: &World, at: Block) -> Reading {
        let (f, s) = (read(w, &mut Cache::default(), at), read_slow(w, at));
        let off = (f.anomaly - s.anomaly).abs().max((f.across - s.across).length());
        assert!(off < 1e-9, "the spans' sum is every cell's: {f:?} against {s:?}");
        f
    }

    /// A spot on the noise land, the gravimeter's cell on it.
    fn ground() -> (World, Block) {
        let w = World::new(768, 32, 5);
        let at = w.air_over_ground(0, DVec3::new(0.3, 0.5, 0.8).normalize());
        (w, at)
    }

    fn fill(w: &mut World, at: Block, from: IVec3, to: IVec3, m: u16) {
        for i in from.x..=to.x {
            for j in from.y..=to.y {
                for z in from.z..=to.z {
                    w.set_block(Block { pos: at.pos + IVec3::new(i, j, z), ..at }, m);
                }
            }
        }
    }

    /// A body of hematite 20 m under the instrument reads about what its excess mass pulls at that distance (a few mm/s2
    /// more), and from beside it the ground pulls across towards it; a room dug under the instrument reads less. A read
    /// from the kept columns is the same and costs well under a millisecond.
    #[test]
    fn a_gravimeter_reads_the_mass_under_it() {
        let (mut w, at) = ground();
        let plain = both(&w, at);
        assert!((plain.g - plain.mean - plain.anomaly).abs() < 1e-12 && (plain.mean - w.gravity(w.block_centre(at)).length()).abs() < 1e-12);
        let side = Block { pos: at.pos + IVec3::new(30, 0, 0), ..at };
        let side = w.air_over_ground(0, w.block_centre(side).normalize());
        let plain_side = both(&w, side);
        // 12 x 12 x 4 m of hematite, its middle 20 m under the instrument's floor
        let hematite = BLOCKS.id("hematite");
        fill(&mut w, at, IVec3::new(-6, -6, -22), IVec3::new(5, 5, -19), hematite);
        let over = both(&w, at);
        let excess = (crate::recipes::density_of(hematite) - rock()) * 576.0;
        let expect = w.bodies[0].interior.k * excess / (20.0f64 * 20.0);
        let ore = over.anomaly - plain.anomaly;
        assert!(ore > 0.8 * expect && ore < 1.25 * expect, "{ore} against {expect}");
        assert!(ore > 1e-3, "a few mm/s2 at least: {ore}");
        // 30 m off to the side it pulls across towards the body, and less down
        let beside = both(&w, side);
        let towards = w.block_centre(at) - w.block_centre(side);
        assert!((beside.across - plain_side.across).dot(towards) > 0.0, "{beside:?}");
        assert!(beside.anomaly - plain_side.anomaly < ore);
        // a room dug out under it pulls less
        fill(&mut w, at, IVec3::new(-3, -3, -6), IVec3::new(3, 3, -2), crate::blocks::AIR);
        assert!(both(&w, at).anomaly < over.anomaly - 1e-3);
        let mut cache = Cache::default();
        let t = std::time::Instant::now();
        read(&w, &mut cache, at);
        let first = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        let now = read(&w, &mut cache, at);
        let again = t.elapsed().as_secs_f64() * 1000.0;
        assert!(now == both(&w, at), "a read from the kept columns is the same");
        let t = std::time::Instant::now();
        read_slow(&w, at);
        let slow = t.elapsed().as_secs_f64() * 1000.0;
        let line = |r: &Reading| r.line(w.block_centre(at) - w.bodies[0].centre, crate::phys::up(&w, w.block_centre(at)));
        println!("a read {first:.2} ms, again {again:.3} ms, every cell asked {slow:.1} ms; plain {}", line(&plain));
        println!("over the ore, k {:.3e}: {} (the ore's own {:+.2} mm/s2 against {:.2} by its excess mass); dug {:+.2}", w.bodies[0].interior.k, line(&over), ore * 1e3, expect * 1e3, now.anomaly * 1e3);
    }

    /// On the standard 8 km planet, a body of hematite 16 x 16 x 6 m some 18 m down turns the reading towards it from
    /// 50 m off, from each side, and reads most over it.
    #[test]
    fn a_body_is_found_from_fifty_metres_on_the_standard_planet() {
        let mut w = World::new(12288, 32, 5);
        let mid = w.air_over_ground(0, DVec3::new(0.3, 0.5, 0.8).normalize());
        let top = w.bodies[0].layer_of(w.column_height(mid)) as i32;
        let hematite = BLOCKS.id("hematite");
        for i in -8..8 {
            for j in -8..8 {
                for z in top - 21..top - 15 {
                    w.set_block(Block { pos: IVec3::new(mid.pos.x + i, mid.pos.y + j, z), ..mid }, hematite);
                }
            }
        }
        let mut cache = Cache::default();
        let station = |w: &World, di: i32, dj: i32| w.air_over_ground(0, (w.block_centre(Block { pos: mid.pos + IVec3::new(di, dj, 0), ..mid }) - w.bodies[0].centre).normalize());
        let over = read(&w, &mut cache, station(&w, 0, 0));
        for (di, dj) in [(50, 0), (-50, 0), (0, 50), (0, -50), (36, 36)] {
            let at = station(&w, di, dj);
            let r = read(&w, &mut cache, at);
            let towards = w.block_centre(mid) - w.block_centre(at);
            let up = crate::phys::up(&w, w.block_centre(at));
            let towards = (towards - up * up.dot(towards)).normalize();
            let cos = r.across.normalize().dot(towards);
            println!("from ({di:3}, {dj:3}): {} ({cos:.2} of the way)", r.line(w.block_centre(at) - w.bodies[0].centre, up));
            assert!(cos > 0.7, "it points at the body: {cos:.2}");
            assert!(r.anomaly < over.anomaly);
        }
        println!("over it: {}", over.line(w.block_centre(mid) - w.bodies[0].centre, crate::phys::up(&w, w.block_centre(mid))));
    }

    /// A body on the next face, over the seam from the instrument, still pulls it.
    #[test]
    fn a_body_over_a_face_seam_is_counted() {
        let w = World::new(768, 32, 5);
        let n = w.bodies[0].n;
        // the column 10 in from face 0's edge, and its sphere reaches over it
        let at = w.air_over_ground(0, w.block_centre(Block { body: 0, face: 0, pos: IVec3::new(n - 10, n / 2, 0) }).normalize());
        assert!(at.face == 0 && at.pos.x + REACH >= n);
        let cols = columns(&w, at);
        let over: Vec<_> = cols.iter().filter(|c| c.1.face != 0).collect();
        assert!(over.len() > 1000, "the columns over the seam are asked: {}", over.len());
        // none twice
        let mut keys: Vec<_> = cols.iter().map(|c| (c.1.face, c.1.pos.x, c.1.pos.y)).collect();
        keys.sort();
        let all = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), all);
    }

    /// The review: a full cache starts again while a read is spread over ticks, not in the read's own tick.
    #[test]
    fn a_full_cache_starts_again_in_the_warming() {
        let w = World::new(768, 32, 5);
        let at = w.air_over_ground(0, DVec3::new(0.3, 0.5, 0.8).normalize());
        let mut cache = Cache::default();
        for k in 0..=Cache::MOST as i32 {
            cache.cols.insert((9, 0, k, 0), Col { dir: DVec3::Z, lo: 0, cells: Vec::new() });
        }
        assert!(!warm(&w, &mut cache, at, 100));
        assert!(cache.cols.len() <= 100, "{}", cache.cols.len());
    }
}