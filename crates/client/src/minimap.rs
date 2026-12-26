//! The minimap (ADR 0598): the ground round the player at the screen's top left, a small window on the globe map's own
//! blocks (`sharp.rs`, the same buffer and shader, looked at from straight above: `globe::FLAT`), north up, the player in
//! the middle; its coarse picture where a chunk is not in yet. A frame costs one rectangle, the marks on it and the map's 128-byte view, and the seen masks (some 300 KB) at
//! most twice a second while new ground is uncovered. The setting `minimap` turns it off.
use crate::app::App;
use crate::globe::{Mode, View};
use crate::settings::S;
use crate::{globe, hud, nav};
use glam::DVec3;

/// Its side and its distance from the screen's corner, UI pixels; and the metres of ground in one.
pub(crate) const SIDE: f32 = 176.0;
pub(crate) const EDGE: f32 = 12.0;
const M_PX: f64 = 1.0;
/// Where it is on the screen: left, top, width, height.
pub const WINDOW: [f64; 4] = [EDGE as f64, EDGE as f64, SIDE as f64, SIDE as f64];
/// Half the compass's width (`hud::compass`), which it stays clear of.
pub(crate) const COMPASS: f32 = 280.0;

/// Whether a screen has room for it beside the compass, and over the overlays' pane under it (`App::overlay_pane`).
fn fits(lw: f32, lh: f32) -> bool {
    EDGE + SIDE + EDGE <= lw / 2.0 - COMPASS && lh >= 600.0
}

/// The map's view with `rel` (from its body's centre) in the minimap's middle.
fn view(rel: DVec3, zero: DVec3, radius: f64) -> View {
    let (lat, lon) = nav::geo(rel.normalize(), zero);
    let mid = (EDGE + SIDE / 2.0) as f64;
    View { cx: mid, cy: mid, r: radius / M_PX, lat: lat.clamp(-89.0, 89.0), lon }
}

/// Where direction `d` is on it, None when it is off its edge (a mark `r` wide lies wholly on it).
fn spot(v: &View, d: DVec3, zero: DVec3, r: f32) -> Option<(f32, f32)> {
    let (x, y) = v.project(d, zero).map(|(x, y)| (x as f32, y as f32))?;
    let on = |a: f32| a - r >= EDGE && a + r <= EDGE + SIDE;
    (on(x) && on(y)).then_some((x, y))
}

impl App {
    /// Whether the corner at the top left is the minimap's and the clock's now: in plain play over a body, from the ground up to
    /// where the top bar says space; not beside F3's numbers an open chat, or another's eyes or an instrument's picture.
    pub(crate) fn corner(&self) -> bool {
        let eye = self.me.pos;
        let b = self.world.frame_at(eye);
        let play = self.spawned && self.menu.is_none() && !self.f3 && self.home() != crate::menu::Menu::Title;
        let own_view = self.scope.is_some() || self.looking || self.drone.is_some() || self.helm.is_some() || self.watched_id().is_some();
        let (lw, lh) = self.ui_size();
        // (an open chat's older lines reach up to it)
        let room = fits(lw, lh) && self.typing.is_none();
        play && !own_view && room && b < self.world.bodies.len() && nav::space_line(&self.world, eye).is_none()
    }

    /// The body and view the minimap shows now, if it shows: in its corner, over a body with a map.
    pub(crate) fn minimap(&self) -> Option<(usize, View)> {
        if !self.settings.on(S::Minimap) || !self.corner() {
            return None;
        }
        let eye = self.me.pos;
        let b = self.world.frame_at(eye);
        let body = &self.world.bodies[b];
        self.globe.slots.get(b)?.as_ref()?;
        Some((b, view(eye - body.centre, self.globe.zeros[b], body.radius)))
    }

    /// Draws it: the map's picture in a frame, the waypoints and players on it, and the player with a tail the way they look.
    pub(crate) fn minimap_draw(&self, p: &mut hud::Paint, fwd: DVec3) {
        let Some((b, v)) = self.minimap().filter(|m| self.globe.ready(m.0, Mode::Terrain)) else { return };
        let (g, body, zero) = (&self.globe, &self.world.bodies[b], self.globe.zeros[b]);
        hud::glass(p, EDGE - 3.0, EDGE - 3.0, SIDE + 6.0, SIDE + 6.0);
        p.rect(EDGE, EDGE, SIDE, SIDE, [1.0; 4], globe::GLYPH);
        for w in nav::drawn(&self.waypoints, &self.marks, self.settings.on(S::Marks)).filter(|w| w.body == b && !w.hidden) {
            if let Some((x, y)) = spot(&v, w.rel, zero, 6.0) {
                let c = nav::colour(w.colour);
                hud::icon(p, x + 1.0, y + 1.0, 6.0, w.icon, [0.0, 0.0, 0.0, 0.8]);
                hud::icon(p, x, y, 6.0, w.icon, [c[0], c[1], c[2], 1.0]);
            }
        }
        for o in g.others.iter().filter(|o| o.id != g.id) {
            let pos = DVec3::from_array(o.pos);
            if let Some((x, y)) = spot(&v, pos - body.centre, zero, 3.0).filter(|_| self.world.frame_at(pos) == b) {
                let c = crate::friends::colour(o.id);
                hud::icon(p, x + 1.0, y + 1.0, 5.0, hud::PERSON, [0.0, 0.0, 0.0, 0.8]);
                hud::icon(p, x, y, 5.0, hud::PERSON, [c[0], c[1], c[2], 1.0]);
            }
        }
        let (x, y) = (v.cx as f32, v.cy as f32);
        let way = nav::bearing((self.me.pos - body.centre).normalize(), fwd).to_radians();
        let (dx, dy) = (way.sin() as f32, -way.cos() as f32);
        for k in 1..=3 {
            let s = 5.0 + 5.0 * k as f32;
            p.rect(x + dx * s - 3.0, y + dy * s - 3.0, 6.0, 6.0, [0.0, 0.0, 0.0, 0.9], 0);
            p.rect(x + dx * s - 2.0, y + dy * s - 2.0, 4.0, 4.0, [1.0, 1.0, 1.0, 1.0], 0);
        }
        p.rect(x - 6.0, y - 6.0, 12.0, 12.0, [0.0, 0.0, 0.0, 0.9], 0);
        p.rect(x - 4.0, y - 4.0, 8.0, 8.0, [1.0, 0.85, 0.2, 1.0], 0);
        p.rect(x - 7.0, EDGE + 1.0, 14.0, 13.0, [0.0, 0.0, 0.0, 0.6], 0);
        p.text_px(x - 3.0, EDGE + 4.0, "N", [1.0, 1.0, 1.0, 0.95], hud::SMALL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// You are in its middle, north is up and east is right, a metre is as long both ways, and what is too far is not on it.
    #[test]
    fn it_is_a_map_with_you_in_the_middle_and_north_up() {
        let (zero, radius) = (DVec3::X, 1300.0);
        for (lat, lon) in [(0.0, 0.0), (50.0, 120.0), (-70.0, -179.99)] {
            let me = globe::dir(lat, lon, zero) * (radius + 40.0);
            let v = view(me, zero, radius);
            let mid = EDGE + SIDE / 2.0;
            let deg = (30.0 / radius).to_degrees();
            let near = |d: DVec3, x: f32, y: f32| {
                let got = spot(&v, d, zero, 3.0).unwrap();
                assert!((got.0 - x).abs() < 1.0 && (got.1 - y).abs() < 1.0, "{lat} {lon}: {got:?}, not {x} {y}");
            };
            near(me, mid, mid);
            near(globe::dir(lat + deg, lon, zero), mid, mid - 30.0);
            near(globe::dir(lat, lon + deg / lat.to_radians().cos(), zero), mid + 30.0, mid);
            assert_eq!(spot(&v, globe::dir(lat + 10.0 * deg, lon, zero), zero, 3.0), None, "300 m off is past its edge");
            assert_eq!(spot(&v, -me, zero, 3.0), None, "the far side of the world");
        }
    }

    /// It never reaches the compass: a screen with no room beside it has none.
    #[test]
    fn it_stays_clear_of_the_compass() {
        assert!(fits(1920.0, 1080.0) && fits(960.0, 600.0));
        assert!(!fits(900.0, 1080.0) && !fits(1920.0, 540.0));
        for lw in (600..3000).step_by(10).map(|w| w as f32).filter(|&w| fits(w, 1080.0)) {
            let mut p = hud::Paint::new(lw, 1080.0);
            hud::compass(&mut p, 0.0, &[], &[]);
            let left = p.out.iter().map(|r| (r.xy[0] + 1.0) / 2.0 * lw).fold(f32::MAX, f32::min);
            assert!(EDGE + SIDE + 3.0 <= left, "{lw}: the compass from {left}");
        }
    }
}
