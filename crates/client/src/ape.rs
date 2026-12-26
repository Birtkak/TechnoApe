//! The page of one's own ape: its species and the colour of its fur, a row each, its picture beside them (`ToServer::Appear`).
use crate::app::App;
use crate::hud;
use engine::net::{ToServer, LOOKS};

/// The page's hint.
pub(crate) const HINT: &str = "Click a row to change it, right click goes back one. All players see it.";
/// The rows.
pub(crate) const SPECIES: usize = 0;
pub(crate) const FUR: usize = 1;
const SURPRISE: usize = 2;
/// The picture's largest side.
const SIDE: f32 = 2.0 * crate::models::FIGURE_PX as f32;

/// A look's species and colour ("ape chimp black": chimp, black).
fn parts(look: &str) -> (&str, &str) {
    let l = look.strip_prefix(LOOKS).unwrap_or(look);
    l.rsplit_once(' ').unwrap_or((l, ""))
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// The page's rows for a player who looks like `now`.
pub(crate) fn rows(now: &str) -> Vec<String> {
    let (s, c) = parts(now);
    vec![format!("Ape: {}", capital(s)), format!("Fur: {}", capital(c)), "Surprise me".into(), "Back".into()]
}

/// The look after `now` among `looks` with the next species (`row` SPECIES) or the next colour, the one before when `back`. A new species
/// keeps the colour where it comes in it.
fn turned<'a>(looks: &'a [String], now: &str, row: usize, back: bool) -> Option<&'a String> {
    let (s, c) = parts(now);
    let values: std::collections::BTreeSet<&str> = looks.iter().map(|l| parts(l)).filter(|p| row == SPECIES || p.0 == s).map(|p| if row == SPECIES { p.0 } else { p.1 }).collect();
    let values: Vec<&str> = values.into_iter().collect();
    let n = values.len();
    let at = values.iter().position(|v| *v == if row == SPECIES { s } else { c });
    let to = *values.get(at.map_or(0, |k| if back { k + n - 1 } else { k + 1 } % n))?;
    let find = |s: &str, c: &str| looks.iter().find(|l| parts(l) == (s, c));
    if row == SPECIES { find(to, c).or_else(|| looks.iter().find(|l| parts(l).0 == to)) } else { find(s, to) }
}

/// Any look but `now`, by the number `any`.
fn surprise<'a>(looks: &'a [String], now: &str, any: usize) -> Option<&'a String> {
    let others: Vec<&String> = looks.iter().filter(|l| *l != now).collect();
    others.get(any % others.len().max(1)).copied()
}

/// The picture's square on a UI `w` x `h`, right of the rows of every one of `looks`, so it stands still as they change; None where there
/// is no room for one.
fn picture_box(w: f32, h: f32, looks: &[String]) -> Option<[f32; 4]> {
    let boxes: Vec<[f32; 4]> = looks.iter().flat_map(|l| hud::menu_boxes(w, h, &rows(l), &[])).collect();
    let left = boxes.iter().map(|b| b[0] + b[2]).fold(0.0, f32::max) + 48.0;
    let top = boxes.first()?[1];
    let side = SIDE.min(w - left - 16.0).min(h - top - 64.0).floor();
    (side >= 96.0).then_some([left, top, side, side])
}

impl App {
    /// The look this player wears, undressed: the server's, else the one its name gives.
    pub(crate) fn own_look(&self) -> String {
        let me = self.globe.id;
        let looks = &self.models.looks;
        let name = self.globe.others.iter().find(|o| o.id == me).map_or_else(|| self.args.s("name", "player"), |o| o.name.clone());
        crate::looks::worn_look(looks, self.worn.get(&me), self.seed, &name)
    }

    /// Row `k` of the page pressed.
    pub(crate) fn ape_press(&mut self, k: usize, back: bool) {
        let now = self.own_look();
        let to = match k {
            SPECIES | FUR => turned(&self.models.looks, &now, k, back),
            SURPRISE => surprise(&self.models.looks, &now, self.start.elapsed().as_micros() as usize),
            _ => return self.set_menu(Some(self.home())),
        };
        if let Some(to) = to.cloned() {
            // (worn at once, so a second click goes on from it; the server's list comes right after)
            self.worn.insert(self.globe.id, to.clone());
            self.link.send(ToServer::Appear(to));
        }
    }

    /// The ape as chosen, right of the rows.
    pub(crate) fn ape_picture(&self, p: &mut hud::Paint, lw: f32, lh: f32) {
        let Some([x, y, side, _]) = picture_box(lw, lh, &self.models.looks) else { return };
        p.rect(x, y, side, side, [0.0, 0.01, 0.03, 0.55], 0);
        if let Some(fig) = self.models.picture(&self.own_look(), 1) {
            fig.draw(&mut |x, y, w, h, c| p.rect(x, y, w, h, c, 0), x, y, side);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<String> {
        let mut l: Vec<String> = ["chimp black", "chimp white", "gorilla black", "gorilla white", "snow ape white"].iter().map(|s| format!("{LOOKS}{s}")).collect();
        l.sort();
        l
    }

    #[test]
    fn the_rows_say_the_species_and_the_fur() {
        assert_eq!(rows("ape chimp black"), ["Ape: Chimp", "Fur: Black", "Surprise me", "Back"]);
        assert_eq!(rows("ape snow ape white")[..2], ["Ape: Snow ape", "Fur: White"]);
    }

    #[test]
    fn a_click_goes_to_the_next_and_round_and_keeps_the_other() {
        let l = list();
        let go = |now: &str, row, back| turned(&l, &format!("{LOOKS}{now}"), row, back).unwrap().trim_start_matches(LOOKS).to_string();
        assert_eq!(go("chimp white", SPECIES, false), "gorilla white");
        assert_eq!(go("chimp white", SPECIES, true), "snow ape white", "back past the first is the last");
        assert_eq!(go("snow ape white", SPECIES, false), "chimp white");
        assert_eq!(go("gorilla black", SPECIES, false), "snow ape white", "it does not come in black");
        assert_eq!(go("chimp black", FUR, false), "chimp white");
        assert_eq!(go("chimp black", FUR, true), "chimp white");
        assert_eq!(go("snow ape white", FUR, false), "snow ape white", "its only colour");
        assert_eq!(turned(&l, crate::models::FIGURE, SPECIES, false), Some(&l[0]), "no look of the list yet: the first");
        assert_eq!(turned(&[], "ape chimp black", SPECIES, false), None);
        assert_eq!(turned(&[], "ape chimp black", FUR, true), None);
    }

    #[test]
    fn a_surprise_is_always_another() {
        let l = list();
        assert!((0..20).all(|k| surprise(&l, &l[1], k).is_some_and(|s| *s != l[1])));
        assert_eq!(surprise(&l[..1], &l[0], 3), None);
        assert_eq!(surprise(&[], "ape", 3), None);
    }

    #[test]
    fn the_picture_stands_clear_of_the_rows_and_on_the_screen() {
        for (w, h) in [(800.0, 600.0), (1280.0, 720.0), (1920.0, 1080.0), (2560.0, 1080.0)] {
            let looks = [format!("{LOOKS}chimp blue"), format!("{LOOKS}orangutan ginger")];
            let boxes = hud::menu_boxes(w, h, &rows(&looks[1]), &[]);
            let b = picture_box(w, h, &looks).unwrap_or_else(|| panic!("{w} x {h}: room for it"));
            assert!(boxes.iter().all(|r| r[0] + r[2] < b[0]) && b[0] + b[2] <= w && b[1] + b[3] <= h, "{w} x {h}: {b:?}");
        }
    }
}
