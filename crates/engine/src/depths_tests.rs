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
    let (f, x, y) = b.locate(b.broken_ice()[0]);
    let hall = w.block_centre(Block { body: *i as u16, face: f as u8, pos: IVec3::new(x as i32, y as i32, b.col_caves(f as u8, x as i32, y as i32)[0].0) });
    let deep = b.caves.iter().filter(|c| kind(c) == "ice sea chasm").min_by(|a, b| a.at.z.total_cmp(&b.at.z)).expect("a trench");
    (hall, place(deep))
}

/// Trenches lead down out of the halls in the new worlds: deeper than a steel hull holds and than a titanium one, all one water with the sea.
#[test]
fn the_trenches_go_down_past_every_hull_but_nacre() {
    let (w, i) = &*EUROPA;
    let b = &w.bodies[*i];
    let kind = |c: &crate::world::Cave| crate::caves::CAVES.kinds.get(c.kind as usize).map_or("", |k| k.name.as_str());
    let trench: Vec<_> = b.caves.iter().filter(|c| kind(c) == "ice sea chasm").collect();
    let level = b.sea_under().unwrap();
    let depth: Vec<f64> = trench.iter().map(|c| level - b.layer_r(c.at.z - 1.0)).collect();
    let deepest = depth.iter().copied().fold(0.0, f64::max);
    let past = |m: f64| depth.iter().filter(|d| **d > m).count();
    eprintln!("Europa: {} domes of trench, {} past 40 m, {} past 80 m, the deepest {deepest:.0} m", trench.len(), past(STEEL_M), past(TITANIUM_M));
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
    assert!((10.0..28.0).contains(&a) && z > TITANIUM_M, "{a} m and {z} m");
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
    let strain = |depth: f64| Press { depth, hold: STEEL_M, creaks: STEEL_M * CREAKS, gives: STEEL_M, gas: None }.strain();
    assert!(strain(39.0) < 0.0);
    let secs = |d: f64| 1.0 / strain(d);
    assert!((5.0..15.0).contains(&secs(44.0)) && secs(60.0) < 3.0, "{} s, {} s", secs(44.0), secs(60.0));
    let holds: Vec<f64> = KINDS.iter().filter_map(|k| k.hold).collect();
    assert!(holds == [STEEL_M, TITANIUM_M, NACRE_M, IRIDIUM_M, MAGNET_M, DIAMOND_M] && NACRE_M > 1000.0);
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

/// A world whose gas planets have their layers, without a map, and gas planet `name`'s place in it.
fn giant(name: &str) -> (World, usize) {
    let rows = crate::bodies::of(GENERATION);
    let at = rows.iter().position(|r| r.name == name).unwrap();
    let list = (0..rows.len()).map(|i| (crate::bodies::columns(i, 6144), None)).collect();
    (World::of(rows, list, 1, 0.0, GENERATION), at)
}

fn under(w: &World, i: usize, depth: f64) -> DVec3 {
    let b = &w.bodies[i];
    b.centre + DVec3::new(0.8, 0.5, 0.3).normalize() * (b.radius - depth)
}

/// Each hull ends where a layer of the gas planets begins, and the last one nowhere.
#[test]
fn each_hull_opens_a_layer_of_the_gas_planets() {
    for name in ["Jupiter", "Saturn", "Uranus", "Neptune"] {
        let (w, i) = giant(name);
        let deep = w.rows[i].deep.as_ref().unwrap();
        let to = |hold: f64| press(&w, under(&w, i, 2000.0), hold).unwrap().hold;
        let [nacre, iridium, magnet, diamond] = [NACRE_M, IRIDIUM_M, MAGNET_M, DIAMOND_M].map(to);
        let l = &deep.layer;
        eprintln!("{name}: nacre {nacre:.0} m, iridium {iridium:.0}, magnet {magnet:.0}, bed {}", deep.bed.as_ref().unwrap().at);
        assert!(to(TITANIUM_M) < nacre - 500.0 && nacre > l[0].from - l[0].ease && nacre <= l[0].from + 1.0, "{name}: nacre to the first glow");
        assert!(iridium > l[0].from + 0.2 * (l[1].from - l[0].from) && iridium <= l[1].from, "{name}: iridium into the seas");
        assert!(magnet > l[1].from + 300.0 && l.get(2).is_none_or(|m| magnet < m.from + 400.0) && magnet < deep.bed.as_ref().unwrap().at, "{name}: the magnets through the rain");
        assert!(diamond.is_infinite());
        // the gauge and the air agree
        let p = press(&w, under(&w, i, iridium + 100.0), IRIDIUM_M).unwrap();
        assert!((p.depth - iridium - 100.0).abs() < 1.0 && p.strain() > 0.0 && press(&w, under(&w, i, iridium - 100.0), IRIDIUM_M).unwrap().strain() < 0.0);
    }
}

/// It goes with the air that carries it round the planet, sinks to the bed in minutes, stands there as that turns, climbs again to the clouds and no higher, and
/// with an empty battery too.
#[test]
fn a_craft_swims_down_a_gas_planet_and_up_again() {
    let (mut w, i) = giant("Uranus");
    let dt = 1.0 / 20.0;
    let from = under(&w, i, 200.0);
    let mut r = Drive { vel: carried(&w, from), ..Drive::at(&w, from, DVec3::Z) };
    let mut fly_for = |r: &mut Drive, s: Stick, secs: f64| {
        let mut paid = 0.0;
        for _ in 0..(secs / dt) as usize {
            w.time += dt;
            paid += fly(&w, r, s, dt).0;
        }
        paid
    };
    let depth = |r: &Drive| w_depth(r, i);
    let (a, paid) = (r.pos, fly_for(&mut r, Stick::default(), 20.0));
    assert!(paid == 0.0 && (r.pos - a).length() > 1000.0 && (depth(&r) - 200.0).abs() < 60.0, "it hangs in the wind: {} m, {} deep", (r.pos - a).length(), depth(&r));
    let paid = fly_for(&mut r, Stick { rise: -1.0, ..Default::default() }, 200.0);
    assert!(r.on && (depth(&r) - 5800.0).abs() < 1.0 && (5000.0..6500.0).contains(&paid), "{} m down, {paid} m paid", depth(&r));
    let there = r.pos;
    fly_for(&mut r, Stick::default(), 5.0);
    assert!(r.on && (r.pos - there).length() > 100.0, "the bed takes it along");
    fly_for(&mut r, Stick { go: 1.0, rise: 1.0, ..Default::default() }, 4.0);
    assert!(!r.on);
    fly_for(&mut r, Stick { empty: true, ..Default::default() }, 420.0);
    assert!((-GAS_TOP - 20.0..=-GAS_TOP + 60.0).contains(&depth(&r)), "up by itself, over the clouds and no higher: {}", depth(&r));
}

fn w_depth(r: &Drive, i: usize) -> f64 {
    let (w, _) = giant("Uranus");
    w.bodies[i].radius - (r.pos - w.bodies[i].centre).length()
}

/// Every column of the moon asked on a net: how deep the sea's floor lies and how thick the ice over it is. One sea under all of it, shallow under
/// the broken ground, out of a steel hull's reach nearly everywhere else, and no way into it from above but through the ice.
#[test]
fn one_sea_lies_under_all_of_the_ice() {
    let (w, i) = &*EUROPA;
    let b = &w.bodies[*i];
    let level = b.sea_under().unwrap();
    let (n, mut wet, mut ice, mut shallow, mut deep) = (30_000, 0, Vec::new(), Vec::new(), Vec::new());
    for k in 0..n {
        let d = crate::world::fibonacci(k, n);
        let (f, x, y) = b.locate(d);
        let (x, y) = (x as i32, y as i32);
        let run = b.ground_water_col(f as u8, x, y);
        let Some(sea) = run.iter().rev().find(|r| r.2 > 0) else { continue };
        wet += 1;
        let roof = b.layer_r(sea.1 as f64 / crate::liquid::U as f64);
        ice.push(b.col_height(f as u8, x, y) - roof);
        let kind = b.biome_at(f, x as f64 + 0.5, y as f64 + 0.5, d);
        let floor = level - b.layer_r(sea.0 as f64 / crate::liquid::U as f64);
        (if kind == Some(crate::bake::europa::CHAOS) { &mut shallow } else { &mut deep }).push(floor);
    }
    for v in [&mut ice, &mut shallow, &mut deep] {
        v.sort_by(f64::total_cmp);
    }
    let part = |v: &[f64], k: f64| v[((v.len() - 1) as f64 * k) as usize];
    let five = |v: &[f64]| [0.0, 0.1, 0.5, 0.9, 1.0].map(|k| part(v, k).round());
    eprintln!("sea under {:.1} % of it; ice {:?} m; floor under broken ground {:?} m, elsewhere {:?} m", 100.0 * wet as f64 / n as f64, five(&ice), five(&shallow), five(&deep));
    assert!(wet == n, "{wet} of {n}");
    assert!(ice[0] >= 5.0 && part(&ice, 0.5) < 25.0, "a roof that holds and a borer gets through");
    assert!(part(&shallow, 0.5) < 32.0 && part(&deep, 0.5) > STEEL_M && part(&deep, 0.8) < TITANIUM_M);
}

/// Along a line across the seams of the cube the floor and the roof run on, and a chunk at a seam has no wall in its padding.
#[test]
fn the_sea_runs_on_over_the_seams() {
    let (w, i) = &*EUROPA;
    let b = &w.bodies[*i];
    let mut most = 0;
    for f in 0..6u8 {
        for k in (3..b.n - 3).step_by(5) {
            for ([x, y], [u, v]) in [([0, k], [-1, k]), ([b.n - 1, k], [b.n, k]), ([k, 0], [k, -1]), ([k, b.n - 1], [k, b.n])] {
                let (here, past) = (b.col_caves(f, x, y), b.col_caves(f, u, v));
                assert!(!past.is_empty(), "a wall at the seam of face {f} by ({x}, {y})");
                most = most.max((here[0].0 - past[0].0).abs());
            }
        }
    }
    // (a chasm is cut off at the seam, as every cave is: its domes keep clear of them)
    assert!(most <= 12, "a step of {most} m at a seam");
}

/// Broken ground is found all round the moon, each place with little ice over the sea and a floor a space suit reaches.
#[test]
fn the_broken_ice_shows_the_way_in() {
    let (w, i) = &*EUROPA;
    let b = &w.bodies[*i];
    let t = std::time::Instant::now();
    let places = b.broken_ice();
    eprintln!("{} places on broken ice in {:.2} s", places.len(), t.elapsed().as_secs_f64());
    assert!(places.len() >= 12);
    for d in places {
        let floor = b.sea_floor(*d).unwrap();
        assert!((15.0..STEEL_M).contains(&floor), "{floor} m at {d}");
    }
    // from anywhere on it one is within a walk or a short hop
    let far = (0..500).map(|k| crate::world::fibonacci(k, 500)).map(|d| places.iter().map(|p| p.dot(d).clamp(-1.0, 1.0).acos() * b.radius).fold(f64::MAX, f64::min)).fold(0.0, f64::max);
    assert!(far < 1500.0, "{far} m to the nearest");
    eprintln!("the farthest from one: {far:.0} m of a moon {:.0} m round", b.radius * std::f64::consts::TAU);
    assert!(w.bodies.iter().enumerate().all(|(k, b)| k == *i || b.broken_ice().is_empty()));
}

/// What the sea costs to work out: a footprint, and the places on thin ice of a full-size moon.
#[test]
#[ignore = "a measurement: --profile play"]
fn the_cost_of_the_sea() {
    let rows = crate::bodies::of(GENERATION);
    let at = rows.iter().position(|r| r.name == "Europa").unwrap();
    let list = rows.iter().enumerate().map(|(i, r)| { let n = crate::bodies::columns(i, 12288); (n, r.bake.as_ref().filter(|_| i == at).map(|b| b.get(1, n))) }).collect();
    let w = World::of(rows, list, 1, 0.0, GENERATION);
    let b = &w.bodies[at];
    let t = std::time::Instant::now();
    let places = b.broken_ice().len();
    eprintln!("{places} places on thin ice of {} columns a face in {:.0} ms", b.n, t.elapsed().as_secs_f64() * 1e3);
    let side = b.n / crate::world::CS;
    let feet: Vec<_> = (0..400).map(|k| (k % 6, k * 37 % side, k * 91 % side)).collect();
    let (mut spans, t) = (0, std::time::Instant::now());
    for &(f, x, y) in &feet {
        spans += b.col_caves(f as u8, x * crate::world::CS, y * crate::world::CS).len();
    }
    eprintln!("a footprint {:.0} us, {spans} spans in {} of them", t.elapsed().as_secs_f64() * 1e6 / feet.len() as f64, feet.len());
}

/// Where the sea is nearest in a world of `SEED`, `PLANET` and `GEN`, as the game tells a place (F3's "Where"), with a stand's `at=`.
#[test]
#[ignore = "prints where to go"]
fn sea_places() {
    let get = |k: &str, d: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (seed, first, gen) = (get("SEED", 1), get("PLANET", 12288), get("GEN", GENERATION as i32) as u8);
    let rows = crate::bodies::of(gen);
    let at = rows.iter().position(|r| r.name == "Europa").unwrap();
    let list = rows.iter().enumerate().map(|(i, r)| { let n = crate::bodies::columns(i, first); (n, r.bake.as_ref().filter(|_| i == at).map(|b| b.get(seed, n))) }).collect();
    let w = World::of(rows, list, seed, 0.0, gen);
    let b = &w.bodies[at];
    for d in b.broken_ice() {
        let (lat, lon) = (d.z.asin().to_degrees(), (d.y.atan2(d.x).to_degrees() + 360.0).rem_euclid(360.0) - 180.0);
        println!("{:.1} {} {:.1} {}  body={at} at={:.6},{:.6},{:.6}  floor {:.0} m", lat.abs(), if lat < 0.0 { "S" } else { "N" }, lon.abs(), if lon < 0.0 { "W" } else { "E" }, d.x, d.y, d.z, b.sea_floor(*d).unwrap_or(0.0));
    }
}
