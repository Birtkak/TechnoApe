//! Eating from the pack with one key, whatever is in hand (`ToServer::Meal`): no food to find, take in hand and put away again.
use crate::app::App;
use crate::settings::Act;
use engine::items::{self, Slot};
use engine::net::ToServer;
use engine::notice::{Notice, Tone};

/// Why nothing is eaten of `inv` at `hunger` points; None: something is.
fn refused(inv: &[Slot], hunger: u8) -> Option<Notice> {
    let missing = engine::vitals::MAX.saturating_sub(hunger);
    if items::meal(inv, missing).is_none() {
        return Some(Notice::new(Tone::Care, "meal", "No food in your pack", "Pick berries and roots, or hunt an animal"));
    }
    (missing == 0).then(|| Notice::new(Tone::Info, "meal", "You are full", "Eat again once the food bar has room"))
}

impl App {
    /// The key rolls the body or the ship here: out in free flight or steering, while it is also a roll's.
    pub(crate) fn meal_rolls(&self) -> bool {
        let of = |a: Act| self.settings.binds[a as usize].into_iter().flatten();
        let shared = of(Act::Meal).any(|b| of(Act::RollLeft).chain(of(Act::RollRight)).any(|o| o == b));
        shared && (self.steers() || engine::phys::free(&self.world, &self.me, self.flying))
    }

    pub(crate) fn meal(&mut self) {
        // (creative needs none; a player drone's pack is not the body's that eats)
        if self.dead.is_some() || self.creative || self.spectator || self.avatar.is_some() || self.drone.is_some() {
            return;
        }
        let now = self.start.elapsed().as_secs_f64();
        if now - self.ate_at.max(self.meal_at) < crate::play::EAT_S {
            return; // still chewing
        }
        if let Some(n) = refused(&self.inv, self.vitals.1) {
            return self.notice(n);
        }
        self.meal_at = now;
        self.link.send(ToServer::Meal);
        self.audio.play("eat", None, 1.0, 1.0, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::items::{Stack, ITEMS};
    use engine::notice::{TITLE, TODO};

    #[test]
    fn a_press_eats_or_says_why_not() {
        let food = [Some(Stack::new(ITEMS.named("berries").unwrap(), 2))];
        let full = engine::vitals::MAX;
        assert_eq!(refused(&food, full - 1), None);
        assert_eq!(refused(&food, full).unwrap().title, "You are full");
        assert_eq!(refused(&[None], 3).unwrap().title, "No food in your pack");
        assert_eq!(refused(&[None], full).unwrap().title, "No food in your pack");
        for n in [refused(&food, full), refused(&[None], 3)].into_iter().flatten() {
            assert!(n.title.len() <= TITLE && n.todo.len() <= TODO, "{n:?}");
        }
    }
}
