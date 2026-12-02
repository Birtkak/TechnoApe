//! Electricity in the world (research features 7 and 8): a panel, an electric flywheel and a lamp put down as one
//! network.
use super::*;
use engine::power::to_sun;

/// A tracker in the sun over an electric flywheel over a lamp, on body 0's sunward ground, noted as edits.
fn panel_wheel_lamp(s: &mut Server) -> (Block, Block, Block, glam::DVec3) {
    let sun = to_sun(&s.world, 0);
    let panel = s.world.air_over_ground(0, sun);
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
