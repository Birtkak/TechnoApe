//! [draft] The windmill (`server::wind`, progression.md's Big power): blades built on a windmill bearing turn as one body in the wind
//! and drive a shaft line.
use super::*;

/// A windmill on dry land, noted as edits: a bearing 6 m up, a wooden shaft behind it into a crusher, and on its front a steel hub with
/// three arms of blades (`wind::SAMPLE`: one up, two down at about 30 degrees under the level as steps), or none (the bare hub); its axle along the grid's i or j, whichever is nearer a test's wind from the east
/// (`along`) or nearer square to it. The bearing's cell.
fn windmill(s: &mut Server, bladed: bool, along: bool) -> Block {
    let (_, under) = on_land(s);
    let at0 = Block { pos: under.pos + glam::IVec3::Z * 6, ..under };
    let c = s.world.block_centre(at0);
    let east = s.wind_on(at0).0.try_normalize().unwrap_or(glam::DVec3::X);
    let i = (s.world.block_centre(Block { pos: at0.pos + glam::IVec3::X, ..at0 }) - c).normalize();
    let on_i = (east.dot(i).abs() > 0.7071) == along;
    // (x along the axle, y across it, z up)
    let at = |x: i32, y: i32, z: i32| Block { pos: at0.pos + if on_i { glam::IVec3::new(x, y, z) } else { glam::IVec3::new(y, x, z) }, ..at0 };
    let shaft = if on_i { "wooden shaft" } else { "wooden shaft 1" };
    let bearing = if on_i { "windmill bearing" } else { "windmill bearing 1" };
    let blade = if on_i { "windmill blade" } else { "windmill blade 1" };
    let mut edits = vec![(at(0, 0, 0), BLOCKS.id(bearing)), (at(-1, 0, 0), BLOCKS.id(shaft)), (at(-2, 0, 0), BLOCKS.id("crusher")), (at(1, 0, 0), BLOCKS.id("steel"))];
    if bladed {
        edits.extend(crate::wind::SAMPLE.iter().map(|&(y, z)| (at(1, y, z), BLOCKS.id(blade))));
    }
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    at(0, 0, 0)
}

fn blow(s: &mut Server, wind: f32) {
    s.force = Some(engine::weather::Force { wind, ..engine::weather::Force::named("clear").unwrap().unwrap() });
}

/// Used, the bearing's blades become one body that turns its shaft line in an 8 m/s wind along its axle; a 30 m/s storm furls it; used
/// again it stops and its blocks stand on the grid again, every one.
#[test]
fn a_windmill_turns_its_shaft_in_the_wind_and_settles_back_when_stopped() {
    let (mut s, l) = server_with(1);
    blow(&mut s, 8.0);
    let bearing = windmill(&mut s, true, true);
    let ax = if BLOCKS.get(s.world.block(bearing)).unwrap().turn == 0 { glam::IVec3::X } else { glam::IVec3::Y };
    let front = Block { pos: bearing.pos + ax, ..bearing };
    s.use_bearing(0, bearing, &mut Vec::new());
    assert!(drain(&l[0]).iter().any(|m| matches!(m, ToClient::Chat(c) if c.starts_with("the windmill turns: 16 blades"))));
    assert_eq!(s.world.block(front), AIR, "its hub is in the body");
    let id = s.mills[0].body;
    let rot0 = s.world.rigid.get(id).unwrap().rot;
    wait(&mut s, 5.0);
    let w = s.shaft_speed(bearing);
    let turned = s.world.rigid.get(id).unwrap().rot.angle_between(rot0);
    println!("8 m/s along it: shaft {w:.2} rad/s, the body turned {turned:.2} rad");
    assert!(w > 0.1 && turned > 0.1, "{w} {turned}");
    assert!(s.world.turning.get(&bearing).is_some_and(|l| *l > 0), "told turning");
    blow(&mut s, 30.0);
    wait(&mut s, 20.0);
    // (furled it gives nothing, and its line runs down against its friction)
    assert!(s.mill_steam(key(bearing)) == 0.0 && s.shaft_speed(bearing) < w, "furled in a storm: {}", s.shaft_speed(bearing));
    let mut changed = Vec::new();
    s.use_bearing(0, bearing, &mut changed);
    assert!(s.mills.is_empty() && s.world.rigid.get(id).is_none());
    assert_eq!(changed.iter().filter(|c| crate::wind::is_blade(c.1)).count(), 16, "every blade back on the grid");
    assert_eq!(s.world.block(front), BLOCKS.id("steel"), "its hub back where it was");
}

/// A bearing with no blades turns nothing: nothing on it is refused, and a bare steel hub gives no torque.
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
    s.start_mill(bearing, &mut Vec::new()).unwrap();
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

/// `/windmill` builds the sample ahead of the player and sets it turning.
#[test]
fn the_sample_windmill_is_built_ahead_and_turns() {
    let (mut s, _l) = server_with(1);
    blow(&mut s, 10.0);
    let said = s.order(0, "windmill", &mut Vec::new());
    println!("{said}");
    assert!(said.starts_with("a windmill 8 m ahead: 16 blades") && s.mills.len() == 1, "{said}");
}
