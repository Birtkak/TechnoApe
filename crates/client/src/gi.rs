//! The bounce light (ADR 0022): the G-buffer the terrain pass writes, one bounce ray per pixel (`gi_trace` in
//! shader.wgsl), its history over frames and its smoothing (post.wgsl), and the composite onto the screen.
use glam::{DVec3, Mat4};
use std::collections::BTreeMap;

/// The G-buffer's formats, in the terrain pass's target order: direct light, albedo (body in a), normal and
/// distance (the normal as two 16-bit octahedral numbers, the distance's f32 bits: a bounce ray starts from
/// the point it rebuilds). 16 bytes a pixel, 28 before ADR 0025's J2.
pub const TARGETS: [wgpu::TextureFormat; 3] = [wgpu::TextureFormat::Rg11b10Ufloat, wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rg32Uint];
/// A history holds this many frames at most while the camera moves: older light fades within about a
/// third of a second at 60 fps. A still shot averages without a limit, so it settles on the same picture.
const HISTORY: u32 = 24;
const HISTORY_STILL: u32 = 4096;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Post {
    prev_vp: [[f32; 4]; 4],
    /// The view ray through the screen's top-left corner, and its change across x and y (columns 0 to 2).
    rays: [[f32; 4]; 4],
    delta: [f32; 4],
    cfg: [u32; 4],
    /// The fill light when the bounce is off (rgb) and the screen's brightness (the settings').
    tune: [f32; 4],
    /// The air between the camera and what it sees: its colour at the horizon (rgb) and how fast the ground
    /// fades into it, per metre (w); and how much stronger the bounce is drawn (x), the camera's body (w).
    air: [f32; 4],
    amb: [f32; 4],
    /// The clouds' (ADR 0076, post.wgsl `Post`): the planet's centre and frame, the sun, its light, the sky's
    /// light, `Globals::cloud`; and the aurora's (frame.rs `aurora_post`).
    clouds: [[f32; 4]; 9],
    /// Scattered air (ADR 0342, post.wgsl `atmo`): sea radius (0: off), overcast share; the sun above the air.
    atmo: [[f32; 4]; 2],
    /// The clouds' last picture (post.wgsl `cl_vp`, `cl_move`).
    cl_vp: [[f32; 4]; 4],
    cl_move: [f32; 4],
    /// The bodies that move (post.wgsl `moved`).
    movers: [[[f32; 4]; 3]; MOVERS],
    /// Last frame's view for `rebuild.wgsl`, the camera's move since (w 1: none), this and last frame's jitter.
    was_vp: [[f32; 4]; 4],
    was_move: [f32; 4],
    jit: [f32; 4],
}

/// The most moving bodies whose bounce light's history goes along with them (post.wgsl `Post::movers`).
const MOVERS: usize = 16;

/// A player or an animal as drawn this frame: a player or not and its id, its feet, up and look in the camera's
/// frame's coordinates, and how wide and tall it is, m.
pub struct Mover {
    pub key: (bool, u32),
    pub feet: DVec3,
    pub up: DVec3,
    pub fwd: DVec3,
    pub radius: f32,
    pub height: f32,
}

/// The nearest `MOVERS` of `list` to the camera that `was` (their feet and look last frame) knows, as post.wgsl
/// `moved` takes them.
fn mover_rows(list: &[Mover], was: &BTreeMap<(bool, u32), (DVec3, DVec3)>, cam: DVec3) -> [[[f32; 4]; 3]; MOVERS] {
    let mut out = [[[0.0; 4]; 3]; MOVERS];
    let mut near: Vec<(&Mover, &(DVec3, DVec3))> = list.iter().filter_map(|m| Some((m, was.get(&m.key)?))).collect();
    near.sort_by(|a, b| a.0.feet.distance_squared(cam).total_cmp(&b.0.feet.distance_squared(cam)));
    for (o, (m, (feet, fwd))) in out.iter_mut().zip(near) {
        let turn = fwd.cross(m.fwd).dot(m.up).atan2(fwd.reject_from_normalized(m.up).dot(m.fwd));
        let row = |v: DVec3, w: f32| [v.x as f32, v.y as f32, v.z as f32, w];
        *o = [row(m.feet - cam, m.radius), row(m.up, m.height), row(m.feet - *feet, turn as f32)];
    }
    out
}

/// A billow's light on the GPU (shader_sky_fx.wgsl `PuffL`), and how many billows a group of `cs_puff` lights.
const PUFF_BYTES: usize = 176;
const PUFF_GROUP: u32 = 8;

/// What a picture of the clouds was drawn by: the view, the camera in its frame, and the `clouds` of `Gi::record`.
#[derive(Clone, Copy)]
struct CloudView {
    vp: Mat4,
    cam: DVec3,
    cf: usize,
    sky: [[f32; 4]; 9],
}

/// The strips the mirror's map is drawn in, one a frame: the whole map every 32 frames (a quarter of a second at
/// 140 fps; 16 until 2026-12-11, 0.30 ms of the sim run's GPU frame, now 0.19). The clouds drift under a texel of it
/// in that time, and a jump draws it whole (`Mirrored::all`).
const STRIPS: u64 = 32;

/// How the mirror's map was last drawn: in which frame and by what view, and the last frame that drew all of it.
#[derive(Clone, Copy)]
struct Mirrored {
    frame: u64,
    view: CloudView,
    whole: u64,
}

impl Mirrored {
    /// Whether `frame` draws all of the map, not a strip: it was left for a while, or shows other clouds. Never twice within
    /// the strips' round: a fast flight or time warp changes them every frame.
    fn all(last: &Option<Mirrored>, frame: u64, view: &CloudView) -> bool {
        last.is_none_or(|m| {
            let mut old = m.view;
            // (the map leaves a lightning's flash out)
            old.sky[6][3] = view.sky[6][3];
            frame >= m.whole + STRIPS && (m.frame + 1 != frame || view.since(&old).is_none())
        })
    }
}

impl CloudView {
    /// The camera's move since `old`, when its picture still shows these clouds: on the planet (whose frame the clouds
    /// stand in), no jump, and neither the light, a flash, the Clouds setting nor the clouds' clock changed at once.
    fn since(&self, old: &CloudView) -> Option<glam::Vec3> {
        let (a, b) = (&self.sky, &old.sky);
        let near = |i: usize, k: f32| (0..4).all(|j| (a[i][j] - b[i][j]).abs() <= k);
        let turned = |p: f32, q: f32| (p - q).abs().min(64.0 - (p - q).abs()) * a[7][1];
        let step = (self.cam - old.cam).as_vec3();
        (self.cf == 0 && old.cf == 0 && step.length() < 20.0 && near(4, 2e-3) && near(5, 1e-3) && near(6, 1e-3) && turned(a[7][0], b[7][0]) < 1.0 && a[7][1..] == b[7][1..]).then_some(step)
    }
}

/// `Gi::rebuild`'s pipeline, its two groups by the frame's parity, and the two pictures it draws in turn.
struct Rebuild {
    pipe: wgpu::RenderPipeline,
    groups: [[wgpu::BindGroup; 2]; 2],
    to: [wgpu::TextureView; 2],
}

pub struct Gi {
    direct: wgpu::TextureView,
    albedo: wgpu::TextureView,
    gbuf: [wgpu::TextureView; 2],
    trace: wgpu::ComputePipeline,
    temporal: wgpu::ComputePipeline,
    atrous: wgpu::ComputePipeline,
    /// The composite's compute pass into `comp_out` (16x16 tiles in workgroup memory), its group 1, and the
    /// screen pass's copy of it with its group 1.
    composite_cs: wgpu::ComputePipeline,
    comp_w: wgpu::BindGroup,
    composite: wgpu::RenderPipeline,
    comp_r: wgpu::BindGroup,
    clouds: wgpu::RenderPipeline,
    /// The clouds at half resolution (ADR 0206): the march's pipeline, the upsample's, the two targets (colour;
    /// the two distances and what is hidden up to each, in 32-bit floats: an orbit is far) and the upsample's group 1 that reads them.
    clouds_half: wgpu::RenderPipeline,
    clouds_up: wgpu::RenderPipeline,
    clouds_hide: wgpu::RenderPipeline,
    cloud_half: [[wgpu::TextureView; 3]; 2],
    cloud_up: [wgpu::BindGroup; 2],
    /// One in four of its pixels marched a frame, and the pass that joins them with the last picture (its group 1 by
    /// the frame's parity); the view of this frame, and of the last picture when the last frame drew one.
    clouds_part: wgpu::RenderPipeline,
    clouds_join: wgpu::RenderPipeline,
    /// The pixels the join found nothing for, marched: where it left a depth of 1 in `cloud_left`.
    clouds_left: wgpu::RenderPipeline,
    cloud_left: wgpu::TextureView,
    cloud_part: [wgpu::TextureView; 3],
    cloud_join: [wgpu::BindGroup; 2],
    /// The mirror's map of the clouds (gpu.rs `AirTable::mirror`) and how it was last drawn.
    clouds_mirror: wgpu::RenderPipeline,
    mirror: wgpu::TextureView,
    mirrored: Option<Mirrored>,
    cloud_now: Option<CloudView>,
    cloud_was: Option<CloudView>,
    trace0: wgpu::BindGroup,
    /// The volumetric fog (ADR 0275): the march (the terrain's whole group 0, `main`), its group 1 by parity, its
    /// numbers, and the pass that lays it over the screen with its group 1.
    fog: wgpu::ComputePipeline,
    fog1: [wgpu::BindGroup; 2],
    /// The billows of gas (shader_sky_fx.wgsl): their light once each, then their shadows on the direct light, then they
    /// themselves, behind the water and glass and before them; each with its group 1.
    gas_light: wgpu::ComputePipeline,
    gas_light1: wgpu::BindGroup,
    gas_shade: wgpu::RenderPipeline,
    gas_dim: wgpu::RenderPipeline,
    /// The share of the sun's light the gas leaves each pixel, and `gas_dim`'s group 1.
    dim: wgpu::TextureView,
    dim1: [wgpu::BindGroup; 2],
    gas_behind: wgpu::RenderPipeline,
    gas: wgpu::RenderPipeline,
    gas1: [wgpu::BindGroup; 2],
    /// The nearest water or glass of each pixel, as a depth: drawn in frames with gas.
    veil: wgpu::TextureView,
    fog_u: wgpu::Buffer,
    fog_up: wgpu::RenderPipeline,
    fog_up1: wgpu::BindGroup,
    /// Per frame parity: the trace's group 1, the temporal pass, the three smoothing passes, the composite.
    trace1: [wgpu::BindGroup; 2],
    passes: [[wgpu::BindGroup; 4]; 2],
    comp: [wgpu::BindGroup; 2],
    ubufs: Vec<wgpu::Buffer>,
    prev: Option<(Mat4, DVec3, usize)>,
    /// The last frame's view, camera, its frame and jitter, whether its bounce was traced or not.
    last: Option<(Mat4, DVec3, usize, [f32; 2])>,
    /// The picture rebuilt over frames (`upscale::Stage::Rebuild`): its pipeline and, by the frame's parity, its groups.
    rebuild: Option<Rebuild>,
    /// The moving bodies' feet and look last frame (`mover_rows`).
    movers: BTreeMap<(bool, u32), (DVec3, DVec3)>,
    frame: u64,
    size: (u32, u32),
}

/// The trace's group 0 from the terrain's resources (`Gi::new`'s `shared`), the TLAS among them
fn trace0(device: &wgpu::Device, trace: &wgpu::ComputePipeline, shared: [wgpu::BindingResource; 17]) -> wgpu::BindGroup {
    let [r0, r1, r2, r3, r5, r8, r9, r11, r14, r15, r16, r17, r18, r24, r25, r26, r27] = shared;
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &trace.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: r0 },
            wgpu::BindGroupEntry { binding: 1, resource: r1 },
            wgpu::BindGroupEntry { binding: 2, resource: r2 },
            wgpu::BindGroupEntry { binding: 3, resource: r3 },
            wgpu::BindGroupEntry { binding: 5, resource: r5 },
            wgpu::BindGroupEntry { binding: 8, resource: r8 },
            wgpu::BindGroupEntry { binding: 9, resource: r9 },
            // the painted faces: a ray through a cutout block reads its texel (ADR 0069)
            wgpu::BindGroupEntry { binding: 11, resource: r11 },
            // the clouds' map: their shadow where a bounce ray lands (ADR 0076)
            wgpu::BindGroupEntry { binding: 14, resource: r14 },
            wgpu::BindGroupEntry { binding: 15, resource: r15 },
            // the still faces and their paintings: a plant shades a lamp's ray (ADR 0091)
            wgpu::BindGroupEntry { binding: 16, resource: r16 },
            wgpu::BindGroupEntry { binding: 17, resource: r17 },
            // the warp's table: the texels' grid (ADR 0131)
            wgpu::BindGroupEntry { binding: 18, resource: r18 },
            // the eclipse rows: a bounce ray's light (`light()`) loops its body's row
            wgpu::BindGroupEntry { binding: 24, resource: r24 },
            // the air's table: a bounce ray that leaves sees the sky (gpu.rs `AirTable`)
            wgpu::BindGroupEntry { binding: 25, resource: r25 },
            wgpu::BindGroupEntry { binding: 26, resource: r26 },
            // the clouds' noise: their shadow's
            wgpu::BindGroupEntry { binding: 27, resource: r27 },
        ],
    })
}

impl Gi {
    /// The trace's terrain resources again, with a new TLAS (rt.rs `grew`).
    pub fn rebind(&mut self, device: &wgpu::Device, shared: [wgpu::BindingResource; 17]) {
        self.trace0 = trace0(device, &self.trace, shared);
    }

    /// `shared` is the terrain's resources for the trace's group 0: globals, quads, chunks, looks, TLAS, lamps, lamp cells.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        shared: [wgpu::BindingResource; 17],
        sky: (&wgpu::TextureView, &wgpu::Sampler, &wgpu::TextureView),
        air: &crate::gpu::AirTable,
        screen: wgpu::TextureFormat,
        w: u32,
        h: u32,
        cache: Option<&wgpu::PipelineCache>,
        main: &wgpu::BindGroupLayout,
    ) -> Gi {
        use wgpu::TextureUsages as T;
        let tex_at = |label, format, usage, (w, h): (u32, u32)| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let tex = |label, format, usage| tex_at(label, format, usage, (w, h));
        let rt = T::RENDER_ATTACHMENT | T::TEXTURE_BINDING;
        let st = T::STORAGE_BINDING | T::TEXTURE_BINDING;
        let f16 = wgpu::TextureFormat::Rgba16Float;
        let direct = tex("direct", TARGETS[0], rt);
        let albedo = tex("albedo", TARGETS[1], rt);
        let gbuf = [tex("gbuf0", TARGETS[2], rt), tex("gbuf1", TARGETS[2], rt)];
        // a bounce ray per 2x2 pixels
        let noisy = tex_at("noisy", f16, st, (w.div_ceil(2), h.div_ceil(2)));
        // the history and its smoothing at the same half resolution (ADR 0025, C)
        let half = |label| tex_at(label, f16, st, (w.div_ceil(2), h.div_ceil(2)));
        let hist = [half("hist0"), half("hist1")];
        let (a, b) = (half("smooth-a"), half("smooth-b"));

        let trace = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("gi_trace"),
            layout: None,
            module: shader,
            entry_point: Some("gi_trace"),
            compilation_options: Default::default(),
            cache,
        });
        let trace0 = trace0(device, &trace, shared);
        fn view(v: &wgpu::TextureView) -> wgpu::BindingResource<'_> {
            wgpu::BindingResource::TextureView(v)
        }
        let trace1 = [0, 1].map(|p| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &trace.get_bind_group_layout(1),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: view(&gbuf[p]) },
                    wgpu::BindGroupEntry { binding: 1, resource: view(&albedo) },
                    wgpu::BindGroupEntry { binding: 2, resource: view(&noisy) },
                ],
            })
        });

        let post = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("post.wgsl"), include_str!("clouds.wgsl"), include_str!("atmo.wgsl")).into()),
        });
        let texture = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let utexture = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Uint, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let cs = wgpu::ShaderStages::COMPUTE;
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: cs,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                texture(1, cs),
                utexture(2, cs),
                utexture(3, cs),
                texture(4, cs),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: cs,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: f16,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let compute = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                module: &post,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache,
            })
        };
        let (temporal, atrous) = (compute("temporal"), compute("atrous"));
        let ubufs: Vec<wgpu::Buffer> = (0..4)
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("post"),
                    size: std::mem::size_of::<Post>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })
            .collect();
        let group = |u: &wgpu::Buffer, src: &wgpu::TextureView, gb: &wgpu::TextureView, gbp: &wgpu::TextureView, hp: &wgpu::TextureView, dst: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: u.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: view(src) },
                    wgpu::BindGroupEntry { binding: 2, resource: view(gb) },
                    wgpu::BindGroupEntry { binding: 3, resource: view(gbp) },
                    wgpu::BindGroupEntry { binding: 4, resource: view(hp) },
                    wgpu::BindGroupEntry { binding: 5, resource: view(dst) },
                ],
            })
        };
        // parity p writes gbuf[p] and hist[p] and reads last frame's gbuf[1 - p] and hist[1 - p]; the smoothing
        // passes go hist[p] -> a -> b -> a, binding last frame's as the unused inputs
        let passes = [0usize, 1].map(|p| {
            let q = 1 - p;
            [
                group(&ubufs[0], &noisy, &gbuf[p], &gbuf[q], &hist[q], &hist[p]),
                group(&ubufs[1], &hist[p], &gbuf[p], &gbuf[q], &hist[q], &a),
                group(&ubufs[2], &a, &gbuf[p], &gbuf[q], &hist[q], &b),
                group(&ubufs[3], &b, &gbuf[p], &gbuf[q], &hist[q], &a),
            ]
        });

        let fs = wgpu::ShaderStages::FRAGMENT;
        let fcs = fs | cs;
        let cbgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("composite"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: fcs,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                utexture(2, fcs),
                texture(6, fcs),
                texture(7, fcs),
                texture(8, fcs),
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: fs,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 10, visibility: fs, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                // the air's table (gpu.rs `AirTable`): its light, its depth and their sampler
                wgpu::BindGroupLayoutEntry { binding: 11, visibility: fcs, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 12, visibility: fcs, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 14, visibility: fs, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 13, visibility: fcs, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        // the full-resolution G-buffer of the frame's parity guides the upsampling
        let comp = [0usize, 1].map(|p| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &cbgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: ubufs[0].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: view(&gbuf[p]) },
                    wgpu::BindGroupEntry { binding: 6, resource: view(&direct) },
                    wgpu::BindGroupEntry { binding: 7, resource: view(&albedo) },
                    wgpu::BindGroupEntry { binding: 8, resource: view(&a) },
                    wgpu::BindGroupEntry { binding: 9, resource: view(sky.0) },
                    wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::Sampler(sky.1) },
                    wgpu::BindGroupEntry { binding: 11, resource: view(&air.light) },
                    wgpu::BindGroupEntry { binding: 12, resource: view(&air.depth) },
                    wgpu::BindGroupEntry { binding: 13, resource: wgpu::BindingResource::Sampler(&air.samp) },
                    wgpu::BindGroupEntry { binding: 14, resource: view(sky.2) },
                ],
            })
        });
        let clayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&cbgl)], immediate_size: 0 });
        // the composite's colour, written by `cs_composite`, copied onto the screen by `fs_composite`
        let comp_tex = tex("composite", f16, st);
        let cwbgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("composite-out"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: cs,
                ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: f16, view_dimension: wgpu::TextureViewDimension::D2 },
                count: None,
            }],
        });
        let comp_w = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &cwbgl, entries: &[wgpu::BindGroupEntry { binding: 3, resource: view(&comp_tex) }] });
        let crbgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("composite-in"), entries: &[texture(4, fs)] });
        let comp_r = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &crbgl, entries: &[wgpu::BindGroupEntry { binding: 4, resource: view(&comp_tex) }] });
        let cslayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&cbgl), Some(&cwbgl)], immediate_size: 0 });
        let composite_cs = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("composite"),
            layout: Some(&cslayout),
            module: &post,
            entry_point: Some("cs_composite"),
            compilation_options: Default::default(),
            cache,
        });
        let crlayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&cbgl), Some(&crbgl)], immediate_size: 0 });
        let composite = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("composite"),
            layout: Some(&crlayout),
            vertex: wgpu::VertexState { module: &post, entry_point: Some("vs_composite"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &post,
                entry_point: Some("fs_composite"),
                targets: &[Some(screen.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
        // the clouds over it all, premultiplied (post.wgsl fs_clouds)
        let clouds = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("clouds"),
            layout: Some(&clayout),
            vertex: wgpu::VertexState { module: &post, entry_point: Some("vs_composite"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &post,
                entry_point: Some("fs_clouds"),
                targets: &[Some(wgpu::ColorTargetState { format: screen, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
        // the clouds at half resolution (ADR 0206, post.wgsl fs_clouds_half): their colour, and each ray's two
        // distances with what the clouds hide up to each; then the upsample onto the screen in the full pass's place
        // (and how far the first cloud is; two of each, the last picture read while this one is drawn)
        let r32 = wgpu::TextureFormat::R32Float;
        let cloud_tex = |(w, h)| [tex_at("clouds-half", f16, rt, (w, h)), tex_at("clouds-span", wgpu::TextureFormat::Rgba32Float, rt, (w, h)), tex_at("clouds-first", r32, rt, (w, h))];
        let cloud_half = [0, 1].map(|_| cloud_tex((w.div_ceil(2), h.div_ceil(2))));
        let cloud_part = cloud_tex((w.div_ceil(4), h.div_ceil(4)));
        let fcol = |b| {
            let mut t = texture(b, fs);
            t.ty = wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
            t
        };
        let jbgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("clouds-join"), entries: &[texture(2, fs), texture(3, fs), texture(4, fs), fcol(5), texture(6, fs), texture(7, fs)] });
        let cloud_join = [0usize, 1].map(|p| {
            let all = cloud_part.iter().chain(&cloud_half[1 - p]);
            let entries: Vec<_> = all.enumerate().map(|(i, t)| wgpu::BindGroupEntry { binding: 2 + i as u32, resource: view(t) }).collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &jbgl, entries: &entries })
        });
        let jlayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&cbgl), Some(&jbgl)], immediate_size: 0 });
        let marked = |write, depth_compare| wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: Some(write), depth_compare: Some(depth_compare), stencil: Default::default(), bias: Default::default() };
        let cloud_left = tex_at("clouds-left", wgpu::TextureFormat::Depth32Float, T::RENDER_ATTACHMENT, (w.div_ceil(2), h.div_ceil(2)));
        let marched = |vs, entry: &'static str, layout: &wgpu::PipelineLayout, depth_stencil| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: &post, entry_point: Some(vs), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState { module: &post, entry_point: Some(entry), targets: &[Some(f16.into()), Some(wgpu::TextureFormat::Rgba32Float.into()), Some(r32.into())], compilation_options: Default::default() }),
                primitive: Default::default(),
                depth_stencil,
                multisample: Default::default(),
                multiview_mask: None,
                cache,
            })
        };
        let (clouds_half, clouds_part) = (marched("vs_composite", "fs_clouds_half", &clayout, None), marched("vs_composite", "fs_clouds_part", &clayout, None));
        let clouds_join = marched("vs_composite", "fs_clouds_join", &jlayout, Some(marked(true, wgpu::CompareFunction::Always)));
        let clouds_left = marched("vs_clouds_left", "fs_clouds_half", &clayout, Some(marked(false, wgpu::CompareFunction::Equal)));
        let clouds_mirror = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("clouds-mirror"),
            layout: Some(&clayout),
            vertex: wgpu::VertexState { module: &post, entry_point: Some("vs_composite"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &post, entry_point: Some("fs_clouds_mirror"), targets: &[Some(f16.into())], compilation_options: Default::default() }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
        // (the colour filterable: where all four rays count whole, the clouds' sampler blends them in one read)
        let ubgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("clouds-up"), entries: &[fcol(0), texture(1, fs)] });
        let cloud_up = [0, 1].map(|p: usize| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &ubgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: view(&cloud_half[p][0]) }, wgpu::BindGroupEntry { binding: 1, resource: view(&cloud_half[p][1]) }],
            })
        });
        let ulayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&cbgl), Some(&ubgl)], immediate_size: 0 });
        let clouds_up = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("clouds-up"),
            layout: Some(&ulayout),
            vertex: wgpu::VertexState { module: &post, entry_point: Some("vs_composite"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &post,
                entry_point: Some("fs_clouds_up"),
                targets: &[Some(wgpu::ColorTargetState { format: screen, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
        // its depth alone where they hide all that is behind them (post.wgsl fs_clouds_hide)
        let clouds_hide = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("clouds-hide"),
            layout: Some(&ulayout),
            vertex: wgpu::VertexState { module: &post, entry_point: Some("vs_clouds_hide"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &post,
                entry_point: Some("fs_clouds_hide"),
                targets: &[Some(wgpu::ColorTargetState { format: screen, blend: None, write_mask: wgpu::ColorWrites::empty() })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
        // the volumetric fog (ADR 0275): the march at half resolution with the trace's group 0, then its upsample
        let cs = wgpu::ShaderStages::COMPUTE;
        let fbgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fog"),
            entries: &[
                utexture(0, cs),
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: cs, ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: f16, view_dimension: wgpu::TextureViewDimension::D2 }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: cs, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let flayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(main), Some(&fbgl)], immediate_size: 0 });
        let fog = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("fog"), layout: Some(&flayout), module: shader, entry_point: Some("fog_march"), compilation_options: Default::default(), cache });
        let fog_tex = tex_at("fog", f16, st, (w.div_ceil(2), h.div_ceil(2)));
        let fog_u = device.create_buffer(&wgpu::BufferDescriptor { label: Some("fog"), size: 80, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let fog1 = [0, 1].map(|p| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &fbgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: view(&gbuf[p]) },
                    wgpu::BindGroupEntry { binding: 3, resource: view(&fog_tex) },
                    wgpu::BindGroupEntry { binding: 4, resource: fog_u.as_entire_binding() },
                ],
            })
        });
        let vs = wgpu::ShaderStages::VERTEX;
        let buffer = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let veil = tex("veil", wgpu::TextureFormat::Depth32Float, rt);
        let puffs = device.create_buffer(&wgpu::BufferDescriptor { label: Some("gas light"), size: (crate::gpu::MAX_FX * PUFF_BYTES) as u64, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false });
        let lbgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gas light"),
            entries: &[buffer(4, cs, wgpu::BufferBindingType::Uniform), buffer(5, cs, wgpu::BufferBindingType::Storage { read_only: false })],
        });
        let gas_light1 = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &lbgl,
            entries: &[wgpu::BindGroupEntry { binding: 4, resource: fog_u.as_entire_binding() }, wgpu::BindGroupEntry { binding: 5, resource: puffs.as_entire_binding() }],
        });
        let llayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(main), Some(&lbgl)], immediate_size: 0 });
        let gas_light = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("gas light"), layout: Some(&llayout), module: shader, entry_point: Some("cs_puff"), compilation_options: Default::default(), cache });
        let gbgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gas"),
            entries: &[
                utexture(0, fs),
                buffer(6, vs, wgpu::BufferBindingType::Storage { read_only: true }),
                wgpu::BindGroupLayoutEntry { binding: 7, visibility: fs, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
            ],
        });
        let gas1 = [0, 1].map(|p| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &gbgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: view(&gbuf[p]) },
                    wgpu::BindGroupEntry { binding: 6, resource: puffs.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 7, resource: view(&veil) },
                ],
            })
        });
        let glayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(main), Some(&gbgl)], immediate_size: 0 });
        let gas_pipe = |v, f, layout: &wgpu::PipelineLayout, target: wgpu::ColorTargetState, primitive, depth_stencil| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(f),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: shader, entry_point: Some(v), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState { module: shader, entry_point: Some(f), targets: &[Some(target)], compilation_options: Default::default() }),
                primitive,
                depth_stencil,
                multisample: Default::default(),
                multiview_mask: None,
                cache,
            })
        };
        let seen = |v, f| {
            gas_pipe(
                v,
                f,
                &glayout,
                wgpu::ColorTargetState { format: screen, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL },
                wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
                // (tested where the gas begins, against what the G-buffer lacks: lava and the other opaque fluids)
                Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
            )
        };
        let (gas, gas_behind) = (seen("vs_puff", "fs_puff"), seen("vs_puff_behind", "fs_puff_behind"));
        let times = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Dst, dst_factor: wgpu::BlendFactor::Zero, operation: wgpu::BlendOperation::Add };
        let blend = Some(wgpu::BlendState { color: times, alpha: times });
        const DIM: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
        let gas_shade = gas_pipe("vs_puff_shade", "fs_puff_shade", &glayout, wgpu::ColorTargetState { format: DIM, blend, write_mask: wgpu::ColorWrites::ALL }, wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Front), ..Default::default() }, None);
        let dim = tex("gas shade", DIM, rt);
        let dbgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("gas dim"), entries: &[utexture(0, fs), texture(8, fs), texture(9, fs)] });
        let dim1 = [0, 1].map(|p| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &dbgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: view(&gbuf[p]) },
                    wgpu::BindGroupEntry { binding: 8, resource: view(&albedo) },
                    wgpu::BindGroupEntry { binding: 9, resource: view(&dim) },
                ],
            })
        });
        let dlayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(main), Some(&dbgl)], immediate_size: 0 });
        let gas_dim = gas_pipe("vs_puff_dim", "fs_puff_dim", &dlayout, wgpu::ColorTargetState { format: TARGETS[0], blend, write_mask: wgpu::ColorWrites::COLOR }, Default::default(), None);
        let fubgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("fog-up"), entries: &[texture(2, fs)] });
        let fog_up1 = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &fubgl, entries: &[wgpu::BindGroupEntry { binding: 2, resource: view(&fog_tex) }] });
        let fulayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&cbgl), Some(&fubgl)], immediate_size: 0 });
        // what is under it times what the fog lets through (alpha), plus its light; the alpha kept
        let fog_blend = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::SrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        };
        let fog_up = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fog-up"),
            layout: Some(&fulayout),
            vertex: wgpu::VertexState { module: &post, entry_point: Some("vs_composite"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &post,
                entry_point: Some("fs_fog_up"),
                targets: &[Some(wgpu::ColorTargetState { format: screen, blend: Some(fog_blend), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
        Gi { direct, albedo, gbuf, trace, temporal, atrous, composite_cs, comp_w, composite, comp_r, clouds, clouds_half, clouds_up, clouds_hide, cloud_half, cloud_up, clouds_part, clouds_join, clouds_left, cloud_left, cloud_part, cloud_join, clouds_mirror, mirror: air.mirror.clone(), mirrored: None, cloud_now: None, cloud_was: None, trace0, fog, fog1, gas_light, gas_light1, gas_shade, gas_dim, dim, dim1, gas_behind, gas, gas1, veil, fog_u, fog_up, fog_up1, trace1, passes, comp, ubufs, prev: None, last: None, rebuild: None, movers: BTreeMap::new(), frame: 0, size: (w, h) }
    }

    /// The terrain pass's targets this frame, in `TARGETS` order.
    pub fn targets(&self) -> [&wgpu::TextureView; 3] {
        [&self.direct, &self.albedo, &self.gbuf[(self.frame % 2) as usize]]
    }

    /// The frame number for the bounce rays' seed.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Drops the history and the rays' seed: the next frame starts both anew. A shot does so once the world has
    /// loaded, so what it averages is the loaded world's light alone, however long loading took.
    pub fn drop_history(&mut self) {
        self.prev = None;
        self.last = None;
        self.cloud_was = None;
        self.mirrored = None;
        // and the seed with it: the frames it averages get the same rays however many frames loading took
        self.frame = 0;
    }

    /// After the terrain pass: trace, gather over frames, smooth. `cam` is the camera in frame `cf`'s
    /// coordinates; a change of frame or a jump drops the history. `still` averages without a limit.
    /// `stamp(enc, k)` writes the timer after the trace (0) and after `temporal` (1) (ADR 0025).
    pub fn record(&mut self, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, vp: Mat4, cam: DVec3, cf: usize, still: bool, movers: &[Mover], jit: [f32; 2], tune: (bool, [f32; 4], [f32; 4], [f32; 4]), clouds: [[f32; 4]; 9], atmo: [[f32; 4]; 2], stamp: &mut dyn FnMut(&mut wgpu::CommandEncoder, usize)) {
        let p = (self.frame % 2) as usize;
        let (prev_vp, delta, reset) = match self.prev {
            Some((pvp, pcam, pcf)) if pcf == cf && (cam - pcam).length() < 20.0 => (pvp, (cam - pcam).as_vec3(), 0.0),
            _ => (vp, glam::Vec3::ZERO, 1.0),
        };
        // (taken: the next frame's only if this one draws its clouds, `clouds_half`)
        let now = CloudView { vp, cam, cf, sky: clouds };
        self.cloud_now = Some(now);
        let (cl_vp, cl_move) = match self.cloud_was.take().and_then(|o| Some((o.vp, now.since(&o)?))) {
            Some((v, d)) => (v, [d.x, d.y, d.z, 0.0]),
            None => (vp, [0.0, 0.0, 0.0, 1.0]),
        };
        let (was_vp, was_move, was_jit) = match self.last.replace((vp, cam, cf, jit)) {
            Some((v, c, f, j)) if f == cf && (cam - c).length() < 20.0 => (v, (cam - c).as_vec3().extend(0.0).to_array(), j),
            _ => (vp, [0.0, 0.0, 0.0, 1.0], jit),
        };
        let cap = if still { HISTORY_STILL } else { HISTORY };
        let mover_rows = mover_rows(movers, &self.movers, cam);
        self.movers = movers.iter().map(|m| (m.key, (m.feet, m.fwd))).collect();
        // the view ray is affine across the screen: three vectors give every pixel's (post.wgsl point_at)
        let inv = vp.inverse();
        let ray = |x: f32, y: f32| {
            let w = inv * glam::Vec4::new(x * 2.0 - 1.0, 1.0 - y * 2.0, 1.0, 1.0);
            w.truncate() / w.w
        };
        let r0 = ray(0.0, 0.0);
        let col = |v: glam::Vec3| [v.x, v.y, v.z, 0.0];
        let rays = [col(r0), col(ray(1.0, 0.0) - r0), col(ray(0.0, 1.0) - r0), [0.0; 4]];
        for (i, u) in self.ubufs.iter().enumerate() {
            let step = if i == 0 { 0 } else { 1 << (i - 1) };
            let post = Post {
                prev_vp: prev_vp.to_cols_array_2d(),
                rays,
                delta: [delta.x, delta.y, delta.z, reset],
                cfg: [cap, step, self.frame as u32, !tune.0 as u32],
                tune: tune.1,
                air: tune.2,
                amb: tune.3,
                clouds,
                atmo,
                cl_vp: cl_vp.to_cols_array_2d(),
                cl_move,
                movers: mover_rows,
                was_vp: was_vp.to_cols_array_2d(),
                was_move,
                jit: [jit[0], jit[1], was_jit[0], was_jit[1]],
            };
            queue.write_buffer(u, 0, bytemuck::bytes_of(&post));
        }
        if !tune.0 {
            // the bounce light is off (the settings): no rays, no smoothing; the composite fills in flat
            stamp(enc, 0);
            stamp(enc, 1);
            self.prev = None;
            self.frame += 1;
            return;
        }
        let groups = (self.size.0.div_ceil(16), self.size.1.div_ceil(16));
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("gi"), timestamp_writes: None });
        cp.set_pipeline(&self.trace);
        cp.set_bind_group(0, &self.trace0, &[]);
        cp.set_bind_group(1, &self.trace1[p], &[]);
        cp.dispatch_workgroups(self.size.0.div_ceil(16), self.size.1.div_ceil(16), 1);
        drop(cp);
        stamp(enc, 0);
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("temporal"), timestamp_writes: None });
        cp.set_pipeline(&self.temporal);
        cp.set_bind_group(0, &self.passes[p][0], &[]);
        cp.dispatch_workgroups(groups.0, groups.1, 1);
        drop(cp);
        stamp(enc, 1);
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("atrous"), timestamp_writes: None });
        cp.set_pipeline(&self.atrous);
        for g in &self.passes[p][1..] {
            cp.set_bind_group(0, g, &[]);
            cp.dispatch_workgroups(groups.0, groups.1, 1);
        }
        drop(cp);
        self.prev = Some((vp, cam, cf));
        self.frame += 1;
    }

    /// The pass that rebuilds the picture over frames, for the targets `up` made (after `new`; none without them).
    pub fn set_rebuild(&mut self, device: &wgpu::Device, up: Option<&crate::upscale::Upscale>, cache: Option<&wgpu::PipelineCache>) {
        self.rebuild = up.and_then(|u| u.grown.as_ref().map(|g| (u, g))).map(|(up, grown)| {
            let head = include_str!("post.wgsl").split_once("// ---- end of the movers").unwrap().0;
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("rebuild"), source: wgpu::ShaderSource::Wgsl(format!("{head}{}", include_str!("rebuild.wgsl")).into()) });
            let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("rebuild"),
                layout: None,
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_rebuild"), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_rebuild"), targets: &[Some(crate::upscale::GROWN.into())], compilation_options: Default::default() }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache,
            });
            let samp = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
            fn view(v: &wgpu::TextureView) -> wgpu::BindingResource<'_> {
                wgpu::BindingResource::TextureView(v)
            }
            let groups = [0usize, 1].map(|p| {
                let group = |k, entries: &[wgpu::BindGroupEntry]| device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("rebuild"), layout: &pipe.get_bind_group_layout(k), entries });
                [
                    group(0, &[wgpu::BindGroupEntry { binding: 0, resource: self.ubufs[0].as_entire_binding() }, wgpu::BindGroupEntry { binding: 2, resource: view(&self.gbuf[p]) }, wgpu::BindGroupEntry { binding: 3, resource: view(&self.gbuf[1 - p]) }]),
                    group(1, &[wgpu::BindGroupEntry { binding: 0, resource: view(&up.scene) }, wgpu::BindGroupEntry { binding: 1, resource: view(&grown[1 - p]) }, wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&samp) }]),
                ]
            });
            Rebuild { pipe, groups, to: grown.clone() }
        });
        self.last = None;
    }

    /// The scene into the window-sized picture (`Upscale::grown`), after everything drawn in the scene and after `record`;
    /// which of the two it is in, for `Upscale::record`.
    pub fn rebuild(&self, enc: &mut wgpu::CommandEncoder) -> usize {
        // record() has counted this frame already
        let p = ((self.frame + 1) % 2) as usize;
        if let Some(r) = &self.rebuild {
            let ops = wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store };
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("rebuild"), color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &r.to[p], depth_slice: None, resolve_target: None, ops })], ..Default::default() });
            rp.set_pipeline(&r.pipe);
            rp.set_bind_group(0, &r.groups[p][0], &[]);
            rp.set_bind_group(1, &r.groups[p][1], &[]);
            rp.draw(0..3, 0..1);
        }
        p
    }

    /// The composite of direct and bounce light, before the screen's pass (after `record`); `composite` copies it on.
    pub fn composite_pass(&self, enc: &mut wgpu::CommandEncoder) {
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("composite"), timestamp_writes: None });
        cp.set_pipeline(&self.composite_cs);
        // record() has counted this frame already
        cp.set_bind_group(0, &self.comp[((self.frame + 1) % 2) as usize], &[]);
        cp.set_bind_group(1, &self.comp_w, &[]);
        cp.dispatch_workgroups(self.size.0.div_ceil(16), self.size.1.div_ceil(16), 1);
    }

    /// The bounce light onto the screen, under the water and the overlays: `composite_pass`'s colour.
    pub fn composite<'a>(&'a self, rp: &mut wgpu::RenderPass<'a>) {
        rp.set_pipeline(&self.composite);
        rp.set_bind_group(0, &self.comp[((self.frame + 1) % 2) as usize], &[]);
        rp.set_bind_group(1, &self.comp_r, &[]);
        rp.draw(0..3, 0..1);
    }

    /// The clouds over the screen, after the water or, from under them, before it (ADR 0076, 0400); none when the frame has none (`Post::clouds`).
    /// `half`: the upsample of `clouds_half`'s march (ADR 0206) instead of a march per pixel (`clouds_res=full`).
    pub fn clouds(&self, rp: &mut wgpu::RenderPass, half: bool) {
        rp.set_pipeline(if half { &self.clouds_up } else { &self.clouds });
        rp.set_bind_group(0, &self.comp[((self.frame + 1) % 2) as usize], &[]);
        if half {
            rp.set_bind_group(1, &self.cloud_up[((self.frame + 1) % 2) as usize], &[]);
        }
        rp.draw(0..3, 0..1);
    }

    /// The half-resolution clouds' depth where they will hide all behind them, before the water that `clouds` goes over.
    pub fn clouds_hide(&self, rp: &mut wgpu::RenderPass) {
        let p = ((self.frame + 1) % 2) as usize;
        rp.set_pipeline(&self.clouds_hide);
        rp.set_bind_group(0, &self.comp[p], &[]);
        rp.set_bind_group(1, &self.cloud_up[p], &[]);
        rp.draw(0..3, 0..1);
    }

    /// The volumetric fog's march (ADR 0275) after `record`, with `fog`'s numbers (`FogU` in shader.wgsl) and the
    /// terrain's bind group (`Gpu::bind`).
    pub fn fog_march(&self, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, fog: [[f32; 4]; 3], main: &wgpu::BindGroup) {
        queue.write_buffer(&self.fog_u, 0, bytemuck::cast_slice(&fog));
        // record() has counted this frame already: the G-buffer the terrain pass just wrote
        let p = ((self.frame + 1) % 2) as usize;
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("fog"), timestamp_writes: None });
        cp.set_pipeline(&self.fog);
        cp.set_bind_group(0, main, &[]);
        cp.set_bind_group(1, &self.fog1[p], &[]);
        cp.dispatch_workgroups(self.size.0.div_ceil(2).div_ceil(8), self.size.1.div_ceil(2).div_ceil(8), 1);
    }

    /// The fog over the screen, after the water and glass and before the clouds.
    pub fn fog_up<'a>(&'a self, rp: &mut wgpu::RenderPass<'a>) {
        rp.set_pipeline(&self.fog_up);
        rp.set_bind_group(0, &self.comp[((self.frame + 1) % 2) as usize], &[]);
        rp.set_bind_group(1, &self.fog_up1, &[]);
        rp.draw(0..3, 0..1);
    }

    /// The light of the billows of gas `puffs` of the effects' buffer and their shadows on the direct light, after the
    /// G-buffer's passes and before `record` (group 0 the terrain's, `main`). `fog`: `fog_march`'s numbers if it runs this
    /// frame, `air` the flat air's colour and density (`Post::air`), `flash` a lightning's light.
    pub fn gas_lit(&self, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, main: &wgpu::BindGroup, fog: Option<[[f32; 4]; 3]>, air: [f32; 4], flash: f32, puffs: std::ops::Range<u32>) {
        // (no fog: no density; the scale heights are divided by)
        let mut u = [[0.0; 4]; 5];
        u[..3].copy_from_slice(&fog.unwrap_or([[0.0, 1.0, 0.0, 1.0], [0.0; 4], [0.0; 4]]));
        u[2][3] = flash;
        u[3] = air;
        u[4] = [f32::from_bits(puffs.start), f32::from_bits(puffs.end - puffs.start), 0.0, 0.0];
        queue.write_buffer(&self.fog_u, 0, bytemuck::cast_slice(&u));
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("gas light"), timestamp_writes: None });
        cp.set_pipeline(&self.gas_light);
        cp.set_bind_group(0, main, &[]);
        cp.set_bind_group(1, &self.gas_light1, &[]);
        cp.dispatch_workgroups((puffs.end - puffs.start).div_ceil(PUFF_GROUP), 1, 1);
        drop(cp);
        // (before `record` counts the frame)
        let p = (self.frame % 2) as usize;
        let mut pass = |label, view, load, pipe, group: &wgpu::BindGroup, v, n| {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(pipe);
            rp.set_bind_group(0, main, &[]);
            rp.set_bind_group(1, group, &[]);
            rp.draw(0..v, n);
        };
        pass("gas shade", &self.dim, wgpu::LoadOp::Clear(wgpu::Color::WHITE), &self.gas_shade, &self.gas1[p], 36, puffs);
        pass("gas dim", &self.direct, wgpu::LoadOp::Load, &self.gas_dim, &self.dim1[p], 3, 0..1);
    }

    /// The target of the nearest water and glass (`Gpu::veil_pipelines`), for a frame with gas.
    pub fn veil(&self) -> &wgpu::TextureView {
        &self.veil
    }

    /// The billows of gas `puffs`, far to near, over the screen (group 0 the terrain's), after `gas_lit` and the veil:
    /// what of them is `behind` the nearest water or glass, or what is before it.
    pub fn gas<'a>(&'a self, rp: &mut wgpu::RenderPass<'a>, behind: bool, puffs: std::ops::Range<u32>) {
        rp.set_pipeline(if behind { &self.gas_behind } else { &self.gas });
        rp.set_bind_group(1, &self.gas1[((self.frame + 1) % 2) as usize], &[]);
        rp.draw(0..4, puffs);
    }

    /// The clouds' map for the water's mirror, before the screen's pass and after `record`, in frames that show water: a
    /// strip of it, or all of it when the last frame's is missing or shows other clouds.
    pub fn clouds_mirror(&mut self, enc: &mut wgpu::CommandEncoder) {
        let Some(now) = self.cloud_now else { return };
        let all = Mirrored::all(&self.mirrored, self.frame, &now);
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clouds-mirror"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.mirror, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(&self.clouds_mirror);
        rp.set_bind_group(0, &self.comp[((self.frame + 1) % 2) as usize], &[]);
        if !all {
            let h = crate::gpu::CL_MIRROR / STRIPS as u32;
            rp.set_scissor_rect(0, (self.frame % STRIPS) as u32 * h, crate::gpu::CL_MIRROR, h);
        }
        rp.draw(0..3, 0..1);
        drop(rp);
        let whole = self.mirrored.filter(|_| !all).map_or(self.frame, |m| m.whole);
        self.mirrored = Some(Mirrored { frame: self.frame, view: now, whole });
    }

    /// The clouds at half resolution, in passes of their own before the screen's (ADR 0206); after `record`. One in four
    /// of its pixels is marched and the rest taken from the last frame's picture; `every`: all of them marched.
    pub fn clouds_half(&mut self, enc: &mut wgpu::CommandEncoder, every: bool) {
        let p = ((self.frame + 1) % 2) as usize;
        let pass = |enc: &mut wgpu::CommandEncoder, to: &[wgpu::TextureView; 3], pipe, join: bool| {
            let target = |view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } });
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clouds-half"),
                color_attachments: &to.each_ref().map(target),
                depth_stencil_attachment: join.then(|| wgpu::RenderPassDepthStencilAttachment { view: &self.cloud_left, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(pipe);
            rp.set_bind_group(0, &self.comp[p], &[]);
            if join {
                rp.set_bind_group(1, &self.cloud_join[p], &[]);
            }
            rp.draw(0..3, 0..1);
            if join {
                rp.set_pipeline(&self.clouds_left);
                rp.draw(0..3, 0..1);
            }
        };
        if every {
            pass(enc, &self.cloud_half[p], &self.clouds_half, false);
        } else {
            pass(enc, &self.cloud_part, &self.clouds_part, false);
            pass(enc, &self.cloud_half[p], &self.clouds_join, true);
        }
        self.cloud_was = self.cloud_now;
    }
}

#[cfg(test)]
mod tests {
    use super::{CloudView, Mirrored, PUFF_BYTES, PUFF_GROUP, STRIPS};
    use glam::DVec3;
    use wgpu::util::DeviceExt;

    /// shader.wgsl's free part that finds a pixel's texel (ADR 0108), with a kernel round it whose `body` reads
    /// `cases[id.x]` (a vec4f) and writes `outs[id.x]`; None, with the reason printed, on a PC without a Vulkan GPU.
    fn texels_on_gpu(cases: &[[f32; 4]], gr: [f32; 5], body: &str) -> Option<Vec<[f32; 4]>> {
        let src = include_str!("shader_light.wgsl");
        let (a, b) = (src.find("// ---- the light's texels").unwrap(), src.find("// ---- end of the light's texels").unwrap());
        let post = include_str!("post.wgsl");
        let (c, d) = (post.find("// ---- the movers").unwrap(), post.find("// ---- end of the movers").unwrap());
        let wgsl = format!(
            "{}\n{}\n@group(0) @binding(0) var<storage, read> cases: array<vec4f>;\n@group(0) @binding(1) var<storage, read_write> outs: array<vec4f>;\n\
             @compute @workgroup_size(1) fn main(@builtin(global_invocation_id) id: vec3u) {{\n\
             let gr = TxGrid({:?}, {:?}, {:?}, {:?}, {:?});\n let c = cases[id.x];\n{body}\n\
             if (c.w > 1e30) {{ outs[id.x] = textureLoad(warp_t, vec2i(0), 0); }}\n}}",
            &src[a..b],
            &post[c..d],
            gr[0],
            gr[1],
            gr[2],
            gr[3],
            gr[4]
        );
        let mut idesc = wgpu::InstanceDescriptor::new_without_display_handle();
        idesc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(idesc);
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            eprintln!("skipped: no Vulkan GPU to run the shader's texels on");
            return None;
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(wgsl.into()) });
        let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(cases), usage: wgpu::BufferUsages::STORAGE });
        let size = (cases.len() * 16) as u64;
        let out = device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: input.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: out.as_entire_binding() },
                // (every run binds the warp's table: the body above reads it, so the layout has it, ADR 0131)
                wgpu::BindGroupEntry { binding: 18, resource: wgpu::BindingResource::TextureView(&crate::gpu::warp_view(&device, &queue)) },
            ],
        });
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut cp = enc.begin_compute_pass(&Default::default());
            cp.set_pipeline(&pipe);
            cp.set_bind_group(0, &bind, &[]);
            cp.dispatch_workgroups(cases.len() as u32, 1, 1);
        }
        enc.copy_buffer_to_buffer(&out, 0, &read, 0, size);
        queue.submit([enc.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let v = bytemuck::cast_slice::<u8, [f32; 4]>(&read.slice(..).get_mapped_range().unwrap()[..]).to_vec();
        Some(v)
    }

    /// A point on a walking, turning body is found where that same point was last frame; the ground under it and what
    /// stands beside it stay where they are.
    #[test]
    fn a_moving_bodys_light_goes_along_with_it() {
        let cam = DVec3::new(3.0, 4000.0, -2.0);
        let (up, was, now) = (DVec3::Y, DVec3::new(5.0, 3999.0, 1.0), DVec3::new(5.3, 3999.1, 1.2));
        let turned = |a: f64| glam::DQuat::from_axis_angle(up, a);
        let body = |id, feet, a| super::Mover { key: (true, id), feet, up, fwd: turned(a) * DVec3::Z, radius: 0.6, height: 1.9 };
        let seen = [((true, 7), (was, turned(0.4) * DVec3::Z))].into_iter().collect();
        // (a farther one first, and one not seen last frame)
        let rows = super::mover_rows(&[body(9, now, 0.0), body(7, now, 1.1)], &seen, cam);
        assert_eq!(rows[1], [[0.0; 4]; 3], "the one not seen before has no row");
        let on = DVec3::new(0.2, 1.2, 0.3);
        let points = [now + turned(1.1) * on, now + DVec3::new(0.1, 0.0, 0.1), now + DVec3::new(0.9, 1.0, 0.0)];
        let cases: Vec<[f32; 4]> = points.iter().map(|p| (*p - cam).as_vec3().extend(0.0).to_array()).collect();
        let m = rows[0].map(|r| format!("vec4f({:?}, {:?}, {:?}, {:?})", r[0], r[1], r[2], r[3])).join(", ");
        let Some(out) = texels_on_gpu(&cases, [1.0, 1.0, 1.0, 1.0, 0.0], &format!(" outs[id.x] = moved(c.xyz, mat3x4f({m}));")) else { return };
        let want = (was + turned(0.4) * on - cam).as_vec3();
        assert!(out[0][3] == 1.0 && glam::Vec3::from_slice(&out[0][..3]).distance(want) < 1e-3, "{:?} for {want}", out[0]);
        assert_eq!([&out[1], &out[2]].map(|o| o[3]), [0.0; 2], "the ground and a wall beside it");
    }

    /// atmo.wgsl's `atmo_ray` on the GPU per case (o and tmax, d, s and the sea radius): its light and what it lets
    /// through; None on a PC without a Vulkan GPU.
    fn atmo_on_gpu(cases: &[[[f32; 4]; 3]]) -> Option<Vec<[[f32; 4]; 2]>> {
        let wgsl = format!(
            "{}\n@group(0) @binding(0) var<storage, read> cases: array<array<vec4f, 3>>;\n@group(0) @binding(1) var<storage, read_write> outs: array<array<vec4f, 2>>;\n\
             @compute @workgroup_size(1) fn main(@builtin(global_invocation_id) id: vec3u) {{\n\
             let c = cases[id.x];\n let a = atmo_ray(c[0].xyz, normalize(c[1].xyz), c[0].w, normalize(c[2].xyz), vec3f(0.65, 0.63, 0.585), c[2].w);\n\
             outs[id.x] = array<vec4f, 2>(vec4f(a.light, 0.0), vec4f(a.trans, 0.0));\n}}",
            include_str!("atmo.wgsl")
        );
        let mut idesc = wgpu::InstanceDescriptor::new_without_display_handle();
        idesc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(idesc);
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            eprintln!("skipped: no Vulkan GPU to run the air on");
            return None;
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(wgsl.into()) });
        let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: None, layout: None, module: &module, entry_point: Some("main"), compilation_options: Default::default(), cache: None });
        let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(cases), usage: wgpu::BufferUsages::STORAGE });
        let size = (cases.len() * 32) as u64;
        let out = device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipe.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: input.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: out.as_entire_binding() }],
        });
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut cp = enc.begin_compute_pass(&Default::default());
            cp.set_pipeline(&pipe);
            cp.set_bind_group(0, &bind, &[]);
            cp.dispatch_workgroups(cases.len() as u32, 1, 1);
        }
        enc.copy_buffer_to_buffer(&out, 0, &read, 0, size);
        queue.submit([enc.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let v = bytemuck::cast_slice::<u8, [[f32; 4]; 2]>(&read.slice(..).get_mapped_range().unwrap()[..]).to_vec();
        Some(v)
    }

    /// The scattered air (ADR 0342) on the 4 km planet: a blue zenith at noon near the old sky's, a horizon lighter
    /// than the zenith, far ground dimmer and bluer with distance, a red low sun, a lit rim round the planet from
    /// orbit that thins upwards, and nothing at all for a ray that misses the air.
    #[test]
    fn the_air_scatters_as_air_does() {
        let rg = 3911.0f32;
        let v = |x: f32, y: f32, z: f32, w: f32| [x, y, z, w];
        let sun = |el: f32| v(el.to_radians().cos(), 0.0, el.to_radians().sin(), rg);
        let eye = v(0.0, 0.0, rg + 2.0, 1e9);
        let ground = |dist: f32| [v(0.0, 0.0, rg + 40.0, dist), v(0.0, 1.0, 0.0, 0.0), sun(70.0)];
        let far = v(0.0, -20000.0, 0.0, 1e9);
        let cases = [
            [eye, v(0.0, 0.0, 1.0, 0.0), sun(70.0)],          // 0 the zenith at noon
            [eye, v(-1.0, 0.0, 0.02, 0.0), sun(70.0)],        // 1 the horizon at noon
            ground(100.0),                                     // 2 ground 100 m away
            ground(1000.0),                                    // 3 ground 1 km away
            [eye, v(1.0, 0.0, 0.02, 0.0), sun(1.0)],          // 4 the horizon under a setting sun
            [eye, v(1.0, 0.0, 0.02, 0.0), sun(70.0)],         // 5 the same at noon
            [far, v(0.0, 20000.0, rg + 200.0, 0.0), sun(20.0)], // 6 from orbit, just over the limb
            [far, v(0.0, 20000.0, rg + 1300.0, 0.0), sun(20.0)], // 7 high over it
            [far, v(0.0, 20000.0, rg + 3000.0, 0.0), sun(20.0)], // 8 past the air
            [eye, v(1.0, 0.0, 0.02, 0.0), sun(-89.99)],        // 9 midnight, the sun at the nadir
            [v(0.0, 0.0, rg - 200.0, 1500.0), v(0.0, 1.0, 0.002, 0.0), sun(70.0)], // 10 a dried sea's floor, land just over the level
            [v(0.0, 0.0, rg + 40.0, 1e9), v(0.0, 1.0, 0.0, 0.0), sun(70.0)], // 11 the sky the way case 3's ground lies
            ground(300.0),                                     // 12 ground 300 m away
            [v(0.0, 0.0, rg + 2.0, 1450.0), v(0.0, 0.0, 1.0, 0.0), sun(70.0)], // 13 a cloud overhead, just under the air's top
            // 14, 15 land 400 m off from 150 m up, a ray just over the sea's horizon (16 degrees down there) and one just under
            [v(0.0, 0.0, rg + 150.0, 400.0), v(0.0, 15.5f32.to_radians().cos(), -15.5f32.to_radians().sin(), 0.0), sun(70.0)],
            [v(0.0, 0.0, rg + 150.0, 400.0), v(0.0, 16.3f32.to_radians().cos(), -16.3f32.to_radians().sin(), 0.0), sun(70.0)],
            [v(0.0, 0.0, rg - 200.0, 1500.0), v(0.0, 1.0, -0.002, 0.0), sun(70.0)], // 16 land just under case 10's
        ];
        let Some(o) = atmo_on_gpu(&cases) else { return };
        let (l, t) = (|i: usize| glam::Vec3::from_slice(&o[i][0][..3]), |i: usize| glam::Vec3::from_slice(&o[i][1][..3]));
        let zen = l(0);
        assert!(zen.z > zen.y && zen.y > zen.x, "a blue zenith: {zen}");
        assert!((zen - glam::Vec3::new(0.45, 0.65, 0.95)).abs().max_element() < 0.15, "the zenith near the old sky: {zen}");
        assert!(l(1).element_sum() > zen.element_sum(), "a horizon lighter than the zenith: {} {zen}", l(1));
        assert!(t(3).max_element() < t(2).min_element() && t(3).z < t(3).x, "far ground dimmer, its blue lost first: {} {}", t(2), t(3));
        assert!(l(3).element_sum() > 2.0 * l(2).element_sum() && l(3).z > l(3).x, "more air light far, blue: {} {}", l(2), l(3));
        assert!(t(2).min_element() > 0.9, "ground 100 m off barely touched: {}", t(2));
        assert!(l(4).x > 1.3 * l(4).z && l(5).z > l(5).x, "a setting sun's sky red towards it, blue at noon: {} {}", l(4), l(5));
        assert!(l(6).element_sum() > 2.0 * l(7).element_sum() && l(7).element_sum() > 0.01, "a rim thinning upwards: {} {}", l(6), l(7));
        assert!(l(8) == glam::Vec3::ZERO && t(8) == glam::Vec3::ONE, "nothing past the air: {} {}", l(8), t(8));
        assert!(l(9).is_finite() && t(9).is_finite() && l(9).max_element() < 0.05, "a dark finite sky at midnight: {} {}", l(9), t(9));
        // (it had no air under the level: the haze ended in a line across a dried sea's floor, 2026-12-09)
        assert!(l(10).min_element() > 0.0 && (l(10) - l(16)).abs().max_element() < 0.02 * l(10).max_element(), "no line at the eye's level under the sea's: {} {}", l(10), l(16));
        // Air before land: the light the unbroken ray would give, as much as the land gathers, dimmer. On the short
        // path alone, 300 m of air was half again as blue as red, a wash over every hill view (2026-12-02: "make the
        // blue less intense").
        let (near, mid) = (l(12) / l(11), l(3) / l(11));
        assert!(near.max_element() < 1.2 * near.min_element() && near.max_element() < 0.25, "300 m of air is a like share of each of the sky's colours: {near}");
        assert!(mid.min_element() > 2.0 * near.max_element() && mid.max_element() < 0.8 && mid.z < 1.5 * mid.x, "1 km a larger one, the blue ahead: {mid}");
        // what ends a ray near the air's far side has nearly all the sky's light before it
        assert!(((l(13) - zen) / zen).abs().max_element() < 0.1, "a cloud under the air's top {} against the zenith {zen}", l(13));
        // and no seam where a ray stops meeting the sea: the unbroken ray goes on through its sphere
        assert!(((l(14) - l(15)) / l(15)).abs().max_element() < 0.05 && l(15).z > 0.01, "over the sea's horizon {} and under it {}", l(14), l(15));
    }

    /// Per eye at `o` (and the sea radius in w), the sun towards `s`: the air's table built as the frame builds it
    /// (gpu.rs `AirTable`), then per ray (direction and tmax) `atmo_ray`'s light and through, and `atmo_look`'s
    /// from the table; None on a PC without a Vulkan GPU. One device for every eye: a device a call, twelve of them
    /// while the suite's other GPU tests made theirs, crashed the test binary under the gate's load (4 runs in 6).
    fn air_table_on_gpu(eyes: &[([f32; 4], [f32; 3])], rays: &[[f32; 4]]) -> Option<Vec<Vec<[[f32; 4]; 4]>>> {
        let wgsl = format!(
            "{}\n@group(0) @binding(0) var<storage, read> rays: array<vec4f>;\n@group(0) @binding(1) var<storage, read_write> outs: array<array<vec4f, 4>>;\n\
             @group(0) @binding(2) var air_l: texture_3d<f32>;\n@group(0) @binding(3) var air_o: texture_3d<f32>;\n@group(0) @binding(4) var air_s: sampler;\n\
             @group(0) @binding(5) var<uniform> eye: array<vec4f, 2>;\n\
             @compute @workgroup_size(1) fn main(@builtin(global_invocation_id) id: vec3u) {{\n\
             let r = rays[id.x];\n let sun = vec3f(0.65, 0.63, 0.585);\n\
             let a = atmo_ray(eye[0].xyz, normalize(r.xyz), r.w, normalize(eye[1].xyz), sun, eye[0].w);\n\
             let b = atmo_look(air_l, air_o, air_s, eye[0].xyz, normalize(r.xyz), r.w, normalize(eye[1].xyz), sun, eye[0].w);\n\
             outs[id.x] = array<vec4f, 4>(vec4f(a.light, 0.0), vec4f(a.trans, 0.0), vec4f(b.light, 0.0), vec4f(b.trans, 0.0));\n}}",
            include_str!("atmo.wgsl")
        );
        let mut idesc = wgpu::InstanceDescriptor::new_without_display_handle();
        idesc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(idesc);
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            eprintln!("skipped: no Vulkan GPU to run the air on");
            return None;
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let table = crate::gpu::AirTable::new(&device, None);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(wgsl.into()) });
        let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: None, layout: None, module: &module, entry_point: Some("main"), compilation_options: Default::default(), cache: None });
        let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(rays), usage: wgpu::BufferUsages::STORAGE });
        let eye = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 32, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let size = (rays.len() * 64) as u64;
        let out = device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: input.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: out.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&table.light) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&table.depth) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&table.samp) },
                wgpu::BindGroupEntry { binding: 5, resource: eye.as_entire_binding() },
            ],
        });
        let mut all = Vec::new();
        for &(o, s) in eyes {
            // (a submit an eye: the table and the eye's numbers are each written once before it)
            queue.write_buffer(&eye, 0, bytemuck::cast_slice(&[o, [s[0], s[1], s[2], 0.0]]));
            let mut enc = device.create_command_encoder(&Default::default());
            table.record(&queue, &mut enc, [o[0], o[1], o[2]], s, o[3]);
            {
                let mut cp = enc.begin_compute_pass(&Default::default());
                cp.set_pipeline(&pipe);
                cp.set_bind_group(0, &bind, &[]);
                cp.dispatch_workgroups(rays.len() as u32, 1, 1);
            }
            enc.copy_buffer_to_buffer(&out, 0, &read, 0, size);
            queue.submit([enc.finish()]);
            read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            all.push(bytemuck::cast_slice::<u8, [[f32; 4]; 4]>(&read.slice(..).get_mapped_range().unwrap()[..]).to_vec());
            read.unmap();
        }
        Some(all)
    }

    /// The frame reads the air from its table (gpu.rs `AirTable`: 5.3 -> 4.0 ms of GPU), held to the march it replaces:
    /// from ground, hill, air's top and orbit, under high, low and set suns, for rays all round, the march's light but
    /// for rays the table's texels blur across an edge.
    #[test]
    fn the_air_table_reads_as_the_march() {
        let rg = 3911.0f32;
        // a fixed scatter of directions and ends: a small LCG, rays all round and 1 in 3 unbroken
        let mut seed = 12345u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let rays: Vec<[f32; 4]> = (0..3000)
            .map(|k| {
                let (z, a) = (rnd() * 2.0 - 1.0, rnd() * std::f32::consts::TAU);
                let r = (1.0 - z * z).sqrt();
                [r * a.cos(), r * a.sin(), z, if k % 3 == 0 { 1e9 } else { 30.0 * 400.0f32.powf(rnd()) }]
            })
            .collect();
        let eyes: Vec<([f32; 4], [f32; 3])> = [2.0f32, 150.0, 1400.0, 20000.0]
            .iter()
            .flat_map(|&h| {
                [70.0f32, 8.0, -4.0].map(|el| {
                    // (the eye off the sun's plane: its up not along an axis)
                    let up = glam::Vec3::new(0.3, -0.2, 1.0).normalize() * (rg + h);
                    ([up.x, up.y, up.z, rg], [el.to_radians().cos(), 0.0, el.to_radians().sin()])
                })
            })
            .collect();
        let Some(outs) = air_table_on_gpu(&eyes, &rays) else { return };
        let (mut n, mut close, mut worst) = (0, 0, 0.0f32);
        for c in outs.iter().flatten() {
            let (la, ta, lb, tb) = (glam::Vec3::from_slice(&c[0][..3]), glam::Vec3::from_slice(&c[1][..3]), glam::Vec3::from_slice(&c[2][..3]), glam::Vec3::from_slice(&c[3][..3]));
            let e = (la - lb).abs().max_element().max((ta - tb).abs().max_element());
            assert!(e.is_finite(), "a table read is not a number: {lb} {tb}");
            n += 1;
            close += (e < 0.02) as u32;
            worst = worst.max(e);
        }
        eprintln!("{close} of {n} reads within 0.02 of the march, the worst {worst}");
        assert!(close as f32 > 0.999 * n as f32, "only {close} of {n} reads within 0.02 of the march (worst {worst})");
        assert!(worst < 0.05, "a read {worst} off the march");
    }

    const SNAP: &str = " let at = tx_grid_of(c.xyz, gr);\n let gs = tx_snap(at.g, u32(c.w), 16.0);\n \
                        outs[id.x] = vec4f(tx_point(at.face, gs, gr), bitcast<f32>(tx_seed(at.face, gs, u32(c.w), 16.0).x));";

    /// Every pixel of a texel takes its light at the texel's middle; the next texel's is a texel away (ADR 0108, bug
    /// 2026-11-14_01-59-35): on every cube face of the 4 km planet, for all six ways a face looks, found on the GPU
    /// from the body-frame point as `gi_trace` does; the seed `tx_seed` gives is checked too (bug 2026-11-25_19-49-02).
    #[test]
    fn the_light_is_one_a_texel() {
        // the 4 km planet's grid (frame.rs `Body`): 6144 columns a face edge, a layer about a metre at the sea
        let (n, r0) = (6144.0f64, 3800.0f64);
        let lnq = (1.0 + 1.0 / r0).ln();
        let (theta, half) = (std::f64::consts::FRAC_PI_2 / n, n * 0.5);
        // frame_at's axes
        let ax = |f: usize| {
            let e = [DVec3::X, DVec3::Y, DVec3::Z];
            (e[f / 2] * if f % 2 == 1 { -1.0 } else { 1.0 }, e[[1, 2, 2, 0, 0, 1][f]], e[[2, 1, 0, 2, 1, 0][f]])
        };
        let point = |f: usize, g: DVec3| {
            let (nn, s, t) = ax(f);
            (nn + s * ((g.x - half) * theta).tan() + t * ((g.y - half) * theta).tan()).normalize() * r0 * (g.z * lnq).exp()
        };
        let (mut cases, mut want) = (Vec::new(), Vec::new());
        for f in 0..6 {
            for dir in 0..6usize {
                let axis = dir / 2;
                // a block face on its cell's low or high side, some way across the cube face; texel (5, 11) of it at
                // three points inside, then its neighbours along the face's two axes
                let g0 = DVec3::new(1234.0, 4321.0, 260.0) + DVec3::splat((dir % 2) as f64);
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let at = |du: f64, dv: f64| {
                    let mut g = g0;
                    g[u] += du / 16.0;
                    g[v] += dv / 16.0;
                    g
                };
                for (du, dv) in [(5.1, 11.1), (5.9, 11.85), (5.5, 11.3), (6.2, 11.5), (5.5, 12.4)] {
                    let p = point(f, at(du, dv));
                    cases.push([p.x as f32, p.y as f32, p.z as f32, axis as f32]);
                }
                want.extend([(5.5, 11.5), (5.5, 11.5), (5.5, 11.5), (6.5, 11.5), (5.5, 12.5)].map(|(du, dv)| point(f, at(du, dv))));
            }
        }
        // and one a hair from a cube face's edge, where the faces' grids meet
        let p = point(0, DVec3::new(n - 0.03, 3000.3, 260.0));
        cases.push([p.x as f32, p.y as f32, p.z as f32, 2.0]);
        let Some(out) = texels_on_gpu(&cases, [theta as f32, half as f32, r0 as f32, lnq as f32, 0.0], SNAP) else { return };
        let off = (DVec3::new(out[180][0] as f64, out[180][1] as f64, out[180][2] as f64) - point(0, DVec3::new(n - 0.5 / 16.0, 3000.28125, 260.0))).length();
        assert!(off < 0.003, "by a cube face's edge: lit {off:.4} m from its texel's middle");
        for k in 0..36 {
            let o = &out[k * 5..k * 5 + 5];
            let p = |i: usize| DVec3::new(o[i][0] as f64, o[i][1] as f64, o[i][2] as f64);
            let seed = |i: usize| o[i][3].to_bits();
            let case = format!("cube face {}, block face {}", k / 6, k % 6);
            for i in 0..5 {
                // (f32 at 4 km: half a millimetre a step)
                let off = (p(i) - want[k * 5 + i]).length();
                assert!(off < 0.003, "{case}: point {i} lit {off:.4} m from its texel's middle");
            }
            assert!(seed(1) == seed(0) && seed(2) == seed(0), "{case}: one seed a texel");
            assert!(seed(3) != seed(0) && seed(4) != seed(0) && seed(3) != seed(4), "{case}: a texel's neighbours have seeds of their own");
            assert!((p(3) - p(0)).length() > 0.05, "{case}: the next texel's light is a texel away");
        }
    }

    /// The shader's warped grid (ADR 0131) is the engine's: `tx_point` lays a grid point where `Body::dir` does, and
    /// `tx_grid_of` finds it again, on every face of the 4 km planet at warp 1, by its edges and corners too. The run
    /// is the shader's own code on the GPU, against the engine's f64.
    #[test]
    fn the_warped_grid_on_the_gpu_is_the_engines() {
        let mut b = engine::world::Body::new(DVec3::ZERO, 6144, 1);
        b.warp = 1.0;
        let n = b.n as f64;
        let gr = [(std::f64::consts::FRAC_PI_2 / n) as f32, (n * 0.5) as f32, b.r0 as f32, b.lnq as f32, 1.0];
        let at = [0.5, 1.75, 40.25, 700.5, n / 2.0 + 0.3, n - 300.5, n - 1.5, n - 0.25];
        let (mut cases, mut want) = (Vec::new(), Vec::new());
        for f in 0..6 {
            for &i in &at {
                for &j in &at {
                    let z = 260.0 + (i * 7.0 + j) % 3.0;
                    cases.push([i as f32, j as f32, z as f32, f as f32]);
                    want.push((f, DVec3::new(i, j, z), b.dir(f, i, j) * b.layer_r(z)));
                }
            }
        }
        let Some(out) = texels_on_gpu(&cases, gr, " outs[id.x] = vec4f(tx_point(u32(c.w), c.xyz, gr), 0.0);") else { return };
        let mut back = Vec::new();
        for (k, (_, _, p)) in want.iter().enumerate() {
            let o = DVec3::new(out[k][0] as f64, out[k][1] as f64, out[k][2] as f64);
            // (f32 at 4 km: half a millimetre a step)
            assert!((o - *p).length() < 0.003, "case {k}: the shader lays it {:.4} m off", (o - *p).length());
            back.push([p.x as f32, p.y as f32, p.z as f32, 0.0]);
        }
        let Some(out) = texels_on_gpu(&back, gr, " let at = tx_grid_of(c.xyz, gr);\n outs[id.x] = vec4f(at.g, f32(at.face));") else { return };
        for (k, (f, g, _)) in want.iter().enumerate() {
            let o = DVec3::new(out[k][0] as f64, out[k][1] as f64, out[k][2] as f64);
            assert!(out[k][3] as usize == *f, "case {k}: found on face {}, not {f}", out[k][3]);
            // a texel is 1/16 of a column; WARP_STEPS leaves under 0.005 (engine warp.rs), f32 a few ten-thousandths
            assert!((o - *g).abs().max_element() < 6e-3, "case {k}: the shader finds {o} for {g}");
        }
    }

    /// The light's texels a grid unit (`tx_k`): the painting's up close, halved where a pixel spans more, never larger
    /// than a block or a coarse level's painted texel; past that 0, the pixel's own point (the review of ADR 0108).
    #[test]
    fn a_light_texel_is_never_larger_than_a_block() {
        // (k0, a pixel's footprint in grid units) -> k
        let cases = [(16.0, 0.01, 16.0), (16.0, 0.2, 4.0), (16.0, 1.0, 1.0), (16.0, 1.5, 0.0), (16.0, 300.0, 0.0), (1.0, 0.5, 1.0), (1.0, 2.0, 0.0), (0.5, 1.0, 0.5), (0.5, 3.0, 0.0)];
        let input: Vec<[f32; 4]> = cases.iter().map(|&(k0, px, _)| [k0, px, 0.0, 0.0]).collect();
        let Some(out) = texels_on_gpu(&input, [1.0, 1.0, 1.0, 1.0, 0.0], " outs[id.x] = vec4f(tx_k(c.x, c.y));") else { return };
        for (o, (k0, px, want)) in out.iter().zip(cases) {
            assert_eq!(o[0], want, "tx_k({k0}, {px})");
        }
        // and k 0 leaves the point where it is
        let Some(out) = texels_on_gpu(&[[3.3, 4.7, 5.1, 2.0]], [1.0, 1.0, 1.0, 1.0, 0.0], " outs[id.x] = vec4f(tx_snap(c.xyz, 2u, 0.0), 0.0);") else { return };
        assert_eq!(&out[0][..3], &[3.3, 4.7, 5.1]);
    }

    /// Last frame's clouds are drawn on only while they are this frame's (ADR 0400): a jump, another body, a flash, the
    /// setting or the clouds' clock set elsewhere draws them afresh.
    #[test]
    fn the_last_clouds_are_kept_only_while_they_are_the_same() {
        let old = CloudView { vp: glam::Mat4::IDENTITY, cam: DVec3::new(0.0, 4000.0, 0.0), cf: 0, sky: [[0.5; 4]; 9] };
        let with = |f: &dyn Fn(&mut CloudView)| {
            let mut v = old;
            f(&mut v);
            v.since(&old)
        };
        assert_eq!(with(&|_| ()), Some(glam::Vec3::ZERO));
        assert_eq!(with(&|v| v.cam.x += 3.0), Some(glam::Vec3::X * 3.0), "a fast flight keeps them");
        assert_eq!(with(&|v| v.cam.x += 500.0), None, "a jump");
        assert_eq!(with(&|v| v.cf = 1), None, "another body");
        assert_eq!(with(&|v| v.sky[6][3] += 0.5), None, "a flash");
        assert_eq!(with(&|v| v.sky[7][1] += 1.0), None, "the setting");
        assert_eq!(with(&|v| v.sky[7][0] += 10.0), None, "the clock");
    }

    /// The water's map of the clouds is drawn whole after a gap or a jump, never in a row and not for a flash (ADR 0400).
    #[test]
    fn the_mirrors_map_is_drawn_whole_only_when_it_must() {
        let view = CloudView { vp: glam::Mat4::IDENTITY, cam: DVec3::new(0.0, 4000.0, 0.0), cf: 0, sky: [[0.5; 4]; 9] };
        let last = Some(Mirrored { frame: 100, view, whole: 50 });
        let (mut flash, mut jump) = (view, view);
        flash.sky[6][3] += 0.5;
        jump.cam.x += 500.0;
        assert!(Mirrored::all(&None, 7, &view), "the first");
        assert!(!Mirrored::all(&last, 101, &view), "the next");
        assert!(!Mirrored::all(&last, 101, &flash), "a flash");
        assert!(Mirrored::all(&last, 101, &jump), "a jump");
        assert!(Mirrored::all(&last, 130, &view), "a while without water");
        assert!(!Mirrored::all(&Some(Mirrored { frame: 100, view, whole: 100 }), 101, &jump), "twice in a row");
        assert!(Mirrored::all(&Some(Mirrored { frame: 100 + STRIPS - 1, view, whole: 100 }), 100 + STRIPS, &jump));
    }

    /// What the shaders and the buffers must agree on: the mirror map's side, and a billow's light (`PuffL`).
    #[test]
    fn the_gas_and_the_mirror_are_laid_out_as_the_shaders_read_them() {
        assert!(include_str!("clouds.wgsl").contains(&format!("const CL_MIRROR: f32 = {}.0;", crate::gpu::CL_MIRROR)));
        let s = include_str!("shader_sky_fx.wgsl");
        // (eleven vec4f: a vec3f and the number after it are one)
        assert!(s.contains("struct PuffL { sun: array<vec4f, 4>, around: array<vec4f, 4>, air: vec3f, shade: f32, thru: vec3f, seen: u32, fog: vec4f };") && PUFF_BYTES == 11 * 16);
        let group = s.lines().zip(s.lines().skip(1)).find(|(_, l)| l.starts_with("fn cs_puff(")).unwrap().0;
        assert_eq!(group, format!("@compute @workgroup_size({})", PUFF_GROUP * 6), "six threads a billow");
    }

    /// A still's `local` and `dir` hold its painting's pixel and its face's index, not the grid's: `fs_still` lights
    /// it where it is (`terrain_lit`'s footprint below 0), never on texels found from those (the review of ADR 0108)
    #[test]
    fn stills_are_lit_where_they_are() {
        let src = include_str!("shader_models.wgsl").replace("\r\n", "\n"); // a checkout with CRLF has no "\n}\n"
        let body = &src[src.find("fn fs_still(").unwrap()..];
        let body = &body[..body.find("\n}\n").unwrap()];
        let calls: Vec<&str> = body.match_indices("terrain_lit(").map(|(i, _)| &body[i..i + body[i..].find(';').unwrap()]).collect();
        assert!(!calls.is_empty());
        for c in calls {
            assert!(c.ends_with(", -1.0)"), "fs_still lights on the grid: {c}");
        }
    }
}
