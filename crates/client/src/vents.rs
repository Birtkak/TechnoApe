//! The vents (`engine::vents`) as a player sees them: their areas marked on the map, the name of the ground inside one, and while one stirs or
//! erupts the ground's shaking, its rumble and its lava thrown up. All from the map and the clock: the server tells of none of it but the
//! ground it changes.
use crate::app::App;
use crate::{fx, hud};
use engine::events::{ERUPT_HEARD, ERUPT_SEEN};
use engine::vents::{Phase, Vent, WARN_S};
use glam::DVec3;

/// The colour of a vent's marks.
const RED: [f32; 3] = [1.0, 0.42, 0.18];
/// Dots of the ring round an area on the map, and the least of its radius there, px.
const DOTS: usize = 40;
const LEAST_PX: f32 = 7.0;

/// How hard the ground shakes by a vent in phase `p`, `s` s from its eruption's start (0 to 1): in short bouts while it stirs, closer and
/// harder towards the end, without a break while it erupts, once hard as the ground falls in (`falls`).
fn tremor(p: Phase, s: f64, falls: bool) -> f32 {
    match p {
        Phase::Stirs => {
            let near = (1.0 + s / WARN_S).clamp(0.0, 1.0);
            let every = 26.0 - 18.0 * near;
            if (-s).rem_euclid(every) < 2.5 { (0.25 + 0.3 * near) as f32 } else { 0.0 }
        }
        Phase::Erupts(_) => 0.5,
        Phase::Fallen if falls && s < engine::vents::LASTS_S + engine::vents::FALLS_S + 3.0 => 0.9,
        _ => 0.0,
    }
}

/// How much of it is felt `far` m from the vent: all of it in its area, fading over some times that.
fn felt(far: f64, reach: f64) -> f32 {
    (1.0 - (far - reach) / (4.0 * reach + 200.0)).clamp(0.0, 1.0) as f32
}

impl App {
    /// Each frame: `self.tremor`, and once a second the rumble and the fountain of each vent near.
    pub(crate) fn vents_play(&mut self) {
        self.tremor = 0.0;
        let b = self.world.frame_at(self.me.pos);
        let vents = self.world.vents(b).to_vec();
        let second = self.world.time.floor();
        let fresh = std::mem::replace(&mut self.vents_at, second) != second;
        if vents.is_empty() || !self.world.loaded(b) {
            return;
        }
        let (centre, radius) = (self.world.bodies[b].centre, self.world.bodies[b].radius);
        let up = (self.me.pos - centre).normalize_or_zero();
        let air = self.world.air_share(b, (self.me.pos - centre).length()) > 0.02;
        for (k, v) in vents.iter().enumerate() {
            let far = v.far(up, radius);
            let Some((e, p)) = self.world.vent_now(b, k).filter(|_| far < ERUPT_SEEN) else { continue };
            let shakes = tremor(p, self.world.time - e.start, e.collapse);
            // (through the ground: not for one in the air)
            if self.me.on_ground {
                self.tremor = self.tremor.max(shakes * felt(far, v.reach));
            }
            if !fresh {
                continue;
            }
            if shakes > 0.0 && far < ERUPT_HEARD {
                // (in a vacuum only what the ground hands on to the feet)
                let gain = shakes * (1.4 - far / 2000.0).clamp(0.15, 1.2) as f32 * if air { 1.0 } else { 0.35 * felt(far, v.reach) };
                self.audio.play("eruption", None, gain, if matches!(p, Phase::Erupts(_)) { 1.0 } else { 0.75 }, false);
            }
            if matches!(p, Phase::Erupts(_)) && !v.sinks {
                let at = fx::At::cell(&self.world, self.world.air_over_ground(b, v.dir), 0);
                let size = (v.reach / 60.0).clamp(0.6, 2.5) as f32;
                // (no ash cloud hangs where there is no air to hold it)
                let rows: &[&str] = if self.world.ice_vents(b) { &["slush eruption"] } else if air { &["eruption"] } else { &["lava fountain", "eruption glow"] };
                for row in rows {
                    self.fx.start_scaled(row, &at, 1.2, size);
                }
            }
        }
    }

    /// What the ground's tag says inside a vent's area, None outside.
    pub(crate) fn vent_ground(&self) -> Option<&'static str> {
        let (b, k, _) = self.world.vent_at(self.me.pos)?;
        let now = self.world.vent_now(b, k)?.1;
        if self.world.vents(b)[k].sinks {
            return Some(match now {
                Phase::Stirs => "sinking crust: about to drop",
                Phase::Erupts(_) => "sinking crust: dropping",
                _ => "sinking crust",
            });
        }
        if self.world.ice_vents(b) {
            return Some(match now {
                Phase::Stirs => "ice volcano: about to erupt",
                Phase::Erupts(_) => "ice volcano: spitting slush",
                _ => "ice volcano",
            });
        }
        Some(match now {
            Phase::Stirs => "vent area: about to erupt",
            Phase::Erupts(_) => "vent area: erupting",
            _ => "vent area",
        })
    }

    /// The vents of the body the map looks at: a ring of dots round each one's area, bright while it stirs or erupts, and its name where there
    /// is room.
    pub(crate) fn vents_draw(&self, p: &mut hud::Paint, at: &dyn Fn(DVec3) -> Option<(f32, f32)>) {
        let g = &self.globe;
        let (b, r) = (g.body, self.world.bodies[g.body].radius);
        let seed = g.maps[b].as_ref().map_or(0, |m| m.seed as u64);
        for (k, v) in g.vents[b].iter().enumerate().filter(|(_, v)| !self.world.vent_quiet(b, v)) {
            let Some((x, y)) = at(v.dir * r) else { continue };
            let e = v.eruption(seed, k, self.world.time);
            let now = e.phase(self.world.time);
            let awake = matches!(now, Phase::Stirs | Phase::Erupts(_));
            let a = if awake { 0.6 + 0.4 * (self.start.elapsed().as_secs_f32() * 5.0).sin() } else { 0.85 };
            let edge = (v.reach * g.view.r / r) as f32;
            for (dx, dy) in ring(v, r, edge, at, (x, y)) {
                p.rect(dx.round() - 1.0, dy.round() - 1.0, 3.0, 3.0, [RED[0], RED[1], RED[2], a], 0);
            }
            p.rect(x - 3.0, y - 3.0, 6.0, 6.0, [0.0, 0.0, 0.0, 0.8], 0);
            p.rect(x - 2.0, y - 2.0, 4.0, 4.0, [RED[0], RED[1], RED[2], 1.0], 0);
            let (what, does, doing) = if v.sinks { ("sinking crust", "drops", "dropping") } else if self.world.ice_vents(b) { ("ice volcano", "erupts", "spitting slush") } else { ("vent", "erupts", "erupting") };
            let name = match now {
                Phase::Stirs => format!("{what}, {does} in {:.0} s", e.start - self.world.time),
                Phase::Erupts(_) => format!("{what}, {doing}"),
                _ => what.to_string(),
            };
            if awake || edge > 10.0 {
                p.text_px(x + edge.max(LEAST_PX) + 5.0, y - 6.0, &name, [RED[0], RED[1] + 0.2, RED[2] + 0.2, 0.95], hud::SMALL);
            }
        }
    }
}

/// The dots of a vent's ring on the map: on the edge of its area where that is large enough to see, else a small circle round its middle.
fn ring(v: &Vent, radius: f64, edge: f32, at: &dyn Fn(DVec3) -> Option<(f32, f32)>, mid: (f32, f32)) -> Vec<(f32, f32)> {
    let (s, t) = v.dir.any_orthonormal_pair();
    let n = if edge < LEAST_PX { 12 } else { DOTS };
    (0..n)
        .filter_map(|k| {
            let (sin, cos) = (k as f64 / n as f64 * std::f64::consts::TAU).sin_cos();
            if edge < LEAST_PX {
                return Some((mid.0 + LEAST_PX * cos as f32, mid.1 + LEAST_PX * sin as f32));
            }
            at((v.dir + (s * cos + t * sin) * (v.reach / radius).tan()).normalize() * radius)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_shakes_harder_towards_the_eruption_and_less_far_off() {
        let share = |from: i32, to: i32| (from * 10..to * 10).filter(|s| tremor(Phase::Stirs, *s as f64 / 10.0, false) > 0.0).count() as f32 / ((to - from) * 10) as f32;
        assert!(share(-300, -200) < 0.2 && share(-60, 0) > 0.2, "{} {}", share(-300, -200), share(-60, 0));
        assert!(tremor(Phase::Erupts(2), 30.0, false) > tremor(Phase::Stirs, -299.0, false));
        assert_eq!((tremor(Phase::Quiet, -900.0, true), tremor(Phase::Fallen, 121.0, false)), (0.0, 0.0));
        assert!(tremor(Phase::Fallen, 121.0, true) > 0.8 && tremor(Phase::Fallen, 130.0, true) == 0.0);
        assert!(felt(50.0, 100.0) == 1.0 && felt(400.0, 100.0) < 0.6 && felt(2000.0, 100.0) == 0.0);
    }

    /// A small area is still a ring one can see; a large one's dots lie on its edge.
    #[test]
    fn the_ring_is_the_areas_edge() {
        let v = Vent { dir: DVec3::Z, reach: 100.0, sinks: false };
        let flat = |k: f64| move |d: DVec3| Some(((d.x * k) as f32, (d.y * k) as f32));
        for (x, y) in ring(&v, 1000.0, 50.0, &flat(0.5), (0.0, 0.0)) {
            assert!((x.hypot(y) - 50.0).abs() < 0.5);
        }
        assert!(ring(&v, 1000.0, 2.0, &flat(0.02), (5.0, 5.0)).iter().all(|(x, y)| ((x - 5.0).hypot(y - 5.0) - LEAST_PX).abs() < 0.01));
    }
}
