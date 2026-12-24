//! The rocks between the worlds as they are drawn (engine `belts` says where they are): a few shapes made of cubes, each in three
//! finenesses, one instance a rock. Scenery: nothing meets them, and one that the eye comes right up to is not drawn.
use crate::app::App;
use engine::belts::{self, Going, Seen, SHAPES};
use engine::world::World;
use glam::{DVec3, IVec3, Mat4, Vec3, Vec4};

/// The cells a side of a shape, by fineness, and how many pixels wide it is seen at from which on each is used.
const FINE: [i32; 3] = [44, 20, 9];
const FROM_PX: [f64; 3] = [110.0, 40.0, 0.0];
/// Under this many pixels a rock is not drawn.
const LEAST_PX: f64 = 0.7;
/// The most drawn at once: the largest in view.
const MOST: usize = 3072;
/// One nearer than so many of its radii shrinks away, gone at the second number: a ship goes through it.
const NEAR: (f64, f64) = (3.0, 1.5);
/// A frame's speed so far off the last ones' (m/s, over four times theirs) is no flight but the eye put elsewhere (`/goto`, the drone's
/// camera), unless it goes on for so many frames.
const LEAP: f64 = 3000.0;
const LEAPS: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct RockGpu {
    at: [f32; 4],
    turn: [f32; 4],
    col: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    vp: [[f32; 4]; 4],
    sun: [f32; 4],
    light: [f32; 4],
}

/// How fast the eye goes beside the rocks, eased, and what is drawn this frame.
#[derive(Default)]
pub(crate) struct Rocks {
    /// The eye against the stars and the world's time then, and how many frames on end it leapt.
    was: Option<(DVec3, f64)>,
    leapt: u32,
    /// How it goes, m/s against the stars.
    vel: DVec3,
    seen: Vec<Seen>,
    /// Draws: the shape's faces (first, count) and the instances (first, count).
    draws: Vec<[u32; 4]>,
}

impl Rocks {
    /// How the eye goes now, m/s, `x` it against the stars at world time `t`.
    fn went(&mut self, x: DVec3, t: f64) -> DVec3 {
        let Some((y, s)) = self.was.replace((x, t)).filter(|w| (0.0..5.0).contains(&(t - w.1))) else {
            // (the first frame, or the clock was set: at the next one as it goes then)
            (self.vel, self.leapt) = (DVec3::ZERO, LEAPS);
            return self.vel;
        };
        if t == s {
            return self.vel;
        }
        let v = (x - y) / (t - s);
        if self.leapt >= LEAPS {
            (self.vel, self.leapt) = (v, 0);
        } else if v.distance(self.vel) > LEAP + 4.0 * self.vel.length() {
            self.leapt += 1;
        } else {
            self.leapt = 0;
            self.vel += (v - self.vel) * (1.0 - (-(t - s) / 0.7).exp());
        }
        self.vel
    }

    /// Draws them into the G-buffer, over the sky and behind what is nearer; leaves its own bind group set.
    pub(crate) fn draw(&self, rp: &mut wgpu::RenderPass, gpu: &RocksGpu) {
        if self.draws.is_empty() {
            return;
        }
        rp.set_pipeline(&gpu.pipeline);
        rp.set_bind_group(0, &gpu.bind, &[]);
        for [face, faces, first, count] in &self.draws {
            rp.draw(*face..face + faces, *first..first + count);
        }
    }
}

pub(crate) struct RocksGpu {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    rocks: wgpu::Buffer,
    /// Each shape's faces in the buffer, first and count, by fineness.
    shapes: Vec<[(u32, u32); 3]>,
}

fn hash(p: IVec3, seed: u32) -> f32 {
    let mut h = (p.x as u32).wrapping_mul(0x8da6_b343) ^ (p.y as u32).wrapping_mul(0xd816_3841) ^ (p.z as u32).wrapping_mul(0xcb1a_b31f) ^ seed.wrapping_mul(0x9e37_79b9);
    h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
    (h ^ h >> 15) as f32 / u32::MAX as f32
}
/// Smooth noise, -1 to 1.
fn noise(p: Vec3, seed: u32) -> f32 {
    let (c, f) = (p.floor().as_ivec3(), p - p.floor());
    let f = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let at = |x, y, z| hash(c + IVec3::new(x, y, z), seed);
    let row = |y, z| at(0, y, z) + (at(1, y, z) - at(0, y, z)) * f.x;
    let sheet = |z| row(0, z) + (row(1, z) - row(0, z)) * f.y;
    (sheet(0) + (sheet(1) - sheet(0)) * f.z) * 2.0 - 1.0
}

/// Shape `k`: whether point `p` (-1 to 1 an axis) lies in it. A long lump with bays and craters; the last two are two lumps that came to rest on each other.
struct Shape {
    lumps: Vec<(Vec3, Vec3)>,
    pits: Vec<(Vec3, f32)>,
    seed: u32,
}
impl Shape {
    fn new(k: u32) -> Shape {
        let d = |n: u32| hash(IVec3::new(n as i32, 7, 3), k + 100);
        let lumps = if k + 2 >= SHAPES as u32 {
            // (the second begins well inside the first, so a neck holds them together)
            let r = 0.36 + 0.08 * d(0);
            let (from, to) = (2.0 * r - 1.10, 0.88);
            let far = (to - from) / 2.0;
            vec![(Vec3::new(r - 0.88, 0.0, 0.0), Vec3::new(r, r * 0.9, r * (0.7 + 0.25 * d(1)))), (Vec3::new(from + far, 0.05, 0.04), Vec3::new(far, far * 0.8, far * 0.75))]
        } else {
            vec![(Vec3::ZERO, Vec3::new(0.82, 0.52 + 0.24 * d(0), 0.44 + 0.26 * d(1)))]
        };
        let mut s = Shape { lumps, pits: Vec::new(), seed: k };
        for n in 0..9 {
            // a crater: a ball taken out of its side, many small and a few wide
            let way = Vec3::new(d(10 + n * 4) - 0.5, d(11 + n * 4) - 0.5, d(12 + n * 4) - 0.5).normalize_or(Vec3::X);
            let wide = 0.13 + 0.30 * d(13 + n * 4).powi(3);
            // (out along that way to where the rock ends)
            let edge = (0..60).rev().map(|i| way * (i as f32 / 60.0)).find(|p| s.deep(*p) > 0.0).unwrap_or(Vec3::ZERO);
            s.pits.push((edge + way * wide * 0.45, wide));
        }
        s
    }
    /// How deep under its uneven skin `p` lies, over 0 inside, the craters left out.
    fn deep(&self, p: Vec3) -> f32 {
        let bumps = noise(p * 2.3 + 9.0, self.seed) * 0.17 + noise(p * 5.1 + 5.0, self.seed + 31) * 0.07 + noise(p * 11.0, self.seed + 62) * 0.03;
        self.lumps.iter().map(|(c, r)| 1.0 - ((p - *c) / *r).length()).fold(f32::MIN, f32::max) + bumps
    }
    fn solid(&self, p: Vec3) -> bool {
        p.abs().max_element() < 1.0 && self.deep(p) > 0.0 && self.pits.iter().all(|(c, r)| p.distance(*c) > *r)
    }
}

/// A shape's outer faces at `n` cells a side, as rocks.wgsl reads them.
fn faces(shape: &Shape, n: i32) -> Vec<[u32; 2]> {
    let mut full = vec![false; (n * n * n) as usize];
    let at = |c: IVec3| (c.x + n * (c.y + n * c.z)) as usize;
    let inside = |c: IVec3| c.min_element() >= 0 && c.max_element() < n;
    let each = || (0..n).flat_map(move |z| (0..n).flat_map(move |y| (0..n).map(move |x| IVec3::new(x, y, z))));
    for c in each() {
        full[at(c)] = shape.solid((c.as_vec3() + 0.5) / n as f32 * 2.0 - 1.0);
    }
    let solid = |c: IVec3| inside(c) && full[at(c)];
    // (which way its skin faces about each cell, from how the cells round it are filled, craters too)
    let reach = (n / 14).max(1);
    let skin = |c: IVec3| {
        let r = -reach..=reach;
        let near = r.clone().flat_map(|z| r.clone().flat_map(move |y| (-reach..=reach).map(move |x| IVec3::new(x, y, z))));
        near.filter(|d| !solid(c + *d)).map(|d| d.as_vec3().normalize_or_zero()).sum::<Vec3>().normalize_or(Vec3::Z)
    };
    let mut out = Vec::new();
    for c in each().filter(|c| solid(*c)) {
        let mut round = None;
        for dir in 0..6u32 {
            let a = (dir / 2) as usize;
            let way = IVec3::AXES[a] * if dir & 1 == 0 { 1 } else { -1 };
            if solid(c + way) {
                continue;
            }
            // how open each corner stands: the three cells round it over the face
            let (u, v) = (IVec3::AXES[(a + 1) % 3], IVec3::AXES[(a + 2) % 3]);
            let mut open = 0;
            for k in 0..4 {
                let (u, v) = (u * ((k & 1) * 2 - 1), v * ((k >> 1) * 2 - 1));
                let (s, t, d) = (solid(c + way + u), solid(c + way + v), solid(c + way + u + v));
                let free = if s && t { 0 } else { 3 - (s as u32 + t as u32 + d as u32) };
                open |= free << (2 * k);
            }
            let shade = (noise((c.as_vec3() + 0.5) / n as f32 * 9.0, shape.seed + 90) * 70.0 + hash(c, shape.seed) * 90.0 + 82.0).clamp(0.0, 255.0) as u32;
            // (folded onto an octahedron, 8 bits an axis)
            let m: Vec3 = *round.get_or_insert_with(|| skin(c));
            let m = m / m.abs().element_sum();
            let e = if m.z < 0.0 { [(1.0 - m.y.abs()) * m.x.signum(), (1.0 - m.x.abs()) * m.y.signum()] } else { [m.x, m.y] };
            let e = e.map(|v| ((v * 0.5 + 0.5) * 255.0).round() as u32);
            out.push([c.x as u32 | (c.y as u32) << 6 | (c.z as u32) << 12 | dir << 18 | (n as u32) << 21, open | shade << 8 | e[0] << 16 | e[1] << 24]);
        }
    }
    out
}

impl RocksGpu {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue, cache: Option<&wgpu::PipelineCache>) -> RocksGpu {
        use wgpu::BufferUsages as U;
        let mut all: Vec<[u32; 2]> = Vec::new();
        let shapes = (0..SHAPES as u32)
            .map(|k| {
                let s = Shape::new(k);
                FINE.map(|n| {
                    let f = faces(&s, n);
                    all.extend_from_slice(&f);
                    ((all.len() - f.len()) as u32, f.len() as u32)
                })
            })
            .collect();
        let buf = |label, size: usize, usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size as u64, usage: usage | U::COPY_DST, mapped_at_creation: false });
        let uniform = buf("rocks' view", std::mem::size_of::<Uniform>(), U::UNIFORM);
        let rocks = buf("rocks", MOST * std::mem::size_of::<RockGpu>(), U::STORAGE);
        let skin = buf("rocks' faces", std::mem::size_of_val(&all[..]), U::STORAGE);
        queue.write_buffer(&skin, 0, bytemuck::cast_slice(&all));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("rocks"), entries: &[entry(0, wgpu::BufferBindingType::Uniform), entry(1, read), entry(2, read)] });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rocks"),
            layout: &bgl,
            entries: &[&uniform, &rocks, &skin].into_iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() }).collect::<Vec<_>>(),
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("rocks"), source: wgpu::ShaderSource::Wgsl(include_str!("rocks.wgsl").into()) });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("rocks"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rocks"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_rock"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_rock"), targets: &crate::gi::TARGETS.map(|f| Some(f.into())), compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Greater), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
        RocksGpu { pipeline, bind, uniform, rocks, shapes }
    }
}

/// What hides rocks: a gas planet, which the sky's shader draws as a picture behind everything (from the eye to its middle, its radius, its pole,
/// and the edges of each ring one hardly sees through, m), and the ship the eye is aboard (its middle, how far it reaches).
struct Before {
    giants: Vec<(DVec3, f64, DVec3, Vec<(f64, f64)>)>,
    ship: Option<(DVec3, f64)>,
}
impl Before {
    fn hides(&self, at: DVec3, in_ring: bool) -> bool {
        // (a ring's own rocks are what one sees of it there)
        !in_ring && self.giants.iter().any(|(c, r, pole, rings)| {
            let k = c.dot(*pole) / at.dot(*pole);
            let ring = (at * k).distance(*c);
            engine::sky::hidden(DVec3::ZERO, at, &[(*c, *r)]) || ((0.0..1.0).contains(&k) && rings.iter().any(|(inner, outer)| ring > *inner && ring < *outer))
        })
    }
    /// How much of a rock of radius `r` at `at` shows for the ship: none that would stand in it.
    fn clear(&self, at: DVec3, r: f64) -> f64 {
        self.ship.map_or(1.0, |(c, reach)| ((at.distance(c) - reach - r) / r).clamp(0.0, 1.0))
    }
}

/// Those of `seen` that `planes` show and nothing in `before` hides, the largest first and no more than `MOST`, each with its radius as drawn, where it is in the
/// camera's frame (`turn` from the stars') and how many pixels wide, `px` a pixel's angle.
fn chosen<'a>(seen: &'a [Seen], turn: glam::DQuat, before: &Before, planes: &[Vec4; 6], px: f64) -> Vec<(&'a Seen, Vec3, f64, f64)> {
    let mut l: Vec<_> = seen
        .iter()
        .filter_map(|s| {
            let far = s.from_eye.length();
            let near = ((far / s.rock.radius - NEAR.1) / (NEAR.0 - NEAR.1)).clamp(0.0, 1.0);
            let r = s.radius * near * near * (3.0 - 2.0 * near) * before.clear(s.from_eye, s.rock.radius);
            let wide = 2.0 * r / far / px;
            let at = (turn * s.from_eye).as_vec3();
            // (a shape's corners reach past its radius)
            (wide >= LEAST_PX && planes.iter().all(|p| p.truncate().dot(at) + p.w >= -1.8 * r as f32) && !before.hides(s.from_eye, s.rock.id.belt == engine::ringrocks::RING)).then_some((s, at, r, wide))
        })
        .collect();
    l.sort_by(|a, b| b.3.total_cmp(&a.3));
    l.truncate(MOST);
    l
}

impl App {
    /// The rocks round the camera at `pos` (frame `cf`), written for the GPU: `sun` the way to it and `light` its own.
    pub(crate) fn see_rocks(&mut self, cf: usize, pos: DVec3, vp: Mat4, planes: &[Vec4; 6], sun: Vec3, light: Vec3) {
        self.rocks.seen.clear();
        self.rocks.draws.clear();
        if self.home() == crate::menu::Menu::Title || self.map_only() || self.args.get("rocks", 1) == 0 {
            return;
        }
        let x = self.world.to_inertial(pos);
        let went = self.rocks.went(x, self.world.time);
        // (a still picture: as seen from a ship that goes so fast)
        let still = self.args.0.get("rocks_speed").and_then(|v| v.parse().ok()).or_else(|| Some(crate::bench::trip(&self.world, &self.args)?.speed));
        let going = still.map_or(Going::Against(went), Going::Beside);
        let turn = self.world.pose(cf, self.world.time).rot.inverse();
        let px = self.fov().to_radians() / crate::h() as f64;
        // (out to the view's corners)
        let half = (self.fov().to_radians() / 2.0).tan();
        let corner = 1.0 / (1.0 + half * half * (1.0 + (crate::w() as f64 / crate::h() as f64).powi(2))).sqrt();
        let look = Some((turn.inverse() * self.cam.1, corner));
        belts::near(&self.world, x, going, look, &mut self.rocks.seen);
        engine::ringrocks::near(&self.world, x, going, look, &mut self.rocks.seen);
        if self.rocks.seen.is_empty() {
            return;
        }
        let w = &self.world;
        let before = Before {
            giants: (0..w.bodies.len())
                .filter(|&i| w.bodies[i].gas)
                .map(|i| {
                    let (p, r, rings) = (w.pose(i, w.time), w.bodies[i].radius, &w.rows[i].rings);
                    let thick = rings.iter().filter(|e| e.depth > 0.3).map(|e| (e.inner as f64 * r, e.outer as f64 * r)).collect();
                    (p.centre - x, r, p.rot * DVec3::Z, thick)
                })
                .collect(),
            ship: self.aboard.filter(|a| a.1.elapsed().as_secs_f64() < 0.3).and_then(|a| {
                let ship = w.rigid.get(a.0)?;
                Some((w.to_inertial(ship.pos) - x, ship.shape.as_ref()?.radius))
            }),
        };
        let list = chosen(&self.rocks.seen, turn, &before, planes, px);
        let gpu = &self.gpu.as_ref().unwrap();
        let mut out: Vec<RockGpu> = Vec::with_capacity(list.len());
        for shape in 0..SHAPES as usize {
            for fine in 0..FINE.len() {
                let first = out.len();
                for (s, at, r, _) in list.iter().filter(|l| l.0.rock.shape as usize == shape && FROM_PX.iter().position(|p| l.3 >= *p) == Some(fine)) {
                    let c = s.rock.colour;
                    out.push(RockGpu { at: at.extend(*r as f32).to_array(), turn: (turn * s.turn).as_quat().to_array(), col: [c[0], c[1], c[2], engine::ringrocks::flash(s.rock.id)] });
                }
                if out.len() > first {
                    let (face, count) = gpu.rocks.shapes[shape][fine];
                    self.rocks.draws.push([face * 6, count * 6, first as u32, (out.len() - first) as u32]);
                }
            }
        }
        // (brighter than the giants' discs, shader_sky_fx.wgsl `giant`: they are dark things on a black sky)
        let l = light * 3.2;
        let u = Uniform { vp: vp.to_cols_array_2d(), sun: [sun.x, sun.y, sun.z, 0.0], light: [l.x, l.y, l.z, 0.03] };
        gpu.queue.write_buffer(&gpu.rocks.uniform, 0, bytemuck::bytes_of(&u));
        gpu.queue.write_buffer(&gpu.rocks.rocks, 0, bytemuck::cast_slice(&out));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The eye's speed follows a flight, and no leap: `/goto` to a moon and the switch to the drone's camera leave it as it was, also with
    /// the clock standing still or set back; one already under way (a player who joins on a ship) is told in some frames.
    #[test]
    fn a_leap_is_no_flight() {
        let mut r = Rocks::default();
        let (dt, mut t, mut x) = (0.0125, 100.0, DVec3::X * 1e8);
        let mut go = |r: &mut Rocks, v: f64, n: usize| {
            let mut most = 0.0f64;
            for _ in 0..n {
                (t, x) = (t + dt, x + DVec3::Y * v * dt);
                most = most.max(r.went(x, t).length());
            }
            most
        };
        assert!(go(&mut r, 20.0, 50) < 21.0);
        r.went(DVec3::X * 1e8 + DVec3::Z * 240e3, 100.0 + 51.0 * dt);
        assert!(r.vel.length() < 21.0, "a leap to the moon read as {:.0} m/s", r.vel.length());
        assert!(go(&mut r, 20.0, 50) < 21.0);
        // a crossing's own start, some km/s² at its hardest
        let mut v = 20.0;
        while v < 2e6 {
            v += 50_000.0 * dt;
            go(&mut r, v, 1);
        }
        assert!((r.vel.length() / v - 1.0).abs() < 0.1, "{:.0} of {v:.0}", r.vel.length());
        let mut joined = Rocks::default();
        go(&mut joined, 2e6, 3);
        assert!((joined.vel.length() / 2e6 - 1.0).abs() < 1e-3);
        joined.went(DVec3::ZERO, 3.0);
        assert_eq!(joined.vel, DVec3::ZERO);
    }

    /// A rock behind a gas planet's disc or its rings is hidden, one beside or before them is not, and none stands in the ship.
    #[test]
    fn what_is_behind_a_giant_is_hidden() {
        let b = Before { giants: vec![(DVec3::X * 1000.0, 100.0, DVec3::new(0.3, 0.0, 1.0).normalize(), vec![(150.0, 250.0)])], ship: Some((DVec3::Y * 30.0, 40.0)) };
        assert!(b.hides(DVec3::X * 3000.0, false));
        assert!(!b.hides(DVec3::X * 700.0, false));
        assert!(b.hides(DVec3::new(3000.0, 600.0, 0.0), false), "the ring");
        assert!(!b.hides(DVec3::new(3000.0, 360.0, 0.0), false), "between the planet and its ring");
        assert!(!b.hides(DVec3::new(3000.0, 1200.0, 0.0), false) && !b.hides(-DVec3::X * 3000.0, false));
        assert_eq!((b.clear(DVec3::Y * 60.0, 7.0), b.clear(DVec3::Y * 200.0, 7.0)), (0.0, 1.0));
    }

    /// Each shape is one piece that fills its room and is closed: as many faces look one way as the other along each axis; and the coarser it is, the fewer faces.
    #[test]
    fn the_shapes_are_whole_rocks() {
        for k in 0..SHAPES as u32 {
            let s = Shape::new(k);
            let mut last = usize::MAX;
            for n in FINE {
                let f = faces(&s, n);
                let ways = |d: u32| f.iter().filter(|f| f[0] >> 18 & 7 == d).count();
                assert!((0..3).all(|a| ways(2 * a) == ways(2 * a + 1)), "shape {k}");
                assert!(f.len() < last && f.len() > 60, "shape {k}: {} faces", f.len());
                last = f.len();
            }
            let n = 24;
            let cells: Vec<IVec3> = (0..n * n * n).map(|i| IVec3::new(i % n, i / n % n, i / n / n)).filter(|c| s.solid((c.as_vec3() + 0.5) / n as f32 * 2.0 - 1.0)).collect();
            let set: std::collections::HashSet<IVec3> = cells.iter().copied().collect();
            let (mut got, mut todo) = (std::collections::HashSet::from([cells[cells.len() / 2]]), vec![cells[cells.len() / 2]]);
            while let Some(c) = todo.pop() {
                for d in IVec3::AXES.into_iter().flat_map(|a| [c + a, c - a]) {
                    if set.contains(&d) && got.insert(d) {
                        todo.push(d);
                    }
                }
            }
            assert!(got.len() as f32 > 0.98 * set.len() as f32, "shape {k}: {} of {} cells hang together", got.len(), set.len());
            assert!(cells.len() as f32 > 0.07 * (n * n * n) as f32, "shape {k}: {} cells", cells.len());
        }
    }
}
