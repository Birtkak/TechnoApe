//! Locked places in the pack: what lies in one stays when the pack is sorted or put away into chests, and Sort leaves an empty one
//! empty. By place, not by item, and for every world: a line a place in a file beside the settings.
use crate::app::App;
use crate::hud;
use engine::items::{APE_SLOTS, ROWS_AT};

/// The locked places, a bit for each of the ape's slots; only the pack's rows can be locked.
#[derive(Default)]
pub(crate) struct Locks {
    pub set: u64,
    pub file: Option<String>,
}

impl Locks {
    pub(crate) fn can(slot: usize) -> bool {
        (ROWS_AT..APE_SLOTS).contains(&slot)
    }

    pub(crate) fn has(&self, slot: usize) -> bool {
        Self::can(slot) && self.set & 1 << slot != 0
    }

    fn turn(&mut self, slot: usize) {
        if Self::can(slot) {
            self.set ^= 1 << slot;
        }
    }

    /// The file's lines: the places as the player counts them, the first of the rows 1.
    fn text(&self) -> String {
        (ROWS_AT..APE_SLOTS).filter(|&k| self.has(k)).map(|k| format!("{}\n", k - ROWS_AT + 1)).collect()
    }

    pub(crate) fn parse(s: &str) -> Locks {
        let mut l = Locks::default();
        for k in s.lines().filter_map(|n| n.trim().parse::<usize>().ok()?.checked_add(ROWS_AT - 1)) {
            if Self::can(k) && k >= ROWS_AT {
                l.set |= 1 << k;
            }
        }
        l
    }
}

/// A small padlock with its corner at `x`, `y`.
pub(crate) fn padlock(p: &mut hud::Paint, x: f32, y: f32) {
    let (gold, dark) = ([1.0, 0.78, 0.32, 1.0], [0.0, 0.0, 0.0, 0.75]);
    p.rect(x - 1.0, y + 4.0, 11.0, 9.0, dark, 0);
    p.rect(x + 1.0, y - 1.0, 7.0, 6.0, dark, 0);
    for r in [[2.0, 0.0, 5.0, 1.5], [2.0, 0.0, 1.5, 5.0], [5.5, 0.0, 1.5, 5.0], [0.0, 5.0, 9.0, 7.0]] {
        p.rect(x + r[0], y + r[1], r[2], r[3], gold, 0);
    }
    p.rect(x + 3.75, y + 7.0, 1.5, 3.0, dark, 0);
}

impl App {
    /// The lock key: the pack's place under the pointer locked, or free again.
    pub(crate) fn lock_key(&mut self) {
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        if self.recipe_view.open && crate::inventory::inside(l.win, p) {
            return;
        }
        let Some(k) = l.spots.iter().find(|s| s.0 == engine::items::Holder::Ape && crate::inventory::inside(s.2, p)).map(|s| s.1 as usize).filter(|k| Locks::can(*k)) else { return };
        self.audio.play("ui.tick", None, 1.0, 1.0, false);
        self.locks.turn(k);
        if let Some(Err(e)) = self.locks.file.as_ref().map(|f| crate::inventory::save_list(f, &self.locks.text())) {
            self.note(format!("the locked places could not be saved: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_locked_and_freed_and_the_file_keeps_it() {
        let mut l = Locks::default();
        l.turn(ROWS_AT);
        l.turn(APE_SLOTS - 1);
        l.turn(ROWS_AT + 4);
        l.turn(ROWS_AT + 4);
        assert!(l.has(ROWS_AT) && l.has(APE_SLOTS - 1) && !l.has(ROWS_AT + 4));
        assert_eq!(Locks::parse(&l.text()).set, l.set, "{}", l.text());
        // the hotbar, what is worn and the crafting cells take no lock, nor does a wild file
        for k in [0, ROWS_AT - 1, APE_SLOTS, 200] {
            l.turn(k);
            assert!(!l.has(k));
        }
        assert_eq!(Locks::parse("0\n-3\n99999999999999999999\n18446744073709551615\nx\n").set, 0);
        assert!(l.text().starts_with("1\n"));
    }
}
