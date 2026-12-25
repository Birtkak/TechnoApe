//! The map's Factory view (ADR 0592, `engine::factory`; P, or its key along the map's top): beside the globe, how many machines work, which stand still and why, and
//! what is made and used a minute; on it, the machines that stand still. A click on a row shows its nearest machine and marks it in the world.
use crate::hud::{self, Paint};
use crate::menu::Menu;
use crate::nav::{self, Waypoint};
use crate::places::View;
use crate::{globe, App};
use engine::blocks::BLOCKS;
use engine::factory::{Overview, Rate, Stuck, Why};
use engine::items::{Stack, ITEMS};
use engine::net::ToServer;
use engine::world::Block;

/// The panel's width, its place from the right and the top, and a row's height in its two lists.
pub(crate) const W: f32 = 470.0;
const SIDE: f32 = 24.0;
const TOP: f32 = 60.0;
const FOOT: f32 = 44.0;
const HEAD: f32 = 74.0;
const TITLE: f32 = 34.0;
const ROW: f32 = 42.0;
/// Machines that stand still shown at most, and items: what matters most, no list to scroll.
const STUCK: usize = 5;
const RATES: usize = 12;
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
    /// The body asked for, while the view is open, and what the server last told of it.
    asked: Option<u16>,
    pub told: Option<Overview>,
    /// The machine a row was clicked for: marked in the world until one is there.
    pub mark: Option<Waypoint>,
}

/// Where the panel's parts lie.
pub(crate) struct Layout {
    pub frame: [f32; 4],
    pub stuck: Vec<[f32; 4]>,
    pub rates: Vec<[f32; 4]>,
}

/// The panel's place on a `lw` x `lh` page.
pub(crate) fn frame(lw: f32, lh: f32) -> [f32; 4] {
    [lw - W - SIDE, TOP, W, lh - TOP - FOOT]
}

/// The panel in the rectangle `frame` for `stuck` and `rates` rows, as many of each as fit. Its `stuck` rows are what a click acts on.
pub(crate) fn layout(frame: [f32; 4], stuck: usize, rates: usize) -> Layout {
    let [x, top, w, h] = frame;
    let rows = |y: f32, n: usize| (0..n).map(|k| [x + 8.0, y + ROW * k as f32, w - 16.0, ROW - 4.0]).collect::<Vec<_>>();
    let s = stuck.min(STUCK);
    let at = top + HEAD + TITLE;
    let y = at + ROW * s.max(1) as f32 + TITLE;
    let r = rates.min(RATES).min(((top + h - y - 6.0) / ROW).max(0.0) as usize);
    Layout { frame, stuck: rows(at, s), rates: rows(y, r) }
}

/// What a machine that stands still says of itself.
pub(crate) fn why(s: &Stuck) -> String {
    let item = (s.item != 0).then(|| ITEMS.name(s.item));
    match (s.why, item) {
        (Why::NoPower, _) => "no power".into(),
        (Why::Slow, _) => "slow: too little power".into(),
        (Why::NoShaft, _) => "no shaft or power".into(),
        // (only one looked at says these)
        (Why::NoTurn | Why::NoMould | Why::More | Why::Wrong | Why::Part | Why::NoAir, _) => s.why.needs(item).to_lowercase(),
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

/// A count a minute in few digits: 0.4, 12, 1.2k.
pub(crate) fn count(v: f32) -> String {
    match v {
        v if v <= 0.0 => "-".into(),
        v if v < 0.05 => "<0.1".into(),
        v if v < 9.95 => format!("{v:.1}").trim_end_matches(".0").to_string(),
        v if v < 999.5 => format!("{v:.0}"),
        v if v < 99_950.0 => format!("{:.1}k", v / 1000.0),
        v => format!("{:.0}k", v / 1000.0),
    }
}

/// An item made here that runs short: more of it goes than comes.
pub(crate) fn short(r: &Rate) -> bool {
    r.made > 0.0 && r.used > r.made * 1.1
}

fn fit(s: &str, w: f32, px: f32) -> String {
    let cols = (w / (hud::ADV * px)).floor().max(0.0) as usize;
    if s.chars().count() <= cols { s.to_string() } else { s.chars().take(cols.saturating_sub(2)).chain("..".chars()).collect() }
}

/// The panel: `o` None until the server has told; `far` how far each stuck row's nearest machine is; `lit` the stuck row under the pointer.
pub(crate) fn draw(p: &mut Paint, l: &Layout, name: &str, o: Option<&Overview>, far: &dyn Fn(&Stuck) -> Option<f64>, lit: Option<usize>, look: &mut dyn FnMut(&mut Paint, u16, f32, f32, f32)) {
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
    let more = o.stuck.iter().skip(l.stuck.len()).map(|s| s.n).sum::<u32>();
    if more > 0 {
        right(p, x + w - 12.0, y + HEAD + 9.0, &format!("and {more} more"), DIM);
    }
    if o.stuck.is_empty() {
        p.text_px(x + 12.0, y + HEAD + TITLE + 10.0, "Nothing: all of it runs.", GOOD, px);
    }
    let slot = |p: &mut Paint, r: &[f32; 4]| p.rect(r[0] + 2.0, r[1] + 2.0, 34.0, 34.0, [0.0, 0.0, 0.0, 0.35], 0);
    for (k, (r, s)) in l.stuck.iter().zip(&o.stuck).enumerate() {
        p.rect(r[0], r[1], r[2], r[3], if lit == Some(k) { [0.30, 0.17, 0.14, 1.0] } else { [0.17, 0.10, 0.10, 0.9] }, 0);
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
        right(p, r[0] + r[2] - 8.0, r[1] + 2.0, &away, DIM);
    }

    let y = l.stuck.last().map_or(y + HEAD + TITLE + ROW, |r| r[1] + ROW);
    title(p, y, "EACH MINUTE");
    let (made_x, used_x) = (x + w - 112.0, x + w - 16.0);
    right(p, made_x, y + 9.0, "MADE", GOOD);
    right(p, used_x, y + 9.0, "USED", USED);
    if o.rates.is_empty() {
        p.text_px(x + 12.0, y + TITLE + 10.0, "Nothing yet.", DIM, px);
    }
    for (r, v) in l.rates.iter().zip(&o.rates) {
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
        let want = self.factory_on().then_some(self.globe.body as u16);
        if want != self.factory.asked {
            self.link.send(ToServer::Factory { open: want.is_some(), body: want });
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
        self.factory_told().map_or_else(|| layout(frame(lw, lh), 0, 0), |o| layout(frame(lw, lh), o.stuck.len(), o.rates.len()))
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
        if let Some(r) = self.factory_layout(lw, lh).stuck.get(k).filter(|_| self.factory_on()) {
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
        let lit = l.stuck.iter().position(|r| px >= r[0] && px < r[0] + r[2] && py >= r[1] && py < r[1] + r[3]);
        let me = self.me.pos;
        let near = self.world.nearest(me) == b;
        draw(p, &l, &body.name, o, &|s| near.then(|| self.world.block_centre(s.at).distance(me)), lit, &mut |p, i, x, y, size| self.look_of(p, Stack::new(i, 1), x, y, size, season));
    }
}

#[cfg(test)]
mod tests {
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

    /// The panel's rows lie in it and apart, at the smallest page and a large one, clear of the bodies' column.
    #[test]
    fn the_panels_rows_lie_apart_inside_it() {
        for (lw, lh) in [(1280.0, 720.0), (1706.0, 960.0), (2560.0, 1440.0)] {
            for (s, r) in [(0, 0), (1, 3), (100, 100)] {
                let l = layout(frame(lw, lh), s, r);
                assert!(l.frame[0] > 288.0 && l.frame[0] + l.frame[2] <= lw && l.frame[1] + l.frame[3] <= lh);
                let all: Vec<_> = l.stuck.iter().chain(&l.rates).collect();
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
            let l = layout(frame(lw, lh), o.stuck.len(), o.rates.len());
            for o in [Some(&o), Some(&Overview::default()), None] {
                let mut p = Paint::new(lw, lh);
                draw(&mut p, &l, "Terra", o, &|_| Some(123_456.0), Some(1), &mut |p, _, x, y, s| p.rect(x, y, s, s, [1.0; 4], 0));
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
        assert_eq!([0.0, 0.01, 0.42, 3.0, 12.4, 1234.0, 250_000.0].map(count), ["-", "<0.1", "0.4", "3", "12", "1.2k", "250k"]);
        assert!(short(&Rate { item: 1, made: 10.0, used: 20.0 }) && !short(&Rate { item: 1, made: 0.0, used: 20.0 }), "ore dug by hand is not short");
    }
}
