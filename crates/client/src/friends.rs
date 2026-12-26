//! Where the others playing are: on the compass from any distance, named when one looks their way, and in the map's list under the
//! world they are on. Their names over their heads end at 64 m (`play::build`).
use crate::hud::PERSON;
use crate::places::Pick;
use crate::{nav, App};
use engine::net::Player;
use engine::world::World;
use glam::DVec3;
use std::time::Instant;

/// Nearer than this one needs no mark (and its bearing swings about).
const NEAR_M: f64 = 8.0;
/// So far either side of straight ahead a friend is named under the compass.
const AHEAD_DEG: f64 = 6.0;

/// Those of `players` on world `b` but `me`, with where they are from its centre.
pub(crate) fn on(w: &World, players: &[Player], me: u32, b: usize) -> Vec<(u32, String, DVec3)> {
    let there = players.iter().filter(|o| o.id != me && !o.name.is_empty()).map(|o| (o, DVec3::from_array(o.pos)));
    there.filter(|(_, p)| w.frame_at(*p) == b).map(|(o, p)| (o.id, o.name.clone(), p - w.bodies[b].centre)).collect()
}

/// The world player `id` is on and where from its centre; none out in space, where nothing can be marked or landed on.
pub(crate) fn spot(w: &World, players: &[Player], id: u32) -> Option<(usize, DVec3)> {
    let p = DVec3::from_array(players.iter().find(|o| o.id == id)?.pos);
    let b = w.frame_at(p);
    Some((b, p - w.bodies.get(b)?.centre))
}

/// What a click on the map means of the things under it, each with how far it is from the pointer: the nearest, a friend only where there is
/// nothing else (one in a ship or at home stands on its mark, which can do more).
pub(crate) fn under(things: impl Iterator<Item = (Pick, f64)>) -> Option<Pick> {
    let friend = |p: &Pick| matches!(p, Pick::Friend(_));
    things.min_by(|a, b| friend(&a.0).cmp(&friend(&b.0)).then(a.1.total_cmp(&b.1))).map(|t| t.0)
}

/// The mark of player `id`: the colour its pings have.
pub(crate) fn colour(id: u32) -> [f32; 3] {
    nav::colour(id as usize)
}

/// Marks for the compass (`hud::compass`) and a part of the line under it.
type Marks = (Vec<(f64, [f32; 3], usize)>, Option<(String, [f32; 3])>);

/// What the compass has of the players at `them` (id, name, from the eye), looking `heading` with `up` overhead: a mark each, and the
/// name and distance of the one straightest ahead.
fn marks(them: &[(u32, String, DVec3)], up: DVec3, heading: f64) -> Marks {
    let far: Vec<_> = them.iter().filter(|t| t.2.length() > NEAR_M).map(|t| (t, nav::bearing(up, t.2))).collect();
    let off = |b: f64| ((b - heading + 540.0).rem_euclid(360.0) - 180.0).abs();
    let ahead = far.iter().filter(|f| off(f.1) < AHEAD_DEG).min_by(|a, b| off(a.1).total_cmp(&off(b.1)));
    let named = ahead.map(|(t, _)| (format!("{}  {}", t.1, nav::far_text(t.2.length())), colour(t.0)));
    (far.iter().map(|(t, b)| (*b, colour(t.0), PERSON)).collect(), named)
}

impl App {
    /// The friends' marks on the compass, and the line under it for the one looked at.
    pub(crate) fn friends_marks(&self, eye: DVec3, up: DVec3, heading: f64) -> Marks {
        let (b, now) = (self.world.frame_at(eye), Instant::now());
        let them = self.globe.others.iter().filter(|o| o.id != self.globe.id && Some(o.id) != self.watched_id() && !o.name.is_empty());
        // (where their figures are drawn: aboard a ship under way they go with it)
        let at = |o: &Player| self.seen.get(&o.id).map(|s| self.seen_aboard(s, now).map_or_else(|| s.at(now).0, |a| a.0)).filter(|p| self.world.frame_at(*p) == b);
        marks(&them.filter_map(|o| Some((o.id, o.name.clone(), at(o)? + up * engine::phys::EYE - eye))).collect::<Vec<_>>(), up, heading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(id: u32, name: &str, pos: DVec3) -> Player {
        Player { id, name: name.into(), pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0, hand: 0, wear: [0; 5], off: 0 }
    }

    /// Every other player on the world is listed, however far; not oneself, nor one out in space, nor one without a name yet.
    #[test]
    fn the_others_on_a_world_are_listed_however_far() {
        let w = World::new(512, 32, 5);
        let (c, r) = (w.bodies[0].centre, w.bodies[0].radius + 20.0);
        let all = [player(1, "me", c + DVec3::X * r), player(2, "ann", c - DVec3::X * r), player(3, "", c + DVec3::Y * r), player(4, "bob", c + DVec3::Y * 1e9)];
        let there = on(&w, &all, 1, 0);
        assert_eq!(there.len(), 1, "{there:?}");
        assert!(there[0].1 == "ann" && (there[0].2 + DVec3::X * r).length() < 1e-6);
        assert_eq!(spot(&w, &all, 2), Some((0, there[0].2)));
        assert_eq!(spot(&w, &all, 4), None, "out in space there is nothing to mark");
        assert_eq!(spot(&w, &all, 9), None, "one who left");
    }

    /// A friend aboard a ship does not take the click meant for it, be they a pixel nearer.
    #[test]
    fn a_click_takes_a_friend_only_where_nothing_else_is() {
        let (friend, ship, home) = (Pick::Friend(2), Pick::Place(7), Pick::Mark(0));
        assert_eq!(under([(friend, 0.2), (ship, 0.9), (home, 6.0)].into_iter()), Some(ship));
        assert_eq!(under([(friend, 5.0), (Pick::Friend(3), 2.0)].into_iter()), Some(Pick::Friend(3)));
        assert_eq!(under(std::iter::empty()), None);
    }

    /// A mark for each friend on the compass, none for one beside you; the one looked at is named with how far it is.
    #[test]
    fn the_compass_has_every_friend_and_names_the_one_ahead() {
        let up = DVec3::X;
        let (n, e) = nav::north_east(up);
        let them = [(2, "ann".to_string(), n * 500.0), (3, "bob".to_string(), e * 1500.0), (4, "cat".to_string(), n * 3.0)];
        let (m, named) = marks(&them, up, 358.0);
        assert_eq!(m.len(), 2, "cat stands beside you");
        assert!(m.iter().all(|m| m.2 == PERSON));
        assert_eq!(named.unwrap().0, "ann  500 m", "north is ahead over the turn of the circle too");
        assert_eq!(marks(&them, up, 90.0).1.unwrap().0, "bob  1.5 km");
        assert!(marks(&them, up, 45.0).1.is_none(), "nobody is ahead");
    }
}
