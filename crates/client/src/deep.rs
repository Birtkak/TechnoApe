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
/// The same in a planet's great storm, all round and near.
const RAGE_S: f64 = 0.9;
const RAGES: f64 = 0.62;
const RAGE_M: f64 = 280.0;
const RAGES_FROM: f64 = 0.25;
/// How near the hail comes, m, and how near one in a ship.
const HAIL_NEAR: f32 = 0.6;
const HAIL_HULL: f32 = 14.0;
/// How much of the great storm's howl and shaking comes into a ship.
pub const HULL: f64 = 0.35;
const SOUND: f64 = 900.0;

/// `u.deep`'s rows: the air's, and from `LOW` on what is under the clouds (low.wgsl), four to a layer after its first three.
pub type Gpu = [[f32; 4]; STORM + 2];
const LOW: usize = 15;
/// The great storm round the eye (deep.wgsl `dp_race`): which way it blows and how it rages, and how far it has gone by.
const STORM: usize = LOW + 3 + 4 * LAYERS;
/// How fast its torn cloud and hail pass one who is carried along in it, m/s, and the tile its noise starts again after, m (`RC_WRAP`).
const RACE: f64 = 85.0;
const RACE_WRAP: f64 = 8192.0;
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
    /// How far the great storm has gone by, m along its wind, up and aside.
    raced: DVec3,
    /// The stroke last heard, and whether it was the great storm's.
    heard: (i64, bool),
    /// Whether the lightning is the great storm's.
    raging: bool,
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
    // (far under the sun's light it is the layers' own that falls on what is there)
    (sky.lerp(own, k), to(sun, 0.35 * left.y * left.y), to(amb, (0.75 * left.y).max(glows(deep, air))), grey.max(k))
}

/// How far the eye is in the layers that glow, 0 to 1.
fn glows(deep: &Deep, air: &Here) -> f32 {
    deep.layer_at(-air.over).map_or(0.0, |(k, x)| if k > 0 { 1.0 } else { x as f32 })
}

/// The flat light on what stands in the layers: their own colour, half of it, and enough to see a hull and a hand by however dark they are.
pub fn fill(deep: &Deep, air: &Here) -> Vec3 {
    let c = shine(deep, -air.over, air.t);
    (c / c.max_element().max(1e-3)).lerp(Vec3::ONE, 0.5) * 0.24 * glows(deep, air)
}

/// The stroke of lightning in the thunder clouds under way at time `t`: its number, when it struck, and where, m east and north of
/// the eye and 0 to 1 up its deck.
fn stroke(t: f64, rage: bool) -> Option<(i64, f64, [f64; 3])> {
    let (every, share, most) = if rage { (RAGE_S, RAGES, RAGE_M) } else { (STROKE_S, STROKES, STROKE_M) };
    let n = (t / every).floor();
    let h = |k: u64| {
        let mut z = (n as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(k.wrapping_mul(0xbf58_476d_1ce4_e5b9));
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let (r, a) = ((h(2) * 0.95 + 0.05).sqrt() * most, h(3) * std::f64::consts::TAU);
    (h(1) < share).then(|| (n as i64, n * every, [r * a.cos(), r * a.sin(), 0.25 + 0.5 * h(4)]))
}

/// A stroke's flicker `s` seconds after it struck, 0 to 1.
fn flicker(s: f64) -> f32 {
    if s < 0.06 || (0.14..0.20).contains(&s) { 1.0 } else { ((-(s - 0.2).max(0.0) * 7.0).exp() * 0.6) as f32 }
}

/// How loud the wind is in the ears of one who goes at `v` through `air`, 0 to 1: a whisper hanging in it, a howl falling through it.
pub fn wind(air: &Here, v: DVec3) -> f32 {
    let past = (v - air.vel).length();
    ((0.10 + past / 55.0).max(0.95 * air.rage) * air.share).min(1.0) as f32
}

/// How loud each sound of a gas planet's deep layers is, 0 to 1 (the held rows `deep.*`, and how often what comes now and then does).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Depths {
    /// The churn of its sea; its rain of drops; its falling gems; its liquid metal.
    pub sea: f32,
    pub drops: f32,
    pub gems: f32,
    pub metal: f32,
    /// Its bed underfoot.
    pub bed: f32,
    /// How much of the wind's own hiss is left: a liquid has none.
    pub gas: f32,
}

impl Depths {
    /// Out of them all.
    pub const NONE: Depths = Depths { sea: 0.0, drops: 0.0, gems: 0.0, metal: 0.0, bed: 0.0, gas: 1.0 };
}

/// How near the bed is heard, m.
const BED_M: f64 = 70.0;

/// The sounds `depth` m under the cloud tops, `floor` m over the bed: each layer's come on with it, as the ones over it go.
/// The sea is under them all, half as loud.
pub fn depths(d: &Deep, depth: f64, floor: f64) -> Depths {
    let mut o = Depths::NONE;
    let Some((k, share)) = d.layer_at(depth) else { return o };
    let share = share as f32;
    for (j, l) in d.layer.iter().enumerate().take(k + 1) {
        // (all of it in its own layer, and gone where the next is all there)
        let here = if j == k { share } else if j + 1 == k { 1.0 - share } else { 0.0 };
        match l.looks {
            Looks::Liquid => o.sea = o.sea.max(here),
            Looks::Drops => o.drops = here,
            Looks::Gems => o.gems = here,
            Looks::Metal => o.metal = here,
        }
        o.sea = o.sea.max(if k > 0 { 0.5 } else { 0.0 });
    }
    o.gas = if k == 0 { 1.0 - 0.8 * share } else { 0.2 };
    o.bed = if d.bed.is_some() { (1.0 - floor / BED_M).clamp(0.0, 1.0) as f32 } else { 0.0 };
    o
}

/// How the great storm shakes the head of one in it at time `t`, degrees of yaw, pitch and roll: slow heaves of the gusts and a fast
/// tremble in them.
pub fn buffet(rage: f64, t: f64) -> [f64; 3] {
    let w = |s: f64, from: f64| (std::f64::consts::TAU * (t / s + from)).sin();
    let gust = 0.35 + 0.65 * (0.5 + 0.3 * w(5.3, 0.0) + 0.2 * w(2.9, 0.4));
    let k = rage * gust;
    let fast = |a: f64, b: f64| 0.6 * w(a, 0.1) + 0.4 * w(b, 0.7);
    [k * (0.9 * w(1.7, 0.2) + 0.28 * fast(0.093, 0.061)), k * (0.8 * w(1.3, 0.5) + 0.34 * fast(0.083, 0.057)), k * (3.6 * w(2.3, 0.0) + 1.6 * w(1.1, 0.3) + 0.4 * fast(0.11, 0.071))]
}

/// `cam` turned by `buffet`'s degrees, times `scale`.
pub fn shaken(cam: crate::bench::Pose, by: [f64; 3], scale: f64) -> crate::bench::Pose {
    let side = cam.fwd.cross(cam.up).normalize_or(DVec3::X);
    let q = |a: DVec3, deg: f64| DQuat::from_axis_angle(a, (deg * scale).to_radians());
    let turn = q(cam.up, by[0]) * q(side, by[1]) * q(cam.fwd.normalize_or(DVec3::X), by[2]);
    crate::bench::Pose { fwd: turn * cam.fwd, up: turn * cam.up, ..cam }
}

impl Look {
    /// The shader's numbers (deep.wgsl `u.deep`) for the gas planet nearest the eye at `eye` (a place in its frame), whose axes the camera's
    /// `cam` turns into; all 0 with none near. `ctr`: its middle from the camera. `sky`: whether a sun's own light is wanted.
    pub fn gpu(&mut self, w: &World, body: usize, eye: DVec3, cam: DMat3, ctr: Vec3, shut: bool) -> Gpu {
        let mut out: Gpu = [[0.0; 4]; STORM + 2];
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
        let here = w.deep_at(eye);
        let air = here.map_or_else(|| DVec3::Z.cross(eye - b.centre) * spin, |a| a.vel);
        // (the steady wind's way: a gust would swing the whole storm round the eye, and in the middle of it there is hardly any)
        let east = DVec3::Z.cross(up).normalize_or(DVec3::X);
        let own = here.map_or(DVec3::ZERO, |a| a.flow) + east * 8.0;
        let along = (own - up * own.dot(up)).normalize_or(east);
        let aside = up.cross(along);
        let rage = here.map_or(0.0, |a| a.rage);
        self.season(w.time, rage);
        let unturn = DMat3::from_rotation_z(-turned);
        if let Some((p, t)) = self.was.filter(|(p, t)| p.distance(eye) < 3000.0 && (0.0..2.0).contains(&(w.time - t))) {
            let past = (eye - p) - air * (w.time - t);
            self.at += unturn * past;
            let gone = DVec3::new(past.dot(along) - RACE * (w.time - t), past.dot(up), past.dot(aside));
            self.raced = (self.raced + gone).rem_euclid(DVec3::splat(RACE_WRAP));
            self.at = self.at.rem_euclid(DVec3::splat(WRAP));
            let gems = deep.layer_at(-over).is_some_and(|l| deep.layer[l.0].looks == Looks::Gems);
            let down = if gems { FALLS.1 } else { FALLS.0 } * (w.time - t);
            self.fell = (self.fell + unturn * up * down).rem_euclid(DVec3::splat(WRAP));
        } else {
            // (from its place, so a picture of one place is one picture)
            self.at = (unturn * (eye - b.centre)).rem_euclid(DVec3::splat(WRAP));
            self.fell = DVec3::ZERO;
            self.raced = DVec3::ZERO;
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
        let storm = w.rows[body].clouds.as_ref().and_then(|c| c.storm.as_ref()).map(|s| Vec3::from(s.arms));
        let red = deep.rage(unturn * up, 0.0) as f32;
        for (k, d) in deep.deck.iter().enumerate() {
            let col = Vec3::from(d.colour);
            let col = band.filter(|_| k == 0).map_or(col, |b| col.lerp(b, 0.6));
            // (over and in the great storm the storm's own)
            let col = storm.map_or(col, |s| col.lerp(s, 0.75 * red));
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
        let wind = (cam * along).as_vec3();
        // (no hail in a ship's cabin, or in a diving craft: `shut`)
        out[12][3] = if rage > 0.0 && (shut || w.in_a_hull(eye)) { HAIL_HULL } else { HAIL_NEAR };
        out[STORM] = [wind.x, wind.y, wind.z, rage as f32];
        out[STORM + 1] = [self.raced.x as f32, self.raced.y as f32, self.raced.z as f32, 0.0];
        if let Some((n, since, at)) = self.struck(w.time, deep, over) {
            // (the bolt's own shape)
            out[STORM + 1][3] = (n.rem_euclid(4096)) as f32;
            let east = DVec3::Z.cross(up).normalize_or(DVec3::X);
            let p = east * at[0] + up.cross(east) * at[1] + up * at[2];
            let p = (cam * p).as_vec3();
            out[10] = [p.x, p.y, p.z, 1.6 * flicker(since)];
        }
        out
    }

    /// The stroke seen at time `t` from `over` m over the cloud tops: its number, the seconds since, and where it is from the eye, m east, north and up.
    /// In the great storm it is all round, and level with the eye.
    fn struck(&self, t: f64, deep: &Deep, over: f64) -> Option<(i64, f64, [f64; 3])> {
        let d = deep.deck.iter().find(|d| d.lightning)?;
        let (n, at, p) = stroke(t, self.raging)?;
        if self.raging {
            return Some((n, t - at, [p[0], p[1], 160.0 * p[2] - 60.0]));
        }
        (over < 600.0).then(|| (n, t - at, [p[0], p[1], -(d.to + (d.from - d.to) * p[2]) - over]))
    }

    /// Whether the lightning at time `t` is the great storm's: it changes only between two strokes of both, so no flash is cut off.
    fn season(&mut self, t: f64, rage: f64) {
        if (rage > RAGES_FROM) != self.raging && [STROKE_S, RAGE_S].iter().all(|s| t.rem_euclid(*s) > 0.6) {
            self.raging = !self.raging;
        }
    }

    /// The thunder due now, each how far off it struck, m.
    pub fn thunder(&mut self, t: f64, deep: &Deep, over: f64, rage: f64) -> Vec<f64> {
        self.season(t, rage);
        if let Some((n, since, p)) = self.struck(t, deep, over).filter(|s| (s.0, self.raging) != self.heard) {
            self.heard = (n, self.raging);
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
        Here { body: 3, over, pa, t, rho, vel: DVec3::X * 400.0, flow: DVec3::ZERO, share: engine::world::air_left(over), rage: 0.0 }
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
                let (own, _, amb, _) = sky(Vec3::ZERO, (1.0, 1.0, 0.0), 0.0, deep, &Here { t: l.t, ..here(-l.from) });
                assert!(amb > 0.7 && own.max_element() > 0.3 * Vec3::from(l.glow).max_element(), "{name} {}: a craft in it is lit by it, by night too", l.name);
                let flat = fill(deep, &Here { t: l.t, ..here(-l.from) });
                assert!(flat.min_element() > 0.1 && flat.max_element() < 0.3, "{name} {}: {flat}", l.name);
                let eye = body.centre + DVec3::X * (body.radius - l.from);
                let out = Look::default().gpu(&w, b, eye, DMat3::IDENTITY, (body.centre - eye).as_vec3(), false);
                assert_eq!((out[LOW][3], out[LOW + 3 + 4 * k][0]), (deep.layer.len() as f32, l.from as f32), "{name}");
                assert_eq!(out[LOW + 1][3], (body.radius - w.gas_floor(b)) as f32);
            }
        }
        let (post, low, me) = (include_str!("post.wgsl"), include_str!("low.wgsl"), std::mem::size_of::<Gpu>() / 16);
        assert!(post.contains(&format!("deep: array<vec4f, {me}>")), "one size on both sides");
        assert!(low.contains(&format!("u.deep[{}].w", LOW)) && low.contains(&format!("{} + 4 * k", LOW + 3)));
        assert!(low.contains(&format!("const LO_CLOCK: f32 = {CLOCK:.1};")), "one clock on both sides");
    }

    /// Every layer has its own sound, which comes on and goes with no step, and nothing sounds of a sea over the first.
    #[test]
    fn each_deep_layer_has_its_sound() {
        let b = &engine::bodies::BODIES;
        for name in ["Jupiter", "Saturn", "Uranus", "Neptune"] {
            let d = b.iter().find(|r| r.name == name).unwrap().deep.as_ref().unwrap();
            let bed = d.bed.as_ref().unwrap().at;
            let at = |m: f64| depths(d, m, bed - m);
            assert_eq!(at(1000.0), Depths::NONE, "{name}");
            for l in &d.layer {
                let o = at(l.from);
                let own = match l.looks {
                    Looks::Liquid => o.sea,
                    Looks::Drops => o.drops,
                    Looks::Gems => o.gems,
                    Looks::Metal => o.metal,
                };
                assert!(own == 1.0 && o.gas < 0.3, "{name} {}: {o:?}", l.name);
            }
            assert!(at(bed).bed == 1.0 && at(bed - 100.0).bed == 0.0 && at(bed).drops == 0.0, "{name}");
            let list = |o: Depths| [o.sea, o.drops, o.gems, o.metal, o.bed, o.gas];
            let jump = (0..bed as usize / 5).map(|k| (list(at(5.0 * k as f64)), list(at(5.0 * k as f64 + 5.0)))).flat_map(|(a, b)| (0..6).map(move |i| (a[i] - b[i]).abs())).fold(0.0, f32::max);
            assert!(jump < 0.1, "{name}: a step of {jump}");
        }
    }

    #[test]
    fn thunder_follows_its_flash() {
        let (mut l, d) = (Look { heard: (-1, false), ..Default::default() }, deep());
        let (mut flashes, mut heard) = (0, Vec::new());
        let mut last = -1;
        for k in 0..60 * 120 {
            let t = 1000.0 + k as f64 / 60.0;
            if let Some((n, since, p)) = l.struck(t, d, -700.0) {
                assert!((0.0..STROKE_S).contains(&since) && p[2] < 0.0 && DVec3::from(p).length() < 2000.0);
                flashes += (n != last) as i32;
                last = n;
            }
            heard.extend(l.thunder(t, d, -700.0, 0.0));
        }
        assert!((20..60).contains(&flashes), "{flashes} in two minutes");
        assert!((heard.len() as i32 - flashes).abs() <= 2, "{} heard of {flashes}", heard.len());
        assert!(l.struck(1000.0, d, 5000.0).is_none(), "none seen from space");
    }

    /// Going in and out of the great storm cuts no flash off, and in it lightning strikes more often.
    #[test]
    fn its_lightning_changes_between_strokes() {
        let (mut l, d) = (Look::default(), deep());
        let (mut was, mut strokes) = (None, [0; 2]);
        for k in 0..60 * 600 {
            let t = k as f64 / 60.0;
            let rage = ((t * 0.7).sin() > 0.0) as u8 as f64;
            let raging = l.raging;
            l.season(t, rage);
            let now = l.struck(t, d, -700.0).map(|(n, since, p)| (n, since, p));
            if raging != l.raging {
                assert!([was, now].iter().flatten().all(|s| flicker(s.1) < 0.05), "a flash cut off at {t}");
            }
            strokes[l.raging as usize] += now.is_some_and(|s| s.1 < 1.0 / 60.0) as i32;
            was = now;
        }
        assert!(strokes[1] > strokes[0] && strokes[0] > 20, "{strokes:?}");
    }

    #[test]
    fn a_fall_howls_and_hanging_in_it_is_quiet() {
        let a = here(-500.0);
        assert!(wind(&a, a.vel) < 0.15 && wind(&a, a.vel - DVec3::Y * 40.0) > 0.7);
        assert_eq!(wind(&here(1500.0), DVec3::ZERO), 0.0);
        // but in the great storm it howls round one who hangs in it, and shakes the head, never far
        assert!(wind(&Here { rage: 1.0, ..a }, a.vel) > 0.9);
        assert_eq!(buffet(0.0, 7.0), [0.0; 3]);
        let most = (0..6000).map(|k| buffet(1.0, k as f64 / 60.0)).fold([0.0f64; 3], |m, b| [0, 1, 2].map(|i| m[i].max(b[i].abs())));
        assert!(most[0] < 1.5 && most[1] < 1.5 && (2.0..6.5).contains(&most[2]), "{most:?}");
    }

    /// The clouds stay put round an eye that drifts with the air, and go by one that does not.
    #[test]
    fn the_clouds_drift_with_the_air() {
        let mut w = World::with_grid(1536, engine::bodies::moon_columns(1536), 1, None, None, 0.0, engine::world::GENERATION);
        let b = w.bodies.iter().position(|b| b.gas).unwrap();
        let mut eye = w.bodies[b].centre + DVec3::X * (w.bodies[b].radius - 300.0);
        let mut l = Look::default();
        let ctr = |w: &World, eye: DVec3| (w.bodies[b].centre - eye).as_vec3();
        let first = l.gpu(&w, b, eye, DMat3::IDENTITY, ctr(&w, eye), false)[2];
        for _ in 0..60 {
            eye += w.deep_at(eye).unwrap().vel / 60.0;
            w.time += 1.0 / 60.0;
            l.gpu(&w, b, eye, DMat3::IDENTITY, ctr(&w, eye), false);
        }
        let now = l.gpu(&w, b, eye, DMat3::IDENTITY, ctr(&w, eye), false)[2];
        assert!((0..3).all(|k| (now[k] - first[k]).abs() < 2.0), "{first:?} {now:?}");
        w.time += 1.0;
        let still = l.gpu(&w, b, eye, DMat3::IDENTITY, ctr(&w, eye), false)[2];
        assert!((0..3).map(|k| (still[k] - now[k]).powi(2)).sum::<f32>().sqrt() > 50.0);
    }
}
