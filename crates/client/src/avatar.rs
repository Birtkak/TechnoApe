//! The player drone worked through ([draft], `engine::avatar`): the server puts this player into it, so all of play goes on as on foot;
//! what differs is here: it hovers at its own two speeds, is held to its robots' reach, shows no hand, and X leaves it.
// shortcut: the pilot's own body is not drawn when they work beside it (the server tells nobody of themselves)
use super::*;
use engine::avatar::{self as a, Told};

/// How near the end of the reach the pilot is told of it, metres.
const NEAR_END: f64 = 3.0;
/// Its lamp's light, and how far ahead of the eye it hangs, metres, short of what stands there.
const LAMP: [f32; 3] = [2.2, 2.0, 1.65];
const LAMP_AHEAD: f64 = 1.5;
/// How high over it a roof makes it dark, blocks.
const ROOF: i32 = 24;
/// How long it is dark, or light again, before the lamp follows, seconds.
const LAMP_S: f32 = 0.6;
/// How long the keys are shown after it is taken over, seconds.
const KEYS_S: f32 = 10.0;

/// The player drone this player works through.
pub(crate) struct Worn {
    pub(crate) pad: Block,
    pub(crate) name: String,
    /// The robot stations that hold it.
    pub(crate) posts: Vec<DVec3>,
    /// Worked from a drone console: the map there offers the other drones too.
    pub(crate) console: bool,
    since: Instant,
    /// Its lamp: whether it is on, and since when it should be otherwise.
    lamp: (bool, Option<Instant>),
}

impl App {
    /// The server's word on the player drone this player works through.
    pub(crate) fn told_avatar(&mut self, t: Option<Told>) {
        let same = matches!((&t, &self.avatar), (Some(t), Some(w)) if t.pad == w.pad);
        if !same {
            // (another body: other ways of seeing, a menu, a shape or a dig held, let go)
            (self.scope, self.mount, self.looking, self.zoomed, self.held) = (None, None, false, false, None);
            // (the server lets go of the mirror too)
            self.mirror = None;
            if self.menu.is_some() {
                self.set_menu(None);
            }
            self.link.send(ToServer::Dig(None));
            self.flying = false;
            // (its slots are its own: nothing in them was picked up or used up)
            (self.inv_told, self.pins.told) = (false, None);
        }
        let since = self.avatar.as_ref().filter(|_| same).map_or_else(Instant::now, |w| w.since);
        let lamp = self.avatar.as_ref().filter(|_| same).map_or((false, None), |w| w.lamp);
        self.avatar = t.map(|t| Worn { pad: t.pad, name: t.name, posts: t.posts.into_iter().map(DVec3::from_array).collect(), console: t.console, since, lamp });
    }

    /// The lamp of the player drone worked through, on in the dark by itself: ahead of its eye, on the body `cf` the view is on.
    // shortcut: a friend sees the drone and not its light, as with a camera drone's
    pub(crate) fn avatar_lamp(&mut self, cf: usize, eye: &Pose, sun: f64) -> Option<(u16, DVec3, [f32; 3])> {
        let w = self.avatar.as_mut().filter(|_| cf < self.world.bodies.len())?;
        let world = &self.world;
        let (at, up) = (|p: DVec3| world.block(world.block_at(p)), world.up_at(eye.pos));
        // (glass is no roof)
        let roof = (1..=ROOF).map(|k| at(eye.pos + up * k as f64)).any(|m| BLOCKS.solid(m) && BLOCKS.opaque(m));
        let want = dark(w.lamp.0, sun, roof);
        if want == w.lamp.0 {
            w.lamp.1 = None;
        } else if w.lamp.1.get_or_insert_with(Instant::now).elapsed().as_secs_f32() > LAMP_S {
            w.lamp = (want, None);
        }
        let ahead = lamp_ahead(|d| BLOCKS.solid(at(eye.pos + eye.fwd * d)));
        w.lamp.0.then(|| (cf as u16, eye.pos + eye.fwd * ahead, LAMP))
    }

    /// Takes over the free player drone nearest to `at` on its world; false when none stands there. The server may still say no, in a card.
    pub(crate) fn fly_drone_at(&mut self, at: Block) -> bool {
        let Some(b) = self.world.bodies.get(at.body as usize) else { return false };
        let to = self.world.block_centre(at) - b.centre;
        let far = |p: &engine::ship::Place| glam::IVec3::from_array(p.at).as_dvec3().distance(to);
        let free = self.globe.places.iter().filter(|p| p.body == at.body && p.pilot.is_empty() && matches!(p.what, engine::ship::What::Avatar { .. }));
        let Some(id) = free.min_by(|p, q| far(p).total_cmp(&far(q))).map(|p| p.id) else { return false };
        self.link.send(ToServer::Drone(engine::drone::Order::Look(id)));
        true
    }
}

/// Whether it is so dark that the lamp goes on, the sun's height over the horizon `sun` (a sine), under a roof or
/// not. `on`: it burns already, and goes out a little later than it came on.
fn dark(on: bool, sun: f64, roof: bool) -> bool {
    roof || sun < if on { 0.08 } else { 0.02 }
}

/// How far ahead of the eye the lamp hangs: before the first block there, never behind a thin wall.
fn lamp_ahead(solid: impl Fn(f64) -> bool) -> f64 {
    (1..).map(|k| k as f64 * 0.1).take_while(|d| *d <= LAMP_AHEAD && !solid(*d)).last().unwrap_or(0.0)
}

/// Whether a drone at `p` is at the end of its robots' reach.
fn at_end(posts: &[DVec3], p: DVec3) -> bool {
    posts.iter().map(|s| s.distance(p)).fold(f64::MAX, f64::min) > engine::robots::REACH_M - NEAR_END
}

/// What is written over a drone's picture: which it is, that it is at the end of its reach, and at first how it is left.
pub(crate) fn draw(app: &App, paint: &mut hud::Paint, lw: f32, lh: f32) {
    let Some(w) = &app.avatar else { return };
    let ink = [0.9, 0.95, 1.0, 0.9];
    let mid = |paint: &mut hud::Paint, y: f32, s: &str, c: [f32; 4]| paint.text_px(lw / 2.0 - hud::text_width(s) / 2.0, y, s, c, hud::SMALL);
    // (over the hotbar's right end, where a flight's speed stands)
    let s = format!("Player drone, {}", w.name);
    paint.text_px(lw / 2.0 + 268.0 - s.len() as f32 * hud::ADV * hud::SMALL, lh - 110.0, &s, ink, hud::SMALL);
    if !app.world.loaded(w.pad.body as usize) {
        mid(paint, lh / 2.0 + 30.0, "Waiting for the picture", ink);
    } else if at_end(&w.posts, app.me.pos) {
        mid(paint, lh / 2.0 + 44.0, "End of robot coverage: a station here takes you farther", [1.0, 0.78, 0.35, 1.0]);
    }
    let age = w.since.elapsed().as_secs_f32();
    if age < KEYS_S {
        let s = crate::guide::keyed("{jump} up   {down} down   {sprint} fast   {match_speed} leave the drone", &app.settings);
        mid(paint, lh - 210.0, &s, [1.0, 1.0, 1.0, 0.9 * (KEYS_S - age).min(1.0)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lamp burns at night and under a roof, not by day, and the sun on the horizon doesn't flicker it.
    #[test]
    fn the_lamp_goes_on_in_the_dark() {
        assert!(dark(false, -0.5, false) && dark(false, 0.9, true) && !dark(false, 0.9, false) && !dark(true, 0.9, false));
        assert!(!dark(false, 0.05, false) && dark(true, 0.05, false), "as it was");
        assert!((lamp_ahead(|_| false) - LAMP_AHEAD).abs() < 0.11, "nothing there");
        assert!((0.2..0.4).contains(&lamp_ahead(|d| (0.4..1.4).contains(&d))), "before a wall a block thick, not behind it");
        assert_eq!(lamp_ahead(|_| true), 0.0);
    }

    /// The pilot is told of the end of the reach just before it, not by another station that reaches on.
    #[test]
    fn the_end_of_the_reach_is_told_before_it() {
        let r = engine::robots::REACH_M;
        let posts = [DVec3::ZERO, DVec3::X * 40.0];
        assert!(!at_end(&posts, DVec3::ZERO) && !at_end(&posts, DVec3::X * 20.0));
        assert!(!at_end(&posts[..1], DVec3::X * (r - 4.0)) && at_end(&posts[..1], DVec3::X * (r - 2.0)));
        assert!(!at_end(&posts, DVec3::X * (r - 2.0)));
    }
}
