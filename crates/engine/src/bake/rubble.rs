//! Mars's two moons, lumps of dark rock a few minutes' walk round, on the tools of `super::outer`:
//! - **Phobos**: egg-shaped, its long end to Mars; one crater nearly half as wide as itself (Stickney), and rows of grooves
//!   that run round it from there;
//! - **Deimos**: smooth, its craters drowned in its own dust, with a wide hollow at its south pole and paler streaks where the
//!   dust has slid off the ridges.
//!
//! Neither is round, so their ground is a long way from level: over 200 m round a world 200 m through, the lumps are the land.
use super::crusts::{Crust, Order};
use super::luna;
use super::outer::{at, smooth, Work};
use super::Map;
use crate::same::Same;
use glam::DVec3;

pub const PHOBOS: Crust = Crust {
    name: "phobos",
    body: "Phobos",
    version: 931,
    kinds: &[("phobos dust", [112, 98, 88]), ("stickney blue ground", [134, 136, 142])],
    provinces: &[("phobos rubble", [110.0, 100.0, 90.0])],
    province: |_| 0,
    bake: phobos,
};
const BLUE: u8 = 1;

pub const DEIMOS: Crust = Crust {
    name: "deimos",
    body: "Deimos",
    version: 941,
    kinds: &[("deimos dust", [140, 124, 110]), ("deimos pale streak", [172, 158, 144])],
    provinces: &[("deimos rubble", [140.0, 125.0, 110.0])],
    province: |_| 0,
    bake: deimos,
};
const PALE: u8 = 1;

/// The mean height over the radius, m: over what the lowest ground loses to the shape.
const DATUM: f64 = 24.0;

/// How far the surface of an egg with half axes `a` (their mean 1) stands over a ball's at `d`, over the radius.
fn egg(a: DVec3, d: DVec3) -> f64 {
    1.0 / (d / a).length() - 1.0
}

/// Stickney's middle: near the end that looks at Mars (-X), toward the way Phobos goes.
fn stickney() -> DVec3 {
    let a = 0.75f64;
    DVec3::new(-a.cos_same(), -a.sin_same(), 0.02).normalize()
}
/// Its half width, radians.
const STICKNEY: f64 = 0.42;

fn phobos(o: &Order) -> Map {
    let mut w = Work::new(o, PHOBOS.version, DATUM, 0.03 * o.n as f64 / 1.447);
    let r = w.r;
    let bend = luna::noise(o.seed, 0x601, (7.0 / r) as f32, 2);
    w.each(|d, h, _| *h += (r * egg(DVec3::new(1.17, 1.03, 0.83), d)) as f32);
    w.craters(1.4 * o.age, (5.0, 0.34), 0.0, 0.0, None);
    let c = stickney();
    w.near(c, 1.9 * STICKNEY, |d, a, h, k| {
        let x = a / STICKNEY;
        let bowl = -0.19 * r * (1.0 - x * x).max(0.0).powf_same(0.8);
        let rim = 0.03 * r * smooth(0.8, 1.0, x) * smooth(1.6, 1.0, x);
        *h += (bowl + rim) as f32;
        if x < 1.75 + 0.5 * at(&bend, d * r) && (x > 0.7 || d.dot(DVec3::Y) > c.dot(DVec3::Y)) {
            *k = BLUE;
        }
    });
    // the grooves: circles round the axis through the crater, each a row of pits run together; none at the far end
    let way = 6.0;
    w.each(|d, h, _| {
        let a = d.dot(c).clamp(-1.0, 1.0).acos_same();
        let on = smooth(1.25, 1.5, a / STICKNEY) * smooth(2.5, 2.1, a);
        let across = d.dot(c.cross(DVec3::Z).normalize()) * r / (0.17 * r) + 0.25 * at(&bend, d * r);
        let u = (across - across.round()).abs() * 0.17 * r;
        let pit = 0.65 + 0.35 * (d.z * r / way * std::f64::consts::PI).cos_same();
        *h -= (on * 0.028 * r * pit * (1.0 - u / (0.035 * r)).max(0.0)) as f32;
    });
    w.finish(PHOBOS.version)
}

fn deimos(o: &Order) -> Map {
    let mut w = Work::new(o, DEIMOS.version, DATUM, 0.03 * o.n as f64 / 1.447);
    let r = w.r;
    let (bend, streak) = (luna::noise(o.seed, 0x611, (6.0 / r) as f32, 2), luna::noise(o.seed, 0x612, (1.6 / r) as f32, 2));
    w.craters(0.9 * o.age, (5.0, 0.3), 0.0, 0.0, None);
    // (dust fills them to a few hand widths)
    w.each(|d, h, k| {
        *h = (DATUM + 0.4 * (*h as f64 - DATUM) + r * egg(DVec3::new(1.2, 0.98, 0.84), d)) as f32;
        // streaks: long, thin and wandering, more of them in the north
        if at(&streak, d * r).abs() < 0.05 + 0.05 * d.z && at(&bend, d * r) > -0.15 {
            *k = PALE;
        }
    });
    let c = DVec3::new(0.15, 0.1, -1.0).normalize();
    w.near(c, 0.95, |d, a, h, k| {
        let x = a / 0.8 * (1.0 + 0.08 * at(&bend, d * r));
        *h -= (0.13 * r * (1.0 - x * x).max(0.0)) as f32;
        if (0.93..1.08).contains(&x) {
            *k = PALE;
        }
    });
    w.finish(DEIMOS.version)
}

#[cfg(test)]
mod tests {
    use super::super::crusts::first;
    use super::super::grid::Grid;
    use super::super::Stage;
    use super::*;

    /// Each is the lump it is, at the sizes an 8 km and a 4 km home give it: longer than it is high, Phobos's great crater a
    /// tenth of its width deep, both kinds of ground on both.
    #[test]
    fn mars_moons_are_lumps_with_their_marks() {
        for n in [128, 64] {
            for (c, seed) in [(&PHOBOS, 1), (&PHOBOS, 2), (&DEIMOS, 1), (&DEIMOS, 2)] {
                let m = (c.bake)(&Order { stages: &[Stage::Crust, Stage::Impacts], seed, n, age: 1.0, high: 0.0, version: c.version });
                let g = Grid::bare(m.m as usize, m.radius());
                let h = |d: DVec3| m.h[g.locate(d.normalize()) as usize] as f64;
                let r = m.radius();
                let (lo, hi) = m.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
                let own = m.biome.iter().filter(|&&b| b == first(c.version) + 1).count() as f64 / m.biome.len() as f64;
                eprintln!("{} {n}: {r:.0} m, {lo:.1} to {hi:.1}, own ground {own:.2}", c.name);
                assert!(h(DVec3::X) > h(DVec3::Z) + 0.15 * r && (0.03..0.4).contains(&own), "{}: {own}", c.name);
                assert!(lo > -50.0 && hi < 80.0);
                if c.name == "phobos" {
                    let e = stickney().any_orthonormal_vector();
                    let rim = [e, -e].map(|e| h((stickney() + e * STICKNEY).normalize())).iter().sum::<f64>() / 2.0;
                    assert!(rim - h(stickney()) > 0.1 * r, "{rim} round {}", h(stickney()));
                }
            }
        }
    }
}
