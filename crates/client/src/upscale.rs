//! The picture's last passes (ADR 0272, 0277): under a render scale below 100 % the scene's passes draw into `scene`
//! at `gpu::sw()` x `gpu::sh()`; an edge-aware upscale (EASU) brings it to the window's size and a sharpen (RCAS, by
//! the Sharpness setting) writes it to the swap chain. Anti-aliasing (FXAA) smooths the scene first; at 100 % it alone
//! writes the swap chain. With the Upscaling setting at "rebuilt" the scene goes through rebuild.wgsl instead of EASU: the
//! view is moved by a part of a pixel each frame (`jitter`) and the window's picture gathered over frames (`Gi::rebuild`).
//! The ghost and the HUD draw after the last pass at full size. upscale.wgsl.
use crate::gpu::{h, sh, sw, w};
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) struct Upscale {
    /// The scene at the scene's size, in the swap chain's format (the screen pass's pipelines draw to it).
    pub(crate) scene: wgpu::TextureView,
    /// The window-sized depth the overlays' pipelines need attached (they never test or write it).
    pub(crate) depth: wgpu::TextureView,
    /// The picture rebuilt over frames, this frame's and the last one's in turn (`Stage::Rebuild`, drawn by `Gi::rebuild`),
    /// and the groups by which the pass after it reads either.
    pub(crate) grown: Option<[wgpu::TextureView; 2]>,
    from: Option<[wgpu::BindGroup; 2]>,
    /// Each pass: its pipeline, the group reading the one before, and its target (None: the swap chain, last).
    passes: Vec<(wgpu::RenderPipeline, wgpu::BindGroup, Option<wgpu::TextureView>)>,
}

/// `Upscale::grown`'s format: what a history gathers is less than a step of eight bits.
pub(crate) const GROWN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Anti-aliasing, the sharpness and the upscale the targets were made for, `FXAA | sharpness % << 1 | rebuilt << 8 | TAA << 9 | FSR 3 << 10 | DLSS << 11`: frame.rs makes the targets
/// again when the settings' word differs.
pub(crate) static POST: AtomicU32 = AtomicU32::new(85 << 1);

/// The render scale in percent: `render_scale=` on the command line, else the setting.
pub(crate) fn percent(args: &crate::Args, s: &crate::settings::Settings) -> u32 {
    let set = s.name(crate::settings::S::RenderScale).split('%').next().unwrap().parse().unwrap_or(100);
    args.get("render_scale", set).clamp(25, 100)
}

/// The render scale stepped by the graphics card's time (the Dynamic resolution setting).
#[derive(Default)]
pub(crate) struct Dynamic {
    /// The percent now, 0 before the first frame; the card's time and the frame's smoothed over half a second (ms);
    /// seconds till the next step.
    pub(crate) pct: u32,
    ms: f64,
    frame: f64,
    wait: f64,
}

/// Its steps: the Render scale setting's.
const STEPS: [u32; 6] = [50, 59, 67, 77, 85, 100];

impl Dynamic {
    /// The percent for this frame: at most `most`, for a last frame of `ms` on the card, `want` ms a frame, `dt` s on.
    pub(crate) fn step(&mut self, most: u32, ms: f64, want: f64, dt: f64) -> u32 {
        if self.pct == 0 || self.pct > most {
            *self = Dynamic { pct: most, ms, frame: dt * 1000.0, wait: 1.0 };
        }
        self.ms += (ms - self.ms) * (dt * 2.0).min(1.0);
        self.frame += (dt * 1000.0 - self.frame) * (dt * 2.0).min(1.0);
        self.wait -= dt;
        if self.wait > 0.0 {
            return self.pct;
        }
        let up = STEPS.into_iter().find(|s| *s > self.pct && *s <= most);
        let down = STEPS.into_iter().rev().find(|s| *s < self.pct);
        // (all of the card's time taken as per pixel: more than it is, so a step up is never one too far)
        let at = |s: u32| self.ms * (s as f64 / self.pct as f64).powi(2);
        // a step remakes the targets, so it must last: down when frames are late by the card (a card with room clocks down
        // until its time nears the cap, with no frame late), up only with a tenth to spare
        let to = match (up, down) {
            (_, Some(d)) if self.ms > want * 0.95 && self.frame > want * 1.03 => d,
            (Some(u), _) if at(u) < want * 0.85 => u,
            _ => return self.pct,
        };
        *self = Dynamic { pct: to, ms: at(to), frame: want, wait: 2.0 };
        to
    }
}

/// The card lacks what FSR 3 needs (gpu.rs): its setting is then the rebuilt upscale.
pub(crate) static NO_FSR3: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this build has DLSS in it (`--features dlss`): the credits name it only then.
pub(crate) const DLSS_BUILT: bool = cfg!(feature = "dlss");

/// DLSS cannot run (dlss.rs): a build without it, another card, or it failed. Its setting is then FSR 3.
pub(crate) static NO_DLSS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(!DLSS_BUILT);

/// What the Upscaling setting `up` comes to on this card.
fn can(up: usize, no_dlss: bool, no_fsr3: bool) -> usize {
    match up {
        3 if !no_dlss => 3,
        2 | 3 if !no_fsr3 => 2,
        2 | 3 => 1,
        _ => up,
    }
}

/// `POST`'s word from the settings; `aa=fxaa|taa|off`, `sharpness=0..100` and `upscale=fsr1|rebuilt|fsr3|dlss` on the command line win.
pub(crate) fn post(args: &crate::Args, s: &crate::settings::Settings) -> u32 {
    use crate::settings::S;
    let aa = args.0.get("aa").map_or(s.at(S::Aa), |v| ["off", "fxaa", "taa"].iter().position(|n| n == v).unwrap_or(0));
    let up = args.0.get("upscale").map_or(s.at(S::Upscaling), |v| ["fsr1", "rebuilt", "fsr3", "dlss"].iter().position(|n| n == v).unwrap_or(0));
    let up = can(up, NO_DLSS.load(Ordering::Relaxed), NO_FSR3.load(Ordering::Relaxed));
    (aa == 1) as u32 | ((aa == 2) as u32) << 9 | ((up == 1) as u32) << 8 | ((up == 2) as u32) << 10 | ((up == 3) as u32) << 11 | (args.get("sharpness", s.get(S::Sharpness)).clamp(0.0, 100.0).round() as u32) << 1
}

/// Whether the picture is rebuilt over frames: TAA at any size, or chosen and drawn at less than the window's.
fn rebuilds(post: u32, scaled: bool) -> bool {
    post >> 9 & 1 == 1 || post >> 8 & 0b1101 != 0 && scaled
}

/// Whether FSR 3 rebuilds it (fsr.rs), not rebuild.wgsl: chosen, and the picture is not too small for it (a window
/// dragged to a sliver).
pub(crate) fn fsr3() -> bool {
    POST.load(Ordering::Relaxed) >> 10 & 1 == 1 && ffx::fits([sw(), sh()])
}

/// Whether DLSS does (dlss.rs); the word may be older than what the card said.
pub(crate) fn dlss() -> bool {
    POST.load(Ordering::Relaxed) >> 11 & 1 == 1 && !NO_DLSS.load(Ordering::Relaxed)
}

/// How far frame `n`'s view is moved, in shares of the screen (x right, y down): within half a scene pixel, each place of a
/// Halton sequence in turn; nothing unless the picture is rebuilt.
pub(crate) fn jitter(n: u64) -> [f32; 2] {
    if !rebuilds(POST.load(Ordering::Relaxed), (sw(), sh()) != (w(), h())) {
        return [0.0; 2];
    }
    // eight places a window pixel
    let of = (8 * w() * h()).div_ceil(sw() * sh()).max(8) as u64;
    let [x, y] = halton(n % of + 1);
    [(x - 0.5) / sw() as f32, (y - 0.5) / sh() as f32]
}

/// Place `k` (from 1) of the Halton sequence in bases 2 and 3, 0 to 1.
fn halton(k: u64) -> [f32; 2] {
    [2, 3].map(|b| {
        let (mut k, mut f, mut r) = (k, 1.0, 0.0);
        while k > 0 {
            f /= b as f32;
            r += f * (k % b) as f32;
            k /= b;
        }
        r
    })
}

/// Whether the targets must be made again for `(percent, POST)`: the sharpness only counts under a scale or TAA, where
/// RCAS runs (a drag of the slider at 100 % would otherwise remake them every step).
pub(crate) fn differs(new: (u32, u32), old: (u32, u32)) -> bool {
    let mask = |(pct, post): (u32, u32)| (pct, if pct < 100 || rebuilds(post, false) { post } else { post & 1 });
    mask(new) != mask(old)
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Stage {
    Fxaa,
    Easu,
    /// Rebuilt over frames (rebuild.wgsl): `Gi` draws it, before the passes here.
    Rebuild,
    Rcas,
}

/// The passes after the scene: none at 100 % without anti-aliasing (the scene then draws to the swap chain).
fn chain(scaled: bool, aa: bool, rebuilt: bool) -> Vec<Stage> {
    if rebuilt {
        // (its edges come out smooth by themselves)
        return vec![Stage::Rebuild, Stage::Rcas];
    }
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
    pub(crate) fn new(device: &crate::maker::Maker, format: wgpu::TextureFormat, cache: Option<&wgpu::PipelineCache>) -> Option<Upscale> {
        let post = POST.load(Ordering::Relaxed);
        let scaled = (sw(), sh()) != (w(), h());
        let stages = chain(scaled, post & 1 == 1, rebuilds(post, scaled));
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
        // (DLSS's picture is near full size's edges by itself: all of the sharpen hatched the sky)
        let sharp = (post >> 1 & 127) as f64 / if dlss() { 200.0 } else { 100.0 };
        let consts = [("out_w", w() as f64), ("out_h", h() as f64), ("sharp", sharp)];
        let pipe = |stage: Stage, last: bool| {
            let fs = match stage {
                Stage::Fxaa => "fs_fxaa",
                Stage::Easu => "fs_easu",
                Stage::Rcas => "fs_rcas",
                Stage::Rebuild => unreachable!("drawn by Gi"),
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
        let grown = (stages[0] == Stage::Rebuild).then(|| [0, 1].map(|_| tex("grown", GROWN, (w(), h()), if fsr3() || dlss() { rt | T::STORAGE_BINDING } else { rt })));
        let from = grown.as_ref().map(|g| g.each_ref().map(bind));
        let mut passes = Vec::new();
        let mut src = bind(&scene);
        for (k, &stage) in stages.iter().enumerate().filter(|(_, s)| **s != Stage::Rebuild) {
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
        Some(Upscale { scene, depth, grown, from, passes })
    }

    /// Every pass but the last into its target; then the last onto `out`, left open for the overlays. `k`: which of `grown`
    /// this frame's picture is in, when it is rebuilt.
    pub(crate) fn record<'a>(&self, enc: &'a mut wgpu::CommandEncoder, out: &wgpu::TextureView, k: usize) -> wgpu::RenderPass<'a> {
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
        rp.set_bind_group(0, self.from.as_ref().map_or(&last.1, |f| &f[k]), &[]);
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
        assert_eq!(chain(false, false, false), vec![]);
        assert_eq!(chain(false, true, false), vec![Fxaa]);
        assert_eq!(chain(true, false, false), vec![Easu, Rcas]);
        assert_eq!(chain(true, true, false), vec![Fxaa, Easu, Rcas]);
        assert_eq!(chain(true, true, true), vec![Rebuild, Rcas]);
        assert_eq!(chain(false, false, true), vec![Rebuild, Rcas], "TAA at 100 %");
        assert!(!rebuilds(1 << 8, false) && rebuilds(1 << 8, true), "nothing to rebuild at 100 %");
        assert!(!rebuilds(1 << 10, false) && rebuilds(1 << 10, true) && rebuilds(1 << 10 | 1 << 9, false), "FSR 3 as the rebuilt one");
        assert!(!rebuilds(1 << 11, false) && rebuilds(1 << 11, true) && rebuilds(1 << 11 | 1 << 9, false), "and DLSS");
        assert!(rebuilds(1 << 9, false) && rebuilds(1 << 9, true) && !rebuilds(1 | 85 << 1, true));
    }

    /// Over its round the view's moves cover the scene's pixel evenly: their mean is its middle, and every quarter of it
    /// gets its share.
    #[test]
    fn the_jitter_covers_a_pixel_evenly() {
        let p: Vec<[f32; 2]> = (1..=32).map(halton).collect();
        for a in 0..2 {
            assert!((p.iter().map(|q| q[a]).sum::<f32>() / 32.0 - 0.5).abs() < 0.03);
        }
        for (x, y) in [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)] {
            let n = p.iter().filter(|q| (x..x + 0.5).contains(&q[0]) && (y..y + 0.5).contains(&q[1])).count();
            assert!((7..=9).contains(&n), "{n} of 32 at {x} {y}");
        }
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
        s.set(S::Aa, 2.0);
        assert_eq!(post(&none, &s), 40 << 1 | 1 << 9);
        assert_eq!(post(&a, &s), 100 << 1, "the argument wins");
        s.set(S::Aa, 0.0);
        s.set(S::Upscaling, 1.0);
        assert_eq!(post(&a, &s), 100 << 1 | 1 << 8);
        assert_eq!(post(&crate::Args(std::iter::once(("upscale".into(), "fsr1".into())).collect()), &s) >> 8, 0);
    }

    #[test]
    fn a_card_without_dlss_gets_the_next_best() {
        assert_eq!([0, 1, 2, 3].map(|u| can(u, false, false)), [0, 1, 2, 3]);
        assert_eq!([0, 1, 2, 3].map(|u| can(u, true, false)), [0, 1, 2, 2]);
        assert_eq!([0, 1, 2, 3].map(|u| can(u, true, true)), [0, 1, 1, 1]);
        assert_eq!([0, 1, 2, 3].map(|u| can(u, false, true)), [0, 1, 1, 3]);
    }

    #[test]
    fn the_sharpness_remakes_the_targets_only_under_a_scale() {
        assert!(!differs((100, 1 | 40 << 1), (100, 1 | 85 << 1)));
        assert!(differs((100, 40 << 1), (100, 1 | 40 << 1)));
        assert!(differs((77, 40 << 1), (77, 85 << 1)));
        assert!(differs((100, 40 << 1 | 1 << 9), (100, 85 << 1 | 1 << 9)), "TAA is sharpened at 100 % too");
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
    fn dynamic_resolution_finds_a_scale_and_stays_there() {
        // a card that needs 2 ms and 10 ms a full picture, held to 8 ms: 77 % is the most that fits
        let mut d = Dynamic::default();
        let (mut pct, mut turns, mut full) = (100, 0, 10.0);
        let mut run = |d: &mut Dynamic, most, full: f64| {
            for _ in 0..3600 {
                let was = pct;
                let ms = 2.0 + full * (pct as f64 / 100.0).powi(2);
                pct = d.step(most, ms, 8.0, ms.max(8.0) / 1000.0);
                turns += (was != pct) as u32;
            }
            (pct, std::mem::take(&mut turns))
        };
        assert_eq!(run(&mut d, 100, full), (77, 2), "100, 85, 77: one step at a time and no way back and forth");
        full = 3.0;
        assert_eq!(run(&mut d, 100, full).0, 100, "room again");
        assert_eq!(run(&mut d, 77, full).0, 77, "never over the setting");
        assert_eq!(run(&mut d, 77, 100.0).0, 50, "and no lower than the least");
        let mut d = Dynamic::default();
        assert!((0..3600).all(|_| d.step(100, 7.9, 8.0, 0.008) == 100), "a card clocked down to just fit, no frame late");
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
