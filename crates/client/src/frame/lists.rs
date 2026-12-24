//! What of the land, the sea, the plants and the glass is drawn this frame.
use super::*;

/// The frame's draws by pipeline, near to far (glass far to near), and what the ray tracing takes.
#[derive(Default)]
pub(super) struct Lists {
    /// Chunk-table entries only for new meshes (ADR 0025, B) or moved body slots.
    pub table: Vec<(u32, ChunkGpu)>,
    pub args: Vec<DrawIndexed>,
    pub cut_args: Vec<DrawIndexed>,
    pub fluff_args: Vec<DrawIndexed>,
    pub glass_args: Vec<DrawIndexed>,
    pub still_args: Vec<DrawIndexed>,
    pub sea_args: Vec<DrawIndexed>,
    /// How far each of `sea_args` is.
    pub sea_dist: Vec<f32>,
    /// The layers the water of each lies between.
    pub sea_span: Vec<[f32; 2]>,
    pub insts: Vec<rt::Inst>,
    pub nquads: u64,
    /// How many of `args` ask for their light texels, and how many have a depth prepass of their own.
    pub asks: usize,
    pub pre: usize,
}

impl App {
    /// The draws of the chunks `draws` (nearest first within each list); `moved`: the bodies whose slot is another now.
    pub(super) fn draw_lists(&mut self, p: &Pose, view: &View, draws: &[DrawChunk], moved: &[u16]) -> Lists {
        let mut table: Vec<(u32, ChunkGpu)> = Vec::new();
        let mut args: Vec<(f32, DrawIndexed)> = Vec::with_capacity(draws.len());
        let mut sea_args: Vec<DrawIndexed> = Vec::new();
        let mut sea_dist: Vec<f32> = Vec::new();
        let mut sea_span: Vec<[f32; 2]> = Vec::new();
        let mut cut_args: Vec<(f32, DrawIndexed)> = Vec::new();
        let mut fluff_args: Vec<(f32, DrawIndexed)> = Vec::new();
        let mut glass_args: Vec<(f32, DrawIndexed)> = Vec::new();
        let mut still_args: Vec<(f32, DrawIndexed)> = Vec::new();
        let mut nquads = 0u64;
        let mut insts: Vec<rt::Inst> = Vec::with_capacity(draws.len());
        let frame_no = self.streamer.frame;
        // `facing=0` draws the faces that look away from the camera too, to measure what leaving them out saves
        let all_ways = self.args.0.get("facing").is_some_and(|v| v == "0");
        let no_cast = self.args.0.get("plant_shadows").is_some_and(|v| v == "0");
        let px = self.fov().to_radians() / h() as f64;
        let plants_far = PLANTS_FAR[self.vegetation()];
        let fluff_far = fluff_reach(&self.args, self.zoom);
        for d in draws.iter().take(MAX_CHUNKS) {
            let k = d.key;
            let Some(gs) = crate::gpu::slot(k.body) else { continue };
            // the lattice its quads were merged in (ADR 0025 I2), as log2 at bit 16
            let lat = if self.streamer.opts.greedy { self.world.bodies[k.body as usize].lattice(k.level) } else { 1 };
            // fast leaves of level 0 (meshed as a shell, no ray_cut): the BLAS's second geometry too, whole blocks
            // to a ray unless bare, when it takes the twigs (ADR 0090; info bit 18, shader.wgsl `hit_empty`)
            let shell = k.level == 0 && d.ray_cut == 0 && d.cut > 0;
            let info = k.face as u32 | (k.level as u32) << 3 | (gs as u32) << 8 | lat.trailing_zeros() << 16 | (shell as u32) << 18;
            let (ci, new) = self.slots.get(d.off, frame_no);
            assert!((ci as usize) < MAX_CHUNKS, "chunk table full");
            if new {
                if self.slots.facing.len() <= ci as usize {
                    self.slots.facing.resize(ci as usize + 1, Default::default());
                }
                self.slots.facing[ci as usize] = self.streamer.facing(&k).unwrap_or_else(|| self.world.bodies[k.body as usize].facing(k));
            }
            // Cutout quads (ADR 0088): holes open on level 0, fast or fancy (coarse levels one opaque colour); to a
            // ray, the BLAS's second geometry: fancy leaves take texels, fast ones whole blocks unless bare. Old chunks
            // keep their split until re-meshed.
            let (draw_cut, ray_cut) = (d.cut, if shell { d.cut } else { d.ray_cut });
            // the GPU counts a body's layers from the floor of the worlds before the mantle (`BodyGpu::r0`, ADR
            // 0152): the shaders' hashes, light seeds and f32 positions are an old world's, so its surface looks the same
            let base: [i32; 3] = (k.base() - glam::IVec3::Z * self.world.bodies[k.body as usize].mantle).into(); // as `gpu_r0`
            if new || moved.contains(&k.body) {
                table.push((ci, ChunkGpu { base, info, off: d.off, opq: d.len - d.water - d.still - ray_cut - d.glass, clim: d.clim, sto: d.len - d.water - d.still }));
            }
            // the still models' and plants' quads lie between the land's and the sea's: they cast shadows (ADR 0091)
            let land = d.len - d.water - d.still;
            // `plant_shadows=0` leaves them out, to measure what they cost (ADR 0091)
            let cast = if no_cast { 0 } else { d.still };
            // (a little past their reach: a plant stands in its column but leans out of it)
            let grass = d.dist < plants_far + 4.0;
            if land + cast > 0 {
                // the cutout (as `ray_cut` says), glass and still quads are the BLAS's second geometry, not opaque
                // (ADR 0069, 0081, 0090, 0091): [cut][glass][still] at the land's end, contiguous whether cut is in or not
                insts.push(rt::Inst { off: d.off, land: land + cast, cut: ray_cut + d.glass + cast, still: cast, low: cast.min(d.low), near: grass, dist: d.dist, base, info, body: gs as u16, ci });
            }
            if d.hidden {
                continue;
            }
            // the opaque quads, then the cutout blocks' through the pipeline that discards (ADR 0069)
            let opq = land - draw_cut - d.glass;
            debug_assert_eq!(opq, d.counts.iter().sum::<u32>());
            let (facing, cam) = (&self.slots.facing[ci as usize], view.cam_in(k.body));
            facing_draws(&mut args, d.dist, d.off, &d.counts, |dir| all_ways || facing.sees(dir, cam), ci);
            quad_draws(&mut cut_args, d.dist, d.off + opq, draw_cut, ci);
            // the fluff grows only on the cutout faces that open on air, which lead the cutout quads (ADR 0103)
            if d.dist < fluff_far {
                quad_draws(&mut fluff_args, d.dist, d.off + opq, d.fluff, ci);
            }
            quad_draws(&mut glass_args, d.centre, d.off + opq + draw_cut, d.glass, ci);
            quad_draws(&mut still_args, d.dist, d.off + land, if grass { d.still } else { d.still - d.low }, ci);
            if d.water > 0 {
                // vs_sea draws each sea quad in pieces, one instance each: instance = chunk * SEA_STRIDE + grid + piece,
                // the grid as fine as the chunk's distance needs (`sea_grid`)
                let big = self.sea_big.get(&d.off).map_or(32, |r| crate::gpu::sea_big(r, d.len - d.water));
                let (start, n) = crate::gpu::sea_grid(d.dist, px, self.world.bodies[k.body as usize].radius, k.level, big);
                sea_dist.push(d.dist);
                // (a layer over a coarse cell's top, where that is solid)
                let span = self.sea_big.get(&d.off).map_or([0, 33], |r| crate::gpu::sea_span(r, d.len - d.water));
                let layer = |cells: i8| (base[2] + ((cells as i32) << k.level)) as f32;
                sea_span.push([layer(span[0]), layer(span[1]) + 1.0]);
                // (a chunk's 32^3 cells never hold QUAD_INDEX sea quads)
                debug_assert!(d.water <= QUAD_INDEX);
                let pieces = crate::gpu::sea_pieces(start, n, k.level, big);
                sea_args.push(DrawIndexed { index_count: d.water * 6, instance_count: pieces, first_index: 0, base_vertex: ((d.off + land + d.still) * 4) as i32, first_instance: ci * crate::gpu::SEA_STRIDE + start });
            }
            nquads += d.len as u64;
        }
        // (shortcut: each list holds MAX_CHUNKS draws in its `indirect` region; past that the farthest are dropped when
        // a view holds over 20,000) near to far, so hidden fragments are dropped before tracing (ADR 0025, D).
        args.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        // those near enough for their light texels to span pixels (`tl_worth`), and those with a depth prepass of their own:
        // these, or all of them looking down (`PREPASS_DOWN`)
        let asks = args.partition_point(|a| a.0 < self.args.get("prepass_m", PREPASS_M)).min(MAX_CHUNKS);
        let pre = if -p.fwd.dot(self.world.up_at(p.pos)) > self.args.get("prepass_down", PREPASS_DOWN) { args.len().min(MAX_CHUNKS) } else { asks };
        let args: Vec<DrawIndexed> = args.into_iter().map(|a| a.1).take(MAX_CHUNKS).collect();
        cut_args.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let cut_args: Vec<DrawIndexed> = cut_args.into_iter().map(|a| a.1).take(MAX_CHUNKS).collect();
        fluff_args.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let fluff_args: Vec<DrawIndexed> = fluff_args.into_iter().map(|a| a.1).take(MAX_CHUNKS).collect();
        // glass far to near, so the nearer pane blends over the farther (ADR 0081; inside a chunk unsorted)
        glass_args.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let far = glass_args.len().saturating_sub(MAX_CHUNKS);
        let glass_args: Vec<DrawIndexed> = glass_args.into_iter().map(|a| a.1).skip(far).collect();
        still_args.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let still_args: Vec<DrawIndexed> = still_args.into_iter().map(|a| a.1).take(MAX_CHUNKS).collect();
        Lists { table, args, cut_args, fluff_args, glass_args, still_args, sea_args, sea_dist, sea_span, insts, nquads, asks, pre }
    }
}

impl Lists {
    /// The table and the indirect draws to the GPU.
    pub(super) fn upload(&self, gpu: &Gpu) {
        let Lists { table, args, cut_args, fluff_args, glass_args, still_args, sea_args, .. } = self;
        for (ci, c) in table {
            gpu.queue.write_buffer(&gpu.chunks, (*ci as usize * std::mem::size_of::<ChunkGpu>()) as u64, bytemuck::bytes_of(c));
        }
        if !args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_LAND, bytemuck::cast_slice(&args));
        }
        if !sea_args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_SEA, bytemuck::cast_slice(&sea_args));
        }
        if !cut_args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_CUT, bytemuck::cast_slice(&cut_args));
        }
        if !still_args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_STILL, bytemuck::cast_slice(&still_args));
        }
        if !fluff_args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_FLUFF, bytemuck::cast_slice(&fluff_args));
        }
        if !glass_args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_GLASS, bytemuck::cast_slice(&glass_args));
        }
    }
}
