//! Electricity in the world (research features 7 and 8): a panel, a flywheel and a lamp put down as one network.
use super::*;
use engine::power::to_sun;

/// A tracker under the sun charges the flywheel under it and lights the lamp under that; roofed over (its night),
/// the flywheel keeps the lamp lit and runs down by the lamp's 60 W; the charge API takes from it; the ledger holds.
#[test]
fn a_panel_charges_a_flywheel_that_keeps_a_lamp_lit_in_the_dark() {
    let (mut s, _l) = server_with(0);
    let sun = to_sun(&s.world, 0);
    let panel = s.world.air_over_ground(0, sun);
    let down = |b: Block, k: i32| Block { pos: b.pos - glam::IVec3::Z * k, ..b };
    let (wheel, lamp) = (down(panel, 1), down(panel, 2));
    let edits = [(panel, BLOCKS.id("solar tracker")), (wheel, BLOCKS.id("flywheel")), (lamp, BLOCKS.id("electric lamp"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(lamp), BLOCKS.id("electric lamp lit"), "lit by day");
    let day = s.stored_energy();
    assert!(day > 0.0, "the flywheel charged");
    // a roof between the panel and the sun: the lamp runs on the flywheel
    let roof = s.world.block_at(s.world.block_centre(panel) + sun * 3.0);
    s.world.set_block(roof, BLOCKS.id("stone"));
    let (t0, used0) = (s.world.time, s.power_ledger.used);
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(lamp), BLOCKS.id("electric lamp lit"), "lit by the flywheel");
    let (dark, used) = (s.stored_energy(), s.power_ledger.used - used0);
    assert!(dark < day && (day - dark - used).abs() < 1e-6 && used > 0.0 && used <= 60.0 * (s.world.time - t0 + 1.0), "{day} -> {dark} J, {used} J used");
    // the charge API (a suit later): what the store holds, at most its 10 kW for a second
    // (a few seconds of sun charged a few hundred joules: a draw of more takes them all)
    let held = s.stored_energy();
    assert!(held > 100.0 && held < 1000.0, "{held}");
    let (a, b) = (s.draw_power(wheel, 100.0), s.draw_power(wheel, 1000.0));
    assert!((a - 100.0).abs() < 1e-9 && (b - (held - 100.0)).abs() < 1e-6 && s.stored_energy().abs() < 1e-6, "{a} {b} {}", s.stored_energy());
    assert_eq!(s.draw_power(Block { pos: panel.pos + glam::IVec3::Z * 5, ..panel }, 1000.0), 0.0, "no machine there");
    let l = s.power_ledger;
    assert!((l.made + l.drawn - l.used - l.charged - l.spilled).abs() < 1e-6, "{l:?}");
    assert!((s.stored_energy() - (l.charged - l.drawn)).abs() < 1e-6, "{l:?}");
    // the flywheel dug: the lamp has nothing and goes out
    s.world.set_block(wheel, AIR);
    wait(&mut s, 2.0);
    assert_eq!(s.world.block(lamp), BLOCKS.id("electric lamp"), "out");
}
