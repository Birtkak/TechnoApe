//! The players' looks and their figures' motion (ADR 0209, ADR 0212): which species and colour of ape a player
//! is, and where another player's figure is between two messages of the server.
use engine::net::{Mover, NEAR_EVERY, TICK_HZ};
use glam::DVec3;
use std::time::{Duration, Instant};

pub use engine::net::{look_of, LOOKS};

/// The look a player is drawn in: the server's (`kept`, ADR 0212) if this client has its model among `looks` (sorted); else the one its
/// name gives.
pub fn worn_look(looks: &[String], kept: Option<&String>, seed: i32, name: &str) -> String {
    let kept = kept.filter(|n| looks.binary_search(n).is_ok());
    kept.or_else(|| looks.get(look_of(seed, name, looks.len()))).cloned().unwrap_or_else(|| crate::models::FIGURE.into())
}
/// The clips a player's figure plays (models.rs makes them from the ape's row at the player's own speeds).
pub const IDLE: &str = "p.idle";
pub const WALK: &str = "p.walk";
pub const RUN: &str = "p.run";
/// Off the ground, neither flying nor swimming: a jump or a fall.
pub const AIR: &str = "p.air";
/// Lain on a bed: its breath, without the lean and the shifting weight of one that stands.
pub const LIE: &str = "p.lie";
/// The flinch a hurt figure plays (ADR 0229; `creatures::act`'s "hurt").
pub const HURT: &str = "p.hurt";

/// A swimmer's forward lean (radians from upright) and its resting leg kick (share of the walk's pace).
pub const SWIM_LEAN: f32 = 1.2;
const TREAD: f64 = 0.35;

/// Clip of a figure at `speed` m/s doing `state` (`Mover`'s bits), its time after `strode` m and `t` s, and its lean:
/// steps as long at any speed, so feet don't slide; a swimmer kicks; a flyer stands; one in a jump or a fall draws its knees up.
pub fn clip_at(speed: f64, state: u8, strode: f64, t: f64) -> (&'static str, f64, f32) {
    use engine::phys::{SPRINT, WALK as V};
    match speed {
        _ if state & Mover::SWIMMING != 0 && state & (Mover::GROUND | Mover::FLYING) == 0 => (WALK, strode / V + t * TREAD, SWIM_LEAN),
        _ if state & (Mover::GROUND | Mover::FLYING) == 0 => (AIR, t, 0.0),
        _ if state & Mover::GROUND == 0 => (IDLE, t, 0.0),
        v if v > V * (1.0 + SPRINT) * 0.5 => (RUN, strode / (V * SPRINT), 0.0),
        v if v > 0.3 => (WALK, strode / V, 0.0),
        _ => (IDLE, t, 0.0),
    }
}

/// How far one on wings lies forward (radians from upright), looking level; how long it takes to, s; how far its neck bends up and
/// down out of its body, radians.
const SOAR_LEAN: f32 = 1.35;
const SOAR_S: f32 = 0.5;
const NECK: [f32; 2] = [-0.6, 1.0];
/// Another's wings are told, not whether they are spread: it is taken to fly on them that goes over the ground this fast, m/s, for
/// longer than a jump lasts, s.
const SOAR_LEAST: f64 = 3.0;
const SOAR_WAIT: f32 = 0.9;
/// A beat of the wings: how long, s, and how far the body rocks with it, radians.
pub(crate) const BEAT_S: f64 = 0.8;
const BEAT_ROCK: f32 = 0.09;

/// Who flies on wings (`phys::soar`), as their figures are drawn.
#[derive(Default)]
pub struct Soarers {
    /// This player's own wings: None folded, else whether its arms work them.
    pub own: Option<bool>,
    /// The drawn figures by id: how long each has been in the air so, s, and how far it lies down into it, 0 to 1.
    down: std::collections::HashMap<u32, (f32, f32)>,
    /// Whether the own ones were open when last asked, and when the next beat may be heard, s (`beats`).
    open: bool,
    beat: f64,
}

impl Soarers {
    /// How far figure `id` lies down after `dt` s more, `on` its wings or not, `sure` of it (this player's) or by its speed alone.
    /// One that was not drawn before is as it is at once.
    pub(crate) fn lies(&mut self, id: u32, on: bool, sure: bool, dt: f64) -> f32 {
        let wait = if sure { 0.0 } else { SOAR_WAIT };
        let (aloft, down) = self.down.entry(id).or_insert(if on && sure { (0.0, 1.0) } else { (0.0, 0.0) });
        *aloft = if on { *aloft + dt as f32 } else { 0.0 };
        let way = if !on { -2.0 } else if *aloft >= wait { 1.0 } else { 0.0 };
        *down = (*down + way * dt as f32 / SOAR_S).clamp(0.0, 1.0);
        *down * *down * (3.0 - 2.0 * *down)
    }

    /// Forgets the figures that are not drawn.
    pub(crate) fn keep(&mut self, drawn: impl Fn(u32) -> bool) {
        self.down.retain(|id, _| drawn(*id));
    }

    /// Whether this player's wings are heard to beat at clock `t` (s): as they open, then while the arms work; once a beat at most.
    pub(crate) fn beats(&mut self, t: f64) -> bool {
        let opens = !std::mem::replace(&mut self.open, self.own.is_some()) && self.open;
        let beats = (opens || self.own == Some(true)) && t >= self.beat;
        if beats {
            self.beat = t + BEAT_S;
        }
        beats
    }
}

/// The wings among what a figure is seen wearing (`items::seen_worn`).
pub(crate) fn winged(wear: [u16; 5]) -> bool {
    wear[4] != 0 && engine::items::ITEMS.get(wear[4]).is_some_and(|d| d.wings > 0.0)
}

/// Whether another going over the ground at `speed` m/s doing `state` may be on the wings it wears.
pub(crate) fn soars(speed: f64, state: u8) -> bool {
    state & (Mover::GROUND | Mover::FLYING | Mover::SWIMMING) == 0 && speed > SOAR_LEAST
}

/// The lean and the head's pitch of a figure that lies `down` (0 to 1) into its flight, looking `pitch` up: its body goes where it
/// looks, its head up out of it as far as a neck goes, and it rocks with its wings at clock `t` s.
pub(crate) fn soar_pose(down: f32, pitch: f32, t: f64) -> (f32, f32) {
    let rock = BEAT_ROCK * (t / BEAT_S * std::f64::consts::TAU).sin() as f32;
    let lean = down * (SOAR_LEAN - 0.8 * pitch + rock).clamp(0.2, 2.6);
    (lean, pitch + ((pitch + lean).clamp(NECK[0], NECK[1]) - pitch) * down)
}

/// A figure lying on its back on a bed (the developer, 2026-11-28; `phys::lie_dir`): its lean (models.rs turns it
/// about its middle, its face to the sky and its head behind), and its back's half depth over the mattress.
pub const LIE_LEAN: f32 = -std::f32::consts::FRAC_PI_2;
const BACK: f64 = 0.15;

/// A player whose feet point is `feet` lies on a bed when that is its bed's seat point (`phys::seat_at`, the head's
/// end): its figure's feet point instead, and its look (head to feet). None: it stands or sits as it is.
pub(crate) fn lain(world: &engine::world::World, feet: DVec3) -> Option<(DVec3, DVec3)> {
    use engine::phys::{lie_dir, seat_at, up};
    let b = world.block_at(feet);
    let d = lie_dir(world, b)?;
    if feet.distance(seat_at(world, b)) > 0.05 {
        return None;
    }
    // its head's top 0.1 m past the head point, by the headboard (data/models/bed.toml: its inside 0.41 m out)
    Some(on_back(feet, d, up(world, feet)))
}

/// A figure's feet and look on its back, its head at the seat point `head` of a bed, `d` the way to its feet.
pub(crate) fn on_back(head: DVec3, d: DVec3, up: DVec3) -> (DVec3, DVec3) {
    use engine::phys::{HEIGHT, LIE_HEAD};
    (head + d * (HEIGHT * 0.5 - (0.4 - LIE_HEAD)) + up * (BACK - HEIGHT * 0.5), d)
}

/// One whose feet point is `feet` is held up by a ladder or a seat, off the ground but in no jump or fall.
pub(crate) fn held_up(world: &engine::world::World, feet: DVec3) -> bool {
    use engine::phys::{on_ladder, seat_at};
    let b = world.block_at(feet);
    on_ladder(world, feet) || engine::blocks::BLOCKS.get(world.block(b)).is_some_and(|d| d.seat) && feet.distance(seat_at(world, b)) < 0.05
}

/// One whose feet point is `feet` sits on a chair, a stool or a bench there (a bed is lain on: `lain`).
pub(crate) fn sat(world: &engine::world::World, feet: DVec3) -> bool {
    let b = world.block_at(feet);
    engine::blocks::BLOCKS.get(world.block(b)).is_some_and(|d| d.seat && !d.lie) && feet.distance(engine::phys::seat_at(world, b)) < 0.05
}

/// Another player, eased from its figure's last place to the new one over `span`. Near ones come in `ToClient::Near`
/// ten times a second, the rest in the roster once a second (ADR 0117; all in the roster before ADR 0212).
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub from: (DVec3, DVec3),
    pub to: (DVec3, DVec3),
    pub at: Instant,
    pub span: f64,
    /// Aboard the ship this player is in: the ship's body, and its feet in the ship's cells, from the last place to the new one.
    pub deck: Option<(u32, DVec3, DVec3)>,
    /// Metres its figure has moved in all: its walk clip's time.
    pub strode: f64,
    /// When a `Near` last told of it; then `state`, `pitch` and `swing` are the server's.
    pub live: Option<Instant>,
    pub state: u8,
    pub pitch: f32,
    /// Its pitch as its head was when the last `Near` came: eased from there (`pitch_at`).
    pub nod: f32,
    pub swing: u8,
    /// When its `swing` last changed: its arm's swing starts there.
    pub swung: Option<Instant>,
    /// How hurt a `Near` last said it is, and when that last rose (ADR 0229: its flinch and its cry).
    pub hurt: u8,
    pub hit: Option<Instant>,
    /// What its body does for others to see (`net::gesture`'s bits): nothing once only the roster tells of it.
    pub gesture: u8,
}

/// Seconds to a roster's place: just over one, so walkers never stand between rosters (ADR 0209).
pub const SPAN: f64 = 1.1;
/// The same for a `Near`: half again its 0.1 s, so one late or lost does not stop the figure.
pub const NEAR_SPAN: f64 = NEAR_EVERY as f64 / TICK_HZ * 1.5;
/// A `Near` this old no longer holds: the player went out of sight, and the roster moves its figure again.
const LIVE: Duration = Duration::from_millis(500);

/// A jump this long between two messages is a teleport: the figure is put there, not walked there.
const JUMP_M: f64 = 30.0;

impl Seen {
    /// The newest `(feet, fwd)` at `now`, to be reached in `span`.
    pub fn take(was: Option<Seen>, to: (DVec3, DVec3), now: Instant, span: f64) -> Seen {
        match was {
            Some(s) if s.to.0.distance(to.0) < JUMP_M => {
                let from = (s.at(now).0, s.at(now).1);
                Seen { from, to, at: now, span, ..s }
            }
            _ => Seen { from: to, to, at: now, span, deck: None, strode: 0.0, live: None, state: Mover::GROUND, pitch: 0.0, nod: 0.0, swing: 0, swung: None, hurt: 0, hit: None, gesture: 0 },
        }
    }

    /// The roster's word of it: taken unless a `Near` tells of it these days, which knows better and sooner.
    pub fn roster(was: Option<Seen>, to: (DVec3, DVec3), now: Instant) -> Seen {
        match was {
            Some(s) if s.live.is_some_and(|l| now.duration_since(l) < LIVE) => s,
            // (out of a `Near`'s sight nothing says what it does: whoever moves walks, its head level)
            _ => Seen { live: None, state: Mover::GROUND, pitch: 0.0, nod: 0.0, gesture: 0, ..Seen::take(was, to, now, SPAN) },
        }
    }

    /// A `Near`'s word of it.
    pub fn near(was: Option<Seen>, m: &Mover, now: Instant) -> Seen {
        let to = (DVec3::from_array(m.pos), DVec3::from_array(m.fwd.map(f64::from)));
        // (the first one after the roster's: put, not walked from where the roster's late figure was)
        let was = was.filter(|s| s.live.is_some());
        let swung = match was {
            Some(s) if s.swing != m.swing => Some(now),
            Some(s) => s.swung,
            None => None,
        };
        // (one first seen hurt was hurt before: no flinch)
        let hit = match was {
            Some(s) if m.hurt > s.hurt => Some(now),
            Some(s) => s.hit,
            None => None,
        };
        // (a pitch that is no number, or past straight up or down, is another client's garbage)
        let pitch = if m.pitch.is_finite() { m.pitch.clamp(-1.55, 1.55) } else { 0.0 };
        let nod = was.map_or(pitch, |s| s.pitch_at(now));
        Seen { live: Some(now), state: m.state, pitch, nod, swing: m.swing, swung, hurt: m.hurt, hit, gesture: m.gesture, ..Seen::take(was, to, now, NEAR_SPAN) }
    }

    /// Its head's pitch at `now`, on its way as its feet are.
    pub fn pitch_at(&self, now: Instant) -> f32 {
        let k = (now.duration_since(self.at).as_secs_f64() / self.span).min(1.0) as f32;
        self.nod + (self.pitch - self.nod) * k
    }

    /// Its feet, its look and its speed at `now`.
    pub fn at(&self, now: Instant) -> (DVec3, DVec3, f64) {
        let k = now.duration_since(self.at).as_secs_f64() / self.span;
        let speed = self.from.0.distance(self.to.0) / self.span;
        if k >= 1.0 {
            // (there, and for a span more still on its way by its clip: the next message is only late)
            return (self.to.0, self.to.1, if k < 2.0 { speed } else { 0.0 });
        }
        (self.from.0.lerp(self.to.0, k), self.from.1.lerp(self.to.1, k).normalize_or(self.to.1), speed)
    }

    /// How fast it goes over the ground, m/s, `up` there.
    pub(crate) fn along(&self, up: DVec3) -> f64 {
        self.vel().reject_from(up).length()
    }

    /// Its velocity, m/s.
    pub(crate) fn vel(&self) -> DVec3 {
        (self.to.0 - self.from.0) / self.span
    }

    /// Arm swing at `now` (0 rest, 1 peak), set after each dig, place, strike or pick-up, and each hit of a held dig.
    pub fn swing_at(&self, now: Instant, clock: f64) -> f32 {
        let hand = &engine::hand::HAND;
        if self.state & Mover::DIGGING != 0 {
            return hand.curve(clock % (hand.seconds * 1.2));
        }
        self.swung.map_or(0.0, |s| hand.curve(now.duration_since(s).as_secs_f64()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a bed a figure lies on its back, head at the headboard; on a chair or beside the seat it stays as it was.
    #[test]
    fn a_figure_lies_on_a_bed_not_on_a_chair() {
        use engine::phys;
        let mut w = engine::world::World::new(256, 32, 1337);
        let b = w.block_at(w.bodies[0].spawn_point());
        w.set_block(b, engine::blocks::BLOCKS.id("chair"));
        assert_eq!(lain(&w, phys::seat_at(&w, b)), None, "a chair is sat on");
        assert!(held_up(&w, phys::seat_at(&w, b)) && !held_up(&w, phys::seat_at(&w, b) + phys::up(&w, w.block_centre(b)) * 2.0), "one that sits does not fall");
        assert!(sat(&w, phys::seat_at(&w, b)) && !sat(&w, phys::seat_at(&w, b) + phys::up(&w, w.block_centre(b)) * 2.0), "it sits on it, one over it does not");
        w.set_block(b, engine::blocks::BLOCKS.id("ladder"));
        assert!(held_up(&w, w.block_centre(b)), "nor one on a ladder");
        w.set_block(b, engine::blocks::BLOCKS.id("bed"));
        let seat = phys::seat_at(&w, b);
        let (d, c) = (phys::lie_dir(&w, b).unwrap(), w.block_centre(b));
        let u = phys::up(&w, c);
        assert!(!sat(&w, seat), "a bed is no chair");
        assert_eq!(lain(&w, seat + d * 0.3), None, "only at the seat point");
        let (at, fwd) = lain(&w, seat).expect("lain on the bed");
        assert!(fwd.distance(d) < 1e-9, "its look head to feet: {fwd}");
        // (turned about its middle, HEIGHT / 2 over `at`: its body runs from `at - d * H/2` to `at + d * H/2`)
        let mid = at + u * (phys::HEIGHT * 0.5);
        let back = (mid - seat).dot(u) - BACK;
        assert!(back.abs() < 1e-4,"its back on the mattress: {back}");
        let head_top = (mid - d * (phys::HEIGHT * 0.5) - c).dot(d);
        assert!((-0.45..-0.35).contains(&head_top), "its head's top by the headboard: {head_top}");
    }

    #[test]
    fn a_look_is_kept_per_universe_and_spread_over_the_players() {
        let names: Vec<String> = (0..200).map(|k| format!("bot{k}")).collect();
        let n = 20;
        let got: Vec<usize> = names.iter().map(|s| look_of(1, s, n)).collect();
        assert!(got.iter().all(|&k| k < n));
        assert_eq!(got, names.iter().map(|s| look_of(1, s, n)).collect::<Vec<_>>(), "the same at every visit");
        let mut count = vec![0; n];
        got.iter().for_each(|&k| count[k] += 1);
        assert!(count.iter().all(|&c| (3..=20).contains(&c)), "every look is worn, none by a crowd: {count:?}");
        let moved = names.iter().filter(|s| look_of(1, s, n) != look_of(2, s, n)).count();
        assert!(moved > 150, "another universe, another look: {moved} of 200 changed");
        assert_eq!(look_of(1, "player", 0), 0, "no looks loaded: the plain ape");
    }

    #[test]
    fn a_figure_walks_from_where_it_was_to_the_newest_roster() {
        let t0 = Instant::now();
        let fwd = DVec3::X;
        let a = Seen::roster(None, (DVec3::ZERO, fwd), t0);
        assert_eq!(a.at(t0 + Duration::from_secs(5)), (DVec3::ZERO, fwd, 0.0), "first seen: it stands where it is");
        // a second later it is 4 m on: half a span after that roster the figure is half way
        let t1 = t0 + Duration::from_secs(1);
        let b = Seen::roster(Some(a), (DVec3::X * 4.0, fwd), t1);
        let (p, _, v) = b.at(t1 + Duration::from_secs_f64(SPAN / 2.0));
        assert!((p.x - 2.0).abs() < 1e-9 && (v - 4.0 / SPAN).abs() < 1e-9, "at {p} going {v}");
        // past the span it stands at the roster's place
        assert_eq!(b.at(t1 + Duration::from_secs(3)), (DVec3::X * 4.0, fwd, 0.0));
        // a roster that comes early (a change of hand) starts from where the figure is, not from the last roster
        let t2 = t1 + Duration::from_millis(500);
        let c = Seen::roster(Some(b), (DVec3::X * 6.0, fwd), t2);
        assert!((c.at(t2).0.x - b.at(t2).0.x).abs() < 1e-9, "no jump back or ahead: {}", c.at(t2).0);
        // and does not make it lurch: it goes on at about its speed (the review of ADR 0209)
        assert!((3.0..5.0).contains(&c.at(t2).2), "going {}", c.at(t2).2);
        // a teleport is not walked
        let d = Seen::roster(Some(c), (DVec3::X * 500.0, fwd), t2 + Duration::from_secs(1));
        assert_eq!(d.at(t2 + Duration::from_secs(1)).0, DVec3::X * 500.0);
    }

    /// The review of ADR 0209: a roster a frame late left the figure standing until it came, once a second.
    #[test]
    fn a_walker_never_stands_between_its_rosters() {
        let t0 = Instant::now();
        let mut s = Seen::roster(None, (DVec3::ZERO, DVec3::X), t0);
        for k in 1..8u64 {
            // rosters a second apart, give or take a frame; just before each the figure still walks
            let late = Duration::from_millis(1000 * k + if k % 2 == 0 { 16 } else { 0 });
            if k > 3 {
                let v = s.at(t0 + late - Duration::from_millis(1)).2;
                assert!((3.0..5.0).contains(&v), "before roster {k} it goes {v} m/s");
            }
            s = Seen::roster(Some(s), (DVec3::X * 4.0 * k as f64, DVec3::X), t0 + late);
        }
    }

    /// ADR 0229: a near player's hurt rising is a hit (flinch, cry); the same hurt again or first seen is not.
    #[test]
    fn a_rise_of_hurt_is_a_hit_and_nothing_else_is() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let m = |hurt: u8| Mover { id: 7, pos: [0.0; 3], fwd: [1.0, 0.0, 0.0], pitch: 0.0, state: Mover::GROUND, swing: 0, hurt, gesture: 0 };
        let s = Seen::near(None, &m(40), t0);
        assert_eq!((s.hurt, s.hit), (40, None), "first seen hurt: no hit");
        let s = Seen::near(Some(s), &m(40), t0 + ms(100));
        assert_eq!(s.hit, None);
        let s = Seen::near(Some(s), &m(90), t0 + ms(200));
        assert_eq!(s.hit, Some(t0 + ms(200)), "hurt more: a hit");
        let s = Seen::near(Some(s), &m(90), t0 + ms(300));
        assert_eq!(s.hit, Some(t0 + ms(200)), "the same hurt keeps the hit's time");
        let s = Seen::near(Some(s), &m(30), t0 + ms(400));
        assert_eq!(s.hit, Some(t0 + ms(200)), "healing is no hit");
    }

    /// ADR 0212: a near player's figure follows `Near` a tenth of a second behind, the roster's older word of it
    /// is passed over, and it is the roster's again once no `Near` tells of it.
    #[test]
    fn a_near_player_follows_the_tenths_not_the_roster() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mover = |x: f64, state: u8, swing: u8| Mover { id: 7, pos: [x, 0.0, 0.0], fwd: [1.0, 0.0, 0.0], pitch: 0.3, state, swing, hurt: 0, gesture: 0 };
        let mut s = Seen::roster(None, (DVec3::ZERO, DVec3::X), t0);
        // it walks 4.3 m/s: a `Near` every 100 ms
        for k in 1..=20u64 {
            s = Seen::near(Some(s), &mover(0.43 * k as f64, Mover::GROUND, 0), t0 + ms(100 * k));
        }
        let now = t0 + ms(2050);
        let (p, _, v) = s.at(now);
        assert!((0.0..0.9).contains(&(4.3 * 2.05 - p.x)), "at most a fifth of a second behind: {} of {}", p.x, 4.3 * 2.05);
        // a `Near` that comes 80 ms late does not stop its walk meanwhile (the review of ADR 0212); a second
        // without one does, and garbage for a pitch is no pitch
        let late = s.at(t0 + ms(2180));
        assert!(late.0 == s.to.0 && (3.5..5.0).contains(&late.2), "still walking: {late:?}");
        assert_eq!(s.at(t0 + ms(3000)).2, 0.0);
        assert_eq!(Seen::near(Some(s), &Mover { pitch: f32::NAN, ..mover(8.6, Mover::GROUND, 0) }, now).pitch, 0.0);
        assert_eq!(Seen::near(Some(s), &Mover { pitch: 9.0, ..mover(8.6, Mover::GROUND, 0) }, now).pitch, 1.55);
        assert!((3.5..5.0).contains(&v), "going {v}");
        assert_eq!((s.state, s.pitch), (Mover::GROUND, 0.3));
        // the roster's word, a second old in its making, does not pull it back
        let r = Seen::roster(Some(s), (DVec3::X * 4.0, DVec3::X), now);
        assert_eq!((r.to.0, r.at(now).0), (s.to.0, s.at(now).0));
        // a dig: its arm swings from the moment the count changed, once
        let d = Seen::near(Some(s), &mover(8.6, Mover::GROUND, 1), t0 + ms(2100));
        assert_eq!(s.swing_at(t0 + ms(2100), 0.0), 0.0);
        let peak = (1..20).map(|k| d.swing_at(t0 + ms(2100 + 20 * k), 0.0)).fold(0.0f32, f32::max);
        assert!(peak > 0.8 && d.swing_at(t0 + ms(2100) + Duration::from_secs(3), 0.0) == 0.0, "peak {peak}");
        // out of sight: after half a second without a `Near` the roster moves it again, walking, its head level
        let far = Seen::roster(Some(s), (DVec3::X * 20.0, DVec3::X), now + ms(600));
        assert_eq!((far.to.0, far.live, far.pitch), (DVec3::X * 20.0, None, 0.0));
    }

    #[test]
    fn the_clip_is_by_what_it_does_and_its_time_by_the_metres_moved() {
        use engine::phys::{SPRINT, WALK as V};
        let g = Mover::GROUND;
        assert_eq!(clip_at(0.0, g, 7.0, 3.0), (IDLE, 3.0, 0.0));
        assert_eq!(clip_at(V, g, V * 2.0, 3.0), (WALK, 2.0, 0.0), "two seconds of walking is two seconds of the walk");
        assert_eq!(clip_at(V * SPRINT, g | Mover::SPRINT, V * SPRINT * 2.0, 3.0), (RUN, 2.0, 0.0));
        assert_eq!(clip_at(V, 0, 7.0, 3.0), (AIR, 3.0, 0.0), "in the air it does not walk");
        assert_eq!(clip_at(30.0, Mover::FLYING, 7.0, 3.0), (IDLE, 3.0, 0.0), "nor flying");
        assert_eq!(clip_at(30.0, Mover::FLYING | Mover::SWIMMING, 7.0, 3.0), (IDLE, 3.0, 0.0), "a flyer through water stands");
        // a swimmer lies forward and kicks, also at rest; wading with its feet down it walks upright
        let (clip, t, lean) = clip_at(0.0, Mover::SWIMMING, 0.0, 10.0);
        assert!(clip == WALK && t > 0.0 && lean == SWIM_LEAN);
        assert_eq!(clip_at(V, Mover::SWIMMING | g, V * 2.0, 3.0), (WALK, 2.0, 0.0));
    }

    /// On wings a figure lies down along its look, its face ahead; another's jump is no flight, and on the ground it stands again.
    #[test]
    fn one_on_wings_lies_along_its_flight() {
        let mut g = Soarers::default();
        let mut go = |id: u32, on: bool, sure: bool, n: usize| (0..n).map(|_| g.lies(id, on, sure, 0.05)).last().unwrap();
        assert_eq!(go(1, false, true, 1), 0.0);
        assert!(go(1, true, true, 3) < 0.4 && go(1, true, true, 20) == 1.0);
        assert_eq!((go(1, false, true, 10), go(3, true, true, 1)), (0.0, 1.0), "down again; first drawn in flight it lies at once");
        // a sprint's jump lasts 0.7 s
        assert_eq!(go(2, false, false, 1), 0.0);
        assert_eq!(go(2, true, false, 14), 0.0, "a jump with them folded on the back");
        assert_eq!((go(2, false, false, 1), go(2, true, false, 40)), (0.0, 1.0), "a flight");
        g.keep(|id| id == 1);
        assert_eq!(g.down.len(), 1);
        let (level, _) = soar_pose(1.0, 0.0, 0.0);
        assert!((1.2..1.5).contains(&level), "{level}");
        // the face over the horizon: the head's own angle less the body's lean
        for look in [-1.5f32, -1.0, -0.5, 0.0, 0.5, 1.0] {
            let (lean, head) = soar_pose(1.0, look, 0.0);
            assert!((head - lean - look).abs() < 0.75, "looking {look} its face is at {}", head - lean);
        }
        assert!(soar_pose(1.0, -1.0, 0.0).0 > level + 0.5 && soar_pose(1.0, 1.0, 0.0).0 < level - 0.5, "nose down, nose up");
        assert_eq!(soar_pose(0.0, 0.3, 0.2), (0.0, 0.3), "one that stands is as it was");
        assert!(soars(8.0, 0) && !soars(8.0, Mover::GROUND) && !soars(8.0, Mover::FLYING) && !soars(1.0, 0), "a fall straight down");
        let it = |n: &str| engine::items::ITEMS.named(n).unwrap();
        assert!(winged([0, 0, 0, 0, it("wings")]) && !winged([0, 0, 0, 0, it("basket")]) && !winged([0; 5]));
    }

    /// Wings are heard as they open and then once a beat while the arms work them, never more often.
    #[test]
    fn wings_beat_only_while_worked() {
        let mut g = Soarers::default();
        assert!(!g.beats(0.0));
        g.own = Some(false);
        assert!(g.beats(1.0) && !g.beats(1.1) && !g.beats(5.0), "they open, then glide");
        g.own = Some(true);
        assert!(g.beats(5.1) && !g.beats(5.2) && g.beats(5.1 + BEAT_S));
        g.own = None;
        assert!(!g.beats(6.0));
        g.own = Some(false);
        assert!(!g.beats(6.1), "tapped open again within a beat");
        g.own = None;
        assert!(!g.beats(9.0));
        g.own = Some(false);
        assert!(g.beats(9.1), "open again");
    }
}
