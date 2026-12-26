//! The map's Factory view (ADR 0592, `engine::factory`; P, or its key along the map's top): beside the globe, how many machines work, which stand still and why, and
//! what is made and used a minute; on it, the machines that stand still. A click on a row shows its nearest machine and marks it in the world, one on an
//! item what was made and used of it over time.
use crate::hud::{self, Paint};
use crate::menu::Menu;
use crate::nav::{self, Waypoint};
use crate::places::View;
use crate::{globe, App};
use engine::blocks::BLOCKS;
use engine::factory::{Overview, Rate, Stuck, Why};
use engine::items::{Stack, ITEMS};
use engine::net::ToServer;
use engine::output::{Graph, POINTS};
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
/// The height of a key on an item's page.
const KEY: f32 = 30.0;
/// The keys of the graph's spans (`engine::output::SPANS`), and where each begins.
const SPANS: [(&str, &str); 3] = [("10 min", "10 min ago"), ("1 hour", "1 hour ago"), ("10 hours", "10 hours ago")];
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
    /// Parts of a row the wheel has turned (a trackpad's small steps).
    wheel: f64,
}

/// What a click on the panel does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Key {
    /// Row k of the machines that stand still; the item's page; back from it; its span.
    Stuck(usize),
    Item(u16),
    Back,
    Span(usize),
}

/// Where the panel's parts lie: rows of the overview's lists by their place in them, and an item's page.
pub(crate) struct Layout {
    pub frame: [f32; 4],
    pub stuck: Vec<(usize, [f32; 4])>,
    pub rates: Vec<(usize, [f32; 4])>,
    item: Option<ItemPage>,
}

struct ItemPage {
    item: u16,
    span: usize,
    back: [f32; 4],
    spans: [[f32; 4]; SPANS.len()],
    graph: [f32; 4],
}

impl Layout {
    /// What there is to click, and where.
    pub(crate) fn keys(&self, o: Option<&Overview>) -> Vec<(Key, [f32; 4])> {
        let rates = o.map_or(&[][..], |o| &o.rates);
        let page = self.item.iter().flat_map(|i| std::iter::once((Key::Back, i.back)).chain(i.spans.iter().enumerate().map(|(k, r)| (Key::Span(k), *r))));
        let rows = self.stuck.iter().map(|(k, r)| (Key::Stuck(*k), *r)).chain(self.rates.iter().filter_map(|(k, r)| Some((Key::Item(rates.get(*k)?.item), *r))));
        page.chain(rows).collect()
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
    let Some(o) = o.filter(|o| !o.asleep && (o.machines > 0 || !o.rates.is_empty())) else { return Layout { frame, stuck: Vec::new(), rates: Vec::new(), item: None } };
    if let Some(item) = page.item {
        // (the graph has what its rows under it leave)
        let (y, foot) = (top + 152.0, 24.0 + TITLE + ROW * OF_ITEM as f32 + 6.0);
        let each = (w - 24.0) / SPANS.len() as f32;
        let graph = [x + 12.0, y + KEY + 8.0, w - 24.0, (top + h - y - KEY - 8.0 - foot).max(60.0)];
        let of = graph[1] + graph[3] + 24.0 + TITLE;
        let mut about = o.stuck.iter().enumerate().filter(|(_, s)| s.item == item).map(|(k, _)| k).take(OF_ITEM.min(room(of)));
        let page = ItemPage { item, span: page.span.min(SPANS.len() - 1), back: [x + 8.0, top + 8.0, w - 16.0, KEY], spans: std::array::from_fn(|k| [x + 12.0 + each * k as f32, y, each - 4.0, KEY]), graph };
        return Layout { frame, stuck: rows(of, &mut about), rates: Vec::new(), item: Some(page) };
    }
    let list = |n: usize, most: usize, from: usize| {
        let from = from.min(n.saturating_sub(most));
        from..n.min(from + most)
    };
    let at = top + HEAD + TITLE;
    let stuck = rows(at, &mut list(o.stuck.len(), STUCK, page.stuck));
    let y = at + ROW * stuck.len().max(1) as f32 + TITLE;
    Layout { frame, stuck, rates: rows(y, &mut list(o.rates.len(), room(y), page.rates)), item: None }
}

/// Which of a list's `n` rows are seen, as a bar at the right of them; none when all are.
fn bar(p: &mut Paint, rows: &[(usize, [f32; 4])], n: usize) {
    let (Some((from, a)), Some((_, b))) = (rows.first(), rows.last()) else { return };
    if rows.len() < n {
        let (x, h) = (a[0] + a[2] + 2.0, b[1] + b[3] - a[1]);
        p.rect(x, a[1], 3.0, h, [1.0, 1.0, 1.0, 0.10], 0);
        p.rect(x, a[1] + h * *from as f32 / n as f32, 3.0, h * rows.len() as f32 / n as f32, [1.0, 1.0, 1.0, 0.55], 0);
    }
}

/// What a machine that stands still says of itself.
pub(crate) fn why(s: &Stuck) -> String {
    let item = (s.item != 0).then(|| ITEMS.name(s.item));
    match (s.why, item) {
        (Why::NoPower, _) => "no power".into(),
        (Why::Slow, _) => "slow: too little power".into(),
        (Why::NoShaft, _) => "no shaft or power".into(),
        // (only one looked at says these)
        (Why::NoTurn | Why::NoMould | Why::More | Why::Wrong | Why::Part | Why::NoAir | Why::NoEnd, _) => s.why.needs(item).to_lowercase(),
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
        (Why::NoMethane, _) => "must touch liquid methane".into(),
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
    p.text_px(x + 6.0, y + 4.0, &format!("{} a minute", count(most)), DIM, hud::PX);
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
        p.rect(r[0], r[1], 2.0, r[3], BAD, 0);
        slot(p, r);
        if s.machine != 0 {
            look(p, s.machine, r[0] + 3.0, r[1] + 3.0, 32.0);
        } else {
            hud::icon(p, r[0] + 19.0, r[1] + 19.0, 11.0, 1, BAD);
        }
        let away = far(s).map_or(String::new(), nav::far_text);
        let room = r[2] - 44.0 - hud::text_width(&away) - 16.0;
        p.text_px(r[0] + 44.0, r[1] + 2.0, &fit(&who(s), room, px), INK, px);
        p.text_px(r[0] + 44.0, r[1] + 20.0, &fit(&why(s), r[2] - 48.0, px), BAD, px);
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
    if o.machines == 0 && o.rates.is_empty() {
        p.text_px(x + 12.0, y + 14.0, &fit(&format!("No machines on {name}"), w - 24.0, px * 1.5), INK, px * 1.5);
        return p.text_px(x + 12.0, y + 44.0, "What you build is counted here.", DIM, px);
    }
    if let Some(i) = &l.item {
        let g = o.graph.as_ref().filter(|g| g.item == i.item);
        let r = o.rates.iter().find(|r| r.item == i.item).copied().unwrap_or(Rate { item: i.item, made: 0.0, used: 0.0 });
        let key = |p: &mut Paint, k: Key, r: [f32; 4], s: &str, on: bool| {
            p.rect(r[0], r[1], r[2], r[3], if on { [0.16, 0.34, 0.46, 1.0] } else if lit == Some(k) { [0.20, 0.25, 0.32, 1.0] } else { [0.12, 0.15, 0.20, 1.0] }, 0);
            p.text_px((r[0] + (r[2] - hud::text_width(s)) / 2.0).round(), r[1] + 7.0, s, INK, px);
        };
        key(p, Key::Back, i.back, "Back to all items", false);
        p.rect(x + 12.0, y + 46.0, 40.0, 40.0, [0.0, 0.0, 0.0, 0.35], 0);
        look(p, i.item, x + 16.0, y + 50.0, 32.0);
        p.text_px(x + 62.0, y + 56.0, &fit(ITEMS.name(i.item), w - 74.0, px * 1.5), INK, px * 1.5);
        // now, a minute, and since the first machine
        let ever = g.map_or("..".into(), |g| all_of(g.ever.0));
        for (k, (s, v, c)) in [("made / min", count(r.made), GOOD), ("used / min", count(r.used), USED), ("made in all", ever, INK)].into_iter().enumerate() {
            let x = x + 12.0 + 150.0 * k as f32;
            let big = if hud::text_width(&v) * 1.5 > w - 24.0 - 300.0 { px } else { px * 1.5 };
            p.text_px(x, y + 96.0, &v, c, big);
            p.text_px(x, y + 122.0, s, DIM, px);
        }
        for (k, r) in i.spans.iter().enumerate() {
            key(p, Key::Span(k), *r, SPANS[k].0, k == i.span);
        }
        let [gx, gy, gw, gh] = i.graph;
        match g {
            Some(g) => graph(p, i.graph, g, i.span),
            None => p.rect(gx, gy, gw, gh, [0.0, 0.0, 0.0, 0.35], 0),
        }
        p.text_px(gx, gy + gh + 4.0, SPANS[i.span].1, DIM, px);
        right(p, gx + gw, gy + gh + 4.0, "now", DIM);
        let y = gy + gh + 24.0;
        title(p, y, "HELD UP");
        if l.stuck.is_empty() {
            p.text_px(x + 12.0, y + TITLE + 10.0, "No machine is held up by it.", GOOD, px);
        }
        return stuck_rows(p, l, o, far, lit, look);
    }
    // the one number that matters: how many of them work
    let all = o.working >= o.machines;
    let n = format!("{} of {}", o.working, o.machines);
    p.text_px(x + 12.0, y + 12.0, &n, if all { GOOD } else { INK }, px * 1.5);
    p.text_px(x + 24.0 + hud::text_width(&n) * 1.5, y + 18.0, "machines work", DIM, px);
    if o.drawn >= 1.0 {
        right(p, x + w - 12.0, y + 18.0, &hud::watts(o.drawn), USED);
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
            Some(Key::Item(i)) => self.factory.page.item = Some(i),
            Some(Key::Back) => self.factory.page.item = None,
            Some(Key::Span(k)) => self.factory.page.span = k,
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
        let n = self.factory_told().map_or((0, 0), |o| (o.stuck.len(), o.rates.len()));
        let page = &mut self.factory.page;
        page.wheel -= y * 2.0;
        let rows = page.wheel.trunc();
        page.wheel -= rows;
        // (from the row seen first: a list grown shorter meanwhile takes no turns in vain)
        let go = |from: Option<usize>, n: usize, shown: usize| (from.unwrap_or(0) as f64 + rows).clamp(0.0, n.saturating_sub(shown) as f64) as usize;
        if page.item.is_some() {
        } else if l.stuck.last().is_some_and(|r| py < r.1[1] + ROW) {
            page.stuck = go(l.stuck.first().map(|r| r.0), n.0, l.stuck.len());
        } else {
            page.rates = go(l.rates.first().map(|r| r.0), n.1, l.rates.len());
        }
        true
    }

    /// factory:item:<name>, factory:span:<k> and factory:rows:<k> (acts=): an item's page, its graph's span, the first item listed.
    pub(crate) fn factory_page(&mut self, s: &str) {
        let page = &mut self.factory.page;
        match s.split_once(':') {
            Some(("item", name)) => page.item = ITEMS.named(name),
            Some(("span", k)) => page.span = k.parse().unwrap_or(0),
            Some(("rows", k)) => page.rates = k.parse().unwrap_or(0),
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn stuck(machine: &str, why: Why, item: &str, n: u32) -> Stuck {
        let id = |s: &str| if s.is_empty() { 0 } else { ITEMS.named(s).unwrap() };
        Stuck { machine: if machine.is_empty() { 0 } else { BLOCKS.id(machine) }, why, item: id(item), n, at: Block { body: 0, face: 0, pos: glam::IVec3::ZERO } }
    }

    fn full() -> Overview {
        let names = ["iron ingot", "copper ingot", "charcoal", "silicon wafer", "bog iron", "steel ingot", "glass", "planks"];
        Overview {
            working: 41,
            machines: 60,
            drawn: 48_000.0,
            stuck: vec![
                stuck("", Why::NoPower, "", 9),
                stuck("industrial assembler", Why::NoInput, "silicon wafer", 4),
                stuck("electric furnace", Why::Full, "iron ingot", 3),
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
        let page = Page { item: Some(iron), span: 1, ..Page::default() };
        let l = layout(frame(1280.0, 720.0), Some(&o), &page);
        assert_eq!(l.stuck.iter().map(|s| s.0).collect::<Vec<_>>(), [2], "the furnaces full of it");
        let keys = l.keys(Some(&o));
        assert_eq!(keys.iter().map(|k| k.0).collect::<Vec<_>>(), [Key::Back, Key::Span(0), Key::Span(1), Key::Span(2), Key::Stuck(2)]);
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

    #[test]
    fn a_row_says_who_and_why() {
        let o = full();
        let said: Vec<(String, String)> = o.stuck.iter().map(|s| (who(s), why(s))).collect();
        assert_eq!(said[0], ("9 machines".into(), "no power".into()));
        assert_eq!(said[2], ("3 x electric furnace".into(), "full of iron ingot".into()));
        assert_eq!(said[3], ("crusher".into(), "no shaft or power".into()));
        assert_eq!([0.0, 0.01, 0.42, 3.0, 12.4, 1234.0, 250_000.0, 3_400_000.0].map(count), ["-", "<0.1", "0.4", "3", "12", "1.2k", "250k", "3.4M"]);
        assert!(short(&Rate { item: 1, made: 10.0, used: 20.0 }) && !short(&Rate { item: 1, made: 0.0, used: 20.0 }), "ore dug by hand is not short");
    }
}
