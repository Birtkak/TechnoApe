//! The frame's passes: the G-buffer, the light, the screen, and when each ran.
use super::*;

/// What the passes draw besides the frame's lists: the camera, the sky, the clouds and the air as this frame has them.
pub(super) struct Scene<'a> {
    pub p: &'a Pose,
    pub vp: Mat4,
    pub jit: [f32; 2],
    pub cf: usize,
    pub air: f32,
    pub sky: wgpu::Color,
    pub flash: f32,
    pub in_lava: bool,
    pub tune: (bool, [f32; 4], [f32; 4], [f32; 4]),
    pub movers: &'a [crate::gi::Mover],
    pub cl: [[f32; 4]; 9],
    pub atmo: [[f32; 4]; 2],
    pub murk: [[f32; 4]; 6],
    pub deep: crate::deep::Gpu,
    pub aura: [[f32; 4]; 4],
    pub blaze: [f32; 4],
    pub jets: crate::gi::Jets,
    pub veil: [[f32; 4]; 4],
    pub aur: crate::aurora::Gpu,
    /// The gas's own fog: `vfog` with the morning fog in it.
    pub gas_fog: Option<[[f32; 4]; 3]>,
    pub clouds_on: bool,
    pub clouds_seen: bool,
    pub aurora_on: bool,
    pub ring: f32,
    /// The light texels' table is used.
    pub tl: bool,
    pub vfog: Option<[[f32; 4]; 3]>,
    /// The window's picture and its view.
    pub frame: &'a wgpu::SurfaceTexture,
    pub fview: &'a wgpu::TextureView,
}

/// The GPU's clock written between the passes: the ring's slot in use, or none (no timestamps, or the slot still pending).
pub(super) struct Stamps {
    pub slot: Option<usize>,
    pub qs: Option<wgpu::QuerySet>,
    /// `gbsplit=1`: the G-buffer's and the screen's parts timed too, in slots 8 and up.
    pub split: bool,
}

impl Stamps {
    pub(super) fn at(&self, enc: &mut wgpu::CommandEncoder, k: usize) {
        if let (Some(i), Some(qs), true) = (self.slot, &self.qs, k < 8 || self.split) {
            enc.write_timestamp(qs, (i * TS_N + k) as u32);
        }
    }
}

impl App {
    /// A finished timestamp slot read into the run's numbers; the slot this frame may write.
    pub(super) fn gpu_times(&mut self, measuring: bool, gbsplit: bool) -> Option<usize> {
        let gpu = self.gpu.as_ref().unwrap();
        let mut ts_use = None;
        if let Some((_, _, ring)) = &gpu.ts {
            let i = self.ts_slot % TS_RING;
            let (rb, flag, pending) = &ring[i];
            if *pending {
                if flag.load(Ordering::Acquire) {
                    let data = rb.slice(..).get_mapped_range().unwrap();
                    let v: Vec<u64> = bytemuck::cast_slice(&data).to_vec();
                    drop(data);
                    rb.unmap();
                    let ms = |a: u64, b: u64| b.wrapping_sub(a) as f64 * gpu.ts_period as f64 / 1e6;
                    // the old gpu_ms (G-buffer start to screen end) stays comparable; the stages are new
                    let old = ms(v[1], v[7]);
                    let f = self.ts_frames[i];
                    let gap = match self.gpu_end {
                        Some((pf, end)) if pf + 1 == f => ms(end, v[0]),
                        _ => f64::NAN,
                    };
                    self.gpu_end = Some((f, v[7]));
                    let st: Vec<f64> = (0..7).map(|k| ms(v[k], v[k + 1])).chain([ms(v[0], v[7]), gap]).collect();
                    if old < 1000.0 {
                        if measuring {
                            self.samples.gpu_ms.push(old as f32);
                            let g = &mut self.samples.gpu_st;
                            g.resize(GPU_STAGES.len(), Vec::new());
                            for (k, x) in st.iter().enumerate() {
                                if x.is_finite() {
                                    g[k].push(*x as f32);
                                }
                            }
                            // the G-buffer's draw groups: from its start (1) through slots 8..18 to its end (2); a slot never
                            // written (the Studio's bare view draws no land) reads 0
                            let at: Vec<u64> = if gbsplit { [v[1]].into_iter().chain(v[8..8 + crate::gpu::GB_STAGES.len() - 1].iter().copied()).chain([v[2]]).collect() } else { Vec::new() };
                            // the screen's parts: from its start (6) through slots 19.. to its end (7)
                            let sc: Vec<u64> = if gbsplit { [v[6]].into_iter().chain(v[19..19 + crate::gpu::SC_STAGES.len() - 1].iter().copied()).chain([v[7]]).collect() } else { Vec::new() };
                            if gbsplit && !sc.contains(&0) {
                                let st = &mut self.samples.sc_st;
                                st.resize(crate::gpu::SC_STAGES.len(), Vec::new());
                                for k in 0..crate::gpu::SC_STAGES.len() {
                                    st[k].push(ms(sc[k], sc[k + 1]) as f32);
                                }
                            }
                            if gbsplit && !at.contains(&0) {
                                let gb = &mut self.samples.gb_st;
                                gb.resize(crate::gpu::GB_STAGES.len(), Vec::new());
                                for k in 0..crate::gpu::GB_STAGES.len() {
                                    gb[k].push(ms(at[k], at[k + 1]) as f32);
                                }
                            }
                        }
                        if let Some(s) = self.samples.spikes.iter_mut().find(|s| s.0 == f) {
                            s.2 = Some(GPU_STAGES.iter().zip(&st).map(|(n, x)| format!("\"{n}\":{:.2}", if x.is_finite() { *x } else { -1.0 })).collect::<Vec<_>>().join(","));
                        }
                    }
                    self.gpu_last = old;
                    self.gpu_all = ms(v[0], v[7]);
                    ts_use = Some(i);
                }
            } else {
                ts_use = Some(i);
            }
        }
        ts_use
    }

    /// Everything seen, into `enc`: the world unless the map covers it, then the screen.
    pub(super) fn draw_scene(&mut self, enc: &mut wgpu::CommandEncoder, ts: &Stamps, lists: &Lists, s: &Scene) {
        // the map covers the whole screen with its own picture: the world behind it is not drawn
        let map_only = self.map_only();
        let gas = self.fx_n..self.fx_n + if s.in_lava { 0 } else { self.gas_fx_n };
        if map_only {
            // the light's history would otherwise carry the world from before the map into its first frame after
            self.gi.as_mut().unwrap().drop_history();
            self.sun_keep.drop_history();
            for k in [2usize, 3, 4, 5, 6].into_iter().chain(8..=25) {
                ts.at(enc, k);
            }
        } else {
            self.draw_world(enc, ts, lists, s, gas.clone());
        }
        self.draw_screen(enc, ts, lists, s, gas, map_only);
    }

    /// The G-buffer: the sky, the terrain, the models and the effects; then the light on it (`Gi::record`).
    pub(super) fn draw_world(&mut self, enc: &mut wgpu::CommandEncoder, ts: &Stamps, lists: &Lists, s: &Scene, gas: std::ops::Range<u32>) {
        let stamp = |enc: &mut wgpu::CommandEncoder, k: usize| ts.at(enc, k);
        let gbsplit = ts.split;
        let Lists { args, cut_args, fluff_args, still_args, .. } = lists;
        let (asks, pre) = (lists.asks, lists.pre);
        let Scene { p, vp, jit, cf, sky, flash, tune, cl, atmo, tl, vfog, .. } = *s;
        let (gpu, gi) = (self.gpu.as_ref().unwrap(), self.gi.as_mut().unwrap());
        let [tdirect, talbedo, tgbuf] = gi.targets();
        // the Studio's view with no background: a plain grey where the sky and the land would be
        const BARE: wgpu::Color = wgpu::Color { r: 0.3, g: 0.3, b: 0.32, a: 1.0 };
        let bare = self.view.as_ref().is_some_and(|v| v.bare);
        let target = |view, clear| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
            })
        };
        if tl {
            enc.clear_buffer(&gpu.tl_h, 0, None);
        }
        let kept = |view| {
            Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })
        };
        // The effects' cubes, a ship's hull among them. Aboard one they come before the land: what the walls hide is never lit.
        let cubes = 0..self.fx_n - self.shade_n - self.plan_n;
        let hull_first = self.aboard.is_some_and(|a| a.1.elapsed().as_secs_f64() < 0.3) && !cubes.is_empty() && !bare && self.args.get("hull_first", 1) == 1;
        let clear = [target(tdirect, if bare { BARE } else { sky }), target(talbedo, wgpu::Color::TRANSPARENT), target(tgbuf, wgpu::Color::TRANSPARENT)];
        if hull_first {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hull"),
                color_attachments: &clear,
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gpu.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_bind_group(0, &gpu.bind, &[]);
            rp.set_pipeline(&gpu.fx_pipeline);
            rp.draw(0..36, cubes.clone());
        }
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("gbuffer"),
            color_attachments: &if hull_first { [kept(tdirect), kept(talbedo), kept(tgbuf)] } else { clear },
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &gpu.depth,
                depth_ops: Some(wgpu::Operations { load: if hull_first { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(0.0) }, store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_bind_group(0, &gpu.bind, &[]);
        // the crowns' fluff (ADR 0090); `fluff=0` leaves it out to measure it
        let fluff = self.args.get("fluff", 1) == 1;
        let prepass = self.args.get("prepass", 1) == 1;
        // the models (ADR 0047): one draw per part, one instance per piece
        let models = |rp: &mut wgpu::RenderPass, pl: &wgpu::RenderPipeline| {
            if self.models.draws.is_empty() {
                return;
            }
            rp.set_pipeline(pl);
            rp.set_index_buffer(gpu.quad_index.slice(..), wgpu::IndexFormat::Uint32);
            for d in &self.models.draws {
                for q in (0..d.quads).step_by(QUAD_INDEX as usize) {
                    rp.draw_indexed(0..(d.quads - q).min(QUAD_INDEX) * 6, q as i32 * 4, d.first..d.first + d.count);
                }
            }
        };
        // (their depth before the land's: the land behind a hall of machines or a ship's cabin is never lit; `models_first=0` after it)
        let models_first = prepass && self.args.get("models_first", 1) == 1;
        if models_first {
            models(&mut rp, &gpu.model_depth_pipeline);
        }
        if bare {
            // (the land is still there for the light: only its picture is left out)
        } else {
            // Cutout blocks' depth first, plants too (ADR 0103: ground under grass is never shaded), then terrain,
            // then their colour where their depth is (ADR 0090); all indexed over `quad_index` (ADR 0103).
            rp.set_index_buffer(gpu.quad_index.slice(..), wgpu::IndexFormat::Uint32);
            let mdi = self.args.get("mdi", 1) == 1;
            let each = |rp: &mut wgpu::RenderPass, p: &wgpu::RenderPipeline, at: u64, list: &[DrawIndexed]| {
                if list.is_empty() {
                    return;
                }
                rp.set_pipeline(p);
                if mdi {
                    rp.multi_draw_indexed_indirect(&gpu.indirect, at, list.len() as u32);
                } else {
                    for d in list {
                        rp.draw_indexed(0..d.index_count, d.base_vertex, d.first_instance..d.first_instance + 1);
                    }
                }
            };
            let no: &[DrawIndexed] = &[];
            // the G-buffer's pass again over what it drew so far (the light texels' table between, or `gbsplit=1`)
            macro_rules! reopen {
                () => {{
                    let load = |view| {
                        Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })
                    };
                    let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("gbuffer lit"),
                        color_attachments: &[load(tdirect), load(talbedo), load(tgbuf)],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &gpu.depth,
                            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    rp.set_bind_group(0, &gpu.bind, &[]);
                    rp.set_index_buffer(gpu.quad_index.slice(..), wgpu::IndexFormat::Uint32);
                    rp
                }};
            }
            // `gbsplit=1`: the pass cut after a draw group and timed (slot 8 + k, gpu.rs GB_STAGES)
            macro_rules! cut {
                ($k:expr) => {
                    if gbsplit {
                        drop(rp);
                        stamp(enc, 8 + $k);
                        rp = reopen!();
                    }
                };
            }
            // the land's depth first, so its costly light (`fs`) runs once a pixel; `prepass=0` the old one pass
            if prepass {
                each(&mut rp, &gpu.land_depth_pipeline, IND_LAND, &args[..pre]);
            }
            cut!(0);
            each(&mut rp, &gpu.cut_depth_pipeline, IND_CUT, &cut_args);
            cut!(1);
            each(&mut rp, &gpu.fluff_depth_pipeline, IND_FLUFF, if fluff { &fluff_args } else { no });
            cut!(2);
            each(&mut rp, &gpu.still_depth_pipeline, IND_STILL, &still_args);
            cut!(3);
            if tl {
                // the seen land asks for its light texels, each is lit once, and the lit pass goes on in a pass
                // of its own (the table's writes done before it reads them)
                each(&mut rp, &gpu.land_request_pipeline, IND_LAND, &args[..asks]);
                drop(rp);
                stamp(enc, 12);
                {
                    let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("light texels"), timestamp_writes: None });
                    cp.set_pipeline(&gpu.tl_pipeline);
                    cp.set_bind_group(0, &gpu.bind, &[]);
                    cp.dispatch_workgroups((crate::gpu::TL_TEXELS / 64) as u32, 1, 1);
                }
                stamp(enc, 13);
                rp = reopen!();
            }
            if gbsplit && !tl {
                drop(rp);
                stamp(enc, 12);
                stamp(enc, 13);
                rp = reopen!();
            }
            let lit = if prepass { pre } else { 0 };
            each(&mut rp, &gpu.land_lit_pipeline, IND_LAND, &args[..lit]);
            cut!(6);
            each(&mut rp, &gpu.pipeline, IND_LAND + lit as u64 * 20, &args[lit..]);
            // The sky, only where nothing drawn so far is nearer (depth 0, the pass's clear; cutouts' depth is
            // there already). Crack shots and the Studio's view with no background keep the plain clear colour.
            if self.shot.is_none() || self.args.0.contains_key("stops") {
                rp.set_pipeline(&gpu.sky_pipeline);
                rp.draw(0..3, 0..1);
            }
            cut!(7);
            each(&mut rp, &gpu.cut_lit_pipeline, IND_CUT, &cut_args);
            cut!(8);
            each(&mut rp, &gpu.fluff_lit_pipeline, IND_FLUFF, if fluff { &fluff_args } else { no });
            cut!(9);
            each(&mut rp, &gpu.still_pipeline, IND_STILL, &still_args);
            cut!(10);
        }
        // (`prepass=0`: the old single pass, every covered face lit)
        if prepass {
            if !models_first {
                models(&mut rp, &gpu.model_depth_pipeline);
            }
            models(&mut rp, &gpu.model_pipeline);
        } else {
            models(&mut rp, &gpu.model_pipeline_one);
        }
        // the rocks between the worlds, over the sky (`rocks=0`: none, to compare; it leaves its own bind group, so last)
        if !bare {
            self.rocks.draw(&mut rp, &gpu.rocks);
        }
        drop(rp);
        // the kept shadows this picture's strewn pixels asked for, traced for the next (`sk_trace`; none asked, no groups)
        enc.copy_buffer_to_buffer(&gpu.sk_asks, 4, &gpu.sk_args, 0, 12);
        {
            let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("kept shadows"), timestamp_writes: None });
            cp.set_pipeline(&gpu.sk_pipeline);
            cp.set_bind_group(0, &gpu.bind, &[]);
            cp.dispatch_workgroups_indirect(&gpu.sk_args, 0);
        }
        stamp(enc, 2);
        // the effects (ADR 0031): over the terrain into the same G-buffer, in a pass of their own to time it
        if self.fx_n > 0 {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fx"),
                color_attachments: &[kept(tdirect), kept(talbedo), kept(tgbuf)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gpu.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_bind_group(0, &gpu.bind, &[]);
            if !hull_first {
                rp.set_pipeline(&gpu.fx_pipeline);
                rp.draw(0..36, cubes);
            }
            if self.shade_n > 0 {
                rp.set_pipeline(&gpu.shade_pipeline);
                rp.draw(0..6, self.fx_n - self.shade_n..self.fx_n);
            }
        }
        // the gas's light, once a billow, and its shadows (ADR 0400)
        if !gas.is_empty() {
            gi.gas_lit(&gpu.queue, enc, &gpu.bind, s.gas_fog, tune.2, flash, gas.clone());
        }
        stamp(enc, 3);
        gi.record(&gpu.queue, enc, vp, p.pos, cf, self.shot.is_some(), s.movers, jit, tune, cl, atmo, s.murk, s.aura, s.blaze, s.deep, s.jets, s.veil, s.aur, &mut |e, k| stamp(e, 4 + k));
        if let Some(f) = vfog {
            gi.fog_march(&gpu.queue, enc, f, &gpu.bind);
        }
        stamp(enc, 6);
    }

    /// The screen: the clouds, the light put together, the water, the glass and the gas, then the outline and the HUD.
    pub(super) fn draw_screen(&mut self, enc: &mut wgpu::CommandEncoder, ts: &Stamps, lists: &Lists, s: &Scene, gas: std::ops::Range<u32>, map_only: bool) {
        let stamp = |enc: &mut wgpu::CommandEncoder, k: usize| ts.at(enc, k);
        let gbsplit = ts.split;
        let Lists { glass_args, sea_args, sea_dist, sea_span, .. } = lists;
        let Scene { cf, air, in_lava, cl, clouds_on, clouds_seen, aurora_on, ring, vfog, .. } = *s;
        let fov_y = (self.fov() as f32).to_radians();
        let (gpu, gi) = (self.gpu.as_ref().unwrap(), self.gi.as_mut().unwrap());
        // `gbsplit=1`: the screen's stage cut into its parts too (slot 19 + k, gpu.rs SC_STAGES)
        let sc = |enc: &mut wgpu::CommandEncoder, k: usize| {
            if gbsplit {
                stamp(enc, 19 + k);
            }
        };
        // The clouds' march at half resolution (ADR 0206), counted in the screen stage; `clouds_res=full` keeps the
        // per-pixel march to compare, `clouds_res=half` that of every half-resolution pixel.
        let clouds_half = self.args.0.get("clouds_res").is_none_or(|v| v != "full");
        if !map_only && clouds_seen && clouds_half {
            gi.clouds_half(enc, self.args.0.get("clouds_res").is_some_and(|v| v == "half"));
        }
        sc(enc, 0);
        // (where `fs_water` reads it; from under the sea's level too, in a low pool)
        if !map_only && clouds_on && cl[7][3] > 0.0 && cf == 0 && air > 0.5 && (!sea_args.is_empty() || self.wquad_n > 0) {
            gi.clouds_mirror(enc);
        }
        sc(enc, 1);
        if !map_only {
            gi.composite_pass(enc);
        }
        sc(enc, 2);
        // the sea, the water and the glass, each by its pipeline (with no background the sea goes with the land); of the
        // sea, finely cut far out, only the chunks nearer than `till` when given
        let bare = in_lava || self.view.as_ref().is_some_and(|v| v.bare);
        let mdi = self.args.get("mdi", 1) == 1;
        // (what the land hides of the sea left out; `sea_cull=0` draws it all)
        if !map_only && !bare && mdi && !sea_args.is_empty() && self.args.get("sea_cull", 1) == 1 {
            gpu.sea_cull.record(&gpu.queue, enc, &gpu.bind, sea_args, sea_span);
        }
        let clear = |rp: &mut wgpu::RenderPass, [sea, water, glass]: [&wgpu::RenderPipeline; 3], till: Option<f32>| {
            if !sea_args.is_empty() && !bare {
                rp.set_pipeline(sea);
                rp.set_index_buffer(gpu.quad_index.slice(..), wgpu::IndexFormat::Uint32);
                if mdi && till.is_none() {
                    rp.multi_draw_indexed_indirect(&gpu.indirect, IND_SEA, sea_args.len() as u32);
                } else {
                    for (d, _) in sea_args.iter().zip(sea_dist).filter(|(_, &at)| till.is_none_or(|t| at <= t)) {
                        rp.draw_indexed(0..d.index_count, d.base_vertex, d.first_instance..d.first_instance + d.instance_count);
                    }
                }
            }
            if self.wquad_n > 0 && !bare {
                rp.set_pipeline(water);
                rp.draw(0..self.wquad_n * 6, 0..1);
            }
            if !glass_args.is_empty() && !bare {
                rp.set_pipeline(glass);
                rp.set_index_buffer(gpu.quad_index.slice(..), wgpu::IndexFormat::Uint32);
                if mdi {
                    rp.multi_draw_indexed_indirect(&gpu.indirect, IND_GLASS, glass_args.len() as u32);
                } else {
                    for d in glass_args {
                        rp.draw_indexed(0..d.index_count, d.base_vertex, d.first_instance..d.first_instance + 1);
                    }
                }
            }
        };
        // with gas in the world, how near the first of those is (cleared when there is none)
        let veiled = !gas.is_empty() && !bare && (!sea_args.is_empty() || self.wquad_n > 0 || !glass_args.is_empty());
        if !map_only && !gas.is_empty() {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("veil"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: gi.veil(), depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_bind_group(0, &gpu.bind, &[]);
            clear(&mut rp, gpu.veil_pipelines.each_ref(), Some(self.fx.gas_far()));
        }
        sc(enc, 3);
        let [_, talbedo, tgbuf] = gi.targets();
        let thrown = if map_only || bare { None } else { self.glints.seen(&gpu.device, talbedo, tgbuf) };
        // the screen: direct and bounced light, then the water and the overlays over it; under a render scale
        // the scene's target, upscaled to the window before the overlays (ADR 0272)
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("screen"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: gpu.up.as_ref().map_or(s.fview, |u| &u.scene),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &gpu.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: if gbsplit || crate::upscale::fsr3() || crate::upscale::dlss() { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard } }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        // (`gbsplit=1`: the screen's pass cut after a part and timed, then opened again over what it drew)
        macro_rules! sc_cut {
            ($k:expr) => {
                if gbsplit {
                    drop(rp);
                    stamp(enc, 19 + $k);
                    rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("screen"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: gpu.up.as_ref().map_or(s.fview, |u| &u.scene),
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &gpu.depth,
                            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    rp.set_bind_group(0, &gpu.bind, &[]);
                }
            };
        }
        if !map_only {
        gi.composite(&mut rp);
        rp.set_bind_group(0, &gpu.bind, &[]);
        if let Some(seen) = &thrown {
            self.glints.pools(&mut rp, seen);
        }
        self.glints.bulbs(&mut rp);
        let sky = |rp: &mut wgpu::RenderPass<'_>| {
            if clouds_seen || aurora_on || ring > 0.0 {
                gi.clouds(rp, clouds_seen && clouds_half);
                // what comes after it draws with the globals at group 0 again
                rp.set_bind_group(0, &gpu.bind, &[]);
            }
        };
        // from under the clouds they are behind the water and the glass, and behind the gas behind those
        // shortcut: from up among them they are drawn over a pane too; when anyone builds up there, split them at the veil
        let under = Vec3::from_slice(&cl[0][..3]).length() < cl[0][3] as f32 + crate::weather::CL_BASE as f32;
        if under {
            // (an engine's fire over the clouds lies behind them, all other fire over what has no depth of its own: clouds, fog and smoke)
            self.flames.draw(&gpu.device, &mut rp, tgbuf, Some(true));
            sky(&mut rp);
            rp.set_bind_group(0, &gpu.bind, &[]);
        }
        // the opaque fluids' depth first: the sea, the water and their own sheets behind them are not shaded
        if self.wquad_opaque && self.wquad_n > 0 && !in_lava && !self.view.as_ref().is_some_and(|v| v.bare) {
            rp.set_pipeline(&gpu.opaque_pipeline);
            rp.draw(0..self.wquad_n * 6, 0..1);
        }
        if veiled {
            gi.gas(&mut rp, true, gas.clone());
        }
        sc_cut!(4);
        // from over the clouds: no water or glass is shaded where they hide it whole (not with anything drawn after that
        // tests this depth: the gas, its cells, the outline); `clouds_hide=0` shades it all
        if !under && clouds_seen && clouds_half && gas.is_empty() && self.gas_n == 0 && self.overlays.count() == [0; 2] && self.ghost_n == 0 && self.plan_n == 0 && self.models.ghosts.is_empty() && self.args.get("clouds_hide", 1) == 1 {
            gi.clouds_hide(&mut rp);
            rp.set_bind_group(0, &gpu.bind, &[]);
        }
        // glass over the water (ADR 0081; shortcut: glass under the water's surface draws over it; when
        // anyone builds under water, sort the two by chunk)
        clear(&mut rp, [&gpu.sea_pipeline, &gpu.water_pipeline, &gpu.glass_pipeline], None);
        sc_cut!(5);
        if vfog.is_some() {
            gi.fog_up(&mut rp);
            rp.set_bind_group(0, &gpu.bind, &[]);
        }
        if !in_lava {
            self.glints.points(&mut rp);
        }
        if !under {
            sky(&mut rp);
        }
        if s.veil[1][3] > 0.0 || s.veil[2][3] > 0.0 {
            gi.veil_up(&mut rp);
            rp.set_bind_group(0, &gpu.bind, &[]);
        }
        sc_cut!(6);
        // the blocks still to place, seen through ([draft]): both kinds' depth, then both their colours, so the nearest shows alone
        // (not in photo mode, nor the gas's boxes and the outline)
        let bare = self.photo.is_some();
        for k in 0..if bare { 0 } else { 2 } {
            if self.plan_n > 0 {
                rp.set_pipeline(&gpu.plan_pipelines[0][k]);
                rp.draw(0..36, self.fx_n - self.shade_n - self.plan_n..self.fx_n - self.shade_n);
            }
            if !self.models.ghosts.is_empty() {
                rp.set_pipeline(&gpu.plan_pipelines[1][k]);
                rp.set_index_buffer(gpu.quad_index.slice(..), wgpu::IndexFormat::Uint32);
                for d in &self.models.ghosts {
                    for q in (0..d.quads).step_by(QUAD_INDEX as usize) {
                        rp.draw_indexed(0..(d.quads - q).min(QUAD_INDEX) * 6, q as i32 * 4, d.first..d.first + d.count);
                    }
                }
            }
        }
        // Gas billows, seen through (ADR 0397): over clouds; earlier ones light themselves (`cs_puff`).
        if !gas.is_empty() {
            gi.gas(&mut rp, false, gas);
        }
        rp.set_bind_group(0, &gpu.bind, &[]);
        self.flames.draw(&gpu.device, &mut rp, tgbuf, under.then_some(false));
        // the overlays' marks: behind walls first, faint, then what is in sight: the solid ones, which hide those
        // behind them, and the shells round machines, which hide nothing
        let marks = self.overlays.count();
        for (pipe, kind) in [(0, 0), (0, 1), (1, 0), (2, 1)].into_iter().filter(|p| marks[p.1] > 0 && !bare) {
            rp.set_pipeline(&gpu.mark_pipelines[pipe]);
            rp.set_vertex_buffer(0, gpu.mark_bufs[kind].borrow().slice(..));
            rp.draw(0..marks[kind], 4..5);
        }
        if self.gas_n > 0 && !bare {
            rp.set_pipeline(&gpu.gas_pipeline);
            rp.set_vertex_buffer(0, gpu.gas_buf.borrow().slice(..));
            rp.draw(0..self.gas_n, 4..5); // the middle of ghost_vs's nine: no pixel offset
        }
        }
        if let Some(up) = &gpu.up {
            drop(rp);
            let k = if up.grown.is_some() { gi.rebuild(enc, fov_y) } else { 0 };
            rp = up.record(enc, s.fview, k);
            rp.set_bind_group(0, &gpu.bind, &[]);
        }
        // the map's frame drew nothing before this, so without the upscale no pass has set the globals at group 0
        rp.set_bind_group(0, &gpu.bind, &[]);
        // hud=0: a film's frames without the outline, the HUD and the menus
        let hud = self.args.get("hud", 1) == 1;
        if self.ghost_n > 0 && hud && self.photo.is_none() {
            // (without an upscaler this is still the pass whose clouds and gas had groups of their own)
            rp.set_bind_group(0, &gpu.bind, &[]);
            rp.set_pipeline(&gpu.ghost_pipeline);
            rp.set_vertex_buffer(0, gpu.ghost_buf.slice(..));
            rp.draw(0..self.ghost_n, 9..18); // nine times, a pixel apart: overlay.wgsl ghost_vs
        }
        if self.ui_n > 0 && hud {
            rp.set_pipeline(&gpu.ui_pipeline);
            rp.set_vertex_buffer(0, gpu.ui_buf.borrow().slice(..));
            // (the ship's drawing and a guide's picture each lie over the rects before them and under those after, guide.rs)
            let mut from = 0;
            for pic in [&self.shipcheck.pic, &self.guide.pic] {
                let mut pic = pic.borrow_mut();
                pic.upload(&gpu.device, &gpu.queue, s.frame.texture.format());
                let Some(at) = pic.place.map(|p| (p.0 as u32).min(self.ui_n)) else { continue };
                rp.draw(0..6, from..at);
                pic.draw(&mut rp, w() as f32, h() as f32);
                rp.set_bind_group(0, &gpu.bind, &[]);
                rp.set_pipeline(&gpu.ui_pipeline);
                from = at;
            }
            rp.draw(0..6, from..self.ui_n);
        }
    }
}
