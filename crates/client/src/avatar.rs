//! The player drone worked through ([draft], `engine::avatar`): the server puts this player into it, so all of play goes on as on foot;
//! what differs is here: it hovers at its own two speeds, is held to its robots' reach, shows no hand, and X leaves it.
// shortcut: the pilot's own body is not drawn when they work beside it (the server tells nobody of themselves)
use super::*;
use engine::avatar::{self as a, Told};

/// How near the end of the reach the pilot is told of it, metres.
const NEAR_END: f64 = 3.0;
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
}

impl App {
    /// The server's word on the player drone this player works through.
    pub(crate) fn told_avatar(&mut self, t: Option<Told>) {
        let same = matches!((&t, &self.avatar), (Some(t), Some(w)) if t.pad == w.pad);
        if !same {
            // (another body: other ways of seeing, a menu, a shape or a dig held, let go)
            (self.scope, self.mount, self.looking, self.zoomed, self.held) = (None, None, false, false, None);
            if self.menu.is_some() {
                self.set_menu(None);
            }
            self.link.send(ToServer::Dig(None));
            self.flying = false;
        }
        let since = self.avatar.as_ref().filter(|_| same).map_or_else(Instant::now, |w| w.since);
        self.avatar = t.map(|t| Worn { pad: t.pad, name: t.name, posts: t.posts.into_iter().map(DVec3::from_array).collect(), console: t.console, since });
    }

    #[allow(dead_code)] // (for the alarms from far factories)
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
        mid(paint, lh / 2.0 + 44.0, "End of robot coverage: build a robot station to go on", [1.0, 0.78, 0.35, 1.0]);
    }
    let age = w.since.elapsed().as_secs_f32();
    if age < KEYS_S {
        let s = format!("{} and {} fly up and down, {} is fast, {} leaves the drone", app.settings.key_text(Act::Jump), app.settings.key_text(Act::Down), app.settings.key_text(Act::Sprint), app.settings.key_text(Act::Match));
        mid(paint, lh - 210.0, &s, [1.0, 1.0, 1.0, 0.9 * (KEYS_S - age).min(1.0)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
