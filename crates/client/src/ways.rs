//! What a ship's pilot sees ([0590]; the developer, 2026-12-23: the cockpit was "a bit clunky with all the numbers and planets listed there"):
//! while flying one strip with what matters now, in words. Where the ship can go is the map's Travel view (`places`, `globe_ui`), told by the
//! server (`ship::Way`).
use crate::app::App;
use crate::hud::{self, Paint, CYAN, LINE};
use crate::places::AMBER;
use engine::airship::Reading;
use engine::boost::{Shown, Shut};
use engine::net::ToServer;
use engine::ship::{Beside, Can, Dock, Goal, Helm, Leg, Pad, Way, STATION};
use std::cell::Cell;
use std::path::Path;
use std::time::Instant;

const GREEN: [f32; 4] = [0.45, 0.95, 0.55, 1.0];
const RED: [f32; 4] = [1.0, 0.45, 0.3, 1.0];
const WHITE: [f32; 4] = [0.95, 0.96, 0.98, 1.0];
const GREY: [f32; 4] = [0.66, 0.71, 0.78, 1.0];
/// Under this share of its tanks a pilot is told.
const LOW: f32 = 0.15;
/// Sinking faster than this, m/s, under `NEAR_M` m of height, a pilot flying by hand is told.
const FAST: f32 = 20.0;
const NEAR_M: f32 = 400.0;
/// Its engines are as good as off under this, percent.
const OFF: u8 = 5;
/// A burner with fuel for less than this is called almost empty, s.
const LEFT_S: f32 = 60.0;
/// The strip's place and width: under the compass, clear of the lift-off's checklist and count (`liftoff.rs`).
pub(crate) const STRIP_Y: f32 = 92.0;
/// Where the next thing under the strip goes, at its tallest.
pub(crate) const UNDER_STRIP: f32 = STRIP_Y + LINE * 2.0 + 36.0;
const STRIP_W: f32 = 440.0;
/// The map asks again this often while it is open, s: tanks fill and drain.
const ASK_S: f32 = 1.0;
/// A world's picture as rows of one colour: x, y and width in its pixels.
pub(crate) struct Pic {
    size: f32,
    runs: Vec<(f32, f32, f32, [f32; 4])>,
}

/// Where the ship flown can go: what the server last said, when it was last asked, and the worlds' pictures, the station first, read as the
/// map first opens at a helm.
#[derive(Default)]
pub(crate) struct Ways {
    pub(crate) list: Vec<Way>,
    asked: Cell<Option<Instant>>,
    pub(crate) pics: Vec<Option<Pic>>,
}

impl Pic {
    fn read(dir: &Path, name: &str) -> Option<Pic> {
        let im = image::open(dir.join(format!("{name}.png"))).ok()?.to_rgba8();
        let mut runs: Vec<(f32, f32, f32, [f32; 4])> = Vec::new();
        for (x, y, p) in im.enumerate_pixels().filter(|p| p.2 .0[3] > 127) {
            let (x, y, c) = (x as f32, y as f32, [p.0[0], p.0[1], p.0[2], 255].map(|v| v as f32 / 255.0));
            match runs.last_mut() {
                Some(r) if r.1 == y && r.0 + r.2 == x && r.3 == c => r.2 += 1.0,
                _ => runs.push((x, y, 1.0, c)),
            }
        }
        Some(Pic { size: im.width() as f32, runs })
    }

    /// Drawn at (x, y) in a square of 64 pictures' pixels of `px`.
    pub(crate) fn draw(&self, p: &mut Paint, x: f32, y: f32, px: f32) {
        let x = x + (64.0 - self.size) / 2.0 * px;
        for r in &self.runs {
            p.rect(x + r.0 * px, y + r.1 * px, r.2 * px, px, r.3, 0);
        }
    }
}

/// Seconds as a clock shows them.
pub(crate) fn clock(s: f32) -> String {
    format!("{}:{:02}", s as u32 / 60, s as u32 % 60)
}

/// Whether its pilot flies it by hand.
pub(crate) fn by_hand(h: &Helm) -> bool {
    h.to.is_none() && !h.landing && h.dock == Dock::Away && h.pad == Pad::Off
}

/// What the ship is doing, in a few words; `name` names a body.
pub(crate) fn doing(h: &Helm, here: &str, name: impl Fn(u16) -> String) -> String {
    let goal = h.to.map(Goal::of);
    let port = if h.yard { "the yard" } else { "the station" };
    let on = |s: &str| match goal {
        Some(Goal::Via(b)) => format!("{s}, then {}", name(b)),
        _ => s.to_string(),
    };
    let to = |b: Goal| match b {
        Goal::Body(b) | Goal::Via(b) => name(b),
        Goal::Station => port.into(),
        Goal::Host(_) => "the big ship".into(),
    };
    match (h.pad, goal) {
        (Pad::Stands, _) => return format!("Standing on {here}"),
        (Pad::Count, Some(g)) => return format!("Lifting off to {}", to(g)),
        (Pad::Count, None) => return "Lifting off".into(),
        _ => {}
    }
    // (the stages of a trip by way of an orbit; round the goal it is over that world already)
    let there = || goal.map_or(here.to_string(), to);
    match h.leg {
        Some(Leg::Rise) => return "Climbing into orbit".into(),
        Some(Leg::Round) => return format!("Waiting to burn for {}", there()),
        Some(Leg::Burn) => return format!("Burning for {}", there()),
        Some(Leg::Catch) => return format!("Braking into orbit round {here}"),
        Some(Leg::Down) => return format!("Going round {here} once more"),
        None => {}
    }
    match (h.dock, goal) {
        (Dock::Filling, _) => on("Docked, filling up"),
        (Dock::Full, _) => on("Docked, tanks full"),
        (Dock::Dry, _) => "Docked, no fuel here".into(),
        (_, Some(Goal::Body(b))) => format!("Flying to {}", name(b)),
        (_, Some(Goal::Host(_))) => "Flying to the big ship".into(),
        (_, Some(_)) => on(&format!("Flying to {port}")),
        _ if h.landing => format!("Landing on {here}"),
        _ => match h.beside {
            Some(Beside::Ground) => format!("Standing still over {here}"),
            Some(Beside::Station) => "Still beside the station".into(),
            Some(Beside::Ship) => "Keeping beside the other ship".into(),
            None if h.mark.is_some() => format!("By hand to {}", h.mark.map_or(String::new(), |m| name(m.to))),
            None if h.path.is_some_and(|o| o.stays() && o.high.is_finite()) => format!("In orbit round {here}"),
            // (as `nav::space_line`, which is not said beside this)
            None if f64::from(h.high) > crate::nav::FAR_OFF_M => "Flying".into(),
            None => format!("Flying over {here}"),
        },
    }
}

/// The one thing its pilot has to know now, or nothing: `map` opens the worlds, `out` gets up, `turn` turns the ship
/// by hand, `use_` goes to a drone at a base (empty: none waits for this pilot).
fn advice(h: &Helm, [map, jump, out, turn, use_]: [&str; 5]) -> (String, [f32; 4]) {
    let share = if h.tank > 0.0 { h.fuel / h.tank } else { 0.0 };
    if by_hand(h) && h.climb < -FAST && h.high < NEAR_M {
        // (by hand the engines may well point down: the computer rights and brakes it)
        return (if h.mate { "Falling fast".into() } else if h.steer.is_some() { format!("Falling fast: press {turn}") } else { format!("Falling fast: hold {jump}") }, RED);
    }
    if h.eta > 0.0 && h.leg.is_none() {
        // (between two bodies nothing can be asked of it: time to get the landing ready on the map, `site`, or for the factories, `drone::View` and `avatar`)
        let land = if h.to.is_some_and(|t| Goal::of(t).docks()) { String::new() } else { format!("{map}: landing   ") };
        let far = if use_.is_empty() || h.eta as f64 <= engine::drone::LEAST_S { String::new() } else { format!("{use_}: factories   ") };
        // (its keys are the pilot's: a copilot reads only what is wrong)
        return match h.boost.and_then(|b| b.shut) {
            Some(Shut::Rests) => ("The engines cool down".into(), AMBER),
            Some(Shut::Leaks) => ("Mend the coolant leak to boost".into(), AMBER),
            Some(Shut::Dry) => ("The rest of the fuel is for the landing".into(), AMBER),
            _ if h.mate => (String::new(), GREY),
            Some(Shut::Near) => (format!("Almost there: no more boost   {land}{out}: get up"), GREY),
            None if h.boost.is_none() => (format!("{land}{far}{out}: get up"), GREY),
            None => (format!("{land}{far}{jump}: boost   {out}: get up"), GREY),
        };
    }
    match h.leg {
        // (only a wait needs its why; the state above says the rest)
        Some(Leg::Round) => return ("The burn is cheapest on the far side".into(), GREY),
        Some(_) => return (String::new(), GREY),
        None => {}
    }
    // (the computer brings it to where its tanks are filled: to land now would be wrong)
    // (but not when nothing is there for it)
    match h.to.map(Goal::of).filter(|g| g.docks() && h.dock == Dock::Away && h.pad == Pad::Off) {
        Some(Goal::Host(_)) => return ("Next it docks".into(), GREY),
        Some(_) if h.station.is_some_and(|kg| kg >= 1.0) => return ("Next it docks and fills up".into(), GREY),
        _ => {}
    }
    // (the computer lands it: "land now" is no help, and engines that stay off on the way down want their why)
    if h.landing && h.bag.is_none() && h.pad == Pad::Off {
        let falls = h.climb < -FAST && h.burn < OFF;
        if falls && h.fuel <= 0.0 {
            return ("Tanks empty: it cannot brake".into(), RED);
        }
        return (if falls { "It brakes late, to save fuel".into() } else { format!("{map}: pick a world   {out}: get out") }, GREY);
    }
    // (while it can still be done)
    if h.last {
        return ("Just enough fuel to land: land now".into(), RED);
    }
    if h.mark.is_some_and(|m| !m.enough) {
        return ("Too little fuel to land there".into(), RED);
    }
    if share < LOW && h.dock == Dock::Away {
        return (match h.pad { Pad::Off if h.orbit => "Low fuel: back to the yard", Pad::Off => "Low fuel: land", _ => "Low fuel: fill up" }.into(), RED);
    }
    // (over the air, what its engines off would do: the one thing a pilot in space must know)
    if let (Some(m), Some(o)) = (h.mark, h.path.filter(|o| by_hand(h) && o.stays())) {
        let faster = m.more.max(0.0);
        return match m.left > 0.0 {
            true => (format!("Burn at the mark in {}", clock(m.left)), CYAN),
            false if o.high.is_infinite() && faster <= 0.0 => ("Fast enough: engines off".into(), GREEN),
            false => (format!("Burn now, forward: {faster:.0} m/s more"), GREEN),
        };
    }
    if let Some(o) = h.path.filter(|_| by_hand(h)) {
        return match o.stays() {
            true if o.high.is_infinite() => ("Fast enough to leave for good".into(), CYAN),
            // (the state says so, but beside something that is what it says)
            true => (if h.beside.is_some() { "In orbit" } else { "" }.into(), GREEN),
            // (never "0 m/s more")
            false => (format!("{:.0} m/s more sideways to stay up", o.lacks.ceil()), GREY),
        };
    }
    // (the keys that fly it stand at the left: `modes`)
    // (nor has a copilot any: their own are there as well)
    if by_hand(h) || h.mate {
        return (String::new(), GREY);
    }
    (format!("{map}: {}   {out}: get out", match h.dock { Dock::Away => "pick a world", _ if matches!(h.to.map(Goal::of), Some(Goal::Host(_))) => "fly on, or jump to cast off", _ if h.yard => "fly on, or set it down", _ => "fly on, enter station" }), GREY)
}

/// The pilot's strip, top middle: what the ship is doing and how long yet, its fuel as a bar, and one line of advice. Height and speed are shown
/// to a pilot who flies by hand, who needs them.
pub(crate) fn strip(p: &mut Paint, h: &Helm, here: &str, name: impl Fn(u16) -> String, keys: [&str; 5]) {
    let state = doing(h, here, name);
    let right = match (h.eta > 0.0, by_hand(h)) {
        (true, _) => match h.boost.filter(|b| b.pace >= 1.05) {
            Some(b) => format!("{:.1}x  {}", b.pace, clock(h.eta)),
            None => clock(h.eta),
        },
        (_, true) => format!("{}  {:.0} m/s", if h.high >= 10_000.0 { format!("{:.0} km up", h.high / 1000.0) } else { format!("{:.0} m up", h.high.max(0.0)) }, h.speed),
        _ => String::new(),
    };
    let (line, colour) = advice(h, keys);
    let w = (hud::text_width(&state) + hud::text_width(&right) + 60.0).max(hud::text_width(&line) + 28.0).max(STRIP_W).min(p.w - 8.0);
    let (x, y) = (((p.w - w) / 2.0).round(), STRIP_Y);
    let tall = LINE * if line.is_empty() { 1.0 } else { 2.0 } + 30.0;
    hud::glass(p, x, y, w, tall);
    p.text(x + 14.0, y + 8.0, &state, WHITE);
    p.text(x + w - 14.0 - hud::text_width(&right), y + 8.0, &right, CYAN);
    let share = if h.tank > 0.0 { (h.fuel / h.tank).clamp(0.0, 1.0) } else { 0.0 };
    let c = if share < LOW { RED } else { GREEN };
    let (by, bx) = (y + 12.0 + LINE, x + 14.0 + hud::text_width("Fuel "));
    p.text(x + 14.0, by - 4.0, "Fuel", GREY);
    p.rect(bx, by, x + w - 14.0 - bx, 6.0, [0.14, 0.17, 0.22, 0.95], 0);
    p.rect(bx, by, (x + w - 14.0 - bx) * share, 6.0, c, 0);
    match h.boost.filter(|b| b.on() && b.shut.is_none()) {
        Some(b) => heat(p, &b, (x + 14.0, by + 14.0), w - 28.0),
        None => p.text(x + 14.0, by + 14.0, &line, colour),
    }
}

/// How hot the engines are that a pilot boosts, in the place of the line of advice: a bar from `at`, all of it `w` wide, its end red from where they do not
/// bear it.
fn heat(p: &mut Paint, b: &Shown, (x, y): (f32, f32), w: f32) {
    let hot = b.heat > b.red;
    p.text(x, y, if hot { "Let go" } else { "Heat" }, if hot { RED } else { WHITE });
    let l = hud::text_width("Let go  ");
    let (bx, bw) = (x + l, w - l);
    let (red, now) = (bw * b.red.clamp(0.0, 1.0), bw * b.heat.clamp(0.0, 1.0));
    p.rect(bx, y + 2.0, bw, 12.0, [0.14, 0.17, 0.22, 0.95], 0);
    p.rect(bx + red, y + 2.0, bw - red, 12.0, [0.55, 0.12, 0.08, 0.95], 0);
    p.rect(bx, y + 2.0, now, 12.0, if hot { RED } else { AMBER }, 0);
    p.rect(bx + now - 1.0, y - 1.0, 3.0, 18.0, WHITE, 0);
}

/// Where a ship goes and how long yet, for who walks about in it: one line where its pilot's strip stands.
pub(crate) fn voyage(p: &mut Paint, to: u16, eta: f32, name: impl Fn(u16) -> String) {
    let state = match Goal::of(to) {
        Goal::Body(b) => format!("Flying to {}", name(b)),
        Goal::Host(_) => "Flying to the big ship".into(),
        Goal::Station => "Flying to the station".into(),
        Goal::Via(b) => format!("Flying to the station, then {}", name(b)),
    };
    let right = clock(eta.max(0.0));
    let w = (hud::text_width(&state) + hud::text_width(&right) + 60.0).min(p.w - 8.0);
    let x = ((p.w - w) / 2.0).round();
    hud::glass(p, x, STRIP_Y, w, LINE + 12.0);
    p.text(x + 14.0, STRIP_Y + 6.0, &state, WHITE);
    p.text(x + w - 14.0 - hud::text_width(&right), STRIP_Y + 6.0, &right, CYAN);
}

/// How high a line of a trip stands, with the gap under it.
pub(crate) const TRIP_LINE: f32 = LINE + 16.0;

/// The way from one world to another at `y`, in one line: both names, the line between them with the ship where it is (`gone`, 0 to 1), and `left`, how long yet.
pub(crate) fn across(p: &mut Paint, y: f32, from: &str, to: &str, gone: f32, left: Option<&str>) {
    let (a, b) = (hud::text_width(from), hud::text_width(to));
    let t = left.map_or(0.0, |t| hud::text_width(t) + 16.0);
    let w = (a + b + t + WAY_W).min(p.w - 8.0);
    let x = ((p.w - w) / 2.0).round();
    hud::glass(p, x, y, w, LINE + 12.0);
    p.text(x + 14.0, y + 6.0, from, GREY);
    p.text(x + w - 14.0 - t - b, y + 6.0, to, WHITE);
    if let Some(left) = left {
        p.text(x + w - 14.0 - hud::text_width(left), y + 6.0, left, CYAN);
    }
    let (l, r, mid) = (x + 14.0 + a + 12.0, x + w - 14.0 - t - b - 12.0, y + 14.0);
    let at = l + (r - l) * gone.clamp(0.0, 1.0);
    p.rect(l, mid - 1.0, r - l, 2.0, [0.3, 0.34, 0.4, 0.95], 0);
    p.rect(l, mid - 2.0, at - l, 4.0, CYAN, 0);
    // (a dart that points where it goes)
    for k in 0..5 {
        let half = 6.0 - k as f32 * 1.4;
        p.rect(at + k as f32 * 2.0 - 5.0, mid - half, 2.0, 2.0 * half, WHITE, 0);
    }
}
/// What the line and its gaps take beside the names and the time, px.
const WAY_W: f32 = 240.0;

/// One more `line` of a trip, at `y`.
pub(crate) fn under(p: &mut Paint, line: &str, y: f32) {
    let w = (hud::text_width(line) + 28.0).min(p.w - 8.0);
    let x = ((p.w - w) / 2.0).round();
    hud::glass(p, x, y, w, LINE + 12.0);
    p.text(x + 14.0, y + 6.0, line, GREY);
}

/// What an airship does, the one thing its pilot has to know now and whether that is a warning; "" with nothing the matter (its keys
/// stand at the left, `modes`), `jump` the name of the key that climbs.
fn afloat(h: &Helm, b: &Reading, jump: &str) -> (&'static str, String, [f32; 4]) {
    let up = b.ground > 1.0;
    let state = match h.climb {
        _ if h.landing => "Coming down",
        c if !up && c < 0.3 => "On the ground",
        c if c > 0.5 => "Climbing",
        c if c < -0.5 => "Sinking",
        _ => "Hanging in the air",
    };
    let gone = b.left.is_some_and(|l| l < 1.0);
    let (line, colour) = if gone {
        (if up { "The burner is out: land, or put wood or coal in it" } else { "The burner is out: put wood or coal in it" }.to_string(), RED)
    } else if b.left.is_some_and(|l| l < LEFT_S) {
        ("The burner is almost empty: land, or put wood or coal in it".into(), RED)
    } else if h.lift < 1.0 {
        ("The air is too thin here to go higher".into(), AMBER)
    } else if !up && (b.full as f32 + 1.0) * h.lift < 100.0 {
        // (a cold bag takes half a minute: without this line the pilot would think the key does nothing)
        (format!("{}: wait, then {jump} lifts off", if b.hydrogen { "The bag is filling" } else { "The bag is heating up" }), AMBER)
    } else if b.leaks {
        ("The bag has holes: it burns more to stay up".into(), AMBER)
    } else if b.props > 0 && b.turned == 0 {
        ("Nothing turns the propellers: fuel for the engine, or charge".into(), AMBER)
    } else {
        (String::new(), GREY)
    };
    (state, line, colour)
}

/// An airship pilot's strip (ADR 0612): what it does, how high and fast, how full its bag is of what lifts it and how long its fuel lasts.
pub(crate) fn float_strip(p: &mut Paint, h: &Helm, b: &Reading, jump: &str) {
    let (state, line, colour) = afloat(h, b, jump);
    let right = format!("{:.0} m over the ground  {:.0} m/s", b.ground.max(0.0), h.speed);
    let left = b.left.map_or(String::new(), |l| if l >= 5940.0 { "fuel for hours".into() } else { format!("fuel for {}", clock(l)) });
    let w = (hud::text_width(state) + hud::text_width(&right) + 60.0).max(hud::text_width(&line) + 28.0).max(STRIP_W).min(p.w - 8.0);
    let (x, y) = (((p.w - w) / 2.0).round(), STRIP_Y);
    // (a small screen takes the advice in two lines)
    let lines = if line.is_empty() { Vec::new() } else { hud::wrap(&line, ((w - 28.0) / hud::text_width("m")) as usize) };
    hud::glass(p, x, y, w, LINE * (1 + lines.len()) as f32 + if lines.is_empty() { LINE + 12.0 } else { 30.0 });
    p.text(x + 14.0, y + 8.0, state, WHITE);
    p.text(x + w - 14.0 - hud::text_width(&right), y + 8.0, &right, CYAN);
    let word = if b.hydrogen { "Hydrogen " } else { "Hot air " };
    let (by, bx) = (y + 12.0 + LINE, x + 14.0 + hud::text_width(word));
    let end = x + w - 14.0 - if left.is_empty() { 0.0 } else { hud::text_width(&left) + 12.0 };
    p.text(x + 14.0, by - 4.0, word, GREY);
    p.rect(bx, by, end - bx, 6.0, [0.14, 0.17, 0.22, 0.95], 0);
    p.rect(bx, by, (end - bx) * (b.full as f32 / 100.0).min(1.0), 6.0, if b.hydrogen { CYAN } else { AMBER }, 0);
    p.text(end + 12.0, by - 4.0, &left, if b.left.is_some_and(|l| l < LEFT_S) { RED } else { GREY });
    for (k, l) in lines.iter().enumerate() {
        p.text(x + 14.0, by + 14.0 + k as f32 * LINE, l, colour);
    }
}

impl App {
    /// The block of the chest open at `b`: aboard a flying ship as the server told it.
    pub(crate) fn store_block(&self, b: engine::world::Block) -> u16 {
        self.store_aboard.map_or_else(|| self.world.block(b), |a| a.1)
    }

    /// Whether this player is at the helm of a ship that flies to other worlds, or its copilot: an airship does not.
    pub(crate) fn goes_places(&self) -> bool {
        self.helm.is_some_and(|h| h.bag.is_none())
    }

    /// Whether this player flies the craft whose instruments it reads: a copilot only reads them (`Helm::mate`).
    pub(crate) fn flies(&self) -> bool {
        self.helm.is_some_and(|h| !h.mate)
    }

    /// Whether this player sits in a copilot's seat.
    pub(crate) fn is_mate(&self) -> bool {
        self.helm.is_some_and(|h| h.mate)
    }

    /// The worlds' pictures read, once.
    pub(crate) fn ways_pics(&mut self) {
        if self.ways.pics.is_empty() {
            let dir = Path::new("data/pictures/worlds");
            self.ways.pics = std::iter::once("station").chain(self.world.rows.iter().map(|r| r.name.as_str())).map(|n| Pic::read(dir, n)).collect();
        }
    }

    /// The server asked where the ship flown can go, again and again while the map shows it.
    pub(crate) fn ways_ask(&self) {
        if self.goes_places() && self.ways.asked.get().is_none_or(|t| t.elapsed().as_secs_f32() > ASK_S) {
            self.ways.asked.set(Some(Instant::now()));
            self.link.send(ToServer::Ways);
        }
    }

    pub(crate) fn strip_draw(&self, p: &mut Paint) {
        let Some(h) = &self.helm else { return };
        let name = |b: usize| self.world.rows.get(b).map_or("?".to_string(), |r| r.name.clone());
        let key = |k: &str| crate::guide::keyed(k, &self.settings);
        if let Some(b) = &h.bag {
            return float_strip(p, h, b, &key("{jump}"));
        }
        strip(p, &self.landing.over_ground(h), &name(self.world.near(self.me.pos)), |b| name(b as usize), [&key("{map}"), &key("{jump}"), &key("{down}"), &key("{manual_flight}"), &if self.drone_waits() { key("{place}") } else { String::new() }]);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use engine::ship::{Mark, STATION};

    fn mark(left: f32, more: f32) -> Mark {
        Mark { to: 1, left, at: [1.0, 0.0, 0.0], more, enough: true }
    }

    pub(crate) fn helm() -> Helm {
        Helm { body: 1, mate: false, seat: [0.0; 3], fuel: 500.0, tank: 1000.0, high: 1200.0, climb: 0.0, speed: 0.0, lift: 2.0, burn: 0, path: None, to: None, landing: false, pad: Pad::Off, eta: 0.0, leg: None, mark: None, last: false, dock: Dock::Away, station: Some(0.0), bag: None, trim: None, beside: None, yard: false, orbit: false, steer: None, way: [0.0; 3], nose: [1.0, 0.0, 0.0], boost: None }
    }
    fn name(b: u16) -> String {
        ["Terra", "Luna", "Mars"][b as usize].into()
    }

    #[test]
    fn the_strip_says_what_the_ship_does() {
        let say = |h: Helm| doing(&h, "Terra", name);
        assert_eq!(say(helm()), "Flying over Terra");
        assert_eq!(say(Helm { beside: Some(Beside::Ground), ..helm() }), "Standing still over Terra");
        assert_eq!(say(Helm { steer: Some(Default::default()), ..helm() }), "Flying over Terra");
        assert_eq!(say(Helm { high: 300_000.0, ..helm() }), "Flying");
        let path = |lacks: f32, high: f32| Some(engine::ship::Path { low: 2000.0, high, round: 300.0, lacks });
        assert_eq!(say(Helm { path: path(0.0, 9000.0), ..helm() }), "In orbit round Terra");
        assert_eq!(say(Helm { path: path(40.0, 9000.0), ..helm() }), "Flying over Terra");
        assert_eq!(say(Helm { path: path(0.0, f32::INFINITY), ..helm() }), "Flying over Terra", "it leaves for good");
        assert_eq!(say(Helm { beside: Some(Beside::Station), ..helm() }), "Still beside the station");
        assert_eq!(say(Helm { beside: Some(Beside::Station), landing: true, ..helm() }), "Landing on Terra");
        assert_eq!(say(Helm { landing: true, ..helm() }), "Landing on Terra");
        assert_eq!(say(Helm { pad: Pad::Stands, ..helm() }), "Standing on Terra");
        assert_eq!(say(Helm { pad: Pad::Count, ..helm() }), "Lifting off");
        assert_eq!(say(Helm { pad: Pad::Count, to: Some(Goal::Via(2).code()), ..helm() }), "Lifting off to Mars");
        assert_eq!(say(Helm { to: Some(1), ..helm() }), "Flying to Luna");
        assert_eq!(say(Helm { to: Some(Goal::Via(2).code()), ..helm() }), "Flying to the station, then Mars");
        assert_eq!(say(Helm { to: Some(Goal::Via(2).code()), dock: Dock::Filling, ..helm() }), "Docked, filling up, then Mars");
        assert_eq!(say(Helm { to: Some(STATION), dock: Dock::Full, ..helm() }), "Docked, tanks full");
        assert_eq!(say(Helm { to: Some(STATION), yard: true, ..helm() }), "Flying to the yard");
        // the stages of a trip
        let at = |leg, to| say(Helm { leg: Some(leg), to, ..helm() });
        assert_eq!(at(Leg::Rise, Some(1)), "Climbing into orbit");
        assert_eq!(at(Leg::Round, Some(1)), "Waiting to burn for Luna");
        assert_eq!(at(Leg::Burn, Some(1)), "Burning for Luna");
        assert_eq!(at(Leg::Catch, None), "Braking into orbit round Terra");
        assert_eq!(at(Leg::Down, None), "Going round Terra once more");
        assert_eq!(say(Helm { mark: Some(mark(80.0, 300.0)), ..helm() }), "By hand to Luna");
    }

    /// One line of advice: a fall first, then the fuel; between two bodies how to get up; else the key.
    #[test]
    fn the_strip_warns_only_when_it_matters() {
        let say = |h: Helm| advice(&h, ["M", "Space", "Shift", "V", ""]).0;
        // (nothing the matter: the keys that fly it stand at the left, `modes`)
        assert_eq!(say(helm()), "");
        // (a copilot is told how it stands, and no key: none of the pilot's is theirs)
        let path = Some(engine::ship::Path { low: 2000.0, high: 9000.0, round: 300.0, lacks: 0.0 });
        for (h, line) in [(helm(), ""), (Helm { climb: -30.0, high: 200.0, ..helm() }, "Falling fast"), (Helm { to: Some(1), eta: 90.0, ..helm() }, ""), (Helm { path, ..helm() }, ""), (Helm { dock: Dock::Full, ..helm() }, ""), (Helm { fuel: 10.0, ..helm() }, "Low fuel: land")] {
            assert_eq!(say(Helm { mate: true, ..h }), line);
        }
        assert_eq!(say(Helm { steer: Some(Default::default()), ..helm() }), "");
        assert_eq!(say(Helm { beside: Some(Beside::Ground), ..helm() }), "");
        assert_eq!(say(Helm { climb: -30.0, high: 200.0, fuel: 10.0, ..helm() }), "Falling fast: hold Space");
        assert_eq!(say(Helm { climb: -30.0, high: 200.0, steer: Some(Default::default()), ..helm() }), "Falling fast: press V");
        assert_eq!(say(Helm { climb: -30.0, high: 200.0, landing: true, burn: 40, ..helm() }), "M: pick a world   Shift: get out", "the computer lands it");
        assert_eq!(say(Helm { fuel: 10.0, ..helm() }), "Low fuel: land");
        // (it said so while the computer was landing it already)
        let lands = Helm { landing: true, last: true, fuel: 10.0, climb: -90.0, burn: 60, ..helm() };
        assert_eq!(say(lands), "M: pick a world   Shift: get out");
        assert_eq!(say(Helm { burn: 1, ..lands }), "It brakes late, to save fuel");
        assert_eq!(say(Helm { burn: 0, fuel: 0.0, ..lands }), "Tanks empty: it cannot brake");
        assert_eq!(say(Helm { fuel: 10.0, pad: Pad::Stands, ..helm() }), "Low fuel: fill up");
        assert_eq!(say(Helm { to: Some(1), eta: 90.0, fuel: 10.0, ..helm() }), "M: landing   Shift: get up");
        assert_eq!(say(Helm { to: Some(STATION), eta: 90.0, ..helm() }), "Shift: get up");
        let there = |eta: f32| advice(&Helm { to: Some(1), eta, ..helm() }, ["M", "Space", "Shift", "V", "Right click"]).0;
        assert_eq!(there(90.0), "M: landing   Right click: factories   Shift: get up");
        assert_eq!(there(39.0), "M: landing   Shift: get up", "too late to go");
        let cold = Some(Shown { heat: 0.0, red: 0.8, pace: 1.0, shut: None });
        assert_eq!(say(Helm { to: Some(1), eta: 90.0, fuel: 10.0, boost: cold, ..helm() }), "M: landing   Space: boost   Shift: get up");
        assert_eq!(say(Helm { to: Some(1), eta: 50.0, ..helm() }), "M: landing   Shift: get up", "no boost near the end of a trip");
        assert_eq!(say(Helm { mate: true, to: Some(1), eta: 90.0, boost: cold, ..helm() }), "", "a copilot's keys stand at the left");
        assert_eq!(say(Helm { mate: true, to: Some(1), eta: 90.0, boost: Some(Shown { heat: 0.4, red: 0.8, pace: 1.0, shut: Some(Shut::Leaks) }), ..helm() }), "Mend the coolant leak to boost");
        let shut = |s| say(Helm { to: Some(1), eta: 90.0, boost: Some(Shown { heat: 0.4, red: 0.8, pace: 1.0, shut: Some(s) }), ..helm() });
        assert_eq!([Shut::Rests, Shut::Leaks, Shut::Dry].map(shut), ["The engines cool down", "Mend the coolant leak to boost", "The rest of the fuel is for the landing"]);
        assert_eq!(say(Helm { dock: Dock::Full, fuel: 10.0, ..helm() }), "M: fly on, enter station   Shift: get out");
        // (on its last metres to the station's tanks it said "land now", in red: seen 2026-12-26)
        for to in [STATION, Goal::Via(2).code()] {
            let low = Helm { to: Some(to), last: true, fuel: 10.0, ..helm() };
            assert_eq!(say(Helm { station: Some(900.0), ..low }), "Next it docks and fills up");
            assert_eq!(say(Helm { station: Some(0.0), ..low }), "Just enough fuel to land: land now", "nothing there to fill up with");
        }
        let path = |lacks: f32, high: f32| Some(engine::ship::Path { low: 2000.0, high, round: 300.0, lacks });
        assert_eq!(say(Helm { path: path(40.0, 9000.0), ..helm() }), "40 m/s more sideways to stay up");
        assert_eq!(say(Helm { path: path(0.3, 9000.0), ..helm() }), "1 m/s more sideways to stay up");
        assert_eq!(say(Helm { path: path(0.0, 9000.0), ..helm() }), "");
        assert_eq!(say(Helm { path: path(0.0, 9000.0), beside: Some(Beside::Ship), ..helm() }), "In orbit");
        assert_eq!(say(Helm { dock: Dock::Full, yard: true, ..helm() }), "M: fly on, or set it down   Shift: get out");
        // by hand to another world: into orbit first, then where and when to burn, and what it lacks
        let to_luna = |left: f32, more: f32| Helm { mark: Some(mark(left, more)), path: path(0.0, 9000.0), ..helm() };
        assert_eq!(say(Helm { path: path(40.0, 9000.0), ..to_luna(83.0, 300.0) }), "40 m/s more sideways to stay up");
        assert_eq!(say(to_luna(83.0, 300.0)), "Burn at the mark in 1:23");
        assert_eq!(say(to_luna(0.0, 240.4)), "Burn now, forward: 240 m/s more");
        assert_eq!(say(Helm { path: path(0.0, f32::INFINITY), ..to_luna(0.0, -3.0) }), "Fast enough: engines off");
        assert_eq!(say(Helm { mark: Some(Mark { enough: false, ..mark(83.0, 300.0) }), ..helm() }), "Too little fuel to land there");
        assert_eq!(say(Helm { last: true, ..to_luna(0.0, 240.0) }), "Just enough fuel to land: land now");
        // (the stage of a trip is said already: only the wait has a why)
        for leg in [Leg::Rise, Leg::Burn, Leg::Catch, Leg::Down] {
            assert_eq!(say(Helm { leg: Some(leg), eta: 40.0, ..helm() }), "");
        }
        assert_eq!(say(Helm { leg: Some(Leg::Round), eta: 40.0, ..helm() }), "The burn is cheapest on the far side");
        assert_eq!(say(Helm { fuel: 10.0, yard: true, orbit: true, ..helm() }), "Low fuel: back to the yard");
    }

    /// An airship's strip says what to do, the worst first, and its words stay on the screen, in two lines on a small one (it has no count to keep clear of).
    #[test]
    fn an_airships_strip_says_what_to_do() {
        let b = Reading { full: 80, hydrogen: false, left: Some(600.0), leaks: false, props: 2, turned: 2, ground: 40.0 };
        let say = |b: Reading, h: Helm| afloat(&h, &b, "Space").1;
        // (nothing the matter: its keys stand at the left, `modes`)
        assert_eq!(say(b, helm()), "");
        assert_eq!(say(Reading { props: 0, turned: 0, ..b }, helm()), "");
        assert!(say(Reading { turned: 0, ..b }, helm()).starts_with("Nothing turns"));
        assert!(say(Reading { left: Some(30.0), leaks: true, ..b }, helm()).contains("almost empty"));
        assert!(say(Reading { left: Some(0.0), ground: 0.0, ..b }, helm()).starts_with("The burner is out: put"));
        let warm = |full| say(Reading { full, ground: 0.0, ..b }, Helm { lift: 1.4, ..helm() });
        assert!(warm(20).contains("heating up") && warm(75).is_empty(), "{} {}", warm(20), warm(75));
        assert_eq!(afloat(&helm(), &b, "Space").0, "Hanging in the air");
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            for r in [b, Reading { left: Some(30.0), ground: 300.0, ..b }, Reading { hydrogen: true, left: None, ..b }] {
                let mut p = Paint::new(w, h);
                float_strip(&mut p, &Helm { speed: 12.0, ..helm() }, &r, "Right Shift");
                assert!(p.out.iter().all(|r| r.xy.iter().all(|c| (-1.0..=1.0).contains(c)) && (1.0 - r.xy[1]) / 2.0 * h <= 180.0), "{w} x {h}");
            }
        }
    }

    /// Every world has its picture, and the strip stays in its place at every size of the screen.
    #[test]
    fn every_world_has_a_picture_and_the_strip_fits() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/pictures/worlds"));
        assert!(std::iter::once("station").chain(engine::bodies::BODIES.iter().map(|b| b.name.as_str())).all(|n| Pic::read(dir, n).is_some()), "a picture for every body: tools/world-pictures.py");
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            let foot = |draw: &dyn Fn(&mut Paint)| {
                let mut p = Paint::new(w, h);
                draw(&mut p);
                p.out.iter().map(|r| (1.0 - r.xy[1]) / 2.0 * h).fold(0.0, f32::max)
            };
            let on_the_way = Helm { to: Some(Goal::Via(2).code()), eta: 200.0, ..helm() };
            assert!(foot(&|p| strip(p, &on_the_way, "Terra", name, ["M", "Space", "Right Shift", "V", "Right click"])) <= UNDER_STRIP, "two lines stay over what stands under the strip");
            for heat in [0.0, 0.5, 1.0] {
                let hot = Helm { to: Some(1), eta: 1100.0, boost: Some(Shown { heat, red: 0.7, pace: 4.4, shut: None }), ..helm() };
                assert!(foot(&|p| strip(p, &hot, "Terra", name, ["M", "Space", "Right Shift", "V", "Right click"])) <= UNDER_STRIP, "the heat takes the advice's place");
            }
            for h in [helm(), Helm { dock: Dock::Full, ..helm() }, Helm { steer: Some(Default::default()), ..helm() }] {
                let line = advice(&h, ["M", "Space", "Right Shift", "V", "Right click"]).0;
                assert!(hud::text_width(&line) + 36.0 <= w, "{line} on {w} px");
            }
            assert!(foot(&|p| across(p, 0.0, "Enceladus", "Miranda", 1.0, Some("100:00"))) <= TRIP_LINE + 0.5, "the way is one line, over what stands under it");
            assert!(foot(&|p| voyage(p, Goal::Via(2).code(), 700.0, name)) <= 160.0, "one line stays over the lift-off's count");
        }
    }
}
