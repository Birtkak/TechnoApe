//! What comes into the air fast ([draft], `engine::entry`; the developer, 2026-12-24): the fire round a ship and behind it (flame.wgsl marches through it), its hull red hot where the wind meets
//! it, the smoke it leaves, the roar and the shaking of who is in it or near. The pieces of one that broke up burn the same way.
use crate::app::App;
use crate::flame::Sheath;
use crate::fx::{self, At};
use crate::rigid::{far_out, on_body, Seen, EYE_SLOT, LIT};
use engine::rigid::Rigid;
use engine::world::World;
use glam::{DMat3, DQuat, DVec3, IVec3, Vec3};
use std::f32::consts::TAU;
use std::time::Instant;

/// Slower than this nothing in the air is looked at, m/s.
const SLOW: f64 = 40.0;
/// The seconds its fire takes to come and to go (a tick's place comes a little early or late, and its speed with it).
const EASE: f32 = 0.4;
/// No news of a body for this long: it stands still, s.
const STILL_S: f32 = 0.2;
/// The sides its outline is known by, and how many of its cells say it.
const SIDES: usize = 12;
const ASKED: usize = 400;
/// Its fire is drawn thicker than it is from farther off than so many times its hull's half width, up to `LARGER` times: a falling star is seen from far.
const FAR: f32 = 60.0;
const LARGER: f32 = 3.5;
/// One who flies it sees it from behind, through its tail: none of that nearer than the first of these times the way to the hull, all of it past the second.
const CLEAR: (f32, f32) = (0.5, 1.1);
/// The noise its fire is torn by comes round again after so many of its radii (flame.wgsl `burnt`: 64 numbers, each a twentieth of a radius or a multiple).
const ROUND: f32 = 1280.0;
/// Its smoke at one puff is so many billows at most, spread over the way since the last: from near, where each is dear, and from far, where it must draw a line.
const BILLOWS: (usize, usize) = (4, 8);
/// How deep behind its foremost block a hull glows, a share of its length and m at least, and how brightly at the
/// most.
const DEEP: (f32, f32) = (0.3, 4.0);
const EMBER: f32 = 6.0;
/// Heard whole within this of its hull, m.
const LOUD_M: f64 = 40.0;
/// How far its lamp reaches out counts its size up to here, m, and its smoke's billows are no larger than this many times their row's.
const LAMP_M: f32 = 8.0;
const BILLOW: f32 = 5.0;

/// How a body burns as it comes in: how hot, 0 to 1, the way it goes in its own cells, and how far the foremost block of its hull is that way from its middle
/// and how far back from there it glows, m.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Hot {
    pub heat: f32,
    pub way: DVec3,
    pub front: f32,
    pub deep: f32,
    /// How far its fire has streamed by, in its radii: counted on frame by frame, so it streams on evenly while its heat and length change.
    pub gone: f32,
}

impl Hot {
    /// How red block `c` of `body` glows, as a particle's glow (its `info`'s top byte): one the wind meets, near the foremost.
    pub(crate) fn ember(&self, body: &Rigid, com: DVec3, c: IVec3) -> u32 {
        if self.heat < 0.02 {
            return 0;
        }
        let deep = self.front - (c.as_dvec3() + 0.5 - com).dot(self.way) as f32 - 0.5;
        if deep > self.deep {
            return 0;
        }
        // (a side open across the wind is heated half as much)
        let meets = engine::pipes::FACES.iter().filter(|d| !body.solid(c + **d)).map(|d| 0.5 + 0.5 * d.as_dvec3().dot(self.way)).fold(0.0, f64::max) as f32;
        ((self.heat.sqrt() * meets * (1.0 - deep.max(0.0) / self.deep) * EMBER * 32.0) as u32).min(255) << 24
    }
}

/// A hull as the wind meets it: how far it reaches ahead and behind its middle along its way, and to each of `SIDES` across it, m.
struct Hull {
    front: f32,
    back: f32,
    round: [f32; SIDES],
}

impl Hull {
    /// Of `cells` (their middles from the body's), whose axes with the wind along z are `to`.
    fn of(cells: impl Iterator<Item = DVec3>, to: DMat3) -> Hull {
        let mut h = Hull { front: f32::MIN, back: f32::MAX, round: [0.0; SIDES] };
        let ways: [(f32, f32); SIDES] = std::array::from_fn(|k| (k as f32 / SIDES as f32 * TAU).sin_cos());
        for c in cells {
            let p = (to.transpose() * c).as_vec3();
            (h.front, h.back) = (h.front.max(p.z + 0.5), h.back.min(p.z - 0.5));
            for (r, (s, k)) in h.round.iter_mut().zip(ways) {
                *r = r.max(p.x * k + p.y * s + 0.5);
            }
        }
        h
    }

    fn middling(&self) -> f32 {
        self.round.iter().sum::<f32>() / SIDES as f32
    }

    /// How far from the line of its way its cells reach (the corners between two of `SIDES` too).
    fn widest(&self) -> f32 {
        self.round.iter().fold(0.0f32, |a, r| a.max(*r)) + 1.0
    }

    /// How long its fire is from its front, m, drawn `large` times its size.
    fn long(&self, heat: f32, large: f32) -> f32 {
        self.front - self.back + self.middling() * (3.0 + 13.0 * heat) * large.max(1.0)
    }

    /// How many of its radii of gas go by in a second.
    fn streams(&self, heat: f32) -> f32 {
        (30.0 + 60.0 * heat) / self.middling().max(0.5) + 2.0
    }

    /// Its fire: a dome of white hot air before it, a layer along its sides and a tail behind that burns out, drawn `thick` times as thick for an eye far off;
    /// `clear`: where that gas begins and is whole, m from the eye. Where it stands and its colours are the caller's.
    fn fire(&self, heat: f32, gone: f32, thick: f32, clear: (f32, f32)) -> Sheath {
        let r = self.middling().max(0.5);
        Sheath { r, heat, thick, front: self.front / r, back: self.back / r, long: self.long(heat, thick) / r, gone, near: clear.0, whole: clear.1, round: self.round.map(|x| x / r), ..Default::default() }
    }
}

/// Where the fire begins and is whole, m from the eye of one who flies the ship and sees it `gap` m off its hull; for one in its cabin all of it.
fn clear(gap: f32) -> (f32, f32) {
    (gap.max(0.0) * CLEAR.0, gap.max(0.0) * CLEAR.1)
}

/// How hot body `s` is in the air of `world` now, not eased, and the way it goes; none for one that stands or is between two bodies.
fn burns(world: &World, s: &Seen, now: Instant) -> Option<(f32, DVec3)> {
    let v = s.speed(now, STILL_S);
    if v.length_squared() < SLOW * SLOW {
        return None;
    }
    // (in a giant's air against that air: it carries everything along)
    let v = v - world.deep_at(s.body.pos).map_or(DVec3::ZERO, |h| h.vel * h.share);
    let heat = engine::entry::heat(world.air_rho(s.body.pos), v, world.up_at(s.body.pos));
    (heat > 0.0).then(|| (heat as f32, v.normalize()))
}

impl App {
    /// The fire, the glow and the smoke of everything that comes in fast now, `dt` s after the last, `puff`: its smoke is due.
    pub(crate) fn entries(&mut self, now: Instant, dt: f32, puff: bool) {
        self.liftoff.entry = 0.0;
        let eye = self.view_at();
        // (from its helm it is seen from well behind: `camera`)
        let behind = (self.third() && self.photo.is_none()).then(|| self.camera_reach(crate::play::CAM_REACH));
        let mine = self.aboard.map(|a| a.0);
        let far_from = far_out(&self.world, eye);
        let row = self.fx.set.rows.iter().find(|r| r.name == "entry fire");
        let (mut lamps, mut smoke): (_, Option<(f64, Vec<At>, f32)>) = (Vec::new(), None);
        for s in self.rigid.values_mut().filter(|s| s.body.loose.is_none() && !s.yard && !s.floats()) {
            let is = burns(&self.world, s, now);
            if is.is_none() && s.hot.heat == 0.0 {
                continue;
            }
            let (pos, rot) = s.pose(now);
            let (to, k) = (is.map_or(0.0, |i| i.0), (dt / EASE).min(1.0));
            s.hot.heat += (to - s.hot.heat) * k;
            if let Some((_, way)) = is {
                s.hot.way = rot.inverse() * way;
            }
            if s.hot.heat < 0.01 && to == 0.0 {
                s.hot = Hot::default();
                continue;
            }
            let shape = s.body.shape.as_ref().expect("made in Seen::new");
            let off = pos.distance(eye);
            self.liftoff.entry = self.liftoff.entry.max(s.hot.heat * (LOUD_M / (off - shape.radius).max(LOUD_M)) as f32);
            let (a, b) = s.hot.way.any_orthonormal_pair();
            let axes = DMat3::from_cols(a, b, s.hot.way);
            let every = s.cells().len().div_ceil(ASKED).max(1);
            let hull = Hull::of(s.cells().step_by(every).map(|c| c.as_dvec3() + 0.5 - shape.com), axes);
            // (engines and legs stand before the hull itself, drawn as their models: they take no glow)
            let plate = s.plates().step_by(every).map(|c| (c.as_dvec3() + 0.5 - shape.com).dot(s.hot.way) as f32 + 0.5).fold(f32::MIN, f32::max);
            (s.hot.front, s.hot.deep) = (plate, ((hull.front - hull.back) * DEEP.0).max(DEEP.1));
            let Some(row) = row.filter(|_| off < crate::rigid::drawn(s)) else { continue };
            let gap = behind.filter(|_| mine == Some(s.body.id)).map_or(0.0, |far| (pos.distance(eye - self.cam.1 * far) - shape.radius) as f32);
            let (bi, pos, turned) = on_body(&self.world, pos, rot);
            let from = far_from.filter(|f| f.0 == bi);
            let origin = self.world.bodies[bi].centre + from.map_or(DVec3::ZERO, |f| f.1);
            let slot = from.map_or(fx::slot_word(bi as u16), |_| EYE_SLOT as u32);
            let to = turned * DQuat::from_mat3(&axes);
            let (heat, r) = (s.hot.heat, hull.middling());
            let large = (off as f32 / (FAR * r.max(1.0))).clamp(1.0, LARGER);
            s.hot.gone = (s.hot.gone + hull.streams(heat) * dt) % ROUND;
            let fire = hull.fire(heat, s.hot.gone, large, clear(gap));
            self.flames.sheathe(fire, row, s.body.id, pos, to, origin, slot);
            let glow = fx::gradient_at(&row.grad, 0.3).map(|x| x * LIT * r.min(LAMP_M) * 0.5 * heat);
            lamps.push(((bi as u16, pos + to * DVec3::Z * (hull.front + 0.3 * r) as f64, glow), to * DVec3::Z, hull.widest()));
            // (the smoke of the nearest alone: billows are the dearest thing to draw)
            if puff && smoke.as_ref().is_none_or(|s| off < s.0) {
                let k = (0.45 * r).clamp(0.6, BILLOW) * (0.5 + 0.5 * heat) * large;
                // (one every few billows' width of the way since the last puff, so the trail has no holes)
                let gone = s.speed(now, STILL_S).length() * crate::rigid::PUFFS as f64;
                let n = ((gone / (3.0 * k as f64)).ceil() as usize).clamp(1, if large > 1.2 { BILLOWS.1 } else { BILLOWS.0 });
                let end = pos - to * DVec3::Z * (hull.long(heat, large) * 0.6 - hull.front) as f64;
                let ats = (0..n).map(|i| At::point(bi as u16, end - to * DVec3::Z * (gone * i as f64 / n as f64) - self.world.bodies[bi].centre, to * DVec3::Z * 12.0, 0.0));
                smoke = Some((off, ats.collect(), k));
            }
        }
        lamps.into_iter().for_each(|(l, dir, wide)| self.fx.lamp_along(l, dir, wide));
        if let Some((_, ats, k)) = smoke {
            self.fx.play_scaled_all("entry smoke", &ats, k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tower() -> Hull {
        // 6 x 6 x 20, coming down on its foot
        let cells = (0..720).map(|k| IVec3::new(k % 6, k / 6 % 6, k / 36).as_dvec3() + 0.5 - DVec3::new(3.0, 3.0, 10.0));
        Hull::of(cells, DMat3::from_cols(DVec3::X, DVec3::NEG_Y, DVec3::NEG_Z))
    }

    /// Its fire is told by the hull's own shape, longer the hotter; one who flies it sees none of the tail near the eye, one in its cabin all of it.
    #[test]
    fn the_fire_goes_round_the_hull() {
        let h = tower();
        assert!((h.front - 10.0).abs() < 0.01 && (h.back + 10.0).abs() < 0.01 && (3.0..4.6).contains(&h.middling()), "{} {}", h.front, h.middling());
        let f = h.fire(1.0, 0.0, 1.0, clear(20.0));
        assert!((f.front * f.r - 10.0).abs() < 0.01 && (f.back * f.r + 10.0).abs() < 0.01);
        // (its flat sides are 3 m out, its corners farther)
        assert!((f.round[0] * f.r - 3.0).abs() < 0.6 && f.round[1] > f.round[0], "{:?}", f.round);
        let long = |heat| h.fire(heat, 0.0, 1.0, (0.0, 0.0)).long;
        assert!(long(1.0) > long(0.2) + 2.0 && long(0.01) > f.front - f.back, "the tail is behind the hull");
        assert!(f.near > 5.0 && f.near < 20.0 && f.whole > f.near && clear(-3.0) == (0.0, 0.0));
    }

    /// The noise of the fire is where it was when its count begins again: every place in it is a whole round of the 64 numbers farther.
    #[test]
    fn the_fire_streams_on_as_its_count_begins_again() {
        let src = include_str!("flame.wgsl");
        for k in [0.35f32, 1.1] {
            assert!(src.contains(&format!("s * {k:?}")), "{k}");
            let rounds = ROUND * k / 64.0;
            assert!((rounds - rounds.round()).abs() < 1e-4, "{k}: {rounds}");
        }
        assert_eq!(src.matches("s * 0.35").count() + src.matches("s * 1.1").count(), 2);
    }

    /// Only the blocks the wind meets glow, near the front of the hull, and none of a cold one.
    #[test]
    fn the_side_the_wind_meets_glows() {
        let mut all = engine::rigid::Bodies::default();
        let id = all.spawn(IVec3::splat(8), vec![engine::blocks::BLOCKS.id("ship hull"); 512], DVec3::ZERO, DQuat::IDENTITY, false);
        let b = all.get(id).unwrap();
        let com = DVec3::splat(4.0);
        let hot = Hot { heat: 1.0, way: DVec3::NEG_Z, front: 4.0, deep: 4.0, gone: 0.0 };
        let glow = |h: Hot, z: i32| h.ember(b, com, IVec3::new(0, 3, z)) >> 24;
        assert!(glow(hot, 0) > 40 && glow(hot, 7) == 0 && (1..glow(hot, 0) / 2 + 1).contains(&glow(hot, 1)), "{} {}", glow(hot, 0), glow(hot, 7));
        assert_eq!(glow(Hot::default(), 0), 0);
    }
}
