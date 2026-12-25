//! What comes into the air fast ([draft], `engine::entry`; the developer, 2026-12-24): the fire round a ship and behind it, its hull red hot where the wind meets
//! it, the smoke it leaves, the roar and the shaking of who is in it or near. The pieces of one that broke up burn the same way.
use crate::app::App;
use crate::fx::{self, At, FxGpu};
use crate::rigid::{far_out, on_body, Flame, Seen, EYE_SLOT, LIT};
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
/// The fire's cubes: so many rings, so many cubes in one at most.
const RINGS: f32 = 32.0;
const RING: u32 = 16;
/// The fire's cubes are drawn as large as told from so many times its hull's half width away: from farther up to `LARGER` times (a falling star is seen from far), from nearer finer and more of
/// them.
const FAR: f32 = 60.0;
const LARGER: f32 = 3.5;
const FINEST: f32 = 0.45;
/// Nearer an eye outside the hull than the first of these times its way to the hull no cube is drawn, farther than the second it is whole.
const CLEAR: (f32, f32) = (0.4, 0.8);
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
    /// How many of its fire's rings have gone by: counted on frame by frame, so the fire streams on evenly while its heat and length change.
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

    /// How far out it reaches `turn` round.
    fn wide(&self, turn: f32) -> f32 {
        let at = turn.rem_euclid(TAU) / TAU * SIDES as f32;
        let k = at as usize % SIDES;
        self.round[k] + (self.round[(k + 1) % SIDES] - self.round[k]) * at.fract()
    }

    fn middling(&self) -> f32 {
        self.round.iter().sum::<f32>() / SIDES as f32
    }

    /// How long its fire is from its front, m, drawn `large` times its size.
    fn long(&self, heat: f32, large: f32) -> f32 {
        self.front - self.back + self.middling() * (3.0 + 13.0 * heat) * large.max(1.0)
    }

    /// How far apart its fire's rings are, m, and how many go by in a second.
    fn rings(&self, heat: f32, large: f32) -> (f32, f32) {
        let r = self.middling();
        let step = ((0.35 * r + 0.5 + self.long(heat, large)) / RINGS * large.min(1.0)).max(0.3);
        (step, (30.0 + 60.0 * heat).max(2.0 * r) / step)
    }

    /// Its fire once `gone` rings of it have gone by: a cap of white hot air before it, streaks along its sides that leave the hull to be seen, and a tail behind that narrows and burns
    /// out, all `large` times as thick for an eye far off. (z is its way; every cube is outside its outline, so none comes into a cabin.)
    fn fire(&self, heat: f32, gone: f32, seed: u32, large: f32) -> impl Iterator<Item = Flame> + '_ {
        let r = self.middling();
        let cap = 0.35 * r + 0.5;
        let (hull, len) = (cap + self.front - self.back, cap + self.long(heat, large));
        let fine = large.min(1.0);
        let step = self.rings(heat, large).0;
        let ring = (RING as f32 / fine) as u32;
        let first = gone.floor();
        let rnd = move |i: u32, k: u32| {
            let h = (i ^ seed.wrapping_mul(0x9e37_79b9)).wrapping_mul(0x85eb_ca6b).wrapping_add(k.wrapping_mul(0xc2b2_ae35));
            ((h ^ h >> 15).wrapping_mul(0x2c1b_3c6d) >> 12 & 1023) as f32 / 1023.0
        };
        (0..(len / step) as i32).flat_map(move |n| {
            // (each cube keeps its numbers as it streams back)
            let i = (first as i64 - n as i64) as u32;
            let z = (n as f32 + gone - first) * step;
            (0..ring).filter_map(move |k| {
                let past = ((z - hull) / (len - hull)).clamp(0.0, 1.0);
                let thick = if z < cap { 1.0 } else if z < hull { 0.4 + 0.25 * heat } else { 1.0 - 0.45 * past };
                if z >= len || rnd(i, k) > thick * (0.3 + 0.7 * heat) {
                    return None;
                }
                let turn = (k as f32 + rnd(i, k + 100)) / ring as f32 * TAU;
                let size = large * r.max(1.0) * (0.13 + 0.12 * rnd(i, k + 200)) * (1.0 - 0.6 * past) * if z < cap { 1.4 } else { 1.0 };
                let wide = self.wide(turn);
                let off = if z < cap {
                    wide * (z / cap).sqrt()
                } else if z < hull {
                    // (it lies on the hull by its front and lifts off it farther back)
                    wide + size * (0.5 + 2.0 * rnd(i, k + 500) * (z - cap) / (hull - cap))
                } else {
                    (wide + size) * (1.0 - past).powf(0.6) * (0.25 + 0.75 * rnd(i, k + 300))
                };
                let burnt = if z < cap { 0.2 * z / cap } else if z < hull { 0.2 + 0.3 * (z - cap) / (hull - cap) } else { (0.45 + 0.75 * past).min(1.0) };
                let age = (burnt + 0.3 * (1.0 - heat) + 0.2 * (rnd(i, k + 400) - 0.5)).clamp(0.0, 1.0);
                // (off its ring, or they show as a lattice; away from the hull before and behind it)
                let stray = step * rnd(i, k + 600) * if z < cap { 1.0 } else { -1.0 };
                let (s, c) = turn.sin_cos();
                Some(Flame { at: Vec3::new(c * off, s * off, self.front + cap + size * 0.5 - z + stray), size, turn: turn * 1.7, age })
            })
        })
    }
}

/// How much of its size a cube of fire `far` m from the eye keeps, for an eye `gap` m off the hull: none of it near the eye, or the tail that streams back past
/// one who flies it covers the view with a few big squares. (All of it for who is aboard and looks out at it.)
fn clear(far: f32, gap: f32) -> f32 {
    if gap <= 0.0 { 1.0 } else { ((far / gap - CLEAR.0) / (CLEAR.1 - CLEAR.0)).clamp(0.0, 1.0) }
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
        let lens = if self.photo.is_some() { self.cam.0 } else if self.third() { eye - self.cam.1 * self.camera_reach(crate::play::CAM_REACH) } else { eye };
        let far_from = far_out(&self.world, eye);
        let row = self.fx.set.rows.iter().find(|r| r.name == "entry fire");
        let (mut cubes, mut lamps, mut smoke): (Vec<FxGpu>, _, Option<(f64, Vec<At>, f32)>) = (Vec::new(), Vec::new(), None);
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
            let (from_it, gap) = ((axes.transpose() * (rot.inverse() * (lens - pos))).as_vec3(), (lens.distance(pos) - shape.radius) as f32);
            let (bi, pos, turned) = on_body(&self.world, pos, rot);
            let from = far_from.filter(|f| f.0 == bi);
            let origin = self.world.bodies[bi].centre + from.map_or(DVec3::ZERO, |f| f.1);
            let slot = from.map_or(fx::slot_word(bi as u16), |_| EYE_SLOT as u32);
            let to = turned * DQuat::from_mat3(&axes);
            let (heat, r) = (s.hot.heat, hull.middling());
            let large = (off as f32 / (FAR * r.max(1.0))).clamp(FINEST, LARGER);
            // (begun again after an hour's worth: a float counts no finer)
            s.hot.gone = (s.hot.gone + hull.rings(heat, large).1 * dt) % 65536.0;
            cubes.extend(hull.fire(heat, s.hot.gone, s.body.id, large).filter_map(|f| {
                let size = f.size * clear(f.at.distance(from_it), gap);
                (size > 0.0).then_some(Flame { size, ..f })
            }).map(|f| f.cube(row, pos, to, origin, slot)));
            let glow = fx::gradient_at(&row.grad, 0.3).map(|x| x * LIT * r.min(LAMP_M) * 0.5 * heat);
            lamps.push((bi as u16, pos + to * DVec3::Z * (hull.front + 0.3 * r) as f64, glow));
            // (the smoke of the nearest alone: billows are the dearest thing to draw)
            if puff && smoke.as_ref().is_none_or(|s| off < s.0) {
                let k = (0.45 * r).clamp(0.6, BILLOW) * (0.5 + 0.5 * heat) * large.max(1.0);
                // (one every few billows' width of the way since the last puff, so the trail has no holes)
                let gone = s.speed(now, STILL_S).length() * crate::rigid::PUFFS as f64;
                let n = ((gone / (3.0 * k as f64)).ceil() as usize).clamp(1, if large > 1.2 { BILLOWS.1 } else { BILLOWS.0 });
                let end = pos - to * DVec3::Z * (hull.long(heat, large) * 0.6 - hull.front) as f64;
                let ats = (0..n).map(|i| At::point(bi as u16, end - to * DVec3::Z * (gone * i as f64 / n as f64) - self.world.bodies[bi].centre, to * DVec3::Z * 12.0, 0.0));
                smoke = Some((off, ats.collect(), k));
            }
        }
        lamps.into_iter().for_each(|l| self.fx.lamp(l));
        self.fx.lay(cubes);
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

    /// One who flies it from behind sees it through its tail: no cube near the eye, those by the ship whole.
    #[test]
    fn the_tail_leaves_the_pilots_eye_clear() {
        let (h, eye) = (tower(), Vec3::new(4.0, 0.0, -30.0));
        let gap = 19.0;
        let near = |f: &Flame| f.at.distance(eye) < 0.4 * gap;
        assert!(h.fire(1.0, 0.0, 7, 1.0).any(|f| near(&f)), "the tail goes by the eye");
        assert!(h.fire(1.0, 0.0, 7, 1.0).all(|f| near(&f) == (clear(f.at.distance(eye), gap) == 0.0)));
        assert_eq!((clear(eye.length(), gap), clear(1.0, -5.0)), (1.0, 1.0));
    }

    /// The fire stays outside the hull, so none of it burns in a cabin; hotter it is longer and more; it is never more cubes than `RINGS` x `RING`.
    #[test]
    fn the_fire_goes_round_the_hull_and_not_through_it() {
        let h = tower();
        assert!((h.front - 10.0).abs() < 0.01 && (h.back + 10.0).abs() < 0.01 && (3.0..4.6).contains(&h.middling()), "{} {}", h.front, h.middling());
        for t in [0.0, 1.3, 7.77, 523.4] {
            for heat in [0.05, 0.5, 1.0] {
                let all: Vec<Flame> = h.fire(heat, t, 5, 1.0).collect();
                assert!(all.len() <= (RINGS * RING as f32) as usize + RING as usize && all.len() > 20, "{}", all.len());
                for f in &all {
                    let half = f.size * 0.5;
                    let inside = f.at.x.abs() < 3.0 && f.at.y.abs() < 3.0 && f.at.z.abs() < 10.0 - half;
                    assert!(!inside, "{} {} at {t}", f.at, f.size);
                }
            }
            let long = |heat| h.fire(heat, t, 5, 1.0).map(|f| -f.at.z).fold(0.0, f32::max);
            assert!(long(1.0) > long(0.2) + 8.0 && h.fire(1.0, t, 5, 1.0).count() > 2 * h.fire(0.05, t, 5, 1.0).count());
        }
    }

    /// The fire streams: a frame on, with its heat changed a little, however long it has burnt, its cubes are where they were but for a frame's way.
    #[test]
    fn the_fire_streams_on_while_its_heat_changes() {
        let (h, dt) = (tower(), 0.01);
        for gone in [3.2, 41_234.2] {
            let (a, b) = (h.fire(0.5, gone, 5, 1.0), h.fire(0.501, gone + h.rings(0.501, 1.0).1 * dt, 5, 1.0));
            let (a, b): (Vec<Flame>, Vec<Flame>) = (a.collect(), b.collect());
            let near = a.iter().filter(|f| b.iter().any(|g| g.at.distance(f.at) < 1.0 && (g.size - f.size).abs() < 0.02)).count();
            assert!(near * 100 > a.len() * 90, "{near} of {} at {gone}", a.len());
        }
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
