//! Hands off the keys: the walk that goes on by itself (the Auto-run key) and the crouch one press keeps (the Crouch setting), each with what ends it.
use std::mem::replace;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Strides {
    /// Walking on by itself, and running.
    pub ahead: bool,
    run: bool,
    /// Crouched by a press.
    pub low: bool,
    /// The forward and crouch keys as they were last frame.
    was: (bool, bool),
}

/// The keys held this frame.
#[derive(Clone, Copy, Default)]
pub(crate) struct Keys {
    pub forward: bool,
    pub back: bool,
    pub jump: bool,
    pub crouch: bool,
}

impl Strides {
    /// The Auto-run key: on, at a run if sprint is held or on; pressed again, off.
    pub fn press(&mut self, sprint: bool) {
        (self.ahead, self.run) = (!self.ahead, sprint);
    }

    /// Once a frame. `free`: on one's own feet or wings, in nothing and alive. Back ends the walk, and so does forward pressed anew: the hand is on the
    /// keys again.
    pub fn walk(&mut self, k: Keys, free: bool) -> bool {
        let anew = !replace(&mut self.was.0, k.forward) && k.forward;
        self.ahead &= free && !k.back && !anew;
        self.ahead
    }

    pub fn runs(&self) -> bool {
        self.ahead && self.run
    }

    /// Whether to crouch: the key held, or under "press once" from a press to the next one or a jump. `foot`: on land; swimming and flying the key goes
    /// down only while it is held.
    pub fn crouch(&mut self, once: bool, k: Keys, foot: bool) -> bool {
        let pressed = !replace(&mut self.was.1, k.crouch) && k.crouch;
        if !once || !foot {
            self.low = false;
            return k.crouch;
        }
        self.low = (self.low != pressed) && !k.jump;
        self.low
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Keys = Keys { forward: false, back: false, jump: false, crouch: false };

    #[test]
    fn the_walk_goes_on_until_a_hand_is_back_on_the_keys() {
        let mut s = Strides::default();
        let w = Keys { forward: true, ..NONE };
        assert!(!s.walk(w, true));
        s.press(true);
        assert!(s.walk(w, true) && s.runs(), "forward still held from before");
        assert!(s.walk(NONE, true) && s.walk(NONE, true), "and let go");
        assert!(!s.walk(w, true) && !s.runs(), "pressed anew");
        s.press(false);
        assert!(s.walk(w, true) && !s.runs());
        assert!(!s.walk(Keys { back: true, ..NONE }, true));
        s.press(false);
        assert!(!s.walk(NONE, false), "a seat, a death");
        assert!(!s.walk(NONE, true), "it stays off");
        s.press(false);
        s.press(false);
        assert!(!s.walk(NONE, true), "the key again");
    }

    #[test]
    fn a_pressed_crouch_stays_until_the_next_press_or_a_jump() {
        let mut s = Strides::default();
        let c = Keys { crouch: true, ..NONE };
        assert!(s.crouch(false, c, true) && !s.crouch(false, NONE, true), "held");
        assert!(s.crouch(true, c, true) && s.crouch(true, c, true) && s.crouch(true, NONE, true), "pressed once");
        assert!(!s.crouch(true, c, true) && !s.crouch(true, NONE, true), "and again");
        assert!(s.crouch(true, c, true) && !s.crouch(true, Keys { jump: true, ..NONE }, true) && !s.crouch(true, NONE, true), "a jump");
        s.crouch(true, c, true);
        assert!(!s.crouch(true, NONE, false) && s.crouch(true, c, false) && !s.crouch(true, NONE, true), "in the water it is held");
        assert!(s.crouch(true, c, false) && !s.crouch(true, c, true), "held as one gets out of a seat: no press");
    }
}
