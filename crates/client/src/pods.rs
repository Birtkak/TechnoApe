//! Client: cargo seen on its way ([draft], `engine::pods`): the fire of a pod or a rocket coming down on its pad, the light it carries, its engine
//! and the dust it raises, and the packs mass drivers throw (`Event::Shot`, `Event::Aboard`) from their rail to their catcher. Their models are
//! drawn by `models` (`tethers::shown`, `packs`).
use crate::app::App;
use crate::fx;
use crate::flame::{Burner, Fire};
use crate::rigid::{far_out, on_body, Flame, EYE_SLOT};
use engine::world::{Block, World};
use glam::{DQuat, DVec3, IVec3, Vec3};
use std::time::Instant;

/// How many falling things have a streak of fire or a light, and how many an engine's fire, the nearest first; and how far off, m: however many
/// come down at once, this is all they cost.
const STREAKS: usize = 24;
const FIRES: usize = 5;
const STREAK_M: f64 = 15_000.0;
const FIRE_M: f64 = 1500.0;
/// The cubes of a streak, and the seconds of its way it is long.
const CUBES: usize = 26;
const LONG_S: f64 = 1.3;
/// The least a light is wide, as a share of how far off it is: some two pixels.
const SEEN: f64 = 0.002;
/// An engine's bell, m: a pod's and a rocket's.
const BELLS: (f32, f32) = (0.28, 0.45);
/// Seconds between two puffs of dust.
const PUFF_S: f64 = 0.28;

/// A pack leaves its rail this fast, m/s, and is followed so long, s; one caught comes in the last `IN_S`, from `IN_M` m off.
const OUT_V: f64 = 240.0;
const OUT_S: f64 = 10.0;
const IN_S: f64 = 2.4;
const IN_M: f64 = 420.0;
/// How many times its item's size a pack is drawn, and from how far, m.
const PACK_BIG: f64 = 1.8;
const PACK_M: f64 = 2500.0;

/// A pack in flight: where from or where to, and since when.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Throw {
    way: Path,
    since: Instant,
}

#[derive(Clone, Copy, Debug)]
enum Path {
    Out(Block, DVec3),
    In(Block),
    Aboard(u32, IVec3),
}

impl Throw {
    pub(crate) fn out(at: Block, dir: DVec3) -> Throw {
        Throw { way: Path::Out(at, dir), since: Instant::now() }
    }
    pub(crate) fn into(at: Block) -> Throw {
        Throw { way: Path::In(at), since: Instant::now() }
    }
    pub(crate) fn aboard(ship: u32, at: [i32; 3]) -> Throw {
        Throw { way: Path::Aboard(ship, IVec3::from_array(at)), since: Instant::now() }
    }
    fn lasts(&self) -> f64 {
        if matches!(self.way, Path::Out(..)) { OUT_S } else { IN_S }
    }
}

/// How far off its catcher a pack is `left` s before it is in, m: braked by the magnets at the end.
fn off(left: f64) -> f64 {
    let x = (left / IN_S).clamp(0.0, 1.0);
    IN_M * x * (0.15 + 0.85 * x)
}

/// Where the pack is `t` s after it was told: out along its rail, or in from the sky a little off straight up.
fn place(w: &World, way: Path, t: f64) -> Option<DVec3> {
    match way {
        Path::Out(b, dir) => Some(w.block_centre(b) + dir * (0.6 + OUT_V * t)),
        Path::In(b) => {
            let at = w.block_centre(b);
            let up = (at - w.bodies[b.body as usize].centre).normalize_or(DVec3::Z);
            Some(at + (up + up.any_orthonormal_vector() * 0.5).normalize() * off(IN_S - t))
        }
        Path::Aboard(..) => None,
    }
}

/// The same for one that comes up to a ship from the world under it, in the ship's own directions: the catcher at `at`, `mid` its middle, `down` the way
/// to that world. It comes past the hull's side and in from over the catcher.
fn place_aboard(at: DVec3, mid: DVec3, down: DVec3, t: f64) -> DVec3 {
    let h = off(IN_S - t);
    let side = (at - mid).reject_from(down).normalize_or(down.any_orthonormal_vector());
    at + (side * 0.8 + down * 0.6) * h - down * 40.0 * (1.0 - (-h / 40.0).exp()) * (h / 60.0).min(1.0)
}

impl App {
    /// The fires, the lights, the dust and the sound of what comes down, and the packs in flight, each frame.
    pub(crate) fn falls(&mut self, now: Instant) {
        self.models.packs.clear();
        if self.models.tethers.aways.is_empty() && self.throws.is_empty() {
            return;
        }
        let eye = self.view_at();
        let t = self.start.elapsed().as_secs_f64();
        let mut fire = Vec::new();
        let mut falling = self.models.tethers.falling(&self.world, now);
        falling.retain(|f| f.1.at.distance(eye) < STREAK_M);
        falling.sort_by(|a, b| a.1.at.distance_squared(eye).total_cmp(&b.1.at.distance_squared(eye)));
        // (heard as it touches down: the frame its time ran out)
        let dt = now.duration_since(std::mem::replace(&mut self.falls_at, now)).as_secs_f64();
        let row = |fx: &fx::Fx, n: &str| fx.set.rows.iter().find(|r| r.name == n).cloned();
        let Some(hot) = row(&self.fx, "exhaust flame") else { return };
        let mut lamps = Vec::new();
        let mut dust = Vec::new();
        for (k, (a, f, left)) in falling.iter().take(STREAKS).enumerate() {
            let body = a.pad.body as usize;
            let c = self.world.bodies[body].centre;
            let slot = fx::slot_word(body as u16);
            let up = (f.at - c).normalize_or(DVec3::Z);
            let far = f.at.distance(eye);
            let rot = DQuat::from_rotation_arc(DVec3::Z, up);
            if *left <= 0.0 && *left > -dt.min(1.0) {
                self.audio.play("pod.land", Some(f.at), 1.0, 1.0, false);
            }
            // the hot air round it, drawn out behind it along the way it came
            if f.heat > 0.02 {
                let back = -f.v.normalize_or(up);
                for i in 0..CUBES {
                    let q = i as f64 / CUBES as f64;
                    let size = ((3.4 * (1.0 - q).powf(0.7) * f.heat.sqrt()).max(0.3)).max(far * SEEN * 1.5 * (1.0 - q));
                    let at = f.at + up * 0.8 + back * (f.v.length() * LONG_S * f.heat * q);
                    let turn = (i as f64 * 2.4 + t * 9.0) as f32;
                    fire.push(Flame { at: Vec3::ZERO, size: size as f32, turn, age: (q * 0.85) as f32 }.cube(&hot, at, rot, c, slot));
                }
                if far < FIRE_M {
                    lamps.push((body as u16, f.at, fx::gradient_at(&hot.grad, 0.3).map(|x| x * 12.0 * f.heat as f32)));
                }
            } else if *left > 0.0 && (t + a.pad.pos.x as f64 * 0.37).fract() < 0.25 {
                // (cold: a light on it that blinks)
                fire.push(Flame { at: Vec3::ZERO, size: (far * SEEN).max(0.25) as f32, turn: 0.0, age: 0.1 }.cube(&hot, f.at + up * 2.2, rot, c, slot));
            }
            if f.burn <= 0.0 || k >= FIRES || far > FIRE_M {
                continue;
            }
            self.liftoff.roar = self.liftoff.roar.max(0.6 * crate::liftoff::roar(f.burn as f32, far));
            let r = if matches!(a.what, engine::pods::What::Rocket | engine::pods::What::Methane) { BELLS.1 } else { BELLS.0 };
            let pad = self.world.block_centre(a.pad) + up * 0.5;
            let open = (f.at - pad).dot(up).max(0.0);
            let air = self.world.air_share(body, (f.at - c).length()) as f32;
            let jet = Burner::of(&self.fx.set, "large exhaust flame");
            if let Some(by) = &jet {
                self.flames.burn(&Fire { r, burn: f.burn as f32, open: open as f32, air, seed: a.pad.pos.x as u32 * 31 + a.pad.pos.y as u32 }, by, f.at, rot, c, slot);
            }
            lamps.push((body as u16, f.at - up * (open * 0.5).min(1.0), jet.map_or([0.0; 3], |j| j.colour(0.4, air)).map(|x| x * 6.0 * f.burn as f32)));
            if open < 14.0 && (t / PUFF_S).floor() != ((t - dt) / PUFF_S).floor() {
                let w = (t / PUFF_S).floor() * 2.399_963;
                let (x, y) = up.any_orthonormal_pair();
                let out = x * w.cos() + y * w.sin();
                dust.push((fx::At::point(body as u16, pad - c + out * 0.8 + up * 0.2, out * 7.0, (pad - c).length() - 1.0), 0.7 * (1.0 - open / 20.0) as f32));
            }
        }
        for (at, k) in dust {
            self.fx.play_scaled("exhaust blast", &at, k);
        }
        // the packs: drawn with a spark behind them while they are fast
        let mut landed = Vec::new();
        let throws = std::mem::take(&mut self.throws);
        for p in &throws {
            let s = now.duration_since(p.since).as_secs_f64();
            let far_from = far_out(&self.world, eye);
            // (its body, its place and the tail's end, in that body's frame)
            let (body, at, tail) = match p.way {
                Path::Aboard(ship, cell) => {
                    let Some(b) = self.rigid.get(&ship) else { continue };
                    let (pos, rot) = b.pose(now);
                    let com = b.body.shape.as_ref().map_or(b.body.dims.as_dvec3() * 0.5, |s| s.com);
                    let (bi, pos, rot) = on_body(&self.world, pos, rot);
                    let down = -(pos - self.world.bodies[bi].centre).normalize_or(DVec3::Z);
                    let door = pos + rot * (cell.as_dvec3() + 0.5 - com);
                    (bi, place_aboard(door, pos, down, s), place_aboard(door, pos, down, s - 0.06))
                }
                way => {
                    let bi = match way { Path::Out(b, _) | Path::In(b) => b.body as usize, Path::Aboard(..) => 0 };
                    let (Some(at), Some(tail)) = (place(&self.world, way, s), place(&self.world, way, s - 0.06)) else { continue };
                    (bi, at, tail)
                }
            };
            if s >= p.lasts() {
                landed.push((p.way, at));
                continue;
            }
            let c = self.world.bodies[body].centre;
            let (_, near_eye, _) = on_body(&self.world, eye, DQuat::IDENTITY);
            let far = at.distance(near_eye);
            let z = (at - tail).normalize_or(DVec3::Z);
            if far < PACK_M {
                let x = z.any_orthonormal_vector();
                self.models.packs.push(("supply pod", body, at, x * PACK_BIG, z * PACK_BIG, x.cross(z) * PACK_BIG));
            }
            let (from, slot) = far_from.filter(|f| f.0 == body).map_or((DVec3::ZERO, fx::slot_word(body as u16)), |f| (f.1, EYE_SLOT as u32));
            for i in 0..10 {
                let q = i as f64 / 10.0;
                let size = (0.8 * (1.0 - q)).max(far * SEEN * (1.0 - q));
                fire.push(Flame { at: Vec3::ZERO, size: size as f32, turn: i as f32, age: (0.2 + q * 0.6) as f32 }.cube(&hot, at.lerp(tail, q), DQuat::IDENTITY, c + from, slot));
            }
        }
        for (way, at) in landed {
            if !matches!(way, Path::Out(..)) {
                self.audio.play("pack.catch", Some(at), 1.0, 1.0, false);
            }
        }
        self.throws = throws.into_iter().filter(|p| now.duration_since(p.since).as_secs_f64() < p.lasts()).collect();
        lamps.into_iter().for_each(|l| self.fx.lamp(l));
        self.fx.lay(fire);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pack ends in its catcher, slows down on its way in, and comes past a ship's side, never through it from under.
    #[test]
    fn packs_end_in_their_catcher() {
        let w = World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION);
        let b = w.block_at(w.bodies[0].centre + DVec3::X * (w.bodies[0].radius + 5.0));
        let at = |t: f64| place(&w, Path::In(b), t).unwrap();
        assert!(at(IN_S).distance(w.block_centre(b)) < 1e-6 && (at(0.0).distance(w.block_centre(b)) - IN_M).abs() < 1e-6);
        assert!(at(0.1).distance(at(0.0)) > 4.0 * at(IN_S).distance(at(IN_S - 0.1)));
        let (door, mid, down) = (DVec3::new(6.0, 0.0, 3.0), DVec3::ZERO, DVec3::NEG_Z);
        assert!(place_aboard(door, mid, down, IN_S).distance(door) < 1e-6);
        for k in 0..240 {
            let p = place_aboard(door, mid, down, k as f64 * 0.01);
            // (a hull 12 m wide and 6 high round the middle)
            assert!(p.x > 6.0 - 1e-9 && !(p.x < 6.0 && p.z < 3.0), "{p} at {k}");
        }
        assert!(place_aboard(door, mid, down, 0.0).z < -100.0, "up from the world below");
    }
}
