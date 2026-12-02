//! The water mesh (ADR 0020): every tile that holds stored water, rebuilt when the server sends it. Each wet
//! column gets a top whose corners are shared with its wet neighbours (a smooth surface, so waves read as
//! waves), and a side where it stands over lower water or a dry floor (a front, a waterfall). Heights move
//! from the last state to the new one over a tick on the GPU, so 20 updates a second look continuous.
use engine::liquid::{Col, OPEN, TILE, U};
use engine::world::{FxMap, World};

/// One quad of the water mesh, as the shader reads it: column (i, j; j's top byte the body's high 4 bits, `col_j`),
/// info = face | body's low 4 bits << 3 | kind << 7 (`info`)
/// | a glowing fluid's light << 10 (`glow`)
/// (0 the top, 1..=4 a side toward -i, +i, -j, +j), the time its move starts, and its heights in layers
/// before and after: a top's corners (0,0) (1,0) (1,1) (0,1); a side's top and bottom at its two ends.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WQuad {
    pub i: i32,
    pub j: i32,
    pub info: u32,
    pub t0: f32,
    pub prev: [f32; 4],
    pub cur: [f32; 4],
}

/// A water quad's `info` (shader_water.wgsl): its face, its body's low 4 bits and its kind.
pub(crate) const fn info(face: u8, body: u16, kind: u32) -> u32 {
    face as u32 | (body as u32 & 15) << 3 | kind << 7
}
/// A water quad's `j`: its column, the body's high 4 bits in the top byte (`info` is full; a column is < 2^24), so a
/// body under 16 leaves it the column.
pub(crate) const fn col_j(j: i32, body: u16) -> i32 {
    j | ((body >> 4) as i32) << 24
}

/// A water quad's kind (`info`'s bits 7..10) that is a far tile's coarse cell: a flat top FAR_CELL columns a side.
const FAR: u32 = 5;
/// Seconds a move takes: one server tick.
pub const MOVE_S: f32 = 1.0 / engine::net::TICK_HZ as f32;
/// Neighbours this close (layers) are one surface, and share their corners.
const JOIN: f32 = 0.5;
/// A side is drawn where the water stands this much (layers) over what is next to it.
const SIDE: f32 = 1.0 / 16.0;
/// Water is drawn at least this deep (layers): its top this far over its floor, so a film reads as water and not as a
/// texture on the block under it (the developer, 2026-11-28), with its sides that high.
const THICK: f32 = 0.1;

#[derive(Default)]
pub struct WaterMesh {
    tiles: FxMap<Col, Vec<WQuad>>,
    /// The water surface (layers) of every column in a wet tile: what it was, what it is, since when; and the
    /// floor and the ceiling of the gap it lies in (`f32::MAX` open).
    surf: FxMap<Col, (f32, f32, f32, f32, f32)>,
    /// The quads of all tiles, rebuilt when one changed.
    pub all: Vec<WQuad>,
    pub changed: bool,
    /// Ranges of `all` rewritten in place since the last upload (when `changed` is false).
    pub dirty: Vec<std::ops::Range<usize>>,
    /// Each tile's range of `all`.
    at: FxMap<Col, std::ops::Range<usize>>,
    /// The buffer's cap cut `all` once: said once.
    pub cut_told: bool,
    /// The spray's numbers (ADR 0020, its droplets ADR 0031).
    rng: u32,
    /// The tiles of the volcanoes' lava lakes (`Body::lava_tiles`), meshed as stored ones are; None until the
    /// home's ground is in.
    lava: Option<Vec<Col>>,
    /// The coarse copies of far tiles (ADR 0250, `ToClient::FarWater`), meshed: one top a cell, drawn while the tile is
    /// not held whole.
    far: FxMap<Col, Vec<WQuad>>,
    /// Tiles meshed (tests).
    pub(crate) meshed: usize,
    /// The wet tiles' border columns as `edge_sig` last saw them (none: 0).
    edges: FxMap<Col, u64>,
}

impl WaterMesh {
    /// Tiles `ts` arrived (already in `world.water`): their surfaces move from what is shown now, and they
    /// and their neighbours are meshed again.
    pub fn update(&mut self, world: &World, ts: &[Col], now: f32) {
        if ts.is_empty() {
            return;
        }
        let g = world.ground();
        // what generation's water is in the dry columns the meshes look at: asked once an update (uncached heights
        // beside a scar's pool, 67 ms a frame; docs/perf-debt.md)
        let memo = std::cell::RefCell::new(FxMap::default());
        let mut again: Vec<Col> = Vec::new();
        for &t in ts {
            let wet = self.shown(world, t);
            let stored = world.water.wet(t);
            again.push(t);
            for c in tile_cols(t) {
                // a neighbour tile reads only t's border columns: it is meshed again when one of those changed
                let (li, lj) = (c.i() - t.i() * TILE, c.j() - t.j() * TILE);
                if li == 0 || lj == 0 || li == TILE - 1 || lj == TILE - 1 {
                    let s = edge_sig(world, c, stored);
                    let was = if s == 0 { self.edges.remove(&c) } else { self.edges.insert(c, s) };
                    if was.unwrap_or(0) != s {
                        for (di, dj) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                            if c.i() + di >= 0 && c.j() + dj >= 0 {
                                again.push(Col::new(t.body(), t.face(), c.i() + di, c.j() + dj).tile());
                            }
                        }
                    }
                }
                match (wet, surface_in(&memo, world, &g, c)) {
                    (true, Some((h, f, top))) => {
                        let shown = self.surf.get(&c).map(|&(p, q, t0, _, _)| shown(p, q, t0, now));
                        self.surf.insert(c, (shown.unwrap_or(h), h, now, f, top));
                    }
                    _ => {
                        self.surf.remove(&c);
                    }
                }
            }
        }
        again.sort_unstable();
        again.dedup();
        // a tile with as many quads as before is rewritten in place and only its range uploaded; else all is
        // rebuilt (the reference)
        let mut rebuild = false;
        for t in again {
            let q = if self.shown(world, t) {
                self.meshed += 1;
                Some(self.mesh(world, t, &memo))
            } else {
                self.far.get(&t).cloned()
            };
            if let Some(q) = q {
                match self.at.get(&t) {
                    Some(r) if r.len() == q.len() => {
                        self.all[r.clone()].copy_from_slice(&q);
                        self.dirty.push(r.clone());
                    }
                    _ => rebuild = true,
                }
                self.tiles.insert(t, q);
            } else {
                rebuild |= self.tiles.remove(&t).is_some();
            }
        }
        if rebuild {
            self.rebuild();
        }
    }

    /// `all` from the tiles: a body without a GPU slot (ADR 0356) is left out.
    fn rebuild(&mut self) {
        self.all.clear();
        self.at.clear();
        self.dirty.clear();
        for (t, q) in &self.tiles {
            if crate::gpu::slot(t.body()).is_some() {
                self.at.insert(*t, self.all.len()..self.all.len() + q.len());
                self.all.extend_from_slice(q);
            }
        }
        self.changed = true;
    }

    /// Bodies `moved` changed their GPU slot (`gpu::set_slots`): their quads take the new one (a quad's body is its
    /// slot: low 4 bits in `info`, high in `j`'s top byte), and `all` is built again.
    pub fn reslot(&mut self, moved: &[u16]) {
        if moved.is_empty() {
            return;
        }
        for (t, q) in self.tiles.iter_mut().chain(self.far.iter_mut()).filter(|(t, _)| moved.contains(&t.body())) {
            let s = crate::gpu::gpu_body(t.body());
            for w in q {
                (w.j, w.info) = (col_j(w.j & 0xFF_FFFF, s), w.info & !(15 << 3) | info(0, s, 0));
            }
        }
        self.rebuild();
    }

    /// Far tile t's coarse copy came (ADR 0250): what the client held of it whole is dropped (the server sends it again
    /// in reach), and its cells are drawn, a top of FAR_CELL x FAR_CELL columns each, flat at their surface, once
    /// `update` meshes t (one call for a message's tiles). Whether a whole tile was dropped.
    pub fn set_far(&mut self, world: &mut World, t: Col, cells: &[(u8, f32, u8)]) -> bool {
        let held = world.water.wet(t);
        if held {
            world.water.set_tile(t, &[]);
        }
        let k = engine::net::FAR_CELL;
        let m = world.bodies[t.body() as usize].mantle as f32;
        let q: Vec<WQuad> = cells
            .iter()
            .map(|&(c, h, kind)| {
                let (i, j) = (t.i() * TILE + (c as i32 % (TILE / k)) * k, t.j() * TILE + (c as i32 / (TILE / k)) * k);
                WQuad { i, j: col_j(j, crate::gpu::gpu_body(t.body())), info: info(t.face(), crate::gpu::gpu_body(t.body()), FAR) | look(kind), t0: 0.0, prev: [h - m; 4], cur: [h - m; 4] }
            })
            .collect();
        if q.is_empty() {
            self.far.remove(&t);
        } else {
            self.far.insert(t, q);
        }
        held
    }

    /// Tile t came whole (`ToClient::Water`): its far copy is stale, and must not show once the tile drains.
    pub fn whole(&mut self, t: Col) {
        self.far.remove(&t);
    }

    /// The lava lakes once the home's ground is in (`Body::lava_tiles`): generated, so no message brings them. The
    /// tide moves no mesh here: stored water follows it on the server (ADR 0236 stage 2), the chunks' sea in the
    /// shader, every frame.
    pub fn load_lava(&mut self, world: &World, now: f32) {
        if self.lava.is_none() && world.loaded(0) {
            let ts = world.bodies[0].lava_tiles(0);
            self.lava = Some(ts.clone());
            self.update(world, &ts, now);
        }
    }

    /// Whether tile t is meshed: it holds stored fluid, or a lava lake.
    fn shown(&self, world: &World, t: Col) -> bool {
        world.water.wet(t) || self.lava.as_ref().is_some_and(|l| l.binary_search(&t).is_ok())
    }

    fn mesh(&self, world: &World, t: Col, memo: &Memo) -> Vec<WQuad> {
        let n = world.bodies[t.body() as usize].n;
        let info = info(t.face(), crate::gpu::gpu_body(t.body()), 0);
        let g = world.ground();
        // shortcut: columns past the face's edge count as dry, so a cube edge has a seam
        // a neighbour's water, if its gap meets the gap (lo, hi) this column's water is in: a cave's water under a
        // shore is not the lake's neighbour
        let at = |i: i32, j: i32, lo: f32, hi: f32| -> Option<(f32, f32)> {
            if !(0..n).contains(&i) || !(0..n).contains(&j) {
                return None;
            }
            let c = Col::new(t.body(), t.face(), i, j);
            match self.surf.get(&c) {
                // (drawn at least `THICK` deep, as its own top is)
                Some(&(p, q, _, f, top)) if f < hi && top > lo => Some((p.max(f + THICK), q.max(f + THICK))),
                Some(_) => None,
                // past the wet tiles: the generated sea, still
                None if !world.water.wet(c.tile()) => surface_in(memo, world, &g, c).filter(|&(_, f, top)| f < hi && top > lo).map(|(h, _, _)| (h, h)),
                None => None,
            }
        };
        let mut out = Vec::new();
        for c in tile_cols(t) {
            let (i, j) = (c.i(), c.j());
            let Some(&(p, q, t0, fl, ceil)) = self.surf.get(&c) else {
                // a dry stored column still bounds its neighbours' sides through its floor, below
                continue;
            };
            // a corner is the mean of the columns around it that are one surface with this one
            let corner = |di: i32, dj: i32, now: bool| -> f32 {
                let own = if now { q } else { p };
                let (mut sum, mut k) = (0.0, 0.0);
                for (a, b) in [(di - 1, dj - 1), (di, dj - 1), (di - 1, dj), (di, dj)] {
                    if let Some((pp, qq)) = at(i + a, j + b, fl, ceil) {
                        let h = if now { qq } else { pp };
                        if (h - own).abs() < JOIN {
                            sum += h;
                            k += 1.0;
                        }
                    }
                }
                // never under its own floor: thin water by a step would dip under the step's top
                if k > 0.0 { (sum / k).max(fl) } else { own }
            };
            let cs = |now| [corner(0, 0, now), corner(1, 0, now), corner(1, 1, now), corner(0, 1, now)];
            // drawn at least `THICK` deep, so a film reads as water
            let deep = |h: [f32; 4]| h.map(|h| h.max(fl + THICK));
            let (cp, cq) = (deep(cs(false)), deep(cs(true)));
            let film = q - fl < engine::liquid::MIN as f32 / U as f32;
            let (p, q) = (p.max(fl + THICK), q.max(fl + THICK));
            let info = info | glow(world, &g, c);
            out.push(WQuad { i, j: col_j(j, crate::gpu::gpu_body(t.body())), info, t0, prev: cp, cur: cq });
            // a film (thinner than what the sim spreads, `liquid::MIN`; the sim leaves one on a ledge) stands over
            // nothing: its sides go down its own depth, never a fall to the floor beside, drawn and sprayed for good
            let low = if film { fl } else { f32::NEG_INFINITY };
            // sides: toward -i, +i, -j, +j, over the two corners of that edge
            for (kind, (di, dj), (a, b)) in [(1u32, (-1, 0), (0, 3)), (2, (1, 0), (1, 2)), (3, (0, -1), (0, 1)), (4, (0, 1), (3, 2))] {
                let below = match at(i + di, j + dj, fl, ceil) {
                    Some(h) => Some(h),
                    None => floor(world, Col::new(t.body(), t.face(), i + di, j + dj), q).map(|f| (f, f)),
                };
                let Some((bp, bq)) = below.map(|(bp, bq)| (bp.max(low), bq.max(low))) else { continue };
                if q - bq > SIDE || p - bp > SIDE {
                    out.push(WQuad { i, j: col_j(j, crate::gpu::gpu_body(t.body())), info: info | kind << 7, t0, prev: [cp[a], cp[b], bp.min(cp[a]), bp.min(cp[b])], cur: [cq[a], cq[b], bq.min(cq[a]), bq.min(cq[b])] });
                }
            }
        }
        // the GPU counts a body's layers from the floor of the worlds before the mantle (`frame::gpu_r0`, ADR 0152):
        // absolute layers drew stored water `mantle` layers up, out of sight
        let m = world.bodies[t.body() as usize].mantle as f32;
        for q in &mut out {
            for h in q.prev.iter_mut().chain(q.cur.iter_mut()) {
                *h -= m;
            }
        }
        out
    }
}

/// The wind seas as the server last told them, a body's in its own six layers (ADR 0255, `ToClient::Waves`): a texel a cell, a face a layer, for the
/// GPU's `waves_tex` (`gpu::WAVES_TEX` a side): Hs in 4 cm and the peak period in 0.1 s as sent, and the direction's
/// cosine and sine along the face's +i and +j as 0.5 + 0.5 x, so the sampler's blend between cells turns it smoothly.
/// Every body's sea is kept; the nearest hold a block of six layers on the GPU (`place`, ADR 0359: block x 6 + face).
/// Indexed by body; a body never sent any has m 0.
#[derive(Default)]
pub struct Sea {
    pub bodies: Vec<SeaBody>,
    /// Each body's layer block (`place`), `gpu::NO_SLOT` none.
    block: Vec<u16>,
}

#[derive(Default)]
pub struct SeaBody {
    pub m: usize,
    pub texels: Vec<[u8; 4]>,
    pub dirty: bool,
}

impl Sea {
    pub fn take(&mut self, body: usize, m: usize, cells: &[(u32, [u8; 3])]) {
        if self.bodies.len() <= body {
            self.bodies.resize_with(body + 1, SeaBody::default);
        }
        let s = &mut self.bodies[body];
        if m != s.m {
            (s.m, s.texels) = (m, vec![[0, 0, 128, 128]; 6 * m * m]);
        }
        let b = |v: f32| ((0.5 + 0.5 * v) * 255.0).round() as u8;
        for &(id, [hs, tp, dir]) in cells {
            let a = dir as f32 / 256.0 * std::f32::consts::TAU;
            if let Some(t) = s.texels.get_mut(id as usize) {
                *t = [hs, tp, b(a.cos()), b(a.sin())];
            }
        }
        s.dirty = true;
    }

    /// Body `body`'s cells a face edge (0: none came).
    pub fn m(&self, body: usize) -> usize {
        self.bodies.get(body).map_or(0, |s| s.m)
    }

    /// The layer blocks this frame (ADR 0359): `n` of them to the nearest bodies with a sea (`dist` by body), each
    /// kept while its body stays among them (`gpu::keep_nearest`); a body that takes one is uploaded again.
    pub fn place(&mut self, dist: &[f64], n: usize) {
        let d: Vec<f64> = dist.iter().enumerate().map(|(b, &d)| if self.m(b) > 0 && self.m(b) <= crate::gpu::WAVES_TEX as usize { d } else { f64::INFINITY }).collect();
        let now = crate::gpu::keep_nearest(&self.block, &d, n);
        for (b, &k) in now.iter().enumerate() {
            if k != crate::gpu::NO_SLOT && self.block.get(b) != Some(&k) {
                self.bodies[b].dirty = true;
            }
        }
        self.block = now;
    }

    /// Body `body`'s first layer in `waves_tex`, None without a block.
    pub fn layer(&self, body: usize) -> Option<u32> {
        self.block.get(body).filter(|&&k| k != crate::gpu::NO_SLOT).map(|&k| 6 * k as u32)
    }

    /// The seas to write again (body, first layer): those holding a block whose cells changed or that took it.
    pub fn due(&mut self) -> Vec<(usize, u32)> {
        let mut out = Vec::new();
        for b in 0..self.bodies.len() {
            let m = self.bodies[b].m;
            if let Some(l) = self.layer(b).filter(|_| self.bodies[b].dirty && m > 0 && m <= crate::gpu::WAVES_TEX as usize) {
                self.bodies[b].dirty = false;
                out.push((b, l));
            }
        }
        out
    }

    /// The texture's layers written again where they changed.
    pub fn upload(&mut self, queue: &wgpu::Queue, tex: &wgpu::Texture) {
        for (body, z) in self.due() {
            let (m, s) = (self.bodies[body].m as u32, &self.bodies[body]);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z }, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&s.texels),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(m * 4), rows_per_image: Some(m) },
                wgpu::Extent3d { width: m, height: m, depth_or_array_layers: 6 },
            );
        }
    }
}

impl WaterMesh {
    /// The spray over every side that drops more than half a block (a fall or a front): droplets of the
    /// effects' `spray` row (ADR 0031), which splash where they land.
    /// A quad's body word is a GPU slot (ADR 0356): `of_slot` (`gpu::set_slots`) is each slot's body.
    pub fn spray(&mut self, world: &World, of_slot: &[u16; crate::gpu::MAX_BODIES], dt: f32, fx: &mut crate::fx::Fx) {
        let mut r = self.rng.max(1);
        let mut rnd = move || {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            (r as f32 / u32::MAX as f32, r)
        };
        let spray = crate::fx::id("spray");
        for q in &self.all {
            let kind = q.info >> 7 & 7;
            let fall = (q.cur[0] + q.cur[1] - q.cur[2] - q.cur[3]) * 0.5;
            // (a glowing fluid's fall throws no water's spray)
            if !(1..=4).contains(&kind) || q.info >> 10 != 0 || fall < 1.0 || rnd().0 > dt * 12.0 * fall.min(8.0) {
                continue;
            }
            let (face, slot) = ((q.info & 7) as usize, (q.info >> 3 & 15 | (q.j as u32 >> 24) << 4) as usize);
            let bi = of_slot[slot] as usize;
            let Some(b) = world.bodies.get(bi) else { continue };
            // (the quad's layers count from the GPU's floor, `mesh`)
            let m = b.mantle as f64;
            let (out_u, out_v, edge_u, edge_v) = match kind {
                1 => (-1.0, 0.0, 0.0, 1.0),
                2 => (1.0, 0.0, 0.0, 1.0),
                3 => (0.0, -1.0, 1.0, 0.0),
                _ => (0.0, 1.0, 1.0, 0.0),
            };
            let along = rnd().0 as f64;
            let (u, v) = (q.i as f64 + 0.5 + out_u * 0.5 + edge_u * (along - 0.5), (q.j & 0xff_ffff) as f64 + 0.5 + out_v * 0.5 + edge_v * (along - 0.5));
            let up = b.dir(face, u, v);
            let out = (b.dir(face, u + out_u * 0.01, v + out_v * 0.01) - up).normalize();
            let p = up * b.layer_r(q.cur[0] as f64 + m - 0.05);
            let vel = out * (0.6 + rnd().0 as f64) + up * (rnd().0 as f64 * 0.25);
            fx.play(spray, &crate::fx::At::point(bi as u16, p, vel, b.layer_r(q.cur[2].min(q.cur[3]) as f64 + m)));
        }
        self.rng = rnd().1;
    }
}

fn shown(p: f32, q: f32, t0: f32, now: f32) -> f32 {
    p + (q - p) * ((now - t0) / MOVE_S).clamp(0.0, 1.0)
}

fn tile_cols(t: Col) -> impl Iterator<Item = Col> {
    (0..TILE * TILE).map(move |k| Col::new(t.body(), t.face(), t.i() * TILE + k % TILE, t.j() * TILE + k / TILE))
}

/// The water surface of column c in layers, and its floor: stored fluid (the top of the highest gap that holds any), else the
/// generated sea, else the lava generation keeps in its open gap (a volcano's lake).
fn surface(world: &World, g: &impl engine::liquid::Ground, c: Col) -> Option<(f32, f32, f32)> {
    match world.water.column(c) {
        // the highest gap's that holds any: a tunnel's water under the ground is drawn too
        Some(ns) => ns.filter(|n| n.water > 0).last().map(|n| (n.surface() as f32 / U as f32, n.floor as f32, if n.ceil == OPEN { f32::MAX } else { n.ceil as f32 })),
        None => {
            let (lo, hi) = g.generated(c);
            if lo < hi {
                return Some((hi as f32 / U as f32, lo as f32 / U as f32, f32::MAX));
            }
            open_other(g, c).map(|(lo, hi, _)| (hi as f32 / U as f32, lo as f32 / U as f32, f32::MAX))
        }
    }
}

/// `surface` of the columns an update asked already.
type Memo = std::cell::RefCell<FxMap<Col, Option<(f32, f32, f32)>>>;

/// `surface`, asked once an update (`Memo`).
fn surface_in(memo: &Memo, world: &World, g: &impl engine::liquid::Ground, c: Col) -> Option<(f32, f32, f32)> {
    if let Some(&s) = memo.borrow().get(&c) {
        return s;
    }
    let s = surface(world, g, c);
    memo.borrow_mut().insert(c, s);
    s
}

/// What a neighbour tile's mesh reads of column c of a tile (`stored`: it holds stored fluid), as a number: its
/// stored nodes' floors, ceilings, units and fluids; 1 for none in a stored tile; 0 for none.
fn edge_sig(world: &World, c: Col, stored: bool) -> u64 {
    match world.water.column(c) {
        Some(ns) => ns.fold(2, |h, n| (h ^ (n.floor as u64) ^ (n.ceil as u64) << 20 ^ (n.water as u64) << 40 ^ (n.kind as u64) << 58).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 2),
        None => stored as u64,
    }
}

/// The interval of another fluid generation keeps in column c's open gap (bottom, top, kind), if any.
fn open_other(g: &impl engine::liquid::Ground, c: Col) -> Option<(i64, i64, u8)> {
    let floor = g.gaps(c).last()?.0 as i64 * U;
    g.generated_other(c).into_iter().find(|w| w.0 == floor).map(|w| (w.0, w.1, w.3))
}

/// A quad's look in `info`'s bits 10.. (shader_water.wgsl `vs_water`), by the fluid on top of column c's open gap
/// (`data/fluids.toml`): a glowing one's light, 7 bits a channel over 0..4; another fluid than water its colour in the
/// same bits (over 0..1) and bit 31 set, drawn opaque in the sun as it is (oil); 0 for water.
fn glow(world: &World, g: &impl engine::liquid::Ground, c: Col) -> u32 {
    let k = match world.water.column(c) {
        Some(ns) => ns.filter(|n| n.water > 0).last().map(|n| n.kind),
        None => open_other(g, c).map(|w| w.2),
    };
    k.map_or(0, look)
}

/// A quad's look (`glow`) for fluid k: 0 for water.
fn look(k: u8) -> u32 {
    if k == engine::fluids::WATER {
        return 0;
    }
    let row = engine::fluids::FLUIDS.get(k);
    let q = |v: f32| ((v / 4.0 * 127.0).round() as u32).min(127);
    let bits = |l: [f32; 3]| (q(l[0]) | q(l[1]) << 7 | q(l[2]) << 14) << 10;
    if row.glows() { bits(row.light) } else { bits(row.colour.map(|v| v * 4.0)) | 1 << 31 }
}

/// The floor of a stored dry column's gap at layer `level` (a neighbour's water surface): what that water falls down
/// to; None where the column is solid there.
fn floor(world: &World, c: Col, level: f32) -> Option<f32> {
    world.water.column(c)?.find(|n| (n.floor as f32) < level && (n.ceil == OPEN || n.ceil as f32 > level)).map(|n| n.floor as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Water poured on the planet's land: the tile is meshed with a top per wet column and sides at its edge,
    /// and the move starts from what was shown.
    /// On a body with a mantle (ADR 0152) the GPU counts layers from the old floor (`frame::gpu_r0`): a wet column's
    /// top goes out in those layers, or it is drawn `mantle` layers up, out of sight (stored water and lava unseen).
    #[test]
    fn a_wet_tile_on_a_deep_body_is_meshed_in_the_gpus_layers() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        std::sync::Arc::get_mut(&mut std::sync::Arc::make_mut(&mut w.bodies)[0]).expect("one owner").mantle = 1280;
        let n = w.bodies[0].n / TILE;
        let (c, floor) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| dry(t)).expect("a dry tile");
            let c = Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8);
            (c, g.gaps(c).last().unwrap().0)
        };
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        assert_eq!(m.all[0].cur, [(floor - 1280) as f32 + 0.5; 4]);
    }

    /// A far tile's coarse copy (ADR 0250) replaces the whole tile the client held: the tile is dropped and each cell
    /// is one flat top FAR_CELL columns a side at its corner, in the GPU's layers and its fluid's look; an empty copy
    /// clears it.
    #[test]
    fn a_far_copy_replaces_the_whole_tile_with_a_top_a_cell() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let (c, floor) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| dry(t)).expect("a dry tile");
            let c = Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8);
            (c, g.gaps(c).last().unwrap().0)
        };
        let t = c.tile();
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[t], 1.0);
        let lava = engine::fluids::FLUIDS.kind("lava").unwrap();
        // cell 6: the second row's third, columns 8.. and 4.. of the tile
        assert!(m.set_far(&mut w, t, &[(6, floor as f32 + 0.25, lava)]), "the whole tile was held");
        m.update(&w, &[t], 2.0);
        assert!(!w.water.wet(t), "and is dropped");
        assert_eq!(m.all.len(), 1, "one top: {:?}", m.all.iter().map(|q| (q.i, q.j, q.info >> 7 & 7)).collect::<Vec<_>>());
        let q = m.all[0];
        assert_eq!((q.i, q.j, q.info >> 7 & 7, q.cur), (t.i() * TILE + 8, t.j() * TILE + 4, FAR, [floor as f32 + 0.25; 4]));
        assert_eq!(q.info >> 10, look(lava) >> 10, "in lava's light");
        assert!(!m.set_far(&mut w, t, &[]));
        m.update(&w, &[t], 3.0);
        assert!(m.all.is_empty(), "an empty copy clears it");
        // near again (the review): the whole tile comes, then drains; the old far copy must not come back
        m.set_far(&mut w, t, &[(6, floor as f32 + 0.25, lava)]);
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        m.whole(t);
        m.update(&w, &[t], 4.0);
        w.water.set_tile(t, &[]);
        m.whole(t);
        m.update(&w, &[t], 5.0);
        assert!(m.all.is_empty(), "a drained whole tile shows nothing: {:?}", m.all.iter().map(|q| q.info >> 7 & 7).collect::<Vec<_>>());
    }

    /// The wind sea's cells land in their face's layer at (i, j), the direction as its cosine and sine (ADR 0255).
    #[test]
    fn the_sea_takes_a_cell_into_its_texel() {
        let mut sea = Sea::default();
        sea.take(2, 4, &[(2 * 16 + 3 * 4 + 1, [25, 31, 64])]);
        assert_eq!((sea.m(0), sea.m(2), sea.m(5)), (0, 4, 0), "only the body sent has a sea");
        let s = &sea.bodies[2];
        assert_eq!(s.texels.len(), 6 * 16);
        let t = s.texels[2 * 16 + 3 * 4 + 1];
        assert!(t[..2] == [25, 31] && (127..=128).contains(&t[2]) && t[3] == 255, "a quarter turn: along +j: {t:?}");
        assert_eq!(s.texels[0], [0, 0, 128, 128], "a cell never sent is calm");
    }

    /// ADR 0359: the waves' layer blocks go to the bodies with a sea, the nearest first, each keeping its block while
    /// it stays among them; a body's six layers are uploaded into its own block, again when it takes another.
    #[test]
    fn the_nearest_seas_hold_the_layer_blocks() {
        let mut sea = Sea::default();
        // bodies 0..50 have a sea, 50 none; body b at distance 100 - b, so 49 down to 8 are the 42 nearest seas
        for b in 0..50 {
            sea.take(b, 2, &[(0, [10, 20, 30])]);
        }
        let mut dist: Vec<f64> = (0..51).map(|b| 100.0 - b as f64).collect();
        sea.place(&dist, 42);
        let first: Vec<Option<u32>> = (0..51).map(|b| sea.layer(b)).collect();
        assert!((0..8).chain([50]).all(|b| first[b].is_none()), "the far seas and the sea-less body hold none: {first:?}");
        let mut held: Vec<u32> = (8..50).map(|b| first[b].expect("a near sea holds a block")).collect();
        assert!(held.iter().all(|l| l % 6 == 0 && *l < 6 * 42), "{held:?}");
        held.sort();
        held.dedup();
        assert_eq!(held.len(), 42, "each block once");
        let mut due = sea.due();
        due.sort();
        assert_eq!(due, (8..50).map(|b| (b, first[b].unwrap())).collect::<Vec<_>>(), "each uploads into its own block");
        assert!(sea.due().is_empty(), "once");
        // body 8 goes far, body 0 comes near: 0 takes 8's block, the rest keep theirs, and only 0 uploads
        (dist[8], dist[0]) = (1e9, 0.5);
        sea.place(&dist, 42);
        assert_eq!((sea.layer(0), sea.layer(8)), (first[8], None));
        assert!((9..50).all(|b| sea.layer(b) == first[b]), "the blocks that stay do not move");
        assert_eq!(sea.due(), vec![(0, first[8].unwrap())]);
        // a new cell of a held sea uploads it again; one of a sea without a block waits for one
        sea.take(20, 2, &[(1, [1, 2, 3])]);
        sea.take(8, 2, &[(1, [1, 2, 3])]);
        assert_eq!(sea.due(), vec![(20, first[20].unwrap())]);
    }

    /// Oil on water (liquids.md step 4): the column's top is the stack's, drawn in oil's own colour (bit 31 and its
    /// colour in the glow bits); water alone carries none of them.
    #[test]
    fn oil_on_water_is_meshed_at_the_stacks_top_in_its_colour() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let (c, floor) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| dry(t)).expect("a dry tile");
            let c = Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8);
            (c, g.gaps(c).last().unwrap().0)
        };
        let oil = engine::fluids::FLUIDS.kind("oil").unwrap();
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2), (floor, OPEN, engine::liquid::pack(oil, U / 4))]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let top = m.all.iter().find(|q| q.info >> 7 & 7 == 0).unwrap();
        assert_eq!(top.cur, [floor as f32 + 0.75; 4], "the oil's top");
        let col = engine::fluids::FLUIDS.get(oil).colour.map(|v| (v * 127.0).round() as u32);
        assert_eq!((top.info >> 31, top.info >> 10 & 0x1F_FFFF), (1, col[0] | col[1] << 7 | col[2] << 14), "drawn in its colour");
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        m.update(&w, &[c.tile()], 2.0);
        assert_eq!(m.all[0].info >> 10, 0, "water alone: no look bits");
    }

    /// Water in a tunnel under the ground (a closed gap, the open one dry over it) is drawn at its own surface: the
    /// mesh drew only open gaps, so a block placed in a dug tunnel's ground water stored it and it vanished from
    /// sight (F9 2026-11-26_14-48-38).
    #[test]
    fn water_in_a_closed_gap_under_the_ground_is_meshed() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let (c, floor) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| dry(t)).expect("a dry tile");
            let c = Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8);
            (c, g.gaps(c).last().unwrap().0)
        };
        w.water.set_column(&(c, vec![(floor - 12, floor - 6, U / 2), (floor, OPEN, 0)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let top = m.all.iter().find(|q| q.info >> 7 & 7 == 0).expect("the tunnel's water has a top");
        assert_eq!(top.cur, [(floor - 12) as f32 + 0.5; 4]);
        // beside it a dry tunnel whose floor is lower: the water's front has a side down to that floor, not to the
        // neighbour's open floor over it (the review of the fix)
        let d = Col::new(0, 2, c.i() + 1, c.j());
        w.water.set_column(&(d, vec![(floor - 14, floor - 6, 0), (floor, OPEN, 0)]));
        m.update(&w, &[c.tile()], 2.0);
        let side = m.all.iter().find(|q| q.info >> 7 & 7 == 2).expect("a side toward the lower tunnel");
        assert_eq!(side.cur[2], (floor - 14) as f32);
    }

    /// A lake column beside a shore column whose open gap is dry and whose cave under it holds water: the shore stands
    /// over the lake, so no side is drawn down to the cave's water (the review of the fix: a false fall and its spray).
    #[test]
    fn water_in_a_cave_under_a_shore_is_not_the_lakes_neighbour() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let (c, floor) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| dry(t)).expect("a dry tile");
            let c = Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8);
            (c, g.gaps(c).last().unwrap().0)
        };
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        let d = Col::new(0, 2, c.i() + 1, c.j());
        w.water.set_column(&(d, vec![(floor - 20, floor - 14, U / 2), (floor + 3, OPEN, 0)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let sides: Vec<_> = m.all.iter().filter(|q| q.info >> 7 & 7 == 2 && q.i == c.i()).map(|q| q.cur).collect();
        assert!(sides.is_empty(), "no side from the lake down to the cave: {sides:?}");
    }

    #[test]
    fn a_wet_tile_is_meshed_with_tops_and_sides() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        // a tile all on land, and a column in the middle of it
        let n = w.bodies[0].n / TILE;
        let (c, floor) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| dry(t)).expect("a dry tile");
            let c = Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8);
            (c, g.gaps(c).last().unwrap().0)
        };
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let tops = m.all.iter().filter(|q| q.info >> 7 == 0).count();
        let sides = m.all.iter().filter(|q| q.info >> 7 != 0).count();
        assert_eq!(tops, 1);
        assert_eq!(sides, 0, "unstored dry land around it is higher, or it would have flowed there");
        let top = m.all[0];
        assert_eq!(top.cur, [floor as f32 + 0.5; 4]);
        // it drains to a quarter: the move starts at the half that was shown
        w.water.set_column(&(c, vec![(floor, OPEN, U / 4)]));
        m.update(&w, &[c.tile()], 1.01);
        let top = m.all[0];
        assert_eq!((top.prev[0], top.cur[0], top.t0), (floor as f32 + 0.5, floor as f32 + 0.25, 1.01));
        // a stored dry neighbour lower down gets a side over it
        let d = Col::new(0, 2, c.i() + 1, c.j());
        w.water.set_column(&(d, vec![(floor - 2, OPEN, 0)]));
        m.update(&w, &[c.tile()], 2.0);
        let side = m.all.iter().find(|q| q.info >> 7 == 2).unwrap_or_else(|| panic!("a side toward +i: {:?}", m.all.iter().map(|q| (q.i, q.j, q.info, q.cur)).collect::<Vec<_>>()));
        assert_eq!(side.cur[2], (floor - 2) as f32);
        // dry again: nothing is drawn
        w.water.set_tile(c.tile(), &[]);
        m.update(&w, &[c.tile()], 3.0);
        assert!(m.all.is_empty());
    }

    /// The film the sim leaves on a ledge (`liquid::water_runs_off_a_ledge`; bug 2026-11-28_22-36-24: 2 units on a
    /// block's top for days) is no waterfall: its sides go down its own thickness, never to the lower floor beside it,
    /// so no sheet and no spray. And it reads as water, not a texture on the block (the developer, 2026-11-28): its
    /// top stands `THICK` over its floor, with that side to the dry floor beside it.
    #[test]
    fn a_film_is_drawn_thick_and_on_a_ledge_draws_no_fall() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let (c, floor) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| dry(t)).expect("a dry tile");
            let c = Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8);
            (c, g.gaps(c).last().unwrap().0)
        };
        let m0 = w.bodies[0].mantle as f32;
        w.water.set_column(&(c, vec![(floor, OPEN, 2)]));
        for (i, j, f) in [(1, 0, floor - 3), (-1, 0, floor), (0, 1, floor), (0, -1, floor)] {
            w.water.set_column(&(Col::new(0, 2, c.i() + i, c.j() + j), vec![(f, OPEN, 0)]));
        }
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let top: Vec<_> = m.all.iter().filter(|q| q.info >> 7 & 7 == 0).map(|q| q.cur).collect();
        assert_eq!(top.len(), 1);
        assert!(top[0].iter().all(|&h| (h + m0 - floor as f32 - THICK).abs() < 1e-3), "a film of 2 units drawn at {:?} over its floor {floor}", top[0].map(|h| h + m0));
        let sides: Vec<_> = m.all.iter().filter(|q| q.info >> 7 & 7 != 0).map(|q| q.cur.map(|h| h + m0)).collect();
        assert_eq!(sides.len(), 4, "a side each way: {sides:?}");
        assert!(sides.iter().all(|s| s[2] >= floor as f32 - 1e-3 && s[3] >= floor as f32 - 1e-3), "a fall from a film: {sides:?}");
        // a film beside it is one sheet: no wall between them (the review's)
        w.water.set_column(&(Col::new(0, 2, c.i() - 1, c.j()), vec![(floor, OPEN, 3)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let kinds: Vec<u32> = m.all.iter().filter(|q| (q.i, q.j) == (c.i(), c.j()) && q.info >> 7 & 7 != 0).map(|q| q.info >> 7 & 7).collect();
        assert!(kinds.len() == 3 && !kinds.contains(&1), "a wall inside a sheet of films: sides {kinds:?}");
    }

    /// A re-meshed tile with as many quads as before is rewritten in place, its range alone to upload; any
    /// sequence of updates leaves `all` holding the quads of the full rebuild (the reference: every tile's).
    #[test]
    fn a_remeshed_tile_of_the_same_size_is_rewritten_in_place() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let cols: Vec<(Col, i32)> = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let ts: Vec<Col> = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).filter(|&t| dry(t)).step_by(3).take(3).collect();
            ts.iter().map(|t| Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8)).map(|c| (c, g.gaps(c).last().unwrap().0)).collect()
        };
        assert_eq!(cols.len(), 3);
        let bytes = |v: &mut dyn Iterator<Item = &WQuad>| {
            let mut v: Vec<Vec<u8>> = v.map(|q| bytemuck::bytes_of(q).to_vec()).collect();
            v.sort();
            v
        };
        let check = |m: &WaterMesh, step: &str| assert_eq!(bytes(&mut m.all.iter()), bytes(&mut m.tiles.values().flatten()), "{step}");
        let mut m = WaterMesh::default();
        for (c, f) in &cols {
            w.water.set_column(&(*c, vec![(*f, OPEN, U / 2)]));
        }
        m.update(&w, &cols.iter().map(|c| c.0.tile()).collect::<Vec<_>>(), 1.0);
        check(&m, "three new tiles");
        assert!(m.changed);
        // the same quads, other heights: in place
        let same = |m: &mut WaterMesh, w: &mut World, k: usize, water: i64, now: f32| {
            let (c, f) = cols[k];
            w.water.set_column(&(c, vec![(f, OPEN, water)]));
            m.changed = false;
            m.dirty.clear();
            m.update(w, &[c.tile()], now);
            assert!(!m.changed && !m.dirty.is_empty(), "tile {k}: rebuilt");
            let want = f as f32 + water as f32 / U as f32;
            let got: Vec<f32> = m.dirty.iter().flat_map(|r| m.all[r.clone()].iter().map(|q| q.cur[0])).collect();
            // (a wet neighbour of its tile is re-meshed too)
            assert!(got.iter().any(|h| (h - want).abs() < 1e-3), "tile {k}: another range, tops at {got:?}, not {want}");
        };
        same(&mut m, &mut w, 1, U / 4, 1.1);
        check(&m, "tile 1 drained");
        // a stored dry neighbour lower down adds a side: rebuilt
        let (c0, f0) = cols[0];
        w.water.set_column(&(Col::new(0, 2, c0.i() + 1, c0.j()), vec![(f0 - 2, OPEN, 0)]));
        m.update(&w, &[c0.tile()], 1.2);
        assert!(m.changed);
        check(&m, "a side added");
        same(&mut m, &mut w, 2, U / 3, 1.3);
        check(&m, "tile 2 drained");
        same(&mut m, &mut w, 1, U / 8, 1.4);
        check(&m, "tile 1 again");
        w.water.set_tile(c0.tile(), &[]);
        m.update(&w, &[c0.tile()], 1.5);
        check(&m, "tile 0 dry");
        assert_eq!(m.all.len(), 2);
    }

    /// A tile whose border columns did not change is meshed alone: its neighbours read only those (a flowing scar
    /// pool's 3 tiles a tick meshed 27, 67 ms a frame; docs/perf-debt.md). The quads stay those of a mesh made
    /// afresh of every tile (the reference).
    #[test]
    fn a_tile_changed_inside_is_meshed_alone() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let (t, u, f) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * (n - 1)).map(|k| Col::new(0, 2, k % (n - 1), k / (n - 1))).find(|&t| dry(t) && dry(Col::new(0, 2, t.i() + 1, t.j()))).expect("two dry tiles");
            let c = Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8);
            (t, Col::new(0, 2, t.i() + 1, t.j()), g.gaps(c).last().unwrap().0)
        };
        let at = |t: Col, i: i32| Col::new(0, 2, t.i() * TILE + i, t.j() * TILE + 8);
        let pour = |w: &mut World, c: Col, water: i64| {
            let floor = w.ground().gaps(c).last().unwrap().0;
            w.water.set_column(&(c, vec![(floor, OPEN, water)]));
        };
        let _ = f;
        pour(&mut w, at(t, 8), U / 2);
        pour(&mut w, at(t, TILE - 1), U / 2);
        pour(&mut w, at(u, 0), U / 2);
        let mut m = WaterMesh::default();
        m.update(&w, &[t, u], 1.0);
        let quads = |m: &WaterMesh| {
            let mut v: Vec<(i32, i32, u32, [u32; 4])> = m.tiles.values().flatten().map(|q| (q.i, q.j, q.info, q.cur.map(f32::to_bits))).collect();
            v.sort();
            v
        };
        let fresh = |w: &World| {
            let mut r = WaterMesh::default();
            r.update(w, &[t, u], 1.0);
            quads(&r)
        };
        // inside: t alone
        pour(&mut w, at(t, 8), U / 4);
        m.meshed = 0;
        m.update(&w, &[t], 1.1);
        assert_eq!(m.meshed, 1, "tiles meshed for a change inside one");
        assert_eq!(quads(&m), fresh(&w), "inside");
        // on its border with u: both
        pour(&mut w, at(t, TILE - 1), U / 4);
        m.meshed = 0;
        m.update(&w, &[t], 1.2);
        assert_eq!(m.meshed, 2, "tiles meshed for a change on the border");
        assert_eq!(quads(&m), fresh(&w), "the border");
    }
}
