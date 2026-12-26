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

/// The server's card about hunger `n`, with the key that eats where the pack holds food: it speaks of food in hand.
fn with_key(mut n: Notice, key: Option<&str>, inv: &[Slot]) -> Notice {
    if let Some(key) = key.filter(|_| n.about == "hunger" && items::meal(inv, engine::vitals::MAX).is_some()) {
        n.todo = if n.tone == Tone::Bad { format!("{key}: eat from your pack now, or you die") } else { format!("{key}: eat from your pack. Until then you cannot sprint") };
    }
    n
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

    pub(crate) fn hungry(&self, n: Notice) -> Notice {
        let key = self.settings.binds[Act::Meal as usize].iter().flatten().next().filter(|_| !self.meal_rolls()).map(|b| b.label());
        with_key(n, key.as_deref(), &self.inv)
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

    #[test]
    fn hungers_card_names_the_key_only_where_it_helps() {
        let food = [Some(Stack::new(ITEMS.named("berries").unwrap(), 2))];
        let card = |about: &str, tone| Notice::new(tone, about, "You are hungry", "Right click with food in hand");
        assert_eq!(with_key(card("hunger", Tone::Care), Some("E"), &food).todo, "E: eat from your pack. Until then you cannot sprint");
        assert_eq!(with_key(card("hunger", Tone::Bad), Some("E"), &food).todo, "E: eat from your pack now, or you die");
        for (n, key, inv) in [(card("cold", Tone::Care), Some("E"), &food), (card("hunger", Tone::Care), None, &food), (card("hunger", Tone::Care), Some("E"), &[None])] {
            assert_eq!(with_key(n.clone(), key, inv), n);
        }
        assert!(with_key(card("hunger", Tone::Care), Some("Right arrow"), &food).todo.len() <= TODO + 6);
    }
}
