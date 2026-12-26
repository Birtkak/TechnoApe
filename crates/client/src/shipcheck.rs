//! The ship check (ADR 0614; the developer, 2026-12-23; drawn anew 2026-12-26: "super ugly and unclear", then "still a lot of text and clutter"):
//! while a craft stands on the ground with its pilot at the helm, a picture of it at the right, cut open and seen from its side, made from its own
//! blocks and models; of one that cannot fly too, what keeps it down framed red. What flies it shows through its walls, framed in a colour, its name beside it in the same colour. Only when a ship's weight
//! is not over its engines it shows the middle of that too, and one line says which way to move it. A copilot has it under way as well, with what is
//! broken framed red and how hard the engines burn.
use crate::app::App;
use crate::guide::{Cam, Canvas, Looks, Pic};
use crate::hud::{self, Paint, LINE};
use engine::airship::AIRSHIPS;
use engine::blocks::{AIR, BLOCKS};
use engine::liftoff::Unfit;
use engine::guides::Scene;
use engine::rigid::Rigid;
use engine::ship::{Helm, Pad, SHIPS};
use engine::trim::{cells, Shown};
use glam::{DQuat, DVec3, IVec3, Vec2, Vec3};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 1.0];
const GREEN: [f32; 4] = [0.45, 0.95, 0.45, 1.0];
const YELLOW: [f32; 4] = [1.0, 0.92, 0.25, 1.0];
const DARK: [f32; 4] = [0.05, 0.06, 0.08, 1.0];
/// What the picture stands on: lighter than a dark hull, darker than a light one.
const STAGE: [f32; 4] = [0.20, 0.27, 0.36, 0.95];
const GROUND: [f32; 4] = [0.42, 0.48, 0.55, 1.0];
/// The panel's most and least width, and what is kept free either side of the middle, where the craft stands.
const WIDE: f32 = 420.0;
const LEAST: f32 = 240.0;
const COUNT: f32 = 140.0;
/// Its top, under the pilot's strip, what is kept free under it, over the hotbar, and how much of the screen the picture may be high.
pub(crate) const TOP: f32 = 176.0;
const BAR: f32 = 130.0;
const HIGH: f32 = 0.42;
/// Pixels a metre: no larger than this, and a picture smaller than that is no use.
const PX_MOST: f32 = 30.0;
const PX_LEAST: f32 = 1.0;
/// How high the bar of the engines' burn under a copilot's picture is.
const GAUGE: f32 = LINE + 16.0;
/// Room round the craft in its picture, m.
const ROUND: f32 = 0.6;
/// The least width of the picture, px.
const NARROW: f32 = 110.0;

/// What a craft is flown by, in the order the names are looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Seat,
    Fuel,
    Engine,
    Propeller,
    Motor,
    Burner,
    /// Where the fault is; its name goes with that.
    Wrong,
}

impl Kind {
    const ALL: [Kind; 7] = [Kind::Seat, Kind::Fuel, Kind::Engine, Kind::Propeller, Kind::Motor, Kind::Burner, Kind::Wrong];

    fn colour(self) -> [f32; 4] {
        match self {
            Kind::Seat => [0.35, 0.92, 0.95, 1.0],
            Kind::Fuel => [0.45, 0.70, 1.0, 1.0],
            Kind::Engine | Kind::Propeller => [1.0, 0.60, 0.26, 1.0],
            Kind::Motor => [0.80, 0.66, 1.0, 1.0],
            Kind::Burner => YELLOW,
            Kind::Wrong => [1.0, 0.22, 0.16, 1.0],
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
            Kind::Wrong => "",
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

/// The picture of the craft: which way is right on it, its stage (UI px), the craft's lowest corner on it, px a metre and where that corner is.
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

/// The picture inside `at`, as large as it fits, at its right end; the first `names.0` px of `at` are for `names.1` names. From its right side, or
/// from `behind`.
fn lay_out(b: &Rigid, nose: DVec3, tops: Tops, at: [f32; 4], names: (f32, usize), behind: bool) -> Option<Side> {
    let [x, y, w, h] = at;
    let right = if behind { nose.cross(DVec3::Z) } else { nose };
    let e = ends(b, right, tops)?;
    let (wide, high) = (e[1].x - e[0].x + 2.0 * ROUND, e[1].y - e[0].y + 2.0 * ROUND);
    let (room, named) = (w - names.0 - 8.0, names.1 as f32 * LINE);
    let px = (room / wide).min((h - 2.0) / high).min(PX_MOST);
    if px < PX_LEAST || h < named {
        return None;
    }
    // (no wider than the craft, and no lower than the names beside it)
    let (long, tall) = ((wide * px).max(NARROW).min(room).floor(), (high * px + 2.0).max(named).min(h).floor());
    Some(Side::new(right, [x + w - long, y, long, tall], e, px))
}

/// The cells of the picture that `kind` covers, (row, column).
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

/// What is laid over the picture: the frames of what flies the craft and, when its weight `t` is off, the middle of that, the line it belongs on and
/// the way to it.
fn marks(p: &mut Paint, s: &Side, shapes: &[(Kind, Shape)], t: Option<&Shown>) {
    let [x, _, w, _] = s.stage;
    p.rect(x, s.at.y, w, 2.0, GROUND, 0);
    for (k, shape) in shapes {
        frame(p, s, shape, k.colour());
    }
    let Some(t) = t.filter(|t| !even(t)) else { return };
    let mid = s.along(Vec3::from_array(t.mid).as_dvec3());
    let push = mid.x - s.along(DVec3::new(t.off[0] as f64, t.off[1] as f64, 0.0)).x;
    let ((line, top), (at, y)) = (s.on(Vec2::new(push, s.hi.y)), s.on(mid));
    let mut k = top;
    while k < s.at.y {
        p.rect(line.round() - 1.0, k, 2.0, 5.0_f32.min(s.at.y - k), AMBER, 0);
        k += 9.0;
    }
    let far = line - at;
    if far.abs() > 3.0 {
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

/// What to do about its balance; None: nothing.
fn balance(t: &Shown) -> Option<&'static str> {
    let (ahead, right) = off(t);
    match (aside(t), right > 0.0, ahead > 0.0) {
        _ if even(t) => None,
        (true, true, _) => Some("Move weight left"),
        (true, false, _) => Some("Move weight right"),
        (false, _, true) => Some("Move weight back"),
        (false, _, false) => Some("Move weight forward"),
    }
}

/// The panel at the right of the screen, ended over `under`, and where in it the picture goes: after how many of its rects, and its side.
/// None where there is no room beside the craft. `t`: a ship's balance (an airship hangs under its bag and needs none). `wrong`: a fault's name and
/// the cells at fault, red and no more what they are else.
#[allow(clippy::too_many_arguments)]
fn panel(p: &mut Paint, b: &Rigid, nose: DVec3, floats: bool, t: Option<&Shown>, tops: Tops, wrong: (&str, &[IVec3]), under: f32) -> Option<(usize, Side)> {
    let w = WIDE.min(p.w / 2.0 - COUNT - 16.0).floor();
    if w < LEAST {
        return None;
    }
    let mut found: Vec<(Kind, Vec<IVec3>)> = Kind::ALL.iter().map(|k| (*k, Vec::new())).collect();
    for (c, m) in cells(b) {
        if let Some(k) = does(m, floats) {
            found[k as usize].1.push(c);
        }
    }
    let bad: HashSet<IVec3> = wrong.1.iter().copied().collect();
    found.iter_mut().for_each(|f| f.1.retain(|c| !bad.contains(c)));
    found[Kind::Wrong as usize].1 = wrong.1.to_vec();
    let named = |k: Kind| if k == Kind::Wrong { wrong.0 } else { k.name(floats) };
    found.retain(|f| !f.1.is_empty());
    let says = hud::wrap(t.and_then(balance).unwrap_or(""), ((w - 24.0) / hud::text_width("n")) as usize);
    let says: Vec<&String> = says.iter().filter(|l| !l.is_empty()).collect();
    let foot = if says.is_empty() { 0.0 } else { says.len() as f32 * LINE + 4.0 };
    let most = ((p.h - BAR).min(under - 16.0) - TOP - 24.0 - foot).min(p.h * HIGH);
    let col = found.iter().map(|f| hud::text_width(named(f.0))).fold(0.0, f32::max);
    let s = lay_out(b, nose, tops, [p.w - 16.0 - w + 12.0, TOP + 12.0, w - 24.0, most], (col, found.len()), t.is_some_and(aside))?;
    let [left, top, wide, tall] = s.stage;
    let own = says.iter().map(|l| hud::text_width(l)).fold(col + 8.0 + wide, f32::max) + 24.0;
    let x = p.w - 16.0 - own;
    hud::glass(p, x, TOP, own, tall + 24.0 + foot);
    p.rect(left, top, wide, tall, STAGE, 0);
    let at = p.out.len();
    let shapes: Vec<(Kind, Shape)> = found.iter().map(|f| (f.0, shape(&s, f.1.iter().copied()))).collect();
    marks(p, &s, &shapes, t);
    // the names, each as high as what it names but clear of the one over it and none under the picture; of those at one height the left one first
    let mut names: Vec<(Kind, f32, i32)> = shapes.iter().map(|(k, shape)| {
        let row = shape.iter().map(|c| c.0).sum::<i32>() as f32 / shape.len() as f32;
        (*k, s.on(Vec2::new(0.0, row + 0.5)).1.round(), shape.iter().map(|c| c.1).min().unwrap_or(0))
    }).collect();
    names.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)));
    let n = names.len();
    let mut last = top - LINE;
    for (k, (kind, y, _)) in names.into_iter().enumerate() {
        last = (y - 8.0).min(top + tall - (n - k) as f32 * LINE).max(last + LINE).round();
        let name = named(kind);
        p.text_plain(left - 8.0 - hud::text_width(name), last, name, kind.colour());
    }
    for (k, l) in says.iter().enumerate() {
        p.text(x + 12.0, top + tall + 8.0 + k as f32 * LINE, l, AMBER);
    }
    Some((at, s))
}

/// The picture of `b`, as large as its stage: what it is built of, cut open through its middle and darker the
/// further in, and over that what flies it.
fn picture(b: &Rigid, s: &Side, ui: f32, looks: &Looks, floats: bool) -> Canvas {
    let line = ui.round().max(1.0) as usize;
    let cam = s.cam(ui);
    let mut out = Canvas::new(cam.w, cam.h);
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
    for (scene, dims) in [(&hull, true), (&works, false)] {
        let mut c = crate::guide::shot(&cam, None, scene, 0.0, looks, line);
        c.outline(line);
        for (k, px) in c.px.iter().enumerate().filter(|p| p.1[3] != 0) {
            // (depth: from the cut, where it is lightest, to the far wall)
            let mid = cam.mid.dot(cam.e);
            let f = if dims { lit * (0.92 - 0.5 * ((c.z[k] + cut - mid) / (cut - far).max(1.0)).clamp(0.0, 1.0)) } else { lit };
            out.px[k] = [(px[0] as f32 * f).min(255.0) as u8, (px[1] as f32 * f).min(255.0) as u8, (px[2] as f32 * f).min(255.0) as u8, 255];
        }
    }
    out
}

/// What is shown: a craft and which one it is, its nose, whether it floats, its balance, and what keeps it down.
struct Look<'a> {
    id: (u32, u32),
    craft: &'a Rigid,
    nose: DVec3,
    floats: bool,
    t: Option<Shown>,
    wrong: Option<&'a Unfit>,
}

fn cell(c: [u8; 3]) -> IVec3 {
    IVec3::new(c[0] as i32, c[1] as i32, c[2] as i32)
}

/// The craft `u` as a body, to look at only.
pub(crate) fn built(u: &Unfit) -> Rigid {
    let d = cell(u.dims);
    let mut cells = vec![AIR; (d.x * d.y * d.z) as usize];
    for (c, m) in &u.cells {
        // (never outside its box, unless a server says so)
        if let Some(to) = cells.get_mut(((c[2] as i32 * d.y + c[1] as i32) * d.x + c[0] as i32) as usize) {
            *to = *m;
        }
    }
    Rigid { id: 0, dims: d, cells, pos: DVec3::ZERO, rot: DQuat::IDENTITY, v: DVec3::ZERO, w: DVec3::ZERO, debris: false, asleep: true, idle: 0.0, shape: None, rest: (DVec3::ZERO, DQuat::IDENTITY), loose: None, wet: false }
}

/// What the panel is made from: made again when one of these changes, for walking a big ship's cells takes milliseconds.
type Of = ((u32, u32), Option<Shown>, [f64; 3], [f32; 4], u64, u64, u64, Vec<IVec3>);

struct Kept {
    of: Of,
    /// How many crafts or looks of them were drawn before it, and how many panels: the picture's key. While the first stays the old picture does
    /// until the new one is drawn.
    n: [u32; 2],
    craft: Arc<Rigid>,
    rects: Vec<hud::Rect>,
    /// Where the picture goes among them, and its side.
    drawn: Option<(usize, Side)>,
}

/// The panel as last made and its picture.
#[derive(Default)]
pub(crate) struct Drawn {
    /// A copilot has it under way too (the place button).
    pub(crate) on: bool,
    kept: RefCell<Option<Kept>>,
    pub(crate) pic: RefCell<Pic>,
}

impl Drawn {
    /// Whether the panel stood on the screen when it was last drawn: it tells the balance then.
    pub(crate) fn up(&self) -> bool {
        self.kept.borrow().as_ref().is_some_and(|k| k.drawn.is_some())
    }
}

/// How hard the engines burn, `burn` percent, as a bar at the right of the screen from `y` on.
fn throttle(p: &mut Paint, y: f32, burn: u8) {
    let (name, said) = ("Engines", format!("{burn}%"));
    let x = p.w - 16.0 - LEAST;
    hud::glass(p, x, y, LEAST, GAUGE);
    p.text(x + 12.0, y + 8.0, name, Kind::Engine.colour());
    p.text(x + LEAST - 12.0 - hud::text_width(&said), y + 8.0, &said, GREEN);
    let (from, to) = (x + 24.0 + hud::text_width(name), x + LEAST - 24.0 - hud::text_width("100%"));
    p.rect(from, y + 12.0, to - from, 6.0, DARK, 0);
    p.rect(from, y + 12.0, (to - from) * (burn as f32 / 100.0).min(1.0), 6.0, Kind::Engine.colour(), 0);
}

impl App {
    pub(crate) fn shipcheck_draw(&self, p: &mut Paint, season: (f64, f64)) {
        let (mut pic, mut kept) = (self.shipcheck.pic.borrow_mut(), self.shipcheck.kept.borrow_mut());
        pic.place = None;
        let now = std::time::Instant::now();
        let up = self.helm.as_ref().filter(|h| stands(h) && !self.liftoff.leaving(h.body, now) && (h.trim.is_some() || h.bag.is_some()));
        // (under way for its copilot, who asked for it)
        let way = self.helm.as_ref().filter(|h| up.is_none() && h.mate && self.shipcheck.on && !stands(h) && !self.liftoff.leaving(h.body, now));
        // (one that cannot fly is no body yet: its blocks came with its list, `Unfit`)
        let unfit = self.liftoff.unfit(now).filter(|_| self.helm.is_none());
        let shown = match (up.or(way), unfit) {
            (Some(h), _) => self.world.rigid.get(h.body).map(|b| Look {
                id: (h.body, 0),
                craft: b,
                nose: h.trim.filter(|_| h.bag.is_none()).map_or(DVec3::from_array(h.nose), |t| DVec3::new(t.nose[0] as f64, t.nose[1] as f64, 0.0)),
                floats: h.bag.is_some(),
                t: h.trim.filter(|_| h.bag.is_none()),
                wrong: None,
            }),
            (_, Some((u, b, n))) => Some(Look { id: (0, n), craft: b, nose: DVec3::new(u.nose[0] as f64, u.nose[1] as f64, 0.0), floats: u.floats, t: None, wrong: Some(u) }),
            _ => None,
        };
        let Some(Look { id, craft: b, nose, floats, t, wrong }) = shown else {
            // (its models with it)
            if kept.take().is_some() {
                pic.clear();
            }
            return;
        };
        let ui = self.ui();
        let gauge = way.filter(|h| h.bag.is_none());
        let under = self.foot_right(p.w, p.h, WIDE) - if gauge.is_some() { GAUGE + 6.0 } else { 0.0 };
        // (what broke and where it is holed, under way)
        let hurt: Vec<IVec3> = self.danger.as_ref().filter(|d| way.is_some_and(|h| h.body == d.0.body)).map_or(Vec::new(), |(d, _)| d.faults.iter().map(|f| f.at).chain(d.holes.iter().copied()).map(IVec3::from_array).collect());
        // (its cells are walked for a leak again only when the checklist says something else of its air)
        let paint = crate::gpu::PAINT_GEN.load(std::sync::atomic::Ordering::Relaxed);
        let of: Of = (id, t, nose.to_array(), [p.w, p.h, under, ui], self.liftoff.air(), paint, self.models.gen, hurt);
        // (a door swung, cloth burnt)
        let same = kept.as_ref().filter(|k| k.of.0 == of.0 && (k.of.5, k.of.6) == (of.5, of.6) && k.craft.dims == b.dims && k.craft.cells == b.cells).map(|k| k.craft.clone());
        if same.is_none() || kept.as_ref().is_none_or(|k| k.of != of) {
            let mut own = Paint::new(p.w, p.h);
            let (name, spots) = match wrong {
                Some(u) => (u.wrong.as_str(), u.at.iter().map(|c| cell(*c)).collect()),
                None if !of.7.is_empty() => ("Damage", of.7.clone()),
                None if floats => ("", Vec::new()),
                None => ("Air leak", engine::leak::find(b).map_or(Vec::new(), |l| l.spots)),
            };
            if same.is_none() {
                let used: std::collections::HashSet<&str> = b.cells.iter().filter_map(|m| BLOCKS.get(*m)?.model.as_deref()).collect();
                pic.models = Arc::new(self.models.list.iter().map(|m| &m.0).filter(|m| used.contains(m.name.as_str()) && self.models.has(&m.name)).cloned().collect());
            }
            let tops: std::collections::HashMap<u16, f32> = {
                let looks = Looks { models: pic.models.iter().collect(), season };
                b.cells.iter().copied().collect::<BTreeSet<u16>>().into_iter().map(|m| (m, looks.top(m))).collect()
            };
            let drawn = panel(&mut own, b, nose, floats, t.as_ref(), &|m| tops.get(&m).copied().unwrap_or(1.0), (name, &spots), under);
            let had = kept.as_ref().map_or([0; 2], |k| k.n);
            let n = [had[0].wrapping_add(same.is_none() as u32), had[1].wrapping_add(1)];
            *kept = Some(Kept { of, n, craft: same.unwrap_or_else(|| Arc::new(b.clone())), rects: own.out, drawn });
        }
        let Some(k) = kept.as_ref() else { return };
        if let Some((at, s)) = k.drawn {
            let ([x, y, w, high], cam) = (s.stage, s.cam(ui));
            let b = k.craft.clone();
            pic.ask([k.n[0], k.n[1], 0, 0, 0, 0, 0, cam.w as u32, cam.h as u32, 0], move |models| picture(&b, &s, ui, &Looks { models: models.iter().collect(), season }, floats));
            pic.place = Some((p.out.len() + at, [x / p.w, y / p.h, w / p.w, high / p.h]));
        }
        p.out.extend(&k.rects);
        if let Some(h) = gauge {
            throttle(p, k.drawn.as_ref().map_or(TOP, |d| TOP + d.1.stage[3] + 30.0), h.burn);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::trim::Trim;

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
    /// on, and told to move it right; one too heavy in front from the side; of an even one nothing is said, and it takes less room.
    #[test]
    fn the_panel_shows_where_the_weight_is() {
        let (left, front, flat) = (ship(|c| c.y > 5 && c.z > 2), ship(|c| c.x > 4 && c.z > 2), ship(|_| false));
        assert_eq!(Trim::of(&left, false).heavy(DVec3::X), Some("left"));
        let mut drawn = 0;
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            let at = format!("{w} x {h}");
            for (b, behind, say) in [(&left, true, "Moveweightright"), (&front, false, "Moveweightback")] {
                let (t, mut p) = (shown(b), Paint::new(w, h));
                let Some((_, s)) = panel(&mut p, b, DVec3::X, false, Some(&t), &|_| 1.0, ("", &[]), h) else {
                    assert!(p.out.is_empty(), "{at}: half a panel");
                    continue;
                };
                drawn += 1;
                fits(&p, h, &at);
                assert_eq!(s.right.y != 0.0, behind, "{at}: the picture is the one that shows it");
                let far = s.along(DVec3::new(t.off[0] as f64, t.off[1] as f64, 0.0)).x;
                assert!(if behind { far < -0.3 } else { far > 0.3 }, "{at}: {far}");
                let said = words(&p);
                assert!([say, "Fuel", "Cockpit", "Engines"].iter().all(|w| said.contains(w)), "{at}: {said}");
            }
        }
        assert!(drawn > 40, "{drawn}");
        let (t, mut p) = (Shown { even: 1.0, ..shown(&flat) }, Paint::new(1280.0, 720.0));
        panel(&mut p, &flat, DVec3::X, false, Some(&t), &|_| 1.0, ("", &[]), 720.0).expect("room for it");
        let said = words(&p);
        assert!(["Fuel", "Cockpit", "Engines"].iter().filter(|w| said.contains(*w)).count() == 2 && said.trim().lines().count() == 2, "its two names and no more: {said}");
        assert!(p.out.iter().all(|r| r.colour != YELLOW && r.colour != AMBER), "no weight to move");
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
                let s = panel(&mut p, &b, DVec3::X, false, Some(&t), &|_| 1.0, ("Air leak", &leak), rad - 10.0);
                assert!(s.is_some() || h < 700.0, "{w} x {h}: no drawing");
                fits(&p, rad - 10.0, &format!("{w} x {h}"));
                let Some((_, s)) = s else { continue };
                assert!(words(&p).contains("Airleak"), "{w} x {h}");
                let (x, y) = s.on(s.along(DVec3::new(3.5, 8.5, 7.5)));
                let red = |r: &&hud::Rect| r.glyph == 0 && r.colour == Kind::Wrong.colour() && ((r.xy[0] + 1.0) / 2.0 * w - x).abs() < s.px + 3.0 && ((1.0 - r.xy[3]) / 2.0 * h - y).abs() < 2.0 * s.px + 3.0;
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
        panel(&mut p, &b, DVec3::X, true, None, &|_| 1.0, ("", &[]), 720.0).expect("room for it");
        let said = words(&p);
        assert_eq!(said, "Wheel\nBurner\nPropellers\n", "from left to right, as they stand");
    }

    /// A ship that cannot fly, from its blocks as they are sent: its empty tanks are red under what is wrong with them, and no "Fuel" beside that.
    #[test]
    fn what_keeps_it_down_is_red() {
        let b = ship(|c| c.x < 3 && c.z > 6);
        let small = |c: IVec3| c.to_array().map(|v| v as u8);
        let tanks: Vec<[u8; 3]> = cells(&b).filter(|c| does(c.1, false) == Some(Kind::Fuel)).map(|c| small(c.0)).collect();
        let u = Unfit { dims: small(b.dims), cells: cells(&b).map(|(c, m)| (small(c), m)).collect(), nose: [1, 0], floats: false, wrong: "No fuel".into(), at: tanks };
        let own = built(&u);
        assert!(own.dims == b.dims && own.cells == b.cells);
        let mut p = Paint::new(1280.0, 720.0);
        let at: Vec<IVec3> = u.at.iter().map(|c| cell(*c)).collect();
        panel(&mut p, &own, DVec3::X, false, None, &|_| 1.0, (&u.wrong, &at), 720.0).expect("room for it");
        let said = words(&p);
        assert!(["Nofuel", "Cockpit", "Engines"].iter().all(|w| said.contains(w)) && !said.contains("Fuel"), "{said}");
        let of = |k: Kind| p.out.iter().filter(|r| r.glyph == 0 && r.colour == k.colour()).count();
        assert!(of(Kind::Wrong) > 8 && of(Kind::Fuel) == 0);
    }

    /// The front is at the right of the picture from the side, the right at the right of the one from behind.
    #[test]
    fn it_is_seen_from_its_right_or_from_behind() {
        let b = ship(|_| false);
        for nose in [DVec3::X, DVec3::NEG_X, DVec3::Y] {
            let right = nose.cross(DVec3::Z);
            for (behind, way, from) in [(false, nose, right), (true, right, -nose)] {
                let s = lay_out(&b, nose, &|_| 1.0, [0.0, 0.0, 400.0, 300.0], (90.0, 3), behind).unwrap();
                let x = |v: DVec3| s.on(s.along(v)).0;
                assert!(x(way) > x(-way) && s.cam(1.0).e.dot(grid(from)) > 0.99, "{nose} {behind}");
            }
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
        for behind in [false, true] {
            let s = lay_out(&b, DVec3::X, &|_| 1.0, [0.0, 0.0, 400.0, 300.0], (90.0, 3), behind).unwrap();
            let c = picture(&b, &s, 1.0, &Looks { models: Vec::new(), season: (0.0, 0.0) }, false);
            let on = |q: Vec2| {
                let (x, y) = s.on(q);
                c.px[(y - s.stage[1]) as usize * c.w + (x - s.stage[0]) as usize]
            };
            let at = |x: f64, y: f64, z: f64| on(s.along(DVec3::new(x, y, z)));
            let light = |p: [u8; 4]| p[..3].iter().map(|v| *v as u32).sum::<u32>();
            let (rim, far, tank) = (at(0.5, 0.5, 3.4), at(1.8, 1.8, 3.4), at(5.4, 5.4, 5.4));
            assert!(rim[3] == 255 && far[3] == 255 && tank[3] == 255);
            assert!(light(far) * 5 < light(rim) * 4, "{rim:?} {far:?}: the far wall is darker");
            let bare = at(1.6, 1.6, 5.4);
            assert!(light(tank).abs_diff(light(bare)) > 60 && light(at(5.4, 5.4, 1.6)).abs_diff(light(far)) < 60, "{tank:?} {bare:?}: the tank is where it stands");
            assert_eq!(on(Vec2::new(s.lo.x - 0.3, 3.0))[3], 0, "nothing beside it");
        }
    }

    /// The bar of the engines' burn stands on every screen, under the picture, and is as long as they burn.
    #[test]
    fn a_copilot_sees_how_hard_the_engines_burn() {
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            let long = |burn: u8| {
                let mut p = Paint::new(w, h);
                throttle(&mut p, TOP, burn);
                assert!(p.out.iter().all(|r| r.xy.iter().all(|c| (-1.0..=1.0).contains(c))), "{w} x {h}");
                assert!(words(&p).contains(&format!("Engines{burn}%")), "{}", words(&p));
                p.out.iter().filter(|r| r.colour == Kind::Engine.colour() && r.glyph == 0).map(|r| r.xy[2] - r.xy[0]).fold(0.0, f32::max)
            };
            assert!(long(0) <= 0.0 && long(100) > 1.9 * long(50) && long(50) > 0.0);
        }
    }
}
