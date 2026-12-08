//! The bounce light (ADR 0022): the G-buffer the terrain pass writes, one bounce ray per pixel (`gi_trace` in
//! shader.wgsl), its history over frames and its smoothing (post.wgsl), and the composite onto the screen.
use glam::{DVec3, Mat4};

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
    /// The scattered air (ADR 0342, post.wgsl `atmo`): the sea radius (0: off) and the overcast's share; the sun
    /// above the air.
    atmo: [[f32; 4]; 2],
    holes: [[f32; 4]; HOLES],
}

/// The most holes in the planet the clouds keep out of (post.wgsl `holes`).
pub(crate) const HOLES: usize = 8;

/// The cones over the cells taken out of the planet, for the clouds: no cloud over a hole (`Cell::footprint` at
/// its radius, each worked out once).
#[derive(Default)]
pub(crate) struct Holes {
    seen: Vec<Option<(glam::DVec3, f64)>>,
    /// As post.wgsl's `holes`: the widest first, the unused a cone no direction is in (w 2); empty before the first.
    pub(crate) cones: Option<[[f32; 4]; HOLES]>,
}

impl Holes {
    /// Catches up with the body's removed cells, `PER_FRAME` at most a call (a cell of many planes takes 4096
    /// samples: a break of hundreds must not stall the frame thread); the cones to draw.
    pub(crate) fn update(&mut self, body: &engine::world::Body) -> [[f32; 4]; HOLES] {
        const PER_FRAME: usize = 2;
        if self.seen.len() < body.removed_count() || self.cones.is_none() {
            let cells = body.removed();
            let new = &cells[self.seen.len().min(cells.len())..];
            self.seen.extend(new.iter().take(PER_FRAME).map(|c| c.footprint(body.radius)));
            let mut v: Vec<_> = self.seen.iter().flatten().collect();
            v.sort_by(|a, b| a.1.total_cmp(&b.1));
            let mut out = [[0.0, 1.0, 0.0, 2.0]; HOLES];
            for (o, (d, c)) in out.iter_mut().zip(v) {
                *o = [d.x as f32, d.y as f32, d.z as f32, *c as f32];
            }
            self.cones = Some(out);
        }
        self.cones.unwrap()
    }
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
    cloud_half: [wgpu::TextureView; 2],
    cloud_up: wgpu::BindGroup,
    trace0: wgpu::BindGroup,
    /// The volumetric fog (ADR 0275): the march (the terrain's whole group 0, `main`), its group 1 by parity, its
    /// numbers, and the pass that lays it over the screen with its group 1.
    fog: wgpu::ComputePipeline,
    fog1: [wgpu::BindGroup; 2],
    /// The billows of gas over the frame (shader_sky_fx.wgsl `vs_puff`), and their group 1: the G-buffer and the fog.
    gas: wgpu::RenderPipeline,
    gas1: [wgpu::BindGroup; 2],
    fog_u: wgpu::Buffer,
    fog_up: wgpu::RenderPipeline,
    fog_up1: wgpu::BindGroup,
    /// Per frame parity: the trace's group 1, the temporal pass, the three smoothing passes, the composite.
    trace1: [wgpu::BindGroup; 2],
    passes: [[wgpu::BindGroup; 4]; 2],
    comp: [wgpu::BindGroup; 2],
    ubufs: Vec<wgpu::Buffer>,
    prev: Option<(Mat4, DVec3, usize)>,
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
        let cloud_half = [tex_at("clouds-half", f16, rt, (w.div_ceil(2), h.div_ceil(2))), tex_at("clouds-span", wgpu::TextureFormat::Rgba32Float, rt, (w.div_ceil(2), h.div_ceil(2)))];
        let clouds_half = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("clouds-half"),
            layout: Some(&clayout),
            vertex: wgpu::VertexState { module: &post, entry_point: Some("vs_composite"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &post, entry_point: Some("fs_clouds_half"), targets: &[Some(f16.into()), Some(wgpu::TextureFormat::Rgba32Float.into())], compilation_options: Default::default() }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
        // (the colour filterable: where all four rays count whole, the clouds' sampler blends them in one read)
        let mut ucol = texture(0, fs);
        ucol.ty = wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
        let ubgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("clouds-up"), entries: &[ucol, texture(1, fs)] });
        let cloud_up = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &ubgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: view(&cloud_half[0]) }, wgpu::BindGroupEntry { binding: 1, resource: view(&cloud_half[1]) }],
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
        let fog_u = device.create_buffer(&wgpu::BufferDescriptor { label: Some("fog"), size: 64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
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
        let gbgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gas"),
            entries: &[
                utexture(0, fs),
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let gas1 = [0, 1].map(|p| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &gbgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: view(&gbuf[p]) }, wgpu::BindGroupEntry { binding: 4, resource: fog_u.as_entire_binding() }],
            })
        });
        let glayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(main), Some(&gbgl)], immediate_size: 0 });
        let gas = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gas"),
            layout: Some(&glayout),
            vertex: wgpu::VertexState { module: shader, entry_point: Some("vs_puff"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_puff"),
                targets: &[Some(wgpu::ColorTargetState { format: screen, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            // (tested where the gas begins, against what the G-buffer lacks: lava and the other opaque fluids)
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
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
        Gi { direct, albedo, gbuf, trace, temporal, atrous, composite_cs, comp_w, composite, comp_r, clouds, clouds_half, clouds_up, cloud_half, cloud_up, trace0, fog, fog1, gas, gas1, fog_u, fog_up, fog_up1, trace1, passes, comp, ubufs, prev: None, frame: 0, size: (w, h) }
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
        // and the seed with it: the frames it averages get the same rays however many frames loading took
        self.frame = 0;
    }

    /// After the terrain pass: trace, gather over frames, smooth. `cam` is the camera in frame `cf`'s
    /// coordinates; a change of frame or a jump drops the history. `still` averages without a limit.
    /// `stamp(enc, k)` writes the timer after the trace (0) and after `temporal` (1) (ADR 0025).
    pub fn record(&mut self, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, vp: Mat4, cam: DVec3, cf: usize, still: bool, tune: (bool, [f32; 4], [f32; 4], [f32; 4]), clouds: [[f32; 4]; 9], atmo: [[f32; 4]; 2], holes: [[f32; 4]; HOLES], stamp: &mut dyn FnMut(&mut wgpu::CommandEncoder, usize)) {
        let p = (self.frame % 2) as usize;
        let (prev_vp, delta, reset) = match self.prev {
            Some((pvp, pcam, pcf)) if pcf == cf && (cam - pcam).length() < 20.0 => (pvp, (cam - pcam).as_vec3(), 0.0),
            _ => (vp, glam::Vec3::ZERO, 1.0),
        };
        let cap = if still { HISTORY_STILL } else { HISTORY };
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
                holes,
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

    /// The clouds over the screen, after the water (ADR 0076); none when the frame has none (`Post::clouds`).
    /// `half`: the upsample of `clouds_half`'s march (ADR 0206) instead of a march per pixel (`clouds_res=full`).
    pub fn clouds<'a>(&'a self, rp: &mut wgpu::RenderPass<'a>, half: bool) {
        rp.set_pipeline(if half { &self.clouds_up } else { &self.clouds });
        rp.set_bind_group(0, &self.comp[((self.frame + 1) % 2) as usize], &[]);
        if half {
            rp.set_bind_group(1, &self.cloud_up, &[]);
        }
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

    /// The billows of gas `puffs` of the effects' buffer, far to near, over the screen (group 0 the terrain's); `fog`:
    /// whether `fog_march` ran this frame, `air` the flat air's colour and density (`Post::air`),
    /// `flash` a lightning's light.
    pub fn gas<'a>(&'a self, queue: &wgpu::Queue, rp: &mut wgpu::RenderPass<'a>, fog: bool, air: [f32; 4], flash: f32, puffs: std::ops::Range<u32>) {
        if !fog {
            // (no density; the scale heights are divided by)
            queue.write_buffer(&self.fog_u, 0, bytemuck::cast_slice(&[0.0f32, 1.0, 0.0, 1.0]));
        }
        // (after `fog_march`'s 48 bytes, whose last word is the flash's place)
        queue.write_buffer(&self.fog_u, 44, bytemuck::cast_slice(&[flash, air[0], air[1], air[2], air[3]]));
        rp.set_pipeline(&self.gas);
        rp.set_bind_group(1, &self.gas1[((self.frame + 1) % 2) as usize], &[]);
        rp.draw(0..4, puffs);
    }

    /// The clouds' march at half resolution, in a pass of its own before the screen's (ADR 0206); after `record`.
    pub fn clouds_half(&self, enc: &mut wgpu::CommandEncoder) {
        let target = |view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } });
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clouds-half"),
            color_attachments: &[target(&self.cloud_half[0]), target(&self.cloud_half[1])],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(&self.clouds_half);
        rp.set_bind_group(0, &self.comp[((self.frame + 1) % 2) as usize], &[]);
        rp.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use glam::DVec3;
    use wgpu::util::DeviceExt;

    /// shader.wgsl's free part that finds a pixel's texel (ADR 0108), with a kernel round it whose `body` reads
    /// `cases[id.x]` (a vec4f) and writes `outs[id.x]`; None, with the reason printed, on a PC without a Vulkan GPU.
    fn texels_on_gpu(cases: &[[f32; 4]], gr: [f32; 5], body: &str) -> Option<Vec<[f32; 4]>> {
        let src = include_str!("shader_light.wgsl");
        let (a, b) = (src.find("// ---- the light's texels").unwrap(), src.find("// ---- end of the light's texels").unwrap());
        let wgsl = format!(
            "{}\n@group(0) @binding(0) var<storage, read> cases: array<vec4f>;\n@group(0) @binding(1) var<storage, read_write> outs: array<vec4f>;\n\
             @compute @workgroup_size(1) fn main(@builtin(global_invocation_id) id: vec3u) {{\n\
             let gr = TxGrid({:?}, {:?}, {:?}, {:?}, {:?});\n let c = cases[id.x];\n{body}\n\
             if (c.w > 1e30) {{ outs[id.x] = textureLoad(warp_t, vec2i(0), 0); }}\n}}",
            &src[a..b],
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
            [v(0.0, 0.0, rg - 30.0, 1e9), v(0.3, 0.0, -1.0, 0.0), sun(70.0)], // 10 a dry crater under the sea level, looking down
            [v(0.0, 0.0, rg + 40.0, 1e9), v(0.0, 1.0, 0.0, 0.0), sun(70.0)], // 11 the sky the way case 3's ground lies
            ground(300.0),                                     // 12 ground 300 m away
            [v(0.0, 0.0, rg + 2.0, 1450.0), v(0.0, 0.0, 1.0, 0.0), sun(70.0)], // 13 a cloud overhead, just under the air's top
            // 14, 15 land 400 m off from 150 m up, a ray just over the sea's horizon (16 degrees down there) and one just under
            [v(0.0, 0.0, rg + 150.0, 400.0), v(0.0, 15.5f32.to_radians().cos(), -15.5f32.to_radians().sin(), 0.0), sun(70.0)],
            [v(0.0, 0.0, rg + 150.0, 400.0), v(0.0, 16.3f32.to_radians().cos(), -16.3f32.to_radians().sin(), 0.0), sun(70.0)],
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
        assert!(l(10) == glam::Vec3::ZERO, "no air down into the planet: {}", l(10));
        // the air before land is the light the unbroken ray would give, as much of it as is gathered by the land:
        // the sky's colour that way, dimmer. By the sky's gain on the short path alone 300 m of air was half as
        // much again in blue as in red, a blue wash over all that is seen from a hill (the developer, 2026-12-02:
        // "make the blue less intense")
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

    /// The frame reads the air from its table (gpu.rs `AirTable`: 5.3 -> 4.0 ms of the GPU on the stand run), and
    /// the table is held to the march it replaces: from the ground, a hill, the air's top and orbit, under a high,
    /// a low and a set sun, for rays all round and ending anywhere, the light and what is let through are the
    /// march's but for the few rays the table's texels blur across an edge (the sea's horizon, the air's rim).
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

    /// Every pixel of a texel takes its light at one point, the texel's middle; the next texel's is a texel away
    /// (ADR 0108, bug 2026-11-14_01-59-35): on every cube face of the 4 km planet, for all six ways a block face
    /// looks, found on the GPU from the body-frame point as `gi_trace` does. The texel's seed `tx_seed` gives is
    /// checked too, though `gi_trace` now takes its bounce direction from the pixel's own (bug 2026-11-25_19-49-02).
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
