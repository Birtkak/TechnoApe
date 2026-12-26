//! The clock at the top left: what the sun says the time is where you stand, and how long until it goes under or comes up, in the time you
//! play. On the minimap's own corner and foot, or in a small pane of its own where the minimap is off. The setting `clock` turns it off.
use crate::hud;
use crate::minimap::{EDGE, SIDE};
use crate::settings::S;
use crate::{app::App, sleep};
use engine::world::World;
use glam::DVec3;
use std::cell::Cell;

/// So many looks at the sun in one of its days to find its next rising or setting, then so many halvings of the piece it lies in.
const LOOKS: u32 = 48;
const HALVES: u32 = 12;
/// The found moment is looked for again after so long, s: walking moves it slowly.
const AGAIN: f64 = 2.0;
/// Dusk nearer than this stands out, s.
const SOON: f64 = 180.0;
const ROW: f32 = 18.0;

/// When the light goes or comes next, found at `at` on body `b`.
#[derive(Clone, Copy)]
pub(crate) struct Found {
    at: f64,
    b: usize,
    turn: Option<f64>,
}
pub(crate) type Kept = Cell<Option<Found>>;

/// The first time after `t` that the light changes, within one sun day `day`; `light` tells whether it is light then. None: it does not.
fn turn(light: impl Fn(f64) -> bool, t: f64, day: f64) -> Option<f64> {
    let (now, step) = (light(t), day / LOOKS as f64);
    let k = (1..=LOOKS).find(|k| light(t + *k as f64 * step) != now)?;
    let (mut a, mut b) = (t + (k - 1) as f64 * step, t + k as f64 * step);
    for _ in 0..HALVES {
        let mid = (a + b) / 2.0;
        if light(mid) == now { a = mid } else { b = mid }
    }
    Some(b)
}

/// How long the sun's day lasts where up is `up` on body `b`, s; None where it does not go round (a pole).
fn sun_day(w: &World, b: usize, up: DVec3) -> Option<f64> {
    let gone = (w.local_hour(b, w.time + 60.0, up) - w.local_hour(b, w.time, up) + 12.0).rem_euclid(24.0) - 12.0;
    (gone.abs() > 1e-7).then(|| 24.0 * 60.0 / gone.abs())
}

/// "dusk in 12 min": what comes next and in how long, in the minimap's width.
fn told(light: bool, left: f64) -> String {
    let m = (left / 60.0).ceil() as u32;
    let long = match m {
        _ if left < 60.0 => "<1 min".to_string(),
        0..=99 => format!("{m} min"),
        _ => format!("{} h", (left / 3600.0).round().clamp(1.0, 99.0)),
    };
    format!("{} in {long}", if light { "dusk" } else { "dawn" })
}

impl App {
    /// The clock's words, if it shows: the time, what comes next (None: the sun neither sets nor rises), and whether that is a dusk close by.
    fn clock_says(&self) -> Option<(String, Option<(String, bool)>)> {
        if !self.settings.on(S::Clock) || !self.corner() {
            return None;
        }
        let w = &self.world;
        let (b, up) = (w.frame_at(self.me.pos), w.up_at(self.me.pos));
        let light = |t: f64| sleep::sun_deg(w, b, up, t) >= sleep::MORNING_DEG;
        let fresh = |f: &Found| f.b == b && (w.time - f.at).abs() < AGAIN && f.turn.is_none_or(|t| t > w.time);
        let found = self.dusk.get().filter(fresh).unwrap_or_else(|| Found { at: w.time, b, turn: sun_day(w, b, up).and_then(|d| turn(light, w.time, d)) });
        self.dusk.set(Some(found));
        // (in the time you play: under /timewarp the sun runs faster)
        let warp = self.clock.map_or(1.0, |c| c.1).max(1.0);
        let next = found.turn.map(|t| {
            let (now, left) = (light(w.time), (t - w.time) / warp);
            (told(now, left), now && left < SOON)
        });
        Some((sleep::clock(w.local_hour(b, w.time, up)), next))
    }

    /// Whether the clock or the minimap is in the corner at the top left.
    pub(crate) fn corner_taken(&self) -> bool {
        self.minimap().is_some() || self.settings.on(S::Clock) && self.corner()
    }

    /// Draws it, over the minimap.
    pub(crate) fn clock_draw(&self, p: &mut hud::Paint) {
        if let Some((time, next)) = self.clock_says() {
            draw(p, &time, next.as_ref().map(|n| (n.0.as_str(), n.1)), self.minimap().is_some_and(|m| self.globe.ready(m.0, crate::globe::Mode::Terrain)));
        }
    }
}

fn draw(p: &mut hud::Paint, time: &str, next: Option<(&str, bool)>, map: bool) {
    let foot = if map { EDGE + SIDE - ROW } else { EDGE + ROW };
    let back = [0.0, 0.0, 0.0, 0.6];
    if map {
        p.rect(EDGE, EDGE, hud::text_width(time) + 6.0, ROW, back, 0);
        if next.is_some() {
            p.rect(EDGE, foot, SIDE, ROW, back, 0);
        }
    } else {
        let wide = hud::text_width(next.map_or(time, |n| n.0)) + 8.0;
        hud::glass(p, EDGE - 3.0, EDGE - 3.0, wide + 6.0, if next.is_some() { 2.0 } else { 1.0 } * ROW + 6.0);
    }
    p.text_px(EDGE + 4.0, EDGE + 2.0, time, [1.0, 1.0, 1.0, 0.95], hud::SMALL);
    if let Some((words, soon)) = next {
        let c = if soon { [1.0, 0.75, 0.3, 1.0] } else { [0.85, 0.9, 0.95, 0.95] };
        p.text_px(EDGE + 4.0, foot + 2.0, words, c, hud::SMALL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The next change is found to the second, from light and from dark; a sun that never sets or rises has none.
    #[test]
    fn it_finds_when_the_light_goes_and_comes() {
        let day = 1800.0;
        let light = |t: f64| (300.0..1200.0).contains(&t.rem_euclid(day));
        for (now, then) in [(0.0, 300.0), (299.0, 300.0), (300.0, 1200.0), (1190.0, 1200.0), (1200.0, 2100.0)] {
            let got = turn(light, now, day).unwrap();
            assert!((got - then).abs() < 1.0 && got > now, "from {now}: {got}, not {then}");
        }
        assert_eq!(turn(|_| true, 5.0, day), None);
        assert_eq!(turn(|_| false, 5.0, day), None);
    }

    /// The words name what comes and fit the minimap, however long it takes.
    #[test]
    fn its_words_are_right_and_fit_the_minimap() {
        assert_eq!((told(true, 700.0), told(false, 60.0), told(true, 59.0)), ("dusk in 12 min".into(), "dawn in 1 min".into(), "dusk in <1 min".into()));
        assert_eq!((told(true, 5940.0), told(true, 5941.0), told(false, 1e9)), ("dusk in 99 min".into(), "dusk in 2 h".into(), "dawn in 99 h".into()));
        for left in [0.0, 30.0, 600.0, 5940.0, 7200.0, 1e9] {
            assert!(hud::text_width(&told(true, left)) + 4.0 <= SIDE, "{left}");
        }
    }

    /// On the real sky the clock and the sun agree: about 12 hours of light at the equator, and dusk near 18:00.
    #[test]
    fn dusk_comes_in_the_evening() {
        let w = World::with_grid(256, engine::bodies::moon_columns(256), 1, None, None, 0.0, engine::world::GENERATION);
        let up = DVec3::X;
        let day = sun_day(&w, 0, up).unwrap();
        assert!((day / engine::sky::DAY - 1.0).abs() < 0.02, "{day}");
        let light = |t: f64| sleep::sun_deg(&w, 0, up, t) >= sleep::MORNING_DEG;
        let a = turn(light, w.time, day).unwrap();
        let hour = w.local_hour(0, a, up);
        let due = if light(w.time) { 18.0 } else { 6.0 };
        assert!((hour - due).abs() < 0.6, "{hour}, not near {due}");
    }

    /// It stays on the minimap, and in the minimap's place without one.
    #[test]
    fn it_keeps_to_its_corner() {
        for map in [true, false] {
            for next in [None, Some(("dusk in 12 min", true))] {
                let mut p = hud::Paint::new(1280.0, 720.0);
                draw(&mut p, "14:20", next, map);
                for r in &p.out {
                    let (x, y) = ((r.xy[0] + 1.0) / 2.0 * 1280.0, (1.0 - r.xy[1]) / 2.0 * 720.0);
                    assert!(x >= EDGE - 7.0 && x <= EDGE + SIDE + 7.0 && y >= EDGE - 7.0 && y <= EDGE + SIDE + 7.0, "{map}: {x} {y}");
                }
            }
        }
    }
}
