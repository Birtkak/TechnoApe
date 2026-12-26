//! The GPU's side: the render size, the buffers' layouts, the lamps and the eclipse masks, and `Gpu`, the device with its pipelines (ADR 0025 L: moved out of main.rs).
use super::*;

/// The commit this was built from (build.rs).
pub(crate) const BUILD: &str = env!("TECHNOAPE_BUILD");
/// The render size (ADR 0023): 1920 x 1080 unless play's settings say otherwise; the settings change it.
pub(crate) static SIZE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1920 << 32 | 1080);
pub(crate) fn w() -> u32 {
    (SIZE.load(Ordering::Relaxed) >> 32) as u32
}
pub(crate) fn h() -> u32 {
    SIZE.load(Ordering::Relaxed) as u32
}
/// The render scale in percent (ADR 0272): the scene's passes draw at `sw()` x `sh()`, the window's size times it.
pub(crate) static SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);
/// The scene's size: the render size at the render scale.
pub(crate) fn sw() -> u32 {
    scaled(w(), SCALE.load(Ordering::Relaxed))
}
pub(crate) fn sh() -> u32 {
    scaled(h(), SCALE.load(Ordering::Relaxed))
}
pub(crate) fn scaled(n: u32, pct: u32) -> u32 {
    (n * pct).div_ceil(100).clamp(1, n.max(1))
}
/// The kept sun shadows at the scene's size: two frames of 8 bytes a pixel (shader_light.wgsl `sk_buf`).
pub(crate) fn sk_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("kept shadows"), size: sw() as u64 * sh() as u64 * 16, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}
/// The pixels of a frame whose kept shadow is traced after it (shader_light.wgsl `sk_asks`), 32 bytes each: five in eight.
pub(crate) fn sk_asks(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("shadows to trace"), size: 16 + (sw() as u64 * sh() as u64 * 5 / 8 + 1) * 32, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false })
}
/// The depth buffer at the scene's size.
pub(crate) fn depth_view(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: sw(), height: sh(), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            // (read by FSR 3)
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// The plants' wind map (ADR 0157; binding 19, the shader's `plant_sway`): a field's frames along the
/// third axis, its push in two signed channels, linear and repeating in all three (`sway_samp`); none, 1 x 1 x 1.
pub(crate) fn sway_view(device: &wgpu::Device, queue: &wgpu::Queue, w: Option<&crate::fx::Wind>) -> wgpu::TextureView {
    use wgpu::util::DeviceExt;
    let (side, frames) = w.map_or((1, 1), |w| (w.field.side as u32, w.field.frames as u32));
    let texels: &[i8] = w.map_or(&[0, 0], |w| &w.texels);
    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("sway"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: frames },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::Rg8Snorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(texels),
        )
        .create_view(&Default::default())
}

/// Sway watcher: `[sway]` of the effects file and its map, field worked out on the watcher's thread (again only when
/// the map's text changed); none without `[sway]`, or with its map refused (stderr says so; plants keep the sines).
/// `Globals::sway`: 1 / tile, loops an hour of the sky's clock; none: all 0 (the sines).
fn sway_globals(w: Option<&crate::fx::Wind>) -> [f32; 4] {
    w.map_or([0.0; 4], |w| [1.0 / w.tile, (3600.0 / w.field.seconds).round().max(1.0), 1.0, 0.0])
}

fn watch_sway(effects: std::path::PathBuf) -> std::sync::mpsc::Receiver<Option<crate::fx::Wind>> {
    let kept = std::cell::RefCell::new(None);
    watch("sway", crate::fx::maps_dir().to_path_buf(), vec![effects.clone()], move |maps| {
        let pal = std::fs::read_to_string("data/palette.toml").ok().and_then(|t| engine::palette::Palette::parse(&t).ok()).unwrap_or_else(|| crate::fx::PALETTE.clone());
        let got = crate::fx::read_sway(&effects, maps, &pal, &mut kept.borrow_mut()).unwrap_or_else(|e| {
            eprintln!("[technoape] sway: {e}; the plants sway by the sines");
            None
        });
        (got, true)
    })
}

/// The conformal grid's warp table (ADR 0131, engine `warp.rs`): rg32float, x along b, y along a, read with
/// `textureLoad` (binding 18 of the terrain's group 0; the shader's `warp_at`).
pub(crate) fn warp_view(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    use wgpu::util::DeviceExt;
    let n = engine::warp::N as u32;
    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("warp"),
                size: wgpu::Extent3d { width: n, height: n, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            engine::warp::BYTES,
        )
        .create_view(&Default::default())
}

/// Where a frame is copied to be read back: filmstrips, shots, the bug report's screenshot.
pub(crate) fn capture_buf(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("capture"),
        size: (row_bytes() * h()) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The instances a chunk's sea quads are drawn with, of the grid `sea_grid` gave: every piece, but near at level 0, where
/// vs_sea gives a quad a piece a cell, only the rows its largest quad, `big` cells, reaches (the rest were dropped one by
/// one in the vertex shader).
pub(crate) fn sea_pieces(start: u32, n: u32, level: u8, big: u32) -> u32 {
    if start == 0 && level == 0 { n * big.min(n) } else { n * n }
}

/// A frame's row in the capture buffer: four bytes a pixel, padded to wgpu's 256.
pub(crate) fn row_bytes() -> u32 {
    (w() * 4).div_ceil(256) * 256
}
pub(crate) const MAX_CHUNKS: usize = 1 << 16;
/// Quads of the water mesh the GPU holds (48 bytes each).
pub(crate) const MAX_WQUADS: usize = 1 << 19;
/// The sea's quads are drawn in SEA_SUB x SEA_SUB pieces (shader.wgsl vs_sea has the same number).
pub(crate) const SEA_SUB: u32 = 8;
/// A chunk's sea instances: chunk * SEA_STRIDE + the first of its grid (`sea_grid`), as vs_sea reads them.
pub(crate) const SEA_STRIDE: u32 = 2048;

/// From a quad of a mesh to its end: that quad, the sea quads' largest side, and the cells of the chunk's height their
/// water lies between.
pub(crate) type SeaRun = (u32, u8, [i8; 2]);

/// A mesh's sea quads' largest side and height, from any quad to its end (the sea's lie last): a run where either grows,
/// walking back from the end. A few dozen entries at most; read by `sea_big` and `sea_span`.
pub(crate) fn sea_runs(q: &[[u32; 2]]) -> Vec<SeaRun> {
    let mut out = Vec::new();
    let mut big = 0;
    let mut span = [i8::MAX, i8::MIN];
    // (kind 7 is no quad but a river column's heights, engine `river_quads`)
    for (i, w) in q.iter().enumerate().rev().filter(|(_, w)| w[0] >> 28 != 7) {
        let side = ((w[0] >> 18) & 31).max((w[0] >> 23) & 31) as u8 + 1;
        // (as vs_sea lays them: a sloped river's corners round the cell under its own, a level one's or a melt's height
        // told in 1/4096 cell, the sea's inside its cell)
        let z = (w[0] >> 12 & 63) as i32;
        // (a cave's water, its two top bits 01, told without them; a level under the chunk's base is negative)
        let told = |v: i32| [v >> 12, (v + 4095) >> 12];
        let [lo, hi] = match w[0] >> 28 {
            13 => [z - 2, z + 2],
            5 if w[1] >> 30 == 1 => told((w[1] & 0x3fff_ffff) as i32),
            // (a lake's in 24 bits, the valley it lies in over them, engine `lake_word`)
            12 => told((w[1] << 8) as i32 >> 8),
            5 | 6 | 14 => told(w[1] as i32),
            _ => [z - 1, z],
        }
        .map(|c| c.clamp(-100, 100) as i8);
        if side > big || lo < span[0] || hi > span[1] {
            big = big.max(side);
            span = [span[0].min(lo), span[1].max(hi)];
            out.push((i as u32, big, span));
        }
    }
    out
}

/// The largest side, in cells, of the quads from `from` on (1 when there are none).
pub(crate) fn sea_big(runs: &[SeaRun], from: u32) -> u32 {
    runs.iter().rev().find(|r| r.0 >= from).map_or(1, |r| r.1 as u32)
}

/// The cells of the chunk's height the water of the quads from `from` on lies between (the whole chunk's, not known).
pub(crate) fn sea_span(runs: &[SeaRun], from: u32) -> [i8; 2] {
    runs.iter().rev().find(|r| r.0 >= from).map_or([0, 33], |r| r.2)
}

/// The grid a chunk's sea quads are cut into: (first instance in the chunk's SEA_STRIDE, pieces a side). Near, where a
/// wave or sag could show, every quad in SEA_SUB^2 (start 0). Far (a 2 m wave under a quarter pixel), only as fine as
/// keeps a piece's sag under a quarter pixel for the largest sea quad, `big` cells of its level (rounded up to B, a
/// power of two): grid 64 + (log2 B * 4 + log2 n) * 64, where vs_sea gives each quad only the pieces its size needs.
/// `px` radians a pixel, `radius` the body's, `dist` to the chunk.
pub(crate) fn sea_grid(dist: f32, px: f64, radius: f64, level: u8, big: u32) -> (u32, u32) {
    // a 2 m wave (the longest band's height, and more) under a quarter pixel
    // (not the sea's own highest wave: in a calm sea the coarse chunks' seams showed as dark dots along the horizon)
    if (dist as f64) * px * 0.25 <= 2.0 {
        return (0, SEA_SUB);
    }
    let b2 = big.clamp(1, 32).next_power_of_two();
    // the longest piece whose chord sags L^2 / 8R under a quarter pixel, and the fewest pieces a side to keep to it
    let lp = (8.0 * radius * 0.25 * px * dist as f64).sqrt();
    let mut n = 1u32;
    while n < SEA_SUB && b2 as f64 * (1u64 << level) as f64 / n as f64 > lp {
        n *= 2;
    }
    (64 + (b2.trailing_zeros() * 4 + n.trailing_zeros()) * 64, n)
}
pub(crate) const TS_RING: usize = 8;
/// Timestamps a frame writes (ADR 0025): before the ray-tracing builds, after them, after the G-buffer, after
/// the effects (ADR 0031), after `gi_trace`, after `temporal`, after the `atrous` passes, after the screen pass.
/// Slots 8.. are `gbsplit=1`'s: the G-buffer pass cut after each draw group (`GB_STAGES`), timed apart, and from 19
/// the screen's stage cut into its parts (`SC_STAGES`). 32 slots of 8 bytes: a frame's 256 in the resolve buffer.
pub(crate) const TS_N: usize = 32;
/// The screen stage's parts under `gbsplit=1`: the clouds' half-resolution march, their mirror for the water, the
/// composite's compute pass, the gas's veil, the composite's draw (with the clouds from under them and the veiled gas),
/// the sea, water and glass, the clouds' upsample (with the fog), and the rest (gas, upscale, overlays).
pub(crate) const SC_STAGES: [&str; 8] = ["cl_half", "cl_mirror", "composite", "veil", "comp_draw", "fluids", "clouds_up", "rest"];
/// The G-buffer's parts under `gbsplit=1`; the sky is in `far_land` (until 2026-12-14 in `land_depth`).
pub(crate) const GB_STAGES: [&str; 12] = ["land_depth", "cut_depth", "fluff_depth", "still_depth", "request", "tl", "land_lit", "far_land", "cut_lit", "fluff_lit", "still_lit", "models"];
/// The GPU's stages between those timestamps; `gap` is the GPU idle from the last frame's end to this one's start.
pub(crate) const GPU_STAGES: [&str; 9] = ["rt", "gbuffer", "fx", "trace", "temporal", "atrous", "screen", "total", "gap"];
/// The frame thread's stretches, back to back: together they are the frame (ADR 0025).
pub(crate) const CPU_STAGES: [&str; 16] =
    ["pose", "msgs", "edits", "apply", "select", "dispatch", "table", "fx", "acquire", "rt", "encode", "submit", "post", "present", "tail", "between"];
/// The particles the GPU holds (ADR 0031): the largest pool, "many", and the cubes of the rigid bodies near, as many as a yard in orbit with
/// the largest ship in it shows (ADR 0616; 48 bytes each).
pub(crate) const MAX_FX: usize = crate::fx::CAP[2] + crate::fx::CRACKS + (1 << 17);
/// The most bodies the GPU holds (WGSL `MAX_BODIES`, the size of `bodies` and `far` in shader_vertex.wgsl; a body
/// rides 8 bits of a chunk's, a G-buffer's and a water quad's word, a word of its own a particle's, fx.rs `slot_word`): a
/// stated limit (step 6b, was 4, then 16). A world may hold more (`engine::bodies::MAX`, 1024: ADR 0355): the
/// GPU's words carry a body's slot (`slot`), which the 256 nearest have (ADR 0356).
pub(crate) const MAX_BODIES: usize = 256;
/// The most wind seas drawn at once (`waves_tex`: a block of six layers each, 0.9 MB; ADR 0359): the device's
/// layers allow at least 42 (wgpu's 256), and this many when they allow more. A block goes to the nearest bodies
/// with a sea (water.rs `Sea::place`); a sea past them is calm, too far for its waves to show.
pub(crate) const SEA_BLOCKS_MAX: u32 = 64;
/// The blocks `waves_tex` begins with; it doubles when the seas near hold more (`Gpu::waves_room`).
const SEA_BLOCKS_FIRST: u32 = 4;
/// The wind seas' texture with `blocks` blocks: six layers a sea, 1.2 MB each, 75 MB for SEA_BLOCKS_MAX.
fn waves_texture(device: &wgpu::Device, blocks: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("waves"),
        size: wgpu::Extent3d { width: WAVES_TEX, height: WAVES_TEX, depth_or_array_layers: 6 * blocks },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
    (tex, view)
}

/// A body without a GPU slot (`slots_for`): past the 256 nearest, not drawn.
pub(crate) const NO_SLOT: u16 = u16::MAX;
/// Each body's GPU slot (ADR 0356), the index of `Globals::bodies`, held by every word the GPU reads a body from (chunk
/// info, water quad, G-buffer, lamp, far lights, particle body word). Up to 256 bodies each have their own; past that
/// the 256 nearest the camera (`dist`, one a body; the home always among them) keep one, each while it stays near, the
/// newcomer taking a freed slot. Others are drawn as points of light only (frame.rs `far_lights`, ADR 0359).
pub(crate) fn slots_for(prev: &[u16], dist: &[f64]) -> Vec<u16> {
    let n = dist.len();
    if n <= MAX_BODIES {
        return (0..n as u16).collect();
    }
    // (the home always among them; every body wants one, so none is left out by its distance alone)
    let d: Vec<f64> = dist.iter().enumerate().map(|(b, &d)| if b == 0 { f64::NEG_INFINITY } else if d < f64::INFINITY { d } else { f64::MAX }).collect();
    keep_nearest(prev, &d, MAX_BODIES)
}
/// Up to `n` places for the nearest bodies (`dist`, one a body; infinite or NaN for one that wants none), each
/// body keeping its place from `prev` while it stays among them, the one that comes taking a place one that left
/// freed; NO_SLOT for the rest. The GPU's slots (`slots_for`) and the wind seas' layer blocks (water.rs `Sea::place`).
pub(crate) fn keep_nearest(prev: &[u16], dist: &[f64], n: usize) -> Vec<u16> {
    let mut by: Vec<usize> = (0..dist.len()).filter(|&b| dist[b] < f64::INFINITY).collect();
    by.sort_by(|&a, &b| dist[a].total_cmp(&dist[b]).then(a.cmp(&b)));
    let near = &by[..by.len().min(n)];
    let (mut out, mut used) = (vec![NO_SLOT; dist.len()], vec![false; n]);
    for &b in near {
        // (a place two bodies held, as a table left by a world before can say, goes to the nearer one)
        if let Some(&s) = prev.get(b).filter(|&&s| (s as usize) < n && !used[s as usize]) {
            (out[b], used[s as usize]) = (s, true);
        }
    }
    let mut free = (0..n).filter(|&s| !used[s]);
    for &b in near {
        if out[b] == NO_SLOT {
            out[b] = free.next().expect("a place free for each of the nearest") as u16;
        }
    }
    out
}
/// This frame's slots (`set_slots`), by body: the identity until a world of more than 256 bodies sets them.
static SLOT: [std::sync::atomic::AtomicU16; engine::bodies::MAX] = {
    let mut a = [const { std::sync::atomic::AtomicU16::new(NO_SLOT) }; engine::bodies::MAX];
    let mut b = 0;
    while b < MAX_BODIES {
        a[b] = std::sync::atomic::AtomicU16::new(b as u16);
        b += 1;
    }
    a
};
/// Body `body`'s GPU slot this frame, None past the 256 nearest.
pub(crate) fn slot(body: u16) -> Option<usize> {
    SLOT.get(body as usize).map(|s| s.load(std::sync::atomic::Ordering::Relaxed)).filter(|&s| s != NO_SLOT).map(|s| s as usize)
}
/// The slot a GPU word packs for `body`: its own, 0 for one without (whose words are not drawn).
pub(crate) fn gpu_body(body: u16) -> u16 {
    slot(body).map_or(0, |s| s as u16)
}
/// Body `body`'s slot as a uniform word the shaders compare a slot with (the camera's body): MAX_BODIES, which no slot
/// is, for none (the inertial frame, a body past the 256 nearest).
pub(crate) fn body_word(body: usize) -> f32 {
    u16::try_from(body).ok().and_then(slot).map_or(MAX_BODIES as f32, |s| s as f32)
}
/// Bumped whenever a body's slot changes (`set_slots`): what was packed with the old ones (the outline) is packed again.
pub(crate) static SLOTS_MOVED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// This frame's slots (`slots_for`), once a frame before any word is packed: each slot's body (NO_SLOT for an empty
/// one), and the bodies whose slot changed (their chunks' entries and water are written again).
pub(crate) fn set_slots(dist: &[f64]) -> ([u16; MAX_BODIES], Vec<u16>) {
    let prev: Vec<u16> = SLOT[..dist.len()].iter().map(|s| s.load(std::sync::atomic::Ordering::Relaxed)).collect();
    let now = slots_for(&prev, dist);
    let (mut body, mut moved) = ([NO_SLOT; MAX_BODIES], Vec::new());
    for (b, (&p, &s)) in prev.iter().zip(&now).enumerate() {
        if p != s {
            SLOT[b].store(s, std::sync::atomic::Ordering::Relaxed);
            moved.push(b as u16);
        }
        if s != NO_SLOT {
            body[s as usize] = b as u16;
        }
    }
    if !moved.is_empty() {
        SLOTS_MOVED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    (body, moved)
}
/// A body in the G-buffer's albedo alpha: shader_vertex.wgsl `gb_alpha` on the CPU, for the test that holds it.
#[cfg(test)]
pub(crate) fn gb_alpha(body: u16) -> f32 {
    body as f32 / 255.0
}
/// The full moon's light, a quarter of the sun's direct light and bluish: night stays readable (ADR 0022).
pub(crate) const MOON_LIGHT: Vec3 = Vec3::new(0.12, 0.14, 0.18);
/// A molten moon's own light, all of it magma: about three times the sunlight a full one sends back, orange. [draft]
pub(crate) const MOLTEN_LIGHT: Vec3 = Vec3::new(0.42, 0.16, 0.04);
/// The lamps the GPU holds: the nearest to the camera within LAMP_REACH metres (ADR 0022; 1024 since ADR 0025, H).
pub(crate) const MAX_LAMPS: usize = 1024;
/// The light texels' table (shader.wgsl `tl_request`, ADR 0433): its hash slots (a power of two) and the texels it
/// holds; as shader.wgsl's TL_SLOTS and TL_TEXELS
pub(crate) const TL_SLOTS: usize = 1 << 21;
pub(crate) const TL_TEXELS: usize = 1 << 19;
/// A texel's place in the table: key, point, normal, tilt, light (shader.wgsl `TlEnt`)
const TL_ENT_BYTES: usize = 80;
/// The clouds' map's side in texels (clouds.wgsl CL_TEX): the most air columns a face edge.
pub(crate) const SKY_TEX: u32 = 128;
pub(crate) const LAMP_REACH: f64 = 48.0;
/// The lamp grid (ADR 0025, H): LAMP_G^3 cells of LAMP_CELL metres in the camera's frame, the camera in the
/// middle, each a range into a list of the lamps that reach it: LAMP_R (as in shader.wgsl) or nearer, so a lamp
/// is listed in at most 7^3 cells.
pub(crate) const LAMP_G: usize = 32;
// (8 m cells since the reach doubled, ADR 0072: a lamp still spans at most 7 cells an axis)
pub(crate) const LAMP_CELL: f32 = 8.0;
pub(crate) const LAMP_R: f32 = 24.0;
pub(crate) const LAMP_GRID_LEN: usize = LAMP_G * LAMP_G * LAMP_G + 1 + MAX_LAMPS * 343;

/// The blocks that give light within LAMP_REACH of the camera, and the glowing fluids' surfaces (lava,
/// `World::fluid_lamps`) and the caves' glowing patches (`World::grotto_lamps`, those that `lies` says stand), nearest first: (body, middle, light). `cams` is the camera in each body's coordinates.
pub(crate) fn gather_lamps(w: &World, cams: &[DVec3], lies: impl Fn(engine::world::Block, &engine::clutter::Thing) -> bool) -> Vec<(u16, DVec3, [f32; 3])> {
    let mut grown = Vec::new();
    w.grotto_lamps(cams, LAMP_REACH, lies, &mut grown);
    let other = w.fluid_lamps(cams, LAMP_REACH).into_iter().chain(grown).filter_map(|(bi, x, l)| {
        let d = (x - cams[bi as usize]).length();
        (d < LAMP_REACH).then_some((d, bi, x, l))
    });
    let mut out: Vec<(f64, u16, DVec3, [f32; 3])> = w
        .lights_near(cams, LAMP_REACH)
        // (a torch, candle or fireplace without oxygen stands there unlit)
        .filter(|l| !w.models.get(&l.0).and_then(|m| engine::blocks::BLOCKS.get(*m)).is_some_and(|d| d.flame) || !w.flame_out(l.0))
        .map(|(b, l, x, d)| (d, b.body, x, l))
        .chain(other)
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().take(MAX_LAMPS).map(|l| (l.1, l.2, l.3)).collect()
}

/// The world's lamps with the effects' and the models' states' added (ADR 0050), held to the Lamps setting's
/// `cap` in all: when there are more, the nearest to the camera, as `gather_lamps` keeps them.
pub(crate) fn cap_lamps<'a>(all: impl Iterator<Item = &'a (u16, DVec3, [f32; 3])>, cams: &[DVec3], cap: usize) -> Vec<(u16, DVec3, [f32; 3])> {
    let mut out: Vec<_> = all.copied().collect();
    // (sorted only when over: the usual frame keeps the world's own order, already nearest first)
    if out.len() > cap {
        let d = |l: &(u16, DVec3, [f32; 3])| (l.1 - cams[l.0 as usize]).length_squared();
        out.sort_by(|a, b| d(a).total_cmp(&d(b)));
        out.truncate(cap);
    }
    out
}

/// The lamp of the block in hand (bug 2026-11-13_14-31-01): a block that gives light lights the world from the
/// hand, 0.4 m ahead of the eye and 0.3 m under it, as `cap_lamps` takes it (body `cf`, world place, light).
/// A flame (a torch, ADR 0117) that is out there (`World::held_flame_out`: water, no oxygen) gives none.
pub(crate) fn held_lamp(world: &World, d: Option<&engine::blocks::Def>, cf: u16, eye: DVec3, fwd: DVec3, up: DVec3) -> Option<(u16, DVec3, [f32; 3])> {
    let at = eye + fwd * 0.4 - up * 0.3;
    d.filter(|d| d.light != [0.0; 3] && !(d.flame && world.held_flame_out(at))).map(|d| (cf, at, d.light))
}

/// Lamps other players hold (ADR 0117): from each roster entry (`net::Player::hand`, once a second), at its hand as
/// `held_lamp` puts this player's, eye 1.5 m over its feet, each with its holder's id; `me` left out. (shortcut: a
/// light moves with the roster's once a second, not with the players' own moves)
pub(crate) fn others_lamps(world: &World, others: &[engine::net::Player], me: u32) -> Vec<(u32, (u16, DVec3, [f32; 3]))> {
    others
        .iter()
        .filter(|o| o.id != me && (o.hand != 0 || o.off != 0))
        .filter_map(|o| {
            let pos = DVec3::from_array(o.pos);
            let body = world.frame_at(pos);
            let up = (pos - world.bodies.get(body)?.centre).normalize_or(DVec3::Z);
            let fwd = DVec3::from_array(o.fwd.map(f64::from));
            let fwd = (fwd - up * fwd.dot(up)).normalize_or(up.any_orthonormal_vector());
            // the hand's light, else the offhand's (ADR 0321)
            [o.hand, o.off].into_iter().find_map(|m| held_lamp(world, engine::blocks::BLOCKS.get(m), body as u16, pos + up * 1.5, fwd, up)).map(|l| (o.id, l))
        })
        .collect()
}

#[cfg(test)]
mod lamp_tests {
    use super::*;

    /// The rects every placeable block's cube takes in a 32 px slot with its painting (the creative list's
    /// cost, ADR 0233), and the texels they cover (what it took before a side's runs were merged); by hand.
    #[test]
    #[ignore]
    fn cube_rects_of_every_block() {
        let set = engine::textures::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/textures")), &engine::blocks::BLOCKS);
        let (placed, _, _) = place(rows_of(set), TEX_LAYERS);
        let first = |f: &Option<engine::textures::Face>| f.as_ref().and_then(|f| match (f.fine, f.variants.len()) { (true, 4..) => Some(halve(&f.variants[..4])), (true, _) => None, _ => f.variants.first().copied() });
        *PAINTING.write().unwrap() = placed.iter().filter(|((_, q), _, _)| *q == 0).map(|((id, _), p, _)| (*id, [first(&p.faces[0]), first(&p.faces[1])])).collect();
        let (mut rects, mut cubes, mut texels) = (0, 0, 0);
        for d in engine::blocks::BLOCKS.placeable() {
            let (colour, side, pattern) = shown(d, (0.0, 0.0));
            let pt = painting(d);
            let mut p = crate::hud::Paint::new(1920.0, 1080.0);
            crate::hud::cube(&mut |x, y, w, h, c, g| p.rect(x, y, w, h, c, g), 0.0, 0.0, 32.0, colour, side, pattern, 1.0, [pt[0].as_ref(), pt[1].as_ref()]);
            // a top texel is one rect u high
            let u = p.out.iter().map(|r| (r.xy[1] - r.xy[3]).abs()).fold(f32::MAX, f32::min) * 1080.0 / 2.0;
            texels += crate::hud::tests::texels(&p.out, u, 1080.0);
            rects += p.out.len();
            cubes += 1;
        }
        println!("{cubes} cubes, {rects} rects for {texels} texels, {:.0} a cube", rects as f64 / cubes as f64);
    }

    /// The pipelines' file: written when it was compiled for and grew, left alone when the pipelines were at hand, dropped when it spared
    /// nothing (measured 2026-12-25: 60,589,743 bytes before and after 106 s of compiling).
    #[test]
    fn a_pipeline_file_that_spares_nothing_is_dropped() {
        use super::{kept, Kept};
        let s = std::time::Duration::from_secs;
        assert_eq!(kept(0, 8_888_879, s(106)), Kept::New);
        assert_eq!(kept(0, 8_971_000, s(1)), Kept::Asis, "the driver's own: no use to another exe");
        assert_eq!(kept(60_589_743, 60_589_743, s(106)), Kept::Useless);
        assert_eq!(kept(60_589_743, 60_589_743, s(1)), Kept::Asis);
        assert_eq!(kept(60_589_743, 66_500_000, s(106)), Kept::New);
        assert_eq!(kept(60_589_743, 60_600_000, s(30)), Kept::New, "one pipeline changed");
        assert_eq!(kept(60_589_743, 60_589_743, s(15)), Kept::Asis, "a slow PC with all of them kept");
    }

    #[test]
    fn the_lamps_of_effects_and_models_count_against_the_cap() {
        let lamp = |d: f64| (0u16, DVec3::X * d, [1.0f32; 3]);
        let world = [lamp(1.0), lamp(2.0)];
        let extra = [lamp(9.0), lamp(0.5)];
        let kept = cap_lamps(world.iter().chain(&extra), &[DVec3::ZERO], 2);
        let ds: Vec<f64> = kept.iter().map(|l| l.1.x).collect();
        assert_eq!(ds, [0.5, 1.0], "two in all, the nearest");
        assert_eq!(cap_lamps(world.iter(), &[DVec3::ZERO], 16).len(), 2, "under the cap: all");
    }

    /// Bug 2026-11-13_14-31-01: a block that gives light lights the world from the hand, in its light's colour,
    /// a little ahead of the eye; one that does not, nothing.
    #[test]
    fn a_held_lamp_gives_light_from_the_hand() {
        let b = &engine::blocks::BLOCKS;
        let w = World::new(768, 256, 1);
        let up = w.bodies[0].spawn;
        let eye = w.bodies[0].centre + up * (w.bodies[0].height(up) + 1.6);
        let fwd = up.any_orthonormal_vector();
        for name in ["lamp", "torch"] {
            let lamp = b.get(b.id(name)).unwrap();
            let (body, at, light) = held_lamp(&w, Some(lamp), 0, eye, fwd, up).expect("it gives light");
            assert_eq!((body, light), (0, lamp.light), "{name}: by its row");
            assert!((at - eye).length() < 1.0 && (at - eye).dot(fwd) > 0.0, "in hand, ahead of the eye: {at}");
        }
        assert!(held_lamp(&w, b.get(b.id("dirt")), 0, eye, fwd, up).is_none(), "dirt gives none");
        assert!(held_lamp(&w, None, 0, eye, fwd, up).is_none(), "an empty hand none");
    }

    /// ADR 0117: a torch held under water is out; a lamp there stays lit.
    #[test]
    fn a_held_torch_is_out_under_water() {
        let b = &engine::blocks::BLOCKS;
        let w = World::new(768, 256, 1);
        let body = &w.bodies[0];
        let sea = body.layer_r(body.sea.unwrap());
        // (a spiral of directions over the whole planet, the first over deep sea)
        let d = (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).find(|d| body.height(*d) < sea - 4.0).expect("a sea");
        let eye = body.centre + d * (sea - 1.0);
        let fwd = d.any_orthonormal_vector();
        assert!(w.water_surface(eye + fwd * 0.4 - d * 0.3).is_some(), "the hand is under water");
        assert!(held_lamp(&w, b.get(b.id("torch")), 0, eye, fwd, d).is_none(), "the torch is out");
        assert!(held_lamp(&w, b.get(b.id("lamp")), 0, eye, fwd, d).is_some(), "the lamp is lit");
    }

    /// A torch standing over the air gives no light, a lamp there does; in a kept room the torch does too, and a torch held there.
    #[test]
    fn a_placed_torch_without_oxygen_is_dark() {
        let b = &engine::blocks::BLOCKS;
        let mut w = World::new(768, 256, 1);
        let r = w.bodies[0].radius + 1200.0;
        let at = w.block_at(w.bodies[0].centre + DVec3::Z * r);
        let lamp = engine::world::Block { pos: at.pos + glam::IVec3::X * 3, ..at };
        w.set_block(at, b.id("torch"));
        w.set_block(lamp, b.id("lamp"));
        let eye = w.block_centre(at);
        let cams = vec![eye; w.bodies.len()];
        let lit = |w: &World| (gather_lamps(w, &cams, |_, _| true).len(), held_lamp(w, b.get(b.id("torch")), 0, eye, DVec3::X, DVec3::Z).is_some());
        assert_eq!(lit(&w), (1, false));
        w.rooms.insert(at);
        assert_eq!(lit(&w), (2, true));
    }

    /// ADR 0117: another player's held torch is a lamp in this client's list, at its hand; this player's own
    /// roster entry and an empty or dark hand are none.
    #[test]
    fn another_players_held_torch_is_a_lamp_here() {
        let b = &engine::blocks::BLOCKS;
        let w = World::new(768, 256, 1);
        let up = w.bodies[0].spawn;
        let feet = w.bodies[0].centre + up * w.bodies[0].height(up);
        let p = |id: u32, hand: u16| engine::net::Player { id, name: format!("p{id}"), pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0, hand, wear: [0; 5], off: 0 };
        let torch = b.id("torch");
        let got = others_lamps(&w, &[p(1, torch), p(2, torch), p(3, 0), p(4, b.id("dirt"))], 1);
        assert_eq!(got.len(), 1, "player 2's only: {got:?}");
        // (a torch in the offhand beside a dark hand lights too, ADR 0321)
        let off = engine::net::Player { off: torch, ..p(5, b.id("dirt")) };
        assert_eq!(others_lamps(&w, &[off], 1).len(), 1, "the offhand's torch");
        let (id, (body, at, light)) = got[0];
        assert_eq!(id, 2);
        assert_eq!((body, light), (0, b.get(torch).unwrap().light));
        let h = (at - feet).dot(up);
        assert!((0.9..1.5).contains(&h) && (at - feet).length() < 1.6, "at its hand: {h} m up");
    }
}

/// The lamp grid for the lamps at `lamps` (from the camera, in its frame): LAMP_G^3 + 1 offsets into the same
/// list, then each cell's lamps; cell c's are `[out[c], out[c + 1])`.
pub(crate) fn lamp_grid(lamps: &[LampGpu]) -> Vec<u32> {
    let (g, n) = (LAMP_G as i32, LAMP_G * LAMP_G * LAMP_G);
    let o = -(LAMP_G as f32) * LAMP_CELL * 0.5;
    let cells = |p: [f32; 4]| {
        let c = |x: f32| ((x - o) / LAMP_CELL).floor() as i32;
        let r = |a: usize| (c(p[a] - LAMP_R).max(0), c(p[a] + LAMP_R).min(g - 1));
        let (x, y, z) = (r(0), r(1), r(2));
        // how far the lamp is from cell i's span along one axis
        let d = move |a: f32, i: i32| {
            let lo = o + i as f32 * LAMP_CELL;
            (lo - a).max(a - lo - LAMP_CELL).max(0.0)
        };
        (z.0..=z.1)
            .flat_map(move |k| (y.0..=y.1).flat_map(move |j| (x.0..=x.1).map(move |i| (i, j, k))))
            .filter(move |&(i, j, k)| {
                let (dx, dy, dz) = (d(p[0], i), d(p[1], j), d(p[2], k));
                dx * dx + dy * dy + dz * dz < LAMP_R * LAMP_R
            })
            .map(move |(i, j, k)| ((k * g + j) * g + i) as usize)
    };
    let mut out = vec![0u32; n + 1];
    for l in lamps {
        for c in cells(l.pos) {
            out[c + 1] += 1;
        }
    }
    out[0] = n as u32 + 1;
    for c in 0..n {
        out[c + 1] += out[c];
    }
    let mut at = out[..n].to_vec();
    out.resize(out[n] as usize, 0);
    for (li, l) in lamps.iter().enumerate() {
        for c in cells(l.pos) {
            out[at[c] as usize] = li as u32;
            at[c] += 1;
        }
    }
    out
}

#[cfg(test)]
mod eclipse_tests {
    use super::*;
    // a body is in the mask whenever, from some point of another body's surface, its disc and the light's
    // overlap: sampled points against the masks, with the moon passing between the planet and the sun
    #[test]
    fn the_masks_hold_every_body_that_can_cover_a_light() {
        let mut g: Globals = bytemuck::Zeroable::zeroed();
        g.moon_col[3] = 1.0;
        g.sun_pos = [1.0e8, 0.0, 0.0, 7.0e5];
        g.bodies[0].ctr = [0.0, -4000.0, 0.0, 3900.0];
        let mut overlaps_seen = [0, 0];
        for k in 0..400 {
            let a = k as f64 / 400.0 * std::f64::consts::TAU;
            let m = DVec3::new(a.cos(), a.sin(), 0.3 * a.sin()) * 60_000.0 + DVec3::new(0.0, -4000.0, 0.0);
            g.bodies[1].ctr = [m.x as f32, m.y as f32, m.z as f32, 1000.0];
            let masks = eclipse_masks(&g);
            let v = |a: [f32; 4]| (DVec3::new(a[0] as f64, a[1] as f64, a[2] as f64), a[3] as f64);
            let lights = [v(g.sun_pos), v(g.bodies[1].ctr)];
            for (li, &(l, lr)) in lights.iter().enumerate() {
                for i in 0..2 {
                    if li == 1 && i == 1 {
                        continue;
                    }
                    let (c, r) = v(g.bodies[i].ctr);
                    let (cj, rj) = v(g.bodies[1 - i].ctr);
                    // points over the other body's surface, up to AMP above it
                    for s in 0..200 {
                        let (u, w) = (s as f64 * 0.618_034 % 1.0, s as f64 / 200.0);
                        let (th, z) = (u * std::f64::consts::TAU, 2.0 * w - 1.0);
                        let d = DVec3::new((1.0 - z * z).sqrt() * th.cos(), (1.0 - z * z).sqrt() * th.sin(), z);
                        let p = cj + d * (rj + engine::world::AMP * w);
                        let (ld, bv) = (l - p, c - p);
                        let sep = ld.angle_between(bv);
                        if sep < (lr / ld.length()).min(1.0).asin() + (r / bv.length()).min(1.0).asin() {
                            overlaps_seen[li] += 1;
                            assert_eq!(masks[li][i / 32] >> (i % 32) & 1, 1,"light {li} body {i} at step {k}");
                        }
                    }
                }
            }
        }
        assert!(overlaps_seen[0] > 0 && overlaps_seen[1] > 0, "the test saw no eclipse: {overlaps_seen:?}");
    }

    // shader_light.wgsl `left_by` without its early out: what body (c, r) leaves of a light disc (l, lr) seen from p
    fn left_by(c: DVec3, r: f64, p: DVec3, l: DVec3, lr: f64) -> f64 {
        let (v, ld) = (c - p, l - p);
        let (dist, ll) = (v.length(), ld.length());
        if r <= 0.0 || dist <= r || dist - r > ll {
            return 1.0;
        }
        let (rs, rb) = ((lr / ll).min(1.0).asin(), (r / dist).asin());
        let d = ld.cross(v).length().atan2(ld.dot(v));
        let lens = |a: f64, b: f64| a * a * ((d * d + a * a - b * b) / (2.0 * d * a)).clamp(-1.0, 1.0).acos();
        let k = ((-d + rs + rb) * (d + rs - rb) * (d - rs + rb) * (d + rs + rb)).max(0.0).sqrt() * 0.5;
        1.0 - ((lens(rs, rb) + lens(rb, rs) - k) / (std::f64::consts::PI * rs * rs)).clamp(0.0, 1.0)
    }

    // the light left at points over every receiver's surface (up to AMP above it): every other body tested (the
    // reference) against only the bodies in that receiver's row; returns the eclipses seen
    fn rows_match_the_full_test(g: &Globals) -> usize {
        let v = |a: [f32; 4]| (DVec3::new(a[0] as f64, a[1] as f64, a[2] as f64), a[3] as f64);
        let rows = eclipse_masks_by_receiver(g);
        let mi = g.moon_col[3] as usize;
        let lights = [v(g.sun_pos), v(g.bodies[mi].ctr)];
        let mut seen = 0;
        for (j, b) in g.bodies.iter().enumerate().filter(|(_, b)| b.ctr[3] > 0.0) {
            let (cj, rj) = v(b.ctr);
            for s in 0..300 {
                let (u, w) = (s as f64 * 0.618_034 % 1.0, s as f64 / 300.0);
                let (th, z) = (u * std::f64::consts::TAU, 2.0 * w - 1.0);
                let p = cj + DVec3::new((1.0 - z * z).sqrt() * th.cos(), (1.0 - z * z).sqrt() * th.sin(), z) * (rj + engine::world::AMP * w);
                for (li, &(l, lr)) in lights.iter().enumerate() {
                    let (mut full, mut row) = (1.0, 1.0);
                    for (i, o) in g.bodies.iter().enumerate() {
                        if i == j || (li == 1 && i == mi) {
                            continue;
                        }
                        let (c, r) = v(o.ctr);
                        let left = left_by(c, r, p, l, lr);
                        full *= left;
                        if rows[j][li][i / 32] >> (i % 32) & 1 == 1 {
                            row *= left;
                        }
                    }
                    assert_eq!(full, row, "receiver {j}, light {li}, point {s}");
                    seen += (full < 1.0) as usize;
                }
            }
        }
        seen
    }

    /// A mask per receiving body (the 0368 row's idea): Luna passing between Terra and the sun covers the same share of
    /// the sun with Terra's row as with every body tested; Terra's row leaves out a body shading only another far off.
    #[test]
    fn a_receivers_row_gives_the_same_eclipse_as_every_body() {
        let mut g: Globals = bytemuck::Zeroable::zeroed();
        g.moon_col[3] = 1.0;
        g.sun_pos = [1.0e8, 0.0, 0.0, 7.0e5];
        g.bodies[0].ctr = [0.0, 0.0, 0.0, 3900.0];
        // a body far off, and one between it and the sun: it shades the far one only
        g.bodies[2].ctr = [0.0, 1.0e6, 0.0, 800.0];
        g.bodies[3].ctr = [5.0e5, 1.0e6, 0.0, 400.0];
        let mut seen = 0;
        for k in 0..40 {
            let a = (k as f64 / 40.0 - 0.5) * 0.4;
            let m = DVec3::new(a.cos(), a.sin(), 0.02) * 60_000.0;
            g.bodies[1].ctr = [m.x as f32, m.y as f32, m.z as f32, 1000.0];
            seen += rows_match_the_full_test(&g);
            let rows = eclipse_masks_by_receiver(&g);
            assert_eq!(rows[0][0][0] >> 3 & 1, 0, "Terra's row leaves out body 3 at step {k}: {:b}", rows[0][0][0]);
            assert_eq!(rows[2][0][0] >> 3 & 1, 1, "body 2's row holds it");
            assert_eq!(eclipse_masks(&g)[0][0] >> 3 & 1, 1, "the union holds it");
        }
        assert!(seen > 0, "Luna covered the sun from Terra at some step");
    }

    /// A ray that leaves Terra and hits a piece is lit by the piece's row (shader_light.wgsl `seen`): a piece in
    /// another's shadow is in that piece's row and not in Terra's, so the start body's row would light it in full sun.
    #[test]
    fn a_ray_hitting_another_body_is_lit_by_that_bodys_row() {
        let mut g: Globals = bytemuck::Zeroable::zeroed();
        g.moon_col[3] = 1.0;
        g.sun_pos = [1.0e8, 0.0, 0.0, 7.0e5];
        g.bodies[0].ctr = [0.0, 0.0, 0.0, 3600.0];
        g.bodies[1].ctr = [0.0, 3.0e5, 0.0, 1000.0];
        // piece A beside Terra off the sun line, piece B between A and the sun
        g.bodies[2].ctr = [0.0, 2.0e4, 0.0, 200.0];
        g.bodies[3].ctr = [5000.0, 2.0e4, 0.0, 300.0];
        let rows = eclipse_masks_by_receiver(&g);
        let (v, c) = (DVec3::new(0.0, 2.0e4, 200.0), DVec3::new(5000.0, 2.0e4, 0.0));
        assert!(left_by(c, 300.0, v + DVec3::new(0.0, 0.0, -200.0) + DVec3::new(200.0, 0.0, 0.0), DVec3::new(1.0e8, 0.0, 0.0), 7.0e5) < 1.0, "B shades A's sunward side");
        assert_eq!((rows[2][0][0] >> 3 & 1, rows[0][0][0] >> 3 & 1), (1, 0), "B in A's row, not in Terra's");
        let s = include_str!("shader_light.wgsl").replace("\r\n", "\n");
        let f = &s[s.find("fn seen(").unwrap()..];
        let f = &f[..f.find("\n}").unwrap()];
        assert!(f.contains("let owner = select((c.info >> 8u) & 255u, body, met_player);") && f.contains("let l = light(p + d * h.t, brot(g.bodies[owner], hn), owner);"), "seen() lights a hit by its chunk's body");
        assert_eq!(f.matches(" light(").count(), 1, "each call is a copy the driver compiles: 90 s of a first start");
    }

    /// A point farther over its body than `ECL_REACH` (a player 20 km over Terra) can be shaded by a body Terra's
    /// row leaves out; `light()` tests every body there, at the same reach as the rows'.
    #[test]
    fn a_point_far_over_its_body_tests_every_body() {
        let mut g: Globals = bytemuck::Zeroable::zeroed();
        g.moon_col[3] = 1.0;
        g.sun_pos = [1.0e8, 0.0, 0.0, 7.0e5];
        g.bodies[0].ctr = [0.0, 0.0, 0.0, 3600.0];
        g.bodies[1].ctr = [0.0, 3.0e5, 0.0, 1000.0];
        // a piece between the sun and a point 20 km over Terra's pole, off Terra's own line to the sun
        g.bodies[2].ctr = [8000.0, 0.0, 23_600.0, 300.0];
        let rows = eclipse_masks_by_receiver(&g);
        let p = DVec3::new(0.0, 0.0, 23_600.0);
        assert!(left_by(DVec3::new(8000.0, 0.0, 23_600.0), 300.0, p, DVec3::new(1.0e8, 0.0, 0.0), 7.0e5) < 1.0, "the piece covers the sun there");
        assert_eq!(rows[0][0][0] >> 2 & 1, 0, "Terra's row leaves it out");
        let s = include_str!("shader_light.wgsl").replace("\r\n", "\n");
        assert!(s.contains(&format!("const ECL_REACH: f32 = {:.1};", ECL_REACH)), "the shader's reach is the rows'");
        assert!(s.contains("let far_off = length(p - g.bodies[body].ctr.xyz) > g.bodies[body].ctr.w + ECL_REACH;")
            && s.contains("var em = select(ecl_rx[body][w / 4u][w % 4u], used_bits(w) & ~select(0u, 1u << (body % 32u), body / 32u == w), far_off);")
            && s.contains("var mm = select(ecl_rx[body][2u + w / 4u][w % 4u], used_bits(w) & ~select(0u, 1u << (mi % 32u), mi / 32u == w), far_off);"), "every body in use past the reach");
        // the empty slots: zero centre and radius leave the light whole, no NaN, even at the origin
        for q in [DVec3::ZERO, p, DVec3::new(1.0, 2.0, 3.0)] {
            assert_eq!(left_by(DVec3::ZERO, 0.0, q, DVec3::new(1.0e8, 0.0, 0.0), 7.0e5), 1.0, "an empty slot at {q}");
        }
        assert!(s.contains("if (bc.w <= 0.0 || dist <= bc.w || dist - bc.w > ll) { return 1.0; }"), "the shader's left_by returns first for an empty slot");
        let used = s.find("fn used_bits(w: u32) -> u32 {").map(|k| &s[k..k + s[k..].find("\n}").unwrap()]).expect("used_bits");
        assert!(used.contains("let n = u32(g.gas2.y);") && used.contains("return (1u << (n - 32u * w)) - 1u;"), "{used}");
        // the own body: Terra hides the sun from a point 20 km over its night side, and `occ` (its own left_by, outside
        // the masks) is that shadow, far from its limb too; the moon's far-off loop keeps the own body's bit
        let night = DVec3::new(-23_600.0, 0.0, 0.0);
        assert_eq!(left_by(DVec3::ZERO, 3600.0, night, DVec3::new(1.0e8, 0.0, 0.0), 7.0e5), 0.0, "Terra eclipses the sun there");
        assert_eq!(left_by(DVec3::ZERO, 3600.0, DVec3::new(0.0, 23_600.0, 0.0), DVec3::new(1.0e8, 0.0, 0.0), 7.0e5), 1.0, "and not off its limb");
        assert!(s.contains("let occ = left_by(body, p, g.sun_pos.xyz, g.sun_pos.w) * sunset_at(up, sd, body, dip);"), "the own body's shadow for any point");
    }

    /// A point 20 km over Terra just past the terminator still sees the whole sun round the limb, where the sunset's
    /// near-ground fade (shader_light.wgsl `sunset`, on a body with a sea) would leave none: past `ECL_REACH` the own
    /// sphere's cover alone; under it, the fade as before.
    #[test]
    fn a_point_high_past_the_terminator_keeps_the_sun() {
        let sun = DVec3::new(1.0e8, 0.0, 0.0);
        let smooth = |a: f64, b: f64, x: f64| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        // the shader's: the fade's band lowered by the geometric horizon's dip at radius r, counted from the terrain's
        // reach over the body's radius R (so all ground, mountains too, keeps the old fade)
        let dip = |r: f64| (1.0 - ((3600.0 + ECL_REACH) / r).powi(2)).max(0.0).sqrt();
        let fade = |up: DVec3, sd: DVec3, r: f64| smooth(-0.03 - dip(r), 0.12 - dip(r), up.dot(sd));
        let day = |up: DVec3, sd: DVec3, r: f64| smooth(-0.2 - dip(r), 0.15 - dip(r), up.dot(sd));
        let up = DVec3::new(-0.1, 0.0, 1.0).normalize();
        let high = up * (3600.0 + 20_000.0);
        let sd = (sun - high).normalize();
        assert_eq!(left_by(DVec3::ZERO, 3600.0, high, sun, 7.0e5), 1.0, "the sun clear of Terra's limb");
        assert!(smooth(-0.03, 0.12, up.dot(sd)) == 0.0 && fade(up, sd, high.length()) == 1.0, "the old fade left none, the dip all of it");
        // on the ground (r = R, and under it) the fade and the day are the old ones, for every sun height
        for k in -20..=20 {
            let x: f64 = k as f64 * 0.025;
            let s2 = DVec3::new((1.0 - x * x).sqrt(), 0.0, x);
            for r in [3600.0, 3590.0, 4000.0, 3600.0 + ECL_REACH] {
                assert_eq!(fade(DVec3::Z, s2, r), smooth(-0.03, 0.12, x), "fade at sun height {x}, r {r}");
                assert_eq!(day(DVec3::Z, s2, r), smooth(-0.2, 0.15, x), "day at sun height {x}, r {r}");
            }
        }
        // continuous across ECL_REACH (no jump at 500 m) in the twilight band
        for x in [-0.4f64, -0.3, -0.1, -0.05] {
            let s2 = DVec3::new((1.0 - x * x).sqrt(), 0.0, x);
            let (a, b) = (fade(DVec3::Z, s2, 3600.0 + ECL_REACH - 0.1), fade(DVec3::Z, s2, 3600.0 + ECL_REACH + 0.1));
            assert!((a - b).abs() < 1e-3, "sun height {x}: {a} under the reach, {b} over");
        }
        let s = include_str!("shader_light.wgsl").replace("\r\n", "\n");
        assert!(s.contains("let dip = sqrt(max(0.0, 1.0 - pow((g.bodies[body].ctr.w + ECL_REACH) / length(p - g.bodies[body].ctr.xyz), 2.0)));"), "the dip");
        assert!(s.contains("return select(1.0, smoothstep(-0.03 - dip, 0.12 - dip, dot(up, sd)), g.bodies[body].sea >= 0.0);"), "the fade by the dip");
        assert!(s.contains("let occ = left_by(body, p, g.sun_pos.xyz, g.sun_pos.w) * sunset_at(up, sd, body, dip);") && s.contains("o.day = smoothstep(-0.2 - dip, 0.15 - dip, dot(up, sd)) * ecl;"), "the sun and the day by the same dip");
    }

    /// Many bodies: 150 round Terra on rings and shells, the same light from every receiver's row as from
    /// every body tested.
    #[test]
    fn many_bodies_rows_give_the_same_light_as_every_body() {
        let mut g: Globals = bytemuck::Zeroable::zeroed();
        g.moon_col[3] = 1.0;
        g.sun_pos = [1.0e8, 2.0e7, 0.0, 7.0e5];
        g.bodies[0].ctr = [0.0, 0.0, 0.0, 3600.0];
        g.bodies[1].ctr = [3.0e5, 1.0e5, 0.0, 1000.0];
        for i in 2..152 {
            let a = i as f32 * 2.399_963;
            let d = 4500.0 + i as f32 * 40.0;
            g.bodies[i].ctr = [a.cos() * d, a.sin() * d, (i % 9) as f32 * 300.0 - 1200.0, 20.0 + (i % 13) as f32 * 30.0];
        }
        assert!(rows_match_the_full_test(&g) > 0, "some piece shaded another");
    }
}

/// The light texels' table (ADR 0433): the shader's sizes are the buffers', its entry the bytes kept for one, and
/// the lit pass reads the table only when this frame filled it.
#[test]
fn light_texels_table_matches_its_buffers() {
    let src = include_str!("shader.wgsl");
    assert!(src.contains(&format!("const TL_SLOTS: u32 = {}u;", TL_SLOTS)) && src.contains(&format!("const TL_TEXELS: u32 = {}u;", TL_TEXELS)));
    assert!(TL_SLOTS.is_power_of_two());
    assert!(src.contains("struct TlEnt { key: vec4u, at: vec4f, ln: vec4f, bn: vec4f, r: vec4f };") && TL_ENT_BYTES == 5 * 16);
    assert!(src.contains("g.n_lamps.w != 0u && tl_worth(lp, fpx) && tl_find("));
}

/// `refl_share=` reaches the shader's `REFL_SHARE`, and without subgroups no quad op is left and none is shared.
#[test]
fn refl_share_sets_the_shader_and_falls_back_without_subgroups() {
    let src = include_str!("shader.wgsl");
    assert!(refl_share(src, 2, true).contains("const REFL_SHARE: u32 = 2u;"));
    let plain = refl_share(src, 2, false);
    assert!(plain.contains("const REFL_SHARE: u32 = 0u;") && !plain.contains("quadSwap"));
}

/// The shader's slow waves and floods are the engine's (`engine::swell`, `engine::floods`): what floats lies on what is drawn.
#[test]
fn the_slow_waves_and_floods_are_the_engines() {
    let w = include_str!("shader_water.wgsl");
    let rows = engine::swell::TRAINS.map(|t| format!("vec4f({:.2}, {:.1}, {:.2}, {:.1})", t[0], t[1], t[2], t[3])).join(", ");
    assert!(w.contains(&format!("array<vec4f, 4>({rows})")), "{rows}");
    assert!(w.contains(&format!("smoothstep(b.w, b.w + {:.1}, far)", engine::floods::SLOPE_M)));
    assert!(include_str!("shader_vertex.wgsl").contains(&format!("const FLOODS: u32 = {}u;", 2 * engine::floods::VALLEYS)));
    // (what the cull lets them reach)
    assert!(include_str!("shader_cull.wgsl").contains(&format!("const CULL_SWELL: f32 = {:.1};", engine::swell::MOST + engine::floods::MOST)));
}

/// A wind sea's bands move at its own body's gravity (ADR 0255): the band loop's counter is not the body, so the
/// deep-water speed is read once before it (it was `g.waves[bi].x` inside, the band's number standing for the body:
/// Terra's bands 1-3 ran at other bodies' gravity, 0 for one without a sea).
#[test]
fn a_wind_seas_bands_move_at_its_own_bodys_gravity() {
    let w = include_str!("shader_water.wgsl");
    let f = &w[w.find("fn sea_wave(").unwrap()..];
    let f = &f[..f.find("\n}").unwrap()];
    let (grav, band) = (f.find("let grav = g.waves[bi].x;").expect("the body's gravity read once"), f.find("for (var band = 0u; band < WAVE_BANDS").expect("the band loop"));
    assert!(grav < band, "read before the band loop");
    assert!(!f.contains("for (var bi = 0u;") && !f.contains("g.waves[band]"), "no band counter standing for the body");
}

/// The GPU's slots (ADR 0356): a world of up to 256 bodies has each body in its own slot (every word as before);
/// past that the 256 nearest the camera have one, each keeping it while it stays among them, the one that comes
/// taking the slot the one that left freed, and the rest none (not drawn).
#[test]
fn the_nearest_256_bodies_hold_the_gpus_slots() {
    let none = vec![NO_SLOT; 0];
    let few = slots_for(&none, &[5.0, 1.0, 9.0, 2.0, 7.0]);
    assert_eq!(few, [0, 1, 2, 3, 4]);
    let all = slots_for(&none, &vec![1.0; MAX_BODIES]);
    assert!(all.iter().enumerate().all(|(b, &s)| s as usize == b), "256 bodies: the slot is the body");
    // 300 bodies, body b at distance b: the 256 nearest (0..256) hold slots, each once
    let n = 300;
    let mut dist: Vec<f64> = (0..n).map(|b| b as f64).collect();
    let a = slots_for(&none, &dist);
    assert!((0..256).all(|b| a[b] != NO_SLOT) && (256..n).all(|b| a[b] == NO_SLOT));
    let mut seen = a.iter().filter(|&&s| s != NO_SLOT).copied().collect::<Vec<_>>();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 256, "each slot once");
    // body 10 goes far, body 299 comes near: 299 takes 10's slot, every other body keeps its own
    dist[10] = 1e9;
    dist[299] = 0.5;
    let b = slots_for(&a, &dist);
    assert_eq!((b[10], b[299]), (NO_SLOT, a[10]));
    assert!((0..256).filter(|&k| k != 10).all(|k| b[k] == a[k]), "the slots that stay do not move");
    // a slot two bodies held before (a world loaded after another) is held by one of them only
    let mut twice = a.clone();
    twice[299] = twice[5];
    let c = slots_for(&twice, &dist);
    let mut held: Vec<u16> = c.iter().filter(|&&s| s != NO_SLOT).copied().collect();
    held.sort();
    held.dedup();
    assert_eq!(held.len(), 256, "each slot once");
}

/// ADR 0359: a particle, a pile, a debris cube, a contact shadow and a model piece carry their body's whole GPU slot
/// (`fx::slot_word`; the shaders read it as it is, `q.body`, `m.body`), so each of the 256 slotted bodies of a world
/// of 300 shows them, and a body without a slot packs `NO_BODY` (not drawn).
#[test]
fn every_slotted_body_packs_its_own_slot() {
    // a world of 300 (the process's table, not moved here: other tests read it): the first 256 hold slots 0..255,
    // each packed whole, the rest none
    assert!((0..300u16).all(|b| crate::fx::slot_word(b) == if b < 256 { b as u32 } else { crate::fx::NO_BODY }));
    assert!((0..300u16).all(|b| crate::fx::slot_word(b) == slot(b).map_or(crate::fx::NO_BODY, |s| s as u32)), "the slot as it is");
    // a wind sea's layers are its block's (`Globals::waves` z, ADR 0359), not the slot's
    assert!(include_str!("shader_water.wgsl").contains("u32(wv.z) + face"));
    // every packer of a particle's or a piece's body word packs `slot_word` (or, far out, `rigid::EYE_SLOT`)
    // (models.rs packs each model's once, for all its pieces)
    assert!(include_str!("models.rs").contains("(k, x, crate::fx::slot_word("));
    for (name, src) in [("fx.rs", include_str!("fx.rs")), ("piles.rs", include_str!("piles.rs")), ("rigid.rs", include_str!("rigid.rs")), ("models.rs", include_str!("models.rs"))] {
        let src = src.replace("\r\n", "\n");
        let lits: Vec<&str> = src.match_indices("FxGpu { p:").chain(src.match_indices("Piece { x:")).map(|(i, _)| &src[i..i + src[i..].find(" }").unwrap()]).collect();
        assert!(!lits.is_empty(), "{name}");
        for l in lits {
            assert!(l.contains("body: crate::fx::slot_word(") || l.contains("body: fx::slot_word(") || l.contains("body: slot_word(") || l.ends_with("body: eye_or_slot") || l.contains("body: own_slot,"), "{name}: {l}");
        }
    }
}

/// The bug hunt's R1 to R3 (ADR 0356): the camera's body and the moon in the globals, the outline's vertices and the
/// spray's quads go by slot, not by body index. The camera's body without a slot (the inertial frame) matches none.
#[test]
fn the_camera_moon_outline_and_spray_go_by_slot() {
    assert_eq!((body_word(3), body_word(engine::world::INERTIAL), body_word(300)), (3.0, MAX_BODIES as f32, MAX_BODIES as f32));
    let frame = include_str!("frame.rs");
    assert!(frame.contains("deep_light, crate::gpu::body_word(cf)]") && frame.contains("sun_light.z, crate::gpu::body_word(cf)]"), "the camera's body by slot");
    assert!(frame.contains("moon_col: [moon.x, moon.y, moon.z, crate::gpu::gpu_body(self.world.moon as u16) as f32]"), "the moon by slot");
    let hud = include_str!("hud.rs");
    let bodies: Vec<&str> = hud.match_indices("GhostVert { pos:").map(|(i, _)| &hud[i..i + hud[i..].find(" }").unwrap()]).collect();
    assert!(bodies.len() >= 4 && bodies.iter().all(|l| l.contains("body: crate::gpu::gpu_body(")), "{bodies:?}");
    assert!(include_str!("play.rs").contains("slots != self.ghost_slots"), "the outline packed again when the slots move");
    assert!(include_str!("water.rs").contains("let bi = of_slot[slot] as usize;"), "the spray's body from its quad's slot");
}

/// 256 bodies (step 6b): a body's number up to 255 survives every packer that carries one and is what each shader
/// unpacks (WGSL lines held letter for letter, mirrored here): chunk info (8 bits), particle and model body words
/// (slot, ADR 0359), a water quad's (`water::info`, `water::col_j`), the G-buffer's albedo alpha (`gb_alpha`), eclipse
/// masks (a bit a slot), and the shaders' body arrays and loops. Bodies under 16 keep their bytes.
#[test]
fn a_body_past_fifteen_survives_every_packer_and_shader() {
    let vertex = include_str!("shader_vertex.wgsl");
    assert!(vertex.contains(&format!("const MAX_BODIES: u32 = {MAX_BODIES}u;")) && MAX_BODIES == 256, "shader_vertex.wgsl MAX_BODIES");
    assert!(vertex.contains("bodies: array<Body, MAX_BODIES>,") && vertex.contains("far: array<vec4f, MAX_BODIES>,") && vertex.contains("eclipse: array<vec4u, 4>,"));
    assert!(include_str!("overlay.wgsl").contains(&format!("bodies: array<Body, {MAX_BODIES}>,")), "overlay.wgsl's copy of the globals");
    let (bands, rings) = (engine::bodies::BANDS, engine::bodies::RINGS);
    assert!(vertex.contains(&format!("giants: array<Giant, {MAX_GIANTS}>,")) && vertex.contains(&format!("bands: array<vec4f, {bands}>, rings: array<vec4f, {rings}>, ring_col: array<vec4f, {rings}>, ring_more: array<vec4f, {rings}>,")), "a giant's arrays");
    // (wgpu's default uniform binding, which the device asks for)
    assert!(std::mem::size_of::<Globals>().is_multiple_of(16) && std::mem::size_of::<Globals>() <= 65536, "{}", std::mem::size_of::<Globals>());
    let all = [vertex, include_str!("shader_light.wgsl"), include_str!("shader.wgsl"), include_str!("shader_water.wgsl"), include_str!("shader_sky_fx.wgsl"), include_str!("shader_models.wgsl"), include_str!("post.wgsl")];
    for (k, s) in all.iter().enumerate() {
        // no body read through two or four bits, no body loop of four, no G-buffer body in thirds or fifteenths,
        // no mask bit shifted by a body unguarded
        for old in ["info >> 8u) & 3u", "info >> 3u) & 3u", "i < 4u; i++) {\n        if (i != body", "i < 4u; i++) {\n                if (i != mi", "i < 4u; i++) {\n        let f = g.far", "i = 1u; i < 4u;", "f32(body) / 3.0)", ".a * 3.0)", "f32(body) / 15.0", ".a * 15.0)", "~(1u << body)", "~(1u << mi)", "f32(q.j)"] {
            assert!(!s.replace("\r\n", "\n").contains(old), "shader part {k} still has `{old}`");
        }
    }
    // the eclipse masks (ADR 0359): eight words a light, the receiving body's own row (`eclipse_masks_by_receiver`,
    // which never holds the body itself)
    let light = include_str!("shader_light.wgsl");
    assert!(light.contains("var em = select(ecl_rx[body][w / 4u][w % 4u],") && light.contains("var mm = select(ecl_rx[body][2u + w / 4u][w % 4u],"));
    assert!(include_str!("shader_sky_fx.wgsl").contains("var em = g.eclipse[w / 4u][w % 4u];"));
    // a particle's (and a model's, a contact shadow's) body: its whole slot in a word of its own (ADR 0359), its
    // look in its info
    let fx = include_str!("shader_sky_fx.wgsl");
    let models = include_str!("shader_models.wgsl");
    assert!(fx.contains("struct FxP { p: array<f32, 3>, size: f32, info: u32, angle: f32, a: u32, b: u32, body: u32 };") && fx.contains("fn fx_look(info: u32) -> u32 { return (info >> 12u) & 3u; }"));
    assert_eq!(std::mem::size_of::<crate::fx::FxGpu>(), 36, "FxP's stride: nine words, aligned to 4");
    assert!(fx.contains("let bi = q.body;") && models.contains("let bi = q.body;") && models.contains("o.body = m.body;"));
    for s in [fx, models] {
        assert!(!s.contains("fx_body(") && !s.contains("g.lanes"), "no lane left");
    }
    let wgsl_fx_look = |i: u32| (i >> 12) & 3;
    // a water quad's (shader_water.wgsl): the low 4 bits in info, the high 4 in j's top byte
    let water = include_str!("shader_water.wgsl");
    assert!(water.contains("let bi = ((q.info >> 3u) & 15u) | ((u32(q.j) >> 24u) << 4u);") && water.contains("let qj = f32(u32(q.j) & 0xffffffu);") && water.contains("let kind = (q.info >> 7u) & 7u;"));
    let (wgsl_w_body, wgsl_w_kind) = (|i: u32, j: i32| ((i >> 3) & 15) | ((j as u32 >> 24) << 4), |i: u32| (i >> 7) & 7);
    // the G-buffer's (an 8-bit unorm alpha: k / 255 exactly)
    assert!(vertex.contains("fn gb_alpha(body: u32) -> f32 { return f32(body) / 255.0; }") && vertex.contains("fn gb_body(a: f32) -> u32 { return u32(round(a * 255.0)); }"));
    assert!(include_str!("post.wgsl").contains("round(textureLoad(albedo_t, px, 0).a * 255.0) == u.amb.w"));
    // a chunk's info: body << 8, read with `& 255u`
    assert!(vertex.contains("g.bodies[(c.info >> 8u) & 255u]"));
    // every info bit but the body's is where it was: block, look, face, texture, offset, glow
    let info = crate::fx::block_bits(4095) | crate::fx::look_bits(3) | 3 << 16 | 1 << 18 | 1 << 19 | 255 << 24;
    assert_eq!((wgsl_fx_look(info), info & crate::fx::BLOCK_BITS, info >> 8 & 15), (3, crate::fx::block_bits(4095), 0));
    for b in 0..=255u16 {
        for kind in 0..8 {
            let (i, j) = (crate::water::info(5, b, kind), crate::water::col_j(12_345, b));
            assert_eq!((i & 7, wgsl_w_body(i, j), wgsl_w_kind(i), j & 0xff_ffff), (5, b as u32, kind, 12_345), "water body {b} kind {kind}");
            if b < 16 {
                assert_eq!((i, j), (5 | (b as u32) << 3 | kind << 7, 12_345), "water body {b}'s bytes as before");
            }
        }
        let unorm = (gb_alpha(b) * 255.0).round() / 255.0;
        assert_eq!((unorm * 255.0).round() as u16, b, "the G-buffer's body {b}");
    }
    // the eclipse masks hold every slot (ADR 0359), built without overflow
    let mut g: Globals = bytemuck::Zeroable::zeroed();
    g.moon_col[3] = 1.0;
    g.sun_pos = [-1.0e8, 0.0, 0.0, 7.0e5];
    for (i, b) in g.bodies.iter_mut().enumerate() {
        b.ctr = [i as f32 * 3000.0, 0.0, 0.0, 1000.0];
    }
    let m = eclipse_masks(&g);
    assert!(m[0][0] & 2 != 0 && m[0][7] >> 30 & 1 != 0, "body 1 shades body 2, 254 shades 255: {:b} {:b}", m[0][0], m[0][7]);
}

/// ADR 0359: any slot casts an eclipse. A body in slot 200 between the planet's day side and the sun sets bit 200 of
/// the sun's mask (word 6, bit 8), and the words reach the shader as `Globals::eclipse` packs them: the sun's
/// eight in rows 0-1, the moon's in rows 2-3 (shader_light.wgsl reads `g.eclipse[w / 4u][w % 4u]` and `[2u + w / 4u]`).
#[test]
fn a_body_in_slot_200_eclipses_the_sun() {
    let mut g: Globals = bytemuck::Zeroable::zeroed();
    g.moon_col[3] = 1.0;
    g.sun_pos = [1.0e8, 0.0, 0.0, 7.0e5];
    g.bodies[0].ctr = [0.0, -4000.0, 0.0, 3900.0];
    // the moon far off to the side, behind the planet from the sun
    g.bodies[1].ctr = [-1.0e9, 0.0, 0.0, 1000.0];
    g.bodies[200].ctr = [50_000.0, -4000.0, 0.0, 1000.0];
    let m = eclipse_masks(&g);
    assert_eq!(m[0][6] >> 8 & 1, 1, "slot 200 covers the sun: {:?}", m[0]);
    assert_eq!(m[0][0] >> 1 & 1, 0, "the moon behind the planet does not: {:?}", m[0]);
    let e: [[u32; 4]; 4] = eclipse_words(m);
    for w in 0..8 {
        assert_eq!((e[w / 4][w % 4], e[2 + w / 4][w % 4]), (m[0][w], m[1][w]), "word {w}");
    }
}

#[cfg(test)]
mod texture_layer_tests {
    use super::*;
    use engine::textures::{Face, Painted};
    fn face(c: u8, variants: usize) -> Face {
        Face { variants: (0..variants).map(|v| [[c, v as u8, 0, 255]; 256]).collect(), fine: false, mean: [0.0; 3] }
    }
    // a face that falls back to the block's every-face file shares that file's layers
    #[test]
    fn faces_of_one_file_share_their_layers() {
        let all = face(1, 4);
        let blocks: Vec<((u16, usize), Painted)> = (1..=200u16).map(|id| ((id, 0), Painted { faces: [Some(face(id as u8, 4)), Some(face(id as u8, 4)), Some(face(id as u8, 4))] })).collect();
        let (placed, layers, refused) = place(blocks, TEX_LAYERS);
        assert_eq!((placed.len(), layers.len(), refused.len()), (200, 800, 0), "4 layers a block, not 12");
        assert!(placed.iter().all(|(_, _, at)| at[0] == at[1] && at[1] == at[2]));
        // a top of its own takes its own layers; side and bottom still share
        let (placed, layers, _) = place(vec![((1, 0), Painted { faces: [Some(face(2, 1)), Some(all.clone()), Some(all.clone())] })], TEX_LAYERS);
        assert_eq!((placed[0].2, layers.len()), ([0, 1, 1], 5));
        assert_eq!((layers[0][0], layers[1][0], layers[4][0]), ([2, 0, 0, 255], [1, 0, 0, 255], [1, 3, 0, 255]));
        // the cap counts the layers taken, and a block past it is refused whole
        let (placed, layers, refused) = place(vec![((1, 0), Painted { faces: [Some(all.clone()), Some(all.clone()), None] }), ((2, 0), Painted { faces: [Some(face(3, 2)), None, None] })], 5);
        assert_eq!((placed.len(), layers.len(), refused), (1, 4, vec![(2, 0)]));
    }

    // a season's face that is its base's (the file it falls back to) takes the base's layers; its own its own
    #[test]
    fn a_season_shares_its_bases_layers() {
        let all = face(1, 4);
        let base = ((1, 0), Painted { faces: [Some(all.clone()), Some(all.clone()), Some(all.clone())] });
        let autumn = ((1, 2), Painted { faces: [Some(face(2, 1)), Some(all.clone()), Some(all.clone())] });
        let other = ((2, 2), Painted { faces: [Some(all.clone()), None, None] });
        let (placed, layers, _) = place(vec![base, autumn, other], TEX_LAYERS);
        assert_eq!(layers.len(), 4 + 1, "another block's same paint takes no more");
        assert_eq!(placed.iter().map(|p| p.2).collect::<Vec<_>>(), vec![[0, 0, 0], [4, 0, 0], [0, 0, 0]]);
        // the look rows: a season its own paint, a season without its base's
        let t = looks_of(&placed);
        let top = |row: usize| t[row][13] & 0xffff;
        assert_eq!([top(1), top(IDS + 1), top(2 * IDS + 1), top(3 * IDS + 1)].map(|w| w & 4095), [0, 0, 4, 0]);
        assert!(top(1) != 0 && top(IDS + 1) != 0 && top(3 * IDS + 1) != 0, "summer, spring and winter take the base's paint");
        assert!(top(2 * IDS + 2) != 0, "and another block's season its own");
        assert_eq!(top(2), 0, "with no base paint of its own");
        // a layer past 4095 keeps its low bits in the face's 16 and the rest after the three faces'
        let far = [((3, 0), Painted { faces: [Some(all.clone()), Some(all.clone()), Some(all.clone())] }, [4095, 4096, 0x3ffc])];
        let row = looks_of(&far)[3];
        let of = |k: usize| [row[13] & 0xffff, row[13] >> 16, row[15] & 0xffff][k] & 4095 | (row[15] >> (16 + 4 * k) & 15) << 12;
        assert_eq!([of(0), of(1), of(2)], [4095, 4096, 0x3ffc]);
        assert!(include_str!("shader.wgsl").contains("(looks[r].tex2 >> (16u + 4u * k)) & 15u) << 16u"), "read back the same way");
        // bit 8 of size: seasons (a season's paint alone gives a block them); bit 9: a season paints its own
        let size = |row: usize| t[row][7];
        assert_eq!([size(1) >> 8 & 3, size(2) >> 8 & 3, size(3) >> 8 & 3], [3, 3, 0], "{:?}", [size(1), size(2), size(3)]);
    }
}

#[cfg(test)]
mod shown_tests {
    // the hotbar's cube of a block with seasons shows the season where the player stands, as shader.wgsl mixes it
    #[test]
    fn the_hotbar_shows_the_season_where_the_player_stands() {
        let d = engine::blocks::BLOCKS.placeable().find(|d| d.seasons.is_some() && d.tone(2).colour != d.colour).expect("a block with an autumn");
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        assert!(close(super::shown(d, (1.0, 1.0)).0, d.colour), "summer is its own colour");
        assert!(close(super::shown(d, (2.0, 1.0)).0, d.tone(2).colour), "autumn");
        assert!(close(super::shown(d, (2.0, 0.0)).0, d.colour), "no season near the equator");
        let half = std::array::from_fn(|c| d.colour[c] + ((d.tone(2).colour[c] + d.tone(3).colour[c]) / 2.0 - d.colour[c]) * 0.5);
        assert!(close(super::shown(d, (2.5, 0.5)).0, half), "between autumn and winter, half a season");
    }
}

#[cfg(test)]
mod lamp_grid_tests {
    use super::*;
    // every lamp is listed in exactly the cells within its reach, checked against the cells' corners directly
    #[test]
    fn a_cell_lists_the_lamps_that_reach_it() {
        let lamps: Vec<LampGpu> = [[0.3f32, -2.0, 5.0], [-63.0, 40.0, 7.9], [8.0, 8.0, 8.0], [200.0, 0.0, 0.0]]
            .iter()
            .map(|p| LampGpu { pos: [p[0], p[1], p[2], 0.0], col: [1.0; 4] })
            .collect();
        let grid = lamp_grid(&lamps);
        let g = LAMP_G;
        let o = -(g as f32) * LAMP_CELL * 0.5;
        for c in 0..g * g * g {
            let (i, j, k) = (c % g, c / g % g, c / (g * g));
            let lo = [o + i as f32 * LAMP_CELL, o + j as f32 * LAMP_CELL, o + k as f32 * LAMP_CELL];
            let listed = &grid[grid[c] as usize..grid[c + 1] as usize];
            for (li, l) in lamps.iter().enumerate() {
                let d2: f32 = (0..3).map(|a| (lo[a] - l.pos[a]).max(l.pos[a] - lo[a] - LAMP_CELL).max(0.0).powi(2)).sum();
                assert_eq!(listed.contains(&(li as u32)), d2 < LAMP_R * LAMP_R, "cell {c} lamp {li}");
            }
        }
        assert!(grid.len() <= LAMP_GRID_LEN);
    }
}

/// Which bodies can cover the sun's disc (bit i of the first) and the moon's (of the second) from some point of
/// another body's surface this frame (ADR 0025, J): `light()` runs `left_by` only for those, and where none can,
/// `left_by` would return exactly 1. Conservative: from anywhere within `AMP` and a margin of a body's radius,
/// the two directions are at least their angle from its centre less how far that ball turns each.
/// A mask has a bit a slot, eight words (ADR 0359). The frame sends the rows and their union (`eclipse_union`).
#[cfg(test)]
pub(crate) fn eclipse_masks(g: &Globals) -> [[u32; 8]; 2] {
    eclipse_union(&eclipse_masks_by_receiver(g))
}
/// The receivers' rows (`eclipse_masks_by_receiver`) joined: every body that can cover a light from any body.
pub(crate) fn eclipse_union(rows: &[[[u32; 8]; 2]]) -> [[u32; 8]; 2] {
    let mut out = [[0u32; 8]; 2];
    for row in rows {
        for (o, r) in out.iter_mut().flatten().zip(row.iter().flatten()) {
            *o |= r;
        }
    }
    out
}
/// `eclipse_masks` per receiving slot (`ecl_buf`, shader_light.wgsl `light()`): row j holds the bodies that can cover a
/// light from some point of body j's surface, so a pixel loops only those between its body and the light (the union,
/// `eclipse_masks`, loops every body that shades any). How far over a body's radius its row holds: the terrain's reach
/// `AMP` plus a margin (`ECL_REACH`, which tests every body for points farther out).
pub(crate) const ECL_REACH: f64 = engine::world::AMP + 100.0;
pub(crate) fn eclipse_masks_by_receiver(g: &Globals) -> Vec<[[u32; 8]; 2]> {
    let v = |a: [f32; 4]| (DVec3::new(a[0] as f64, a[1] as f64, a[2] as f64), a[3] as f64);
    let bodies: Vec<(DVec3, f64)> = g.bodies.iter().map(|b| v(b.ctr)).collect();
    let mi = g.moon_col[3] as usize;
    let lights = [v(g.sun_pos), bodies[mi]];
    let mut out = vec![[[0u32; 8]; 2]; MAX_BODIES];
    // (to the last slot in use; the bodies' coordinates apart, so the bound's loop vectorises)
    let n = bodies.iter().rposition(|b| b.1 > 0.0).map_or(0, |k| k + 1);
    let (xs, ys, zs, rs): (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) = (bodies[..n].iter().map(|b| b.0.x).collect(), bodies[..n].iter().map(|b| b.0.y).collect(), bodies[..n].iter().map(|b| b.0.z).collect(), bodies[..n].iter().map(|b| b.1).collect());
    let mut maybe = vec![false; n];
    for (li, &(l, lr)) in lights.iter().enumerate() {
        for (j, &(cj, rj)) in bodies[..n].iter().enumerate() {
            if rj <= 0.0 {
                continue;
            }
            let rho = rj + ECL_REACH;
            let dl = l - cj;
            let nl = dl.length();
            let near = nl <= rho + lr;
            let (u, a) = (dl / nl, if near { 0.0 } else { (rho / nl).asin() + (lr / (nl - rho)).min(1.0).asin() });
            // every body against a bound first, without branches: the angle is under the sum below only if its cosine
            // is over 1 - b^2 / 2 (cos x >= 1 - x^2 / 2, and asin x <= x pi / 2); most pairs end here, before the asins
            for i in 0..n {
                let (dx, dy, dz) = (xs[i] - cj.x, ys[i] - cj.y, zs[i] - cj.z);
                let nc = (dx * dx + dy * dy + dz * dz).sqrt();
                let b = a + std::f64::consts::FRAC_PI_2 * (rho / nc + (rs[i] / (nc - rho)).min(1.0));
                maybe[i] = near | (nc <= rho + rs[i]) | (u.x * dx + u.y * dy + u.z * dz > nc * (1.0 - b * b * 0.5));
            }
            for i in (0..n).filter(|&i| maybe[i]) {
                let (c, r) = bodies[i];
                if i == j || r <= 0.0 || (li == 1 && i == mi) {
                    continue;
                }
                let dc = c - cj;
                let nc = dc.length();
                let can = near || nc <= rho + r || dl.angle_between(dc) - (rho / nc).asin() < a + (r / (nc - rho)).min(1.0).asin();
                out[j][li][i / 32] |= (can as u32) << (i % 32);
            }
        }
    }
    out
}
/// `eclipse_masks` as `Globals::eclipse` holds them: the sun's eight words in rows 0-1, the moon's in rows 2-3.
pub(crate) fn eclipse_words(m: [[u32; 8]; 2]) -> [[u32; 4]; 4] {
    bytemuck::cast(m)
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct BodyGpu {
    pub(crate) cam_hi: [f32; 3],
    pub(crate) r0: f32,
    pub(crate) cam_lo: [f32; 3],
    pub(crate) lnq: f32,
    pub(crate) theta: f32,
    pub(crate) half_n: f32,
    /// Its sea level as a layer (negative: none), and its looks' season: the year's phase in quarter turns for
    /// its northern half (`sky::season_at`), negative for a body without seasons (-2: `rigid::EYE_SLOT`'s).
    pub(crate) _p: [f32; 2],
    /// The body's frame turned into the camera's (ADR 0022): columns.
    pub(crate) rot: [[f32; 4]; 3],
    /// Its centre from the camera in the camera's frame, and its radius (0: no body).
    pub(crate) ctr: [f32; 4],
    /// The colour its caves' glowing things take (`bodies::Row::glow`; 0: as painted), and how much starlight its open
    /// ground has round the camera (`frame::airs::eye_opens`).
    pub(crate) glow: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Globals {
    pub(crate) view_proj: [[f32; 4]; 4],
    pub(crate) sun: [f32; 4],
    pub(crate) bodies: [BodyGpu; MAX_BODIES],
    pub(crate) inv_vp: [[f32; 4]; 4],
    pub(crate) sun_pos: [f32; 4],
    pub(crate) sun_col: [f32; 4],
    pub(crate) moon_col: [f32; 4],
    pub(crate) sky: [f32; 4],
    pub(crate) n_lamps: [u32; 4],
    /// The camera's frame in the inertial one (the stars'), as columns; [0][3] the air here, [1][3] the sun's
    /// height over the horizon (sine).
    pub(crate) stars: [[f32; 4]; 3],
    /// x: the settings' graphics rows, a bit each (`App::gfx_bits`).
    pub(crate) opt: [u32; 4],
    /// How far the view is moved this frame while the picture is rebuilt over frames (`upscale::jitter`), in clip space (xy);
    /// z the scene's size to the window's then, else 1.
    pub(crate) jit: [f32; 4],
    /// The water (ADR 0071): x its ripples' clock in s (the sky's, so a view is the same every time), y the
    /// fog per metre with the camera under water (0 above), z the light down there (0 night .. 1 noon).
    pub(crate) water: [f32; 4],
    /// The clouds (ADR 0076, clouds.wgsl): x the clouds' lives so far (0 to 64), y a life's seconds (0: clouds off), z the planet's sea
    /// radius (0: none), w the map's air columns a face edge (0: no map yet).
    pub(crate) cloud: [f32; 4],
    /// The plants (ADR 0091): xyz the wind at the camera in body 0's frame, m/s (0 in a shot: a still picture
    /// shows them at rest), w how far away they shrink into the ground, m (the Vegetation setting).
    pub(crate) plants: [f32; 4],
    /// The plants' wind map (ADR 0157): x tiles a column (1 / `[sway] tile`), y its loops an hour of
    /// the sky's clock (whole, so the hour's wrap has no jump), z 1 with a map (0: the sines).
    pub(crate) sway: [f32; 4],
    /// The far bodies' points of light (step 6a, frame.rs `far_lights`): per body slot its row's colour times its
    /// brightness here (engine `sky::point_light`; 0 for none), w 0.
    pub(crate) far: [[f32; 4]; MAX_BODIES],
    /// x how many of `giants` are drawn this frame; `gas2` y the world's bodies (the sky's loops), z and w the air's (frame.rs).
    pub(crate) gas: [f32; 4],
    pub(crate) gas2: [f32; 4],
    /// The gas giants drawn this frame, the farthest first (step 6a, shader_sky_fx.wgsl `giant`).
    pub(crate) giants: [GiantGpu; MAX_GIANTS],
    /// The haze and closed deck of the nearest world that has them (frame.rs `murk_gpu`): the water is drawn over the composite, which lays
    /// them on the ground.
    pub(crate) murk: [[f32; 4]; 6],
    /// The wind seas (ADR 0255, water.rs `Sea`), by slot: x its surface gravity, m/s^2, y its cells a face edge, z its
    /// first layer in `waves_tex` (ADR 0359: `Sea::place`'s block), w 1 once a cell came and it holds a block (0: a flat sea).
    pub(crate) waves: [[f32; 4]; MAX_BODIES],
    /// The slow waves of the nearest world of lakes (engine `swell`): x the height they run to now, m, y its radius, m, z its slot (-1:
    /// none), w the world's clock of the hour, s (a shot's too, so that what floats lies on them); and what stands in its valleys (engine
    /// `floods`), two rows each: xyz its mouths in the body's frame, w how far it has risen and how far from a mouth it stays level, m.
    pub(crate) swell: [f32; 4],
    pub(crate) floods: [[f32; 4]; 2 * engine::floods::VALLEYS],
    /// The comet (ADR 0633, engine `comets`), directions in the camera's frame: xyz its head, w its brightness (0: none); the
    /// ends of its thin and its broad tail; a shooting star's head, w its brightness, and its trail's end.
    pub(crate) comet: [[f32; 4]; 5],
    /// The eclipse masks (`eclipse_masks`, `eclipse_words`; ADR 0359): a bit a slot, the sun's eight words in rows
    /// 0-1, the moon's in rows 2-3.
    pub(crate) eclipse: [[u32; 4]; 4],
    /// The kept sun shadows (shader_light.wgsl `sk_find`; sunkeep.rs, written after the traced scene's builds).
    pub(crate) kept: crate::sunkeep::Kept,
}
/// The most gas giants a frame draws: the nearest.
pub(crate) const MAX_GIANTS: usize = 4;
/// A gas giant as the sky's shader draws it (`giant`; shader_vertex.wgsl `Giant`): its row's clouds and rings
/// (engine `bodies::Clouds`, `Ring`) and where it is this frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GiantGpu {
    /// Its body slot, its bands' turn about its pole (radians, from the clock), its disc's share (engine
    /// `sky::disc_share`) and its aurora oval's colatitude (0164's rule from its field).
    pub(crate) at: [f32; 4],
    /// Its aurora's brightness, how many bands and how many rings it has, and its ovals' latitude (radians; 9: none).
    pub(crate) look: [f32; 4],
    /// How torn its bands are, how strong its eddies, the sides of its north pole's jet, how far its ovals have drifted (radians).
    pub(crate) wind: [f32; 4],
    /// Its great storm: longitude, latitude, half its length and height, radians (0: none), and its colours. In their
    /// w: the clouds' clock (fresh eddies a whole number), how far the arms have turned (radians), its wind in m/s.
    pub(crate) storm: [f32; 4],
    pub(crate) eye: [f32; 4],
    pub(crate) arms: [f32; 4],
    pub(crate) collar: [f32; 4],
    /// Its bands' colours, w the wind to the east in their middles, m/s.
    pub(crate) bands: [[f32; 4]; engine::bodies::BANDS],
    /// Its rings: inner and outer radius over its own, optical depth, grain; their colours, w the share of fine dust; and half their
    /// thickness in radii, how clumped, how strong their spokes, how far the clumps have gone round (turns).
    pub(crate) rings: [[f32; 4]; engine::bodies::RINGS],
    pub(crate) ring_col: [[f32; 4]; engine::bodies::RINGS],
    pub(crate) ring_more: [[f32; 4]; engine::bodies::RINGS],
    /// Its northern magnetic pole in its axes, which its aurora lies round, w how many of its rings are thick (they stand first), and that light's colour.
    pub(crate) pole: [f32; 4],
    pub(crate) glow: [f32; 4],
    /// How its rings go round: turns a second at its own radius, the clock (s, to `RING_CLOCK`), how strongly they light its night, and
    /// the outer edge of the flat ones in its radii.
    pub(crate) ring_go: [f32; 4],
}
/// The balls whose shade is traced anew each frame (`Globals::sk_balls`).
pub(crate) const SK_BALLS: usize = 8;
/// A body past the GPU's slots as a point of light (frame.rs `far_lights`, shader_sky_fx.wgsl `FarP`; ADR 0359): its
/// centre from the camera in the camera's frame, w its radius; its row's colour times its brightness here, w 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FarGpu {
    pub(crate) pos: [f32; 4],
    pub(crate) col: [f32; 4],
}
/// The far points the GPU holds: every body a world can have (the slotted ones' points are in the list too).
pub(crate) const MAX_FAR: usize = engine::bodies::MAX;
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ChunkGpu {
    pub(crate) base: [i32; 3],
    pub(crate) info: u32,
    pub(crate) off: u32,
    /// Its opaque land quads: a ray's hit in the second geometry (the cutout quads) is that many on (ADR 0069).
    pub(crate) opq: u32,
    /// The climate at its footprint's corners (engine `clutter::chunk_climate`, ADR 0091).
    pub(crate) clim: u32,
    /// Its first still quad (the stills' own BLAS, rt.rs): a ray's hit there is that many on.
    pub(crate) sto: u32,
}

/// The chunk table's entries by mesh offset, kept between frames so a traced instance's index stays valid and
/// the TLAS is rebuilt only when its instances change (ADR 0025, B): the index and the frame last drawn.
#[derive(Default)]
pub(crate) struct ChunkSlots {
    pub(crate) at: std::collections::HashMap<u32, (u32, u64)>,
    pub(crate) free: Vec<u32>,
    pub(crate) next: u32,
    /// By entry: which ways the chunk's faces look, made when its entry is.
    pub(crate) facing: Vec<engine::world::Facing>,
}

impl ChunkSlots {
    /// The entry for the mesh at `off`, and whether it is new (its table entry must be written).
    pub(crate) fn get(&mut self, off: u32, frame: u64) -> (u32, bool) {
        if let Some(e) = self.at.get_mut(&off) {
            e.1 = frame;
            return (e.0, false);
        }
        let i = self.free.pop().unwrap_or_else(|| {
            self.next += 1;
            self.next - 1
        });
        self.at.insert(off, (i, frame));
        (i, true)
    }

    /// Entries not drawn this frame go back to the free list.
    pub(crate) fn sweep(&mut self, frame: u64) {
        let free = &mut self.free;
        self.at.retain(|_, e| {
            let keep = e.1 == frame;
            if !keep {
                free.push(e.0);
            }
            keep
        });
    }
}
/// The way a lamp shines that has a ship's hull behind it, as `LampGpu::col`'s last number (over 0 there: who holds it): under 0, the unit `d` folded
/// onto an octahedron, 9 bits an axis, and 6 bits for how far the hull reaches from the line through the lamp, m: a float holds them whole. The shader's `lamp_side` reads it.
pub(crate) fn lamp_way(d: Vec3, wide: f32) -> f32 {
    let d = d / (d.x.abs() + d.y.abs() + d.z.abs());
    let sign = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
    let (x, y) = if d.z < 0.0 { ((1.0 - d.y.abs()) * sign(d.x), (1.0 - d.x.abs()) * sign(d.y)) } else { (d.x, d.y) };
    let q = |v: f32| ((v * 0.5 + 0.5) * 511.0).round() as u32;
    -((q(x) | q(y) << 9 | (wide.ceil().clamp(0.0, 63.0) as u32) << 18) as f32) - 1.0
}

#[cfg(test)]
#[test]
fn a_lamps_way_is_read_as_it_was_written() {
    // (as `lamp_side` unfolds it)
    let read = |w: f32| {
        let q = (-w) as u32 - 1;
        let f = |v: u32| (v & 511) as f32 / 511.0 * 2.0 - 1.0;
        let (x, y) = (f(q), f(q >> 9));
        let z = 1.0 - x.abs() - y.abs();
        let t = (-z).max(0.0);
        (Vec3::new(x + if x >= 0.0 { -t } else { t }, y + if y >= 0.0 { -t } else { t }, z).normalize(), (q >> 18) as f32)
    };
    for k in 0..500 {
        let (a, z) = (k as f32 * 2.399_963, 1.0 - (k as f32 + 0.5) / 250.0);
        let r = (1.0 - z * z).sqrt();
        let d = Vec3::new(a.cos() * r, a.sin() * r, z);
        let wide = (k % 64) as f32;
        let w = lamp_way(d, wide - 0.3);
        assert!(w <= -1.0 && read(w).0.dot(d) > 0.9999 && read(w).1 == wide, "{d} came back as {:?}", read(w));
    }
    for d in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z] {
        assert!(read(lamp_way(d, 200.0)).0.dot(d) > 0.9999);
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LampGpu {
    pub(crate) pos: [f32; 4],
    pub(crate) col: [f32; 4],
}
/// An indexed draw's arguments (`multi_draw_indexed_indirect`): the terrain's quads over `quad_index` (ADR 0103).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct DrawIndexed {
    pub(crate) index_count: u32,
    pub(crate) instance_count: u32,
    pub(crate) first_index: u32,
    pub(crate) base_vertex: i32,
    pub(crate) first_instance: u32,
}
/// Quads one indexed draw holds at most: `quad_index`'s length in quads (ADR 0103).
pub(crate) const QUAD_INDEX: u32 = 1 << 16;
/// A quad's two triangles over its four corners (`quad_index`); each triangle's first corner is its provoking
/// vertex, which carries a slope's flat normal (ADR 0101, 0103).
pub(crate) const QUAD_TRIS: [u32; 6] = [0, 1, 2, 3, 0, 2];
/// Mirror of shader.wgsl's `corner_k`: the four corners as `quad_corner`'s k, plain and a slope split along the
/// other diagonal.
#[cfg(test)]
pub(crate) const CORNER_K: [[u32; 4]; 2] = [[0, 1, 2, 5], [3, 4, 5, 0]];
/// The regions of `indirect`, bytes: MAX_CHUNKS indexed draws each for the sea (ADR 0071), the terrain, the cutout blocks (ADR 0069), glass (ADR 0081), the still models (ADR 0082) and the fluff (ADR 0103).
pub(crate) const IND_SEA: u64 = 0;
pub(crate) const IND_LAND: u64 = IND_SEA + MAX_CHUNKS as u64 * 20;
pub(crate) const IND_CUT: u64 = IND_LAND + MAX_CHUNKS as u64 * 20;
pub(crate) const IND_GLASS: u64 = IND_CUT + MAX_CHUNKS as u64 * 20;
pub(crate) const IND_STILL: u64 = IND_GLASS + MAX_CHUNKS as u64 * 20;
pub(crate) const IND_FLUFF: u64 = IND_STILL + MAX_CHUNKS as u64 * 20;

/// Set when wgpu reports the device lost: every buffer, texture and bind group behind it is gone, so no frame can go on
/// (the swapchain then fails with `Validation` each attempt; a views batch spun on it to its 240 s cap, 2026-12-04).
pub(crate) static DEVICE_LOST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) struct Gpu {
    /// The clouds' map (ADR 0076), filled by `sky::Sky::upload`.
    pub(crate) sky_tex: wgpu::Texture,
    pub(crate) sky_view: wgpu::TextureView,
    pub(crate) sky_samp: wgpu::Sampler,
    /// The clouds' noise (`weather::cloud_noise`), made once.
    pub(crate) cloud_noise: wgpu::TextureView,
    /// The air's table (`AirTable`), marched before the G-buffer.
    pub(crate) air: AirTable,
    /// The pipelines' cache (`PipeCache`), for those made after the start.
    pub(crate) pipes: Option<wgpu::PipelineCache>,
    /// FSR 3's pipelines, made when it is first chosen and kept over a change of size.
    pub(crate) fsr: crate::fsr::Kept,
    pub(crate) dlss: crate::dlss::Kept,
    /// The device for what a change of the render size makes again.
    pub(crate) maker: crate::maker::Maker,
    /// The wind sea (ADR 0255): a texel a cell, a layer a face (`WAVES_TEX` a side), filled by frame.rs `Sea`.
    pub(crate) waves_tex: wgpu::Texture,
    pub(crate) waves_view: wgpu::TextureView,
    /// The warp's table (`warp_view`).
    pub(crate) warp_view: wgpu::TextureView,
    /// The plants' wind map (`sway_view`), its sampler, the field it holds and the watcher's newest; `sway` is
    /// `Globals::sway`.
    pub(crate) sway_view: wgpu::TextureView,
    pub(crate) sway_samp: wgpu::Sampler,
    pub(crate) sway_field: Option<Arc<engine::map::Field>>,
    pub(crate) sway_rx: std::sync::mpsc::Receiver<Option<crate::fx::Wind>>,
    pub(crate) sway: [f32; 4],
    pub(crate) window: Arc<Window>,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) surface: wgpu::Surface<'static>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    /// The surface can show the newest frame without tearing (`present_mode`'s fast).
    pub(crate) mailbox: bool,
    pub(crate) pipeline: wgpu::RenderPipeline,
    /// The opaque land's depth, then its light where that depth is (`Equal`): each pixel lit once.
    pub(crate) land_depth_pipeline: wgpu::RenderPipeline,
    pub(crate) land_lit_pipeline: wgpu::RenderPipeline,
    /// Cutout blocks' quads (ADR 0069): the terrain's, through `fs_cut`, which discards an empty texel, so opaque
    /// terrain keeps early depth. Cutout blocks run in two passes around the opaque terrain (ADR 0090): depth alone
    /// first (`fs_cut_depth` discards empty texels, writes nothing else), so terrain behind a crown is never shaded;
    /// then G-buffer where the depth is theirs (`Equal`), no discard, so each pixel is shaded once.
    pub(crate) cut_depth_pipeline: wgpu::RenderPipeline,
    pub(crate) cut_lit_pipeline: wgpu::RenderPipeline,
    /// The crowns' fluff (ADR 0090, `vs_fluff`): the cutout quads again as larger planes stood out of the crown,
    /// in the same two passes.
    pub(crate) fluff_depth_pipeline: wgpu::RenderPipeline,
    pub(crate) fluff_lit_pipeline: wgpu::RenderPipeline,
    pub(crate) sky_pipeline: wgpu::RenderPipeline,
    /// The overlays (ADR 0017): ghost lines and the 2D layer, with their vertex and rectangle buffers.
    pub(crate) ghost_pipeline: wgpu::RenderPipeline,
    pub(crate) ghost_buf: wgpu::Buffer,
    /// The 3D gas overlay's boxes (ADR 0337): the ghost's shader as filled triangles, and their buffer.
    pub(crate) gas_pipeline: wgpu::RenderPipeline,
    pub(crate) gas_buf: std::cell::RefCell<wgpu::Buffer>,
    /// The overlays' marks ([draft], `overlays`): behind what stands before them, then in sight, the solid ones and the shells (which hide
    /// nothing); and the buffers of both.
    pub(crate) mark_pipelines: [wgpu::RenderPipeline; 3],
    pub(crate) mark_bufs: [std::cell::RefCell<wgpu::Buffer>; 2],
    pub(crate) ui_pipeline: wgpu::RenderPipeline,
    pub(crate) ui_buf: std::cell::RefCell<wgpu::Buffer>,
    /// The globe map's view, pictures and seen-masks (ADR 0077, `globe::off`).
    pub(crate) globe_buf: wgpu::Buffer,
    /// The water (ADR 0020): the sea's quads in the chunks, the water mesh from its own buffer.
    pub(crate) sea_pipeline: wgpu::RenderPipeline,
    pub(crate) sea_cull: crate::sea_cull::SeaCull,
    pub(crate) water_pipeline: wgpu::RenderPipeline,
    /// The depth of the water mesh's opaque fluids (lava, oil), before any fluid is shaded.
    pub(crate) opaque_pipeline: wgpu::RenderPipeline,
    /// Glass (ADR 0081): the terrain's quads through `fs_glass`, blended over the lit frame as the water.
    pub(crate) glass_pipeline: wgpu::RenderPipeline,
    /// The blocks still to place, seen through ([draft]): the cubes and the models, each its depth alone and then its colour.
    pub(crate) plan_pipelines: [[wgpu::RenderPipeline; 2]; 2],
    pub(crate) veil_pipelines: [wgpu::RenderPipeline; 3],
    pub(crate) wquads: wgpu::Buffer,
    /// The effects (ADR 0031): the particles, drawn into the G-buffer lit per pixel.
    pub(crate) fx_buf: wgpu::Buffer,
    /// The bodies past the GPU's slots as points of light (frame.rs `far_lights`, `FarGpu`; ADR 0359), read by
    /// `fs_sky` up to `Globals::n_lamps` z.
    pub(crate) far_buf: wgpu::Buffer,
    /// The eclipse masks per receiving slot (`eclipse_masks_by_receiver`, 64 bytes a slot as `Globals::eclipse`),
    /// read by shader_light.wgsl `light()` at binding 24.
    pub(crate) ecl_buf: wgpu::Buffer,
    /// The wind seas' layer blocks `waves_tex` holds (`SEA_BLOCKS_MAX` at most; ADR 0359).
    pub(crate) sea_blocks: u32,
    /// `globe_buf` or `waves_tex` was made again, larger: the terrain's bind group must take it (`rebind`).
    pub(crate) grown: bool,
    pub(crate) fx_pipeline: wgpu::RenderPipeline,
    pub(crate) shade_pipeline: wgpu::RenderPipeline,
    pub mquads: wgpu::Buffer,
    pub mpieces: wgpu::Buffer,
    /// The clutter's still models (ADR 0082): their faces and paintings are bindings 16 and 17, the streamer
    /// lays their quads in level 0's meshes; drawn as the cutout blocks are (ADR 0103): their depth alone before
    /// the terrain (`still_depth_pipeline`), then `still_pipeline` shades each pixel once where that depth is.
    pub still: std::sync::Arc<engine::clutter::Still>,
    pub(crate) still_depth_pipeline: wgpu::RenderPipeline,
    pub(crate) still_pipeline: wgpu::RenderPipeline,
    pub(crate) model_depth_pipeline: wgpu::RenderPipeline,
    pub(crate) model_pipeline: wgpu::RenderPipeline,
    /// the models in one pass, as before the depth pass (`prepass=0`, to measure against)
    pub(crate) model_pipeline_one: wgpu::RenderPipeline,
    pub(crate) bind: wgpu::BindGroup,
    /// `bind`'s layout, for a new TLAS (`rebind`)
    pub(crate) bgl: wgpu::BindGroupLayout,
    pub(crate) globals: wgpu::Buffer,
    pub(crate) quads: wgpu::Buffer,
    pub(crate) chunks: wgpu::Buffer,
    pub(crate) lamps: wgpu::Buffer,
    pub(crate) lamp_cells: wgpu::Buffer,
    /// the light texels' table (ADR 0433): hashes (cleared each frame), slots, texels
    pub(crate) sk_buf: wgpu::Buffer,
    pub(crate) sk_asks: wgpu::Buffer,
    /// `sk_asks`' groups, copied out to run `sk_pipeline` by.
    pub(crate) sk_args: wgpu::Buffer,
    pub(crate) sk_pipeline: wgpu::ComputePipeline,
    pub(crate) tl_h: wgpu::Buffer,
    pub(crate) tl_idx: wgpu::Buffer,
    pub(crate) tl_ent: wgpu::Buffer,
    pub(crate) land_request_pipeline: wgpu::RenderPipeline,
    pub(crate) tl_pipeline: wgpu::ComputePipeline,
    /// The still faces and paintings: the bounce pass's rays read them too (ADR 0091).
    pub(crate) sfaces: wgpu::Buffer,
    pub(crate) spaint: wgpu::Buffer,
    pub(crate) indirect: wgpu::Buffer,
    /// Six indices a quad over its four corners, for QUAD_INDEX quads (ADR 0103).
    pub(crate) quad_index: wgpu::Buffer,
    pub(crate) depth: wgpu::TextureView,
    /// The scene's target and the upscale to the window under a render scale below 100 % (ADR 0272).
    pub(crate) up: Option<crate::upscale::Upscale>,
    /// The terrain's shader and the block looks: the bounce light is built again from them on a resize.
    pub(crate) shader: wgpu::ShaderModule,
    pub(crate) looks: wgpu::Buffer,
    /// The painted block faces (ADR 0045) and the watcher's newest set of them.
    pub(crate) tex: wgpu::Buffer,
    pub(crate) tex_rx: std::sync::mpsc::Receiver<engine::textures::Set>,
    pub(crate) ts: Option<(wgpu::QuerySet, wgpu::Buffer, Vec<(wgpu::Buffer, Arc<AtomicBool>, bool)>)>,
    pub(crate) ts_period: f32,
    pub(crate) capture: Option<wgpu::Buffer>,
    pub(crate) adapter_name: String,
    pub(crate) backend: String,
    /// The rocks between the worlds.
    pub(crate) rocks: crate::rocks::RocksGpu,
}

/// The compiled pipelines kept on disk between runs (`cache/pipelines-<adapter>.bin`): the driver's own disk cache
/// missed (the water's pipeline, `fs_water` with its three ray walks inlined, took 65 to 70 s on every start, the same
/// build run twice). A file over PIPES_MAX is started afresh: entries of shaders long changed are never dropped.
struct PipeCache {
    cache: wgpu::PipelineCache,
    path: std::path::PathBuf,
    /// The bytes read at the start (0: none).
    had: usize,
}

const PIPES_MAX: u64 = 512 << 20;

/// What becomes of the pipelines' file (`PipeCache::save`).
#[derive(Debug, PartialEq)]
enum Kept {
    Asis,
    New,
    Useless,
}

/// By the bytes it had and those there are now, and how long all pipelines took: under 2 s with all of them kept, a minute or more compiled.
fn kept(had: usize, has: usize, took: std::time::Duration) -> Kept {
    match took.as_secs() {
        5.. if has != had => Kept::New,
        // (a useless one never grew by a byte, and costs a whole first start: 37 s here)
        20.. if had > 0 => Kept::Useless,
        _ => Kept::Asis,
    }
}

impl PipeCache {
    fn open(device: &wgpu::Device, info: &wgpu::AdapterInfo) -> Option<PipeCache> {
        if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
            return None;
        }
        let path = std::path::Path::new("cache").join(format!("pipelines-{}.bin", wgpu::util::pipeline_cache_key(info)?));
        let data = std::fs::metadata(&path).ok().filter(|m| m.len() < PIPES_MAX).and_then(|_| std::fs::read(&path).ok());
        // SAFETY: the data is what `save` wrote from a cache of this adapter's key (its file name), and wgpu checks
        // its header against the device; `fallback` makes a file it refuses an empty cache
        let cache = unsafe { device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor { label: Some("pipelines"), data: data.as_deref(), fallback: true }) };
        Some(PipeCache { cache, path, had: data.map_or(0, |d| d.len()) })
    }

    /// Written whole when it grew (a new file, renamed over the old: another run reading it sees one or the other); `took`: what
    /// making the pipelines took. A driver that has them in a cache of its own gives the file entries that no other exe can use, nor
    /// this one when two start at once, and never adds the true ones to them: so only what was compiled is written, and a file that
    /// spared no compiling goes.
    fn save(&self, took: std::time::Duration) {
        let Some(data) = self.cache.get_data() else { return };
        match kept(self.had, data.len(), took) {
            Kept::Asis => return,
            Kept::Useless => {
                eprintln!("[technoape] pipelines: the kept ones spared nothing, dropped ({:?})", std::fs::remove_file(&self.path));
                return;
            }
            Kept::New => {}
        }
        let tmp = self.path.with_extension(format!("{}.tmp", std::process::id()));
        let done = std::fs::create_dir_all("cache").and_then(|_| std::fs::write(&tmp, &data)).and_then(|_| std::fs::rename(&tmp, &self.path));
        match done {
            Ok(()) => eprintln!("[technoape] pipelines: {} KB kept for the next start ({})", data.len() >> 10, self.path.display()),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                eprintln!("[technoape] pipelines: not kept ({e})");
            }
        }
    }
}

/// The wind sea's texture a side: the largest planet's cells a face edge (12288 / `waves::CELL`).
pub(crate) const WAVES_TEX: u32 = 12288 / engine::waves::CELL as u32;

/// What each of `jobs` makes, each on a thread of its own and a `part` of the start.
pub(crate) fn side_by_side<T: Send, const N: usize>(jobs: [&(dyn Fn() -> T + Sync); N]) -> [T; N] {
    let mut k = 0;
    let named = jobs.map(|f| {
        k += 1;
        (k, f)
    });
    std::thread::scope(|s| named.map(|(k, f)| s.spawn(move || part(&format!("pipeline {k}"), f))).map(|h| h.join().expect("a job's thread")))
}

/// The parts `Gpu::new` makes that may take long, done and in all (0 until they begin), for the loading screen (`boot::Making`).
pub(crate) static PARTS: [std::sync::atomic::AtomicU32; 2] = [const { std::sync::atomic::AtomicU32::new(0) }; 2];
/// The pipelines made side by side, and those made after them in a row (`Gpu::new`).
const SIDE_BY_SIDE: u32 = 23;
const IN_A_ROW: u32 = 5;

/// What `f` makes, one of `PARTS`; a line in the log where it takes over 2 s (a first start after an update).
fn part<T>(name: &str, f: impl FnOnce() -> T) -> T {
    let t = std::time::Instant::now();
    let made = f();
    PARTS[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if t.elapsed().as_secs() >= 2 {
        eprintln!("[technoape] graphics: {name} took {:.1} s", t.elapsed().as_secs_f64());
    }
    made
}

/// The painted faces' 16 x 16 layers (`textures::LAYERS`, 16 MB); a block past them keeps its pattern.
const TEX_LAYERS: u32 = engine::textures::LAYERS;

/// What the hotbar and "looking at" cube show of a painted block: its top's and side's mean, per look row (`looks_of`:
/// IDS a season). Terrain bind group: `b` the buffers: globals, quads, chunks, looks, water quads, lamps, lamp cells,
/// effects, paintings, model quads, model pieces, globe, still faces, still paintings, far points.
#[allow(clippy::too_many_arguments)]
fn main_bind(device: &wgpu::Device, bgl: &wgpu::BindGroupLayout, b: [&wgpu::Buffer; 21], tlas: &wgpu::Tlas, sky: (&wgpu::TextureView, &wgpu::Sampler, &wgpu::TextureView), warp: &wgpu::TextureView, sway: (&wgpu::TextureView, &wgpu::Sampler), waves: &wgpu::TextureView, air: &AirTable) -> wgpu::BindGroup {
    let [globals, quads, chunks, looks, wquads, lamps, lamp_cells, fx_buf, tex, mquads, mpieces, globe_buf, sfaces, spaint, far_buf, ecl_buf, tl_h, tl_idx, tl_ent, sk_buf, sk_asks] = b;
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: quads.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: chunks.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: looks.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 4, resource: wquads.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 5, resource: tlas.as_binding() },
            wgpu::BindGroupEntry { binding: 8, resource: lamps.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 9, resource: lamp_cells.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 10, resource: fx_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 11, resource: tex.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 12, resource: mquads.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 13, resource: mpieces.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 20, resource: globe_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 14, resource: wgpu::BindingResource::TextureView(sky.0) },
            wgpu::BindGroupEntry { binding: 15, resource: wgpu::BindingResource::Sampler(sky.1) },
            wgpu::BindGroupEntry { binding: 16, resource: sfaces.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 17, resource: spaint.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 18, resource: wgpu::BindingResource::TextureView(warp) },
            wgpu::BindGroupEntry { binding: 19, resource: wgpu::BindingResource::TextureView(sway.0) },
            wgpu::BindGroupEntry { binding: 21, resource: wgpu::BindingResource::Sampler(sway.1) },
            wgpu::BindGroupEntry { binding: 22, resource: wgpu::BindingResource::TextureView(waves) },
            wgpu::BindGroupEntry { binding: 23, resource: far_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 24, resource: ecl_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 25, resource: wgpu::BindingResource::TextureView(&air.light) },
            wgpu::BindGroupEntry { binding: 26, resource: wgpu::BindingResource::TextureView(&air.depth) },
            wgpu::BindGroupEntry { binding: 27, resource: wgpu::BindingResource::TextureView(sky.2) },
            wgpu::BindGroupEntry { binding: 28, resource: wgpu::BindingResource::TextureView(&air.mirror) },
            wgpu::BindGroupEntry { binding: 29, resource: tl_h.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 30, resource: tl_idx.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 31, resource: tl_ent.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 32, resource: sk_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 33, resource: sk_asks.as_entire_binding() },
        ],
    })
}

/// The air's table (atmo.wgsl `atmo_look`, atmo_table.wgsl): the scattered air (ADR 0342) marched once a frame per
/// direction from the eye, ATMO_STEPS + 1 slices of its light and depth, read by the sky, the bounce's misses, the
/// water's reflections and the composite instead of a march a pixel (1.15 ms of the GPU's frame, docs/perf-debt.md).
pub(crate) struct AirTable {
    pipe: wgpu::ComputePipeline,
    bind: wgpu::BindGroup,
    ubuf: wgpu::Buffer,
    pub(crate) light: wgpu::TextureView,
    pub(crate) depth: wgpu::TextureView,
    pub(crate) samp: wgpu::Sampler,
    /// The clouds as the water mirrors them (gi.rs `clouds_mirror` draws it), CL_MIRROR texels a side.
    pub(crate) mirror: wgpu::TextureView,
}

/// clouds.wgsl's CL_MIRROR.
pub(crate) const CL_MIRROR: u32 = 1024;

/// atmo.wgsl's ATMO_TW, ATMO_TH and ATMO_STEPS + 1
const AIR_TABLE: (u32, u32, u32) = (128, 97, 13);

impl AirTable {
    pub(crate) fn new(device: &wgpu::Device, cache: Option<&wgpu::PipelineCache>) -> AirTable {
        let (w, h, d) = AIR_TABLE;
        let tex = |label| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: d },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D3,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let (light, depth) = (tex("air light"), tex("air depth"));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("air table"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("atmo.wgsl"), include_str!("atmo_table.wgsl")).into()),
        });
        let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("air table"),
            layout: None,
            module: &module,
            entry_point: Some("air_table"),
            compilation_options: Default::default(),
            cache,
        });
        let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("air table"), size: 32, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("air table"),
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&light) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&depth) },
            ],
        });
        // (clamped at the edges: first and last columns towards and away from the sun, rows the zenith and nadir).
        let samp = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("air table"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let mirror = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("clouds mirror"),
                size: wgpu::Extent3d { width: CL_MIRROR, height: CL_MIRROR, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        AirTable { pipe, bind, ubuf, light, depth, samp, mirror }
    }

    /// Marches the table for an eye at `o` from the planet's centre, the sun towards `s` (both in the camera's
    /// frame) and the sea radius `rg`.
    pub(crate) fn record(&self, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, o: [f32; 3], s: [f32; 3], rg: f32) {
        queue.write_buffer(&self.ubuf, 0, bytemuck::cast_slice(&[o[0], o[1], o[2], rg, s[0], s[1], s[2], 0.0]));
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("air table"), timestamp_writes: None });
        cp.set_pipeline(&self.pipe);
        cp.set_bind_group(0, &self.bind, &[]);
        cp.dispatch_workgroups(AIR_TABLE.0.div_ceil(8), AIR_TABLE.1.div_ceil(8), 1);
    }
}

impl Gpu {
    /// The bounce's share of the terrain's resources (`Gi::new`), with `tlas`.
    pub(crate) fn shared<'a>(&'a self, tlas: &'a wgpu::Tlas) -> [wgpu::BindingResource<'a>; 18] {
        [
            self.globals.as_entire_binding(),
            self.quads.as_entire_binding(),
            self.chunks.as_entire_binding(),
            self.looks.as_entire_binding(),
            tlas.as_binding(),
            self.lamps.as_entire_binding(),
            self.lamp_cells.as_entire_binding(),
            self.tex.as_entire_binding(),
            wgpu::BindingResource::TextureView(&self.sky_view),
            wgpu::BindingResource::Sampler(&self.sky_samp),
            self.sfaces.as_entire_binding(),
            self.spaint.as_entire_binding(),
            wgpu::BindingResource::TextureView(&self.warp_view),
            self.ecl_buf.as_entire_binding(),
            wgpu::BindingResource::TextureView(&self.air.light),
            wgpu::BindingResource::TextureView(&self.air.depth),
            wgpu::BindingResource::TextureView(&self.cloud_noise),
            self.sk_buf.as_entire_binding(),
        ]
    }

    /// Writes a vertex buffer (`ui_buf`, `gas_buf`), made again each frame drawn, first larger when `data` outgrew it.
    pub(crate) fn write_verts(&self, buf: &std::cell::RefCell<wgpu::Buffer>, data: &[u8]) {
        let mut b = buf.borrow_mut();
        if data.len() as u64 > b.size() {
            let label = Some("ui or gas, grown");
            *b = self.device.create_buffer(&wgpu::BufferDescriptor { label, size: (data.len() as u64).next_power_of_two(), usage: b.usage(), mapped_at_creation: false });
        }
        self.queue.write_buffer(&b, 0, data);
    }

    /// Room for `blocks` wind seas in `waves_tex`; true when it was made again, empty (`Sea::redo`).
    pub(crate) fn waves_room(&mut self, blocks: u32) -> bool {
        let have = self.waves_tex.depth_or_array_layers() / 6;
        if blocks <= have {
            return false;
        }
        (self.waves_tex, self.waves_view) = waves_texture(&self.device, blocks.next_power_of_two().min(self.sea_blocks));
        self.grown = true;
        true
    }

    /// Room for `len` u32s in `globe_buf`, what it holds kept (`globe::layout`).
    pub(crate) fn globe_room(&mut self, len: usize) {
        let (size, old) = (len as u64 * 4, &self.globe_buf);
        if size <= old.size() {
            return;
        }
        let new = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("globe"), size, usage: old.usage(), mapped_at_creation: false });
        // (what was written to the old one goes to the GPU before the copy, what is written to the new one after it)
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(old, 0, &new, 0, old.size());
        self.queue.submit([enc.finish()]);
        self.globe_buf = new;
        self.grown = true;
    }

    /// The terrain's bind group again with a new TLAS (rt.rs `grew`, ADR 0111).
    pub(crate) fn rebind(&mut self, tlas: &wgpu::Tlas) {
        let b = [&self.globals, &self.quads, &self.chunks, &self.looks, &self.wquads, &self.lamps, &self.lamp_cells, &self.fx_buf, &self.tex, &self.mquads, &self.mpieces, &self.globe_buf, &self.sfaces, &self.spaint, &self.far_buf, &self.ecl_buf, &self.tl_h, &self.tl_idx, &self.tl_ent, &self.sk_buf, &self.sk_asks];
        self.bind = main_bind(&self.device, &self.bgl, b, tlas, (&self.sky_view, &self.sky_samp, &self.cloud_noise), &self.warp_view, (&self.sway_view, &self.sway_samp), &self.waves_view, &self.air);
    }
}

/// A painted block's faces' means by look row (`looks_of`'s rows: season * IDS + id), empty until the textures load.
pub(crate) static SHOWN: std::sync::RwLock<Vec<Option<[[f32; 3]; 2]>>> = std::sync::RwLock::new(Vec::new());
pub(crate) const IDS: usize = engine::blocks::IDS;

/// A painted block's top and side (their first variants) as `hud::cube` draws them, by block id.
/// Counts the textures' reloads: what a kept look (`hud::Looks`) was made from.
pub(crate) static PAINT_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PAINTING: std::sync::RwLock<Vec<(u16, [Option<engine::textures::Pixels>; 2])>> = std::sync::RwLock::new(Vec::new());

/// The painting of block `d`'s top and side for `hud::cube` (bug 2026-11-13_14-31-01: in hand as placed).
/// shortcut: summer's paint only, a season's own paint shows in the world but not on the cubes; upgrade when
/// seasons get their own paintings.
pub(crate) fn painting(d: &engine::blocks::Def) -> [Option<engine::textures::Pixels>; 2] {
    PAINTING.read().unwrap().iter().find(|(id, _)| *id == d.id).map_or([None; 2], |p| p.1)
}

/// A fine face's 32 x 32 variant from its quarters (top left, top right, bottom left, bottom right) at 16 x 16:
/// each pixel the mean of the 2 x 2 there, there when at least two of them are (a cutout's holes stay).
pub(crate) fn halve(q: &[engine::textures::Pixels]) -> engine::textures::Pixels {
    let mut out = [[0u8; 4]; 256];
    for (k, o) in out.iter_mut().enumerate() {
        let (x, y) = (k % 16, k / 16);
        let quarter = &q[(y / 8) * 2 + x / 8];
        let (mut c, mut n) = ([0u32; 3], 0u32);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let p = quarter[((y % 8) * 2 + dy) * 16 + (x % 8) * 2 + dx];
            if p[3] > 0 {
                (0..3).for_each(|m| c[m] += p[m] as u32);
                n += 1;
            }
        }
        if n >= 2 {
            *o = [(c[0] / n) as u8, (c[1] / n) as u8, (c[2] / n) as u8, 255];
        }
    }
    out
}

#[test]
fn a_fine_face_halved_keeps_its_quarters_in_place_and_its_holes() {
    let mut q = [[[10, 20, 30, 255]; 256]; 4];
    q[1] = [[200, 100, 50, 255]; 256];
    q[2][0] = [0; 4];
    q[2][1] = [0; 4];
    q[2][16] = [0; 4];
    let h = halve(&q);
    assert_eq!(h[0], [10, 20, 30, 255]);
    assert_eq!(h[15], [200, 100, 50, 255], "the top right quarter at the top right");
    assert_eq!(h[8 * 16], [0; 4], "three of four empty: a hole");
    // two of four there: a pixel, the mean of the two
    let mut q = [[[0u8; 4]; 256]; 4];
    q[3][0] = [100, 0, 0, 255];
    q[3][17] = [200, 50, 0, 255];
    assert_eq!(halve(&q)[8 * 16 + 8], [150, 25, 0, 255], "two of four: there");
    q[3][17] = [0; 4];
    assert_eq!(halve(&q)[8 * 16 + 8], [0; 4], "one of four: a hole");
}

/// The overlay's shader: with the font, and the light's own way from a point to its block column for the map's blocks.
fn overlay_wgsl() -> String {
    let light = include_str!("shader_light.wgsl");
    let (a, b) = (light.find("// ---- the light's texels").expect("its start"), light.find("// ---- end of the light's texels").expect("its end"));
    include_str!("overlay.wgsl").to_string() + &light[a..b] + &hud::font_wgsl()
}

/// A block as the hotbar's cubes draw it in season `sn` where the player stands (`season_here`): top colour, side
/// colour, pattern; a painted block by its faces' means with plain noise (ADR 0045), others in their colours (sides:
/// `side`), each mixed by season as shader.wgsl `look_in` does (no stagger).
pub(crate) fn shown(d: &engine::blocks::Def, sn: (f64, f64)) -> ([f32; 3], [f32; 3], u8) {
    let painted = SHOWN.read().unwrap();
    let id = d.id as usize;
    let row = |r: usize| match painted.get(r * IDS + id).copied().flatten() {
        Some(c) => c,
        None => [d.tone(r).colour, engine::blocks::BLOCKS.get(d.side).map_or(d.colour, |s| s.tone(r).colour)],
    };
    // a season's paint alone gives a block seasons (`looks_of`); the summer cube keeps an unpainted block's pattern
    let pattern = if painted.get(id).is_some_and(|p| p.is_some()) { 0 } else { d.pattern as u8 };
    let own = row(0);
    let seasons = d.seasons.is_some() || (1..4).any(|r| painted.get(r * IDS + id).is_some_and(|p| p.is_some()));
    let [top, side] = match (seasons, season_rows(sn)) {
        (true, Some((x, y, f, s))) => {
            let (x, y) = (row(x), row(y));
            std::array::from_fn(|k| std::array::from_fn(|c| own[k][c] + ((x[k][c] + (y[k][c] - x[k][c]) * f) - own[k][c]) * s))
        }
        _ => own,
    };
    (top, side, pattern)
}

/// The two nearest seasons' look rows (0 summer, 1 spring, 2 autumn, 3 winter), how far from the first to the
/// second and the share of a season, for the season (phase, strength) of `engine::sky::season_at`; None for
/// none (shader.wgsl `season_rows`, without a stagger).
fn season_rows((phase, strength): (f64, f64)) -> Option<(usize, usize, f32, f32)> {
    let q = phase.rem_euclid(4.0);
    let i = (q as usize).min(3);
    (strength > 0.0).then(|| (engine::blocks::ROW[i], engine::blocks::ROW[(i + 1) & 3], (q - i as f64) as f32, strength as f32))
}

/// The season where the player at `pos` stands (`engine::sky::season_at`): on the first body by its latitude
/// and the year, none elsewhere, as frame.rs and shader.wgsl `season` have it.
pub(crate) fn season_here(w: &engine::world::World, pos: glam::DVec3) -> (f64, f64) {
    if w.frame_at(pos) != 0 {
        return (0.0, 0.0);
    }
    engine::sky::season_at(w.up_at(pos), w.time, w.sky.year)
}

/// Where block `id`'s fluff and light go in the looks buffer, in bytes, one per season (a look row is 20 words; they
/// are its 17th and 18th), and the words.
fn fluff_words(id: u16, f: engine::blocks::Fluff) -> [(u64, [u32; 2]); 4] {
    std::array::from_fn(|season| (((season as u64 * IDS as u64 + id as u64) * 20 + 16) * 4, [f.packed(), f.light.to_bits()]))
}

/// Every block's look from the registry (ADR 0013, 0039, 0045), shader.wgsl `Look`, 80 bytes each: colour rgb,
/// pattern | a joining block's rim << 8 and grain << 12 | metal << 16 | gives light << 24 | cutout << 25 | glass << 26 | joins << 27 | a laid log's axis << 28 (1 i, 2 j); colour2, size; colour3, amount; contrast; the painted
/// faces (16 bits a face: layer | variants - 1 << 12 | fine << 14 (32 x 32, four layers a variant, ADR 0090) | painted << 15; top and side in `tex`, the bottom in
/// `tex2`); the one colour of a painted block (`mean`, unorm 8-bit, painted << 24); a cutout block's fluff (`Fluff::packed`, ADR 0090) and its share of light through (f32); the block its
/// sides take (`side`), and in row k the k-th cutout block, in row 256 + k the k-th block a far cell is mixed with (far colour's spike). A row per id and season: 4 * IDS.
fn looks_of(painted: &[((u16, usize), engine::textures::Painted, [u32; 3])]) -> Vec<[u32; 20]> {
    looks_in(&engine::blocks::BLOCKS, painted)
}
fn looks_in(reg: &engine::blocks::Registry, painted: &[((u16, usize), engine::textures::Painted, [u32; 3])]) -> Vec<[u32; 20]> {
    let mut rows: Vec<[u32; 20]> = (0..4 * IDS)
            .map(|row| {
                // four rows a block (ADR 0061): summer (the row's own look), spring, autumn, winter
                let (id, season) = ((row % IDS) as u16, row / IDS);
                let f = f32::to_bits;
                match reg.get(id) {
                    Some(d) => {
                        let tone = d.tone(season);
                        let ([r, g, b], [r2, g2, b2], [r3, g3, b3]) = (tone.colour.map(f), tone.colour2.map(f), tone.colour3.map(f));
                        // size, and for a block with seasons bit 8 (a season's paint alone gives it them), bit 9
                        // when a season paints its own, and its stagger from bit 16. shortcut: the stagger is read in days of
                        // the 54-day YEAR (the table is built before the world), so it keeps its share of a season; pass the
                        // world's sky.year here if a stagger under real gravity's longer year should stay the same days
                        let paints = painted.iter().any(|((b, q), _, _)| *b == id && *q != 0);
                        let size = d.size as u32 | ((d.seasons.is_some() || paints) as u32) << 8 | (paints as u32) << 9 | engine::sky::stagger_units(d.stagger, engine::sky::YEAR) << 16;
                        let shine = (d.metal * 255.0).round() as u32;
                        let gives = (d.light != [0.0; 3]) as u32;
                        // a laid log (2026-12-06) by its axis, and drawn from its upright log's paintings
                        let laid = if d.lays { d.turn as u32 + 1 } else { 0 };
                        let of = d.drops.filter(|_| d.lays).unwrap_or(id);
                        let info = (d.glow as u32 - 1) << 30 | laid << 28 | d.pattern as u32 | shine << 16 | gives << 24 | ((d.see == engine::blocks::See::Cutout) as u32) << 25 | ((d.see == engine::blocks::See::Glass) as u32) << 26 | (d.joins as u32) << 27 | if d.joins { (d.rim as u32) << 8 | (d.grain as u32) << 12 } else { 0 };
                        let (mut tex, mut mean) = (0u64, 0);
                        // a season's own paint, else the base's (a season row without one is its pattern only when
                        // the base has none)
                        let own = painted.iter().find(|(k, _, _)| *k == (of, season));
                        if let Some((_, p, at)) = own.or_else(|| painted.iter().find(|(k, _, _)| *k == (of, 0))) {
                            for (k, face) in p.faces.iter().enumerate() {
                                if let Some(face) = face {
                                    tex |= ((at[k] & 4095 | (face.variants.len() as u32 / (if face.fine { 4 } else { 1 }) - 1) << 12 | (face.fine as u32) << 14 | 1 << 15) as u64) << (16 * k);
                                    // (the layer's bits 12-15, past the three faces')
                                    tex |= ((at[k] >> 12) as u64) << (48 + 4 * k);
                                }
                            }
                            let [mr, mg, mb] = p.colour().unwrap_or(d.colour).map(|c| (c * 255.0).round() as u32);
                            mean = mr | mg << 8 | mb << 16 | 1 << 24;
                        }
                        // a cutout block's fluff (ADR 0090, `Fluff::packed`), the same in every season
                        // and the share of the sun a face of it lets through to a shadow ray
                        let (fluff, through) = d.fluff.map_or((0, 0.0), |f| (f.packed(), f.light));
                        [r, g, b, info, r2, g2, b2, size, r3, g3, b3, f(tone.amount), f(tone.contrast), tex as u32, mean, (tex >> 32) as u32, fluff, f(through), d.side as u32 | (d.cools.is_some() as u32) << 16, 0]
                    }
                    None => {
                        let h = f(0.5);
                        [h, h, h, 0, h, h, h, 0, h, h, h, 0, f(1.0), 0, 0, 0, 0, 0, id as u32, 0]
                    }
                }
            })
        .collect();
    // far colour's spike: row k's free word is the k-th cutout block, the leaves a far quad names by their place
    // (engine `blocks::Registry::cutouts`, `mesh::leaves_onto`); in each season's row, as a block's other words
    // and from row 256 on the blocks a far cell's top is mixed with (engine `biomes::Rows::far_patches`)
    let far = reg.cutouts().enumerate().map(|(k, id)| (k + 1, id)).chain(engine::biomes::ROWS.far_patches().into_iter().enumerate().map(|(k, id)| (k + 257, id)));
    for (row, id) in far {
        for season in 0..4 {
            rows[season * IDS + row][19] = id as u32;
        }
    }
    rows
}

/// Where the painted faces go among `cap` layers: per block and season (its look row's, `looks_of`; the base
/// first) its first layer for top, side and bottom, the layers in order, and the ones that did not fit (they
/// keep their patterns, a season the base's paint).
type Placed = ((u16, usize), engine::textures::Painted, [u32; 3]);
fn place(rows: Vec<((u16, usize), engine::textures::Painted)>, cap: u32) -> (Vec<Placed>, Vec<engine::textures::Pixels>, Vec<(u16, usize)>) {
    let (mut placed, mut layers, mut refused): (Vec<Placed>, Vec<_>, Vec<_>) = (vec![], vec![], vec![]);
    // the placed faces by their mean colour and size, so that a face is held only against the few that may be it
    let of = |f: &engine::textures::Face| (f.mean.map(f32::to_bits), f.variants.len());
    let mut met: std::collections::HashMap<_, Vec<(usize, usize)>> = Default::default();
    for (key, p) in rows {
        // a face the same as an earlier one of its row (a `<block>.png` they fall back to), or as one of a placed row (a
        // season's face the base's, or two blocks painted alike), takes its layers
        let first = |k: usize| (0..k).find(|&e| p.faces[e].is_some() && p.faces[e] == p.faces[k]).map(|e| (None, e));
        let placed_as = |k: usize| met.get(&of(p.faces[k].as_ref()?))?.iter().find(|&&(r, e)| placed[r].1.faces[e] == p.faces[k]).map(|&(r, e)| placed[r].2[e]);
        let shared = |k: usize| first(k).or_else(|| placed_as(k).map(|l| (Some(l), k)));
        let n: u32 = (0..3).filter(|&k| shared(k).is_none()).filter_map(|k| p.faces[k].as_ref()).map(|f| f.variants.len() as u32).sum();
        if layers.len() as u32 + n > cap {
            refused.push(key);
            continue;
        }
        let mut at = [0; 3];
        for k in 0..3 {
            match (shared(k), &p.faces[k]) {
                (Some((Some(l), _)), _) => at[k] = l,
                (Some((None, e)), _) => at[k] = at[e],
                (None, Some(f)) => {
                    at[k] = layers.len() as u32;
                    layers.extend_from_slice(&f.variants);
                }
                (None, None) => {}
            }
        }
        for (e, f) in p.faces.iter().enumerate() {
            if let Some(f) = f {
                met.entry(of(f)).or_default().push((placed.len(), e));
            }
        }
        placed.push((key, p, at));
    }
    (placed, layers, refused)
}

/// A texture set's rows for `place`: every block's base paint (look row 0), then its seasons'.
fn rows_of(set: engine::textures::Set) -> Vec<((u16, usize), engine::textures::Painted)> {
    set.blocks.into_iter().map(|(id, p)| ((id, 0), p)).chain(set.seasons.into_iter().map(|(id, q, p)| ((id, q), p))).collect()
}

/// The watcher (ADR 0045, 0047): a thread named `name` that calls `load` on `dir` at start and again within a second of
/// a file there (or one of `also`) changing, appearing or going, sending what it made, so reading never runs on the
/// frame thread. `load` says whether it found anything; an empty folder sends nothing.
pub(crate) fn watch<T: Send + 'static>(name: &str, dir: std::path::PathBuf, also: Vec<std::path::PathBuf>, load: impl Fn(&std::path::Path) -> (T, bool) + Send + 'static) -> std::sync::mpsc::Receiver<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let mut seen = None;
            loop {
                // one folder down too: textures' hd/ (ADR 0090), whose files change without the folder's time
                let mut now: Vec<_> = std::fs::read_dir(&dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .flat_map(|e| {
                        let sub = e.file_type().is_ok_and(|t| t.is_dir());
                        std::iter::once(e.path()).chain(sub.then(|| std::fs::read_dir(e.path()).into_iter().flatten().flatten().map(|f| f.path())).into_iter().flatten()).collect::<Vec<_>>()
                    })
                    .filter_map(|p| { let m = p.metadata().ok()?; Some((p.into_os_string(), m.modified().ok()?, m.len())) })
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect();
                now.extend(also.iter().filter_map(|f| Some((f.as_os_str().to_owned(), f.metadata().ok()?.modified().ok()?, f.metadata().ok()?.len()))));
                // and the block and item rows (ADR 0134): what is made here is made over them (a block's looks,
                // a row's model), so it is made again when they are reloaded
                now.push((std::ffi::OsString::from("live rows"), std::time::UNIX_EPOCH, engine::live::rev()));
                if seen.as_ref() != Some(&now) {
                    let (set, any) = load(&dir);
                    if (seen.is_some() || any) && tx.send(set).is_err() {
                        return;
                    }
                    seen = Some(now);
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        })
        .expect("a watcher thread");
    rx
}

fn watch_textures(dir: std::path::PathBuf) -> std::sync::mpsc::Receiver<engine::textures::Set> {
    // each file's last good paint, kept on while a save of it is bad
    let kept = std::cell::RefCell::new(engine::textures::Kept::new());
    watch("textures", dir, Vec::new(), move |d| {
        let set = engine::textures::load_keeping(d, &engine::blocks::BLOCKS, &mut kept.borrow_mut());
        for why in &set.refused {
            eprintln!("[technoape] textures: {why}");
        }
        let any = !set.blocks.is_empty() || !set.seasons.is_empty();
        (set, any)
    })
}

/// The VSync setting's present mode (0 off, 1 on, 2 fast, 3 adaptive). wgpu's Auto modes fall back by
/// themselves; fast has none, so it waits where the surface has no `mailbox`.
pub(crate) fn present_mode(vsync: usize, mailbox: bool) -> wgpu::PresentMode {
    use wgpu::PresentMode::*;
    match vsync {
        0 => AutoNoVsync,
        2 if mailbox => Mailbox,
        3 => AutoVsync,
        _ => Fifo,
    }
}

/// The terrain shader with `REFL_SHARE` set to `mode` (shader.wgsl: a metal's reflection ray a pixel, a pair or a
/// quad); without subgroups every pixel traces its own and the quad swaps are taken out.
fn refl_share(src: &str, mode: u32, subgroups: bool) -> String {
    let src = src.replace("const REFL_SHARE: u32 = 0u;", &format!("const REFL_SHARE: u32 = {}u;", if subgroups { mode.min(2) } else { 0 }));
    if subgroups { src } else { src.replace("quadSwapX(", "(").replace("quadSwapY(", "(") }
}

impl Gpu {
    /// Where the GPU draws. Made on the window's own thread: Windows' handle is given only there.
    pub(crate) fn surface(window: &Arc<Window>) -> (wgpu::Instance, wgpu::Surface<'static>) {
        let mut idesc = wgpu::InstanceDescriptor::new_without_display_handle();
        idesc.backends = wgpu::Backends::VULKAN;
        idesc.flags = wgpu::InstanceFlags::empty();
        let instance = crate::dlss::instance(idesc);
        let surface = instance.create_surface(window.clone()).unwrap();
        (instance, surface)
    }

    /// The GPU, and the traced terrain bound to it, for `surface`'s two; on any thread. Its surface is still to be configured (`App::graphics_made`). Vulkan only: wgpu's ray queries are there
    /// (ADR 0022).
    pub(crate) fn new(window: Arc<Window>, (instance, surface): (wgpu::Instance, wgpu::Surface<'static>), a: &Args, cap: u32) -> (Gpu, rt::Rt, gi::Gi) {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("no adapter");
        let info = adapter.get_info();
        eprintln!("[technoape] adapter: {} ({:?}, {:?}, driver {} {})", info.name, info.device_type, info.backend, info.driver, info.driver_info);
        if info.device_type != wgpu::DeviceType::DiscreteGpu {
            eprintln!("[technoape] WARNING: adapter is not a discrete GPU");
        }
        let af = adapter.features();
        // the light is traced: a GPU without hardware ray queries cannot run the game (ADR 0022)
        assert!(
            af.contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY),
            "TechnoApe needs a GPU with hardware ray tracing (Vulkan ray queries); {} has none",
            info.name
        );
        let want = wgpu::Features::INDIRECT_FIRST_INSTANCE | wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        // the quad ops that share a metal's reflection ray (`refl_share`)
        let want = want | wgpu::Features::PIPELINE_CACHE | wgpu::Features::SUBGROUP | wgpu::Features::SHADER_EARLY_DEPTH_TEST;
        let mut feats = (af & want) | wgpu::Features::EXPERIMENTAL_RAY_QUERY | wgpu::Features::RG11B10UFLOAT_RENDERABLE;
        let mut limits = wgpu::Limits::default().using_minimum_supported_acceleration_structure_values();
        let al = adapter.limits();
        // FSR 3's; without them its setting is the rebuilt upscale (upscale.rs `post`)
        let fsr = af.contains(ffx::FEATURES) && al.max_storage_textures_per_shader_stage >= ffx::STORAGE_TEXTURES;
        crate::upscale::NO_FSR3.store(!fsr, std::sync::atomic::Ordering::Relaxed);
        if fsr {
            feats |= ffx::FEATURES;
            limits.max_storage_textures_per_shader_stage = ffx::STORAGE_TEXTURES;
        }
        limits.max_storage_buffer_binding_size = al.max_storage_buffer_binding_size;
        limits.max_buffer_size = al.max_buffer_size;
        // the models' two buffers (ADR 0047) take the main bind group past the default 8 storage buffers a stage
        limits.max_storage_buffers_per_shader_stage = al.max_storage_buffers_per_shader_stage;
        // the wind seas' layer blocks (ADR 0359): more than wgpu's 256 layers where the GPU has them
        limits.max_texture_array_layers = al.max_texture_array_layers;
        let desc = wgpu::DeviceDescriptor {
            label: None,
            required_features: feats,
            required_limits: limits,
            // SAFETY: wgpu gates ray queries as experimental; the client requires them and the gate's views and
            // filmstrips check what they draw
            experimental_features: unsafe { wgpu::ExperimentalFeatures::enabled() },
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        };
        let (device, queue) = crate::dlss::device(&adapter, &desc).unwrap_or_else(|| pollster::block_on(adapter.request_device(&desc)).expect("device"));
        // wgpu's own words on an error or a lost device, on stderr (else only the surface's failures show)
        device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| eprintln!("[technoape] wgpu error: {e}")));
        device.set_device_lost_callback(|why, msg| {
            // (a session's own device let go at its end is not a loss: the next session in this window would leave)
            if why != wgpu::DeviceLostReason::Destroyed {
                DEVICE_LOST.store(true, std::sync::atomic::Ordering::Relaxed);
                eprintln!("[technoape] GPU device lost ({why:?}): {msg}");
            }
        });
        let making = std::time::Instant::now();
        let pipes = if a.get("cold", 0) > 0 { None } else { PipeCache::open(&device, &info) };
        let pc = pipes.as_ref().map(|p| &p.cache);
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        eprintln!("[technoape] surface {:?} present {:?} features {:?}", format, present_mode, feats);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            format,
            width: w(),
            height: h(),
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        let mailbox = caps.present_modes.contains(&wgpu::PresentMode::Mailbox);
        let buf = |label, size: u64, usage| {
            device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false })
        };
        use wgpu::BufferUsages as U;
        let globals = buf("globals", std::mem::size_of::<Globals>() as u64, U::UNIFORM | U::COPY_DST);
        let quads = buf("quads", cap as u64 * 8, U::STORAGE | U::COPY_DST);
        let chunks = buf("chunks", (MAX_CHUNKS * std::mem::size_of::<ChunkGpu>()) as u64, U::STORAGE | U::COPY_DST);
        let lamps = buf("lamps", (MAX_LAMPS * std::mem::size_of::<LampGpu>()) as u64, U::STORAGE | U::COPY_DST);
        let lamp_cells = buf("lamp cells", ((LAMP_GRID_LEN + crate::hullshade::HULL_LEN) * 4) as u64, U::STORAGE | U::COPY_DST);
        let tl_h = buf("light texels' hashes", (TL_SLOTS as u64 + 1) * 4, U::STORAGE | U::COPY_DST);
        let tl_idx = buf("light texels' slots", TL_SLOTS as u64 * 4, U::STORAGE);
        let tl_ent = buf("light texels", (TL_TEXELS * TL_ENT_BYTES) as u64, U::STORAGE);
        let sk_buf = sk_buffer(&device);
        let sk_asks = sk_asks(&device);
        let sk_args = buf("shadows' groups", 12, U::INDIRECT | U::COPY_DST);
        // the draws, in the regions IND_SEA .. IND_FLUFF
        let indirect = buf("indirect", IND_FLUFF + MAX_CHUNKS as u64 * 20, U::INDIRECT | U::COPY_DST | U::STORAGE);
        // the terrain's quads are drawn indexed (ADR 0103): quad q's corners are vertices 4q .. 4q + 3 (shader.wgsl
        // `corner_k`), its two triangles QUAD_TRIS, so each corner is shaded once, not once a triangle
        let quad_index = wgpu::util::DeviceExt::create_buffer_init(&device, &wgpu::util::BufferInitDescriptor {
            label: Some("quad index"),
            contents: bytemuck::cast_slice(&(0..QUAD_INDEX).flat_map(|q| QUAD_TRIS.map(|k| q * 4 + k)).collect::<Vec<u32>>()),
            usage: U::INDEX,
        });
        let wquads = buf("wquads", (MAX_WQUADS * std::mem::size_of::<water::WQuad>()) as u64, U::STORAGE | U::COPY_DST);
        let fx_buf = buf("fx", (MAX_FX * std::mem::size_of::<crate::fx::FxGpu>()) as u64, U::STORAGE | U::COPY_DST);
        let far_buf = buf("far", (MAX_FAR * std::mem::size_of::<FarGpu>()) as u64, U::STORAGE | U::COPY_DST);
        let ecl_buf = buf("eclipse rows", (MAX_BODIES * 64) as u64, U::STORAGE | U::COPY_DST);
        // every block's look from the registry (ADR 0013, 0039), shader.wgsl `Look`, 80 bytes each: colour rgb,
        // pattern | metal << 16 | gives light << 24 ...; colour2, size; colour3, amount; contrast (`looks_of`)
        let looks = buf("looks", (4 * IDS * 80) as u64, U::STORAGE | U::COPY_DST);
        queue.write_buffer(&looks, 0, bytemuck::cast_slice(&looks_of(&[])));
        // the painted faces (ADR 0045): 16 x 16 layers, filled by `take_textures` from the watcher's thread
        let tex = buf("block textures", TEX_LAYERS as u64 * 1024, U::STORAGE | U::COPY_DST);
        // the models (ADR 0047): their quads, and one transform per part drawn
        let mquads = buf("model quads", (crate::models::MAX_MQUADS * 16) as u64, U::STORAGE | U::COPY_DST);
        // the globe map (ADR 0077): filled by `App::globe_frame` once the worker's pictures are made
        let globe_buf = buf("globe", (crate::globe::layout(&engine::bodies::BODIES).1 * 4) as u64, U::STORAGE | U::COPY_DST | U::COPY_SRC);
        let mpieces = buf("model pieces", (crate::models::MAX_PIECES * std::mem::size_of::<crate::models::Piece>()) as u64, U::STORAGE | U::COPY_DST);
        // the clutter's models, read once at the start (shortcut: not live as the models' are; a restart reads them)
        let palette = std::fs::read_to_string("data/palette.toml").ok().and_then(|t| engine::palette::Palette::parse(&t).ok()).unwrap_or_else(|| crate::fx::PALETTE.clone());
        let (still, bad) = engine::clutter::Still::load(std::path::Path::new(&a.get("models", String::from("data/models"))), std::path::Path::new(&a.get("plants", String::from("data/plants"))), &palette);
        for b in bad {
            eprintln!("clutter: {b}");
        }
        let sfaces = buf("still faces", (still.faces.len().max(1) * 64) as u64, U::STORAGE | U::COPY_DST);
        queue.write_buffer(&sfaces, 0, bytemuck::cast_slice(&still.faces));
        let spaint = buf("still paintings", (still.paint.len().max(1) * 4) as u64, U::STORAGE | U::COPY_DST);
        queue.write_buffer(&spaint, 0, bytemuck::cast_slice(&still.paint));
        let still = std::sync::Arc::new(still);
        // the clouds' map (ADR 0076, clouds.wgsl): a texel per air column, CL_TEX a side, twelve layers
        let sky_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sky"),
            size: wgpu::Extent3d { width: SKY_TEX, height: SKY_TEX, depth_or_array_layers: 12 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let sky_view = sky_tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let sky_samp = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let n = crate::weather::NOISE as u32 + 1;
        let size = wgpu::Extent3d { width: n, height: n, depth_or_array_layers: n };
        let noise_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cloud noise"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            // (halves, not bytes: between bytes a sampler may give bytes, and what stands near is then in steps)
            format: wgpu::TextureFormat::Rg16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let noise: Vec<u16> = crate::weather::cloud_noise().into_iter().map(crate::weather::half_of).collect();
        queue.write_texture(noise_tex.as_image_copy(), bytemuck::cast_slice(&noise), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n * 4), rows_per_image: Some(n) }, size);
        let cloud_noise = noise_tex.create_view(&Default::default());
        let warp_view = warp_view(&device, &queue);
        let sea_blocks = (device.limits().max_texture_array_layers / 6).min(SEA_BLOCKS_MAX);
        eprintln!("[technoape] wind seas: {sea_blocks} drawn at once");
        let (waves_tex, waves_view) = waves_texture(&device, SEA_BLOCKS_FIRST.min(sea_blocks));
        // the plants' wind map (ADR 0157): the watcher's first look waited for here, at loading, so
        // the first frame already sways by it and pictures repeat (ADR 0031); it always sends one
        let sway_rx = watch_sway(std::path::PathBuf::from(a.get("effects", String::from("data/effects.toml"))));
        let sway_wind = sway_rx.recv().ok().flatten();
        let sway_view = sway_view(&device, &queue, sway_wind.as_ref());
        let repeat = wgpu::AddressMode::Repeat;
        let sway_samp = device.create_sampler(&wgpu::SamplerDescriptor { address_mode_u: repeat, address_mode_v: repeat, address_mode_w: repeat, mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let tex_rx = watch_textures(std::path::PathBuf::from(a.get("textures", String::from("data/textures"))));
        // cold=n: a first start, for timing it: no cache of ours, and a ray's reach (a number of no matter) the driver has
        // not compiled before
        let cold = match a.get("cold", 0u32) {
            0 => String::from("1e5"),
            n => format!("{}.0", 100_000 + n),
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(refl_share(concat!(
                include_str!("shader_vertex.wgsl"),
                include_str!("shader_light.wgsl"),
                include_str!("shader.wgsl"),
                include_str!("shader_water.wgsl"),
                include_str!("shader_cull.wgsl"),
                include_str!("shader_sky_fx.wgsl"),
                include_str!("shader_models.wgsl"),
                include_str!("clouds.wgsl"),
                include_str!("atmo.wgsl")
            ), a.get("refl_share", 2u32), feats.contains(wgpu::Features::SUBGROUP)).replace("@early_depth_test(force)", if feats.contains(wgpu::Features::SHADER_EARLY_DEPTH_TEST) { "@early_depth_test(force)" } else { "" }).replace("1e5", &cold).into()),
        });
        let storage = |b| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let rw = |b| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        // (compute too: the volumetric fog's march binds the whole group, ADR 0275)
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(1),
                storage(2),
                storage(3),
                storage(4),
                storage(8),
                storage(9),
                storage(10),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::AccelerationStructure { vertex_return: false },
                    count: None,
                },
                storage(11),
                storage(12),
                storage(13),
                storage(20),
                storage(23),
                storage(24),
                wgpu::BindGroupLayoutEntry {
                    binding: 14,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 15, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                storage(16),
                storage(17),
                wgpu::BindGroupLayoutEntry {
                    binding: 18,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 19,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 21, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry {
                    binding: 22,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false },
                    count: None,
                },
                // the air's table: its light and depth (`AirTable`)
                wgpu::BindGroupLayoutEntry {
                    binding: 25,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 26,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false },
                    count: None,
                },
                // the clouds' noise (clouds.wgsl `cl_puff`)
                wgpu::BindGroupLayoutEntry {
                    binding: 27,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 28,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                // the light texels' table (ADR 0433): written by the land's requests and `tl_light`, read by `fs`
                rw(29),
                rw(30),
                rw(31),
                // the sun's shadows kept between frames (shader_light.wgsl `sk_find`)
                rw(32),
                rw(33),
            ],
        });
        let air = AirTable::new(&device, pc);
        let rt = rt::Rt::new(&device, &shader, &globals, &quads, &sfaces, &warp_view, MAX_CHUNKS as u32, pc);
        let bind = main_bind(&device, &bgl, [&globals, &quads, &chunks, &looks, &wquads, &lamps, &lamp_cells, &fx_buf, &tex, &mquads, &mpieces, &globe_buf, &sfaces, &spaint, &far_buf, &ecl_buf, &tl_h, &tl_idx, &tl_ent, &sk_buf, &sk_asks], &rt.tlas, (&sky_view, &sky_samp, &cloud_noise), &warp_view, (&sway_view, &sway_samp), &waves_view, &air);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = || device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_far"),
                targets: &gi::TARGETS.map(|f| Some(f.into())),
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: pc,
        });
        // the effects: into the G-buffer as the terrain, with its depth (ADR 0031)
        let gbuffer_pass = |vs: &'static str, fs: &'static str, cull, colour: bool, compare| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    targets: &gi::TARGETS.map(|f| Some(wgpu::ColorTargetState { format: f, blend: None, write_mask: if colour { wgpu::ColorWrites::ALL } else { wgpu::ColorWrites::empty() } })),
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(compare == wgpu::CompareFunction::Greater),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: pc,
            })
        };
        let gbuffer_pipeline = |vs, fs, cull| gbuffer_pass(vs, fs, cull, true, wgpu::CompareFunction::Greater);
        let fx_pipeline = || gbuffer_pipeline("vs_fx", "fs_fx", Some(wgpu::Face::Back));
        // the contact shadows under lying things (ADR 0114): multiplied into the albedo's colour (a footprint's into the direct light too), where the
        // floor is the nearest thing (depth tested, not written); the normal and the depth untouched
        let multiply = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Dst, dst_factor: wgpu::BlendFactor::Zero, operation: wgpu::BlendOperation::Add };
        let shade_pipeline = || device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fs_shade"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_shade"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_shade"),
                targets: &[
                    Some(wgpu::ColorTargetState { format: gi::TARGETS[0], blend: Some(wgpu::BlendState { color: multiply, alpha: wgpu::BlendComponent::REPLACE }), write_mask: wgpu::ColorWrites::COLOR }),
                    Some(wgpu::ColorTargetState { format: gi::TARGETS[1], blend: Some(wgpu::BlendState { color: multiply, alpha: wgpu::BlendComponent::REPLACE }), write_mask: wgpu::ColorWrites::COLOR }),
                    Some(wgpu::ColorTargetState { format: gi::TARGETS[2], blend: None, write_mask: wgpu::ColorWrites::empty() }),
                ],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: pc,
        });
        let land_depth_pipeline = || gbuffer_pass("vs", "fs_land_depth", Some(wgpu::Face::Back), false, wgpu::CompareFunction::Greater);
        let land_lit_pipeline = || gbuffer_pass("vs", "fs", Some(wgpu::Face::Back), true, wgpu::CompareFunction::Equal);
        let cut_depth_pipeline = || gbuffer_pass("vs_cut", "fs_cut_depth", Some(wgpu::Face::Back), false, wgpu::CompareFunction::Greater);
        let cut_lit_pipeline = || gbuffer_pass("vs_cut", "fs_cut_lit", Some(wgpu::Face::Back), true, wgpu::CompareFunction::Equal);
        let fluff_depth_pipeline = || gbuffer_pass("vs_fluff", "fs_fluff_depth", Some(wgpu::Face::Back), false, wgpu::CompareFunction::Greater);
        let fluff_lit_pipeline = || gbuffer_pass("vs_fluff", "fs_fluff_lit", Some(wgpu::Face::Back), true, wgpu::CompareFunction::Equal);
        // still models: either way round (`fs_still` drops the face turned away); depth first, then lit where it is
        let still_depth_pipeline = || gbuffer_pass("vs_still", "fs_still_depth", None, false, wgpu::CompareFunction::Greater);
        let still_pipeline = || gbuffer_pass("vs_still", "fs_still", None, true, wgpu::CompareFunction::Equal);
        // the models (ADR 0047): into the G-buffer with the terrain; depth first, so `fs_model`'s light runs once a
        // pixel and not once a covered face (a machine's many boxes stack deep)
        let model_depth_pipeline = || gbuffer_pass("vs_model", "fs_model_depth", Some(wgpu::Face::Back), false, wgpu::CompareFunction::Greater);
        let model_pipeline = || gbuffer_pass("vs_model", "fs_model", Some(wgpu::Face::Back), true, wgpu::CompareFunction::Equal);
        let model_pipeline_one = || gbuffer_pipeline("vs_model", "fs_model", Some(wgpu::Face::Back));
        // the light texels (ADR 0433): the land's seen pixels ask for theirs, then each is lit once
        let land_request_pipeline = || gbuffer_pass("vs", "fs_land_request", Some(wgpu::Face::Back), false, wgpu::CompareFunction::Equal);
        let tl_pipeline = || device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("tl_light"),
            layout: Some(&layout),
            module: &shader,
            entry_point: Some("tl_light"),
            compilation_options: Default::default(),
            cache: pc,
        });
        // water: blended over the terrain, tested against its depth but not writing it, seen from both sides; `depth`
        // writes the depth alone
        let liquid = |vs, fs, cull, depth: bool, compare| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: if depth { wgpu::ColorWrites::empty() } else { wgpu::ColorWrites::ALL } })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(depth),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: pc,
            })
        };
        // the sky: after the land and the cutouts' depth, where none of them is (the cleared depth), writing no depth
        let sky_pipeline = || device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_sky"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sky"),
                targets: &gi::TARGETS.map(|f| Some(f.into())),
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Equal),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: pc,
        });
        use wgpu::CompareFunction::{Greater, GreaterEqual};
        let sea_pipeline = || liquid("vs_sea", "fs_water", None, false, Greater);
        let opaque_pipeline = || liquid("vs_opaque", "fs_opaque", None, true, Greater);
        // a glass wall shows its near face only: one pane's tint, not two
        let glass_pipeline = || liquid("vs", "fs_glass", Some(wgpu::Face::Back), false, Greater);
        // the ghosts of what is still to place ([draft]), cubes and models: the depth, then the colour where it is
        let ghost_cubes_depth = || liquid("vs_fx", "fs_ghost_depth", Some(wgpu::Face::Back), true, Greater);
        let ghost_cubes_lit = || liquid("vs_fx", "fs_ghost_cube", Some(wgpu::Face::Back), false, wgpu::CompareFunction::Equal);
        let ghost_models_depth = || liquid("vs_model", "fs_ghost_depth", Some(wgpu::Face::Back), true, Greater);
        let ghost_models_lit = || liquid("vs_model", "fs_ghost_model", Some(wgpu::Face::Back), false, wgpu::CompareFunction::Equal);
        // the depth alone of the sea, the water and the glass, for the gas behind them (gi.rs `veil`)
        let veil_pipelines = [("vs_sea", None), ("vs_water", None), ("vs", Some(wgpu::Face::Back))].map(|(vs, cull_mode)| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("veil"),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), buffers: &[], compilation_options: Default::default() },
                fragment: None,
                primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: pc,
            })
        });
        let overlay = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlay"),
            source: wgpu::ShaderSource::Wgsl(overlay_wgsl().into()),
        });
        let over_at = |label, vs, fs, buffer: wgpu::VertexBufferLayout, topology, writes: bool, compare| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &overlay, entry_point: Some(vs), buffers: &[Some(buffer)], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &overlay,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState { topology, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(writes),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: pc,
            })
        };
        // drawn over everything: no depth test, no depth write, blended
        let over = |label, vs, fs, buffer, topology| over_at(label, vs, fs, buffer, topology, false, wgpu::CompareFunction::Always);
        let ghost_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32, 2 => Unorm8x4];
        let ghost_pipeline = over(
            "ghost",
            "ghost_vs",
            "ghost_fs",
            wgpu::VertexBufferLayout { array_stride: 20, step_mode: wgpu::VertexStepMode::Vertex, attributes: &ghost_attrs },
            wgpu::PrimitiveTopology::LineList,
        );
        let gas_pipeline = over(
            "gas",
            "ghost_vs",
            "ghost_fs",
            wgpu::VertexBufferLayout { array_stride: 20, step_mode: wgpu::VertexStepMode::Vertex, attributes: &ghost_attrs },
            wgpu::PrimitiveTopology::TriangleList,
        );
        // (depth is reversed: less is farther)
        let mark_pipelines = [("mark_far_fs", false, wgpu::CompareFunction::Less), ("mark_fs", true, Greater), ("mark_fs", false, Greater)].map(|(fs, writes, compare)| {
            let layout = wgpu::VertexBufferLayout { array_stride: 20, step_mode: wgpu::VertexStepMode::Vertex, attributes: &ghost_attrs };
            over_at("marks", "ghost_vs", fs, layout, wgpu::PrimitiveTopology::TriangleList, writes, compare)
        });
        let ui_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Uint32];
        let ui_pipeline = over(
            "ui",
            "ui_vs",
            "ui_fs",
            wgpu::VertexBufferLayout { array_stride: 36, step_mode: wgpu::VertexStepMode::Instance, attributes: &ui_attrs },
            wgpu::PrimitiveTopology::TriangleList,
        );
        let ghost_buf = buf("ghost", (hud::GHOST_MAX * 20) as u64, U::VERTEX | U::COPY_DST);
        let gas_buf = std::cell::RefCell::new(buf("gas", 1 << 16, U::VERTEX | U::COPY_DST));
        let mark_bufs = ["marks", "mark shells"].map(|n| std::cell::RefCell::new(buf(n, 1 << 16, U::VERTEX | U::COPY_DST)));
        let ui_buf = std::cell::RefCell::new(buf("ui", 1 << 20, U::VERTEX | U::COPY_DST));
        let depth = depth_view(&device);
        // a timestamp between passes needs both features; without them no GPU times
        let ts = feats.contains(wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS).then(|| {
            let qs = device.create_query_set(&wgpu::QuerySetDescriptor {
                label: None,
                ty: wgpu::QueryType::Timestamp,
                count: (TS_RING * TS_N) as u32,
            });
            let resolve = buf("ts-resolve", (TS_RING * 256) as u64, U::QUERY_RESOLVE | U::COPY_SRC);
            let ring = (0..TS_RING).map(|_| (buf("ts-read", (TS_N * 8) as u64, U::MAP_READ | U::COPY_DST), Arc::new(AtomicBool::new(false)), false)).collect();
            (qs, resolve, ring)
        });
        // play keeps one for the bug report's screenshot (F9)
        let capture = (a.get("capture_ms", 0) > 0 || a.0.contains_key("shot") || ["play", "view"].contains(&a.s("run", "stand").as_str())).then(|| capture_buf(&device));
        let maker = crate::maker::Maker::new(&device);
        // the pipelines all at once: one by one a first start (no cache, or a shader changed) compiled for 142 s, 51 of
        // them the water's
        for (n, to) in PARTS.iter().zip([0, SIDE_BY_SIDE + 2 + IN_A_ROW]) {
            n.store(to, std::sync::atomic::Ordering::Relaxed);
        }
        let ([pipeline, shade_pipeline, sky_pipeline, fx_pipeline, land_depth_pipeline, land_lit_pipeline, cut_depth_pipeline, cut_lit_pipeline, fluff_depth_pipeline, fluff_lit_pipeline, still_depth_pipeline, still_pipeline, model_depth_pipeline, model_pipeline, land_request_pipeline, model_pipeline_one, sea_pipeline, opaque_pipeline, glass_pipeline, ghost_cubes_depth, ghost_cubes_lit, ghost_models_depth, ghost_models_lit], mut gi, tl_pipeline) = std::thread::scope(|s| {
            let gi = s.spawn(|| {
                part("the bounced light", || gi::Gi::new(
                    &maker,
                    &shader,
                    [
                        globals.as_entire_binding(),
                        quads.as_entire_binding(),
                        chunks.as_entire_binding(),
                        looks.as_entire_binding(),
                        rt.tlas.as_binding(),
                        lamps.as_entire_binding(),
                        lamp_cells.as_entire_binding(),
                        tex.as_entire_binding(),
                        wgpu::BindingResource::TextureView(&sky_view),
                        wgpu::BindingResource::Sampler(&sky_samp),
                        sfaces.as_entire_binding(),
                        spaint.as_entire_binding(),
                        wgpu::BindingResource::TextureView(&warp_view),
                        ecl_buf.as_entire_binding(),
                        wgpu::BindingResource::TextureView(&air.light),
                        wgpu::BindingResource::TextureView(&air.depth),
                        wgpu::BindingResource::TextureView(&cloud_noise),
                        sk_buf.as_entire_binding(),
                    ],
                    (&sky_view, &sky_samp, &cloud_noise),
                    &air,
                    format,
                    sw(),
                    sh(),
                    pc,
                    &bgl,
                ))
            });
            let tl = s.spawn(|| part("the light texels", tl_pipeline));
            (side_by_side::<_, { SIDE_BY_SIDE as usize }>([&pipeline, &shade_pipeline, &sky_pipeline, &fx_pipeline, &land_depth_pipeline, &land_lit_pipeline, &cut_depth_pipeline, &cut_lit_pipeline, &fluff_depth_pipeline, &fluff_lit_pipeline, &still_depth_pipeline, &still_pipeline, &model_depth_pipeline, &model_pipeline, &land_request_pipeline, &model_pipeline_one, &sea_pipeline, &opaque_pipeline, &glass_pipeline, &ghost_cubes_depth, &ghost_cubes_lit, &ghost_models_depth, &ghost_models_lit]), gi.join().expect("the bounce's pipelines"), tl.join().expect("the light texels' pipeline"))
        });
        // (after the sea's: the same fragment shader, from the cache)
        let water_pipeline = part("the water", || liquid("vs_water", "fs_water", None, false, GreaterEqual));
        let rocks = part("the rocks", || crate::rocks::RocksGpu::new(&device, &queue, pc));
        let up = part("the upscale", || crate::upscale::Upscale::new(&maker, format, pc));
        let fsr = Default::default();
        let dlss = crate::dlss::Kept::new(&adapter);
        gi.set_rebuild(&maker, &queue, &depth, up.as_ref(), &fsr, &dlss, pc);
        let sk_pipeline = part("the shadows", || device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("sk_trace"),
            layout: Some(&layout),
            module: &shader,
            entry_point: Some("sk_trace"),
            compilation_options: Default::default(),
            cache: pc,
        }));
        let sea_cull = part("the hidden sea", || crate::sea_cull::SeaCull::new(&device, &shader, &bgl, pc, &indirect, &depth));
        if let Some(p) = &pipes {
            p.save(making.elapsed());
        }
        let gpu = Gpu {
            fsr,
            dlss,
            maker,
            pipes: pipes.map(|p| p.cache),
            waves_tex,
            sea_blocks,
            grown: false,
            waves_view,
            warp_view,
            sky_tex,
            sky_view,
            sky_samp,
            cloud_noise,
            air,
            window,
            sky_pipeline,
            ts_period: queue.get_timestamp_period(),
            device,
            queue,
            surface,
            config,
            mailbox,
            pipeline,
            land_depth_pipeline,
            land_lit_pipeline,
            cut_depth_pipeline,
            cut_lit_pipeline,
            fluff_depth_pipeline,
            fluff_lit_pipeline,
            sea_pipeline,
            sea_cull,
            water_pipeline,
            opaque_pipeline,
            glass_pipeline,
            plan_pipelines: [[ghost_cubes_depth, ghost_cubes_lit], [ghost_models_depth, ghost_models_lit]],
            veil_pipelines,
            wquads,
            fx_buf,
            far_buf,
            ecl_buf,
            fx_pipeline,
            rocks,
            shade_pipeline,
            mquads,
            mpieces,
            bgl,
            still,
            still_depth_pipeline,
            still_pipeline,
            model_depth_pipeline,
            model_pipeline,
            model_pipeline_one,
            ghost_pipeline,
            ghost_buf,
            gas_pipeline,
            gas_buf,
            mark_pipelines,
            mark_bufs,
            ui_pipeline,
            ui_buf,
            globe_buf,
            bind,
            globals,
            quads,
            chunks,
            lamps,
            lamp_cells,
            sk_buf,
            sk_asks,
            sk_args,
            sk_pipeline,
            tl_h,
            tl_idx,
            tl_ent,
            land_request_pipeline,
            tl_pipeline,
            sfaces,
            spaint,
            indirect,
            quad_index,
            depth,
            up,
            shader: shader.clone(),
            looks: looks.clone(),
            tex,
            tex_rx,
            sway_view,
            sway_samp,
            sway: sway_globals(sway_wind.as_ref()),
            sway_field: sway_wind.map(|w| w.field),
            sway_rx,
            ts,
            capture,
            adapter_name: info.name.clone(),
            backend: format!("{:?}", info.backend),
        };
        (gpu, rt, gi)
    }

    /// Swaps in the sway watcher's newest field, if it sent one: true when the wind map is new and the terrain's
    /// bind group must be made again (`rebind`). Under the frame's budget: one texture upload of the field's size
    /// (1 MB for `wind gusts`, its texels made on the watcher), only when its map changed.
    pub(crate) fn take_sway(&mut self) -> bool {
        let Some(got) = self.sway_rx.try_iter().last() else { return false };
        let new = match (&got, &self.sway_field) {
            (Some(w), Some(was)) => !Arc::ptr_eq(&w.field, was),
            (None, None) => false,
            _ => true,
        };
        self.sway = sway_globals(got.as_ref());
        if new {
            self.sway_view = sway_view(&self.device, &self.queue, got.as_ref());
            self.sway_field = got.map(|w| w.field);
        }
        new
    }

    /// Swaps in the watcher's newest textures, if it sent any: the layers, the looks, the hotbar's colours.
    pub(crate) fn take_textures(&self) {
        let Some(set) = self.tex_rx.try_iter().last() else { return };
        let (placed, layers, refused) = place(rows_of(set), TEX_LAYERS);
        for (id, season) in refused {
            let name = &engine::blocks::BLOCKS.get(id).unwrap().name;
            // a season's paint refused leaves that season the base's paint
            let season = engine::blocks::ROW.iter().position(|r| *r == season).filter(|_| season != 0).map_or(String::new(), |k| format!(" in {}", engine::blocks::SEASONS[k]));
            eprintln!("[technoape] textures: {name}{season} refused, more than {TEX_LAYERS} faces and variants in all");
        }
        if !layers.is_empty() {
            self.queue.write_buffer(&self.tex, 0, bytemuck::cast_slice(&layers));
        }
        let mut shown = vec![None; 4 * IDS];
        // per look row as `looks_of` takes them: a season's own paint, else the base's
        for r in 0..4 {
            for ((id, season), p, _) in placed.iter().filter(|((_, q), _, _)| *q == r || *q == 0) {
                let d = engine::blocks::BLOCKS.get(*id).unwrap();
                let at = r * IDS + *id as usize;
                if p.colour().is_some() && (*season == r || shown[at].is_none()) {
                    let side = engine::blocks::BLOCKS.get(d.side).map_or(d.colour, |s| s.tone(r).colour);
                    shown[at] = Some([p.faces[0].as_ref().map_or(d.tone(r).colour, |f| f.mean), p.faces[1].as_ref().map_or(side, |f| f.mean)]);
                }
            }
        }
        // (tools/reload_check.py reads this line)
        let blocks = placed.iter().filter(|((_, q), _, _)| *q == 0).count();
        eprintln!("[technoape] textures: {blocks} blocks painted, {} season looks, {} layers", placed.len() - blocks, layers.len());
        self.queue.write_buffer(&self.looks, 0, bytemuck::cast_slice(&looks_of(&placed)));
        *SHOWN.write().unwrap() = shown;
        // a fine face (ADR 0090): its first 32 x 32 variant (four quarters) halved to 16 x 16 (ADR 0113)
        let first = |f: &Option<engine::textures::Face>| f.as_ref().and_then(|f| match (f.fine, f.variants.len()) { (true, 4..) => Some(halve(&f.variants[..4])), (true, _) => None, _ => f.variants.first().copied() });
        *PAINTING.write().unwrap() = placed.iter().filter(|((_, q), _, _)| *q == 0).map(|((id, _), p, _)| (*id, [first(&p.faces[0]), first(&p.faces[1])])).collect();
        PAINT_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// A cutout block's fluff drawn so while a Studio slider is dragged (the view's `fluff`): its four look rows'
    /// fluff and light words written over. Nothing keeps it: the next `looks_of` (a texture or row reload, as the
    /// let-go slider's save is) writes the row's own numbers back.
    pub(crate) fn set_fluff(&self, id: u16, f: engine::blocks::Fluff) {
        for (at, words) in fluff_words(id, f) {
            self.queue.write_buffer(&self.looks, at, bytemuck::cast_slice(&words));
        }
    }

    pub(crate) fn upload(&self, off: u32, q: &[[u32; 2]]) {
        self.queue.write_buffer(&self.quads, off as u64 * 8, bytemuck::cast_slice(q));
    }
}

#[cfg(test)]
mod watch_tests {
    /// A change to one of `also` (the effects or sounds file a model's states are checked against) reads the
    /// folder again, its files untouched.
    #[test]
    fn a_change_to_a_file_also_watched_reads_the_folder_again() {
        let d = std::env::temp_dir().join(format!("technoape-watch-also-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("models")).unwrap();
        std::fs::write(d.join("models/m.toml"), "x").unwrap();
        std::fs::write(d.join("effects.toml"), "before").unwrap();
        let fx = d.join("effects.toml");
        let rx = super::watch("watch test", d.join("models"), vec![fx.clone()], move |_| (std::fs::read_to_string(&fx).unwrap_or_default(), true));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), "before");
        std::fs::write(d.join("effects.toml"), "after, longer").unwrap();
        let again = rx.recv_timeout(std::time::Duration::from_secs(5));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(again.as_deref(), Ok("after, longer"), "the folder was not read again");
    }
}

#[cfg(test)]
mod look_tests {
    use super::IDS;
    use engine::blocks::BLOCKS;

    /// Ids past 255 (12 bits): block 300's look rows are its own in every season, at season * IDS + 300, its side
    /// block (4095, near the top) in its own word and a joining block flagged; the shader reads them with the
    /// same layout the engine packs (`quad_id`, `id_bits`, `IDS` in shader_vertex.wgsl as in engine mesh.rs and
    /// blocks.rs; fx.rs `block_bits` as shader_sky_fx.wgsl `fx_id` reads it).
    #[test]
    fn a_block_past_255_has_its_own_look_rows_and_the_shader_reads_ids_as_the_engine_packs_them() {
        let reg = engine::blocks::Registry::parse("[[block]]
id = 0
name = \"air\"
solid = false
            [[block]]
id = 300
name = \"high\"
hardness = 1
joins = true
side = \"top\"
colour = [0.1, 0.2, 0.3]
[block.winter]
colour = [0.9, 0.8, 0.7]
            [[block]]
id = 4095
name = \"top\"
hardness = 1
colour = [0.5, 0.5, 0.5]
").unwrap();
        let t = super::looks_in(&reg, &[]);
        assert_eq!(t.len(), 4 * IDS);
        let high = reg.get(300).unwrap();
        for s in 0..4 {
            let row = t[s * IDS + 300];
            assert_eq!([row[0], row[1], row[2]], high.tone(s).colour.map(f32::to_bits), "season {s}");
            assert_eq!((row[18], row[3] >> 27 & 1, row[7] >> 8 & 1), (4095, 1, 1), "season {s}: its side, joins, seasons");
        }
        assert_eq!(t[3 * IDS + 300][0], 0.9f32.to_bits(), "winter's own colour");
        assert_eq!((t[4095][0], t[4095][3] >> 27 & 1, t[44][18]), (0.5f32.to_bits(), 0, 44), "the top id; a row with none is its own side");
        // the shader's helpers are the engine's, letter for letter
        let src = include_str!("shader_vertex.wgsl");
        assert!(src.contains(&format!("const IDS: u32 = {IDS}u;")), "shader_vertex.wgsl IDS");
        assert!(src.contains("fn quad_id(mat: u32) -> u32 { return (mat & 255u) | ((mat >> 8u) & 0xf00u); }"));
        assert!(src.contains("fn id_bits(id: u32) -> u32 { return (id & 255u) | ((id >> 8u) << 16u); }"));
        assert!(src.contains("var<storage, read> looks: array<Look, 16384>;") && 4 * IDS == 16384);
        assert!(include_str!("shader_sky_fx.wgsl").contains("fn fx_id(info: u32) -> u32 { return (info & 255u) | ((info >> 12u) & 0xf00u); }"));
        // and what those lines compute, on the CPU: every id through a quad's word and a particle's
        let wgsl_quad_id = |mat: u32| (mat & 255) | ((mat >> 8) & 0xf00);
        let wgsl_fx_id = |info: u32| (info & 255) | ((info >> 12) & 0xf00);
        for id in 0..IDS as u16 {
            let hi = engine::mesh::id_bits(id);
            assert_eq!((wgsl_quad_id(hi | 0xfff0_ff00), (id as u32 & 255) | (id as u32 >> 8) << 16), (id as u32, hi), "{id}");
            assert_eq!(wgsl_fx_id(crate::fx::block_bits(id) | !crate::fx::BLOCK_BITS), id as u32, "{id}: a particle's");
        }
    }

    /// A laid log (2026-12-06) is drawn from its upright log's paintings and pattern, and says its axis (bits 28-29:
    /// 1 along i, 2 along j, 0 upright), by which shader.wgsl `texel_a` turns them: rings on its two ends, bark along it.
    #[test]
    fn a_laid_log_takes_its_logs_painting_and_tells_its_axis() {
        let set = engine::textures::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/textures")), &BLOCKS);
        let (placed, _, _) = super::place(super::rows_of(set), super::TEX_LAYERS);
        let t = super::looks_of(&placed);
        let laid: Vec<_> = BLOCKS.placeable().filter(|d| d.lays).collect();
        assert_eq!(laid.len(), 12, "six logs, two axes");
        for d in laid {
            let (row, log) = (t[d.id as usize], t[d.drops.unwrap() as usize]);
            assert!(log[13] >> 15 & 1 == 1 && log[13] >> 31 == 1, "{}: its log has a painted top and side", d.name);
            assert_eq!((row[13], row[14], row[15], row[3] & 255), (log[13], log[14], log[15], log[3] & 255), "{}: the log's paintings, colour and pattern", d.name);
            assert_eq!((row[3] >> 28, log[3] >> 28), (d.turn as u32 + 1, 0), "{}: its axis", d.name);
        }
    }

    /// The Studio's fluff sliders (the view's `fluff`): the words written over the looks buffer land on the block's
    /// fluff and light in every season and nowhere else; with the row's own numbers they change nothing.
    #[test]
    fn a_dragged_fluff_lands_on_the_blocks_look_in_every_season() {
        let shrub = BLOCKS.id("shrub");
        let own = BLOCKS.get(shrub).unwrap().fluff.unwrap();
        let t = super::looks_of(&[]);
        let write = |f| {
            let mut words: Vec<u32> = t.iter().flatten().copied().collect();
            for (at, w) in super::fluff_words(shrub, f) {
                words[at as usize / 4..at as usize / 4 + 2].copy_from_slice(&w);
            }
            words
        };
        let flat: Vec<u32> = t.iter().flatten().copied().collect();
        assert!(write(own) == flat, "the row's own fluff is what looks_of wrote");
        let f = engine::blocks::Fluff { size: 2.5, push: 0.5, droop: 0.25, long: 2.0, dense: 0.5, light: 0.25 };
        let w = write(f);
        let changed: Vec<usize> = (0..w.len()).filter(|i| w[*i] != flat[*i]).collect();
        let expect: Vec<usize> = (0..4).flat_map(|s| [(s * IDS + shrub as usize) * 20 + 16, (s * IDS + shrub as usize) * 20 + 17]).collect();
        assert_eq!(changed, expect, "shrub's fluff and light words in the four seasons");
    }

    /// ADR 0061: four rows a block, the row's own (summer) first, then spring, autumn, winter; a block without
    /// seasons is the same row four times with nothing over its size's 8 bits, so the shader leaves it alone.
    #[test]
    fn the_look_table_has_a_row_a_season() {
        let t = super::looks_of(&[]);
        assert_eq!(t.len(), 4 * IDS);
        for d in BLOCKS.placeable() {
            let id = d.id as usize;
            for s in 0..4 {
                let (row, tone) = (t[s * IDS + id], d.tone(s));
                assert_eq!([row[0], row[1], row[2]], tone.colour.map(f32::to_bits), "{} season {s}", d.name);
                assert_eq!((row[7] & 255, row[7] >> 8 & 1), (d.size as u32, d.seasons.is_some() as u32), "{}", d.name);
                if d.seasons.is_none() {
                    assert_eq!((row, row[7] >> 8), (t[id], 0), "{} has one look", d.name);
                }
            }
        }
        assert_eq!(["magma", "stone"].map(|n| t[BLOCKS.id(n) as usize][18] >> 16), [1, 0], "hot ground is marked over its side's id");
        let leaves = BLOCKS.get(BLOCKS.id("broadleaf leaves")).unwrap();
        assert_eq!(t[leaves.id as usize][7] >> 16, engine::sky::stagger_units(3.0, engine::sky::YEAR), "3 days of 13.5 a season");
        assert_ne!(t[2 * IDS + leaves.id as usize][..3], t[leaves.id as usize][..3], "autumn is not summer");
        // far colour: row k's last word is the k-th cutout block, row 256 + k's the k-th block a far cell is mixed with
        let (cut, mix): (Vec<u16>, Vec<u16>) = (BLOCKS.cutouts().collect(), engine::biomes::ROWS.far_patches());
        assert!(!cut.is_empty() && !mix.is_empty());
        assert_eq!(t[256][19], 0, "place 0 is no block: a far joining block's bits 24-27 read as one");
        for s in 0..4 {
            assert!(cut.iter().enumerate().all(|(k, &id)| t[s * IDS + k + 1][19] == id as u32), "leaves, season {s}");
            assert!(mix.iter().enumerate().all(|(k, &id)| t[s * IDS + k + 257][19] == id as u32), "patches, season {s}");
        }
    }
}

#[cfg(test)]
mod sea_grid_tests {
    use super::*;

    /// A sea quad's word as the mesher packs it: w and h cells (1..32) at bits 18 and 23.
    fn quad(w: u32, h: u32) -> [u32; 2] {
        [(w - 1) << 18 | (h - 1) << 23, 0]
    }

    #[test]
    fn a_meshs_largest_quad_from_any_quad_on() {
        let q = [quad(32, 1), quad(3, 9), quad(2, 2), quad(5, 1), quad(1, 1)];
        let runs = sea_runs(&q);
        for (from, big) in [(0, 32), (1, 9), (2, 5), (3, 5), (4, 1), (5, 1)] {
            assert_eq!(sea_big(&runs, from), big, "from quad {from}");
        }
        assert_eq!(runs.len(), 4, "only where the largest grows: {runs:?}");
        assert_eq!(sea_big(&sea_runs(&[]), 0), 1);
    }

    /// The heights a mesh's water is hidden by (`sea_cull.rs`): each kind's as vs_sea lays it, from any quad on.
    #[test]
    fn a_meshs_water_lies_in_its_span() {
        let of = |kind: u32, z: u32, level: u32| [[kind << 28 | z << 12, level]];
        for (q, span) in [
            (of(0, 7, 0), [6, 7]),
            (of(5, 0, 9 * 4096 + 1), [9, 10]),
            (of(5, 0, 1 << 30 | 9 * 4096), [9, 9]),
            (of(5, 0, -4097i32 as u32), [-2, -1]),
            (of(12, 0, 3 * 4096 + 5), [3, 4]),
            (of(12, 0, 1 << 30 | 2 << 24 | 3 * 4096 + 5), [3, 4]),
            (of(12, 0, 2 << 24 | (-4097i32 as u32 & 0xff_ffff)), [-2, -1]),
            (of(13, 5, 0), [3, 7]),
        ] {
            assert_eq!(sea_span(&sea_runs(&q), 0), span, "{q:x?}");
        }
        let two = sea_runs(&[of(0, 30, 0)[0], of(0, 7, 0)[0]]);
        assert_eq!((sea_span(&two, 0), sea_span(&two, 1)), ([6, 30], [6, 7]));
        assert_eq!(sea_span(&[], 0), [0, 33], "not known: all of the chunk");
    }

    #[test]
    fn a_near_level_0_chunk_draws_the_rows_its_quads_reach() {
        for big in 1..=32u32 {
            let rows = sea_pieces(0, SEA_SUB, 0, big);
            // vs_sea: a piece is at (piece % n, piece / n), kept under the quad's own w and h (at most `big`)
            assert!((0..SEA_SUB * SEA_SUB).filter(|p| p % SEA_SUB < big && p / SEA_SUB < big).all(|p| p < rows), "big {big}");
            assert_eq!(sea_pieces(0, SEA_SUB, 1, big), 64, "a coarser level's quads take all");
            assert_eq!(sea_pieces(64, 4, 0, big), 16, "so does a far grid");
        }
        assert_eq!(sea_pieces(0, SEA_SUB, 0, 1), 8);
    }

    #[test]
    fn near_seas_keep_every_piece_far_ones_only_what_hides_the_sag() {
        let px = 70f64.to_radians() / 1080.0;
        for level in 0..8u8 {
            assert_eq!(sea_grid(0.0, px, 3600.0, level, 32), (0, SEA_SUB), "round the camera");
            assert_eq!(sea_grid(2000.0, px, 3600.0, level, 32), (0, SEA_SUB), "where a wave shows");
        }
        let mut coarse = false;
        for dist in [8000.0f32, 20_000.0, 60_000.0, 300_000.0] {
            for r in [3600.0, 400.0, 7200.0] {
                for level in 0..10u8 {
                    for big in [1u32, 3, 8, 17, 32] {
                        let (start, n) = sea_grid(dist, px, r, level, big);
                        // the encoding: 64 + (log2 B * 4 + log2 n) * 64, B the largest quad's cells to a power of two
                        let b2 = big.next_power_of_two();
                        assert!([1, 2, 4, 8].contains(&n));
                        assert_eq!(start, 64 + (b2.trailing_zeros() * 4 + n.trailing_zeros()) * 64);
                        let sag = |n: u32| (b2 as f64 * (1u64 << level) as f64 / n as f64).powi(2) / (8.0 * r) / dist as f64 / px;
                        assert!(n == SEA_SUB || sag(n) <= 0.25, "a piece's sag under a quarter pixel: {dist} {r} {level} {big}");
                        assert!(n == 1 || sag(n / 2) > 0.25, "no finer than that: {dist} {r} {level} {big}");
                        coarse |= n < SEA_SUB;
                    }
                }
            }
        }
        assert!(coarse, "some far chunk drawn coarser");
        // every grid in the stride, the chunk's own instances
        assert!(64 + 24 * 64 <= SEA_STRIDE && (MAX_CHUNKS as u64) * SEA_STRIDE as u64 <= u32::MAX as u64 + 1);
        let s = include_str!("shader_water.wgsl").replace("\r\n", "\n");
        assert!(s.contains("const SEA_STRIDE: u32 = 2048u;"), "vs_sea reads the same stride");
        assert!(s.contains("let grid = (local - 64u) / 64u;") && s.contains("n = 1u << (grid % 4u);") && s.contains("big = 1u << (grid / 4u);"), "vs_sea's grids");
    }
}

#[cfg(test)]
mod eclipse_cost {
    use super::*;

    /// `eclipse_masks` with 23, 256 and (a frame holds at most `MAX_BODIES` slots) 1024 bodies asked of it: printed,
    /// for `docs/perf-debt.md`.
    #[test]
    #[ignore = "measures: eclipse_masks at 23 and 256 slots (1024 bodies fill only the 256 slots)"]
    fn eclipse_masks_cost_at_many_bodies() {
        for n in [23usize, 256, 1024] {
            let mut g: Globals = bytemuck::Zeroable::zeroed();
            g.moon_col[3] = 1.0;
            g.sun_pos = [-1.0e8, 0.0, 0.0, 7.0e5];
            for (i, b) in g.bodies.iter_mut().enumerate().take(n) {
                // spread over a ring and a few shells, so the tests do not all exit at once
                let a = i as f32 * 2.399_963;
                b.ctr = [a.cos() * (2.0e4 + i as f32 * 300.0), a.sin() * (2.0e4 + i as f32 * 300.0), (i % 7) as f32 * 1000.0, 1000.0];
            }
            let reps = 20;
            let t = std::time::Instant::now();
            let mut m = [[0u32; 8]; 2];
            for _ in 0..reps {
                m = eclipse_masks(std::hint::black_box(&g));
            }
            let set: u32 = m.iter().flatten().map(|w| w.count_ones()).sum();
            println!("eclipse_masks, {n} bodies ({} slots in use, {set} bits set): {:.3} ms", n.min(MAX_BODIES), t.elapsed().as_secs_f64() / reps as f64 * 1e3);
        }
    }
}
