//! The place a ship is to land, picked on the map (ADR 0638, the developer, 2026-12-23): a click on the ground in the Travel view at a ship's helm. The
//! nearest even ground is looked for there (`engine::site`, as the server does), shown as wide as the ship, and the card says what the way takes
//! (the server's word) and has the key that flies there. The place it then flies to is the server's, and stays on the map.
use crate::app::App;
use crate::hud::{self, Paint};
use crate::menu::Menu;
use crate::places::{self, line, Act, Line, Pick, Sign, View, AMBER, GREEN, GREY, RED};
use engine::landing::Spot;
use engine::net::ToServer;
use engine::ship::{Can, Way};
use engine::site::{self, Search, Told};
use glam::DVec3;
use std::time::{Duration, Instant};

/// The time a frame of the map spends on looking for even ground.
const BUDGET: Duration = Duration::from_millis(2);
pub(crate) const NAME: &str = "Landing spot";

/// A place picked, the ship not sent there yet.
pub(crate) struct Site {
    pub(crate) body: usize,
    /// The direction pointed at, from the body's middle.
    dir: DVec3,
    /// How far the ship's hull stands out from its middle, m.
    reach: f64,
    search: Search,
    /// What the way there takes, by the server, and when it was last asked.
    way: Option<Way>,
    asked: Option<Instant>,
    /// Whether the ship was told to fly there, and the server's word on it is awaited.
    sent: bool,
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
        Some(Spot::Water) => line(Sign::Warn, "Sea or lake: the ship floats", AMBER),
        Some(Spot::Lava) => line(Sign::Warn, "Lava: don't land here", RED),
        None if known => line(Sign::Time, "Looking...", GREY),
        None => line(Sign::Time, "Checked on arrival", GREY),
    }
}

impl App {
    /// Whether the ship flown can land on body `b` at a place picked for it.
    fn site_can(&self, b: usize) -> bool {
        self.helm.is_some_and(|h| h.bag.is_none() && !h.orbit && !h.mate) && self.world.bodies.get(b).is_some_and(|b| !b.gas)
    }

    /// The place at `dir` from body `b`'s middle picked for the ship flown to land; false where it cannot.
    pub(crate) fn site_pick(&mut self, b: usize, dir: DVec3) -> bool {
        let Some(ship) = self.helm.filter(|_| self.site_can(b)).and_then(|h| self.world.rigid.get(h.body)) else { return false };
        let (reach, dir) = (site::reach(ship.dims), dir.normalize_or(DVec3::Z));
        self.globe.site = Some(Site { body: b, dir, reach, search: Search::new(b, dir, reach), way: None, asked: None, sent: false });
        self.globe.picked = Some(Pick::Site);
        true
    }

    /// Where the place picked is, or else the one the ship flies to: its body, and from that body's middle.
    pub(crate) fn site_spot(&self) -> Option<(usize, DVec3)> {
        let (b, dir) = self.globe.site.as_ref().map(|s| (s.body, s.dir())).or(self.globe.aim)?;
        let body = self.world.bodies.get(b)?;
        Some((b, body.stand_point(dir) - body.centre))
    }

    /// The server's word on landing places.
    pub(crate) fn site_told(&mut self, t: Told) {
        match t {
            Told::Aim(a) => {
                self.globe.aim = a.map(|(b, d)| (b as usize, DVec3::from_array(d)));
                if self.globe.aim.is_some() {
                    self.site_away();
                }
            }
            Told::Way(dir, way) => {
                if let Some(s) = self.globe.site.as_mut().filter(|s| s.dir.to_array() == dir && s.body == way.to as usize) {
                    s.way = Some(way);
                }
            }
        }
    }

    /// The ship is on its way to the place it was sent to: the map has done its work.
    fn site_away(&mut self) {
        if self.globe.site.as_ref().is_some_and(|s| s.sent) {
            self.globe.site = None;
            if matches!(self.menu, Some(Menu::Globe)) {
                self.set_menu(None);
            }
        }
    }

    /// A frame of it: the look for even ground goes on, the way there is asked about once a second, and a place not picked any more is let go.
    pub(crate) fn site_frame(&mut self) {
        let helm = self.helm.filter(|h| h.bag.is_none());
        if self.globe.site.is_none() && self.globe.aim.is_none() && self.globe.picked == Some(Pick::Site) {
            self.globe.picked = None;
        }
        // (over the place already it only lands)
        if helm.is_some_and(|h| h.landing) {
            self.site_away();
        }
        let shown = matches!(self.menu, Some(Menu::Globe)) && self.globe.picked == Some(Pick::Site);
        let Some(s) = self.globe.site.as_mut() else { return };
        if helm.is_none() || !shown {
            self.globe.site = None;
            return;
        }
        if s.asked.is_none_or(|t| t.elapsed().as_secs_f64() > 1.0) {
            s.asked = Some(Instant::now());
            self.link.send(ToServer::Land { body: s.body as u16, dir: s.dir.to_array(), go: false });
        }
        if self.world.loaded(s.body) {
            let t = Instant::now();
            while s.search.step(&self.world, 32 * site::NEW).is_none() && t.elapsed() < BUDGET {}
        }
    }

    /// Whether the place on the map is where the ship flies to, not one just picked.
    pub(crate) fn site_bound(&self) -> bool {
        self.globe.site.is_none() && self.globe.aim.is_some()
    }

    /// What the ground at the picked place is, for its card.
    pub(crate) fn site_line(&self) -> Option<Line> {
        let s = self.globe.site.as_ref()?;
        Some(says(s.search.found().map(|f| f.1), self.world.loaded(s.body)))
    }

    /// Whether the ship flown can be sent to a place on body `b` now: not between two worlds.
    pub(crate) fn site_key(&self, b: usize) -> bool {
        self.site_can(b) && self.helm.is_some_and(|h| h.eta <= 0.0)
    }

    /// The card's words and key about the way to the place picked, or the one the ship flies to.
    pub(crate) fn site_way(&self) -> (Vec<Line>, Vec<(Act, String)>) {
        let busy = self.globe_busy();
        if self.site_bound() {
            // (between two worlds, or on its hop, there is no turning back)
            let stop = if busy.is_none() && self.flies() { vec![(Act::Stop, "Call it off".into())] } else { Vec::new() };
            return (busy.unwrap_or_else(|| vec![line(Sign::Do, "On the way", hud::CYAN)]), stop);
        }
        match (busy, self.globe.site.as_ref().and_then(|s| s.way.as_ref())) {
            (Some(lines), _) => (lines, Vec::new()),
            (None, None) => (vec![line(Sign::Time, "...", GREY)], Vec::new()),
            (None, Some(w)) => (places::trip(w), if w.can == Can::Go { vec![(Act::Land, "Land here".into())] } else { Vec::new() }),
        }
    }

    /// The ship flown sent to the thing picked: the place itself, or a waypoint, a ship or home, which then is the place. The map closes once it is under way.
    pub(crate) fn site_go(&mut self, pick: Pick) {
        if pick != Pick::Site {
            let Some((b, rel)) = self.globe_spot(pick) else { return };
            if !self.site_pick(b, rel) {
                return;
            }
        }
        if let Some(s) = &mut self.globe.site {
            s.sent = true;
            self.link.send(ToServer::Land { body: s.body as u16, dir: s.dir.to_array(), go: true });
        }
    }

    /// The places on the map, the one the ship flies to and the one picked, each with the ground the ship will stand on: a disc as wide as it is turned any
    /// way, once that is wide enough to see; `scale` pixels a metre.
    pub(crate) fn site_draw(&self, p: &mut Paint, scale: f64, disc: u32, at: impl Fn(DVec3) -> Option<(f32, f32)>) {
        let g = &self.globe;
        if g.page != View::Travel {
            return;
        }
        let ship = self.helm.and_then(|h| self.world.rigid.get(h.body)).map_or(0.0, |b| site::reach(b.dims));
        let aim = g.aim.map(|(b, d)| (b, d, ship, hud::CYAN));
        let new = g.site.as_ref().map(|s| (s.body, s.dir(), s.reach, self.site_line().map_or(GREY, |l| l.ink)));
        for (_, dir, reach, c) in [aim, new].into_iter().flatten().filter(|s| s.0 == g.body) {
            let body = &self.world.bodies[g.body];
            let Some((x, y)) = at(body.stand_point(dir) - body.centre) else { continue };
            let r = (reach * scale) as f32;
            if r > 6.0 {
                p.rect(x - r, y - r, 2.0 * r, 2.0 * r, [c[0], c[1], c[2], 0.4], disc);
            }
            hud::icon(p, x + 1.5, y + 1.5, 8.0, 1, [0.0, 0.0, 0.0, 0.8]);
            hud::icon(p, x, y, 8.0, 1, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::BRIEF;

    #[test]
    fn the_ground_is_told_in_one_short_line() {
        let all = [Some(Spot::Even), Some(Spot::Uneven(23)), Some(Spot::Water), Some(Spot::Lava), None].map(|s| says(s, true));
        assert_eq!(all.each_ref().map(|l| l.text.as_str()), ["Even ground", "Uneven by 23 m", "Sea or lake: the ship floats", "Lava: don't land here", "Looking..."]);
        assert_eq!((all[0].ink, all[1].ink, all[3].ink), (GREEN, RED, RED));
        assert!(all.iter().all(|l| l.text.len() <= BRIEF));
        assert_eq!(says(None, false).text, "Checked on arrival");
    }
}
