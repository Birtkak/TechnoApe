//! What the ghosts round about still take: as one builds a blueprint by hand, each thing with how many the pack holds of it, so nobody
//! counts ghosts or walks back twice. Under the pinned recipes, gone with the last ghost or some steps away.
use crate::app::App;
use crate::book::{fit, CARD, DONE, LINE_H, TEXT};
use crate::hud;
use engine::items::{Stack, ITEMS};
use engine::robots;
use engine::blocks::AIR;
use engine::world::{Block, World};
use std::cell::RefCell;
use std::collections::HashMap;

/// How far off a ghost counts, m.
const NEAR: f64 = 32.0;
/// The most ghosts looked at, the nearest, and how many of them a frame.
const MOST: usize = 8192;
const LOOKS: usize = 512;
/// How long a count stands while nothing is laid out or built, s.
const FRESH: f64 = 0.5;
const ROW_H: f32 = 28.0;
const ROWS: usize = 3;
const PAD: f32 = 8.0;
const DIM: [f32; 4] = [0.76, 0.81, 0.88, 1.0];

/// What the ghosts near take. What a copied machine is set with isn't in it: the client is told a ghost's block alone.
#[derive(Clone, Debug, Default, PartialEq)]
struct Count {
    ghosts: usize,
    takes: Vec<(u16, u32)>,
    /// There are more than were looked at.
    more: bool,
}

/// The count shown, and the next one while it is made, some ghosts a frame.
#[derive(Default)]
pub(crate) struct Unbuilt(RefCell<Counting>);

#[derive(Default)]
struct Counting {
    shown: Count,
    /// When the last one began, and how often the ghosts had changed by then.
    began: Option<(f64, u64)>,
    left: Vec<(Block, u16)>,
    /// So many of each item, and whether a block of it is only to be turned.
    n: HashMap<u16, (u32, bool)>,
    next: Count,
}

impl Counting {
    /// A ghost of `want` where `now` stands: one built already is none, and one only turned gives back the item it takes.
    fn add(&mut self, now: u16, want: u16) {
        if robots::planned(now) == want {
            return;
        }
        self.next.ghosts += 1;
        let item = robots::made_of(want);
        let n = self.n.entry(item).or_default();
        if now != AIR && robots::made_of(now) == item { n.1 = true } else { n.0 += 1 }
    }

    fn look(&mut self, w: &World) {
        for (b, want) in self.left.split_off(self.left.len().saturating_sub(LOOKS)) {
            self.add(w.block(b), want);
        }
        if self.left.is_empty() {
            self.done();
        }
    }

    fn done(&mut self) {
        self.next.takes = self.n.drain().map(|(i, (n, turned))| (i, n.max(turned as u32))).collect();
        self.shown = std::mem::take(&mut self.next);
    }
}

/// Each with how many are held: what is short first, the most of it before the rest.
fn sorted(takes: &[(u16, u32)], held: &dyn Fn(u16) -> u32) -> Vec<(u16, u32, u32)> {
    let mut v: Vec<_> = takes.iter().map(|&(i, n)| (i, n, held(i))).collect();
    v.sort_by_key(|&(i, n, have)| (std::cmp::Reverse(n.saturating_sub(have)), std::cmp::Reverse(n), i));
    v
}

/// The card from `y` down, over `foot`: how many ghosts, how many things are still to get, and a picture with held of needed for each.
/// Returns its rect; none with no ghosts or no room.
fn draw(c: &Count, p: &mut hud::Paint, y: f32, foot: f32, held: &dyn Fn(u16) -> u32, look: &mut dyn FnMut(&mut hud::Paint, u16, f32, f32, f32)) -> Option<[f32; 4]> {
    let most = ((foot - y - 2.0 * LINE_H - 2.0 * PAD) / ROW_H).floor();
    if c.ghosts == 0 || most < 1.0 {
        return None;
    }
    let (w, wide) = (CARD.0, |s: &str| s.chars().count() as f32 * hud::ADV * TEXT);
    let all = sorted(&c.takes, held);
    let (mut put, mut row, mut cx) = (Vec::new(), 0, 0.0);
    for &(item, n, have) in &all {
        let s = format!("{have}/{n}");
        let long = 28.0 + wide(&s);
        if cx > 0.0 && cx + long > w - 24.0 {
            (row, cx) = (row + 1, 0.0);
        }
        if row >= ROWS.min(most as usize) {
            break;
        }
        put.push((item, s, have >= n, cx, row));
        cx += long + 14.0;
    }
    let rows = put.last().map_or(0, |q| q.4 + 1);
    let x = p.w - w - 12.0;
    let h = 2.0 * LINE_H + rows as f32 * ROW_H + 2.0 * PAD;
    hud::glass(p, x, y, w, h);
    p.rect(x, y, 3.0, h, hud::CYAN, 0);
    let cols = ((w - 24.0) / (hud::ADV * TEXT)).floor() as usize;
    let title = match c.ghosts {
        _ if c.more => format!("Over {MOST} ghosts near"),
        1 => "1 ghost near".to_string(),
        n => format!("{n} ghosts near"),
    };
    p.text_px(x + 14.0, y + PAD, &fit(&title, cols), [1.0; 4], TEXT);
    let (short, out) = (all.iter().map(|a| a.1.saturating_sub(a.2)).sum::<u32>(), all.len() - put.len());
    let (line, ink) = if short == 0 && !c.more { ("You hold all it takes".to_string(), DONE) } else { (format!("{short} still to get{}", if out > 0 { format!(", {out} more kinds") } else { String::new() }), DIM) };
    p.text_px(x + 14.0, y + PAD + LINE_H, &fit(&line, cols), ink, TEXT);
    for (item, s, done, cx, row) in &put {
        let at = y + PAD + 2.0 * LINE_H + *row as f32 * ROW_H;
        look(p, *item, x + 12.0 + cx, at, 24.0);
        p.text_px(x + 12.0 + cx + 28.0, at + 4.0, s, if *done { DONE } else { [1.0; 4] }, TEXT);
    }
    Some([x, y, w, h])
}

impl App {
    /// The card under `under`, the pins' foot; survival's, as creative builds a ghost at once. Returns where it ends.
    pub(crate) fn unbuilt_draw(&self, p: &mut hud::Paint, under: f32, season: (f64, f64)) -> f32 {
        if self.robots.none_laid() || !self.spawned || self.dead.is_some() || self.creative || self.spectator || self.helm.is_some() || self.drone.is_some() || self.side_taken {
            return under;
        }
        let now = self.start.elapsed().as_secs_f64();
        let (mut c, w) = (self.unbuilt.0.borrow_mut(), &self.world);
        // (one begun is ended first: robots building all the time would never let a large one finish)
        if c.left.is_empty() && c.began.is_none_or(|(at, of)| of != self.robots.changes || now - at >= FRESH) {
            let mut left: Vec<_> = self.robots.laid_near(w, self.me.pos, NEAR).filter(|g| g.1 != AIR).take(MOST + 1).collect();
            let more = left.len() > MOST;
            left.truncate(MOST);
            *c = Counting { shown: std::mem::take(&mut c.shown), began: Some((now, self.robots.changes)), left, next: Count { more, ..Default::default() }, n: HashMap::new() };
            c.look(w);
        } else if !c.left.is_empty() {
            c.look(w);
        }
        let held = |i: u16| engine::items::count(&self.inv, i);
        draw(&c.shown, p, under, self.right_foot(p.w, p.h), &held, &mut |p, item, x, y, size| self.look_of(p, Stack::new(item, 1), x, y, size, season)).map_or(under, |r| r[1] + r[3] + 8.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::blocks::BLOCKS;

    fn id(n: &str) -> u16 {
        ITEMS.named(n).unwrap()
    }

    #[test]
    fn a_ghost_takes_what_it_is_built_of() {
        let (belt, chest) = (BLOCKS.id("conveyor"), BLOCKS.id("chest"));
        let count = |g: &[(u16, u16)]| {
            let mut c = Counting::default();
            g.iter().for_each(|(now, want)| c.add(*now, *want));
            c.done();
            c.shown.takes.sort_by_key(|t| t.1);
            (c.shown.ghosts, c.shown.takes)
        };
        let turned = robots::turned(belt, 1);
        assert_eq!(count(&[(AIR, belt), (AIR, turned), (AIR, chest)]), (3, vec![(id("chest"), 1), (id("conveyor"), 2)]));
        assert_eq!(count(&[(belt, belt)]), (0, vec![]), "built");
        assert_eq!(count(&[(turned, belt); 40]), (40, vec![(id("conveyor"), 1)]), "only turned: one in the pack does them all");
        assert_eq!(count(&[(belt, chest)]), (1, vec![(id("chest"), 1)]), "another block in its place");
    }

    #[test]
    fn what_is_short_stands_first() {
        let takes = [(id("chest"), 9), (id("conveyor"), 4), (id("workbench"), 1)];
        let held = |i: u16| if i == id("chest") { 20 } else { 1 };
        assert_eq!(sorted(&takes, &held), [(id("conveyor"), 4, 1), (id("chest"), 9, 20), (id("workbench"), 1, 1)]);
    }

    #[test]
    fn the_card_stands_on_the_screen_at_every_size() {
        let many: Vec<(u16, u32)> = BLOCKS.placeable().take(40).map(|d| (d.id, 1234)).collect();
        for (_, _, _, lw, lh) in crate::ui_fit::ui_sizes() {
            let (top, foot) = (260.0, crate::pins::foot(lh));
            for takes in [&many[..], &many[..1]] {
                let c = Count { ghosts: 4000, takes: takes.to_vec(), more: takes.len() > 1 };
                let (mut q, mut pictures) = (hud::Paint::new(lw, lh), 0);
                let Some([x, y, w, h]) = draw(&c, &mut q, top, foot, &|_| 1000, &mut |_, _, _, _, _| pictures += 1) else {
                    assert!(foot - top < 100.0, "{lw}x{lh}: nothing shown with room");
                    continue;
                };
                assert!(x >= 0.0 && x + w <= lw && y >= top && y + h <= foot + 0.01, "{lw}x{lh}: {:?}", [x, y, w, h]);
                assert!(pictures >= 1);
                for r in q.out.iter().filter(|r| r.glyph != 0) {
                    let (l, t) = ((r.xy[0] + 1.0) / 2.0 * lw, (1.0 - r.xy[3]) / 2.0 * lh);
                    let (e, b) = ((r.xy[2] + 1.0) / 2.0 * lw, (1.0 - r.xy[1]) / 2.0 * lh);
                    assert!(l >= x - 0.1 && e <= x + w + 2.1 && t >= y - 0.1 && b <= y + h + 2.1, "{lw}x{lh}: a letter at {l},{t} out of the card");
                }
            }
        }
        let mut q = hud::Paint::new(1280.0, 720.0);
        assert!(draw(&Count::default(), &mut q, 100.0, 600.0, &|_| 0, &mut |_, _, _, _, _| {}).is_none() && q.out.is_empty(), "no ghosts, no card");
    }
}
