//! Coming into the air fast ([draft], the developer, 2026-12-24: "Your ship glows and trails fire when it comes in fast"): how hot the air makes what
//! falls through it, the one law the picture, the sound and the shaking go by, and where a huge ship comes apart in it.
use crate::same::Same;
use crate::world::World;
use glam::DVec3;

/// The air at Terra's datum, kg/m³, what the law is told against.
const TERRA: f64 = 1.2;
/// In that air it begins to glow at `FROM` of this speed, m/s, and is all ablaze at it: a little under what an orbit over the air goes at, so one
/// who drops out of an orbit comes in as a fireball, and the computer's landing (150 m/s high up) glows until it is slow again near the ground.
const WHOLE: f64 = 240.0;
const FROM: f64 = 0.35;
/// How much of the speed the air's thickness counts for: a real blunt body's heat goes by the cube of its speed and the root of the density, a
/// sixth; less here, or Mars's thin air (an eightieth) would never show anything at the speeds a small planet has.
const THICK: f64 = 0.1;
/// Climbing at this share of its speed or steeper, nothing glows: a lift-off is slow where the air is thick.
const CLIMBS: f64 = 0.4;

/// A huge ship that falls into the air breaks up once it is this far down in it, m over the datum: some seconds of fire after the air began.
pub const TORN_M: f64 = 1000.0;

/// How hot air of density `rho` (kg/m³) makes a hull that goes through it at `v`, m/s against that air, `up` the way up there: 0 (nothing to see) to 1
/// (a fireball).
pub fn heat(rho: f64, v: DVec3, up: DVec3) -> f64 {
    let speed = v.length();
    if rho <= 0.0 || speed < 1.0 {
        return 0.0;
    }
    let share = (speed * (rho / TERRA).powf_same(THICK) / WHOLE - FROM) / (1.0 - FROM);
    share.clamp(0.0, 1.0) * (1.0 - v.dot(up) / speed / CLIMBS).clamp(0.0, 1.0)
}

impl World {
    /// The density of the air at `p`, kg/m³, as thin as it is at that height: none on an airless body and over the air. A hot planet's is its ground's.
    pub fn air_rho(&self, p: DVec3) -> f64 {
        if let Some(h) = self.deep_at(p) {
            return h.rho;
        }
        let b = self.nearest(p);
        let share = self.air_share(b, (p - self.bodies[b].centre).length());
        let hot = self.rows.get(b).is_some_and(|r| r.bake.as_ref().and_then(|b| b.2.as_ref()).is_some_and(|p| p.hot));
        // (a body with air and no mix of its own, a test's: Terra's)
        share * self.gases.get(b).copied().flatten().map_or(TERRA, |g| g.pa * g.molar / (8.314 * if hot { 737.0 } else { 288.0 }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing in a vacuum, at walking pace or on the way up; at one speed Mars's air glows least and Venus's most; out of an orbit a fireball.
    #[test]
    fn thick_air_glows_more_than_thin_and_none_not_at_all() {
        let (up, down) = (DVec3::Z, |v: f64| DVec3::new(v * 0.6, 0.0, -v * 0.8));
        let [mars, terra, venus] = [0.015, 1.2, 65.0].map(|rho| heat(rho, down(150.0), up));
        assert!(0.02 < mars && mars < 0.5 * terra && terra < 0.8 * venus, "{mars} {terra} {venus}");
        assert_eq!((heat(0.0, down(300.0), up), heat(65.0, down(20.0), up), heat(1.2, DVec3::Z * 150.0, up)), (0.0, 0.0, 0.0));
        assert_eq!(heat(1.2, down(280.0), up), 1.0);
        assert!(heat(1.2, down(60.0), up) == 0.0, "the last of a landing is cold");
        assert!(heat(1.2, DVec3::X * 200.0, up) > 0.5, "level flight glows too");
    }

    /// The air's density: Terra's at its datum, thinner higher up, none over it.
    #[test]
    fn the_air_thins_out() {
        let w = World::new(6144, 256, 1);
        let at = |h: f64| w.air_rho(w.bodies[0].centre + DVec3::X * (w.bodies[0].radius + h));
        assert!((1.1..1.35).contains(&at(0.0)), "{}", at(0.0));
        assert!(at(1000.0) < at(0.0) && at(1000.0) > 0.1 && at(1500.0) == 0.0);
    }
}
