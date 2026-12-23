//! Rails and the carts on them (ADR 0402). A rail's block is its shape: two ends, each a side of its cell at its floor or, at a slope's
//! high end, at its top. A rail laid turns to meet the rails beside it (`shape`). A cart is a place on a rail and a speed along it, stepped by the
//! server (`step`); a cell holds one cart at most, so what an ore cart carries is kept as a chest's, by its cell.
//! shortcut: a line ends at a face seam of the grid; every cart weighs the same.
use crate::same::Same;
use crate::blocks::BLOCKS;
use crate::edit::TURNS;
use crate::shaft::{pace, Kind, SHAFTS};
use crate::world::{Block, World};
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// The items that are carts: to ride, and to carry a chest's worth.
pub const RIDE: &str = "minecart";
pub const ORE: &str = "ore cart";
/// What a slope takes from or gives a cart, m/s2 along it: far less than a free fall, so a run of 8 m/s climbs about 7 blocks (taste default).
const SLOPE: f64 = 3.0;
/// Rolling friction, m/s2, and the share of its speed a cart loses a second.
const ROLL: f64 = 0.1;
const DRAG: f64 = 0.03;
/// A driven rail: m/s a m/s of its line's pace, the most, and how hard it pulls or, its line standing, brakes, m/s2.
const DRIVE: f64 = 4.0;
const DRIVE_MOST: f64 = 12.0;
const PULL: f64 = 6.0;
/// The fastest a cart goes.
pub const FASTEST: f64 = 16.0;
/// The fastest a cart goes on a gravity rail ([draft]): past a chord's fall through the 8 km Terra's crust.
pub const FALL_FASTEST: f64 = 200.0;
/// The gravity rail's blocks are named so ([draft]): lossless, the true pull along the way.
const GRAVITY: &str = "gravity rail";
/// The two rails that run by wire ([draft]): one pulls a cart on, as fast as a cart goes; one holds a cart in its middle and sends it on the way it
/// points when the server says so.
pub const ELECTRIC: &str = "electric rail";
pub const STATION: &str = "station rail";
/// Two carts' middles no nearer than this, m.
pub const APART: f64 = 1.1;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cart {
    pub id: u32,
    /// It carries items; else it is ridden.
    pub ore: bool,
    /// Its rail, how far along it, 0..1 from its first end, and its speed that way, m/s.
    pub at: Block,
    pub s: f64,
    pub v: f64,
    /// The player in it.
    pub rider: Option<u32>,
}

fn flat(t: usize) -> IVec3 {
    IVec3::new(TURNS[t][0], TURNS[t][1], 0)
}

/// Every rail: its block, and its two ends (a slope's high one last, with z 1; a driven rail's last is the way it points).
static RAILS: LazyLock<Vec<(u16, [IVec3; 2])>> = LazyLock::new(|| {
    let shape = |d: &crate::blocks::Def| {
        let t = d.turn as usize;
        match d.model.as_deref()? {
            "rail" | "driven rail" | "gravity rail" | ELECTRIC | STATION => Some([-flat(t), flat(t)]),
            "rail curve" => Some([flat(t), flat((t + 1) % 4)]),
            "rail slope" | "gravity rail slope" => Some([-flat(t), flat(t) + IVec3::Z]),
            _ => None,
        }
    };
    BLOCKS.placeable().filter_map(|d| Some((d.id, shape(d)?))).collect()
});

/// The two ends of rail `m`; None for any other block.
pub fn ends(m: u16) -> Option<[IVec3; 2]> {
    RAILS.iter().find(|r| r.0 == m).map(|r| r.1)
}

/// Whether `m` is a gravity rail ([draft]): a cart on it falls by the true pull along its way, losing nothing; it turns only to
/// gravity rails (straight, or up a block).
pub fn lossless(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.name.starts_with(GRAVITY))
}

/// Whether `m` is a driven rail, by a shaft or by wire: it keeps its shape.
pub fn driven(m: u16) -> bool {
    SHAFTS.of(m).is_some_and(|p| p.kind == Kind::Rail) || wired(m)
}

/// Whether `m` runs by wire: an electric rail or a station rail.
pub fn wired(m: u16) -> bool {
    BLOCKS.get(m).and_then(|d| d.model.as_deref()).is_some_and(|n| n == ELECTRIC || n == STATION)
}

/// Whether `m` is a station rail.
pub fn station(m: u16) -> bool {
    BLOCKS.get(m).and_then(|d| d.model.as_deref()) == Some(STATION)
}

/// The rail that goes on from end `e` of the one at `b`, and which of its ends meets it.
fn next(world: &World, b: Block, e: IVec3) -> Option<(Block, usize)> {
    let n = world.bodies[b.body as usize].n;
    [b.pos + e, b.pos + e - IVec3::Z].into_iter().find_map(|pos| {
        let c = Block { pos, ..b };
        if !(0..n).contains(&pos.x) || !(0..n).contains(&pos.y) || pos.z < 0 {
            return None;
        }
        let k = ends(world.block(c))?.iter().position(|o| (o.x, o.y) == (-e.x, -e.y) && pos.z + o.z == b.pos.z + e.z)?;
        Some((c, k))
    })
}

/// The ends of the rail at `b` that meet another.
fn met(world: &World, b: Block) -> Vec<IVec3> {
    ends(world.block(b)).into_iter().flatten().filter(|e| next(world, b, *e).is_some()).collect()
}

/// The block the rail at `b` is when it meets the rails beside it: the ends that meet one kept, then the sides where a rail has an end to give,
/// straight on before a curve; a rail alone as it lies. Only a straight rail climbs.
pub fn shape(world: &World, b: Block) -> u16 {
    let m = world.block(b);
    if ends(m).is_none() || driven(m) {
        return m;
    }
    let mut to = met(world, b);
    if to.len() == 2 {
        return m;
    }
    for t in 0..4 {
        let d = flat(t);
        if to.iter().any(|e| (e.x, e.y) == (d.x, d.y)) {
            continue;
        }
        let gives = |dz: i32| {
            let c = Block { pos: b.pos + d + IVec3::Z * dz, ..b };
            let Some(theirs) = ends(world.block(c)) else { return false };
            // it has the end already, at the height of ours; or it can turn to: one end at most in use, and a slope only straight on
            let ready = theirs.iter().any(|o| (o.x, o.y) == (-d.x, -d.y) && dz + o.z == dz.max(0));
            let used = met(world, c);
            let turns = match used[..] {
                [] => true,
                [o] => (o.x, o.y) == (d.x, d.y) || o.z == 0 && dz >= 0,
                _ => false,
            };
            ready || !driven(world.block(c)) && turns
        };
        if let Some(dz) = [0, 1, -1].into_iter().find(|dz| gives(*dz)) {
            to.push(d + IVec3::Z * dz.max(0));
        }
    }
    let Some(&a) = to.first() else { return m };
    let opposite = |e: &&IVec3| (e.x, e.y) == (-a.x, -a.y);
    let z = to[1..].iter().find(opposite).or(to[1..].iter().find(|e| a.z == 0 && e.z == 0)).copied().unwrap_or(IVec3::new(-a.x, -a.y, 0));
    // (a peak, both ends high, is a slope to the first)
    let z = if a.z == 1 { IVec3::new(z.x, z.y, 0) } else { z };
    let same = |e: &[IVec3; 2]| *e == [a, z] || *e == [z, a];
    RAILS.iter().find(|r| !driven(r.0) && lossless(r.0) == lossless(m) && same(&r.1)).map_or(m, |r| r.0)
}

/// What an edit of `changed` does to the rails there and beside them: each one's new block, to be set in order.
pub fn settle(world: &mut World, changed: &[(Block, u16)]) -> Vec<(Block, u16)> {
    let laid: Vec<Block> = changed.iter().filter(|c| ends(c.1).is_some() && world.block(c.0) == c.1).map(|c| c.0).collect();
    let mut out = Vec::new();
    for b in laid {
        let beside = [0, 1, -1].into_iter().flat_map(|dz| (0..4).map(move |t| Block { pos: b.pos + flat(t) + IVec3::Z * dz, ..b }));
        for c in std::iter::once(b).chain(beside) {
            let (was, now) = (world.block(c), shape(world, c));
            if was != now {
                world.set_block(c, now);
                out.push((c, now));
            }
        }
    }
    out
}

/// How long the track of ends `e` is, m.
fn length(e: [IVec3; 2]) -> f64 {
    match e {
        [a, b] if a.z + b.z > 0 => std::f64::consts::SQRT_2,
        [a, b] if (a.x, a.y) == (-b.x, -b.y) => 1.0,
        _ => std::f64::consts::FRAC_PI_4,
    }
}

/// The point `s` (0..1) along the rail at `b`, on its cell's floor, and the unit way along it there; None off the rails.
pub fn place(world: &World, b: Block, s: f64) -> Option<(DVec3, DVec3)> {
    let [a, z] = ends(world.block(b))?.map(|e| e.as_dvec3() * DVec3::new(0.5, 0.5, 1.0));
    let body = &world.bodies[b.body as usize];
    let at = |s: f64| {
        // (a curve is a quarter circle about the corner between its ends)
        let g = if a.dot(z).abs() < 1e-9 && a.z + z.z == 0.0 {
            let (sin, cos) = (s * std::f64::consts::FRAC_PI_2).sin_cos_same();
            (a + z) - z * cos - a * sin
        } else {
            a.lerp(z, s)
        };
        let g = b.pos.as_dvec3() + DVec3::new(0.5, 0.5, 0.0) + g;
        body.centre + body.dir(b.face as usize, g.x, g.y) * body.layer_r(g.z)
    };
    Some((at(s), (at(s + 0.01) - at(s - 0.01)).normalize_or_zero()))
}

/// The feet of who rides a cart at `p` (`place`).
pub fn seat(world: &World, p: DVec3) -> DVec3 {
    p + crate::phys::up(world, p) * 0.35
}

/// `v` brought towards `to` by at most `by`.
pub fn towards(v: f64, to: f64, by: f64) -> f64 {
    v + (to - v).clamp(-by, by)
}

/// The first other cart along the track from cart i's place, towards its rail's last end (`k` 1) or its first, within `APART`: which it is, how far
/// along, m, and the sign its speed has when it goes that way.
fn ahead(world: &World, carts: &[Cart], i: usize, mut k: usize) -> Option<(usize, f64, f64)> {
    let mut b = carts[i].at;
    let mut e = ends(world.block(b))?;
    let mut far = length(e) * if k == 1 { 1.0 - carts[i].s } else { carts[i].s };
    while far < APART {
        let (c, met) = next(world, b, e[k])?;
        (b, e, k) = (c, ends(world.block(c))?, 1 - met);
        if let Some(j) = carts.iter().enumerate().position(|(j, o)| j != i && o.at == b) {
            far += length(e) * (carts[j].s - met as f64).abs();
            return (far < APART).then_some((j, far, if met == 0 { 1.0 } else { -1.0 }));
        }
        far += length(e);
    }
    None
}

/// Whether a cart put on the middle of the rail at `b` has room: none on it nor within `APART` along the track.
pub fn room(world: &World, carts: &[Cart], b: Block) -> bool {
    let mut all = carts.to_vec();
    all.push(Cart { id: 0, ore: false, at: b, s: 0.5, v: 0.0, rider: None });
    carts.iter().all(|c| c.at != b) && (0..2).all(|k| ahead(world, &all, carts.len(), k).is_none())
}

/// Every cart `dt` seconds on: slopes, friction, driven rails, what stands in its way. One whose rail is gone stays where it was (the server takes
/// it off). `pull`: the speed the wired rail at a block pulls the cart of an id to, m/s; None: it holds that cart in its middle.
pub fn step(world: &World, carts: &mut [Cart], dt: f64, pull: impl Fn(Block, u32) -> Option<f64>) {
    for i in 0..carts.len() {
        let mut c = carts[i];
        // (a body whose ground is not in yet reads as air: its carts wait for it rather than stop dead)
        if !world.loaded(c.at.body as usize) {
            continue;
        }
        let m = world.block(c.at);
        let Some(mut e) = ends(m) else { continue };
        if lossless(m) {
            // the true pull along the way, all of it kept
            if let Some((p, way)) = place(world, c.at, c.s) {
                c.v += world.gravity(p).dot(way) * dt;
            }
            c.v = c.v.clamp(-FALL_FASTEST, FALL_FASTEST);
        } else if wired(m) {
            c.v = match pull(c.at, c.id) {
                Some(to) => towards(c.v, if c.v < -0.05 { -to } else { to }, PULL * dt),
                // (to its middle, at a walk at least; the way on below stops it there)
                None if (c.s - 0.5).abs() < 1e-6 => 0.0,
                None => (0.5 - c.s).signum() * c.v.abs().max(1.0),
            };
        } else if driven(m) {
            let to = world.turning.get(&c.at).map_or(0.0, |l| (DRIVE * pace(*l)).min(DRIVE_MOST));
            // on the way it goes; from rest, the way it points
            c.v = towards(c.v, if c.v < -0.05 { -to } else { to }, PULL * dt);
        } else {
            c.v -= e[1].z as f64 * SLOPE * dt;
            c.v = towards(c.v * (1.0 - DRAG * dt), 0.0, if e[1].z == 0 { ROLL * dt } else { 0.0 });
        }
        if !lossless(m) {
            c.v = c.v.clamp(-FASTEST, FASTEST);
        }
        // a cart ahead and slower takes its speed, and gives its own
        if c.v != 0.0 {
            if let Some((j, _, way)) = ahead(world, carts, i, (c.v > 0.0) as usize) {
                let (mine, its) = (c.v.abs(), carts[j].v * way);
                if mine > its {
                    carts[j].v = 0.9 * mine * way;
                    c.v = its * c.v.signum();
                }
            }
        }
        let mut go = c.v * dt;
        while go != 0.0 {
            let (long, k) = (length(e), (go > 0.0) as usize);
            let s = c.s + go / long;
            if (c.s - 0.5) * go < 0.0 && (s - 0.5) * go >= 0.0 && wired(world.block(c.at)) && pull(c.at, c.id).is_none() {
                (c.s, c.v) = (0.5, 0.0);
                break;
            }
            let rail = next(world, c.at, e[k]);
            let held = rail.and_then(|(b, met)| carts.iter().enumerate().find(|(j, o)| *j != i && o.at == b).map(|(_, o)| if met == 0 { o.v } else { -o.v }));
            let on = rail.filter(|_| held.is_none());
            if on.is_none() && (s - 0.5) * go > 0.0 {
                // the last rail: it stops in its middle; before a cart in the next cell, at that cell's edge and no faster than it
                (c.s, c.v) = match held {
                    None => (0.5, 0.0),
                    Some(_) if (0.0..=1.0).contains(&s) => (s, c.v),
                    Some(its) => (s.clamp(0.0, 1.0), its.clamp(0.0, c.v.abs()) * go.signum()),
                };
                break;
            }
            if (0.0..=1.0).contains(&s) {
                c.s = s;
                break;
            }
            let Some((b, k)) = on else { break };
            let over = if s > 1.0 { s - 1.0 } else { -s } * long;
            (c.at, c.s) = (b, k as f64);
            let way = if k == 0 { 1.0 } else { -1.0 };
            (go, c.v) = (over * way, c.v.abs() * way);
            e = ends(world.block(b)).expect("a rail goes on into a rail");
        }
        carts[i] = c;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cell some blocks over the ground of a small world, and the cell `(i, j, z)` from it.
    fn world() -> (World, impl Fn(i32, i32, i32) -> Block) {
        let w = World::new(512, 32, 5);
        let g = w.air_over_ground(0, DVec3::new(0.3, 0.5, 0.8).normalize());
        (w, move |i, j, z| Block { pos: g.pos + IVec3::new(i, j, z + 12), ..g })
    }

    fn lay(w: &mut World, cells: &[Block]) {
        for &b in cells {
            w.set_block(b, BLOCKS.id("rail"));
            settle(w, &[(b, BLOCKS.id("rail"))]);
        }
    }

    fn cart(id: u32, at: Block, v: f64) -> Cart {
        Cart { id, ore: false, at, s: 0.5, v, rider: None }
    }

    /// Rails laid one after another, in any order, meet: straight both ways, round a ring's corners, up a step and down again; a third beside a line that
    /// is whole changes nothing of it.
    #[test]
    fn rails_laid_meet_their_neighbours() {
        let name = |w: &World, b: Block| BLOCKS.get(w.block(b)).unwrap().name.clone();
        let ring = [(0, 0), (1, 0), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (0, 1)];
        for shift in 0..8 {
            for back in [false, true] {
                let (mut w, at) = world();
                let mut cells: Vec<Block> = (0..8).map(|k| ring[(k + shift) % 8]).map(|(i, j)| at(i, j, 0)).collect();
                if back {
                    cells.reverse();
                }
                lay(&mut w, &cells);
                for &c in &cells {
                    assert_eq!(met(&w, c).len(), 2, "{shift} {back} {}", name(&w, c));
                }
                assert_eq!(cells.iter().filter(|c| name(&w, **c).starts_with("rail curve")).count(), 4);
                // beside the middle of a side
                let was: Vec<u16> = cells.iter().map(|c| w.block(*c)).collect();
                lay(&mut w, &[at(1, -1, 0)]);
                assert_eq!(cells.iter().map(|c| w.block(*c)).collect::<Vec<_>>(), was);
                // outside each corner, both ways
                for (i, j) in [(-1, 0), (0, -1), (3, 0), (2, -1), (3, 2), (2, 3), (-1, 2), (0, 3)] {
                    lay(&mut w, &[at(i, j, 0)]);
                    assert_eq!(cells.iter().map(|c| w.block(*c)).collect::<Vec<_>>(), was, "{i} {j}");
                }
            }
        }
        for t in 0..4 {
            let (mut w, at) = world();
            let d = flat(t);
            let hill: Vec<Block> = [0, 0, 1, 2, 2, 1, 0].iter().enumerate().map(|(k, z)| at(d.x * k as i32, d.y * k as i32, *z)).collect();
            lay(&mut w, &hill);
            let slopes = hill.iter().filter(|c| name(&w, **c).starts_with("rail slope")).count();
            assert_eq!(slopes, 4, "{t}: {:?}", hill.iter().map(|c| name(&w, *c)).collect::<Vec<_>>());
            assert!(hill[1..6].iter().all(|c| met(&w, *c).len() == 2));
            let up = hill.iter().map(|c| place(&w, *c, 0.5).unwrap());
            assert!(up.clone().zip(up.skip(1)).all(|(a, b)| (0.9..1.6).contains(&a.0.distance(b.0))), "one track, unbroken");
        }
    }

    /// A cart let go on a ring goes round it with no jump and slows by friction; on a hill it rolls down and up the other side, and comes to rest; at a
    /// line's end it stops on the last rail.
    #[test]
    fn a_cart_follows_the_track() {
        let (mut w, at) = world();
        let ring = [(0, 0), (1, 0), (2, 0), (3, 0), (3, 1), (3, 2), (2, 2), (1, 2), (0, 2), (0, 1)].map(|(i, j)| at(i, j, 0));
        lay(&mut w, &ring);
        let mut c = [cart(1, ring[1], 5.0)];
        let (mut seen, mut p) = (std::collections::HashSet::new(), place(&w, c[0].at, 0.5).unwrap().0);
        for _ in 0..100 {
            let v = c[0].v.abs();
            step(&w, &mut c, 0.05, |_, _| None);
            let q = place(&w, c[0].at, c[0].s).unwrap().0;
            assert!(q.distance(p) < v * 0.05 * 1.1 + 1e-6 && c[0].v.abs() < v, "{} at {v}", q.distance(p));
            (p, _) = (q, seen.insert(c[0].at));
        }
        assert_eq!(seen.len(), ring.len());
        let valley: Vec<Block> = [3, 2, 1, 0, 0, 0, 1, 2, 3, 3].iter().enumerate().map(|(k, z)| at(k as i32, 8, *z)).collect();
        lay(&mut w, &valley);
        let mut c = [cart(1, valley[1], 0.0)];
        let mut far = 0;
        for _ in 0..4000 {
            step(&w, &mut c, 0.05, |_, _| None);
            far = far.max(c[0].at.pos.x - valley[0].pos.x);
        }
        assert!((6..9).contains(&far), "up the other side to {far}");
        assert!(c[0].v.abs() < 0.3 && c[0].at.pos.z == valley[4].pos.z, "{c:?}");
        let mut c = [cart(1, valley[8], 6.0)];
        (0..40).for_each(|_| step(&w, &mut c, 0.05, |_, _| None));
        assert_eq!((c[0].at, c[0].s, c[0].v), (valley[9], 0.5, 0.0));
    }

    /// A driven rail starts a cart the way it points and speeds one up on the way it goes while its line turns, and stops it when the line stands.
    #[test]
    fn a_driven_rail_pulls_and_brakes() {
        for t in 0..4 {
            let (mut w, at) = world();
            let d = flat(t);
            let line: Vec<Block> = (0..30).map(|k| at(d.x * k, d.y * k, 0)).collect();
            let m = BLOCKS.placeable().find(|b| driven(b.id) && b.turn as usize == t).unwrap().id;
            w.set_block(line[0], m);
            w.set_block(line[1], m);
            lay(&mut w, &line[2..]);
            let mut c = [cart(1, line[0], 0.0)];
            (0..20).for_each(|_| step(&w, &mut c, 0.05, |_, _| None));
            assert_eq!((c[0].at, c[0].v), (line[0], 0.0), "stands with its line");
            line[..2].iter().for_each(|b| drop(w.turning.insert(*b, crate::shaft::LEVEL1)));
            (0..60).for_each(|_| step(&w, &mut c, 0.05, |_, _| None));
            assert!((2.5..4.5).contains(&c[0].v.abs()) && c[0].at.pos != line[0].pos, "{t}: {c:?}");
            w.turning.clear();
            let mut c = [cart(1, line[4], -3.0 * (ends(w.block(line[4])).unwrap()[1] - IVec3::ZERO).dot(d) as f64)];
            (0..100).for_each(|_| step(&w, &mut c, 0.05, |_, _| None));
            assert!(c[0].v == 0.0 && driven(w.block(c[0].at)), "{t}: braked: {c:?}");
        }
    }

    /// By wire ([draft]): a station stops the fastest cart in its middle, from either side, and sends it on the way it points when it is let go; an
    /// electric rail pulls it on, and brakes it with its power off.
    #[test]
    fn a_station_holds_a_cart_and_an_electric_rail_pulls_it() {
        for t in 0..4 {
            let (mut w, at) = world();
            let d = flat(t);
            let line: Vec<Block> = (0..30).map(|k| at(d.x * k, d.y * k, 0)).collect();
            let by = |n: &str| BLOCKS.placeable().find(|b| b.model.as_deref() == Some(n) && b.turn as usize == t).unwrap().id;
            let (stop, pulls) = (by(STATION), by(ELECTRIC));
            assert!(driven(stop) && driven(pulls) && station(stop) && !station(pulls));
            w.set_block(line[10], stop);
            w.set_block(line[11], pulls);
            lay(&mut w, &line[..10]);
            lay(&mut w, &line[12..]);
            // (the plain rails' own ways, against the line's)
            let way = |w: &World, b: Block| ends(w.block(b)).unwrap()[1].dot(d) as f64;
            for (from, v) in [(4, FASTEST), (16, -FASTEST), (7, 1.5)] {
                let mut c = [cart(1, line[from], v * way(&w, line[from]))];
                (0..80).for_each(|_| step(&w, &mut c, 0.05, |b, _| (b == line[11]).then_some(12.0)));
                assert_eq!((c[0].at, c[0].s, c[0].v), (line[10], 0.5, 0.0), "{t} from {from}");
                (0..15).for_each(|_| step(&w, &mut c, 0.05, |_, _| Some(12.0)));
                assert!(line[11..].contains(&c[0].at) && c[0].v.abs() > 3.0, "{t}: sent on: {c:?}");
            }
            let mut c = [cart(1, line[8], 3.0 * way(&w, line[8]))];
            (0..80).for_each(|_| step(&w, &mut c, 0.05, |b, _| Some(if b == line[10] { 3.0 } else { 0.0 })));
            assert!(c[0].v == 0.0 && c[0].at == line[11], "{t}: {c:?}");
        }
    }

    /// A cart passes one that stands on the track beside its own, neither the slower for it; a train of two at one speed rolls on together,
    /// whichever of them is stepped first.
    #[test]
    fn carts_meet_only_on_their_own_track() {
        let (mut w, at) = world();
        let tracks = [0, 1].map(|j| (0..30).map(|i| at(i, j, 0)).collect::<Vec<_>>());
        tracks.iter().for_each(|t| lay(&mut w, t));
        let way = |w: &World, b: Block| ends(w.block(b)).unwrap()[1].x as f64;
        let mut c = [cart(1, tracks[0][2], 5.0 * way(&w, tracks[0][2])), cart(2, tracks[1][8], 0.0)];
        let mut alone = [c[0]];
        for _ in 0..60 {
            step(&w, &mut c, 0.05, |_, _| None);
            step(&w, &mut alone, 0.05, |_, _| None);
        }
        assert_eq!((c[0], c[1].v), (alone[0], 0.0));
        for (first, second) in [(2, 3), (3, 2)] {
            let mut c = [first, second].map(|k| Cart { s: if k == 2 { 0.45 } else { 0.6 }, ..cart(k as u32, tracks[0][k], 3.0 * way(&w, tracks[0][k])) });
            (0..60).for_each(|_| step(&w, &mut c, 0.05, |_, _| None));
            assert!(c.iter().all(|c| c.v.abs() > 2.0), "{first}: {c:?}");
        }
    }

    /// The gravity train ([draft]): a gravity rail along a straight tunnel between two ground points (a chord, stepped
    /// to the layers): a cart let go falls by the true pull and coasts near the other end, in about a bead's time on
    /// that chord (near pi sqrt(R / g)); plain rail brakes it to a stop.
    #[test]
    fn a_cart_falls_through_a_chord_to_the_far_end() {
        let mut w = World::new(768, 32, 5);
        let body = w.bodies[0].clone();
        let (face, j, n) = (0usize, body.n / 2, body.n);
        let (i0, i1) = (n / 2 - 150, n / 2 + 150);
        let ground = |i: i32| body.centre + body.dir(face, i as f64 + 0.5, j as f64 + 0.5) * body.radius;
        let (a, b) = (ground(i0), ground(i1));
        // each column's cell where the straight line from a to b crosses it
        let cell = |w: &World, i: i32| {
            let d = body.dir(face, i as f64 + 0.5, j as f64 + 0.5);
            // the ray from the centre along d meets the line a + (b - a) t
            let (u, v) = (b - a, a - body.centre);
            let t = (v.cross(d)).dot(d.cross(u)) / d.cross(u).length_squared();
            let z = w.block_at(a + u * t).pos.z;
            Block { body: 0, face: face as u8, pos: IVec3::new(i, j, z) }
        };
        let line: Vec<Block> = (i0..=i1).map(|i| cell(&w, i)).collect();
        assert!(line.windows(2).all(|p| (p[0].pos.z - p[1].pos.z).abs() <= 1), "a step a column at most");
        let deep = line.iter().map(|c| line[0].pos.z - c.pos.z).max().unwrap();
        let reference = chord_time(&w, a, b);
        let ball = std::f64::consts::PI * (body.radius / w.gravity(a).length()).sqrt();
        for (rail, lossless) in [("gravity rail", true), ("rail", false)] {
            for c in &line {
                w.set_block(*c, BLOCKS.id(rail));
            }
            let laid: Vec<(Block, u16)> = line.iter().map(|c| (*c, BLOCKS.id(rail))).collect();
            settle(&mut w, &laid);
            assert!(line.iter().all(|c| ends(w.block(*c)).is_some() && BLOCKS.get(w.block(*c)).unwrap().name.starts_with(rail)), "{rail} kept its kind");
            // let go on the first step down
            let first = line.iter().position(|c| ends(w.block(*c)).unwrap()[1].z == 1).unwrap();
            let mut c = [cart(1, line[first], 0.0)];
            // (a cart's speed is signed by each rail's own way: how far along the line it came tells where it turned)
            let (mut t, mut far, mut turned) = (0.0, 0usize, 0.0);
            while t < 1.5 * reference {
                step(&w, &mut c, 0.05, |_, _| None);
                t += 0.05;
                let at = line.iter().position(|b| *b == c[0].at).unwrap();
                if at > far {
                    (far, turned) = (at, t);
                }
            }
            let from_end = (line.len() - 1 - far) as f64;
            println!("{rail}: chord {} m, {deep} m deep, R {:.0} m; reached {from_end} m from the far end in {turned:.2} s; the bead {reference:.2} s, a uniform ball {ball:.2} s", line.len(), body.radius);
            if lossless {
                assert!(from_end <= 0.06 * line.len() as f64, "near the far end: {from_end} m short");
                assert!((turned - reference).abs() < 0.08 * reference, "{turned} s against {reference} s");
            } else {
                assert!(from_end > 0.25 * line.len() as f64, "plain rail brakes it: {from_end}");
            }
        }
    }

    /// The time a bead slides without friction along the straight line from `a` to `b` from rest, in the world's own gravity.
    fn chord_time(w: &World, a: DVec3, b: DVec3) -> f64 {
        let (u, l) = ((b - a).normalize(), a.distance(b));
        let (mut x, mut v, mut t, dt) = (1e-3, 0.0, 0.0, 1e-3);
        while x < l && v >= 0.0 {
            v += w.gravity(a + u * x).dot(u) * dt;
            x += v * dt;
            t += dt;
        }
        t
    }

    /// Carts never share a cell nor pass: one run into three at a line's end stops behind them.
    #[test]
    fn carts_push_and_never_share_a_cell() {
        let (mut w, at) = world();
        let line: Vec<Block> = [3, 2, 1, 0, 0, 0, 0, 0, 0].iter().enumerate().map(|(k, z)| at(k as i32, 0, *z)).collect();
        lay(&mut w, &line);
        let mut c: Vec<Cart> = [0, 1, 2, 4, 6].iter().enumerate().map(|(k, n)| cart(k as u32, line[*n], 0.0)).collect();
        for _ in 0..1200 {
            step(&w, &mut c, 0.05, |_, _| None);
            let cells: std::collections::HashSet<Block> = c.iter().map(|c| c.at).collect();
            assert_eq!(cells.len(), c.len(), "{c:?}");
        }
        assert!(c.windows(2).all(|p| p[0].at.pos.x < p[1].at.pos.x), "none passed: {c:?}");
        assert!(c[4].at.pos.x > line[6].pos.x, "the last was pushed on");
    }
}
