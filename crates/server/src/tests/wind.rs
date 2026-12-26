//! [draft] The windmill (`server::wind`, progression.md's Big power): blades built on a windmill bearing turn as one body in the wind
//! and drive a shaft line.
use super::*;

/// A windmill on dry land, noted as edits: a bearing 6 m up, a wooden shaft behind it into a crusher, and on its front a steel hub with
/// three arms of blades (`wind::SAMPLE`: one up, two down at about 30 degrees under the level as steps), or none (the bare hub); its axle along the grid's i or j, whichever is nearer a test's wind from the east
/// (`along`) or nearer square to it. The bearing's cell.
fn windmill(s: &mut Server, bladed: bool, along: bool) -> Block {
    windmill_with(s, along, 6, if bladed { &crate::wind::SAMPLE } else { &[] })
}

/// As `windmill`, its bearing `up` m over the ground and its blades at `blades` (across the axle, up) in front of the hub.
fn windmill_with(s: &mut Server, along: bool, up: i32, blades: &[(i32, i32)]) -> Block {
    let (_, under) = on_land(s);
    let at0 = Block { pos: under.pos + glam::IVec3::Z * up, ..under };
    let c = s.world.block_centre(at0);
    let east = s.wind_on(at0).0.try_normalize().unwrap_or(glam::DVec3::X);
    let i = (s.world.block_centre(Block { pos: at0.pos + glam::IVec3::X, ..at0 }) - c).normalize();
    let on_i = (east.dot(i).abs() > 0.7071) == along;
    let shaft = if on_i { "wooden shaft" } else { "wooden shaft 1" };
    let bearing = if on_i { "windmill bearing" } else { "windmill bearing 1" };
    let blade = if on_i { "windmill blade" } else { "windmill blade 1" };
    s.world.set_block(at0, BLOCKS.id(bearing));
    let at = frame(s, at0);
    let mut edits = vec![(at(0, 0, 0), BLOCKS.id(bearing)), (at(-1, 0, 0), BLOCKS.id(shaft)), (at(-2, 0, 0), BLOCKS.id("crusher")), (at(1, 0, 0), BLOCKS.id("steel"))];
    edits.extend(blades.iter().map(|&(y, z)| (at(1, y, z), BLOCKS.id(blade))));
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    at(0, 0, 0)
}

/// The cells round a bearing by (along its axle, across it, up).
fn frame(s: &Server, bearing: Block) -> impl Fn(i32, i32, i32) -> Block {
    let on_i = BLOCKS.get(s.world.block(bearing)).unwrap().turn == 0;
    move |x, y, z| Block { pos: bearing.pos + if on_i { glam::IVec3::new(x, y, z) } else { glam::IVec3::new(y, x, z) }, ..bearing }
}

/// How many of block `m` (either way turned) stand within 13 m of the bearing.
fn count(s: &Server, bearing: Block, m: &str) -> usize {
    count_in(s, frame(s, bearing), m)
}

/// How many of block `m` stand within 13 m of the cell `at` frames.
fn count_in(s: &Server, at: impl Fn(i32, i32, i32) -> Block, m: &str) -> usize {
    let up = |b: u16| BLOCKS.get(b).map_or(b, |d| d.upright());
    let mut n = 0;
    for x in -3..6 {
        for y in -13..14 {
            for z in -13..14 {
                n += (up(s.world.block(at(x, y, z))) == BLOCKS.id(m)) as usize;
            }
        }
    }
    n
}

fn blow(s: &mut Server, wind: f32) {
    s.force = Some(engine::weather::Force { wind, ..engine::weather::Force::named("clear").unwrap().unwrap() });
}

/// Used, the blades turn the shaft in an 8 m/s wind; 30 m/s furls them; used again, they stop and rejoin the grid.
#[test]
fn a_windmill_turns_its_shaft_in_the_wind_and_settles_back_when_stopped() {
    let (mut s, l) = server_with(1);
    blow(&mut s, 8.0);
    let bearing = windmill(&mut s, true, true);
    let ax = if BLOCKS.get(s.world.block(bearing)).unwrap().turn == 0 { glam::IVec3::X } else { glam::IVec3::Y };
    let front = Block { pos: bearing.pos + ax, ..bearing };
    let why = |s: &Server| s.stands_still(bearing).map(|w| w.0);
    assert_eq!(why(&s), Some(engine::factory::Why::NoRotor));
    s.use_bearing(0, bearing, &mut Vec::new());
    assert!(drain(&l[0]).iter().any(|m| m.told().is_some_and(|c| c.starts_with("The windmill turns. 16 blades"))));
    assert_eq!(why(&s), None);
    assert_eq!(s.world.block(front), AIR, "its hub is in the body");
    let id = s.mills[0].body;
    let rot0 = s.world.rigid.get(id).unwrap().rot;
    wait(&mut s, 5.0);
    let w = s.shaft_speed(bearing);
    let turned = s.world.rigid.get(id).unwrap().rot.angle_between(rot0);
    println!("8 m/s along it: shaft {w:.2} rad/s, the body turned {turned:.2} rad");
    assert!(w > 0.1 && turned > 0.1, "{w} {turned}");
    assert!(s.world.turning.get(&bearing).is_some_and(|l| *l > 0), "told turning");
    blow(&mut s, 2.0);
    wait(&mut s, 2.0);
    assert_eq!(why(&s), Some(engine::factory::Why::Calm));
    blow(&mut s, 30.0);
    wait(&mut s, 2.0);
    assert_eq!(why(&s), Some(engine::factory::Why::Furled));
    let w = s.shaft_speed(bearing);
    wait(&mut s, 10.0);
    // (furled it gives nothing, and its line runs down against its friction, slowly: the rotor is heavy)
    assert!(matches!(s.mill_now(key(bearing)), engine::shaft::Now::Wind { torque, .. } if torque == 0.0) && s.shaft_speed(bearing) < w, "furled in a storm: {}", s.shaft_speed(bearing));
    let mut changed = Vec::new();
    s.use_bearing(0, bearing, &mut changed);
    assert!(s.mills.is_empty() && s.world.rigid.get(id).is_none());
    assert_eq!(changed.iter().filter(|c| crate::wind::is_blade(c.1)).count(), 16, "every blade back on the grid");
    assert_eq!(s.world.block(front), BLOCKS.id("steel"), "its hub back where it was");
}

/// A bearing with no blades turns nothing: nothing on it, or a bare steel hub, is refused and its line stands.
#[test]
fn a_bearing_with_no_blades_gives_nothing() {
    let (mut s, _l) = server_with(1);
    let (_, under) = on_land(&s);
    let lone = Block { pos: under.pos + glam::IVec3::new(0, 4, 6), ..under };
    s.world.set_block(lone, BLOCKS.id("windmill bearing"));
    s.note_shafts(&[(lone, BLOCKS.id("windmill bearing"))]);
    assert!(s.start_mill(lone, &mut Vec::new()).is_err());
    blow(&mut s, 10.0);
    let bearing = windmill(&mut s, false, true);
    assert!(s.start_mill(bearing, &mut Vec::new()).is_err());
    wait(&mut s, 3.0);
    assert_eq!(s.shaft_speed(bearing), 0.0);
}

/// Side on to the wind it stands, square to it it turns: the bearing does not face the wind.
#[test]
fn a_windmill_side_on_to_the_wind_turns_slower_or_not_at_all() {
    let speed = |along: bool| {
        let (mut s, _l) = server_with(1);
        blow(&mut s, 8.0);
        let bearing = windmill(&mut s, true, along);
        s.start_mill(bearing, &mut Vec::new()).unwrap();
        let cos = s.mills[0].wind.1;
        wait(&mut s, 5.0);
        (cos, s.shaft_speed(bearing))
    };
    let (a, b) = (speed(true), speed(false));
    println!("along: cos {:.2}, {:.2} rad/s; across: cos {:.2}, {:.2} rad/s", a.0, a.1, b.0, b.1);
    assert!(a.0.abs() > b.0.abs() && a.1 > b.1, "{a:?} {b:?}");
}

/// A turning windmill is saved as its body: loaded, it is found again by its bearing and turns on; stopped, its blades come back.
#[test]
fn a_turning_windmill_is_saved_and_turns_on_after_a_load() {
    let (mut s, _l) = server_with(1);
    blow(&mut s, 8.0);
    let bearing = windmill(&mut s, true, true);
    s.start_mill(bearing, &mut Vec::new()).unwrap();
    wait(&mut s, 3.0);
    let body = s.mills[0].body;
    let (_tx, rx) = channel();
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), rx);
    back.force = s.force;
    let rot = back.world.rigid.get(body).expect("its body is in the save").rot;
    wait(&mut back, 3.0);
    assert_eq!((back.mills.len(), back.mills[0].body, back.mills[0].bearing, back.mills[0].blades), (1, body, bearing, 16), "found again");
    assert!(back.world.rigid.get(body).unwrap().rot.angle_between(rot) > 0.01 && back.shaft_speed(bearing) > 0.1, "turning on");
    let mut changed = Vec::new();
    assert_eq!(back.stop_mill(0, &mut changed), 0);
    assert_eq!(changed.iter().filter(|c| crate::wind::is_blade(c.1)).count(), 16);
}

/// `/windmill` builds a modern turbine ahead of the player, two straight blades on a tall tower, and sets it turning.
#[test]
fn the_sample_windmill_is_built_ahead_and_turns() {
    let (mut s, _l) = server_with(1);
    blow(&mut s, 10.0);
    let (_, plan) = s.demo_plan(0);
    let said = s.order(0, "windmill", &mut Vec::new());
    println!("{said}");
    // (built from general blocks: a white steel tower, an iron ladder up it, climbable)
    let up = |m: u16| BLOCKS.get(m).map_or(m, |d| d.upright());
    let (tower, ladder) = (plan.iter().filter(|p| p.1 == BLOCKS.id("white steel")).count(), plan.iter().filter(|p| up(p.1) == BLOCKS.id("iron ladder")).count());
    assert!(tower > 5 && ladder >= tower, "{tower} {ladder}");
    assert!(plan.iter().filter(|p| p.1 == BLOCKS.id("white steel") || up(p.1) == BLOCKS.id("iron ladder")).all(|(b, m)| s.world.block(*b) == *m), "standing");
    assert!(plan.iter().filter(|p| up(p.1) == BLOCKS.id("iron ladder")).all(|p| BLOCKS.get(p.1).unwrap().climb));
    assert!(said.starts_with("a wind turbine 14 m ahead: 18 blades sweep 19.0 m across") && s.mills.len() == 1, "{said}");
}

/// Only blades and what joins them, up to 3 deep in front of the bearing, turn; towers and walls stay (review).
#[test]
fn a_windmill_takes_neither_its_tower_nor_a_wall_behind_its_blades() {
    let (mut s, _l) = server_with(1);
    blow(&mut s, 8.0);
    let bearing = windmill(&mut s, true, true);
    let at = frame(&s, bearing);
    for z in 1..7 {
        s.world.set_block(at(0, 0, -z), BLOCKS.id("oak log"));
        s.world.set_block(at(1, 0, -z), BLOCKS.id("oak log"));
    }
    for y in -5..6 {
        for z in -3..6 {
            s.world.set_block(at(2, y, z), BLOCKS.id("planks"));
        }
    }
    let (logs, planks) = (count(&s, bearing, "oak log"), count(&s, bearing, "planks"));
    let m = s.start_mill(bearing, &mut Vec::new()).unwrap();
    let body = s.world.rigid.get(m.body).unwrap();
    assert_eq!((m.blades, body.cells.iter().filter(|c| **c != AIR).count()), (16, 17), "the blades and their hub");
    assert_eq!((count(&s, bearing, "oak log"), count(&s, bearing, "planks")), (logs, planks), "the tower and the wall stay");
}

/// A block put in the disc while it turns takes a blade's place when it stops: the blade goes into the nearest free cell, nothing is lost.
#[test]
fn a_windmill_stopped_with_its_place_taken_loses_nothing() {
    let (mut s, _l) = server_with(1);
    blow(&mut s, 8.0);
    let bearing = windmill(&mut s, true, true);
    s.start_mill(bearing, &mut Vec::new()).unwrap();
    wait(&mut s, 2.0);
    let at = frame(&s, bearing);
    // (wherever its nearest quarter turn takes the blade 2 up, one of these is its place)
    let taken = [at(1, 0, 2), at(1, 2, 0), at(1, 0, -2), at(1, -2, 0)];
    for b in taken {
        s.world.set_block(b, BLOCKS.id("granite"));
    }
    s.stop_mill(0, &mut Vec::new());
    assert!(taken.iter().all(|b| s.world.block(*b) == BLOCKS.id("granite")));
    assert_eq!((count(&s, bearing, "windmill blade"), count(&s, bearing, "steel")), (16, 1), "every blade and the hub");
}

/// A big rotor (four arms of 11 blades, 23 m across) in a 12 m/s wind spins up to no more than its runaway speed, 7 v / R, and its power
/// in any tick is no more than the wind's ½ ρ A v³ Cp (the review: a light line took one tick to 62 rad/s and gave 370 kW of 215).
#[test]
fn a_big_rotor_never_runs_past_its_top_speed_or_takes_more_than_the_wind_holds() {
    let (mut s, _l) = server_with(1);
    blow(&mut s, 12.0);
    let arms: Vec<(i32, i32)> = (1..12).flat_map(|k| [(0, k), (0, -k), (k, 0), (-k, 0)]).collect();
    let bearing = windmill_with(&mut s, true, 14, &arms);
    let m = s.start_mill(bearing, &mut Vec::new()).unwrap();
    assert!(m.radius > 11.0 && m.blades == 44, "{} {}", m.radius, m.blades);
    let (mut top, mut most) = (0.0f64, 0.0f64);
    let mut put = s.shaft_ledger().put;
    for _ in 0..(60.0 * TICK_HZ) as usize {
        s.tick();
        let (v, cos, rho) = s.mills[0].wind;
        let p = crate::wind::power(v, cos, rho, s.mills[0].radius, s.mills[0].blades);
        let run = crate::wind::TIP * v * cos.abs().min(1.0) / s.mills[0].radius;
        let now = s.shaft_ledger().put;
        let w = s.shaft_speed(bearing);
        top = top.max(w / run);
        most = most.max((now - put) / s.dt / p);
        put = now;
    }
    println!("R {:.1} m: top {top:.3} of its runaway, at most {most:.3} of the wind's power", m.radius);
    assert!(top > 0.3 && top <= 1.0, "top {top}");
    assert!(most <= 1.0 + 1e-9, "power {most}");
}

/// A turning rotor whose bearing is gone after a load is no one's: it falls as debris and settles back into blocks, every blade.
#[test]
fn a_rotor_no_bearing_claims_after_a_load_settles_back_into_blocks() {
    let (mut s, _l) = server_with(1);
    blow(&mut s, 8.0);
    let bearing = windmill(&mut s, true, true);
    s.start_mill(bearing, &mut Vec::new()).unwrap();
    wait(&mut s, 1.0);
    let body = s.mills[0].body;
    let (_tx, rx) = channel();
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), rx);
    let r = back.world.rigid.get(body).unwrap();
    assert_eq!((r.w, r.v), (glam::DVec3::ZERO, glam::DVec3::ZERO), "saved at rest: it falls, not flung (the review)");
    back.world.set_block(bearing, AIR);
    wait(&mut back, 20.0);
    assert!(back.mills.is_empty() && back.world.rigid.get(body).is_none(), "settled");
    assert_eq!(count_in(&back, frame(&s, bearing), "windmill blade"), 16);
}

/// A bearing standing in another rotor's empty cell does not take that rotor after a load: only its own bearing claims it (the review).
#[test]
fn a_rotor_is_claimed_only_by_its_own_bearing() {
    let (mut s, _l) = server_with(1);
    blow(&mut s, 8.0);
    let bearing = windmill(&mut s, true, true);
    let at = frame(&s, bearing);
    // two blades behind the top arm's first, one layer deeper, and a second bearing in the empty cell in front of them
    let (blade, other) = (s.world.block(at(1, 0, 1)), s.world.block(bearing));
    let edits = [(at(2, 0, 1), blade), (at(2, 1, 1), blade), (at(1, 1, 1), other)];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    s.start_mill(bearing, &mut Vec::new()).unwrap();
    let (_tx, rx) = channel();
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), rx);
    back.world.set_block(bearing, AIR);
    wait(&mut back, 0.1);
    assert!(back.mills.is_empty(), "taken by the other bearing: {:?}", back.mills.first().map(|m| m.bearing));
}

/// `/windmill` never builds over what stands in its place: it says so and leaves it.
#[test]
fn the_sample_windmill_is_refused_where_its_place_is_taken() {
    let (mut s, _l) = server_with(1);
    let (_, put) = s.demo_plan(0);
    let blade = put.last().unwrap().0;
    s.world.set_block(blade, BLOCKS.id("granite"));
    let said = s.order(0, "windmill", &mut Vec::new());
    assert!(said.starts_with("no room") && s.mills.is_empty() && s.world.block(blade) == BLOCKS.id("granite"), "{said}");
}
