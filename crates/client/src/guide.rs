//! The guide screen (ADR 0239): a guide of `data/guides/` (engine `guides.rs`) played as a small diorama, its
//! blocks built up step by step, a line of text a step, callouts at cells. The diorama is drawn here on the CPU
//! into a picture as sharp as the window, orthographic, from the blocks' paintings and the models' meshed quads
//! (`models::Loaded`), z-buffered, by threads of its own; the GPU only lays it into the panel (`Stage`). The list of every guide stands at its left (ADR 0453). Held over a thing in the inventory or looked at, the guide key opens that thing's guide.
use crate::app::App;
use crate::hud;
use crate::menu::Menu;
use crate::settings;
use engine::blocks::BLOCKS;
use engine::guides::{Guide, Guides, Scene, GROUPS, WATER};
use glam::{Mat4, Vec3};
use std::time::Instant;

/// Seconds the key is held before a guide opens.
pub const HOLD: f32 = 0.5;
/// Threads a picture is drawn by, a band of its rows each.
const BANDS: usize = 4;
/// Pictures a second of a diorama where something moves; a still one is kept as it was drawn.
const RATE: f32 = 24.0;
const MARGIN: f32 = 24.0;
const PAD: f32 = 16.0;
const TITLE_H: f32 = 48.0;
/// The most lines a step's text takes.
const TEXT_LINES: usize = 4;
const FOOT_H: f32 = 12.0 + 8.0 + 14.0 + TEXT_LINES as f32 * hud::LINE + 10.0 + BUTTON_H + PAD;
const BUTTON_H: f32 = 30.0;
/// The list at the left: its width, a guide's row and a group's head.
const LIST_W: f32 = 274.0;
const ROW_H: f32 = 28.0;
const HEAD_H: f32 = 30.0;
/// Characters a line of a callout, so a long one does not cover the diorama.
const CALL_COLS: usize = 20;
/// Where the light comes from (not turning with the camera, so a turn shows the shading move).
const LIGHT: Vec3 = Vec3::new(0.45, 0.85, 0.3);
const GOLD: [f32; 4] = [1.0, 0.82, 0.35, 1.0];
const WHITE: [f32; 4] = [0.95, 0.96, 0.97, 1.0];
const DIM: [f32; 4] = [0.58, 0.66, 0.74, 1.0];
/// The buttons under the text: what a click does (`guide_act`) and its words.
const BUTTONS: [(&str, &str); 4] = [("back", "< Back"), ("pause", "Pause"), ("next", "Next >"), ("again", "Replay")];

/// The guides, the one open and the key held.
pub struct State {
    pub guides: std::sync::Arc<Guides>,
    pub open: Option<Open>,
    /// While the guide key is held outside a guide: since when it has been over the thing it is over now, and that
    /// thing (the hold starts again when the thing changes).
    pub hold: Option<(Instant, Option<String>)>,
    /// The item or block under the pointer in the inventory this frame (`inv_draw` sets it).
    pub hovered: std::cell::Cell<Option<u16>>,
    /// The guide opened last, which the list opens on.
    pub last: usize,
    /// How far the list is scrolled, UI pixels.
    pub scroll: f32,
    /// What is typed in the list's search: only the guides it finds are listed.
    pub find: String,
    /// The diorama's picture, drawn off the frame thread.
    pub pic: std::cell::RefCell<Pic>,
}

/// What a picture is drawn from: the guide, its step, the moment, the clock, the camera, the size, the season (`guide_draw`).
pub(crate) type Key = [u32; 10];

/// The diorama's picture as drawn last, the one being drawn (by threads: tens of milliseconds at a large window), the models
/// both are of, and its place on the GPU.
#[derive(Default)]
pub struct Pic {
    shown: Option<(Key, Canvas)>,
    work: Option<(Key, std::sync::mpsc::Receiver<Canvas>)>,
    pub(crate) models: std::sync::Arc<Vec<crate::models::Loaded>>,
    of: Option<usize>,
    /// Where it lies this frame: after how many of the UI's rects, and its box in parts of the window. None: no guide is open.
    pub place: Option<(usize, [f32; 4])>,
    /// `shown` is not on the GPU yet.
    fresh: bool,
    stage: Option<Stage>,
    /// Kept for the session: compiled once, at the first picture, not at every size and opening.
    pipeline: Option<wgpu::RenderPipeline>,
}

impl Pic {
    /// Asks for the picture of `key`, and takes the one asked for last when it is done; until then the last of the same guide and
    /// size is shown.
    pub(crate) fn ask(&mut self, key: Key, draw: impl FnOnce(&[crate::models::Loaded]) -> Canvas + Send + 'static) {
        match self.work.as_ref().map(|w| w.1.try_recv()) {
            Some(Ok(c)) => (self.shown, self.fresh) = (self.work.take().map(|w| (w.0, c)), true),
            // (a thread that died leaves the last picture; the next change asks again)
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => self.work = None,
            _ => {}
        }
        if self.shown.as_ref().is_some_and(|s| (s.0[0], s.0[7], s.0[8]) != (key[0], key[7], key[8])) {
            self.shown = None;
        }
        if self.work.is_none() && self.shown.as_ref().is_none_or(|s| s.0 != key) {
            let (tx, rx) = std::sync::mpsc::channel();
            let models = self.models.clone();
            if std::thread::Builder::new().name("guide".into()).spawn(move || drop(tx.send(draw(&models)))).is_ok() {
                self.work = Some((key, rx));
            }
        }
    }

    /// Lets go of the picture and its models.
    pub(crate) fn clear(&mut self) {
        *self = Pic { pipeline: self.pipeline.take(), ..Default::default() };
    }

    /// Puts a new picture on the GPU; `format` is the window's.
    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) {
        let (true, Some(_), Some((_, c))) = (self.fresh, self.place, &self.shown) else { return };
        if c.w == 0 || c.h == 0 {
            return;
        }
        let size = wgpu::Extent3d { width: c.w as u32, height: c.h as u32, depth_or_array_layers: 1 };
        if self.stage.as_ref().is_none_or(|s| s.tex.size() != size) {
            self.stage = Some(Stage::new(device, self.pipeline.get_or_insert_with(|| pipeline(device, format)), size));
        }
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * c.w as u32), rows_per_image: None };
        queue.write_texture(self.stage.as_ref().unwrap().tex.as_image_copy(), bytemuck::cast_slice(&c.px), layout, size);
        self.fresh = false;
    }

    /// Draws it into its place in a window of `w` x `h`.
    pub fn draw(&self, rp: &mut wgpu::RenderPass, w: f32, h: f32) {
        let (Some((_, b)), Some(s), Some(_), false) = (self.place, &self.stage, &self.shown, self.fresh) else { return };
        rp.set_viewport((b[0] * w).round(), (b[1] * h).round(), s.tex.width() as f32, s.tex.height() as f32, 0.0, 1.0);
        let Some(p) = &self.pipeline else { return };
        rp.set_pipeline(p);
        rp.set_bind_group(0, &s.bind, &[]);
        rp.draw(0..3, 0..1);
        rp.set_viewport(0.0, 0.0, w, h, 0.0, 1.0);
    }
}

/// The GPU's side of the picture: a texture of it and what lays that, pixel on pixel, over the panel.
struct Stage {
    tex: wgpu::Texture,
    bind: wgpu::BindGroup,
}

fn pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("guide"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("guide"),
        layout: None,
        vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        // (the UI's pass has the depth bound: neither read nor written)
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

impl Stage {
    fn new(device: &wgpu::Device, pipeline: &wgpu::RenderPipeline, size: wgpu::Extent3d) -> Stage {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("guide"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("guide"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())) }],
        });
        Stage { tex, bind }
    }
}

const SHADER: &str = "
@group(0) @binding(0) var pic: texture_2d<f32>;
struct V { @builtin(position) at: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return V(vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), uv);
}
@fragment fn fs(v: V) -> @location(0) vec4f {
    return textureLoad(pic, vec2u(v.uv * vec2f(textureDimensions(pic))), 0);
}
";

impl Default for State {
    fn default() -> State {
        let (guides, errs) = Guides::load(std::path::Path::new("data/guides"), &BLOCKS);
        for e in errs {
            eprintln!("guide refused: {e}");
        }
        State { guides: guides.into(), open: None, hold: None, hovered: Default::default(), last: 0, scroll: 0.0, find: String::new(), pic: Default::default() }
    }
}

pub struct Open {
    pub guide: usize,
    pub step: usize,
    pub t: f32,
    pub paused: bool,
    /// The camera's turn about the diorama's up and its height, degrees; its zoom.
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub drag: Option<(f32, f32)>,
    /// The menu it opened from, where Esc goes back to.
    pub back: Option<Menu>,
    last: Instant,
    /// The time the scene plays at, for the highlights' pulse and the fire.
    clock: f32,
}

/// The orthographic camera: (x px, y px, depth) of a point; `mid` at the picture's middle.
#[derive(Clone, Copy, Debug)]
pub struct Cam {
    pub r: Vec3,
    pub u: Vec3,
    pub e: Vec3,
    pub mid: Vec3,
    pub scale: f32,
    pub w: usize,
    pub h: usize,
}

impl Cam {
    pub fn new(yaw: f32, pitch: f32, mid: Vec3, scale: f32, w: usize, h: usize) -> Cam {
        let (y, p) = (yaw.to_radians(), pitch.to_radians());
        let e = Vec3::new(p.cos() * y.sin(), p.sin(), p.cos() * y.cos());
        let r = Vec3::Y.cross(e).normalize();
        Cam { r, u: e.cross(r), e, mid, scale, w, h }
    }
    /// Picture pixels right and down from the corner, and depth (smaller nearer).
    pub fn project(&self, p: Vec3) -> Vec3 {
        let d = p - self.mid;
        Vec3::new(self.w as f32 / 2.0 + d.dot(self.r) * self.scale, self.h as f32 / 2.0 - d.dot(self.u) * self.scale, -d.dot(self.e))
    }
}

/// The picture: a colour a pixel (alpha 0 empty) and its depth.
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    /// The picture's row its first one is (a band of it).
    top: usize,
    pub px: Vec<[u8; 4]>,
    pub(crate) z: Vec<f32>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, top: 0, px: vec![[0; 4]; w * h], z: vec![f32::INFINITY; w * h] }
    }

    /// How light a face with normal `n` is.
    pub(crate) fn shade(n: Vec3) -> f32 {
        0.55 + 0.45 * n.dot(LIGHT.normalize()).max(0.0)
    }

    /// The parallelogram from `o` along `eu` and `ev` (s and t from 0 to 1), each pixel coloured `tex(s, t)` (None
    /// a hole) shaded by its normal `n`. Every pixel whose middle is within half a pixel of it is drawn, so a quad
    /// of a model's pixel, about a picture pixel, leaves no gaps.
    pub fn quad(&mut self, cam: &Cam, o: Vec3, eu: Vec3, ev: Vec3, n: Vec3, tex: &dyn Fn(f32, f32) -> Option<[u8; 3]>) {
        let p0 = cam.project(o);
        let (e1, e2) = (cam.project(o + eu) - p0, cam.project(o + ev) - p0);
        let det = e1.x * e2.y - e2.x * e1.y;
        if det.abs() < 1e-6 {
            return;
        }
        let n = if n.dot(cam.e) < 0.0 { -n } else { n };
        let shade = Canvas::shade(n);
        // a quad under two pixels across is widened by three quarters of a pixel, about half a pixel's diagonal (a model's pixel); a larger one is not, so a
        // face does not bleed over its neighbour's edge
        let (l1, l2) = (e1.truncate().length().max(1e-3), e2.truncate().length().max(1e-3));
        let (es, et) = (if l1 < 2.0 { 0.75 / l1 } else { 0.0 }, if l2 < 2.0 { 0.75 / l2 } else { 0.0 });
        let xs = [p0.x, p0.x + e1.x, p0.x + e2.x, p0.x + e1.x + e2.x];
        let ys = [p0.y, p0.y + e1.y, p0.y + e2.y, p0.y + e1.y + e2.y];
        let lo = |v: [f32; 4]| (v.iter().copied().fold(f32::MAX, f32::min).floor() - 1.0).max(0.0) as usize;
        let hi = |v: [f32; 4], m: usize| ((v.iter().copied().fold(f32::MIN, f32::max).ceil() + 1.0).max(0.0) as usize).min(m);
        for y in lo(ys).max(self.top)..hi(ys, self.top + self.h) {
            for x in lo(xs)..hi(xs, self.w) {
                let (qx, qy) = (x as f32 + 0.5 - p0.x, y as f32 + 0.5 - p0.y);
                let s = (qx * e2.y - e2.x * qy) / det;
                let t = (e1.x * qy - qx * e1.y) / det;
                if s < -es || s > 1.0 + es || t < -et || t > 1.0 + et {
                    continue;
                }
                let (s, t) = (s.clamp(0.0, 0.9999), t.clamp(0.0, 0.9999));
                let z = p0.z + s * e1.z + t * e2.z;
                let k = (y - self.top) * self.w + x;
                if z >= self.z[k] {
                    continue;
                }
                let Some(c) = tex(s, t) else { continue };
                self.z[k] = z;
                self.px[k] = [(c[0] as f32 * shade).min(255.0) as u8, (c[1] as f32 * shade).min(255.0) as u8, (c[2] as f32 * shade).min(255.0) as u8, 255];
            }
        }
    }

    /// Darkens the pixels within `wide` of an edge in depth, on its nearer side, so each block stands out from what is behind it.
    pub(crate) fn outline(&mut self, wide: usize) {
        let z = &self.z;
        for y in 0..self.h {
            for x in 0..self.w {
                let k = y * self.w + x;
                if self.px[k][3] == 0 {
                    continue;
                }
                let far = |on: bool, n: usize| on && z[n] > z[k] + 0.3;
                let edge = (1..=wide).any(|d| far(x >= d, k.wrapping_sub(d)) || far(x + d < self.w, k + d) || far(y >= d, k.wrapping_sub(d * self.w)) || far(y + d < self.h, k + d * self.w));
                if edge {
                    for c in &mut self.px[k][..3] {
                        *c = (*c as f32 * 0.45) as u8;
                    }
                }
            }
        }
    }

    /// A square of `size` picture pixels about point `p`, depth-tested (an ember of a fire, a mark's line).
    fn dot(&mut self, cam: &Cam, p: Vec3, size: usize, c: [u8; 4]) {
        let q = cam.project(p);
        let half = (size / 2) as isize;
        for y in (q.y as isize - half)..(q.y as isize - half + size as isize) {
            for x in (q.x as isize - half)..(q.x as isize - half + size as isize) {
                if x < 0 || y < self.top as isize || x as usize >= self.w || y as usize >= self.top + self.h {
                    continue;
                }
                let k = (y as usize - self.top) * self.w + x as usize;
                if q.z < self.z[k] {
                    (self.px[k], self.z[k]) = (c, q.z);
                }
            }
        }
    }

    /// The edges of the box from `lo` to `hi`, gold, `size` pixels wide, where nothing stands before them: what a step points at.
    fn mark(&mut self, cam: &Cam, [lo, hi]: [Vec3; 2], size: usize) {
        let (o, l) = (lo - 0.03, hi - lo + 0.06);
        for a in 0..3 {
            for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let (mut from, mut along) = (o, Vec3::ZERO);
                from[(a + 1) % 3] += u * l[(a + 1) % 3];
                from[(a + 2) % 3] += v * l[(a + 2) % 3];
                along[a] = l[a];
                let n = (l[a] * cam.scale) as usize;
                for i in 0..=n {
                    self.dot(cam, from + along * (i as f32 / n.max(1) as f32), size, [255, 209, 90, 255]);
                }
            }
        }
    }
}

/// The diorama's picture, `w` x `h` and drawn by `BANDS` threads: the scene, its outlines `line` pixels wide, the marks of the cells
/// the step points at.
fn picture(cam: &Cam, g: &Guide, scene: &Scene, marks: &[[i32; 3]], clock: f32, looks: &Looks, line: usize) -> Canvas {
    let mut all = shot(cam, g.floor.map(|f| (f, g.size)), scene, clock, looks, line);
    all.outline(line);
    for &m in marks {
        all.mark(cam, boxed(scene, m, looks), line + 1);
    }
    all
}

/// What `cam` sees of `scene`, on a floor of a block and a size if one is given, drawn by `BANDS` threads (the ship's drawing too, shipcheck.rs).
pub(crate) fn shot(cam: &Cam, floor: Option<(u16, [i32; 3])>, scene: &Scene, clock: f32, looks: &Looks, line: usize) -> Canvas {
    let (w, h) = (cam.w, cam.h);
    let rows = h.div_ceil(BANDS).max(1);
    let mut all = Canvas::new(w, h);
    std::thread::scope(|s| {
        let bands: Vec<_> = (0..h).step_by(rows).map(|top| {
            s.spawn(move || {
                let mut c = Canvas { top, ..Canvas::new(w, rows.min(h - top)) };
                draw(&mut c, cam, floor, scene, clock, looks, line);
                c
            })
        }).collect();
        for b in bands {
            let Ok(b) = b.join() else { continue };
            all.px[b.top * w..(b.top + b.h) * w].copy_from_slice(&b.px);
            all.z[b.top * w..(b.top + b.h) * w].copy_from_slice(&b.z);
        }
    });
    all
}

/// A cube's six faces: normal, corner, width edge, height edge (seen from outside, height down a side).
const FACES: [([f32; 3], [f32; 3], [f32; 3], [f32; 3]); 6] = [
    ([1.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.0, 0.0, -1.0], [0.0, -1.0, 0.0]),
    ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
    ([0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
    ([0.0, 0.0, 1.0], [0.0, 1.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
    ([0.0, 0.0, -1.0], [1.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
];

/// A model's quads at rest in its cell's metres: (corner, width edge, height edge, normal, colour), from what
/// `Loaded::new` meshed (the quads `vs_model` draws); made once a model (0.18 ms for the crucible's 5,896).
/// Each quad: corner, edges, normal, colour, and the side it waits for (`Loaded::links`, 0 always drawn).
pub fn model_quads(m: &crate::models::Loaded) -> &[(Vec3, Vec3, Vec3, Vec3, [u8; 3], u16)] {
    m.rest.get_or_init(|| posed_quads(m, None, 0.0, false))
}

/// `model_quads` at `t` seconds into its clip `clip`, its `models::FIRE` with them while it burns.
pub(crate) fn posed_quads(m: &crate::models::Loaded, clip: Option<&str>, t: f32, fire: bool) -> Vec<(Vec3, Vec3, Vec3, Vec3, [u8; 3], u16)> {
    let rest = m.model.pose(clip, t);
    let mut out = Vec::new();
    for (k, qs) in m.quads.iter().enumerate() {
        let part = if k < rest.len() { k } else { m.boxes[k - rest.len()].0 };
        if !fire && m.model.parts[part].name == crate::models::FIRE {
            continue;
        }
        let f: Mat4 = if k < rest.len() { rest[k] } else { rest[m.boxes[k - rest.len()].0] * m.boxes[k - rest.len()].1 };
        let side = m.links.get(k).copied().unwrap_or(0);
        for q in qs {
            let mut at = Vec3::new((q[0] & 63) as f32, (q[0] >> 6 & 63) as f32, (q[0] >> 12 & 63) as f32);
            let dir = (q[0] >> 18 & 7) as usize;
            let a = dir / 2;
            if dir.is_multiple_of(2) {
                at[a] += 1.0;
            }
            let (mut eu, mut ev, mut n) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
            eu[(a + 1) % 3] = (q[1] & 63) as f32;
            ev[(a + 2) % 3] = (q[1] >> 6 & 63) as f32;
            n[a] = 1.0;
            let c = q[2].to_le_bytes();
            out.push((f.transform_point3(at), f.transform_vector3(eu), f.transform_vector3(ev), f.transform_vector3(n).normalize_or_zero(), [c[0], c[1], c[2]], side));
        }
    }
    out
}

/// What a cell looks like to the drawing: its block's paintings and tones, or its model's quads.
pub struct Looks<'a> {
    /// The models loaded with something to draw.
    pub models: Vec<&'a crate::models::Loaded>,
    pub season: (f64, f64),
}

impl Looks<'_> {
    /// The model block `id` is drawn by, if one is here.
    fn model(&self, id: u16) -> Option<&crate::models::Loaded> {
        let n = BLOCKS.get(id)?.model.as_deref()?;
        self.models.iter().find(|m| m.name == n).copied()
    }

    /// How high over its cell's floor block `id` reaches as it is drawn, m.
    pub(crate) fn top(&self, id: u16) -> f32 {
        self.model(id).map_or(1.0, |m| m.bounds[1].y)
    }
}

/// The diorama as `scene` holds it into `c`: its floor, its cells (a model's cell its model), a model in a state
/// playing that state's clip at clock `clock`, and embers of `line` pixels over a fire.
fn draw(c: &mut Canvas, cam: &Cam, floor: Option<(u16, [i32; 3])>, scene: &Scene, clock: f32, looks: &Looks, line: usize) {
    let mut cells: Vec<([i32; 3], u16, f32)> = scene.cells.iter().map(|(k, v)| (*k, v.0, v.1)).collect();
    if let Some((f, size)) = floor {
        for x in 0..size[0] {
            for z in 0..size[2] {
                cells.push(([x, -1, z], f, 1.0));
            }
        }
    }
    let model_of = |id: u16| looks.model(id);
    // a cell hides its neighbour's face when it is a whole opaque cube in its place
    let solid: std::collections::HashSet<[i32; 3]> = cells.iter().filter(|&&(_, id, f)| f >= 1.0 && id != WATER && BLOCKS.opaque(id) && model_of(id).is_none()).map(|c| c.0).collect();
    let whole = |k: [i32; 3]| solid.contains(&k);
    let wet: std::collections::HashSet<[i32; 3]> = cells.iter().filter(|&&(_, id, f)| f >= 1.0 && id == WATER).map(|c| c.0).collect();
    for &(cell, id, fallen) in &cells {
        let lift = (1.0 - fallen) * (1.0 - fallen) * 1.2;
        let base = Vec3::new(cell[0] as f32, cell[1] as f32 + lift, cell[2] as f32);
        let tint = |c: [u8; 3], warm: f32| c.map(|v| v as f32).zip3([warm * 60.0, warm * 25.0, 0.0]).map(|(v, w)| (v + w).min(255.0) as u8);
        if id == WATER {
            water(c, cam, cell, base, fallen, clock, &whole, &wet, &tint);
            continue;
        }
        let Some(d) = BLOCKS.get(id) else { continue };
        if let Some(m) = model_of(id) {
            let state = scene.states.get(&cell).and_then(|n| m.life.states.iter().find(|s| s.name == *n));
            // (a fire is what gives light of itself in that state: a crusher works by a furnace's row too)
            let fire = state.is_some_and(|s| s.light.is_some());
            let warm = if fire { 0.5 + 0.5 * (clock * 11.0).sin().abs() } else { 0.0 };
            // turned with its row, and its connected looks by the diorama's cells beside it (the diorama's x is the
            // grid's j and its z the grid's i, as a cell's axes are)
            let turn = crate::models::turned(engine::links::turn(id, |s| beside(scene, cell, s)));
            let joined = joined_in(scene, cell, id);
            // (all of them, two-sided: a model's turned parts and its quads under a pixel, widened, make a cull by
            // the normal change pixels; the review of 2026-11-28)
            let clip = state.and_then(|s| s.clip.as_deref());
            let moving = (clip.is_some() || fire).then(|| posed_quads(m, clip, clock, fire));
            for &(o, eu, ev, n, col, side) in moving.as_deref().unwrap_or_else(|| model_quads(m)) {
                if crate::models::shows(side, joined) {
                    c.quad(cam, base + turn.transform_point3(o), turn.transform_vector3(eu), turn.transform_vector3(ev), turn.transform_vector3(n), &|_, _| Some(tint(col, warm)));
                }
            }
            if fire {
                embers(c, cam, base + Vec3::new(0.5, m.bounds[1].y.max(0.3), 0.5), clock, line);
            }
            continue;
        }
        let (top, side, _) = crate::gpu::shown(d, looks.season);
        let paint = crate::gpu::painting(d);
        for (k, (n, o, eu, ev)) in FACES.iter().enumerate() {
            let step = [n[0] as i32, n[1] as i32, n[2] as i32];
            if fallen >= 1.0 && whole([cell[0] + step[0], cell[1] + step[1], cell[2] + step[2]]) {
                continue;
            }
            let (pic, tone) = if k == 2 { (paint[0].as_ref(), top) } else { (paint[1].as_ref(), side) };
            // a face turned away is hidden by the cube's own near faces, unless a cutout's holes show it
            if Vec3::from(*n).dot(cam.e) <= 0.0 && !paint.iter().flatten().any(|p| p.iter().any(|q| q[3] == 0)) {
                continue;
            }
            let tex = |s: f32, t: f32| -> Option<[u8; 3]> {
                let (i, j) = ((s * 16.0) as usize, (t * 16.0) as usize);
                match pic {
                    Some(p) => {
                        let q = p[j * 16 + i];
                        (q[3] != 0).then(|| tint([q[0], q[1], q[2]], 0.0))
                    }
                    None => {
                        let h = ((i * 7 + j * 13 + k * 5) % 5) as f32 * 0.04 + 0.9;
                        Some(tint(tone.map(|v| (v * h * 255.0).min(255.0) as u8), 0.0))
                    }
                }
            };
            c.quad(cam, base + Vec3::from(*o), Vec3::from(*eu), Vec3::from(*ev), Vec3::from(*n), &tex);
        }
    }
}

/// The surface of a guide's water cell, under its top as a pond's is; it ripples with `clock`.
const WATER_TOP: f32 = 0.85;

/// A water cell at `cell` (drawn from `base`): its surface, unless water lies over it, and its sides where neither
/// water nor a whole cube is beside it; blue, a ripple's light crossing the surface, the sides darker.
#[allow(clippy::too_many_arguments)]
fn water(c: &mut Canvas, cam: &Cam, cell: [i32; 3], base: Vec3, fallen: f32, clock: f32, whole: &dyn Fn([i32; 3]) -> bool, wet: &std::collections::HashSet<[i32; 3]>, tint: &dyn Fn([u8; 3], f32) -> [u8; 3]) {
    let held = fallen >= 1.0;
    let beside = |n: [f32; 3]| [cell[0] + n[0] as i32, cell[1] + n[1] as i32, cell[2] + n[2] as i32];
    // under water or a whole cube it fills its cell, so no gap shows under what lies on it
    let full = wet.contains(&beside([0.0, 1.0, 0.0])) || whole(beside([0.0, 1.0, 0.0]));
    let top = if full { 1.0 } else { WATER_TOP };
    for (k, (n, o, eu, ev)) in FACES.iter().enumerate() {
        let next = beside(*n);
        if held && (wet.contains(&next) || whole(next)) {
            continue;
        }
        if Vec3::from(*n).dot(cam.e) <= 0.0 {
            continue;
        }
        // squash the cube's faces to the surface's height (a face from y 0 to 1 becomes 0 to top)
        let sq = |v: [f32; 3]| Vec3::new(v[0], v[1] * top, v[2]);
        let (wx, wz) = (cell[0] as f32, cell[2] as f32);
        let shade = if k == 2 { 1.0 } else { 0.75 };
        let tex = |s: f32, t: f32| -> Option<[u8; 3]> {
            let (i, j) = ((s * 16.0).floor() / 16.0, (t * 16.0).floor() / 16.0);
            let ripple = if k == 2 { (((wx + i) * 5.0 + clock * 2.0).sin() + ((wz + j) * 4.0 - clock * 1.6).sin()) * 0.5 } else { 0.0 };
            let glint = (ripple - 0.6).max(0.0) * 2.5;
            let col = [40.0 + 150.0 * glint, 105.0 + 110.0 * glint, 190.0 + 50.0 * glint].map(|v| (v * shade).min(255.0) as u8);
            Some(tint(col, 0.0))
        };
        c.quad(cam, base + sq(*o), sq(*eu), sq(*ev), Vec3::from(*n), &tex);
    }
}

/// The block a grid step `s` from diorama cell `cell`.
fn beside(scene: &Scene, cell: [i32; 3], s: glam::IVec3) -> u16 {
    scene.cells.get(&[cell[0] + s.y, cell[1] + s.z, cell[2] + s.x]).map_or(engine::blocks::AIR, |c| c.0)
}

/// The sides (bits of `models::LINKS`) of block `id`'s model in diorama cell `cell` joined to the cells beside it
/// (`engine::links::linked`); the diorama's x is the grid's j and its z the grid's i, as a cell's axes are.
fn joined_in(scene: &Scene, cell: [i32; 3], id: u16) -> u8 {
    crate::models::joined_sides(id, |s| beside(scene, cell, s))
}

trait Zip3 {
    fn zip3(self, o: [f32; 3]) -> [(f32, f32); 3];
}
impl Zip3 for [f32; 3] {
    fn zip3(self, o: [f32; 3]) -> [(f32, f32); 3] {
        [(self[0], o[0]), (self[1], o[1]), (self[2], o[2])]
    }
}

/// A fire's embers rising over `at`: yellow low, red higher, grey smoke at the top.
fn embers(c: &mut Canvas, cam: &Cam, at: Vec3, clock: f32, line: usize) {
    for i in 0..10 {
        let k = i as f32;
        let f = (clock * 0.7 + k / 10.0).fract();
        let p = at + Vec3::new((k * 2.4).sin() * 0.18 * (1.0 - f), f * 1.1, (k * 1.7).cos() * 0.18 * (1.0 - f));
        let col = match f {
            f if f < 0.3 => [255, 214, 90, 255],
            f if f < 0.6 => [240, 110, 40, 255],
            _ => [120, 116, 112, 255],
        };
        c.dot(cam, p, if f < 0.6 { 2 * line } else { 3 * line }, col);
    }
}

/// The box of what stands in `cell` of `scene`, a model's as large as the model at rest is; the whole cell when it is empty.
fn boxed(scene: &Scene, cell: [i32; 3], looks: &Looks) -> [Vec3; 2] {
    let at = Vec3::from(cell.map(|v| v as f32));
    let of = scene.cells.get(&cell).and_then(|c| Some((c.0, looks.model(c.0)?)));
    let Some((id, m)) = of else { return [at, at + 1.0] };
    let turn = crate::models::turned(engine::links::turn(id, |s| beside(scene, cell, s)));
    let (a, b) = (turn.transform_point3(m.bounds[0]), turn.transform_point3(m.bounds[1]));
    [at + a.min(b), at + a.max(b)]
}

/// Picture pixels a metre that fit `g` seen from `pitch` degrees into `w` x `h` with a margin, whichever way it is turned (so a
/// turn does not zoom), and the point its middle is then at: about its upright middle line, by how far off it each thing stands
/// and how high.
fn fit(g: &Guide, pitch: f32, w: f32, h: f32, looks: &Looks) -> (f32, Vec3) {
    let (sin, cos) = pitch.to_radians().sin_cos();
    let mid = Vec3::new(g.size[0] as f32, 0.0, g.size[2] as f32) / 2.0;
    let floor = mid.length();
    // (up the picture from the middle line's foot, metres)
    let (mut up, down) = (floor * sin, -floor * sin - cos);
    for &(c, id) in g.steps.iter().flat_map(|s| &s.changes).filter(|c| c.1 != engine::blocks::AIR) {
        let off = Vec3::new(c[0] as f32 + 0.5, 0.0, c[2] as f32 + 0.5).distance(mid) + 0.5;
        up = up.max((c[1] as f32 + looks.model(id).map_or(1.0, |m| m.bounds[1].y)) * cos + off * sin);
    }
    (0.92 * (w / (2.0 * floor)).min(h / (up - down)), mid.with_y((up + down) / 2.0 / cos))
}

/// Where the guide screen's parts lie, UI pixels: the panel, the list of guides at its left, the diorama's picture, the text's top and columns, the steps' marks, `BUTTONS`' boxes and the cross.
pub struct Layout {
    pub panel: [f32; 4],
    pub list: [f32; 4],
    pub find: [f32; 4],
    pub pic: [f32; 4],
    pub text: (f32, f32, usize),
    pub marks: Vec<[f32; 4]>,
    pub buttons: [[f32; 4]; 4],
    pub close: [f32; 4],
}

pub fn layout(lw: f32, lh: f32, steps: usize) -> Layout {
    let (w, h) = ((lw - 2.0 * MARGIN).min(1320.0), (lh - 2.0 * MARGIN).min(820.0));
    let (x, y) = (((lw - w) / 2.0).floor(), ((lh - h) / 2.0).floor());
    let (sx, sw) = (x + LIST_W + PAD, w - LIST_W - 2.0 * PAD);
    let ph = h - TITLE_H - FOOT_H;
    // under the picture: the steps as one bar, the text, the buttons
    let my = y + TITLE_H + ph + 12.0;
    let (n, gap) = (steps.max(1) as f32, 4.0);
    let mw = (sw - gap * (n - 1.0)) / n;
    let marks = (0..steps).map(|k| [sx + k as f32 * (mw + gap), my, mw, 8.0]).collect();
    let by = y + h - PAD - BUTTON_H;
    let mut bx = sx;
    let buttons = BUTTONS.map(|(_, words)| {
        let b = [bx, by, hud::text_width(words) + 24.0, BUTTON_H];
        bx += b[2] + 8.0;
        b
    });
    Layout {
        panel: [x, y, w, h],
        find: [x + 132.0, y + 10.0, LIST_W - 140.0, 28.0],
        list: [x + 8.0, y + TITLE_H, LIST_W - 8.0, h - TITLE_H - PAD],
        pic: [sx, y + TITLE_H, sw, ph],
        text: (sx, my + 22.0, (sw / (hud::ADV * hud::PX)) as usize),
        marks,
        buttons,
        close: [x + w - PAD - 26.0, y + 12.0, 26.0, 26.0],
    }
}

fn inside(b: [f32; 4], p: (f32, f32)) -> bool {
    p.0 >= b[0] && p.0 < b[0] + b[2] && p.1 >= b[1] && p.1 < b[1] + b[3]
}

/// A line of the list: a group's head, or a guide (its place in `Guides`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row {
    Head(usize),
    Guide(usize),
}

/// The list's lines, unscrolled: each one's top and height in the list, and how tall they all are. Those of the guides whose title, or
/// a thing they are about, has `find` in its name.
pub fn rows(guides: &Guides, find: &str) -> (Vec<(f32, f32, Row)>, f32) {
    let find = find.trim().to_lowercase();
    let has = |s: &str| s.to_lowercase().contains(&find);
    let (mut out, mut y, mut group) = (Vec::new(), 0.0, None);
    for (k, g) in guides.0.iter().enumerate().filter(|(_, g)| has(&g.title) || g.of.iter().any(|n| has(n))) {
        if group != Some(g.group) {
            group = Some(g.group);
            out.push((y, HEAD_H, Row::Head(g.group)));
            y += HEAD_H;
        }
        out.push((y, ROW_H, Row::Guide(k)));
        y += ROW_H;
    }
    (out, y)
}

/// Where callouts' boxes of `sizes` go for their `anchors`, in a stage `b`: each at the side of `about` (the diorama's middle
/// and half its width) its anchor is on, `GAP` off it, down that side in the anchors' order, none over another.
pub fn beside_it(anchors: &[(f32, f32)], sizes: &[(f32, f32)], b: [f32; 4], about: (f32, f32)) -> Vec<(f32, f32)> {
    const GAP: f32 = 28.0;
    let mut out = vec![(0.0, 0.0); anchors.len()];
    let mut order: Vec<usize> = (0..anchors.len()).collect();
    order.sort_by(|&i, &j| anchors[i].1.total_cmp(&anchors[j].1));
    for right in [false, true] {
        let side: Vec<usize> = order.iter().copied().filter(|&i| (anchors[i].0 >= about.0) == right).collect();
        let mut y = b[1] + 8.0;
        for &i in &side {
            let x = if right { about.0 + about.1 + GAP } else { about.0 - about.1 - GAP - sizes[i].0 };
            out[i] = (x.min(b[0] + b[2] - sizes[i].0 - 8.0).max(b[0] + 8.0), y.max(anchors[i].1 - sizes[i].1 - 12.0));
            y = out[i].1 + sizes[i].1 + 8.0;
        }
        // (what ran out at the foot pushes those over it up)
        let mut end = b[1] + b[3] - 8.0;
        for &i in side.iter().rev() {
            out[i].1 = out[i].1.min(end - sizes[i].1);
            end = out[i].1 - 8.0;
        }
    }
    out
}

/// A button: its words in a box, brighter under the pointer, gold when `on`, faint when it does nothing now.
fn button(p: &mut hud::Paint, b: [f32; 4], words: &str, lit: bool, on: bool, dead: bool) {
    let edge = if on { GOLD } else { hud::CYAN };
    let a = if dead { 0.12 } else if lit { 0.95 } else { 0.4 };
    hud::cut(p, b[0], b[1], b[2], b[3], [edge[0], edge[1], edge[2], a]);
    hud::cut(p, b[0] + 1.0, b[1] + 1.0, b[2] - 2.0, b[3] - 2.0, [0.05, 0.08, 0.12, 1.0]);
    if lit && !dead {
        hud::cut(p, b[0] + 1.0, b[1] + 1.0, b[2] - 2.0, b[3] - 2.0, [edge[0], edge[1], edge[2], 0.16]);
    }
    p.text(b[0] + (b[2] - hud::text_width(words)) / 2.0 + 1.0, b[1] + (b[3] - 8.0 * hud::PX) / 2.0, words, if dead { [0.4, 0.45, 0.5, 1.0] } else { WHITE });
}

/// `text` with each `{act}` the key bound to that action now (its first key; "?" for no such action).
pub fn keyed(text: &str, s: &settings::Settings) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}') else { break };
        out.push_str(&rest[..a]);
        let name = &rest[a + 1..a + b];
        let key = settings::ACTS.iter().position(|d| d.key == name).map(|k| s.binds[k].iter().flatten().next().map_or("-".to_string(), |b| b.label()));
        out.push_str(&key.unwrap_or_else(|| "?".into()));
        rest = &rest[a + b + 1..];
    }
    out + rest
}

/// Whether the list's row at `top`, `h` high, is whole in the list scrolled by `scroll`: nothing clips at its ends, so else it is left out.
fn row_shown(l: &Layout, scroll: f32, top: f32, h: f32) -> bool {
    top - scroll >= -0.5 && top + h - scroll <= l.list[3] + 0.5
}

impl App {
    /// What is marked in the search `q` while it takes the keys (the journal's, the guides').
    pub(crate) fn search_marks(&self, q: &str) -> Option<hud::Marks> {
        let blink = (self.start.elapsed().as_millis() / 500).is_multiple_of(2);
        (self.search_on && !self.texting()).then(|| self.field.marks(q, blink))
    }

    /// Enter in the journal's or the guides' search: the first it found opens.
    pub(crate) fn find_first(&mut self) {
        self.search_on = false;
        if self.menu == Some(Menu::Prints) {
            self.prints_enter();
        } else if self.menu == Some(Menu::Book) {
            if let Some(&k) = self.book.found().first() {
                self.book.find.clear();
                self.book_go(k);
            }
        } else if !self.guide.find.is_empty() {
            let first = rows(&self.guide.guides, &self.guide.find).0.into_iter().find_map(|r| if let Row::Guide(k) = r.2 { Some(k) } else { None });
            if let Some(k) = first {
                let name = self.guide.guides.0[k].name.clone();
                self.guide_open(&name);
            }
        }
    }

    /// The guide key went down or up (ADR 0239): in a guide it closes it; elsewhere holding it opens one.
    pub(crate) fn guide_key(&mut self, down: bool) {
        if down && self.menu == Some(Menu::Guide) {
            return self.guide_close();
        }
        // (a tap shows or folds the keys of the craft one is at the controls of, or of the blueprint in hand)
        if self.menu.is_none() {
            self.keys_shown.key(down, Instant::now());
        }
        self.guide.hold = down.then(|| (Instant::now(), self.guide_target()));
    }

    /// The thing whose guide the held key would open: the item under the pointer in the inventory, the block
    /// looked at in the world.
    pub(crate) fn guide_target(&self) -> Option<String> {
        match self.menu {
            Some(Menu::Inventory) => self.guide.hovered.get().map(|id| engine::items::ITEMS.name(id).to_string()),
            // a pick-up looked at: its item's guide
            None if self.sensed.looked.as_ref()?.item.is_some() => self.sensed.looked.as_ref()?.item.map(|i| engine::items::ITEMS.name(i).to_string()),
            None => match self.sensed.looked.as_ref()?.what {
                // (a machine's formed piece, a turned twin, by the block it was placed as)
                engine::edit::Look::Block(hit) => BLOCKS.get(self.world.block(hit)).map(|d| d.drops.and_then(|m| BLOCKS.get(m)).filter(|_| self.guide.guides.of(&d.name).is_none()).unwrap_or(d).name.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// How far the key's hold is (0..1) while the thing under it has a guide.
    pub(crate) fn guide_holding(&self) -> Option<f32> {
        let (since, on) = self.guide.hold.as_ref()?;
        // (in the world, over nothing with a guide of its own, it opens the list)
        if self.menu.is_some() || !self.spawned {
            self.guide.guides.of(on.as_deref()?)?;
        }
        let since = since.elapsed().as_secs_f32();
        Some((since / HOLD).min(1.0))
    }

    /// A frame: a hold come to its end opens its guide; the open guide's time moves on, a step to the next at its
    /// end (the last holds at its end).
    pub(crate) fn guide_update(&mut self) {
        // a key let go where it was not seen (a menu, the chat, another window) holds nothing
        if !matches!(self.menu, None | Some(Menu::Inventory)) || self.typing.is_some() {
            self.guide.hold = None;
        }
        if self.guide.hold.is_some() {
            let target = self.guide_target();
            if self.guide.hold.as_ref().is_some_and(|h| h.1 != target) {
                self.guide.hold = Some((Instant::now(), target));
            }
        }
        if self.guide_holding().is_some_and(|f| f >= 1.0) {
            self.guide.hold = None;
            let target = self.guide_target();
            let name = target.as_ref().and_then(|t| self.guide.guides.of(t).map(|g| g.name.clone()));
            // (looked at in the world, a thing with no guide opens its page of the journal)
            let page = target.filter(|_| name.is_none() && self.menu.is_none()).and_then(|t| engine::items::ITEMS.named(&t)).and_then(crate::book::entry_of);
            match page {
                Some(k) => {
                    self.set_menu(Some(Menu::Book));
                    self.book.drag = None;
                    self.book_go(k);
                }
                None => self.guide_open(&name.unwrap_or_default()),
            }
        }
        if self.guide.open.is_none() {
            return;
        }
        // (a window made larger holds more of the list)
        let most = (rows(&self.guide.guides, &self.guide.find).1 - self.guide_layout().list[3]).max(0.0);
        self.guide.scroll = self.guide.scroll.min(most);
        let Some(o) = self.guide.open.as_mut() else { return };
        let g = &self.guide.guides.0[o.guide];
        let dt = o.last.elapsed().as_secs_f32().min(0.1);
        o.last = Instant::now();
        o.clock += dt;
        if !o.paused {
            o.t += dt;
            if o.t > g.steps[o.step].length && o.step + 1 < g.steps.len() {
                (o.step, o.t) = (o.step + 1, 0.0);
            }
        }
    }

    /// Opens the guide named `name` over the world or the inventory; "" the one opened last (the first at first).
    pub(crate) fn guide_open(&mut self, name: &str) {
        let named = self.guide.guides.0.iter().position(|g| g.name.eq_ignore_ascii_case(name));
        let Some(k) = named.or((name.is_empty() && !self.guide.guides.0.is_empty()).then_some(self.guide.last)) else {
            let all: Vec<&str> = self.guide.guides.0.iter().map(|g| g.name.as_str()).collect();
            return self.note(format!("No guide '{name}'. Guides: {}", all.join(", ")));
        };
        // (one guide opened from another's list goes back where the first came from)
        let back = match &self.guide.open {
            Some(o) if self.menu == Some(Menu::Guide) => o.back,
            _ => self.menu.filter(|m| matches!(m, Menu::Inventory | Menu::Book)),
        };
        if self.menu.is_some() && back.is_none() && self.menu != Some(Menu::Guide) {
            eprintln!("[technoape] guide {name}: not over {:?}", self.menu);
            return;
        }
        self.guide.open = Some(Open { guide: k, step: 0, t: 0.0, paused: false, yaw: 35.0, pitch: 32.0, zoom: 1.0, drag: None, back, last: Instant::now(), clock: 0.0 });
        self.guide.last = k;
        self.set_menu(Some(Menu::Guide));
        // its row in sight (one opened by its own thing, not found by what was typed: the search is over)
        let l = self.guide_layout();
        if !rows(&self.guide.guides, &self.guide.find).0.iter().any(|r| r.2 == Row::Guide(k)) {
            self.guide.find.clear();
        }
        if let Some(&(y, h, _)) = rows(&self.guide.guides, &self.guide.find).0.iter().find(|r| r.2 == Row::Guide(k)) {
            self.guide.scroll = self.guide.scroll.min(y - HEAD_H).max(y + h - l.list[3]).max(0.0);
        }
    }

    fn guide_layout(&self) -> Layout {
        let (lw, lh) = self.ui_size();
        layout(lw, lh, self.guide.open.as_ref().map_or(0, |o| self.guide.guides.0[o.guide].steps.len()))
    }

    /// The list's line under `at`.
    fn guide_row(&self, l: &Layout, at: (f32, f32)) -> Option<usize> {
        if !inside(l.list, at) {
            return None;
        }
        let y = at.1 - l.list[1] + self.guide.scroll;
        rows(&self.guide.guides, &self.guide.find).0.into_iter().find_map(|(top, h, r)| match r {
            // (only a row that is drawn: whole in the list)
            Row::Guide(k) if y >= top && y < top + h && row_shown(l, self.guide.scroll, top, h) => Some(k),
            _ => None,
        })
    }

    /// The wheel in the guide: over the list it scrolls it, else it zooms.
    pub(crate) fn guide_wheel(&mut self, d: i32) {
        let l = self.guide_layout();
        if inside(l.list, self.pointer) {
            let most = (rows(&self.guide.guides, &self.guide.find).1 - l.list[3]).max(0.0);
            self.guide.scroll = (self.guide.scroll + d as f32 * 2.0 * ROW_H).clamp(0.0, most);
        } else {
            self.guide_act(if d < 0 { "zoom:1.15" } else { "zoom:0.87" });
        }
    }

    pub(crate) fn guide_close(&mut self) {
        let back = self.guide.open.take().and_then(|o| o.back);
        self.guide.pic.borrow_mut().clear();
        if self.menu == Some(Menu::Guide) {
            self.set_menu(back);
        }
    }

    /// A step on (`d` 1) or back (-1), from its start.
    pub(crate) fn guide_step(&mut self, d: i32) {
        let n = self.guide.open.as_ref().map_or(0, |o| self.guide.guides.0[o.guide].steps.len());
        if let Some(o) = self.guide.open.as_mut() {
            o.step = (o.step as i32 + d).clamp(0, n as i32 - 1) as usize;
            (o.t, o.paused) = (0.0, false);
        }
    }

    /// The guide's acts (by key, click or `acts=`): next, back, pause, again, turn:<deg>, zoom:<x>.
    pub(crate) fn guide_act(&mut self, a: &str) {
        match a {
            "next" => self.guide_step(1),
            "back" => self.guide_step(-1),
            "again" => {
                if let Some(o) = self.guide.open.as_mut() {
                    (o.step, o.t, o.paused) = (0, 0.0, false);
                }
            }
            "pause" => {
                if let Some(o) = self.guide.open.as_mut() {
                    o.paused = !o.paused;
                }
            }
            "close" => self.guide_close(),
            a if a.starts_with("turn:") || a.starts_with("zoom:") => {
                let (Some(o), Ok(v)) = (self.guide.open.as_mut(), a[5..].parse::<f32>()) else { return };
                if a.starts_with("turn:") {
                    o.yaw += v;
                } else {
                    o.zoom = (o.zoom * v).clamp(0.4, 4.0);
                }
            }
            name => self.guide_open(name),
        }
    }

    /// A click in the guide: a row of the list opens that guide, a button does its work, a step's mark goes to it, the
    /// picture starts a turn.
    pub(crate) fn guide_click(&mut self) {
        let (l, at) = (self.guide_layout(), self.pointer);
        if inside(l.close, at) {
            return self.guide_close();
        }
        self.search_on = inside(l.find, at);
        if self.search_on {
            return;
        }
        if let Some(k) = self.guide_row(&l, at) {
            let name = self.guide.guides.0[k].name.clone();
            return self.guide_open(&name);
        }
        if let Some(k) = l.buttons.iter().position(|&b| inside(b, at)) {
            return self.guide_act(BUTTONS[k].0);
        }
        let Some(o) = self.guide.open.as_mut() else { return };
        // (a mark is thin: it takes the click a little over and under it too)
        if let Some(k) = l.marks.iter().position(|b| inside([b[0], b[1] - 8.0, b[2] + 4.0, b[3] + 14.0], at)) {
            (o.step, o.t, o.paused) = (k, 0.0, false);
        } else if inside(l.pic, at) {
            o.drag = Some(at);
        }
    }

    /// The pointer moved: a drag turns the camera.
    pub(crate) fn guide_move(&mut self, p: (f32, f32)) {
        if let Some(o) = self.guide.open.as_mut() {
            if let Some(from) = o.drag {
                o.yaw -= (p.0 - from.0) * 0.4;
                o.pitch = (o.pitch + (p.1 - from.1) * 0.4).clamp(5.0, 85.0);
                o.drag = Some(p);
            }
        }
    }

    /// The guide screen, a frame: the panel, the list, the diorama, the callouts, the steps' bar, the text, the buttons.
    pub(crate) fn guide_draw(&self, p: &mut hud::Paint, season: (f64, f64)) {
        let Some(o) = self.guide.open.as_ref() else { return };
        let g = &self.guide.guides.0[o.guide];
        let step = &g.steps[o.step];
        let l = self.guide_layout();
        let [x, y, w, h] = l.panel;
        p.rect(0.0, 0.0, p.w, p.h, [0.0, 0.01, 0.02, 0.45], 0);
        hud::glass(p, x, y, w, h);
        hud::cut(p, x, y, w, h, [0.03, 0.05, 0.08, 0.75]);
        self.guide_list(p, &l, o.guide, season);
        // the head: the guide's name, the cross
        let [px, py, sw, sh] = l.pic;
        p.text_px(px, y + 12.0, &g.title, WHITE, hud::PX * 1.5);
        button(p, l.close, "x", inside(l.close, self.pointer), false, false);
        // the stage: a soft light in its middle, darker to the foot
        for k in 0..16 {
            let f = k as f32 / 15.0;
            let c = 1.0 - (f - 0.45).abs();
            p.rect(px, py + sh * k as f32 / 16.0, sw, sh / 16.0, [0.05 + 0.06 * c, 0.08 + 0.09 * c, 0.12 + 0.13 * c, 1.0], 0);
        }
        let mut pic = self.guide.pic.borrow_mut();
        // its models kept by the pictures' thread: copied once a guide, and again when one has come in since
        let used: std::collections::HashSet<&str> = g.steps.iter().flat_map(|s| &s.changes).filter_map(|c| BLOCKS.get(c.1)?.model.as_deref()).collect();
        let looks = Looks { models: self.models.list.iter().map(|m| &m.0).filter(|m| used.contains(m.name.as_str()) && self.models.has(&m.name)).collect(), season };
        if pic.of != Some(o.guide) || pic.models.len() != looks.models.len() {
            (pic.models, pic.of) = (std::sync::Arc::new(looks.models.iter().map(|&m| m.clone()).collect()), Some(o.guide));
        }
        // (a pixel of it a pixel of the window)
        let ui = self.ui();
        let (cw, ch, line) = ((sw * ui) as usize, (sh * ui) as usize, ui.round().max(1.0) as usize);
        let (scale, mid) = fit(g, o.pitch, cw as f32, ch as f32, &looks);
        let cam = Cam::new(o.yaw, o.pitch, mid, o.zoom * scale, cw, ch);
        // a still diorama is drawn once, one that moves `RATE` times a second
        let building = o.t < step.changes.len() as f32 * engine::guides::EVERY + engine::guides::FALL;
        let t = if building { (o.t * RATE).floor() / RATE } else { f32::INFINITY };
        let moves = (0..=o.step).any(|k| !g.steps[k].states.is_empty() || g.steps[k].changes.iter().any(|c| c.1 == WATER));
        let clock = if moves { (o.clock * RATE).floor() / RATE } else { 0.0 };
        let key = [o.guide as u32, o.step as u32, t.to_bits(), clock.to_bits(), o.yaw.to_bits(), o.pitch.to_bits(), o.zoom.to_bits(), cw as u32, ch as u32, (season.0 * 256.0) as u32];
        let now = g.scene(o.step, f32::INFINITY);
        let (guides, guide, at) = (self.guide.guides.clone(), o.guide, o.step);
        // what the step points at: its highlights and the cells its callouts name
        let mut marks = step.highlights.clone();
        marks.extend(step.callouts.iter().map(|c| c.at));
        if building {
            marks.clear(); // (not before they stand there)
        }
        pic.ask(key, move |models| {
            let g = &guides.0[guide];
            picture(&cam, g, &g.scene(at, t), &marks, clock, &Looks { models: models.iter().collect(), season }, line)
        });
        // laid there by the GPU, after the rects so far and before the rest (`Stage`)
        pic.place = Some((p.out.len(), [px / p.w, py / p.h, sw / p.w, sh / p.h]));
        // the callouts: one box a text, a line to each cell it names
        // (with the pictures of what goes in and, after an arrow, what comes out, over its words)
        const ICON: f32 = 32.0;
        let mut calls: Vec<(Vec<String>, Vec<(f32, f32)>, &engine::guides::Callout)> = Vec::new();
        let icons = |co: &engine::guides::Callout| -> f32 {
            let n = (co.from.len() + co.to.len()) as f32;
            n * (ICON + 8.0) + if co.from.is_empty() || co.to.is_empty() { 0.0 } else { 28.0 }
        };
        for co in &step.callouts {
            // (at what stands there, two thirds up it; not up a mast)
            let [lo, hi] = boxed(&now, co.at, &looks);
            let q = cam.project(Vec3::new(co.at[0] as f32 + 0.5, lo.y + ((hi.y - lo.y) * 0.67).min(1.0), co.at[2] as f32 + 0.5));
            let text = if co.text.is_empty() { Vec::new() } else { hud::wrap(&keyed(&co.text, &self.settings), CALL_COLS) };
            let at = (px + q.x / ui, py + q.y / ui);
            match calls.iter_mut().find(|c| c.0 == text && (&c.2.from, &c.2.to) == (&co.from, &co.to)) {
                Some(c) => c.1.push(at),
                None => calls.push((text, vec![at], co)),
            }
        }
        let sizes: Vec<(f32, f32)> = calls.iter().map(|c| {
            let (wide, high) = (icons(c.2), if icons(c.2) > 0.0 { ICON + 8.0 } else { 0.0 });
            (c.0.iter().map(|t| hud::text_width(t)).fold(wide, f32::max) + 20.0, c.0.len() as f32 * hud::LINE + high + 8.0)
        }).collect();
        let anchors: Vec<(f32, f32)> = calls.iter().map(|c| c.1[0]).collect();
        let half = (g.size[0] as f32).hypot(g.size[2] as f32) / 2.0 * cam.scale / ui;
        let boxes = beside_it(&anchors, &sizes, [px, py, sw, sh], (px + sw / 2.0, half));
        for ((text, ats, co), ((bx, by), (bw, bh))) in calls.iter().zip(boxes.iter().zip(&sizes)) {
            for &(ax, ay) in ats {
                // (zoomed or turned out of the stage, its line stops at the edge)
                let (ax, ay) = (ax.clamp(px, px + sw), ay.clamp(py, py + sh));
                let (lx, ly) = (if bx + bw / 2.0 < ax { bx + bw } else { *bx }, by + bh / 2.0);
                let n = (ax - lx).abs().max((ay - ly).abs()).max(1.0) as usize;
                for i in 0..=n {
                    let f = i as f32 / n as f32;
                    p.rect((lx + (ax - lx) * f).floor(), (ly + (ay - ly) * f).floor(), 2.0, 2.0, [GOLD[0], GOLD[1], GOLD[2], 0.8], 0);
                }
                p.rect(ax - 4.0, ay - 4.0, 8.0, 8.0, [0.0, 0.0, 0.0, 0.6], 0);
                p.rect(ax - 3.0, ay - 3.0, 6.0, 6.0, GOLD, 0);
            }
            hud::cut(p, bx - 1.0, by - 1.0, bw + 2.0, bh + 2.0, [GOLD[0], GOLD[1], GOLD[2], 0.7]);
            hud::cut(p, *bx, *by, *bw, *bh, [0.05, 0.07, 0.1, 1.0]);
            let mut ix = bx + 10.0;
            for (k, n) in co.from.iter().chain(&co.to).enumerate() {
                if k == co.from.len() && k > 0 {
                    p.text(ix, by + 14.0, "->", GOLD);
                    ix += 28.0;
                }
                let Some((item, n)) = engine::guides::counted(n) else { continue };
                self.look_of(p, engine::items::Stack::new(item, 1), ix, by + 5.0, ICON, season);
                if n > 1 {
                    let n = n.to_string();
                    p.text(ix + ICON + 4.0 - hud::text_width(&n), by + 23.0, &n, WHITE);
                }
                ix += ICON + 8.0;
            }
            let ty = if ix > bx + 10.0 { by + ICON + 13.0 } else { by + 5.0 };
            for (k, t) in text.iter().enumerate() {
                p.text(bx + 10.0, ty + k as f32 * hud::LINE, t, [0.98, 0.95, 0.85, 1.0]);
            }
        }
        // the steps as one bar, the one that plays filling
        for (k, b) in l.marks.iter().enumerate() {
            let lit = inside([b[0], b[1] - 8.0, b[2] + 4.0, b[3] + 14.0], self.pointer);
            p.rect(b[0], b[1], b[2], b[3], [0.2, 0.25, 0.31, if lit { 1.0 } else { 0.8 }], 0);
            let f = if k < o.step { 1.0 } else if k == o.step { (o.t / step.length.max(0.01)).min(1.0) } else { 0.0 };
            p.rect(b[0], b[1], b[2] * f, b[3], if k == o.step { GOLD } else { [0.62, 0.52, 0.28, 1.0] }, 0);
        }
        let (tx, ty, cols) = l.text;
        for (k, line) in hud::wrap(&keyed(&step.text, &self.settings), cols).iter().take(TEXT_LINES).enumerate() {
            p.text(tx, ty + k as f32 * hud::LINE, line, WHITE);
        }
        for (k, &b) in l.buttons.iter().enumerate() {
            let (act, words) = BUTTONS[k];
            let dead = (act == "back" && o.step == 0) || (act == "next" && o.step + 1 == g.steps.len());
            let on = act == "pause" && o.paused;
            button(p, b, if on { "Play" } else { words }, inside(b, self.pointer), on, dead);
        }
        // at the buttons' right: which step, and what the mouse does on the picture where there is room
        let count = format!("{} / {}", o.step + 1, g.steps.len());
        let (end, by) = (px + sw, l.buttons[0][1] + 7.0);
        p.text(end - hud::text_width(&count), by, &count, GOLD);
        let (hint, left) = ("Drag: turn   Wheel: zoom", l.buttons[3][0] + l.buttons[3][2]);
        let hx = end - hud::text_width(&count) - hud::text_width(hint) - 28.0;
        if hx > left + 16.0 {
            p.text(hx, by, hint, DIM);
        }
    }

    /// The list of guides at the panel's left: each group's head, and its guides with the thing they are of.
    fn guide_list(&self, p: &mut hud::Paint, l: &Layout, open: usize, season: (f64, f64)) {
        let [x, y, w, h] = l.list;
        hud::cut(p, l.panel[0], l.panel[1], LIST_W, l.panel[3], [0.0, 0.0, 0.0, 0.28]);
        p.text_px(x + 10.0, l.panel[1] + 12.0, "Ponder", GOLD, hud::PX * 1.5);
        crate::inventory::search_field(p, l.find, &self.guide.find, self.search_marks(&self.guide.find));
        let over = self.guide_row(l, self.pointer);
        let (rows, all) = rows(&self.guide.guides, &self.guide.find);
        for (top, rh, row) in rows {
            let ry = y + top - self.guide.scroll;
            // (a row only whole: nothing clips at the list's ends)
            if !row_shown(l, self.guide.scroll, top, rh) {
                continue;
            }
            match row {
                Row::Head(g) => p.text(x + 10.0, ry + 9.0, GROUPS[g], DIM),
                Row::Guide(k) => {
                    let g = &self.guide.guides.0[k];
                    if k == open {
                        hud::cut(p, x, ry, w - 8.0, rh, [GOLD[0], GOLD[1], GOLD[2], 0.16]);
                        p.rect(x, ry + 2.0, 3.0, rh - 4.0, GOLD, 0);
                    } else if over == Some(k) {
                        hud::cut(p, x, ry, w - 8.0, rh, [1.0, 1.0, 1.0, 0.08]);
                    }
                    match g.of.first().and_then(|n| engine::items::ITEMS.named(n)) {
                        Some(item) => self.look_of(p, engine::items::Stack::new(item, 1), x + 10.0, ry + 6.0, 16.0, season),
                        None => p.text(x + 13.0, ry + 6.0, "?", hud::CYAN),
                    }
                    p.text(x + 34.0, ry + 6.0, &g.title, if k == open { GOLD } else { WHITE });
                }
            }
        }
        if all == 0.0 {
            p.text(x + 10.0, y + 9.0, "Nothing found", DIM);
        }
        // a thumb where there is more than fits
        if all > h {
            let (th, f) = (h * h / all, self.guide.scroll / (all - h));
            p.rect(x + w - 5.0, y, 3.0, h, [1.0, 1.0, 1.0, 0.06], 0);
            p.rect(x + w - 5.0, y + (h - th) * f, 3.0, th, [hud::CYAN[0], hud::CYAN[1], hud::CYAN[2], 0.6], 0);
        }
    }

    /// The hold's bar under the pointer (inventory) or the crosshair, while the key is held over a thing with a guide.
    pub(crate) fn guide_hold_draw(&self, p: &mut hud::Paint, f: f32) {
        let (lw, lh) = self.ui_size();
        let (x, y) = if self.menu == Some(Menu::Inventory) { (self.pointer.0 - 20.0, self.pointer.1 + 24.0) } else { (lw / 2.0 - 20.0, lh / 2.0 + 20.0) };
        p.rect(x - 11.0, y - 1.0, 62.0, 7.0, [0.0, 0.0, 0.0, 0.7], 0);
        p.rect(x - 10.0, y, 60.0 * f, 5.0, GOLD, 0);
    }

    /// The tooltip's line for an item with a guide.
    pub(crate) fn guide_tip(&self, item: u16) -> Option<String> {
        // (G types on creative's search tab)
        if self.search_on {
            return None;
        }
        self.guide.guides.of(engine::items::ITEMS.name(item))?;
        Some(format!("Hold {} to ponder", self.guide_key_name()?))
    }

    /// The guide's key by name, no mouse button: a tap of one does nothing (`guide_key`).
    pub(crate) fn guide_key_only(&self) -> Option<String> {
        self.settings.binds[settings::Act::Guide as usize].iter().flatten().find(|b| matches!(b, settings::Bind::Key(_))).map(|b| b.label())
    }

    /// The guide key's name, if it has one.
    pub(crate) fn guide_key_name(&self) -> Option<String> {
        settings::ACTS.iter().position(|d| d.key == "guide").and_then(|k| self.settings.binds[k].iter().flatten().next().map(|b| b.label()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded() -> Guides {
        let (gs, errs) = Guides::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/guides"), &BLOCKS);
        assert!(errs.is_empty(), "{errs:?}");
        gs
    }

    /// At the smallest UI every guide's every text fits its lines, every title its row, and the buttons and the count the foot.
    #[test]
    fn every_guides_words_fit_the_smallest_screen() {
        let s = settings::Settings::default();
        let l = layout(settings::UI_MIN.0 as f32, settings::UI_MIN.1 as f32, 8);
        for g in &loaded().0 {
            assert!(34.0 + hud::text_width(&g.title) <= l.list[2] - 8.0, "{}: its title is cut", g.name);
            for (k, st) in g.steps.iter().enumerate() {
                let n = hud::wrap(&keyed(&st.text, &s), l.text.2).len();
                assert!(n <= TEXT_LINES, "{} step {}: {n} lines", g.name, k + 1);
            }
        }
        let last = l.buttons[3];
        assert!(l.text.1 + TEXT_LINES as f32 * hud::LINE <= last[1] && last[0] + last[2] + 80.0 < l.panel[0] + l.panel[2]);
        assert!(l.pic[3] > 280.0, "a picture {} high", l.pic[3]);
    }

    #[test]
    fn callouts_lie_on_the_stage_and_over_no_other() {
        let b = [100.0, 50.0, 700.0, 340.0];
        let anchors = [(430.0, 60.0), (440.0, 62.0), (460.0, 64.0), (470.0, 380.0), (480.0, 385.0), (455.0, 200.0)];
        let sizes = [(200.0, 30.0), (150.0, 52.0), (180.0, 30.0), (120.0, 30.0), (250.0, 52.0), (90.0, 30.0)];
        let at = beside_it(&anchors, &sizes, b, (450.0, 140.0));
        for i in 0..at.len() {
            let ((x, y), (w, h)) = (at[i], sizes[i]);
            assert!(x >= b[0] && x + w <= b[0] + b[2] && y >= b[1] && y + h <= b[1] + b[3], "{i} at {:?}", at[i]);
            for j in 0..i {
                let ((u, v), (s, t)) = (at[j], sizes[j]);
                assert!(x >= u + s || u >= x + w || y >= v + t || v >= y + h, "{i} over {j}");
            }
        }
    }

    #[test]
    fn the_list_has_every_guide_once_under_its_group() {
        let gs = loaded();
        let (rows, all) = rows(&gs, "");
        assert_eq!(rows.iter().filter(|r| matches!(r.2, Row::Guide(_))).count(), gs.0.len());
        assert_eq!(rows.iter().filter(|r| matches!(r.2, Row::Head(_))).count(), GROUPS.len(), "each group once");
        assert!(rows.windows(2).all(|w| w[0].0 + w[0].1 == w[1].0) && rows.last().map(|r| r.0 + r.1) == Some(all));
        // searched: by title or by a thing a guide is about, under its own group's head alone
        let named = |find: &str| super::rows(&gs, find).0.iter().filter_map(|r| if let Row::Guide(k) = r.2 { Some(gs.0[k].title.clone()) } else { None }).collect::<Vec<_>>();
        assert_eq!(named("POWER li"), ["Power lines"]);
        assert!(named("line coil").contains(&"Power lines".to_string()));
        assert_eq!(super::rows(&gs, "power li").0.len(), 2);
        assert_eq!(super::rows(&gs, "no such thing"), (vec![], 0.0));
    }

    #[test]
    fn the_camera_from_the_front_puts_right_right_and_up_up() {
        let c = Cam::new(0.0, 0.0, Vec3::ZERO, 10.0, 100, 100);
        let (r, u, n) = (c.project(Vec3::X), c.project(Vec3::Y), c.project(Vec3::Z));
        assert!((r.x - 60.0).abs() < 1e-4 && (r.y - 50.0).abs() < 1e-4);
        assert!((u.y - 40.0).abs() < 1e-4, "up is up the picture");
        assert!(n.z < 0.0, "toward the camera is nearer");
    }

    #[test]
    fn a_quad_fills_its_square_and_the_nearer_one_wins() {
        let cam = Cam::new(0.0, 0.0, Vec3::ZERO, 10.0, 40, 40);
        let mut c = Canvas::new(40, 40);
        // a 1 m square facing the camera at the middle: 10 x 10 pixels
        c.quad(&cam, Vec3::new(0.0, 1.0, 0.0), Vec3::X, -Vec3::Y, Vec3::Z, &|_, _| Some([100, 0, 0]));
        let red = c.px.iter().filter(|p| p[3] != 0).count();
        assert!((100..=121).contains(&red), "{red} pixels");
        // one behind it is hidden, one in front covers it
        c.quad(&cam, Vec3::new(0.0, 1.0, -1.0), Vec3::X, -Vec3::Y, Vec3::Z, &|_, _| Some([0, 100, 0]));
        assert!(c.px.iter().all(|p| p[1] == 0));
        c.quad(&cam, Vec3::new(0.0, 1.0, 1.0), Vec3::X, -Vec3::Y, Vec3::Z, &|_, _| Some([0, 0, 100]));
        assert!(c.px.iter().filter(|p| p[3] != 0).all(|p| p[2] > 0 && p[0] == 0));
        // a hole stays empty
        let mut h = Canvas::new(40, 40);
        h.quad(&cam, Vec3::new(0.0, 1.0, 0.0), Vec3::X, -Vec3::Y, Vec3::Z, &|s, _| (s > 0.5).then_some([9, 9, 9]));
        assert!(h.px[15 * 40 + 22][3] == 0 && h.px[15 * 40 + 27][3] != 0);
    }

    #[test]
    fn a_quad_smaller_than_a_pixel_still_draws() {
        let cam = Cam::new(30.0, 20.0, Vec3::ZERO, 10.0, 20, 20);
        let mut c = Canvas::new(20, 20);
        c.quad(&cam, Vec3::ZERO, Vec3::X * 0.03, Vec3::Z * 0.03, Vec3::Y, &|_, _| Some([5, 5, 5]));
        assert!(c.px.iter().any(|p| p[3] != 0));
    }

    #[test]
    fn a_diorama_fits_its_picture_at_any_turn() {
        let looks = Looks { models: vec![], season: (0.0, 0.0) };
        for g in &loaded().0 {
            let (k, mid) = fit(g, 32.0, 700.0, 360.0, &looks);
            for yaw in [0.0, 35.0, 90.0, 200.0] {
                let cam = Cam::new(yaw, 32.0, mid, k, 700, 360);
                let cells = g.steps.iter().flat_map(|s| &s.changes).map(|c| (c.0, 1));
                let floor = [[0, -1, 0], [g.size[0] - 1, -1, 0], [0, -1, g.size[2] - 1], [g.size[0] - 1, -1, g.size[2] - 1]].map(|c| (c, 1));
                for (c, _) in cells.chain(floor) {
                    // (a cell's near corners may stand out a little past the round it is taken for: inside the margin)
                    for n in 0..8 {
                        let p = cam.project(Vec3::new((c[0] + (n & 1)) as f32, (c[1] + (n >> 1 & 1)) as f32, (c[2] + (n >> 2)) as f32));
                        assert!(p.x >= 0.0 && p.x <= 700.0 && p.y >= 0.0 && p.y <= 360.0, "{} yaw {yaw}: {c:?} at {p}", g.name);
                    }
                }
            }
            assert!(k > 20.0, "{}: and fills much of it: {k}", g.name);
        }
    }

    /// Drawn by bands of rows a picture is what it is drawn whole.
    #[test]
    fn a_picture_in_bands_is_the_picture() {
        let gs = loaded();
        let g = gs.named("controls").unwrap();
        let (cam, looks) = (Cam::new(35.0, 32.0, Vec3::new(2.5, 1.0, 2.5), 30.0, 316, 169), Looks { models: vec![], season: (0.0, 0.0) });
        let scene = g.scene(1, f32::INFINITY);
        let mut whole = Canvas::new(316, 169);
        draw(&mut whole, &cam, g.floor.map(|f| (f, g.size)), &scene, 0.0, &looks, 1);
        whole.outline(1);
        assert!(whole.px == picture(&cam, g, &scene, &[], 0.0, &looks, 1).px);
        assert!(whole.px != picture(&cam, g, &scene, &[[3, 0, 2]], 0.0, &looks, 1).px, "a mark shows");
    }

    #[test]
    fn a_text_names_the_keys_bound_now() {
        let s = settings::Settings::default();
        assert_eq!(keyed("walk {forward}, dig {dig} {nope}", &s), "walk W, dig Left click ?");
        assert_eq!(keyed("no keys", &s), "no keys");
    }

    /// In a diorama a shaft is joined to a crusher in line with its axle (the diorama's z, the grid's i, at turn 0)
    /// on that side only, and the crusher to it on its side facing the shaft; beside it, neither is.
    #[test]
    fn a_diorama_joins_a_shaft_in_line_to_its_crusher() {
        let (shaft, crusher) = (BLOCKS.id("wooden shaft"), BLOCKS.id("crusher"));
        let bit = |n: &str| 1u8 << crate::models::LINKS.iter().position(|l| l.0 == n).unwrap();
        let mut s = Scene::default();
        s.cells.insert([0, 0, 0], (shaft, 1.0));
        s.cells.insert([0, 0, 1], (crusher, 1.0));
        assert_eq!(joined_in(&s, [0, 0, 0], shaft), bit("link+z"));
        assert_eq!(joined_in(&s, [0, 0, 1], crusher), bit("link-z"));
        s.cells.remove(&[0, 0, 1]);
        s.cells.insert([1, 0, 0], (crusher, 1.0));
        assert_eq!((joined_in(&s, [0, 0, 0], shaft), joined_in(&s, [1, 0, 0], crusher)), (0, 0));
    }

    /// A guide's water cell is drawn, as water: blue, its surface below the bank's top.
    #[test]
    fn a_water_cell_is_drawn_blue() {
        let text = "title = \"w\"
group = \"Basics\"
size = [3, 1, 3]
floor = \"dirt\"
[[step]]
text = \"a pond\"
place = [{ at = [0, 0, 0], to = [2, 0, 2], block = \"water\" }]
";
        let g = engine::guides::Guide::parse("w", text, &BLOCKS).unwrap();
        let looks = Looks { models: vec![], season: (0.0, 0.0) };
        let cam = Cam::new(35.0, 32.0, Vec3::new(1.5, 0.5, 1.5), 30.0, 316, 168);
        let mut c = Canvas::new(316, 168);
        draw(&mut c, &cam, g.floor.map(|f| (f, g.size)), &g.scene(0, f32::INFINITY), 0.0, &looks, 1);
        let blue = c.px.iter().filter(|p| p[3] != 0 && p[2] as i32 > p[0] as i32 + 40).count();
        assert!(blue > 1000, "{blue} blue pixels");
    }

    /// The crucible's guide drawn: something on the picture at every step, the clay ring's step changes it, and
    /// what it costs (docs/perf-debt.md).
    #[test]
    fn the_crucible_guide_draws_each_step() {
        let (gs, errs) = Guides::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/guides"), &BLOCKS);
        assert!(errs.is_empty());
        let g = gs.named("crucible").unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let pal = engine::palette::Palette::parse(&std::fs::read_to_string(root.join("data/palette.toml")).unwrap()).unwrap();
        let text = std::fs::read_to_string(root.join("data/models/crucible.toml")).unwrap();
        let (model, life) = engine::models::parse_life("crucible.toml", &text, &pal, &|_| true, &|_| true).unwrap();
        let paint = engine::models::painting(&std::fs::read(root.join("data/models/crucible.png")).unwrap(), &pal).unwrap();
        let crucible = crate::models::Loaded::new("crucible".into(), model, life, Some(&paint));
        let looks = Looks { models: vec![&crucible], season: (0.0, 0.0) };
        assert!(!model_quads(&crucible).is_empty(), "the crucible's model drawn, not a cube");
        let cam = Cam::new(35.0, 32.0, Vec3::new(3.0, 0.5, 2.5), 30.0, 316, 168);
        let mut last = Vec::new();
        let t0 = Instant::now();
        for k in 0..g.steps.len() {
            let mut c = Canvas::new(316, 168);
            draw(&mut c, &cam, g.floor.map(|f| (f, g.size)), &g.scene(k, f32::INFINITY), 0.0, &looks, 1);
            assert!(c.px.iter().filter(|p| p[3] != 0).count() > 1000, "step {}", k + 1);
            if k == 2 {
                assert_ne!(c.px, last, "the ring of clay became the crucible");
            }
            last = c.px;
        }
        eprintln!("the crucible guide: {:.2} ms a step's picture of {} x {}", t0.elapsed().as_secs_f64() * 1e3 / g.steps.len() as f64, 316, 168);
    }

    /// The steel boiler's guide, drawn from its row of data/multiblocks.toml (ADR 0429), draws each of its steps.
    #[test]
    fn the_steel_boiler_guide_draws_each_step() {
        let (gs, errs) = Guides::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/guides"), &BLOCKS);
        assert!(errs.is_empty());
        let g = gs.named("steel-boiler").unwrap();
        let looks = Looks { models: vec![], season: (0.0, 0.0) };
        let cam = Cam::new(35.0, 32.0, Vec3::new(2.5, 1.5, 2.5), 20.0, 316, 168);
        for k in 0..g.steps.len() {
            let mut c = Canvas::new(316, 168);
            draw(&mut c, &cam, g.floor.map(|f| (f, g.size)), &g.scene(k, f32::INFINITY), 0.0, &looks, 1);
            assert!(c.px.iter().filter(|p| p[3] != 0).count() > 1000, "step {}", k + 1);
        }
    }
}
