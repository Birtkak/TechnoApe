//! Naming a chest: the Name button in its window, its name as that window's title, and over what is in it where one looks at it (`engine::stores::name`).
use crate::app::App;
use engine::net::ToServer;
use engine::stores;

pub(crate) const BUTTON: &str = "Name";
/// The same button while the name is typed.
pub(crate) const DONE: &str = "Done";

/// A chest looked at, a `block`: by its name with what it is, else by that alone.
pub(crate) fn called(name: &str, block: &str) -> String {
    if name.is_empty() { block.to_string() } else { format!("{name} ({block})") }
}

impl App {
    /// The open chest's name, empty: it has none yet; None: what is open is nothing to name.
    pub(crate) fn nameable(&self) -> Option<&str> {
        let at = self.chest.as_ref()?.0;
        // (a yard's store and a rover's rack are no chest that stands somewhere)
        if self.store.is_some() && self.store_aboard.is_none() || !stores::is_chest(self.store_block(at)) {
            return None;
        }
        Some(self.doing.as_ref().filter(|d| d.0 == at).map_or("", |d| d.2.as_str()))
    }

    /// The Name button: what is typed next is the chest's name.
    pub(crate) fn name_chest(&mut self) {
        self.naming = self.nameable().map(|n| (n.to_string(), n.to_string()));
        self.search_on = self.naming.is_some();
    }

    /// The name typed is given to the chest; false: none was being typed.
    pub(crate) fn chest_named(&mut self) -> bool {
        // (against what it was when the typing began: another player may have named it since)
        let Some((name, was)) = self.naming.take().map(|t| (stores::name(&t.0), t.1)) else { return false };
        self.search_on = false;
        if name != was && self.nameable().is_some() {
            let Some(at) = self.chest.as_ref().map(|c| c.0) else { return true };
            // (read at once; the server says it again)
            match self.doing.as_mut().filter(|d| d.0 == at) {
                Some(d) => d.2 = name.clone(),
                None => self.doing = Some((at, String::new(), name.clone())),
            }
            self.link.send(ToServer::Name(at, name));
        }
        true
    }
}

#[test]
fn a_named_chest_says_what_it_is_too() {
    assert_eq!((called("", "iron chest"), called("Ores", "iron chest")), ("iron chest".to_string(), "Ores (iron chest)".to_string()));
}

/// The longest name fits its window's title row left of the button, and the field it is typed into holds it whole.
#[test]
fn the_longest_name_fits_the_title_row() {
    use crate::hud;
    let at = engine::world::Block { body: 0, face: 0, pos: glam::IVec3::ONE };
    for (.., w, h) in crate::ui_fit::ui_sizes() {
        let l = crate::inventory::layout(w, h, crate::inventory::Screen::Chest(at), (&[], 0), (&[], 0, 8), &[], engine::items::SLOTS, None);
        let n = stores::NAME as f32 * hud::ADV * hud::PX;
        assert!(l.name_field[0] + 6.0 + n * 1.5 <= l.name[0], "{w} x {h}: {} {n}", l.name_field[2]);
        assert!(n + 16.0 <= l.name_field[2] && l.name[0] + l.name[2] <= l.panel[0] + l.panel[2], "{w} x {h}");
    }
}
