//! Lightning ([draft], lightning and lightning rods): where and when a storm strikes, and what it meets.
//!
//! - **When.** Each air column whose rain is `LIGHT` mm an hour or more may strike once a `SLOT`, by a hash of the seed,
//!   the column and the slot: the same for the server and every client, and once each however the clock is cut up
//!   (`strikes`). The chance grows with the square of the rain (`chance`): the rain rate is the one field of the air
//!   the server and the clients share, and a storm's rain follows its convection.
//! - **Where.** The leader comes down over a point of the column and the strike goes to what stands out near it, by the
//!   rolling sphere: of everything within `REACH` m, the top whose height less d^2 / 2`SPHERE` is greatest, d its
//!   distance across from the point (`target`). A grounded lightning rod takes every strike within `ROD_K` times its
//!   height of it first.
//! - **Grounded** (`grounded`): a rod is, when a path of conductors (rods, metal blocks, wires) leads from it to an
//!   unedited, solid cell that does not burn: the ground. A rod on a wooden roof with no conductor down to the soil is
//!   not, and is struck as any tall thing is.
use crate::blocks::{AIR, BLOCKS};
use crate::weather::{decode, Cell};
use crate::world::{fnv, Block, Key, World, CS, FNV0};
use glam::{DVec3, IVec3};

/// Rain, mm an hour, under which a column never strikes (a light shower), and at which it strikes `STRIKE` (a storm's).
pub const LIGHT: f32 = 2.0;
pub const STORM: f32 = 8.0;
/// Seconds a slot lasts: each column may strike once a slot.
pub const SLOT: f64 = 2.0;
/// The share of slots a column strikes in at `STORM`: under a storm over the 13 x 13 columns round a player, a strike
/// every 40 s (the developer's call, ADR 0076); `chance` times this by (rain / STORM)^2 up to `MOST`.
pub const STRIKE: f64 = 2.0 / (40.0 * 169.0);
/// The most times `STRIKE` the heaviest rain strikes: a strike every 13 s round a player in `/weather storm`'s 20 mm.
pub const MOST: f64 = 3.0;
/// Columns each way round a player the server strikes in (13 x 13, about 1.7 km across): the clients saw as far.
pub const WITHIN: i32 = 6;
/// The clouds' base over the sea, m (the client's `weather::CL_BASE`): where a bolt starts.
pub const CLOUD_BASE: f64 = 250.0;
/// Metres a second sound goes: thunder comes this late from where the flash was.
pub const SOUND: f64 = 343.0;
/// The rolling sphere's radius, m: the striking distance of a strike of about 10 kA (IEC 62305's class III sphere).
pub const SPHERE: f64 = 45.0;
/// Metres across from the leader's point a strike looks for what stands out (and the furthest a rod reaches).
pub const REACH: i32 = 32;
/// A grounded rod takes every strike within this many times its height (its top over the ground at its foot) of it,
/// `REACH` at most: a 3 m mast keeps 12 m round it, an 8 m one the whole 32.
pub const ROD_K: f64 = 4.0;
/// Conductor cells walked from a rod looking for the ground (`grounded`).
pub const GROUND_MAX: usize = 512;
/// `target`'s first look at the ground: every `STRIDE`th column, and blocks of `STRIDE` x `STRIDE` columns after.
const STRIDE: i32 = 4;
/// The most the ground between two samples `STRIDE` apart is taken to rise over the higher, m.
const SPLINE: f64 = 4.0;

/// The chance a column with `rain` mm an hour strikes in a slot.
pub fn chance(rain: f32) -> f64 {
    if rain < LIGHT {
        return 0.0;
    }
    STRIKE * ((rain / STORM) as f64).powi(2).min(MOST)
}

/// The strikes of the columns round unit direction `d` (`within` columns of its own each way) in world time
/// [from, to), from `cells` (the air as clients are sent it, `m` columns a face edge): (world time, the point over the
/// column at radius `r` from the body's centre). The seed's, the columns' rain's and the clock's alone.
#[allow(clippy::too_many_arguments)]
pub fn strikes(cells: &[Cell], m: usize, seed: i32, d: DVec3, r: f64, from: f64, to: f64, within: i32) -> Vec<(f64, DVec3)> {
    if m == 0 || 6 * m * m != cells.len() || !(to > from) {
        return Vec::new();
    }
    let g = crate::bake::grid::Grid::bare(m, 1.0);
    let (f, x, y) = g.locate_xy(d);
    let (s0, s1) = ((from / SLOT).floor() as i64, (to / SLOT).floor() as i64);
    let mut out = Vec::new();
    for j in (y as i32 - within).max(0)..(y as i32 + within + 1).min(m as i32) {
        for i in (x as i32 - within).max(0)..(x as i32 + within + 1).min(m as i32) {
            let c = (f * m + j as usize) * m + i as usize;
            let p = chance(decode(cells[c]).1);
            if p <= 0.0 {
                continue;
            }
            for s in s0..=s1 {
                let mut h = fnv(FNV0, &seed.to_le_bytes());
                h = fnv(h, &(c as u64).to_le_bytes());
                h = fnv(h, &s.to_le_bytes());
                let u = |k: u32| ((h >> (k * 16)) & 0xffff) as f64 / 65536.0;
                let t = (s as f64 + u(1)) * SLOT;
                if u(0) >= p || t < from || t >= to {
                    continue;
                }
                out.push((t, g.dir_at(f, i as f64 + u(2), j as f64 + u(3)) * r));
            }
        }
    }
    out
}

/// The lightning rod's block.
pub fn rod() -> u16 {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("lightning rod"));
    *ID
}

/// Whether block `m` carries a strike to the ground: a rod, a block of metal (`metal` 0.5 or more: copper, iron,
/// steel...) or a wire of the power network.
pub fn conducts(m: u16) -> bool {
    m == rod()
        || BLOCKS.get(m).is_some_and(|d| d.metal >= 0.5)
        || crate::power::MACHINES.of(m).is_some_and(|x| matches!(x.kind, crate::power::Kind::Wire { .. }))
}

/// Whether cell b is the ground a strike goes into: as generated (no edit), solid, and nothing that burns (a tree is no
/// ground).
fn earth(w: &World, b: Block) -> bool {
    w.edit(b).is_none() && BLOCKS.get(w.block(b)).is_some_and(|d| d.solid && d.burns <= 0.0)
}

/// Whether the rod at `top` is grounded: a path of conductors from it (beside each other on its face) reaches a cell
/// over the ground or beside it, within `GROUND_MAX` cells.
pub fn grounded(w: &World, top: Block) -> bool {
    let mut todo = vec![top];
    let mut seen = std::collections::HashSet::from([top]);
    let mut k = 0;
    while k < todo.len() && todo.len() <= GROUND_MAX {
        let c = todo[k];
        k += 1;
        for n in crate::fire::beside(w, c) {
            if !seen.insert(n) {
                continue;
            }
            // (only down and sideways: the ground is never over a conductor's top)
            if n.pos.z <= c.pos.z && earth(w, n) {
                return true;
            }
            if conducts(w.block(n)) {
                todo.push(n);
            }
        }
    }
    false
}

/// A cell's top point: its column's middle at the radius of its top face.
fn top_of(w: &World, b: Block) -> DVec3 {
    let body = &w.bodies[b.body as usize];
    body.centre + body.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5) * body.layer_r(b.pos.z as f64 + 1.0)
}

/// How tall the rod whose top is `top` stands: its top over the ground of its column as generated, m.
pub fn rod_height(w: &World, top: Block) -> f64 {
    let body = &w.bodies[top.body as usize];
    body.layer_r(top.pos.z as f64 + 1.0) - body.col_height(top.face, top.pos.x, top.pos.y)
}

/// What a strike meets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// A lightning rod's top; a grounded one sends the strike into the earth.
    Rod { top: Block, grounded: bool },
    /// The top of what stands out (a tree, a tower, a hill's top).
    Cell(Block),
    /// A player, by its index among those given.
    Player(usize),
    /// The water's surface: the cell its top lies in. Nothing under it is struck (no fulgurite on a seabed).
    Water(Block),
}

/// What the strike whose leader comes down to cell `land` (the first air over the ground there) meets: a grounded rod
/// whose reach covers it, else by the rolling sphere the highest top within `REACH` m across, of the ground, the plants,
/// what was built, the water's surface and the `players` (their feet, world points on land's body).
pub fn target(w: &World, land: Block, players: &[DVec3]) -> Option<Hit> {
    let body = &w.bodies[land.body as usize];
    let (n, face) = (body.n, land.face);
    let mid = w.block_centre(land);
    let up = (mid - body.centre).normalize();
    // (across from the leader's point, m, and the rolling sphere's score: the height less what its distance costs)
    let across = |p: DVec3| {
        let v = p - mid;
        (v - up * v.dot(up)).length()
    };
    let score = |p: DVec3| (p - body.centre).length() - across(p).powi(2) / (2.0 * SPHERE);
    let (i0, j0) = (land.pos.x, land.pos.y);
    let (lo, hi) = (IVec3::new((i0 - REACH).max(0), (j0 - REACH).max(0), (land.pos.z - 64).max(0)), IVec3::new((i0 + REACH).min(n - 1), (j0 + REACH).min(n - 1), land.pos.z + 128));
    let mut cands: Vec<(f64, Hit)> = Vec::new();
    // the ground and the plants: the ground sampled every `STRIDE`th column first, then blocks of columns whole (`col_tops`)
    // in the order of the most they could score, until none could beat the best found. shortcut: the ground between
    // samples is taken as at most `SPLINE` m over the highest round it (the bake's 8 m spline); a cliff steeper than that
    // may hide a top, and a top dug away since may hide the next one; sample every column if strikes miss what stands out
    let (nx, ny) = ((hi.x - lo.x) / STRIDE + 1, (hi.y - lo.y) / STRIDE + 1);
    let at = |a: i32, b: i32| ((lo.x + a * STRIDE).min(hi.x), (lo.y + b * STRIDE).min(hi.y));
    let corner: Vec<f64> = (0..=ny).flat_map(|b| (0..=nx).map(move |a| (a, b))).map(|(a, b)| at(a, b)).map(|(i, j)| body.col_height(face, i, j)).collect();
    let crown = (crate::biomes::REACH + STRIDE - 1) / STRIDE + 1;
    let mut blocks: Vec<(f64, IVec3, IVec3)> = Vec::new();
    for b in 0..ny {
        for a in 0..nx {
            let mut top = f64::MIN;
            for bb in (b - crown).max(0)..=(b + 1 + crown).min(ny) {
                for aa in (a - crown).max(0)..=(a + 1 + crown).min(nx) {
                    top = top.max(corner[(aa + bb * (nx + 1)) as usize]);
                }
            }
            let ((x0, y0), x1, y1) = (at(a, b), (lo.x + a * STRIDE + STRIDE - 1).min(hi.x), (lo.y + b * STRIDE + STRIDE - 1).min(hi.y));
            let top = top + (crate::biomes::TALLEST + 2) as f64 + SPLINE;
            let p = body.centre + body.dir(face as usize, (x0 + x1 + 1) as f64 / 2.0, (y0 + y1 + 1) as f64 / 2.0) * top;
            let d = (across(p) - STRIDE as f64).max(0.0);
            if d <= REACH as f64 {
                blocks.push((top - d * d / (2.0 * SPHERE), IVec3::new(x0, y0, 0), IVec3::new(x1, y1, 0)));
            }
        }
    }
    blocks.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut best = f64::MIN;
    for (most, b0, b1) in blocks {
        if most < best {
            break;
        }
        let wide = (b1.x - b0.x + 1) as usize;
        for (k, &z) in body.col_tops(face, b0.x, b0.y, b1.x, b1.y).iter().enumerate() {
            let b = Block { body: land.body, face, pos: IVec3::new(b0.x + (k % wide) as i32, b0.y + (k / wide) as i32, z) };
            let p = top_of(w, b);
            if across(p) <= REACH as f64 {
                best = best.max(score(p));
                cands.push((score(p), Hit::Cell(b)));
            }
        }
    }
    // the water over the leader's own point: its surface stands for every column of the same water, all further off
    let surface = |p: DVec3| w.water_surface(p).map(|r| w.block_at(body.centre + (p - body.centre).normalize() * (r - 0.25)));
    if let Some(s) = surface(mid) {
        cands.push((score(top_of(w, s)), Hit::Water(s)));
    }
    // what was built: every edit in the reach's chunks
    let (clo, chi) = (lo.div_euclid(IVec3::splat(CS)), hi.div_euclid(IVec3::splat(CS)));
    let mut rods = Vec::new();
    for cz in clo.z..=chi.z {
        for cy in clo.y..=chi.y {
            for cx in clo.x..=chi.x {
                let Some(e) = w.edits.get(&Key { body: land.body, face, level: 0, pos: IVec3::new(cx, cy, cz) }) else { continue };
                for (&pos, &m) in e {
                    if m == AIR || !BLOCKS.solid(m) || pos.x < lo.x || pos.x > hi.x || pos.y < lo.y || pos.y > hi.y {
                        continue;
                    }
                    let b = Block { body: land.body, face, pos };
                    let p = top_of(w, b);
                    if across(p) > REACH as f64 {
                        continue;
                    }
                    if m == rod() {
                        // (a mast of rods: its top one)
                        if w.block(Block { pos: pos + IVec3::Z, ..b }) != rod() {
                            rods.push((across(p), b));
                        }
                        continue;
                    }
                    cands.push((score(p), Hit::Cell(b)));
                }
            }
        }
    }
    // a grounded rod takes what comes down within its reach, the nearest first: only a rod whose reach covers the point
    // has its ground walked; any other stands out as a top, walked only if it is struck
    rods.sort_by(|a, b| a.0.total_cmp(&b.0));
    for &(d, top) in &rods {
        if d <= (ROD_K * rod_height(w, top)).min(REACH as f64) && grounded(w, top) {
            return Some(Hit::Rod { top, grounded: true });
        }
        cands.push((score(top_of(w, top)), Hit::Rod { top, grounded: false }));
    }
    for (k, &feet) in players.iter().enumerate() {
        let head = feet + (feet - body.centre).normalize() * crate::phys::HEIGHT;
        if across(head) <= REACH as f64 {
            cands.push((score(head), Hit::Player(k)));
        }
    }
    // the highest first; a top dug away since (an edit of air over generation) is passed over; a top under water is the
    // water's surface over it (higher still, so it wins as surely)
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));
    cands.into_iter().map(|c| c.1).find(|h| match h {
        Hit::Cell(b) => BLOCKS.solid(w.block(*b)),
        _ => true,
    }).map(|h| match h {
        Hit::Cell(b) => surface(top_of(w, b) - (top_of(w, b) - body.centre).normalize() * 0.05).map_or(h, Hit::Water),
        Hit::Rod { top, .. } => Hit::Rod { top, grounded: grounded(w, top) },
        h => h,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::encode;

    fn sky(rain: f32, m: usize) -> Vec<Cell> {
        vec![encode(1.0, rain, [0.0; 2], 0.0, 10.0); 6 * m * m]
    }

    /// Storms strike, clear weather never; the same for every client of a seed and once each: a window split in two gives
    /// the strikes of the whole.
    #[test]
    fn storms_strike_and_clear_weather_does_not() {
        let d = DVec3::new(1.0, 0.1, 0.05).normalize();
        for rain in [0.0, 1.0] {
            assert!(strikes(&sky(rain, 8), 8, 7, d, 1000.0, 0.0, 600.0, 3).is_empty(), "{rain} mm: no lightning");
        }
        let s = sky(20.0, 8);
        let all = strikes(&s, 8, 7, d, 1000.0, 0.0, 600.0, 3);
        assert!((5..30).contains(&all.len()), "{} strikes in 10 minutes over 49 stormy columns", all.len());
        assert_ne!(all, strikes(&s, 8, 8, d, 1000.0, 0.0, 600.0, 3));
        let mut split = strikes(&s, 8, 7, d, 1000.0, 0.0, 250.5, 3);
        split.extend(strikes(&s, 8, 7, d, 1000.0, 250.5, 600.0, 3));
        let key = |v: &mut Vec<(f64, DVec3)>| v.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut whole = all.clone();
        key(&mut split);
        key(&mut whole);
        assert_eq!(split, whole);
        assert!(all.iter().all(|x| (x.1.length() - 1000.0).abs() < 1e-6));
    }

    /// Light rain strikes rarely, a storm at its threshold every 40 s round a player, the heaviest about every 13 s.
    #[test]
    fn heavier_rain_strikes_more_often() {
        let d = DVec3::new(1.0, 0.1, 0.05).normalize();
        let every = |rain: f32| {
            let s = sky(rain, 16);
            let n: usize = (0..6).map(|k| strikes(&s, 16, k, d, 1000.0, 0.0, 3600.0, WITHIN).len()).sum();
            3600.0 * 6.0 / n.max(1) as f64
        };
        let (light, storm, heavy) = (every(4.0), every(8.0), every(40.0));
        assert!((120.0..220.0).contains(&light), "4 mm an hour strikes every {light:.0} s");
        assert!((32.0..50.0).contains(&storm), "8 mm an hour strikes every {storm:.0} s");
        assert!((10.0..17.0).contains(&heavy), "40 mm an hour strikes every {heavy:.0} s");
    }

    /// A small world's ground at its spawn: (the first air cell there, the world).
    fn plain() -> (World, Block) {
        let w = World::new(256, 32, 1);
        let b = &w.bodies[0];
        let land = w.air_over_ground(0, b.spawn);
        (w, land)
    }
    /// The slow reference of `target` on unbuilt, dry ground: every column's top in reach scored, the best score.
    fn every_column(w: &World, land: Block) -> f64 {
        let body = &w.bodies[0];
        let mid = w.block_centre(land);
        let up = (mid - body.centre).normalize();
        let mut best = f64::MIN;
        for j in land.pos.y - REACH..=land.pos.y + REACH {
            for i in land.pos.x - REACH..=land.pos.x + REACH {
                let z = body.col_tops(land.face, i, j, i, j)[0];
                let p = top_of(w, Block { pos: IVec3::new(i, j, z), ..land });
                let v = p - mid;
                let d = (v - up * v.dot(up)).length();
                if d <= REACH as f64 {
                    best = best.max((p - body.centre).length() - d * d / (2.0 * SPHERE));
                }
            }
        }
        best
    }
    /// `target`'s score of a cell it struck.
    fn scored(w: &World, land: Block, hit: Option<Hit>) -> f64 {
        let Some(Hit::Cell(b)) = hit else { panic!("{hit:?}") };
        let (body, mid, p) = (&w.bodies[0], w.block_centre(land), top_of(w, b));
        let up = (mid - body.centre).normalize();
        let v = p - mid;
        (p - body.centre).length() - (v - up * v.dot(up)).length_squared() / (2.0 * SPHERE)
    }

    /// The search by blocks of columns finds what a look at every column finds, here on the noise world's hills.
    #[test]
    fn the_pruned_search_meets_every_columns_best() {
        let (w, _) = plain();
        let b = &w.bodies[0];
        for k in 0..12 {
            let d = (b.spawn + DVec3::new(0.01 * k as f64, 0.007 * k as f64, -0.004 * k as f64)).normalize();
            let land = w.air_over_ground(0, d);
            if w.water_surface(w.block_centre(land)).is_some() {
                continue;
            }
            assert!((scored(&w, land, target(&w, land, &[])) - every_column(&w, land)).abs() < 1e-9, "{land:?}");
        }
    }
    fn at(b: Block, di: i32, dj: i32, dz: i32) -> Block {
        Block { pos: b.pos + IVec3::new(di, dj, dz), ..b }
    }
    /// A column of `m` k cells tall standing on the ground at (di, dj) from `land`: its top.
    fn column(w: &mut World, land: Block, di: i32, dj: i32, k: i32, m: u16) -> Block {
        let b = &w.bodies[0];
        let c = at(land, di, dj, 0);
        let z = b.first_air(b.col_height(c.face, c.pos.x, c.pos.y));
        for h in 0..k {
            w.set_block(Block { pos: IVec3::new(c.pos.x, c.pos.y, z + h), ..c }, m);
        }
        Block { pos: IVec3::new(c.pos.x, c.pos.y, z + k - 1), ..c }
    }

    /// A strike goes to the tallest thing within reach: a 12 m tower 10 m off over the ground under the leader, a
    /// player on a 20 m one over that; nothing past `REACH`.
    #[test]
    fn a_strike_picks_the_tallest_thing_in_reach() {
        let (mut w, land) = plain();
        let stone = BLOCKS.id("stone");
        let low = column(&mut w, land, -4, 0, 3, stone);
        let tower = column(&mut w, land, 10, 0, 12, stone);
        let t0 = std::time::Instant::now();
        assert_eq!(target(&w, land, &[]), Some(Hit::Cell(tower)), "the tower, not the low wall under the leader {low:?}");
        eprintln!("a target: {:.2} ms", t0.elapsed().as_secs_f64() * 1e3);
        let far = column(&mut w, land, REACH + 4, 0, 40, stone);
        assert_eq!(target(&w, land, &[]), Some(Hit::Cell(tower)), "{far:?} is out of reach");
        let high = column(&mut w, land, 0, 12, 20, stone);
        let feet = top_of(&w, high);
        assert_eq!(target(&w, land, &[feet]), Some(Hit::Player(0)), "the player on the higher tower");
        assert_eq!(target(&w, land, &[]), Some(Hit::Cell(high)));
    }

    /// A rod on the ground is grounded and takes the strikes within `ROD_K` times its height, before a taller tower
    /// beside the leader; the same rod on a wooden house, no conductor down, is not, and takes none it is not the
    /// highest for; a copper run down the house grounds it again.
    #[test]
    fn a_grounded_rod_takes_the_strikes_in_its_reach() {
        let (mut w, land) = plain();
        let rod = column(&mut w, land, 8, 0, 3, super::rod());
        assert!(grounded(&w, rod), "on the soil");
        assert!((2.5..4.0).contains(&rod_height(&w, rod)), "{}", rod_height(&w, rod));
        let tower = column(&mut w, land, -3, 0, 5, BLOCKS.id("stone"));
        assert_eq!(target(&w, land, &[]), Some(Hit::Rod { top: rod, grounded: true }), "within 12 m of a 3 m rod, past the 5 m tower {tower:?}");
        // the rod out of reach (18 m off, past 4 times its under 4 m): the tower
        let (mut w2, land2) = plain();
        column(&mut w2, land2, 18, 0, 3, super::rod());
        let tower2 = column(&mut w2, land2, -3, 0, 5, BLOCKS.id("stone"));
        assert_eq!(target(&w2, land2, &[]), Some(Hit::Cell(tower2)));
        // a rod on a wooden house: not grounded
        let (mut w3, land3) = plain();
        let roof = column(&mut w3, land3, 8, 0, 4, BLOCKS.id("planks"));
        let top = Block { pos: roof.pos + IVec3::Z, ..roof };
        w3.set_block(top, super::rod());
        assert!(!grounded(&w3, top), "on planks");
        assert_eq!(target(&w3, land3, &[]), Some(Hit::Rod { top, grounded: false }), "the house's rod is still the highest");
        // a copper run down the house's side to the soil grounds it
        let side = at(top, 1, 0, 0);
        let b = &w3.bodies[0];
        let foot = b.first_air(b.col_height(side.face, side.pos.x, side.pos.y));
        for z in foot..=top.pos.z {
            w3.set_block(Block { pos: IVec3::new(side.pos.x, side.pos.y, z), ..side }, BLOCKS.id("copper cable"));
        }
        assert!(grounded(&w3, top), "a cable down to the soil");
    }

    /// What a strike's `target` costs on the 8 km planet as baked (seed 1), 20 strikes on land: on tiles never cached,
    /// then the same again (cargo test -p engine --profile play --lib strike_cost -- --ignored --nocapture; needs the
    /// bake of seed 1, planet 12288, in saves/bakes).
    #[test]
    #[ignore]
    fn strike_cost() {
        std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
        let w = World::baked(12288, crate::bodies::moon_columns(12288), 1);
        let b = &w.bodies[0];
        let sea = b.sea.map_or(0.0, |s| b.layer_r(s));
        let lands: Vec<Block> = (0..4000)
            .map(|k| {
                let z = 1.0 - 2.0 * (k as f64 + 0.5) / 4000.0;
                let t = k as f64 * 2.4;
                DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
            })
            .filter(|d| b.height(*d) > sea + 2.0)
            .take(20)
            .map(|d| w.air_over_ground(0, d))
            .collect();
        for pass in ["cold", "warm"] {
            let mut ms: Vec<f64> = lands
                .iter()
                .map(|&l| {
                    let t = std::time::Instant::now();
                    let hit = target(&w, l, &[]);
                    let ms = t.elapsed().as_secs_f64() * 1e3;
                    if matches!(hit, Some(Hit::Cell(_))) {
                        assert!((scored(&w, l, hit) - every_column(&w, l)).abs() < 1e-9, "{l:?}: the best of every column");
                    }
                    ms
                })
                .collect();
            ms.sort_by(f64::total_cmp);
            eprintln!("{pass}: a strike's target {:.2} ms median, {:.2} ms worst", ms[ms.len() / 2], ms[ms.len() - 1]);
        }
    }
}
