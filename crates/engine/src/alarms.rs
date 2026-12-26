//! Alarms from far factories ([draft], the developer, 2026-12-24): what lasts and needs a hand on a body where nobody may be, one line a trouble.
//! The server finds them (`server::alarms`); the client says a new one once and lists them on the map's Factory view.
use crate::factory::Why;
use crate::items::ITEMS;
use crate::world::Block;
use serde::{Deserialize, Serialize};

/// What is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum What {
    /// Half or more of the body's machines that ask for power get none; some of them; all together get too little of it.
    Dark,
    Partly,
    Weak,
    /// An item's machines, all of them, stopped making it.
    Stopped(u16),
}

/// One trouble on one body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    pub body: u16,
    pub what: What,
    /// What is behind it, as far as is known: why its machine stands still, or why the power is gone (`Why::NoPower`: not known).
    pub why: Why,
    /// What the machine waits for (`Why::NoInput`); 0: not known.
    pub item: u16,
    /// Machines it is about.
    pub n: u32,
    /// Where to go and look.
    pub at: Block,
}

/// Lines of one body, and of all.
pub const A_BODY: usize = 5;
pub const MOST: usize = 100;

impl Alarm {
    /// Which trouble it is: the same one while its numbers change. All that is wrong with a body's power is one.
    pub fn id(&self) -> (u16, u16) {
        (self.body, if let What::Stopped(i) = self.what { i } else { 0 })
    }

    /// Whether one off the wire names known items (its cell is checked by `net::fits`).
    pub fn fits(&self) -> bool {
        let known = |i: u16| ITEMS.known(i);
        (self.item == 0 || known(self.item)) && if let What::Stopped(i) = self.what { known(i) } else { true }
    }

    /// The trouble in plain words, on the body called `name`: "Mars has no power", "Luna's titanium ingot stopped"; without its body where that does not
    /// fit a card's title.
    pub fn says(&self, name: &str) -> String {
        let s = match self.what {
            What::Dark => format!("{name} has no power"),
            What::Partly => format!("{name}: {} without power", self.n),
            What::Weak => format!("{name} has too little power"),
            What::Stopped(i) => format!("{name}'s {} stopped", ITEMS.name(i)),
        };
        if s.chars().count() <= crate::notice::TITLE { s } else { self.short() }
    }

    /// The same where its body is named already, short enough for a row.
    pub fn short(&self) -> String {
        match self.what {
            What::Dark => "No power".into(),
            What::Partly => format!("{} without power", self.n),
            What::Weak => "Too little power".into(),
            What::Stopped(i) => {
                let n = ITEMS.name(i);
                n.chars().take(1).flat_map(char::to_uppercase).chain(n.chars().skip(1)).chain(" stopped".chars()).collect()
            }
        }
    }

    /// Why, in a few words; none where nothing more is known.
    pub fn because(&self) -> Option<String> {
        if !matches!(self.what, What::Stopped(_)) {
            return Some(match self.why {
                Why::NoSun => "no sun on its panels",
                Why::NoFuel => "a generator is out of fuel",
                Why::NoWater => "a boiler is out of water",
                Why::NotLit => "a generator needs lighting",
                Why::NoAir => "a generator has no oxygen to burn with",
                Why::Full => "a generator is full",
                Why::Hot => "a generator is too hot",
                _ => return None,
            }.into());
        }
        Some(match self.why {
            Why::NoInput if self.item != 0 => format!("it waits for {}", ITEMS.name(self.item)),
            Why::NoInput => "it has nothing to work on".into(),
            Why::NoPower | Why::Slow => "no power".into(),
            Why::NoShaft => "nothing turns its machine".into(),
            Why::NoFuel => "out of fuel".into(),
            Why::NotLit => "it needs lighting".into(),
            Why::NoAir => "nothing burns in its air".into(),
            Why::NoWater => "out of water".into(),
            Why::Cold => "its fire is too cold".into(),
            Why::NoRecipe => "no recipe chosen".into(),
            Why::Hot => "its machine is too hot".into(),
            Why::NoVacuum => "it waits for its vacuum".into(),
            Why::WrongAir => "it cannot work this air".into(),
            Why::NoSun => "too little sun".into(),
            Why::Dusty => "dust spoils it".into(),
            Why::Eaten => "acid stopped it: use a steel plate on it".into(),
            Why::Jammed => "a dust storm jams it: it has no roof".into(),
            Why::NoMethane => "no liquid methane by it".into(),
            Why::NoGeyser => "no geyser under it".into(),
            Why::NoVent => "no hot vent by it".into(),
            Why::Done => "nothing left to dig".into(),
            Why::Full | Why::Held | Why::NoTurn | Why::NoMould | Why::More | Why::Wrong | Why::Part | Why::NoEnd | Why::NoSteam | Why::Heavy | Why::NoStream | Why::NoIntake | Why::NoCrucible | Why::Hotter | Why::Misplaced | Why::NoRotor | Why::Calm | Why::Windless | Why::Furled | Why::NoField | Why::Roofed | Why::NoBeam | Why::Below | Why::NoBore | Why::CoolRock | Why::Bored => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alarm_reads_as_a_sentence() {
        let i = |n: &str| ITEMS.named(n).unwrap();
        let a = Alarm { body: 2, what: What::Dark, why: Why::NoFuel, item: 0, n: 9, at: Block { body: 2, face: 0, pos: glam::IVec3::ZERO } };
        assert_eq!((a.says("Mars"), a.because().unwrap()), ("Mars has no power".into(), "a generator is out of fuel".into()));
        let one = Alarm { what: What::Partly, why: Why::NoPower, n: 1, ..a };
        assert_eq!((one.says("Mars"), one.because()), ("Mars: 1 without power".into(), None));
        assert_eq!(one.id(), a.id(), "a body's power is one trouble");
        let t = Alarm { what: What::Stopped(i("iron ingot")), why: Why::NoInput, item: i("bog iron"), ..a };
        assert_eq!((t.says("Luna"), t.because().unwrap()), ("Luna's iron ingot stopped".into(), "it waits for bog iron".into()));
        for i in crate::items::ITEMS.table() {
            let t = Alarm { what: What::Stopped(i.0), ..a }.says("Callisto");
            assert!(t.chars().count() <= crate::notice::TITLE + 8, "{t}");
        }
        assert!(t.id() != a.id() && t.fits() && !Alarm { item: u16::MAX, ..t }.fits());
    }
}
