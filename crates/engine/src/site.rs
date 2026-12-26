//! Even ground for a ship near a place picked on the map (ADR 0638, the developer, 2026-12-23): looked for from there outwards, a few columns at a
//! time, by the map that shows it and by the server that brings the ship down there. Both take the same ground, so both find the same place.
use crate::landing::{top, Seen, Spot, Top};
use crate::world::World;
use glam::{DVec3, IVec2};
use std::collections::HashMap;

/// How far from the place picked even ground is looked for, m, and how far apart the places looked at are.
pub const ROUND: i32 = 48;
const STEP: i32 = 2;
/// The room left round a hull, m: it comes down turned any way.
const ROOM: f64 = 1.0;
/// The places a ship scanned on its way (`Told::Scanned`) that server and map keep for each pilot, the newest.
pub const KEPT: usize = 64;
/// What a look at a new column counts for of `Search::step`'s work, one seen before being 1; a new one takes some 5 us.
pub const NEW: usize = 16;
/// The widest hull a place is looked for, as the distance from its middle, m.
pub const WIDEST: f64 = 64.0;

/// The columns a hull covers however it is turned, its farthest `reach` m from its middle: a disc, the rim first, where a slope shows soonest.
fn disc(reach: f64) -> Vec<IVec2> {
    let r = reach.clamp(0.0, WIDEST) + ROOM;
    let n = r.ceil() as i32;
    let mut all: Vec<IVec2> = (-n..=n).flat_map(|x| (-n..=n).map(move |y| IVec2::new(x, y))).filter(|c| c.as_dvec2().length() <= r).collect();
    all.sort_by_key(|c| -c.length_squared());
    all
}

/// How bad a place is to stand on, the least best. Only even ground is worth leaving water for that was `picked` itself; else any dry ground is better
/// than water, and all is better than lava.
fn bad(s: Spot, picked: bool) -> i32 {
    match s {
        Spot::Even => 0,
        Spot::Water if picked => 1,
        Spot::Uneven(n) => 1 + n,
        Spot::Water => i32::MAX - 1,
        Spot::Lava => i32::MAX,
    }
}

/// How far from its middle a hull of `dims` cells stands out sideways, however it is turned, m.
pub fn reach(dims: glam::IVec3) -> f64 {
    dims.truncate().as_dvec2().length() / 2.0
}

/// What a ship's pilot is told of landing places (`net::ToClient::Site`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Told {
    /// Where the ship flown comes down: the body, and the way there from its middle; none: under where its way ends.
    Aim(Option<(u16, [f64; 3])>),
    /// What the way to the place asked about takes, or why the ship cannot go there.
    Way([f64; 3], crate::ship::Way),
    /// The ground round the place asked about, on the world the ship is on its way to, is scanned: its ores are among the findings.
    Scanned([f64; 3]),
}

/// A look round a place on body `body` for ground even enough for a hull.
#[derive(Clone, Debug)]
pub struct Search {
    body: usize,
    /// The place picked, and the level round it, as directions from the body's middle.
    dir: DVec3,
    e: DVec3,
    f: DVec3,
    foot: Vec<IVec2>,
    /// The places still to look at, the nearest last.
    left: Vec<IVec2>,
    /// How far the look at the last of them is: columns of `foot`, and what they had.
    at: usize,
    seen: Seen,
    tops: HashMap<IVec2, Top>,
    /// The best place yet and how `bad` it is, the one picked until a better is seen; and where the ship is to stand.
    best: Option<((DVec3, Spot), i32)>,
    found: Option<(DVec3, Spot)>,
}

impl Search {
    /// Round `dir` from body `body`'s middle, for a hull that stands out `reach` m from its own.
    pub fn new(body: usize, dir: DVec3, reach: f64) -> Search {
        let dir = dir.normalize_or(DVec3::Z);
        let (e, f) = dir.any_orthonormal_pair();
        let n = ROUND / STEP;
        let mut left: Vec<IVec2> = (-n..=n).flat_map(|x| (-n..=n).map(move |y| IVec2::new(x, y) * STEP)).filter(|c| c.length_squared() <= ROUND * ROUND).collect();
        left.sort_by_key(|c| (-c.length_squared(), c.x, c.y));
        Search { body, dir, e, f, foot: disc(reach), left, at: 0, seen: Seen::default(), tops: HashMap::new(), best: None, found: None }
    }

    pub fn body(&self) -> usize {
        self.body
    }

    /// `c` metres aside from the place picked, as a direction from the body's middle.
    fn way(&self, world: &World, c: IVec2) -> DVec3 {
        (self.dir * world.bodies[self.body].radius + self.e * c.x as f64 + self.f * c.y as f64).normalize()
    }

    /// Where the ship is to stand, as a direction from the body's middle, and what the ground is there: the nearest even place; where there is none, as
    /// for a wide hull on a moon's slopes, the least uneven one. A sea picked stays picked then: the ship floats. None: still looking.
    pub fn found(&self) -> Option<(DVec3, Spot)> {
        self.found
    }

    /// Looks on for `work` (`NEW`; by count, not by the clock, so a recorded server finds the same place on the same tick), on a body whose ground is in;
    /// the answer once it has one.
    pub fn step(&mut self, world: &World, work: usize) -> Option<(DVec3, Spot)> {
        let mut done = 0;
        while self.found.is_none() {
            let Some(&c) = self.left.last() else {
                // (nothing even round here)
                self.found = Some(self.best.map_or((self.dir, Spot::Even), |b| b.0));
                break;
            };
            while self.at < self.foot.len() {
                let k = c + self.foot[self.at];
                let t = match self.tops.get(&k) {
                    Some(t) => {
                        done += 1;
                        *t
                    }
                    None => {
                        done += NEW;
                        let d = self.way(world, k);
                        let b = &world.bodies[self.body];
                        // (from over the clouds: nothing built stands higher)
                        let t = top(world, b.centre + d * (b.radius + crate::world::AMP + crate::world::BUILD_HEADROOM));
                        self.tops.insert(k, t);
                        t
                    }
                };
                self.seen.add(t);
                self.at += 1;
                // (the place picked is looked at whole: what is wrong with it is said)
                if self.at % 8 == 0 && self.best.is_some_and(|b| bad(self.seen.spot(), false) >= b.1) {
                    break;
                }
                if done > work {
                    return None;
                }
            }
            let s = std::mem::take(&mut self.seen).spot();
            let how = bad(s, self.best.is_none());
            if self.best.is_none_or(|b| how < b.1) {
                self.best = Some(((self.way(world, c), s), how));
            }
            if s == Spot::Even {
                self.found = self.best.map(|b| b.0);
            }
            self.at = 0;
            self.left.pop();
        }
        self.found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::BLOCKS;
    use crate::world::Block;
    use glam::IVec3;
    use std::time::Instant;

    /// A level floor `n` m to each side far over the ground, its middle a direction from the body's: and `at` its cells.
    fn floor(w: &mut World, n: i32) -> (DVec3, impl Fn(i32, i32, i32) -> Block) {
        let c = w.block_at(w.bodies[0].spawn_point());
        let g = w.bodies[0].first_air(w.column_height(c)) + 20;
        let at = move |x: i32, y: i32, z: i32| Block { pos: IVec3::new(c.pos.x + x, c.pos.y + y, g + z), ..c };
        for x in -n..=n {
            for y in -n..=n {
                w.set_block(at(x, y, 0), BLOCKS.id("stone"));
            }
        }
        ((w.block_centre(at(0, 0, 0)) - w.bodies[0].centre).normalize(), at)
    }

    fn look(w: &World, dir: DVec3, reach: f64) -> (DVec3, Spot) {
        Search::new(0, dir, reach).step(w, usize::MAX).expect("it looks until it knows")
    }

    /// On a level floor the place is the one picked; with a tower on it the ship stands beside the tower, as near as its hull has room; and what a
    /// search says does not hang on how much of it is done at a time.
    #[test]
    fn a_ship_stands_on_the_nearest_even_ground() {
        let mut w = World::new(12288, 256, 1);
        let (dir, at) = floor(&mut w, 20);
        let m = |d: DVec3| d.distance(dir) * w.bodies[0].radius;
        let (d, s) = look(&w, dir, 4.0);
        assert!(s == Spot::Even && m(d) < 0.01, "{s:?} {}", m(d));
        for z in 1..12 {
            w.set_block(at(1, 0, z), BLOCKS.id("stone"));
        }
        let (d, s) = look(&w, dir, 4.0);
        let m = d.distance(dir) * w.bodies[0].radius;
        assert!(s == Spot::Even && (4.0..8.0).contains(&m), "{s:?} {m}");
        let mut slow = Search::new(0, dir, 4.0);
        let mut n = 0;
        while slow.step(&w, 0).is_none() {
            n += 1;
            assert!(n < 1_000_000);
        }
        assert_eq!((slow.found(), n > 10), (Some((d, s)), true));
    }

    /// Where nothing round is even the least uneven place is taken, and what is wrong with it is said.
    #[test]
    fn a_place_without_even_ground_says_so() {
        let mut w = World::new(12288, 256, 1);
        let (dir, at) = floor(&mut w, 64);
        for x in (-64..=64).step_by(4) {
            for y in (-64..=64).step_by(4) {
                for z in 1..6 {
                    w.set_block(at(x, y, z), BLOCKS.id("stone"));
                }
            }
        }
        // (a hull as wide as the floor, which stands 20 m over the land round it)
        let (_, s) = look(&w, dir, 60.0);
        assert!(matches!(s, Spot::Uneven(n) if n >= 5), "{s:?}");
        // (as good as any other: the place picked)
        let r = w.bodies[0].radius;
        let m = |d: DVec3| d.distance(dir) * r;
        let (d, s) = look(&w, dir, 7.0);
        assert!(m(d) < 0.01 && s == Spot::Uneven(5), "{s:?} {:.1}", m(d));
        // the pillars of one half sawn off: over there it is less uneven, and there it goes
        for x in (4..=64).step_by(4) {
            for y in (-64..=64).step_by(4) {
                for z in 4..6 {
                    w.set_block(at(x, y, z), crate::blocks::AIR);
                }
            }
        }
        let (d, s) = look(&w, dir, 7.0);
        assert!(s == Spot::Uneven(3) && (6.0..16.0).contains(&m(d)), "{s:?} {:.1}", m(d));
    }

    /// Water is stayed on only where it was picked: from uneven dry ground a ship is not sent into it.
    #[test]
    fn a_shore_is_not_left_for_the_water() {
        let dry = |n| bad(Spot::Uneven(n), false);
        assert!(bad(Spot::Even, false) < bad(Spot::Water, true) && bad(Spot::Water, true) < dry(3));
        assert!(dry(40) < bad(Spot::Water, false) && bad(Spot::Water, false) < bad(Spot::Lava, true));
    }

    /// What a search costs where there is nothing to find.
    #[test]
    #[ignore = "a measurement"]
    fn cost_of_a_search() {
        let w = World::new(12288, 256, 1);
        for k in 0..12 {
            let a = k as f64;
            let dir = DVec3::new(a.cos(), a.sin(), (a * 0.7).sin()).normalize();
            let t = Instant::now();
            let mut s = Search::new(0, dir, 12.0);
            let f = s.step(&w, usize::MAX).unwrap();
            println!("{:?}, {:.0} m off, {} columns, {:.1} ms", f.1, f.0.distance(dir) * w.bodies[0].radius, s.tops.len(), t.elapsed().as_secs_f64() * 1000.0);
        }
    }
}
