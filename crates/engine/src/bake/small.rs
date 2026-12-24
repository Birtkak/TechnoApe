//! Six small moons that were hills of noise before `world::LANDMARKS`, each after what the probes saw there (Voyager 2, Galileo,
//! Cassini), on the tools of `super::outer`; every measure is a share of the moon's radius, so a small home's are the same moons:
//! - **Amalthea**: the reddest thing in the solar system, twice as long as it is thick, its long end to Jupiter; two craters half
//!   as wide as itself (Pan and Gaea), and pale streaks down two mountain ridges (Ida and Lyctos);
//! - **Hyperion**: a sponge: pits wall to wall, steep, their floors dark with what slid down, their rims sharp and pale, and
//!   one side knocked off by a crater nearly as wide as itself;
//! - **Phoebe**: a dark stray from the outer dark, its craters' walls banded and streaked with the clean ice under its soot;
//! - **Puck**: a dark round ball with three great craters, and pale blue dust from Uranus's outer ring on the side that flies ahead;
//! - **Proteus**: as big as a world can be without its own weight pulling it round: flat faces that meet in edges, and one
//!   crater (Pharos) with a dome in it;
//! - **Nereid**: nobody has seen it near by. It is pale, and its long orbit takes it from close to Neptune to far away and back:
//!   here that has cracked it all over like an old glaze (a guess, not a photograph).
//!
//! None but Puck is round, and their relief is their shape.
use super::crusts::{Crust, Order};
use super::luna;
use super::outer::{at, smooth, Line, Work};
use super::Map;
use crate::same::Same;
use fastnoise_lite::{CellularDistanceFunction, CellularReturnType, FastNoiseLite, NoiseType};
use glam::DVec3;
use std::f64::consts::{PI, TAU};

const fn one(_: usize) -> usize {
    0
}

pub const AMALTHEA: Crust = Crust {
    name: "amalthea",
    body: "Amalthea",
    version: 661,
    kinds: &[("amalthea red ground", [132, 62, 42]), ("amalthea bright streak", [214, 196, 140]), ("amalthea crater floor", [92, 46, 34])],
    provinces: &[("amalthea rubble", [130.0, 70.0, 50.0])],
    province: one,
    bake: amalthea,
};
pub const HYPERION: Crust = Crust {
    name: "hyperion",
    body: "Hyperion",
    version: 771,
    kinds: &[("hyperion pit wall", [186, 158, 122]), ("hyperion pit floor", [74, 58, 46]), ("hyperion rim", [226, 212, 190])],
    provinces: &[("hyperion sponge", [190.0, 160.0, 125.0])],
    province: one,
    bake: hyperion,
};
pub const PHOEBE: Crust = Crust {
    name: "phoebe",
    body: "Phoebe",
    version: 781,
    kinds: &[("phoebe soot", [70, 66, 63]), ("phoebe bared ice", [208, 218, 226]), ("phoebe slide", [118, 112, 108])],
    provinces: &[("phoebe crust", [80.0, 76.0, 72.0])],
    province: one,
    bake: phoebe,
};
pub const PUCK: Crust = Crust {
    name: "puck",
    body: "Puck",
    version: 861,
    kinds: &[("puck dark ground", [78, 76, 78]), ("puck ring dust", [128, 160, 186]), ("puck crater ice", [204, 214, 222])],
    provinces: &[("puck ice", [90.0, 90.0, 96.0])],
    province: one,
    bake: puck,
};
pub const PROTEUS: Crust = Crust {
    name: "proteus",
    body: "Proteus",
    version: 871,
    kinds: &[("proteus face", [90, 86, 82]), ("proteus edge", [186, 192, 200]), ("pharos floor", [122, 116, 110])],
    provinces: &[("proteus ice", [95.0, 90.0, 86.0])],
    province: one,
    bake: proteus,
};
pub const NEREID: Crust = Crust {
    name: "nereid",
    body: "Nereid",
    version: 881,
    kinds: &[("nereid plate", [172, 172, 174]), ("nereid crack", [104, 160, 190]), ("nereid hoar", [228, 232, 236])],
    provinces: &[("nereid ice", [170.0, 172.0, 178.0])],
    province: one,
    bake: nereid,
};


/// How far the surface of an egg with half axes `a` stands over a ball's at `d`, over the radius.
fn egg(a: DVec3, d: DVec3) -> f64 {
    1.0 / (d / a).length() - 1.0
}

/// Cells `wide` metres across; how far to the nearest middle, or (`rim`) to the nearest border: 0 on it, about 1 far from it.
fn cells(seed: i32, wide: f64, rim: bool) -> impl Fn(DVec3) -> f64 {
    let mut n: FastNoiseLite = luna::noise(seed, 0x521, (1.0 / wide) as f32, 1);
    n.set_noise_type(Some(NoiseType::Cellular));
    n.set_fractal_type(None);
    n.set_cellular_distance_function(Some(CellularDistanceFunction::Euclidean));
    n.set_cellular_return_type(Some(if rim { CellularReturnType::Distance2Sub } else { CellularReturnType::Distance }));
    move |p| at(&n, p) + 1.0
}

/// A steep crater wide for its moon.
struct Bowl {
    c: DVec3,
    /// To its rim, rad.
    half: f64,
    /// Its floor under the ground round it and its rim over that, over the radius; how much of its width is flat floor.
    deep: f64,
    rim: f64,
    floor: f64,
}

impl Bowl {
    /// How far out of its middle `a` rad is, 1 at the rim, ragged by `bend` (-1 to 1).
    fn x(&self, a: f64, bend: f64) -> f64 {
        a / self.half * (1.0 + 0.07 * bend)
    }
    /// What it adds to the ground at `x`, over the radius.
    fn cut(&self, x: f64) -> f64 {
        -self.deep * (1.0 - smooth(self.floor, 1.0, x)) + self.rim * smooth(0.82, 1.0, x) * smooth(1.7, 1.0, x)
    }
}

/// A place to come down on where a ship looks for one (`luna::spawn`): the ground round +Y levelled to its mean, softly.
fn landing(w: &mut Work, half: f64) {
    let (mut sum, mut n) = (0.0f64, 0.0f64);
    w.near(DVec3::Y, 0.6 * half, |_, _, h, _| {
        sum += *h as f64;
        n += 1.0;
    });
    let level = sum / n.max(1.0);
    w.near(DVec3::Y, half, |_, a, h, _| {
        let t = 0.9 * smooth(half, 0.55 * half, a);
        *h = (*h as f64 * (1.0 - t) + level * t) as f32;
    });
}

fn amalthea(o: &Order) -> Map {
    const STREAK: u8 = 1;
    const FLOOR: u8 = 2;
    let mut w = Work::new(o, AMALTHEA.version, 0.3 * o.n as f64 / 1.447, 0.05 * o.n as f64 / 1.447);
    let r = w.r;
    let (bend, streak) = (luna::noise(o.seed, 0x621, (4.0 / r) as f32, 3), luna::noise(o.seed, 0x622, (9.0 / r) as f32, 2));
    w.each(|d, h, _| *h += (r * egg(DVec3::new(1.5, 0.92, 0.8), d)) as f32);
    w.craters(1.1 * o.age, (5.0, 0.3), 0.0, 0.0, None);
    for (c, half, deep) in [(DVec3::new(-0.35, 0.72, 0.6), 0.52, 0.2), (DVec3::new(-0.1, -0.3, -0.95), 0.46, 0.26)] {
        let b = Bowl { c: c.normalize(), half, deep, rim: 0.04, floor: 0.3 };
        w.near(b.c, 1.7 * half, |d, a, h, k| {
            let x = b.x(a, at(&bend, d * r));
            *h += (r * b.cut(x)) as f32;
            if x < 0.62 {
                *k = FLOOR;
            }
        });
    }
    // the ridges, sharp-crested, and what is bright on them: on the crest, and in streaks down from it
    for (from, to) in [(DVec3::new(0.75, 0.55, 0.45), DVec3::new(-0.3, 0.98, -0.3)), (DVec3::new(0.7, -0.7, 0.35), DVec3::new(-0.5, -0.75, 0.2))] {
        let (from, to) = (from.normalize(), to.normalize());
        let line = Line::new(from, to, from.dot(to).clamp(-1.0, 1.0).acos_same());
        w.each(|d, h, k| {
            let Some((side, along)) = line.at(d, 0.5) else { return };
            let p = d * r;
            let ends = smooth(0.0, 0.15, along) * smooth(1.0, 0.85, along);
            let u = (side + 0.05 * at(&bend, p)).abs() / 0.24;
            *h += (0.13 * r * ends * (1.0 - u).max(0.0).powf_same(1.4) * (1.0 + 0.4 * at(&streak, p))) as f32;
            // (streaks run down the slope: long across the ridge, narrow along it)
            let run = at(&streak, DVec3::new(along * line.len * r * 2.2, 40.0, side * r * 0.25));
            if u < ends * (0.16 + 0.85 * (run + 0.1).max(0.0)) {
                *k = STREAK;
            }
        });
    }
    w.finish(AMALTHEA.version)
}

fn hyperion(o: &Order) -> Map {
    const FLOOR: u8 = 1;
    const RIM: u8 = 2;
    let mut w = Work::new(o, HYPERION.version, 0.3 * o.n as f64 / 1.447, 0.02 * o.n as f64 / 1.447);
    let r = w.r;
    let bend = luna::noise(o.seed, 0x631, (5.0 / r) as f32, 3);
    // the side that is gone: a crater so wide that it is most of that side's shape
    let b = Bowl { c: DVec3::new(0.45, -0.75, 0.48).normalize(), half: 0.8, deep: 0.17, rim: 0.05, floor: 0.35 };
    w.each(|d, h, _| {
        let x = b.x(d.dot(b.c).clamp(-1.0, 1.0).acos_same(), at(&bend, d * r));
        *h += (r * (egg(DVec3::new(1.26, 0.98, 0.8), d) + b.cut(x))) as f32;
    });
    // the pits, wall to wall, wide ones and between their rims small ones
    let wide = 0.165 * r;
    let (edge, mid) = (cells(o.seed, wide, true), cells(o.seed, wide, false));
    let (edge2, mid2) = (cells(o.seed ^ 0x5a, 0.45 * wide, true), cells(o.seed ^ 0x5a, 0.45 * wide, false));
    let deep = luna::noise(o.seed, 0x632, (3.0 / r) as f32, 2);
    let ragged = luna::noise(o.seed, 0x633, (16.0 / r) as f32, 2);
    w.each(|d, h, k| {
        let p = d * r;
        let q = p + DVec3::new(at(&ragged, p), at(&ragged, p + 50.0), at(&ragged, p - 50.0)) * 0.1 * wide;
        // (none where a ship comes down)
        let on = smooth(0.1, 0.24, d.dot(DVec3::Y).clamp(-1.0, 1.0).acos_same() + 0.07 * at(&bend, p) + 0.05 * at(&ragged, p));
        let (e, m) = (edge(q), mid(q));
        let much = 0.75 + 0.5 * at(&deep, p);
        let pit = smooth(0.05, 0.42, e);
        let (e2, m2) = (edge2(q), mid2(q));
        let pit2 = smooth(0.08, 0.4, e2) * (1.0 - smooth(0.2, 0.7, pit));
        *h -= (on * r * (0.1 * much * pit + 0.03 * pit2 * much)) as f32;
        *k = if on < 0.35 {
            0
        } else if pit > 0.86 && m < 0.52 || pit2 > 0.8 && m2 < 0.42 {
            FLOOR
        } else if e < 0.1 && pit2 < 0.3 {
            RIM
        } else {
            0
        };
    });
    landing(&mut w, 0.16);
    w.finish(HYPERION.version)
}

fn phoebe(o: &Order) -> Map {
    const ICE: u8 = 1;
    const SLIDE: u8 = 2;
    let mut w = Work::new(o, PHOEBE.version, 0.18 * o.n as f64 / 1.447, 0.05 * o.n as f64 / 1.447);
    let r = w.r;
    let (bend, fine) = (luna::noise(o.seed, 0x641, (5.0 / r) as f32, 3), luna::noise(o.seed, 0x642, (14.0 / r) as f32, 2));
    w.each(|d, h, _| *h += (r * egg(DVec3::new(1.08, 1.0, 0.92), d)) as f32);
    w.craters(1.4 * o.age, (5.0, 0.32), 0.0, 0.0, None);
    // the wide ones: Jason first, then five more where the dice say, off the landing place
    let mut bowls = vec![Bowl { c: DVec3::new(0.35, 0.45, 0.82).normalize(), half: 0.5, deep: 0.21, rim: 0.05, floor: 0.28 }];
    while bowls.len() < 6 {
        let (c, half) = (w.rng.dir(), w.rng.range(0.2, 0.33));
        if c.y < 0.8 && bowls.iter().all(|b| b.c.dot(c) < (0.8 * (b.half + half)).cos_same()) {
            bowls.push(Bowl { c, half, deep: 0.5 * half, rim: 0.1 * half, floor: 0.25 });
        }
    }
    for (j, b) in bowls.iter().enumerate() {
        let (e1, e2) = (b.c.any_orthonormal_vector(), b.c.cross(b.c.any_orthonormal_vector()));
        let turn = w.rng.range(0.0, TAU);
        w.near(b.c, 1.7 * b.half, |d, a, h, k| {
            let p = d * r;
            let v = d - b.c;
            let phi = v.dot(e2).atan2_same(v.dot(e1));
            let x = b.x(a, at(&bend, p));
            // a slice of the wall that came down and lies on the floor as a tongue
            let way = ((phi - turn + TAU * 1.5).rem_euclid(TAU) - PI).abs();
            let slide = smooth(0.55, 0.35, way + 0.1 * at(&fine, p)) * smooth(0.12, 0.3, x) * smooth(0.98, 0.8, x);
            let slid = 0.24 * b.deep * slide * (1.0 + 0.5 * at(&fine, p * 1.6));
            *h += (r * (b.cut(x) + slid)) as f32;
            if x > 1.02 {
                return;
            }
            // the clean ice: one bed of it under the soot all round, a second lower down, and streaks under them where it broke off
            let down = -b.cut(x) * r + 2.0 * at(&fine, p);
            let bed = |top: f64, thick: f64| (top..top + thick).contains(&down);
            let (thick, reach) = ((0.022 * r).max(2.0), 0.09 * r);
            let streak = at(&fine, DVec3::new(phi.cos_same(), phi.sin_same(), j as f64) * 0.55 * r);
            let streaks = streak > 0.12 && (0.03 * r..0.03 * r + reach * (1.0 + 3.0 * streak)).contains(&down);
            if slide > 0.5 {
                *k = SLIDE;
            } else if x > b.floor && (bed(0.03 * r, thick) || bed(0.095 * r, 0.7 * thick) || streaks) {
                *k = ICE;
            }
        });
    }
    landing(&mut w, 0.14);
    w.finish(PHOEBE.version)
}

fn puck(o: &Order) -> Map {
    const DUST: u8 = 1;
    const ICE: u8 = 2;
    let mut w = Work::new(o, PUCK.version, 0.2 * o.n as f64 / 1.447, 0.05 * o.n as f64 / 1.447);
    let r = w.r;
    let (bend, fine) = (luna::noise(o.seed, 0x651, (5.0 / r) as f32, 3), luna::noise(o.seed, 0x652, (15.0 / r) as f32, 2));
    w.craters(1.2 * o.age, (5.0, 0.26), 0.0, 0.0, None);
    // the dust: thick in the middle of the side that flies ahead (-Y), thinning out in patches past the edge of it
    w.each(|d, _, k| {
        if -d.y + 0.5 * at(&bend, d * r) + 0.35 * at(&fine, d * r) > 0.42 {
            *k = DUST;
        }
    });
    // Bogle, Lob and Butz
    for (c, half) in [(DVec3::new(-0.8, 0.45, 0.3), 0.42), (DVec3::new(0.7, 0.2, 0.66), 0.32), (DVec3::new(0.3, -0.6, -0.72), 0.36)] {
        let b = Bowl { c: c.normalize(), half, deep: 0.45 * half, rim: 0.12 * half, floor: 0.3 };
        w.near(b.c, 1.7 * half, |d, a, h, k| {
            let p = d * r;
            let x = b.x(a, at(&bend, p));
            // (a pit in its middle, and ice in that)
            *h += (r * (b.cut(x) - 0.12 * half * smooth(0.2, 0.12, x))) as f32;
            if x < 0.24 + 0.12 * at(&fine, p) || (0.92..1.04).contains(&x) && at(&fine, p) > 0.0 {
                *k = ICE;
            } else if x < 0.95 {
                *k = 0;
            }
        });
    }
    landing(&mut w, 0.16);
    w.finish(PUCK.version)
}

/// Proteus's faces: how many, as directions spread evenly and nudged by the seed, and how far out each lies, over the radius.
const FACES: usize = 15;

fn proteus(o: &Order) -> Map {
    const EDGE: u8 = 1;
    const PHAROS: u8 = 2;
    let r = o.n as f64 / 1.447;
    // (round the biggest home it is as flat faced as fits in the heights a world's columns have, no more)
    let tall = r.min(560.0);
    let mut w = Work::new(o, PROTEUS.version, 0.24 * tall, 0.012 * r);
    let (bend, fine) = (luna::noise(o.seed, 0x661, (5.0 / r) as f32, 3), luna::noise(o.seed, 0x662, (18.0 / r) as f32, 2));
    let faces: Vec<(DVec3, f64)> = (0..FACES)
        .map(|k| {
            // (the first looks up where a ship comes down)
            let y = 1.0 - 2.0 * k as f64 / (FACES - 1) as f64;
            let (s, a) = ((1.0 - y * y).max(0.0).sqrt(), k as f64 * 2.399_963);
            let d = DVec3::new(s * a.cos_same(), y, s * a.sin_same());
            if k == 0 { (d, 0.9) } else { ((d + 0.16 * w.rng.dir()).normalize(), w.rng.range(0.84, 0.97)) }
        })
        .collect();
    let w_edge = 7.0 / r;
    w.each(|d, h, k| {
        // the nearest face straight up from the middle, and the next: where they are one is an edge
        let (mut one, mut two) = (f64::MAX, f64::MAX);
        for &(n, far) in &faces {
            let up = d.dot(n);
            if up > 0.2 {
                let t = far / up;
                (one, two) = if t < one { (t, one) } else { (one, two.min(t)) };
            }
        }
        // (no corner higher than a ship's hold on the ground allows)
        *h += (tall * (one.min(1.3) - 1.0)) as f32;
        if two - one < w_edge * (0.55 + 1.5 * at(&fine, d * r) + 0.9 * at(&bend, d * r)) {
            *k = EDGE;
        }
    });
    w.craters(0.5 * o.age, (7.0, 0.16), 0.0, 0.0, None);
    // Pharos: steep walls, a wide level floor, a dome in the middle of it, and troughs in circles round it all
    let b = Bowl { c: DVec3::new(-0.75, -0.2, 0.62).normalize(), half: 0.52, deep: 0.15, rim: 0.035, floor: 0.68 };
    w.near(b.c, 2.6 * b.half, |d, a, h, k| {
        let p = d * r;
        let x = b.x(a, at(&bend, p));
        let dome = 0.075 * smooth(0.42, 0.0, x) * (1.0 + 0.25 * at(&fine, p));
        let ring = (x - 1.35) / 0.36;
        let trough = if (0.0..3.2).contains(&ring) { 0.02 * (1.0 - (ring - ring.round()).abs() * 7.0).max(0.0) * smooth(-0.2, 0.15, at(&bend, p * 0.7)) } else { 0.0 };
        *h += (tall * (b.cut(x) + dome - trough)) as f32;
        if x < 0.78 {
            *k = PHAROS;
        } else if (0.95..1.03).contains(&x) {
            *k = EDGE;
        } else if x < 1.0 {
            *k = 0;
        }
    });
    w.finish(PROTEUS.version)
}

fn nereid(o: &Order) -> Map {
    const CRACK: u8 = 1;
    const HOAR: u8 = 2;
    let mut w = Work::new(o, NEREID.version, 0.15 * o.n as f64 / 1.447, 0.03 * o.n as f64 / 1.447);
    let r = w.r;
    let (bend, fine) = (luna::noise(o.seed, 0x671, (4.0 / r) as f32, 3), luna::noise(o.seed, 0x672, (14.0 / r) as f32, 2));
    w.each(|d, h, _| *h += (r * egg(DVec3::new(1.12, 0.98, 0.91), d)) as f32);
    w.craters(0.7 * o.age, (6.0, 0.24), 0.0, 0.0, None);
    // the plates: each a little higher at its middle, a crack between any two; finer cracks across them
    let (edge, small) = (cells(o.seed, 0.42 * r, true), cells(o.seed ^ 0x2f, 0.15 * r, true));
    w.each(|d, h, k| {
        let p = d * r;
        let q = p + DVec3::new(at(&bend, p), at(&bend, p + 90.0), at(&bend, p - 90.0)) * 0.07 * r;
        // (metres from the crack's middle: the noise's own unit is a cell's width)
        let (u, v) = (edge(q) * 0.42 * r, small(q) * 0.15 * r);
        let wide = 0.016 * r * (1.0 + 0.6 * at(&fine, p)) + 1.5;
        let lip = 0.014 * r * smooth(3.2 * wide, 1.2 * wide, u);
        let cut = 0.085 * r * smooth(wide, 0.25 * wide, u);
        let (narrow, few) = (0.3 * wide + 0.7, smooth(0.05, 0.3, at(&bend, p * 1.3)));
        let cut2 = 0.022 * r * few * smooth(narrow, 0.2 * narrow, v);
        *h += (lip - cut.max(cut2)) as f32;
        if u < 0.95 * wide || v < 0.6 * narrow && few > 0.4 {
            *k = CRACK;
        } else if d.z + 0.3 * at(&bend, p * 0.8) + 0.2 * at(&fine, p) > 0.66 {
            // hoar on the pole that the sun leaves longest
            *k = HOAR;
        }
    });
    w.finish(NEREID.version)
}

#[cfg(test)]
mod tests {
    use super::super::crusts::first;
    use super::super::grid::Grid;
    use super::super::Stage;
    use super::*;

    /// Each is the moon it is, at the sizes an 8, a 4 and a 16 km home give it, on two seeds: every kind of ground on it, its
    /// heights in the world's columns, and what makes it that moon.
    #[test]
    fn each_small_moon_has_its_look() {
        for (c, n) in [(&AMALTHEA, 160), (&HYPERION, 384), (&PHOEBE, 288), (&PUCK, 160), (&PROTEUS, 640), (&NEREID, 480)] {
            for (seed, n) in [(1, n), (2, n), (1, n / 2), (1, n * 2)] {
                let m = (c.bake)(&Order { stages: &[Stage::Crust, Stage::Impacts], seed, n, age: 1.0, high: 0.0, version: c.version });
                let g = Grid::new(m.m as usize, m.radius());
                let r = m.radius();
                let h = |d: DVec3| m.h[g.locate(d.normalize()) as usize] as f64;
                let (lo, hi) = m.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
                let share = |k: u8| m.biome.iter().filter(|&&b| b == first(c.version) + k).count() as f64 / m.biome.len() as f64;
                let shares: Vec<f64> = (0..c.kinds.len() as u8).map(share).collect();
                eprintln!("{} {n} seed {seed}: {r:.0} m, {lo:.1} to {hi:.1}, {shares:.3?}", c.name);
                assert!(shares.iter().all(|&s| s > 0.01) && shares[0] > 0.3, "{}: {shares:?}", c.name);
                assert!(lo > -54.0 && hi < 368.0, "{}: {lo} to {hi}", c.name);
                match c.name {
                    "amalthea" => assert!(h(DVec3::X) + r > 1.4 * (h(DVec3::Z) + r), "twice as long as thick"),
                    "hyperion" => {
                        let mean = |k: u8| {
                            let of: Vec<f64> = (0..g.n() as u32).filter(|&i| m.biome[i as usize] == first(c.version) + k).map(|i| m.h[i as usize] as f64 - r * egg(DVec3::new(1.26, 0.98, 0.8), g.d(i))).collect();
                            of.iter().sum::<f64>() / of.len() as f64
                        };
                        assert!(mean(2) - mean(1) > 0.05 * r, "its pits are deep: {} under {}", mean(1), mean(2));
                    }
                    _ => {}
                }
            }
        }
    }
}
