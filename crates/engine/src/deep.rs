//! A gas planet's own air (its row's `[body.deep]`, data/bodies.toml): what it presses, how hot and heavy it is and how it
//! blows at any place in it, from space through its clouds and what
//! it is pressed to under them down to its bed. No state and no grid: every number follows from
//! the row, the place and the clock, so the server and every client reckon the same and a planet nobody is on costs nothing.
//!
//! The real laws with one liberty: heights are squeezed `SQUEEZE` times, as Terra's air ends 1.5 km up and not 100, so the air
//! that crushes lies two kilometres under the cloud tops, some minutes' sinking, and not a hundred. Each metre then stands for
//! `SQUEEZE` real ones: so much faster it grows heavier and hotter, and so much harder a metre of it brakes.
use crate::same::Same;
use crate::world::{World, AIR_TOP_M};
use glam::{DVec2, DVec3};
use serde::Deserialize;
use std::f64::consts::TAU;

/// How many real metres of height one of a gas planet's stands for.
pub const SQUEEZE: f64 = 32.0;
/// The most air a thing sinking in it feels, kg/m3 (squeezed): so the seas under the clouds let an ape down at some 4 m/s, not hold it for hours.
const THICKEST: f64 = 400.0;
const R_GAS: f64 = 8.314_462_618;
const T0K: f64 = 273.15;
/// A falling ape's drag area (its drag coefficient times its width across the fall), m2, and its weight, kg.
const APE_CDA: f64 = 0.7;
const APE_KG: f64 = 80.0;
/// The same of a loose stack as it falls: a brick's.
const STACK_CDA: f64 = 0.03;
const STACK_KG: f64 = 2.0;
/// How far under the cloud tops a loose stack is still followed, m: deeper it is out of sight and gone.
pub const LOST_M: f64 = 400.0;
/// What a ship's hull holds, Pa: it goes no deeper than this presses.
pub const HULL_PA: f64 = 1.0e6;
/// How much faster the bands blow deep down than at the cloud tops (the Galileo probe met a wind that doubled in its first 60 km),
/// and at what depth, m.
const DEEPER: (f64, f64) = (0.6, 1500.0);
/// How far over the cloud tops the great storm begins to rage, and how far under the lowest clouds it is over, m.
const RAGE_OVER: f64 = 150.0;
const RAGE_UNDER: f64 = 600.0;
/// The share of the winds left where the gas is pressed to a liquid.
const STILL: f64 = 0.04;

/// A row's `[body.deep]`.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Deep {
    /// At its cloud tops (the body's radius): the pressure, Pa, and the temperature, C.
    pub pa: f64,
    pub t: f64,
    /// Its gas's molar mass, kg/mol, and heat capacity at constant pressure, J/(kg K): with the pull, how fast it grows hotter with depth.
    pub molar: f64,
    pub cp: f64,
    /// Its winds against its own turning: [latitude in degrees, metres a second towards the east], south to north.
    pub winds: Vec<[f64; 2]>,
    /// How hard it gusts, up and down and sideways, m/s; most in the lowest cloud deck, where the thunderstorms are.
    pub gust: f64,
    /// Its great storm, if it has one.
    pub storm: Option<Storm>,
    /// The colours of its clear gas.
    pub hue: Hue,
    /// Its decks of cloud, the highest first.
    pub deck: Vec<Deck>,
    /// What its gas is pressed to under them, from the top down (up to `LAYERS`).
    #[serde(default)]
    pub layer: Vec<Layer>,
    /// What nothing sinks through, at the bottom of it all.
    pub bed: Option<Bed>,
}

/// What a diving craft catches in a layer or breaks off the bed: an item, one in so many seconds.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Gift {
    pub item: String,
    pub seconds: f64,
}

/// The most layers under the clouds.
pub const LAYERS: usize = 3;

/// One state its gas is pressed to under the clouds. It comes on over `ease` metres: past its critical point a gas thickens to a liquid with no
/// surface anywhere.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    /// What it is, for the player: "liquid hydrogen", and a sentence on what happens there.
    pub name: String,
    pub tells: String,
    pub looks: Looks,
    /// Metres under the cloud tops where it is all there, and over how many metres above that it comes on.
    pub from: f64,
    pub ease: f64,
    /// There: Pa, C and kg/m3.
    pub pa: f64,
    pub t: f64,
    pub rho: f64,
    /// How far one sees in it, m, and its colours, linear: what lies in shade, what gives light, and its drops', gems' or sparks'.
    pub see: f32,
    pub dark: [f32; 3],
    pub glow: [f32; 3],
    pub fine: [f32; 3],
    /// What a diving craft catches there.
    pub gives: Option<Gift>,
}

/// How a layer is drawn (client low.wgsl).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Looks {
    /// Shining currents through a clear liquid.
    Liquid = 1,
    /// Drops falling through it.
    Drops = 2,
    /// Gems falling through it.
    Gems = 3,
    /// Liquid metal, with the currents that make the planet's magnetic field sparking in it.
    Metal = 4,
}

/// The bottom of a gas planet.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Bed {
    pub name: String,
    pub tells: String,
    /// Metres under the cloud tops, and there Pa, C and kg/m3.
    pub at: f64,
    pub pa: f64,
    pub t: f64,
    pub rho: f64,
    /// Its colour and what glows in its cracks, linear.
    pub colour: [f32; 3],
    pub seam: [f32; 3],
    /// What a diving craft that rests on it breaks off.
    pub gives: Option<Gift>,
}

/// The colours of a gas planet's clear gas, linear red, green and blue (client deep.wgsl).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Hue {
    /// What it gives back of the light: high over the clouds, among the top ones, and from some 1,600 m down.
    pub high: [f32; 3],
    pub mid: [f32; 3],
    pub low: [f32; 3],
    /// The sky's round one who is in it.
    pub sky: [f32; 3],
    /// How much of the sunlight it takes a metre of depth: what it takes least is the light left far down.
    pub takes: [f32; 3],
}

/// A storm that never ends: an oval that turns with the planet, its winds round it.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Storm {
    /// Its middle, degrees of longitude and latitude in the planet's own turning frame, and its half width and half height, degrees.
    pub at: [f64; 2],
    pub half: [f64; 2],
    /// Its fastest wind, m/s, anticlockwise seen from above (under 0: clockwise).
    pub wind: f64,
}

/// One deck of cloud.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    /// What it is of, for the player: "ammonia ice".
    pub name: String,
    /// Metres under the cloud tops where it begins and ends (its top may stand over them: under 0).
    pub from: f64,
    pub to: f64,
    /// The light it gives back, linear red, green and blue; the highest deck's is the planet's own bands' instead.
    pub colour: [f32; 3],
    /// Metres a third of the light comes through where it is thickest, and how much of its layer is cloud, 0 to 1.
    pub thick: f32,
    pub cover: f32,
    /// Whether lightning strikes in it.
    #[serde(default)]
    pub lightning: bool,
}

/// The air at one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Here {
    pub body: usize,
    /// Metres over the cloud tops; under them less than 0.
    pub over: f64,
    pub pa: f64,
    /// C.
    pub t: f64,
    /// kg/m3.
    pub rho: f64,
    /// How the air moves in the body's frame, which does not turn with it: the planet's own turning and its wind, m/s.
    pub vel: DVec3,
    /// Of that the bands' and the storm's own steady wind, without the turning and the gusts, m/s.
    pub flow: DVec3,
    /// The share it takes things along by: 1 in the thick of it, 0 where it ends.
    pub share: f64,
    /// How the planet's great storm rages here: 1 where its winds are fastest, 0 out of it (`Deep::rage`).
    pub rage: f64,
}

impl Deep {
    pub fn check(&self) -> Result<(), String> {
        let ok = |what: &str, good: bool| if good { Ok(()) } else { Err(format!("deep: {what}")) };
        let all = [self.pa, self.t, self.molar, self.cp].into_iter().chain(self.deck.iter().flat_map(|d| [d.from, d.to, d.thick as f64])).chain(self.storm.iter().flat_map(|s| [s.at[0], s.at[1], s.half[0], s.half[1]]));
        ok("every number is finite", all.into_iter().all(f64::is_finite))?;
        ok("a hue's colours are 0 to 1", [self.hue.high, self.hue.mid, self.hue.low, self.hue.sky].iter().flatten().all(|c| (0.0..=1.0).contains(c)))?;
        ok("a hue takes 0 to 0.1 of the light a metre", self.hue.takes.iter().all(|c| (0.0..=0.1).contains(c)))?;
        ok("pa, molar and cp are over 0", self.pa > 0.0 && self.molar > 0.0 && self.cp > 0.0)?;
        ok("t is over absolute zero, C", self.t > -T0K)?;
        ok("cp is more than the gas constant over its molar mass", self.cp * self.molar > R_GAS)?;
        ok("winds go from south to north, two at least, within 90 degrees", self.winds.len() >= 2 && self.winds.windows(2).all(|w| w[0][0] < w[1][0]) && self.winds.iter().all(|w| w[0].abs() <= 90.0 && w[1].abs() < 1000.0))?;
        ok("gust is 0 to 100 m/s", (0.0..=100.0).contains(&self.gust))?;
        ok("a storm has a size, within 80 degrees, its wind under 1000 m/s", self.storm.is_none_or(|s| s.wind.abs() < 1000.0 && s.half[0] > 0.0 && s.half[1] > 0.0 && s.at[1].abs() < 80.0))?;
        ok("one to three decks, each under the one before, thick over 0 and cover over 0, to 1", (1..=3).contains(&self.deck.len()) && self.deck.iter().all(|d| d.from < d.to && d.thick > 0.0 && d.cover > 0.0 && d.cover <= 1.0) && self.deck.windows(2).all(|d| d[0].to <= d[1].from))?;
        let last = self.deck.last().map_or(0.0, |d| d.to);
        ok("up to three layers, and a bed under them", self.layer.len() <= LAYERS && (self.layer.is_empty() || self.bed.is_some()))?;
        ok("a layer comes on under the one before and the clouds", self.layer.iter().all(|l| l.ease > 0.0 && l.see > 0.0) && self.layer.first().is_none_or(|l| l.from - l.ease >= last) && self.layer.windows(2).all(|l| l[1].from - l[1].ease >= l[0].from))?;
        ok("the bed is under every layer", self.bed.as_ref().is_none_or(|b| b.at > self.layer.last().map_or(last, |l| l.from)))?;
        ok("a gift takes some time", self.layer.iter().filter_map(|l| l.gives.as_ref()).chain(self.bed.iter().filter_map(|b| b.gives.as_ref())).all(|g| g.seconds >= 1.0 && !g.item.is_empty()))?;
        ok("layers and bed have names, and colours of 0 to 1", self.layer.iter().map(|l| (&l.name, [l.dark, l.glow, l.fine])).chain(self.bed.iter().map(|b| (&b.name, [b.colour, b.seam, b.seam]))).all(|(n, c)| !n.is_empty() && c.iter().flatten().all(|c| (0.0..=1.0).contains(c))))?;
        let down: Vec<_> = self.layer.iter().map(|l| (l.from, l.pa, l.t, l.rho)).chain(self.bed.iter().map(|b| (b.at, b.pa, b.t, b.rho))).collect();
        ok("with depth it presses harder and is hotter and heavier", down.iter().all(|a| a.0.is_finite() && a.1 > self.pa && a.2 > self.t && a.3 > 0.0) && down.windows(2).all(|a| a[0].1 < a[1].1 && a[0].2 < a[1].2 && a[0].3 < a[1].3))
    }

    /// How deep in its layers `depth` m is: which one, and what share of it is there (0 to 1); None over the first.
    pub fn layer_at(&self, depth: f64) -> Option<(usize, f64)> {
        let k = self.layer.iter().rposition(|l| depth > l.from - l.ease)?;
        Some((k, ((depth - self.layer[k].from) / self.layer[k].ease + 1.0).min(1.0)))
    }

    /// Kelvin a metre it grows hotter with depth under a pull of `g`: dry air's own rate, squeezed.
    pub fn lapse(&self, g: f64) -> f64 {
        g * SQUEEZE / self.cp
    }

    /// Pressure, Pa, temperature, C, and density, kg/m3, `over` m over the cloud tops under a pull of `g`: under them the pressure that
    /// goes with air that sinks and warms by its own weight; over them even in heat and thinning, to none at `AIR_TOP_M`.
    /// From where its first layer comes on it goes by the row's own numbers, even in its logarithm from each to the next.
    pub fn at(&self, over: f64, g: f64) -> (f64, f64, f64) {
        let top = self.layer.first().map_or(f64::INFINITY, |l| l.from - l.ease);
        if -over <= top {
            return self.gas(over, g);
        }
        let (pa, t, rho) = self.gas(-top, g);
        let mut a = (top, pa, t, rho);
        for b in self.layer.iter().map(|l| (l.from, l.pa, l.t, l.rho)).chain(self.bed.iter().map(|b| (b.at, b.pa, b.t, b.rho))) {
            if -over < b.0 {
                let x = (-over - a.0) / (b.0 - a.0);
                let to = |a: f64, b: f64| a * (b / a).powf_same(x);
                return (to(a.1, b.1), to(a.2 + T0K, b.2 + T0K) - T0K, to(a.3, b.3));
            }
            a = b;
        }
        (a.1, a.2, a.3)
    }

    /// `at` as a gas alone would have it.
    fn gas(&self, over: f64, g: f64) -> (f64, f64, f64) {
        let k0 = self.t + T0K;
        let (pa, k) = if over < 0.0 {
            let k = k0 - over * self.lapse(g);
            (self.pa * (k / k0).powf_same(self.cp * self.molar / R_GAS), k)
        } else {
            (self.pa * (-over * self.molar * g * SQUEEZE / (R_GAS * k0)).exp_same() * crate::world::air_left(over), k0)
        };
        (pa, k - T0K, pa * self.molar / (R_GAS * k))
    }

    /// How far under the cloud tops the air presses `pa`, m (over them less than 0, to `AIR_TOP_M`).
    pub fn depth(&self, pa: f64, g: f64) -> f64 {
        let k0 = self.t + T0K;
        (k0 * (pa / self.pa).max(1e-9).powf_same(R_GAS / (self.cp * self.molar)) - k0) / self.lapse(g)
    }

    /// `depth` in its layers too, whose pressures are the row's own: how deep it presses `pa`, m; endless for more than its bed has.
    pub fn depth_of(&self, pa: f64, g: f64) -> f64 {
        let last = self.bed.as_ref().map(|b| b.at).or(self.layer.last().map(|l| l.from)).unwrap_or(0.0);
        if self.layer.is_empty() || pa <= self.at(-self.layer[0].from + self.layer[0].ease, g).0 {
            return self.depth(pa, g);
        }
        if pa > self.at(-last, g).0 {
            return f64::INFINITY;
        }
        let (mut lo, mut hi) = (0.0, last);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if self.at(-mid, g).0 < pa { lo = mid } else { hi = mid }
        }
        hi
    }

    /// What a craft there catches, `depth` m under the cloud tops: off the bed on which it `rests`, or in a layer that is all there.
    pub fn gives(&self, depth: f64, rests: bool) -> Option<&Gift> {
        if rests { self.bed.as_ref()?.gives.as_ref() } else { self.layer_at(depth).filter(|l| l.1 > 0.6).and_then(|l| self.layer[l.0].gives.as_ref()) }
    }

    /// The bands' wind towards the east at sine of latitude `z`, m/s at the cloud tops.
    pub fn band(&self, z: f64) -> f64 {
        let lat = z.clamp(-1.0, 1.0).asin_same().to_degrees();
        let k = self.winds.partition_point(|w| w[0] <= lat);
        match (k.checked_sub(1).map(|k| self.winds[k]), self.winds.get(k)) {
            (Some(a), Some(b)) => {
                let x = (lat - a[0]) / (b[0] - a[0]);
                a[1] + (b[1] - a[1]) * x * x * (3.0 - 2.0 * x)
            }
            (Some(a), None) => a[1],
            (None, b) => b.map_or(0.0, |b| b[1]),
        }
    }

    /// Where `d` (a unit, in axes that turn with the planet) lies in its great storm: from the storm's middle, in its half widths and heights.
    fn in_storm(&self, d: DVec3) -> Option<(Storm, DVec2, DVec2)> {
        let s = self.storm?;
        let (at, half) = (DVec2::from(s.at) * TAU / 360.0, DVec2::from(s.half) * TAU / 360.0);
        let turn = (d.y.atan2_same(d.x) - at.x) / TAU;
        Some((s, half, DVec2::new((turn - turn.round()) * TAU * at.y.cos_same(), d.z.clamp(-1.0, 1.0).asin_same() - at.y) / half))
    }

    /// How the great storm rages at `d` `depth` m under the cloud tops, 0 to 1: a wall of racing cloud round a calmer eye, from
    /// just over the tops to under the thunder clouds.
    pub fn rage(&self, d: DVec3, depth: f64) -> f64 {
        let ease = |x: f64| x.clamp(0.0, 1.0).powi_same(2) * (3.0 - 2.0 * x.clamp(0.0, 1.0));
        let foot = self.deck.last().map_or(0.0, |k| k.to);
        let deep = ease((depth + RAGE_OVER) / RAGE_OVER) * (1.0 - ease((depth - foot) / RAGE_UNDER));
        if deep <= 0.0 {
            return 0.0;
        }
        self.in_storm(d).map_or(0.0, |(_, _, x)| {
            let s = x.length();
            deep * (0.3 + 0.7 * ease(s / 0.35)) * (1.0 - ease((s - 1.0) / 0.5))
        })
    }

    /// The wind at `d` (from the planet's middle, a unit, in axes that turn with it), `depth` m under the cloud tops, `r` m from the middle,
    /// at time `t`: against the planet's own turning, in those axes, m/s.
    pub fn wind(&self, d: DVec3, r: f64, depth: f64, t: f64) -> DVec3 {
        let [flow, gust] = self.winds_at(d, r, depth, t);
        flow + gust
    }

    /// `wind` as its steady part and its gusts.
    fn winds_at(&self, d: DVec3, r: f64, depth: f64, t: f64) -> [DVec3; 2] {
        let east = DVec3::Z.cross(d).try_normalize().unwrap_or(DVec3::X);
        let north = d.cross(east);
        // (the jets end where the gas grows thick: under them all goes round as one, Juno's gravity readings)
        let thick = self.layer.first().map_or(0.0, |l| ((depth - l.from) / l.ease + 1.0).clamp(0.0, 1.0));
        let calm = 1.0 - (1.0 - STILL) * thick * thick * (3.0 - 2.0 * thick);
        let mut v = east * self.band(d.z) * (1.0 + DEEPER.0 * (depth / DEEPER.1).clamp(0.0, 1.0));
        if let Some((s, half, x)) = self.in_storm(d) {
            // (fastest where its rim is, still in its eye, gone two of its widths out)
            let s2 = x.length_squared();
            if s2 < 9.0 {
                let round = DVec2::new(-x.y * half.x, x.x * half.y).normalize_or_zero();
                let fast = s.wind * s2 * (1.0 - s2).exp_same();
                // (there its own wind is the wind: the bands part round it)
                v = v * (1.0 - (1.0 - s2 * s2 / 16.0).max(0.0)) + (east * round.x + north * round.y) * fast;
            }
        }
        // gusts: three waves of air a few hundred metres long, moving on
        let p = d * r;
        let storms = self.deck.iter().find(|k| k.lightning).map_or(0.0, |k| 1.0 - ((depth - 0.5 * (k.from + k.to)) / (k.to - k.from)).abs().min(1.0));
        let v = v * calm;
        let rage = self.rage(d, depth);
        let gust = calm * self.gust * (0.4 + 0.6 * storms + rage) * (depth / 150.0 + 0.6).clamp(0.0, 1.0);
        let wave = |a: DVec3, metres: f64, secs: f64, from: f64| (TAU * (p.dot(a) / metres + t / secs + from)).sin_same();
        let (a, b, c) = (wave(DVec3::new(0.6, 0.8, 0.0), 710.0, 37.0, 0.0), wave(DVec3::new(-0.48, 0.36, 0.8), 430.0, 23.0, 0.3), wave(DVec3::new(0.64, -0.48, 0.6), 270.0, 13.0, 0.7));
        // (in the great storm short hard ones on top, which throw one about)
        let hit = if rage > 0.0 {
            let (e, f) = (wave(DVec3::new(0.8, 0.0, 0.6), 130.0, 4.1, 0.1), wave(DVec3::new(0.0, 0.6, -0.8), 90.0, 2.7, 0.6));
            (d * (e * f) + east * (0.6 * f) + north * (0.6 * e)) * (rage * self.gust)
        } else {
            DVec3::ZERO
        };
        [v, (d * (0.6 * a + 0.4 * c) + east * (0.5 * b + 0.3 * c) + north * (0.5 * b - 0.3 * a)) * gust + hit]
    }

    /// The speed `v` of a thing in this air after `dt` s of its drag, if the air of `rho` kg/m3 moves at `air`: `cda` m2 of it against `kg`.
    fn braked(v: DVec3, air: DVec3, rho: f64, cda: f64, kg: f64, dt: f64) -> DVec3 {
        let rel = v - air;
        air + rel / (1.0 + 0.5 * (rho * SQUEEZE).min(THICKEST) * cda / kg * rel.length() * dt)
    }

    /// Its deck of cloud at `depth` m under the cloud tops, by its place in the list.
    pub fn deck_at(&self, depth: f64) -> Option<usize> {
        self.deck.iter().position(|d| (d.from..d.to).contains(&depth))
    }
}

impl World {
    /// The air of the gas planet round `p` (a place in its frame); None out of every such air.
    pub fn deep_at(&self, p: DVec3) -> Option<Here> {
        // (its sphere of influence is far wider than its air, so a place in its air is in its frame)
        let body = (0..self.bodies.len()).find(|&i| self.bodies[i].gas && (p - self.bodies[i].centre).length_squared() < (self.bodies[i].radius + AIR_TOP_M).powi_same(2))?;
        let deep = self.rows.get(body)?.deep.as_ref()?;
        let b = &self.bodies[body];
        let (r, over) = ((p - b.centre).length(), (p - b.centre).length() - b.radius);
        let d = (p - b.centre) / r.max(1e-6);
        let (pa, t, rho) = deep.at(over, self.surface_g(body));
        let (spin, a) = self.gas_turn(body);
        // (its winds in axes that turn with it, back in the frame's)
        let to = |v: DVec3, a: f64| {
            let (s, c) = a.sin_cos_same();
            DVec3::new(v.x * c - v.y * s, v.x * s + v.y * c, v.z)
        };
        let turned = to(d, -a);
        let [flow, gust] = deep.winds_at(turned, r, -over, self.time).map(|v| to(v, a));
        let share = crate::world::air_left(over);
        Some(Here { body, over, pa, t, rho, vel: DVec3::Z.cross(p - b.centre) * spin + flow + gust, flow, share, rage: deep.rage(turned, -over) })
    }

    /// How fast gas body `b` turns, rad/s, and how far it has turned now (its row's `day`; its frame stands still, `Body::day`).
    pub fn gas_turn(&self, b: usize) -> (f64, f64) {
        let Some(day) = self.rows.get(b).and_then(|r| r.day).map(|d| d * crate::sky::DAY) else { return (0.0, 0.0) };
        (TAU / day, (TAU * self.time.rem_euclid(self.sky.repeat) / day).rem_euclid(TAU))
    }

    /// The way from the middle of gas body `b` to where its great storm rages most now (a unit, in its frame); None without one.
    pub fn storm_way(&self, b: usize) -> Option<DVec3> {
        let s = self.rows.get(b)?.deep.as_ref()?.storm?;
        let (lon, lat) = (s.at[0].to_radians() + self.gas_turn(b).1, (s.at[1] + 0.7 * s.half[1]).to_radians());
        Some(DVec3::new(lon.cos_same() * lat.cos_same(), lon.sin_same() * lat.cos_same(), lat.sin_same()))
    }

    /// How far from the middle of gas body `b` nothing sinks any deeper, m: its row's bed, or where its gas is pressed to liquid metal
    /// (`iron`). (A tiny world's planet still keeps a third of its radius under it.)
    pub fn gas_floor(&self, b: usize) -> f64 {
        let r = self.bodies[b].radius;
        self.rows.get(b).and_then(|w| Some((w, w.deep.as_ref()?))).map_or(r, |(w, d)| d.bed.as_ref().map_or(r * w.makeup.iron, |b| (r - b.at).max(r / 3.0)))
    }

    /// Whether `p` is in or right on a body of blocks, a ship's: it is carried by that, and out of the wind.
    pub fn in_a_hull(&self, p: DVec3) -> bool {
        self.rigid.list.iter().any(|b| {
            b.loose.is_none() && !b.debris && {
                let l = b.to_local(p);
                l.cmpge(DVec3::splat(-1.0)).all() && l.cmple(b.dims.as_dvec3() + 1.0).all()
            }
        })
    }

    /// Whether nothing can stop a move of `far` m from `p`: in a gas planet's air (no blocks there), off its floor, and no body of blocks near.
    pub fn open_gas(&self, p: DVec3, far: f64) -> bool {
        let Some(air) = self.deep_at(p) else { return false };
        air.over + self.bodies[air.body].radius - self.gas_floor(air.body) > far && self.rigid.list.iter().all(|b| b.loose.is_some() || b.pos.distance(p) > far + b.dims.as_dvec3().length())
    }

    /// How far the bed under `p` turns in `dt` s, if `p` is on a gas planet's bed: its body, and radians about its pole (its frame stands still).
    pub fn bed_turn(&self, p: DVec3, dt: f64) -> Option<(usize, f64)> {
        let i = (0..self.bodies.len()).find(|&i| self.bodies[i].gas && (p - self.bodies[i].centre).length_squared() < (self.gas_floor(i) + 0.1).powi_same(2))?;
        self.rows.get(i)?.deep.as_ref()?;
        Some((i, self.gas_turn(i).0 * dt))
    }

    /// How low a ship may go in gas body `b`'s air, m over its cloud tops (under 0): where it presses all a hull holds.
    pub fn hull_floor(&self, b: usize) -> f64 {
        self.rows.get(b).and_then(|r| r.deep.as_ref()).map_or(0.0, |d| (-d.depth(HULL_PA, self.surface_g(b)).max(0.0)).max(self.gas_floor(b) - self.bodies[b].radius))
    }
}

impl Here {
    /// The speed an ape falling at `v` keeps after `dt` s of this air.
    pub fn brakes_ape(&self, v: DVec3, dt: f64) -> DVec3 {
        Deep::braked(v, self.vel, self.rho, APE_CDA, APE_KG, dt)
    }
    /// The same of a loose stack.
    pub fn brakes_stack(&self, v: DVec3, dt: f64) -> DVec3 {
        Deep::braked(v, self.vel, self.rho, STACK_CDA, STACK_KG, dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phys::{self, Input, Player};

    const J: usize = 3;

    fn world() -> World {
        World::with_grid(6144, crate::bodies::moon_columns(6144), 1, None, None, 0.0, crate::world::GENERATION)
    }
    fn jove() -> &'static Deep {
        crate::bodies::BODIES[J].deep.as_ref().unwrap()
    }
    /// A place `over` m over Jupiter's cloud tops at a latitude in degrees.
    fn place(w: &World, lat: f64, over: f64) -> DVec3 {
        let (s, c) = lat.to_radians().sin_cos_same();
        w.bodies[J].centre + DVec3::new(c * 0.6, c * 0.8, s) * (w.bodies[J].radius + over)
    }

    /// The Galileo probe's readings: 1 bar at -108 C at the cloud tops, 22 bar at about 153 C where it went silent.
    #[test]
    fn it_presses_and_heats_as_the_probe_found() {
        let (d, g) = (jove(), world().surface_g(J));
        let (pa, t, rho) = d.at(0.0, g);
        assert!((pa - 1e5).abs() < 1.0 && (t + 108.0).abs() < 0.1 && (0.15..0.19).contains(&rho), "{pa} {t} {rho}");
        let deep = d.depth(22e5, g);
        let (pa, t, _) = d.at(-deep, g);
        assert!((pa / 22e5 - 1.0).abs() < 1e-9 && (120.0..180.0).contains(&t), "{t} C at 22 bar");
        assert!((1500.0..2500.0).contains(&deep), "22 bar at {deep} m");
        // all the way down it only grows heavier and hotter, and it ends where every air does
        let all: Vec<_> = (0..90).map(|k| d.at(1500.0 - 100.0 * k as f64, g)).collect();
        assert!(all.windows(2).all(|a| a[0].0 < a[1].0 && a[0].1 <= a[1].1 && a[0].2 < a[1].2));
        assert_eq!(all[0].0, 0.0);
        println!("bar, C, kg/m3 by depth: {:?}", [0.0, 500.0, 1000.0, 1500.0, 2000.0, 3000.0, 5000.0, 9300.0].map(|m| { let a = d.at(-m, g); (m, a.0 / 1e5, a.1, a.2) }));
    }

    /// Under the clouds of each gas planet lie its own layers, one running into the next with no step, down to its bed.
    #[test]
    fn every_gas_planet_has_layers_to_its_bed() {
        let w = world();
        for (name, layers, bed) in [("Jupiter", 3, "the core"), ("Saturn", 3, "the core"), ("Uranus", 2, "hot black ice"), ("Neptune", 2, "hot black ice")] {
            let i = w.rows.iter().position(|r| r.name == name).unwrap();
            let (d, g) = (w.rows[i].deep.as_ref().unwrap(), w.surface_g(i));
            let b = d.bed.as_ref().unwrap();
            assert_eq!((d.layer.len(), b.name.as_str()), (layers, bed), "{name}");
            assert!((w.bodies[i].radius - w.gas_floor(i) - b.at).abs() < 1.0, "{name}: its bed is where its row says");
            let all: Vec<_> = (0..=(b.at as usize / 10)).map(|k| d.at(-10.0 * k as f64, g)).collect();
            assert!(all.windows(2).all(|a| a[0].0 < a[1].0 && a[0].1 < a[1].1 && a[0].2 < a[1].2), "{name} only presses harder and grows hotter");
            assert!(all.windows(2).all(|a| a[1].0 / a[0].0 < 1.3 && a[1].2 / a[0].2 < 1.2), "{name}: no surface anywhere");
            for l in &d.layer {
                let (pa, t, rho) = d.at(-l.from, g);
                assert!((pa / l.pa - 1.0).abs() < 1e-6 && (t - l.t).abs() < 0.1 && (rho / l.rho - 1.0).abs() < 1e-6, "{name} {}", l.name);
                assert_eq!(d.layer_at(l.from).unwrap().1, 1.0);
            }
            assert_eq!((d.layer_at(d.layer[0].from - d.layer[0].ease), d.layer_at(1e9).unwrap().0), (None, layers - 1));
            // the jets do not reach so far down
            let u = DVec3::new(0.99, 0.0, 0.14).normalize();
            assert!(d.wind(u, w.gas_floor(i), b.at, 0.0).length() < 40.0 && d.wind(u, w.bodies[i].radius, 0.0, 0.0).length() > 30.0, "{name}");
        }
    }

    #[test]
    fn the_bands_blow_both_ways_and_the_storm_goes_round() {
        let d = jove();
        let at = |lat: f64| d.band(lat.to_radians().sin());
        assert!(at(7.0) > 80.0 && at(23.7) > 100.0 && at(-19.5) < -40.0, "{} {} {}", at(7.0), at(23.7), at(-19.5));
        let s = d.storm.unwrap();
        // north of its middle it blows west, south of it east: against the clock
        let v = |dlat: f64| {
            let (lon, lat) = (s.at[0].to_radians(), (s.at[1] + dlat).to_radians());
            let u = DVec3::new(lon.cos() * lat.cos(), lon.sin() * lat.cos(), lat.sin());
            d.wind(u, 46_000.0, 0.0, 0.0).dot(DVec3::Z.cross(u).normalize())
        };
        assert!(v(s.half[1]) < -60.0 && v(-s.half[1]) > 60.0, "{} {}", v(s.half[1]), v(-s.half[1]));
        // it rages in the storm, most out from its eye, and nowhere else
        let rage = |dlat: f64, depth: f64| {
            let (lon, lat) = (s.at[0].to_radians(), (s.at[1] + dlat).to_radians());
            d.rage(DVec3::new(lon.cos() * lat.cos(), lon.sin() * lat.cos(), lat.sin()), depth)
        };
        assert!(rage(0.7 * s.half[1], 100.0) > 0.99 && rage(0.0, 100.0) < 0.35);
        assert_eq!((rage(2.0 * s.half[1], 100.0), rage(0.7 * s.half[1], -500.0), rage(0.7 * s.half[1], 5000.0)), (0.0, 0.0, 0.0));
        // and nowhere is it more than a storm
        for k in 0..4000 {
            let u = DVec3::new((k as f64 * 1.7).sin(), (k as f64 * 2.3).cos(), (k as f64 * 0.013).sin()).normalize();
            let w = d.wind(u, 46_000.0, (k % 40) as f64 * 100.0, k as f64);
            assert!(w.is_finite() && w.length() < 330.0, "{w}");
        }
    }

    /// Whoever steps off over the clouds sinks through them, carried along by the air, slower the deeper, and is stopped by nothing
    /// before the metal.
    #[test]
    fn a_player_sinks_into_the_clouds_and_drifts_with_them() {
        let mut w = world();
        let mut p = Player::at(place(&w, 10.0, 300.0), DVec3::Z);
        let (mut at, mut speeds) = (Vec::new(), Vec::new());
        for k in 0..60 * 150 {
            phys::step(&w, &mut p, &Input::default(), phys::DT);
            w.time += phys::DT;
            let h = w.deep_at(p.pos).unwrap();
            assert!(!p.on_ground);
            if k % 600 == 599 {
                at.push(-h.over);
                speeds.push((p.vel - h.vel).length());
            }
        }
        println!("depth every 10 s {at:.0?}\nspeed in the air {speeds:.1?}");
        assert!(at.windows(2).all(|a| a[1] > a[0]), "{at:?}");
        assert!((1500.0..3500.0).contains(at.last().unwrap()), "two and a half minutes down: {at:?}");
        assert!(speeds[0] > speeds[14] && speeds[0] < 60.0, "{speeds:?}");
        assert!(speeds.iter().all(|s| s.is_finite()));
    }

    /// At its bed it ends: a player there stands, and one found deeper is put back on it.
    #[test]
    fn its_bed_is_the_floor() {
        let w = world();
        let floor = w.gas_floor(J) - w.bodies[J].radius;
        assert!((-12401.0..-12399.0).contains(&floor), "{floor}");
        for from in [floor + 5.0, floor - 0.5, floor - 1000.0] {
            let mut p = Player::at(place(&w, 30.0, from), DVec3::Z);
            for _ in 0..240 {
                phys::step(&w, &mut p, &Input::default(), phys::DT);
            }
            let over = (p.pos - w.bodies[J].centre).length() - w.gas_floor(J);
            assert!(p.on_ground && (0.0..0.1).contains(&over), "from {from}: {over}");
        }
    }

    /// The bed turns with its planet, and who stands on it with it.
    #[test]
    fn who_stands_on_the_bed_turns_with_it() {
        let mut w = world();
        let mut p = Player::at(place(&w, 10.0, w.gas_floor(J) - w.bodies[J].radius + 0.01), DVec3::Z);
        let own = |w: &World, p: DVec3| glam::DQuat::from_rotation_z(-w.gas_turn(J).1) * (p - w.bodies[J].centre);
        let mut step = |w: &mut World| {
            for _ in 0..120 {
                phys::step(w, &mut p, &Input::default(), phys::DT);
                w.time += phys::DT;
            }
            assert!(p.on_ground);
            (own(w, p.pos), p.pos)
        };
        let (a, b) = (step(&mut w), step(&mut w));
        assert!(a.0.distance(b.0) < 0.05 && a.1.distance(b.1) > 400.0, "{} {}", a.0.distance(b.0), a.1.distance(b.1));
    }

    /// A spectator goes along with the air it watches, to the bed and no deeper.
    #[test]
    fn a_ghost_goes_along_with_it() {
        let w = world();
        let mut p = Player::at(place(&w, 10.0, -9000.0), DVec3::Z);
        phys::ghost(&w, &mut p, &Input::default(), phys::DT);
        assert!(p.vel.distance(w.deep_at(p.pos).unwrap().vel) < 1.0, "{}", p.vel);
        let mut p = Player::at(place(&w, 10.0, -3e4), DVec3::Z);
        phys::ghost(&w, &mut p, &Input::default(), phys::DT);
        assert!((p.pos.distance(w.bodies[J].centre) - w.gas_floor(J) - phys::GHOST_FLOOR).abs() < 1e-6);
    }

    /// Flying in it is flying against the air, not against the stars: with no key held the clouds stand still round a flyer. Over the
    /// air nothing carries it.
    #[test]
    fn a_flyer_hangs_in_the_moving_air() {
        let w = world();
        let fly = Input { fly: 20.0, ..Default::default() };
        let mut p = Player::at(place(&w, 0.0, -300.0), DVec3::Z);
        phys::step(&w, &mut p, &fly, phys::DT);
        let air = w.deep_at(p.pos).unwrap().vel;
        assert!((p.vel - air).length() < 1.0 && air.length() > 100.0, "{} against {air}", p.vel);
        let mut p = Player::at(place(&w, 0.0, 1600.0), DVec3::Z);
        phys::step(&w, &mut p, &fly, phys::DT);
        assert_eq!(p.vel, DVec3::ZERO);
    }

    /// Only a gas planet has it, and only near.
    #[test]
    fn nowhere_else_has_it() {
        let w = world();
        for i in (0..w.bodies.len()).filter(|&i| w.rows[i].deep.is_none()) {
            assert_eq!(w.deep_at(w.bodies[i].centre + DVec3::Y * w.bodies[i].radius), None);
        }
        assert_eq!(w.deep_at(place(&w, 0.0, 1501.0)), None);
        assert!((-1500.0..-900.0).contains(&w.hull_floor(J)), "{}", w.hull_floor(J));
    }

    /// `cargo test -p engine --release deep_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement"]
    fn deep_cost() {
        let w = world();
        let (n, p) = (200_000, place(&w, -20.0, -700.0));
        let t = std::time::Instant::now();
        let s: f64 = (0..n).map(|k| w.deep_at(p + DVec3::X * k as f64 * 1e-3).unwrap().rho).sum();
        println!("deep_at {:.0} ns ({s:.0})", t.elapsed().as_secs_f64() * 1e9 / n as f64);
        let mut me = Player::at(p, DVec3::Z);
        let t = std::time::Instant::now();
        for _ in 0..6000 {
            phys::step(&w, &mut me, &Input::default(), phys::DT);
        }
        println!("a player's step in it {:.1} us", t.elapsed().as_secs_f64() * 1e6 / 6000.0);
        let mut me = Player::at(w.bodies[0].centre + w.bodies[0].spawn * (w.bodies[0].radius + 700.0), DVec3::X);
        let t = std::time::Instant::now();
        for _ in 0..600 {
            phys::step(&w, &mut me, &Input::default(), phys::DT);
        }
        println!("a player's step falling on Terra {:.1} us", t.elapsed().as_secs_f64() * 1e6 / 600.0);
    }
}
