//! Subtitles (Settings, Accessibility; off as the game comes): the sounds heard, in words at the right edge over what is picked up, with an
//! arrow to the side each comes from. The words are data/captions.toml's.
use crate::app::App;
use crate::book::TEXT;
use crate::hud;
use glam::DVec3;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::time::Instant;

/// Seconds a line stays after its sound was last told, the last of them fading.
const STAYS: f32 = 3.0;
const FADES: f32 = 0.5;
/// Seconds of quiet after which a sound that goes on counts as begun again.
const QUIET: f32 = 8.0;
/// How loud a held sound is asked to be before it counts as heard.
const HEARD: f32 = 0.1;
/// And how loud one played at a place still is at the head.
const FAINT: f32 = 0.02;
/// Sounds of the player's own doing when they have no place: not told.
const OWN: [&str; 3] = ["hurt", "jet", "grapple"];
/// The most letters of a line's words, and what an arrow adds.
const LETTERS: usize = 24;
const ARROW: usize = 9;
/// How far right of the middle the panes over the hotbar reach (`hud::suit`).
const PANES: f32 = 296.0;
const SHOWN: usize = 4;
const ROW: f32 = 22.0;
/// The room the lines take over the picked up things' own.
pub(crate) const HIGH: f32 = SHOWN as f32 * ROW + 4.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    each: BTreeMap<String, String>,
    start: BTreeMap<String, String>,
    // (read for its test: every sound of the world is in one of the three)
    #[allow(dead_code)]
    none: Quiet,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Quiet {
    #[allow(dead_code)]
    rows: Vec<String>,
}

fn file() -> &'static File {
    static F: std::sync::OnceLock<File> = std::sync::OnceLock::new();
    F.get_or_init(|| toml::from_str(include_str!("../../../data/captions.toml")).unwrap_or_else(|e| panic!("data/captions.toml: {e}")))
}

/// Where a sound comes from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Source {
    /// All round, or in the head.
    Round,
    /// A place in the world.
    At(DVec3),
    /// A way from the head, as `Audio::hold_from` has it: shorter the less it is from one side.
    Way(DVec3),
}

struct Line {
    text: &'static str,
    /// The sound that began it: where others of the same words are doesn't move its arrow.
    row: &'static str,
    from: Source,
    at: Instant,
}

/// The lines on the screen, and when each held or rhythmic sound was last heard. Nothing is kept while `on` is off.
#[derive(Default)]
pub(crate) struct Captions {
    pub(crate) on: bool,
    /// The screen shows lines now: no window is open over them.
    seen: bool,
    lines: Vec<Line>,
    heard: BTreeMap<&'static str, Instant>,
}

impl Captions {
    pub(crate) fn turn(&mut self, on: bool, seen: bool) {
        if on != self.on {
            *self = Captions { on, ..Default::default() };
        }
        self.seen = seen;
    }

    /// Sound `row` was played, `loud` at the head.
    pub(crate) fn played(&mut self, row: &str, from: Source, loud: f32, now: Instant) {
        if !self.on || loud < FAINT || from == Source::Round && OWN.contains(&row) {
            return;
        }
        match file().each.get_key_value(row) {
            Some((row, t)) => self.show(row, t, from, now),
            None => self.goes_on(row, from, now),
        }
    }

    /// Sound `row` is held at `gain` this frame.
    pub(crate) fn held(&mut self, row: &str, gain: f32, way: DVec3, now: Instant) {
        if self.on && gain >= HEARD {
            self.goes_on(row, if way == DVec3::ZERO { Source::Round } else { Source::Way(way) }, now);
        }
    }

    fn goes_on(&mut self, row: &str, from: Source, now: Instant) {
        let Some((row, t)) = file().start.get_key_value(row) else { return };
        let fresh = self.heard.get(t.as_str()).is_none_or(|b| now.duration_since(*b).as_secs_f32() > QUIET);
        // (what begins behind a window is told once that is shut)
        if fresh && !self.seen {
            return;
        }
        self.heard.insert(t, now);
        if fresh {
            self.show(row, t, from, now);
        } else if let Some(l) = self.lines.iter_mut().find(|l| l.row == row) {
            l.from = from;
        }
    }

    /// A line for `text`; one that stands is told anew in its place, so the others don't move.
    fn show(&mut self, row: &'static str, text: &'static str, from: Source, now: Instant) {
        self.lines.retain(|l| now.duration_since(l.at).as_secs_f32() < STAYS);
        match self.lines.iter_mut().find(|l| l.text == text) {
            Some(l) => (l.row, l.from, l.at) = (row, from, now),
            None => {
                if self.lines.len() >= SHOWN {
                    let oldest = (0..self.lines.len()).min_by_key(|k| self.lines[*k].at).unwrap_or(0);
                    self.lines.remove(oldest);
                }
                self.lines.push(Line { text, row, from, at: now });
            }
        }
    }

    /// The lines over `foot`, as the head `ear` (where it is, its right, up and ahead) hears them.
    pub(crate) fn draw(&self, p: &mut hud::Paint, foot: f32, ear: &[DVec3; 4], now: Instant) {
        let letter = hud::ADV * TEXT;
        let lines = self.lines.iter().filter_map(|l| Some((l, STAYS - now.saturating_duration_since(l.at).as_secs_f32())).filter(|l| l.1 > 0.0));
        for (k, (l, left)) in lines.enumerate() {
            let a = (left / FADES).min(1.0);
            let text = worded(l.text, side(l.from, ear));
            let w = 16.0 + letter * text.chars().count() as f32;
            let (x, y) = (p.w - 12.0 - w, foot - HIGH + k as f32 * ROW);
            p.rect(x, y, w, ROW - 2.0, [0.02, 0.05, 0.09, 0.72 * a], 0);
            p.text_px(x + 8.0, y + 3.0, &text, [1.0, 1.0, 1.0, a], TEXT);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    None,
    Left,
    Right,
    Behind,
}

/// The side the head hears it from: ahead, over, under and right beside it are none.
fn side(from: Source, ear: &[DVec3; 4]) -> Side {
    let way = match from {
        Source::Round => return Side::None,
        Source::At(p) if p.distance(ear[0]) < 1.5 => return Side::None,
        Source::At(p) => (p - ear[0]).normalize(),
        Source::Way(w) => w,
    };
    match (way.dot(ear[1]), way.dot(ear[3])) {
        (x, _) if x > 0.4 => Side::Right,
        (x, _) if x < -0.4 => Side::Left,
        (_, z) if z < -0.4 => Side::Behind,
        _ => Side::None,
    }
}

fn worded(text: &str, side: Side) -> String {
    match side {
        Side::None => text.into(),
        Side::Left => format!("< {text}"),
        Side::Right => format!("{text} >"),
        Side::Behind => format!("{text} (behind)"),
    }
}

impl App {
    /// Where the room at the right edge ends for the pins and the notes: over the subtitles too while they are on.
    pub(crate) fn right_foot(&self, w: f32, h: f32) -> f32 {
        right_foot(w, h, self.settings.on(crate::settings::S::Subtitles))
    }

    /// The lines on the screen, but at a helm, whose dials stand there, and beside a ship that cannot fly, whose drawing does.
    pub(crate) fn captions_draw(&self, p: &mut hud::Paint) {
        if self.helm.is_none() && self.dead.is_none() && self.liftoff.unfit(Instant::now()).is_none() {
            self.audio.captions.draw(p, foot(p.w, p.h), &self.audio.ear, Instant::now());
        }
    }
}

/// Where the lines end: over the picked up things' place, and on a narrow screen over the suit's pane and dose beside the vitals too.
fn foot(w: f32, h: f32) -> f32 {
    let wide = 28.0 + hud::ADV * TEXT * (LETTERS + ARROW) as f32;
    h - if w / 2.0 - PANES < wide { 232.0 } else { crate::pickups::HIGH }
}

fn right_foot(w: f32, h: f32, on: bool) -> f32 {
    let pins = crate::pins::foot(h);
    if on { pins.min(foot(w, h) - HIGH) } else { pins }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn on() -> Captions {
        let mut c = Captions::default();
        c.turn(true, true);
        c
    }
    fn texts(c: &Captions, now: Instant) -> Vec<&'static str> {
        c.lines.iter().filter(|l| now.duration_since(l.at).as_secs_f32() < STAYS).map(|l| l.text).collect()
    }

    #[test]
    fn every_sound_of_the_world_has_its_words_or_is_left_out_on_purpose() {
        let rows = crate::audio::parse(include_str!("../../../data/sounds.toml")).unwrap();
        let f = file();
        for r in rows.iter().filter(|r| r.bus != crate::audio::Bus::Ui && r.name != "music.menu") {
            // (what is dug, laid, trodden on, opened and shut is the player's own doing nearly always; bases are heard in others)
            if ["dig.", "place.", "step.", "open.", "close.", "base."].iter().any(|p| r.name.starts_with(p)) {
                continue;
            }
            let n = f.each.contains_key(&r.name) as u32 + f.start.contains_key(&r.name) as u32 + f.none.rows.contains(&r.name) as u32;
            assert_eq!(n, 1, "data/captions.toml: '{}' goes in one of [each], [start] and [none]", r.name);
        }
        for (row, t) in f.each.iter().chain(&f.start) {
            assert!(rows.iter().any(|r| r.name == *row), "no sound '{row}'");
            assert!((1..=LETTERS).contains(&t.chars().count()) && t.is_ascii(), "{row}: '{t}'");
        }
        for v in include_str!("../../../data/creatures.toml").lines().filter_map(|l| l.strip_prefix("voice = \"")?.split('"').next()).filter(|v| !v.is_empty()) {
            assert!(f.each.contains_key(v) || f.start.contains_key(v), "an animal's voice '{v}' has words");
        }
        assert!(f.none.rows.iter().all(|n| rows.iter().any(|r| r.name == *n)));
    }

    #[test]
    fn a_call_is_told_each_time_and_a_machine_as_it_starts() {
        let (t, s) = (Instant::now(), Duration::from_secs);
        let mut c = on();
        c.played("wolf.howl", Source::Round, 1.0, t);
        c.held("rain", 0.05, DVec3::ZERO, t);
        assert_eq!(texts(&c, t), ["A wolf howls"], "rain too soft to hear is not told");
        for k in 0..100 {
            c.held("rain", 0.8, DVec3::ZERO, t + Duration::from_millis(100 * k));
        }
        assert_eq!(texts(&c, t + s(1)), ["A wolf howls", "Rain"]);
        assert!(texts(&c, t + s(9)).is_empty(), "it still rains, and that was told");
        c.played("wolf.howl", Source::Round, 1.0, t + s(9));
        c.played("wolf.howl", Source::Round, 1.0, t + s(11));
        assert_eq!(texts(&c, t + s(13)), ["A wolf howls"]);
        c.held("rain", 0.8, DVec3::ZERO, t + s(20));
        assert_eq!(texts(&c, t + s(20)), ["Rain"], "after a dry while it is told again");
        // no more than fit, the one told longest ago gone first; two rows of one name are one line
        for (k, r) in ["saw.whine", "fox.bark", "gear.whir", "duck.quack", "owl", "gull.cry"].iter().enumerate() {
            c.played(r, Source::Round, 1.0, t + s(30) + Duration::from_millis(k as u64));
        }
        assert_eq!(texts(&c, t + s(31)), ["A fox barks", "A duck quacks", "An owl hoots", "A gull cries"]);
        // what begins behind a window is told when that is shut, what was told before it opened is not told again
        let mut c = on();
        c.held("hail", 0.8, DVec3::ZERO, t);
        c.turn(true, false);
        for k in 0..20 {
            ["hail", "rain"].map(|r| c.held(r, 0.8, DVec3::ZERO, t + s(k)));
        }
        c.turn(true, true);
        ["hail", "rain"].map(|r| c.held(r, 0.8, DVec3::ZERO, t + s(20)));
        assert_eq!(texts(&c, t + s(20)), ["Rain"]);
        // one's own cry is not told, another's is; nor what is too far to hear
        let mut c = on();
        c.played("hurt", Source::Round, 1.0, t);
        c.played("fox.bark", Source::At(DVec3::X), 0.01, t);
        c.played("hurt", Source::At(DVec3::X), 1.0, t);
        assert_eq!(texts(&c, t), ["Someone is hurt"]);
        // switched off nothing is kept, and what makes no line makes none
        c.turn(false, true);
        c.played("wolf.howl", Source::Round, 1.0, t + s(31));
        assert!(c.lines.is_empty());
        let mut c = on();
        c.played("pickup", Source::Round, 1.0, t);
        assert!(c.lines.is_empty());
    }

    #[test]
    fn the_arrow_points_to_the_side_it_comes_from() {
        let ear = [DVec3::splat(10.0), DVec3::X, DVec3::Y, DVec3::Z];
        let at = |x: f64, y: f64, z: f64| side(Source::At(ear[0] + DVec3::new(x, y, z)), &ear);
        assert_eq!([at(9.0, 0.0, 9.0), at(-9.0, 0.0, 1.0), at(0.0, 0.0, 9.0), at(0.5, 0.0, -9.0), at(0.0, 20.0, 1.0), at(1.0, 0.0, 0.0), at(0.0, 0.0, 0.0)],
            [Side::Right, Side::Left, Side::None, Side::Behind, Side::None, Side::None, Side::None]);
        // a hall of machines all round has none
        assert_eq!([side(Source::Way(DVec3::X * 0.2), &ear), side(Source::Way(-DVec3::X), &ear), side(Source::Round, &ear)], [Side::None, Side::Left, Side::None]);
        assert_eq!(worded("A wolf howls", Side::Left), "< A wolf howls");
    }

    #[test]
    fn the_lines_stand_between_the_pins_and_what_is_picked_up() {
        let t = Instant::now();
        let ear = [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z];
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            let mut c = on();
            c.lines = (0..SHOWN).map(|_| Line { text: "wwwwwwwwwwwwwwwwwwwwwwww", row: "", from: Source::Way(-DVec3::Z), at: t }).collect();
            let mut p = hud::Paint::new(w, h);
            c.draw(&mut p, foot(w, h), &ear, t);
            for r in &p.out {
                let b = [(r.xy[0] + 1.0) / 2.0 * w, (1.0 - r.xy[3]) / 2.0 * h, (r.xy[2] + 1.0) / 2.0 * w, (1.0 - r.xy[1]) / 2.0 * h];
                assert!((b[0] >= w / 2.0 + PANES || b[3] <= h - 232.0) && b[2] <= w && b[1] >= right_foot(w, h, true) - 0.1 && b[3] <= h - crate::pickups::HIGH, "{w}x{h}: {b:?}");
            }
            assert_eq!(right_foot(w, h, false), crate::pins::foot(h));
        }
    }
}
