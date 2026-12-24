//! The light of a world's thin air: the auroras round its magnetic poles or over its whole night, and a haze too thin to feel (`bodies::Aurora`,
//! `Haze`; 0164-magnetic-field). Drawn by post.wgsl `aurora` and `haze` for one world at a time, the one the camera is at.
use engine::bodies::Glow;
use engine::world::World;
use glam::{DVec3, Vec3, Vec4};

/// `Post::aur`: the aurora's body: its centre from the camera, w the radius the heights are over; the camera's axes to its magnetic ones, as columns
/// (z along its northern magnetic pole), their w the foot, the top (m over that radius) and the half width of the band the curtains fold in (rad);
/// the colours at the foot (w 1 for a glow over the whole night, not curtains) and at the top (w the size of a curtain's cell, m); the oval's angle
/// from the pole, its brightness (0: none), the clock in its hour, how much of the sun is hidden there. Then the haze's body: its centre and
/// radius; its colour and how thick (0: none); its scale height, m, and its layers.
pub type Gpu = [[f32; 4]; 10];

/// The home's: the heights over its sea, m, the band, rad, the cell, m, and its colours (0164, the developer 2026-11-28).
const HOME: ([f64; 2], f32, f32) = ([450.0, 900.0], 0.07, 6.0);
const GREEN: [f32; 3] = [0.2, 1.0, 0.42];
const PINK: [f32; 3] = [1.1, 0.16, 0.6];
/// At 70 % of the field's brightness: the developer found it too intense, 2026-11-28.
const CALM: f64 = 0.7;
/// A giant's curtains take over from the ring its disc shows (`giant`) between these many of its radii from its middle.
const NEAR: [f64; 2] = [1.6, 1.25];
/// A solar storm at its height: the ovals this much wider, and this many times as bright on top.
const WIDER: f64 = 0.45;
const BRIGHTER: f64 = 1.3;

/// The least height a haze takes to thin to a third, m.
const HAZE_M: f64 = 40.0;

/// What the camera's own place has to do with it: the field's scale (`field=`), how light the air is here (0 to 1), the clock, how hard a solar storm blows.
#[derive(Clone, Copy)]
pub struct Now {
    pub scale: f64,
    pub day: f32,
    pub clock: f64,
    pub storm: f64,
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How much of body b's own light is drawn as curtains with the camera `dist` m from its middle.
pub fn near(world: &World, b: usize, dist: f64) -> f64 {
    if world.rows[b].aurora.is_none() { 0.0 } else { smooth(NEAR[0], NEAR[1], dist / world.bodies[b].radius) }
}

/// Where the ovals of body b lie, radians from its magnetic poles, and how bright they are (1 the home's), with a solar storm of `storm`.
pub fn oval(world: &World, b: usize, scale: f64, storm: f64) -> (f64, f64) {
    let a = engine::sky::aurora(world.field(b) * scale);
    let row = world.rows[b].aurora.as_ref();
    let colat = row.and_then(|r| r.colat).map_or(a.colat, f64::to_radians) * (1.0 + WIDER * storm);
    // (a storm brings the ovals near the equator, not over it; a weak field's own lie on it)
    let colat = if storm > 0.0 { colat.min(std::f64::consts::FRAC_PI_2) } else { colat };
    let own = row.map_or(1.0, |r| r.bright as f64);
    let bright = match row.map(|r| r.when) {
        None | Some(Glow::Field) => a.bright * own * (1.0 + BRIGHTER * storm),
        Some(Glow::Always) => own * (1.0 + 0.5 * storm),
        Some(Glow::Storm) => own * storm,
    };
    (colat, bright)
}

/// Body b's northern magnetic pole in its own axes; `turn`: how far its bands have turned about its pole, where its axes do not turn with it (a giant).
pub fn pole(world: &World, b: usize, turn: f64) -> DVec3 {
    let m = world.rows[b].magnet.to_radians();
    DVec3::new(m.sin() * turn.cos(), m.sin() * turn.sin(), m.cos())
}

/// The numbers for this frame. `place(b)`: body b's centre from the camera and its axes, in the camera's; None for one the GPU does not hold.
/// `turn(b)`: as in `pole`. `eye` in inertial metres.
pub fn gpu(world: &World, eye: DVec3, now: Now, place: &dyn Fn(usize) -> Option<([f32; 4], [[f32; 4]; 3])>, turn: &dyn Fn(usize) -> f64) -> Gpu {
    let mut out = [[0.0; 4]; 10];
    let dist = |b: usize| (world.pose(b, world.time).centre - eye).length();
    let at = (1..world.bodies.len()).filter(|b| world.rows[*b].aurora.is_some()).map(|b| (near(world, b, dist(b)), b)).fold((0.0, 0), |a, b| if b.0 > a.0 { b } else { a });
    let (share, b) = if at.0 > 0.0 { at } else { (1.0, 0) };
    if let Some((ctr, rot)) = place(b) {
        let body = &world.bodies[b];
        let (colat, bright) = oval(world, b, now.scale, now.storm);
        // it fades out as the air here lightens through twilight (a day sky drowns it)
        let x = ((now.day - 0.02) / 0.25).clamp(0.0, 1.0);
        let bright = CALM * bright * share * (1.0 - x * x * (3.0 - 2.0 * x)) as f64;
        let ([from, to], band, cell, low, high, glow, sea) = match &world.rows[b].aurora {
            // (over its lowest ground: the shader draws none for a camera under that)
            Some(a) => {
                let r = body.radius * if body.gas { 1.0 } else { 0.96 };
                let glow = a.when != Glow::Field;
                let up = [a.from, a.to].map(|k| k * body.radius + body.radius - r);
                (up, if glow { std::f32::consts::FRAC_PI_2 } else { 0.09 }, ((up[1] - up[0]) / 75.0) as f32, a.low, a.high, glow, r)
            }
            None => (HOME.0, HOME.1, HOME.2, GREEN, PINK, false, body.sea.map_or(body.radius, |s| body.layer_r(s))),
        };
        let [x, y, z] = rot.map(|v| Vec3::new(v[0], v[1], v[2]).as_dvec3());
        let p = pole(world, b, turn(b));
        let north = x * p.x + y * p.y + z * p.z;
        // (upright, its axes stay the body's own)
        let (east, up) = if world.rows[b].magnet == 0.0 { (x, y) } else {
            let e = (x - north * x.dot(north)).normalize();
            (e, north.cross(e))
        };
        // Io's is seen by day too while its giant hides the sun
        let hidden = world.rows[b].parent.map_or(0.0, |g| world.sky.covered(world.time, eye, world.pose(g, world.time).centre, world.bodies[g].radius));
        let row = |v: DVec3, w: f32| v.as_vec3().extend(w).to_array();
        out[0] = [ctr[0], ctr[1], ctr[2], sea as f32];
        (out[1], out[2], out[3]) = (row(east, from as f32), row(up, to as f32), row(north, band));
        (out[4], out[5]) = ([low[0], low[1], low[2], glow as u8 as f32], [high[0], high[1], high[2], cell]);
        out[6] = [if glow { std::f32::consts::FRAC_PI_2 } else { colat as f32 }, bright as f32, now.clock.rem_euclid(3600.0) as f32, if b == 0 { 0.0 } else { hidden as f32 }];
    }
    // the haze of the nearest world that has one, while the camera is near enough to see more than a line of it
    let hazy = (1..world.bodies.len()).filter_map(|b| Some((dist(b) / world.bodies[b].radius, b, world.rows[b].haze?))).filter(|h| h.0 < 12.0).min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((far, b, h)) = hazy {
        if let Some((ctr, _)) = place(b) {
            let r = world.bodies[b].radius;
            out[7] = [ctr[0], ctr[1], ctr[2], r as f32];
            out[8] = [h.colour[0], h.colour[1], h.colour[2], h.much * (1.0 - smooth(8.0, 12.0, far)) as f32];
            // (no thinner than the ground is rough, on a small world)
            out[9] = [(h.high * r).max(HAZE_M) as f32, h.layers as f32, 0.0, 0.0];
        }
    }
    out
}

/// Whether any aurora light can reach the screen this frame: false only when no piece of either oval's band is in the frustum, over the
/// horizon and in night. Each of `AU_SEGS` pieces tested as a sphere. `planes`: `frustum_planes` of the camera-centred view-projection.
pub fn seen(planes: &[Vec4; 6], sun: Vec3, g: &Gpu) -> bool {
    const AU_SEGS: usize = 48;
    let (colat, sea, band) = (g[6][0] as f64, g[0][3] as f64, g[3][3] as f64);
    let v3 = |a: [f32; 4]| Vec3::new(a[0], a[1], a[2]).as_dvec3();
    let (ctr, sun) = (v3(g[0]), sun.as_dvec3().normalize());
    let o = -ctr; // the camera from the planet's centre
    let (r0, r1) = (sea + g[1][3] as f64, sea + g[2][3] as f64);
    // under the sea level the shader draws none; the horizon: how far round the planet the shell can be seen
    if g[6][1] <= 0.0 || o.length() < sea {
        return false;
    }
    let reach = (sea / o.length()).min(1.0).acos() + (sea / r1).acos();
    // (hidden from the sun it shines by day too; a glow over the whole night is wherever some of the night is)
    if g[6][3] > 0.0 || g[4][3] > 0.0 {
        let to_sun = o.normalize().dot(sun).clamp(-1.0, 1.0).acos();
        return g[6][3] > 0.0 || to_sun + reach >= 0.05f64.acos();
    }
    let (lo, hi) = ((colat - band).max(0.0), (colat + band).min(std::f64::consts::FRAC_PI_2));
    let (th, dth, dph) = ((lo + hi) * 0.5, (hi - lo) * 0.5, std::f64::consts::PI / AU_SEGS as f64);
    // a piece's angular half size round its centre, and its radius as a sphere (radial, then along the surface)
    let ang = dth + hi.sin() * dph;
    let rad = (r1 - r0) * 0.5 + r1 * ang;
    let night = 0.05f64.acos(); // post.wgsl `au_glow`: no light where the sun's height there is over 0.05
    let [x, y, z] = [v3(g[1]), v3(g[2]), v3(g[3])];
    let (oh, sh) = (o.normalize(), sun);
    for pole in [1.0, -1.0] {
        for k in 0..AU_SEGS {
            let ph = (k as f64 + 0.5) * 2.0 * dph;
            let up = x * (th.sin() * ph.cos()) + y * (th.sin() * ph.sin()) + z * (pole * th.cos());
            let gap = |a: DVec3| a.dot(up).clamp(-1.0, 1.0).acos();
            if gap(oh) - ang > reach || gap(sh) + ang < night {
                continue;
            }
            let c = (ctr + up * (r0 + r1) * 0.5).as_vec3();
            if planes[..5].iter().all(|p| p.truncate().dot(c) + p.w >= -rad as f32) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: Now = Now { scale: 1.0, day: 0.0, clock: 4000.0, storm: 0.0 };
    fn at(w: &World, b: usize, radii: f64, now: Now) -> Gpu {
        let c = w.pose(b, w.time).centre;
        let eye = c + DVec3::X * w.bodies[b].radius * radii;
        gpu(w, eye, now, &|b| Some(((w.pose(b, w.time).centre - eye).as_vec3().extend(w.bodies[b].radius as f32).to_array(), [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]])), &|_| 0.0)
    }

    /// The home's is as it was: on a calm night from its field, at 70 %, none by day.
    #[test]
    fn the_homes_is_as_it_was() {
        let w = World::new(768, 256, 1);
        for scale in [1.0, 0.4, 0.2, 0.05] {
            let a = engine::sky::aurora(w.field(0) * scale);
            let g = at(&w, 0, 1.01, Now { scale, ..DARK });
            assert_eq!((g[6][0], g[6][1], g[6][2]), (a.colat as f32, (0.7 * a.bright) as f32, 400.0), "field={scale}");
            assert_eq!([g[1][3], g[2][3], g[3][3], g[4][3], g[5][3]], [450.0, 900.0, 0.07, 0.0, 6.0]);
            assert_eq!([g[1], g[2], g[3]].map(|v| [v[0], v[1], v[2]]), [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        }
        assert_eq!(at(&w, 0, 1.01, Now { scale: 0.0, ..DARK })[6][1], 0.0, "field=0: none");
        assert_eq!(at(&w, 0, 1.01, Now { day: 1.0, ..DARK })[6][1], 0.0, "by day: none");
        assert!(at(&w, 0, 1.01, Now { day: 0.1, ..DARK })[6][1] < at(&w, 0, 1.01, DARK)[6][1], "fading through twilight");
    }

    /// Each world shows its own from near by, the home's elsewhere; a storm brightens and widens it, and Mars has one in a storm alone.
    #[test]
    fn each_world_has_its_own_and_a_storm_swells_it() {
        let w = World::new(768, 256, 1);
        let find = |n: &str| engine::bodies::find(n).unwrap();
        let storm = Now { storm: 1.0, ..DARK };
        for n in ["Jupiter", "Saturn", "Uranus", "Neptune", "Ganymede", "Io"] {
            let (calm, wild) = (at(&w, find(n), 1.05, DARK), at(&w, find(n), 1.05, storm));
            assert!(calm[6][1] > 0.1 && wild[6][1] > calm[6][1], "{n}: {calm:?}");
            assert!(calm[4][3] == 1.0 || wild[6][0] > calm[6][0], "{n}");
            assert!((calm[0][3] as f64 / w.bodies[find(n)].radius - 1.0).abs() < 0.05);
        }
        assert_eq!((at(&w, find("Mars"), 1.01, DARK)[6][1], at(&w, find("Mars"), 1.01, storm)[6][1] > 0.3), (0.0, true));
        assert_eq!(at(&w, find("Luna"), 1.01, DARK)[2][3], 900.0, "from Luna the home's");
        // Uranus's magnetic pole stands 59 degrees off the one it turns on, and goes round with it
        let u = find("Uranus");
        let p = pole(&w, u, 0.0);
        assert!((p.z.acos().to_degrees() - 59.0).abs() < 1e-6 && pole(&w, u, std::f64::consts::PI).dot(p) < 0.0);
        let g = at(&w, u, 1.05, DARK);
        let axes = [g[1], g[2], g[3]].map(|v| Vec3::new(v[0], v[1], v[2]));
        assert!((axes[0].cross(axes[1]) - axes[2]).length() < 1e-5 && (axes[2].as_dvec3() - p).length() < 1e-5, "{axes:?}");
        // the haze, on the two that have one and from no farther than it can be made out
        let thick = |n: &str, radii: f64| at(&w, find(n), radii, DARK)[8][3];
        assert!(thick("Pluto", 1.0) > thick("Triton", 1.0) && thick("Triton", 1.0) > 0.0 && thick("Pluto", 13.0) == 0.0 && thick("Luna", 1.0) == 0.0);
    }
}
