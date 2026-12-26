//! The sleep page (a bed lain on): what the clock says, what it says on waking, and whether the sun is up then.
use crate::app::App;
use crate::settings::S;
use engine::world::World;
use glam::DVec3;

/// The sun this far over the horizon is morning, degrees.
pub(crate) const MORNING_DEG: f64 = 2.0;
/// The most hours a sleep lasts, as the server has it.
const MOST: u32 = 24;

/// The hours from now until it is light after a dark hour, `sun` its height after so many hours, degrees. None: not within one sleep.
fn morning(sun: impl Fn(u32) -> f64) -> Option<u32> {
    let mut dark = sun(0) < MORNING_DEG;
    (1..=MOST).find(|h| {
        let light = sun(*h) >= MORNING_DEG;
        let comes = dark && light;
        dark = !light;
        comes
    })
}

/// World time `h` hours of sleep from now.
fn after(w: &World, h: u32) -> f64 {
    w.time + h as f64 / 24.0 * engine::sky::DAY
}

/// How high the sun stands at `t` where up is `up` on body `b`, degrees.
pub(crate) fn sun_deg(w: &World, b: usize, up: DVec3, t: f64) -> f64 {
    let p = w.pose(b, t);
    let s = p.rot.inverse() * (w.sky.sun(t) - p.centre);
    s.normalize().dot(up.normalize()).clamp(-1.0, 1.0).asin().to_degrees()
}

pub(crate) fn clock(hour: f64) -> String {
    let m = (hour * 60.0).round() as u32 % (24 * 60);
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// The page's words on the hours chosen: what the clock says now and on waking, and the light then.
fn told(now: f64, then: f64, light: bool) -> String {
    format!("It is {} here. You wake at {}, {}. Esc stays lying awake; then crouch or jump gets up.", clock(now), clock(then), if light { "in daylight" } else { "in the dark" })
}

fn hours(h: u32) -> String {
    format!("{h} hour{}", if h == 1 { "" } else { "s" })
}

/// The page's buttons under the slider, each with the hours it sleeps; Back has none.
fn buttons(h: u32, dawn: Option<u32>) -> Vec<(String, Option<u32>)> {
    let until = dawn.map(|d| (format!("Sleep until morning, {}", hours(d)), Some(d)));
    [(format!("Sleep {}", hours(h)), Some(h))].into_iter().chain(until).chain([("Back".to_string(), None)]).collect()
}

impl App {
    /// The body lain on and up there; None in open space, which has no morning.
    fn bed_at(&self) -> Option<(usize, DVec3)> {
        let b = self.world.frame_at(self.me.pos);
        (b < self.world.bodies.len()).then(|| (b, self.world.up_at(self.me.pos)))
    }

    pub(crate) fn sleep_buttons(&self) -> Vec<(String, Option<u32>)> {
        let w = &self.world;
        let dawn = self.bed_at().and_then(|(b, up)| morning(|h| sun_deg(w, b, up, after(w, h))));
        buttons(self.settings.get(S::SleepHours) as u32, dawn)
    }

    pub(crate) fn sleep_hint(&self) -> String {
        let w = &self.world;
        let Some((b, up)) = self.bed_at() else { return "Esc stays lying awake; then crouch or jump gets up.".into() };
        let t = after(w, self.settings.get(S::SleepHours) as u32);
        told(w.local_hour(b, w.time, up), w.local_hour(b, t, up), sun_deg(w, b, up, t) > 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morning_is_the_first_light_after_the_dark() {
        // a sun up from hour `from` for twelve hours, now being hour 0
        let day = |from: i32| move |h: u32| if (h as i32 - from).rem_euclid(24) < 12 { 30.0 } else { -30.0 };
        assert_eq!(morning(day(9)), Some(9), "at night: when it gets light");
        assert_eq!(morning(day(-4)), Some(20), "by day: the next one");
        assert_eq!(morning(day(1)), Some(1));
        assert_eq!((morning(|_| 30.0), morning(|_| -30.0)), (None, None), "no morning where the sun stands still");
    }

    #[test]
    fn the_page_says_when_one_wakes() {
        assert_eq!(told(21.66, 5.66, false), "It is 21:40 here. You wake at 05:40, in the dark. Esc stays lying awake; then crouch or jump gets up.");
        assert!(told(23.999, 8.0, true).starts_with("It is 00:00 here. You wake at 08:00, in daylight."));
        let rows = |h, d| buttons(h, d).into_iter().map(|b| b.0).collect::<Vec<_>>();
        assert_eq!(rows(8, Some(1)), ["Sleep 8 hours", "Sleep until morning, 1 hour", "Back"]);
        assert_eq!(rows(1, None), ["Sleep 1 hour", "Back"]);
        assert_eq!(buttons(8, Some(10)).iter().map(|b| b.1).collect::<Vec<_>>(), [Some(8), Some(10), None]);
    }

    /// The sun that the page goes by is the one the clock does: high at noon, under the horizon at midnight.
    #[test]
    fn the_sun_stands_as_the_clock_says() {
        let w = World::with_grid(256, engine::bodies::moon_columns(256), 1, None, None, 0.0, engine::world::GENERATION);
        for b in 0..2.min(w.bodies.len()) {
            let up = DVec3::X;
            for (hour, high) in [(12.0, true), (0.0, false)] {
                let t = w.next_local_hour(b, w.time, up, hour).unwrap();
                assert_eq!(sun_deg(&w, b, up, t) > 40.0, high, "body {b} at {hour}: {}", sun_deg(&w, b, up, t));
            }
        }
    }
}
