//! What the journal says of the sun on other worlds, held to the sky of a new world.
use super::*;

/// The most a square metre facing up gets there, W, of what reaches the ground at a place near its equator, and its longest night, s.
fn sun(name: &str) -> (f64, f64) {
    let w = World::with_grid(engine::bodies::NEW_TERRA, engine::bodies::moon_columns(engine::bodies::NEW_TERRA), 1, None, None, 0.0, engine::world::GENERATION);
    let v = engine::bodies::find(name).unwrap();
    let at = w.air_over_ground(v, DVec3::new(0.95, 0.0, 0.3).normalize());
    let at = Block { pos: at.pos + glam::IVec3::Z * 60, ..at };
    let (mut most, mut dark, mut night) = (0.0f64, 0.0, 0.0f64);
    for k in 0..1500 {
        let (flux, cos, seen) = engine::power::sunlight_at(&w, at, w.time + k as f64 * 60.0);
        let lit = if seen { flux * cos.max(0.0) } else { 0.0 };
        dark = if lit < 1.0 { dark + 60.0 } else { 0.0 };
        (most, night) = (most.max(lit), night.max(dark));
    }
    (most, night)
}

/// Luna's night of over eight hours, the 260 W of a panel there by day and the thirty and more a regolith harvester wants, and Mars's sun, too
/// weak for a sabatier reactor.
#[test]
fn the_sun_is_as_strong_as_the_journal_says() {
    let ((luna, night), (mars, _)) = (sun("luna"), sun("mars"));
    let watts = |m: &str| match engine::power::MACHINES.of(BLOCKS.id(m)).unwrap().kind {
        engine::power::Kind::Use { watts, .. } => watts,
        _ => panic!("{m} uses no power"),
    };
    let panel = 0.2;
    println!("Luna {luna:.0} W/m2, a night of {:.1} h; Mars {mars:.0} W/m2", night / 3600.0);
    assert!((250.0..270.0).contains(&(luna * panel)) && (8.0..9.5).contains(&(night / 3600.0)));
    assert!((30.0..35.0).contains(&(watts("regolith harvester") / (luna * panel))));
    assert!(watts("sabatier reactor") / (mars * panel) > 200.0);
    // (a fortieth of what is over her clouds, some 2,600 W/m2)
    let (venus, _) = sun("venus");
    assert!((55.0..75.0).contains(&venus), "Venus {venus:.0} W/m2");
}
