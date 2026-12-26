//! Where a shower's meteorites will land on a world without air (`engine::strikes`), drawn over the view: a red ring round what each harms, a brighter one
//! round its crater, and the seconds left over its middle. Seen through what stands before it, so one behind a rock is not missed.
use crate::app::App;
use crate::hud::{self, Paint};
use engine::strikes;
use engine::world::{Block, World};
use glam::{DVec3, Mat4};
use std::f64::consts::TAU;

/// The rings of one: from its body's centre, the middle, and the points round what it harms and round its crater.
pub(crate) struct Rings {
    mid: DVec3,
    harms: Vec<DVec3>,
    crater: Vec<DVec3>,
}

const POINTS: usize = 24;
/// Rings are drawn within this many m of the eye, the nearest few: the HUD has room for so many rectangles.
const SEEN_M: f64 = 160.0;
const MOST: usize = 4;

/// The rings of the meteorite `size` m wide that lands on `at` along `path`, a point a tick; None on a world that has no showers.
pub(crate) fn rings(world: &World, at: Block, path: &[DVec3], size: f64) -> Option<Rings> {
    strikes::row(&world.rows.get(at.body as usize)?.name)?;
    let [.., a, b] = path else { return None };
    let body = &world.bodies[at.body as usize];
    let mid = world.block_centre(at) - body.centre;
    let up = mid.normalize();
    let r = strikes::crater(world, at, (*b - *a) * engine::net::TICK_HZ, size);
    let (east, north) = up.any_orthonormal_pair();
    // (on the ground as it lies, which a ring kept level would sink into or hang over on a slope)
    let round = |r: f64| {
        let point = |k: usize| {
            let (sin, cos) = (k as f64 / POINTS as f64 * TAU).sin_cos();
            let d = (mid + (east * cos + north * sin) * r).normalize();
            d * (body.height(d) + 0.2)
        };
        (0..POINTS).map(point).collect()
    };
    Some(Rings { mid, harms: round(strikes::reach(r)), crater: round(r) })
}

/// The world `eye` is on and its centre; none between two of them, where nothing lands.
fn ground(world: &World, eye: DVec3) -> Option<(usize, DVec3)> {
    let on = world.frame_at(eye);
    world.bodies.get(on).map(|b| (on, b.centre))
}

pub(crate) fn draw(app: &App, p: &mut Paint, vp: &Mat4, eye: DVec3) {
    let Some((on, c)) = ground(&app.world, eye) else { return };
    let near = |m: &&crate::app::Meteor| m.1.body as usize == on && m.6.is_some();
    let mut list: Vec<(f64, f64, &Rings)> = Vec::new();
    for m in app.meteors.iter().filter(near) {
        let Some(r) = &m.6 else { continue };
        let far = (c + r.mid).distance(eye);
        if far < SEEN_M {
            list.push((far, m.3 - m.0.elapsed().as_secs_f64(), r));
        }
    }
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (w, h) = (p.w, p.h);
    let seen = |q: DVec3| {
        let clip = *vp * (c + q - eye).as_vec3().extend(1.0);
        (clip.w > 0.1).then(|| ((clip.x / clip.w * 0.5 + 0.5) * w, (0.5 - clip.y / clip.w * 0.5) * h))
    };
    let inside = |a: (f32, f32)| (-w..2.0 * w).contains(&a.0) && (-h..2.0 * h).contains(&a.1);
    for (far, left, r) in list.into_iter().take(MOST) {
        for (ring, wide, colour) in [(&r.harms, 3.0, [1.0, 0.25, 0.18, 0.85]), (&r.crater, 4.0, [1.0, 0.55, 0.25, 1.0])] {
            for k in 0..ring.len() {
                if let (Some(a), Some(b)) = (seen(ring[k]), seen(ring[(k + 1) % ring.len()])) {
                    if inside(a) && inside(b) {
                        p.line(a, b, wide, colour);
                    }
                }
            }
        }
        if let (Some(base), Some(top)) = (seen(r.mid), seen(r.mid + r.mid.normalize() * 9.0)) {
            hud::marker(p, base, top, [1.0, 0.35, 0.25], 0, &format!("Lands in {:.0} s", left.max(0.0)), &format!("{far:.0} m"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::bodies::{moon_columns, NEW_TERRA};

    /// The rings lie on the ground round where it lands, as wide as what it harms and digs; none on the home.
    #[test]
    fn a_ring_lies_round_where_it_will_land() {
        let w = World::with_grid(NEW_TERRA, moon_columns(NEW_TERRA), 3, None, None, 0.0, engine::world::GENERATION);
        let b = w.find("Callisto").unwrap();
        let d = DVec3::new(0.3, 0.8, 0.52).normalize();
        let at = w.air_over_ground(b, d);
        let p = w.block_centre(at);
        let path = [p + d * 100.0, p];
        let r = rings(&w, at, &path, 0.4).unwrap();
        let wide = |l: &[DVec3]| l.iter().map(|q| (*q - r.mid).reject_from(d).length()).fold(0.0, f64::max);
        let (harms, crater) = (wide(&r.harms), wide(&r.crater));
        assert!((harms / crater - strikes::STRIKES.reach).abs() < 0.1 && (1.0..10.0).contains(&crater), "{harms} {crater}");
        assert!(r.harms.iter().all(|q| (q.length() - w.bodies[b].height(q.normalize())).abs() < 0.5));
        assert!(rings(&w, w.air_over_ground(0, d), &path, 0.4).is_none());
    }

    /// On a trip between two worlds one is on neither: nothing is drawn, and the game goes on.
    #[test]
    fn between_two_worlds_there_is_no_ground() {
        let w = World::new(512, 32, 5);
        let over = |m: f64| w.bodies[0].centre + DVec3::X * m;
        assert_eq!(ground(&w, over(w.bodies[0].radius + 5.0)), Some((0, w.bodies[0].centre)));
        assert_eq!(ground(&w, over(w.soi(0) * 1.6)), None);
    }
}
