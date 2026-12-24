//! A gas planet's air as it is seen and heard from near and in it (deep.wgsl; the air itself is engine deep.rs): the numbers its
//! shader takes, the light left at the eye, the lightning in its lowest clouds and its wind in the ears.
use engine::deep::{Deep, Here, Hue, Looks, LAYERS};
use engine::world::World;
use glam::{DMat3, DQuat, DVec3, Vec3};

/// Over the cloud tops nothing of the gas is drawn but the disc from here on, m; nearer it comes in over the next.
const FAR_UP: f64 = 9000.0;
const NEAR_UP: f64 = 4500.0;
/// The noise's tile, m (deep.wgsl `DP_WRAP`).
const WRAP: f64 = 16384.0;
/// Seconds from one chance of a stroke of lightning to the next, how many of them give one, how far off it is at most, m, and
/// how fast its thunder comes, m/s.
const STROKE_S: f64 = 1.3;
const STROKES: f64 = 0.4;
const STROKE_M: f64 = 1400.0;
const SOUND: f64 = 900.0;

/// `u.deep`'s rows: the air's, and from `LOW` on what is under the clouds (low.wgsl), four to a layer after its first three.
pub type Gpu = [[f32; 4]; LOW + 3 + 4 * LAYERS];
const LOW: usize = 15;
/// How fast the drops and gems fall down there, m/s.
const FALLS: (f64, f64) = (14.0, 5.0);
/// The layers' clock starts again after so many seconds (low.wgsl `LO_CLOCK`: unseen but in how a gem lies).
const CLOCK: f64 = 36000.0;

/// What is kept from frame to frame.
#[derive(Default)]
pub struct Look {
    /// The eye's place in the clouds' own drifting axes, m, and where and when it was last frame.
    at: DVec3,
    was: Option<(DVec3, f64)>,
    /// How far what falls under the clouds has fallen, m up from where it is now.
    fell: DVec3,
    /// The stroke last heard.
    heard: i64,
    /// Thunder to come: the clock then, and how far off it struck, m.
    thunder: Vec<(f64, f64)>,
}

/// How much of the sun's light is left `z` m under the cloud tops (deep.wgsl `dp_light`).
pub fn light(hue: &Hue, z: f64) -> Vec3 {
    (Vec3::from(hue.takes) * -z.max(0.0) as f32).exp()
}

/// The gas's own glow at `t` C (deep.wgsl `dp_ember`).
pub fn ember(t: f64) -> Vec3 {
    let k = ((t - 350.0) / 800.0).clamp(0.0, 1.0) as f32;
    Vec3::new(1.7, 0.42, 0.06) * k * k
}

/// The light of what is pressed together under the clouds `depth` m down, or of the gas over it at `t` C.
pub fn shine(deep: &Deep, depth: f64, t: f64) -> Vec3 {
    let Some((k, x)) = deep.layer_at(depth) else { return ember(t) };
    let own = |k: usize| Vec3::from(deep.layer[k].glow) * 0.8;
    let over = k.checked_sub(1).map_or_else(|| ember(t.min(500.0)), own);
    over.lerp(own(k), x as f32)
}

/// How deep in the gas the eye is for the light on what stands there: 0 over the clouds, 1 under the top ones.
pub fn within(air: &Here) -> f32 {
    let x = ((120.0 - air.over) / 300.0).clamp(0.0, 1.0) as f32;
    x * x * (3.0 - 2.0 * x)
}

/// The sky's colour, the sun's share and the sky light's share at the eye in the gas (as `frame::murky` gives Venus's).
pub fn sky(sky: Vec3, (sun, amb, grey): (f32, f32, f32), day: f32, deep: &Deep, air: &Here) -> (Vec3, f32, f32, f32) {
    let hue = &deep.hue;
    let k = within(air);
    let left = light(hue, -air.over);
    let own = Vec3::from(hue.sky) * left * (0.03 + 0.97 * day) + shine(deep, -air.over, air.t) * 0.7;
    let to = |a: f32, b: f32| a + (b - a) * k;
    (sky.lerp(own, k), to(sun, 0.35 * left.y * left.y), to(amb, 0.75 * left.y), grey.max(k))
}

/// The stroke of lightning in the thunder clouds under way at time `t`: its number, when it struck, and where, m east and north of
/// the eye and 0 to 1 up its deck.
fn stroke(t: f64) -> Option<(i64, f64, [f64; 3])> {
    let n = (t / STROKE_S).floor();
    let h = |k: u64| {
        let mut z = (n as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(k.wrapping_mul(0xbf58_476d_1ce4_e5b9));
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let (r, a) = ((h(2) * 0.95 + 0.05).sqrt() * STROKE_M, h(3) * std::f64::consts::TAU);
    (h(1) < STROKES).then(|| (n as i64, n * STROKE_S, [r * a.cos(), r * a.sin(), 0.25 + 0.5 * h(4)]))
}

/// A stroke's flicker `s` seconds after it struck, 0 to 1.
fn flicker(s: f64) -> f32 {
    if s < 0.06 || (0.14..0.20).contains(&s) { 1.0 } else { ((-(s - 0.2).max(0.0) * 7.0).exp() * 0.6) as f32 }
}

/// How loud the wind is in the ears of one who goes at `v` through `air`, 0 to 1: a whisper hanging in it, a howl falling through it.
pub fn wind(air: &Here, v: DVec3) -> f32 {
    let past = (v - air.vel).length();
    ((0.10 + past / 55.0) * air.share).min(1.0) as f32
}

impl Look {
    /// The shader's numbers (deep.wgsl `u.deep`) for the gas planet nearest the eye at `eye` (a place in its frame), whose axes the camera's
    /// `cam` turns into; all 0 with none near. `ctr`: its middle from the camera. `sky`: whether a sun's own light is wanted.
    pub fn gpu(&mut self, w: &World, body: usize, eye: DVec3, cam: DMat3, ctr: Vec3) -> Gpu {
        let mut out: Gpu = [[0.0; 4]; LOW + 3 + 4 * LAYERS];
        let Some(deep) = w.rows.get(body).and_then(|r| r.deep.as_ref()) else { return out };
        let b = &w.bodies[body];
        let over = (eye - b.centre).length() - b.radius;
        if over > FAR_UP {
            self.was = None;
            return out;
        }
        // the clouds drift with the air at the eye: the noise is anchored to that, not to the stars
        let (spin, turned) = w.gas_turn(body);
        let up = (eye - b.centre).normalize_or(DVec3::Z);
        let air = w.deep_at(eye).map_or_else(|| DVec3::Z.cross(eye - b.centre) * spin, |a| a.vel);
        let unturn = DMat3::from_rotation_z(-turned);
        if let Some((p, t)) = self.was.filter(|(p, t)| p.distance(eye) < 3000.0 && (0.0..2.0).contains(&(w.time - t))) {
            self.at += unturn * ((eye - p) - air * (w.time - t));
            self.at = self.at.rem_euclid(DVec3::splat(WRAP));
            let gems = deep.layer_at(-over).is_some_and(|l| deep.layer[l.0].looks == Looks::Gems);
            let down = if gems { FALLS.1 } else { FALLS.0 } * (w.time - t);
            self.fell = (self.fell + unturn * up * down).rem_euclid(DVec3::splat(WRAP));
        } else {
            // (from its place, so a picture of one place is one picture)
            self.at = (unturn * (eye - b.centre)).rem_euclid(DVec3::splat(WRAP));
            self.fell = DVec3::ZERO;
        }
        self.was = Some((eye, w.time));
        let to_gas = DQuat::from_mat3(&(unturn * cam.transpose())).as_quat();
        let x = ((FAR_UP - over) / (FAR_UP - NEAR_UP)).clamp(0.0, 1.0);
        out[0] = [ctr.x, ctr.y, ctr.z, b.radius as f32];
        out[1] = to_gas.to_array();
        out[2] = [self.at.x as f32, self.at.y as f32, self.at.z as f32, deep.deck.len() as f32];
        out[3] = [deep.t as f32, deep.lapse(w.surface_g(body)) as f32, over as f32, (x * x * (3.0 - 2.0 * x)) as f32];
        // the top deck wears the band's colour it is in, as the disc does from afar (shader_sky_fx.wgsl `gi_bands`)
        let band = w.rows[body].clouds.as_ref().map(|c| {
            let y = (up.z * 0.5 + 0.5) * c.bands.len() as f64;
            Vec3::from(c.bands[(y as usize).min(c.bands.len() - 1)])
        });
        for (k, d) in deep.deck.iter().enumerate() {
            let col = Vec3::from(d.colour);
            let col = band.filter(|_| k == 0).map_or(col, |b| col.lerp(b, 0.6));
            out[4 + 2 * k] = [d.from as f32, d.to as f32, 1.0 / d.thick, d.cover];
            out[5 + 2 * k] = [col.x, col.y, col.z, 0.0];
        }
        let hue = |c: [f32; 3]| [c[0], c[1], c[2], 0.0];
        [out[11], out[12], out[13], out[14]] = [hue(deep.hue.takes), hue(deep.hue.high), hue(deep.hue.mid), hue(deep.hue.low)];
        out[11][3] = w.time.rem_euclid(CLOCK) as f32;
        if let Some(bed) = &deep.bed {
            let low = &mut out[LOW..];
            let own = |c: [f32; 3], x: f32| [c[0], c[1], c[2], x];
            low[0] = own(self.fell.as_vec3().to_array(), deep.layer.len() as f32);
            low[1] = own(bed.colour, (b.radius - w.gas_floor(body)) as f32);
            low[2] = own(bed.seam, deep.layer.last().is_some_and(|l| l.looks == Looks::Gems) as u8 as f32);
            for (k, l) in deep.layer.iter().enumerate() {
                low[3 + 4 * k] = [l.from as f32, l.ease as f32, 1.0 / l.see, l.looks as u8 as f32];
                low[4 + 4 * k] = own(l.dark, 0.0);
                low[5 + 4 * k] = own(l.glow, 0.0);
                low[6 + 4 * k] = own(l.fine, 0.0);
            }
        }
        if let Some((_, since, at)) = self.struck(w.time, deep, over) {
            let east = DVec3::Z.cross(up).normalize_or(DVec3::X);
            let p = east * at[0] + up.cross(east) * at[1] + up * at[2];
            let p = (cam * p).as_vec3();
            out[10] = [p.x, p.y, p.z, 1.6 * flicker(since)];
        }
        out
    }

    /// The stroke seen at time `t` from `over` m over the cloud tops: its number, the seconds since, and where it is from the eye, m east, north and up.
    fn struck(&self, t: f64, deep: &Deep, over: f64) -> Option<(i64, f64, [f64; 3])> {
        let d = deep.deck.iter().find(|d| d.lightning)?;
        let (n, at, p) = stroke(t)?;
        (over < 600.0).then(|| (n, t - at, [p[0], p[1], -(d.to + (d.from - d.to) * p[2]) - over]))
    }

    /// The thunder due now, each how far off it struck, m.
    pub fn thunder(&mut self, t: f64, deep: &Deep, over: f64) -> Vec<f64> {
        if let Some((n, since, p)) = self.struck(t, deep, over).filter(|s| s.0 != self.heard) {
            self.heard = n;
            let far = DVec3::from(p).length();
            self.thunder.push((t - since + far / SOUND, far));
        }
        let (due, wait) = self.thunder.iter().filter(|x| (x.0 - t).abs() < 60.0).partition(|x| x.0 <= t);
        self.thunder = wait;
        let due: Vec<(f64, f64)> = due;
        due.into_iter().map(|x| x.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deep() -> &'static Deep {
        engine::bodies::BODIES.iter().find_map(|r| r.deep.as_ref()).unwrap()
    }
    fn here(over: f64) -> Here {
        let (pa, t, rho) = deep().at(over, 48.75);
        Here { body: 3, over, pa, t, rho, vel: DVec3::X * 400.0, share: engine::world::air_left(over) }
    }

    #[test]
    fn it_grows_dark_and_brown_and_then_glows() {
        let day = |over: f64| sky(Vec3::ZERO, (1.0, 1.0, 0.0), 1.0, deep(), &here(over));
        assert_eq!(day(500.0), (Vec3::ZERO, 1.0, 1.0, 0.0), "over the clouds the sky is space's");
        let all: Vec<_> = [-200.0, -800.0, -1600.0, -3000.0].map(day).into();
        assert!(all.windows(2).all(|w| w[1].0.y < w[0].0.y && w[1].1 < w[0].1 && w[1].2 < w[0].2), "{all:?}");
        assert!(all.iter().all(|s| s.0.x > s.0.y && s.0.y > s.0.z));
        // by night too it is light at the bottom, by its own heat
        let night = |over: f64| sky(Vec3::ZERO, (1.0, 1.0, 0.0), 0.0, deep(), &here(over)).0;
        assert!(night(-9000.0).x > 0.5 && night(-1600.0).x < 0.02, "{} {}", night(-9000.0), night(-1600.0));
    }

    /// Each planet's air is its own colour, at every depth the sun reaches: not Jupiter's brown everywhere.
    #[test]
    fn neptune_and_uranus_are_blue_inside_too() {
        for (name, blue) in [("Jupiter", false), ("Saturn", false), ("Uranus", true), ("Neptune", true)] {
            let deep = engine::bodies::BODIES.iter().find(|r| r.name == name).unwrap().deep.as_ref().unwrap();
            let hue = &deep.hue;
            for z in [150.0, 600.0, 1200.0, 2000.0] {
                let left = light(hue, z);
                let (sky, ..) = sky(Vec3::ZERO, (1.0, 1.0, 0.0), 1.0, deep, &Here { t: 0.0, ..here(-z) });
                for c in [sky, Vec3::from(hue.mid) * left, Vec3::from(hue.low) * left] {
                    assert_eq!(c.z > c.y && c.y > c.x, blue, "{name} {z} m down: {c}");
                    assert_eq!(c.x > c.y && c.y > c.z, !blue, "{name} {z} m down: {c}");
                }
            }
        }
    }

    /// Under the clouds each layer lights what stands in it in its own colour, and its numbers reach the shader.
    #[test]
    fn every_layer_gives_its_own_light() {
        let w = World::with_grid(6144, engine::bodies::moon_columns(6144), 1, None, None, 0.0, engine::world::GENERATION);
        for name in ["Jupiter", "Saturn", "Uranus", "Neptune"] {
            let b = w.rows.iter().position(|r| r.name == name).unwrap();
            let (deep, body) = (w.rows[b].deep.as_ref().unwrap(), &w.bodies[b]);
            for (k, l) in deep.layer.iter().enumerate() {
                assert!(shine(deep, l.from, l.t).distance(Vec3::from(l.glow) * 0.8) < 1e-4, "{name} {}", l.name);
                let eye = body.centre + DVec3::X * (body.radius - l.from);
                let out = Look::default().gpu(&w, b, eye, DMat3::IDENTITY, (body.centre - eye).as_vec3());
                assert_eq!((out[LOW][3], out[LOW + 3 + 4 * k][0]), (deep.layer.len() as f32, l.from as f32), "{name}");
                assert_eq!(out[LOW + 1][3], (body.radius - w.gas_floor(b)) as f32);
            }
        }
        let (post, low, me) = (include_str!("post.wgsl"), include_str!("low.wgsl"), std::mem::size_of::<Gpu>() / 16);
        assert!(post.contains(&format!("deep: array<vec4f, {me}>")), "one size on both sides");
        assert!(low.contains(&format!("u.deep[{}].w", LOW)) && low.contains(&format!("{} + 4 * k", LOW + 3)));
        assert!(low.contains(&format!("const LO_CLOCK: f32 = {CLOCK:.1};")), "one clock on both sides");
    }

    #[test]
    fn thunder_follows_its_flash() {
        let (mut l, d) = (Look { heard: -1, ..Default::default() }, deep());
        let (mut flashes, mut heard) = (0, Vec::new());
        let mut last = -1;
        for k in 0..60 * 120 {
            let t = 1000.0 + k as f64 / 60.0;
            if let Some((n, since, p)) = l.struck(t, d, -700.0) {
                assert!((0.0..STROKE_S).contains(&since) && p[2] < 0.0 && DVec3::from(p).length() < 2000.0);
                flashes += (n != last) as i32;
                last = n;
            }
            heard.extend(l.thunder(t, d, -700.0));
        }
        assert!((20..60).contains(&flashes), "{flashes} in two minutes");
        assert!((heard.len() as i32 - flashes).abs() <= 2, "{} heard of {flashes}", heard.len());
        assert!(l.struck(1000.0, d, 5000.0).is_none(), "none seen from space");
    }

    #[test]
    fn a_fall_howls_and_hanging_in_it_is_quiet() {
        let a = here(-500.0);
        assert!(wind(&a, a.vel) < 0.15 && wind(&a, a.vel - DVec3::Y * 40.0) > 0.7);
        assert_eq!(wind(&here(1500.0), DVec3::ZERO), 0.0);
    }

    /// The clouds stay put round an eye that drifts with the air, and go by one that does not.
    #[test]
    fn the_clouds_drift_with_the_air() {
        let mut w = World::with_grid(1536, engine::bodies::moon_columns(1536), 1, None, None, 0.0, engine::world::GENERATION);
        let b = w.bodies.iter().position(|b| b.gas).unwrap();
        let mut eye = w.bodies[b].centre + DVec3::X * (w.bodies[b].radius - 300.0);
        let mut l = Look::default();
        let ctr = |w: &World, eye: DVec3| (w.bodies[b].centre - eye).as_vec3();
        let first = l.gpu(&w, b, eye, DMat3::IDENTITY, ctr(&w, eye))[2];
        for _ in 0..60 {
            eye += w.deep_at(eye).unwrap().vel / 60.0;
            w.time += 1.0 / 60.0;
            l.gpu(&w, b, eye, DMat3::IDENTITY, ctr(&w, eye));
        }
        let now = l.gpu(&w, b, eye, DMat3::IDENTITY, ctr(&w, eye))[2];
        assert!((0..3).all(|k| (now[k] - first[k]).abs() < 2.0), "{first:?} {now:?}");
        w.time += 1.0;
        let still = l.gpu(&w, b, eye, DMat3::IDENTITY, ctr(&w, eye))[2];
        assert!((0..3).map(|k| (still[k] - now[k]).powi(2)).sum::<f32>().sqrt() > 50.0);
    }
}
