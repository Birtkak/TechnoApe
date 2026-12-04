//! Electricity in the world (research features 7 and 8): a panel, an electric flywheel and a lamp put down as one
//! network.
use super::*;
use engine::power::to_sun;

/// A tracker in the sun over an electric flywheel over a lamp, on body 0's sunward land (water over a panel takes the
/// sun: the point under the sun may be sea), noted as edits.
fn panel_wheel_lamp(s: &mut Server) -> (Block, Block, Block, glam::DVec3) {
    let sun = to_sun(&s.world, 0);
    let body = &s.world.bodies[0];
    let sea = body.layer_r(body.sea.unwrap());
    let land = (0..4000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 4000.0;
            let t = k as f64 * 2.4;
            glam::DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .filter(|d| d.dot(sun) > 0.9 && body.height(*d) > sea + 2.0)
        .max_by(|a, b| a.dot(sun).total_cmp(&b.dot(sun)))
        .expect("land under the sun");
    let panel = s.world.air_over_ground(0, land);
    let down = |b: Block, k: i32| Block { pos: b.pos - glam::IVec3::Z * k, ..b };
    let (wheel, lamp) = (down(panel, 1), down(panel, 2));
    let edits = [(panel, BLOCKS.id("solar tracker")), (wheel, BLOCKS.id("electric flywheel")), (lamp, BLOCKS.id("electric lamp"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    (panel, wheel, lamp, sun)
}

/// A tracker under the sun charges the flywheel under it and lights the lamp under that; roofed over (its night),
/// the flywheel keeps the lamp lit and runs down by the lamp's 60 W; the charge API takes from it; the ledger holds.
#[test]
fn a_panel_charges_a_flywheel_that_keeps_a_lamp_lit_in_the_dark() {
    let (mut s, _l) = server_with(0);
    let (panel, wheel, lamp, sun) = panel_wheel_lamp(&mut s);
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(lamp), BLOCKS.id("electric lamp lit"), "lit by day");
    let day = s.stored_energy();
    assert!(day > 0.0, "the flywheel charged");
    // a roof between the panel and the sun: the lamp runs on the flywheel (the panel looks again within a second)
    let roof = s.world.block_at(s.world.block_centre(panel) + sun * 3.0);
    s.world.set_block(roof, BLOCKS.id("stone"));
    wait(&mut s, 1.0);
    let (day, t0, used0) = (s.stored_energy(), s.world.time, s.power_ledger().used);
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(lamp), BLOCKS.id("electric lamp lit"), "lit by the flywheel");
    let (dark, used) = (s.stored_energy(), s.power_ledger().used - used0);
    assert!(dark < day && (day - dark - used).abs() < 1e-6 && used > 0.0 && used <= 60.0 * (s.world.time - t0 + 1.0), "{day} -> {dark} J, {used} J used");
    // the charge API (a suit later): what the store holds, at most its 10 kW for a second
    let held = s.stored_energy();
    assert!(held > 10.0 && held < 1000.0, "{held}");
    let (a, b) = (s.draw_power(wheel, 10.0), s.draw_power(wheel, 1000.0));
    assert!((a - 10.0).abs() < 1e-9 && (b - (held - 10.0)).abs() < 1e-6 && s.stored_energy().abs() < 1e-6, "{a} {b} {}", s.stored_energy());
    assert_eq!(s.draw_power(Block { pos: panel.pos + glam::IVec3::Z * 5, ..panel }, 1000.0), 0.0, "no machine there");
    let l = s.power_ledger();
    assert!((l.made + l.drawn - l.used - l.charged - l.spilled).abs() < 1e-6, "{l:?}");
    assert!((s.stored_energy() - (l.charged - l.drawn)).abs() < 1e-6, "{l:?}");
    // the flywheel dug by no edit this server saw: the lamp has nothing and goes out
    s.world.set_block(wheel, AIR);
    wait(&mut s, 2.0);
    assert_eq!(s.world.block(lamp), BLOCKS.id("electric lamp"), "out");
}

/// The first step after a start or a load (its body loaded, its machines found among the save's edits) only sets
/// the clock: no hour of sunlight is credited for the time before it.
#[test]
fn a_load_credits_no_time_from_before_it() {
    let (mut s, _l) = server_with(0);
    panel_wheel_lamp(&mut s);
    wait(&mut s, 3.0);
    let before = s.stored_energy();
    let made = s.power_ledger().made;
    assert!(before > 0.0 && before < 2000.0, "{before}");
    // a load: the server's electricity as a new one finds it (the machines among the edits), the world loaded
    s.elec = Default::default();
    // (the panel's 3 s made `made`: a second and a half after the load makes no more than that)
    wait(&mut s, 1.5);
    assert!(s.stored_energy() <= made + 1e-6, "{} J a second and a half after a load; {made} J made in 3 s before", s.stored_energy());
}

/// A store taken away or built over by another machine loses its charge (spilled), so the next one put there
/// starts empty.
#[test]
fn a_store_removed_or_replaced_keeps_no_charge() {
    let (mut s, _l) = server_with(0);
    let (_, wheel, _, _) = panel_wheel_lamp(&mut s);
    wait(&mut s, 3.0);
    let held = s.stored_energy();
    assert!(held > 0.0);
    let lamp = BLOCKS.id("electric lamp");
    s.world.set_block(wheel, lamp);
    s.note_power(&[(wheel, lamp)]);
    assert_eq!(s.stored_energy(), 0.0, "a lamp holds no charge");
    let spilled = s.power_ledger().spilled;
    assert!(spilled >= held - 1e-6, "{spilled} of {held} spilled");
    let fw = BLOCKS.id("electric flywheel");
    s.world.set_block(wheel, fw);
    s.note_power(&[(wheel, fw)]);
    assert_eq!(s.stored_energy(), 0.0, "a new flywheel starts empty");
    wait(&mut s, 2.0);
    assert!(s.stored_energy() > 0.0);
    s.world.set_block(wheel, AIR);
    s.note_power(&[(wheel, AIR)]);
    assert_eq!(s.stored_energy(), 0.0, "dug: no charge left behind");
}

/// Bug hunt S12: a step under a time warp (a sleep) covers hours; the panel's sun is looked at through it, and the
/// whole of it is credited: three of Terra's days in one step make what the sun gives over them, by the second.
#[test]
fn a_warped_step_credits_the_sun_through_all_of_it() {
    let (mut s, _l) = server_with(0);
    // (later than three days into the world: the step reaches back over them)
    s.world.time += 4.0 * engine::sky::DAY;
    let (panel, ..) = panel_wheel_lamp(&mut s);
    wait(&mut s, 3.0);
    let span = 3.0 * engine::sky::DAY;
    let made0 = s.power_ledger().made;
    let t1 = s.elec.t;
    s.elec.t -= span;
    wait(&mut s, 1.0);
    let made = s.power_ledger().made - made0;
    let row = engine::power::MACHINES.of(s.world.block(panel)).unwrap();
    let want: f64 = (0..(s.elec.t - t1 + span).round() as usize)
        .map(|k| {
            let (f, c, seen) = engine::power::sunlight_at(&s.world, panel, t1 - span + k as f64 + 0.5);
            row.watts(f, c, seen)
        })
        .sum();
    assert!(want > 0.0 && (made / want - 1.0).abs() < 0.05, "{made:.0} J credited, the sun gave {want:.0} J");
}

/// Review of S12: a warped step stays cheap. 200 trackers at a warp of 1800 (a step of 1800 s, 30 sub-steps) are
/// stepped in under 5 ms: the sun's direction is worked out once a sub-step for the body, each panel's shade is its
/// last look's, and no panel marches its ray in the step.
#[test]
fn a_warped_step_of_200_panels_is_cheap() {
    let (mut s, _l) = server_with(0);
    s.world.time += 4.0 * engine::sky::DAY;
    let (panel, ..) = panel_wheel_lamp(&mut s);
    let tracker = BLOCKS.id("solar tracker");
    let edits: Vec<(Block, u16)> = (0..20).flat_map(|i| (0..10).map(move |j| (i, j))).map(|(i, j)| (Block { pos: panel.pos + glam::IVec3::new(i, j + 1, 0), ..panel }, tracker)).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    wait(&mut s, 2.0);
    // a step of a second, then one of 1800 s, at the same tick of the second (the same twentieth of the panels look
    // at the sun in both, a march each): the warp adds under 5 ms
    let hz = TICK_HZ as u64;
    let step = |s: &mut Server, dt: f64| {
        s.tick = (s.tick / hz + 1) * hz;
        s.elec.t = s.world.time - dt;
        let t = std::time::Instant::now();
        s.power(&mut Vec::new());
        t.elapsed().as_secs_f64()
    };
    // (the best of five each: one timing beside the full gate's soak, views and benchmarks took 25 ms against 13)
    let plain = (0..5).map(|_| step(&mut s, 1.0)).fold(f64::MAX, f64::min);
    let made0 = s.power_ledger().made;
    let warped = (0..5).map(|_| step(&mut s, 1800.0)).fold(f64::MAX, f64::min);
    assert!(s.power_ledger().made > made0, "the step credited the sun");
    assert!(warped - plain < 0.005, "the warped step took {:.1} ms, a plain one {:.1} ms", warped * 1e3, plain * 1e3);
}
