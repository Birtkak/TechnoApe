//! The ship check (ADR 0614; the developer, 2026-12-23): while a ship stands on its pad with its pilot at the helm, a drawing of it beside the
//! countdown, from behind and from the side: what is engine, tank and seat in it, where the middle of its weight is, and an arrow for each
//! engine's push. The words are the launch checklist's "Balance" and "Reach" lines (`liftoff.rs`).
use crate::app::App;
use crate::hud::{self, Paint, LINE};
use engine::rigid::Rigid;
use engine::ship::{Pad, SHIPS};
use engine::trim::{cells, pushes, Shown};
use glam::{DVec3, IVec3, Vec2};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 1.0];
const YELLOW: [f32; 4] = [1.0, 0.92, 0.25, 1.0];
const GREEN: [f32; 4] = [0.45, 0.95, 0.55, 1.0];
const WHITE: [f32; 4] = [0.95, 0.96, 0.98, 1.0];
const GREY: [f32; 4] = [0.66, 0.71, 0.78, 1.0];
const HULL: [f32; 4] = [0.34, 0.39, 0.46, 0.9];
const TANK: [f32; 4] = [0.30, 0.55, 0.85, 1.0];
const ENGINE: [f32; 4] = [0.95, 0.52, 0.20, 1.0];
const LEAK: [f32; 4] = [1.0, 0.16, 0.12, 1.0];
const SEAT: [f32; 4] = [0.35, 0.90, 0.95, 1.0];
/// The panel's width, the least it is any use at, and what is kept free either side of the middle, where the ship stands.
const WIDE: f32 = 300.0;
const LEAST: f32 = 190.0;
const COUNT: f32 = 150.0;
/// An arrow's length for the strongest engine aboard, pixels, and its shaft's width.
const ARROW: f32 = 30.0;
const SHAFT: f32 = 4.0;

/// The panel as last drawn, and what of: walking a big ship's cells takes milliseconds, and it stands still on its pad.
#[derive(Default)]
pub(crate) struct Drawn(RefCell<Option<((u32, Shown, f32, f32, f32, u64), Vec<hud::Rect>)>>);

/// A cell's colour, and which shows when several lie behind each other: what flies the ship before its walls. A piece of a large engine or tank
/// looks as its heart does.
fn look(m: u16) -> (u8, [f32; 4]) {
    let heart = engine::multiblocks::formed(m).map_or(m, |p| p.cells[0].1[0].formed(0));
    match SHIPS.of(heart) {
        Some(p) if p.thrust > 0.0 || p.side > 0.0 => (4, ENGINE),
        Some(p) if p.helm => (3, SEAT),
        Some(p) if p.fuel > 0.0 => (if p.engine.is_empty() { 2 } else { 4 }, if p.engine.is_empty() { TANK } else { ENGINE }),
        _ => (1, HULL),
    }
}

/// A ship seen along one way across: `right` is the way that is right on the drawing.
/// `leak`: the cells its air gets out at, marked over all else.
fn view(p: &mut Paint, b: &Rigid, t: &Shown, leak: &[IVec3], right: DVec3, at: [f32; 4]) {
    let [x, y, w, h] = at;
    let along = |v: DVec3| Vec2::new(v.dot(right) as f32, v.z as f32);
    // the drawing's cells, and the ends of the ship on it
    let (mut seen, mut lo, mut hi) = (BTreeMap::new(), Vec2::MAX, Vec2::MIN);
    for (c, m) in cells(b) {
        let q = along(c.as_dvec3() + 0.5);
        (lo, hi) = (lo.min(q - 0.5), hi.max(q + 0.5));
        let l = look(m);
        let e = seen.entry((q.y.floor() as i32, q.x.floor() as i32)).or_insert(l);
        if l.0 > e.0 {
            *e = l;
        }
    }
    if seen.is_empty() {
        return;
    }
    let size = hi - lo;
    // (room round it for the arrows)
    let px = ((w - 2.0 * ARROW - 8.0) / size.x).min((h - ARROW - 8.0) / size.y).min(14.0);
    let (x0, y0) = (x + (w - size.x * px) / 2.0, y + 4.0 + (h - ARROW - 8.0 + size.y * px) / 2.0);
    let on = |q: Vec2| (x0 + (q.x - lo.x) * px, y0 - (q.y - lo.y) * px);
    // (cells of one colour side by side as one)
    let mut run: Option<((i32, i32), i32, [f32; 4])> = None;
    let mut lay = |r: Option<((i32, i32), i32, [f32; 4])>| {
        if let Some(((row, col), n, c)) = r {
            let (a, top) = on(Vec2::new(col as f32, row as f32 + 1.0));
            p.rect(a, top, n as f32 * px, px, c, 0);
        }
    };
    for (&(row, col), &(_, c)) in &seen {
        match &mut run {
            Some((k, n, d)) if k.0 == row && k.1 + *n == col && *d == c => *n += 1,
            _ => {
                lay(run);
                run = Some(((row, col), 1, c));
            }
        }
    }
    lay(run);
    let holes: BTreeSet<(i32, i32)> = leak.iter().map(|c| along(c.as_dvec3() + 0.5)).map(|q| (q.y.floor() as i32, q.x.floor() as i32)).collect();
    for (row, col) in holes {
        let (a, top) = on(Vec2::new(col as f32, row as f32 + 1.0));
        p.rect(a, top, px, px, LEAK, 0);
    }
    // an arrow for each engine that is one on this drawing: up from under it, or from the side for a side thruster
    let mut arrows: BTreeMap<(i32, i32, i32), f64> = BTreeMap::new();
    for (c, m) in cells(b) {
        let Some((way, n)) = pushes(m, t.flip) else { continue };
        let (q, s) = (along(c.as_dvec3() + 0.5), way.dot(right).round() as i32);
        // (one that pushes to or from who looks has no arrow here)
        if way.z > 0.0 || s != 0 {
            *arrows.entry((s, q.x.floor() as i32, if s == 0 { 0 } else { q.y.floor() as i32 })).or_default() += n;
        }
    }
    let most = |side: bool| arrows.iter().filter(|a| (a.0 .0 != 0) == side).map(|a| *a.1).fold(1.0, f64::max);
    let (up, across) = (most(false), most(true));
    for (&(s, col, row), &n) in &arrows {
        let q = Vec2::new(col as f32 + 0.5, row as f32 + 0.5);
        if s == 0 {
            let long = (ARROW * (0.4 + 0.6 * (n / up) as f32)).round();
            arrow(p, on(Vec2::new(q.x, lo.y)), [0.0, -1.0], long);
        } else {
            let from = on(Vec2::new(if s > 0 { lo.x } else { hi.x }, q.y));
            arrow(p, from, [s as f32, 0.0], (ARROW * (0.4 + 0.6 * (n / across) as f32)).round());
        }
    }
    // the middle of the push, a line up through the ship, and the middle of its weight
    let mid = along(glam::Vec3::from_array(t.mid).as_dvec3());
    let push = mid.x - along(DVec3::new(t.off[0] as f64, t.off[1] as f64, 0.0)).x;
    let ((a, top), (_, foot)) = (on(Vec2::new(push, hi.y)), on(Vec2::new(push, lo.y)));
    let mut y = top;
    while y < foot {
        p.rect(a - 0.5, y, 1.0, 4.0_f32.min(foot - y), AMBER, 0);
        y += 8.0;
    }
    let (a, m) = on(mid);
    for (r, c) in [(6.0, [0.0, 0.0, 0.0, 1.0]), (5.0, YELLOW)] {
        p.rect(a - r, m - r + 3.0, 2.0 * r, 2.0 * r - 6.0, c, 0);
        p.rect(a - r + 3.0, m - r, 2.0 * r - 6.0, 2.0 * r, c, 0);
    }
}

/// An arrow that ends at `tip`, `long` pixels, pointing `way`.
fn arrow(p: &mut Paint, tip: (f32, f32), way: [f32; 2], long: f32) {
    let head = 6.0;
    for k in 0..long as i32 {
        let d = k as f32;
        let half = if d < head { 1.0 + d } else { SHAFT / 2.0 };
        let (x, y) = (tip.0 - way[0] * (d + 1.0), tip.1 - way[1] * (d + 2.0));
        if way[0] == 0.0 {
            p.rect(x - half, y, 2.0 * half, 1.0, ENGINE, 0);
        } else {
            p.rect(x, y - half, 1.0, 2.0 * half, ENGINE, 0);
        }
    }
}

/// The panel at the right of the screen, ended over `under`: nothing where there is no room beside the ship.
fn panel(p: &mut Paint, b: &Rigid, t: &Shown, leak: &[IVec3], under: f32) {
    let w = WIDE.min(p.w / 2.0 - COUNT - 16.0).floor();
    let foot = if leak.is_empty() { 3.0 } else { 4.0 } * LINE + 12.0;
    let h = (w * 1.9 + LINE + foot).min(p.h - 200.0).min(under - 16.0).floor();
    let each = ((h - LINE - 12.0 - foot) / 2.0).floor();
    if w < LEAST || each < 90.0 {
        return;
    }
    let (x, y) = (p.w - w - 16.0, ((p.h - h) * 0.45).min(under - h).max(16.0).round());
    p.rect(x, y, w, h, [0.03, 0.04, 0.06, 0.72], 0);
    let even = t.even > 0.999;
    p.rect(x + w - 3.0, y, 3.0, h, if even { GREEN } else { AMBER }, 0);
    p.text(x + 12.0, y + 8.0, "YOUR SHIP", AMBER);
    let nose = DVec3::new(t.nose[0] as f64, t.nose[1] as f64, 0.0);
    for (k, (say, right)) in [("From behind", nose.cross(DVec3::Z)), ("From the side", nose)].into_iter().enumerate() {
        let top = y + LINE + 12.0 + k as f32 * each;
        p.text(x + 12.0, top, say, GREY);
        view(p, b, t, leak, right, [x + 6.0, top + LINE, w - 12.0, each - LINE]);
    }
    let foot = y + h - foot;
    p.rect(x + 14.0, foot + 4.0, 8.0, 8.0, YELLOW, 0);
    p.text(x + 28.0, foot, "Middle of its weight", WHITE);
    p.rect(x + 14.0, foot + LINE + 4.0, 8.0, 8.0, ENGINE, 0);
    p.text(x + 28.0, foot + LINE, "Engines, and push", WHITE);
    let say = if even { "Even".to_string() } else { format!("Lopsided: handles {:.0} %", t.even * 100.0) };
    p.text(x + 12.0, foot + 2.0 * LINE + 2.0, &say, if even { GREEN } else { AMBER });
    if !leak.is_empty() {
        p.rect(x + 14.0, foot + 3.0 * LINE + 6.0, 8.0, 8.0, LEAK, 0);
        p.text(x + 28.0, foot + 3.0 * LINE + 2.0, "Air gets out here", LEAK);
    }
}

impl App {
    pub(crate) fn shipcheck_draw(&self, p: &mut Paint) {
        let Some((h, t)) = self.helm.as_ref().filter(|h| h.pad != Pad::Off && !self.liftoff.leaving(h.body, std::time::Instant::now())).and_then(|h| Some((h, h.trim?))) else { return };
        let Some(b) = self.world.rigid.get(h.body) else { return };
        // (its cells are walked for a leak again only when the checklist says something else of its air)
        let under = self.foot_right(p.w, p.h, WIDE);
        let (of, mut kept) = ((h.body, t, p.w, p.h, under, self.liftoff.air()), self.shipcheck.0.borrow_mut());
        if kept.as_ref().is_none_or(|k| k.0 != of) {
            let mut own = Paint::new(p.w, p.h);
            let leak = engine::leak::find(b).map_or(Vec::new(), |l| l.spots);
            panel(&mut own, b, &t, &leak, under);
            *kept = Some((of, own.out));
        }
        p.out.extend(kept.iter().flat_map(|k| &k.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::blocks::{AIR, BLOCKS};
    use engine::trim::Trim;
    use glam::DQuat;

    /// A ship with its tanks all on one side, drawn at every size of the screen: all on it, clear of the ship, and the middle of its weight left
    /// of its engine from behind when that is the side its tanks are on.
    #[test]
    fn the_drawing_shows_where_the_weight_is() {
        let dims = IVec3::new(7, 9, 12);
        let mut all = engine::rigid::Bodies::default();
        let id = all.spawn(dims, vec![BLOCKS.id("ship hull"); (7 * 9 * 12) as usize], DVec3::ZERO, DQuat::IDENTITY, false);
        let mut b = all.get(id).unwrap().clone();
        for (k, m) in b.cells.iter_mut().enumerate() {
            let c = IVec3::new(k as i32 % 7, k as i32 / 7 % 9, k as i32 / 63);
            let name = if c == IVec3::new(3, 4, 0) { "ship engine" } else if c == IVec3::new(3, 0, 5) { "side thruster 1" } else if c.y > 5 && c.z > 2 { "fuel tank" } else { "ship hull" };
            *m = if c.z == 0 && c != IVec3::new(3, 4, 0) { AIR } else { BLOCKS.id(name) };
        }
        let t = Trim::of(&b, false);
        // (its nose along x: y is its left)
        assert_eq!(t.heavy(DVec3::X), Some("left"));
        let shown = Shown { mid: t.mid.as_vec3().to_array(), nose: [1.0, 0.0], off: t.off.as_vec2().to_array(), even: t.even as f32, flip: false };
        let mut drawn = 0;
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            let mut p = Paint::new(w, h);
            panel(&mut p, &b, &shown, &[], h);
            assert!(p.out.iter().all(|r| r.xy.iter().all(|c| (-1.0..=1.0).contains(c)) && r.xy[0] * w / 2.0 > COUNT), "{w} x {h}");
            assert!(p.out.len() < 4000, "{}", p.out.len());
            drawn += !p.out.is_empty() as usize;
            let middle = |c: [f32; 4]| p.out.iter().filter(|r| r.colour == c).map(|r| (r.xy[0] + r.xy[2]) / 2.0).next();
            if let (Some(mid), Some(line)) = (middle(YELLOW), p.out.iter().filter(|r| r.colour == AMBER && r.glyph == 0).map(|r| (r.xy[0] + r.xy[2]) / 2.0).nth(1)) {
                assert!(mid < line, "{w} x {h}: the weight is left of the push");
            }
        }
        assert!(drawn > 0);
        // a hole two blocks tall in its left wall: seen from behind both blocks at the left, from the side as well, and in the list under them
        let leak = [IVec3::new(3, 8, 6), IVec3::new(3, 8, 7)];
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            let (mut plain, mut p) = (Paint::new(w, h), Paint::new(w, h));
            panel(&mut plain, &b, &shown, &[], h);
            panel(&mut p, &b, &shown, &leak, h);
            let red: Vec<_> = p.out.iter().filter(|r| r.colour == LEAK && r.glyph == 0).collect();
            assert!(p.out.iter().all(|r| r.xy.iter().all(|c| (-1.0..=1.0).contains(c))), "{w} x {h}");
            assert!(!plain.out.iter().any(|r| r.colour == LEAK) && (red.len() == 5 || p.out.is_empty()), "{w} x {h}: {}", red.len());
            if let (Some(hole), Some(mid)) = (red.first(), p.out.iter().find(|r| r.colour == YELLOW)) {
                assert!(hole.xy[0] < mid.xy[0], "{w} x {h}: on the left from behind");
            }
        }
        // over the radiation of a world without air, a storm's line under it too: on the pad on Luna the reading ran into it
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            for storm in [false, true] {
                let mut p = Paint::new(w, h);
                let rad = crate::hud::radiation_y(h, storm, 0);
                panel(&mut p, &b, &shown, &leak, rad - 10.0);
                let (top, foot) = p.out.iter().fold((h, 0.0f32), |(a, b), r| (a.min((1.0 - r.xy[3]) / 2.0 * h), b.max((1.0 - r.xy[1]) / 2.0 * h)));
                assert!(top >= 15.0 && foot <= rad - 3.0, "{w} x {h}: {top} to {foot}, the readout at {rad}");
                assert!(!p.out.is_empty() || h < 700.0, "{w} x {h}: no drawing");
            }
        }
    }
}
