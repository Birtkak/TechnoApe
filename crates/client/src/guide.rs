//! The guide screen (ADR 0239): a guide of `data/guides/` (engine `guides.rs`) played as a small diorama, its
//! blocks built up step by step, a line of text a step, callouts at cells. The diorama is drawn here on the CPU
//! into a small picture, orthographic, from the blocks' paintings and the models' meshed quads (`models::Loaded`),
//! z-buffered and handed to the UI as rects (a run of one colour a rect): no second GPU path through the
//! shared renderer. Held over a thing in the inventory or looked at, the guide key opens that thing's guide.
use crate::app::App;
use crate::hud;
use crate::menu::Menu;
use crate::settings;
use engine::blocks::BLOCKS;
use engine::guides::{Guide, Guides, Scene, WATER};
use glam::{Mat4, Vec3};
use std::time::Instant;

/// Seconds the key is held before a guide opens.
pub const HOLD: f32 = 0.5;
/// UI pixels a pixel of the diorama's picture.
const PIC: f32 = 3.0;
const MARGIN: f32 = 24.0;
const TITLE_H: f32 = 74.0;
const FOOT_H: f32 = 138.0;
/// Where the light comes from (not turning with the camera, so a turn shows the shading move).
const LIGHT: Vec3 = Vec3::new(0.45, 0.85, 0.3);
/// The keys under the picture, each a key cap and what it does (bugs/2026-11-30_20-13-10: one long line ran out of
/// the panel).
const HINTS: [(&str, &str); 6] = [("Drag", "turn"), ("Wheel", "zoom"), ("< >", "step"), ("Space", "pause"), ("R", "again"), ("Esc", "close")];
const GOLD: [f32; 4] = [1.0, 0.82, 0.35, 1.0];

/// The guides, the one open and the key held.
pub struct State {
    pub guides: Guides,
    pub open: Option<Open>,
    /// While the guide key is held outside a guide: since when it has been over the thing it is over now, and that
    /// thing (the hold starts again when the thing changes).
    pub hold: Option<(Instant, Option<String>)>,
    /// The item or block under the pointer in the inventory this frame (`inv_draw` sets it).
    pub hovered: std::cell::Cell<Option<u16>>,
}

impl Default for State {
    fn default() -> State {
        let (guides, errs) = Guides::load(std::path::Path::new("data/guides"), &BLOCKS);
        for e in errs {
            eprintln!("guide refused: {e}");
        }
        State { guides, open: None, hold: None, hovered: Default::default() }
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
    pub px: Vec<[u8; 4]>,
    z: Vec<f32>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![[0; 4]; w * h], z: vec![f32::INFINITY; w * h] }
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
        let shade = 0.55 + 0.45 * n.dot(LIGHT.normalize()).max(0.0);
        // a quad under two pixels across is widened by three quarters of a pixel, about half a pixel's diagonal (a model's pixel); a larger one is not, so a
        // face does not bleed over its neighbour's edge
        let (l1, l2) = (e1.truncate().length().max(1e-3), e2.truncate().length().max(1e-3));
        let (es, et) = (if l1 < 2.0 { 0.75 / l1 } else { 0.0 }, if l2 < 2.0 { 0.75 / l2 } else { 0.0 });
        let xs = [p0.x, p0.x + e1.x, p0.x + e2.x, p0.x + e1.x + e2.x];
        let ys = [p0.y, p0.y + e1.y, p0.y + e2.y, p0.y + e1.y + e2.y];
        let lo = |v: [f32; 4]| (v.iter().copied().fold(f32::MAX, f32::min).floor() - 1.0).max(0.0) as usize;
        let hi = |v: [f32; 4], m: usize| ((v.iter().copied().fold(f32::MIN, f32::max).ceil() + 1.0).max(0.0) as usize).min(m);
        for y in lo(ys)..hi(ys, self.h) {
            for x in lo(xs)..hi(xs, self.w) {
                let (qx, qy) = (x as f32 + 0.5 - p0.x, y as f32 + 0.5 - p0.y);
                let s = (qx * e2.y - e2.x * qy) / det;
                let t = (e1.x * qy - qx * e1.y) / det;
                if s < -es || s > 1.0 + es || t < -et || t > 1.0 + et {
                    continue;
                }
                let (s, t) = (s.clamp(0.0, 0.9999), t.clamp(0.0, 0.9999));
                let z = p0.z + s * e1.z + t * e2.z;
                let k = y * self.w + x;
                if z >= self.z[k] {
                    continue;
                }
                let Some(c) = tex(s, t) else { continue };
                self.z[k] = z;
                self.px[k] = [(c[0] as f32 * shade).min(255.0) as u8, (c[1] as f32 * shade).min(255.0) as u8, (c[2] as f32 * shade).min(255.0) as u8, 255];
            }
        }
    }

    /// A square of `size` picture pixels at point `p`, depth-tested (an ember of a fire).
    fn dot(&mut self, cam: &Cam, p: Vec3, size: usize, c: [u8; 4]) {
        let q = cam.project(p);
        for y in (q.y as isize)..(q.y as isize + size as isize) {
            for x in (q.x as isize)..(q.x as isize + size as isize) {
                if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
                    continue;
                }
                let k = y as usize * self.w + x as usize;
                if q.z < self.z[k] {
                    (self.px[k], self.z[k]) = (c, q.z);
                }
            }
        }
    }

    /// The picture as UI rects at (x, y), `px` UI pixels a picture pixel: a run of one colour along a row a rect.
    pub fn rects(&self, p: &mut hud::Paint, x: f32, y: f32, px: f32) {
        for row in 0..self.h {
            let line = &self.px[row * self.w..(row + 1) * self.w];
            let mut a = 0;
            while a < self.w {
                let c = line[a];
                let mut b = a + 1;
                while b < self.w && line[b] == c {
                    b += 1;
                }
                if c[3] != 0 {
                    p.rect(x + a as f32 * px, y + row as f32 * px, (b - a) as f32 * px, px, [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0], 0);
                }
                a = b;
            }
        }
    }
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
pub fn model_quads(m: &crate::models::Loaded) -> &[(Vec3, Vec3, Vec3, Vec3, [u8; 3], u8)] {
    m.rest.get_or_init(|| rest_quads(m))
}

fn rest_quads(m: &crate::models::Loaded) -> Vec<(Vec3, Vec3, Vec3, Vec3, [u8; 3], u8)> {
    let rest = m.model.pose(None, 0.0);
    let mut out = Vec::new();
    for (k, qs) in m.quads.iter().enumerate() {
        let f: Mat4 = if k < rest.len() { rest[k] } else { rest[m.boxes[k - rest.len()].0] * m.boxes[k - rest.len()].1 };
        let side = m.links.get(k).copied().unwrap_or(0);
        for q in qs {
            let mut at = Vec3::new((q[0] & 63) as f32, (q[0] >> 6 & 63) as f32, (q[0] >> 12 & 63) as f32);
            let dir = (q[0] >> 18 & 7) as usize;
            let a = dir / 2;
            if dir % 2 == 0 {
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

impl<'a> Looks<'a> {
    pub fn of(models: &'a crate::models::Models, season: (f64, f64)) -> Looks<'a> {
        Looks { models: models.list.iter().map(|m| &m.0).filter(|m| models.has(&m.name)).collect(), season }
    }
}

/// The diorama of `g` as `scene` holds it into `c`: its floor, its cells (a model's cell its model), highlighted
/// cells pulsing toward white at clock `clock`, and embers over a model playing a state.
pub fn draw(c: &mut Canvas, cam: &Cam, g: &Guide, scene: &Scene, highlights: &[[i32; 3]], clock: f32, looks: &Looks) {
    let pulse = 0.25 + 0.2 * (clock * 5.0).sin();
    let mut cells: Vec<([i32; 3], u16, f32)> = scene.cells.iter().map(|(k, v)| (*k, v.0, v.1)).collect();
    if let Some(f) = g.floor {
        for x in 0..g.size[0] {
            for z in 0..g.size[2] {
                cells.push(([x, -1, z], f, 1.0));
            }
        }
    }
    let model_of = |id: u16| BLOCKS.get(id).and_then(|d| d.model.as_deref()).and_then(|n| looks.models.iter().find(|m| m.name == n).copied());
    // a cell hides its neighbour's face when it is a whole opaque cube in its place
    let solid: std::collections::HashSet<[i32; 3]> = cells.iter().filter(|&&(_, id, f)| f >= 1.0 && id != WATER && BLOCKS.opaque(id) && model_of(id).is_none()).map(|c| c.0).collect();
    let whole = |k: [i32; 3]| solid.contains(&k);
    let wet: std::collections::HashSet<[i32; 3]> = cells.iter().filter(|&&(_, id, f)| f >= 1.0 && id == WATER).map(|c| c.0).collect();
    for &(cell, id, fallen) in &cells {
        let lift = (1.0 - fallen) * (1.0 - fallen) * 1.2;
        let base = Vec3::new(cell[0] as f32, cell[1] as f32 + lift, cell[2] as f32);
        let lit = if highlights.contains(&cell) { pulse } else { 0.0 };
        let tint = |c: [u8; 3], warm: f32| c.map(|v| v as f32).map(|v| v + (255.0 - v) * lit).zip3([warm * 60.0, warm * 25.0, 0.0]).map(|(v, w)| (v + w).min(255.0) as u8);
        if id == WATER {
            water(c, cam, cell, base, fallen, clock, &whole, &wet, &tint);
            continue;
        }
        let Some(d) = BLOCKS.get(id) else { continue };
        if let Some(m) = model_of(id) {
            let warm = if scene.states.contains_key(&cell) { 0.5 + 0.5 * (clock * 11.0).sin().abs() } else { 0.0 };
            // turned with its row, and its connected looks by the diorama's cells beside it (the diorama's x is the
            // grid's j and its z the grid's i, as a cell's axes are)
            let turn = crate::models::turned(engine::links::turn(id, |s| beside(scene, cell, s)));
            let joined = joined_in(scene, cell, id);
            // (all of them, two-sided: a model's turned parts and its quads under a pixel, widened, make a cull by
            // the normal change pixels; the review of 2026-11-28)
            for &(o, eu, ev, n, col, side) in model_quads(m) {
                if crate::models::shows(side, joined) {
                    c.quad(cam, base + turn.transform_point3(o), turn.transform_vector3(eu), turn.transform_vector3(ev), turn.transform_vector3(n), &|_, _| Some(tint(col, warm)));
                }
            }
            if scene.states.contains_key(&cell) {
                embers(c, cam, base + Vec3::new(0.5, m.bounds[1].y.max(0.3), 0.5), clock);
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
    let turn = engine::links::turn(id, |s| beside(scene, cell, s));
    let mut on = 0;
    for k in 0..crate::models::LINKS.len() {
        let s = crate::models::side_step(turn, k);
        if engine::links::linked(id, beside(scene, cell, s), s) {
            on |= 1 << k;
        }
    }
    on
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
fn embers(c: &mut Canvas, cam: &Cam, at: Vec3, clock: f32) {
    for i in 0..10 {
        let k = i as f32;
        let f = (clock * 0.7 + k / 10.0).fract();
        let p = at + Vec3::new((k * 2.4).sin() * 0.18 * (1.0 - f), f * 1.1, (k * 1.7).cos() * 0.18 * (1.0 - f));
        let col = match f {
            f if f < 0.3 => [255, 214, 90, 255],
            f if f < 0.6 => [240, 110, 40, 255],
            _ => [120, 116, 112, 255],
        };
        c.dot(cam, p, if f < 0.6 { 2 } else { 3 }, col);
    }
}

/// Picture pixels a metre that fit a diorama of `size` (x, y with its floor, z) seen from `pitch` degrees into
/// `w` x `h` with a margin, whichever way it is turned (so a turn does not zoom).
pub fn fit(size: Vec3, pitch: f32, w: usize, h: usize) -> f32 {
    let (across, p) = (size.x.hypot(size.z), pitch.to_radians());
    0.9 * (w as f32 / across).min(h as f32 / (size.y * p.cos() + across * p.sin()))
}

/// Where the guide screen's parts lie, UI pixels: the panel, the diorama's picture (its corner and size in
/// picture pixels), the text's top, the step marks.
pub struct Layout {
    pub panel: [f32; 4],
    pub pic: (f32, f32, usize, usize),
    pub text_y: f32,
    pub marks: Vec<[f32; 4]>,
}

/// How wide the keys' hint line is drawn: each cap padded 6 px a side, 6 px to its word, 18 px to the next.
pub fn hint_width() -> f32 {
    HINTS.iter().map(|(k, w)| hud::text_width(k) + 12.0 + 6.0 + hud::text_width(w) + 18.0).sum::<f32>() - 18.0
}

pub fn layout(lw: f32, lh: f32, steps: usize) -> Layout {
    let (w, h) = ((lw - 2.0 * MARGIN).min(980.0), (lh - 2.0 * MARGIN).min(680.0));
    let (x, y) = ((lw - w) / 2.0, (lh - h) / 2.0);
    let (pw, ph) = (((w - 32.0) / PIC) as usize, ((h - TITLE_H - FOOT_H) / PIC) as usize);
    let pic = (x + (w - pw as f32 * PIC) / 2.0, y + TITLE_H, pw, ph);
    // the steps as pills in the title bar's right, clicked to go there
    let (mw, mg) = (22.0, 6.0);
    let marks = (0..steps).map(|k| [x + w - 20.0 - steps as f32 * (mw + mg) + mg + k as f32 * (mw + mg), y + 40.0, mw, 8.0]).collect();
    Layout { panel: [x, y, w, h], pic, text_y: y + h - FOOT_H + 16.0, marks }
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

impl App {
    /// The guide key went down or up (ADR 0239): in a guide it closes it; elsewhere holding it opens one.
    pub(crate) fn guide_key(&mut self, down: bool) {
        if down && self.menu == Some(Menu::Guide) {
            return self.guide_close();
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
                engine::edit::Look::Block(hit) => BLOCKS.get(self.world.block(hit)).map(|d| d.name.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// How far the key's hold is (0..1) while the thing under it has a guide.
    pub(crate) fn guide_holding(&self) -> Option<f32> {
        let (since, on) = self.guide.hold.as_ref()?;
        self.guide.guides.of(on.as_deref()?)?;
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
            if let Some(g) = self.guide_target().and_then(|t| self.guide.guides.of(&t).map(|g| g.name.clone())) {
                self.guide_open(&g);
            }
        }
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

    /// Opens the guide named `name` over the world or the inventory.
    pub(crate) fn guide_open(&mut self, name: &str) {
        let Some(k) = self.guide.guides.0.iter().position(|g| g.name.eq_ignore_ascii_case(name)) else {
            let all: Vec<&str> = self.guide.guides.0.iter().map(|g| g.name.as_str()).collect();
            return self.note(format!("No guide '{name}'. Guides: {}", all.join(", ")));
        };
        let back = self.menu.filter(|m| matches!(m, Menu::Inventory | Menu::Book));
        if self.menu.is_some() && back.is_none() && self.menu != Some(Menu::Guide) {
            eprintln!("[technoape] guide {name}: not over {:?}", self.menu);
            return;
        }
        self.guide.open = Some(Open { guide: k, step: 0, t: 0.0, paused: false, yaw: 35.0, pitch: 32.0, zoom: 1.0, drag: None, back, last: Instant::now(), clock: 0.0 });
        self.set_menu(Some(Menu::Guide));
    }

    pub(crate) fn guide_close(&mut self) {
        let back = self.guide.open.take().and_then(|o| o.back);
        if self.menu == Some(Menu::Guide) {
            self.set_menu(back);
        }
    }

    /// A step on (`d` 1) or back (-1), from its start.
    pub(crate) fn guide_step(&mut self, d: i32) {
        let n = self.guide.open.as_ref().map_or(0, |o| self.guide.guides.0[o.guide].steps.len());
        if let Some(o) = self.guide.open.as_mut() {
            o.step = (o.step as i32 + d).clamp(0, n as i32 - 1) as usize;
            o.t = 0.0;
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

    /// A click in the guide: on a step's mark goes to it, on the picture starts a turn.
    pub(crate) fn guide_click(&mut self) {
        let (lw, lh) = self.ui_size();
        let p = self.pointer;
        let Some(o) = self.guide.open.as_mut() else { return };
        let l = layout(lw, lh, self.guide.guides.0[o.guide].steps.len());
        if let Some(k) = l.marks.iter().position(|b| p.0 >= b[0] - 3.0 && p.0 < b[0] + b[2] + 3.0 && p.1 >= b[1] - 3.0 && p.1 < b[1] + b[3] + 3.0) {
            (o.step, o.t) = (k, 0.0);
        } else {
            o.drag = Some(p);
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

    /// The guide screen, a frame: the panel, the diorama, the callouts, the text.
    pub(crate) fn guide_draw(&self, p: &mut hud::Paint, season: (f64, f64)) {
        let (lw, lh) = self.ui_size();
        let Some(o) = self.guide.open.as_ref() else { return };
        let g = &self.guide.guides.0[o.guide];
        let step = &g.steps[o.step];
        let l = layout(lw, lh, g.steps.len());
        let [x, y, w, h] = l.panel;
        // the HUD's glass and cyan corners, as the game's other panes (bugs/2026-11-30_20-13-10)
        hud::glass(p, x, y, w, h);
        p.rect(x, y, w, h, [0.03, 0.05, 0.08, 0.6], 0);
        hud::brackets(p, [x - 3.0, y - 3.0, w + 6.0, h + 6.0], 14.0, true, hud::CYAN);
        // the title bar: what this is, the guide's name, the step
        p.text_px(x + 20.0, y + 9.0, "PONDER", GOLD, hud::SMALL);
        p.text_px(x + 20.0, y + 34.0, &g.title, [0.97, 0.97, 0.97, 1.0], hud::PX * 1.5);
        let count = format!("Step {} of {}{}", o.step + 1, g.steps.len(), if o.paused { "  (paused)" } else { "" });
        p.text(x + w - 20.0 - hud::text_width(&count), y + 14.0, &count, [0.75, 0.8, 0.85, 1.0]);
        // the picture on a darker stage with a thin frame
        let (px, py, cw, ch) = l.pic;
        let (sw, sh) = (cw as f32 * PIC, ch as f32 * PIC);
        p.rect(px, py, sw, sh, [0.02, 0.03, 0.05, 0.55], 0);
        for (rx, ry, rw, rh) in [(px, py, sw, 1.0), (px, py + sh - 1.0, sw, 1.0), (px, py, 1.0, sh), (px + sw - 1.0, py, 1.0, sh)] {
            p.rect(rx, ry, rw, rh, [0.44, 0.83, 1.0, 0.25], 0);
        }
        let size = Vec3::new(g.size[0] as f32, g.size[1] as f32 + 1.0, g.size[2] as f32);
        let cam = Cam::new(o.yaw, o.pitch, Vec3::new(size.x / 2.0, size.y / 2.0 - 1.0, size.z / 2.0), o.zoom * fit(size, o.pitch, cw, ch), cw, ch);
        let mut c = Canvas::new(cw, ch);
        let scene = g.scene(o.step, o.t);
        draw(&mut c, &cam, g, &scene, &step.highlights, o.clock, &Looks::of(&self.models, season));
        c.rects(p, px, py, PIC);
        // the callouts: a box above the cell, a line down to its top
        for (k, co) in step.callouts.iter().enumerate() {
            let at = cam.project(Vec3::new(co.at[0] as f32 + 0.5, co.at[1] as f32 + 1.0, co.at[2] as f32 + 0.5));
            let (ax, ay) = (px + at.x * PIC, py + at.y * PIC);
            let text = keyed(&co.text, &self.settings);
            let tw = hud::text_width(&text) + 16.0;
            let bx = (ax + if ax > px + cw as f32 * PIC / 2.0 { -tw - 40.0 } else { 40.0 }).min(px + cw as f32 * PIC - tw).max(px);
            let by = (ay - 70.0 - k as f32 * 34.0).max(py + 4.0);
            let gold = [1.0, 0.82, 0.35, 1.0];
            let (lx, ly) = (if bx + tw / 2.0 < ax { bx + tw } else { bx }, by + 13.0);
            let n = ((ax - lx).hypot(ay - ly) / 4.0) as usize;
            for i in 0..n {
                let f = i as f32 / n.max(1) as f32;
                p.rect(lx + (ax - lx) * f - 1.0, ly + (ay - ly) * f - 1.0, 2.0, 2.0, gold, 0);
            }
            p.rect(ax - 3.0, ay - 3.0, 6.0, 6.0, gold, 0);
            hud::glass(p, bx, by, tw, 26.0);
            p.rect(bx, by, 2.0, 26.0, gold, 0);
            p.text(bx + 9.0, by + 4.0, &text, [0.98, 0.95, 0.85, 1.0]);
        }
        // the step's text on its own pane, a gold bar at its left that fills as the step plays
        let cols = ((w - 64.0) / (hud::ADV * hud::PX)) as usize;
        let lines = hud::wrap(&keyed(&step.text, &self.settings), cols);
        let (ty, th) = (l.text_y - 8.0, 3.0 * hud::LINE + 16.0);
        p.rect(x + 20.0, ty, w - 40.0, th, [0.0, 0.0, 0.0, 0.3], 0);
        p.rect(x + 20.0, ty, 3.0, th, [GOLD[0], GOLD[1], GOLD[2], 0.35], 0);
        let f = (o.t / step.length.max(0.01)).min(1.0);
        p.rect(x + 20.0, ty, 3.0, th * f, GOLD, 0);
        for (k, line) in lines.iter().take(3).enumerate() {
            p.text(x + 36.0, l.text_y + k as f32 * hud::LINE, line, [0.95, 0.95, 0.95, 1.0]);
        }
        for (k, b) in l.marks.iter().enumerate() {
            let c = if k == o.step { GOLD } else if k < o.step { [0.75, 0.78, 0.8, 0.9] } else { [0.3, 0.33, 0.37, 0.9] };
            p.rect(b[0], b[1], b[2], b[3], c, 0);
        }
        // the keys: a light cap, then what it does, centred along the foot
        let mut hx = x + (w - hint_width()) / 2.0;
        let hy = y + h - 30.0;
        for (key, what) in HINTS {
            let kw = hud::text_width(key) + 12.0;
            p.rect(hx, hy - 3.0, kw, hud::LINE + 4.0, [0.8, 0.84, 0.88, 0.9], 0);
            p.text(hx + 6.0, hy, key, [0.05, 0.07, 0.1, 1.0]);
            hx += kw + 6.0;
            p.text(hx, hy, what, [0.7, 0.74, 0.78, 1.0]);
            hx += hud::text_width(what) + 18.0;
        }
    }

    /// The hold's bar under the pointer (in the inventory) or the crosshair, while the key is held over a thing
    /// with a guide.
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
        let key = settings::ACTS.iter().position(|d| d.key == "guide").and_then(|k| self.settings.binds[k].iter().flatten().next().map(|b| b.label()))?;
        Some(format!("Hold {key} to ponder"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys' hint fits inside the panel at the smallest UI (bugs/2026-11-30_20-13-10: it ran out at the left).
    #[test]
    fn the_hint_fits_the_panel() {
        let l = layout(crate::settings::UI_MIN.0 as f32, crate::settings::UI_MIN.1 as f32, 8);
        assert!(hint_width() <= l.panel[2] - 40.0, "{} in {}", hint_width(), l.panel[2]);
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
        let size = Vec3::new(6.0, 3.0, 5.0);
        let k = fit(size, 32.0, 316, 168);
        for yaw in [0.0, 35.0, 90.0, 200.0] {
            let cam = Cam::new(yaw, 32.0, size * 0.5, k, 316, 168);
            for c in 0..8 {
                let p = cam.project(Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32) * size);
                assert!(p.x >= 0.0 && p.x <= 316.0 && p.y >= 0.0 && p.y <= 168.0, "yaw {yaw}: corner {c} at {p}");
            }
        }
        assert!(k > 20.0, "and fills much of it: {k}");
    }

    #[test]
    fn a_picture_is_a_rect_a_run() {
        let mut c = Canvas::new(4, 2);
        c.px[0] = [10, 10, 10, 255];
        c.px[1] = [10, 10, 10, 255];
        c.px[3] = [20, 0, 0, 255];
        c.px[4] = [10, 10, 10, 255];
        let mut p = hud::Paint::new(100.0, 100.0);
        c.rects(&mut p, 0.0, 0.0, 3.0);
        assert_eq!(p.out.len(), 3, "a run of two, one alone, one on the next row; the empty none");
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
size = [3, 1, 3]
floor = \"dirt\"
[[step]]
text = \"a pond\"
place = [{ at = [0, 0, 0], to = [2, 0, 2], block = \"water\" }]
";
        let g = engine::guides::Guide::parse("w", text, &BLOCKS).unwrap();
        let looks = Looks { models: vec![], season: (0.0, 0.0) };
        let l = layout(1280.0, 720.0, 1);
        let cam = Cam::new(35.0, 32.0, Vec3::new(1.5, 0.5, 1.5), 30.0, l.pic.2, l.pic.3);
        let mut c = Canvas::new(l.pic.2, l.pic.3);
        draw(&mut c, &cam, &g, &g.scene(0, f32::INFINITY), &[], 0.0, &looks);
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
        let l = layout(1280.0, 720.0, g.steps.len());
        let cam = Cam::new(35.0, 32.0, Vec3::new(3.0, 0.5, 2.5), 30.0, l.pic.2, l.pic.3);
        let mut last = Vec::new();
        let t0 = Instant::now();
        for k in 0..g.steps.len() {
            let mut c = Canvas::new(l.pic.2, l.pic.3);
            draw(&mut c, &cam, g, &g.scene(k, f32::INFINITY), &g.steps[k].highlights, 0.0, &looks);
            assert!(c.px.iter().filter(|p| p[3] != 0).count() > 1000, "step {}", k + 1);
            if k == 2 {
                assert_ne!(c.px, last, "the ring of clay became the crucible");
            }
            last = c.px;
        }
        eprintln!("the crucible guide: {:.2} ms a step's picture of {} x {}", t0.elapsed().as_secs_f64() * 1e3 / g.steps.len() as f64, l.pic.2, l.pic.3);
    }

    /// The steel boiler's guide, drawn from its row of data/multiblocks.toml (ADR 0XXX), draws each of its steps; the last, formed,
    /// differs from the layers placed.
    #[test]
    fn the_steel_boiler_guide_draws_each_step() {
        let (gs, errs) = Guides::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/guides"), &BLOCKS);
        assert!(errs.is_empty());
        let g = gs.named("steel-boiler").unwrap();
        let looks = Looks { models: vec![], season: (0.0, 0.0) };
        let l = layout(1280.0, 720.0, g.steps.len());
        let cam = Cam::new(35.0, 32.0, Vec3::new(1.5, 1.5, 1.5), 20.0, l.pic.2, l.pic.3);
        let mut last = Vec::new();
        for k in 0..g.steps.len() {
            let mut c = Canvas::new(l.pic.2, l.pic.3);
            draw(&mut c, &cam, g, &g.scene(k, f32::INFINITY), &g.steps[k].highlights, 0.0, &looks);
            assert!(c.px.iter().filter(|p| p[3] != 0).count() > 1000, "step {}", k + 1);
            if k == g.steps.len() - 1 {
                assert_ne!(c.px, last, "the casings became the boiler");
            }
            last = c.px;
        }
    }
}
