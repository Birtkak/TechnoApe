//! The fire of engines ([draft]): every engine that burns blows one jet of glowing gas, which flame.wgsl marches through on the graphics card. Here is what
//! a jet is told by: where it is, how long, how far under it the ground is, and how much air holds it together.
use crate::fx;
use glam::{DQuat, DVec3, Vec3};

/// The most jets drawn at once, the nearest of them.
pub(crate) const MOST: usize = 96;
/// How long an engine's fire is, by its bell's radius.
pub(crate) const LONG: f32 = 20.0;

/// How many numbers a side `grain` has (flame.wgsl `GRAIN`).
const GRAIN: u32 = 64;

/// The numbers flame.wgsl's noise is made of, one a texel. They are kept in a texture because the graphics card mixes the eight round a place in one read;
/// working them out from the place took most of a frame beside a pad.
fn grain() -> Vec<u8> {
    let mut x = 0x9e37_79b9u32;
    let next = |_| {
        // xorshift32
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        (x >> 24) as u8
    };
    (0..GRAIN.pow(3)).map(next).collect()
}

/// flame.wgsl's `Jet`, field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Jet {
    at: [f32; 3],
    body: u32,
    dir: [f32; 3],
    r: f32,
    len: f32,
    open: f32,
    air: f32,
    seed: f32,
    hot: [f32; 4],
    mid: [f32; 4],
    edge: [f32; 4],
}

/// What a jet burns as: its colours in air and, where it is another fire there, in a vacuum.
pub(crate) struct Burner<'a> {
    pub(crate) row: &'a fx::Row,
    pub(crate) bare: Option<&'a fx::Row>,
}

impl Burner<'_> {
    /// The colours of the fire `name` of data/effects.toml, and of `thin <name>` where there is one.
    pub(crate) fn of<'a>(set: &'a fx::Set, name: &str) -> Option<Burner<'a>> {
        let row = |n: &str| set.rows.iter().find(|r| r.name == n);
        Some(Burner { row: row(name)?, bare: row(&format!("thin {name}")) })
    }

    /// Its colour `x` of the way from its heart to its edge, with `air` (`World::air_share`) round it.
    pub(crate) fn colour(&self, x: f32, air: f32) -> [f32; 3] {
        let air = held(air);
        let (a, b) = (fx::gradient_at(&self.row.grad, x), fx::gradient_at(&self.bare.unwrap_or(self.row).grad, x));
        std::array::from_fn(|k| b[k] + (a[k] - b[k]) * air)
    }

    fn glow(&self, air: f32) -> f32 {
        let air = held(air);
        let b = self.bare.unwrap_or(self.row).glow;
        b + (self.row.glow - b) * air
    }
}

/// How far a jet is held together by `air` round it, 0 to 1: a little does much already.
fn held(air: f32) -> f32 {
    air.clamp(0.0, 1.0).sqrt()
}

/// An engine's fire at one moment: its bell's radius, m; how hard it burns, 0 to 1; how far under its mouth the ground is, m; the share of the air
/// there (`World::air_share`); and its own number, so no two flicker alike.
pub(crate) struct Fire {
    pub(crate) r: f32,
    pub(crate) burn: f32,
    pub(crate) open: f32,
    pub(crate) air: f32,
    pub(crate) seed: u32,
}

impl Fire {
    /// The jet of it at `p`, blowing along `dir`; its place is told from `origin` on slot `body`. None that gives no light.
    pub(crate) fn jet(&self, by: &Burner, p: DVec3, dir: DVec3, origin: DVec3, body: u32) -> Option<Jet> {
        if self.burn <= 0.0 || self.r <= 0.0 || body == fx::NO_BODY {
            return None;
        }
        let c = |x: f32, w: f32| {
            let [r, g, b] = by.colour(x, self.air);
            [r, g, b, w]
        };
        Some(Jet {
            at: (p - origin).as_vec3().to_array(),
            body,
            dir: dir.as_vec3().normalize_or(Vec3::NEG_Z).to_array(),
            r: self.r,
            // (with nothing to hold it, it is seen further out)
            len: LONG * self.burn * (1.6 - 0.6 * held(self.air)),
            // (a mouth in the ground still shows a little)
            open: (self.open / self.r).clamp(0.3, 1e4),
            air: held(self.air),
            seed: (self.seed.wrapping_mul(0x9e37_79b9) >> 22) as f32 * 0.37,
            hot: c(0.0, 0.0),
            mid: c(0.45, by.glow(self.air)),
            edge: c(1.0, 0.0),
        })
    }
}

/// The jets of this frame and what draws them.
#[derive(Default)]
pub(crate) struct Flames {
    jets: Vec<(DVec3, Jet)>,
    /// How many of them, the first, are over the planet's clouds (`arrange`).
    over: usize,
    gpu: Option<Gpu>,
}

struct Gpu {
    pipe: wgpu::RenderPipeline,
    jets: wgpu::Buffer,
    view: wgpu::Buffer,
    group: wgpu::BindGroup,
    seen: wgpu::BindGroupLayout,
}

/// The nearest `MOST`, far to near: each is laid over those behind it. Before them those over the clouds, whose radius is `deck` on slot `planet`: how many
/// those are.
fn arrange(jets: &mut Vec<(DVec3, Jet)>, eye: DVec3, planet: u32, deck: f32) -> usize {
    let off = |j: &(DVec3, Jet)| j.0.distance_squared(eye);
    let over = |j: &(DVec3, Jet)| j.1.body != planet || Vec3::from(j.1.at).length() > deck;
    jets.sort_by(|a, b| off(b).total_cmp(&off(a)));
    jets.drain(..jets.len().saturating_sub(MOST));
    jets.sort_by_key(|j| !over(j));
    jets.partition_point(over)
}

impl Flames {
    /// A new frame: nothing burns until it is told.
    pub(crate) fn clear(&mut self) {
        self.jets.clear();
    }

    /// The fire of an engine at `p` (the nearest body's frame), turned `rot`, blowing down its own axis.
    pub(crate) fn burn(&mut self, f: &Fire, by: &Burner, p: DVec3, rot: DQuat, origin: DVec3, body: u32) {
        self.jets.extend(f.jet(by, p, rot * DVec3::NEG_Z, origin, body).map(|j| (p, j)));
    }

    /// This frame's jets to the GPU, the clock and the haze (a metre) with them. `eye` in the nearest body's frame, as their places are; `deck`: how far
    /// from the planet's middle its clouds are.
    pub(crate) fn upload(&mut self, g: &crate::gpu::Gpu, eye: DVec3, deck: f32, clock: f32, haze: f32) {
        // (made in the first frames, not at the first lift-off: a pipeline takes many a frame to make)
        let gpu = self.gpu.get_or_insert_with(|| Gpu::new(g));
        if self.jets.is_empty() {
            return;
        }
        self.over = arrange(&mut self.jets, eye, fx::slot_word(0), deck);
        let all: Vec<Jet> = self.jets.iter().map(|j| j.1).collect();
        g.queue.write_buffer(&gpu.jets, 0, bytemuck::cast_slice(&all));
        g.queue.write_buffer(&gpu.view, 0, bytemuck::cast_slice(&[clock, haze, 0.0, 0.0]));
    }

    /// Lays them over the picture: those over the clouds (`Some(true)`), the others, or all; `gbuf`: how far what each pixel shows is (`Gi::targets`).
    pub(crate) fn draw(&self, device: &wgpu::Device, rp: &mut wgpu::RenderPass, gbuf: &wgpu::TextureView, over: Option<bool>) {
        let (n, over_n) = (self.jets.len() as u32, self.over as u32);
        let which = match over {
            Some(true) => 0..over_n,
            Some(false) => over_n..n,
            None => 0..n,
        };
        let Some(gpu) = self.gpu.as_ref().filter(|_| !which.is_empty()) else { return };
        let seen = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("flame seen"), layout: &gpu.seen, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(gbuf) }] });
        rp.set_pipeline(&gpu.pipe);
        rp.set_bind_group(1, &gpu.group, &[]);
        rp.set_bind_group(2, &seen, &[]);
        rp.draw(0..36, which);
    }
}

impl Gpu {
    fn new(g: &crate::gpu::Gpu) -> Gpu {
        let device = &g.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("flame"), source: wgpu::ShaderSource::Wgsl(include_str!("flame.wgsl").into()) });
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let buffer = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: both, ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let own = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("flame"), entries: &[buffer(0, wgpu::BufferBindingType::Storage { read_only: true }), buffer(1, wgpu::BufferBindingType::Uniform), wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, count: None }, wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }] });
        let seen = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("flame seen"),
            entries: &[wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Uint, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("flame"), bind_group_layouts: &[Some(&g.bgl), Some(&own), Some(&seen)], immediate_size: 0 });
        // (its light added, less of what is behind it the thicker it is)
        let over = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("flame"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("flame_vs"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("flame_fs"), targets: &[Some(wgpu::ColorTargetState { format: g.config.format, blend: Some(wgpu::BlendState { color: over, alpha: over }), write_mask: wgpu::ColorWrites::COLOR })], compilation_options: Default::default() }),
            // (the box's far sides, whatever stands before them: the march itself ends at what the pixel shows)
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Front), ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::Always), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: g.pipes.as_ref(),
        });
        let buf = |label, size, usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let jets = buf("flame", (MOST * std::mem::size_of::<Jet>()) as u64, wgpu::BufferUsages::STORAGE);
        let view = buf("flame view", 16, wgpu::BufferUsages::UNIFORM);
        let size = wgpu::Extent3d { width: GRAIN, height: GRAIN, depth_or_array_layers: GRAIN };
        let tex = device.create_texture(&wgpu::TextureDescriptor { label: Some("flame grain"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D3, format: wgpu::TextureFormat::R8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
        g.queue.write_texture(tex.as_image_copy(), &grain(), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(GRAIN), rows_per_image: Some(GRAIN) }, size);
        let grain = tex.create_view(&Default::default());
        let (again, linear) = (wgpu::AddressMode::Repeat, wgpu::FilterMode::Linear);
        let smooth = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("flame grain"), address_mode_u: again, address_mode_v: again, address_mode_w: again, mag_filter: linear, min_filter: linear, ..Default::default() });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("flame"), layout: &own, entries: &[wgpu::BindGroupEntry { binding: 0, resource: jets.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: view.as_entire_binding() }, wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&grain) }, wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&smooth) }] });
        Gpu { pipe, jets, view, group, seen }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> &'static fx::Set {
        &fx::SET
    }

    fn fire(burn: f32, open: f32, air: f32) -> Fire {
        Fire { r: 0.5, burn, open, air, seed: 7 }
    }

    /// Every engine has its fire in data/effects.toml; what burns with its own oxygen is orange in air and blue where nothing holds it.
    #[test]
    fn an_engines_fire_is_another_in_a_vacuum() {
        let set = set();
        for name in ["exhaust flame", "large exhaust flame", "fusion flame"] {
            let by = Burner::of(set, name).expect(name);
            let [air, bare] = [1.0, 0.0].map(|a| fire(1.0, f32::INFINITY, a).jet(&by, DVec3::X, DVec3::NEG_Z, DVec3::ZERO, 0).unwrap());
            assert!(bare.mid[2] > bare.mid[0], "{name} is blue out there");
            assert_eq!(air.mid[0] > air.mid[2], name != "fusion flame", "{name}");
        }
    }

    /// An engine that does not burn has no jet, nor one on a body the GPU has no slot for; a throttled one's is shorter; its end is told from the ground.
    #[test]
    fn a_jet_is_as_long_as_it_burns() {
        let set = set();
        let by = Burner::of(set, "exhaust flame").unwrap();
        let jet = |f: Fire, body| f.jet(&by, DVec3::X, DVec3::NEG_Z, DVec3::ZERO, body);
        assert!(jet(fire(0.0, 9.0, 1.0), 0).is_none() && jet(fire(1.0, 9.0, 1.0), fx::NO_BODY).is_none());
        let (half, whole) = (jet(fire(0.5, f32::INFINITY, 1.0), 0).unwrap(), jet(fire(1.0, 4.0, 1.0), 0).unwrap());
        assert_eq!((half.len, whole.len, whole.open), (LONG / 2.0, LONG, 8.0));
        assert!(half.open > half.len && half.open.is_finite() && jet(fire(1.0, 0.0, 1.0), 0).unwrap().open > 0.0);
    }

    /// Each is laid over those behind it, and of too many the nearest are drawn.
    #[test]
    fn the_nearest_are_drawn_the_nearest_last() {
        let set = set();
        let mut f = Flames::default();
        for k in 0..MOST + 20 {
            f.burn(&fire(1.0, 9.0, 1.0), &Burner::of(set, "exhaust flame").unwrap(), DVec3::X * ((k * 37 % (MOST + 20)) as f64 + 1.0), DQuat::IDENTITY, DVec3::ZERO, 0);
        }
        assert_eq!(arrange(&mut f.jets, DVec3::ZERO, 0, 1e9), 0);
        let far: Vec<f64> = f.jets.iter().map(|j| j.0.x).collect();
        assert_eq!((far.len(), far[0], far[MOST - 1]), (MOST, MOST as f64, 1.0));
        assert!(far.is_sorted_by(|a, b| a > b));
        // (those past the clouds, 50 m out, first, still far to near)
        let over = arrange(&mut f.jets, DVec3::X * 200.0, 0, 50.0);
        let at: Vec<f64> = f.jets.iter().map(|j| j.0.x).collect();
        assert!(over == MOST - 50 && at[..over].iter().all(|x| *x > 50.0) && at[..over].is_sorted() && at[over..].is_sorted());
    }

    /// The shader reads what is written here.
    #[test]
    fn a_jet_is_as_the_shader_has_it() {
        assert_eq!((std::mem::size_of::<Jet>(), std::mem::offset_of!(Jet, dir), std::mem::offset_of!(Jet, hot)), (96, 16, 48));
        assert!(include_str!("flame.wgsl").contains(&format!("array<Body, {}>", crate::gpu::MAX_BODIES)));
        assert!(include_str!("flame.wgsl").contains(&format!("const GRAIN: f32 = {GRAIN}.0;")));
    }

    /// The noise has every number about as often, and no row of it is the next one's.
    #[test]
    fn the_grain_is_even() {
        let g = grain();
        let n = GRAIN as usize;
        assert_eq!(g.len(), n * n * n);
        let mid = g.iter().map(|x| *x as f64).sum::<f64>() / g.len() as f64;
        assert!((mid - 127.5).abs() < 1.0, "{mid}");
        for off in [1, n, n * n] {
            let far = g.iter().zip(&g[off..]).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>() / (g.len() - off) as f64;
            assert!((far - 85.0).abs() < 2.0, "{off}: {far}");
        }
    }
}
