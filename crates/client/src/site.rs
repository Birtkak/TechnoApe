//! The place a ship is to land, picked on the map ([draft], the developer, 2026-12-23): a click on the ground in the Travel view at a ship's helm. The
//! nearest even ground is looked for there (`engine::site`, as the server does), shown as wide as the ship, and the card has the key that
//! flies there.
use crate::app::App;
use crate::hud::{self, Paint};
use crate::places::{line, Act, Line, Pick, Sign, View, AMBER, GREEN, GREY, RED};
use engine::landing::Spot;
use engine::net::ToServer;
use engine::ship::{Dock, Goal};
use engine::site::{self, Search};
use glam::DVec3;
use std::time::{Duration, Instant};

/// The time a frame of the map spends on looking for even ground.
const BUDGET: Duration = Duration::from_millis(2);
pub(crate) const NAME: &str = "Landing spot";

/// A place picked.
pub(crate) struct Site {
    pub(crate) body: usize,
    /// The direction pointed at, from the body's middle.
    dir: DVec3,
    /// How far the ship's hull stands out from its middle, m.
    reach: f64,
    search: Search,
    /// When the ship was sent there.
    sent: Option<Instant>,
}

impl Site {
    /// The nearest even ground there, as a direction; the one pointed at until it is known.
    fn dir(&self) -> DVec3 {
        self.search.found().map_or(self.dir, |f| f.0)
    }
}

/// What the ground is there, in a line, and its colour; `known` whether that body's ground is in, so that it can be looked at.
fn says(found: Option<Spot>, known: bool) -> Line {
    match found {
        Some(Spot::Even) => line(Sign::Spot, "Even ground", GREEN),
        Some(Spot::Uneven(n)) => line(Sign::Warn, format!("Uneven by {n} m"), RED),
        Some(Spot::Water) => line(Sign::Warn, "Water: the ship will float", AMBER),
        None if known => line(Sign::Time, "Looking...", GREY),
        None => line(Sign::Time, "Checked on arrival", GREY),
    }
}

impl App {
    /// Whether the ship flown can land on body `b` at a place picked for it.
    fn site_can(&self, b: usize) -> bool {
        self.helm.is_some_and(|h| h.bag.is_none() && !h.orbit) && self.world.bodies.get(b).is_some_and(|b| !b.gas)
    }

    /// The place at `dir` from body `b`'s middle picked for the ship flown to land; false where it cannot.
    pub(crate) fn site_pick(&mut self, b: usize, dir: DVec3) -> bool {
        let Some(ship) = self.helm.filter(|_| self.site_can(b)).and_then(|h| self.world.rigid.get(h.body)) else { return false };
        let reach = site::reach(ship.dims);
        self.globe.site = Some(Site { body: b, dir: dir.normalize_or(DVec3::Z), reach, search: Search::new(b, dir, reach), sent: None });
        true
    }

    /// Where the picked place is: its body, and from that body's middle.
    pub(crate) fn site_spot(&self) -> Option<(usize, DVec3)> {
        let s = self.globe.site.as_ref()?;
        let body = self.world.bodies.get(s.body)?;
        Some((s.body, body.stand_point(s.dir()) - body.centre))
    }

    /// A frame of it: the look for even ground goes on, and a place whose ship is down, left or sent elsewhere is let go.
    pub(crate) fn site_frame(&mut self) {
        let Some(s) = self.globe.site.as_mut() else { return };
        let on = self.helm.filter(|h| h.bag.is_none()).is_some_and(|h| match s.sent {
            // (the server's word that it is under way takes a moment)
            Some(t) => t.elapsed().as_secs() < 3 || h.landing || h.eta > 0.0 || h.to.map(Goal::of).and_then(Goal::body) == Some(s.body as u16),
            None => true,
        });
        if !on {
            self.globe.site = None;
            if self.globe.picked == Some(Pick::Site) {
                self.globe.picked = None;
            }
        } else if self.world.loaded(s.body) {
            s.search.step(&self.world, BUDGET);
        }
    }

    /// Whether the ship is on its way to the picked place.
    pub(crate) fn site_bound(&self) -> bool {
        self.globe.site.as_ref().is_some_and(|s| s.sent.is_some())
    }

    /// What the ground at the picked place is, for its card.
    pub(crate) fn site_line(&self) -> Option<Line> {
        let s = self.globe.site.as_ref()?;
        Some(says(s.search.found().map(|f| f.1), self.world.loaded(s.body)))
    }

    /// The key that lands the ship flown at a place on body `b`, beside what is said of the way there; no key where it cannot go.
    pub(crate) fn site_way(&self, b: usize) -> (Vec<Line>, Vec<(Act, String)>) {
        if !self.site_can(b) {
            return Default::default();
        }
        let key = vec![(Act::Land, "Land here".to_string())];
        let h = self.helm.expect("a ship is flown");
        if h.eta > 0.0 {
            // (between two worlds only the place on the one it goes to can change)
            let there = h.to.map(Goal::of).and_then(Goal::body) == Some(b as u16);
            return (self.globe_busy().unwrap_or_default(), if there { key } else { Vec::new() });
        }
        if h.dock == Dock::Away && self.world.nearest(self.me.pos) == b {
            return (Vec::new(), key);
        }
        let (lines, acts) = self.globe_trip(b as u16, "Needs a ship");
        (lines, if acts.is_empty() { Vec::new() } else { key })
    }

    /// The ship flown sent to the thing picked: the place itself, or a waypoint, a ship or home, which then is the place.
    pub(crate) fn site_go(&mut self, pick: Pick) {
        if pick != Pick::Site {
            let Some((b, rel)) = self.globe_spot(pick) else { return };
            if !self.site_pick(b, rel) {
                return;
            }
        }
        if let Some(s) = &mut self.globe.site {
            s.sent = Some(Instant::now());
            self.link.send(ToServer::Land { body: s.body as u16, dir: s.dir.to_array() });
            self.set_menu(None);
        }
    }

    /// The ground the ship will stand on, a disc as wide as it is turned any way, once that is wide enough to see; `scale` pixels a metre.
    pub(crate) fn site_draw(&self, p: &mut Paint, scale: f64, disc: u32, at: impl Fn(DVec3) -> Option<(f32, f32)>) {
        let (g, Some(s)) = (&self.globe, self.globe.site.as_ref()) else { return };
        if s.body != g.body || g.page != View::Travel {
            return;
        }
        let Some((x, y)) = self.site_spot().and_then(|s| at(s.1)) else { return };
        let c = self.site_line().map_or(GREY, |l| l.ink);
        let r = (s.reach * scale) as f32;
        if r > 6.0 {
            p.rect(x - r, y - r, 2.0 * r, 2.0 * r, [c[0], c[1], c[2], 0.4], disc);
        }
        hud::icon(p, x + 1.5, y + 1.5, 8.0, 1, [0.0, 0.0, 0.0, 0.8]);
        hud::icon(p, x, y, 8.0, 1, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::BRIEF;

    #[test]
    fn the_ground_is_told_in_one_short_line() {
        let all = [Some(Spot::Even), Some(Spot::Uneven(23)), Some(Spot::Water), None].map(|s| says(s, true));
        assert_eq!(all.each_ref().map(|l| l.text.as_str()), ["Even ground", "Uneven by 23 m", "Water: the ship will float", "Looking..."]);
        assert_eq!((all[0].ink, all[1].ink), (GREEN, RED));
        assert!(all.iter().all(|l| l.text.len() <= BRIEF));
        assert_eq!(says(None, false).text, "Checked on arrival");
    }
}
