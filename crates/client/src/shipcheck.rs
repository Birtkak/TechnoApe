//! The ship check (ADR 0614; the developer, 2026-12-23; drawn anew 2026-12-26: "super ugly and unclear"): while a craft stands on the ground with
//! its pilot at the helm, a picture of it beside the list, cut open and seen from its right side and from behind, made from its own blocks and models.
//! What flies it shows through its walls, framed in a colour and named; for a ship also where the middle of its weight is, and which way to move it
//! when that is not over the engines. The words are the launch checklist's "Balance" line too (`liftoff.rs`).
use crate::app::App;
use crate::guide::{Cam, Canvas, Looks, Pic};
use crate::hud::{self, Paint, LINE};
use engine::airship::AIRSHIPS;
use engine::blocks::BLOCKS;
use engine::guides::Scene;
use engine::rigid::Rigid;
use engine::ship::{Helm, Pad, SHIPS};
use engine::trim::{cells, pushes, Shown};
use glam::{DVec3, IVec3, Vec2, Vec3};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 1.0];
const YELLOW: [f32; 4] = [1.0, 0.92, 0.25, 1.0];
const GREEN: [f32; 4] = [0.45, 0.95, 0.55, 1.0];
const GREY: [f32; 4] = [0.66, 0.71, 0.78, 1.0];
const DARK: [f32; 4] = [0.05, 0.06, 0.08, 1.0];
/// What the picture stands on: lighter than a dark hull, darker than a light one.
const STAGE: [f32; 4] = [0.20, 0.27, 0.36, 0.95];
const GROUND: [f32; 4] = [0.42, 0.48, 0.55, 1.0];
/// The panel's most and least width, and what is kept free either side of the middle, where the craft stands.
const WIDE: f32 = 420.0;
const LEAST: f32 = 240.0;
const COUNT: f32 = 140.0;
/// Its top, under the pilot's strip, and what is kept free under it, over the hotbar.
const TOP: f32 = 176.0;
const BAR: f32 = 130.0;
/// Pixels a metre: no larger than this, and a picture smaller than that is no use.
const PX_MOST: f32 = 30.0;
const PX_LEAST: f32 = 1.0;
/// Room round the craft in its picture, m.
const ROUND: f32 = 0.6;
/// The column of the names, with the small picture over them, and that picture's most and least height, px.
const NAMES: f32 = 128.0;
const SMALL: (f32, f32) = (130.0, 48.0);

/// What a craft is flown by, in the order the names are looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Seat,
    Fuel,
    Engine,
    Propeller,
    Motor,
    Burner,
    Leak,
}

impl Kind {
    const ALL: [Kind; 7] = [Kind::Seat, Kind::Fuel, Kind::Engine, Kind::Propeller, Kind::Motor, Kind::Burner, Kind::Leak];

    fn colour(self) -> [f32; 4] {
        match self {
            Kind::Seat => [0.35, 0.92, 0.95, 1.0],
            Kind::Fuel => [0.45, 0.70, 1.0, 1.0],
            Kind::Engine | Kind::Propeller => [1.0, 0.60, 0.26, 1.0],
            Kind::Motor => [0.80, 0.66, 1.0, 1.0],
            Kind::Burner => [1.0, 0.50, 0.42, 1.0],
            Kind::Leak => [1.0, 0.22, 0.16, 1.0],
        }
    }

    fn name(self, floats: bool) -> &'static str {
        match self {
            Kind::Seat if floats => "Wheel",
            Kind::Seat => "Cockpit",
            Kind::Fuel => "Fuel",
            Kind::Engine => "Engines",
            Kind::Propeller => "Propellers",
            Kind::Motor => "Motor",
            Kind::Burner => "Burner",
            Kind::Leak => "Air leak",
        }
    }
}

/// What block `m` does aboard; None: it is only built with. A piece of a large engine or tank does what its heart does.
fn does(m: u16, floats: bool) -> Option<Kind> {
    let heart = engine::multiblocks::formed(m).map_or(m, |p| p.cells[0].1[0].formed(0));
    if let Some(p) = AIRSHIPS.of(m).filter(|_| floats) {
        return Some(if p.pushes > 0.0 { Kind::Propeller } else if p.turns > 0 { Kind::Motor } else { Kind::Burner });
    }
    match SHIPS.of(heart)? {
        p if p.helm => Some(Kind::Seat),
        p if p.thrust > 0.0 || p.side > 0.0 || p.fuel > 0.0 && !p.engine.is_empty() => Some(Kind::Engine),
        p if p.fuel > 0.0 => Some(Kind::Fuel),
        _ => None,
    }
}

/// Whether helm `h`'s craft stands on the ground, to be looked over before it leaves: a ship before its lift-off, an airship at rest.
pub(crate) fn stands(h: &Helm) -> bool {
    h.pad != Pad::Off || h.bag.is_some_and(|b| b.ground <= 1.0 && h.speed < 0.1)
}

/// One picture of the craft: which way is right on it, its stage (UI px), the craft's lowest corner on it, px a metre and where that corner is.
#[derive(Clone, Copy, Debug)]
struct Side {
    right: DVec3,
    stage: [f32; 4],
    lo: Vec2,
    hi: Vec2,
    px: f32,
    at: Vec2,
}

impl Side {
    fn new(right: DVec3, stage: [f32; 4], [lo, hi]: [Vec2; 2], px: f32) -> Side {
        let foot = stage[1] + stage[3] - ROUND * px - 2.0;
        Side { right, stage, lo, hi, px, at: Vec2::new((stage[0] + (stage[2] - (hi.x - lo.x) * px) / 2.0).round(), foot.round()) }
    }

    /// Point `v` of the craft as this picture has it: to the right and up, m.
    fn along(&self, v: DVec3) -> Vec2 {
        Vec2::new(v.dot(self.right) as f32, v.z as f32)
    }

    /// Where that is on the screen.
    fn on(&self, q: Vec2) -> (f32, f32) {
        (self.at.x + (q.x - self.lo.x) * self.px, self.at.y - (q.y - self.lo.y) * self.px)
    }

    /// The camera that sees it so, `ui` window pixels to a UI pixel.
    fn cam(&self, ui: f32) -> Cam {
        let [x, y, w, h] = self.stage;
        let mid = Vec2::new(self.lo.x + (x + w / 2.0 - self.at.x) / self.px, self.lo.y + (self.at.y - y - h / 2.0) / self.px);
        let (r, u) = (grid(self.right), Vec3::Y);
        Cam { r, u, e: r.cross(u), mid: r * mid.x + u * mid.y, scale: self.px * ui, w: (w * ui) as usize, h: (h * ui) as usize }
    }
}

/// A way in the craft's cells (z up) as the guides' pictures have it (y up; their x is the grid's j and their z its i).
fn grid(v: DVec3) -> Vec3 {
    Vec3::new(v.y as f32, v.z as f32, v.x as f32)
}

/// How high over its cell's floor a block of the craft reaches, m: its model's top (a ship's nose is one block and seven metres of model).
type Tops<'a> = &'a dyn Fn(u16) -> f32;

/// The least corner and the furthest of `b` seen with `right` to the right.
fn ends(b: &Rigid, right: DVec3, tops: Tops) -> Option<[Vec2; 2]> {
    let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
    for (c, m) in cells(b) {
        let q = Vec2::new((c.as_dvec3() + 0.5).dot(right) as f32, c.z as f32);
        (lo, hi) = (lo.min(q - Vec2::X * 0.5), hi.max(q + Vec2::new(0.5, tops(m).max(1.0))));
    }
    (lo.x < hi.x).then_some([lo, hi])
}

/// The two pictures inside `at`: from the side as large as it fits, and at its upper left, over room for `names` names, a small one from behind;
/// `behind`: the large one from behind and the small one from the side.
/// Under each is a line for the words. Where it is too low for both (over a storm's warning) the large one alone.
fn lay_out(b: &Rigid, nose: DVec3, tops: Tops, at: [f32; 4], names: usize, behind: bool) -> Option<Vec<Side>> {
    let [x, y, w, h] = at;
    let across = nose.cross(DVec3::Z);
    let rights = if behind { [across, nose] } else { [nose, across] };
    let e = [ends(b, rights[0], tops)?, ends(b, rights[1], tops)?];
    let wide = e.map(|[lo, hi]| hi.x - lo.x + 2.0 * ROUND);
    let high = e[0][1].y - e[0][0].y + 2.0 * ROUND;
    let (big, named) = (w - NAMES - 8.0, names as f32 * LINE);
    let listed = LINE + 8.0 + named;
    let px = (big / wide[0]).min((h - LINE - 2.0) / high).min(PX_MOST);
    if px < PX_LEAST || h < named + LINE {
        return None;
    }
    let first = |tall: f32| Side::new(rights[0], [x + NAMES + 8.0, y, big, tall], e[0], px);
    if h < listed + SMALL.1 + LINE {
        return Some(vec![first((high * px + 2.0).max(named).min(h - LINE).floor())]);
    }
    // (as high as the craft, and no less than the names beside it take)
    let small = (NAMES / wide[1]).min(SMALL.0 / high).min(px);
    let tall = (high * px + 2.0).max(listed + (high * small + 2.0).max(SMALL.1)).min(h - LINE).floor();
    let room = (tall - listed).min(SMALL.0);
    let small = small.min((room - 2.0) / high);
    Some(vec![first(tall), Side::new(rights[1], [x, y, NAMES, (high * small + 2.0).max(SMALL.1).min(room).floor()], e[1], small)])
}

/// The cells of one picture that `kind` covers, (row, column).
type Shape = BTreeSet<(i32, i32)>;

fn shape(s: &Side, at: impl Iterator<Item = IVec3>) -> Shape {
    at.map(|c| s.along(c.as_dvec3() + 0.5)).map(|q| (q.y.floor() as i32, q.x.floor() as i32)).collect()
}

/// A line round `shape`, inside its edge.
fn frame(p: &mut Paint, s: &Side, shape: &Shape, c: [f32; 4]) {
    let t = if s.px < 12.0 { 1.0 } else { 2.0 };
    for &(row, col) in shape {
        let ((x, y), (x1, y1)) = (s.on(Vec2::new(col as f32, row as f32 + 1.0)), s.on(Vec2::new(col as f32 + 1.0, row as f32)));
        let (x, y, x1, y1) = (x.round(), y.round(), x1.round(), y1.round());
        let open = |r: i32, k: i32| !shape.contains(&(row + r, col + k));
        if open(1, 0) {
            p.rect(x, y, x1 - x, t, c, 0);
        }
        if open(-1, 0) {
            p.rect(x, y1 - t, x1 - x, t, c, 0);
        }
        if open(0, -1) {
            p.rect(x, y, t, y1 - y, c, 0);
        }
        if open(0, 1) {
            p.rect(x1 - t, y, t, y1 - y, c, 0);
        }
    }
}

/// Half the size of the sign for the middle of its weight on `s`, px.
fn size(s: &Side) -> i32 {
    if s.px < 12.0 { 6 } else { 9 }
}

/// The sign for the middle of a weight: a disc in quarters, dark and yellow.
fn weight(p: &mut Paint, (x, y): (f32, f32), r: i32) {
    let (x, y) = (x.round(), y.round());
    let half = |k: i32, r: f32| (r * r - (k as f32 + 0.5).powi(2)).max(0.0).sqrt().round();
    for k in -r..r {
        let (out, own) = (half(k, r as f32), if (1 - r..r - 1).contains(&k) { half(k, r as f32 - 1.5) } else { 0.0 });
        p.rect(x - out, y + k as f32, 2.0 * out, 1.0, DARK, 0);
        p.rect(if k < 0 { x } else { x - own }, y + k as f32, own, 1.0, YELLOW, 0);
    }
}

/// An arrow from `from`, `long` px along the screen's `way`.
fn arrow(p: &mut Paint, from: (f32, f32), way: f32, long: f32, c: [f32; 4]) {
    let head = 6.0_f32.min(long);
    p.rect(if way > 0.0 { from.0 } else { from.0 - long + head }, from.1 - 1.0, long - head, 3.0, c, 0);
    for k in 0..head as i32 {
        let half = head - k as f32;
        let x = from.0 + way * (long - head + k as f32) - if way < 0.0 { 1.0 } else { 0.0 };
        p.rect(x, from.1 + 0.5 - half, 1.0, 2.0 * half, c, 0);
    }
}

/// What is laid over one picture: the frames of what flies the craft, the push of its side thrusters, the middle of its weight and the line it
/// belongs on.
fn marks(p: &mut Paint, b: &Rigid, s: &Side, shapes: &[(Kind, Shape)], t: Option<&Shown>) {
    let [x, _, w, _] = s.stage;
    p.rect(x, s.at.y, w, 2.0, GROUND, 0);
    for (k, shape) in shapes {
        frame(p, s, shape, k.colour());
    }
    let Some(t) = t else { return };
    let mut had = BTreeSet::new();
    for (c, m) in cells(b) {
        let Some((way, _)) = pushes(m, t.flip).filter(|p| p.0.z == 0.0) else { continue };
        let (q, way) = (s.along(c.as_dvec3() + 0.5), way.dot(s.right).round() as f32);
        // (one that pushes to or from who looks has no arrow here)
        if way != 0.0 && had.insert((q.y.floor() as i32, way as i32)) {
            let from = s.on(Vec2::new(if way > 0.0 { s.hi.x } else { s.lo.x }, q.y));
            arrow(p, (from.0 + 2.0 * way, from.1), way, s.px.clamp(8.0, 16.0), Kind::Engine.colour());
        }
    }
    let mid = s.along(Vec3::from_array(t.mid).as_dvec3());
    let push = mid.x - s.along(DVec3::new(t.off[0] as f64, t.off[1] as f64, 0.0)).x;
    let ((line, top), (at, y)) = (s.on(Vec2::new(push, s.hi.y)), s.on(mid));
    let c = if even(t) { GREEN } else { AMBER };
    let mut k = top;
    while k < s.at.y {
        p.rect(line.round() - 1.0, k, 2.0, 5.0_f32.min(s.at.y - k), c, 0);
        k += 9.0;
    }
    // (the way its weight has to go, over it)
    let far = line - at;
    if !even(t) && far.abs() > 3.0 {
        arrow(p, (at, y - 2.0 * size(s) as f32), far.signum(), far.abs().max(24.0), AMBER);
    }
    weight(p, (at, y), size(s));
}

fn even(t: &Shown) -> bool {
    t.even > 0.999
}

/// How far the middle of its weight is ahead of its engines and to their right, m.
fn off(t: &Shown) -> (f32, f32) {
    let (nose, off) = (Vec2::from_array(t.nose), Vec2::from_array(t.off));
    (off.dot(nose), off.dot(Vec2::new(nose.y, -nose.x)))
}

/// Whether its weight is off to a side more than ahead or behind: only a picture from behind shows that.
fn aside(t: &Shown) -> bool {
    let (ahead, right) = off(t);
    !even(t) && right.abs() > ahead.abs()
}

/// What the balance says in words, and what to do about it.
fn balance(t: &Shown) -> Vec<String> {
    let (ahead, right) = off(t);
    let (heavy, to) = match (aside(t), right > 0.0, ahead > 0.0) {
        _ if even(t) => return vec!["Balanced".into()],
        (true, true, _) => ("on the right", "left"),
        (true, false, _) => ("on the left", "right"),
        (false, _, true) => ("in front", "back"),
        (false, _, false) => ("at the back", "forward"),
    };
    vec![format!("Too heavy {heavy}"), format!("Steers at {:.0} %: move weight {to}", t.even * 100.0)]
}

/// The panel at the right of the screen, ended over `under`, and where in it the picture goes: after how many of its rects, and the pictures' sides.
/// None where there is no room beside the craft. `t`: a ship's balance (an airship hangs under its bag and needs none).
fn panel(p: &mut Paint, b: &Rigid, nose: DVec3, t: Option<&Shown>, tops: Tops, leak: &[IVec3], under: f32) -> Option<(usize, Vec<Side>)> {
    let floats = t.is_none();
    let w = WIDE.min(p.w / 2.0 - COUNT - 16.0).floor();
    let most = (p.h - BAR).min(under - 16.0) - TOP;
    // (a seat's name is its own: no two are the same)
    let mut found: Vec<(Kind, Vec<IVec3>)> = Kind::ALL.iter().map(|k| (*k, Vec::new())).collect();
    for (c, m) in cells(b) {
        if let Some(k) = does(m, floats) {
            found[k as usize].1.push(c);
        }
    }
    found[Kind::Leak as usize].1 = leak.to_vec();
    found.retain(|f| !f.1.is_empty());
    let (head, behind) = (LINE + 14.0, t.is_some_and(aside));
    let cols = ((w - 24.0) / hud::text_width("n")) as usize;
    let says: Vec<String> = t.map(balance).into_iter().flatten().flat_map(|l| hud::wrap(&l, cols)).collect();
    let [tall, wide, long] = [DVec3::Z, nose.cross(DVec3::Z), nose].map(|way| ends(b, way, tops).map_or(0.0, |[lo, hi]| if way == DVec3::Z { hi.y - lo.y } else { hi.x - lo.x }));
    let dims = hud::wrap(&format!("{tall:.0} m high, {long:.0} long, {wide:.0} wide"), cols);
    let foot = (says.len() + dims.len()) as f32 * LINE + 10.0;
    if w < LEAST {
        return None;
    }
    let (x, y) = (p.w - w - 16.0, TOP);
    let sides = lay_out(b, nose, tops, [x + 12.0, y + head, w - 24.0, most - head - foot], found.len() + t.is_some() as usize, behind)?;
    let below = sides[0].stage[1] + sides[0].stage[3] + LINE;
    let h = below - y + foot;
    hud::glass(p, x, y, w, h);
    p.text(x + 12.0, y + 8.0, if floats { "YOUR AIRSHIP" } else { "YOUR SHIP" }, AMBER);
    let words = [["back", "front"], ["left", "right"]];
    for (k, s) in sides.iter().enumerate() {
        let ends = words[k ^ behind as usize];
        let [x, y, w, h] = s.stage;
        p.rect(x, y, w, h, STAGE, 0);
        p.text(x, y + h + 3.0, ends[0], GREY);
        p.text(x + w - hud::text_width(ends[1]), y + h + 3.0, ends[1], GREY);
    }
    let at = p.out.len();
    let shapes: Vec<Vec<(Kind, Shape)>> = sides.iter().map(|s| found.iter().map(|f| (f.0, shape(s, f.1.iter().copied()))).collect()).collect();
    for (s, shapes) in sides.iter().zip(&shapes) {
        marks(p, b, s, shapes, t);
    }
    // the names, each with a line to the nearest of what it names on the large picture, in the order those stand
    let s = &sides[0];
    let mut names: Vec<(&str, [f32; 4], (f32, f32))> = shapes[0].iter().map(|(k, shape)| {
        let row = shape.iter().map(|c| c.0).sum::<i32>() as f32 / shape.len() as f32;
        let near = shape.iter().min_by(|a, b| ((a.0 as f32 - row).abs() + a.1 as f32 * 0.5).total_cmp(&((b.0 as f32 - row).abs() + b.1 as f32 * 0.5))).expect("those with none are left out");
        (k.name(floats), k.colour(), s.on(Vec2::new(near.1 as f32, near.0 as f32 + 0.5)))
    }).collect();
    if let Some(t) = t {
        let (a, m) = s.on(s.along(Vec3::from_array(t.mid).as_dvec3()));
        names.push(("Weight", YELLOW, (a - size(s) as f32, m)));
    }
    // (of two at one height the nearer first, or their lines cross)
    names.sort_by(|a, b| (a.2 .1 / 4.0).round().total_cmp(&(b.2 .1 / 4.0).round()).then(a.2 .0.total_cmp(&b.2 .0)));
    // (each as high as what it names, but under the small picture and its words, clear of the one over it, and none under the picture)
    let (top, end) = (sides.get(1).map_or(s.stage[1], |s| s.stage[1] + s.stage[3] + LINE + 6.0), s.stage[1] + s.stage[3]);
    let n = names.len();
    let mut last = top - LINE;
    for (k, (name, c, (ax, ay))) in names.into_iter().enumerate() {
        let ty = (ay - 8.0).max(last + LINE).min(end - (n - k) as f32 * LINE).max(last + LINE).round();
        last = ty;
        p.text_plain(x + 12.0, ty, name, c);
        let from = (x + 16.0 + hud::text_width(name), ty + 8.0);
        let elbow = (s.stage[0], ty + 8.0);
        let thin = [c[0], c[1], c[2], 0.85];
        if elbow.0 > from.0 {
            p.rect(from.0, from.1 - 0.5, elbow.0 - from.0, 1.0, thin, 0);
        }
        p.line(elbow, (ax, ay), 1.5, thin);
        p.rect(ax - 2.0, ay - 2.0, 4.0, 4.0, c, 0);
    }
    let mut ty = below + 6.0;
    let c = if t.is_some_and(even) { GREEN } else { AMBER };
    for (l, c) in says.iter().map(|l| (l, c)).chain(dims.iter().map(|l| (l, GREY))) {
        p.text(x + 12.0, ty, l, c);
        ty += LINE;
    }
    Some((at, sides))
}

/// Both pictures of `b` in one canvas, its corner that of their stages: what it is built of, cut open through its middle and darker the
/// further in, and over that what flies it.
fn picture(b: &Rigid, sides: &[Side], ui: f32, looks: &Looks, floats: bool, size: (usize, usize)) -> Canvas {
    let mut out = Canvas::new(size.0, size.1);
    let line = ui.round().max(1.0) as usize;
    let corner = corner(sides);
    for s in sides {
        let cam = s.cam(ui);
        let deep = |c: IVec3| grid(c.as_dvec3() + 0.5).dot(cam.e);
        let (n, sum, far) = cells(b).map(|c| deep(c.0)).fold((0.0f32, 0.0f32, f32::MAX), |(n, s, f), d| (n + 1.0, s + d, f.min(d)));
        // (through the middle of its blocks: a door let down before it does not move that)
        let cut = (sum / n.max(1.0)).round() + 0.01;
        let (mut hull, mut works) = (Scene::default(), Scene::default());
        for (c, m) in cells(b) {
            let at = [c.y, c.z, c.x];
            if does(m, floats).is_some() {
                works.cells.insert(at, (m, 1.0));
            } else if deep(c) <= cut || looks.top(m) > 1.5 {
                // (a nose of one block is whole or not there)
                hull.cells.insert(at, (m, 1.0));
            }
        }
        // (what stands before the cut with nothing behind it hides nothing and is kept: a leg, a ladder, a door let down)
        let column = |c: IVec3| (c.z, c.as_dvec3().dot(s.right).round() as i32);
        let behind: BTreeSet<(i32, i32)> = hull.cells.keys().chain(works.cells.keys()).map(|a| column(IVec3::new(a[2], a[0], a[1]))).collect();
        for (c, m) in cells(b).filter(|c| !behind.contains(&column(c.0))) {
            hull.cells.insert([c.y, c.z, c.x], (m, 1.0));
        }
        // (a face to who looks is as light as its paint; `Canvas::quad` lights it from the side)
        let lit = 1.0 / Canvas::shade(cam.e);
        let (x0, y0) = (((s.stage[0] - corner.0) * ui) as usize, ((s.stage[1] - corner.1) * ui) as usize);
        for (scene, dims) in [(&hull, true), (&works, false)] {
            let mut c = crate::guide::shot(&cam, None, scene, 0.0, looks, line);
            c.outline(line);
            for (k, px) in c.px.iter().enumerate().filter(|p| p.1[3] != 0) {
                // (depth: from the cut, where it is lightest, to the far wall)
                let mid = cam.mid.dot(cam.e);
                let f = if dims { lit * (0.92 - 0.5 * ((c.z[k] + cut - mid) / (cut - far).max(1.0)).clamp(0.0, 1.0)) } else { lit };
                let (x, y) = (x0 + k % c.w, y0 + k / c.w);
                if x < out.w && y < out.h {
                    out.px[y * size.0 + x] = [(px[0] as f32 * f).min(255.0) as u8, (px[1] as f32 * f).min(255.0) as u8, (px[2] as f32 * f).min(255.0) as u8, 255];
                }
            }
        }
    }
    out
}

/// The top left of the stages.
fn corner(sides: &[Side]) -> (f32, f32) {
    sides.iter().fold((f32::MAX, f32::MAX), |c, s| (c.0.min(s.stage[0]), c.1.min(s.stage[1])))
}

/// What the panel is made from: made again when one of these changes, for walking a big ship's cells takes milliseconds.
type Of = (u32, Option<Shown>, [f64; 3], [f32; 4], u64, u64, u64);

struct Kept {
    of: Of,
    /// How many crafts or looks of them were drawn before it, and how many panels: the picture's key. While the first stays the old picture does
    /// until the new one is drawn.
    n: [u32; 2],
    craft: Arc<Rigid>,
    rects: Vec<hud::Rect>,
    /// Where the picture goes among them, and the pictures' sides.
    drawn: Option<(usize, Arc<[Side]>)>,
}

/// The panel as last made and its picture.
#[derive(Default)]
pub(crate) struct Drawn {
    kept: RefCell<Option<Kept>>,
    pub(crate) pic: RefCell<Pic>,
}

impl App {
    pub(crate) fn shipcheck_draw(&self, p: &mut Paint, season: (f64, f64)) {
        let (mut pic, mut kept) = (self.shipcheck.pic.borrow_mut(), self.shipcheck.kept.borrow_mut());
        pic.place = None;
        let shown = self.helm.as_ref().filter(|h| stands(h) && !self.liftoff.leaving(h.body, std::time::Instant::now()) && (h.trim.is_some() || h.bag.is_some()));
        let Some((h, b)) = shown.and_then(|h| Some((h, self.world.rigid.get(h.body)?))) else {
            // (its models with it)
            if kept.take().is_some() {
                pic.clear();
            }
            return;
        };
        let (t, ui) = (h.trim.filter(|_| h.bag.is_none()), self.ui());
        let under = self.foot_right(p.w, p.h, WIDE);
        // (its cells are walked for a leak again only when the checklist says something else of its air)
        let paint = crate::gpu::PAINT_GEN.load(std::sync::atomic::Ordering::Relaxed);
        let nose = t.map_or(DVec3::from_array(h.nose), |t| DVec3::new(t.nose[0] as f64, t.nose[1] as f64, 0.0));
        let of: Of = (h.body, t, nose.to_array(), [p.w, p.h, under, ui], self.liftoff.air(), paint, self.models.gen);
        // (a door swung, cloth burnt)
        let same = kept.as_ref().filter(|k| k.of.0 == of.0 && (k.of.5, k.of.6) == (of.5, of.6) && k.craft.dims == b.dims && k.craft.cells == b.cells).map(|k| k.craft.clone());
        if same.is_none() || kept.as_ref().is_none_or(|k| k.of != of) {
            let mut own = Paint::new(p.w, p.h);
            let leak = if t.is_some() { engine::leak::find(b).map_or(Vec::new(), |l| l.spots) } else { Vec::new() };
            if same.is_none() {
                let used: std::collections::HashSet<&str> = b.cells.iter().filter_map(|m| BLOCKS.get(*m)?.model.as_deref()).collect();
                pic.models = Arc::new(self.models.list.iter().map(|m| &m.0).filter(|m| used.contains(m.name.as_str()) && self.models.has(&m.name)).cloned().collect());
            }
            let tops: std::collections::HashMap<u16, f32> = {
                let looks = Looks { models: pic.models.iter().collect(), season };
                b.cells.iter().copied().collect::<BTreeSet<u16>>().into_iter().map(|m| (m, looks.top(m))).collect()
            };
            let drawn = panel(&mut own, b, nose, t.as_ref(), &|m| tops.get(&m).copied().unwrap_or(1.0), &leak, under).map(|(at, sides)| (at, sides.into()));
            let had = kept.as_ref().map_or([0; 2], |k| k.n);
            let n = [had[0].wrapping_add(same.is_none() as u32), had[1].wrapping_add(1)];
            *kept = Some(Kept { of, n, craft: same.unwrap_or_else(|| Arc::new(b.clone())), rects: own.out, drawn });
        }
        let Some(k) = kept.as_ref() else { return };
        if let Some((at, sides)) = &k.drawn {
            let (x, y) = corner(sides);
            let far = sides.iter().fold((0.0f32, 0.0f32), |f, s| (f.0.max(s.stage[0] + s.stage[2]), f.1.max(s.stage[1] + s.stage[3])));
            let (w, high) = (far.0 - x, far.1 - y);
            let size = ((w * ui) as usize, (high * ui) as usize);
            let (b, sides, floats) = (k.craft.clone(), sides.clone(), t.is_none());
            pic.ask([k.n[0], k.n[1], 0, 0, 0, 0, 0, size.0 as u32, size.1 as u32, 0], move |models| picture(&b, &sides, ui, &Looks { models: models.iter().collect(), season }, floats, size));
            pic.place = Some((p.out.len() + at, [x / p.w, y / p.h, w / p.w, high / p.h]));
        }
        p.out.extend(&k.rects);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::blocks::AIR;
    use engine::trim::Trim;
    use glam::DQuat;

    /// A craft of `dims`, each cell by `f` (its nose along x: y is its left).
    fn craft(dims: IVec3, f: impl Fn(IVec3) -> &'static str) -> Rigid {
        let cells = (0..dims.x * dims.y * dims.z).map(|k| f(IVec3::new(k % dims.x, k / dims.x % dims.y, k / (dims.x * dims.y)))).map(|n| if n.is_empty() { AIR } else { BLOCKS.id(n) }).collect();
        let mut all = engine::rigid::Bodies::default();
        let id = all.spawn(dims, cells, DVec3::ZERO, DQuat::IDENTITY, false);
        all.get(id).unwrap().clone()
    }

    fn shown(b: &Rigid) -> Shown {
        let t = Trim::of(b, false);
        Shown { mid: t.mid.as_vec3().to_array(), nose: [1.0, 0.0], off: t.off.as_vec2().to_array(), even: t.even as f32, flip: false }
    }

    /// A ship 7 long, 9 wide and 12 high on one engine, a seat in it, a side thruster at its right, its tanks where `tank` says.
    fn ship(tank: impl Fn(IVec3) -> bool) -> Rigid {
        craft(IVec3::new(7, 9, 12), |c| match c {
            _ if c == IVec3::new(3, 4, 0) => "ship engine",
            _ if c.z == 0 => "",
            _ if c == IVec3::new(3, 0, 5) => "side thruster 1",
            _ if c == IVec3::new(5, 4, 1) => "cockpit",
            _ if tank(c) => "fuel tank",
            _ => "ship hull",
        })
    }

    /// The words of `p`, each line of it.
    fn words(p: &Paint) -> String {
        let mut rows: std::collections::BTreeMap<i32, Vec<(f32, char)>> = Default::default();
        for r in p.out.iter().filter(|r| (0x20..0x7f).contains(&r.glyph) && r.colour[..3] != [0.0; 3]) {
            rows.entry(((1.0 - r.xy[3]) / 2.0 * p.h).round() as i32).or_default().push((r.xy[0], r.glyph as u8 as char));
        }
        rows.into_values().map(|mut v| { v.sort_by(|a, b| a.0.total_cmp(&b.0)); v.into_iter().map(|c| c.1).collect::<String>() + "\n" }).collect()
    }

    /// Everything `p` holds lies on the screen, clear of the craft in the middle, and ends over `under`.
    fn fits(p: &Paint, under: f32, at: &str) {
        for r in &p.out {
            assert!(r.xy.iter().all(|c| (-1.0..=1.0).contains(c)) && r.xy[0] * p.w / 2.0 > COUNT - 2.0, "{at}: {:?}", r.xy);
            assert!((1.0 - r.xy[1]) / 2.0 * p.h <= under - 8.0, "{at}: under {under}");
        }
        assert!(p.out.len() < 4000, "{at}: {}", p.out.len());
    }

    /// At every size of the screen: a ship too heavy on its left is seen large from behind, the middle of its weight left of the line it belongs
    /// on, and told to move it right; one too heavy in front from the side; an even one is balanced.
    #[test]
    fn the_panel_shows_where_the_weight_is() {
        let (left, front, flat) = (ship(|c| c.y > 5 && c.z > 2), ship(|c| c.x > 4 && c.z > 2), ship(|_| false));
        assert_eq!(Trim::of(&left, false).heavy(DVec3::X), Some("left"));
        let mut drawn = 0;
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            let at = format!("{w} x {h}");
            for (b, behind, say) in [(&left, true, "Tooheavyontheleft"), (&front, false, "Tooheavyinfront")] {
                let (t, mut p) = (shown(b), Paint::new(w, h));
                let Some((_, sides)) = panel(&mut p, b, DVec3::X, Some(&t), &|_| 1.0, &[], h) else {
                    assert!(p.out.is_empty(), "{at}: half a panel");
                    continue;
                };
                drawn += 1;
                fits(&p, h, &at);
                assert_eq!(sides[0].right.y != 0.0, behind, "{at}: the large picture is the one that shows it");
                assert!(sides.get(1).is_none_or(|s| s.px <= sides[0].px), "{at}");
                let far = sides[0].along(DVec3::new(t.off[0] as f64, t.off[1] as f64, 0.0)).x;
                assert!(if behind { far < -0.3 } else { far > 0.3 }, "{at}: {far}");
                let said = words(&p);
                assert!([say, "Weight", "Fuel", "Cockpit", "Engines", "YOURSHIP"].iter().all(|w| said.contains(w)), "{at}: {said}");
            }
        }
        assert!(drawn > 40, "{drawn}");
        let (t, mut p) = (Shown { even: 1.0, ..shown(&flat) }, Paint::new(1280.0, 720.0));
        panel(&mut p, &flat, DVec3::X, Some(&t), &|_| 1.0, &[], 720.0).expect("room for it");
        assert!(words(&p).contains("Balanced") && !words(&p).contains("Steers"), "{}", words(&p));
    }

    /// A hole in its left wall is framed and named; over the radiation of a world without air, a storm's line under it too, the panel still ends
    /// (on the pad on Luna the reading ran into it).
    #[test]
    fn a_leak_is_named_and_the_readouts_stay_clear() {
        let b = ship(|c| c.y > 5 && c.z > 2);
        let (t, leak) = (shown(&b), [IVec3::new(3, 8, 6), IVec3::new(3, 8, 7)]);
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            for storm in [false, true] {
                let mut p = Paint::new(w, h);
                let rad = crate::hud::radiation_y(h, storm, 0);
                let sides = panel(&mut p, &b, DVec3::X, Some(&t), &|_| 1.0, &leak, rad - 10.0);
                assert!(sides.is_some() || h < 700.0, "{w} x {h}: no drawing");
                fits(&p, rad - 10.0, &format!("{w} x {h}"));
                let Some((_, sides)) = sides else { continue };
                assert!(words(&p).contains("Airleak"), "{w} x {h}");
                let (x, y) = sides[0].on(sides[0].along(DVec3::new(3.5, 8.5, 7.5)));
                let red = |r: &&hud::Rect| r.glyph == 0 && r.colour == Kind::Leak.colour() && ((r.xy[0] + 1.0) / 2.0 * w - x).abs() < sides[0].px + 3.0 && ((1.0 - r.xy[3]) / 2.0 * h - y).abs() < 2.0 * sides[0].px + 3.0;
                assert!(p.out.iter().filter(red).count() >= 4, "{w} x {h}: a frame round the hole");
            }
        }
    }

    /// An airship has its own names and no weight to move.
    #[test]
    fn an_airship_is_drawn_too() {
        let b = craft(IVec3::new(9, 5, 9), |c| match c {
            _ if c.z == 0 && (1..4).contains(&c.y) => "planks",
            _ if c == IVec3::new(1, 2, 1) => "airship wheel",
            _ if c == IVec3::new(4, 2, 1) => "balloon burner",
            _ if c == IVec3::new(8, 2, 1) => "airship propeller",
            _ if c.z == 8 || c.z > 3 && (c.x % 8 == 0 || c.y % 4 == 0) => "balloon cloth",
            _ => "",
        });
        let mut p = Paint::new(1280.0, 720.0);
        panel(&mut p, &b, DVec3::X, None, &|_| 1.0, &[], 720.0).expect("room for it");
        let said = words(&p);
        assert!(["YOURAIRSHIP", "Wheel", "Burner", "Propellers", "9mhigh,9long,5wide"].iter().all(|w| said.contains(w)) && !said.contains("Weight") && !said.contains("Balanced"), "{said}");
    }

    /// The front is at the right of the picture from the side, the right at the right of the one from behind.
    #[test]
    fn the_words_under_the_pictures_are_true() {
        let b = ship(|_| false);
        for nose in [DVec3::X, DVec3::NEG_X, DVec3::Y] {
            let s = lay_out(&b, nose, &|_| 1.0, [0.0, 0.0, 400.0, 300.0], 3, false).unwrap();
            let x = |k: usize, v: DVec3| s[k].on(s[k].along(v)).0;
            assert!(x(0, nose) > x(0, -nose) && x(1, nose.cross(DVec3::Z)) > x(1, -nose.cross(DVec3::Z)), "{nose}");
            // (seen from its right, and from behind)
            assert!(s[0].cam(1.0).e.dot(grid(nose.cross(DVec3::Z))) > 0.99 && s[1].cam(1.0).e.dot(grid(-nose)) > 0.99, "{nose}");
        }
    }

    /// The picture is cut open: the wall before the cut is gone, so the far one shows, darker than the rim the cut goes through; what flies it shows
    /// through whatever stands before it; round it nothing.
    #[test]
    fn the_picture_is_cut_open() {
        // a hollow box of hull, 7 a side, a tank in it ahead, to the left and high: a picture the wrong way round has it elsewhere
        let b = craft(IVec3::splat(7), |c| match c {
            _ if c == IVec3::new(5, 5, 5) => "fuel tank",
            _ if c.min_element() == 0 || c.max_element() == 6 => "ship hull",
            _ => "",
        });
        let sides = lay_out(&b, DVec3::X, &|_| 1.0, [0.0, 0.0, 400.0, 300.0], 3, false).unwrap();
        let size = (400, 300);
        let c = picture(&b, &sides, 1.0, &Looks { models: Vec::new(), season: (0.0, 0.0) }, false, size);
        for s in &sides {
            let at = |x: f64, y: f64, z: f64| {
                let (x, y) = s.on(s.along(DVec3::new(x, y, z)));
                c.px[y as usize * size.0 + x as usize]
            };
            let light = |p: [u8; 4]| p[..3].iter().map(|v| *v as u32).sum::<u32>();
            let (rim, far, tank) = (at(0.5, 0.5, 3.4), at(1.8, 1.8, 3.4), at(5.4, 5.4, 5.4));
            assert!(rim[3] == 255 && far[3] == 255 && tank[3] == 255);
            assert!(light(far) * 5 < light(rim) * 4, "{rim:?} {far:?}: the far wall is darker");
            let bare = at(1.6, 1.6, 5.4);
            assert!(light(tank).abs_diff(light(bare)) > 60 && light(at(5.4, 5.4, 1.6)).abs_diff(light(far)) < 60, "{tank:?} {bare:?}: the tank is where it stands");
            let (x, y) = s.on(Vec2::new(s.lo.x - 0.3, 3.0));
            assert_eq!(c.px[y as usize * size.0 + x as usize][3], 0, "nothing beside it");
        }
    }
}
