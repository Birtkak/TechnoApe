//! The world's own rules, on a page of the menu (`engine::rules`): the server keeps them and says how they stand.
use crate::menu::Menu;
use crate::App;
use engine::net::ToServer;
use engine::rules::{Rule, Rules, ALL};

pub(crate) const HINT: &str = "They hold for everyone in this world and can be changed back at any time. On a server an operator sets them.";

/// A row a rule, as the player thinks of it, green while it makes the game easier.
pub(crate) fn rows(r: Rules) -> Vec<(String, u8)> {
    let row = |rule: Rule| {
        let on = r.has(rule);
        let text = match (rule, on) {
            (Rule::Keep, false) => "When you die:  your things stay where you fell",
            (Rule::Keep, true) => "When you die:  you keep your things",
            (Rule::Fed, false) => "Hunger:  you have to eat",
            (Rule::Fed, true) => "Hunger:  you never get hungry",
            (Rule::Soft, false) => "Falling:  a hard landing or crash hurts",
            (Rule::Soft, true) => "Falling:  no landing or crash hurts",
        };
        (text.to_string(), if on { 7 } else { 0 })
    };
    ALL.into_iter().map(row).chain([("Back".into(), 0)]).collect()
}

impl App {
    pub(crate) fn rules_press(&mut self, k: usize) {
        match ALL.get(k) {
            Some(&r) => self.link.send(ToServer::Rule(r, !self.rules.has(r))),
            None => self.set_menu(Some(Menu::Pause)),
        }
    }
}
