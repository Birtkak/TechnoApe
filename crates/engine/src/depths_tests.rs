use super::*;
use crate::items::ITEMS;
use crate::rover::KINDS;
use crate::world::{Block, World, GENERATION};
use glam::IVec3;
use std::sync::LazyLock;

/// The newest world with Europa's map alone, at the size she has by a 4 km Terra, and her place in its bodies.
pub(crate) static EUROPA: LazyLock<(World, usize)> = LazyLock::new(|| {
    let first = 6144;
    let rows = crate::bodies::of(GENERATION);
    let at = rows.iter().position(|r| r.name == "Europa").unwrap();
    let list = rows.iter().enumerate().map(|(i, r)| { let n = crate::bodies::columns(i, first); (n, r.bake.as_ref().filter(|_| i == at).map(|b| b.get(1, n))) }).collect();
    (World::of(rows, list, 1, 0.0, GENERATION), at)
});

/// The middle of the floor of a hall and of the deepest trench, as places in the world.
fn floors() -> (DVec3, DVec3) {
    let (w, i) = &*EUROPA;
    let b = &w.bodies[*i];
    let kind = |c: &crate::world::Cave| crate::caves::CAVES.kinds.get(c.kind as usize).map_or("", |k| k.name.as_str());
    let place = |c: &crate::world::Cave| w.block_centre(Block { body: *i as u16, face: c.face, pos: IVec3::new(c.at.x as i32, c.at.y as i32, c.at.z as i32) });
    let hall = b.caves.iter().find(|c| kind(c) == "ice sea").expect("a hall");
    let deep = b.caves.iter().filter(|c| kind(c) == "ice sea trench").min_by(|a, b| a.at.z.total_cmp(&b.at.z)).expect("a trench");
    (place(hall), place(deep))
}

/// Trenches lead down out of the halls in the new worlds: deeper than a steel hull holds and than a titanium one, all one water with the sea.
#[test]
fn the_trenches_go_down_past_every_hull_but_nacre() {
    let (w, i) = &*EUROPA;
    let b = &w.bodies[*i];
    let kind = |c: &crate::world::Cave| crate::caves::CAVES.kinds.get(c.kind as usize).map_or("", |k| k.name.as_str());
    let trench: Vec<_> = b.caves.iter().filter(|c| kind(c) == "ice sea trench").collect();
    let level = b.sea_under().unwrap();
    let depth: Vec<f64> = trench.iter().map(|c| level - b.layer_r(c.at.z - 1.0)).collect();
    let deepest = depth.iter().copied().fold(0.0, f64::max);
    let past = |m: f64| depth.iter().filter(|d| **d > m).count();
    eprintln!("Europa: {} halls, {} domes of trench, {} past 40 m, {} past 80 m, the deepest {deepest:.0} m", b.caves.len() - trench.len(), trench.len(), past(STEEL_M), past(TITANIUM_M));
    assert!(trench.len() >= 30 && past(STEEL_M) >= 10 && past(TITANIUM_M) >= 10 && (120.0..=DEEPEST + 1.0).contains(&deepest));
    // ledges between the two hulls' depths, for the pearl shells there; and a chasm no lamp reaches across: 80 m wide and as high, more than one long
    assert!(depth.iter().filter(|d| (45.0..TITANIUM_M).contains(*d)).count() >= 6, "ledges");
    let huge: Vec<_> = trench.iter().filter(|c| c.r > 40.0 && c.h > 60.0).collect();
    assert!(huge.iter().any(|a| huge.iter().filter(|c| c.face == a.face && (c.at - a.at).truncate().length() < 150.0).count() >= 3), "a chasm: {}", huge.len());
    // full of water all the way up its drop, and warm enough to stay it
    for c in trench.iter().step_by(5) {
        let (x, y) = (c.at.x as i32, c.at.y as i32);
        let run = b.ground_water_col(c.face, x, y);
        assert!(run.iter().any(|r| r.0 <= (c.at.z as i64) * crate::liquid::U && r.2 > 0), "{c:?} {run:?}");
    }
    let (hall, deep) = floors();
    let up = |p: DVec3| p + phys::up(w, p) * 1.5;
    let (a, z) = (at(w, up(hall)).unwrap(), at(w, up(deep)).unwrap());
    assert!((10.0..25.0).contains(&a) && z > TITANIUM_M, "{a} m and {z} m");
    // a space suit holds in every hall
    let suit = ITEMS.get(ITEMS.named("space suit").unwrap()).and_then(|d| d.suit).unwrap();
    assert!(depth.iter().copied().fold(0.0, f64::max) > holds(suit.holds) && holds(suit.holds) >= 24.0);
}

fn glide(w: &World, r: &mut Drive, s: Stick, secs: f64) -> (f64, f64) {
    let dt = 1.0 / 60.0;
    (0..(secs / dt) as usize).fold((0.0, 0.0), |(d, h), _| {
        let (a, b) = step(w, r, s, dt);
        (d + a, f64::max(h, b))
    })
}

/// In the water it hangs still, goes ahead, turns, sinks and rises; the walls and the floor stop it; empty it comes up by itself.
#[test]
fn it_swims_and_the_rock_stops_it() {
    let (w, _) = &*EUROPA;
    let (_, deep) = floors();
    let mut r = put(w, deep, DVec3::X).expect("room on the trench's floor");
    let up = phys::up(w, r.pos);
    let from = r.pos;
    glide(w, &mut r, Stick::default(), 3.0);
    assert!(r.pos.distance(from) < 0.05, "it hangs");
    glide(w, &mut r, Stick { rise: 1.0, ..Default::default() }, 4.0);
    let rose = (r.pos - from).dot(up);
    assert!((7.0..LIFT * 4.0).contains(&rose), "{rose} m up");
    let fwd = r.fwd;
    glide(w, &mut r, Stick { left: 1.0, ..Default::default() }, 0.5);
    assert!((0.4..0.8).contains(&fwd.angle_between(r.fwd)), "{}", fwd.angle_between(r.fwd));
    let (drove, struck) = glide(w, &mut r, Stick { go: 1.0, ..Default::default() }, 40.0);
    assert!(drove > 5.0 && struck > 2.0, "{drove} m, {struck} m/s into the wall");
    assert_eq!(caught(w, r.pos, phys::up(w, r.pos)), 0, "never in the rock");
    glide(w, &mut r, Stick { rise: -1.0, ..Default::default() }, 30.0);
    assert_eq!(caught(w, r.pos, phys::up(w, r.pos)), 0);
    // (from where it was set down: under a ledge it would stay)
    let mut r = put(w, deep, DVec3::X).unwrap();
    glide(w, &mut r, Stick { empty: true, ..Default::default() }, 5.0);
    assert!((r.pos - from).dot(up) > 2.0, "an empty one comes up");
}

/// Out of the water it drags itself to a hole and falls down a shaft of three by three; the server lets no driver fly.
#[test]
fn it_goes_down_a_shaft_of_three_by_three() {
    let mut w = World::new(256, 64, 7);
    let feet = w.bodies[0].spawn_point();
    let at = w.block_at(feet + phys::up(&w, feet) * 26.5);
    let (stone, air) = (BLOCKS.id("stone"), crate::blocks::AIR);
    for x in -8..=8 {
        for y in -8i32..=8 {
            for z in -14..6 {
                let shaft = (x - 4i32).abs() < 2 && y.abs() < 2;
                w.set_block(Block { pos: at.pos + IVec3::new(x, y, z), ..at }, if z < 0 && !(shaft && z > -14) { stone } else { air });
            }
        }
    }
    let ahead = w.block_centre(Block { pos: at.pos + IVec3::X, ..at }) - w.block_centre(at);
    let mut r = put(&w, w.block_centre(at) , ahead).expect("room on the floor");
    glide(&w, &mut r, Stick::default(), 1.0);
    assert!(r.on, "it stands");
    let from = r.pos;
    let up = phys::up(&w, from);
    glide(&w, &mut r, Stick { go: 1.0, ..Default::default() }, 6.0);
    glide(&w, &mut r, Stick::default(), 3.0);
    assert!((from - r.pos).dot(up) > 11.0, "it fell {:.1} m", (from - r.pos).dot(up));
    assert!(clear(&w, from, from + ahead) && !clear(&w, from, from + up), "along, not up");
    // put down by the hole's edge it finds its way in only where there is room
    assert!(put(&w, w.block_centre(Block { pos: at.pos - IVec3::Z * 9, ..at }), ahead).is_none(), "none in the rock");
}

/// A hull gives way faster the deeper it is past what it holds, and comes back when it is up again; nacre goes everywhere.
#[test]
fn a_hull_gives_way_past_its_depth() {
    assert!(strain(39.0, STEEL_M) < 0.0);
    let secs = |d: f64| 1.0 / strain(d, STEEL_M);
    assert!((5.0..15.0).contains(&secs(44.0)) && secs(60.0) < 3.0, "{} s, {} s", secs(44.0), secs(60.0));
    let holds: Vec<f64> = KINDS.iter().filter_map(|k| k.hold).collect();
    assert!(holds == [STEEL_M, TITANIUM_M, NACRE_M]);
}

/// Places to stand and look at a hot vent, a pearl shell's hall and a trench, as `run=stand` arguments (seed 1, planet 6144).
#[test]
#[ignore = "prints places for pictures"]
fn ocean_views() {
    let (w, i) = &*EUROPA;
    let b = &w.bodies[*i];
    let mut said = [0; 2];
    for c in &b.caves {
        let kind = crate::caves::CAVES.kinds.get(c.kind as usize).map(|k| k.shape);
        let deep = match kind {
            Some(crate::caves::Shape::Under) => 0,
            Some(crate::caves::Shape::Abyss) => 1,
            _ => continue,
        };
        let (x, y) = ((c.at.x as i32).div_euclid(crate::world::CS), (c.at.y as i32).div_euclid(crate::world::CS));
        let Some(v) = crate::grotto::vent_of(w, *i, c.face, x, y) else { continue };
        let foot = w.block_centre(Block { body: *i as u16, face: c.face, pos: v });
        let up = phys::up(w, foot);
        let open = |p: DVec3| at(w, p).is_some() && !BLOCKS.solid(w.block(w.block_at(p)));
        for turn in (0..360).step_by(30) {
            // (as `stand_at` lays its yaw: from +y, or +z by the poles, to the left)
            let r = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
            let ahead = r.reject_from(up).normalize();
            let a = (turn as f64).to_radians();
            let fwd = ahead * a.cos() + up.cross(ahead) * a.sin();
            let eye = foot - fwd * 8.0 + up * 2.2;
            if said[deep] < 6 && (0..16).all(|k| open(eye + fwd * k as f64 * 0.5 + up * 0.2)) {
                said[deep] += 1;
                let d = (eye - b.centre).normalize();
                println!("{} body={i} at={:.6},{:.6},{:.6} eye={:.2} yaw={turn} # {:.0} m deep", ["hall", "trench"][deep], d.x, d.y, d.z, (eye - b.centre).length() - b.top(d), at(w, eye).unwrap());
                break;
            }
        }
    }
    // and the chasms: from over the second ledge towards the first dome past it, where the other domes lie from there
    let trench: Vec<_> = b.caves.iter().filter(|c| crate::caves::CAVES.kinds.get(c.kind as usize).is_some_and(|k| k.shape == crate::caves::Shape::Abyss)).collect();
    let flat = |a: &crate::world::Cave, c: &crate::world::Cave| (a.at - c.at).truncate().length();
    for a in trench.iter().filter(|c| c.h == 25.0 && (60.0..75.0).contains(&(b.sea_under().unwrap() - b.layer_r(c.at.z)))) {
        let mut near: Vec<_> = trench.iter().filter(|c| c.r > 40.0 && c.face == a.face && flat(a, c) < 400.0).collect();
        near.sort_by(|c, d| flat(a, c).total_cmp(&flat(a, d)));
        let Some(c) = near.first() else { continue };
        let place = |c: &crate::world::Cave| w.block_centre(Block { body: *i as u16, face: c.face, pos: IVec3::new(c.at.x as i32, c.at.y as i32, c.at.z as i32 + 2) });
        let eye = place(a);
        let up = phys::up(w, eye);
        let r = (if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y }).reject_from(up).normalize();
        let head = (place(c) - eye).reject_from(up).normalize();
        let d = (eye - b.centre).normalize();
        println!("chasm body={i} at={:.6},{:.6},{:.6} eye={:.2} yaw={:.1} # {:.0} m deep", d.x, d.y, d.z, (eye - b.centre).length() - b.top(d), head.dot(up.cross(r)).atan2(head.dot(r)).to_degrees(), at(w, eye).unwrap());
        for c in near.iter().take(9) {
            let p = place(c) - eye;
            let vent = crate::grotto::vent_of(w, *i, c.face, (c.at.x as i32).div_euclid(32), (c.at.y as i32).div_euclid(32));
            println!("    ahead {:.0} right {:.0} up {:.0}, r {:.0} high {:.0} vent {}", p.dot(head), p.dot(head.cross(up)), p.dot(up), c.r, c.h, vent.is_some());
        }
    }
}
