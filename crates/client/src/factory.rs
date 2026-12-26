//! The map's Factory view (ADR 0592, `engine::factory`; P, or its key along the map's top): beside the globe, how many machines work, which stand still and why, and
//! what is made and used a minute; on it, the machines that stand still. A click on a row shows its nearest machine and marks it in the world, one on an
//! item what was made and used of it over time.
use crate::hud::{self, Paint};
use crate::menu::Menu;
use crate::nav::{self, Waypoint};
use crate::places::View;
use crate::{globe, App};
use engine::blocks::BLOCKS;
use engine::factory::{Overview, Part, Power, Rate, Stuck, Why, PARTS};
use engine::items::{Stack, ITEMS};
use engine::lineup;
use engine::net::ToServer;
use engine::needs::Need;
use engine::notice::{Notice, Tone};
use engine::output::{Graph, POINTS, POWER};
use engine::world::Block;

/// The panel's width, its place from the right and the top, and a row's height in its two lists.
pub(crate) const W: f32 = 470.0;
const SIDE: f32 = 24.0;
const TOP: f32 = 60.0;
const FOOT: f32 = 44.0;
const HEAD: f32 = 74.0;
const TITLE: f32 = 34.0;
const ROW: f32 = 42.0;
/// Rows shown at most of the machines that stand still, and on an item's page; the wheel goes through the rest.
const STUCK: usize = 5;
const OF_ITEM: usize = 3;
/// Rows on the page of the power: what takes the most, and at most `DARK` of them of what has none.
const OF_POWER: usize = 5;
const DARK: usize = 2;
/// The height of a key on an item's page.
const KEY: f32 = 30.0;
/// The width of a plan's key that lays a row's machines out.
const LAY: f32 = 92.0;
/// The keys of the graph's spans (`engine::output::SPANS`), and where each begins.
const SPANS: [&str; 3] = ["10 min", "1 hour", "10 hours"];
/// Between the graph and what stands under it.
const UNDER: f32 = 8.0;
const GOOD: [f32; 4] = [0.45, 0.93, 0.52, 1.0];
const USED: [f32; 4] = [1.0, 0.72, 0.30, 1.0];
const BAD: [f32; 4] = [1.0, 0.45, 0.38, 1.0];
const INK: [f32; 4] = [0.95, 0.96, 0.98, 1.0];
const DIM: [f32; 4] = [0.70, 0.75, 0.82, 1.0];
/// The mark in the world: `nav::COLOURS`' orange.
const ORANGE: usize = 7;
/// Pixels a metre the map opens and shows a machine at.
const CLOSE: f64 = 2.0;
/// How near one comes to the machine marked in the world before its mark goes, m.
const THERE: f64 = 5.0;

/// The client's part of the overview.
#[derive(Default)]
pub(crate) struct State {
    /// The body and the item asked for, while the view is open, and what the server last told of it.
    asked: Option<(u16, Option<u16>)>,
    pub told: Option<Overview>,
    /// The machine a row was clicked for: marked in the world until one is there.
    pub mark: Option<Waypoint>,
    /// What the panel shows, and of which body.
    page: Page,
    of: Option<u16>,
}

/// What the panel shows: the first rows of its two lists, or one item over one of the `SPANS`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Page {
    stuck: usize,
    rates: usize,
    item: Option<u16>,
    span: usize,
    /// The item's plan is open: the number a minute wished for (`WISHES`; None: one), and its first row.
    plan: bool,
    wish: Option<usize>,
    needs: usize,
    /// Parts of a row the wheel has turned (a trackpad's small steps).
    wheel: f64,
}

/// What a click on the panel does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Key {
    /// Row k of the machines that stand still; of those that use (true) or make the item; the item's page; back from it; its span.
    Stuck(usize),
    Part(bool, usize),
    Item(u16),
    Back,
    Span(usize),
    /// The item's plan opened; fewer (false) or more a minute wished for there.
    Plan,
    Wish(bool),
    /// The machines row k of the plan is short of, laid out as a blueprint in the hand (`engine::lineup`).
    Lay(usize),
}

/// Where the panel's parts lie: rows of the overview's lists by their place in them, and an item's page.
pub(crate) struct Layout {
    pub frame: [f32; 4],
    pub stuck: Vec<(usize, [f32; 4])>,
    pub rates: Vec<(usize, [f32; 4])>,
    /// The way to the power's page, where all that is drawn stands; and that page's rows.
    power: Option<[f32; 4]>,
    users: Vec<(usize, [f32; 4])>,
    item: Option<ItemPage>,
    plan: Option<PlanPage>,
}

/// How many machines so many of an item a minute take (`Overview::needs`).
struct PlanPage {
    item: u16,
    /// How many a minute, by its place in `WISHES`.
    wish: usize,
    back: [f32; 4],
    less: [f32; 4],
    more: [f32; 4],
    rows: Vec<(usize, [f32; 4])>,
    /// Rows whose missing machines can be laid out: how many of them at once, and the key for it.
    lays: Vec<(usize, u32, [f32; 4])>,
}

struct ItemPage {
    item: u16,
    span: usize,
    back: [f32; 4],
    plan: Option<[f32; 4]>,
    spans: [[f32; 4]; SPANS.len()],
    graph: [f32; 4],
    /// Who makes it and who uses it, side by side: whether it uses, its place in its list, and where.
    parts: Vec<(bool, usize, [f32; 4])>,
}

impl Layout {
    /// What there is to click, and where.
    pub(crate) fn keys(&self, o: Option<&Overview>) -> Vec<(Key, [f32; 4])> {
        let rates = o.map_or(&[][..], |o| &o.rates);
        let page = self.item.iter().flat_map(|i| std::iter::once((Key::Back, i.back)).chain(i.plan.map(|r| (Key::Plan, r))).chain(i.spans.iter().enumerate().map(|(k, r)| (Key::Span(k), *r))).chain(i.parts.iter().map(|&(u, k, r)| (Key::Part(u, k), r))));
        let rows = self.stuck.iter().map(|(k, r)| (Key::Stuck(*k), *r)).chain(self.rates.iter().filter_map(|(k, r)| Some((Key::Item(rates.get(*k)?.item), *r))));
        let needs = o.map_or(&[][..], |o| &o.needs);
        let plan = self.plan.iter().flat_map(|p| [(Key::Back, p.back), (Key::Wish(false), p.less), (Key::Wish(true), p.more)].into_iter().chain(p.rows.iter().filter_map(|(k, r)| Some((Key::Item(needs.get(*k)?.item), *r)))).chain(p.lays.iter().map(|l| (Key::Lay(l.0), l.2))));
        page.chain(plan).chain(rows).chain(self.power.map(|r| (Key::Item(POWER), r))).collect()
    }
}

/// The panel's place on a `lw` x `lh` page.
pub(crate) fn frame(lw: f32, lh: f32) -> [f32; 4] {
    [lw - W - SIDE, TOP, W, lh - TOP - FOOT]
}

/// The panel in the rectangle `frame` for `o` at `page`: as many rows as fit, from where the wheel left them.
pub(crate) fn layout(frame: [f32; 4], o: Option<&Overview>, page: &Page) -> Layout {
    let [x, top, w, h] = frame;
    let room = |y: f32| ((top + h - y - 6.0) / ROW).max(0.0) as usize;
    let rows = |y: f32, of: &mut dyn Iterator<Item = usize>| of.enumerate().map(|(n, k)| (k, [x + 8.0, y + ROW * n as f32, w - 16.0, ROW - 4.0])).collect::<Vec<_>>();
    let Some(o) = o.filter(|o| !o.asleep && (o.machines > 0 || !o.rates.is_empty() || o.grid)) else { return Layout { frame, stuck: Vec::new(), rates: Vec::new(), power: None, users: Vec::new(), item: None, plan: None } };
    let dark = |s: &Stuck| matches!(s.why, Why::NoPower | Why::Slow);
    if let Some(item) = page.item.filter(|i| page.plan && *i != POWER) {
        // (what was told of the item before says nothing of this one)
        let n = if o.needs.first().is_some_and(|n| n.item == item) { o.needs.len() } else { 0 };
        let wish = page.wish.unwrap_or_else(|| wish_for(0.0)).min(WISHES.len() - 1);
        let y = top + 96.0;
        let list = y + KEY + 8.0 + TITLE;
        // (the first is what is wished for itself: it is named above the list)
        let from = 1 + page.needs.min(n.saturating_sub(1 + room(list)));
        let mut rows = rows(list, &mut (from..n.min(from + room(list))));
        let short = |k: usize| lineup::holds(&o.needs[k], o.needs[k].count(WISHES[wish]).saturating_sub(o.needs[k].have));
        let mut lays = Vec::new();
        if n > 0 && short(0) > 0 {
            lays.push((0, short(0), [x + w - 12.0 - LAY, top + 48.0, LAY, ROW - 4.0]));
        }
        for (k, r) in &mut rows {
            let some = short(*k);
            if some > 0 {
                r[2] -= LAY + 4.0;
                lays.push((*k, some, [r[0] + r[2] + 4.0, r[1], LAY, r[3]]));
            }
        }
        let plan = PlanPage { item, wish, back: [x + 8.0, top + 8.0, w - 16.0, KEY], less: [x + 12.0, y, 60.0, KEY], more: [x + w - 72.0, y, 60.0, KEY], rows, lays };
        return Layout { frame, stuck: Vec::new(), rates: Vec::new(), power: None, users: Vec::new(), item: None, plan: Some(plan) };
    }
    if let Some(item) = page.item {
        // (the graph has what its rows under it leave)
        // (what was told of the item before says nothing of this one)
        let told = o.graph.as_ref().is_some_and(|g| g.item == item);
        let who = if item == POWER { 0.0 } else { TITLE + ROW * PARTS as f32 };
        let (y, foot) = (top + 152.0, UNDER + TITLE + who + ROW * if item == POWER { OF_POWER } else { OF_ITEM } as f32 + 6.0);
        let each = (w - 24.0) / SPANS.len() as f32;
        let graph = [x + 12.0, y + KEY + 8.0, w - 24.0, (top + h - y - KEY - 8.0 - foot).max(60.0)];
        let of = graph[1] + graph[3] + UNDER + TITLE + who;
        let half = (w - 24.0) / 2.0;
        let part = |used: bool, n: usize| (0..n.min(PARTS)).map(move |k| (used, k, [x + 8.0 + if used { half + 8.0 } else { 0.0 }, graph[1] + graph[3] + UNDER + TITLE + ROW * k as f32, half, ROW - 4.0]));
        let parts = if !told || item == POWER { Vec::new() } else { part(false, o.parts.made.len()).chain(part(true, o.parts.used.len())).collect() };
        let (about, users): (Vec<usize>, usize) = if item == POWER {
            let about: Vec<usize> = o.stuck.iter().enumerate().filter(|(_, s)| dark(s)).map(|(k, _)| k).take(DARK).collect();
            let users = o.power.as_ref().map_or(0, |p| p.users.len()).min(OF_POWER.min(room(of)).saturating_sub(about.len()));
            (about, users)
        } else {
            (o.stuck.iter().enumerate().filter(|(_, s)| s.item == item).map(|(k, _)| k).take(OF_ITEM.min(room(of))).collect(), 0)
        };
        let page = ItemPage { item, span: page.span.min(SPANS.len() - 1), back: [x + 8.0, top + 8.0, if item == POWER { w - 16.0 } else { (w - 20.0) / 2.0 }, KEY], plan: (item != POWER).then_some([x + 12.0 + (w - 20.0) / 2.0, top + 8.0, (w - 20.0) / 2.0, KEY]), spans: std::array::from_fn(|k| [x + 12.0 + each * k as f32, y, each - 4.0, KEY]), graph, parts };
        let under = of + ROW * if item == POWER { users.max(1) } else { 0 } as f32;
        return Layout { frame, stuck: rows(under, &mut about.into_iter()), rates: Vec::new(), power: None, users: rows(of, &mut (0..users)), item: Some(page), plan: None };
    }
    let list = |n: usize, most: usize, from: usize| {
        let from = from.min(n.saturating_sub(most));
        from..n.min(from + most)
    };
    let at = top + HEAD + TITLE;
    let stuck = rows(at, &mut list(o.stuck.len(), STUCK, page.stuck));
    let y = at + ROW * stuck.len().max(1) as f32 + TITLE;
    let wide = hud::text_width(&hud::watts(o.drawn)) + 20.0;
    let power = (o.grid || o.stuck.iter().any(dark)).then_some([x + w - 8.0 - wide, top + 8.0, wide, KEY]);
    Layout { frame, stuck, rates: rows(y, &mut list(o.rates.len(), room(y), page.rates)), power, users: Vec::new(), item: None, plan: None }
}

/// The numbers a minute one can wish for.
const WISHES: [f32; 19] = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 30.0, 60.0, 120.0, 180.0, 240.0, 480.0, 960.0, 2000.0, 4000.0, 8000.0, 16000.0];

/// The wish a plan opens at where `made` are made a minute: the next number up; with none made, one a minute.
fn wish_for(made: f32) -> usize {
    let made = if made > 0.0 { made } else { 1.0 };
    WISHES.iter().position(|w| *w >= made).unwrap_or(WISHES.len() - 1)
}

/// What a row of a plan says for `rate` a minute: how much of what, and no word of the machines (the developer, 2026-12-26: "dont say the machine u need just
/// materials u need").
fn need(n: &Need, rate: f32) -> String {
    format!("{} {}", count(n.items * rate), ITEMS.name(n.item))
}

/// What the chests of `t`, laid out, are to be filled with: each has the name of its one thing, or all of a machine's many go in.
fn brought(t: &lineup::Tree) -> String {
    let ins: Vec<_> = t.brought().into_iter().map(|i| ITEMS.name(i)).collect();
    match &ins[..] {
        [a] => format!("Fill its chest with {a}"),
        [_, _] => NAMED.into(),
        _ if !t.from.is_empty() => NAMED.into(),
        [a, b, more @ ..] => format!("Each chest takes {a}, {b} and {} more", more.len()),
        [] => String::new(),
    }
}

const NAMED: &str = "Each chest has the name of what goes in it";

/// Which of a list's `n` rows are seen, as a bar at the right of them; none when all are.
fn bar(p: &mut Paint, rows: &[(usize, [f32; 4])], n: usize) {
    let (Some((from, a)), Some((_, b))) = (rows.first(), rows.last()) else { return };
    if rows.len() < n {
        let (x, h) = (a[0] + a[2] + 2.0, b[1] + b[3] - a[1]);
        p.rect(x, a[1], 3.0, h, [1.0, 1.0, 1.0, 0.10], 0);
        p.rect(x, a[1] + h * *from as f32 / n as f32, 3.0, h * rows.len() as f32 / n as f32, [1.0, 1.0, 1.0, 0.55], 0);
    }
}

/// Beside the title of what is held up: all that make it work, and it is not enough.
const FEW: &str = "Too few make it: build more";

/// What a machine that stands still says of itself.
pub(crate) fn why(s: &Stuck) -> String {
    let item = (s.item != 0).then(|| ITEMS.name(s.item));
    match (s.why, item) {
        (Why::NoPower, _) => "no power".into(),
        (Why::Slow, _) => "slow: too little power".into(),
        (Why::NoShaft, _) => "no shaft or power".into(),
        // (only one looked at says these)
        (Why::NoTurn | Why::NoMould | Why::More | Why::Wrong | Why::Part | Why::NoAir | Why::NoEnd | Why::NoSteam | Why::Heavy | Why::NoStream | Why::NoIntake | Why::NoCrucible | Why::Hotter | Why::Misplaced | Why::NoRotor | Why::Calm | Why::Windless | Why::Furled | Why::NoField | Why::Roofed | Why::NoBeam | Why::Below | Why::NoBore | Why::CoolRock | Why::Bored, _) => s.why.needs(item).to_lowercase(),
        (Why::NoWater, _) => "out of water".into(),
        (Why::Cold, _) => "fire too cold for it".into(),
        (Why::NoFuel, _) => "out of fuel".into(),
        (Why::NotLit, _) => "needs lighting".into(),
        (Why::NoInput, Some(i)) => format!("waits for {i}"),
        (Why::NoInput, None) => "nothing to work on".into(),
        (Why::Full, Some(i)) => format!("full of {i}"),
        (Why::Full, None) => "full".into(),
        (Why::Held, _) => "told to wait by a switch".into(),
        (Why::NoRecipe, _) => "no recipe chosen".into(),
        (Why::Hot, _) => "too hot: cool it".into(),
        (Why::NoVacuum, _) => "waits for its vacuum".into(),
        (Why::WrongAir, _) => "cannot work this air".into(),
        (Why::NoSun, _) => "too little sun".into(),
        (Why::Eaten, _) => "stopped by acid: use a steel plate".into(),
        (Why::Jammed, _) => "jammed by dust: needs a roof".into(),
        (Why::Dusty, _) => "slow: dust in its air".into(),
        (Why::NoMethane, _) => "needs a methane lake beside it".into(),
        (Why::NoGeyser, _) => "must stand on a geyser".into(),
        (Why::NoVent, _) => "must stand by a hot vent".into(),
        (Why::Done, _) => "nothing left to dig".into(),
    }
}

/// The machines of a row by name: "3 x crusher", one alone without its number, several kinds as machines.
pub(crate) fn who(s: &Stuck) -> String {
    let name = if s.machine == 0 { "machines" } else { BLOCKS.get(s.machine).map_or("machine", |d| d.name.as_str()) };
    if s.n == 1 { name.to_string() } else if s.machine == 0 { format!("{} {name}", s.n) } else { format!("{} x {name}", s.n) }
}

/// How many others a row holds up, in the words that fit in `room`; with none too: the reason itself says more.
fn holds(s: &Stuck, room: f32) -> String {
    let said = [format!("holds up {}", s.holds), format!("{} wait", s.holds)];
    said.into_iter().filter(|_| s.holds > 0).find(|t| hud::text_width(t) <= room).unwrap_or_default()
}

/// A count a minute in few digits: 0.4, 12, 1.2k, 3.4M.
pub(crate) fn count(v: f32) -> String {
    match v {
        v if v <= 0.0 => "-".into(),
        v if v < 0.05 => "<0.1".into(),
        v if v < 9.95 => format!("{v:.1}").trim_end_matches(".0").to_string(),
        v if v < 999.5 => format!("{v:.0}"),
        v if v < 99_950.0 => format!("{:.1}k", v / 1000.0),
        v if v < 999_500.0 => format!("{:.0}k", v / 1000.0),
        v => format!("{:.1}M", v / 1e6),
    }
}

/// All there ever was of a thing: whole, its thousands apart (12 345 678), from a hundred million on in millions.
fn all_of(n: u64) -> String {
    if n >= 100_000_000 {
        return format!("{} M", n / 1_000_000);
    }
    let s = n.to_string();
    let mut out = String::new();
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// An item made here that runs short: more of it goes than comes.
pub(crate) fn short(r: &Rate) -> bool {
    r.made > 0.0 && r.used > r.made * 1.1
}

fn fit(s: &str, w: f32, px: f32) -> String {
    let cols = (w / (hud::ADV * px)).floor().max(0.0) as usize;
    if s.chars().count() <= cols { s.to_string() } else { s.chars().take(cols.saturating_sub(2)).chain("..".chars()).collect() }
}

/// The number at the top of a graph of `item`: so many a minute, or W of its kJ a minute.
fn top_of(item: u16, a_minute: f32) -> String {
    if item == POWER { hud::watts(a_minute * 1000.0 / 60.0) } else { format!("{} a minute", count(a_minute)) }
}

/// What the stores hold, in two parts of 12 letters at most: how much, and how long it lasts or takes at the pace of now.
fn stored(p: &Power) -> (String, String) {
    let span = |s: f32| match s / 3600.0 {
        h if h < 1.0 => format!("{} min", (s / 60.0).ceil() as u32),
        h if h < 99.5 => format!("{h:.1} h"),
        _ => ">99 h".into(),
    };
    let rest = match p.charging {
        _ if p.capacity <= 0.0 => return ("-".into(), "no batteries".into()),
        c if c < -1.0 && p.stored > 0.0 => format!("{} left", span(p.stored / -c)),
        c if c > 1.0 && p.stored < p.capacity * 0.995 => format!("full: {}", span((p.capacity - p.stored) / c)),
        _ => format!("stored, {:.0}%", 100.0 * p.stored / p.capacity),
    };
    (hud::joules(p.stored), rest)
}

/// The graph of `g` over span `k` in `r`: what was made as columns, what was used as a line over them.
fn graph(p: &mut Paint, r: [f32; 4], g: &Graph, k: usize) {
    let [x, y, w, h] = r;
    let a_minute = |n: u32| n as f32 * 60.0 / engine::output::SPANS[k] as f32;
    let v = &g.spans[k];
    let most = v.iter().map(|m| a_minute(m.0.max(m.1))).fold(0.0, f32::max);
    p.rect(x, y, w, h, [0.0, 0.0, 0.0, 0.35], 0);
    if most <= 0.0 {
        let s = "Nothing in this time.";
        return p.text_px(x + (w - hud::text_width(s)) / 2.0, y + h / 2.0 - 8.0, s, DIM, hud::PX);
    }
    // (the top of the graph is left free for its number)
    let (base, up) = (y + h - 1.0, h - 28.0);
    for f in [0.5, 1.0] {
        p.rect(x, base - up * f, w, 1.0, [1.0, 1.0, 1.0, 0.12], 0);
    }
    let each = w / POINTS as f32;
    let at = |n: u32| (base - up * a_minute(n) / most).round();
    let edge = |n: usize| (x + each * n as f32).round();
    let mut was: Option<f32> = None;
    for (n, m) in v.iter().enumerate() {
        let (x0, x1) = (edge(n), edge(n + 1));
        if m.0 > 0 {
            let top = at(m.0);
            p.rect(x0, top, x1 - x0, base - top, [GOOD[0], GOOD[1], GOOD[2], 0.35], 0);
            p.rect(x0, top, x1 - x0, 2.0, GOOD, 0);
        }
        if m.1 > 0 || was.is_some_and(|w| w < base) {
            let top = at(m.1);
            if let Some(w) = was.filter(|w| (w - top).abs() > 2.0) {
                p.rect(x0, w.min(top), 2.0, (w - top).abs() + 2.0, USED, 0);
            }
            p.rect(x0, top - if top >= base { 1.0 } else { 0.0 }, x1 - x0, 2.0, USED, 0);
        }
        was = Some(at(m.1));
    }
    p.text_px(x + 6.0, y + 4.0, &top_of(g.item, most), DIM, hud::PX);
}

fn slot(p: &mut Paint, r: &[f32; 4]) {
    p.rect(r[0] + 2.0, r[1] + 2.0, 34.0, 34.0, [0.0, 0.0, 0.0, 0.35], 0);
}

/// The rows of the machines that stand still.
fn stuck_rows(p: &mut Paint, l: &Layout, o: &Overview, far: &dyn Fn(&Stuck) -> Option<f64>, lit: Option<Key>, look: &mut dyn FnMut(&mut Paint, u16, f32, f32, f32)) {
    let px = hud::PX;
    for (k, r) in &l.stuck {
        let s = &o.stuck[*k];
        p.rect(r[0], r[1], r[2], r[3], if lit == Some(Key::Stuck(*k)) { [0.30, 0.17, 0.14, 1.0] } else { [0.17, 0.10, 0.10, 0.9] }, 0);
        // (one that only waits on another row starts again by itself)
        let ink = if s.held { USED } else { BAD };
        p.rect(r[0], r[1], 2.0, r[3], ink, 0);
        slot(p, r);
        if s.machine != 0 {
            look(p, s.machine, r[0] + 3.0, r[1] + 3.0, 32.0);
        } else {
            hud::icon(p, r[0] + 19.0, r[1] + 19.0, 11.0, 1, BAD);
        }
        let away = far(s).map_or(String::new(), nav::far_text);
        let room = r[2] - 44.0 - hud::text_width(&away) - 16.0;
        p.text_px(r[0] + 44.0, r[1] + 2.0, &fit(&who(s), room, px), INK, px);
        let (why, room) = (why(s), r[2] - 52.0);
        let holds = holds(s, room - hud::text_width(&why) - 16.0);
        let kept = if holds.is_empty() { room } else { room - hud::text_width(&holds) - 16.0 };
        p.text_px(r[0] + 44.0, r[1] + 20.0, &fit(&why, kept, px), ink, px);
        p.text_px(r[0] + r[2] - 8.0 - hud::text_width(&holds), r[1] + 20.0, &holds, INK, px);
        p.text_px(r[0] + r[2] - 8.0 - hud::text_width(&away), r[1] + 2.0, &away, DIM, px);
    }
}

/// The panel: `o` None until the server has told; `far` how far each stuck row's nearest machine is; `lit` the key under the pointer.
pub(crate) fn draw(p: &mut Paint, l: &Layout, name: &str, o: Option<&Overview>, far: &dyn Fn(&Stuck) -> Option<f64>, lit: Option<Key>, look: &mut dyn FnMut(&mut Paint, u16, f32, f32, f32)) {
    let [x, y, w, h] = l.frame;
    let px = hud::PX;
    let right = |p: &mut Paint, x1: f32, y: f32, s: &str, c: [f32; 4]| p.text_px(x1 - hud::text_width(s), y, s, c, px);
    let title = |p: &mut Paint, y: f32, s: &str| {
        p.text_px(x + 12.0, y + 9.0, s, hud::CYAN, px);
        p.rect(x + 12.0, y + TITLE - 6.0, w - 24.0, 1.0, [hud::CYAN[0], hud::CYAN[1], hud::CYAN[2], 0.3], 0);
    };
    p.rect(x, y, w, h, [0.05, 0.07, 0.10, 0.94], 0);
    let Some(o) = o else { return p.text_px(x + 12.0, y + 14.0, "Looking the machines over...", DIM, px) };
    if o.asleep {
        p.text_px(x + 12.0, y + 14.0, &fit(&format!("{name} stands still"), w - 24.0, px * 1.5), INK, px * 1.5);
        return p.text_px(x + 12.0, y + 44.0, "Visit once and its machines start.", DIM, px);
    }
    if o.machines == 0 && o.rates.is_empty() && !o.grid {
        p.text_px(x + 12.0, y + 14.0, &fit(&format!("No machines on {name}"), w - 24.0, px * 1.5), INK, px * 1.5);
        return p.text_px(x + 12.0, y + 44.0, "What you build is counted here.", DIM, px);
    }
    let key = |p: &mut Paint, k: Key, r: [f32; 4], s: &str, on: bool| {
        p.rect(r[0], r[1], r[2], r[3], if on { [0.16, 0.34, 0.46, 1.0] } else if lit == Some(k) { [0.20, 0.25, 0.32, 1.0] } else { [0.12, 0.15, 0.20, 1.0] }, 0);
        p.text_px((r[0] + (r[2] - hud::text_width(s)) / 2.0).round(), r[1] + 7.0, s, INK, px);
    };
    if let Some(i) = &l.plan {
        let rate = WISHES[i.wish];
        key(p, Key::Back, i.back, &fit(&format!("Back to {}", ITEMS.name(i.item)), i.back[2] - 16.0, px), false);
        p.rect(x + 12.0, y + 46.0, 40.0, 40.0, [0.0, 0.0, 0.0, 0.35], 0);
        look(p, i.item, x + 16.0, y + 50.0, 32.0);
        let own = if i.lays.first().is_some_and(|l| l.0 == 0) { LAY + 8.0 } else { 0.0 };
        p.text_px(x + 62.0, y + 56.0, &fit(ITEMS.name(i.item), w - 74.0 - own, px * 1.5), INK, px * 1.5);
        key(p, Key::Wish(false), i.less, "-", false);
        key(p, Key::Wish(true), i.more, "+", false);
        let s = format!("{} a minute", count(rate));
        p.text_px((x + (w - hud::text_width(&s) * 1.5) / 2.0).round(), i.less[1] + 3.0, &s, GOOD, px * 1.5);
        let y = i.less[1] + KEY + 8.0;
        title(p, y, "MATERIALS A MINUTE");
        if i.rows.is_empty() {
            p.text_px(x + 12.0, y + TITLE + 10.0, if o.needs.first().is_some_and(|n| n.item == i.item) { "Nothing: it is dug or brought." } else { "Working it out..." }, DIM, px);
        }
        bar(p, &i.rows.iter().map(|r| (r.0 - 1, r.1)).collect::<Vec<_>>(), o.needs.len().saturating_sub(1));
        for (k, r) in &i.rows {
            let n = &o.needs[*k];
            if lit == Some(Key::Item(n.item)) {
                p.rect(r[0], r[1], r[2], r[3], [0.16, 0.20, 0.27, 1.0], 0);
            }
            slot(p, r);
            look(p, n.item, r[0] + 3.0, r[1] + 3.0, 32.0);
            p.text_px(r[0] + 44.0, r[1] + 11.0, &fit(&need(n, rate), r[2] - 52.0, px), INK, px);
        }
        for (k, _, r) in &i.lays {
            key(p, Key::Lay(*k), *r, "", false);
            p.text_px((r[0] + (r[2] - hud::text_width("Lay out")) / 2.0).round(), r[1] + 11.0, "Lay out", INK, px);
        }
        return;
    }
    if let Some(i) = &l.item {
        let g = o.graph.as_ref().filter(|g| g.item == i.item);
        let r = o.rates.iter().find(|r| r.item == i.item).copied().unwrap_or(Rate { item: i.item, made: 0.0, used: 0.0 });
        key(p, Key::Back, i.back, "Back to all", false);
        if let Some(r) = i.plan {
            key(p, Key::Plan, r, "Materials", false);
        }
        p.rect(x + 12.0, y + 46.0, 40.0, 40.0, [0.0, 0.0, 0.0, 0.35], 0);
        let power = i.item == POWER;
        if power {
            hud::icon(p, x + 32.0, y + 66.0, 13.0, 1, USED);
        } else {
            look(p, i.item, x + 16.0, y + 50.0, 32.0);
        }
        p.text_px(x + 62.0, y + 56.0, &fit(if power { "Power" } else { ITEMS.name(i.item) }, w - 74.0, px * 1.5), INK, px * 1.5);
        // now, a minute, and since the first machine
        let ever = g.map_or("..".into(), |g| all_of(g.ever.0));
        let heads = if power {
            let now = o.power.clone().unwrap_or_default();
            let told = |w: f32| if o.power.is_some() { hud::watts(w) } else { "..".into() };
            // (less than is asked for: the one number to act on, in red)
            let little = now.used < now.wants * 0.97 - 1.0;
            let (held, rest) = if o.power.is_some() { stored(&now) } else { ("..".into(), "stored".into()) };
            let used = if little { (format!("of {}", hud::watts(now.wants)), hud::watts(now.used), BAD) } else { ("used".into(), told(now.used), USED) };
            [("made".into(), told(now.made), GOOD), used, (rest, held, INK)]
        } else {
            [("made / min".to_string(), count(r.made), GOOD), ("used / min".into(), count(r.used), USED), ("made in all".into(), ever, INK)]
        };
        for (k, (s, v, c)) in heads.into_iter().enumerate() {
            let x = x + 12.0 + 150.0 * k as f32;
            let big = if hud::text_width(&v) * 1.5 > w - 24.0 - 300.0 { px } else { px * 1.5 };
            p.text_px(x, y + 96.0, &v, c, big);
            p.text_px(x, y + 122.0, &s, if c == BAD { BAD } else { DIM }, px);
        }
        for (k, r) in i.spans.iter().enumerate() {
            key(p, Key::Span(k), *r, SPANS[k], k == i.span);
        }
        let [gx, gy, gw, gh] = i.graph;
        match g {
            Some(g) => graph(p, i.graph, g, i.span),
            None => p.rect(gx, gy, gw, gh, [0.0, 0.0, 0.0, 0.35], 0),
        }
        let y = gy + gh + UNDER;
        if power {
            title(p, y, "TAKES THE MOST");
            if l.users.is_empty() && o.power.is_some() {
                p.text_px(x + 12.0, y + TITLE + 10.0, "No machine draws power.", DIM, px);
            }
            let users = o.power.as_ref().map_or(&[][..], |p| &p.users);
            let most = users.first().map_or(1.0, |u| u.2.max(1.0));
            for (k, r) in &l.users {
                let (m, n, watts) = users[*k];
                let watts_said = hud::watts(watts);
                slot(p, r);
                look(p, m, r[0] + 3.0, r[1] + 3.0, 32.0);
                let name = BLOCKS.get(m).map_or("machine", |d| d.name.as_str());
                let name = if n == 1 { name.to_string() } else { format!("{n} x {name}") };
                p.text_px(r[0] + 44.0, r[1] + 4.0, &fit(&name, r[2] - 60.0 - hud::text_width(&watts_said), px), INK, px);
                right(p, r[0] + r[2] - 8.0, r[1] + 4.0, &watts_said, USED);
                p.rect(r[0] + 44.0, r[1] + 27.0, (r[2] - 52.0) * watts / most, 4.0, USED, 0);
            }
            return stuck_rows(p, l, o, far, lit, look);
        }
        let half = w / 2.0;
        // (the kinds with no room among the rows)
        let list = |s: &str, more: u16| if more > 0 && g.is_some() { format!("{s} (+{more} more)") } else { s.to_string() };
        // (no heading over nothing: the developer, 2026-12-26, "Too much text")
        if !i.parts.is_empty() {
            title(p, y, &if i.parts.iter().any(|p| !p.0) { list("MADE BY", o.parts.more.0) } else { String::new() });
        }
        if i.parts.iter().any(|p| p.0) {
            p.text_px(x + half + 4.0, y + 9.0, &list("USED BY", o.parts.more.1), hud::CYAN, px);
        }
        for &(used, k, r) in &i.parts {
            let Some(m) = (if used { &o.parts.used } else { &o.parts.made }).get(k) else { continue };
            if lit == Some(Key::Part(used, k)) {
                p.rect(r[0], r[1], r[2], r[3], [0.20, 0.25, 0.32, 1.0], 0);
            }
            slot(p, &r);
            look(p, m.machine, r[0] + 3.0, r[1] + 3.0, 32.0);
            p.text_px(r[0] + 44.0, r[1] + 2.0, &fit(BLOCKS.get(m.machine).map_or("machine", |d| d.name.as_str()), r[2] - 48.0, px), INK, px);
            p.text_px(r[0] + 44.0, r[1] + 20.0, &fit(&format!("{} x: {} / min", m.n, count(m.rate)), r[2] - 48.0, px), if used { USED } else { GOOD }, px);
        }
        let y = y + TITLE + ROW * PARTS as f32;
        let short = o.parts.short && g.is_some();
        if short || !l.stuck.is_empty() {
            title(p, y, "HELD UP");
        }
        if short {
            right(p, x + w - 12.0, y + 9.0, FEW, USED);
        }
        return stuck_rows(p, l, o, far, lit, look);
    }
    // the one number that matters: how many of them work
    let all = o.working >= o.machines;
    let n = format!("{} of {}", o.working, o.machines);
    p.text_px(x + 12.0, y + 12.0, &n, if all { GOOD } else { INK }, px * 1.5);
    // (a big factory's numbers leave it less room: said shorter, never under the key)
    let at = x + 24.0 + hud::text_width(&n) * 1.5;
    let room = l.power.map_or(x + w, |r| r[0]) - at - 8.0;
    if let Some(s) = ["machines work", "at work"].into_iter().find(|s| hud::text_width(s) <= room) {
        p.text_px(at, y + 18.0, s, DIM, px);
    }
    if let Some(r) = l.power {
        p.rect(r[0], r[1], r[2], r[3], if lit == Some(Key::Item(POWER)) { [0.20, 0.25, 0.32, 1.0] } else { [0.12, 0.15, 0.20, 1.0] }, 0);
        right(p, r[0] + r[2] - 10.0, r[1] + 7.0, &hud::watts(o.drawn), if o.drawn < 1.0 { BAD } else { USED });
    }
    p.rect(x + 12.0, y + 48.0, w - 24.0, 8.0, if o.working < o.machines { [BAD[0], BAD[1], BAD[2], 0.55] } else { [0.0, 0.0, 0.0, 0.5] }, 0);
    p.rect(x + 12.0, y + 48.0, (w - 24.0) * o.working as f32 / o.machines.max(1) as f32, 8.0, GOOD, 0);

    title(p, y + HEAD, "STANDS STILL");
    let more = o.stuck.iter().map(|s| s.n).sum::<u32>() - l.stuck.iter().map(|s| o.stuck[s.0].n).sum::<u32>();
    if more > 0 {
        right(p, x + w - 12.0, y + HEAD + 9.0, &format!("and {more} more"), DIM);
    }
    if o.stuck.is_empty() {
        p.text_px(x + 12.0, y + HEAD + TITLE + 10.0, "Nothing: all of it runs.", GOOD, px);
    }
    stuck_rows(p, l, o, far, lit, look);
    bar(p, &l.stuck, o.stuck.len());

    let y = l.stuck.last().map_or(y + HEAD + TITLE + ROW, |r| r.1[1] + ROW);
    title(p, y, "EACH MINUTE");
    let (made_x, used_x) = (x + w - 112.0, x + w - 16.0);
    right(p, made_x, y + 9.0, "MADE", GOOD);
    right(p, used_x, y + 9.0, "USED", USED);
    if o.rates.is_empty() {
        p.text_px(x + 12.0, y + TITLE + 10.0, "Nothing yet.", DIM, px);
    }
    bar(p, &l.rates, o.rates.len());
    for (k, r) in &l.rates {
        let v = &o.rates[*k];
        if lit == Some(Key::Item(v.item)) {
            p.rect(r[0], r[1], r[2], r[3], [0.16, 0.20, 0.27, 1.0], 0);
        }
        slot(p, r);
        look(p, v.item, r[0] + 3.0, r[1] + 3.0, 32.0);
        let short = short(v);
        let room = made_x - r[0] - 44.0 - 78.0;
        p.text_px(r[0] + 44.0, r[1] + 4.0, &fit(ITEMS.name(v.item), room, px), if short { BAD } else { INK }, px);
        right(p, made_x, r[1] + 4.0, &count(v.made), if v.made > 0.0 { GOOD } else { DIM });
        right(p, used_x, r[1] + 4.0, &count(v.used), if v.used > 0.0 { USED } else { DIM });
        // the two side by side against the larger: which one wins is seen before a number is read
        let (most, bw) = (v.made.max(v.used).max(1e-6), r[2] - 52.0);
        p.rect(r[0] + 44.0, r[1] + 24.0, bw * v.made / most, 4.0, GOOD, 0);
        p.rect(r[0] + 44.0, r[1] + 30.0, bw * v.used / most, 4.0, USED, 0);
    }
}

impl App {
    /// Whether the map shows the factory.
    pub(crate) fn factory_on(&self) -> bool {
        self.menu == Some(Menu::Globe) && self.globe.mode == globe::Mode::Factory && !globe::system(self.globe.zoom)
    }

    /// Each frame: the server is asked for the overview of the body shown, and told when it is no longer looked at; a mark reached goes.
    pub(crate) fn factory_frame(&mut self) {
        let body = self.factory_on().then_some(self.globe.body as u16);
        if body.is_some() && self.factory.of != body {
            (self.factory.page, self.factory.of) = (Page::default(), body);
        }
        let want = body.map(|b| (b, self.factory.page.item));
        if want != self.factory.asked {
            self.link.send(ToServer::Factory { open: want.is_some(), body, item: self.factory.page.item });
            self.factory.asked = want;
        }
        if self.factory.mark.as_ref().is_some_and(|m| self.waypoint_far(m).is_none_or(|d| d < THERE)) {
            self.factory.mark = None;
        }
    }

    /// P: the map on the factory view, close in on where the player is; again: closed.
    pub(crate) fn toggle_factory(&mut self) {
        match self.menu {
            Some(Menu::Globe) if self.globe.page == View::Factory => self.set_menu(None),
            Some(Menu::Globe) => self.globe_view(View::Factory),
            None => {
                // (just after an alarm the key goes to it)
                if self.alarm_called() {
                    return;
                }
                self.act("map");
                if self.menu == Some(Menu::Globe) {
                    self.globe_view(View::Factory);
                    self.globe.zoom = self.factory_zoom();
                }
            }
            _ => {}
        }
    }

    /// The zoom at which the shown body is `CLOSE` pixels a metre.
    fn factory_zoom(&self) -> f64 {
        let (lw, lh) = self.ui_size();
        (CLOSE * self.world.bodies[self.globe.body].radius / globe::fit(lw.min(lh) as f64)).clamp(1.0, self.globe_most())
    }

    /// The overview of the body shown, once told.
    pub(crate) fn factory_told(&self) -> Option<&Overview> {
        self.factory.told.as_ref().filter(|o| o.body as usize == self.globe.body)
    }

    pub(crate) fn factory_layout(&self, lw: f32, lh: f32) -> Layout {
        layout(frame(lw, lh), self.factory_told(), &self.factory.page)
    }

    /// Key `k` of the panel (`Layout::keys`) clicked.
    pub(crate) fn factory_press(&mut self, k: usize) {
        let (lw, lh) = self.ui_size();
        match self.factory_layout(lw, lh).keys(self.factory_told()).get(k).map(|k| k.0) {
            Some(Key::Stuck(k)) => self.factory_click(k),
            Some(Key::Part(used, k)) => {
                let m = self.factory_told().and_then(|o| (if used { &o.parts.used } else { &o.parts.made }).get(k)).cloned();
                if let Some(m) = m {
                    let what = self.factory.page.item.map_or("", |i| ITEMS.name(i));
                    self.factory_show(m.at, format!("{}: {} {what}", BLOCKS.get(m.machine).map_or("machine", |d| d.name.as_str()), if used { "uses" } else { "makes" }));
                }
            }
            Some(Key::Item(i)) => self.factory.page = Page { item: Some(i), plan: false, wish: None, needs: 0, ..self.factory.page },
            // (out of a plan to its item, from there to all)
            Some(Key::Back) if self.factory.page.plan => self.factory.page.plan = false,
            Some(Key::Back) => self.factory.page.item = None,
            Some(Key::Plan) => {
                // (what is made now, once: it would jump as the line speeds up and slows)
                let page = self.factory.page;
                let made = self.factory_told().and_then(|o| o.rates.iter().find(|r| Some(r.item) == page.item)).map_or(0.0, |r| r.made);
                self.factory.page = Page { plan: true, wish: Some(wish_for(made)), needs: 0, ..page };
            }
            Some(Key::Wish(more)) => {
                let now = self.factory_layout(lw, lh).plan.map_or(0, |p| p.wish);
                self.factory.page.wish = Some(if more { (now + 1).min(WISHES.len() - 1) } else { now.saturating_sub(1) });
            }
            Some(Key::Span(k)) => self.factory.page.span = k,
            Some(Key::Lay(k)) => {
                let wish = self.factory_layout(lw, lh).plan.map_or(0, |p| p.wish);
                let laid = self.factory_told().and_then(|o| lineup::tree(&o.needs, k, |n| n.count(WISHES[wish]).saturating_sub(n.have)));
                if let Some((t, b)) = laid {
                    let todo = brought(&t);
                    self.set_menu(None);
                    self.notice(Notice::new(Tone::Info, "laid out", b.name.clone(), todo));
                    self.print_made(b);
                }
            }
            None => {}
        }
    }

    /// The wheel `y` notches up over the panel: the list under the pointer goes on. False: the pointer is not on it.
    pub(crate) fn factory_wheel(&mut self, y: f64) -> bool {
        let (lw, lh) = self.ui_size();
        let (px, py) = self.pointer;
        let [fx, fy, fw, fh] = frame(lw, lh);
        if !self.factory_on() || px < fx || px >= fx + fw || py < fy || py >= fy + fh {
            return false;
        }
        let l = self.factory_layout(lw, lh);
        let n = self.factory_told().map_or((0, 0, 0), |o| (o.stuck.len(), o.rates.len(), o.needs.len()));
        let page = &mut self.factory.page;
        page.wheel -= y * 2.0;
        let rows = page.wheel.trunc();
        page.wheel -= rows;
        // (from the row seen first: a list grown shorter meanwhile takes no turns in vain)
        let go = |from: Option<usize>, n: usize, shown: usize| (from.unwrap_or(0) as f64 + rows).clamp(0.0, n.saturating_sub(shown) as f64) as usize;
        if let Some(p) = &l.plan {
            page.needs = go(p.rows.first().map(|r| r.0 - 1), n.2.saturating_sub(1), p.rows.len());
        } else if page.item.is_some() {
        } else if l.stuck.last().is_some_and(|r| py < r.1[1] + ROW) {
            page.stuck = go(l.stuck.first().map(|r| r.0), n.0, l.stuck.len());
        } else {
            page.rates = go(l.rates.first().map(|r| r.0), n.1, l.rates.len());
        }
        true
    }

    /// factory:item:<name> (power among them), factory:span:<k> factory:rows:<k> and factory:lay:<k> (acts=): an item's page, its graph's span, the first item listed.
    pub(crate) fn factory_page(&mut self, s: &str) {
        let page = &mut self.factory.page;
        match s.split_once(':') {
            Some(("item", "power")) => page.item = Some(POWER),
            Some(("item", name)) => page.item = ITEMS.named(name),
            Some(("span", k)) => page.span = k.parse().unwrap_or(0),
            // (factory:plan:7: that wish, by its place in `WISHES`)
            Some(("plan", k)) => (page.plan, page.wish) = (true, k.parse().ok()),
            Some(("rows", k)) if page.plan => page.needs = k.parse().unwrap_or(0),
            Some(("rows", k)) => page.rates = k.parse().unwrap_or(0),
            // (factory:lay:2: that row's machines laid out, as by its key)
            Some(("lay", k)) => {
                let (lw, lh) = self.ui_size();
                let at = self.factory_layout(lw, lh).keys(self.factory_told()).iter().position(|x| Some(x.0) == k.parse().ok().map(Key::Lay));
                self.factory_press(at.unwrap_or(usize::MAX));
            }
            _ => self.factory_row(s.parse().unwrap_or(0)),
        }
    }

    /// Stuck row `k` clicked: its nearest machine in the middle of the map, and marked in the world.
    pub(crate) fn factory_click(&mut self, k: usize) {
        let Some(s) = self.factory_told().and_then(|o| o.stuck.get(k)).cloned() else { return };
        let name = if s.machine == 0 { "machine".to_string() } else { who(&Stuck { n: 1, ..s.clone() }) };
        self.factory_show(s.at, format!("{name}: {}", why(&s)));
    }

    /// The machine at `at` in the middle of the map, close, and marked in the world as `name`.
    pub(crate) fn factory_show(&mut self, at: Block, name: String) {
        let Some(rel) = self.factory_mark(at, name) else { return };
        let b = at.body as usize;
        if b != self.globe.body || globe::system(self.globe.zoom) {
            (self.globe.body, self.globe.zoom) = (b, 1.0);
        }
        let (lat, lon) = nav::geo(rel, self.globe.zeros[b]);
        (self.globe.view.lat, self.globe.view.lon) = (lat.clamp(-89.0, 89.0), lon);
        self.globe.zoom = self.globe.zoom.max(self.factory_zoom());
    }

    /// The machine at `at` marked in the world as `name`; where it is from its body's middle.
    pub(crate) fn factory_mark(&mut self, at: Block, name: String) -> Option<glam::DVec3> {
        let b = at.body as usize;
        let rel = self.world.block_centre(at) - self.world.bodies.get(b)?.centre;
        self.factory.mark = Some(Waypoint { name, view: nav::View::Always, icon: 0, ..Waypoint::new(String::new(), b, rel, ORANGE) });
        Some(rel)
    }

    /// factory:<k> (acts=): the pointer put on stuck row `k`, from 0, and pressed, as by hand.
    pub(crate) fn factory_row(&mut self, k: usize) {
        let (lw, lh) = self.ui_size();
        if let Some((_, r)) = self.factory_layout(lw, lh).stuck.get(k).filter(|_| self.factory_on()) {
            self.pointer = (r[0] + 60.0, r[1] + r[3] / 2.0);
            self.menu_click(false);
        }
    }

    /// The machines that stand still on the globe, the marked one named: under the page's list and panel.
    pub(crate) fn factory_spots(&self, p: &mut Paint, lw: f32, lh: f32) {
        let (g, b) = (&self.globe, self.globe.body);
        let body = &self.world.bodies[b];
        let at = |rel: glam::DVec3| g.at(b, &g.view, rel).map(|(x, y)| (x as f32, y as f32)).filter(|&(x, y)| x > 0.0 && y > 0.0 && x < lw && y < lh);
        let o = self.factory_told();
        let k = ((g.view.r / body.radius) as f32).ceil().clamp(5.0, 12.0);
        for (c, _) in o.iter().flat_map(|o| &o.spots) {
            if let Some((x, y)) = at(self.world.block_centre(*c) - body.centre) {
                p.rect(x - k / 2.0 - 1.0, y - k / 2.0 - 1.0, k + 2.0, k + 2.0, [0.0, 0.0, 0.0, 0.8], 0);
                p.rect(x - k / 2.0, y - k / 2.0, k, k, BAD, 0);
            }
        }
        if let Some((m, (x, y))) = self.factory.mark.as_ref().filter(|m| m.body == b).and_then(|m| Some((m, at(m.rel)?))) {
            hud::brackets(p, [x - 12.0, y - 12.0, 24.0, 24.0], 7.0, true, [1.0; 4]);
            // (what over why, in the middle under it: beside it the panel would lie over the words)
            for (k, s) in m.name.splitn(2, ": ").enumerate() {
                let (w, y) = (hud::text_width(s), y + 16.0 + 20.0 * k as f32);
                p.rect(x - w / 2.0 - 4.0, y, w + 8.0, 20.0, [0.0, 0.0, 0.0, 0.7], 0);
                p.text((x - w / 2.0).round(), y + 2.0, s, INK);
            }
        }
    }

    /// The map's foot beside the overview: what a click on it does now.
    pub(crate) fn factory_foot(&self, lw: f32, lh: f32) -> &'static str {
        foot(&self.factory_layout(lw, lh))
    }

    /// The panel beside the globe.
    pub(crate) fn factory_draw(&self, p: &mut Paint, lw: f32, lh: f32, season: (f64, f64)) {
        let (b, o) = (self.globe.body, self.factory_told());
        let body = &self.world.bodies[b];
        let l = self.factory_layout(lw, lh);
        let (px, py) = self.pointer;
        let lit = l.keys(o).into_iter().find(|(_, r)| px >= r[0] && px < r[0] + r[2] && py >= r[1] && py < r[1] + r[3]).map(|k| k.0);
        let me = self.me.pos;
        let near = self.world.nearest(me) == b;
        draw(p, &l, &body.name, o, &|s| near.then(|| self.world.block_centre(s.at).distance(me)), lit, &mut |p, i, x, y, size| self.look_of(p, Stack::new(i, 1), x, y, size, season));
    }
}

/// What the overview's rows do when clicked; with no row to click, how the globe turns.
fn foot(l: &Layout) -> &'static str {
    if let Some(p) = &l.plan {
        return if p.lays.is_empty() { "Wheel for the rest, click a row for its item." } else { "Lay out: what makes it, in your hand as ghosts." };
    }
    match (l.stuck.is_empty(), l.rates.is_empty()) {
        (false, false) => "Click a machine to find it, an item to see its graph.",
        (false, true) => "Click a machine to find it.",
        (true, false) => "Click an item to see its graph.",
        (true, true) => "Drag to turn, wheel to come nearer.",
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn stuck(machine: &str, why: Why, item: &str, n: u32) -> Stuck {
        let id = |s: &str| if s.is_empty() { 0 } else { ITEMS.named(s).unwrap() };
        Stuck { machine: if machine.is_empty() { 0 } else { BLOCKS.id(machine) }, why, item: id(item), n, at: Block { body: 0, face: 0, pos: glam::IVec3::ZERO }, holds: 0, held: false }
    }

    fn full() -> Overview {
        let names = ["iron ingot", "copper ingot", "charcoal", "silicon wafer", "bog iron", "steel ingot", "glass", "planks"];
        Overview {
            working: 41,
            machines: 60,
            drawn: 48_000.0,
            grid: true,
            stuck: vec![
                stuck("", Why::NoPower, "", 9),
                stuck("industrial assembler", Why::NoInput, "silicon wafer", 4),
                Stuck { holds: 12_345, ..stuck("electric furnace", Why::Full, "iron ingot", 3) },
                stuck("crusher", Why::NoShaft, "", 1),
                stuck("mining drill", Why::Done, "", 1),
                stuck("bloomery", Why::NoFuel, "", 1),
            ],
            rates: names.iter().enumerate().map(|(k, n)| Rate { item: ITEMS.named(n).unwrap_or(1), made: 120.0 / (k + 1) as f32, used: 30.0 * k as f32 }).collect(),
            ..Default::default()
        }
    }

    /// An overview of `s` rows of machines that stand still and `r` items.
    pub(crate) fn many(s: usize, r: usize) -> Overview {
        let o = full();
        Overview { stuck: o.stuck.iter().cycle().take(s).cloned().collect(), rates: o.rates.iter().cycle().take(r).copied().collect(), ..o }
    }

    /// An item's page: its parts apart and in the panel at the smallest page, the machines it holds up alone among its rows, each key where it is drawn.
    #[test]
    fn an_items_page_has_its_graph_and_what_it_holds_up() {
        let mut o = full();
        let iron = ITEMS.named("iron ingot").unwrap();
        let of = |m: &str, n: u32| Part { machine: BLOCKS.id(m), n, rate: 12_345.6, at: o.stuck[0].at };
        o.parts = engine::factory::Parts { made: vec![of("electric furnace", 1234)], used: vec![of("industrial assembler", 1234), of("crusher", 1)], more: (0, 12), short: true };
        o.graph = Some(Graph { item: POWER, ever: (0, 0), spans: Default::default() });
        let page = Page { item: Some(iron), span: 1, ..Page::default() };
        assert!(layout(frame(1280.0, 720.0), Some(&o), &page).item.unwrap().parts.is_empty(), "what was told of another item");
        assert!(hud::text_width("HELD UP") + 24.0 < W - 24.0 - hud::text_width(FEW));
        o.graph.as_mut().unwrap().item = iron;
        let l = layout(frame(1280.0, 720.0), Some(&o), &page);
        assert_eq!(l.stuck.iter().map(|s| s.0).collect::<Vec<_>>(), [2], "the furnaces full of it");
        let keys = l.keys(Some(&o));
        assert_eq!(keys.iter().map(|k| k.0).collect::<Vec<_>>(), [Key::Back, Key::Plan, Key::Span(0), Key::Span(1), Key::Span(2), Key::Part(false, 0), Key::Part(true, 0), Key::Part(true, 1), Key::Stuck(2)]);
        assert!(keys.iter().enumerate().all(|(n, (_, a))| keys[..n].iter().all(|(_, b)| a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1])), "none over another");
        assert!(keys.iter().all(|(_, b)| b[1] + b[3] <= l.frame[1] + l.frame[3]));
        // (a graph of a line that stops and starts, made and used, and of nothing)
        let v = |f: fn(u32) -> (u32, u32)| (0..POINTS as u32).map(f).collect::<Vec<_>>();
        o.graph = Some(Graph { item: iron, ever: (12_345_678, 9), spans: [v(|k| (k % 7 * 30, 90)), v(|k| if k > 20 { (900, k * 20) } else { (0, 0) }), v(|_| (0, 0))] });
        for (span, most) in [(0, 400), (1, 400), (2, 120)] {
            let mut p = Paint::new(1280.0, 720.0);
            let l = layout(frame(1280.0, 720.0), Some(&o), &Page { span, ..page });
            for ever in [12_345_678, 99_999_999, 45_678_901_234] {
                o.graph.as_mut().unwrap().ever.0 = ever;
                draw(&mut p, &l, "Terra", Some(&o), &|_| None, None, &mut |_, _, _, _, _| {});
            }
            let right = l.frame[0] + l.frame[2];
            let most_right = p.out.iter().map(|r| (r.xy[2] + 1.0) / 2.0 * 1280.0).fold(0.0, f32::max);
            assert!(most_right <= right + 0.1, "words out of the panel: {most_right} over {right}");
            let [gx, gy, gw, gh] = l.item.as_ref().unwrap().graph;
            let mut g = Paint::new(1280.0, 720.0);
            graph(&mut g, [gx, gy, gw, gh], o.graph.as_ref().unwrap(), span);
            assert!(g.out.len() < most, "span {span}: {} rects", g.out.len());
            for r in &g.out {
                let (y0, y1) = ((1.0 - r.xy[3]) / 2.0 * 720.0, (1.0 - r.xy[1]) / 2.0 * 720.0);
                assert!(y0 >= gy - 0.1 && y1 <= gy + gh + 2.1, "{y0} {y1} out of the graph");
            }
        }
        assert_eq!([0, 999, 1000, 99_999_999, 45_678_901_234].map(all_of), ["0", "999", "1 000", "99 999 999", "45678 M"]);
    }

    /// An item's plan: its rows and keys in the panel and apart at the smallest page, words cut to it, the wheel's last row; materials only.
    #[test]
    fn a_plan_says_what_materials_it_takes() {
        let (iron, ore) = (ITEMS.named("iron ingot").unwrap(), ITEMS.named("hematite rubble").unwrap());
        let (furnace, drill) = (BLOCKS.id("electric furnace"), BLOCKS.id("mining drill"));
        let of = |i: &str, m: &str| engine::needs::needs(ITEMS.named(i).unwrap(), &Default::default(), &[BLOCKS.id(m)].into())[0];
        let row = Need { busy: 1.0 / 12.0, have: 3, ..of("iron ingot", "electric furnace") };
        assert_eq!((row.item, row.machine, row.items), (iron, furnace, 1.0));
        assert_eq!(need(&row, 30.0), "30 iron ingot");
        assert_eq!([0.0, 0.05, 1.0, 100.0, 1e9].map(|m| WISHES[wish_for(m)]), [1.0, 0.1, 1.0, 120.0, 16000.0]);
        let long = Need { item: ITEMS.named("liquid oxygen canister").unwrap(), machine: BLOCKS.id("industrial assembler"), items: 12_345.0, busy: 9999.0, have: 99_999, way: 0 };
        let o = Overview { needs: std::iter::once(row).chain([long; 60]).collect(), ..full() };
        let page = Page { item: Some(iron), plan: true, ..Page::default() };
        for (lw, lh) in [(1280.0, 720.0), (2560.0, 1440.0)] {
            for page in [page, Page { wish: Some(99), needs: 999, ..page }] {
                let l = layout(frame(lw, lh), Some(&o), &page);
                let keys = l.keys(Some(&o));
                assert_eq!(keys[..3].iter().map(|k| k.0).collect::<Vec<_>>(), [Key::Back, Key::Wish(false), Key::Wish(true)]);
                assert!(keys.iter().enumerate().all(|(n, (_, a))| keys[..n].iter().all(|(_, b)| a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1])), "none over another");
                assert!(page.needs == 0 || l.plan.as_ref().unwrap().rows.last().unwrap().0 == 60, "the wheel ends at the last row");
                let mut p = Paint::new(lw, lh);
                draw(&mut p, &l, "Terra", Some(&o), &|_| None, Some(Key::Wish(true)), &mut |_, _, _, _, _| {});
                let most = p.out.iter().map(|r| (r.xy[2] + 1.0) / 2.0 * lw).fold(0.0, f32::max);
                assert!(most <= l.frame[0] + l.frame[2] + 0.1 && keys.iter().all(|k| k.1[1] + k.1[3] <= l.frame[1] + l.frame[3]), "out of the panel: {most}");
            }
        }
        // (what is short can be laid out: nothing of what there is enough, comes along or is dug; no more than a line holds)
        let short = |have, wish| {
            let o = Overview { needs: vec![Need { have, ..row }, Need { busy: 0.0, ..row }, Need { item: ore, machine: drill, busy: 0.0, ..row }], ..full() };
            layout(frame(1280.0, 720.0), Some(&o), &Page { wish: Some(wish_for(wish)), ..page }).plan.unwrap().lays.iter().map(|l| (l.0, l.1)).collect::<Vec<_>>()
        };
        assert_eq!((short(3, 30.0), short(1, 30.0), short(0, 30.0)), (vec![], vec![(0, 2)], vec![(0, 3)]));
        assert!((20..100).contains(&short(0, 16000.0)[0].1), "{:?}", short(0, 16000.0));
        let one = |item, machine| brought(&lineup::Tree { of: of(item, machine), n: 1, from: Vec::new() });
        assert_eq!((one("titanium ingot", "electrolyser"), one("iron ingot", "electric furnace")), (NAMED.to_string(), "Fill its chest with bog iron".to_string()));
        assert!(one("robot station", "assembler").ends_with(" more"));
        // (just clicked, nothing told of it yet)
        let other = layout(frame(1280.0, 720.0), Some(&o), &Page { item: Some(ore), ..page });
        assert!(other.plan.unwrap().rows.is_empty());
    }

    /// An item's page has nothing under its graph where no machine makes, uses or waits for it.
    #[test]
    fn an_items_page_has_no_empty_headings() {
        let item = ITEMS.named("iron ingot").unwrap();
        let mut o = full();
        o.graph = Some(Graph { item, ever: (1, 1), spans: std::array::from_fn(|_| vec![(3, 6); POINTS]) });
        o.stuck.clear();
        let part = engine::factory::Part { machine: BLOCKS.id("electric furnace"), n: 2, rate: 6.0, at: full().stuck[0].at };
        o.parts = engine::factory::Parts { made: vec![part], ..Default::default() };
        let lowest = |o: &Overview| {
            let l = layout(frame(1280.0, 720.0), Some(o), &Page { item: Some(item), ..Page::default() });
            let g = l.item.as_ref().unwrap().graph;
            let mut p = Paint::new(1280.0, 720.0);
            draw(&mut p, &l, "Terra", Some(o), &|_| None, None, &mut |_, _, _, _, _| {});
            // (the panel itself is the first drawn)
            let low = p.out[1..].iter().map(|r| (1.0 - r.xy[1].min(r.xy[3])) / 2.0 * 720.0).fold(0.0, f32::max);
            low - (g[1] + g[3])
        };
        assert!(lowest(&o) > 20.0, "who makes it");
        o.parts = Default::default();
        assert!(lowest(&o) < 4.0, "{}", lowest(&o));
    }

    /// The power's page, by a click on what is drawn: what takes the most, and under it what has none; words and rows in the panel.
    #[test]
    fn the_powers_page_says_what_takes_it() {
        let mut o = full();
        let users = ["electric furnace", "industrial assembler", "crusher", "electric heater", "aluminium smelter"].map(|n| (BLOCKS.id(n), 1234, 45_600.0));
        o.power = Some(Power { made: 1.234e6, used: 9.9994e6, wants: 9.99999e6, stored: 1.5e6, capacity: 9e9, charging: -200.0, users: users.to_vec() });
        o.graph = Some(Graph { item: POWER, ever: (1, 1), spans: std::array::from_fn(|_| vec![(30_000, 60_000); POINTS]) });
        for (lw, lh) in [(1280.0, 720.0), (2560.0, 1440.0)] {
            let l = layout(frame(lw, lh), Some(&o), &Page::default());
            let (_, r) = l.keys(Some(&o)).into_iter().find(|k| k.0 == Key::Item(POWER)).expect("a way to it");
            assert!(r[1] + r[3] <= l.frame[1] + 48.0, "clear of the bar: {r:?}");
            for (stuck, wants) in [(o.stuck.clone(), 4), (Vec::new(), 5), (vec![stuck("", Why::NoPower, "", 9), stuck("crusher", Why::Slow, "", 2), stuck("pump", Why::Slow, "", 2)], 3)] {
                let o = Overview { stuck, ..o.clone() };
                let l = layout(frame(lw, lh), Some(&o), &Page { item: Some(POWER), ..Page::default() });
                assert_eq!(l.users.len(), wants);
                let all: Vec<_> = l.users.iter().chain(&l.stuck).map(|r| r.1).collect();
                assert!(all.windows(2).all(|w| w[0][1] + w[0][3] <= w[1][1]) && all.iter().all(|b| b[1] + b[3] <= l.frame[1] + l.frame[3]), "{all:?}");
                let mut p = Paint::new(lw, lh);
                draw(&mut p, &l, "Terra", Some(&o), &|_| Some(12.0), None, &mut |_, _, _, _, _| {});
                let most = p.out.iter().map(|r| (r.xy[2] + 1.0) / 2.0 * lw).fold(0.0, f32::max);
                assert!(most <= l.frame[0] + l.frame[2] + 0.1, "out of the panel: {most}");
            }
        }
        assert!(layout(frame(1280.0, 720.0), Some(&Overview { grid: false, stuck: Vec::new(), ..full() }), &Page::default()).power.is_none(), "no power anywhere: no way to it");
        // the head of a huge factory stays clear of the key, and a base of lamps and panels has its key too
        let huge = Overview { working: 1234, machines: 5678, drawn: 123_400.0, ..full() };
        let l = layout(frame(1280.0, 720.0), Some(&huge), &Page::default());
        let mut p = Paint::new(1280.0, 720.0);
        draw(&mut p, &l, "Terra", Some(&huge), &|_| None, None, &mut |_, _, _, _, _| {});
        let key = l.power.unwrap();
        let x = |v: f32| (v + 1.0) / 2.0 * 1280.0;
        // (what is drawn before the key, over its height)
        let first = p.out.iter().position(|r| (x(r.xy[0]) - key[0]).abs() < 0.1 && (x(r.xy[2]) - key[0] - key[2]).abs() < 0.1).expect("the key");
        assert!(p.out[1..first].iter().all(|r| x(r.xy[2]) <= key[0]), "words under the key");
        let lamps = Overview { grid: true, ..Default::default() };
        assert!(layout(frame(1280.0, 720.0), Some(&lamps), &Page::default()).power.is_some());
        assert_eq!(top_of(POWER, 60.0), "1000 W");
        let p = |stored: f32, charging: f32| stored_words(stored, charging);
        assert_eq!(p(3.6e6, -1000.0), "3.6 MJ, 1.0 h left");
        assert_eq!(p(3.6e6, 1000.0), "3.6 MJ, full: 1.0 h");
        assert_eq!(p(7.2e6, 0.0), "7.2 MJ, stored, 100%");
    }

    /// The words under the three numbers fit under them, whatever the stores do.
    #[test]
    fn what_is_stored_is_short() {
        for charging in [-1e9, -5e3, -2.0, 0.0, 2.0, 5e3, 1e9] {
            for (stored, capacity) in [(0.0, 0.0), (0.0, 9e6), (3.3e6, 9e6), (9e6, 9e6), (1e9, 9e12)] {
                let (a, b) = super::stored(&Power { stored, charging, capacity, ..Default::default() });
                assert!(a.len().max(b.len()) <= 12, "{a}, {b}");
            }
        }
    }

    fn stored_words(stored: f32, charging: f32) -> String {
        let (a, b) = super::stored(&Power { stored, charging, capacity: 7.2e6, ..Default::default() });
        format!("{a}, {b}")
    }

    /// The panel's rows lie in it and apart, at the smallest page and a large one, clear of the bodies' column.
    #[test]
    fn the_panels_rows_lie_apart_inside_it() {
        for (lw, lh) in [(1280.0, 720.0), (1706.0, 960.0), (2560.0, 1440.0)] {
            for (s, r, page) in [(0, 0, Page::default()), (1, 3, Page::default()), (100, 100, Page::default()), (100, 100, Page { stuck: 98, rates: 200, ..Page::default() })] {
                let o = many(s, r);
                let l = layout(frame(lw, lh), Some(&o), &page);
                assert!(page.rates == 0 || l.stuck.last().unwrap().0 == 99 && l.rates.last().unwrap().0 == 99, "the wheel ends at the last row");
                assert!(l.frame[0] > 288.0 && l.frame[0] + l.frame[2] <= lw && l.frame[1] + l.frame[3] <= lh);
                let all: Vec<_> = l.stuck.iter().chain(&l.rates).map(|r| r.1).collect();
                assert!(all.windows(2).all(|w| w[0][1] + w[0][3] <= w[1][1]), "{lw}: {all:?}");
                assert!(all.iter().all(|b| b[1] >= l.frame[1] + HEAD && b[1] + b[3] <= l.frame[1] + l.frame[3]), "{lw}: {all:?}");
                assert_eq!(l.stuck.len(), s.min(STUCK));
                assert!(r < 100 || l.rates.len() >= 4, "{lw} x {lh}: what is made is seen beside a full list: {}", l.rates.len());
            }
        }
    }

    /// Everything drawn stays in the panel, long names cut, and costs few rects a frame.
    #[test]
    fn the_panel_draws_inside_itself() {
        let o = full();
        for (lw, lh) in [(1280.0, 720.0), (2560.0, 1440.0)] {
            let pages = [Page::default(), Page { item: Some(o.rates[0].item), ..Page::default() }, Page { item: Some(o.rates[1].item), ..Page::default() }];
            for (o, page) in [Some(&o), Some(&Overview::default()), None].into_iter().flat_map(|o| pages.map(|p| (o, p))) {
                let l = layout(frame(lw, lh), o, &page);
                let mut p = Paint::new(lw, lh);
                draw(&mut p, &l, "Terra", o, &|_| Some(123_456.0), Some(Key::Stuck(1)), &mut |p, _, x, y, s| p.rect(x, y, s, s, [1.0; 4], 0));
                let [x, y, w, h] = l.frame;
                for r in &p.out {
                    let (x0, x1) = ((r.xy[0] + 1.0) / 2.0 * lw, (r.xy[2] + 1.0) / 2.0 * lw);
                    let (y0, y1) = ((1.0 - r.xy[3]) / 2.0 * lh, (1.0 - r.xy[1]) / 2.0 * lh);
                    // (a shadow is a pixel out)
                    assert!(x0 >= x - 0.1 && x1 <= x + w + 4.0 && y0 >= y - 0.1 && y1 <= y + h + 4.0, "{x0} {y0} {x1} {y1} out of {:?}", l.frame);
                }
                assert!(p.out.len() < 1500, "{} rects", p.out.len());
            }
        }
    }

    /// The map's foot speaks of rows only where there are some to click.
    #[test]
    fn the_foot_tells_of_rows_that_are_there() {
        let told = |o: Option<&Overview>, page: Page| foot(&layout(frame(1280.0, 720.0), o, &page));
        let turn = "Drag to turn, wheel to come nearer.";
        assert_eq!(told(None, Page::default()), turn);
        assert_eq!(told(Some(&Overview::default()), Page::default()), turn, "no machines");
        assert_eq!(told(Some(&many(1, 0)), Page::default()), "Click a machine to find it.");
        assert_eq!(told(Some(&many(0, 1)), Page::default()), "Click an item to see its graph.");
        assert_eq!(told(Some(&full()), Page::default()), "Click a machine to find it, an item to see its graph.");
    }

    #[test]
    fn a_row_says_who_and_why() {
        let o = full();
        let said: Vec<(String, String)> = o.stuck.iter().map(|s| (who(s), why(s))).collect();
        assert_eq!(said[0], ("9 machines".into(), "no power".into()));
        assert_eq!(said[2], ("3 x electric furnace".into(), "full of iron ingot".into()));
        assert_eq!(said[3], ("crusher".into(), "no shaft or power".into()));
        // (how many wait on it, as long as the reason stands whole beside it)
        let on = |n: u32, room: f32| holds(&Stuck { holds: n, ..o.stuck[0].clone() }, room);
        assert_eq!([on(34, 500.0), on(34, 100.0), on(34, 20.0), on(0, 500.0)], ["holds up 34", "34 wait", "", ""]);
        assert_eq!([0.0, 0.01, 0.42, 3.0, 12.4, 1234.0, 250_000.0, 3_400_000.0].map(count), ["-", "<0.1", "0.4", "3", "12", "1.2k", "250k", "3.4M"]);
        assert!(short(&Rate { item: 1, made: 10.0, used: 20.0 }) && !short(&Rate { item: 1, made: 0.0, used: 20.0 }), "ore dug by hand is not short");
    }
}
