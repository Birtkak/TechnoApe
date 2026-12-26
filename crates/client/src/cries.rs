//! What a body gives to hear when something is done to it ([draft], docs/design/sound.md "Hands"): an animal struck cries out in
//! its own voice over the blow, and what an ape puts on or takes off rustles, clanks or hisses.

use crate::App;
use engine::items::{ITEMS, Slot, WORN, worn_slots};
use glam::DVec3;

/// A cry over its call: higher when hurt, lower as it dies.
const HURT: f32 = 1.2;
const DIES: f32 = 0.85;
/// What wears a shell: a blow knocks on it.
const SHELLS: [&str; 2] = ["tortoise", "crab"];
/// More worn slots changed at once than this is no dressing: a death, a kit given, a save loaded.
const MOST: usize = 2;

/// The rows animal `name` gives when struck: the blow, then its cry ("" for a mute one). The cry is its `<name>.cry` where the
/// bank `has` one (a call that would not do: a wolf's howl), else its `voice`.
pub(crate) fn struck(name: &str, voice: &str, has: impl Fn(&str) -> bool) -> (&'static str, String) {
    let own = format!("{name}.cry");
    (if SHELLS.contains(&name) { "hit.shell" } else { "hit.body" }, if has(&own) { own } else { voice.into() })
}

/// What an animal's news gives to hear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Says {
    Nothing,
    Call,
    Struck,
}
/// By its count of calls and its wound, before and now. A blow raises both (`herds::Herds::strike`): one cry, no call beside it.
pub(crate) fn says(was: (u8, u8), now: (u8, u8)) -> Says {
    if now.1 > was.1 {
        Says::Struck
    } else if now.0 != was.0 {
        Says::Call
    } else {
        Says::Nothing
    }
}

/// What every worn slot holds (the clothes, the armour, then the back), by item; 0 nothing.
pub(crate) type Worn = [u16; 9];
pub(crate) fn worn(slots: &[Slot]) -> Worn {
    let at = worn_slots();
    std::array::from_fn(|k| slots.get(at.get(k).copied().unwrap_or(WORN)).copied().flatten().map_or(0, |s| s.item))
}

/// The row of a change of clothes: that of the piece put on, or of the one taken off where nothing took its place.
pub(crate) fn dressing(was: &Worn, now: &Worn) -> Option<&'static str> {
    let mut changed = was.iter().zip(now).filter(|(a, b)| a != b);
    let (off, on) = changed.next()?;
    if changed.count() >= MOST {
        return None;
    }
    let d = ITEMS.get(if *on != 0 { *on } else { *off })?;
    Some(if d.suit.is_some() {
        "wear.suit"
    } else if d.armour > 0.0 || d.steam.is_some() {
        "wear.metal"
    } else {
        "wear.cloth"
    })
}

impl App {
    /// Animal of `kind` (`ToClient::Kinds`' index) is struck at `at`, `dead` by it: heard where it stands, a small one's blow higher.
    pub(crate) fn animal_struck(&mut self, kind: u16, at: DVec3, dead: bool) {
        let (Some(Some((_, voice, scale))), Some((name, _))) = (self.kinds.get(kind as usize), self.kind_info.get(kind as usize)) else { return };
        // (animals live on the first body alone: from another world none is heard)
        if self.world.frame_at(self.me.pos) != 0 {
            return;
        }
        let (blow, cry) = struck(name, voice, |r| self.audio.has(r));
        let high = 1.0 / scale.max(0.25).sqrt();
        self.audio.play(blow, Some(at), 1.0, high, false);
        if !cry.is_empty() {
            self.audio.play(&cry, Some(at), 1.0, if dead { DIES } else { HURT }, false);
        }
    }

    /// Hears what the player puts on or takes off, by window or by hand, once a frame.
    pub(crate) fn dressed(&mut self) {
        // (forgotten while dead, in another body (`told_avatar`) and while nothing at all is carried, as a server tells one it does not know
        // yet: what comes back then is no dressing)
        let now = (self.inv_told && self.vitals.0 > 0 && self.inv.iter().any(Option::is_some)).then(|| worn(&self.inv));
        let was = std::mem::replace(&mut self.dressed, now);
        if let Some(row) = was.zip(now).and_then(|(a, b)| dressing(&a, &b)) {
            self.audio.play(row, None, 1.0, 1.0, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> u16 {
        ITEMS.now().named(name).unwrap_or_else(|| panic!("no item {name}"))
    }

    #[test]
    fn every_animal_struck_has_its_blow_and_its_cry() {
        let rows = crate::audio::parse(include_str!("../../../data/sounds.toml")).unwrap();
        let has = |n: &str| rows.iter().any(|r| r.name == n);
        for c in engine::creatures::rows(include_str!("../../../data/creatures.toml")).unwrap().iter().filter(|c| c.health > 0) {
            let (blow, cry) = struck(&c.name, &c.voice, has);
            assert!(has(blow), "{blow}");
            // (fish are mute)
            assert!(if c.name.ends_with("fish") { cry.is_empty() } else { has(&cry) }, "{}: '{cry}'", c.name);
            assert_ne!(cry, "wolf.howl");
        }
        assert_eq!(struck("tortoise", "tortoise.hiss", has), ("hit.shell", "tortoise.hiss".into()));
        assert_eq!(struck("boar", "boar.grunt", has), ("hit.body", "boar.cry".into()));
    }

    #[test]
    fn a_blow_is_one_cry_and_no_call_beside_it() {
        assert_eq!(says((3, 0), (3, 0)), Says::Nothing);
        assert_eq!(says((3, 0), (4, 0)), Says::Call);
        assert_eq!(says((3, 0), (4, 90)), Says::Struck, "a blow raises both");
        assert_eq!(says((3, 90), (4, 90)), Says::Call, "wounded, later");
        assert_eq!(says((3, 90), (3, 40)), Says::Nothing, "healed");
    }

    #[test]
    fn what_goes_on_or_off_is_heard_by_what_it_is_made_of() {
        let none: Worn = [0; 9];
        let with = |k: usize, name: &str| {
            let mut w = none;
            w[k] = item(name);
            w
        };
        assert_eq!(dressing(&none, &none), None);
        assert_eq!(dressing(&none, &with(1, "fibre shirt")), Some("wear.cloth"));
        assert_eq!(dressing(&with(1, "fibre shirt"), &with(1, "space suit")), Some("wear.suit"), "one for the other: the new one");
        assert_eq!(dressing(&with(4, "iron chestplate"), &none), Some("wear.metal"), "off");
        assert_eq!(dressing(&none, &with(8, "basket")), Some("wear.cloth"));
        // two pieces in one answer of the server are heard, a whole outfit gone (a death) is not
        let mut two = with(0, "fibre cap");
        two[3] = item("fibre boots");
        assert_eq!(dressing(&none, &two), Some("wear.cloth"));
        two[1] = item("fibre shirt");
        assert_eq!(dressing(&two, &none), None);
        // the slots are read where the game keeps them, the back's last
        let mut slots = engine::items::ape();
        slots[WORN] = Some(engine::items::Stack::new(item("basket"), 1));
        slots[engine::items::wear_slot(5)] = Some(engine::items::Stack::new(item("iron leggings"), 1));
        let w = worn(&slots);
        assert_eq!((w[8], w[5], w.iter().filter(|i| **i != 0).count()), (item("basket"), item("iron leggings"), 2));
    }
}
