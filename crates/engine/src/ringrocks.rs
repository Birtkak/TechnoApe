//! The ice of a planet's rings as single rocks, near one who is in them or close by (the look at a distance is the client's sky shader,
//! from the same rows, `bodies::Ring`). As `belts` has it a rock's place, size and shape come from the world's seed and its number, so
//! everyone sees the same one and nothing is kept or sent. They go round as anything in orbit there does: in lanes, each with the
//! time round of its own radius, so a ship that orbits along with them drifts slowly past the next lanes.
use crate::belts::{mix, smooth, Dice, Going, Id, Rock, Seen, SHAPES};
use crate::rocks::{Near, LEAST_M};
use crate::same::{turn_z, Same};
use crate::world::World;
use glam::{DVec3, I64Vec3};
use std::f64::consts::TAU;

/// The `belt` of a ring's rock's `Id`; its room's x is the body, over its lane; y the place along that; z the layer.
pub const RING: u8 = 255;
/// Each class's room, m a side, its rocks' radii from the least to the most, half the depth they lie in, m, and the layers of rooms in it.
const CLASSES: [(f64, f64, f64, f64, i64); 4] = [(8.0, 0.25, 0.8, 13.0, 3), (24.0, 0.8, 2.4, 12.0, 1), (70.0, 2.4, 6.5, 10.0, 1), (240.0, 7.0, 15.0, 6.0, 1)];
/// How many rooms off a class is seen, and from where on it grows smaller with distance.
const REACH: f64 = 15.0;
const WHOLE: f64 = 7.0;
/// Of a ring's ice so much is in rocks of each class at the most, a share of its rooms.
const FULL: f64 = 0.8;

/// A lane: the ring's rooms of one class at the same distance from the planet.
#[derive(Clone, Copy)]
struct Lane {
    /// Its middle's radius, m, its rooms, and radians a second.
    r: f64,
    rooms: f64,
    rate: f64,
}
fn lane(mu: f64, side: f64, k: i64) -> Lane {
    let r = (k as f64 + 0.5) * side;
    Lane { r, rooms: (TAU * r / side).floor().max(1.0), rate: (mu / (r * r * r)).sqrt() }
}

/// How the ice goes at `p` from a planet's middle (axes that do not turn, z its pole), m/s.
fn flow(mu: f64, p: DVec3) -> DVec3 {
    let r = p.x.hypot_same(p.y).max(1.0);
    DVec3::new(-p.y, p.x, 0.0) / r * (mu / r).sqrt()
}

/// A rock's number for how its cubes' faces lie, over 0 to 1; 0 for one that is no ring's ice.
pub fn flash(id: Id) -> f32 {
    if id.belt != RING {
        return 0.0;
    }
    let h = mix((id.room.x as u64) << 24 ^ (id.room.y as u64) << 4 ^ (id.room.z as u64) << 2 ^ id.class as u64);
    (h % 1000 + 1) as f32 / 1000.0
}

/// The rocks of the rings round `eye` (against the stars) now, for one who goes as `going` says, into `out`; with `look` (a way and
/// the cosine of how far to its sides is seen) at least all of those in that view.
pub fn near(world: &World, eye: DVec3, going: Going, look: Option<(DVec3, f64)>, out: &mut Vec<Seen>) {
    within(world, eye, going, look, (0.0, f64::INFINITY), out);
}

/// Those a ship meets (`rocks::along`).
pub(crate) fn along(world: &World, x: DVec3, v: DVec3, reach: &impl Fn(f64, f64) -> [f64; 3], out: &mut Vec<Near>) {
    let (t, h, mut l) = (world.time, 0.5, Vec::new());
    // (they go round it at some hundreds of m/s: as far as a ship can come to them in that time, at the speed it has against the planet)
    let far = |side: f64| {
        let speed = (0..world.bodies.len()).filter(|&b| !world.rows[b].rings.is_empty()).map(|b| (world.pose(b, t).centre.distance(x), b)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |(r, b)| {
            let planet = (world.pose(b, t + h).centre - world.pose(b, t - h).centre) / (2.0 * h);
            v.distance(planet) + (crate::orbit::mu(world, b) / r.max(1.0)).sqrt()
        });
        let [behind, ahead, wide] = reach(side, speed);
        behind.max(ahead).max(wide)
    };
    if !world.rows.iter().enumerate().take(world.bodies.len()).any(|(b, r)| {
        let widest = r.rings.iter().filter(|x| x.dust < 1.0).map(|x| x.outer as f64).fold(0.0, f64::max) * world.bodies[b].radius;
        widest > 0.0 && world.pose(b, t).centre.distance(x) < widest + CLASSES[3].0 * REACH
    }) {
        return;
    }
    within(world, x, Going::Against(v), None, (LEAST_M, far(CLASSES[3].0)), &mut l);
    for s in l.iter().filter(|s| s.rock.radius >= LEAST_M && s.radius > 0.0) {
        let (b, k) = ((s.rock.id.room.x >> 32) as usize, s.rock.id.room.x & 0xffff_ffff);
        let side = CLASSES[s.rock.id.class as usize].0;
        let rate = lane(crate::orbit::mu(world, b), side, k).rate;
        let at = |t: f64, on: f64| {
            let p = world.pose(b, t);
            p.centre + p.rot * (turn_z(rate * on) * s.rock.at)
        };
        let rot = world.pose(b, t).rot;
        out.push(Near {
            id: s.rock.id,
            shape: s.rock.shape,
            off: s.from_eye,
            turn: s.turn,
            vel: (at(t + h, h) - at(t - h, -h)) / (2.0 * h),
            spin: rot * s.rock.axis * s.rock.spin,
            radius: s.radius,
            shown: s.radius / s.rock.radius,
            side,
        });
    }
}

/// `near` for the classes with rocks of `least` m or more alone, and no farther off than `most` m.
fn within(world: &World, eye: DVec3, going: Going, look: Option<(DVec3, f64)>, (least_m, most_m): (f64, f64), out: &mut Vec<Seen>) {
    let t = world.time;
    let farthest = CLASSES[3].0 * REACH;
    for (b, row) in world.rows.iter().enumerate().take(world.bodies.len()) {
        if row.rings.is_empty() {
            continue;
        }
        let (pose, big) = (world.pose(b, t), world.bodies[b].radius);
        let p = pose.rot.inverse() * (eye - pose.centre);
        let r = p.x.hypot_same(p.y);
        let icy = |x: &&crate::bodies::Ring| x.dust < 1.0;
        if p.z.abs() > farthest || !row.rings.iter().filter(icy).any(|x| r > x.inner as f64 * big - farthest && r < x.outer as f64 * big + farthest) {
            continue;
        }
        let mu = crate::orbit::mu(world, b);
        let speed = match going {
            Going::Beside(v) => v,
            Going::Against(v) => {
                let planet = (world.pose(b, t + 0.5).centre - world.pose(b, t - 0.5).centre) / 1.0;
                (pose.rot.inverse() * (v - planet)).distance(flow(mu, p))
            }
        };
        // no sun in the planet's shadow
        let s = pose.rot.inverse() * (world.sky.sun(t) - pose.centre).normalize();
        let turned = p.y.atan2_same(p.x);
        let look = look.map(|(d, c)| (pose.rot.inverse() * d, c));
        let (out_way, on_way) = (DVec3::new(p.x, p.y, 0.0) / r.max(1.0), DVec3::new(-p.y, p.x, 0.0) / r.max(1.0));
        for (class, &(side, least, most, deep, layers)) in CLASSES.iter().enumerate() {
            // (a room gone by in a few pictures shows nothing but a flicker)
            let shown = 1.0 - smooth(4.0, 14.0, speed / side);
            let reach = side * REACH;
            if shown < 0.02 || p.z.abs() > reach + deep || most < least_m {
                continue;
            }
            let mid = (r / side).floor() as i64;
            let rooms = (most_m / side + 1.5).min(REACH);
            let n = rooms.ceil() as i64;
            for k in (mid - n).max(1)..=mid + n {
                let l = lane(mu, side, k);
                let Some(ring) = row.rings.iter().filter(icy).find(|x| l.r > x.inner as f64 * big && l.r < x.outer as f64 * big) else { continue };
                let full = FULL * (1.0 - (-1.5 * ring.depth as f64 * (1.0 - ring.dust as f64)).exp_same());
                let round = (l.rate * t).rem_euclid(TAU);
                let mine = (turned - round).rem_euclid(TAU) / TAU * l.rooms;
                let here = mine.floor() as i64;
                // (as many to each side as are in reach at this lane)
                let wide = (rooms * rooms - ((k - mid) * (k - mid)) as f64).max(0.0).sqrt().ceil() as i64;
                for along in -wide..=wide {
                    // (none of this room's in view: how far off its middle is, the ring's bend left out, which is far under a room; a
                    // room reaches 0.71 of its side from there, and its layers up and down)
                    let to = out_way * (l.r - r) + on_way * ((here + along) as f64 + 0.5 - mine) * side - DVec3::Z * p.z;
                    if look.is_some_and(|(d, c)| to.dot(d) < to.length() * c - 2.0 * (side + deep)) {
                        continue;
                    }
                    let slot = (here + along).rem_euclid(l.rooms as i64);
                    for layer in 0..layers {
                        let mut h = mix(world.seed() ^ 0x0be1_70be_1700_0255);
                        for q in [class as i64, b as i64, k, slot, layer] {
                            h = mix(h.wrapping_add(q as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (h >> 17));
                        }
                        let mut dice = Dice(h);
                        if dice.next() >= full {
                            continue;
                        }
                        let radius = least + (most - least) * dice.next().powi_same(3);
                        // (off its room's walls, so no two of a class touch, in their lanes or passing)
                        let free = (0.5 - radius / side).max(0.0) * 2.0;
                        let from = l.r + (dice.next() - 0.5) * free * side;
                        let angle = (slot as f64 + 0.5 + (dice.next() - 0.5) * free) / l.rooms * TAU + round;
                        let up = ((layer as f64 + dice.next()) / layers as f64 * 2.0 - 1.0) * deep;
                        let at = turn_z(angle) * DVec3::X * from + DVec3::Z * up;
                        let off = at - p;
                        let far = off.length() / side;
                        if far >= REACH {
                            continue;
                        }
                        let sun = {
                            let along = at.dot(s);
                            if along >= 0.0 { 1.0 } else { smooth(0.985, 1.015, (at - s * along).length() / big) }
                        };
                        // (rocks.wgsl's light is for asteroids dark as coal)
                        let shade = (0.70 * (0.75 + 0.5 * dice.next()) * (0.04 + 0.96 * sun)) as f32;
                        let rock = Rock {
                            id: Id { belt: RING, class: class as u8, room: I64Vec3::new((b as i64) << 32 | k, slot, layer) },
                            at,
                            radius,
                            shape: ((dice.next() * SHAPES as f64) as u8).min(SHAPES - 1),
                            colour: ring.colour.map(|c| c * shade),
                            lay: glam::DQuat::from_rotation_arc(DVec3::Z, dice.way()),
                            axis: dice.way(),
                            spin: 0.03 + 0.2 * dice.next(),
                        };
                        out.push(Seen { rock, from_eye: pose.rot * off, turn: pose.rot * rock.turn(t), radius: radius * shown * (1.0 - smooth(WHOLE, REACH, far)) });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut w = World::with_grid(1536, crate::bodies::moon_columns(1536), 1, None, None, 0.0, crate::world::GENERATION);
        w.time = 5000.0;
        w
    }
    fn saturn(w: &World) -> usize {
        w.rows.iter().position(|r| r.name == "Saturn").unwrap()
    }
    /// A place `r` radii from Saturn's middle, `z` m over her rings, against the stars.
    fn place(w: &World, r: f64, turns: f64, z: f64) -> DVec3 {
        let (p, big) = (w.pose(saturn(w), w.time), w.bodies[saturn(w)].radius);
        p.centre + p.rot * (turn_z(turns * TAU) * DVec3::X * r * big + DVec3::Z * z)
    }
    fn seen(w: &World, eye: DVec3, v: f64) -> Vec<Seen> {
        let mut out = Vec::new();
        near(w, eye, Going::Beside(v), None, &mut out);
        out
    }

    /// In the thick ring there are many rocks, in a thin one few, none in a gap, in the dust or far over them, and none as large as its room.
    #[test]
    fn rocks_lie_where_the_rings_are() {
        let w = world();
        let n = |r: f64, z: f64| seen(&w, place(&w, r, 0.2, z), 0.0).len();
        let (thick, thin) = (n(1.75, 0.0), n(1.35, 0.0));
        assert!((2000..6000).contains(&thick) && thin > 200 && thin * 3 < thick, "{thick} and {thin}");
        assert_eq!((n(2.7, 0.0), n(3.9, 0.0), n(1.75, 5000.0)), (0, 0, 0));
        assert!(seen(&w, place(&w, 1.75, 0.2, 0.0), 0.0).iter().all(|s| s.rock.at.z.abs() < 14.0 && s.radius <= s.rock.radius));
        // a gas world with nothing but dust has none
        let j = w.rows.iter().position(|r| r.name == "Jupiter").unwrap();
        assert!(seen(&w, w.pose(j, w.time).centre + DVec3::X * w.bodies[j].radius * 1.55, 0.0).is_empty());
    }

    /// Asked for a view alone, every rock in it is there, and most of the others are not looked at.
    #[test]
    fn a_view_has_all_of_its_rocks() {
        let w = world();
        let eye = place(&w, 1.75, 0.2, 40.0);
        let all = seen(&w, eye, 0.0);
        let rot = w.pose(saturn(&w), w.time).rot;
        for d in [DVec3::X, DVec3::new(-0.3, 0.5, -0.4).normalize(), -DVec3::Y] {
            let d = rot * d;
            let mut some = Vec::new();
            near(&w, eye, Going::Beside(0.0), Some((d, 0.7)), &mut some);
            let ids: std::collections::HashSet<Id> = some.iter().map(|s| s.rock.id).collect();
            assert!(all.iter().filter(|s| s.from_eye.dot(d) > s.from_eye.length() * 0.7).all(|s| ids.contains(&s.rock.id)));
            assert!(some.len() * 3 < all.len() * 2, "{} of {}", some.len(), all.len());
        }
    }

    /// `cargo test -p engine --profile play --lib the_cost_of_a_rings_rocks -- --ignored --nocapture` (docs/perf-debt.md)
    #[test]
    #[ignore = "measures"]
    fn the_cost_of_a_rings_rocks() {
        let w = world();
        for (name, eye) in [("in the thick ring", place(&w, 1.75, 0.2, 0.0)), ("300 m over it", place(&w, 1.75, 0.2, 300.0)), ("by Terra", w.pose(0, w.time).centre + DVec3::Y * 5000.0)] {
            let (mut out, t0) = (Vec::new(), std::time::Instant::now());
            for _ in 0..300 {
                out.clear();
                near(&w, eye, Going::Beside(0.0), Some((DVec3::Y, 0.6)), &mut out);
            }
            eprintln!("{name}: {:.3} ms, {} rocks", t0.elapsed().as_secs_f64() / 300.0 * 1e3, out.len());
        }
    }

    /// One who orbits along with the ice keeps the same rocks beside them: over a minute their lane has hardly moved. Seen from
    /// elsewhere at the same time each is the same rock at the same place.
    #[test]
    fn the_ice_orbits_as_a_ship_beside_it_does() {
        let mut w = world();
        let i = saturn(&w);
        let mu = crate::orbit::mu(&w, i);
        let p = DVec3::X * 1.75 * w.bodies[i].radius;
        let eye = |w: &World, turned: f64| w.pose(i, w.time).centre + w.pose(i, w.time).rot * (turn_z(turned) * p);
        let a = seen(&w, eye(&w, 0.3), 0.0);
        let other = seen(&w, eye(&w, 0.3) + DVec3::splat(20.0), 0.0);
        let find = |l: &[Seen], id: Id| l.iter().find(|s| s.rock.id == id).copied();
        let same: Vec<_> = a.iter().filter_map(|s| Some((s, find(&other, s.rock.id)?))).collect();
        assert!(same.len() > 300 && same.iter().all(|(x, y)| (x.from_eye - DVec3::splat(20.0)).distance(y.from_eye) < 1e-3));
        let rate = (mu / p.length().powi(3)).sqrt();
        w.time += 60.0;
        let b = seen(&w, eye(&w, 0.3 + rate * 60.0), 0.0);
        let close: Vec<_> = a.iter().filter(|s| s.from_eye.length() < 25.0).collect();
        assert!(!close.is_empty());
        for s in close {
            let l = find(&b, s.rock.id).expect("still in reach");
            assert!(l.from_eye.distance(s.from_eye) < 60.0, "{:.0} m", l.from_eye.distance(s.from_eye));
        }
        // and against the stars that one is still beside them, one who hangs over the planet is not
        let v = |f: &dyn Fn(f64) -> DVec3| Going::Against((f(0.05) - f(-0.05)) / 0.1);
        let t = w.time;
        let along = v(&|d| w.pose(i, t + d).centre + w.pose(i, t + d).rot * (turn_z(rate * d) * p));
        let still = v(&|d| w.pose(i, t + d).centre);
        let count = |g| {
            let mut out = Vec::new();
            near(&w, eye(&w, 0.0), g, None, &mut out);
            out.len()
        };
        assert!(count(along) > 800 && count(still) < count(along) / 2, "{} and {}", count(along), count(still));
    }
}
