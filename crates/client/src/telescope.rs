//! The star telescope used ([draft] the star telescope): the place button on a placed one puts the player's view through
//! it, the handheld telescope's narrow zoom held without a button (`App::looking`, the wheel zooms 2x to 64x), aimed with
//! the mouse; the place button again, Esc, or a step away leaves it. Through it the real sky the renderer draws: the dig
//! button held on Luna for `MAP_S` names her rock province there and the minerals that form in it, from her baked map
//! (`engine::telescope`); a meteorite on its way is marked where it is, with where it will land.
use super::*;

/// Seconds the dig button is held on Luna before her ground there is named. (half a second: the sky turns her off the reticle in about one at 8x, a day being 30 minutes)
pub(crate) const MAP_S: f64 = 0.5;
/// The zoom it starts at, at least.
const FIRST_ZOOM: f64 = 16.0;
/// Further than this from its telescope, metres, the player has stepped away from it.
const AWAY_M: f64 = 3.0;

/// The telescope looked through: its cell, since when the dig button is held (mapping Luna), and its body's turn last
/// frame (the clock drive, `drive`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mount {
    pub at: Block,
    /// One aboard a ship in flight: the ship's body and the telescope's cell in it (`at` says nothing then).
    pub aboard: Option<(u32, glam::IVec3)>,
    pub held: Option<Instant>,
    /// The body whose frame the eye was in last frame, and its turn then.
    pub sky: Option<(usize, glam::DQuat)>,
    /// Aboard: how far the mouse has moved the look from the middle of the world ahead, radians to the left and up.
    pub off: [f64; 2],
}

/// The look from a ship `off` beside `to`, the way to the world ahead, and the up of the view: `side`, a way across the ship, so the view does
/// not spin when that world stands right over the ship or under it.
pub(crate) fn beside(to: DVec3, side: DVec3, off: [f64; 2]) -> (DVec3, DVec3) {
    let up = (side - to * side.dot(to)).try_normalize().unwrap_or_else(|| to.any_orthonormal_vector());
    let look = glam::DQuat::from_axis_angle(up, off[0]) * to;
    let tip = glam::DQuat::from_axis_angle(look.cross(up), off[1]);
    (tip * look, tip * up)
}

/// The clock drive: the look `look` (unit vector in shared coordinates of the body turned from `was` to `now`, `up` the
/// eye's up) as the yaw change about `up` and the new pitch over its horizon that keep it on the same sky point.
pub(crate) fn drive(was: glam::DQuat, now: glam::DQuat, look: DVec3, up: DVec3) -> (f64, f64) {
    let to = now.inverse() * was * look;
    let (h, th) = ((look - up * look.dot(up)).normalize_or_zero(), (to - up * to.dot(up)).normalize_or_zero());
    let yaw = if h == DVec3::ZERO || th == DVec3::ZERO { 0.0 } else { h.cross(th).dot(up).atan2(h.dot(th)) };
    (yaw, to.dot(up).clamp(-1.0, 1.0).asin())
}

impl App {
    /// The place button on star telescope `b`: the view goes through it, and Luna's map is asked for if it is not in.
    pub(crate) fn mount_use(&mut self, b: Block) {
        self.look_through(Mount { at: b, aboard: None, held: None, sky: None, off: [0.0; 2] });
    }

    /// The star telescope aimed at in a ship in flight, within reach.
    pub(crate) fn scope_aboard(&self) -> Option<(u32, glam::IVec3)> {
        let (id, far, hit, _) = self.aim_body.filter(|_| self.dead.is_none())?;
        let b = self.world.rigid.get(id).filter(|b| b.loose.is_none())?;
        (far <= engine::items::BENCH_REACH && b.cell(hit) == *engine::voyage::TELESCOPE_ID).then_some((id, hit))
    }

    /// The place button on that one: what the ship is bound for is searched for ores through it (`crates/server/src/voyage.rs`).
    pub(crate) fn mount_aboard(&mut self, id: u32, c: glam::IVec3) {
        self.look_through(Mount { at: self.world.block_at(self.me.pos), aboard: Some((id, c)), held: None, sky: None, off: [0.0; 2] });
    }

    /// The ship whose telescope is looked through: it is not drawn, floor and walls are not in the way.
    pub(crate) fn scoped(&self) -> Option<u32> {
        self.mount.and_then(|m| m.aboard).map(|a| a.0)
    }

    /// Looked through one aboard a ship on its way: the look and the view's up from `eye`, held on the world ahead as the ship moves and turns.
    pub(crate) fn mount_look(&self, eye: DVec3) -> Option<(DVec3, DVec3)> {
        let m = self.mount?;
        let ship = self.world.rigid.get(m.aboard?.0)?;
        let to = engine::ship::Goal::of(self.voyage?.0).body().map(|b| b as usize).filter(|b| *b < self.world.bodies.len())?;
        let way = (self.world.place(to, self.world.frame_at(eye)).1 - eye).normalize();
        Some(beside(way, ship.rot * DVec3::X, m.off))
    }

    /// The view comes back from the telescope.
    pub(crate) fn mount_leave(&mut self) {
        if self.mount.take().is_some_and(|m| m.aboard.is_some() && m.held.is_some()) {
            self.link.send(ToServer::Sight(None));
        }
    }

    fn look_through(&mut self, m: Mount) {
        self.mount = Some(m);
        self.glass = self.glass.max(FIRST_ZOOM);
        if let Some(luna) = engine::bodies::moon(&self.world.rows) {
            if let Some(map) = self.world.later_map(luna) {
                self.globe.ask_with(luna, map);
            }
        }
    }

    /// Whether the telescope looked through is to be left (each frame): it is gone, the player is dead or has stepped
    /// `AWAY_M` from it.
    pub(crate) fn mount_gone(&self) -> bool {
        let there = |(id, c): (u32, glam::IVec3)| self.world.rigid.get(id).is_some_and(|b| b.cell(c) == *engine::voyage::TELESCOPE_ID && b.to_world(c.as_dvec3() + 0.5).distance(self.me.pos) <= AWAY_M);
        if let Some(a) = self.mount.and_then(|m| m.aboard) {
            return self.dead.is_some() || !there(a);
        }
        self.mount.is_some_and(|m| self.dead.is_some() || self.world.block(m.at) != BLOCKS.id("star telescope") || self.world.block_centre(m.at).distance(self.me.pos) > AWAY_M)
    }

    /// What the telescope names at the middle of the view from `eye` along `fwd`: Luna's ground there once the dig button
    /// has been held `MAP_S` (or how far the mapping is, 0 to 1), None off Luna.
    pub(crate) fn luna_sight(&self, eye: DVec3, fwd: DVec3) -> Option<(String, f32)> {
        let m = self.mount?;
        if m.aboard.is_some() {
            // (the world the ship is on its way to; any other is only looked at)
            let (to, ..) = self.voyage.filter(|v| v.2.elapsed().as_secs() < 3)?;
            let to = engine::ship::Goal::of(to).body()? as usize;
            let name = &self.world.rows.get(to)?.name;
            return Some(match (engine::telescope::ahead_hit(&self.world, eye, fwd, to), m.held) {
                (None, _) => (format!("Point it at {name}, in the frame"), 0.0),
                (Some(_), None) => ("Hold left click to look for ores".into(), 0.0),
                (Some(_), Some(t)) => (format!("Looking for ores on {name}"), ((t.elapsed().as_secs_f64() / engine::voyage::VOYAGE.telescope.find_s).fract() as f32).max(0.01)),
            });
        }
        let luna = engine::bodies::moon(&self.world.rows)?;
        let d = engine::telescope::body_hit(&self.world, eye, fwd, luna)?;
        let held = m.held.map_or(0.0, |t| t.elapsed().as_secs_f64() / MAP_S);
        if held < 1.0 {
            return Some((if m.held.is_some() { "Mapping Luna's ground...".into() } else { "Luna: hold left click to map her ground here".into() }, held as f32));
        }
        let Some(map) = self.world.bodies[luna].map().or(self.globe.maps[luna].as_ref()) else {
            return Some(("Luna: her map is still being read".into(), 1.0));
        };
        let k = globe::rock_at(map, engine::bake::grid::Grid::bare(map.m as usize, 1.0).locate(d) as usize)?;
        Some((format!("Luna, {}", engine::telescope::province_text(k, luna)), 1.0))
    }
}

/// The telescope's marks over the view (`vp` the camera's view-projection from the origin at `eye`): a reticle, Luna's
/// ground under it, and each meteorite on its way boxed where it is, with where it will land from here.
pub(crate) fn draw(app: &App, paint: &mut hud::Paint, marks: &mut hud::Paint, vp: &glam::Mat4, eye: DVec3, fwd: DVec3, lw: f32, lh: f32) {
    if app.mount.is_none() {
        return;
    }
    let (cx, cy) = (lw / 2.0, lh / 2.0);
    let ink = [0.9, 0.95, 1.0, 0.85];
    for (x, y, w, h) in [(cx - 18.0, cy - 1.0, 12.0, 2.0), (cx + 6.0, cy - 1.0, 12.0, 2.0), (cx - 1.0, cy - 18.0, 2.0, 12.0), (cx - 1.0, cy + 6.0, 2.0, 12.0)] {
        paint.rect(x, y, w, h, ink, 0);
    }
    let line = |paint: &mut hud::Paint, y: f32, s: &str, c: [f32; 4]| paint.text_px(cx - hud::text_width(s) / 2.0, y, s, c, hud::SMALL);
    line(paint, lh - 160.0, "Star telescope: the wheel zooms, right click or Esc leaves", [1.0, 1.0, 1.0, 0.7]);
    // (a band at the foot of the view, clear of Luna's disc at any zoom)
    if let Some((s, k)) = app.luna_sight(eye, fwd) {
        line(paint, lh - 196.0, &s, [1.0, 0.85, 0.45, 1.0]);
        if k > 0.0 && k < 1.0 {
            paint.rect(cx - 60.0, lh - 176.0, 120.0, 4.0, [0.1, 0.1, 0.12, 0.8], 0);
            paint.rect(cx - 60.0, lh - 176.0, 120.0 * k, 4.0, [1.0, 0.85, 0.45, 1.0], 0);
        }
    }
    // the world ahead, for a telescope aboard: framed where it is
    let ahead = app.mount.filter(|m| m.aboard.is_some()).and_then(|_| engine::ship::Goal::of(app.voyage?.0).body());
    if let Some(b) = ahead.map(|b| b as usize).filter(|b| *b < app.world.bodies.len()) {
        let (_, c) = app.world.place(b, app.world.frame_at(eye));
        let clip = *vp * (c - eye).as_vec3().extend(1.0);
        if clip.w > 0.01 {
            let (sx, sy) = ((clip.x / clip.w * 0.5 + 0.5) * lw, (0.5 - clip.y / clip.w * 0.5) * lh);
            let r = ((app.world.bodies[b].radius / (c - eye).length()) as f32 * lh / 2.0 / (app.fov() as f32 / 2.0).to_radians().tan() + 10.0).max(16.0);
            if (0.0..lw).contains(&sx) && (0.0..lh).contains(&sy) {
                for (x, y, w, h) in [(sx - r, sy - r, r / 2.0, 2.0), (sx - r, sy - r, 2.0, r / 2.0), (sx + r / 2.0, sy + r, r / 2.0, 2.0), (sx + r, sy + r / 2.0, 2.0, r / 2.0)] {
                    marks.rect(x, y, w, h, [0.45, 0.85, 1.0, 0.9], 0);
                }
            }
        }
    }
    // the meteorites coming in, as `play::meteor_trails` draws them (its path a point a tick)
    let on = app.world.frame_at(eye);
    let now = Instant::now();
    // (in the band at the foot of the view too, over the Luna line, clear of the HUD at the top)
    let mut y = lh - 222.0;
    for m in app.meteors.iter().filter(|m| m.1.body as usize == on && m.2.len() > 1) {
        let t = now.duration_since(m.0).as_secs_f64();
        let x = t * engine::net::TICK_HZ;
        let k = (x as usize).min(m.2.len() - 2);
        let p = m.2[k].lerp(m.2[k + 1], (x - k as f64).min(1.0));
        let c = app.world.bodies[on].centre;
        let s = format!("Meteorite coming in: will land near {} in {:.0} s", engine::meteorites::way(c, eye, app.world.block_centre(m.1)), (m.3 - t).max(0.0));
        line(paint, y, &s, [1.0, 0.6, 0.35, 1.0]);
        y -= 22.0;
        let clip = *vp * (p - eye).as_vec3().extend(1.0);
        if clip.w > 0.01 {
            let (sx, sy) = ((clip.x / clip.w * 0.5 + 0.5) * lw, (0.5 - clip.y / clip.w * 0.5) * lh);
            if (0.0..lw).contains(&sx) && (0.0..lh).contains(&sy) {
                let r = 14.0;
                let orange = [1.0, 0.6, 0.35, 0.95];
                for (x, y, w, h) in [(sx - r, sy - r, 2.0 * r, 2.0), (sx - r, sy + r - 2.0, 2.0 * r, 2.0), (sx - r, sy - r, 2.0, 2.0 * r), (sx + r - 2.0, sy - r, 2.0, 2.0 * r)] {
                    marks.rect(x, y, w, h, orange, 0);
                }
                marks.text_px(sx + r + 6.0, sy - 6.0, "meteorite", orange, hud::SMALL);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The world ahead is in the middle wherever it stands from the ship, over it, under it or beside, and the mouse moves the look off it.
    #[test]
    fn the_look_from_a_ship_stays_on_the_world_ahead() {
        for to in [DVec3::Z, -DVec3::Z, DVec3::Y, DVec3::X] {
            let (look, up) = beside(to, DVec3::X, [0.0; 2]);
            assert!(look.distance(to) < 1e-9 && look.dot(up).abs() < 1e-9 && (up.length() - 1.0).abs() < 1e-9, "{to}");
            let (moved, tipped) = beside(to, DVec3::X, [0.01, 0.02]);
            assert!((moved.dot(up.cross(look)) - 0.01).abs() < 1e-3 && (moved.dot(up) - 0.02).abs() < 1e-3 && moved.dot(tipped).abs() < 1e-9, "{to}");
        }
    }

    /// The clock drive keeps a look on the same point of the sky as the body turns under it: a star due east on the
    /// horizon at the equator, the body a quarter turn on, is overhead; the pole star stays put on the north horizon.
    #[test]
    fn the_clock_drive_follows_the_sky() {
        let (was, now) = (glam::DQuat::IDENTITY, glam::DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2));
        // at the equator on +x, up is +x; east is +y (the body turns about +z, east-ward)
        let (_, pitch) = drive(was, now, DVec3::Y, DVec3::X);
        assert!((pitch.to_degrees() - 90.0).abs() < 1e-6, "{pitch}");
        let (yaw, pitch) = drive(was, glam::DQuat::from_rotation_z(0.01), DVec3::Z, DVec3::X);
        assert!(yaw.abs() < 1e-9 && pitch.abs() < 1e-9, "the pole star on the north horizon at the equator: {yaw} {pitch}");
        // a small turn: the look moves by as much over the sky
        let a = 0.02;
        let look = DVec3::new(1.0, 1.0, 0.5).normalize();
        let (yaw, pitch) = drive(was, glam::DQuat::from_rotation_z(a), look, DVec3::X);
        let h = (look - DVec3::X * look.x).normalize();
        let back = glam::DQuat::from_axis_angle(DVec3::X, yaw) * h;
        let got = glam::DQuat::from_axis_angle(back.cross(DVec3::X).normalize(), pitch) * back;
        assert!(got.distance(glam::DQuat::from_rotation_z(-a) * look) < 1e-9, "{got} {}", glam::DQuat::from_rotation_z(-a) * look);
    }
}
