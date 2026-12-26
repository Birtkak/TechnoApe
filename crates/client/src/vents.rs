//! The vents (`engine::vents`) as a player sees them: their areas marked on the map, the name of the ground inside one, and while one stirs or
//! erupts the ground's shaking, its rumble and its lava thrown up. All from the map and the clock: the server tells of none of it but the
//! ground it changes.
use crate::app::App;
use crate::{fx, hud};
use engine::events::{ERUPT_HEARD, ERUPT_SEEN};
use engine::vents::{Kind, Phase, Vent, WARN_S};
use glam::DVec3;

/// The colour of a vent's marks.
const RED: [f32; 3] = [1.0, 0.42, 0.18];
/// Dots of the ring round an area on the map, and the least of its radius there, px.
const DOTS: usize = 40;
const LEAST_PX: f32 = 7.0;
/// This near a geyser's mouth the ground is called by it, m.
const BY_MOUTH: f64 = 25.0;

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
            if matches!(p, Phase::Erupts(_)) && v.kind == Kind::Lava {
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

    /// What the ground's tag says inside a vent's area, at rest with when it goes next, None outside.
    pub(crate) fn vent_ground(&self) -> Option<String> {
        let (b, k, _) = self.world.vent_at(self.me.pos)?;
        let now = self.world.vent_now(b, k)?.1;
        let v = &self.world.vents(b)[k];
        let [quiet, stirs, goes] = match v.kind {
            Kind::Lava if self.world.ice_vents(b) => ["ice volcano", "ice volcano: about to erupt", "ice volcano: spitting slush"],
            Kind::Lava => ["vent area", "vent area: about to erupt", "vent area: erupting"],
            Kind::Sinks => ["sinking crust", "sinking crust: about to drop", "sinking crust: dropping"],
            Kind::Slips(_) => ["fault", "fault: about to slip", "fault: slipping"],
            Kind::Cracks(_) => ["cracking ice", "cracking ice: about to tear", "cracking ice: tearing"],
        };
        Some(match now {
            Phase::Stirs => stirs.into(),
            Phase::Erupts(_) => goes.into(),
            _ => resting(quiet, v.kind.words()[1], v.next_in(self.world.bodies[b].map()?.seed as u64, k, self.world.time)),
        })
    }

    /// What the ground's tag says by a geyser's mouth: when it blows next, None away from one.
    pub(crate) fn geyser_ground(&self) -> Option<String> {
        let (j, _) = self.world.mouth_under(self.me.pos, BY_MOUTH)?;
        Some(j.next_in(self.world.time).map_or("geyser, blowing".into(), |s| resting("geyser", "blows", s)))
    }

    /// The vents of the body the map looks at: a ring of dots round each one's area, bright while it stirs or erupts. Named are those awake and the
    /// one under the pointer, else the next to go of those in view: Mars has a dozen faults, and all their names at once hid her.
    pub(crate) fn vents_draw(&self, p: &mut hud::Paint, at: &dyn Fn(DVec3) -> Option<(f32, f32)>) {
        let g = &self.globe;
        let (b, r) = (g.body, self.world.bodies[g.body].radius);
        let seed = g.maps[b].as_ref().map_or(0, |m| m.seed as u64);
        let mut names = Vec::new();
        let sheet = crate::places::sheet(&self.globe_shown(), p.w, p.h);
        let (point, w, h) = (self.pointer, p.w, p.h);
        let free = |at: (f32, f32)| at.0 > 0.0 && at.1 > 0.0 && at.0 < w && at.1 < h && !sheet.covers(at);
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
            let [what, does, doing] = if v.kind == Kind::Lava && self.world.ice_vents(b) { ["ice volcano", "erupts", "spitting slush"] } else { v.kind.words() };
            let name = match now {
                Phase::Stirs => format!("{what}, {does} in {:.0} s", e.start - self.world.time),
                Phase::Erupts(_) => format!("{what}, {doing}"),
                _ => resting(what, does, v.next_in(seed, k, self.world.time)),
            };
            let pointed = (point.0 - x).hypot(point.1 - y) <= edge.max(LEAST_PX) && !sheet.covers(point);
            if pointed || free((x, y)) {
                let at = beside(&free, (x, y), edge.max(LEAST_PX) + 5.0, hud::text_width(&name));
                names.push((if pointed { -1.0 } else if awake { 0.0 } else { v.next_in(seed, k, self.world.time) }, at, name));
            }
        }
        // (what goes first is named first)
        names.sort_by(|a, b| a.0.total_cmp(&b.0));
        names.truncate(said(names.iter().map(|n| n.0)));
        let wants: Vec<_> = names.iter().map(|(_, at, name)| (*at, hud::text_width(name))).collect();
        for ((_, (x, _), name), y) in names.iter().zip(apart(&wants)) {
            let Some(y) = y else { continue };
            p.text_px(*x, y, name, [RED[0], RED[1] + 0.2, RED[2] + 0.2, 0.95], hud::SMALL);
        }
    }
}

/// Where a name so `wide` goes by its ring (`off` from its middle `(x, y)`): right of it, left, or under it, the first that neither a panel
/// of the map nor the screen's edge cuts; right of it where all are cut.
fn beside(free: &dyn Fn((f32, f32)) -> bool, (x, y): (f32, f32), off: f32, wide: f32) -> (f32, f32) {
    let ways = [(x + off, y - 6.0), (x - off - wide, y - 6.0), (x - wide / 2.0, y + off)];
    ways.into_iter().find(|&(x, y)| free((x, y)) && free((x + wide, y))).unwrap_or(ways[0])
}

/// How many of the names, the soonest first, the map says: all that are awake or pointed at (0 s or less), else the first alone.
fn said(waits: impl Iterator<Item = f64>) -> usize {
    waits.take_while(|s| *s <= 0.0).count().max(1)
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

/// Where names that want to stand at `(x, y)`, each so wide, go on the map so that none lies over an earlier one: there, a line under or a
/// line over it, or nowhere.
fn apart(wants: &[((f32, f32), f32)]) -> Vec<Option<f32>> {
    const LINE: f32 = 20.0;
    let mut kept: Vec<(f32, f32, f32)> = Vec::new();
    let mut put = |&((x, y), wide): &((f32, f32), f32)| {
        let free = |y: &f32| kept.iter().all(|k| x > k.0 + k.2 || k.0 > x + wide || (y - k.1).abs() >= LINE);
        let y = [y, y + LINE, y - LINE].into_iter().find(free)?;
        kept.push((x, y, wide));
        Some(y)
    };
    wants.iter().map(&mut put).collect()
}

/// A vent at rest: its name, what it does and in how long (bug 2026-12-25_23-15-15: one waited at an ice volcano that
/// was three quarters of an hour from its next eruption, and nothing said so).
fn resting(what: &str, does: &str, secs: f64) -> String {
    format!("{what}, {does} in {}", engine::notice::wait(secs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vent_at_rest_says_when_it_goes_next() {
        assert_eq!(resting("ice volcano", "erupts", 2650.0), "ice volcano, erupts in 45 min");
        assert_eq!(resting("geyser", "blows", 27.3), "geyser, blows in 28 s");
        let v = Vent { dir: DVec3::Z, reach: 100.0, kind: Kind::Lava };
        for t in (0..20_000).step_by(37) {
            let (t, n) = (t as f64, v.next_in(7, 3, t as f64));
            assert!(n > 0.0 && n < 2.0 * v.every());
            assert_eq!(v.eruption(7, 3, t + n).start, t + n);
            assert!(v.eruption(7, 3, t).start <= t || v.eruption(7, 3, t).start == t + n);
        }
    }

    /// All of Mars's faults named at once hid her: those that go now or are pointed at, else the next one.
    #[test]
    fn the_map_names_what_goes_now_or_next() {
        assert_eq!(said([0.0, 0.0, 300.0, 900.0].into_iter()), 2);
        assert_eq!(said([300.0, 900.0].into_iter()), 1);
    }

    /// A name ran under the map's card, and then under its list.
    #[test]
    fn a_name_goes_where_nothing_cuts_it() {
        let free = |(x, _): (f32, f32)| x > 400.0 && x < 900.0;
        assert_eq!(beside(&free, (450.0, 90.0), 20.0, 270.0), (470.0, 84.0));
        assert_eq!(beside(&free, (800.0, 90.0), 20.0, 270.0), (510.0, 84.0));
        assert_eq!(beside(&free, (660.0, 90.0), 20.0, 270.0), (525.0, 110.0));
        assert_eq!(beside(&|_| false, (660.0, 90.0), 20.0, 270.0), (680.0, 84.0));
    }

    /// Mars has nine faults on one side of its map, their names lay over each other.
    #[test]
    fn names_on_the_map_lie_over_none() {
        let at = |x, y| ((x, y), 260.0);
        let wants = [at(746.0, 318.0), at(946.0, 300.0), at(700.0, 330.0), at(720.0, 310.0), at(100.0, 318.0)];
        let got = apart(&wants);
        assert_eq!((got[0], got[4]), (Some(318.0), Some(318.0)), "what comes first and what has room stay");
        assert_eq!(got[1], Some(280.0), "a line over");
        let put: Vec<_> = wants.iter().zip(&got).filter_map(|(w, y)| Some((w.0 .0, (*y)?))).collect();
        assert!(put.iter().enumerate().all(|(i, a)| put[..i].iter().all(|b| (a.0 - b.0).abs() > 260.0 || (a.1 - b.1).abs() >= 20.0)), "{put:?}");
    }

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
        let v = Vent { dir: DVec3::Z, reach: 100.0, kind: Kind::Lava };
        let flat = |k: f64| move |d: DVec3| Some(((d.x * k) as f32, (d.y * k) as f32));
        for (x, y) in ring(&v, 1000.0, 50.0, &flat(0.5), (0.0, 0.0)) {
            assert!((x.hypot(y) - 50.0).abs() < 0.5);
        }
        assert!(ring(&v, 1000.0, 2.0, &flat(0.02), (5.0, 5.0)).iter().all(|(x, y)| ((x - 5.0).hypot(y - 5.0) - LEAST_PX).abs() < 0.01));
    }
}
