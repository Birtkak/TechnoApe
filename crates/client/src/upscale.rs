//! The upscale (ADR 0272): under a render scale below 100 % the scene's passes draw into `scene` at `gpu::sw()` x
//! `gpu::sh()`; an edge-aware upscale (EASU) brings it to the window's size in `mid`, and a sharpen (RCAS) writes it
//! to the swap chain, where the ghost and the HUD draw after it at full size. upscale.wgsl, after AMD's FSR 1.
use crate::gpu::{h, sh, sw, w};

pub(crate) struct Upscale {
    /// The scene at the scene's size, in the swap chain's format (the screen pass's pipelines draw to it).
    pub(crate) scene: wgpu::TextureView,
    mid: wgpu::TextureView,
    /// The window-sized depth the overlays' pipelines need attached (they never test or write it).
    pub(crate) depth: wgpu::TextureView,
    easu: wgpu::RenderPipeline,
    rcas: wgpu::RenderPipeline,
    easu_bg: wgpu::BindGroup,
    rcas_bg: wgpu::BindGroup,
}

/// The render scale in percent: `render_scale=` on the command line, else the setting.
pub(crate) fn percent(args: &crate::Args, s: &crate::settings::Settings) -> u32 {
    let set = s.name(crate::settings::S::RenderScale).trim_end_matches('%').parse().unwrap_or(100);
    args.get("render_scale", set).clamp(25, 100)
}

impl Upscale {
    /// None at 100 %: the scene's passes then draw straight to the swap chain as before.
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat, cache: Option<&wgpu::PipelineCache>) -> Option<Upscale> {
        if (sw(), sh()) == (w(), h()) {
            return None;
        }
        use wgpu::TextureUsages as T;
        let tex = |label, format, (w, h): (u32, u32), usage| {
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
        let scene = tex("scene", format, (sw(), sh()), T::RENDER_ATTACHMENT | T::TEXTURE_BINDING);
        let mid = tex("upscaled", format, (w(), h()), T::RENDER_ATTACHMENT | T::TEXTURE_BINDING);
        let depth = tex("overlay-depth", wgpu::TextureFormat::Depth32Float, (w(), h()), T::RENDER_ATTACHMENT);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("upscale"), source: wgpu::ShaderSource::Wgsl(include_str!("upscale.wgsl").into()) });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("upscale"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            }],
        });
        let bind = |v: &wgpu::TextureView| device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &bgl, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(v) }] });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let size = [("out_w", w() as f64), ("out_h", h() as f64)];
        let pipe = |label, fs, depth: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_full"), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(fs), targets: &[Some(format.into())], compilation_options: wgpu::PipelineCompilationOptions { constants: &size, ..Default::default() } }),
                primitive: Default::default(),
                depth_stencil: depth.then(|| wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache,
            })
        };
        let (easu, rcas) = (pipe("easu", "fs_easu", false), pipe("rcas", "fs_rcas", true));
        let (easu_bg, rcas_bg) = (bind(&scene), bind(&mid));
        Some(Upscale { scene, mid, depth, easu, rcas, easu_bg, rcas_bg })
    }

    /// The scene upscaled into `mid`; then the pass that sharpens it onto `out`, left open for the overlays.
    pub(crate) fn record<'a>(&self, enc: &'a mut wgpu::CommandEncoder, out: &wgpu::TextureView) -> wgpu::RenderPass<'a> {
        let colour = |view, load| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } });
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("easu"), color_attachments: &[colour(&self.mid, wgpu::LoadOp::Clear(wgpu::Color::BLACK))], ..Default::default() });
            rp.set_pipeline(&self.easu);
            rp.set_bind_group(0, &self.easu_bg, &[]);
            rp.draw(0..3, 0..1);
        }
        let mut rp = enc
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rcas"),
                color_attachments: &[colour(out, wgpu::LoadOp::Clear(wgpu::Color::BLACK))],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            })
            .forget_lifetime();
        rp.set_pipeline(&self.rcas);
        rp.set_bind_group(0, &self.rcas_bg, &[]);
        rp.draw(0..3, 0..1);
        rp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scene_is_the_window_at_the_scale_and_never_empty_or_larger() {
        use crate::gpu::scaled;
        for (pct, want) in [(100, (2560, 1440)), (77, (1972, 1109)), (50, (1280, 720)), (1, (26, 15)), (150, (2560, 1440))] {
            assert_eq!((scaled(2560, pct), scaled(1440, pct)), want, "{pct} %");
        }
        assert_eq!(scaled(1, 50), 1);
    }

    #[test]
    fn the_setting_names_a_percent_and_the_argument_wins() {
        let mut s = crate::settings::Settings::default();
        assert_eq!(percent(&crate::Args(Default::default()), &s), 100);
        s.set(crate::settings::S::RenderScale, 3.0);
        assert_eq!(percent(&crate::Args(Default::default()), &s), 77);
        assert_eq!(percent(&crate::Args(std::iter::once(("render_scale".into(), "50".into())).collect()), &s), 50);
    }
}
