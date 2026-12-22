//! AMD's FSR 3 upscaler (crates/ffx) in the place of rebuild.wgsl (upscale.rs `Stage::Rebuild`): the scene, its depth and
//! its motion (motion.wgsl) into the window-sized `Upscale::grown[0]`, which the sharpen writes to the swap chain.
use crate::gpu::{h, sh, sw, w};
use wgpu::TextureFormat as F;

/// FSR's pipelines, some ten, made once a device.
pub(crate) type Kept = std::sync::OnceLock<std::sync::Arc<ffx::FsrContext>>;

/// The motion pass (motion.wgsl), for FSR and DLSS.
pub(crate) struct Motion {
    pipe: wgpu::RenderPipeline,
    /// Its group by the frame's parity (which G-buffer is this frame's).
    groups: [wgpu::BindGroup; 2],
    pub(crate) to: wgpu::TextureView,
}

impl Motion {
    /// `post` is gi.rs's uniforms, `gbuf` its two G-buffers.
    pub(crate) fn new(device: &crate::maker::Maker, post: &wgpu::Buffer, gbuf: &[wgpu::TextureView; 2], cache: Option<&wgpu::PipelineCache>) -> Motion {
        let head = include_str!("post.wgsl").split_once("// ---- end of the movers").unwrap().0;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("motion"), source: wgpu::ShaderSource::Wgsl(format!("{head}{}", include_str!("motion.wgsl")).into()) });
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("motion"),
            layout: None,
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_motion"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_motion"), targets: &[Some(F::Rg16Float.into())], compilation_options: Default::default() }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
        let groups = [0, 1].map(|p| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("motion"),
                layout: &pipe.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: post.as_entire_binding() }, wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&gbuf[p]) }],
            })
        });
        Motion { pipe, groups, to: tex(device, "motion", F::Rg16Float, wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default()) }
    }

    pub(crate) fn draw(&self, enc: &mut wgpu::CommandEncoder, p: usize) {
        let ops = wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store };
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("motion"), color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.to, depth_slice: None, resolve_target: None, ops })], ..Default::default() });
        rp.set_pipeline(&self.pipe);
        rp.set_bind_group(0, &self.groups[p], &[]);
        rp.draw(0..3, 0..1);
    }
}

/// A texture of the scene's size.
fn tex(device: &wgpu::Device, label: &str, format: F, usage: wgpu::TextureUsages) -> wgpu::Texture {
    let size = wgpu::Extent3d { width: sw(), height: sh(), depth_or_array_layers: 1 };
    device.create_texture(&wgpu::TextureDescriptor { label: Some(label), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage: usage | wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[] })
}

pub(crate) struct Fsr {
    motion: Motion,
    ctx: std::sync::Arc<ffx::FsrContext>,
    view: ffx::FsrView,
    /// What FSR writes for itself and passes on.
    dilated: [wgpu::Texture; 2],
    near: wgpu::Buffer,
    /// The scene, its depth, the picture made.
    of: [wgpu::Texture; 3],
    at: std::time::Instant,
}

impl Fsr {
    pub(crate) fn new(device: &crate::maker::Maker, queue: &wgpu::Queue, kept: &Kept, up: &crate::upscale::Upscale, grown: &wgpu::TextureView, depth: &wgpu::TextureView, post: &wgpu::Buffer, gbuf: &[wgpu::TextureView; 2], cache: Option<&wgpu::PipelineCache>) -> Fsr {
        use wgpu::TextureUsages as T;
        use ffx::FsrContextFlags as Flags;
        let ctx = kept.get_or_init(|| ffx::FsrContext::new(ffx::FsrContextInfo { device: (**device).clone(), flags: Flags::DEPTH_INVERTED | Flags::DEPTH_INFINITE }).into()).clone();
        let view = ctx.create_view(queue, [sw(), sh()], [w(), h()]);
        Fsr {
            motion: Motion::new(device, post, gbuf, cache),
            ctx,
            view,
            dilated: [tex(device, "fsr depth", F::R32Float, T::STORAGE_BINDING), tex(device, "fsr motion", F::Rg16Float, T::STORAGE_BINDING)],
            near: device.create_buffer(&wgpu::BufferDescriptor { label: Some("fsr near"), size: (sw() * sh() * 4) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            of: [up.scene.texture().clone(), depth.texture().clone(), grown.texture().clone()],
            at: std::time::Instant::now(),
        }
    }

    /// This frame's picture, of parity `p`; `jit` its jitter in shares of the screen, `fov` the view's height in radians,
    /// `anew` when nothing of the last frame holds (a jump, another body).
    pub(crate) fn record(&mut self, enc: &mut wgpu::CommandEncoder, p: usize, jit: [f32; 2], fov: f32, anew: bool) {
        self.motion.draw(enc, p);
        let ms = std::mem::replace(&mut self.at, std::time::Instant::now()).elapsed().as_secs_f32() * 1000.0;
        let size = [sw() as f32, sh() as f32];
        let info = ffx::FsrDispatchInfo {
            color: self.of[0].clone(),
            depth: self.of[1].clone(),
            motion_vectors: self.motion.to.texture().clone(),
            exposure: None,
            reactive_mask: None,
            transparency_and_composition: None,
            dilated_depth: self.dilated[0].clone(),
            dilated_motion_vectors: self.dilated[1].clone(),
            reconstructed_previous_depth: self.near.clone(),
            output: self.of[2].clone(),
            jitter_offset: [jit[0] * size[0], jit[1] * size[1]],
            motion_vector_scale: size,
            render_size: [sw(), sh()],
            upscale_size: [w(), h()],
            // (upscale.rs sharpens after it)
            enable_sharpening: false,
            sharpness: 0.0,
            // (its least)
            frame_time_delta: ms.max(1.0),
            pre_exposure: 1.0,
            reset_history: anew,
            // (reversed: the near plane is the far one)
            camera_near: f32::MAX,
            camera_far: 0.1,
            camera_fov_y: fov,
            view_space_to_meters_factor: 1.0,
            flags: ffx::FsrDispatchFlags::empty(),
        };
        if let Err(e) = self.ctx.dispatch(&mut self.view, enc, &info) {
            eprintln!("[technoape] FSR 3: {e}");
        }
    }
}
