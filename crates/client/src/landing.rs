//! The landing view (ADR 0614; the developer, 2026-12-23): near the ground, the ground under the ship seen straight from above beside the pilot's
//! view, the ship's footprint on it green where it stands even, red where it does not (`engine::landing`), and what is wrong in one line.
use crate::app::App;
use crate::hud::{self, Paint, LINE};
use engine::blocks::AIR;
use engine::landing::{spot, top, Spot, Top, EVEN};
use engine::rigid::Rigid;
use engine::ship::{Dock, Helm, Pad};
use engine::world::{Block, FxMap, World};
use glam::{DQuat, DVec3, IVec2, IVec3};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

const GREEN: [f32; 4] = [0.45, 0.95, 0.55, 1.0];
const RED: [f32; 4] = [1.0, 0.45, 0.3, 1.0];
const BLUE: [f32; 4] = [0.25, 0.55, 0.95, 1.0];
const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 1.0];
const GREY: [f32; 4] = [0.66, 0.71, 0.78, 1.0];
/// Shown under this height over the ground, m.
const UNDER: f64 = 300.0;
/// How far round the ship it shows, columns, and the fewest and most columns to a side.
const ROUND: i32 = 9;
const SIDE: (i32, i32) = (33, 61);
/// The time a frame spends on looking at columns, and the columns kept before it starts over.
const BUDGET: Duration = Duration::from_micros(400);
const KEPT: usize = 30_000;
/// The panel's width, and the least it is any use at.
const WIDE: f32 = 280.0;
const LEAST: f32 = 150.0;
/// A slide over the ground worth telling, m/s.
const DRIFT: f32 = 3.0;

/// Turned further than this the ship's columns are found again, rad: a quarter of a column at the view's edge.
const TURNED: f64 = 0.008;

type Col = (u16, u8, i32, i32);

/// What the view keeps between frames: the columns it has looked at, the ship's footprint, and how far its second look round is.
#[derive(Default)]
pub(crate) struct Landing(RefCell<Kept>, Cell<Option<(u32, f32)>>);

impl Landing {
    /// Helm `h` with the ground's own height as long as the view tells one: the server's is over the mean sphere, so over a low plain the strip said
    /// 180 m up beside the view's 137, and 43 on the ground.
    pub(crate) fn over_ground(&self, h: &Helm) -> Helm {
        Helm { high: self.1.get().filter(|o| o.0 == h.body).map_or(h.high, |o| o.1), ..*h }
    }
}

#[derive(Default)]
struct Kept {
    tops: FxMap<Col, Top>,
    ship: Option<u32>,
    foot: Vec<IVec2>,
    next: usize,
    /// The view's columns, each with a point of it, for as long as the ship stands over the same one, turned as it was.
    over: Option<(Block, DQuat, i32)>,
    cols: Vec<(Col, DVec3)>,
    /// Those of them never looked at, the middle last.
    new: Vec<usize>,
}

/// A view of the ground: `side` columns square, row by row from the top left; None: not looked at yet.
struct View {
    side: i32,
    tops: Vec<Option<Top>>,
    foot: Vec<bool>,
    spot: Option<Spot>,
    /// How high the ship's foot is over the highest ground under it, m. Not layers: those grow with the height, and on a small
    /// test world 277 of them were 1,235 m.
    high: f64,
}

/// The columns ship `b` covers, in its own cells.
fn footprint(b: &Rigid) -> Vec<IVec2> {
    let d = b.dims;
    let mut on = vec![false; (d.x * d.y) as usize];
    for (k, m) in b.cells.iter().enumerate() {
        on[k % (d.x * d.y) as usize] |= *m != AIR;
    }
    (0..d.x * d.y).filter(|k| on[*k as usize]).map(|k| IVec2::new(k % d.x, k / d.x)).collect()
}

impl Kept {
    /// The ground under ship `b`, up on the drawing being the way of the ship nearest to `look`; None: too high over it. No longer than `budget`
    /// is spent on columns not looked at before, or looked at again.
    fn view(&mut self, w: &World, b: &Rigid, look: DVec3, budget: Duration) -> Option<View> {
        if self.ship != Some(b.id) || self.tops.len() > KEPT {
            *self = Kept { ship: Some(b.id), foot: footprint(b), ..Default::default() };
        }
        let ahead = [IVec3::X, IVec3::Y, IVec3::NEG_X, IVec3::NEG_Y].into_iter().max_by(|p, q| (b.rot * p.as_dvec3()).dot(look).total_cmp(&(b.rot * q.as_dvec3()).dot(look)))?;
        let right = ahead.cross(IVec3::Z);
        let mid = IVec3::new(b.dims.x / 2, b.dims.y / 2, 0);
        let under = |u: i32, v: i32| b.to_world((mid + right * u + ahead * v).as_dvec3() + DVec3::new(0.5, 0.5, 0.0));
        let here = w.block_at(under(0, 0));
        let over = |z: i32| { let b = &w.bodies[here.body as usize]; b.layer_r(here.pos.z as f64) - b.layer_r(z as f64) };
        if over(top(w, under(0, 0)).z) > UNDER {
            return None;
        }
        let side = (b.dims.truncate().max_element() + 2 * ROUND).clamp(SIDE.0, SIDE.1) | 1;
        let half = side / 2;
        let cells = (side * side) as usize;
        let way = ahead.x + 2 * ahead.y;
        if !self.over.is_some_and(|(b0, rot, a)| b0 == here && a == way && rot.angle_between(b.rot) < TURNED) || self.cols.len() != cells {
            self.over = Some((here, b.rot, way));
            self.cols = (0..cells).map(|k| { let p = under(k as i32 % side - half, half - k as i32 / side); let b = w.block_at(p); ((b.body, b.face, b.pos.x, b.pos.y), p) }).collect();
            self.new = (0..cells).filter(|k| !self.tops.contains_key(&self.cols[*k].0)).collect();
            self.new.sort_by_key(|k| -((*k as i32 % side - half).pow(2) + (*k as i32 / side - half).pow(2)));
        }
        // what was never looked at, from the middle out; then the rest again, in turn: blocks come and go
        let t0 = Instant::now();
        for _ in 0..cells {
            let k = self.new.pop().unwrap_or_else(|| { self.next = (self.next + 1) % cells; self.next });
            self.tops.insert(self.cols[k].0, top(w, self.cols[k].1));
            if t0.elapsed() > budget {
                break;
            }
        }
        let tops: Vec<Option<Top>> = self.cols.iter().map(|c| self.tops.get(&c.0).copied()).collect();
        let mut foot = vec![false; cells];
        for c in &self.foot {
            let d = c.extend(0) - mid;
            let (u, v) = (d.dot(right) + half, half - d.dot(ahead));
            if (0..side).contains(&u) && (0..side).contains(&v) {
                foot[(v * side + u) as usize] = true;
            }
        }
        let on = || foot.iter().zip(&tops).filter(|f| *f.0).map(|f| *f.1);
        // (said once all of it is seen)
        let spot = on().all(|t| t.is_some()).then(|| spot(on().flatten()));
        let high = over(on().flatten().map(|t| t.z).max().unwrap_or(here.pos.z));
        Some(View { side, tops, foot, spot, high })
    }
}

/// The ground's colour, `z` layers over the lowest under the ship: darker down, lighter up.
fn ground(t: Top, low: i32) -> [f32; 4] {
    let s = 0.40 + ((t.z - low) as f32 * 0.035).clamp(-0.28, 0.42);
    if t.lava { [0.80, 0.25, 0.05, 1.0] } else if t.water { [0.12, 0.28, 0.50, 1.0] } else { [s, s * 0.97, s * 0.86, 1.0] }
}

/// The panel at the right of the screen, ended over `foot`; `slide` how fast the ship goes over the ground, m/s.
fn panel(p: &mut Paint, v: &View, slide: f32, foot: f32) {
    let words = 3.0 * LINE + 26.0;
    let w = WIDE.min(p.w * 0.3).min(p.h - 330.0).min(foot - words);
    let px = ((w - 16.0) / v.side as f32).floor();
    if w < LEAST || px < 2.0 {
        return;
    }
    let wide = px * v.side as f32;
    let (w, h) = (w.floor(), wide + words);
    let (x, y) = (p.w - w - 16.0, ((p.h - h) * 0.45).min(foot - h).max(16.0).round());
    let (say, colour) = match v.spot {
        Some(Spot::Even) => ("Even: land here".to_string(), GREEN),
        Some(Spot::Uneven(n)) => (format!("Uneven by {n} m"), RED),
        Some(Spot::Water) => ("Sea or lake under it".to_string(), BLUE),
        Some(Spot::Lava) => ("Lava under it!".to_string(), RED),
        None => ("Looking...".to_string(), GREY),
    };
    p.rect(x, y, w, h, [0.03, 0.04, 0.06, 0.72], 0);
    p.rect(x + w - 3.0, y, 3.0, h, colour, 0);
    p.text(x + 12.0, y + 8.0, "BELOW", AMBER);
    let high = format!("{:.0} m", v.high.max(0.0));
    p.text(x + w - 12.0 - hud::text_width(&high), y + 8.0, &high, GREY);
    let (x0, y0) = (x + ((w - wide) / 2.0).floor(), y + LINE + 14.0);
    let low = v.foot.iter().zip(&v.tops).filter(|f| *f.0).filter_map(|f| f.1.map(|t| t.z)).min().unwrap_or(0);
    let shade = |k: usize| {
        let Some(t) = v.tops[k] else { return [0.08, 0.09, 0.11, 1.0] };
        let g = ground(t, low);
        if !v.foot[k] {
            return g;
        }
        // (what stands in the way brightest)
        let share = if !t.water && t.z - low > EVEN { 0.95 } else { 0.55 };
        [0, 1, 2, 3].map(|i| g[i] * (1.0 - share) + colour[i] * share)
    };
    // (cells of one colour side by side as one)
    for row in 0..v.side {
        let mut from = 0;
        for c in 1..=v.side {
            let (a, b) = ((row * v.side + from) as usize, (row * v.side + c) as usize);
            if c == v.side || shade(a) != shade(b) {
                p.rect(x0 + from as f32 * px, y0 + row as f32 * px, (c - from) as f32 * px, px, shade(a), 0);
                from = c;
            }
        }
    }
    p.text(x + 12.0, y0 + wide + 8.0, &say, colour);
    let (say, colour) = if slide > DRIFT { (format!("Sliding {slide:.0} m/s"), AMBER) } else { ("Straight down".to_string(), GREY) };
    p.text(x + 12.0, y0 + wide + 8.0 + LINE, &say, colour);
}

/// The widest the radiation readout gets, px: a dose of thousands.
const READOUT: f32 = 320.0;

/// Whether the readout, begun at `left`, reaches a panel `wide` px wide at the right of a screen `w` px wide.
fn reached(w: f32, wide: f32, left: f32) -> bool {
    w - 16.0 - wide < left + READOUT
}

impl App {
    /// The top of the radiation readout on a screen `h` high; None: this player has none (creative, a spectator, who works through a drone).
    pub(crate) fn radiation_top(&self, h: f32) -> Option<f32> {
        let panes = engine::items::suit_worn(&self.inv).is_some() as usize + engine::items::steam_worn(&self.inv).is_some() as usize;
        (!self.creative && !self.spectator && self.avatar.is_none()).then(|| hud::radiation_y(h, self.rad.2.is_some(), panes))
    }

    /// Where a panel `wide` px wide at the right of a screen of `w` x `h` ends at the lowest: over the radiation readout where that reaches it.
    pub(crate) fn foot_right(&self, w: f32, h: f32, wide: f32) -> f32 {
        let told = hud::radiates(self.rad.0, self.rad.1, self.rad.2) && reached(w, wide, self.ball_right(w).max(w / 2.0 + 26.0));
        self.radiation_top(h).filter(|_| told).map_or(h, |y| y - 10.0)
    }

    pub(crate) fn landing_draw(&self, p: &mut Paint) {
        self.landing.1.set(None);
        // (a copilot's picture of the ship stands there)
        if self.is_mate() && self.shipcheck.on && self.shipcheck.up() {
            return;
        }
        let Some(h) = self.helm.as_ref().filter(|h| h.pad == Pad::Off && !h.orbit && !crate::shipcheck::stands(h) && h.dock == Dock::Away && h.eta <= 0.0 && !self.liftoff.leaving(h.body, std::time::Instant::now())) else { return };
        let Some(b) = self.world.rigid.get(h.body) else { return };
        let here = self.world.nearest(b.pos);
        if self.world.bodies[here].gas || !self.world.loaded(here) || h.high > 3000.0 + engine::world::AMP as f32 {
            return;
        }
        if let Some(v) = self.landing.0.borrow_mut().view(&self.world, b, self.me.fwd, BUDGET) {
            self.landing.1.set(Some((h.body, v.high.max(0.0) as f32)));
            panel(p, &v, (h.speed * h.speed - h.climb * h.climb).max(0.0).sqrt(), self.foot_right(p.w, p.h, WIDE));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::blocks::BLOCKS;

    /// A ship 3 x 5 over a floor: even, its footprint 15 columns lying along the look; a wall under it: uneven, on every screen inside it.
    #[test]
    fn the_view_shows_the_ground_under_the_ship() {
        let mut w = World::new(12288, 256, 1);
        let c = w.block_at(w.bodies[0].spawn_point());
        let g = w.bodies[0].first_air(w.column_height(c)) + 10;
        let at = |x: i32, y: i32, z: i32| Block { pos: IVec3::new(c.pos.x + x, c.pos.y + y, g + z), ..c };
        for x in -20..=20 {
            for y in -20..=20 {
                w.set_block(at(x, y, 0), BLOCKS.id("stone"));
            }
        }
        // the ship's axes laid along the grid's
        let o = w.block_centre(at(0, 0, 20));
        let (x, y) = ((w.block_centre(at(1, 0, 20)) - o).normalize(), (w.block_centre(at(0, 1, 20)) - o).normalize());
        let up = (o - w.bodies[0].centre).normalize();
        let x = if x.cross(y).dot(up) > 0.0 { x } else { y };
        let rot = DQuat::from_mat3(&glam::DMat3::from_cols(x, up.cross(x), up));
        let mut all = engine::rigid::Bodies::default();
        let id = all.spawn(IVec3::new(3, 5, 4), vec![BLOCKS.id("ship hull"); 60], o, rot, false);
        let b = all.get(id).unwrap().clone();
        let see = |w: &World, k: &mut Kept, look: DVec3| k.view(w, &b, look, Duration::from_secs(9)).unwrap();
        let mut k = Kept::default();
        let v = see(&w, &mut k, rot * DVec3::Y);
        assert_eq!((v.side, v.spot, v.foot.iter().filter(|f| **f).count()), (33, Some(Spot::Even), 15));
        assert!((15.0..=20.0).contains(&v.high), "{}", v.high);
        let rows = |v: &View| (0..v.side).filter(|r| (0..v.side).any(|c| v.foot[(r * v.side + c) as usize])).count();
        assert_eq!((rows(&v), rows(&see(&w, &mut k, rot * DVec3::X))), (5, 3), "up on it is the way looked");
        w.set_block(at(0, 0, 1), BLOCKS.id("stone"));
        for z in 2..6 {
            w.set_block(at(0, 0, z), BLOCKS.id("stone"));
        }
        let v = see(&w, &mut k, rot * DVec3::Y);
        assert_eq!(v.spot, Some(Spot::Uneven(5)), "the wall is seen by the second look");
        let mut drawn = 0;
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            let mut p = Paint::new(w, h);
            panel(&mut p, &v, 5.0, h);
            assert!(p.out.iter().all(|r| r.xy.iter().all(|c| (-1.0..=1.0).contains(c)) && r.xy[0] > 0.2), "{w} x {h}");
            drawn += !p.out.is_empty() as usize;
        }
        assert!(drawn > 0);
        // the radiation readout stands clear of it, a storm's line and a suit's pane under it too (it ran into "Straight down", seen 2026-12-26)
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            for (storm, panes) in [(false, 0), (true, 0), (true, 1)] {
                let mut p = Paint::new(w, h);
                let rad = hud::radiation_y(h, storm, panes);
                panel(&mut p, &v, 5.0, rad - 10.0);
                let (top, foot) = p.out.iter().fold((h, 0.0f32), |(a, b), r| (a.min((1.0 - r.xy[3]) / 2.0 * h), b.max((1.0 - r.xy[1]) / 2.0 * h)));
                assert!(!p.out.is_empty() || h < 600.0, "{w} x {h}: no view");
                assert!(top >= 15.0 && foot <= rad - 3.0, "{w} x {h}: {top} to {foot}, the readout at {rad}");
            }
        }
    }

    /// High over a small world the height is told in metres, and the view waits until 300 of them.
    #[test]
    fn the_height_over_the_ground_is_in_metres() {
        let w = World::new(768, 256, 1);
        let p = w.bodies[0].spawn_point();
        let up = engine::phys::up(&w, p);
        let mut all = engine::rigid::Bodies::default();
        let mut see = |m: f64| {
            let id = all.spawn(IVec3::ONE, vec![BLOCKS.id("ship hull")], p + up * m, DQuat::from_rotation_arc(DVec3::Z, up), false);
            Kept::default().view(&w, all.get(id).unwrap(), DVec3::X, Duration::from_secs(9)).map(|v| v.high)
        };
        let high = see(280.0).unwrap();
        assert!((high - 280.0).abs() < 4.0, "{high} m told, 280 m up");
        assert!(see(320.0).is_none(), "shown from under 300 m");
    }

    /// The strip tells the height over the ground the view sees, of its own ship only, and warns of a fast fall by it.
    #[test]
    fn the_strip_tells_the_views_height() {
        let l = Landing::default();
        let h = Helm { high: 180.0, ..crate::ways::tests::helm() };
        assert_eq!(l.over_ground(&h).high, 180.0, "high up, or over ground not loaded");
        l.1.set(Some((h.body, 137.0)));
        assert_eq!(l.over_ground(&h), Helm { high: 137.0, ..h });
        l.1.set(Some((h.body + 1, 137.0)));
        assert_eq!(l.over_ground(&h).high, 180.0, "another ship's");
    }

    /// What a look at the ground costs: a column, and a frame that has seen it all.
    #[test]
    #[ignore = "a measurement"]
    fn cost_of_the_view() {
        let w = World::new(12288, 256, 1);
        let p = w.bodies[0].spawn_point();
        let up = engine::phys::up(&w, p);
        let mut all = engine::rigid::Bodies::default();
        let id = all.spawn(IVec3::new(40, 40, 20), vec![BLOCKS.id("ship hull"); 32_000], p + up * 60.0, DQuat::from_rotation_arc(DVec3::Z, up), false);
        let mut k = Kept::default();
        let mut frames = 0;
        let (mut first, mut worst) = (0.0f64, 0.0f64);
        // (moving a metre every tenth frame, until all of it is seen)
        loop {
            let t = Instant::now();
            let v = k.view(&w, all.get(id).unwrap(), DVec3::X, BUDGET).unwrap();
            let mut p = Paint::new(1280.0, 720.0);
            panel(&mut p, &v, 0.0, 720.0);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            (first, worst) = if frames == 0 { (ms, 0.0) } else { (first, worst.max(ms)) };
            frames += 1;
            if frames % 10 == 0 && frames < 100 {
                all.get_mut(id).unwrap().pos += up.any_orthonormal_vector();
            }
            if v.tops.iter().all(|t| t.is_some()) && frames > 100 {
                println!("{} columns seen in {frames} frames, the first {first:.2} ms, the worst after it {worst:.2} ms, {} rects", v.side * v.side, p.out.len());
                break;
            }
        }
        let t = Instant::now();
        for _ in 0..100 {
            k.view(&w, all.get(id).unwrap(), DVec3::X, BUDGET).unwrap();
        }
        println!("a still frame {:.2} ms", t.elapsed().as_secs_f64() * 10.0);
    }
}
