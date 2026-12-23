//! What a ship's pilot sees ([0590]; the developer, 2026-12-23: the cockpit was "a bit clunky with all the numbers and planets listed there"):
//! while flying one strip with what matters now, in words, and on the map key the "Where to?" screen, where every world is a picture to click
//! that says whether the ship gets there, how long it takes and what is missing. What it says is the server's (`ship::Way`).
use crate::app::App;
use crate::hud::{self, Paint, CYAN, LINE, PX};
use crate::menu::Menu;
use engine::airship::Reading;
use engine::net::ToServer;
use engine::ship::{Can, Dock, Goal, Helm, Pad, Way, STATION};
use std::cell::Cell;
use std::path::Path;
use std::time::Instant;

const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 1.0];
const GREEN: [f32; 4] = [0.45, 0.95, 0.55, 1.0];
const RED: [f32; 4] = [1.0, 0.45, 0.3, 1.0];
const WHITE: [f32; 4] = [0.95, 0.96, 0.98, 1.0];
const GREY: [f32; 4] = [0.66, 0.71, 0.78, 1.0];
/// Under this share of its tanks a pilot is told.
const LOW: f32 = 0.15;
/// Sinking faster than this, m/s, under `NEAR_M` m of height, a pilot flying by hand is told.
const FAST: f32 = 20.0;
const NEAR_M: f32 = 400.0;
/// A burner with fuel for less than this is called almost empty, s.
const LEFT_S: f32 = 60.0;
/// The strip's place and width: under the compass, clear of the lift-off's checklist and count (`liftoff.rs`).
const STRIP_Y: f32 = 92.0;
const STRIP_W: f32 = 440.0;
/// The screen asks again this often while it is open, s: tanks fill and drain.
const ASK_S: f32 = 1.0;
/// The most worlds beside each other.
pub(crate) const COLS: usize = 4;
/// The most lines a world is told in, for the longest there is on the narrowest screen.
const SAY_LINES: usize = 4;
/// The buttons under the worlds.
const BUTTONS: [&str; 2] = ["Map of this world", "Back"];

/// A world's picture as rows of one colour: x, y and width in its pixels.
struct Pic {
    size: f32,
    runs: Vec<(f32, f32, f32, [f32; 4])>,
}

/// The "Where to?" screen: what the server last said, when it was last asked, and the pictures, read as it first opens.
#[derive(Default)]
pub(crate) struct Ways {
    pub(crate) list: Vec<Way>,
    asked: Cell<Option<Instant>>,
    pics: Vec<Option<Pic>>,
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

    fn draw(&self, p: &mut Paint, x: f32, y: f32, px: f32, dim: f32) {
        for r in &self.runs {
            p.rect(x + r.0 * px, y + r.1 * px, r.2 * px, px, [r.3[0] * dim, r.3[1] * dim, r.3[2] * dim, 1.0], 0);
        }
    }
}

/// Seconds as a clock shows them.
fn clock(s: f32) -> String {
    format!("{}:{:02}", s as u32 / 60, s as u32 % 60)
}

/// Whether its pilot flies it by hand.
fn by_hand(h: &Helm) -> bool {
    h.to.is_none() && !h.landing && h.dock == Dock::Away && h.pad == Pad::Off
}

/// What the ship is doing, in a few words; `name` names a body.
fn doing(h: &Helm, here: &str, name: impl Fn(u16) -> String) -> String {
    let goal = h.to.map(Goal::of);
    let on = |s: &str| match goal {
        Some(Goal::Via(b)) => format!("{s}, then on to {}", name(b)),
        _ => s.to_string(),
    };
    let to = |b: Goal| match b {
        Goal::Body(b) | Goal::Via(b) => name(b),
        Goal::Station => "the station".into(),
    };
    match (h.pad, goal) {
        (Pad::Stands, _) => return format!("Standing on {here}"),
        (Pad::Count, Some(g)) => return format!("Lifting off to {}", to(g)),
        (Pad::Count, None) => return "Lifting off".into(),
        _ => {}
    }
    match (h.dock, goal) {
        (Dock::Filling, _) => on("Docked, filling the tanks"),
        (Dock::Full, _) => on("Docked, tanks full"),
        (Dock::Dry, _) => "Docked, but the station has no fuel left".into(),
        (_, Some(Goal::Body(b))) => format!("Flying to {}", name(b)),
        (_, Some(_)) => on("Flying to the station"),
        _ if h.landing => format!("Landing on {here}"),
        _ => "You fly the ship".into(),
    }
}

/// The one thing its pilot has to know now, or else the keys: `map` opens the worlds.
fn advice(h: &Helm, map: &str, jump: &str) -> (String, [f32; 4]) {
    let share = if h.tank > 0.0 { h.fuel / h.tank } else { 0.0 };
    if by_hand(h) && h.climb < -FAST && h.high < NEAR_M {
        return (format!("Falling fast: hold {jump}"), RED);
    }
    if share < LOW && h.dock == Dock::Away {
        return (if h.pad == Pad::Off { "Fuel is low: land and refuel" } else { "Fuel is low: fill the tanks" }.into(), RED);
    }
    if h.eta > 0.0 {
        // (between two bodies nothing can be asked of it)
        return (String::new(), GREY);
    }
    (format!("{map}: {}", if h.dock == Dock::Away { "pick where to go" } else { "pick where to go, or step inside" }), GREY)
}

/// The pilot's strip, top middle: what the ship is doing and how long yet, its fuel as a bar, and one line of advice. Height and speed are shown
/// to a pilot who flies by hand, who needs them.
pub(crate) fn strip(p: &mut Paint, h: &Helm, here: &str, name: impl Fn(u16) -> String, map: &str, jump: &str) {
    let state = doing(h, here, name);
    let right = match (h.eta > 0.0, by_hand(h)) {
        (true, _) => clock(h.eta),
        (_, true) => format!("{}  {:.0} m/s", if h.high >= 10_000.0 { format!("{:.0} km up", h.high / 1000.0) } else { format!("{:.0} m up", h.high.max(0.0)) }, h.speed),
        _ => String::new(),
    };
    let (line, colour) = advice(h, map, jump);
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
    p.text(x + 14.0, by + 14.0, &line, colour);
}

/// What an airship does, the one thing its pilot has to know now and whether that is a warning, `jump` and `sink` its keys' names.
fn afloat(h: &Helm, b: &Reading, jump: &str, sink: &str) -> (&'static str, String, [f32; 4]) {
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
    } else if b.props == 0 {
        (format!("{jump} climbs, {sink} sinks. It goes with the wind"), GREY)
    } else {
        (format!("{jump} climbs, {sink} sinks, the walking keys push and turn"), GREY)
    };
    (state, line, colour)
}

/// An airship pilot's strip ([draft]): what it does, how high and fast, how full its bag is of what lifts it and how long its fuel lasts.
pub(crate) fn float_strip(p: &mut Paint, h: &Helm, b: &Reading, jump: &str, sink: &str) {
    let (state, line, colour) = afloat(h, b, jump, sink);
    let right = format!("{:.0} m over the ground  {:.0} m/s", b.ground.max(0.0), h.speed);
    let left = b.left.map_or(String::new(), |l| if l >= 5940.0 { "fuel for hours".into() } else { format!("fuel for {}", clock(l)) });
    let w = (hud::text_width(state) + hud::text_width(&right) + 60.0).max(hud::text_width(&line) + 28.0).max(STRIP_W).min(p.w - 8.0);
    let (x, y) = (((p.w - w) / 2.0).round(), STRIP_Y);
    // (a small screen takes the advice in two lines)
    let lines = hud::wrap(&line, ((w - 28.0) / hud::text_width("m")) as usize);
    hud::glass(p, x, y, w, LINE * (1 + lines.len()) as f32 + 30.0);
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

/// The boxes of `n` worlds, then of the buttons, on a screen `w` x `h`, and a picture pixel's size.
pub(crate) fn boxes(w: f32, h: f32, n: usize) -> (Vec<[f32; 4]>, f32) {
    let (gap, top, foot) = (14.0, 82.0, 172.0);
    let cols = COLS.min(n.max(1));
    let rows = n.div_ceil(cols).max(1);
    let bw = ((w - 48.0 - gap * (cols - 1) as f32) / cols as f32).min(380.0).floor();
    let bh = ((h - top - foot - gap * (rows - 1) as f32) / rows as f32).min(320.0).floor();
    let px = (((bh - 58.0).min(bw - 20.0)) / 64.0).floor().max(1.0);
    let x0 = ((w - bw * cols as f32 - gap * (cols - 1) as f32) / 2.0).round();
    let mut out: Vec<[f32; 4]> = (0..n).map(|k| [x0 + (k % cols) as f32 * (bw + gap), top + (k / cols) as f32 * (bh + gap), bw, bh]).collect();
    let (b, total) = (230.0, 230.0 * 2.0 + gap);
    out.extend((0..BUTTONS.len()).map(|k| [((w - total) / 2.0).round() + k as f32 * (b + gap), h - 48.0, b, 32.0]));
    (out, px)
}

/// The "Where to?" screen: `lit` the box under the pointer or the keys, `busy` what the ship is doing that it cannot leave.
#[allow(clippy::too_many_arguments)]
fn screen(p: &mut Paint, ways: &[Way], names: &[String], pics: &[Option<Pic>], to: Option<u16>, lit: Option<usize>, busy: Option<&str>) -> Vec<[f32; 4]> {
    // (opaque: the world behind it is not drawn, `frame::map_hides_world`)
    p.rect(0.0, 0.0, p.w, p.h, [0.004, 0.01, 0.025, 1.0], 0);
    let title = "Where to?";
    p.text_px(((p.w - title.len() as f32 * hud::ADV * 4.0) / 2.0).round(), 30.0, title, WHITE, 4.0);
    let (b, px) = boxes(p.w, p.h, names.len());
    let mut say = (busy.map_or("Click a world to fly there.".to_string(), String::from), GREY);
    for (k, name) in names.iter().enumerate() {
        let [x, y, w, h] = b[k];
        let way = ways.get(k);
        let bound = way.is_some_and(|v| to.map(Goal::of).is_some_and(|g| g == Goal::of(v.to) || g.body().is_some_and(|b| b == v.to)));
        let can = way.map(|v| v.can);
        let c = if bound { CYAN } else { match can { Some(Can::Go) => GREEN, Some(Can::Here) => WHITE, Some(Can::No) => AMBER, None => GREY } };
        hud::glass(p, x, y, w, h);
        if lit == Some(k) {
            p.rect(x, y, w, h, [CYAN[0], CYAN[1], CYAN[2], 0.16], 0);
            hud::brackets(p, [x - 3.0, y - 3.0, w + 6.0, h + 6.0], 14.0, true, CYAN);
        }
        let side = 64.0 * px;
        let (ix, iy) = ((x + (w - side) / 2.0).round(), (y + (h - 50.0 - side) / 2.0).round());
        let dim = if matches!(can, Some(Can::No) | None) && !bound { 0.42 } else { 1.0 };
        if let Some(pic) = pics.get(k).and_then(Option::as_ref) {
            pic.draw(p, ix + (side - pic.size * px) / 2.0, iy, px, dim);
        }
        let mut centred = |t: &str, y: f32, c| p.text((x + (w - hud::text_width(t)) / 2.0).round(), y, t, c);
        centred(name, y + h - 50.0, if dim < 1.0 { GREY } else { WHITE });
        centred(if bound { "On the way" } else { way.map_or("", |v| v.short.as_str()) }, y + h - 26.0, c);
        if let (true, Some(v)) = (lit == Some(k), way) {
            say = if bound { ("The ship is set to go here. Click again to call it off.".into(), CYAN) } else { (v.say.clone(), if v.can == Can::No { AMBER } else { WHITE }) };
        }
    }
    for (k, t) in hud::wrap(&say.0, (p.w * 0.86 / (hud::ADV * PX)) as usize).iter().take(SAY_LINES).enumerate() {
        p.text(((p.w - hud::text_width(t)) / 2.0).round(), p.h - 164.0 + k as f32 * (LINE + 4.0), t, say.1);
    }
    for (k, t) in BUTTONS.iter().enumerate() {
        hud::button(p, b[names.len() + k], t, None, lit == Some(names.len() + k), false);
    }
    b
}

impl App {
    /// The names on the screen, the station first, as `ToClient::Ways` has them.
    fn way_names(&self) -> Vec<String> {
        std::iter::once("Space station".to_string()).chain(self.world.rows.iter().map(|r| r.name.clone())).collect()
    }

    /// Whether this player is at the helm of a ship that flies to other worlds: an airship does not.
    pub(crate) fn goes_places(&self) -> bool {
        self.helm.is_some_and(|h| h.bag.is_none())
    }

    pub(crate) fn way_items(&self) -> Vec<String> {
        self.way_names().into_iter().chain(BUTTONS.iter().map(|b| b.to_string())).collect()
    }

    /// The map key at a ship's helm: the screen opened, or closed again.
    pub(crate) fn ways_open(&mut self) {
        self.set_menu(if self.menu == Some(Menu::Ways) { None } else { Some(Menu::Ways) });
        (self.ways.list, self.ways.asked) = (Vec::new(), Cell::new(None));
        if self.ways.pics.is_empty() {
            let dir = Path::new("data/pictures/worlds");
            self.ways.pics = std::iter::once("station".to_string()).chain(self.world.rows.iter().map(|r| r.name.clone())).map(|n| Pic::read(dir, &n)).collect();
        }
    }

    /// The screen drawn: its boxes and the lit one.
    pub(crate) fn ways_draw(&self, p: &mut Paint) -> (Vec<[f32; 4]>, Option<usize>) {
        let Some(h) = self.helm else { return (Vec::new(), None) };
        if self.ways.asked.get().is_none_or(|t| t.elapsed().as_secs_f32() > ASK_S) {
            self.ways.asked.set(Some(Instant::now()));
            self.link.send(ToServer::Ways);
        }
        let names = self.way_names();
        let (x, y) = self.pointer;
        let under = boxes(p.w, p.h, names.len()).0.iter().position(|b| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]);
        let lit = self.sel.or(under);
        let here = self.world.rows.get(self.world.nearest(self.me.pos)).map_or(String::new(), |r| r.name.clone());
        let busy = (h.eta > 0.0).then(|| format!("{}, there in {}. The ship cannot turn round on the way.", doing(&h, &here, |b| names.get(b as usize + 1).cloned().unwrap_or_default()), clock(h.eta)));
        let boxes = screen(p, &self.ways.list, &names, &self.ways.pics, h.to.filter(|_| h.dock == Dock::Away || h.to != Some(STATION)), lit, busy.as_deref());
        (boxes, lit)
    }

    /// World or button `k` pressed.
    pub(crate) fn ways_press(&mut self, k: usize) {
        let n = self.world.rows.len() + 1;
        if k >= n {
            self.set_menu(None);
            if k == n {
                self.globe_open();
            }
            return;
        }
        let (Some(h), Some(v)) = (self.helm, self.ways.list.get(k)) else { return };
        let bound = h.to.map(Goal::of).is_some_and(|g| g == Goal::of(v.to) || g.body() == Some(v.to)) && (h.dock == Dock::Away || v.to != STATION);
        // (what cannot be done stays on the screen, with why)
        if bound || v.can == Can::Go {
            self.link.send(ToServer::Bound((!bound).then_some(v.to)));
            self.set_menu(None);
        }
    }

    pub(crate) fn strip_draw(&self, p: &mut Paint) {
        let Some(h) = &self.helm else { return };
        let name = |b: usize| self.world.rows.get(b).map_or("?".to_string(), |r| r.name.clone());
        let key = |k: &str| crate::guide::keyed(k, &self.settings);
        if let Some(b) = &h.bag {
            return float_strip(p, h, b, &key("{jump}"), &key("{down}"));
        }
        strip(p, h, &name(self.world.nearest(self.me.pos)), |b| name(b as usize), &key("{map}"), &key("{jump}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn helm() -> Helm {
        Helm { body: 1, seat: [0.0; 3], fuel: 500.0, tank: 1000.0, high: 1200.0, climb: 0.0, speed: 0.0, lift: 2.0, burn: 0, to: None, landing: false, pad: Pad::Off, eta: 0.0, dock: Dock::Away, station: Some(0.0), bag: None }
    }
    fn name(b: u16) -> String {
        ["Terra", "Luna", "Mars"][b as usize].into()
    }

    #[test]
    fn the_strip_says_what_the_ship_does() {
        let say = |h: Helm| doing(&h, "Terra", name);
        assert_eq!(say(helm()), "You fly the ship");
        assert_eq!(say(Helm { landing: true, ..helm() }), "Landing on Terra");
        assert_eq!(say(Helm { pad: Pad::Stands, ..helm() }), "Standing on Terra");
        assert_eq!(say(Helm { pad: Pad::Count, ..helm() }), "Lifting off");
        assert_eq!(say(Helm { pad: Pad::Count, to: Some(Goal::Via(2).code()), ..helm() }), "Lifting off to Mars");
        assert_eq!(say(Helm { to: Some(1), ..helm() }), "Flying to Luna");
        assert_eq!(say(Helm { to: Some(Goal::Via(2).code()), ..helm() }), "Flying to the station, then on to Mars");
        assert_eq!(say(Helm { to: Some(Goal::Via(2).code()), dock: Dock::Filling, ..helm() }), "Docked, filling the tanks, then on to Mars");
        assert_eq!(say(Helm { to: Some(STATION), dock: Dock::Full, ..helm() }), "Docked, tanks full");
    }

    /// One line of advice: a fall first, then the fuel; between two bodies none; else the key.
    #[test]
    fn the_strip_warns_only_when_it_matters() {
        let say = |h: Helm| advice(&h, "M", "Space").0;
        assert_eq!(say(helm()), "M: pick where to go");
        assert_eq!(say(Helm { climb: -30.0, high: 200.0, fuel: 10.0, ..helm() }), "Falling fast: hold Space");
        assert_eq!(say(Helm { climb: -30.0, high: 200.0, landing: true, ..helm() }), "M: pick where to go", "the computer lands it");
        assert_eq!(say(Helm { fuel: 10.0, ..helm() }), "Fuel is low: land and refuel");
        assert_eq!(say(Helm { fuel: 10.0, pad: Pad::Stands, ..helm() }), "Fuel is low: fill the tanks");
        assert_eq!(say(Helm { to: Some(1), eta: 90.0, ..helm() }), "");
        assert_eq!(say(Helm { dock: Dock::Full, fuel: 10.0, ..helm() }), "M: pick where to go, or step inside");
    }

    /// An airship's strip says what to do, the worst first, and its words stay on the screen, in two lines on a small one (it has no count to keep clear of).
    #[test]
    fn an_airships_strip_says_what_to_do() {
        let b = Reading { full: 80, hydrogen: false, left: Some(600.0), leaks: false, props: 2, turned: 2, ground: 40.0 };
        let say = |b: Reading, h: Helm| afloat(&h, &b, "Space", "Ctrl").1;
        assert!(say(b, helm()).contains("push and turn"));
        assert!(say(Reading { props: 0, turned: 0, ..b }, helm()).contains("goes with the wind"));
        assert!(say(Reading { turned: 0, ..b }, helm()).starts_with("Nothing turns"));
        assert!(say(Reading { left: Some(30.0), leaks: true, ..b }, helm()).contains("almost empty"));
        assert!(say(Reading { left: Some(0.0), ground: 0.0, ..b }, helm()).starts_with("The burner is out: put"));
        let warm = |full| say(Reading { full, ground: 0.0, ..b }, Helm { lift: 1.4, ..helm() });
        assert!(warm(20).contains("heating up") && warm(75).contains("push and turn"), "{} {}", warm(20), warm(75));
        assert_eq!(afloat(&helm(), &b, "Space", "Ctrl").0, "Hanging in the air");
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            for r in [b, Reading { left: Some(30.0), ground: 300.0, ..b }, Reading { hydrogen: true, left: None, ..b }] {
                let mut p = Paint::new(w, h);
                float_strip(&mut p, &Helm { speed: 12.0, ..helm() }, &r, "Space", "Left Ctrl");
                assert!(p.out.iter().all(|r| r.xy.iter().all(|c| (-1.0..=1.0).contains(c)) && (1.0 - r.xy[1]) / 2.0 * h <= 180.0), "{w} x {h}");
            }
        }
    }

    /// Every world has its picture, and at every size of the screen every box is on it, none over another, and the words in their boxes.
    #[test]
    fn the_worlds_fit_the_screen() {
        let names: Vec<String> = std::iter::once("Space station".into()).chain(engine::bodies::BODIES.iter().map(|b| b.name.clone())).collect();
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/pictures/worlds"));
        let pics: Vec<Option<Pic>> = std::iter::once("station").chain(names[1..].iter().map(String::as_str)).map(|n| Pic::read(dir, n)).collect();
        assert!(pics.iter().all(Option::is_some), "a picture for every body: tools/world-pictures.py");
        let long = "a reason as long as the longest the server gives, with what to do about it, the item it takes and where to launch it from, said in full; ".repeat(2);
        let ways: Vec<Way> = (0..names.len()).map(|k| Way { to: k as u16, can: [Can::Go, Can::No, Can::Here][k % 3], short: "Stop has no fuel".into(), say: long.clone() }).collect();
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            // (the longest the server says, `Server::to_body`)
            let full = "To Mercury, about 25 minutes, with a stop at the space station: the tanks alone do not reach, so it fills up there and goes on by itself. Full tanks would not bring it back from there: it needs more tanks for that, or a lighter hull.";
            assert!(hud::wrap(full, (w * 0.86 / (hud::ADV * PX)) as usize).len() <= SAY_LINES, "{w} x {h}");
            for lit in [None, Some(0), Some(names.len())] {
                let mut p = Paint::new(w, h);
                let b = screen(&mut p, &ways, &names, &pics, Some(1), lit, None);
                assert!(p.out.iter().all(|r| r.xy.iter().all(|c| (-1.0..=1.0).contains(c))) && p.out.len() < 60_000, "{w} x {h}: {} rectangles", p.out.len());
                for (k, a) in b.iter().enumerate() {
                    assert!(b[..k].iter().all(|b| b[0] + b[2] <= a[0] || b[1] + b[3] <= a[1]), "{w} x {h}: box {k}");
                    assert!(k >= names.len() || a[3] >= 58.0 + 64.0 && a[2] >= hud::text_width("Stop has no fuel"), "{w} x {h}: {a:?}");
                }
            }
            let mut p = Paint::new(w, h);
            strip(&mut p, &Helm { to: Some(Goal::Via(2).code()), eta: 200.0, ..helm() }, "Terra", name, "M", "Space");
            assert!(p.out.iter().all(|r| 1.0 - r.xy[1] * 1.0 <= 2.0 && (1.0 - r.xy[1]) / 2.0 * h <= 160.0), "the strip stays over the count");
        }
    }
}
