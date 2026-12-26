//! Server: the world's own rules (`engine::rules`), changed by an admin and told to everyone.
use super::*;
use engine::notice::{Notice, Tone};
use engine::rules::Rule;

impl Server {
    /// Client `i` sets a rule (`ToServer::Rule`): an admin's.
    pub(super) fn set_rule(&mut self, i: usize, rule: Rule, on: bool) {
        if !self.admin(i) {
            return self.clients[i].tell(Notice::new(Tone::Care, "rules", "Only an operator sets the rules", "Ask who runs this server"));
        }
        if self.rules.has(rule) == on {
            return;
        }
        self.rules.set(rule, on);
        let by: String = self.clients[i].player.name.chars().take(32).collect();
        for c in &self.clients {
            c.link.send(ToClient::Rules(self.rules));
            c.tell(Notice::new(Tone::Info, "rules", rule.told(on), format!("Set by {by}, for everyone")));
        }
    }
}
