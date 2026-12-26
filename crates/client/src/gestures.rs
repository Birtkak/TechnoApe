//! Gestures (ADR 0625, `net::gesture`): waving, pointing along the look and sitting on the ground, for the other players to see. The key held opens
//! a wheel of them; the mouse moved towards one and the key let go does it. A wave and a point end by themselves, or as the hands do
//! something else; one sits until it walks, jumps or crouches. They change nothing in the world: this client says when one starts and
//! ends, and the server passes it on.
use super::*;
use engine::net::gesture::{POINT, SIT, WAVE};

/// How long a wave and a point last, seconds (in photo mode until it is left).
const WAVE_S: f32 = 3.0;
const POINT_S: f32 = 6.0;
/// Off the ground this long, one that sits stands up (a step of a moving floor lasts less).
const FELL_S: f64 = 0.3;
/// The wheel: how far the mouse goes before it chooses, and how far it counts (the mouse's own steps).
const CHOOSE: f64 = 12.0;
const FAR: f64 = 60.0;
/// The wheel's choices: the gesture, its word, and which way it lies from the middle (right, down).
const WHEEL: [(u8, &str, [f32; 2]); 3] = [(WAVE, "Wave", [0.0, -1.0]), (POINT, "Point", [0.87, 0.5]), (SIT, "Sit", [-0.87, 0.5])];

#[derive(Default)]
pub(crate) struct Gestures {
    /// What this player does now (`net::gesture`'s bits), and what the server was last told.
    pub(crate) on: u8,
    told: u8,
    /// Seconds the arm has been at it, and since the ground was last felt.
    arm_s: f32,
    off_s: f64,
    /// How much lower the eye is, eased, sitting on the ground.
    pub(crate) low: f64,
    /// The wheel open, and where the mouse has gone since.
    pub(crate) wheel: Option<[f64; 2]>,
}

/// The wheel's choice the mouse has gone to: the nearest by its way, none before it has gone `CHOOSE`.
fn chosen([x, y]: [f64; 2]) -> Option<usize> {
    let dot = |k: &usize| x * WHEEL[*k].2[0] as f64 + y * WHEEL[*k].2[1] as f64;
    (x.hypot(y) >= CHOOSE).then(|| (0..WHEEL.len()).max_by(|a, b| dot(a).total_cmp(&dot(b))).unwrap())
}

impl Gestures {
    /// Does `g`, or ends it when it is done already: one arm waves or points.
    fn toggle(&mut self, g: u8) {
        self.on = if self.on & g != 0 { self.on & !g } else if g == SIT { self.on | SIT } else { self.on & SIT | g };
        if g != SIT {
            self.arm_s = 0.0;
        }
    }

    /// The arm points, from now, whatever it did (a ping).
    pub(crate) fn point(&mut self) {
        (self.on, self.arm_s) = (self.on & SIT | POINT, 0.0);
    }

    /// The hands do something else: no wave, no point.
    pub(crate) fn hands(&mut self) {
        self.on &= SIT;
    }

    /// A frame on. `able`: alive, with a body to do it; `rests`: on the ground and going nowhere; `holds`: a wave and a point go on.
    fn step(&mut self, dt: f64, able: bool, rests: bool, grounded: bool, holds: bool) {
        self.arm_s += dt as f32;
        self.off_s = if grounded { 0.0 } else { self.off_s + dt };
        let over = |g: u8, s: f32| self.on & g != 0 && self.arm_s > s && !holds;
        if over(WAVE, WAVE_S) || over(POINT, POINT_S) {
            self.hands();
        }
        if !rests || self.off_s > FELL_S {
            self.on &= !SIT;
        }
        if !able {
            self.on = 0;
        }
        let low = if self.on & SIT != 0 { phys::EYE - phys::SEAT_EYE } else { 0.0 };
        self.low += (low - self.low) * (dt * 8.0).min(1.0);
    }
}

impl App {
    /// The wheel's key pressed and let go, and `emote:<name>` (off-screen films); false: not a gesture's input.
    pub(crate) fn gesture_act(&mut self, a: &str) -> bool {
        match a {
            "emotes" => self.gestures.wheel = Some([0.0; 2]).filter(|_| self.gestures_able()),
            "emotes-" => {
                if let Some(k) = self.gestures.wheel.take().and_then(chosen) {
                    self.gesture(WHEEL[k].0);
                }
            }
            _ => match a.strip_prefix("emote:").and_then(|n| engine::net::gesture::NAMES.iter().find(|k| k.0 == n)) {
                Some(&(_, g)) => self.gesture(g),
                None => return false,
            },
        }
        true
    }

    fn gestures_able(&self) -> bool {
        self.run == "play" && self.spawned && self.dead.is_none() && !self.spectator && self.drone.is_none()
    }

    fn gesture(&mut self, g: u8) {
        // (one in a chair sits already, one in the air has nothing to sit on)
        if self.gestures_able() && (g != SIT || self.seat.is_none() && self.me.on_ground) {
            self.gestures.toggle(g);
        }
    }

    /// The mouse's move for the look: none while it chooses on the wheel.
    pub(crate) fn gesture_look(&mut self, (mx, my): (f64, f64)) -> (f64, f64) {
        if self.menu.is_some() || self.texting() {
            self.gestures.wheel = None;
        }
        let Some([x, y]) = self.gestures.wheel.as_mut() else { return (mx, my) };
        (*x, *y) = (*x + mx, *y + my);
        let k = (FAR / x.hypot(*y).max(1e-9)).min(1.0);
        (*x, *y) = (*x * k, *y * k);
        (0.0, 0.0)
    }

    /// Each played frame, the input of its steps made: what ends ends, and the server is told of a change.
    pub(crate) fn gesture_step(&mut self, dt: f64, inp: &Input) {
        let feet = self.me.pos;
        // (deep in water one floats: the server's own test, `send_near`)
        let deep = self.gestures.on & SIT != 0 && self.world.fluid_surface(feet + phys::up(&self.world, feet) * (phys::HEIGHT * 0.5)).is_some();
        let rests = inp.mv == [0.0; 2] && !inp.jump && !inp.down && !self.flying && self.seat.is_none() && !deep;
        let (able, grounded, photo) = (self.gestures_able(), self.me.on_ground, self.photo.is_some());
        self.gestures.step(dt, able, rests, grounded, photo);
        if self.gestures.on != self.gestures.told {
            self.gestures.told = self.gestures.on;
            self.link.send(ToServer::Gesture(self.gestures.on));
        }
    }

    /// The open wheel, and in first person a word on what this player does, which it cannot see itself.
    pub(crate) fn gesture_draw(&self, paint: &mut hud::Paint) {
        let (lw, lh) = (paint.w, paint.h);
        let g = &self.gestures;
        if let Some(at) = g.wheel {
            let lit = chosen(at);
            let (bw, bh) = (132.0, 44.0);
            for (k, (bit, word, way)) in WHEEL.iter().enumerate() {
                let (x, y) = (lw / 2.0 + way[0] * 124.0 - bw / 2.0, lh / 2.0 + way[1] * 84.0 - bh / 2.0);
                if lit == Some(k) {
                    paint.rect(x - 2.0, y - 2.0, bw + 4.0, bh + 4.0, [0.95, 0.85, 0.5, 0.95], 0);
                }
                paint.rect(x, y, bw, bh, [0.03, 0.06, 0.09, 0.85], 0);
                let word = if g.on & bit == 0 { word.to_string() } else if *bit == SIT { "Stand up".into() } else { "Stop".into() };
                paint.text(x + (bw - hud::text_width(&word)) / 2.0, y + 14.0, &word, [1.0, 1.0, 1.0, if lit == Some(k) { 1.0 } else { 0.8 }]);
            }
            let s = "Move the mouse, then let go";
            let (w, y) = (hud::text_width(s), lh / 2.0 + 88.0);
            paint.rect((lw - w) / 2.0 - 8.0, y - 4.0, w + 16.0, hud::LINE + 2.0, [0.03, 0.06, 0.09, 0.85], 0);
            paint.text_px((lw - w) / 2.0, y, s, [1.0, 1.0, 1.0, 0.8], hud::SMALL);
        } else if g.on != 0 && !self.third() && !self.flying {
            let s = if g.on & WAVE != 0 { "Waving" } else if g.on & POINT != 0 { "Pointing" } else { "Sitting" };
            paint.text_px(lw / 2.0 + 268.0 - hud::text_width(s), lh - 142.0, s, [1.0, 1.0, 1.0, 0.9], hud::SMALL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_chooses_by_where_the_mouse_went() {
        assert_eq!(chosen([0.0, 5.0]), None, "a nudge chooses nothing: the key let go at once does nothing");
        for (k, w) in WHEEL.iter().enumerate() {
            assert_eq!(chosen([w.2[0] as f64 * 40.0, w.2[1] as f64 * 40.0]), Some(k), "{}", w.1);
        }
        assert_eq!(chosen([3.0, -30.0]).map(|k| WHEEL[k].1), Some("Wave"));
    }

    #[test]
    fn a_wave_ends_by_itself_and_a_sitter_stands_up_as_it_walks() {
        let mut g = Gestures::default();
        let go = |g: &mut Gestures, s: f64, rests: bool, holds: bool| (0..(s * 100.0) as usize).for_each(|_| g.step(0.01, true, rests, true, holds));
        g.toggle(SIT);
        g.toggle(WAVE);
        go(&mut g, 1.0, true, false);
        assert_eq!(g.on, SIT | WAVE, "both at once");
        assert!((g.low - (phys::EYE - phys::SEAT_EYE)).abs() < 0.01, "the eye is a sitter's: {}", g.low);
        go(&mut g, 2.5, true, false);
        assert_eq!(g.on, SIT, "the wave is over");
        g.toggle(WAVE);
        g.toggle(POINT);
        assert_eq!(g.on, SIT | POINT, "one arm points or waves");
        go(&mut g, 20.0, true, true);
        assert_eq!(g.on, SIT | POINT, "a photo is being taken: it goes on");
        g.hands();
        go(&mut g, 0.1, false, false);
        assert_eq!(g.on, 0, "a walker stands");
        g.toggle(WAVE);
        go(&mut g, 0.1, false, false);
        assert_eq!(g.on, WAVE, "and can wave");
        g.toggle(WAVE);
        assert_eq!(g.on, 0, "chosen again it ends");
        // the ground gone from under it: up after a moment, not at one bump of a moving floor
        g.toggle(SIT);
        g.step(0.1, true, true, false, false);
        assert_eq!(g.on, SIT);
        g.step(0.3, true, true, false, false);
        assert_eq!(g.on, 0);
    }
}
