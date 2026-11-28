//! The picture's last passes (ADR 0272, 0277): under a render scale below 100 % the scene's passes draw into `scene`
//! at `gpu::sw()` x `gpu::sh()`; an edge-aware upscale (EASU) brings it to the window's size and a sharpen (RCAS, by
//! the Sharpness setting) writes it to the swap chain. Anti-aliasing (FXAA) smooths the scene first; at 100 % it alone
//! writes the swap chain. The ghost and the HUD draw after the last pass at full size. upscale.wgsl.
use crate::gpu::{h, sh, sw, w};
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) struct Upscale {
    /// The scene at the scene's size, in the swap chain's format (the screen pass's pipelines draw to it).
    pub(crate) scene: wgpu::TextureView,
    /// The window-sized depth the overlays' pipelines need attached (they never test or write it).
    pub(crate) depth: wgpu::TextureView,
    /// Each pass: its pipeline, the group reading the one before, and its target (None: the swap chain, last).
    passes: Vec<(wgpu::RenderPipeline, wgpu::BindGroup, Option<wgpu::TextureView>)>,
}

/// Anti-aliasing and the sharpness the targets were made for, `aa | sharpness % << 1`: frame.rs makes the targets
/// again when the settings' word differs.
pub(crate) static POST: AtomicU32 = AtomicU32::new(85 << 1);

/// The render scale in percent: `render_scale=` on the command line, else the setting.
pub(crate) fn percent(args: &crate::Args, s: &crate::settings::Settings) -> u32 {
    let set = s.name(crate::settings::S::RenderScale).trim_end_matches('%').parse().unwrap_or(100);
    args.get("render_scale", set).clamp(25, 100)
}

/// `POST`'s word from the settings; `aa=fxaa|off` and `sharpness=0..100` on the command line win.
pub(crate) fn post(args: &crate::Args, s: &crate::settings::Settings) -> u32 {
    use crate::settings::S;
    let aa = args.0.get("aa").map_or(s.at(S::Aa) == 1, |v| v == "fxaa");
    aa as u32 | (args.get("sharpness", s.get(S::Sharpness)).clamp(0.0, 100.0).round() as u32) << 1
}

/// Whether the targets must be made again for `(percent, POST)`: the sharpness only counts under a scale, where RCAS
/// runs (a drag of the slider at 100 % would otherwise remake them every step).
pub(crate) fn differs(new: (u32, u32), old: (u32, u32)) -> bool {
    let mask = |(pct, post): (u32, u32)| (pct, if pct >= 100 { post & 1 } else { post });
    mask(new) != mask(old)
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Stage {
    Fxaa,
    Easu,
    Rcas,
}

/// The passes after the scene: none at 100 % without anti-aliasing (the scene then draws to the swap chain).
fn chain(scaled: bool, aa: bool) -> Vec<Stage> {
    let mut c = Vec::new();
    if aa {
        c.push(Stage::Fxaa);
    }
    if scaled {
        c.extend([Stage::Easu, Stage::Rcas]);
    }
    c
}

impl Upscale {
    /// None when nothing follows the scene: it then draws straight to the swap chain as before.
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat, cache: Option<&wgpu::PipelineCache>) -> Option<Upscale> {
        let post = POST.load(Ordering::Relaxed);
        let stages = chain((sw(), sh()) != (w(), h()), post & 1 == 1);
        if stages.is_empty() {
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
        let rt = T::RENDER_ATTACHMENT | T::TEXTURE_BINDING;
        let scene = tex("scene", format, (sw(), sh()), rt);
        let depth = tex("overlay-depth", wgpu::TextureFormat::Depth32Float, (w(), h()), T::RENDER_ATTACHMENT);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("upscale"), source: wgpu::ShaderSource::Wgsl(include_str!("upscale.wgsl").into()) });
        let fs = wgpu::ShaderStages::FRAGMENT;
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("upscale"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: fs,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: fs, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let samp = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let bind = |v: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(v) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&samp) }],
            })
        };
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let consts = [("out_w", w() as f64), ("out_h", h() as f64), ("sharp", (post >> 1) as f64 / 100.0)];
        let pipe = |stage: Stage, last: bool| {
            let fs = match stage {
                Stage::Fxaa => "fs_fxaa",
                Stage::Easu => "fs_easu",
                Stage::Rcas => "fs_rcas",
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_full"), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(fs), targets: &[Some(format.into())], compilation_options: wgpu::PipelineCompilationOptions { constants: &consts, ..Default::default() } }),
                primitive: Default::default(),
                depth_stencil: last.then(|| wgpu::DepthStencilState {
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
        let mut passes = Vec::new();
        let mut src = bind(&scene);
        for (k, &stage) in stages.iter().enumerate() {
            let last = k + 1 == stages.len();
            // FXAA's output is the scene's size, EASU's the window's
            let target = (!last).then(|| tex("post", format, if stage == Stage::Fxaa { (sw(), sh()) } else { (w(), h()) }, rt));
            let next = target.as_ref().map(bind);
            passes.push((pipe(stage, last), src, target));
            match next {
                Some(n) => src = n,
                None => break,
            }
        }
        Some(Upscale { scene, depth, passes })
    }

    /// Every pass but the last into its target; then the last onto `out`, left open for the overlays.
    pub(crate) fn record<'a>(&self, enc: &'a mut wgpu::CommandEncoder, out: &wgpu::TextureView) -> wgpu::RenderPass<'a> {
        let colour = |view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } });
        let (last, before) = self.passes.split_last().unwrap();
        for (p, bg, target) in before {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("post"), color_attachments: &[colour(target.as_ref().unwrap())], ..Default::default() });
            rp.set_pipeline(p);
            rp.set_bind_group(0, bg, &[]);
            rp.draw(0..3, 0..1);
        }
        let mut rp = enc
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post-last"),
                color_attachments: &[colour(out)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            })
            .forget_lifetime();
        rp.set_pipeline(&last.0);
        rp.set_bind_group(0, &last.1, &[]);
        rp.draw(0..3, 0..1);
        rp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_passes_follow_the_scale_and_anti_aliasing() {
        use Stage::*;
        assert_eq!(chain(false, false), vec![]);
        assert_eq!(chain(false, true), vec![Fxaa]);
        assert_eq!(chain(true, false), vec![Easu, Rcas]);
        assert_eq!(chain(true, true), vec![Fxaa, Easu, Rcas]);
    }

    #[test]
    fn anti_aliasing_and_sharpness_come_from_the_settings_or_the_arguments() {
        use crate::settings::S;
        let mut s = crate::settings::Settings::default();
        let none = crate::Args(Default::default());
        assert_eq!(post(&none, &s), 85 << 1, "off, 85 %");
        s.set(S::Aa, 1.0);
        s.set(S::Sharpness, 40.0);
        assert_eq!(post(&none, &s), 1 | 40 << 1);
        let a = crate::Args([("aa".to_string(), "off".to_string()), ("sharpness".to_string(), "100".to_string())].into_iter().collect());
        assert_eq!(post(&a, &s), 100 << 1);
    }

    #[test]
    fn the_sharpness_remakes_the_targets_only_under_a_scale() {
        assert!(!differs((100, 1 | 40 << 1), (100, 1 | 85 << 1)));
        assert!(differs((100, 40 << 1), (100, 1 | 40 << 1)));
        assert!(differs((77, 40 << 1), (77, 85 << 1)));
        assert!(differs((77, 85 << 1), (100, 85 << 1)));
    }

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
