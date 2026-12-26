//! Pinned recipes: what a recipe takes, on the screen while you play, so nobody goes back into the recipe window to
//! read it again. The pin on a recipe's row, or the pin key over an item, puts it up; the same again takes it down, and
//! Shift with it asks for one make more. A pin counts what comes into the pack and goes by itself once all of it did.
//! Kept in a file beside the settings, as the favourites are.
use crate::app::App;
use crate::book::{fit, needs_of, station_of, way_card, CARD, DONE, LINE_H, TEXT};
use crate::gather::{gives, Gather};
use crate::hud;
use crate::inventory::{cap, Card};
use engine::items::{Slot, Stack, ITEMS};
use engine::notice::{Notice, Tone};
use engine::recipes::RECIPES;

/// The most recipes pinned at once: one more takes the oldest down.
pub(crate) const MOST: usize = 4;
/// The most makes asked of one pin.
const MAKES: u32 = 99;
/// A pin's row of pictures and counts, where there is no room for a line a thing.
const ROW_H: f32 = 28.0;
const PAD: f32 = 8.0;
/// The most rows of what is still to be gathered.
const RAW_ROWS: f32 = 3.0;
/// Half the hotbar's pane.
const HOTBAR_HALF: f32 = 268.0;
const DIM: [f32; 4] = [0.76, 0.81, 0.88, 1.0];

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Pin {
    pub card: Card,
    pub makes: u32,
    /// How many of what it makes came in since it was pinned.
    pub got: u32,
}

impl Pin {
    fn wants(&self) -> u32 {
        self.makes * gives(self.card).1 as u32
    }

    /// The makes still to do.
    fn left(&self) -> u32 {
        (self.wants() - self.got.min(self.wants())).div_ceil(gives(self.card).1.max(1) as u32)
    }
}

fn name(c: Card) -> &'static str {
    match c {
        Card::Craft(k) => &RECIPES.rows[k].name,
        Card::Work(k) => &RECIPES.works[k].name,
    }
}

#[derive(Default)]
pub(crate) struct Pins {
    pub list: Vec<Pin>,
    pub file: Option<String>,
    /// Lines of the file that name no recipe (renamed, or a newer game's), written back as read.
    pub unknown: Vec<String>,
    /// The slots as the server told them last; none: the next are only where counting starts from (a join, another body).
    pub told: Option<Vec<Slot>>,
    /// What the pins take out of the world, and the makes and things held it was worked out for.
    pub raw: std::cell::RefCell<(Vec<(Card, u32)>, Vec<(u16, u32)>, Gather)>,
}

impl Pins {
    /// What the pins still take out of the world with `held` in the pack, worked out anew only as either changes.
    fn gather(&self, held: Vec<(u16, u32)>) -> Gather {
        let makes: Vec<_> = self.list.iter().map(|q| (q.card, q.left())).collect();
        let mut raw = self.raw.borrow_mut();
        if raw.0 != makes || raw.1 != held {
            let g = Gather::of(&makes, &held);
            *raw = (makes, held, g);
        }
        raw.2.clone()
    }

    pub(crate) fn has(&self, c: Card) -> bool {
        self.list.iter().any(|p| p.card == c)
    }

    /// The pin over recipe `c`: put up, taken down, or with `more` asked for one make more.
    pub(crate) fn press(&mut self, c: Card, more: bool) {
        match self.list.iter().position(|p| p.card == c) {
            Some(k) if more => self.list[k].makes = (self.list[k].makes + 1).min(MAKES),
            Some(k) => _ = self.list.remove(k),
            None => {
                if self.list.len() >= MOST {
                    self.list.remove(0);
                }
                self.list.push(Pin { card: c, makes: 1, got: 0 });
            }
        }
    }

    /// The slots went from `was` to `now`: what came in counts for the pins, and those with all of it are taken down and
    /// given back.
    pub(crate) fn came(&mut self, was: &[Slot], now: &[Slot]) -> Vec<Pin> {
        for p in &mut self.list {
            let item = gives(p.card).0;
            let n = |s: &[Slot]| s.iter().flatten().filter(|s| s.item == item).map(|s| s.n as u32).sum::<u32>();
            p.got += n(now).saturating_sub(n(was));
        }
        let (made, left) = std::mem::take(&mut self.list).into_iter().partition(|p| p.left() == 0);
        self.list = left;
        made
    }

    /// The file: the makes still to do and the recipe's name, a line a pin.
    fn text(&self) -> String {
        self.list.iter().map(|p| format!("{} {}\n", p.left(), name(p.card))).chain(self.unknown.iter().map(|l| format!("{l}\n"))).collect()
    }

    pub(crate) fn parse(s: &str) -> Pins {
        let mut pins = Pins::default();
        for l in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let pin = l.split_once(' ').and_then(|(n, r)| Some((n.parse::<u32>().ok()?, named(r.trim())?)));
            match pin {
                Some((n, card)) if !pins.has(card) && pins.list.len() < MOST => pins.list.push(Pin { card, makes: n.clamp(1, MAKES), got: 0 }),
                Some(_) => {}
                None => pins.unknown.push(l.to_string()),
            }
        }
        pins
    }

    pub(crate) fn save(&self) -> Result<(), String> {
        self.file.as_ref().map_or(Ok(()), |f| crate::inventory::save_list(f, &self.text()).map_err(|e| format!("the pinned recipes could not be saved to {f}: {e}")))
    }
}

fn named(n: &str) -> Option<Card> {
    let craft = RECIPES.rows.iter().position(|r| r.name == n).map(Card::Craft);
    craft.or_else(|| RECIPES.works.iter().position(|w| w.name == n).map(Card::Work))
}

/// How high the pins stand: a line a thing by name, or (`names` false) a row of pictures.
fn height(all: &[(Pin, Vec<(u16, u32, u32)>)], names: bool) -> f32 {
    all.iter().map(|(_, need)| 2.0 * LINE_H + if names { need.len() as f32 * LINE_H } else { ROW_H } + PAD).sum::<f32>() + PAD
}

/// What is to be gathered in rows `w` wide, `most` of them: each item, its count and where in the row it stands.
fn raw_rows(g: &Gather, w: f32, most: f32) -> Vec<Vec<(u16, String, f32)>> {
    let wide = |s: &str| 28.0 + s.chars().count() as f32 * hud::ADV * TEXT;
    let (mut rows, mut cx): (Vec<Vec<_>>, f32) = (Vec::new(), 0.0);
    if !g.parts || most < 1.0 {
        return rows;
    }
    for &(item, n) in &g.find {
        let s = n.to_string();
        if rows.is_empty() || cx + wide(&s) > w {
            if rows.len() as f32 >= most.min(RAW_ROWS) {
                break;
            }
            rows.push(Vec::new());
            cx = 0.0;
        }
        let at = cx;
        cx += wide(&s) + 14.0;
        rows.last_mut().unwrap().push((item, s, at));
    }
    rows
}

/// The pinned recipes at the right edge from `y` down, ending over `foot`: each with its picture, how many, where it is made
/// (`fire`: whether one burns here) and what it takes, held of needed. By name where they all fit, else as pictures; what then
/// still does not fit is left out.
/// Under them, where it still fits, what all of them take out of the world (`gather`), as pictures and counts.
/// Returns its rect, none with nothing pinned.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(pins: &Pins, gather: &Gather, p: &mut hud::Paint, y: f32, foot: f32, fire: bool, held: &dyn Fn(u16) -> u32, look: &mut dyn FnMut(&mut hud::Paint, u16, f32, f32, f32)) -> Option<[f32; 4]> {
    let mut all: Vec<_> = pins.list.iter().map(|q| (*q, needs_of(q.card, q.left(), held))).collect();
    let names = height(&all, true) <= foot - y;
    while !names && !all.is_empty() && height(&all, false) > foot - y {
        all.remove(0);
    }
    if all.is_empty() {
        return None;
    }
    let (w, pinned) = (CARD.0, height(&all, names));
    let x = p.w - w - 12.0;
    let raw = raw_rows(gather, w - 24.0, ((foot - y - pinned - LINE_H) / ROW_H).floor());
    let h = pinned + if gather.parts && foot - y - pinned >= LINE_H { LINE_H + raw.len() as f32 * ROW_H } else { 0.0 };
    hud::glass(p, x, y, w, h);
    p.rect(x, y, 3.0, h, hud::CYAN, 0);
    let cols = |w: f32| (w / (hud::ADV * TEXT)).floor() as usize;
    let mut at = y + PAD;
    for (k, (q, need)) in all.iter().enumerate() {
        if k > 0 {
            p.rect(x + 12.0, at - PAD / 2.0 - 1.0, w - 24.0, 1.0, [1.0, 1.0, 1.0, 0.1], 0);
        }
        let (item, n) = gives(q.card);
        let ready = need.iter().all(|n| n.2 >= n.1);
        look(p, item, x + 12.0, at + 4.0, 32.0);
        let many = q.left() * n as u32;
        let title = if many > 1 { format!("{many} x {}", ITEMS.name(item)) } else { cap(ITEMS.name(item)) };
        p.text_px(x + 54.0, at, &fit(&title, cols(w - 62.0)), [1.0; 4], TEXT);
        let place = station_of(q.card, fire).unwrap_or_default();
        let (line, ink) = if ready { (format!("Ready. {place}"), DONE) } else { (place, DIM) };
        p.text_px(x + 54.0, at + LINE_H, &fit(&line, cols(w - 62.0)), ink, TEXT);
        at += 2.0 * LINE_H;
        let mut cx = x + 14.0;
        for &(item, n, have) in need {
            let (s, ink) = (format!("{have}/{n}"), if have >= n { DONE } else { [1.0; 4] });
            let sw = s.chars().count() as f32 * hud::ADV * TEXT;
            if names {
                look(p, item, x + 20.0, at + 1.0, 16.0);
                p.text_px(x + 54.0, at, &fit(ITEMS.name(item), cols(w - 62.0 - sw - 12.0)), if have >= n { DONE } else { DIM }, TEXT);
                p.text_px(x + w - 10.0 - sw, at, &s, ink, TEXT);
                at += LINE_H;
            } else if cx + 28.0 + sw <= x + w - 8.0 {
                look(p, item, cx, at, 24.0);
                p.text_px(cx + 28.0, at + 4.0, &s, ink, TEXT);
                cx += 28.0 + sw + 14.0;
            }
        }
        at += if names { PAD } else { ROW_H + PAD };
    }
    if h > pinned {
        p.rect(x + 12.0, at - PAD / 2.0 - 1.0, w - 24.0, 1.0, [1.0, 1.0, 1.0, 0.1], 0);
        let out = gather.find.len() - raw.iter().map(Vec::len).sum::<usize>();
        let (s, ink) = match (gather.find.len(), out) {
            (0, _) => ("You hold all it takes".to_string(), DONE),
            (_, 0) => ("Still to gather".to_string(), DIM),
            (_, out) => (format!("Still to gather, +{out} kinds"), DIM),
        };
        p.text_px(x + 14.0, at, &fit(&s, cols(w - 24.0)), ink, TEXT);
        at += LINE_H;
        for row in &raw {
            for (item, s, cx) in row {
                look(p, *item, x + 12.0 + cx, at, 24.0);
                p.text_px(x + 12.0 + cx + 28.0, at + 4.0, s, [1.0; 4], TEXT);
            }
            at += ROW_H;
        }
    }
    Some([x, y, w, h])
}

/// Where the room for the pins ends: over the screen's foot, or over the hotbar and its bars on a screen too narrow for both.
pub(crate) fn foot(w: f32, h: f32) -> f32 {
    if w >= 2.0 * (HOTBAR_HALF + CARD.0 + 12.0) { h - 24.0 } else { h - 160.0 }
}

impl App {
    /// The pin key over an item: its recipe, the one its own page shows.
    pub(crate) fn pin_item(&mut self, item: u16, more: bool) {
        if let Some(c) = way_card(item) {
            self.pin_card(c, more);
        }
    }

    pub(crate) fn pin_card(&mut self, c: Card, more: bool) {
        self.pins.press(c, more);
        // (what is held now is where its count starts)
        self.pins.told.get_or_insert_with(|| self.inv.clone());
        self.pins_save();
    }

    fn pins_save(&mut self) {
        if let Err(e) = self.pins.save() {
            self.note(e);
        }
    }

    /// The server told the slots: what came in since it last did counts for the pins.
    pub(crate) fn pins_told(&mut self, now: &[Slot]) {
        if self.pins.list.is_empty() || self.creative {
            self.pins.told = None;
            return;
        }
        let Some(was) = self.pins.told.replace(now.to_vec()) else { return };
        let before = self.pins.text();
        let made = self.pins.came(&was, now);
        for q in &made {
            let (item, _) = gives(q.card);
            self.notices.put(Notice::new(Tone::Good, format!("pin:{item}"), "Pinned recipe done", format!("{} x {}", q.wants(), ITEMS.name(item))), std::time::Instant::now());
        }
        // (the file holds whole makes: nothing is written for a part of one)
        if before != self.pins.text() {
            self.pins_save();
        }
    }

    /// The pinned recipes under the goal's card, whose foot is `under`; survival's, as creative takes nothing, and not at a helm,
    /// where the ship's own drawings stand there.
    /// Returns where they end.
    pub(crate) fn pins_draw(&self, p: &mut hud::Paint, under: f32, season: (f64, f64)) -> f32 {
        if !self.spawned || self.dead.is_some() || self.creative || self.spectator || self.helm.is_some() || self.pins.list.is_empty() {
            return under;
        }
        let held = |i: u16| self.inv.iter().flatten().filter(|s| s.item == i).map(|s| s.n as u32).sum();
        let gather = self.pins.gather(self.inv.iter().flatten().map(|s| (s.item, s.n as u32)).collect());
        draw(&self.pins, &gather, p, under, foot(p.w, p.h), !self.world.airless(self.world.block_at(self.me.pos)), &held, &mut |p, item, x, y, size| self.look_of(p, Stack::new(item, 1), x, y, size, season))
            .map_or(under, |r| r[1] + r[3] + 8.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: &str) -> u16 {
        ITEMS.named(n).unwrap()
    }

    fn slots(v: &[(&str, u16)]) -> Vec<Slot> {
        v.iter().map(|(n, k)| Some(Stack::new(item(n), *k))).collect()
    }

    #[test]
    fn a_pin_goes_up_asks_for_more_and_comes_down() {
        let mut p = Pins::default();
        let bench = way_card(item("workbench")).unwrap();
        p.press(bench, false);
        assert_eq!((p.list.len(), p.list[0].makes), (1, 1));
        p.press(bench, true);
        assert_eq!(p.list[0].makes, 2, "Shift: one make more");
        p.press(bench, false);
        assert!(p.list.is_empty());
        p.press(bench, true);
        assert_eq!(p.list[0].makes, 1, "Shift on one not pinned puts it up");
        let cards: Vec<Card> = (0..MOST).map(Card::Work).collect();
        cards.iter().for_each(|c| p.press(*c, false));
        assert!(p.list.len() == MOST && !p.has(bench), "the oldest made room");
        assert!(way_card(item("flint")).is_none(), "what is only found has no recipe to pin");
    }

    #[test]
    fn a_pin_counts_what_comes_in_and_goes_when_all_of_it_did() {
        let mut p = Pins::default();
        let ladder = way_card(item("ladder")).unwrap();
        let n = gives(ladder).1;
        assert!(n > 1, "a make gives several");
        p.press(ladder, false);
        p.press(ladder, true);
        let (none, one, two) = (slots(&[("flint", 3)]), slots(&[("ladder", n)]), slots(&[("flint", 3), ("ladder", 2 * n)]));
        assert!(p.came(&none, &one).is_empty());
        assert_eq!(p.list[0].left(), 1, "one make of two is in");
        assert!(p.came(&one, &none).is_empty() && p.list[0].left() == 1, "used up again: it was made all the same");
        // moved about, nothing came in
        assert!(p.came(&two, &slots(&[("ladder", 2 * n), ("flint", 3)])).is_empty() && p.list[0].left() == 1);
        assert_eq!(p.came(&one, &two).len(), 1, "all of it: given back as done");
        assert!(p.list.is_empty());
    }

    /// Every recipe comes back out of the file as itself, and a line of a newer game's stays in it.
    #[test]
    fn the_file_keeps_each_recipe_and_what_it_does_not_know() {
        for c in (0..RECIPES.rows.len()).map(Card::Craft).chain((0..RECIPES.works.len()).map(Card::Work)) {
            let p = Pins { list: vec![Pin { card: c, makes: 3, got: 0 }], ..Default::default() };
            assert_eq!(Pins::parse(&p.text()).list, p.list, "{}", name(c));
        }
        let p = Pins::parse("2 workbench\n4 no such thing\nworkbench\n1 workbench\n");
        assert_eq!(p.list.len(), 1);
        assert_eq!(p.text(), "2 workbench\n4 no such thing\nworkbench\n");
    }

    /// A work the campfire and the electric oven both do is made in the one that goes where you stand.
    #[test]
    fn a_pin_names_a_fire_where_there_is_air_and_the_oven_where_there_is_none() {
        use engine::world::World;
        let mut w = World::new(256, 64, 1);
        let b = w.block_at(w.bodies[0].stand_point(glam::DVec3::Y));
        let place = |w: &World, b, n: &str| station_of(way_card(item(n)).unwrap(), !w.airless(b)).unwrap();
        for (n, fire, none) in [("rubber", "In a campfire", "In an electric oven"), ("glass", "In a bloomery", "In an electric furnace"), ("copper ingot", "In a crucible", "In a crucible")] {
            w.gases.clear();
            assert_eq!(place(&w, b, n), fire, "{n} on Terra");
            let up = engine::world::Block { pos: b.pos + glam::IVec3::Z * 20_000, ..b };
            assert_eq!(place(&w, up, n), none, "{n} far over its air");
            let mut g = w.rows[0].gases.unwrap();
            g.mix[engine::gas::O2] = 0.002;
            w.gases = vec![Some(g)];
            assert_eq!(place(&w, b, n), none, "{n} where nothing burns");
        }
    }

    /// The card at every window: on the screen, its text inside it, over its foot; by name with room, else in pictures.
    #[test]
    fn the_pins_stand_on_the_screen_at_every_size() {
        let mut p = Pins::default();
        // the recipes that take the most things
        let mut cards: Vec<Card> = (0..RECIPES.rows.len()).map(Card::Craft).chain((0..RECIPES.works.len()).map(Card::Work)).collect();
        cards.sort_by_key(|c| std::cmp::Reverse(needs_of(*c, 1, &|_| 0).len()));
        cards.iter().take(MOST).for_each(|c| p.press(*c, false));
        p.list[0].makes = MAKES;
        let gather = p.gather(vec![]);
        assert!(gather.parts && gather.find.len() > 5);
        for (_, _, _, lw, lh) in crate::ui_fit::ui_sizes() {
            let mut q = hud::Paint::new(lw, lh);
            let (top, foot) = (260.0, foot(lw, lh));
            let mut pictures = 0;
            let Some([x, y, w, h]) = draw(&p, &gather, &mut q, top, foot, true, &|_| 1234, &mut |_, _, _, _, _| pictures += 1) else {
                assert!(foot - top < 100.0, "{lw}x{lh}: nothing shown with room");
                continue;
            };
            assert!(x >= 0.0 && x + w <= lw && y >= top && y + h <= foot + 0.01, "{lw}x{lh}: {:?}", [x, y, w, h]);
            let bar = crate::hud::layer(lw, lh, &std::array::from_fn::<_, 9, _>(|_| None), 0, false, None, None, &mut |_, _, _, _, _| {});
            // (side by side with it at 1280: the panes' edges may touch)
            let clear = |r: &hud::Rect| (r.xy[2] + 1.0) / 2.0 * lw <= x + 3.1 || (1.0 - r.xy[3]) / 2.0 * lh >= y + h;
            let over = bar.iter().find(|r| !clear(r)).map(|r| [(r.xy[0] + 1.0) / 2.0 * lw, (1.0 - r.xy[3]) / 2.0 * lh, (r.xy[2] + 1.0) / 2.0 * lw, (1.0 - r.xy[1]) / 2.0 * lh]);
            assert!(over.is_none(), "{lw}x{lh}: {:?} over the hotbar's {over:?}", [x, y, w, h]);
            for r in q.out.iter().filter(|r| r.glyph != 0) {
                let (l, t) = ((r.xy[0] + 1.0) / 2.0 * lw, (1.0 - r.xy[3]) / 2.0 * lh);
                let (e, b) = ((r.xy[2] + 1.0) / 2.0 * lw, (1.0 - r.xy[1]) / 2.0 * lh);
                assert!(l >= x - 0.1 && e <= x + w + 2.1 && t >= y - 0.1 && b <= y + h + 2.1, "{lw}x{lh}: a letter at {l},{t} out of the card");
            }
            assert!(pictures > 1);
        }
        // a small one by name with its count, green once held
        let mut p = Pins::default();
        p.press(way_card(item("workbench")).unwrap(), false);
        let tall = |held: u32| {
            let mut q = hud::Paint::new(1280.0, 720.0);
            let r = draw(&p, &p.gather(vec![]), &mut q, 260.0, 696.0, true, &|_| held, &mut |_, _, _, _, _| {}).unwrap();
            (r[3], q.out.iter().filter(|g| g.glyph != 0 && g.colour == DONE).count())
        };
        assert_eq!(tall(0).1, 0);
        assert!(tall(99).1 > 0, "Ready is green");
        assert!(draw(&Pins::default(), &Gather::default(), &mut hud::Paint::new(1280.0, 720.0), 260.0, 696.0, true, &|_| 0, &mut |_, _, _, _, _| {}).is_none());
    }
}
