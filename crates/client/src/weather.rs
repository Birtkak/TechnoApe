//! The planet's air as this client draws it (ADR 0076): the server's columns (`ToClient::Sky`), the step
//! before them, and the cloud map on the GPU blended from one to the other over the grid's step, so clouds
//! move rather than jump every `weather::DT` seconds. Everything here follows from the server's columns and
//! the world's clock, so two clients see the same sky.
use engine::bake::grid::Grid;
use engine::weather::{Cell, DT};
use glam::DVec3;
use std::sync::{mpsc, Arc};
use std::time::Instant;

/// Seconds a cloud lives, from nothing to nothing, blown along by the wind (clouds.wgsl `cl_col`).
pub const LIFE: f64 = 300.0;
/// How often column winds are averaged with neighbours' for the clouds: a cloud rides one wind for minutes, and winds a
/// metre a second apart drew it into ribbons (fewer on a small planet: `smooth_wind`).
const SMOOTH: usize = 40;
/// The blend between the two steps is uploaded in this many steps a grid step (about 6 a second).
const BLEND_STEPS: f64 = 64.0;

/// The least dust byte of a column whose smog is drawn: an optical depth of about 0.06, a boiler or two's.
const SMOG_SEEN: u8 = 2;

/// `Post::atmo`'s w: the smog's height over the sea in whole metres and, as its fraction, how much of it is drawn; 0 for none.
pub fn smog_word(height: f64, strength: f64) -> f32 {
    if strength > 0.0 { height.max(1.0).floor() as f32 + 0.95 * strength.min(1.0) as f32 } else { 0.0 }
}

#[derive(Default)]
pub struct Sky {
    pub cur: Vec<Cell>,
    prev: Vec<Cell>,
    /// the world time `cur` landed
    t: f64,
    /// the wind the clouds blow with, east and north m/s, the last columns' and these', smoothed (`smooth_wind`) on a
    /// thread of its own; empty until the first is done
    wind: [Vec<[f32; 2]>; 2],
    /// the world time `wind`'s second landed
    wind_t: f64,
    grid: Option<Arc<Grid>>,
    /// the smoothing under way
    smoothing: Option<mpsc::Receiver<(Vec<[f32; 2]>, Arc<Grid>)>>,
    /// where there is smog enough to see, and the optical depth over the eye as last asked (`smog_near`, `over`)
    smog: Vec<glam::Vec3>,
    eye: f32,
    /// the blend steps last uploaded, the map's and the wind's (None: upload again)
    shown: Option<[u32; 2]>,
}

impl Sky {
    /// The server's message: every column, or the ones that changed.
    pub fn take(&mut self, t: f64, all: Vec<Cell>, changed: Vec<(u32, Cell)>) {
        if !all.is_empty() {
            self.wind = Default::default();
            self.prev = all.clone();
            self.cur = all;
        } else if self.cur.len() == self.prev.len() {
            // from what shows now, so a step that lands mid-blend (a forced weather) does not jump
            let b = self.blend(t);
            let lerp = |a: u8, c: u8| (a as f64 + (c as f64 - a as f64) * b).round() as u8;
            for (p, c) in self.prev.iter_mut().zip(&self.cur) {
                *p = [lerp(p[0], c[0]), lerp(p[1], c[1]), (lerp(p[2] ^ 0x80, c[2] ^ 0x80)) ^ 0x80, (lerp(p[3] ^ 0x80, c[3] ^ 0x80)) ^ 0x80, c[4], c[5], lerp(p[6], c[6])];
            }
        }
        for (k, c) in changed {
            if let Some(x) = self.cur.get_mut(k as usize) {
                *x = c;
            }
        }
        self.t = t;
        self.shown = None;
        let m = self.m();
        self.smog.clear();
        if m > 0 && 6 * m * m == self.cur.len() && self.cur.iter().any(|c| c[6] >= SMOG_SEEN) {
            let g = Grid::bare(m, 1.0);
            let at = |k: usize| g.dir_at(k / (m * m), (k % m) as f64 + 0.5, (k / m % m) as f64 + 0.5).as_vec3();
            self.smog.extend(self.cur.iter().enumerate().filter(|(_, c)| c[6] >= SMOG_SEEN).map(|(k, _)| at(k)));
        }
        if m > 0 && 6 * m * m == self.cur.len() {
            // (never on the frame thread, nor in the meshing's pool, whose queue it would wait behind; a newer message's
            // takes the place of one still under way)
            let (tx, rx) = mpsc::channel();
            let (cur, grid) = (self.cur.clone(), self.grid.clone());
            std::thread::spawn(move || {
                let g = grid.filter(|g| g.m == m).unwrap_or_else(|| Arc::new(Grid::new(m, 1.0)));
                let _ = tx.send((smooth_wind(&cur, &g), g));
            });
            self.smoothing = Some(rx);
        }
    }

    /// Takes the smoothed winds when they are done (`wait`: waits for them), blended in from what shows at `now`.
    fn land_wind(&mut self, now: f64, wait: bool) {
        let Some(rx) = &self.smoothing else { return };
        let got = if wait { rx.recv().ok() } else { rx.try_recv().ok() };
        let Some((new, grid)) = got else { return };
        (self.grid, self.smoothing) = (Some(grid), None);
        let b = share(self.wind_t, now) as f32;
        let old = std::mem::take(&mut self.wind);
        self.wind = if old[1].len() == new.len() {
            [old[0].iter().zip(&old[1]).map(|(p, c)| [p[0] + (c[0] - p[0]) * b, p[1] + (c[1] - p[1]) * b]).collect(), new]
        } else {
            [new.clone(), new]
        };
        // (a shot's clock stands at the end of every blend)
        self.wind_t = if now.is_finite() { now } else { self.t };
        self.shown = None;
    }

    /// The map's columns a face edge (0: none yet).
    pub fn m(&self) -> usize {
        ((self.cur.len() / 6) as f64).sqrt().round() as usize
    }

    /// The world time the last columns landed: the map's live modes draw again when it moves (`globe::State::stale`).
    pub fn stamp(&self) -> f64 {
        self.t
    }

    /// The share of the way from the last step to this one at world time `now`.
    fn blend(&self, now: f64) -> f64 {
        share(self.t, now)
    }

    /// The map as the GPU holds it at world time `now` (clouds.wgsl's layout): faces 0 to 5 (cover, rain,
    /// the clouds' wind east and north, quarter metres a second from 128) blended from the last step, then (snow,
    /// the smoke's optical depth as sent, those winds' 256ths: a cloud rides its wind for minutes, so a quarter's step would tear it).
    pub fn texels(&self, now: f64) -> Vec<u8> {
        let b = (self.blend(now) * BLEND_STEPS).round() / BLEND_STEPS;
        let lerp = |a: u8, c: u8| (a as f64 + (c as f64 - a as f64) * b).round() as u8;
        let mut out = Vec::with_capacity(self.cur.len() * 8);
        let wb = (share(self.wind_t, now) * BLEND_STEPS).round() / BLEND_STEPS;
        let wind = |k: usize| [0, 1].map(|a| {
            let [p, c] = [0, 1].map(|i| self.wind[i].get(k).map_or(0.0, |w| w[a]));
            (((p + (c - p) * wb as f32) * 4.0 + 128.0) * 256.0).round().clamp(0.0, 65535.0) as u16
        });
        for (k, (p, c)) in self.prev.iter().zip(&self.cur).enumerate() {
            let w = wind(k);
            out.extend_from_slice(&[lerp(p[0], c[0]), lerp(p[1], c[1]), (w[0] >> 8) as u8, (w[1] >> 8) as u8]);
        }
        for (k, (p, c)) in self.prev.iter().zip(&self.cur).enumerate() {
            let w = wind(k);
            out.extend_from_slice(&[c[4], lerp(p[6], c[6]), w[0] as u8, w[1] as u8]);
        }
        out
    }

    /// Whether smog can be seen from unit direction `d`: a smoky column within `reach` metres on a planet `r` in radius.
    pub fn smog_near(&self, d: DVec3, reach: f64, r: f64) -> bool {
        let (d, least) = (d.as_vec3(), (reach / r).min(std::f64::consts::PI).cos() as f32);
        self.smog.iter().any(|s| s.dot(d) >= least)
    }

    /// The smoke's optical depth over the eye at unit direction `d`: eased over a few seconds of `dt` a frame (all of it at `dt`
    /// None, a shot's), as it changes a column's width or a grid step at a time and the daylight goes by it.
    pub fn over(&mut self, d: DVec3, dt: Option<f64>) -> f32 {
        let now = crate::globe::sky_at(&self.cur, d).map_or(0.0, |c| engine::weather::dust_tau(c[6]));
        self.eye += (now - self.eye) * dt.map_or(1.0, |dt| 1.0 - (-dt / 2.5).exp()) as f32;
        // (so a clear sky is wholly clear again)
        if now == 0.0 && self.eye < 1e-3 {
            self.eye = 0.0;
        }
        self.eye
    }

    /// Writes the map when it changed or the blend moved a step; true when it wrote.
    pub fn upload(&mut self, queue: &wgpu::Queue, tex: &wgpu::Texture, now: f64) -> bool {
        let m = self.m();
        if m == 0 || m > crate::gpu::SKY_TEX as usize || 6 * m * m != self.cur.len() {
            return false;
        }
        self.land_wind(now, now.is_infinite());
        let step = [self.t, self.wind_t].map(|t| (share(t, now) * BLEND_STEPS).round() as u32);
        if self.shown == Some(step) {
            return false;
        }
        self.shown = Some(step);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &self.texels(now),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(m as u32 * 4), rows_per_image: Some(m as u32) },
            wgpu::Extent3d { width: m as u32, height: m as u32, depth_or_array_layers: 12 },
        );
        true
    }

    /// `Globals::cloud` at world time `now` for a planet whose sea lies `sea` metres from its centre.
    pub fn cloud(&self, now: f64, sea: f64) -> [f32; 4] {
        let m = self.m();
        if m == 0 || m > crate::gpu::SKY_TEX as usize {
            return [0.0; 4];
        }
        [(now / LIFE).rem_euclid(64.0) as f32, LIFE as f32, sea as f32, m as f32]
    }
}

/// The share of a grid step gone at world time `now` since `t`.
fn share(t: f64, now: f64) -> f64 {
    ((now - t) / DT as f64).clamp(0.0, 1.0)
}

/// The columns' winds, each averaged with its neighbours' `SMOOTH` times over, across the faces' edges.
fn smooth_wind(cur: &[Cell], g: &Grid) -> Vec<[f32; 2]> {
    // (averaged as arrows in space: east and north turn from place to place, at the poles all the way round)
    let axes = |c: usize| {
        let d = g.d(c as u32).as_vec3();
        let e = glam::Vec3::Z.cross(d).normalize_or(glam::Vec3::X);
        (e, d.cross(e))
    };
    let mut v: Vec<glam::Vec3> = cur.iter().enumerate().map(|(c, x)| {
        let (w, (e, n)) = (engine::weather::decode(*x).2, axes(c));
        e * w[0] + n * w[1]
    }).collect();
    for _ in 0..(g.m * g.m / 40).clamp(1, SMOOTH) {
        v = (0..v.len()).map(|c| {
            let (o, k) = g.neigh(c as u32);
            (v[c] + o[..k].iter().map(|&i| v[i as usize]).sum::<glam::Vec3>()) / (k + 1) as f32
        }).collect();
    }
    v.iter().enumerate().map(|(c, w)| {
        let (e, n) = axes(c);
        [w.dot(e), w.dot(n)]
    }).collect()
}

/// The clouds' slab over the sea, metres: its base and its thickness (clouds.wgsl `CL_BASE`, `CL_THICK`; a test
/// holds the two files to one number).
pub const CL_BASE: f64 = engine::lightning::CLOUD_BASE;
pub const CL_THICK: f64 = 390.0;

/// Texels a side of the clouds' noise (`cloud_noise`; the 64 of clouds.wgsl `cl_puff`).
pub const NOISE: usize = 64;

/// A byte's share of 255 as a half float's bits.
pub fn half_of(byte: u8) -> u16 {
    if byte == 0 {
        return 0;
    }
    // (every share is a normal half: the exponent moves from 127's middle to 15's, the rest is rounded)
    (((byte as f32 / 255.0).to_bits() - (112 << 23) + (1 << 12)) >> 13) as u16
}

/// The clouds' noise (clouds.wgsl `cl_puff`), two bytes a texel, `NOISE` + 1 a side with the first repeated last, so it
/// tiles: where heaps stand (smooth noise) and their billows (near the middle of a round cell high, between cells low).
/// Each is spread evenly over 0 to 255, so a cover of 0.4 fills 0.4 of the sky.
pub fn cloud_noise() -> Vec<u8> {
    use glam::{IVec3, Vec3};
    use rayon::prelude::*;
    const N: usize = NOISE;
    let hash = |p: IVec3, n: i32, k: u32| {
        let q = p.rem_euclid(IVec3::splat(n)).as_uvec3();
        let mut h = (q.x | q.y << 8 | q.z << 16 | k << 24).wrapping_mul(0x9E37_79B1) ^ n as u32;
        h = (h ^ h >> 15).wrapping_mul(0x85EB_CA77);
        h = (h ^ h >> 13).wrapping_mul(0xC2B2_AE3D);
        (h ^ h >> 16) as f32 / u32::MAX as f32
    };
    let smooth = |p: Vec3, n: i32| {
        let (i, f) = (p.floor().as_ivec3(), p - p.floor());
        let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
        (0..8).map(|c| {
            let o = IVec3::new(c & 1, c >> 1 & 1, c >> 2);
            let w = Vec3::select(o.cmpeq(IVec3::ONE), u, 1.0 - u);
            // (a slope a lattice point, not a height: heights line the heaps up with the lattice)
            let g = Vec3::new(hash(i + o, n, 4), hash(i + o, n, 5), hash(i + o, n, 6)) - 0.5;
            w.x * w.y * w.z * g.dot(f - o.as_vec3())
        }).sum::<f32>()
    };
    let round = |p: Vec3, n: i32| {
        let i = p.floor().as_ivec3();
        let mut d = 9.0f32;
        for c in 0..27 {
            let o = i + IVec3::new(c % 3 - 1, c / 3 % 3 - 1, c / 9 - 1);
            d = d.min((o.as_vec3() + Vec3::new(hash(o, n, 1), hash(o, n, 2), hash(o, n, 3))).distance_squared(p));
        }
        -d.sqrt()
    };
    let raw: Vec<[f32; 2]> = (0..N * N * N)
        .into_par_iter()
        .map(|k| {
            let p = Vec3::new((k % N) as f32, (k / N % N) as f32, (k / N / N) as f32) / N as f32;
            let sum = |f: &dyn Fn(Vec3, i32) -> f32| [(4, 0.62), (8, 0.26), (16, 0.12)].iter().map(|&(n, w)| w * f(p * n as f32, n)).sum::<f32>();
            [sum(&smooth), sum(&round)]
        })
        .collect();
    let even = |c: usize| {
        let mut order: Vec<u32> = (0..raw.len() as u32).collect();
        order.par_sort_unstable_by(|&a, &b| raw[a as usize][c].total_cmp(&raw[b as usize][c]).then(a.cmp(&b)));
        let mut out = vec![0u8; raw.len()];
        for (rank, k) in order.into_iter().enumerate() {
            out[k as usize] = (rank * 256 / raw.len()) as u8;
        }
        out
    };
    let (a, b) = (even(0), even(1));
    let side = N + 1;
    (0..side * side * side)
        .flat_map(|k| {
            let i = k % side % N + N * (k / side % side % N + N * (k / side / side % N));
            [a[i], b[i]]
        })
        .collect()
}

/// The share of `rain` (mm an hour) that falls at `over_sea` metres over the sea level (ADR 0108): all of it under the
/// clouds' base, thinning through the cloud, none over its top, since a drop comes out of a cloud. The top is the lowest
/// such a rain's cloud has (clouds.wgsl `cl_col`'s wet, `cl_field`'s height): a light rain's is a sheet.
pub fn from_cloud(over_sea: f64, rain: f32) -> f64 {
    let step = |a: f64, b: f64, x: f64| {
        let x = ((x - a) / (b - a)).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let wet = step(0.1, 0.5, (rain.max(0.0) / engine::weather::RAIN_TOP).sqrt() as f64);
    let thick = (40.0 * (1.0 - wet) + 60.0 + 330.0 * step(0.25, 0.95, wet)).min(CL_THICK);
    (1.0 - (over_sea - CL_BASE) / thick).clamp(0.0, 1.0)
}

/// How high over the camera rain drops start, metres: from `RAIN_UP` to 5 m over it (`Fall::drops`); the rain's
/// sound is weighed by `from_cloud` at their middle, so it is heard where drops are drawn.
pub const RAIN_UP: f64 = 11.0;

/// The cover the clouds fill to at the air grid's share `c` (clouds.wgsl `cl_cover`; a test holds the two to one
/// line): a fair sky's scattered heaps stay small, an overcast one closes (ADR 0108).
pub fn cl_cover(c: f32) -> f32 {
    c - 1.4 * (c - 0.3).max(0.0) * (1.0 - c)
}

/// The body-frame wind vector of an (east, north) wind at unit direction `up` (the planet spins about z, as
/// the air grid's `east_north`).
pub fn wind_at(up: DVec3, w: [f32; 2]) -> DVec3 {
    let east = DVec3::Z.cross(up).try_normalize().unwrap_or(DVec3::X);
    east * w[0] as f64 + up.cross(east) * w[1] as f64
}

/// A lightning bolt's channel from `top` (the clouds' base) down to `ground` ([draft] lightning), as segments: the main
/// channel zigzagging by midpoint displacement, and a few branches forking off its upper part that die out in the air.
/// From `seed` alone, so a strike looks the same every frame it is drawn.
pub fn bolt(seed: u64, top: DVec3, ground: DVec3) -> Vec<(DVec3, DVec3)> {
    let mut h = seed | 1;
    let mut rnd = move || {
        h ^= h << 13;
        h ^= h >> 7;
        h ^= h << 17;
        (h >> 11) as f64 / (1u64 << 53) as f64
    };
    let down = (ground - top).normalize_or_zero();
    let side = down.any_orthonormal_vector();
    let side2 = down.cross(side);
    // a path from a to b bent `depth` times, each midpoint pushed off the line by up to `jag` of its span
    let path = |a: DVec3, b: DVec3, depth: u32, jag: f64, rnd: &mut dyn FnMut() -> f64| {
        let mut pts = vec![a, b];
        for _ in 0..depth {
            let mut next = Vec::with_capacity(pts.len() * 2);
            for w in pts.windows(2) {
                let span = w[0].distance(w[1]);
                let off = (side * (rnd() - 0.5) + side2 * (rnd() - 0.5)) * 2.0 * jag * span;
                next.extend([w[0], (w[0] + w[1]) * 0.5 + off]);
            }
            next.push(*pts.last().unwrap());
            pts = next;
        }
        pts
    };
    let main = path(top, ground, 7, 0.22, &mut rnd);
    let mut out: Vec<(DVec3, DVec3)> = main.windows(2).map(|w| (w[0], w[1])).collect();
    let len = top.distance(ground);
    for _ in 0..3 + (rnd() * 4.0) as usize {
        let from = main[(rnd() * 0.7 * main.len() as f64) as usize];
        let dir = (down + (side * (rnd() - 0.5) + side2 * (rnd() - 0.5)) * 1.6).normalize_or_zero();
        let to = from + dir * len * (0.1 + 0.2 * rnd());
        let b = path(from, to, 4, 0.25, &mut rnd);
        out.extend(b.windows(2).map(|w| (w[0], w[1])));
    }
    out
}

/// Rain and snow round the camera, lightning and thunder (ADR 0076): drops from the effects pool (ADR 0031)
/// that land on the floor of the column they are over, so a roof or a cave's ceiling stops them; the share of
/// the sky over the camera that is open, which the rain's sound follows; the flash now.
#[derive(Default)]
pub struct Fall {
    acc: f32,
    seed: u32,
    /// the share of the drops near the camera that fall from the open sky to below the head
    pub open: f32,
    /// the share of the sky open over the head, whatever falls or not (`over_head`)
    over: f32,
    /// numbers that follow the air's slowly (`ease`): the morning fog, the rainbow, the whirlwinds' sound
    eased: [Option<f32>; 3],
    /// what the whirlwinds' dust still owes, particles
    owed: f32,
    /// thunder to play: (world time, metres away)
    thunder: Vec<(f64, f64)>,
    /// the last flash's world time and distance
    flash: (f64, f64),
    /// the fireballs that still shine: since when, where, and the scale they are played at
    blazes: Vec<(Instant, engine::world::Block, f64)>,
}

/// How long a fireball shines, s, and how long of that at its full.
const BLAZE_S: (f64, f64) = (5.0, 2.0);

/// How far round it a fireball played at scale `k` lights all as day does, m, `since` seconds after it burst (from there on by the
/// square of the way off): as wide and as long as `effects.toml`'s "impact fireball rise" is drawn, its billows by the root of `k`.
fn blaze(since: f64, k: f64) -> f64 {
    (80.0 * k + 50.0 * k.sqrt()) * (1.0 - (since - BLAZE_S.1) / (BLAZE_S.0 - BLAZE_S.1)).clamp(0.0, 1.0).sqrt()
}

impl Fall {
    /// The share of the sky open over `eye` as a dust storm reaches in: five columns, the eye's and four 3 m off, each open with nothing
    /// solid in its first 24 m; over about a second, so a doorway fades rather than flips. (No worldwide trace: 120 cells read a frame.)
    pub fn over_head(&mut self, world: &engine::world::World, eye: DVec3, dt: f32) -> f32 {
        let up = world.up_at(eye);
        let a = up.any_orthonormal_vector();
        let c = up.cross(a);
        let clear = |o: DVec3| (1..=24).all(|h| !engine::blocks::BLOCKS.solid(world.block(world.block_at(eye + o + up * h as f64))));
        let now = [DVec3::ZERO, a * 3.0, -a * 3.0, c * 3.0, -c * 3.0].iter().filter(|o| clear(**o)).count() as f32 / 5.0;
        self.over += (now - self.over) * (1.0 - (-3.0 * dt).exp());
        self.over
    }
    /// Number `k` of `eased` moved the share `by` of the way to `to`; the first one at once.
    pub fn ease(&mut self, k: usize, to: f32, by: f32) -> f32 {
        let was = self.eased[k].unwrap_or(to);
        let now = was + (to - was) * by;
        self.eased[k] = Some(now);
        now
    }

    /// How loud the whirlwinds near are, 0 to 1.
    pub fn whirling(&self) -> f32 {
        self.eased[2].unwrap_or(0.0)
    }

    /// This frame's dust of the whirlwinds `list` on body `body` (ADR 0633): billows and grains thrown out
    /// along each one's turn, from its foot up, wider higher. They blow on for a second or two and so draw the column.
    pub fn whirls(&mut self, fx: &mut crate::fx::Fx, world: &engine::world::World, body: usize, eye: DVec3, list: &[engine::whirl::Whirl], dt: f32) {
        let b = &world.bodies[body];
        let rel = eye - b.centre;
        let (cap, scale) = fx.cap();
        let red = engine::duststorm::row(world, body).is_some();
        let names = if red { ["whirl dust.red", "whirl grit"] } else { ["whirl dust", "whirl grit"] };
        let mut near = 0.0f32;
        for w in list {
            let foot = w.dir * b.height(w.dir);
            // the block it stands on, whose grains it lifts; none over water, a hole dug there or a building on it
            let ground = world.block(world.block_at(b.centre + foot - w.dir * 0.4));
            let above = world.block(world.block_at(b.centre + foot + w.dir * 0.6));
            let solid = |id| engine::blocks::BLOCKS.solid(id);
            if b.top(w.dir) > foot.length() + 0.1 || !solid(ground) || solid(above) {
                continue;
            }
            let far = foot.distance(rel) as f32;
            near = near.max(w.strength * (1.0 - far / 60.0).max(0.0));
            // billows a second: fewer far off, where each covers less of the screen
            let rate = 55.0 * scale * w.strength * (1.0 - (far - 60.0) / 500.0).clamp(0.25, 1.0);
            self.owed = (self.owed + rate * dt).min(40.0);
            let (s, t) = (w.dir.any_orthonormal_vector(), w.dir.cross(w.dir.any_orthonormal_vector()));
            while self.owed >= 1.0 {
                self.owed -= 1.0;
                if fx.live() * 3 >= cap * 2 {
                    self.owed = 0.0;
                    break;
                }
                // (most of it low down)
                let h = self.rnd().powf(1.6);
                let a = self.rnd() * std::f64::consts::TAU;
                let r = w.wide as f64 * (0.45 + 1.5 * h) * (0.7 + 0.5 * self.rnd());
                let (out, along) = (s * a.cos() + t * a.sin(), (t * a.cos() - s * a.sin()) * w.turn as f64);
                let grit = self.rnd() < 0.35;
                // (started a little back on the turn, as it flies straight on from there)
                let p = foot + out * r - along * r * 0.4 + w.dir * (0.3 + h * w.tall as f64 * if grit { 0.35 } else { 1.0 });
                let v = along * (2.5 + 1.2 * r) + w.dir * (1.5 + 3.0 * h) - out * 0.6;
                let at = crate::fx::At { block: ground, ..crate::fx::At::point(body as u16, p, v, foot.length() - 1.0) };
                fx.play(crate::fx::id(names[grit as usize]), &at);
            }
        }
        self.ease(2, near, 1.0 - (-dt * 2.0).exp());
    }

    fn rnd(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f64 / 16777216.0
    }

    /// This frame's drops or flakes round world point `eye` on the planet (body 0) under the air `here`, at
    /// `level` of the Rain setting (0: none).
    pub fn drops(&mut self, fx: &mut crate::fx::Fx, world: &engine::world::World, eye: DVec3, here: &engine::weather::Here, level: usize, dt: f32) {
        self.fall_on(0, fx, world, eye, here, level, dt);
    }

    /// This frame's drops of methane on the world of lakes the eye is on, `hard` of a shower's most (`engine::methane::rain`):
    /// few, great and slow.
    pub fn methane(&mut self, fx: &mut crate::fx::Fx, world: &engine::world::World, eye: DVec3, hard: f64, wind: DVec3, level: usize, dt: f32) {
        // (a hurricane's drops slant, not so far that they come from behind the next hill)
        let (up, wind) = ((eye - world.bodies[world.frame_at(eye)].centre).normalize(), wind.clamp_length_max(5.0));
        let east = DVec3::Z.cross(up).try_normalize().unwrap_or(DVec3::X);
        let here = engine::weather::Here { temp: 1.0, rain: 6.0 * hard as f32, cover: 1.0, wind: [wind.dot(east) as f32, wind.dot(up.cross(east)) as f32], fog: 0.0 };
        self.fall_on(world.frame_at(eye), fx, world, eye, &here, level, dt);
    }

    /// This frame's drops of acid on the world the eye is on, `hard` of its rain's most (`engine::acidrain::hard`).
    pub fn acid(&mut self, fx: &mut crate::fx::Fx, world: &engine::world::World, eye: DVec3, hard: f64, level: usize, dt: f32) {
        let here = engine::weather::Here { temp: 40.0, rain: 7.0 * hard as f32, cover: 1.0, wind: [0.0, 0.0], fog: 0.0 };
        self.fall_on(world.frame_at(eye), fx, world, eye, &here, level, dt);
    }

    fn fall_on(&mut self, bi: usize, fx: &mut crate::fx::Fx, world: &engine::world::World, eye: DVec3, here: &engine::weather::Here, level: usize, dt: f32) {
        let b = &world.bodies[bi];
        let lake = b.lakes.map(|l| b.layer_r(l.0));
        let rel = eye - b.centre;
        let up = rel.normalize();
        let snow = here.temp < 0.0;
        // (a drizzle under 0.3 mm an hour falls unseen: the grid rains a little over half the planet)
        let (cap, scale) = fx.cap();
        let rate = if here.rain < 0.3 { 0.0 } else { [0.0, 350.0, 1100.0][level.min(2)] * scale * (here.rain / 4.0).sqrt().min(1.6) * if snow { 0.6 } else { 1.0 } };
        if rate <= 0.0 || b.over_top(eye) > 60.0 {
            return;
        }
        self.acc = (self.acc + rate * dt).min(200.0);
        let (speed, height, radius) = if snow { (1.6, 6.0, 14.0) } else { (9.0, RAIN_UP, 20.0) };
        let (speed, height) = if lake.is_some() { (engine::methane::FALLS, 6.0) } else { (speed, height) };
        let wind = wind_at(up, here.wind);
        let s = up.any_orthonormal_vector();
        let t = up.cross(s);
        let sea = b.sea_level().map(|s| b.layer_r(s));
        let hail = engine::weather::hail(here.rain, here.temp, world.time) as f64;
        while self.acc >= 1.0 {
            self.acc -= 1.0;
            // the weather leaves a third of the pool to what the game does (a break's debris, a fire)
            if fx.live() * 3 >= cap * 2 {
                self.acc = 0.0;
                break;
            }
            let a = self.rnd() * std::f64::consts::TAU;
            // (none lands within 1.5 m: a drop passing the lens is a blot)
            let r = 1.5 + self.rnd().sqrt() * (radius - 1.5);
            let h = height + self.rnd() * 5.0;
            // a hailstone in place of a drop here and there, falling faster
            let stone = hail > 0.0 && self.rnd() < 0.3 * hail;
            let speed = if stone { 14.0 } else { speed };
            let (row, sea_row) = if snow { ("snow", "snow.sea") } else if lake.is_some() { ("methane.rain", "methane.rain.sea") } else if bi != 0 { ("acid.rain", "acid.rain") } else if stone { ("hail", "hail.sea") } else { ("rain", "rain.sea") };
            // started upwind of where it lands by as far as the wind carries it in its fall
            let land = rel + (s * a.cos() + t * a.sin()) * r;
            // none starts over the clouds, fewer inside them (ADR 0108)
            // (under the base no number is drawn: the drops there fall as before)
            let k = sea.map_or(1.0, |sea| from_cloud((land + up * h).length() - sea, here.rain));
            if k < 1.0 && self.rnd() >= k {
                continue;
            }
            let Some(mut at) = crate::fx::At::falling(world, bi as u16, land + up * h - wind * (h / speed), wind - up * speed) else {
                self.open -= self.open * 0.01;
                continue;
            };
            // none over lava (bug 2026-11-24_18-46-31, rain in the volcano): it boils off in the hot air over it
            if world.boils_rain(b.centre + land.normalize() * (at.floor as f64 + 0.1)) {
                continue;
            }
            if r < 8.0 {
                // (a deep column: nothing within 8 blocks under the drop's start, so open over the head)
                let open = at.col.deep || at.floor as f64 <= rel.length() + 2.0;
                self.open += (open as u8 as f32 - self.open) * 0.02;
            }
            // over water it lands on the surface, not the bed
            let top = lake.or_else(|| world.water_surface(b.centre + land.normalize() * (at.floor as f64 + 0.1)));
            let name = match top {
                Some(w) if w > at.floor as f64 => {
                    (at.floor, at.col) = (w as f32, crate::fx::Column::NONE);
                    sea_row
                }
                _ => row,
            };
            fx.play(crate::fx::id(name), &at);
        }
    }

    /// A strike `far` metres off seen at world time `now` (the server's `Event::Strike`, [draft] lightning): its flash, if
    /// near enough to light the land (2.5 km), and its thunder, heard `far` / `lightning::SOUND` seconds later.
    pub fn strike(&mut self, now: f64, far: f64) {
        if far < 2500.0 && (now >= self.flash.0 || now + 5.0 < self.flash.0) {
            self.flash = (now, far);
        }
        if far < engine::events::ERUPT_SEEN {
            self.thunder.push((now + far / engine::lightning::SOUND, far));
        }
    }

    /// The distances of the thunder due by world time `now`, taken (a clock set back hears what was owed).
    pub fn heard(&mut self, now: f64) -> Vec<f64> {
        let mut due = Vec::new();
        self.thunder.retain(|&(t, far)| {
            if t > now && t - now < 60.0 {
                return true;
            }
            due.push(far);
            false
        });
        due
    }

    /// A strike's fireball, played at scale `k`, bursts at `at`.
    pub fn burst(&mut self, at: engine::world::Block, k: f32) {
        self.blazes.push((Instant::now(), at, k as f64));
    }

    /// The fireball brightest at the camera, whose place in body i's frame is `cams[i].0`: its body, its middle there and its `blaze`
    /// (post.wgsl `blaze`: what was flung before the white of it stood black). shortcut: one of them lights at a time.
    pub fn blazing(&mut self, world: &engine::world::World, cams: &[(DVec3, glam::DMat3)]) -> Option<(usize, DVec3, f64)> {
        self.blazes.retain(|b| b.0.elapsed().as_secs_f64() < BLAZE_S.0);
        let all = self.blazes.iter().map(|b| (b.1.body as usize, world.block_centre(b.1), blaze(b.0.elapsed().as_secs_f64(), b.2)));
        all.max_by(|a, b| (a.2 / a.1.distance(cams[a.0].0)).total_cmp(&(b.2 / b.1.distance(cams[b.0].0))))
    }

    /// Lightning at world time `now`: the thunder due played, and the flash's strength now, 0 to 1.
    pub fn storm(&mut self, now: f64, audio: &mut crate::audio::Audio) -> f32 {
        for far in self.heard(now) {
            // shortcut: heard in the head (a row reaches 200 m at most), louder near; from the strike's way when
            // a row can reach kilometres
            audio.play("thunder", None, (1.6 - far / 1500.0).clamp(0.4, 1.5) as f32 * crate::audio::far_roll(far), 1.0, false);
            // (close by it cracks before it rolls, as under a gas giant's clouds)
            if far < 500.0 {
                audio.play("thunder.near", None, crate::audio::close_strike(far), 1.0, false);
            }
        }
        let since = now - self.flash.0;
        if !(0.0..0.7).contains(&since) {
            return 0.0;
        }
        // a flicker: two bright moments, then a fade; weaker far away
        let k = if since < 0.08 || (0.18..0.26).contains(&since) { 1.0 } else { (-(since - 0.26).max(0.0) * 8.0).exp() * 0.5 };
        // under a roof or in a cave the flash is seen only as far as the sky is open over the head
        (k * (1.0 - self.flash.1 / 2500.0).clamp(0.2, 1.0)) as f32 * (0.15 + 0.85 * self.open)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The clouds' winds once they are smoothed.
    fn smoothed(s: &mut Sky) -> Vec<[f32; 2]> {
        s.land_wind(s.t, true);
        s.wind[1].clone()
    }

    /// The top cell of the ground dug out and filled with lava in every column within `reach` columns of the
    /// spawn's on the home of `w`: a point in the lava of the spawn's column, and up there.
    pub(crate) fn lava_at_spawn(w: &mut engine::world::World, reach: i32) -> (DVec3, DVec3) {
        use engine::world::{Block, Solid, World};
        let b = w.bodies[0].clone();
        let (f, i, j) = b.locate(b.spawn);
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
        let cell = |di: i32, dj: i32| Block { body: 0, face: f, pos: glam::IVec3::new(i + di, j + dj, b.first_air(b.col_height(f, i + di, j + dj)) - 1) };
        for (di, dj) in (-reach..=reach).flat_map(|di| (-reach..=reach).map(move |dj| (di, dj))) {
            let c = cell(di, dj);
            w.set_block(c, engine::blocks::AIR);
            w.regap(c);
            let World { bodies, edits, water, time, .. } = w;
            let g = Solid::at(bodies, edits, *time);
            assert!(water.pour_kind(&g, World::col(c), c.pos.z, engine::liquid::U, lava));
        }
        let mid = w.block_centre(cell(0, 0));
        let up = (mid - b.centre).normalize();
        assert!(w.lava_at(mid - up * 0.3), "lava in the spawn's column");
        (mid - up * 0.3, up)
    }

    /// Bug 2026-11-24_18-46-31 and its review: `Fall::drops` itself makes no drop that would land on lava. In heavy
    /// rain over a field of lava none is alive after a second of frames; over the same ground without lava many are.
    #[test]
    fn no_drop_is_made_over_lava() {
        let rain = engine::weather::Here { temp: 10.0, rain: 8.0, cover: 1.0, wind: [0.0, 0.0], fog: 0.0 };
        let made = |lava: bool| {
            let mut w = engine::world::World::new(256, 32, 1);
            let b = w.bodies[0].clone();
            let eye = if lava {
                let (at, up) = lava_at_spawn(&mut w, 24);
                at + up * 2.0
            } else {
                b.centre + b.spawn * (b.height(b.spawn) + 2.0)
            };
            let mut fx = crate::fx::Fx::new(true, 4096, 1.0, 5);
            let mut fall = Fall::default();
            for _ in 0..10 {
                fall.drops(&mut fx, &w, eye, &rain, 2, 0.1);
            }
            fx.live()
        };
        let (dry, over_lava) = (made(false), made(true));
        assert!(dry > 100, "rain on the plain ground: {dry} drops");
        assert_eq!(over_lava, 0, "drops made over lava");
    }

    /// A step's columns are blended in from the last over the grid's step, the winds through their sign, and a
    /// delta changes only the columns it names.
    #[test]
    fn the_map_blends_from_the_last_step_to_this_one() {
        let mut s = Sky::default();
        let n = 6 * 4 * 4;
        s.take(0.0, vec![[0, 0, (-4i8) as u8, 4, 9, 128, 0]; n], Vec::new());
        assert_eq!(s.m(), 4);
        s.take(100.0, Vec::new(), vec![(5, [200, 100, 4, (-4i8) as u8, 9, 128, 0])]);
        let half = s.texels(100.0 + DT as f64 / 2.0);
        assert_eq!(&half[5 * 4..5 * 4 + 2], &[100, 50]);
        assert_eq!(&half[0..2], &[0, 0]);
        let done = s.texels(100.0 + DT as f64 * 2.0);
        assert_eq!(&done[5 * 4..5 * 4 + 2], &[200, 100]);
        assert_eq!(&done[n * 4..n * 4 + 2], &[9, 0], "the snow layers follow the faces'");
        // a step landing halfway goes on from what showed then, not from the last step's end
        s.take(100.0 + DT as f64 / 2.0, Vec::new(), vec![(5, [0, 0, 4, (-4i8) as u8, 9, 128, 0])]);
        assert_eq!(&s.texels(100.0 + DT as f64 / 2.0)[5 * 4..5 * 4 + 2], &[100, 50]);
        // the wind is smoothed over its neighbours, its high byte by the cover and its low byte by the snow: a wind
        // turned about everywhere is its opposite, through calm
        let mut s = Sky::default();
        let map = |w: i8| vec![[0, 0, w as u8, (-w) as u8, 9, 128, 0]; n];
        let wind = |t: &[u8]| [2, 3].map(|a| t[5 * 4 + a] as i32 * 256 + t[(n + 5) * 4 + a] as i32 - 128 * 256);
        s.take(0.0, map(-4), Vec::new());
        smoothed(&mut s);
        s.take(100.0, Vec::new(), map(4).into_iter().enumerate().map(|(k, c)| (k as u32, c)).collect());
        smoothed(&mut s);
        let at = |s: &Sky, steps: f64| wind(&s.texels(100.0 + DT as f64 * steps));
        let (before, half, after) = (at(&s, 0.0), at(&s, 0.5), at(&s, 2.0));
        assert!(before[1].abs() > 256, "a wind blows: {before:?}");
        for a in 0..2 {
            assert!((before[a] + after[a]).abs() <= 2 && half[a].abs() <= 1, "turned about: {before:?} {half:?} {after:?}");
        }
        assert_eq!(s.cloud(0.0, 1000.0)[3], 4.0);
        assert_eq!(Sky::default().cloud(0.0, 1000.0), [0.0; 4]);
    }

    /// Smog is drawn from a message on and only near where it hangs, blends in over the grid's step, and dims the day over the eye
    /// little by little.
    #[test]
    fn smog_shows_near_its_columns_and_blends_in() {
        let (m, clear) = (8, [0u8, 0, 0, 0, 0, 128, 0]);
        let n = 6 * m * m;
        let mut s = Sky::default();
        s.take(0.0, vec![clear; n], Vec::new());
        let at = Grid::bare(m, 1.0).dir_at(0, 3.5, 4.5);
        assert!(!s.smog_near(at, 3000.0, 4000.0) && s.over(at, Some(1.0)) == 0.0);
        let k = 4 * m + 3;
        s.take(100.0, Vec::new(), vec![(k as u32, [0, 0, 0, 0, 0, 128, 40])]);
        assert!(s.smog_near(at, 3000.0, 4000.0) && !s.smog_near(-at, 3000.0, 4000.0), "seen near it alone");
        let byte = |s: &Sky, share: f64| s.texels(100.0 + DT as f64 * share)[(n + k) * 4 + 1];
        assert_eq!([byte(&s, 0.0), byte(&s, 0.5), byte(&s, 1.0)], [0, 20, 40]);
        let want = engine::weather::dust_tau(40);
        let first = s.over(at, Some(0.016));
        assert!(first > 0.0 && first < 0.02 * want, "{first} of {want} in one frame");
        assert!((0..2000).map(|_| s.over(at, Some(0.016))).last().unwrap() > 0.99 * want);
        assert_eq!(s.over(at, None), want);
        assert_eq!([smog_word(83.7, 0.0), smog_word(-5.0, 1.0)], [0.0, 1.95]);
        assert!((smog_word(83.7, 0.5) - 83.475).abs() < 1e-4 && smog_word(2000.0, 1.0).floor() == 2000.0);
    }

    /// The smoothing spans a few columns, not a small planet's whole face: winds that turn about from one side of a
    /// face to the other still blow both ways.
    #[test]
    fn a_small_planets_winds_do_not_smooth_away() {
        let mut s = Sky::default();
        let m = 8;
        s.take(0.0, (0..6 * m * m).map(|k| [0, 0, 0, if k % m < m / 2 { 40i8 } else { -40 } as u8, 0, 128, 0]).collect(), Vec::new());
        let w = smoothed(&mut s);
        // (face 0's middle row, two columns in from each side)
        let (a, b) = (w[4 * m + 1][1], w[4 * m + 6][1]);
        assert!(a * b < 0.0 && a.abs().min(b.abs()) > 4.0, "{a} and {b} m/s of 10");
    }

    /// Rain and snow come out of the clouds (bug 2026-11-14_01-55-53, snow over the clouds at 327 m): none over
    /// the slab's top, thinning inside it, all of today's under its base; and the slab is the shader's.
    #[test]
    fn precipitation_falls_only_from_the_cloud_layer_down() {
        // (a storm's clouds fill the deck, a light rain's are a sheet: ADR 0392's review)
        for rain in [1.0, 4.0, 20.0] {
            assert_eq!(from_cloud(CL_BASE + CL_THICK, rain), 0.0, "over the top");
            assert_eq!(from_cloud(CL_BASE, rain), 1.0);
            assert_eq!(from_cloud(3.0, rain), 1.0, "under the clouds as before");
            assert_eq!(from_cloud(-40.0, rain), 1.0, "under the sea level");
        }
        assert_eq!(from_cloud(450.0, 1.0), 0.0, "over a light rain's sheet");
        assert_eq!(from_cloud(CL_BASE + CL_THICK * 0.5, 20.0), 0.5, "half way up a storm");
        let wgsl = include_str!("clouds.wgsl");
        for (name, v) in [("CL_BASE", CL_BASE), ("CL_THICK", CL_THICK)] {
            let line = wgsl.lines().find(|l| l.starts_with(&format!("const {name}: f32 = "))).unwrap();
            assert_eq!(line.trim_end_matches(';').rsplit(' ').next().unwrap().parse::<f64>().unwrap(), v, "{name}");
        }
    }

    #[test]
    fn a_byte_is_the_same_share_as_a_half() {
        assert_eq!((half_of(0), half_of(255)), (0, 0x3C00));
        for b in 1..=255u8 {
            let h = half_of(b);
            let back = (1.0 + (h & 1023) as f32 / 1024.0) * 2f32.powi((h >> 10) as i32 - 15);
            assert!((back - b as f32 / 255.0).abs() <= back / 2048.0 + 1e-6, "{b}: {back}");
        }
    }

    /// Clouds' noise is spread evenly, so a cover fills its share of the sky, and tiles with no step at its edge.
    #[test]
    fn the_clouds_noise_is_even_and_tiles() {
        let (v, s) = (cloud_noise(), NOISE + 1);
        assert_eq!(v.len(), 2 * s * s * s);
        let at = |c: usize, x: usize, y: usize, z: usize| v[2 * (x + s * (y + s * z)) + c] as f64;
        for c in 0..2 {
            let mut under = [0usize; 3];
            let mut step = [0.0f64; 2];
            for k in 0..NOISE * NOISE * NOISE {
                let (x, y, z) = (k % NOISE, k / NOISE % NOISE, k / NOISE / NOISE);
                for (n, share) in under.iter_mut().zip([0.2, 0.5, 0.8]) {
                    *n += (at(c, x, y, z) < share * 256.0) as usize;
                }
                let d = (at(c, x + 1, y, z) - at(c, x, y, z)).abs();
                step[0] = step[0].max(d);
                if x == NOISE - 1 {
                    step[1] = step[1].max(d);
                }
            }
            for (n, share) in under.iter().zip([0.2, 0.5, 0.8]) {
                let got = *n as f64 / (NOISE * NOISE * NOISE) as f64;
                assert!((got - share).abs() < 0.01, "channel {c}: {got} of it under {share}");
            }
            assert!(step[1] <= step[0] && step[0] < 128.0, "channel {c}: the largest step at the tile's edge {} against {} anywhere", step[1], step[0]);
        }
        for k in 0..s * s {
            assert_eq!((at(0, 0, k % s, k / s), at(1, k % s, k / s, 0)), (at(0, NOISE, k % s, k / s), at(1, k % s, k / s, NOISE)), "the first texels again after the last");
        }
    }

    /// The sky's grey (frame.rs) and the clouds (clouds.wgsl) take one cover: `cl_cover` is the shader's line.
    #[test]
    fn the_sky_greys_by_the_clouds_own_cover() {
        let wgsl = include_str!("clouds.wgsl");
        let body = &wgsl[wgsl.find("fn cl_cover(c: f32) -> f32 {").unwrap()..];
        assert_eq!(body.lines().nth(1).unwrap().trim(), "return c - 1.4 * max(c - 0.3, 0.0) * (1.0 - c);", "clouds.wgsl's cl_cover changed: change weather::cl_cover with it");
        for (c, want) in [(0.0, 0.0), (0.3, 0.3), (0.6, 0.432), (0.95, 0.9045), (1.0, 1.0)] {
            assert!((cl_cover(c) - want).abs() < 1e-5, "cl_cover({c}) = {}", cl_cover(c));
        }
    }

    /// [draft] lightning: a bolt runs from the clouds to the struck point unbroken, and forks.
    #[test]
    fn a_bolt_runs_from_the_cloud_to_the_ground() {
        let (top, ground) = (DVec3::new(0.0, 0.0, 250.0), DVec3::ZERO);
        let segs = bolt(7, top, ground);
        let main = 1 << 7;
        assert_eq!(segs[0].0, top);
        assert_eq!(segs[main - 1].1, ground);
        assert!(segs[..main].windows(2).all(|w| w[0].1 == w[1].0), "the channel is unbroken");
        assert!(segs.len() > main, "it forks");
        assert_eq!(segs, bolt(7, top, ground));
        assert!(segs.iter().all(|s| s.0.z > -150.0 && s.0.z < 400.0 && s.0.truncate().length() < 300.0), "it stays near its line");
    }

    /// A fireball lights as far as it is drawn while it is white, half as strongly half way out, and is out as its smoke darkens.
    #[test]
    fn a_fireball_shines_while_it_is_white() {
        assert_eq!((blaze(0.0, 1.0), blaze(2.0, 1.0), blaze(5.0, 1.0), blaze(9.0, 1.0)), (130.0, 130.0, 0.0, 0.0));
        assert!((blaze(3.5, 1.0).powi(2) / 130.0f64.powi(2) - 0.5).abs() < 1e-9);
        assert!((25.0..32.0).contains(&blaze(0.0, 0.13)), "a small one's billows are wide for it: {}", blaze(0.0, 0.13));
    }

    /// [draft] lightning: a strike's thunder comes a second later for every 343 m it is off; its flash at once, near enough.
    #[test]
    fn thunder_comes_later_the_further_off_the_strike() {
        let mut f = Fall::default();
        f.strike(100.0, 686.0);
        f.strike(100.0, 3430.0);
        assert!(f.heard(101.9).is_empty(), "nothing before the sound has come 686 m");
        assert_eq!(f.heard(102.1), vec![686.0], "the near one after 2 s");
        assert!(f.heard(109.9).is_empty());
        assert_eq!(f.heard(110.1), vec![3430.0], "the far one after 10 s");
        assert_eq!(f.flash, (100.0, 686.0), "the near one's flash (the far one's is past 2.5 km)");
    }
}
