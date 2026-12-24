//! Morning fog (ADR 0633): damp ground air that a clear, still night has cooled under its dew
//! point. From the live air's own humidity, wind, cloud and rain (`weather::Weather::here`) and how much of the night's
//! cooling is left at that place and moment, so it gathers before dawn, lies thickest at sunrise and burns off as the
//! sun climbs. Pure functions; the client draws it (post.wgsl `veil`).
use crate::same::Same;
use crate::sky::Sky;
use glam::DVec3;
use std::f64::consts::{PI, TAU};

/// How much a whole clear night's cooling adds to the ground air's humidity: the grid's columns are 128 m wide and the
/// lowest layer deep, and the few metres where fog lies go some 10 K colder, which holds near half the vapour. This,
/// `WET`, `FROM` and `WHOLE` were fitted over a year of live weather on the 6144 planet (`how_often`): a morning in nine
/// in the temperate forest, in fourteen on the grassland, in four on a coast, every other one high up, none in the desert.
const CHILL: f32 = 0.9;
/// What a place's wetness (`clutter::climate`: its rain, 0 to 1) adds or takes, from the middle: its soil's water.
const WET: f32 = 0.7;
/// The dampness at which fog begins, and at which it is whole.
const FROM: f32 = 1.1;
const WHOLE: f32 = 1.5;
/// The sun's height (sine) by which the morning has burnt it off: some 26 degrees, two and a half hours of the clock.
const BURNT: f64 = 0.44;
/// The column's wind that begins to stir it away and the one that leaves none, m/s (at the ground it blows half that).
const STIR: [f32; 2] = [4.0, 9.0];

fn step(a: f32, b: f32, x: f32) -> f32 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How much of a night's cooling the ground air at unit direction `up` of the home has in it at world time `t`, 0 to 1:
/// it grows from sunset to sunrise and is gone with the morning. A night shorter than 10 hours cools less.
pub fn cooled(sky: &Sky, t: f64, up: DVec3) -> f32 {
    let s = sky.sun_dir(t);
    let (lat, decl) = (up.z.clamp(-1.0, 1.0).asin_same(), s.z.clamp(-1.0, 1.0).asin_same());
    // half the day's arc: 0 where the sun does not rise, PI where it does not set
    let half = (-lat.tan_same() * decl.tan_same()).clamp(-1.0, 1.0).acos_same();
    if half >= PI - 1e-6 {
        return 0.0;
    }
    let night = TAU - 2.0 * half;
    let whole = (night / (TAU * 10.0 / 24.0)).min(1.0);
    let hour = sky.hour_angle(t, up);
    // what the morning has burnt off with the sun so high (sine)
    let burnt = |high: f64| 1.0 - step(0.0, BURNT as f32, high as f32) as f64;
    let left = if hour.abs() >= half {
        // (a night without end is as cold as its middle)
        if half <= 1e-6 { 0.7 } else { ((hour - half).rem_euclid(TAU) / night).min(1.0) }
    } else if hour < 0.0 {
        burnt(s.dot(up))
    } else {
        // (under a low winter noon some is left: it thins over the afternoon)
        burnt((lat - decl).cos_same()) * (1.0 - step(0.0, 1.0, (hour / half) as f32) as f64)
    };
    (left * whole) as f32
}

/// How thick the fog is, 0 (none) to 1, in air of `humidity` (0 to 1) over a place `wet` (0 to 1) under `cover` of cloud (0 to 1, which keeps the
/// night warm), `rain` mm an hour and `wind` m/s, with `cooled` of a night's cooling in it.
pub fn fog(humidity: f32, wet: f32, cooled: f32, cover: f32, rain: f32, wind: f32) -> f32 {
    let damp = humidity * (1.0 + CHILL * cooled * (1.0 - 0.6 * cover.clamp(0.0, 1.0))) + WET * (wet - 0.5);
    step(FROM, WHOLE, damp) * (1.0 - step(STIR[0], STIR[1], wind)) * (1.0 - 0.7 * step(0.3, 3.0, rain)) * step(0.0, 0.3, cooled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::{DAY, YEAR};

    /// The cooling grows all night, is most at sunrise, gone two and a half hours on, and none in the afternoon.
    #[test]
    fn a_night_cools_until_sunrise_and_the_morning_burns_it_off() {
        let sky = Sky::bare(crate::sky::TILT, YEAR);
        let up = DVec3::new(0.3, 0.8, 0.52).normalize();
        let day: Vec<(f64, f32)> = (0..480).map(|k| k as f64 / 480.0 * DAY).map(|t| (sky.sun_dir(t).dot(up), cooled(&sky, t, up))).collect();
        let (sun, most) = day.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        assert!(most > 0.95 && sun.abs() < 0.05, "most {most} with the sun at {sun}");
        assert!(day.iter().all(|&(s, c)| s < BURNT || c == 0.0), "none with the sun high");
        for w in day.windows(2) {
            assert!((w[1].1 - w[0].1).abs() < 0.05, "it does not jump: {w:?}");
        }
        // in a far northern winter the noon sun stands low: it still goes slowly, never at a stroke
        for lat in [50f64, 55.0, 60.0, 64.0] {
            let up = DVec3::new(0.0, lat.to_radians().cos(), lat.to_radians().sin());
            let all: Vec<f32> = (0..1920).map(|k| cooled(&sky, 0.75 * YEAR + k as f64 / 960.0 * DAY, up)).collect();
            let jump = all.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            assert!(jump < 0.05, "{lat} north: {jump} in a step");
        }
        // some fog of the damp still air there, none in the dry, the windy, or by day
        let still = |h: f32, wet: f32, c: f32| fog(h, wet, c, 0.0, 0.0, 1.0);
        assert!(still(0.9, 0.6, 1.0) > 0.9 && still(0.9, 0.6, 0.0) == 0.0 && still(0.35, 0.5, 1.0) == 0.0 && still(0.8, 0.1, 1.0) < 0.3);
        assert!(fog(0.9, 0.6, 1.0, 0.0, 0.0, 10.0) == 0.0, "the wind stirs it away");
        assert!(fog(0.8, 0.6, 1.0, 1.0, 0.0, 1.0) < still(0.8, 0.6, 1.0), "cloud keeps the night warm");
    }

    /// How often it comes: a year of live weather's dawns to /tmp/fog.txt or `FOG_OUT` (the biome, the humidity, the cooling,
    /// cover, rain and wind a column), for fitting the constants. `FOG_N=6144`: some 90 s.
    #[test]
    #[ignore = "a tool: writes the year's dawns"]
    fn how_often() {
        let size = std::env::var("FOG_N").ok().and_then(|v| v.parse().ok()).unwrap_or(1536);
        let map = crate::bake::shared(5, size);
        let c = map.climate.clone().expect("a climate");
        let mut w = crate::weather::Weather::new(&c, None, YEAR).unwrap();
        let (grid, cells) = (c.grid(), crate::bake::grid::Grid::bare(map.m as usize, 1.0));
        let sky = Sky::bare(crate::sky::TILT, YEAR);
        let mut out = String::new();
        for step in 0..(YEAR as u64 / 10) {
            let t = step as f64 * 10.0;
            w.tick(step * 40, t);
            w.tick(step * 40 + 20, t);
            let v = w.view();
            for k in (0..v.cover.len()).filter(|_| step % 6 == 0) {
                let d = grid.d(k as u32);
                if sky.sun_dir(t).dot(d).abs() < 0.06 && sky.hour_angle(t, d) < 0.0 {
                    let b = map.biome[cells.locate(d) as usize];
                    out += &format!("{b} {:.3} {:.2} {:.2} {:.2} {:.2}\n", w.humidity(d), cooled(&sky, t, d), v.cover[k], v.rain[k], v.wind[k][0].hypot(v.wind[k][1]));
                }
            }
        }
        std::fs::write(std::env::var("FOG_OUT").unwrap_or("/tmp/fog.txt".into()), out).unwrap();
    }
}
