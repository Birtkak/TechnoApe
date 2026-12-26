//! A world's own rules ([draft]): what its players choose to have easier than the game is made. None is on in a new world.
use serde::{Deserialize, Serialize};

/// The rules that are on, a bit each: one of a later build is kept and does nothing here.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rules(pub u32);

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rule {
    /// Who dies wakes with everything it carried; no heap lies where it fell.
    Keep,
    /// Hunger stays full.
    Fed,
    /// Landing hard or flying into something, on foot or aboard a ship, hurts nobody (the ship still breaks).
    Soft,
}

pub const ALL: [Rule; 3] = [Rule::Keep, Rule::Fed, Rule::Soft];

impl Rules {
    pub fn has(self, r: Rule) -> bool {
        self.0 & 1 << r as u32 != 0
    }

    pub fn set(&mut self, r: Rule, on: bool) {
        self.0 = self.0 & !(1 << r as u32) | (on as u32) << r as u32;
    }
}

impl Rule {
    /// What everyone is told as it goes on or off.
    pub fn told(self, on: bool) -> &'static str {
        match (self, on) {
            (Rule::Keep, true) => "You keep your things at death",
            (Rule::Keep, false) => "Dying drops your things",
            (Rule::Fed, true) => "Nobody gets hungry",
            (Rule::Fed, false) => "You get hungry again",
            (Rule::Soft, true) => "Falls don't hurt",
            (Rule::Soft, false) => "Falls hurt again",
        }
    }
}

#[test]
fn each_rule_goes_on_and_off_by_itself() {
    let mut r = Rules(1 << 20);
    for rule in ALL {
        assert!(!r.has(rule));
        r.set(rule, true);
        r.set(rule, true);
        assert!(r.has(rule) && [true, false].iter().all(|on| rule.told(*on).len() <= crate::notice::TITLE));
    }
    r.set(Rule::Fed, false);
    assert!(r.has(Rule::Keep) && !r.has(Rule::Fed) && r.has(Rule::Soft));
    assert_eq!(r.0 >> 20, 1, "a later build's rule stays");
}
