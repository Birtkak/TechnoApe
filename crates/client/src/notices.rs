//! What the game tells the player as it happens (docs/design/telling.md): cards at the lower left, over the hotbar, each with what is the
//! matter and what to do about it (`engine::notice`), and the card of the last prospecting strike, whose arrow leads to the ore. The
//! chat's lines stand over them; opened, the chat keeps what the cards said and they step aside.
use crate::app::App;
use crate::hud::{self, Paint, ADV, LINE, PX};
use crate::nav;
use engine::notice::{Notice, Tone};
use engine::ore::{Find, SOUGHT};
use glam::DVec3;
use std::time::Instant;

/// The most cards at once: a fourth sends the oldest away.
const MOST: usize = 3;
/// A card's text breaks at this many characters, and what to do has this many lines.
const COLS: usize = 33;
/// As the card of a strike does.
const FIND_COLS: usize = 40;
const ROWS: usize = 2;
const TODO_ROWS: usize = 4;
const GAP: f32 = 6.0;
const LEFT: f32 = 12.0;
/// The lowest card ends this far over the screen's foot, clear of the hotbar (as the chat does).
pub(crate) const FOOT: f32 = 128.0;
/// How long a card takes to come and to go, s.
const FADE_S: f32 = 0.4;

/// The strike's other ores stand this long under the nearest, s; the way to the nearest as long as a walk to the farthest takes.
const OTHERS_S: f32 = 20.0;
const FIND_S: f32 = 300.0;
/// Once over it the card stays this long, s.
const THERE_S: f32 = 20.0;
/// So near it lies under one's feet, m.
const HERE_M: f64 = 2.5;

fn tint(t: Tone) -> [f32; 4] {
    match t {
        Tone::Info => hud::CYAN,
        Tone::Good => [0.45, 0.95, 0.55, 1.0],
        Tone::Care => [1.0, 0.78, 0.35, 1.0],
        Tone::Bad => [1.0, 0.42, 0.32, 1.0],
    }
}

/// An ore a strike found, where it lies: from its body's centre, in the body's own frame.
struct Ore {
    find: Find,
    at: DVec3,
}

/// The last strike that found something.
struct Strike {
    body: usize,
    ores: Vec<Ore>,
    /// It looked for one ore alone.
    one: bool,
    since: Instant,
    /// When one first stood over it.
    there: std::cell::Cell<Option<Instant>>,
}

#[derive(Default)]
pub(crate) struct Notices {
    /// Each with when its text came and when a card about the same first did (one that is said again does not fade in again).
    cards: Vec<(Notice, Instant, Instant)>,
    strike: Option<Strike>,
}

/// Where `f`, told from feet `from` (from the body's centre), lies.
fn place(f: &Find, from: DVec3) -> DVec3 {
    let (up, r) = (from.normalize(), from.length());
    let to = f.way.map_or(up, |(deg, m)| {
        let (n, e) = nav::north_east(up);
        let (s, c) = (deg as f64).to_radians().sin_cos();
        let (sa, ca) = (m as f64 / r).sin_cos();
        up * ca + (n * c + e * s) * sa
    });
    to * (r - f.down as f64)
}

/// `f`, which lies at `at`, as it is from feet `from` now.
fn seen_from(f: &Find, at: DVec3, from: DVec3) -> Find {
    let (up, to) = (from.normalize(), at.normalize());
    let m = up.cross(to).length().atan2(up.dot(to)) * from.length();
    let way = (m > HERE_M).then(|| (nav::bearing(up, to - up).round() as u16 % 360, m.round() as u32));
    Find { way, down: (from.length() - at.length()).round() as i32, ..f.clone() }
}

fn colour(ore: &str) -> [f32; 3] {
    SOUGHT.iter().find(|s| s.gives == ore).map_or([1.0, 0.72, 0.25], |s| s.colour)
}

impl Notices {
    /// A card up, in the place of the one about the same; `Notice::over` only takes that one off.
    pub(crate) fn put(&mut self, n: Notice, now: Instant) {
        self.cards.retain(|c| now.saturating_duration_since(c.1).as_secs_f32() < c.0.stays() && !(n.is_over() && c.0.about == n.about));
        if n.is_over() {
            return;
        }
        let first = self.cards.iter().position(|c| c.0.about == n.about).map_or(now, |k| self.cards.remove(k).2);
        self.cards.push((n, now, first));
        // (one too many: the oldest goes, of danger's only when there is nothing else)
        if self.cards.len() > MOST {
            let k = self.cards.iter().position(|c| c.0.tone != Tone::Bad).unwrap_or(0);
            self.cards.remove(k);
        }
    }

    /// What the card about `about` says while it stands, and its tone: for a window that covers the cards.
    pub(crate) fn said(&self, about: &str, now: Instant) -> Option<(String, Tone)> {
        let c = self.cards.iter().find(|c| c.0.about == about && now.saturating_duration_since(c.1).as_secs_f32() < c.0.stays())?;
        Some((c.0.line(), c.0.tone))
    }

    /// A strike's finds, told from feet `from` on `body`; none: the way to the one before is no longer shown.
    fn struck(&mut self, body: usize, from: DVec3, finds: &[Find], one: bool, now: Instant) {
        let ores: Vec<Ore> = finds.iter().map(|f| Ore { find: f.clone(), at: place(f, from) }).collect();
        self.strike = (!ores.is_empty()).then_some(Strike { body, ores, one, since: now, there: Default::default() });
    }

    /// The way to the nearest ore of the last strike for the compass: its bearing, None under one's feet, and its colour.
    pub(crate) fn way(&self, body: usize, from: DVec3, now: Instant) -> Option<(f64, [f32; 3])> {
        let s = self.strike.as_ref().filter(|s| s.body == body && now.saturating_duration_since(s.since).as_secs_f32() < FIND_S)?;
        let o = s.ores.first()?;
        Some((seen_from(&o.find, o.at, from).way?.0 as f64, colour(&o.find.ore)))
    }

    /// The cards, the newest lowest, from the screen's foot up; how high they stand in all. `here`: the body one is on, one's feet from
    /// its centre and the way one looks, degrees east of north. `seek`: the keys that pick an ore. `over`: they end at least this far
    /// over the screen's foot.
    pub(crate) fn draw(&self, p: &mut Paint, now: Instant, here: Option<(usize, DVec3, f64)>, seek: &str, over: f32) -> f32 {
        let foot = p.h - FOOT.max(over);
        let mut y = foot;
        if let (Some(s), Some((body, from, looks))) = (&self.strike, here) {
            let age = now.saturating_duration_since(s.since).as_secs_f32();
            if s.there.get().is_none() && s.ores.first().is_some_and(|o| seen_from(&o.find, o.at, from).way.is_none()) {
                s.there.set(Some(now));
            }
            let done = s.there.get().is_some_and(|t| now.saturating_duration_since(t).as_secs_f32() > THERE_S);
            if s.body == body && age < FIND_S && !done {
                y = find_card(p, y, s, from, looks, age, seek) - GAP;
            }
        }
        for (n, at, first) in self.cards.iter().rev() {
            let (age, stays) = (now.saturating_duration_since(*at).as_secs_f32(), n.stays());
            if age < stays {
                let a = (now.saturating_duration_since(*first).as_secs_f32() / FADE_S).min((stays - age) / FADE_S).min(1.0);
                y = card(p, y, n, a) - GAP;
            }
        }
        foot - y
    }
}

/// How far over the foot of the view the cards and the chat end, to stay clear of a box in the middle: `at` is where it begins across
/// the view and how far over the foot its top is, `right` how far they reach. 0: it is not in their way.
pub(crate) fn clear_of(at: Option<(f32, f32)>, right: f32) -> f32 {
    at.filter(|b| b.0 < right + GAP).map_or(0.0, |b| b.1 + 8.0)
}

/// Where the widest card ends: a strike's.
pub(crate) fn card_right() -> f32 {
    LEFT + 62.0 + FIND_COLS as f32 * ADV * PX
}

/// `s` in at most `rows` lines of `cols` characters; what is cut ends in "..".
fn lines(s: &str, cols: usize, rows: usize) -> Vec<String> {
    let mut l = hud::wrap(s, cols);
    if l.len() > rows {
        l.truncate(rows);
        let last = l.last_mut().unwrap();
        *last = format!("{}..", last.chars().take(cols - 2).collect::<String>().trim_end());
    }
    l
}

/// A pane of `h` over `foot`, its edge in `c`; where it begins.
fn pane(p: &mut Paint, foot: f32, w: f32, h: f32, c: [f32; 4]) -> f32 {
    let y = foot - h;
    hud::glass(p, LEFT, y, w, h);
    p.rect(LEFT, y, 4.0, h, c, 0);
    y
}

fn card(p: &mut Paint, foot: f32, n: &Notice, a: f32) -> f32 {
    let cols = COLS.min(((p.w - 2.0 * LEFT - 26.0) / (ADV * PX)) as usize).max(8);
    let (title, todo) = (lines(&n.title, cols, ROWS), if n.todo.is_empty() { Vec::new() } else { lines(&n.todo, cols, TODO_ROWS) });
    let w = title.iter().chain(&todo).map(|l| hud::text_width(l)).fold(0.0, f32::max) + 28.0;
    let start = p.out.len();
    let c = tint(n.tone);
    let top = pane(p, foot, w, (title.len() + todo.len()) as f32 * LINE + 14.0, c);
    let mut y = top + 8.0;
    for (l, c) in title.iter().map(|l| (l, c)).chain(todo.iter().map(|l| (l, [0.92, 0.94, 0.97, 1.0]))) {
        p.text(LEFT + 16.0, y, l, c);
        y += LINE;
    }
    p.out[start..].iter_mut().for_each(|r| r.colour[3] *= a);
    top
}

fn find_card(p: &mut Paint, foot: f32, s: &Strike, from: DVec3, looks: f64, age: f32, seek: &str) -> f32 {
    let room = ((p.w - 2.0 * LEFT - 64.0) / (ADV * PX)) as usize;
    let near = seen_from(&s.ores[0].find, s.ores[0].at, from);
    let rest: Vec<Find> = s.ores[1..].iter().filter(|_| age < OTHERS_S).map(|o| seen_from(&o.find, o.at, from)).collect();
    let todo = match near.way {
        None if near.down > 0 => "Dig down here".to_string(),
        None => "It is right here".to_string(),
        Some(_) if s.one || age >= OTHERS_S => "Follow the arrow".to_string(),
        Some(_) => format!("Follow the arrow. {seek}: one ore"),
    };
    let head = lines(&near.text(), room.min(FIND_COLS), ROWS);
    let todo = lines(&todo, room.min(FIND_COLS), ROWS);
    let rest: Vec<(String, [f32; 3])> = rest.iter().flat_map(|f| lines(&f.text(), room.min(FIND_COLS), ROWS).into_iter().map(|l| (l, colour(&f.ore)))).collect();
    let w = head.iter().chain(&todo).chain(rest.iter().map(|r| &r.0)).map(|l| hud::text_width(l)).fold(0.0, f32::max) + 62.0;
    let main = ((head.len() + todo.len()) as f32 * LINE).max(40.0);
    let h = main + rest.len() as f32 * LINE + if rest.is_empty() { 14.0 } else { 22.0 };
    let [r, g, b] = colour(&near.ore);
    let top = pane(p, foot, w, h, [r, g, b, 1.0]);
    arrow(p, (LEFT + 28.0, top + 7.0 + main / 2.0), near.way.map(|w| w.0 as f64 - looks), [r, g, b, 1.0]);
    let x = LEFT + 52.0;
    let mut y = top + 8.0;
    for l in &head {
        p.text(x, y, l, [r, g, b, 1.0]);
        y += LINE;
    }
    for l in &todo {
        p.text(x, y, l, [0.92, 0.94, 0.97, 1.0]);
        y += LINE;
    }
    y = top + 8.0 + main + 8.0;
    for (l, [r, g, b]) in &rest {
        p.text(x, y, l, [*r, *g, *b, 0.85]);
        y += LINE;
    }
    top
}

/// An arrow about `mid` that points `turn` degrees right of straight on; None: straight down, to what lies underfoot.
fn arrow(p: &mut Paint, mid: (f32, f32), turn: Option<f64>, c: [f32; 4]) {
    let (s, k) = turn.map_or((0.0, -1.0), |t| { let t = t.to_radians().sin_cos(); (t.0 as f32, t.1 as f32) });
    // (made of squares: the paint has no slanted line)
    let mut dot = |along: f32, aside: f32| {
        let (x, y) = (mid.0 + along * s + aside * k, mid.1 - along * k + aside * s);
        p.rect(x - 2.0, y - 2.0, 4.0, 4.0, c, 0);
    };
    (-7..=7).for_each(|i| dot(i as f32 * 2.0, 0.0));
    (1..=5).for_each(|i| { dot(14.0 - i as f32 * 1.8, i as f32 * 1.8); dot(14.0 - i as f32 * 1.8, i as f32 * -1.8) });
}

impl App {
    /// A card, kept for the opened chat and the log too.
    pub(crate) fn notice(&mut self, n: Notice) {
        if !n.is_over() {
            self.kept_line(n.line());
        }
        self.notices.put(n, Instant::now());
    }

    /// A strike's answer (`ToClient::Prospect`).
    pub(crate) fn prospected(&mut self, ore: &str, reach: u32, finds: &[Find]) {
        let body = self.world.frame_at(self.me.pos);
        let Some(b) = self.world.bodies.get(body) else { return };
        self.notices.struck(body, self.me.pos - b.centre, finds, !ore.is_empty(), Instant::now());
        if finds.is_empty() {
            // (a flint pick finds two kinds: another ore may well lie near, so the kinds are named)
            let seeks = self.struck_for;
            let none = |only: &[String]| engine::ore::choices(b, engine::items::PROSPECT_MAX as f64, only).is_empty();
            return self.notice(match (none(&[]), none(seeks)) {
                (true, _) => no_veins(),
                (_, true) => none_here(),
                _ => none_near(&sought_name(ore, seeks), reach),
            });
        }
        self.notices.cards.retain(|c| c.0.about != PROSPECT);
        finds.iter().for_each(|f| self.kept_line(f.text()));
    }

    pub(crate) fn notices_draw(&self, p: &mut Paint, fwd: DVec3, over: f32) -> f32 {
        let body = self.world.frame_at(self.me.pos);
        let here = self.world.bodies.get(body).map(|b| {
            let from = self.me.pos - b.centre;
            (body, from, nav::bearing(from.normalize(), fwd))
        });
        self.notices.draw(p, Instant::now(), here, "Shift+wheel", over)
    }
}

const PROSPECT: &str = "prospect";

/// What a strike for `ore` (empty: any) with a tool that finds the kinds `seeks` alone (empty: every one) did not find.
pub(crate) fn sought_name(ore: &str, seeks: &[String]) -> String {
    if seeks.is_empty() {
        return SOUGHT.iter().find(|s| s.gives == ore).map_or("ore".to_string(), |s| s.name.to_lowercase());
    }
    let gives = |n: &String| engine::ore::MINERALS.kinds.iter().any(|k| k.name == *n && (ore.is_empty() || k.gives == ore));
    seeks.iter().filter(|n| gives(n)).cloned().collect::<Vec<_>>().join(" or ")
}

/// A tool that finds a few kinds alone, on a world where none of them forms.
fn none_here() -> Notice {
    Notice::new(Tone::Care, PROSPECT, "This tool finds no ore here", "Strike with a metal hammer: it finds every ore")
}

/// A world where no kind of ore body forms.
fn no_veins() -> Notice {
    Notice::new(Tone::Care, PROSPECT, "No veins on this world", "No strike will find any here")
}

/// Nothing within `reach` m: how far to walk before another strike hears new ground.
fn none_near(name: &str, reach: u32) -> Notice {
    // (a title holds 32 letters)
    let near = format!("No {name} within {reach}m");
    let title = if near.len() > 32 { format!("No {name}") } else { near };
    Notice::new(Tone::Care, PROSPECT, title, format!("Walk {reach}m on, then strike again"))
}

/// A prospecting tool struck on ground that is no rock (its own card: the last strike's finds stay).
pub(crate) fn no_rock() -> Notice {
    Notice::new(Tone::Info, "no rock", "Only bare rock tells of ore", "Strike a rock, or dig down until you reach one")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn find(ore: &str, way: Option<(u16, u32)>, down: i32) -> Find {
        Find { ore: ore.into(), way, down, wet: false }
    }

    /// Cards and chat stand over what is told in the middle where the screen is too narrow for both.
    #[test]
    fn cards_keep_clear_of_a_box_in_the_middle() {
        let (now, mut n) = (Instant::now(), Notices::default());
        n.put(Notice::new(Tone::Info, "photo", "A card as wide as a card can be, x", "and what is to be done about it, x"), now);
        let from = DVec3::new(0.0, 4000.0, 100.0);
        n.struck(0, from, &[find("titanium", Some((45, 1280)), 121), find("iron", None, 9), find("coal", Some((225, 900)), -14)], false, now);
        for w in (800..2000).step_by(40).map(|w| w as f32) {
            // the box as linking and a blueprint in hand have it
            let (left, up) = ((w - 560.0) / 2.0, 220.0);
            let mut p = Paint::new(w, 720.0);
            n.draw(&mut p, now + Duration::from_secs(1), Some((0, from, 10.0)), "Shift+wheel", clear_of(Some((left, up)), card_right()));
            let (right, foot) = p.out.iter().fold((0.0f32, 0.0f32), |m, r| (m.0.max((r.xy[2] + 1.0) / 2.0 * w), m.1.max((1.0 - r.xy[1]) * 360.0)));
            assert!(right <= card_right() + 0.1, "{w}: {right}");
            assert!(right <= left || foot <= 720.1 - up, "{w}: {right} {foot}");
        }
        assert_eq!(clear_of(None, card_right()), 0.0);
    }

    /// The way told leads there: walked along it, the metres run down to none and the depth stays.
    #[test]
    fn the_way_to_the_ore_is_followed_on_foot() {
        let from = DVec3::new(3000.0, 1200.0, 2500.0);
        for deg in [0, 92, 200, 315] {
            let f = find("iron", Some((deg, 200)), 21);
            let at = place(&f, from);
            assert_eq!(seen_from(&f, at, from), f, "{deg}");
            // (half way there)
            let half = (from.normalize() + at.normalize()).normalize() * from.length();
            let now = seen_from(&f, at, half);
            assert_eq!((now.way.unwrap().1, now.down), (100, 21), "{deg}");
            let over = at.normalize() * (from.length() - 5.0);
            assert_eq!(seen_from(&f, at, over).text(), "Iron 16m DOWN", "{deg}");
        }
    }

    /// The same matter keeps one card, a fourth sends the oldest away, and each goes in its time.
    #[test]
    fn cards_replace_and_go() {
        let (mut n, t) = (Notices::default(), Instant::now());
        let height = |n: &Notices, t: Instant| n.draw(&mut Paint::new(1280.0, 720.0), t, None, "", 0.0);
        n.put(Notice::new(Tone::Care, "ship", "Too low", "x"), t);
        let one = height(&n, t);
        n.put(Notice::new(Tone::Care, "ship", "Too fast", "x"), t);
        assert_eq!((n.cards.len(), height(&n, t)), (1, one));
        (0..4).for_each(|k| n.put(Notice::new(Tone::Info, k.to_string(), "News", "x"), t));
        assert_eq!(n.cards.len(), MOST);
        // (what no longer holds is taken off, and nothing is said of a matter without a card)
        n.put(Notice::over("3"), t);
        n.put(Notice::over("ship"), t);
        assert_eq!((n.cards.len(), n.said("3", t)), (MOST - 1, None));
        assert_eq!(height(&n, t + Duration::from_secs(60)), 0.0);
    }

    /// Whatever is told, it is on the screen at every size, and never more than the lines a card has.
    #[test]
    fn all_of_it_is_on_the_screen() {
        let (mut n, t) = (Notices::default(), Instant::now());
        let long = "something long that nobody should write on a card but somebody will ".repeat(4);
        let from = DVec3::new(0.0, 4000.0, 100.0);
        n.put(Notice::new(Tone::Bad, "a", &long, &long), t);
        n.struck(0, from, &[find("titanium", Some((45, 1280)), 121), find("iron", None, 9), find("coal", Some((225, 900)), -14)], false, t);
        for (.., w, h) in crate::ui_fit::ui_sizes() {
            let mut p = Paint::new(w, h);
            n.draw(&mut p, t + Duration::from_secs(1), Some((0, from, 10.0)), "Shift+wheel", 0.0);
            let off = p.out.iter().filter(|r| r.glyph != 0 && r.xy.iter().any(|v| !(-1.001..=1.001).contains(v))).count();
            assert!(!p.out.is_empty() && off == 0, "{w} x {h}: {off} letters off the screen");
        }
    }

    #[test]
    fn a_strike_that_hears_nothing_says_what_to_do() {
        assert_eq!(none_near("iron", 1280).line(), "No iron within 1280m. Walk 1280m on, then strike again");
        let flint = &engine::items::ITEMS.get(engine::items::ITEMS.named("flint pick").unwrap()).unwrap().tool.as_ref().unwrap().seeks;
        assert_eq!(["", "copper", "iron"].map(|o| sought_name(o, flint)), ["copper gravel or bog iron", "copper gravel", "bog iron"], "what a flint pick finds, not all copper");
        assert_eq!([sought_name("", &[]), sought_name("copper", &[])], ["ore", "copper"]);
        assert_eq!(none_near("copper gravel or bog iron", 1280).title, "No copper gravel or bog iron");
        assert_eq!(none_near("copper gravel", 1280).title, "No copper gravel within 1280m");
    }
}
