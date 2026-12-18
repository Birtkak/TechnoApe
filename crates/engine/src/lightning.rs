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
    let mut seen = vec![top];
    let mut k = 0;
    while k < seen.len() && seen.len() <= GROUND_MAX {
        let c = seen[k];
        k += 1;
        for n in crate::fire::beside(w, c) {
            if seen.contains(&n) {
                continue;
            }
            // (only down and sideways: the ground is never over a conductor's top)
            if n.pos.z <= c.pos.z && earth(w, n) {
                return true;
            }
            if conducts(w.block(n)) {
                seen.push(n);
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
}

/// What the strike whose leader comes down to cell `land` (the first air over the ground there) meets: a grounded rod
/// whose reach covers it, else by the rolling sphere the highest top within `REACH` m across, of the ground, the plants,
/// what was built and the `players` (their feet, world points on land's body).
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
    // the ground and the plants, column by column
    for j in lo.y..=hi.y {
        for i in lo.x..=hi.x {
            let ground = body.first_air(body.col_height(face, i, j)) - 1;
            let z = body.col_plants(face, i, j).iter().map(|p| p.0).max().unwrap_or(ground).max(ground);
            let b = Block { body: land.body, face, pos: IVec3::new(i, j, z) };
            let p = top_of(w, b);
            if across(p) <= REACH as f64 {
                cands.push((score(p), Hit::Cell(b)));
            }
        }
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
                            rods.push(b);
                        }
                        continue;
                    }
                    cands.push((score(p), Hit::Cell(b)));
                }
            }
        }
    }
    // a grounded rod takes what comes down within its reach, the nearest first; one not grounded stands out as any top
    let mut near: Option<(f64, Block)> = None;
    for &top in &rods {
        let p = top_of(w, top);
        let g = grounded(w, top);
        let d = across(p);
        if g && d <= (ROD_K * rod_height(w, top)).min(REACH as f64) && near.is_none_or(|x| d < x.0) {
            near = Some((d, top));
        }
        cands.push((score(p), Hit::Rod { top, grounded: g }));
    }
    if let Some((_, top)) = near {
        return Some(Hit::Rod { top, grounded: true });
    }
    for (k, &feet) in players.iter().enumerate() {
        let head = feet + (feet - body.centre).normalize() * crate::phys::HEIGHT;
        if across(head) <= REACH as f64 {
            cands.push((score(head), Hit::Player(k)));
        }
    }
    // the highest first; a top dug away since (an edit of air over generation) is passed over
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));
    cands.into_iter().map(|c| c.1).find(|h| match h {
        Hit::Cell(b) => BLOCKS.solid(w.block(*b)),
        _ => true,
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
}
