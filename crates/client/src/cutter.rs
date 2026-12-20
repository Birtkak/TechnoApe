//! The BlockCutter's screen (ADR 0420): the shape being cut seen as 8 x 8 x 8 cubes in its block's painting (each
//! `GRAIN` a side of the shape's 16, so a click takes a cube big enough to aim at; shift takes its whole layer),
//! turned by dragging, a cube under the pointer found by the same ray that draws it. The screen's parts and clicks
//! are inventory.rs's (`Screen::Cutter`); this is its picture and its state.
use crate::sprite::Sprite;
use engine::cut::{Editor, Shape, N};
use engine::textures::Pixels;
use glam::Vec3;
use std::cell::RefCell;

/// Right-side buttons: history, shape turns and mirrors (shape colour, not the view drag), Save, Craft.
pub(crate) const BUTTONS: [&str; 10] = ["Undo", "Redo", "Turn X", "Turn Y", "Turn Z", "Flip X", "Flip Y", "Flip Z", "Save", "Craft"];
/// Small cubes: one screen cube's side (16 was too fine to aim at, 2026-12-09); presets and flips keep this grain.
pub(crate) const GRAIN: usize = 2;
/// The view's look at first: from the front right, a little above.
const YAW: f32 = 35.0;
const PITCH: f32 = 30.0;
/// Half the view's width in small cubes: the whole cube fits turned any way (its half diagonal is 13.9).
const HALF: f32 = 14.0;

/// Cutter state: its block, shape history, view turn, typed name (focused like the inventory's field), a view press
/// (start, now), the list's first row, and made pictures (view's redone only when its look changes).
pub(crate) struct Cutter {
    pub at: engine::world::Block,
    pub ed: Editor,
    pub yaw: f32,
    pub pitch: f32,
    pub name: String,
    pub naming: bool,
    pub drag: Option<((f32, f32), (f32, f32))>,
    pub scroll: usize,
    pics: RefCell<Vec<(u64, Sprite)>>,
}

impl Cutter {
    pub(crate) fn new(at: engine::world::Block) -> Cutter {
        Cutter { at, ed: Editor::default(), yaw: YAW, pitch: PITCH, name: String::new(), naming: false, drag: None, scroll: 0, pics: RefCell::default() }
    }

    /// `shape` as seen, `n` px a side in its paint (`paint`, else `rgb`), `hover` lit; made once per view.
    pub(crate) fn picture(&self, shape: &Shape, n: u16, (yaw, pitch): (f32, f32), paint: [Option<Pixels>; 2], rgb: [u8; 3], hover: Option<Hover>) -> Sprite {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (shape, n, yaw.to_bits(), pitch.to_bits(), paint.map(|p| p.map(|p| p[0])), rgb, hover).hash(&mut h);
        let key = h.finish();
        let mut pics = self.pics.borrow_mut();
        if let Some(s) = pics.iter().find(|p| p.0 == key) {
            return s.1.clone();
        }
        let s = picture(shape, n, (yaw, pitch), paint, rgb, hover);
        // shortcut: the oldest dropped past 48 (the view, its hovers and the list's previews); an LRU if it churns
        if pics.len() >= 48 {
            pics.remove(0);
        }
        pics.push((key, s.clone()));
        s
    }
}

/// The small cubes a click takes, from `lo` up to (not with) `hi`.
pub(crate) type Hover = ([usize; 3], [usize; 3]);

/// Click on small cube `at`, side `face`: the grain's cube, or with `layer` the layer across that side.
pub(crate) fn reach(at: [usize; 3], face: usize, layer: bool) -> Hover {
    let lo = at.map(|v| v / GRAIN * GRAIN);
    let mut b = (lo, lo.map(|v| v + GRAIN));
    if layer {
        for a in (0..3).filter(|&a| a != face / 2) {
            (b.0[a], b.1[a]) = (0, N);
        }
    }
    b
}

/// Whether a press in the view (where it began, where it is) has become a drag: a few pixels off.
pub(crate) fn moved((a, b): ((f32, f32), (f32, f32))) -> bool {
    (a.0 - b.0).abs() + (a.1 - b.1).abs() > 4.0
}

impl crate::app::App {
    /// Script step (`cutter:`): pointer on a button, cube or row, clicked; name typed; view look set.
    pub(crate) fn cutter_act(&mut self, a: &str) {
        let l = self.inv_layout();
        // a layer act holds shift for its click; the real key's state is given back after
        let was = self.shift;
        let Some(c) = self.cutter.as_mut() else { return };
        let mid = |b: [f32; 4]| (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
        let at = if let Some(s) = a.strip_prefix("name:") {
            c.name = s.chars().take(engine::cut::NAME).collect();
            return;
        } else if let Some((y, p)) = a.strip_prefix("look:").and_then(|s| s.split_once([',', ' '])) {
            (c.yaw, c.pitch) = (y.parse().unwrap_or(c.yaw), p.parse().unwrap_or(c.pitch));
            return;
        } else if let Some((layer, s)) = a.strip_prefix("cube:").map(|s| (false, s)).or(a.strip_prefix("layer:").map(|s| (true, s))) {
            let v: Vec<usize> = s.split([',', ' ']).filter_map(|v| v.parse().ok()).collect();
            let [x, y, z] = v[..] else { return };
            self.shift = layer;
            let (u, w) = seen_at((c.yaw, c.pitch), [x, y, z].map(|v| v * GRAIN + GRAIN / 2));
            let b = l.cut_view;
            (b[0] + (u + 1.0) / 2.0 * b[2], b[1] + (1.0 - w) / 2.0 * b[3])
        } else if let Some(k) = a.strip_prefix("row:").and_then(|s| s.parse::<usize>().ok()) {
            let Some(b) = l.cut_rows.get(k) else { return };
            mid(*b)
        } else {
            let Some(k) = BUTTONS.iter().position(|b| b.eq_ignore_ascii_case(a)) else { return };
            mid(l.cut_btns[k])
        };
        self.pointer = (at.0 * l.k, at.1 * l.k);
        self.inv_click(false, false);
        self.inv_release();
        self.shift = was;
    }

    /// The pointer moved with the cutter's view pressed: once it is a drag, the view turns with it (not the shape).
    pub(crate) fn cutter_slide(&mut self) {
        let k = self.inv_layout().k;
        let p = (self.pointer.0 / k, self.pointer.1 / k);
        let Some(c) = self.cutter.as_mut() else { return };
        let Some((start, last)) = c.drag else { return };
        if moved((start, p)) {
            c.yaw -= (p.0 - last.0) * 0.6;
            c.pitch = (c.pitch + (p.1 - last.1) * 0.6).clamp(-89.0, 89.0);
            c.drag = Some((start, p));
        }
    }
}

/// The view's axes in the shape's (x, y up, z): towards the eye, the screen's right and its up.
fn axes((yaw, pitch): (f32, f32)) -> (Vec3, Vec3, Vec3) {
    let (y, p) = (yaw.to_radians(), pitch.to_radians());
    let c = Vec3::new(p.cos() * y.sin(), p.sin(), p.cos() * y.cos());
    let r = Vec3::Y.cross(c).normalize();
    (c, r, c.cross(r))
}

/// Cube hit first at view (u, v), -1 to 1, v up: its side 0 to 5 (+x -x +y -y +z -z), and where on it, 0 to 1.
pub(crate) fn hit(shape: &Shape, look: (f32, f32), u: f32, v: f32) -> Option<([usize; 3], usize, [f32; 2])> {
    let (c, r, up) = axes(look);
    let mid = Vec3::splat(N as f32 / 2.0);
    let o = mid + (r * u + up * v) * HALF + c * 40.0;
    let d = -c;
    // into the cube's box, then cell by cell (Amanatides and Woo)
    let inv = d.recip();
    let (t0, t1) = ((Vec3::ZERO - o) * inv, (Vec3::splat(N as f32) - o) * inv);
    let (near, far) = (t0.min(t1).max_element(), t0.max(t1).min_element());
    if near > far || far < 0.0 {
        return None;
    }
    let t = near.max(0.0) + 1e-4;
    let p = o + d * t;
    let mut cell = p.floor().clamp(Vec3::ZERO, Vec3::splat(N as f32 - 1.0)).as_ivec3();
    let step = d.signum().as_ivec3();
    let next = |a: usize| if d[a] > 0.0 { cell[a] as f32 + 1.0 } else { cell[a] as f32 };
    let mut tmax = Vec3::from_array([0, 1, 2].map(|a| if d[a] == 0.0 { f32::INFINITY } else { (next(a) - o[a]) * inv[a] }));
    let delta = inv.abs();
    // the side entered by: the axis the box was entered across last
    let enter = t0.min(t1);
    let mut side = (0..3).max_by(|&a, &b| enter[a].total_cmp(&enter[b])).unwrap();
    let mut t_in = t;
    loop {
        if (0..3).any(|a| !(0..N as i32).contains(&cell[a])) {
            return None;
        }
        let at = cell.to_array().map(|v| v as usize);
        if shape.get(at[0], at[1], at[2]) {
            let face = side * 2 + usize::from(d[side] > 0.0);
            let q = o + d * t_in - cell.as_vec3();
            let (a, b) = match side {
                0 => (q.z, q.y),
                1 => (q.x, q.z),
                _ => (q.x, q.y),
            };
            return Some((at, face, [a.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]));
        }
        side = (0..3).min_by(|&a, &b| tmax[a].total_cmp(&tmax[b])).unwrap();
        t_in = tmax[side];
        cell[side] += step[side];
        tmax[side] += delta[side];
    }
}

/// `shape` seen from `look`, orthographic, `n` x `n`: each cube side in its block's paint where it lies (tops on tops,
/// sides on sides), shaded by facing, dark lines where cubes meet, `hover` cubes lit; lines are the grain's.
pub(crate) fn picture(shape: &Shape, n: u16, look: (f32, f32), paint: [Option<Pixels>; 2], rgb: [u8; 3], hover: Option<Hover>) -> Sprite {
    let mut runs: Vec<(u16, u16, u16, [u8; 4])> = Vec::new();
    for y in 0..n {
        for x in 0..n {
            let (u, v) = ((x as f32 + 0.5) / n as f32 * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / n as f32 * 2.0);
            let Some((at, face, [a, b])) = hit(shape, look, u, v) else { continue };
            let side = face / 2;
            let texel = |p: &Pixels, i: usize, k: usize| p[k.min(15) * 16 + i.min(15)];
            let c = match (side, paint) {
                (1, [Some(t), _]) => texel(&t, at[0], at[2]),
                (_, [_, Some(s)]) | (_, [Some(s), None]) => texel(&s, if side == 0 { at[2] } else { at[0] }, N - 1 - at[1]),
                _ => [rgb[0], rgb[1], rgb[2], 255],
            };
            let shade = [0.8, 0.8, 1.0, 0.55, 0.9, 0.7][face];
            let [ia, ib] = [[2, 1], [0, 2], [0, 1]][side];
            let g = |v: f32, i: usize| ((at[i] % GRAIN) as f32 + v) / GRAIN as f32;
            let (a, b) = (g(a, ia), g(b, ib));
            let line = if a < 0.06 || a > 0.94 || b < 0.06 || b > 0.94 { 0.8 } else { 1.0 };
            let lit = hover.is_some_and(|(lo, hi)| (0..3).all(|m| (lo[m]..hi[m]).contains(&at[m])));
            let k = shade * line;
            let px = [0, 1, 2].map(|m| {
                let v = c[m] as f32 * k;
                (if lit { v * 0.5 + 255.0 * 0.5 * [1.0, 0.45, 0.3][m] } else { v }).min(255.0) as u8
            });
            let px = [px[0], px[1], px[2], 255];
            match runs.last_mut() {
                Some(r) if r.1 == y && r.0 + r.2 == x && r.3 == px => r.2 += 1,
                _ => runs.push((x, y, 1, px)),
            }
        }
    }
    let wet = vec![false; runs.len()];
    Sprite { n, runs, wet }
}

/// Where cube `at`'s middle shows in the view, (u, v) each -1 to 1 (a script's pointer put on it).
pub(crate) fn seen_at(look: (f32, f32), at: [usize; 3]) -> (f32, f32) {
    let (_, r, up) = axes(look);
    let p = Vec3::from(at.map(|v| v as f32 + 0.5)) - Vec3::splat(N as f32 / 2.0);
    (p.dot(r) / HALF, p.dot(up) / HALF)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From the front, the middle ray hits the +z side of the front cube; a slab fills the lower half only.
    #[test]
    fn the_view_hits_the_front_cube_and_a_slab_shows_its_lower_half() {
        let front = (0.0, 0.0);
        let (at, face, _) = hit(&Shape::FULL, front, 0.01, 0.01).expect("the middle hits the block");
        assert_eq!((at[2], face), (N - 1, 4), "the front cube, on its +z side");
        let slab = Shape::preset("slab").unwrap();
        assert!(hit(&slab, front, 0.0, -0.3).is_some(), "the lower half is there");
        assert!(hit(&slab, front, 0.0, 0.3).is_none(), "the upper half is empty");
        let pic = picture(&slab, 32, front, [None, None], [200, 100, 50], None);
        assert!(pic.at(16, 22).is_some() && pic.at(16, 10).is_none(), "the picture shows the lower half alone");
    }

    /// Click: the grain's cube round the hit; shift: its layer across that side; presets lie on the grain.
    #[test]
    fn a_click_takes_a_grain_cube_and_shift_its_layer() {
        assert_eq!(reach([5, 0, 15], 4, false), ([4, 0, 14], [6, 2, 16]));
        assert_eq!(reach([5, 0, 15], 4, true), ([0, 0, 14], [16, 16, 16]), "hit on +z: the front layer");
        assert_eq!(reach([5, 3, 15], 2, true), ([0, 2, 0], [16, 4, 16]), "hit on +y: a level");
        for p in engine::cut::PRESETS {
            let s = Shape::preset(p).unwrap();
            for (x, y, z) in engine::cut::cubes() {
                let (lo, _) = reach([x, y, z], 0, false);
                assert_eq!(s.get(x, y, z), s.get(lo[0], lo[1], lo[2]), "{p} at {x} {y} {z}");
            }
        }
    }

    /// `seen_at` on a cube's middle is that cube if unblocked, from any look; a script's cube click takes it.
    #[test]
    fn a_cube_seen_at_its_place_is_hit_there() {
        let stairs = Shape::preset("stairs").unwrap();
        for look in [(YAW, PITCH), (-120.0, 50.0), (200.0, 10.0)] {
            let top = engine::cut::cubes().filter(|&(x, y, z)| stairs.get(x, y, z)).max_by_key(|&(x, y, z)| (y, x + z)).unwrap();
            let mut s = Shape::default();
            s.set(top.0, top.1, top.2, true);
            let (u, v) = seen_at(look, [top.0, top.1, top.2]);
            assert_eq!(hit(&s, look, u, v).map(|h| h.0), Some([top.0, top.1, top.2]), "{look:?}");
        }
    }
}
