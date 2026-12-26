//! The small upgrades a player makes for itself ([draft], `engine::boosts`): the journal's Upgrades tab, a card each, and the strip under the goal's
//! card that names one that can be made now.
use crate::app::App;
use crate::book::{self, fit, hint_draw, inside, node, Book, Layout, Target, CARD, DONE, LINE_H, TEXT};
use crate::hud;
use engine::boosts::{Kind, Step, BOOSTS, KINDS};
use engine::items::{Slot, Stack, ITEMS};
use engine::journal::JOURNAL;
use engine::net::ToServer;

/// A card's least width and its height, and what is between two.
const LEAST_W: f32 = 340.0;
const CARD_H: f32 = 170.0;
const GAP: f32 = 10.0;
const PAD: f32 = 12.0;
const DIM: [f32; 4] = [0.76, 0.81, 0.88, 1.0];
const WHITE: [f32; 4] = [0.97, 0.98, 0.99, 1.0];
const HINT: &str = "Yours for good, made from what is in your pack";
const HINT_OFF: &str = "Only as yourself: not through a drone, and not as a spectator";
const HINT_MAKE: &str = "Click: make this upgrade";

fn wide(s: &str) -> f32 {
    s.chars().count() as f32 * hud::ADV * TEXT
}

/// The first row of cards shown when `from` is asked for, and how many a row has.
pub(crate) fn rows(l: &Layout, from: usize) -> (usize, usize) {
    let across = (((room(l)[2] + GAP) / (LEAST_W + GAP)).floor() as usize).clamp(1, 3);
    let down = (((room(l)[3] + GAP) / (CARD_H + GAP)).floor() as usize).max(1);
    (from.min(KINDS.len().div_ceil(across).saturating_sub(down)), across)
}

/// The tab's room: the map's and the page's together.
fn room(l: &Layout) -> [f32; 4] {
    [l.map[0], l.map[1], l.page[0] + l.page[2] - l.map[0], l.map[3]]
}

/// The cards in view, each with its upgrade.
fn cards(b: &Book, l: &Layout) -> Vec<([f32; 4], Kind)> {
    let (r, (from, across)) = (room(l), rows(l, b.boosts_from));
    let w = ((r[2] - (across - 1) as f32 * GAP) / across as f32).floor();
    let at = |i: usize| [r[0] + (i % across) as f32 * (w + GAP), r[1] + (i / across) as f32 * (CARD_H + GAP), w, CARD_H];
    KINDS.iter().skip(from * across).enumerate().map(|(i, k)| (at(i), *k)).take_while(|c| c.0[1] + CARD_H <= r[1] + r[3] || c.0[1] == r[1]).collect()
}

/// A card's button.
fn button(r: [f32; 4]) -> [f32; 4] {
    [r[0] + PAD, r[1] + r[3] - 36.0, r[2] - 2.0 * PAD, 26.0]
}

/// A row of what a step takes, from (`x`, `y`): each thing's picture and how many are held of how many, green once held; the pictures' rects.
fn cost(p: &mut hud::Paint, step: &Step, held: &[Slot], (x, y): (f32, f32), look: &mut dyn FnMut(&mut hud::Paint, u16, f32, f32, f32)) {
    for ((r, item), (_, n)) in cost_at(step, held, (x, y)).into_iter().zip(&step.cost) {
        look(p, item, r[0], r[1], 24.0);
        let have = engine::boosts::held(held, item);
        p.text_px(r[0] + 28.0, r[1] + 4.0, &format!("{have}/{n}"), if have >= *n as u32 { DONE } else { [1.0; 4] }, TEXT);
    }
}

fn cost_at(step: &Step, held: &[Slot], (mut x, y): (f32, f32)) -> Vec<([f32; 4], u16)> {
    step.cost
        .iter()
        .map(|&(item, n)| {
            let r = [x, y, 24.0, 24.0];
            x += 28.0 + wide(&format!("{}/{n}", engine::boosts::held(held, item))) + 14.0;
            (r, item)
        })
        .collect()
}

/// What a click in the tab lands on: each card's button. (What a step takes: `App::boost_thing`, by what is held.)
pub(crate) fn targets(b: &Book, l: &Layout) -> Vec<([f32; 4], Target)> {
    cards(b, l).into_iter().filter(|c| b.boosts.is_some_and(|o| o.next(c.1).is_some())).map(|(r, k)| (button(r), Target::Boost(k))).collect()
}

/// The tab: a card an upgrade with what it does now, its steps, what the next does and takes, and the button that makes it. A step whose page of
/// the journal is not done says which. `free`: in creative; `may`: `App::may_boost`.
fn draw(b: &Book, l: &Layout, p: &mut hud::Paint, held: &[Slot], (free, may): (bool, bool), pointer: (f32, f32), look: &mut dyn FnMut(&mut hud::Paint, u16, f32, f32, f32)) {
    let own = b.boosts.unwrap_or_default();
    let mut name = String::new();
    let mut over = false;
    for (r, k) in cards(b, l) {
        let ([x, y, w, _], what, n) = (r, &BOOSTS[k as usize], own.has(k));
        let next = own.next(k);
        let open = next.is_some_and(|s| free || b.done.contains(&s.after));
        let ready = may && open && next.is_some_and(|s| free || engine::boosts::affords(held, &s.cost));
        p.rect(r[0], r[1], r[2], r[3], [0.0, 0.0, 0.0, 0.3], 0);
        let rim = if next.is_none() || ready { DONE } else if open { hud::CYAN } else { DIM };
        crate::inventory::edge(p, r, [rim[0], rim[1], rim[2], if ready { 0.9 } else { 0.25 }]);
        node(p, [x + PAD, y + 10.0, 40.0, 40.0], rim, rim, Some(what.icon), false, false, look);
        let (tx, cols) = (x + PAD + 50.0, |from: f32| ((x + w - PAD - from) / (hud::ADV * TEXT)).floor() as usize);
        p.text_px(tx, y + 11.0, &fit(&what.title, cols(tx)), [1.0; 4], TEXT);
        // (a share of nothing says nothing)
        let now = if n == 0 && what.says(0).contains(" 0 ") { "Not made yet".into() } else { what.says(n) };
        p.text_px(tx, y + 11.0 + LINE_H, &fit(&now, cols(tx)), DIM, TEXT);
        // its steps as boxes, those made green
        let all = what.steps.len();
        for i in 0..all {
            let c = if i < n as usize { DONE } else { [0.2, 0.25, 0.32, 1.0] };
            p.rect(x + w - PAD - (all - i) as f32 * 16.0 + 4.0, y + 62.0, 12.0, 8.0, c, 0);
        }
        let Some(step) = next else {
            p.text_px(x + PAD, y + 58.0, "ALL MADE", DONE, TEXT);
            continue;
        };
        p.text_px(x + PAD, y + 58.0, "NEXT", if open { hud::CYAN } else { DIM }, TEXT);
        p.text_px(x + PAD, y + 58.0 + LINE_H, &fit(&what.says(n + 1), cols(x + PAD)), if open { WHITE } else { DIM }, TEXT);
        let at = (x + PAD, y + 102.0);
        cost(p, step, held, at, look);
        if let Some((_, i)) = cost_at(step, held, at).into_iter().find(|c| inside(c.0, pointer)) {
            name = crate::inventory::cap(ITEMS.name(i));
        }
        let bx = button(r);
        if !open {
            p.text_px(bx[0], bx[1] + 6.0, &fit(&format!("After: {}", JOURNAL.entries[step.after].title), cols(bx[0])), DIM, TEXT);
            continue;
        }
        let lit = inside(bx, pointer);
        over |= lit && ready;
        p.rect(bx[0], bx[1], bx[2], bx[3], if !ready { [0.04, 0.07, 0.1, 1.0] } else if lit { [0.12, 0.33, 0.16, 1.0] } else { [0.06, 0.2, 0.1, 1.0] }, 0);
        crate::inventory::edge(p, bx, [rim[0], rim[1], rim[2], if ready { 1.0 } else { 0.25 }]);
        let s = if ready { "MAKE" } else if may { "NOT ENOUGH YET" } else { "NOT NOW" };
        p.text_px((bx[0] + (bx[2] - wide(s)) / 2.0).floor(), bx[1] + 5.0, s, if ready { [1.0; 4] } else { DIM }, TEXT);
    }
    // where the rows are more than the room holds, how far down it stands
    let (r, (from, across)) = (room(l), rows(l, b.boosts_from));
    let (all, shown) = (KINDS.len().div_ceil(across) as f32, (cards(b, l).len().div_ceil(across)) as f32);
    if shown < all {
        p.rect(r[0] + r[2] + 4.0, r[1] + r[3] * from as f32 / all, 3.0, r[3] * shown / all, [hud::CYAN[0], hud::CYAN[1], hud::CYAN[2], 0.5], 0);
    }
    hint_draw(p, l, if !name.is_empty() { book::HINT_ITEM } else if over { HINT_MAKE } else if may { HINT } else { HINT_OFF }, &name, pointer);
}

/// The strip under the goal's card, its top at `y`: an upgrade that can be made now; None: there is none, and the screen stays clear. Its foot.
fn strip(b: &Book, p: &mut hud::Paint, y: f32, held: &[Slot], key: &str) -> Option<f32> {
    let (k, _) = b.ready(held)?;
    let (w, h) = (CARD.0, 32.0);
    let x = p.w - w - 12.0;
    hud::glass(p, x, y, w, h);
    p.rect(x, y, 3.0, h, DONE, 0);
    p.text_px(x + 14.0, y + 7.0, "UPGRADE", DONE, TEXT);
    p.text_px(x + 14.0 + wide("UPGRADE "), y + 7.0, &BOOSTS[k as usize].title, [1.0; 4], TEXT);
    if !key.is_empty() {
        let s = format!("[{key}]");
        p.text_px(x + w - 10.0 - wide(&s), y + 7.0, &s, DIM, TEXT);
    }
    Some(y + h + 8.0)
}

/// Where the journal's key opens the book.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opens {
    Upgrades,
    Entry(usize),
    /// As it was left.
    Left,
}

impl Book {
    /// The upgrade that can be made now from what is `held`, and how many of its steps are.
    fn ready(&self, held: &[Slot]) -> Option<(Kind, u8)> {
        let own = self.boosts?;
        let k = own.goal(|e| self.done.contains(&e), held)?;
        engine::boosts::affords(held, &own.next(k)?.cost).then(|| (k, own.has(k)))
    }

    /// Where the journal's key opens the book: on the upgrades the first time for each step the strip names (`held`; None while no strip can
    /// show), else on the goal (ADR 0410), unless a page still to do was left open.
    pub(crate) fn opens(&mut self, held: Option<&[Slot]>) -> Opens {
        if let Some(step) = held.and_then(|h| self.ready(h)).filter(|s| !self.told.contains(s)) {
            self.told.push(step);
            self.jumped = true;
            return Opens::Upgrades;
        }
        let left = self.sel.filter(|k| !self.done.contains(k));
        // (the key put it on the upgrades, not the player: back to the page that was left)
        let back = std::mem::take(&mut self.jumped) && self.on_upgrades();
        match (left, self.goal()) {
            (Some(k), _) if back => Opens::Entry(k),
            (None, Some(g)) => Opens::Entry(g),
            _ => Opens::Left,
        }
    }
}

impl App {
    /// Whether it can make an upgrade now, as the server has it: alive, itself and no drone (whose pack the client's slots are then).
    pub(crate) fn may_boost(&self) -> bool {
        !self.spectator && self.avatar.is_none() && self.dead.is_none()
    }

    /// The upgrades' tab's button of `k`: its next step, where its things are in the pack (the server's rule: `Server::boost`).
    pub(crate) fn boost_press(&mut self, k: Kind) {
        let step = self.book.boosts.and_then(|b| b.next(k));
        if self.may_boost() && step.is_some_and(|s| self.creative || self.book.done.contains(&s.after) && engine::boosts::affords(&self.inv, &s.cost)) {
            self.link.send(ToServer::Boost(k, self.book.boosts.map_or(0, |b| b.has(k))));
        }
    }

    /// The thing at `at` that a step on the upgrades' tab takes.
    pub(crate) fn boost_thing(&self, l: &Layout, at: (f32, f32)) -> Option<u16> {
        let own = self.book.boosts.unwrap_or_default();
        let of = |(r, k): ([f32; 4], Kind)| cost_at(own.next(k)?, &self.inv, (r[0] + PAD, r[1] + 102.0)).into_iter().find(|c| inside(c.0, at)).map(|c| c.1);
        cards(&self.book, l).into_iter().find_map(of)
    }

    pub(crate) fn boosts_draw(&self, p: &mut hud::Paint, l: &Layout, pointer: (f32, f32), season: (f64, f64)) {
        draw(&self.book, l, p, &self.inv, (self.creative, self.may_boost()), pointer, &mut |p, item, x, y, size| self.look_of(p, Stack::new(item, 1), x, y, size, season));
    }

    /// The strip under the goal's card (`strip`): where what comes under it starts.
    pub(crate) fn boost_strip(&self, p: &mut hud::Paint, y: f32) -> f32 {
        if !self.may_boost() {
            return y;
        }
        let key = self.journal_key().unwrap_or_default();
        strip(&self.book, p, y, &self.inv, &key).unwrap_or(y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::layout;
    use engine::boosts::Boosts;

    fn within(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] >= b[0] - 0.01 && a[1] >= b[1] - 0.01 && a[0] + a[2] <= b[0] + b[2] + 0.01 && a[1] + a[3] <= b[1] + b[3] + 0.01
    }

    fn book() -> Book {
        let mut b = Book::default();
        (b.tab, b.boosts, b.done) = (Book::upgrades(), Some(Boosts::default()), (0..JOURNAL.entries.len()).collect());
        b
    }

    /// All nine cards stand apart in the tab at once at 1280 x 720 and up; at the smallest UI the wheel brings each, and a click on a card's button
    /// is that card's.
    #[test]
    fn every_upgrade_has_a_card_and_a_button() {
        for (lw, lh) in [(1280.0, 720.0), (1920.0, 1080.0), (640.0, 360.0)] {
            let l = layout(lw, lh);
            let mut b = book();
            let mut seen = Vec::new();
            for from in 0..KINDS.len() {
                b.boosts_from = rows(&l, from).0;
                let v = cards(&b, &l);
                assert!(v.iter().all(|c| within(c.0, l.panel) && c.0[1] >= l.tabs[1] + l.tabs[3]), "{lw}: {v:?}");
                for (r, t) in targets(&b, &l) {
                    let Target::Boost(k) = t else { unreachable!() };
                    assert!(within(r, v.iter().find(|c| c.1 == k).unwrap().0));
                    if !seen.contains(&k) {
                        seen.push(k);
                    }
                }
            }
            assert_eq!(seen.len(), KINDS.len(), "{lw}");
            assert!(lw < 1280.0 || cards(&book(), &l).len() == KINDS.len(), "{lw}: all at once");
        }
    }

    /// No word of a card or the strip is cut, and what a step takes stands in one row of either, however many of it are held.
    #[test]
    fn what_a_step_does_and_takes_fits_its_card() {
        let cols = |w: f32| (w / (hud::ADV * TEXT)).floor() as usize;
        for b in BOOSTS.iter() {
            assert!(b.title.len() <= cols(LEAST_W - 2.0 * PAD - 50.0) && b.title.len() + 8 <= cols(CARD.0 - 24.0) - 4, "{}", b.title);
            for (n, s) in b.steps.iter().enumerate() {
                let says = b.says(n as u8 + 1);
                assert!(says.len() <= cols(LEAST_W - 2.0 * PAD - 50.0), "{says}");
                let after = format!("After: {}", JOURNAL.entries[s.after].title);
                assert!(after.len() <= cols(LEAST_W - 2.0 * PAD), "{after}");
                let held: Vec<Slot> = s.cost.iter().map(|&(i, _)| Some(Stack::new(i, 64))).collect();
                let wide = cost_at(s, &held, (0.0, 0.0)).last().unwrap().0[0] + 28.0 + 5.0 * hud::ADV * TEXT;
                assert!(wide <= LEAST_W - 2.0 * PAD, "{} {}: {wide}", b.name, n + 1);
            }
        }
    }

    /// The strip names an upgrade with the journal's key: the first press for a step opens the book on the upgrades, the next on the page left
    /// open or the goal as ever, until another step can be made.
    #[test]
    fn a_ready_upgrade_opens_the_book_on_its_tab_once() {
        let full = |b: &Book| -> Vec<Slot> { KINDS.iter().filter_map(|&k| b.boosts.unwrap().next(k)).flat_map(|s| s.cost.iter().map(|&(i, n)| Some(Stack::new(i, n)))).collect() };
        // (an entry still to do, its page left open)
        let page = JOURNAL.index("portable-boiler").unwrap();
        let mut b = book();
        b.done.remove(&page);
        b.select(page);
        assert_eq!(b.opens(Some(&[])), Opens::Left, "nothing in the pack");
        let held = full(&b);
        assert_eq!(b.opens(None), Opens::Left, "no strip, no jump");
        assert_eq!(b.opens(Some(&held)), Opens::Upgrades);
        b.turn(Book::upgrades());
        assert_eq!(b.opens(Some(&held)), Opens::Entry(page), "seen: back to the page");
        b.select(page);
        // two that can be made by turns: each opens it once
        let (k, _) = b.ready(&held).unwrap();
        let less: Vec<Slot> = held.iter().flatten().filter(|s| !b.boosts.unwrap().next(k).unwrap().cost.iter().any(|c| c.0 == s.item)).map(|s| Some(*s)).collect();
        assert!(b.ready(&less).is_some_and(|o| o.0 != k));
        assert_eq!([b.opens(Some(&less)), b.opens(Some(&held))], [Opens::Upgrades, Opens::Left]);
        // the next step of one made
        b.boosts = Some(Boosts::read(&[(BOOSTS[k as usize].name.clone(), 1)]));
        let next: Vec<Slot> = b.boosts.unwrap().next(k).unwrap().cost.iter().map(|&(i, n)| Some(Stack::new(i, n))).collect();
        assert_eq!(b.opens(Some(&next)), Opens::Upgrades, "the next step");
        // put on the tab by hand it stays there
        b.opens(None);
        b.turn(Book::upgrades());
        assert_eq!(b.opens(Some(&next)), Opens::Left);
    }

    /// The strip stands only while an open upgrade can be made from what is held.
    #[test]
    fn the_strip_stands_only_when_one_can_be_made() {
        let all: Vec<Slot> = BOOSTS.iter().flat_map(|b| &b.steps[0].cost).map(|&(i, _)| Some(Stack::new(i, 64))).collect();
        let foot_of = |b: &Book, held: &[Slot]| strip(b, &mut hud::Paint::new(1280.0, 720.0), 200.0, held, "J");
        let foot = |b: &Book| foot_of(b, &all);
        assert!(foot(&book()).is_some_and(|y| y > 200.0));
        assert_eq!(foot_of(&book(), &[]), None, "nothing held");
        let (mut none_done, mut untold) = (book(), book());
        none_done.done.clear();
        untold.boosts = None;
        assert_eq!((foot(&none_done), foot(&untold)), (None, None));
    }
}
