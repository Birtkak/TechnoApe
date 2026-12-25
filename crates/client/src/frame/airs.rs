//! What stands in the air and the night sky (ADR 0633): the morning fog and the rainbow as post.wgsl
//! `fs_veil` draws them, the comet and the shooting star as shader_sky_fx.wgsl does.
use super::*;

/// The morning fog's take of the view a metre where it lies thickest: half of it in 17 m, a fiftieth left at 100.
const FOG_M: f32 = 0.04;
/// Whole up to `FOG_LID` m over the country's mean, and thinner by e with every `FOG_H` m over that.
const FOG_LID: f64 = 12.0;
const FOG_H: f32 = 16.0;
/// How long the fog and the bow take to follow the air's numbers, s: they come a few times a minute.
const EASE_S: f32 = 6.0;

/// The fog now (`App::fog_here`).
#[derive(Clone, Copy, Default)]
pub(super) struct Fogged {
    /// how thick it is where it lies, 0 to 1
    pub thick: f32,
    /// the share of it round the eye
    pub eye: f32,
    /// the radius up to which it is whole, m, and how near the eye it begins (under a roof some metres off)
    pub foot: f32,
    pub near: f32,
}

/// How bright a rainbow stands, 0 to 1: `sun` the share of the sun's light that comes through where the eye stands and the
/// way it comes from, `rain` mm an hour on the other side, `high` the sine of the sun's height (from 42 degrees up the whole bow
/// is under the horizon), `day` the day's share.
pub(super) fn bow(sun: f32, rain: f32, high: f32, day: f32) -> f32 {
    let up = |a: f32, b: f32, x: f32| ((x - a) / (b - a)).clamp(0.0, 1.0);
    sun * up(0.3, 1.5, rain) * up(0.02, 0.1, high) * (1.0 - up(0.62, 0.70, high)) * day
}

impl App {
    /// The comet and the shooting star in the camera's frame (`Globals::comet`).
    pub(super) fn comet_sky(&self, cf: usize, pos: DVec3, day: f32, air: f32) -> [[f32; 4]; 5] {
        let mut out = [[0.0; 4]; 5];
        if self.home() == Menu::Title || self.args.get("comet", 1) == 0 {
            return out;
        }
        let (sky, t) = (&self.world.sky, self.world.time);
        let turn = self.world.pose(cf, t).rot.inverse();
        let to = |d: DVec3, w: f64| (turn * d).as_vec3().extend(w as f32).to_array();
        // (the ground hides those under the horizon; from space none)
        let up = if air > 0.05 { (self.world.pose(cf, t).rot * (pos - self.world.bodies[cf].centre)).normalize_or_zero() } else { DVec3::ZERO };
        if let Some(s) = engine::comets::brightest(sky, self.world.to_inertial(pos), up, t) {
            out[..3].copy_from_slice(&[to(s.head, s.bright), to(s.gas, 0.0), to(s.dust, 0.0)]);
        }
        // (a shooting star burns in the air: none over a world without, nor by day)
        if air > 0.05 && day < 0.6 {
            if let Some(s) = engine::comets::streak(sky, t) {
                (out[3], out[4]) = (to(s.head, s.bright * air as f64), to(s.tail, 0.0));
            }
        }
        out
    }

    /// The morning fog round the camera, `fog` the server's number for the place (`weather::Here::fog`).
    pub(super) fn fog_here(&mut self, dt: f32, none: bool, p: &Pose, fog: f32) -> Fogged {
        let fog = if none { 0.0 } else { self.args.0.get("fog").and_then(|v| v.parse().ok()).unwrap_or(fog) };
        let thick = self.fall.ease(0, fog, if self.shot.is_some() { 1.0 } else { 1.0 - (-dt / EASE_S).exp() });
        if none || thick < 0.004 || self.world.water_surface(p.pos).is_some() || self.world.lava_at(p.pos) {
            return Fogged::default();
        }
        let b = &self.world.bodies[0];
        let rel = p.pos - b.centre;
        let (d, r) = (rel.normalize(), rel.length());
        // (on the mean of the country about: it fills the valleys and the hills stand out of it; the sea's level is ground too)
        let foot = b.radius + ring_mean(b.radius, d, |d| b.top(d)) + FOG_LID;
        let ground = b.top(d);
        // none down a cave: gone 8 m under the ground
        let thick = thick * (1.0 - (ground - 2.0 - r) as f32 / 8.0).clamp(0.0, 1.0);
        // (nor from far over it: it is this place's morning, not the whole planet's; gone 300 m up)
        let thick = thick * (1.0 - (r - foot - 100.0) as f32 / 200.0).clamp(0.0, 1.0);
        let open = self.fall.over_head(&self.world, p.pos, dt);
        let open = if self.shot.is_some() { 1.0 } else { open };
        let eye = thick * (-((r - foot).max(0.0) as f32) / FOG_H).exp();
        Fogged { thick, eye, foot: foot as f32, near: (1.0 - open) * 14.0 }
    }

    /// How bright a rainbow stands round the camera now, 0 to 1 (`bow`), in rain across from the sun.
    pub(super) fn bow_here(&mut self, dt: f32, none: bool, p: &Pose, sun_at: DVec3, day: f32, air: f32) -> f32 {
        let b = &self.world.bodies[0];
        let up = (p.pos - b.centre).normalize();
        let (to_sun, high) = (sun_at.normalize(), up.dot(sun_at.normalize()) as f32);
        let want = if none || day <= 0.0 || air < 0.5 {
            0.0
        } else if let Some(k) = self.args.0.get("bow").and_then(|v| v.parse().ok()) {
            k
        } else {
            // the columns the light comes through and those the bow stands in
            let flat = (to_sun - up * up.dot(to_sun)).normalize_or_zero();
            let cell = |m: f64| crate::globe::sky_at(&self.sky.cur, (up + flat * (m / b.radius)).normalize()).map(engine::weather::decode);
            let clear = |m: f64| cell(m).map_or(0.0, |c| 1.0 - ((crate::weather::cl_cover(c.0) - 0.45) / 0.35).clamp(0.0, 1.0));
            let rain = [0.0, 150.0, 350.0, 600.0].iter().filter_map(|m| cell(-m)).filter(|c| c.4 > 1.0).map(|c| c.1).fold(0.0, f32::max);
            bow(clear(0.0).max(clear(200.0)).min(clear(500.0).max(clear(200.0))), rain, high, day)
        };
        let now = self.fall.ease(1, want, if self.shot.is_some() { 1.0 } else { 1.0 - (-dt / EASE_S).exp() });
        if none || now < 0.01 { 0.0 } else { now }
    }

    /// `Post::veil`: the fog, lit as the haze at the horizon is, and the rainbow (`bow`), as strong as the sun's own light.
    pub(super) fn veil(&self, ctr: [f32; 3], f: Fogged, bow: f32, haze: Vec3, sun_light: Vec3, high: f32) -> [[f32; 4]; 4] {
        let b = &self.world.bodies[0];
        let grey = haze.dot(Vec3::splat(1.0 / 3.0));
        let c = haze.lerp(Vec3::splat(grey), 0.55) * 0.95;
        let clock = if self.shot.is_some() { 0.0 } else { self.world.time.rem_euclid(36_000.0) as f32 };
        let sea = b.sea.map_or(0.0, |s| b.layer_r(s)) as f32;
        let sun = sun_light / 0.65 * (high / 0.05 + 1.0).clamp(0.0, 1.0);
        [
            [ctr[0], ctr[1], ctr[2], f.foot],
            [c.x, c.y, c.z, FOG_M * f.thick.powf(1.3)],
            [FOG_H, f.near, clock, bow],
            [sun.x, sun.y, sun.z, sea],
        ]
    }
}

/// The stars' light on open ground without air (shader_light.wgsl `STAR_AMB`), for the flat fill.
pub(super) const STAR_AMB: Vec3 = Vec3::new(0.100, 0.112, 0.144);

/// How far the eye opens to the ground of the camera's world, `high` of its radii over it, in `air` (0 to 1): what the sun's light
/// there is times (`gain`, its row's: a dark rock's by day), and the share of the stars' light it sees by (`STAR_AMB`: a world without
/// air has no glow in its night sky). From far off both go: a world is as dark and its night as black as it is.
pub(super) fn eye_opens(gain: f32, airless: bool, air: f32, high: f64) -> (f32, f32) {
    let near = 1.0 - ((high as f32 - 0.3) / 1.2).clamp(0.0, 1.0);
    (1.0 + (gain - 1.0) * near, if airless { gain * (1.0 - air) * near } else { 0.0 })
}

/// The mean height of the country some 250 m about direction `d` over `radius`, m.
fn ring_mean(radius: f64, d: DVec3, top: impl Fn(DVec3) -> f64) -> f64 {
    let a = d.any_orthonormal_vector();
    let c = d.cross(a);
    [70.0, 160.0, 250.0].iter().flat_map(|m| (0..6).map(move |k| (m, k as f64 * 60.0))).map(|(m, t)| {
        let t = (t + m).to_radians();
        top((d + (a * t.cos() + c * t.sin()) * (m / radius)).normalize()) - radius
    }).sum::<f64>() / 18.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_eye_opens_to_dark_ground_near_by_and_never_under_air() {
        assert_eq!(eye_opens(1.0, true, 0.0, 0.0), (1.0, 1.0), "Luna: her days as they were, her nights starlit");
        assert_eq!(eye_opens(2.0, true, 0.0, 0.1), (2.0, 2.0), "a dark world, day and night");
        assert_eq!(eye_opens(1.0, false, 0.0, 0.2).1, 0.0, "Terra's night from low orbit");
        assert_eq!(eye_opens(1.0, true, 1.0, 0.0).1, 0.0, "in air thick enough to see");
        assert_eq!(eye_opens(2.0, true, 0.0, 2.0), (1.0, 0.0), "from far off as it is");
        let near: Vec<f32> = (0..20).map(|i| eye_opens(2.0, true, 0.0, i as f64 * 0.1).0).collect();
        assert!(near.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.1), "and fades there without a step");
        let text = include_str!("../shader_light.wgsl");
        assert!(text.contains(&format!("const STAR_AMB: vec3f = vec3f({:.3}, {:.3}, {:.3});", STAR_AMB.x, STAR_AMB.y, STAR_AMB.z)), "the shader's own");
    }

    /// A bow needs the sun on the rain and the sun low enough: none under cloud, in the dry, at noon or by night.
    #[test]
    fn a_rainbow_needs_sun_and_rain_and_a_low_sun() {
        assert!(bow(1.0, 3.0, 0.4, 1.0) > 0.99);
        for none in [bow(0.0, 3.0, 0.4, 1.0), bow(1.0, 0.1, 0.4, 1.0), bow(1.0, 3.0, 0.8, 1.0), bow(1.0, 3.0, -0.1, 0.4), bow(1.0, 3.0, 0.4, 0.0)] {
            assert_eq!(none, 0.0);
        }
    }

    /// The fog lies on the country's mean: in a valley deep in it, on a hill over it.
    #[test]
    fn the_fog_lies_on_the_land_about() {
        let hill = |d: DVec3| 4000.0 + 80.0 * (-(d.distance(DVec3::Y) * 4000.0 / 60.0).powi(2)).exp();
        let m = ring_mean(4000.0, DVec3::Y, hill);
        assert!((0.0..15.0).contains(&m), "{m} m up a hill 80 m high");
        assert!((ring_mean(4000.0, DVec3::Y, |_| 4020.0) - 20.0).abs() < 1e-6);
    }
}
