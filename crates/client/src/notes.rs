//! The player's own to-do list: short notes a world, written and ticked off on a page of the menu; the open ones stand on the screen under
//! the goal and the pinned recipes. Kept in a file beside the world's waypoints, a line a note (`- to do`, `x done`).
use crate::app::App;
use crate::book::{fit, CARD, DONE, LINE_H, TEXT};
use crate::hud;
use crate::menu::{waypoint_row, WayRow};

/// The most characters of a note, and the most notes of a world.
pub(crate) const WIDTH: usize = 48;
const MOST: usize = 50;
/// The most open notes on the screen at once, and the most lines of one.
const SHOWN: usize = 4;
const LINES: usize = 2;
const PAD: f32 = 8.0;
pub(crate) const HINT: &str = "What you still want to do in this world. Click one to tick it off, right click removes it. The open ones stand on your screen.";

#[derive(Default)]
pub(crate) struct Notes {
    /// Each note and whether it is done, the newest first.
    pub list: Vec<(String, bool)>,
    pub file: Option<String>,
}

impl Notes {
    pub(crate) fn parse(s: &str) -> Vec<(String, bool)> {
        let one = |l: &str| {
            let (done, t) = l.strip_prefix("x ").map(|t| (true, t)).or(l.strip_prefix("- ").map(|t| (false, t)))?;
            let t: String = t.chars().filter(|c| !c.is_control()).take(WIDTH).collect();
            (!t.trim().is_empty()).then(|| (t.trim().to_string(), done))
        };
        s.lines().filter_map(one).take(MOST).collect()
    }

    fn text(&self) -> String {
        self.list.iter().map(|(t, done)| format!("{} {t}\n", if *done { 'x' } else { '-' })).collect()
    }

    /// A note more, before the others; the oldest one done makes room in a full list. False: no room, or nothing written.
    fn add(&mut self, t: &str) -> bool {
        let t: String = t.trim().chars().take(WIDTH).collect();
        if self.list.len() >= MOST {
            let Some(k) = self.list.iter().rposition(|n| n.1).filter(|_| !t.is_empty()) else { return false };
            self.list.remove(k);
        }
        if !t.is_empty() {
            self.list.insert(0, (t.clone(), false));
        }
        !t.is_empty()
    }

    /// The done ones under the open ones, as the page opens: no row moves while it is open.
    pub(crate) fn sort(&mut self) {
        self.list.sort_by_key(|n| n.1);
    }

    /// The page's rows, `cols` letters at the most: a new one (`typed`: being written and where its caret is, which always shows), every note with its box, Back.
    pub(crate) fn rows(&self, typed: Option<(String, usize)>, cols: usize) -> Vec<String> {
        let new = typed.map_or("New note".to_string(), |(t, caret)| {
            // (the caret's mark and a selection's bracket stand before it)
            let (n, room) = (t.chars().count(), cols.saturating_sub(10));
            let shown: String = t.chars().skip((caret + 2).max(room).min(n).saturating_sub(room)).take(room).collect();
            format!("New note: {shown}")
        });
        let notes = self.list.iter().map(|(t, done)| fit(&format!("[{}] {t}", if *done { 'x' } else { ' ' }), cols));
        std::iter::once(new).chain(notes).chain(["Back".to_string()]).collect()
    }
}

/// The open notes at the right edge from `y` down, ending over `foot`: a box and the words each, then how many more there are. What has no
/// room is left out. Returns its rect, none with nothing to do.
fn draw(notes: &Notes, p: &mut hud::Paint, y: f32, foot: f32) -> Option<[f32; 4]> {
    let w = CARD.0;
    let cols = ((w - 46.0) / (hud::ADV * TEXT)).floor() as usize;
    let open: Vec<Vec<String>> = notes.list.iter().filter(|n| !n.1).map(|n| hud::wrap(&n.0, cols).into_iter().take(LINES).collect()).collect();
    let high = |k: usize| 2.0 * PAD + LINE_H * (open[..k].iter().map(Vec::len).sum::<usize>() + (k < open.len()) as usize) as f32;
    let k = (1..=open.len().min(SHOWN)).rev().find(|k| y + high(*k) <= foot)?;
    let (x, h) = (p.w - w - 12.0, high(k));
    hud::glass(p, x, y, w, h);
    p.rect(x, y, 3.0, h, DONE, 0);
    let mut at = y + PAD;
    for note in &open[..k] {
        let (bx, by) = (x + 14.0, at + 2.0);
        for r in [[0.0, 0.0, 12.0, 1.5], [0.0, 10.5, 12.0, 1.5], [0.0, 0.0, 1.5, 12.0], [10.5, 0.0, 1.5, 12.0]] {
            p.rect(bx + r[0], by + r[1], r[2], r[3], [0.76, 0.81, 0.88, 1.0], 0);
        }
        for l in note {
            p.text_px(x + 36.0, at, l, [1.0; 4], TEXT);
            at += LINE_H;
        }
    }
    if k < open.len() {
        p.text_px(x + 36.0, at, &format!("and {} more", open.len() - k), [0.76, 0.81, 0.88, 1.0], TEXT);
    }
    Some([x, y, w, h])
}

impl App {
    fn notes_save(&mut self) {
        if let Some(Err(e)) = self.notes.file.as_ref().map(|f| crate::menu::write_over(f, &self.notes.text())) {
            self.note(format!("the notes could not be saved: {e}"));
        }
    }

    /// Row `k` of the page pressed (`back`: with the right button).
    pub(crate) fn notes_press(&mut self, k: usize, back: bool) {
        match waypoint_row(k, self.notes.list.len()) {
            Some(WayRow::New) if !back => self.edit = Some((0, String::new())),
            Some(WayRow::New) => {}
            Some(WayRow::One(j)) if back => self.notes_remove(j),
            Some(WayRow::One(j)) => {
                self.notes.list[j].1 ^= true;
                self.notes_save();
            }
            Some(WayRow::Back) | None => self.set_menu(Some(crate::menu::Menu::Pause)),
        }
    }

    pub(crate) fn notes_remove(&mut self, j: usize) {
        if j < self.notes.list.len() {
            self.notes.list.remove(j);
            self.notes_save();
        }
    }

    /// The new note as written: an empty one is none.
    pub(crate) fn notes_add(&mut self, t: &str) {
        if self.notes.add(t) {
            self.notes_save();
        } else if !t.trim().is_empty() {
            self.note(format!("{MOST} notes at the most: tick off or remove one first"));
        }
    }

    /// The open notes on the screen under `under`, where the pins stand (`pins_draw`); in creative too.
    pub(crate) fn notes_draw(&self, p: &mut hud::Paint, under: f32) {
        if self.spawned && self.dead.is_none() && !self.spectator && self.helm.is_none() {
            draw(&self.notes, p, under, crate::pins::foot(p.w, p.h));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_written_ticked_and_kept() {
        let mut n = Notes::default();
        assert!(n.add("  more copper ") && n.add("roof over the bloomery") && !n.add("   "));
        n.list[1].1 = true;
        assert_eq!(n.rows(None, 60), ["New note", "[ ] roof over the bloomery", "[x] more copper", "Back"]);
        assert_eq!(n.rows(Some(("ro".into(), 2)), 60)[0], "New note: ro");
        assert_eq!(n.rows(Some(("roof over the bloomery_".into(), 22)), 20)[..2], ["New note:  bloomery_", "[ ] roof over the.."]);
        assert_eq!(n.rows(Some(("_roof over the bloomery".into(), 0)), 20)[0], "New note: _roof over", "the caret at the start shows");
        assert_eq!(n.text(), "- roof over the bloomery\nx more copper\n");
        assert_eq!(Notes::parse(&n.text()), n.list);
        // what is no note is passed over, a wild one cut
        let odd = Notes::parse(&format!("what\n- \nx  \n- a\tb\n- {}\n", "w".repeat(500)));
        assert_eq!((odd.len(), odd[0].0.as_str(), odd[1].0.len()), (2, "ab", WIDTH));
        n.list[0].1 = true;
        n.list[1].1 = false;
        n.sort();
        assert_eq!(n.list[0].0, "more copper", "the open ones first");
    }

    #[test]
    fn a_full_list_lets_go_of_the_oldest_done_one_only() {
        let mut n = Notes::default();
        assert!((0..MOST).all(|k| n.add(&k.to_string())));
        assert!(!n.add("one more") && n.list.len() == MOST, "none of them done: nothing is lost");
        n.list[7].1 = true;
        n.list[9].1 = true;
        let gone = n.list[9].0.clone();
        assert!(n.add("one more") && n.list.len() == MOST && n.list[0].0 == "one more" && n.list.iter().all(|x| x.0 != gone));
    }

    #[test]
    fn the_open_notes_stand_on_the_screen_at_every_size() {
        let full = |n: usize| Notes { list: (0..n).map(|k| (format!("{k} {}", "wide words ".repeat(4)).trim().to_string(), false)).collect(), file: None };
        for (_, _, _, lw, lh) in crate::ui_fit::ui_sizes() {
            // (the page's rows at their longest)
            let long = Notes { list: vec![("w".repeat(WIDTH), false)], file: None };
            for b in hud::menu_boxes(lw, lh, &long.rows(Some(("w".repeat(WIDTH + 1), WIDTH)), hud::menu_cols(lw)), &[]) {
                assert!(b[0] + b[2] <= lw, "{lw}x{lh}: a row at {b:?}");
            }
            for n in [1, 4, 9] {
                let mut p = hud::Paint::new(lw, lh);
                let foot = crate::pins::foot(lw, lh);
                let Some([x, y, w, h]) = draw(&full(n), &mut p, 200.0, foot) else {
                    assert!(p.out.is_empty() && foot - 200.0 < 100.0, "{lw}x{lh}: nothing shown with room");
                    continue;
                };
                assert!(x >= 0.0 && x + w <= lw && y + h <= foot);
                for r in p.out.iter().filter(|r| r.glyph != 0) {
                    let (l, t) = ((r.xy[0] + 1.0) / 2.0 * lw, (1.0 - r.xy[3]) / 2.0 * lh);
                    let (e, b) = ((r.xy[2] + 1.0) / 2.0 * lw, (1.0 - r.xy[1]) / 2.0 * lh);
                    assert!(l >= x && e <= x + w + 2.1 && t >= y - 0.1 && b <= y + h + 2.1, "{lw}x{lh}: a letter at {l},{t} out of the card");
                }
            }
        }
        let mut done = full(3);
        done.list.iter_mut().for_each(|n| n.1 = true);
        assert!(draw(&done, &mut hud::Paint::new(1920.0, 1080.0), 200.0, 1000.0).is_none(), "all done: no card");
    }
}
