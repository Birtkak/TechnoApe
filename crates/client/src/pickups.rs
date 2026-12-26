//! What came into the pack just now, at the foot of the screen's right edge: its picture, how many came in, its name, and how many there
//! are now. The same thing again within the time adds up on its own line.
use crate::app::App;
use crate::book::{fit, LINE_H, TEXT};
use crate::hud;
use engine::items::{Slot, Stack, ITEMS};
use std::collections::BTreeMap;
use std::time::Instant;

/// Seconds a line stays after the last of its things came in, the last of them fading.
const STAYS: f32 = 4.0;
const FADES: f32 = 0.6;
const SHOWN: usize = 4;
const ROW: f32 = 28.0;
const ICON: f32 = 24.0;
const WIDE: f32 = 320.0;
/// The room it takes over the screen's foot: the pins and notes at the same edge end over it.
pub(crate) const HIGH: f32 = 16.0 + SHOWN as f32 * ROW + 8.0;

struct Line {
    item: u16,
    n: u32,
    /// Held in all once it came in.
    held: u32,
    at: Instant,
}

/// The lines on the screen, the one that came in last at the end.
#[derive(Default)]
pub(crate) struct Pickups(Vec<Line>);

impl Pickups {
    /// `came` (`inventory::gains`) went into the pack, `inv` now.
    pub(crate) fn told(&mut self, came: &BTreeMap<u16, u32>, inv: &[Slot], now: Instant) {
        self.0.retain(|l| now.duration_since(l.at).as_secs_f32() < STAYS);
        for (&item, &n) in came {
            let before = self.0.iter().position(|l| l.item == item).map_or(0, |k| self.0.remove(k).n);
            let held = inv.iter().flatten().filter(|s| s.item == item).map(|s| s.n as u32).sum();
            self.0.push(Line { item, n: before + n, held, at: now });
        }
        let over = self.0.len().saturating_sub(SHOWN);
        self.0.drain(..over);
    }

    pub(crate) fn draw(&self, p: &mut hud::Paint, now: Instant, look: &mut dyn FnMut(&mut hud::Paint, u16, f32, f32, f32)) {
        let letter = hud::ADV * TEXT;
        // (clear of the hotbar)
        let wide = (p.w / 2.0 - crate::pins::HOTBAR_HALF - 24.0).clamp(0.0, WIDE);
        let lines = self.0.iter().filter_map(|l| Some((l, STAYS - now.saturating_duration_since(l.at).as_secs_f32())).filter(|l| l.1 > 0.0));
        for (k, (l, left)) in lines.rev().enumerate() {
            let a = (left / FADES).min(1.0);
            let (n, held) = (format!("+{}", l.n), if l.held > l.n { format!("({})", l.held) } else { String::new() });
            let room = ((wide - ICON - 24.0) / letter) as usize;
            let taken = n.len() + 1 + if held.is_empty() { 0 } else { held.len() + 1 };
            // (no room for a name that says something: picture and numbers alone)
            let name = if room >= taken + 6 { fit(&ITEMS.name(l.item), room - taken) } else { String::new() };
            let text = [n.as_str(), name.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
            let w = ICON + 24.0 + letter * (text.chars().count() + if held.is_empty() { 0 } else { held.len() + 1 }) as f32;
            let (x, y) = (p.w - 12.0 - w, p.h - 16.0 - (k + 1) as f32 * ROW);
            p.rect(x, y, w, ROW - 2.0, [0.02, 0.05, 0.09, 0.62 * a], 0);
            // (a picture has no fading: it goes with the last of the words)
            look(p, l.item, x + 6.0, y + 1.0, ICON);
            let ty = y + (ROW - 2.0 - LINE_H) / 2.0 + 2.0;
            p.text_px(x + ICON + 14.0, ty, &text, [1.0, 1.0, 1.0, a], TEXT);
            p.text_px(x + w - 8.0 - letter * held.len() as f32, ty, &held, [0.66, 0.74, 0.84, a], TEXT);
        }
    }
}

impl App {
    /// The lines on the screen, but at a helm, whose dials stand there, and through a camera drone.
    pub(crate) fn pickups_draw(&self, p: &mut hud::Paint, season: (f64, f64)) {
        if self.helm.is_none() && self.dead.is_none() && !self.spectator && self.drone.is_none() && self.settings.on(crate::settings::S::Pickups) {
            self.pickups.draw(p, Instant::now(), &mut |p, item, x, y, size| self.look_of(p, Stack::new(item, 1), x, y, size, season));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_same_thing_again_adds_up_and_the_last_ones_show() {
        let t = Instant::now();
        let id = |n: &str| ITEMS.named(n).unwrap();
        let (flint, stick) = (id("flint"), id("stick"));
        let mut p = Pickups::default();
        let inv = |n: u16| vec![Some(Stack::new(flint, n)), None, Some(Stack::new(flint, 1))];
        p.told(&[(flint, 2)].into(), &inv(2), t);
        p.told(&[(stick, 1)].into(), &inv(2), t);
        p.told(&[(flint, 3)].into(), &inv(5), t + Duration::from_secs(3));
        assert_eq!(p.0.iter().map(|l| (l.item, l.n, l.held)).collect::<Vec<_>>(), [(stick, 1, 0), (flint, 5, 6)]);
        // past its time a line starts from nothing
        p.told(&[(flint, 1)].into(), &inv(6), t + Duration::from_secs(8));
        assert_eq!(p.0.iter().map(|l| (l.item, l.n)).collect::<Vec<_>>(), [(flint, 1)]);
        p.told(&(1..9).map(|k| (k, 1)).collect(), &[], t + Duration::from_secs(8));
        assert_eq!(p.0.len(), SHOWN);
    }

    #[test]
    fn the_lines_stand_beside_the_hotbar_at_every_size() {
        let long = *ITEMS.shown.iter().max_by_key(|i| ITEMS.name(**i).chars().count()).unwrap();
        let t = Instant::now();
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            let line = |item, n, held| Line { item, n, held, at: t };
            let lines = Pickups(vec![line(long, 999, 12345), line(long, 1, 1), line(long, 64, 640), line(long, 1, 2)]);
            let mut p = hud::Paint::new(w, h);
            let mut pics = Vec::new();
            lines.draw(&mut p, t, &mut |_, _, x, y, size| pics.push([x, y, x + size, y + size]));
            let letters = p.out.iter().map(|r| [(r.xy[0] + 1.0) / 2.0 * w, (1.0 - r.xy[3]) / 2.0 * h, (r.xy[2] + 1.0) / 2.0 * w, (1.0 - r.xy[1]) / 2.0 * h]);
            for r in letters.chain(pics) {
                assert!(r[0] >= w / 2.0 + crate::pins::HOTBAR_HALF && r[2] <= w && r[1] >= h - HIGH && r[3] <= h, "{w}x{h}: {r:?}");
            }
            let mut p = hud::Paint::new(w, h);
            lines.draw(&mut p, t + Duration::from_secs(5), &mut |_, _, _, _, _| panic!("past its time"));
            assert!(p.out.is_empty());
        }
    }
}
