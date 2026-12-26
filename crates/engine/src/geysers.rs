//! Geysers (ADR 0649): jets of gas out of a world's ground, each with a rhythm of its own. One stands where its world's bake dug
//! its mouth (`of_map`, a line a world), known from the map alone, so the server, the client and the drawn jet agree without a
//! word on the wire. The gas throws what stands in it up and out to the side: an ape (`phys`), a loose stack (`rigid`), a rover
//! (`rover`) and a ship (`server::ships`), by one rule (`flow`); and a geyser turbine on the mouth turns by it (`server::power`).
use crate::bake::{crusts, saturn, triton, Map};
use crate::bodies::BODIES;
use glam::DVec3;

/// How hard the gas drags an ape along, a second: the share of the difference between its speed and theirs.
pub const DRAG: f64 = 2.5;
/// How far the column throws what rides off its middle out of its side, for each metre up, over what the column itself widens: it comes
/// down clear of the mouth.
const THROWS: f64 = 0.08;
/// The gas's weight with the ice and the dust it carries, kg/m3: what a ship feels of it ([draft]: a small one is thrown, a huge one stands).
pub const RHO: f64 = 8.0;
/// The jet's rise and fall at the start and the end of a blow, s.
const RAMP: f64 = 3.0;
/// How far from a mouth's axis, m, and how high over its floor a block still stands on the geyser.
pub const ON_M: f64 = 3.0;
pub const ON_HIGH: f64 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jet {
    /// Its mouth, a direction from the body's centre, and how far out its floor lies, m (`World` sets it from the ground).
    pub mouth: DVec3,
    pub foot: f64,
    /// The way the wind carries it (a unit direction along the ground), and by how many metres a metre it rises.
    pub wind: DVec3,
    pub lean: f64,
    /// The column's half width at the mouth, m, and how much wider it gets a metre up.
    pub wide: f64,
    pub flare: f64,
    /// How high the gas goes, m, and how fast it leaves the mouth, m/s.
    pub high: f64,
    pub speed: f64,
    /// It blows for `blow` s in every `period` s, `phase` s into its own round when the world's clock is 0.
    pub period: f64,
    pub blow: f64,
    pub phase: f64,
}

impl Jet {
    /// How hard it blows at world time `t`: 0 at rest, 1 at its full height.
    pub fn blows(&self, t: f64) -> f64 {
        let at = (t + self.phase).rem_euclid(self.period);
        (at / RAMP).min((self.blow - at) / RAMP).clamp(0.0, 1.0)
    }

    /// Seconds from world time `t` until it blows next; none while it blows.
    pub fn next_in(&self, t: f64) -> Option<f64> {
        let at = (t + self.phase).rem_euclid(self.period);
        (at >= self.blow).then_some(self.period - at)
    }

    /// How far a place `r` (from the body's centre) stands from the column's axis, and how high over the mouth's floor, m.
    pub fn place(&self, r: DVec3) -> (f64, f64) {
        let up = r.dot(self.mouth);
        let y = up - self.foot;
        ((r - self.mouth * up - self.wind * (self.lean * y)).length(), y)
    }

    /// The gas's speed upward at a place `r` (from the body's centre) at world time `t`, m/s: fastest in the middle and at the
    /// mouth, nothing at the column's side and top.
    pub fn gas(&self, r: DVec3, t: f64) -> f64 {
        self.full(r) * self.blows(t)
    }

    /// The same in full blow.
    pub fn full(&self, r: DVec3) -> f64 {
        let (side, y) = self.place(r);
        if !(-1.0..self.high).contains(&y) {
            return 0.0;
        }
        let x = side / (self.wide + self.flare * y.max(0.0));
        self.speed * (1.0 - y.max(0.0) / self.high) * (1.0 - x * x).max(0.0)
    }

    /// The gas's velocity at a place `r` (from the body's centre) at world time `t`, m/s: up the leaning column, and out of it the more the
    /// further off its middle.
    pub fn flow(&self, r: DVec3, t: f64) -> DVec3 {
        let gas = self.gas(r, t);
        if gas <= 0.0 {
            return DVec3::ZERO;
        }
        let up = r.dot(self.mouth);
        let y = up - self.foot;
        let out = (r - self.mouth * up - self.wind * (self.lean * y)) / (self.wide + self.flare * y.max(0.0));
        (self.mouth + self.wind * self.lean + out * (self.flare + THROWS)) * gas
    }

    /// A thing at `r` going at `v`, `dt` s on in the gas: dragged towards its velocity, the harder the harder it blows there.
    pub fn throw(&self, r: DVec3, v: DVec3, t: f64, dt: f64) -> DVec3 {
        let flow = self.flow(r, t);
        v + (flow - v) * (DRAG * dt * flow.dot(self.mouth) / self.speed).min(1.0)
    }

    /// The share of a ship covering `area` m2 that its column blows on, `high` m over the mouth.
    pub fn share(&self, area: f64, high: f64) -> f64 {
        let r = self.wide + self.flare * high.max(0.0);
        (std::f64::consts::PI * r * r / area.max(1.0)).min(1.0)
    }

    /// Whether a block at `r` (its centre, from the body's) stands on the mouth.
    pub fn under(&self, r: DVec3) -> bool {
        let up = r.dot(self.mouth);
        (r - self.mouth * up).length() < ON_M && (-1.0..ON_HIGH).contains(&(up - self.foot))
    }
}

/// The geysers of the world `map` is of, their feet not set yet: none on most.
pub fn of_map(map: &Map) -> Vec<Jet> {
    let Some(crust) = crusts::of(map.version) else { return Vec::new() };
    // (the seed its bake had: the world's, which the map keeps, with its row's salt)
    let row = BODIES.iter().find(|r| r.name == crust.body).and_then(|r| r.bake.as_ref()?.2.as_ref());
    let seed = map.seed.wrapping_add(row.map_or(0, |p| p.salt));
    match crust.name {
        "triton" => triton::jets(seed),
        "enceladus" => saturn::jets(seed),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jet() -> Jet {
        Jet { mouth: DVec3::Y, foot: 500.0, wind: DVec3::X, lean: 0.1, wide: 5.0, flare: 0.09, high: 160.0, speed: 26.0, period: 75.0, blow: 30.0, phase: 10.0 }
    }

    /// It blows for its share of its round, rising and dying down without a jump.
    #[test]
    fn a_geyser_keeps_its_rhythm() {
        let j = jet();
        let v: Vec<f64> = (0..7500).map(|k| j.blows(k as f64 * 0.1)).collect();
        assert!(v.windows(2).all(|w| (w[1] - w[0]).abs() < 0.04), "no jump");
        assert!((v.iter().sum::<f64>() / 7500.0 - 27.0 / 75.0).abs() < 0.01);
        assert!(j.blows(1e7 + 5.0) == j.blows((1e7 + 5.0) % 75.0));
    }

    /// Every jet of a world stands on a mouth its bake dug, on the map the game itself makes.
    #[test]
    fn the_jets_stand_on_the_mouths_the_bake_dug() {
        let row = BODIES.iter().find(|r| r.name == "Triton").unwrap();
        let bake = row.bake.as_ref().unwrap();
        let m = crate::bake::mars::get(&bake.0, 7, 1312, bake.2.as_ref().unwrap());
        let g = crate::bake::grid::Grid::new(m.m as usize, m.radius());
        let jets = of_map(&m);
        assert_eq!(jets.len(), triton::GEYSERS);
        let mouth = crusts::first(m.version) + triton::MOUTH;
        assert!(jets.iter().all(|j| m.biome[g.locate(j.mouth) as usize] == mouth));
    }

    /// The gas goes up the leaning column and out of its side; a thing thrown up in it leaves by the side it was on, and one beside it goes on
    /// as it went.
    #[test]
    fn the_gas_throws_out_of_its_side() {
        let j = jet();
        let at = |x: f64, y: f64| DVec3::new(x, 500.0 + y, 0.0);
        assert_eq!(j.flow(at(0.0, 0.0), 5.0), DVec3::new(2.6, 26.0, 0.0));
        let (left, right) = (j.flow(at(-3.0, 0.0), 5.0), j.flow(at(3.0, 0.0), 5.0));
        assert!(left.x < 0.0 && right.x > 2.0 && left.y == right.y, "{left} {right}");
        assert_eq!(j.throw(at(9.0, 0.0), DVec3::X, 5.0, 0.1), DVec3::X);
        for x in [-3.0, 3.0] {
            let (mut p, mut v, mut top) = (at(x, 0.0), DVec3::ZERO, 0.0f64);
            for k in 0..600 {
                v = j.throw(p, v - DVec3::Y * 0.8 * 0.05, k as f64 * 0.05, 0.05);
                p += v * 0.05;
                if p.y < 500.0 {
                    break;
                }
                top = top.max(p.y - 500.0);
            }
            assert!(top > 30.0 && p.x * x.signum() > j.wide + 1.0, "from {x}: {top:.0} m up, down at {:.0}", p.x);
        }
        assert_eq!((j.share(20.0, 0.0), j.share(785.0, 0.0) < 0.11), (1.0, true));
    }

    /// The gas is fastest at the mouth's middle, none beside the column, over it, under it or between blows.
    #[test]
    fn the_gas_is_in_the_column_alone() {
        let j = jet();
        let at = |x: f64, y: f64, t: f64| j.gas(DVec3::new(x, 500.0 + y, 0.0), t);
        assert_eq!(at(0.0, 0.0, 5.0), 26.0);
        assert!(at(0.0, 80.0, 5.0) < 13.0 && at(8.0, 80.0, 5.0) > 12.9, "it leans with the wind");
        for (x, y, t) in [(6.0, 0.0, 5.0), (16.0, 161.0, 5.0), (0.0, -2.0, 5.0), (0.0, 0.0, 40.0)] {
            assert_eq!(at(x, y, t), 0.0, "{x} {y} {t}");
        }
        for t in 0..200 {
            let t = t as f64 + 0.5;
            assert_eq!(j.next_in(t).is_none(), j.blows(t) > 0.0, "{t}");
            assert!(j.next_in(t).is_none_or(|s| j.next_in(t + s - 0.1).is_some() && j.next_in(t + s + 0.1).is_none()), "{t}");
        }
        assert!(j.under(DVec3::new(2.0, 500.5, 0.0)) && !j.under(DVec3::new(4.0, 500.5, 0.0)) && !j.under(DVec3::new(0.0, 507.0, 0.0)));
    }
}
