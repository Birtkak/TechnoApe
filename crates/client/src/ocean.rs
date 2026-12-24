//! What lives in the sea under Europa's ice, as the eye meets it: sparks adrift, small creatures that glow, the black smoke of the hot vents, and
//! now and then, in the trenches, something large at the edge of sight. All of it is drawn from the seed, the place and the world's clock, so two
//! players see the same; the server knows nothing of it and nothing is harmed.
use crate::app::App;
use crate::fx;
use engine::blocks::BLOCKS;
use engine::depths;
use engine::phys;
use engine::world::{mix, unit, Block, Body, World, CS};
use glam::{DVec3, IVec3};
use std::collections::HashMap;

/// The fog per metre in that water, far clearer than Terra's, and the light that comes down into it.
pub(crate) const FOG: f32 = 0.020;
pub(crate) const LIGHT: f32 = 0.025;

/// The edge of the cells of water a creature each may live in, m, how many of them round the eye are looked at, and how many are judged a frame.
const CELL: f64 = 6.0;
const CELLS: i32 = 6;
const JUDGED: usize = 24;
/// The share of the cells of water with a creature in them.
const LIVES: f32 = 0.42;
/// Far off hang great jellies, seen as a light and little more: the edge of their cells, m, how many cells round the eye, the share with one.
const HANG: f64 = 17.0;
const HANGS: i32 = 7;
const HANGING: f32 = 0.17;
/// Their cells round the eye, the nearest first.
static ROUND: std::sync::LazyLock<Vec<IVec3>> = std::sync::LazyLock::new(|| {
    let mut v: Vec<IVec3> = (-HANGS..=HANGS).flat_map(|x| (-HANGS..=HANGS).flat_map(move |y| (-HANGS..=HANGS).map(move |z| IVec3::new(x, y, z)))).filter(|d| d.length_squared() <= HANGS * HANGS).collect();
    v.sort_by_key(|d| d.length_squared());
    v
});
/// How near the eye they let it come, m.
const SHY: f64 = 4.5;
/// Sparks a second round the eye, and how far from it, m.
const SPARKS: f64 = 26.0;
const SPARKS_M: f64 = 13.0;
/// How far the vents' smoke is drawn, m, and its puffs a second.
const SMOKES_M: f64 = 46.0;
const PUFFS: f64 = 5.0;

/// The large one: how often it may come by, s, and the share of those times it does; how deep under the sea's top, m; how long it stays, s.
const COMES_S: f64 = 210.0;
const COMES: f32 = 0.7;
const COMES_DEEP: f64 = 34.0;
const STAYS_S: f64 = 46.0;
/// How far off it comes into sight, m, and how near it ever is: it makes off faster the nearer one gets.
const FAR: [f64; 2] = [30.0, 66.0];
const NEAREST: f64 = 26.0;
/// Its lengths, how far they are apart, m, and how large each is drawn, times its model.
const LENGTHS: usize = 15;
const APART: f64 = 2.5;
const SIZE: f32 = 2.7;
/// The small lights go out this near it, m.
const HUSH: f64 = 60.0;

/// The beams and the glows in the water drawn at once (post.wgsl `SEA_BEAMS`).
const BEAMS: usize = 4;
const HALOS: usize = 26;

/// A film's way: `a,r,u;a,r,u;..`, metres ahead, right and up of where it begins, and where a share `s` of it one is, smoothly through them all.
pub(crate) fn way(spec: &str, s: f64) -> Option<DVec3> {
    let p: Vec<DVec3> = spec.split(';').filter_map(|q| {
        let v: Vec<f64> = q.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        (v.len() == 3).then(|| DVec3::new(v[0], v[1], v[2]))
    }).collect();
    let last = p.len().checked_sub(1).filter(|n| *n > 0)?;
    let x = s.clamp(0.0, 1.0) * last as f64;
    let k = (x as usize).min(last - 1);
    let f = x - k as f64;
    let at = |i: isize| if i < 0 { p[0] * 2.0 - p[1] } else if i as usize > last { p[last] * 2.0 - p[last - 1] } else { p[i as usize] };
    let k = k as isize;
    let (a, b, c, d) = (at(k - 1), at(k), at(k + 1), at(k + 2));
    Some(0.5 * (2.0 * b + (c - a) * f + (2.0 * a - 5.0 * b + 4.0 * c - d) * f * f + (3.0 * b - a - 3.0 * c + d) * f * f * f))
}

/// A creature, or a length of one, to draw.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Swimmer {
    pub model: &'static str,
    pub body: usize,
    pub at: DVec3,
    /// Its left, up and ahead.
    pub axes: [DVec3; 3],
    pub size: f32,
    /// Its lights are lit.
    pub lit: bool,
}

/// The large one on its way: from `at` along `way`, `gone` m of it so far.
struct Pass {
    /// Which of the times it may come this is.
    turn: u64,
    from: DVec3,
    way: DVec3,
    gone: f64,
    since: f64,
    called: u8,
}

#[derive(Default)]
pub(crate) struct Ocean {
    /// The creatures' cells judged so far: the middle of one with room for it.
    homes: HashMap<IVec3, Option<DVec3>>,
    /// The same of the great jellies' cells.
    hangs: HashMap<IVec3, Option<DVec3>>,
    /// The seconds to the hull's next groan.
    groan: f64,
    pub show: Vec<Swimmer>,
    glows: Vec<(u16, DVec3, [f32; 3])>,
    pass: Option<Pass>,
    /// The turn it last came or was let go by.
    last: u64,
    /// Sparks and smoke owed, and the vents near by with the footprint last looked at.
    sparks: f64,
    puffs: f64,
    vents: Vec<DVec3>,
    looked: usize,
    /// The footprint that look goes round: it stays while one swims on.
    round: Option<Block>,
    found: Vec<DVec3>,
    /// The second a small one last called in.
    call: u64,
    /// The world's second of the last frame.
    clock: f64,
    /// A film wants the large one now (`acts=..:deep one`).
    pub film: bool,
}

fn hash(p: IVec3, salt: u64) -> u64 {
    mix(mix(p.x as u32 as u64 ^ (p.y as u32 as u64) << 32 ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15)) ^ p.z as u32 as u64)
}

/// Whether `p` is water of the sea with `r` m free round it.
fn free(w: &World, p: DVec3, r: f64) -> bool {
    let dirs = [DVec3::X, DVec3::NEG_X, DVec3::Y, DVec3::NEG_Y, DVec3::Z, DVec3::NEG_Z];
    w.water_surface(p).is_some() && dirs.iter().all(|d| !BLOCKS.solid(w.block(w.block_at(p + *d * r))))
}

/// The axes (left, up, ahead) of one that looks along `fwd`.
fn facing(up: DVec3, fwd: DVec3) -> [DVec3; 3] {
    let z = fwd.normalize_or(up.any_orthonormal_vector());
    let x = up.cross(z).normalize_or(z.any_orthonormal_vector());
    [x, z.cross(x), z]
}

/// The creatures of the cell with home `at` and hash `h` at world time `t`: a jelly, a comb jelly or a school of fish, on their rounds.
fn creatures(at: DVec3, up: DVec3, h: u64, t: f64, body: usize, eye: DVec3, out: &mut Vec<Swimmer>) {
    let u = |k: u64| unit(mix(h ^ k)) as f64;
    let e = up.any_orthonormal_vector();
    let n = up.cross(e);
    let (a, w) = (u(1) * 6.3, 0.10 + 0.12 * u(2));
    let round = |t: f64, r: f64| at + (e * (t * w + a).cos() + n * (t * w * 1.3 + 2.0 * a).sin()) * r + up * (t * w * 0.7 + a).sin() * r * 0.5;
    let shy = |p: DVec3| {
        let d = p - eye;
        p + d.normalize_or(up) * (SHY - d.length()).max(0.0)
    };
    let kind = u(3);
    let mut put = |model, p: DVec3, axes, size| out.push(Swimmer { model, body, at: shy(p), axes, size, lit: true });
    if kind < 0.42 {
        // (it beats: up in a push, down in a glide)
        let beat = (t * (0.9 + 0.5 * u(4)) + a).sin();
        let p = round(t, 1.4) + up * beat.max(0.0) * 0.18;
        put("lantern jelly", p, facing(up, e), (0.7 + 1.1 * u(5) + 0.08 * beat) as f32);
    } else if kind < 0.62 {
        put("comb jelly", round(t, 1.6), facing(up, round(t + 0.2, 1.6) - round(t - 0.2, 1.6)), (0.7 + 0.8 * u(5)) as f32);
    } else {
        for k in 0..3 + (u(6) * 5.0) as u64 {
            let (lag, side) = (k as f64 * 0.32, (u(20 + k) - 0.5) * 1.3);
            let at = |t: f64| round(t * 4.0 - lag, 1.7) + up * side * 0.6 + e * side * 0.7;
            put("glass fish", at(t), facing(up, at(t + 0.05) - at(t - 0.05)), (0.8 + 0.5 * u(30 + k)) as f32);
        }
    }
}

/// Where the large one comes by for an eye at `eye`: a place in a trench at the edge of sight, and the way it goes from there, across or away.
fn comes_by(b: &Body, eye: DVec3) -> Option<(DVec3, DVec3)> {
    let mid = |c: &engine::world::Cave| b.centre + b.dir(c.face as usize, c.at.x, c.at.y) * b.layer_r(c.at.z + 0.4 * c.h);
    let mut near: Vec<DVec3> = b.caves.iter().filter(|c| engine::caves::CAVES.kinds.get(c.kind as usize).is_some_and(|k| k.shape == engine::caves::Shape::Abyss)).map(mid).filter(|p| (FAR[0]..FAR[1] + 30.0).contains(&p.distance(eye))).collect();
    near.sort_by(|p, q| (p.distance(eye) - 44.0).abs().total_cmp(&(q.distance(eye) - 44.0).abs()));
    let from = *near.first().filter(|p| p.distance(eye) < FAR[1])?;
    // (on to another part of the trench that lies no nearer to the eye)
    let to = near.iter().skip(1).filter(|p| p.distance(from) > 12.0 && p.distance(eye) > from.distance(eye) - 8.0).min_by(|p, q| p.distance(from).total_cmp(&q.distance(from))).copied();
    let away = (from - eye).normalize_or(DVec3::X);
    let way = to.map_or(away.any_orthonormal_vector(), |p| (p - from).normalize_or(away));
    Some((from, way))
}

/// The lengths of the large one, its head `gone` m along, at world time `t`.
fn lengths(p: &Pass, up: DVec3, t: f64, body: usize) -> Vec<Swimmer> {
    let side = p.way.cross(up).normalize_or(p.way.any_orthonormal_vector());
    let at = |k: f64| {
        let s = p.gone - k * APART;
        p.from + p.way * s + side * 2.6 * (s * 0.11 - t * 0.5).sin() * (0.35 + k * 0.06) + up * 1.3 * (s * 0.07 + t * 0.21).sin()
    };
    (0..LENGTHS).map(|k| {
        let q = k as f64;
        let model = if k == 0 { "deep one head" } else if k + 1 == LENGTHS { "deep one tail" } else { "deep one body" };
        // (a wave of dim light runs down it, dark between: a row of small lights, until they all move at once)
        let wave = (t * 0.35 - q / LENGTHS as f64 * 1.4).rem_euclid(1.0);
        let taper = 1.0 - 0.045 * (q - 4.0).max(0.0);
        Swimmer { model, body, at: at(q), axes: facing(up, at(q - 0.5) - at(q + 0.5)), size: SIZE * taper as f32, lit: if k == 0 { (t * 0.23).fract() < 0.8 } else { wave < 0.24 } }
    }).collect()
}

impl App {
    /// Each frame: the life round an eye in Europa's sea; elsewhere there is none.
    pub(crate) fn ocean_play(&mut self) {
        let eye = self.cam.0;
        let b = self.world.frame_at(eye);
        self.ocean.show.clear();
        self.ocean.glows.clear();
        let deep = if b == engine::world::INERTIAL { None } else { depths::at(&self.world, eye) };
        let Some(deep) = deep else {
            if !self.ocean.homes.is_empty() {
                self.ocean = Ocean { last: self.ocean.last, film: self.ocean.film, ..Default::default() };
            }
            return;
        };
        let (t, dt) = (self.world.time, self.ocean.passed(self.world.time));
        let (up, centre) = (phys::up(&self.world, eye), self.world.bodies[b].centre);
        // (`deep=S`: a filmed stand has it come by S seconds in)
        if self.args.0.get("deep").and_then(|s| s.parse().ok()).is_some_and(|s: f64| (s..s + dt).contains(&(t - self.time0))) {
            self.ocean.film = true;
        }
        self.large_one(b, eye, up, deep, dt);
        let hush = self.ocean.pass.as_ref().map(|p| (p.from + p.way * (p.gone - 12.0), ((t - p.since) / 5.0).min((STAYS_S + 6.0 - (t - p.since)) / 6.0).clamp(0.0, 1.0)));
        // the small ones, the nearest cells first judged
        let o = &mut self.ocean;
        let c = (eye / CELL).floor().as_ivec3();
        let (mut judged, mut show) = (0, Vec::new());
        for x in -CELLS..=CELLS {
            for y in -CELLS..=CELLS {
                for z in -CELLS..=CELLS {
                    let d = IVec3::new(x, y, z);
                    let h = hash(c + d, b as u64 + 0x5ea);
                    if d.length_squared() > CELLS * CELLS || unit(h) >= LIVES {
                        continue;
                    }
                    let home = match o.homes.get(&(c + d)) {
                        Some(x) => *x,
                        None if judged < JUDGED => {
                            judged += 1;
                            let p = ((c + d).as_dvec3() + 0.5) * CELL;
                            let home = free(&self.world, p, 2.2).then_some(p);
                            o.homes.insert(c + d, home);
                            home
                        }
                        None => None,
                    };
                    let Some(p) = home else { continue };
                    // (round the large one they put their lights out, one after the other, and are gone in the dark)
                    if hush.is_some_and(|(at, k)| p.distance(at.lerp(eye, 0.35)) < HUSH && unit(mix(h ^ 77)) < k as f32) {
                        continue;
                    }
                    let first = show.len();
                    creatures(p, phys::up(&self.world, p), h, t, b, eye, &mut show);
                    // (they come up out of the dark, not all at once at the last cell)
                    let near = ((CELL * CELLS as f64 - p.distance(eye)) / 9.0).clamp(0.02, 1.0) as f32;
                    show[first..].iter_mut().for_each(|s| s.size *= near);
                }
            }
        }
        if o.homes.len() > 1 << 13 {
            o.homes.clear();
        }
        // the great ones far off, that show how far the dark goes on
        let c = (eye / HANG).floor().as_ivec3();
        // (a dozen a frame, the nearest first: all of them within half a second)
        let mut judged = 0;
        for &d in ROUND.iter() {
            let h = hash(c + d, b as u64 + 0x6ea7);
            if unit(h) >= HANGING {
                continue;
            }
            let home = match o.hangs.get(&(c + d)) {
                Some(x) => *x,
                None if judged < 12 => {
                    judged += 1;
                    let p = ((c + d).as_dvec3() + 0.5) * HANG;
                    let home = free(&self.world, p, 5.0).then_some(p);
                    o.hangs.insert(c + d, home);
                    home
                }
                None => None,
            };
            let Some(p) = home else { continue };
            if hush.is_some_and(|(at, k)| p.distance(at.lerp(eye, 0.35)) < 1.5 * HUSH && unit(mix(h ^ 77)) < k as f32) {
                continue;
            }
            let up = phys::up(&self.world, p);
            let (a, beat) = (unit(mix(h ^ 3)) as f64 * 6.3, (t * 0.5 + unit(mix(h ^ 4)) as f64 * 6.3).sin());
            let at = p + up * (2.0 * (t * 0.05 + a).sin() + 0.3 * beat);
            // (out of the way of one who swims up to it)
            let off = at - eye;
            let at = at + off.normalize_or(up) * (9.0 - off.length()).max(0.0);
            let near = ((HANG * HANGS as f64 - off.length()) / 25.0).clamp(0.02, 1.0) as f32;
            let size = (2.2 + 2.6 * unit(mix(h ^ 5)) + 0.12 * beat as f32) * near;
            show.push(Swimmer { model: "lantern jelly", body: b, at, axes: facing(up, up.any_orthonormal_vector()), size, lit: true });
        }
        if o.hangs.len() > 1 << 13 {
            o.hangs.clear();
        }
        o.show.extend(show);
        o.glow(eye);
        // a call now and then from one of them, none while they hide
        let s = (t / 7.0) as u64;
        if s != o.call {
            o.call = s;
            let at = o.show.iter().find(|s| s.model == "lantern jelly").map(|s| s.at);
            if let Some(at) = at.filter(|_| unit(mix(s ^ 0xca11)) < 0.45 && hush.is_none()) {
                self.audio.play("sea.call", Some(at), 0.8, 1.0, false);
            }
        }
        // the sparks, and the smoke of the vents
        let calm = hush.map_or(1.0, |h| 1.0 - h.1);
        self.ocean.sparks += SPARKS * calm * dt;
        let mut k = (t * 1000.0) as u64;
        while self.ocean.sparks >= 1.0 {
            self.ocean.sparks -= 1.0;
            k = mix(k ^ self.ocean.sparks.to_bits());
            let r = |s| unit(mix(k ^ s)) as f64 * 2.0 - 1.0;
            let p = eye + DVec3::new(r(1), r(2), r(3)) * SPARKS_M;
            if self.world.water_surface(p).is_some() {
                self.fx.play_named("sea spark", &fx::At::point(b as u16, p - centre, up * 0.05 * r(4), 40.0));
            }
        }
        self.groans(deep, dt);
        self.vents_near(b, eye);
        self.ocean.puffs += PUFFS * dt;
        if self.ocean.puffs >= 1.0 {
            self.ocean.puffs = self.ocean.puffs.fract();
            for at in self.ocean.vents.iter().filter(|v| v.distance(eye) < SMOKES_M) {
                self.fx.play_named("vent smoke", &fx::At::point(b as u16, *at - centre, phys::up(&self.world, *at) * 0.4, 40.0));
            }
        }
    }

    /// The hull of the craft one sits in groans, the oftener the nearer it is to what it holds, and in the great deep any hull does.
    fn groans(&mut self, deep: f64, dt: f64) {
        let holds = self.rover_in().and_then(|(id, _)| self.rover_holds(id));
        let Some(holds) = holds.filter(|h| deep > 0.55 * h || deep > 70.0) else { return };
        let k = (deep / holds).max(deep / 260.0).clamp(0.3, 1.0);
        self.ocean.groan -= dt;
        if self.ocean.groan <= 0.0 {
            let u = unit(mix((self.world.time * 100.0) as u64)) as f64;
            self.ocean.groan = (5.0 + 16.0 * (1.0 - k)) * (0.6 + 0.8 * u);
            self.audio.play("hull.groan", None, (0.35 + 0.65 * k * k) as f32, (1.12 - 0.25 * u) as f32, false);
        }
    }

    /// How loud the deep is to an eye in that sea, 0 to 1: nothing under the ice, all of it at the bottom of a trench.
    pub(crate) fn deep_hum(&self, eye: DVec3) -> f32 {
        depths::at(&self.world, eye).map_or(0.0, |d| ((d - 15.0) / 110.0).clamp(0.0, 1.0) as f32)
    }

    /// The beams and the glows in that water, as post.wgsl takes them (`sea_lit`, `sea_glow`; in `Post::jets`, whose geysers no eye under water
    /// sees): up to `BEAMS` lamps of diving crafts and in hands, each as far as the rock before it, then the lit creatures and the vents nearest to the eye.
    pub(crate) fn sea_lights(&self, hands: &[((u16, DVec3, [f32; 3]), DVec3)], eye: DVec3, m: glam::DMat3) -> crate::gi::Jets {
        let mut out = [[0.0; 4]; 65];
        let v = |p: DVec3, w: f32| (m * p).as_vec3().extend(w).to_array();
        let near = |p: &DVec3| p.distance_squared(eye);
        let mut beams: Vec<(DVec3, DVec3, [f32; 3])> = self.rover_beams();
        beams.extend(hands.iter().map(|(h, fwd)| (h.1, fwd.normalize_or(DVec3::X), h.2.map(|c| c * 0.45))));
        beams.retain(|b| near(&b.0) < 150.0 * 150.0);
        beams.sort_by(|a, b| near(&a.0).total_cmp(&near(&b.0)));
        beams.truncate(BEAMS);
        for (k, (at, dir, l)) in beams.iter().enumerate() {
            let far = (0..55).map(f64::from).find(|d| BLOCKS.solid(self.world.block(self.world.block_at(*at + *dir * *d)))).unwrap_or(55.0);
            out[1 + 3 * k] = v(*at - eye, far as f32);
            out[2 + 3 * k] = v(*dir, 0.0);
            out[3 + 3 * k] = [l[0], l[1], l[2], 0.0];
        }
        // (taken to the models by now: figures.rs)
        let jelly = self.models.swimmers.iter().filter(|s| s.lit && s.model == "lantern jelly").map(|s| (s.at - s.axes[1] * 0.2 * s.size as f64, 0.05 * s.size * s.size.sqrt(), GLOW));
        // (from the edge of where they are looked for they come up slowly)
        let vents = self.ocean.vents.iter().map(|p| (*p, 0.9 * ((135.0 - p.distance(eye)) / 45.0).clamp(0.01, 1.0) as f32, [0.9, 0.34, 0.10]));
        let mut glows: Vec<_> = jelly.chain(vents).collect();
        // (the nearest, a strong one as if nearer)
        glows.sort_by(|a, b| (near(&a.0) / a.1 as f64).total_cmp(&(near(&b.0) / b.1 as f64)));
        glows.truncate(HALOS);
        let from = 1 + 3 * BEAMS;
        for (k, (at, s, l)) in glows.iter().enumerate() {
            out[from + 2 * k] = v(*at - eye, *s);
            out[from + 1 + 2 * k] = [l[0], l[1], l[2], 0.0];
        }
        out[0][2] = beams.len() as f32;
        out[0][3] = glows.len() as f32;
        out
    }

    /// The hot vents round the eye, one footprint of the ground a frame.
    fn vents_near(&mut self, b: usize, eye: DVec3) {
        const R: i32 = 4;
        let at = *self.ocean.round.get_or_insert_with(|| self.world.block_at(eye));
        let side = 2 * R + 1;
        let n = self.ocean.looked as i32;
        let (x, y) = (at.pos.x.div_euclid(CS) + n % side - R, at.pos.y.div_euclid(CS) + n / side - R);
        if let Some(foot) = engine::grotto::vent_of(&self.world, b, at.face, x, y) {
            let foot = Block { pos: foot, ..at };
            if self.world.edit(Block { pos: foot.pos - IVec3::Z, ..foot }).is_none() && self.world.edit(foot).is_none() {
                let mid = self.world.block_centre(foot);
                self.ocean.found.push(mid + phys::up(&self.world, mid) * 1.35);
            }
        }
        self.ocean.looked += 1;
        if self.ocean.looked as i32 >= side * side {
            self.ocean.looked = 0;
            self.ocean.round = None;
            self.ocean.vents = std::mem::take(&mut self.ocean.found);
        }
    }

    /// The large one: whether it comes by, how far it is, its lengths to draw and its call.
    fn large_one(&mut self, b: usize, eye: DVec3, up: DVec3, deep: f64, dt: f64) {
        let t = self.world.time;
        let turn = (t / COMES_S) as u64;
        if self.ocean.pass.is_none() && (turn != self.ocean.last && !self.args.0.contains_key("deep") || self.ocean.film) {
            let h = mix(turn ^ 0xdee9);
            let film = std::mem::take(&mut self.ocean.film);
            // (from somewhere in its turn on; what there is to see is asked once)
            if film || t.rem_euclid(COMES_S) > unit(mix(h)) as f64 * (COMES_S - STAYS_S - 8.0) {
                self.ocean.last = turn;
                if deep > COMES_DEEP && unit(h) < COMES || film {
                    self.ocean.pass = comes_by(&self.world.bodies[b], eye).map(|(from, way)| Pass { turn, from, way, gone: 0.0, since: t, called: 0 });
                }
            }
        }
        let Some(p) = self.ocean.pass.as_mut() else { return };
        let s = t - p.since;
        let head = p.from + p.way * p.gone;
        let far = head.distance(eye);
        if !(0.0..STAYS_S + 6.0).contains(&s) || p.turn > turn + 1 || far > 130.0 {
            self.ocean.pass = None;
            return;
        }
        // it goes by slowly, and faster the nearer one comes; one that came too near sees it turn away
        let near = (NEAREST + 14.0 - far).max(0.0);
        p.gone += (1.9 + 0.7 * near + if s > STAYS_S { 9.0 } else { 0.0 }) * dt;
        if far < NEAREST {
            let away = (head - eye).normalize_or(p.way);
            p.from = head - p.way * p.gone;
            let way = p.way.lerp(away, (1.5 * dt).min(1.0)).normalize_or(away);
            p.from = head - way * p.gone;
            p.way = way;
        }
        let call = [3.0, 27.0].iter().filter(|x| s > **x).count() as u8;
        if call > p.called {
            p.called = call;
            self.audio.play("sea.deep", Some(head), 1.0, if call == 1 { 1.0 } else { 0.84 }, false);
        }
        // the water it moves is felt a little
        self.tremor = self.tremor.max((0.10 * (1.0 - far / 80.0).max(0.0) * (s / 4.0).min(1.0)) as f32);
        // (it is there once the small lights are out)
        if s > 4.0 {
            let p = self.ocean.pass.as_ref().expect("on its way");
            let all = lengths(p, up, t, b);
            self.ocean.show.extend(all);
        }
    }
}

/// The light a jelly throws on the rock and the water's things round it, and how many of them do, the nearest first (more in one place cost, and
/// end in hard lines).
const GLOW: [f32; 3] = [0.10, 0.34, 0.42];
const GLOWS: usize = 3;

impl Ocean {
    /// The lights of the jellies nearest to the eye.
    pub(crate) fn lamps(&self) -> Vec<(u16, DVec3, [f32; 3])> {
        self.glows.clone()
    }

    /// Which jellies give light to an eye at `eye`.
    fn glow(&mut self, eye: DVec3) {
        let mut near: Vec<&Swimmer> = self.show.iter().filter(|s| s.model == "lantern jelly").collect();
        near.sort_by(|a, b| a.at.distance_squared(eye).total_cmp(&b.at.distance_squared(eye)));
        self.glows = near.iter().take(GLOWS).map(|s| (s.body as u16, s.at - s.axes[1] * 0.3, GLOW)).collect();
    }

    /// The seconds since the last frame as the world runs, none in a jump of its clock.
    fn passed(&mut self, t: f64) -> f64 {
        (t - std::mem::replace(&mut self.clock, t)).clamp(0.0, 0.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_small_ones_keep_near_home_and_off_the_eye() {
        for k in 0..200u64 {
            let mut out = Vec::new();
            let at = DVec3::new(0.0, 0.0, 700.0);
            let eye = at + DVec3::X * 3.0;
            creatures(at, DVec3::Z, mix(k), k as f64 * 3.7, 2, eye, &mut out);
            assert!(!out.is_empty() && out.len() <= 8);
            for s in &out {
                assert!(s.at.distance(eye) >= SHY - 1e-6 && s.at.distance(at) < CELL + SHY, "{s:?}");
                assert!(s.axes.iter().all(|a| (a.length() - 1.0).abs() < 1e-6) && s.axes[0].cross(s.axes[1]).distance(s.axes[2]) < 1e-6);
            }
        }
    }

    #[test]
    fn a_way_goes_through_its_points() {
        let w = "0,0,0; 10,0,0;10,5,-8";
        assert_eq!([0.0, 0.5, 1.0].map(|s| way(w, s).unwrap()), [DVec3::ZERO, DVec3::X * 10.0, DVec3::new(10.0, 5.0, -8.0)]);
        assert!(way(w, 0.25).unwrap().distance(DVec3::X * 5.0) < 1.5 && way("", 0.5).is_none() && way("1,2,3", 0.5).is_none());
    }

    #[test]
    fn the_large_one_is_long_dark_and_in_one_piece() {
        let mut p = Pass { turn: 1, from: DVec3::new(0.0, 0.0, 700.0), way: DVec3::X, gone: 0.0, since: 0.0, called: 0 };
        for k in 0..60 {
            p.gone = k as f64;
            let all = lengths(&p, DVec3::Z, k as f64 * 0.7, 2);
            assert!(all.windows(2).all(|w| (1.2..3.6).contains(&w[0].at.distance(w[1].at))), "no gap in it");
            assert!(all[0].at.distance(all[LENGTHS - 1].at) > 28.0 && all.iter().filter(|s| s.lit).count() <= LENGTHS / 2);
        }
    }
}
