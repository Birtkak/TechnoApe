//! A long trip in a ship as its crew sees it (`engine::voyage`; the server's part is crates/server/src/voyage.rs): the seat or pod one is in, how
//! many of the crew lie in theirs, the view going dark while the trip goes by, and what aboard the place button works on.
use super::*;
use engine::rigid::Rigid;
use engine::voyage::{is_pod, Berth};
use glam::IVec3;

/// How dark the view of who sleeps a trip away is, and how fast it gets so, a share a second.
const DARK: f32 = 0.72;
const DARKENS: f32 = 1.5;

/// The line under a trip's for a crew that uses its pods: `pods` those in one and all aboard, `mine` whether this player lies in one, `up` the
/// key that gets up. None: nobody lies in one.
pub(crate) fn pods_line(pace: f32, pods: [u8; 2], mine: bool, up: &str) -> Option<String> {
    let [lie, all] = pods;
    match (lie, mine) {
        (0, _) => None,
        _ if pace > 1.0 && mine => Some(format!("Asleep: {up} gets you up")),
        _ if pace > 1.0 => Some("Everybody sleeps".into()),
        (_, true) if lie < all => Some(format!("{lie} of {all} in pods: waiting for the rest")),
        (_, true) => Some(format!("{up} gets you up")),
        (_, false) => Some(format!("{lie} of {all} in pods: lie down to skip the trip")),
    }
}

/// Whether the way across to world `over` (None: no such way) tells of a trip to `to` whole: not of one to a station or another ship.
fn told_by_way(to: u16, over: Option<u16>) -> bool {
    over.is_some() && engine::ship::Goal::of(to) == engine::ship::Goal::Body(over.unwrap_or_default())
}

/// `Rigid::aim` at body `b` drawn at `at` and so turned.
fn aim_drawn(b: &Rigid, at: (DVec3, DQuat), eye: DVec3, fwd: DVec3, reach: f64) -> Option<(f64, IVec3, IVec3)> {
    let turn = b.rot * at.1.inverse();
    b.aim(b.pos + turn * (eye - at.0), turn * fwd, reach)
}

/// The ship under way that one told to be at `p` is aboard, with where in its cells it was and is: `was` its last such word. The smallest, where a
/// ship stands on another; one already aboard stays so in a jump and at a wall.
pub(crate) fn deck_of(ships: &engine::rigid::Bodies, was: Option<(u32, DVec3, DVec3)>, p: DVec3) -> Option<(u32, DVec3, DVec3)> {
    let still = was.and_then(|w| ships.get(w.0)).filter(|b| ships.decks.contains(&b.id)).filter(|b| {
        let l = b.to_local(p);
        l.cmpgt(DVec3::splat(-1.0)).all() && l.cmplt(b.dims.as_dvec3() + 1.0).all()
    });
    let b = ships.deck(p).or(still)?;
    let is = b.to_local(p);
    Some((b.id, was.filter(|w| w.0 == b.id).map_or(is, |w| w.2), is))
}

impl App {
    /// The server's word on the seat or bed aboard this player is in: just lain down, the look goes along it and up.
    pub(crate) fn berthed(&mut self, b: Option<Berth>) {
        let was = std::mem::replace(&mut self.berth, b).is_some();
        if let (false, Some(d)) = (was, self.lies()) {
            let up = phys::up(&self.world, self.me.pos);
            let f = phys::tangent(self.me.fwd, up, self.me.fwd);
            self.turn += f.cross(d).dot(up).atan2(f.dot(d));
            self.pitch = 0.9;
        }
    }

    /// The look on the nearest block of a ship in flight whose name begins with `name`; `ahead`: on the world it flies to.
    pub(crate) fn look_aboard(&mut self, name: &str) {
        let up = phys::up(&self.world, self.me.pos);
        let eye = self.me.pos + up * self.eye_h();
        let near = self.world.rigid.decks.iter().filter_map(|id| self.world.rigid.get(*id)).flat_map(|b| {
            let (d, n) = (b.dims, b.cells.len() as i32);
            (0..n).map(move |k| IVec3::new(k % d.x, k / d.x % d.y, k / (d.x * d.y))).filter(move |c| BLOCKS.get(b.cell(*c)).is_some_and(|m| m.name.starts_with(name))).map(move |c| b.to_world(c.as_dvec3() + DVec3::new(0.5, 0.5, 0.3)))
        });
        let ahead = self.voyage.filter(|_| name == "ahead").and_then(|v| engine::ship::Goal::of(v.0).body()).map(|b| self.world.place(b as usize, self.world.frame_at(eye)).1);
        // (one with something in front of it only when none is in sight)
        let hid = |p: DVec3| self.world.rigid.aim(eye, (p - eye).normalize(), 8.0).is_some_and(|h| h.1 < p.distance(eye) - 0.9);
        let Some(to) = ahead.or(near.min_by(|a, b| hid(*a).cmp(&hid(*b)).then(a.distance(eye).total_cmp(&b.distance(eye))))).map(|p| (p - eye).normalize()).filter(|d| d.is_finite()) else { return self.note(format!("no {name} aboard")) };
        let (f, d) = (phys::tangent(self.me.fwd, up, self.me.fwd), phys::tangent(to, up, self.me.fwd));
        (self.turn, self.pitch) = (f.cross(d).dot(up).atan2(f.dot(d)), to.dot(up).clamp(-1.0, 1.0).asin());
    }

    /// Whether this player lies in a sleeping pod of a ship.
    fn in_pod(&self) -> bool {
        self.berth.is_some_and(|b| self.world.rigid.get(b.body).is_some_and(|r| is_pod(r.cell(IVec3::from_array(b.cell)))))
    }

    /// How many times faster than the clock the time of the ship this player is in goes, as last told.
    pub(crate) fn ship_pace(&self) -> f32 {
        self.voyage.filter(|v| v.2.elapsed().as_secs() < 3).map_or(1.0, |v| v.3.max(1.0))
    }

    /// Where ship `id` is drawn this frame: a place in its cells to one in the world, and its turn.
    fn drawn_deck(&self, id: u32) -> Option<(DVec3, DQuat)> {
        let s = self.rigid.get(&id)?;
        let (at, rot) = s.pose(self.posed_at);
        Some((at - rot * s.body.shape.as_ref()?.com, rot))
    }

    /// Where body `b`'s middle is drawn this frame, and its turn: up to a tick behind its newest place, 12 m on a ship at 250 m/s.
    pub(crate) fn drawn(&self, b: &Rigid) -> (DVec3, DQuat) {
        self.rigid.get(&b.id).map_or((b.pos, b.rot), |s| s.pose(self.posed_at))
    }

    /// What the look from the frame's eye meets of the bodies as they are drawn (`Bodies::aim`, which knows their newest places alone): aboard a
    /// ship under way the eye is drawn with it.
    pub(crate) fn aim_bodies(&self, eye: DVec3, fwd: DVec3, reach: f64) -> Option<(u32, f64, IVec3, IVec3)> {
        // (a loose stack is taken by walking over it, not built on or dug)
        let builds = self.world.rigid.list.iter().filter(|b| b.loose.is_none());
        let hits = builds.filter_map(|b| aim_drawn(b, self.drawn(b), eye, fwd, reach).map(|(d, c, n)| (b.id, d, c, n)));
        hits.min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The middle of cell `c` of body `id` as it is drawn this frame.
    pub(crate) fn ship_cell(&self, id: u32, c: IVec3) -> Option<DVec3> {
        let (o, rot) = self.drawn_deck(id)?;
        Some(o + rot * (c.as_dvec3() + 0.5))
    }

    /// The others aboard a ship are where it is told anew: between two words of them it goes on, a hundred metres a tick at a crossing's speed.
    pub(crate) fn carry_friends(&mut self, poses: &[(u32, [f64; 3], [f64; 4])]) {
        for o in &mut self.globe.others {
            let deck = self.seen.get(&o.id).and_then(|s| s.deck).filter(|d| poses.iter().any(|p| p.0 == d.0));
            if let Some((b, d)) = deck.and_then(|d| Some((self.world.rigid.get(d.0)?, d))) {
                o.pos = b.to_world(d.2).to_array();
            }
        }
    }

    /// Another player aboard a ship as drawn at `now`: as far as it got in there, where the ship is drawn, its speed in it, and the
    /// ship's up. (`World::up_at` between two worlds is away from the nearest one: the friend lay through the floor, unseen.)
    pub(crate) fn seen_aboard(&self, s: &crate::looks::Seen, now: Instant) -> Option<(DVec3, f64, DVec3)> {
        let (id, was, is) = s.deck?;
        let (o, rot) = self.drawn_deck(id)?;
        Some((o + rot * was.lerp(is, (now.duration_since(s.at).as_secs_f64() / s.span).min(1.0)), was.distance(is) / s.span, rot * DVec3::Z))
    }

    /// Where the feet of another player are drawn at `now`, aboard a ship or not.
    pub(crate) fn seen_feet(&self, s: &crate::looks::Seen, now: Instant) -> DVec3 {
        self.seen_aboard(s, now).map_or_else(|| s.at(now).0, |a| a.0)
    }

    /// One whose feet are drawn at `feet` is in a seat of a ship in flight (`Some(None)`), or in a bed of it: then its figure's feet and the way
    /// from its head to them, as `looks::lain` has it on the ground. (Which way round the ship's cells run is not told: the bed that has its
    /// head's end here is the one.)
    pub(crate) fn rests_aboard(&self, feet: DVec3) -> Option<Option<(DVec3, DVec3)>> {
        self.world.rigid.decks.iter().find_map(|id| {
            let (b, (o, rot)) = (self.world.rigid.get(*id)?, self.drawn_deck(*id)?);
            let p = rot.inverse() * (feet - o);
            let at = [false, true].into_iter().filter_map(|flip| Berth::of(b, p.floor().as_ivec3(), flip)).find(|o| DVec3::from_array(o.seat).distance(p) < 0.25)?;
            Some(at.lie.map(|l| crate::looks::on_back(feet, rot * DVec3::from_array(l), rot * DVec3::Z)))
        })
    }

    /// The view darker while asleep, light again as one wakes.
    pub(crate) fn doze(&mut self, dt: f64) {
        let want = if self.ship_pace() > 1.0 && self.in_pod() { DARK } else { 0.0 };
        let step = DARKENS * dt as f32;
        self.dozed += (want - self.dozed).clamp(-step, step);
    }

    /// The line on the crew's pods, if there is one, with where it stands, and the height under it and the trip's strip or line, where the next
    /// thing goes (`hud::danger`).
    pub(crate) fn trip_foot(&self) -> (Option<(String, f32)>, f32) {
        let trip = self.voyage.filter(|v| v.2.elapsed().as_secs() < 3);
        let y = match (self.helm.is_some(), trip) {
            (true, _) => crate::ways::UNDER_STRIP,
            (_, Some(_)) if !self.way_tells() => crate::ways::STRIP_Y + crate::ways::TRIP_LINE,
            _ => crate::ways::STRIP_Y,
        };
        let y = y + if self.way_across().is_some() { crate::ways::TRIP_LINE } else { 0.0 };
        let line = trip.and_then(|v| pods_line(v.3, v.4, self.in_pod(), &crate::guide::keyed("{down}", &self.settings)));
        let foot = y + if line.is_some() { crate::ways::TRIP_LINE } else { 0.0 };
        (line.map(|l| (l, y)), foot)
    }

    /// Whether the ship this player is in is on its way between two worlds (up to a station over the world it is at is no crossing).
    pub(crate) fn crosses(&self) -> bool {
        self.voyage.is_some_and(|v| v.2.elapsed().as_secs() < 3) && self.crossed.0[0] != self.crossed.0[1]
    }

    /// The way the ship this player is in is on between two worlds: their names and how much of it is behind (`ways::across`).
    fn way_across(&self) -> Option<(&str, &str, f32)> {
        if !self.crosses() {
            return None;
        }
        let ([from, to], gone) = self.crossed;
        let name = |b: u16| self.world.rows.get(b as usize).map(|r| r.name.as_str());
        Some((name(from)?, name(to)?, gone))
    }

    /// The trip of who walks about in the ship: where to, and the seconds left. None: at its helm, whose strip says so, or no trip.
    fn trip_about(&self) -> Option<(u16, f32)> {
        let (to, eta, told, pace, _) = self.voyage.filter(|v| self.helm.is_none() && v.2.elapsed().as_secs() < 3)?;
        Some((to, (eta - told.elapsed().as_secs_f32() * pace).max(0.0)))
    }

    /// Whether the way across says the whole of that trip, so it has no line of its own.
    fn way_tells(&self) -> bool {
        self.trip_about().is_some_and(|(to, _)| told_by_way(to, self.way_across().is_some().then_some(self.crossed.0[1])))
    }

    /// The dark over the world while the crew sleeps, under the HUD's words (`hud::Under`).
    pub(crate) fn doze_draw(&self, p: &mut hud::Paint) {
        if self.dozed > 0.0 {
            p.rect(0.0, 0.0, p.w, p.h, [0.0, 0.01, 0.03, self.dozed], 0);
        }
    }

    /// What is told of a trip aboard: where to and how long yet, the way between two worlds, and the crew's pods.
    pub(crate) fn trip_draw(&self, p: &mut hud::Paint) {
        let (about, whole) = (self.trip_about(), self.way_tells());
        if let Some((to, left)) = about.filter(|_| !whole) {
            crate::ways::voyage(p, to, left, |b| self.world.rows.get(b as usize).map_or("?".to_string(), |r| r.name.clone()));
        }
        if let Some((from, to, gone)) = self.way_across() {
            let y = if self.helm.is_some() { crate::ways::UNDER_STRIP } else if whole { crate::ways::STRIP_Y } else { crate::ways::STRIP_Y + crate::ways::TRIP_LINE };
            let left = about.filter(|_| whole).map(|(_, s)| crate::ways::clock(s));
            crate::ways::across(p, y, from, to, gone, left.as_deref());
        }
        if let Some((line, y)) = self.trip_foot().0 {
            crate::ways::under(p, &line, y);
        }
    }

    /// The cell the place button on cell `c` of ship `id` works on for what a trip is spent with, None when it is none of it: what broke, a seat
    /// or bed, a garden bed or what grows on it.
    pub(crate) fn used_aboard(&self, id: u32, c: IVec3) -> Option<IVec3> {
        let b = self.world.rigid.get(id).filter(|b| b.loose.is_none())?;
        if self.danger.as_ref().is_some_and(|(d, _)| d.body == id && d.faults.iter().any(|f| f.at == c.to_array())) {
            return Some(c);
        }
        // (with Shift and a block in hand the block goes against it, as on the ground)
        if self.shift || !self.world.rigid.decks.contains(&id) {
            return None;
        }
        let m = b.cell(c);
        if engine::farm::crop_of(m).is_some() && engine::farm::is_bed(b.cell(c - IVec3::Z)) {
            return Some(c - IVec3::Z);
        }
        (engine::farm::is_bed(m) || BLOCKS.get(m).is_some_and(|d| d.seat)).then_some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Aboard a ship at 5 km/s the eye is drawn up to 250 m behind the ship's newest place, and the ship has turned since: the look still meets the
    /// block it is on, for `Rigid::aim` alone there is nothing there.
    #[test]
    fn the_look_meets_a_fast_ship_where_it_is_drawn() {
        let mut bodies = engine::rigid::Bodies::default();
        let stone = engine::blocks::BLOCKS.id("stone");
        let id = bodies.spawn(IVec3::splat(3), vec![stone; 27], DVec3::new(1e6, 250.0, 0.0), DQuat::from_rotation_z(0.2), false);
        let b = bodies.get(id).unwrap();
        let at = (DVec3::new(1e6, 0.0, 0.0), DQuat::from_rotation_z(0.1));
        let (eye, fwd) = (at.0 + at.1 * DVec3::X * 5.0, at.1 * -DVec3::X);
        assert_eq!(b.aim(eye, fwd, 10.0), None);
        let (far, cell, before) = aim_drawn(b, at, eye, fwd, 10.0).unwrap();
        assert!((far - 3.5).abs() < 1e-6 && cell == IVec3::new(2, 1, 1) && before == IVec3::new(3, 1, 1), "{far} {cell} {before}");
        assert_eq!(aim_drawn(b, (b.pos, b.rot), eye, fwd, 10.0), None);
    }

    /// Who is aboard a ship under way is known by the ship alone, whether or not one is in it too; a jump inside does not lose them, the ground does.
    #[test]
    fn a_friend_aboard_goes_by_their_ship() {
        let mut bodies = engine::rigid::Bodies::default();
        let n = IVec3::new(5, 5, 6);
        let stone = engine::blocks::BLOCKS.id("stone");
        let helm = (1..u16::MAX).find(|m| engine::ship::is_helm(*m)).unwrap();
        let cells = (0..150).map(|k| if k == 0 { helm } else if k < 25 { stone } else { engine::blocks::AIR }).collect();
        let id = bodies.spawn(n, cells, DVec3::new(1e6, 250.0, 0.0), DQuat::from_rotation_z(0.2), false);
        let at = |bodies: &engine::rigid::Bodies, l: DVec3| bodies.get(id).unwrap().to_world(l);
        let feet = DVec3::new(2.5, 2.5, 1.0);
        assert_eq!(deck_of(&bodies, None, at(&bodies, feet)), None, "no ship under way");
        bodies.decks.push(id);
        let first = deck_of(&bodies, None, at(&bodies, feet)).expect("aboard");
        assert!(first.0 == id && first.1.distance(feet) < 1e-6 && first.2.distance(feet) < 1e-6);
        // (a tick later, 250 m on)
        bodies.get_mut(id).unwrap().pos.x += 250.0;
        let up = feet + DVec3::new(0.3, 0.0, 1.2);
        let next = deck_of(&bodies, Some(first), at(&bodies, up)).expect("in a jump");
        assert!(next.1.distance(feet) < 1e-6 && next.2.distance(up) < 1e-6);
        assert_eq!(deck_of(&bodies, Some(next), at(&bodies, feet - DVec3::Z * 9.0)), None, "got off");
    }

    /// A trip from world to world is told of once, by the way across; one to a station, a ship, or on to somewhere else keeps its own line.
    #[test]
    fn a_trip_is_told_of_once() {
        use engine::ship::{Goal, STATION};
        assert!(told_by_way(Goal::Body(2).code(), Some(2)));
        for (to, over) in [(Goal::Body(2).code(), None), (Goal::Body(2).code(), Some(1)), (Goal::Via(2).code(), Some(2)), (STATION, Some(2))] {
            assert!(!told_by_way(to, over), "{to} {over:?}");
        }
    }

    /// The line says what to do next, and nothing while nobody uses a pod; at every size of the screen it fits.
    #[test]
    fn the_pods_line_says_what_is_missing() {
        assert_eq!(pods_line(1.0, [0, 3], false, "Space"), None);
        assert!(pods_line(1.0, [1, 3], true, "Space").unwrap().starts_with("1 of 3"));
        assert!(pods_line(1.0, [2, 3], false, "Space").unwrap().contains("lie down to skip"));
        assert!(pods_line(8.0, [3, 3], true, "Space").unwrap().contains("Space gets you up"));
        for (_, _, _, w, h) in crate::ui_fit::ui_sizes() {
            let mut p = hud::Paint::new(w, h);
            crate::ways::under(&mut p, &pods_line(1.0, [12, 16], false, "Left Shift").unwrap(), crate::ways::UNDER_STRIP);
            assert!(p.out.iter().all(|r| r.xy.iter().all(|c| (-1.0..=1.0).contains(c))), "{w} x {h}");
        }
    }
}
