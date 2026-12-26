//! The map's page (ADR 0608, docs/design/navigation.md, "One map"): the views along the top, the list of worlds and places down the left, and at
//! the right the card of the one thing picked, with only what can be done to it. What is on it and where it is drawn are worked out here from
//! plain data (`sheet`), the one order its words, boxes and clicks go by; `globe_ui` says what there is to show.
use crate::globe::Mode;
use crate::hud::{self, Paint, CYAN, PX};
use engine::orbit::Does;
use engine::ship::{Can, Way};
use engine::world::Block;
use glam::DVec3;
use std::ops::Range;

pub(crate) const WHITE: [f32; 4] = [0.95, 0.96, 0.98, 1.0];
pub(crate) const GREY: [f32; 4] = [0.66, 0.71, 0.78, 1.0];
pub(crate) const GREEN: [f32; 4] = [0.45, 0.95, 0.55, 1.0];
pub(crate) const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 1.0];
/// A world the ship cannot go to, and one it does not come back from (the developer, 2026-12-25).
pub(crate) const DIM: [f32; 4] = [0.45, 0.48, 0.53, 1.0];
pub(crate) const YELLOW: [f32; 4] = [1.0, 0.92, 0.25, 1.0];
pub(crate) const RED: [f32; 4] = [1.0, 0.45, 0.3, 1.0];
pub(crate) const GOLD: [f32; 4] = [1.0, 0.85, 0.2, 1.0];

/// What the map is looked at for: the same globe with other marks, colours and cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Land,
    Travel,
    Ore,
    Weather,
    Factory,
    Launches,
}

impl View {
    pub const ALL: [View; 6] = [View::Land, View::Travel, View::Ore, View::Weather, View::Factory, View::Launches];
    pub fn name(self) -> &'static str {
        ["Land", "Travel", "Ore", "Weather", "Factory", "Launches"][self as usize]
    }
    /// The pictures of the globe it has (ADR 0241), the first the one it opens on.
    pub fn modes(self) -> &'static [Mode] {
        match self {
            View::Land => &[Mode::Terrain, Mode::Height],
            View::Travel | View::Launches => &[Mode::Terrain],
            View::Ore => &[Mode::Terrain, Mode::Rock],
            View::Weather => &[Mode::Heat, Mode::Wind, Mode::Rain],
            View::Factory => &[Mode::Factory],
        }
    }
    /// The view a mode is found in.
    pub fn of(m: Mode) -> View {
        View::ALL.into_iter().find(|v| v.modes().contains(&m)).unwrap_or_default()
    }
}

/// A thing on the map that can be picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    World(usize),
    You,
    /// Another player, by its id (`friends`).
    Friend(u32),
    /// The game's own marks (`App::marks`) by their colour: home, or the last death (`nav::DEATH_K`).
    Mark(usize),
    Waypoint(usize),
    Finding(Block),
    /// A ship or the station (`ship::Place::id`).
    Place(u64),
    Sats(Does),
    /// A launch gantry, and a trip under way by the gantry it left and the bits of its landing's time (`launches`).
    Gantry(Block),
    /// A landing pad.
    Pad(Block),
    Flight(Block, u64),
    /// The place picked for a ship to land (`site`).
    Site,
    /// An alarm from a factory, by its `Alarm::id` ([draft]): clicked, one goes there.
    Alarm(u16, u16),
}

/// What a card's button does to the thing it is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// The ship flown is bound there (`ship::Way::to`), or no longer.
    Fly(u16),
    Stop,
    /// The ship flown lands at the thing.
    Land,
    /// A blueprint laid out there (`lay`), or enough of that.
    Lay,
    Done,
    Edit,
    /// A waypoint given to everyone playing.
    Share,
    /// Creative: beside the friend, at once.
    Goto,
    Hide,
    Delete,
    Mined,
    /// A waypoint made there.
    Mark,
    /// At a launch gantry: another world picked for it, or not after all, a knob of its orbit turned (`orbit::KNOBS`), its rocket sent now, its launches stopped or
    /// not, the next landing pad for its pods.
    Choose,
    Back,
    Knob(u8),
    Now,
    /// Through a camera drone's eye.
    Look,
    Pause,
    Pad,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    View(View),
    Mode(Mode),
    Ore(usize),
    /// A key of the Factory view's panel (`factory::Layout::keys`), which draws it.
    Panel(usize),
    Go(Pick),
    Here,
    Close,
    Act(Act),
}

/// A row of the list: a world, or a thing on the world looked at, under it.
#[derive(Clone, Debug)]
pub struct Row {
    pub pick: Pick,
    pub name: String,
    /// Its name's colour, over a world's own; none: a world's or a thing's own.
    pub tint: Option<[f32; 4]>,
    /// A word or two at its right end, and its colour.
    pub note: (String, [f32; 4]),
    /// Its mark's colour and `hud::icon`; none: a world.
    pub icon: Option<([f32; 3], usize)>,
    pub depth: usize,
    /// Where it is from its world's centre, in that world's frame.
    pub at: Option<DVec3>,
}

/// The little picture before a line of the card.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    /// None: the line starts at the card's edge.
    Bare,
    Time,
    Fuel,
    Warn,
    Do,
    Spot,
    Ape,
}

/// A line of the card: one thing worth knowing, in a few words (`BRIEF`), never a sentence on how things work.
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub sign: Sign,
    pub text: String,
    pub ink: [f32; 4],
}

pub(crate) fn line(sign: Sign, text: impl Into<String>, ink: [f32; 4]) -> Line {
    Line { sign, text: text.into(), ink }
}

/// What the game calls the world of row `r`, the first line of its card (`saying` in data/bodies.toml).
pub(crate) fn saying(r: &engine::bodies::Row) -> Option<Line> {
    r.saying.as_ref().map(|s| line(Sign::Bare, s.as_str(), WHITE))
}

/// What body `b` is like to stand on, at most three lines: its day, what its ground does and what glows in its sky; what is only as on every
/// dead rock is not said.
pub(crate) fn nature(w: &engine::world::World, b: usize) -> Vec<Line> {
    let (body, r) = (&w.bodies[b], &w.rows[b]);
    let mut out = Vec::new();
    let mut say = |t: String| out.push(line(Sign::Bare, t, GREY));
    // hours of its own clock a home's second, on its equator; one that turns the other way has its sun rise in the west
    let up = DVec3::X;
    let rate = ((w.local_hour(b, w.time + 60.0, up) - w.local_hour(b, w.time, up) + 12.0).rem_euclid(24.0) - 12.0) / 60.0;
    // (a gas body's frame stands still, its clouds turn in it: `frame::giant_turn`; its year is far longer than its day)
    let turns = r.day.filter(|_| body.gas);
    let rate = turns.map_or(rate, |d| 24.0 / (d * engine::sky::DAY));
    let days = 24.0 / rate.abs().max(1e-12) / engine::sky::DAY;
    let long = if days < 2.0 { format!("{:.0} hours", days * 24.0) } else { format!("{days:.0} days") };
    if r.tilt_at(body.gen) > 60.0 && r.tilt_at(body.gen) < 120.0 {
        say("Lies on its side: years of light or dark".into());
    } else if body.tumble.is_some() {
        say("Tumbles: no two days are alike".into());
    } else if rate < 0.0 && days > 1.0 {
        say(format!("Sun rises in the west, day of {long}"));
    } else if b > 0 && days < 1e5 {
        say(format!("A day lasts {long}"));
    }
    let hot = engine::quakes::row(&r.name);
    // (their marks are of newer worlds)
    let marked = body.gen >= engine::world::LIVELY;
    let moves = |f: &dyn Fn(engine::vents::Kind) -> bool| w.vents(b).iter().any(|v| f(v.kind));
    match hot {
        _ if b == 0 => {}
        Some(q) if q.cracks > 0 && marked => say("Icequakes, and ice that cracks open".into()),
        Some(q) if q.slips > 0 && marked => say("The ground quakes and slips".into()),
        Some(_) if moves(&|k| k.hot()) => say("Quakes and erupting vents".into()),
        Some(_) => say("The ground quakes".into()),
        None => {}
    }
    match r.aurora.map(|a| a.when) {
        Some(engine::bodies::Glow::Field) => say("Auroras round its magnetic poles".into()),
        Some(engine::bodies::Glow::Always) => say("Its thin air glows in the dark".into()),
        Some(engine::bodies::Glow::Storm) => say("Its night glows in a solar storm".into()),
        None if r.haze.is_some() => say("A thin haze against the sun".into()),
        None => {}
    }
    out
}

/// The storm of body `b`: in how long the next comes, or how long the one that blows stays. None where none come.
pub(crate) fn weather(w: &engine::world::World, b: usize) -> Option<Line> {
    use engine::{acidrain, duststorm, duststorm::Storm, notice::wait};
    let t = w.time;
    let (what, now, next) = match duststorm::next_in(w, b, t) {
        Some(s) => ("Dust storm", duststorm::at(w, b, t), s),
        None => ("Acid rain", acidrain::at(w, b, t), acidrain::next_in(w, b, t)?),
    };
    Some(match now {
        Storm::On { left, .. } => line(Sign::Time, format!("{what}: {} left", wait(left)), AMBER),
        _ => line(Sign::Time, format!("{what} in {}", wait(next)), GREY),
    })
}

/// The most letters a line of the card has.
#[cfg(test)]
pub(crate) const BRIEF: usize = 40;

/// Whether a way there is takes time; one that does not says in `short` what is done instead ("Land here").
fn timed(way: &Way) -> bool {
    way.short.starts_with(|c: char| c.is_ascii_digit())
}

/// The colours of a place's name and of its note, by the way there: grey out of reach, yellow without a way back, else white (Venus's own
/// colour is yellow, and Mercury's near grey).
pub(crate) fn tints(way: &Way) -> ([f32; 4], [f32; 4]) {
    match way.can {
        Can::Go if !way.back => (YELLOW, YELLOW),
        Can::Go => (WHITE, GREEN),
        Can::Here => (WHITE, GREY),
        Can::No => (DIM, DIM),
    }
}

/// The words of the key that goes way `way`.
pub(crate) fn go(way: &Way) -> &str {
    if timed(way) { "Fly here" } else { &way.short }
}

/// How a line begins that says there is no way back.
const ONE_WAY: &str = "One way";

/// What the card says of a trip: its time (what is no trip stands on the key), or why there is none, then only what else matters
/// (`Way::say`, a line each).
pub(crate) fn trip(way: &Way) -> Vec<Line> {
    let first = match way.can {
        Can::Go => (Sign::Time, GREEN),
        Can::Here => (Sign::Spot, GREY),
        Can::No => (Sign::Warn, AMBER),
    };
    let rest = |l: &str| match l {
        l if ground(l) => (Sign::Warn, AMBER),
        l if l.starts_with(ONE_WAY) => (Sign::Fuel, YELLOW),
        _ => (Sign::Do, WHITE),
    };
    // (the server's words may be about something else that matters more)
    let once = (way.can == Can::Go && !way.back && !way.say.contains(ONE_WAY)).then_some("One way: no fuel to return");
    let more = way.say.lines().map(|l| l.trim().trim_end_matches('.')).filter(|l| !l.is_empty()).chain(once);
    let head = (way.can != Can::Go || timed(way)).then(|| line(first.0, way.short.as_str(), first.1));
    head.into_iter().chain(more.map(|l| line(rest(l).0, l, rest(l).1))).collect()
}

/// Whether a line says already that a world has no ground.
pub(crate) fn ground(l: &str) -> bool {
    l.to_lowercase().contains("no ground")
}

/// The card of what is picked.
#[derive(Clone, Debug, Default)]
pub struct Card {
    pub title: String,
    pub lines: Vec<Line>,
    pub acts: Vec<(Act, String)>,
    /// The world's picture shown on it, by its place in `Way`s' order (the station first).
    pub pic: Option<usize>,
}

/// All a page shows.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub views: Vec<View>,
    pub view: View,
    pub ores: Vec<String>,
    pub rows: Vec<Row>,
    /// The first row shown, as asked for by the wheel.
    pub scroll: usize,
    pub card: Option<Card>,
    /// The Factory view's panel in the card's place, and its keys to click.
    pub panel: Option<([f32; 4], Vec<[f32; 4]>)>,
    /// How much of the page's foot at the right is taken by the legend.
    pub foot: f32,
    /// Alarms that stand, told on the Factory view's key.
    pub alarms: usize,
}

#[derive(Clone, Debug)]
pub struct Key {
    pub what: Button,
    pub words: String,
    pub at: [f32; 4],
}

/// A page laid out: its keys, the list's pane and the rows on it, the card's pane with its words and its picture's place and pixel.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub keys: Vec<Key>,
    pub list: [f32; 4],
    pub rows: Range<usize>,
    pub card: Option<[f32; 4]>,
    /// (a line's sign only where it begins, and how far in its words stand)
    pub lines: Vec<(Line, f32, f32)>,
    pub pic: Option<(f32, f32, f32)>,
    /// Not all of the card's words fit it.
    pub cut: bool,
}

/// The list's and the card's widths, their edge off the screen's and their top; a row's height; a key's.
/// The list's width, and in a window narrower than `ROOMY`, where the keys along the top need the room.
const LIST_W: [f32; 2] = [388.0, 336.0];
const ROOMY: f32 = 1200.0;
const CARD_W: f32 = 344.0;
const EDGE: f32 = 12.0;
const TOP: f32 = 58.0;
const ROW: f32 = 28.0;
const KEY: f32 = 30.0;
/// How far in the words of a line with a sign stand.
const INSET: f32 = 24.0;
const STEP: f32 = 8.0 * PX + 6.0;
/// What the page's foot keeps free under the list and the card.
pub(crate) const FOOT: f32 = 48.0;
/// The widest a key across the top gets, and the room between them.
const GAP: f32 = 6.0;

/// `s` in `w` pixels: whole, or cut with two dots.
pub(crate) fn clip(s: &str, w: f32) -> String {
    let n = (w / (hud::ADV * PX)).max(0.0) as usize;
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n.saturating_sub(2)).chain("..".chars()).collect() }
}

/// The middle of what the list leaves of a page `lw` wide with a panel from `x` on.
pub(crate) fn middle(lw: f32, x: f32) -> f32 {
    (EDGE + LIST_W[(lw < ROOMY) as usize] + x) / 2.0
}

/// Keys `ks` beside each other in the middle of a page `lw` wide, at `y`.
fn across(ks: Vec<(Button, String)>, lw: f32, y: f32) -> Vec<Key> {
    let wide = |s: &str| hud::text_width(s) + 28.0;
    let mut x = ((lw - ks.iter().map(|k| wide(&k.1) + GAP).sum::<f32>() + GAP) / 2.0).round();
    ks.into_iter()
        .map(|(what, words)| {
            let at = [x, y, wide(&words), KEY];
            x += at[2] + GAP;
            Key { what, words, at }
        })
        .collect()
}

/// `s` laid out on a page of `lw` x `lh`.
pub(crate) fn sheet(s: &Shown, lw: f32, lh: f32) -> Sheet {
    let mut out = Sheet { keys: across(s.views.iter().map(|v| (Button::View(*v), if *v == View::Factory && s.alarms > 0 { format!("{} ({})", v.name(), s.alarms) } else { v.name().to_string() })).collect(), lw, 14.0), ..Default::default() };
    let mut y = 14.0 + KEY + GAP;
    if s.view.modes().len() > 1 {
        out.keys.extend(across(s.view.modes().iter().map(|m| (Button::Mode(*m), m.name().to_string())).collect(), lw, y));
        y += KEY + GAP;
    }
    // (the ores between the list and the card)
    let list_w = LIST_W[(lw < ROOMY) as usize];
    let (left, right) = (EDGE + list_w + 12.0, lw - EDGE - CARD_W - 12.0);
    let mut x = left;
    for (k, o) in s.ores.iter().enumerate() {
        let w = hud::text_width(o) + 48.0;
        if x + w > right && x > left {
            (x, y) = (left, y + KEY + GAP);
        }
        out.keys.push(Key { what: Button::Ore(k), words: o.clone(), at: [x, y, w, KEY] });
        x += w + GAP;
    }
    // the list, as many rows as there is room for over its two keys
    let foot = lh - FOOT - KEY - 8.0;
    let most = ((foot - TOP - 12.0) / ROW).max(1.0) as usize;
    let n = s.rows.len().min(most);
    let first = s.scroll.min(s.rows.len() - n);
    out.rows = first..first + n;
    out.list = [EDGE, TOP, list_w, n as f32 * ROW + 12.0];
    for (k, r) in s.rows[out.rows.clone()].iter().enumerate() {
        out.keys.push(Key { what: Button::Go(r.pick), words: r.name.clone(), at: [EDGE + 4.0, TOP + 6.0 + k as f32 * ROW, list_w - 8.0, ROW] });
    }
    let here = 28.0 + 28.0 + hud::text_width(HERE);
    out.keys.push(Key { what: Button::Here, words: HERE.into(), at: [EDGE, lh - FOOT - KEY, here, KEY] });
    out.keys.push(Key { what: Button::Close, words: CLOSE.into(), at: [EDGE + here + GAP, lh - FOOT - KEY, list_w - here - GAP, KEY] });
    if let Some((frame, rows)) = &s.panel {
        out.keys.extend(rows.iter().enumerate().map(|(k, r)| Key { what: Button::Panel(k), words: String::new(), at: *r }));
        out.card = Some(*frame);
        return out;
    }
    let Some(c) = &s.card else { return out };
    // the card: its title, its picture where there is room, its words, its keys; what does not fit of the words is left out
    let (cx, cols) = (lw - EDGE - CARD_W, ((CARD_W - 28.0) / (hud::ADV * PX)) as usize);
    let keys = c.acts.len() as f32 * (KEY + GAP);
    let head = 14.0 + 7.0 * PX + 14.0;
    let room = (lh - s.foot.max(FOOT) - TOP - head - keys - 14.0).max(STEP);
    let words: Vec<(Line, f32)> = c.lines.iter().flat_map(|l| {
        let (inset, cols) = if l.sign == Sign::Bare { (0.0, cols) } else { (INSET, cols - (INSET / (hud::ADV * PX)).ceil() as usize) };
        hud::wrap(&l.text, cols).into_iter().enumerate().map(move |(k, t)| (line(if k == 0 { l.sign } else { Sign::Bare }, t, l.ink), inset))
    }).collect();
    let fit = (room / STEP) as usize;
    out.cut = words.len() > fit;
    let mut words: Vec<_> = words.into_iter().take(fit).collect();
    if let Some(l) = words.last_mut().filter(|_| out.cut) {
        l.0.text = l.0.text.chars().take(cols - 5).chain(" ..".chars()).collect();
    }
    let tall = words.len() as f32 * STEP;
    let px = ((room - tall - 12.0) / 64.0).floor().min(3.0);
    let side = if c.pic.is_some() && px >= 1.0 { 64.0 * px + 12.0 } else { 0.0 };
    if side > 0.0 {
        out.pic = Some(((cx + (CARD_W - 64.0 * px) / 2.0).round(), TOP + head, px));
    }
    let y0 = TOP + head + side;
    out.lines = words.into_iter().enumerate().map(|(k, (l, inset))| (l, inset, y0 + k as f32 * STEP)).collect();
    let y1 = y0 + tall + 4.0;
    for (k, (a, t)) in c.acts.iter().enumerate() {
        out.keys.push(Key { what: Button::Act(*a), words: t.clone(), at: [cx + 14.0, y1 + k as f32 * (KEY + GAP), CARD_W - 28.0, KEY] });
    }
    out.card = Some([cx, TOP, CARD_W, y1 + keys + 6.0 - TOP]);
    out
}

const HERE: &str = "Mark my position";
const CLOSE: &str = "Close";

fn within(b: [f32; 4], p: (f32, f32)) -> bool {
    p.0 >= b[0] && p.0 < b[0] + b[2] && p.1 >= b[1] && p.1 < b[1] + b[3]
}

impl Sheet {
    /// Whether `p` is on the list or the card, where the globe under them takes no press.
    pub(crate) fn covers(&self, p: (f32, f32)) -> bool {
        within(self.list, p) || self.card.is_some_and(|c| within(c, p))
    }
    pub(crate) fn on_list(&self, p: (f32, f32)) -> bool {
        within(self.list, p)
    }
}

/// A line's sign, 14 pixels wide round (`x`, `y`), in the line's colour.
fn sign(p: &mut Paint, s: Sign, x: f32, y: f32, c: [f32; 4]) {
    let bars: &[[f32; 4]] = match s {
        Sign::Bare => &[],
        // a clock
        Sign::Time => &[[-4.0, -7.0, 8.0, 2.0], [-4.0, 5.0, 8.0, 2.0], [-7.0, -4.0, 2.0, 8.0], [5.0, -4.0, 2.0, 8.0], [-6.0, -6.0, 2.0, 2.0], [4.0, -6.0, 2.0, 2.0], [-6.0, 4.0, 2.0, 2.0], [4.0, 4.0, 2.0, 2.0], [-1.0, -4.0, 2.0, 5.0], [1.0, -1.0, 3.0, 2.0]],
        // a canister
        Sign::Fuel => &[[-5.0, -4.0, 10.0, 11.0], [-5.0, -7.0, 4.0, 3.0], [1.0, -7.0, 4.0, 2.0]],
        // a triangle with its mark left open
        Sign::Warn => &[[-1.0, -7.0, 2.0, 2.0], [-3.0, -5.0, 2.0, 4.0], [1.0, -5.0, 2.0, 4.0], [-5.0, -1.0, 4.0, 4.0], [1.0, -1.0, 4.0, 4.0], [-7.0, 3.0, 6.0, 2.0], [1.0, 3.0, 6.0, 2.0], [-7.0, 5.0, 14.0, 2.0]],
        // an arrow
        Sign::Do => &[[-6.0, -1.0, 8.0, 2.0], [1.0, -5.0, 2.0, 10.0], [3.0, -3.0, 2.0, 6.0], [5.0, -1.0, 2.0, 2.0]],
        // a pin
        Sign::Spot => &[[-3.0, -7.0, 6.0, 2.0], [-5.0, -5.0, 3.0, 5.0], [2.0, -5.0, 3.0, 5.0], [-3.0, 0.0, 6.0, 2.0], [-1.0, 2.0, 2.0, 5.0]],
        // a head and shoulders
        Sign::Ape => &[[-3.0, -7.0, 6.0, 6.0], [-6.0, 1.0, 12.0, 6.0]],
    };
    for b in bars {
        p.rect(x + b[0], y + b[1], b[2], b[3], c, 0);
    }
}

/// `s` drawn as `sh` lays it out: `on` whether a key is the one in force, `ore` an ore's colour, `pic` draws a world's picture at a place.
pub(crate) fn draw(p: &mut Paint, s: &Shown, sh: &Sheet, pointer: (f32, f32), on: impl Fn(Button) -> bool, ore: impl Fn(usize) -> [f32; 3], pic: impl Fn(&mut Paint, usize, f32, f32, f32)) {
    hud::glass(p, sh.list[0], sh.list[1], sh.list[2], sh.list[3]);
    if let Some(c) = sh.card.filter(|_| s.panel.is_none()) {
        hud::glass(p, c[0], c[1], c[2], c[3]);
    }
    for k in sh.keys.iter().filter(|k| !matches!(k.what, Button::Panel(_))) {
        let (b, lit, now) = (k.at, within(k.at, pointer), on(k.what));
        let ty = b[1] + ((b[3] - 7.0 * PX) / 2.0).round();
        if let Button::Go(pick) = k.what {
            let Some(r) = s.rows.iter().find(|r| r.pick == pick) else { continue };
            if now || lit {
                p.rect(b[0], b[1], b[2], b[3], [CYAN[0], CYAN[1], CYAN[2], if now { 0.28 } else { 0.14 }], 0);
            }
            let mut x = b[0] + 8.0 + 16.0 * r.depth as f32;
            if let Some((c, kind)) = r.icon {
                hud::icon(p, x + 7.0, b[1] + b[3] / 2.0, 7.0, kind, [c[0], c[1], c[2], 1.0]);
                x += 22.0;
            }
            let end = b[0] + b[2] - 8.0 - hud::text_width(&r.note.0);
            let name = clip(&r.name, end - x - 8.0);
            match r.tint {
                Some(c) => p.text_plain(x, ty, &name, c),
                None => p.text(x, ty, &name, if r.icon.is_none() { WHITE } else { [0.86, 0.9, 0.95, 1.0] }),
            }
            p.text(end, ty, &r.note.0, r.note.1);
            continue;
        }
        let tint = match k.what {
            Button::Here => Some((GOLD, 3)),
            Button::Act(Act::Fly(_) | Act::Land | Act::Now | Act::Look) => Some((GREEN, 0)),
            Button::Act(Act::Edit | Act::Mark) => Some((GREEN, 1)),
            Button::Act(Act::Delete | Act::Stop) => Some((RED, usize::MAX)),
            _ => None,
        };
        // (a key in force or under the pointer is filled, the rest dark: `hud::button`'s, with a mark in a colour of its own)
        let ink = if lit || now { [0.01, 0.06, 0.12, 1.0] } else { WHITE };
        hud::button(p, b, "", None, lit || now, false);
        let mut x = b[0] + 14.0;
        if let Some((c, kind)) = tint {
            let (c, y) = (if lit { ink } else { c }, b[1] + b[3] / 2.0);
            if kind == usize::MAX { p.rect(x, y - 3.0, 18.0, 6.0, c, 0) } else { hud::icon(p, x + 9.0, y, 9.0, kind, c) }
            x += 28.0;
        }
        if let Button::Ore(o) = k.what {
            let c = ore(o);
            p.rect(x - 1.0, b[1] + 8.0, 14.0, 14.0, [0.0, 0.0, 0.0, 1.0], 0);
            p.rect(x, b[1] + 9.0, 12.0, 12.0, [c[0], c[1], c[2], 1.0], 0);
            x += 20.0;
        }
        if lit || now { p.text_flat(x, ty, &k.words, ink, PX) } else { p.text(x, ty, &k.words, ink) }
    }
    // (there is more of the list over or under what is shown)
    let more = [(sh.rows.start > 0, sh.list[1] - 1.0), (sh.rows.end < s.rows.len(), sh.list[1] + sh.list[3] - 3.0)];
    for (_, y) in more.into_iter().filter(|m| m.0) {
        p.rect(sh.list[0] + sh.list[2] / 2.0 - 24.0, y, 48.0, 4.0, CYAN, 0);
    }
    if let (Some(c), Some(b)) = (&s.card, sh.card) {
        p.text(b[0] + 14.0, b[1] + 14.0, &clip(&c.title, b[2] - 28.0), CYAN);
        for (l, inset, y) in &sh.lines {
            sign(p, l.sign, b[0] + 21.0, *y + 7.0, l.ink);
            p.text(b[0] + 14.0 + inset, *y, &l.text, l.ink);
        }
        if let (Some(k), Some((x, y, px))) = (c.pic, sh.pic) {
            pic(p, k, x, y, px);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pick: Pick, name: &str, note: &str, depth: usize, icon: bool) -> Row {
        Row { pick, name: name.into(), tint: None, note: (note.into(), GREY), icon: icon.then_some(([1.0; 3], 0)), depth, at: None }
    }

    /// A page as full as it gets: every world with the longest the server says of one, and thirty places on the first.
    /// As much as a card of a world ever says.
    const LINES: [&str; 5] = ["15 min, one stop", "One way: bring 24 canisters to return", "Fills up at the station on the way", "No ground to land on", "Deadly air: wear a suit"];

    fn full(view: View, card: bool, lw: f32, lh: f32) -> Shown {
        let mut rows = vec![row(Pick::World(0), "Terra (3)", "You are here", 0, false)];
        rows.extend((0..30).map(|k| row(Pick::Waypoint(k), "a waypoint with quite a long name to it", "12.3 km", 1, true)));
        rows.extend((1..7).map(|k| row(Pick::World(k), "Callisto", "No fuel at station", 1, false)));
        let card = card.then(|| Card { title: "Mercury".into(), lines: LINES.map(|t| line(Sign::Fuel, t, WHITE)).to_vec(), acts: vec![(Act::Fly(6), "Fly here".into()), (Act::Mark, "Make a waypoint".into())], pic: Some(1) });
        let panel = (view == View::Factory).then(|| {
            let o = crate::factory::tests::many(5, 12);
            let l = crate::factory::layout(crate::factory::frame(lw, lh), Some(&o), &Default::default());
            (l.frame, l.keys(Some(&o)).into_iter().map(|k| k.1).collect())
        });
        let ores = if view == View::Ore { ["copper", "iron", "tin", "lead", "gold", "uranium"].map(String::from).to_vec() } else { vec![] };
        Shown { views: View::ALL.to_vec(), view, ores, rows, scroll: 0, card, panel, foot: if view.modes()[0].picture() == Mode::Terrain { 0.0 } else { 210.0 }, alarms: 99 }
    }

    /// The developer, of a card that told a trip in three sentences: "too much text keep it concise".
    #[test]
    fn a_trip_is_told_in_short_lines_and_nothing_is_said_twice() {
        let way = |can, short: &str, say: &str| Way { to: 1, can, back: !say.starts_with("One way"), short: short.into(), say: say.into() };
        assert_eq!(trip(&way(Can::Go, "5 min", "")), [line(Sign::Time, "5 min", GREEN)]);
        assert_eq!(trip(&way(Can::Go, "5 min", "One way: bring 24 canisters to return."))[1], line(Sign::Fuel, "One way: bring 24 canisters to return", YELLOW));
        // (no way back is said even where the server speaks of something else)
        let giant = Way { back: false, ..way(Can::Go, "40 min", "Too big to land: it circles.") };
        assert_eq!(trip(&giant).last(), Some(&line(Sign::Fuel, "One way: no fuel to return", YELLOW)));
        let no = trip(&way(Can::No, "Too little fuel", "Fuel for 60 % of the way.\nFill the tanks."));
        assert_eq!(no.iter().map(|l| (l.sign, l.text.as_str())).collect::<Vec<_>>(), [(Sign::Warn, "Too little fuel"), (Sign::Do, "Fuel for 60 % of the way"), (Sign::Do, "Fill the tanks")]);
        // (what is no trip stands on the key alone, and a line has the sign of what it says)
        let aboard = way(Can::Go, "Step inside", "The yellow hatch brings you back.");
        assert_eq!((trip(&aboard), go(&aboard)), (vec![line(Sign::Do, "The yellow hatch brings you back", WHITE)], "Step inside"));
        let land = way(Can::Go, "Land here", "");
        assert_eq!((trip(&land), go(&land)), (Vec::new(), "Land here"));
        let gas = way(Can::Go, "30 min", "Circles only: no ground.");
        assert_eq!((trip(&gas)[1].sign, ground(&trip(&gas)[1].text), go(&gas)), (Sign::Warn, true, "Fly here"));
        assert!(LINES.iter().all(|l| l.len() <= BRIEF));
        for p in engine::orbit::PAYLOADS.iter() {
            assert!(p.brief.len() <= BRIEF, "{}", p.name);
        }
    }

    /// The developer, 2026-12-25: worlds greyed out "if its too far or yellow if its one way".
    #[test]
    fn a_world_out_of_reach_is_grey_and_one_without_a_way_back_yellow() {
        let way = |can, back| Way { to: 1, can, back, short: "5 min".into(), say: String::new() };
        assert_eq!(tints(&way(Can::No, true)), (DIM, DIM));
        assert_eq!(tints(&way(Can::Go, false)), (YELLOW, YELLOW));
        assert_eq!((tints(&way(Can::Go, true)), tints(&way(Can::Here, true))), ((WHITE, GREEN), (WHITE, GREY)));
        // (over the world's own colour, which its name has anywhere else)
        let inks = |tint| {
            let mut p = Paint::new(1920.0, 1080.0);
            let rows = vec![Row { tint, ..row(Pick::World(5), "Venus", "", 0, false) }];
            let s = Shown { views: View::ALL.to_vec(), view: View::Travel, ores: vec![], rows, scroll: 0, card: None, panel: None, foot: 0.0, alarms: 0 };
            draw(&mut p, &s, &sheet(&s, 1920.0, 1080.0), (0.0, 0.0), |_| false, |_| [0.0; 3], |_, _, _, _, _| {});
            p.out.iter().filter(|r| r.colour == DIM).count()
        };
        assert_eq!((inks(Some(DIM)), inks(None)), (5, 0));
    }

    /// The developer, 2026-12-24: Pluto is "Our favourite DWARF planet", and only Pluto.
    #[test]
    fn plutos_card_says_what_it_is() {
        let said: Vec<_> = engine::bodies::BODIES.iter().filter_map(|r| Some((r.name.as_str(), saying(r)?.text))).collect();
        assert_eq!(said, [("Pluto", "Our favourite DWARF planet".to_string())]);
        assert!(said.iter().all(|s| s.1.len() <= BRIEF));
    }

    /// Each world's card tells what is its own, in at most three short lines, true to its row.
    #[test]
    fn a_worlds_card_tells_what_it_is_like() {
        let w = engine::world::World::new(12288, 3328, 1);
        let all: Vec<(String, Vec<String>)> = (0..w.bodies.len()).map(|b| (w.bodies[b].name.clone(), nature(&w, b).into_iter().map(|l| l.text).collect())).collect();
        for (name, lines) in &all {
            println!("{name}: {lines:?}");
            assert!(lines.len() <= 3 && lines.iter().all(|l| l.len() <= BRIEF), "{name}: {lines:?}");
        }
        let of = |n: &str| all.iter().find(|a| a.0 == n).unwrap().1.join("; ");
        assert!(of("Venus").contains("west") && of("Uranus").contains("side") && of("Hyperion").contains("Tumbles") && of("Mars").starts_with("A day lasts 25 hours"));
        assert!(of("Jupiter").contains("10 hours") && of("Jupiter").contains("Auroras") && of("Luna").contains("quakes") && of("Pluto").contains("haze"));
        assert!(all[0].1.is_empty(), "home needs none");
        let storms: Vec<String> = (0..w.bodies.len()).filter_map(|b| Some(format!("{}: {}", w.bodies[b].name, weather(&w, b)?.text))).collect();
        assert!(matches!(&storms[..], [m, v] if m.starts_with("Mars: Dust storm") && v.starts_with("Venus: Acid rain")), "{storms:?}");
    }

    #[test]
    fn every_mode_is_in_one_view_and_every_view_has_a_picture() {
        for m in Mode::ALL {
            assert!(View::of(m).modes().contains(&m), "{m:?}");
        }
        assert_eq!((View::of(Mode::Terrain), View::of(Mode::Rock), View::of(Mode::Rain), View::of(Mode::Factory)), (View::Land, View::Ore, View::Weather, View::Factory));
        assert!(View::ALL.iter().all(|v| !v.modes().is_empty()));
    }

    /// At every size of the window every key and word is on the page, no key over another, the card's keys on the card, and all of what the
    /// server says of a trip is read.
    #[test]
    fn the_page_fits_every_window() {
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            for (view, card) in View::ALL.into_iter().flat_map(|v| [(v, false), (v, v != View::Factory)]) {
                let s = full(view, card, w, h);
                let sh = sheet(&s, w, h);
                let at = format!("{view:?} on {w} x {h}");
                for (k, a) in sh.keys.iter().enumerate() {
                    let b = a.at;
                    assert!(b[0] >= 0.0 && b[1] >= 0.0 && b[0] + b[2] <= w && b[1] + b[3] <= h, "{at}: {a:?}");
                    for o in &sh.keys[..k] {
                        let o = o.at;
                        assert!(o[0] + o[2] <= b[0] || b[0] + b[2] <= o[0] || o[1] + o[3] <= b[1] || b[1] + b[3] <= o[1], "{at}: {a:?} over {o:?}");
                    }
                    let words = hud::text_width(&a.words) + if matches!(a.what, Button::Act(_) | Button::Here) { 56.0 } else { 0.0 };
                    assert!(matches!(a.what, Button::Go(_)) || words <= b[2], "{at}: {a:?}");
                }
                if card {
                    let c = sh.card.unwrap();
                    assert!(c[1] + c[3] <= h - FOOT + 0.1, "{at}: the card ends at {}", c[1] + c[3]);
                    // (over a legend a card may have to leave words out, and says so)
                    assert!(sh.lines.last().unwrap().0.text.ends_with(if sh.cut { ".." } else { "suit" }) && (!sh.cut || s.foot > 0.0), "{at}: {:?}", sh.lines.last());
                    assert!(sh.keys.iter().filter(|k| matches!(k.what, Button::Act(_))).all(|k| within(c, (k.at[0], k.at[1])) && k.at[1] + k.at[3] <= c[1] + c[3]));
                }
                let mut p = Paint::new(w, h);
                draw(&mut p, &s, &sh, (0.0, 0.0), |_| false, |_| [1.0; 3], |_, _, _, _, _| {});
                assert!(p.out.iter().all(|r| r.xy.iter().all(|c| (-1.001..=1.001).contains(c))), "{at}");
            }
        }
    }

    /// A long list scrolls to its last row and no further, and a key says which row it is.
    #[test]
    fn a_long_list_scrolls_to_its_end() {
        let mut s = full(View::Land, false, 1920.0, 1080.0);
        let n = s.rows.len();
        assert!(sheet(&s, 1024.0, 600.0).rows.len() < n);
        s.scroll = 9999;
        let sh = sheet(&s, 1024.0, 600.0);
        assert_eq!(sh.rows.end, n);
        let last = sh.keys.iter().rfind(|k| matches!(k.what, Button::Go(_))).unwrap();
        assert_eq!(last.what, Button::Go(Pick::World(6)));
        assert!(sh.on_list((last.at[0] + 1.0, last.at[1] + 1.0)) && sh.covers((20.0, 70.0)) && !sh.covers((512.0, 300.0)));
    }

    #[test]
    fn long_names_are_cut() {
        assert_eq!((clip("Luna", 48.0), clip("Mercury", 48.0), clip("x", 0.0)), ("Luna".to_string(), "Me..".to_string(), "..".to_string()));
    }
}
