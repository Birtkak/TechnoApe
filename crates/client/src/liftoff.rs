//! A ship's lift-off on this screen ([0586], `engine::liftoff`): the pilot's checklist down the left, the count large beside the ship for everyone near,
//! "LIFT-OFF" with who left for where, the ticks of the count, and how hard the engines nearby roar and shake the view.
use crate::app::App;
use crate::hud::{self, Paint, LINE};
use engine::liftoff::{Check, Go, Told, Unfit, CARGO, LIT_S};
use std::time::Instant;

/// How long the list of a ship that cannot fly stays, s (its pilot does not sit in it); one in a cockpit is told anew each second.
const LIST_S: f32 = 15.0;
/// How long "LIFT-OFF" and a stopped count stay, s.
const OFF_S: f32 = 6.0;
const STOP_S: f32 = 4.0;
/// How long the name of a world reached stays, s: time to read three lines before the hatch.
const THERE_S: f32 = 14.0;
/// A number of the count stays this long if the next does not come (a slow frame, a slow link), s.
const COUNT_S: f32 = 3.0;
/// The list's text breaks at this many characters.
const COLS: usize = 44;
/// The roar is whole within this of the engines, m, and falls as the distance past it.
const LOUD_M: f64 = 25.0;
/// How far the view shakes at the loudest, m.
const SHAKE: f64 = 0.035;

const GREEN: [f32; 4] = [0.45, 0.95, 0.55, 1.0];
const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 1.0];
const RED: [f32; 4] = [1.0, 0.42, 0.32, 1.0];
const WHITE: [f32; 4] = [0.95, 0.96, 0.98, 1.0];

/// What stands large on the screen: a count and the lift-off right of the middle, where the ship is what one looks at; why one stopped in the middle.
#[derive(Clone, Debug, PartialEq)]
enum Shown {
    Count(u8),
    Stopped(String),
    Off(String),
    /// Another world reached: its name, a line, and what waits outside.
    Arrived(String, String, Vec<Check>),
}

#[derive(Default)]
pub(crate) struct LiftOff {
    list: Option<(Vec<Check>, Instant)>,
    /// What the craft of that list looks like when it cannot fly, and how many came before it.
    unfit: Option<(Unfit, engine::rigid::Rigid)>,
    looked: u32,
    /// The ship it is about, and since when it stands there.
    shown: Option<(u32, Shown, Instant)>,
    /// The ship near by that last lit its engines to fly by itself, and when.
    quiet: Option<(u32, Instant)>,
    /// How loud the engines of the ships nearby are here, 0 to 1 (`rigid::exhaust`, each frame).
    pub(crate) roar: f32,
    /// How hard the air roars round what comes in fast near by, or round the ship this player is in, 0 to 1 (`entry`, each frame).
    pub(crate) entry: f32,
    /// A crash near by: how hard it shook, and when.
    struck: Option<(f32, Instant)>,
    /// Where the list ends as last drawn, px from the top; 0: there is none. The closed chat keeps under it.
    pub(crate) foot: std::cell::Cell<f32>,
    /// And where it begins.
    pub(crate) top: std::cell::Cell<f32>,
}

impl LiftOff {
    pub(crate) fn crashed(&mut self, loud: f32, now: Instant) {
        self.struck = Some((loud, now));
    }

    /// How hard the view shakes: the engines near by, the air round a ship that comes in fast, or a crash dying away.
    pub(crate) fn shakes(&self, now: Instant) -> f32 {
        let struck = self.struck.map_or(0.0, |(loud, at)| loud * (1.0 - now.saturating_duration_since(at).as_secs_f32() / CRASH_S).max(0.0));
        self.roar.max(self.entry).max(struck)
    }

    /// How far the engines of ship `body` have come up while the pad still holds it, 0 to 1.
    pub(crate) fn lit(&self, body: u32, now: Instant) -> f32 {
        if let Some((_, t)) = self.quiet.filter(|q| q.0 == body) {
            let s = now.saturating_duration_since(t).as_secs_f32();
            return if s <= LIT_S as f32 + COUNT_S { (s / LIT_S as f32).min(1.0) } else { 0.0 };
        }
        match &self.shown {
            // (no news of how it ended: out, not lit for ever)
            Some((b, Shown::Count(n), t)) if *b == body && *n <= LIT_S && now.saturating_duration_since(*t).as_secs_f32() <= COUNT_S => {
                let s = now.saturating_duration_since(*t).as_secs_f32().min(1.0);
                ((LIT_S - n) as f32 + s) / LIT_S as f32
            }
            _ => 0.0,
        }
    }

    /// News of a lift-off; the sound it makes: a row of data/sounds.toml, its loudness and its pitch.
    fn told(&mut self, t: Told, now: Instant) -> Option<(&'static str, f32)> {
        // (where one has just arrived is not wiped by another ship's news)
        let there = |own: u32| matches!(&self.shown, Some((b, Shown::Arrived(..), at)) if *b != own && now.saturating_duration_since(*at).as_secs_f32() < THERE_S);
        if matches!(&t, Told::Count { body, .. } | Told::Stopped { body, .. } | Told::Off { body, .. } if there(*body)) {
            return None;
        }
        match t {
            Told::List(v) => {
                let bad = |v: &[Check]| v.iter().any(|c| c.go == Go::No);
                let was = self.list.as_ref().is_some_and(|l| bad(&l.0));
                let is = bad(&v);
                self.list = (!v.is_empty()).then_some((v, now));
                self.unfit = None;
                (is && !was).then_some(("count.stop", 1.0))
            }
            Told::Unfit(u) if u.dims.iter().any(|d| *d as i32 > engine::ship::LONGEST) => None,
            Told::Unfit(u) => {
                let b = crate::shipcheck::built(&u);
                (self.unfit, self.looked) = (Some((*u, b)), self.looked.wrapping_add(1));
                None
            }
            Told::Count { body, left } => {
                self.shown = Some((body, Shown::Count(left), now));
                Some(("count.tick", if left <= LIT_S { 1.5 } else { 1.0 }))
            }
            Told::Lit { body } => {
                self.quiet = Some((body, now));
                None
            }
            Told::Stopped { body, why } => {
                // (a lift-off refused before any count: what is in the way, not that a count stopped)
                let ran = matches!(&self.shown, Some((b, Shown::Count(_), t)) if *b == body && now.saturating_duration_since(*t).as_secs_f32() < COUNT_S);
                let why = if ran { format!("Countdown stopped: {why}") } else { format!("Not ready. {why}") };
                self.shown = Some((body, Shown::Stopped(why), now));
                Some(("count.stop", 1.0))
            }
            Told::Off { body, line } => {
                self.shown = Some((body, Shown::Off(line), now));
                Some(("count.go", 1.0))
            }
            Told::Arrived { body, world, line, outside } => {
                self.shown = Some((body, Shown::Arrived(world, line, outside), now));
                Some(("count.go", 0.75))
            }
        }
    }

    /// What the list says of the cabin's air, as a number that changes with it.
    pub(crate) fn air(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        self.list.iter().flat_map(|l| &l.0).find(|c| c.name == "Life support").map(|c| &c.say).hash(&mut h);
        h.finish()
    }

    /// The list is put away as its pilot gets up.
    pub(crate) fn left_helm(&mut self) {
        self.list = None;
    }

    /// The craft that cannot fly, as long as its list stands, as a body to look at, and its number.
    pub(crate) fn unfit(&self, now: Instant) -> Option<(&Unfit, &engine::rigid::Rigid, u32)> {
        self.list.as_ref().filter(|l| now.saturating_duration_since(l.1).as_secs_f32() < LIST_S)?;
        self.unfit.as_ref().map(|u| (&u.0, &u.1, self.looked))
    }

    /// Whether the count of ship `own` runs (that of one beside it is told too): the ship is what one looks at then, so the lists over it give way.
    pub(crate) fn counting(&self, own: Option<u32>, now: Instant) -> bool {
        matches!(&self.shown, Some((body, Shown::Count(_), t)) if Some(*body) == own && now.saturating_duration_since(*t).as_secs_f32() < COUNT_S)
    }

    /// Whether the large words by the ship are about ship `own`, its count or that it left: the panels on that side give way.
    pub(crate) fn leaving(&self, own: u32, now: Instant) -> bool {
        self.counting(Some(own), now) || matches!(&self.shown, Some((body, Shown::Off(_), t)) if *body == own && now.saturating_duration_since(*t).as_secs_f32() < OFF_S)
    }

    /// `bars`: how high what stands over the hotbar reaches, px. `own`: the ship one sits at the helm of, `says`: what the list needs besides its lines.
    fn draw(&self, p: &mut Paint, now: Instant, own: Option<u32>, says: Says, bars: f32) {
        let since = |t: &Instant| now.saturating_duration_since(*t).as_secs_f32();
        let (top, foot) = self.list.as_ref().filter(|l| since(&l.1) < LIST_S).map_or((0.0, 0.0), |(v, _)| list(p, v, self.counting(own, now), own.is_some(), says));
        self.top.set(top);
        self.foot.set(foot);
        let Some((body, s, t)) = &self.shown else { return };
        // (at another ship's helm that side has this ship's own panels)
        let side = if own.is_none_or(|o| o == *body) { SIDE } else { MIDDLE };
        let t = since(t);
        match s {
            // (each number large as it comes, then down to its size; some seconds without news and it is gone)
            Shown::Count(n) if t < COUNT_S => {
                let lit = *n <= LIT_S;
                let px = (12.0 + 6.0 * (1.0 - t * 5.0).max(0.0)).round() * if lit { 1.25 } else { 1.0 };
                let mid = p.h * 0.45;
                centred(p, side, mid - 5.0 * px, &n.to_string(), if lit { AMBER } else { WHITE }, px.floor());
                centred(p, side, mid + 84.0, if lit { "Engines lit" } else { "seconds to lift-off" }, if lit { AMBER } else { WHITE }, 2.0);
            }
            Shown::Stopped(why) if t < STOP_S => {
                let c = |c: [f32; 4]| [c[0], c[1], c[2], (STOP_S - t).min(1.0)];
                centred(p, MIDDLE, p.h * 0.3 - 20.0, "HOLD", c(RED), 5.0);
                centred(p, MIDDLE, p.h * 0.3 + 40.0, why, c(WHITE), 2.0);
            }
            Shown::Off(line) if t < OFF_S => {
                let c = |c: [f32; 4]| [c[0], c[1], c[2], (OFF_S - t).min(1.0)];
                centred(p, side, p.h * 0.4, "LIFT-OFF", c(AMBER), 7.0);
                centred(p, side, p.h * 0.4 + 84.0, line, c(WHITE), 2.0);
            }
            // (under the middle: over it stand the name of what is looked at and the strips)
            Shown::Arrived(world, line, outside) if t < THERE_S => arrived(p, world, line, outside, t, bars),
            _ => {}
        }
    }
}

/// How high the hotbar stands with the name of what is held over it, px: creative's.
const BAR: f32 = 124.0;
/// How far from the left the cards of what just happened reach, px: 33 letters and their frame.
const CARDS: f32 = 33.0 * hud::ADV * hud::PX + 40.0;

/// A world reached: its name large under the middle, a line under it, and what waits outside in a panel, `t` s after it came.
fn arrived(p: &mut Paint, world: &str, line: &str, outside: &[Check], t: f32, bars: f32) {
    let a = (t / 0.6).min(1.0) * (THERE_S - t).clamp(0.0, 1.0);
    let c = |c: [f32; 4]| [c[0], c[1], c[2], c[3] * a];
    let px = (p.w * 0.8 / (hud::ADV * world.chars().count().max(1) as f32)).clamp(3.0, 6.0).floor();
    let lines = hud::wrap(line, (p.w * MIDDLE.1 / (hud::ADV * 2.0)) as usize).len() as f32;
    let name = outside.iter().map(|c| hud::text_width(&c.name)).fold(0.0, f32::max) + 16.0;
    let cols = (((p.w * 0.9 - 24.0 - name) / hud::text_width("n")) as usize).clamp(8, 46);
    let rows: Vec<(&Check, Vec<String>)> = outside.iter().map(|c| (c, hud::wrap(&c.say, cols))).collect();
    let h = if rows.is_empty() { 0.0 } else { rows.iter().map(|r| r.1.len() as f32 * LINE + 4.0).sum::<f32>() + LINE + 20.0 };
    // (higher where there is more to say than fits over the hotbar)
    let head = 10.0 * px + 6.0 + 20.0 * lines + 12.0;
    let mut y = (p.h * 0.54).min(p.h - bars - head - h).max(8.0).round();
    centred(p, MIDDLE, y, &world.to_uppercase(), c(WHITE), px);
    centred(p, MIDDLE, y + 10.0 * px + 6.0, line, c(AMBER), 2.0);
    y += head;
    if rows.is_empty() {
        return;
    }
    let say = rows.iter().flat_map(|r| &r.1).map(|l| hud::text_width(l)).fold(0.0, f32::max);
    let w = name + say + 24.0;
    // (clear of the cards at the lower left, where the screen is wide enough for both)
    let x = ((p.w - w) / 2.0).max(CARDS.min(p.w - w - 8.0)).round();
    p.rect(x, y, w, h, [0.03, 0.04, 0.06, 0.72 * a], 0);
    y += 8.0;
    p.text(x + 12.0, y, &format!("ON {}", world.to_uppercase()), c(AMBER));
    y += LINE + 4.0;
    for (r, says) in &rows {
        p.text(x + 12.0, y, &r.name, c(WHITE));
        for l in says {
            p.text(x + 12.0 + name, y, l, c(colour(r.go)));
            y += LINE;
        }
        y += 4.0;
    }
}

/// The colour of a line's words by how it stands.
fn colour(go: Go) -> [f32; 4] {
    match go {
        Go::Go => [0.75, 0.8, 0.86, 1.0],
        Go::Care => AMBER,
        Go::No => RED,
    }
}

/// Columns of the screen: where their middles are and how wide they are, shares of its width.
const MIDDLE: (f32, f32) = (0.5, 0.9);
const SIDE: (f32, f32) = (0.79, 0.36);

/// `s` in the middle of a column, its top at `y`, broken where it is wider than that.
fn centred(p: &mut Paint, (mid, wide): (f32, f32), y: f32, s: &str, c: [f32; 4], px: f32) {
    let cols = (p.w * wide / (hud::ADV * px)).max(8.0) as usize;
    for (k, l) in hud::wrap(s, cols).iter().enumerate() {
        let w = l.chars().count() as f32 * hud::ADV * px;
        p.text_px((p.w * mid - w / 2.0).round(), (y + k as f32 * 10.0 * px).round(), l, c, px);
    }
}

/// How far either side of the middle the list keeps clear of the ship, px.
const COUNT_WIDE: f32 = 140.0;

/// What the list needs besides its lines: how the count is started and stopped, and whether the picture of the craft stands beside it, which tells the
/// balance (`shipcheck.rs`).
#[derive(Clone, Copy)]
struct Says<'a> {
    start: &'a str,
    stop: &'a str,
    /// The key of the cargo run, before what it does (`CARGO`'s line); empty: it is not this one's to press.
    run: &'a str,
    drawn: bool,
}

/// The checklist, in one word whether the ship may go and under it only what is not all right (the developer, 2026-12-26: "still a lot of text and
/// clutter"): first what keeps it on the ground, red, then what is worth a look. Clear of the ship in the middle, and, when not
/// `seated`, of the minimap. Where it begins and ends, px from the top.
fn list(p: &mut Paint, v: &[Check], counting: bool, seated: bool, says: Says) -> (f32, f32) {
    let of = |go: Go| v.iter().filter(move |c| c.go == go && !(c.name == "Balance" && (counting || says.drawn)));
    let wrong: Vec<&Check> = of(Go::No).chain(of(Go::Care)).collect();
    let stays = wrong.first().is_some_and(|c| c.go == Go::No);
    let (head, key, ink) = if stays {
        ("NOT READY", "", RED)
    } else if counting {
        ("", says.stop, AMBER)
    } else {
        ("READY", says.start, GREEN)
    };
    let name = wrong.iter().map(|c| hud::text_width(&c.name)).fold(0.0, f32::max) + 16.0;
    let room = ((p.w / 2.0 - COUNT_WIDE - 16.0 - 24.0 - name) / hud::text_width("n")).max(8.0) as usize;
    let rows: Vec<(&Check, Vec<String>)> = wrong.iter().map(|c| (*c, hud::wrap(&c.say, COLS.min(room)))).collect();
    // (a ship that knows two pads can go on by itself: on the ground alone)
    let run = v.iter().find(|c| c.name == CARGO && !counting && !says.run.is_empty()).map_or(Vec::new(), |c| hud::wrap(&format!("{}{}", says.run, c.say), room));
    let heads: Vec<(&str, [f32; 4])> = [(head, ink), (key, WHITE)].into_iter().chain(run.iter().map(|l| (l.as_str(), WHITE))).filter(|l| !l.0.is_empty()).collect();
    let say = rows.iter().flat_map(|r| &r.1).map(|l| name + hud::text_width(l)).fold(0.0, f32::max);
    let w = heads.iter().map(|l| hud::text_width(l.0)).fold(say, f32::max) + 24.0;
    let lines = heads.len() + rows.iter().map(|r| r.1.len()).sum::<usize>();
    let h = lines as f32 * LINE + rows.len() as f32 * 4.0 + if rows.is_empty() { 12.0 } else { 18.0 };
    // (as high as the picture of the craft, under the pilot's instruments; a long one starts higher, to end over the chat)
    let (x, top) = (16.0, if seated { ((p.h - h) * 0.45).clamp(16.0, crate::shipcheck::TOP).round() } else { crate::modes::TOP });
    let mut y = top;
    p.rect(x, y, w, h, [0.03, 0.04, 0.06, 0.72], 0);
    p.rect(x, y, 3.0, h, ink, 0);
    y += 7.0;
    for (l, c) in heads {
        p.text(x + 12.0, y, l, c);
        y += LINE;
    }
    y += 6.0;
    for (c, says) in &rows {
        p.text(x + 12.0, y, &c.name, WHITE);
        for l in says {
            p.text(x + 12.0 + name, y, l, colour(c.go));
            y += LINE;
        }
        y += 4.0;
    }
    (top, top + h)
}

/// How loud engines burning at `burn` (0 to 1) are `d` m off.
pub(crate) fn roar(burn: f32, d: f64) -> f32 {
    burn * (LOUD_M / d.max(LOUD_M)) as f32
}

/// The scales of a crash's dust and of its fireball at `speed` m/s with `fuel` kg of propellant left (`effects.toml`'s "impact
/// dust" is a meteorite's few metres wide, its fire one of 100 m): the ship's own height in dust at 20 m/s, over the wreck at 60, a fire of 30 m from full tanks.
pub(crate) fn crash_size(speed: f32, fuel: f32) -> (f32, f32) {
    let joules = fuel as f64 * PROPELLANT_J;
    ((speed / 50.0).clamp(0.3, 1.5), if fuel < 200.0 { 0.0 } else { (engine::impact::fireball_m(joules) / 100.0).clamp(0.03, 0.4) as f32 })
}
/// What a kilogram of propellant gives off as it burns, J: kerosene with its oxygen.
const PROPELLANT_J: f64 = 1e7;

/// How loud and hard a crash at `speed` m/s is `far` m off, 0 to 1.
pub(crate) fn crash_loud(speed: f32, far: f64) -> f32 {
    (speed / 60.0).clamp(0.3, 1.0) * (CRASH_M / far.max(CRASH_M)) as f32
}
const CRASH_M: f64 = 40.0;
/// How long a crash shakes, s.
const CRASH_S: f32 = 1.2;

/// How far a view at a roar of `loud` is shaken off its place at `t` s, up and to the side, m.
pub(crate) fn shake(loud: f32, t: f64) -> [f64; 2] {
    let (w, k) = (std::f64::consts::TAU * t, SHAKE * (loud as f64).powi(2));
    [k * ((13.0 * w).sin() * 0.6 + (21.0 * w).sin() * 0.4), k * ((17.0 * w).sin() * 0.6 + (9.0 * w).sin() * 0.4)]
}

impl App {
    pub(crate) fn told_liftoff(&mut self, t: Told) {
        // (its engines catch as the last seconds begin)
        if let Told::Count { body, left: LIT_S } | Told::Lit { body } = t {
            if let Some(s) = self.rigid.get(&body) {
                // (in its own cabin through the hull, where no air carries it)
                let aboard = self.aboard.is_some_and(|a| a.0 == body);
                self.audio.play("ship.ignite", Some(s.pose(Instant::now()).0), 1.0, 1.0, aboard);
            }
        }
        if let Some((row, pitch)) = self.liftoff.told(t, Instant::now()) {
            self.audio.play(row, None, 1.0, pitch, false);
        }
    }

    pub(crate) fn liftoff_draw(&self, p: &mut Paint) {
        let key = |k: &str| crate::guide::keyed(k, &self.settings);
        // (in survival the reading of the radiation is the highest there)
        let bars = self.radiation_top(p.h).map_or(BAR, |y| p.h - y + 8.0);
        let (start, stop, run) = if self.is_mate() { Default::default() } else { (key("{jump}: lift off"), key("{sprint}: stop"), key("{match_speed}: ")) };
        let says = Says { start: &start, stop: &stop, run: &run, drawn: self.shipcheck.up() };
        self.liftoff.draw(p, Instant::now(), self.helm.as_ref().map(|h| h.body), says, bars);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const SAYS: Says = Says { start: "Space: lift off", stop: "Ctrl: stop", run: "X: ", drawn: true };

    /// The engines come up over the last seconds of their own ship's count only, and a stop puts them out.
    #[test]
    fn the_engines_light_in_the_last_seconds() {
        let (mut l, t) = (LiftOff::default(), Instant::now());
        l.told(Told::Count { body: 4, left: LIT_S + 1 }, t);
        assert_eq!(l.lit(4, t), 0.0);
        l.told(Told::Count { body: 4, left: LIT_S }, t);
        let half = l.lit(4, t + Duration::from_millis(500));
        l.told(Told::Count { body: 4, left: 1 }, t);
        assert!(half > 0.1 && l.lit(4, t) > half && l.lit(4, t + Duration::from_secs(2)) == 1.0 && l.lit(5, t) == 0.0);
        assert_eq!(l.lit(4, t + Duration::from_secs(9)), 0.0, "out of hearing of how it ended");
        // (a ship that flies by itself: its engines light, and what stands on the screen stays)
        l.told(Told::Lit { body: 7 }, t);
        assert!(matches!(l.shown, Some((4, Shown::Count(1), _))) && l.lit(4, t) > 0.0);
        assert!(l.lit(7, t) == 0.0 && l.lit(7, t + Duration::from_secs(2)) > 0.5 && l.lit(7, t + Duration::from_secs(9)) == 0.0);
        l.told(Told::Stopped { body: 4, why: "x".into() }, t);
        assert_eq!(l.lit(4, t), 0.0);
        assert_eq!(l.shown.as_ref().unwrap().1, Shown::Stopped("Countdown stopped: x".into()));
        l.told(Told::Count { body: 4, left: 1 }, t);
        l.told(Told::Stopped { body: 4, why: "x".into() }, t + Duration::from_secs(9));
        assert_eq!(l.shown.as_ref().unwrap().1, Shown::Stopped("Not ready. x".into()), "its count was long over");
    }

    /// Another ship's news does not wipe the world just reached; one's own next count does, and so does time.
    #[test]
    fn an_arrival_outlasts_other_ships_news() {
        let (mut l, t) = (LiftOff::default(), Instant::now());
        l.told(Told::Arrived { body: 4, world: "Mars".into(), line: "Touchdown".into(), outside: Vec::new() }, t);
        assert!(l.told(Told::Off { body: 5, line: "x".into() }, t).is_none() && matches!(l.shown, Some((4, Shown::Arrived(..), _))));
        l.told(Told::Off { body: 5, line: "x".into() }, t + Duration::from_secs(20));
        assert!(matches!(l.shown, Some((5, Shown::Off(_), _))));
        l.told(Told::Arrived { body: 4, world: "Mars".into(), line: "Touchdown".into(), outside: Vec::new() }, t);
        l.told(Told::Count { body: 4, left: 5 }, t);
        assert!(matches!(l.shown, Some((4, Shown::Count(5), _))));
    }

    /// Whatever the list and the news say, it is drawn on the screen, at the smallest one too.
    #[test]
    fn all_of_it_is_on_the_screen() {
        let long = "something long that has to be broken over more than one line of the list, as a fault of the hull is, ".repeat(2);
        let v: Vec<Check> = [Go::Go, Go::Care, Go::No, Go::Go, Go::Go, Go::Care, Go::Go].iter().map(|g| Check::new("Life support", *g, if *g == Go::No { long.as_str() } else { "the cabin leaks: shut its hatches or mend its walls" })).collect();
        for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0)] {
            for m in [Told::Count { body: 1, left: 10 }, Told::Stopped { body: 1, why: long.clone() }, Told::Off { body: 1, line: long.clone() }, Told::Arrived { body: 1, world: "Enceladus".into(), line: long.clone(), outside: v[..3].to_vec() }] {
                let (mut l, t) = (LiftOff::default(), Instant::now());
                l.told(Told::List(v.clone()), t);
                l.told(m, t);
                let mut p = Paint::new(w, h);
                l.draw(&mut p, t + Duration::from_secs(1), Some(1), SAYS, 240.0);
                assert!(!p.out.is_empty() && p.out.iter().all(|r| r.xy.iter().all(|c| (-1.0..=1.0).contains(c))), "{w} x {h}");
            }
        }
    }

    /// In survival the landing panel ends over the reading of the radiation, on a small screen too; with nothing to list the name of the world keeps its place.
    #[test]
    fn the_landing_panel_ends_over_the_radiation() {
        let v: Vec<Check> = ["Air", "Cold", "Weight", "Way home"].iter().map(|n| Check::new(n, Go::Care, "needs 132 more propellant canisters to fly to Terra")).collect();
        for (w, h) in [(1024.0, 600.0), (1280.0, 720.0), (1920.0, 1080.0)] {
            for (storm, panes) in [(false, 0), (false, 1), (true, 2)] {
                let top = hud::radiation_y(h, storm, panes);
                let ends = |v: &[Check]| {
                    let mut p = Paint::new(w, h);
                    arrived(&mut p, "Luna", "Touchdown", v, 1.0, h - top + 8.0);
                    let y = |r: &hud::Rect| (1.0 - r.xy[1].min(r.xy[3])) / 2.0 * h;
                    p.out.iter().map(y).fold(0.0, f32::max)
                };
                assert!(ends(&v) <= top - 3.0, "{w} x {h}, {panes} panes: {} over {top}", ends(&v));
                assert!(ends(&[]) <= top - 3.0);
            }
        }
        let first = |bars: f32| {
            let mut p = Paint::new(1280.0, 720.0);
            arrived(&mut p, "Luna", "Touchdown", &[], 1.0, bars);
            p.out[0].xy
        };
        assert_eq!(first(BAR), first(720.0 - hud::radiation_y(720.0, false, 0) + 8.0));
    }

    /// One word when all is well; what is wrong is all it lists, what keeps the ship down first. The balance is told once, by the picture where that stands.
    #[test]
    fn the_list_says_only_what_is_wrong() {
        let said = |v: &[Check], counting: bool, says: Says| {
            let mut p = Paint::new(1280.0, 720.0);
            list(&mut p, v, counting, true, says);
            // (each letter is drawn on its shadow)
            p.out.iter().filter(|r| (0x21..0x7f).contains(&r.glyph) && r.colour[..3] != [0.0; 3]).map(|r| r.glyph as u8 as char).collect::<String>()
        };
        let line = |n: &str, go: Go| Check::new(n, go, "it");
        let fine = [line("Destination", Go::Go), line("Fuel", Go::Go)];
        assert_eq!(said(&fine, false, SAYS), "READYSpace:liftoff");
        assert_eq!(said(&fine, true, SAYS), "Ctrl:stop");
        let run = [line("Fuel", Go::Go), Check::new(CARGO, Go::Go, "cargo run to Luna")];
        assert_eq!(said(&run, false, SAYS), "READYSpace:liftoffX:cargoruntoLuna");
        assert_eq!((said(&run, true, SAYS), said(&run, false, Says { run: "", ..SAYS })), ("Ctrl:stop".into(), "READYSpace:liftoff".into()), "not in the count, nor to a copilot");
        let bad = [line("Fuel", Go::Go), line("Balance", Go::Care), line("Reach", Go::Care), line("Way up", Go::No)];
        assert_eq!(said(&bad, false, SAYS), "NOTREADYWayupitReachit");
        assert_eq!(said(&bad[..3], false, Says { drawn: false, ..SAYS }), "READYSpace:liftoffBalanceitReachit");
        assert_eq!(said(&bad[..3], true, Says { drawn: false, ..SAYS }), "Ctrl:stopReachit", "the picture is gone while it counts, and its words do not come back");
    }

    /// The list stays clear of the ship in the middle, and of the number and its words while it counts down.
    #[test]
    fn the_list_is_clear_of_the_ship() {
        let v: Vec<Check> = [Go::Go, Go::Care, Go::No].iter().map(|g| Check::new("Life support", *g, "the cabin leaks: shut its hatches or mend its walls, or go in a suit with air for the trip")).collect();
        for (w, h) in [(1024.0, 600.0), (1280.0, 720.0), (1920.0, 1080.0)] {
            for counting in [false, true] {
                let mut p = Paint::new(w, h);
                list(&mut p, &v, counting, counting, SAYS);
                let right = p.out.iter().map(|r| (r.xy[2] + 1.0) / 2.0 * w).fold(0.0, f32::max);
                assert!(right > 100.0 && right <= w / 2.0 - COUNT_WIDE, "{w} x {h}: {right}");
            }
        }
        let (mut l, t) = (LiftOff::default(), Instant::now());
        assert!(!l.counting(Some(4), t));
        l.told(Told::Count { body: 4, left: 3 }, t);
        assert!(l.counting(Some(4), t) && !l.counting(Some(4), t + Duration::from_secs(9)));
        assert!(!l.counting(Some(5), t) && !l.counting(None, t), "the count of the ship beside it");
    }

    #[test]
    fn the_roar_fades_with_the_distance_and_the_shake_with_it() {
        assert_eq!(roar(1.0, 3.0), 1.0);
        // a crash shakes who is near for a moment, a faster one more, and is nothing far off
        let (mut l, t) = (LiftOff::default(), Instant::now());
        l.crashed(crash_loud(90.0, 20.0), t);
        assert!(l.shakes(t) == 1.0 && l.shakes(t + std::time::Duration::from_secs(2)) == 0.0);
        assert!(crash_loud(20.0, 20.0) < 0.5 && crash_loud(90.0, 2000.0) < 0.05);
        assert!(crash_size(90.0, 50_000.0).1 > 0.2 && crash_size(20.0, 0.0).1 == 0.0 && crash_size(90.0, 0.0).0 > crash_size(20.0, 0.0).0);
        assert!(roar(1.0, 500.0) < 0.06 && roar(0.0, 1.0) == 0.0);
        assert!((0..100).all(|k| shake(1.0, k as f64 * 0.013).iter().all(|x| x.abs() <= SHAKE)) && shake(0.0, 1.0) == [0.0, 0.0]);
    }
}
