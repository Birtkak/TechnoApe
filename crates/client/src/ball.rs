//! The ball of a pilot who flies by hand (ADR 0639, `engine::attitude`; bugs/2026-12-23_20-22), as KSP's: the sky and the ground round the ship with
//! the way its engines push in the middle, the directions of its flight on it, and at the screen's foot the holds with their number keys.
use crate::app::App;
use crate::hud::{self, Paint, CYAN, LINE};
use engine::attitude::{ball, Hold, HOLDS};
use glam::{DQuat, DVec3};

const SKY: [f32; 4] = [0.16, 0.36, 0.62, 0.92];
const GROUND: [f32; 4] = [0.45, 0.29, 0.15, 0.92];
const LINE_C: [f32; 4] = [0.95, 0.96, 0.98, 0.9];
const AMBER: [f32; 4] = [1.0, 0.72, 0.2, 1.0];
const DARK: [f32; 4] = [0.05, 0.07, 0.1, 0.88];
/// The ball's radius and the height of one of its rows, px.
const R: f32 = 56.0;
const ROW: f32 = 2.0;
/// A hold's tile, wide and high, and the space between two.
const TILE: f32 = 74.0;
const HIGH: f32 = 46.0;
const GAP: f32 = 4.0;
/// The ball's foot over the screen's: clear of the health and hunger bars and the core's sign over them.
const FOOT: f32 = 172.0;
/// How high over the screen's foot the ball and its words end, and how far they reach to a side.
const TOP: f32 = FOOT + 2.0 * R + 28.0;
const WIDE: f32 = R + 16.0;
/// The holds' foot: they stand where the hotbar does, which a hand-flown ship puts away, as its number keys are theirs.
const HOLDS_FOOT: f32 = 22.0;

/// A hold's sign, seven dots square, and its colour: KSP's shapes and colours.
fn sign(h: Hold) -> ([&'static str; 7], [f32; 4]) {
    let (green, blue, pink) = ([0.75, 0.95, 0.25, 1.0], [0.3, 0.85, 1.0, 1.0], [0.95, 0.4, 0.95, 1.0]);
    match h {
        Hold::Still => (["#.....#", "##...##", ".......", "...#...", ".......", "##...##", "#.....#"], LINE_C),
        Hold::Prograde => (["..###..", ".#...#.", "#.....#", "#..#..#", "#.....#", ".#...#.", "..###.."], green),
        Hold::Retrograde => (["..###..", ".#...#.", "#.#.#.#", "#..#..#", "#.#.#.#", ".#...#.", "..###.."], green),
        Hold::RadialOut => (["#..#..#", ".#.#.#.", ".......", "##.#.##", ".......", ".#.#.#.", "#..#..#"], blue),
        Hold::RadialIn => (["...#...", "...#...", ".......", "##.#.##", ".......", "...#...", "...#..."], blue),
        Hold::Normal => (["...#...", "..#.#..", "..#.#..", ".#...#.", ".#.#.#.", "#.....#", "#######"], pink),
        Hold::Antinormal => (["#######", "#.....#", ".#.#.#.", ".#...#.", "..#.#..", "..#.#..", "...#..."], pink),
    }
}

/// A hold in a word of the way it looks along the flight: under its sign, for who does not know what "antinormal" is (the developer's list of
/// 2026-12-24, number 6).
fn word(h: Hold) -> &'static str {
    match h {
        Hold::Still => "Still",
        Hold::Prograde => "Ahead",
        Hold::Retrograde => "Back",
        Hold::RadialOut => "Up",
        Hold::RadialIn => "Down",
        Hold::Normal => "Left",
        Hold::Antinormal => "Right",
    }
}

/// The sign with its middle at (x, y), `px` a dot.
fn draw_sign(p: &mut Paint, h: Hold, x: f32, y: f32, px: f32, dim: f32) {
    let (rows, c) = sign(h);
    let c = [c[0], c[1], c[2], c[3] * dim];
    for (j, row) in rows.iter().enumerate() {
        let mut from = None;
        for (i, dot) in row.chars().chain(['.']).enumerate() {
            match (dot, from) {
                ('#', None) => from = Some(i),
                ('.', Some(a)) => {
                    p.rect(x + (a as f32 - 3.5) * px, y + (j as f32 - 3.5) * px, (i - a) as f32 * px, px, c, 0);
                    from = None;
                }
                _ => {}
            }
        }
    }
}

/// Over the ball while the ship flies itself: to another world, into its orbit, down to land.
const ITSELF: &str = "Computer flies";

/// The ball and the holds under it, the held one lit, for a ship at `rot` going at `v`, its cockpit looking `nose` in its own cells.
/// `hold` is None while its computer flies: nothing is held then, the holds are dimmed and words over the ball say so.
fn draw(p: &mut Paint, hold: Option<Hold>, rot: DQuat, nose: DVec3, v: DVec3, up: DVec3) {
    let wide = HOLDS.len() as f32 * (TILE + GAP) - GAP;
    let (x0, y1) = (((p.w - wide) / 2.0).round(), p.h - HOLDS_FOOT);
    let (cx, cy) = ((p.w / 2.0).round(), p.h - FOOT - R);
    let to = ball(rot, nose).transpose();
    let sky = to * up;
    // row by row: along each the sky begins or ends once or twice
    let n = (R / ROW) as i32;
    for j in -n..n {
        let y = (j as f32 + 0.5) * ROW;
        let half = ((R * R - y * y).sqrt() / 2.0).round() * 2.0;
        let is_sky = |x: f32| {
            let (a, b) = ((x / R) as f64, (-y / R) as f64);
            sky.dot(DVec3::new(a, b, (1.0 - a * a - b * b).max(0.0).sqrt())) >= 0.0
        };
        let (mut from, mut x) = (-half, -half);
        while x < half {
            let next = x + 1.0;
            if next >= half || is_sky(next + 0.5) != is_sky(from + 0.5) {
                p.rect(cx + from, cy + y - ROW / 2.0, next - from, ROW, if is_sky(from + 0.5) { SKY } else { GROUND }, 0);
                from = next;
            }
            x = next;
        }
        for side in [-half - 2.0, half] {
            p.rect(cx + side, cy + y - ROW / 2.0, 2.0, ROW, LINE_C, 0);
        }
    }
    // the directions of the flight, those on the far side left out
    for h in &HOLDS[1..] {
        if let Some(d) = h.way(v, up).map(|w| to * w).filter(|d| d.z > 0.05) {
            draw_sign(p, *h, (cx + d.x as f32 * R).round(), (cy - d.y as f32 * R).round(), 2.0, 1.0);
        }
    }
    // the ship: wings and a dot, in the middle
    for (x, w) in [(-22.0, 14.0), (8.0, 14.0), (-2.0, 4.0)] {
        p.rect(cx + x, cy - 2.0, w, 4.0, AMBER, 0);
    }
    // (what is held is lit at the foot: its name over the ball said it twice)
    if hold.is_none() {
        // (on a plate: over the engines' fire it could not be read)
        let (nw, y) = (hud::text_width(ITSELF), cy - R - LINE);
        p.rect(((p.w - nw) / 2.0).round() - 8.0, y - 4.0, nw + 14.0, LINE + 1.0, DARK, 0);
        p.text(((p.w - nw) / 2.0).round(), y, ITSELF, LINE_C);
    }
    for (k, h) in HOLDS.iter().enumerate() {
        let (x, y) = (x0 + k as f32 * (TILE + GAP), y1 - HIGH);
        if Some(*h) == hold {
            p.rect(x - 2.0, y - 2.0, TILE + 4.0, HIGH + 4.0, CYAN, 0);
        }
        p.rect(x, y, TILE, HIGH, DARK, 0);
        let dim = if hold.is_some() && (*h == Hold::Still || h.way(v, up).is_some()) { 1.0 } else { 0.35 };
        draw_sign(p, *h, x + TILE / 2.0, y + 13.0, 2.0, dim);
        p.text(x + 4.0, y + 4.0, &(k + 1).to_string(), LINE_C);
        let w = word(*h);
        p.text((x + (TILE - hud::text_width(w)) / 2.0).round(), y + HIGH - 20.0, w, [LINE_C[0], LINE_C[1], LINE_C[2], LINE_C[3] * dim.max(0.5)]);
    }
}

/// Whether text from the left that ends at `right` comes under the ball on a screen `w` px wide.
fn reaches(w: f32, right: f32) -> bool {
    w / 2.0 - WIDE - 8.0 < right
}

/// Where the ball and its words lie on a screen of `w` x `h`: left, top, right and foot.
pub(crate) fn edges(w: f32, h: f32) -> [f32; 4] {
    [w / 2.0 - WIDE, h - TOP, w / 2.0 + WIDE, h - FOOT]
}

/// Where what stands at the ball's right begins on a screen `w` px wide.
fn beside(w: f32) -> f32 {
    w / 2.0 + WIDE + 8.0
}

impl App {
    /// Whether this player turns a ship by hand.
    pub(crate) fn steers(&self) -> bool {
        self.helm.is_some_and(|h| h.steer.is_some())
    }

    /// How high the closed chat must end to stay off the ball on a screen `w` px wide: on a narrow one it ran over it.
    pub(crate) fn ball_lift(&self, w: f32) -> Option<f32> {
        (self.steers() && reaches(w, crate::hud::chat_right())).then_some(crate::hud::chat_over(TOP + 8.0))
    }

    /// Where the ball ends at the right on a screen `w` px wide, 0 without one: the radiation readout lay across it.
    pub(crate) fn ball_right(&self, w: f32) -> f32 {
        if self.steers() { beside(w) } else { 0.0 }
    }

    pub(crate) fn ball_draw(&self, p: &mut Paint) {
        let Some((h, hold)) = self.helm.as_ref().and_then(|h| Some((h, h.steer?))) else { return };
        let Some(b) = self.world.rigid.get(h.body) else { return };
        let hold = (crate::ways::by_hand(h) && h.leg.is_none()).then_some(hold);
        // (as the ship is drawn, and its speed with it: told four times a second, the signs shook)
        let (at, rot) = self.rigid.get(&h.body).map_or((b.pos, b.rot), |s| s.pose(self.posed_at));
        let v = self.track_way(h.body).unwrap_or(DVec3::from_array(h.way.map(f64::from)));
        draw(p, hold, rot, DVec3::from_array(h.nose), v, self.world.up_at(at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ball and its holds fit over the bars at every size of the screen; upright it shows only sky, on its side half ground.
    #[test]
    fn the_ball_fits_and_shows_the_sky() {
        let share = |p: &Paint| {
            let of = |c: [f32; 4]| p.out.iter().filter(|r| r.colour == c).map(|r| ((r.xy[2] - r.xy[0]) * (r.xy[3] - r.xy[1])) as f64).sum::<f64>();
            of(SKY) / (of(SKY) + of(GROUND))
        };
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            for (rot, sky) in [(DQuat::IDENTITY, 1.0), (DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2), 0.5), (DQuat::from_rotation_x(std::f64::consts::PI), 0.0)] {
                let mut p = Paint::new(w, h);
                // (with the words over it, its highest)
                draw(&mut p, None, rot, DVec3::X, DVec3::new(30.0, 80.0, 5.0), DVec3::Z);
                assert!((share(&p) - sky).abs() < 0.03, "{rot}: {}", share(&p));
                let (top, foot) = p.out.iter().fold((f32::MAX, 0.0f32), |(a, b), r| (a.min((1.0 - r.xy[3]) / 2.0 * h), b.max((1.0 - r.xy[1]) / 2.0 * h)));
                assert!(top >= crate::ways::UNDER_STRIP && foot <= h - HOLDS_FOOT + 2.5, "{w} x {h}: {top} to {foot}");
                assert!(top >= h - TOP, "the chat ends over it: {top} of {h}");
                assert!(p.out.len() < 600, "{}", p.out.len());
            }
        }
        assert!(HOLDS.iter().all(|h| sign(*h).0.iter().all(|r| r.len() == 7)));
        assert!(hud::text_width(ITSELF) < 260.0);
        assert!(HOLDS.iter().all(|h| hud::text_width(word(*h)) <= TILE - 8.0));
        // the words say where each looks: flying ahead (x) with up over one (z), y is to the left
        for (h, way) in [(Hold::Prograde, DVec3::X), (Hold::Retrograde, -DVec3::X), (Hold::RadialOut, DVec3::Z), (Hold::RadialIn, -DVec3::Z), (Hold::Normal, DVec3::Y), (Hold::Antinormal, -DVec3::Y)] {
            assert!(h.way(DVec3::X * 80.0, DVec3::Z).unwrap().distance(way) < 1e-9, "{}", word(h));
        }
        // the chat ran over it at 1280, and has room beside it at 1920
        assert!(reaches(1280.0, hud::chat_right()) && !reaches(1920.0, hud::chat_right()));
    }

    /// The radiation of space stands beside the ball, whole on the screen: it lay across the ball's right half (seen 2026-12-26, flown in survival).
    #[test]
    fn the_radiation_stands_beside_the_ball() {
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            for (storm, panes) in [(None, 0), (Some((true, 599)), 2)] {
                let mut p = Paint::new(w, h);
                hud::radiation(&mut p, 1234.5, 123.4, storm, 0.0, 0.0, panes, beside(w));
                let (left, right) = p.out.iter().fold((f32::MAX, 0.0f32), |(a, b), r| (a.min((1.0 + r.xy[0]) / 2.0 * w), b.max((1.0 + r.xy[2]) / 2.0 * w)));
                assert!(left >= edges(w, h)[2] && right <= w, "{w} x {h}: {left} to {right}, the ball ends at {}", edges(w, h)[2]);
            }
        }
    }

    /// While the computer flies no hold is lit: it said "Prograde" while the ship braked the other way.
    #[test]
    fn no_hold_is_lit_while_the_computer_flies() {
        let lit = |hold| {
            let mut p = Paint::new(1280.0, 720.0);
            draw(&mut p, hold, DQuat::IDENTITY, DVec3::X, DVec3::new(30.0, 80.0, 5.0), DVec3::Z);
            p.out.iter().filter(|r| r.colour == CYAN && r.glyph == 0 && (r.xy[2] - r.xy[0]) / 2.0 * 1280.0 > TILE).count()
        };
        assert_eq!((lit(Some(Hold::Prograde)), lit(None)), (1, 0));
    }

    /// Seen without the game: `BALL=file.ppm` draws it over a dark ground, tipped over a third of a turn.
    #[test]
    fn a_picture_of_the_ball() {
        let Ok(to) = std::env::var("BALL") else { return };
        let (w, h) = (400usize, 420usize);
        let mut p = Paint::new(w as f32, h as f32);
        draw(&mut p, Some(Hold::Retrograde), DQuat::from_rotation_y(1.9) * DQuat::from_rotation_z(0.4), DVec3::X, DVec3::new(-60.0, 20.0, 25.0), DVec3::Z);
        let mut px = vec![[0.12f32, 0.14, 0.18]; w * h];
        for r in p.out.iter().filter(|r| r.glyph == 0) {
            let (x0, x1) = ((r.xy[0] + 1.0) / 2.0 * w as f32, (r.xy[2] + 1.0) / 2.0 * w as f32);
            let (y0, y1) = ((1.0 - r.xy[3]) / 2.0 * h as f32, (1.0 - r.xy[1]) / 2.0 * h as f32);
            for y in y0.round() as usize..(y1.round() as usize).min(h) {
                for x in x0.round() as usize..(x1.round() as usize).min(w) {
                    let q = &mut px[y * w + x];
                    *q = std::array::from_fn(|i| q[i] * (1.0 - r.colour[3]) + r.colour[i] * r.colour[3]);
                }
            }
        }
        let mut out = format!("P6 {w} {h} 255\n").into_bytes();
        out.extend(px.iter().flatten().map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
        std::fs::write(to, out).unwrap();
    }
}
