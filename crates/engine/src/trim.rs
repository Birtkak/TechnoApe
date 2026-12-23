//! How a ship's build bears on how it flies (ADR 0614; the developer, 2026-12-23, the mild form): its engines push up, and forward along its nose, and
//! the farther they stand from under the middle of its weight the less of its handling it has. Sideways and to brake it only leans a little, unless
//! side thrusters push that way: each pushes the way it points. The computer always keeps it upright, so a lopsided ship is slower and never spins,
//! and it lifts, climbs, lands and burns as any other.
use crate::blocks::AIR;
use crate::rigid::Rigid;
use crate::ship::{weighs, SHIPS};
use glam::{DVec2, DVec3, IVec3};
use serde::{Deserialize, Serialize};

/// How hard any ship brakes and slides by leaning alone, m/s².
pub const LEAN: f64 = 8.0;
/// With more speed than this to shed it swings its engines against its way, and they push with all they have, m/s.
pub const SWING: f64 = 40.0;
/// How fast a ship turns its nose without side thrusters, rad/s, what each m/s² of those it has adds, and the most.
const TURN: f64 = 0.45;
const TURN_SIDE: f64 = 0.1;
const TURN_MOST: f64 = 1.5;
/// The middle of the weight this share of the half width off its engines costs nothing; a half width more than that costs `COSTS` of the handling.
const FREE: f64 = 0.15;
const COSTS: f64 = 1.5;
/// The least a lopsided ship keeps of its handling.
const LEAST: f64 = 0.5;

/// The balance of a ship, in its own cells (x and y across, z up).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trim {
    /// The middle of its weight with its tanks full.
    pub mid: DVec3,
    /// How far that is from over the middle of its engines' push, m.
    pub off: DVec2,
    /// The share of its handling it has, `LEAST` to 1.
    pub even: f64,
    /// What its side thrusters push it with to x, y, -x and -y, N.
    pub side: [f64; 4],
}

impl Default for Trim {
    fn default() -> Trim {
        Trim { mid: DVec3::ZERO, off: DVec2::ZERO, even: 1.0, side: [0.0; 4] }
    }
}

/// The way block `m` pushes a ship and how hard, N, in the grid it was set in (`flip`: that grid runs against the ship's own cells); None: it does not.
pub fn pushes(m: u16, flip: bool) -> Option<(DVec3, f64)> {
    let p = SHIPS.of(m)?;
    if p.thrust > 0.0 {
        return Some((DVec3::Z, p.thrust));
    }
    let [x, y] = crate::edit::TURNS[crate::blocks::BLOCKS.get(m)?.turn as usize % 4];
    (p.side > 0.0).then(|| (DVec3::new(x as f64, if flip { -y } else { y } as f64, 0.0), p.side))
}

/// Each cell of `b` that holds a block, and the block.
pub fn cells(b: &Rigid) -> impl Iterator<Item = (IVec3, u16)> + '_ {
    let d = b.dims;
    b.cells.iter().enumerate().filter(|c| *c.1 != AIR).map(move |(k, m)| (IVec3::new(k as i32 % d.x, k as i32 / d.x % d.y, k as i32 / (d.x * d.y)), *m))
}

impl Trim {
    pub fn of(b: &Rigid, flip: bool) -> Trim {
        let (mut kg, mut mid, mut push, mut under, mut side) = (0.0, DVec3::ZERO, 0.0, DVec3::ZERO, [0.0; 4]);
        for (c, m) in cells(b) {
            let at = c.as_dvec3() + 0.5;
            let w = weighs(m) + SHIPS.of(m).map_or(0.0, |p| p.fuel);
            (kg, mid) = (kg + w, mid + at * w);
            match pushes(m, flip) {
                Some((way, n)) if way.z > 0.0 => (push, under) = (push + n, under + at * n),
                Some((way, n)) => side[if way.x > 0.5 { 0 } else if way.y > 0.5 { 1 } else if way.x < -0.5 { 2 } else { 3 }] += n,
                None => {}
            }
        }
        if kg <= 0.0 || push <= 0.0 {
            return Trim { side, ..Trim::default() };
        }
        let mid = mid / kg;
        let off = (mid - under / push).truncate();
        let half = b.dims.truncate().min_element().max(1) as f64 / 2.0;
        Trim { mid, off, even: (1.0 - (off.length() / half - FREE).max(0.0) * COSTS).clamp(LEAST, 1.0), side }
    }

    /// The hardest it is pushed along `way` (across, in its own cells, any length) without its engines, weighing `mass`, m/s².
    pub fn across(&self, way: DVec3, mass: f64) -> f64 {
        let w = way.normalize_or_zero();
        let push = |a: f64, plus: usize| if a > 0.0 { a * self.side[plus] } else { -a * self.side[plus + 2] };
        (LEAN + (push(w.x, 0) + push(w.y, 1)) / mass) * self.even
    }

    /// How fast it turns its nose, rad/s.
    pub fn turns(&self, mass: f64) -> f64 {
        ((TURN + self.side.iter().sum::<f64>() / mass * TURN_SIDE) * self.even).min(TURN_MOST)
    }

    /// The side it is too heavy on, its nose along `nose`; None: it stands even.
    pub fn heavy(&self, nose: DVec3) -> Option<&'static str> {
        let (ahead, right) = (self.off.dot(nose.truncate()), self.off.dot(nose.cross(DVec3::Z).truncate()));
        (self.even < 0.999).then_some(match (right.abs() > ahead.abs(), right > 0.0, ahead > 0.0) {
            (true, true, _) => "right",
            (true, false, _) => "left",
            (false, _, true) => "front",
            (false, _, false) => "back",
        })
    }
}

/// A ship's balance as its pilot is shown it on the pad (`ship::Helm`): what the drawing of it needs that its blocks do not say.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    pub mid: [f32; 3],
    pub nose: [f32; 2],
    pub off: [f32; 2],
    pub even: f32,
    pub flip: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::BLOCKS;
    use crate::ship::{Around, Craft, Flight, Stick};
    use glam::DQuat;

    /// A slab of hull 5 x 5 with a cockpit on it, and what `put` adds.
    fn slab(put: &[([i32; 3], &str)]) -> Rigid {
        let dims = IVec3::new(5, 5, 2);
        let mut all = crate::rigid::Bodies::default();
        let id = all.spawn(dims, vec![BLOCKS.id("ship hull"); 50], DVec3::ZERO, DQuat::IDENTITY, false);
        let mut r = all.get(id).unwrap().clone();
        r.cells.fill(AIR);
        for x in 0..5 {
            for y in 0..5 {
                r.set_cell(IVec3::new(x, y, 1), BLOCKS.id("ship hull"));
            }
        }
        for (c, n) in put {
            r.set_cell(IVec3::from_array(*c), BLOCKS.id(n));
        }
        r
    }

    #[test]
    fn a_ship_is_even_over_its_engine_and_heavy_where_its_tanks_are() {
        let t = Trim::of(&slab(&[([2, 2, 0], "ship engine")]), false);
        assert!(t.off.length() < 1e-9 && t.even == 1.0 && t.heavy(DVec3::X).is_none(), "{t:?}");
        // tanks on its left, seen along the nose: x ahead, y to the left
        let t = Trim::of(&slab(&[([2, 2, 0], "ship engine"), ([2, 4, 0], "fuel tank"), ([1, 4, 0], "fuel tank"), ([3, 4, 0], "fuel tank"), ([2, 3, 0], "fuel tank")]), false);
        assert_eq!((t.heavy(DVec3::X), t.heavy(DVec3::NEG_X), t.heavy(DVec3::Y)), (Some("left"), Some("right"), Some("front")));
        assert!(t.even < 0.9 && t.even >= LEAST && t.across(DVec3::X, 1e4) < LEAN, "{t:?}");
    }

    /// A side thruster pushes the way it points, whichever way the grid it was set in runs, and turns the ship faster.
    #[test]
    fn a_side_thruster_pushes_the_way_it_points() {
        let with = |n: &str, flip: bool| Trim::of(&slab(&[([2, 2, 0], "ship engine"), ([0, 0, 0], n)]), flip);
        let n = SHIPS.of(BLOCKS.id("side thruster")).unwrap().side;
        assert_eq!(with("side thruster", false).side, [n, 0.0, 0.0, 0.0]);
        assert_eq!(with("side thruster 1", false).side, [0.0, n, 0.0, 0.0]);
        assert_eq!(with("side thruster 1", true).side, [0.0, 0.0, 0.0, n]);
        assert_eq!(with("side thruster 2", false).side, [0.0, 0.0, n, 0.0]);
        let (t, none) = (with("side thruster", false), Trim::default());
        assert!(t.across(DVec3::X, 4e4) > none.across(DVec3::X, 4e4) + 1.0 && t.across(DVec3::NEG_X, 4e4) <= LEAN);
        assert!(t.turns(4e4) > none.turns(4e4));
    }

    /// Slowing down, the lopsided ship takes longest and the one with thrusters the least; it climbs the same with each, and burns no less for
    /// its thrusters.
    #[test]
    fn thrusters_brake_faster_and_balance_counts() {
        let fly = |trim: Trim| {
            let c = Craft { dry: 40e3, thrust: 845e3, flow: 845e3 / 2770.0, tank: 20e3, engines: 1, air: false, area: 25.0, trim, orbit: false };
            let a = Around { g: DVec3::Z * -9.8, up: DVec3::Z, high: 100.0, ground: 100.0, rho: 0.0, wind: DVec3::ZERO, round: false, rot: DQuat::IDENTITY };
            let mut f = Flight { fuel: 1e4, v: DVec3::X * 30.0, burn: 0.0 };
            let mut t = 0.0;
            while f.v.x > 1.0 && t < 60.0 {
                f.step(&c, &a, Some(Stick::default()), 0.05);
                t += 0.05;
            }
            let mut up = Flight { fuel: 1e4, ..Default::default() };
            for _ in 0..40 {
                up.step(&c, &a, Some(Stick { rise: 1.0, look: DVec3::X, ..Default::default() }), 0.05);
            }
            (t, up)
        };
        let (plain, lop, side) = (fly(Trim::default()), fly(Trim { even: 0.5, ..Default::default() }), fly(Trim { side: [0.0, 0.0, 4e5, 0.0], ..Default::default() }));
        println!("30 m/s shed in {:.1} s, lopsided {:.1}, with thrusters {:.1}", plain.0, lop.0, side.0);
        assert!(lop.0 > plain.0 * 1.5 && side.0 < plain.0 * 0.8);
        assert!(plain.1 == lop.1 && plain.1 == side.1, "it climbs as any other");
    }

    /// In orbit's free flight, 300 m/s braked by hand takes all the engines, and only the last of it the leaning; held beside a ship that sinks into the
    /// ground, it stops over it.
    #[test]
    fn much_speed_is_shed_with_the_engines_and_a_hold_does_not_dig_in() {
        let c = Craft { dry: 40e3, thrust: 1690e3, flow: 1690e3 / 2770.0, tank: 40e3, engines: 2, air: false, area: 25.0, trim: Trim::default(), orbit: false };
        let at = |h: f64| Around { g: DVec3::Z * -9.8, up: DVec3::Z, high: h, ground: h, rho: 0.0, wind: DVec3::ZERO, round: false, rot: DQuat::IDENTITY };
        let mut f = Flight { fuel: 3e4, v: DVec3::X * 300.0, burn: 0.0 };
        let mut t = 0.0;
        while f.v.x > SWING && t < 60.0 {
            f.step(&c, &at(3000.0), Some(Stick { fwd: -1.0, look: DVec3::X, ..Default::default() }), 0.05);
            t += 0.05;
        }
        println!("300 to {SWING} m/s in {t:.1} s");
        assert!(t < (300.0 - SWING) / LEAN * 0.6, "{t}");
        let (mut f, mut h) = (Flight { fuel: 3e4, v: DVec3::Z * -30.0, burn: 0.0 }, 200.0);
        for _ in 0..1200 {
            f.step(&c, &at(h), Some(Stick { hold: Some(DVec3::Z * -30.0), ..Default::default() }), 0.05);
            h += f.v.z * 0.05;
            if h <= 0.0 {
                break;
            }
        }
        println!("held to 30 m/s down, at {h:.1} m it sinks at {:.1}", -f.v.z);
        assert!(f.v.z > -2.5, "{}", f.v.z);
    }
}
