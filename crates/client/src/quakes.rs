//! The quakes (`engine::quakes`) as a player meets them: the ground shakes underfoot, a rumble comes up through it, a card says what it was, and
//! the map shows where it came from. All from the map and the clock: the server tells of none of it, and nothing is harmed.
use crate::app::App;
use crate::hud;
use engine::notice::{Notice, Tone};
use engine::quakes::{Quake, Row};
use glam::DVec3;

/// The least shaking a player is told of; weaker ones only stir the view.
const TOLD: f64 = 0.04;
/// How high over the ground, m, one still stands on it: the deck of a ship in flight does not shake.
const STANDS_M: f64 = 60.0;
/// How long the map marks where one was, s, and how long its rings run out over the ground.
const MARKED_S: f64 = 600.0;
const RUNS_S: f64 = 20.0;
const PALE: [f32; 3] = [1.0, 0.86, 0.5];

/// What a player is told of a quake that shakes them `felt` (0 to 1): a card's title and its line.
fn told(row: &Row, felt: f64) -> (String, &'static str) {
    let name = &row.name;
    let a = if name.starts_with(['a', 'e', 'i', 'o', 'u']) { "An" } else { "A" };
    match felt {
        f if f < 0.12 => (format!("A weak {name}"), "The ground trembles a little"),
        f if f < 0.3 => (format!("{a} {name}"), "The ground shakes. It is marked on the map"),
        _ => (format!("A strong {name}"), "Hold on. It is marked on the map"),
    }
}

/// The name on the map of a quake that began `ago` s back; None when there is none to mark.
fn mark(row: &Row, ago: f64) -> Option<String> {
    let name = &row.name;
    match ago {
        a if !(0.0..MARKED_S).contains(&a) => None,
        a if a < 60.0 => Some(format!("{name}, now")),
        a => Some(format!("{name}, {:.0} min ago", (a / 60.0).floor())),
    }
}

impl App {
    /// Each frame, after `vents_play`: the shaking on top of the vents', once a second its rumble, and once a quake what it is.
    pub(crate) fn quakes_play(&mut self) {
        let t = self.world.time;
        let b = self.world.frame_at(self.me.pos);
        // (through the ground: nothing of it reaches one in the air or a ship in flight)
        if !self.me.on_ground || b == engine::world::INERTIAL {
            return;
        }
        let shakes = self.world.shakes(self.me.pos);
        let body = &self.world.bodies[b];
        let rel = self.me.pos - body.centre;
        if shakes <= 0.0 || rel.length() - body.height(rel.normalize_or(DVec3::Z)) > STANDS_M {
            return;
        }
        self.tremor = self.tremor.max(shakes as f32);
        let Some((row, q)) = self.world.quake_now(b).filter(|_| shakes > 0.02) else { return };
        if self.quake_at.1 != q.start && t - q.start > 2.0 && shakes > TOLD {
            self.quake_at.1 = q.start;
            let (title, line) = told(row, shakes);
            self.notice(Notice::new(Tone::Info, "quake", title, line));
        }
        if self.quake_at.0 == t.floor() {
            return;
        }
        self.quake_at.0 = t.floor();
        let air = self.world.air_share(b, (self.me.pos - self.world.bodies[b].centre).length()) > 0.02;
        // (in a vacuum only what the ground hands on to the feet)
        let gain = (0.3 + 1.6 * shakes) as f32 * if air { 1.0 } else { 0.45 };
        self.audio.play("eruption", None, gain.min(1.1), 0.7, false);
        if row.cracks > 0 && t.floor() as i64 % 4 == 0 {
            self.audio.play("ice.crack", None, gain, 0.6, false);
        }
    }

    /// Where the looked-at body last shook: rings that run out from it while it goes, then a mark that says how long ago.
    pub(crate) fn quake_draw(&self, p: &mut hud::Paint, at: &dyn Fn(DVec3) -> Option<(f32, f32)>) {
        let b = self.globe.body;
        // (this window's, or the one before while that is still to come)
        let Some((row, mut q)) = self.world.quake_now(b) else { return };
        if q.start > self.world.time {
            let Some((_, was)) = self.world.quake_before(b) else { return };
            q = was;
        }
        let ago = self.world.time - q.start;
        let Some(name) = mark(row, ago) else { return };
        let r = self.world.bodies[b].radius;
        for (d, a) in waves(row, &q, ago, r) {
            if let Some((x, y)) = at(d * r) {
                p.rect(x.round() - 1.0, y.round() - 1.0, 2.0, 2.0, [PALE[0], PALE[1], PALE[2], a], 0);
            }
        }
        let Some((x, y)) = at(q.dir * r) else { return };
        let a = (1.0 - ago / MARKED_S) as f32 * 0.6 + 0.4;
        p.rect(x - 3.0, y - 3.0, 6.0, 6.0, [0.0, 0.0, 0.0, 0.8 * a], 0);
        p.rect(x - 2.0, y - 2.0, 4.0, 4.0, [PALE[0], PALE[1], PALE[2], a], 0);
        p.text_px(x + 8.0, y - 6.0, &name, [PALE[0], PALE[1], PALE[2], a], hud::SMALL);
    }
}

/// The dots of the three rings running out from quake `q`, `ago` s after it began, over a body of `radius`: each a direction and how bright.
fn waves(row: &Row, q: &Quake, ago: f64, radius: f64) -> Vec<(DVec3, f32)> {
    let reach = (row.reach(q) / radius).min(std::f64::consts::PI);
    let (s, t) = q.dir.any_orthonormal_pair();
    (0..3)
        .map(|k| (ago - k as f64 * 4.0) / RUNS_S)
        .filter(|k| (0.0..1.0).contains(k))
        .flat_map(|k| {
            (0..48).map(move |i| {
                let (sin, cos) = (i as f64 / 48.0 * std::f64::consts::TAU).sin_cos();
                let a = k * reach;
                (q.dir * a.cos() + (s * cos + t * sin) * a.sin(), (0.9 * (1.0 - k)) as f32)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_named_by_how_hard_it_shakes_and_how_long_ago() {
        let row = engine::quakes::row("Luna").unwrap();
        assert_eq!([0.05, 0.2, 0.5].map(|f| told(row, f).0), ["A weak moonquake", "A moonquake", "A strong moonquake"]);
        for felt in [0.05, 0.2, 0.5] {
            let (title, line) = told(row, felt);
            assert!(title.len() <= engine::notice::TITLE && line.len() <= engine::notice::TODO, "{title}: {line}");
        }
        assert!(told(engine::quakes::row("Terra").unwrap(), 0.2).0.starts_with("An earthquake"));
        assert_eq!([-1.0, 5.0, 200.0, 601.0].map(|a| mark(row, a)), [None, Some("moonquake, now".into()), Some("moonquake, 3 min ago".into()), None]);
    }

    /// Its rings run no farther than it is felt, and are gone when they get there.
    #[test]
    fn its_rings_run_out_to_where_it_is_felt() {
        let row = engine::quakes::row("Luna").unwrap();
        let q = Quake { start: 0.0, dir: DVec3::Z, strength: 0.3 };
        let far = |ago: f64| waves(row, &q, ago, 2000.0).iter().map(|(d, _)| d.dot(q.dir).acos() * 2000.0).fold(0.0, f64::max);
        assert!(far(2.0) < far(10.0) && far(19.9) <= row.reach(&q) && far(19.9) > 0.9 * row.reach(&q));
        assert!(waves(row, &q, RUNS_S + 8.1, 2000.0).is_empty() && waves(row, &q, -1.0, 2000.0).is_empty());
    }
}
