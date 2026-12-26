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

/// The minutes a trip takes and the minutes a suit stands Jupiter's radiation, as each world's page tells them.
#[test]
fn trips_and_suits_last_as_long_as_the_journal_says() {
    let page = |n: &str| engine::journal::JOURNAL.entries.iter().find(|e| e.name == n).unwrap_or_else(|| panic!("no page {n}"));
    let mut wrong = Vec::new();
    for (name, engine, to, huge, says) in [
        ("mars-landing", "chemical", "Mars", false, "gets there in {} minutes"),
        ("mars-landing", "fusion", "Mars", false, "fusion ship in {}"),
        ("callisto-landing", "chemical", "Callisto", true, "gets there in {} minutes"),
        ("fusion-engine", "fusion", "Mars", false, "Mars in {} minutes"),
        ("miranda-landing", "fusion", "Miranda", false, "{} minutes with a fusion engine"),
        ("ceres-landing", "fusion", "Ceres", false, "gets there in {} minutes"),
        ("ceres-landing", "chemical", "Ceres", true, "on methane in {}"),
        ("pluto-landing", "fusion", "Pluto", false, "takes {} minutes"),
        ("triton-landing", "fusion", "Triton", false, "Half an hour"),
    ] {
        let min = engine::ship::crossing(engine, "Terra", to, "Terra", huge).map(|s| ((s + 75.0) / 60.0).round());
        let says = says.replace("{}", &min.map_or("?".into(), |m| m.to_string()));
        if !page(name).text.contains(&says) || to == "Triton" && min != Some(30.0) {
            wrong.push(format!("{name} should say \"{says}\" ({min:?} minutes)"));
        }
    }
    // (minutes until one is sick and until one is dead. Io: "sick in five minutes and dead in twenty", and the belt suit to stand there;
    // Europa: "less than a day", which is half an hour of play, and "for days" in the belt suit; Ganymede: "a few days")
    let day = engine::sky::DAY / 60.0;
    for (moon, suit, sick, dead) in [
        ("io", "space suit", 4.5..6.5, 18.0..25.0),
        ("io", "belt suit", day..1e9, day..1e9),
        ("europa", "space suit", 0.5 * day..day, day..1e9),
        ("europa", "belt suit", 3.0 * day..1e9, day..1e9),
        ("ganymede", "space suit", 3.0 * day..10.0 * day, day..1e9),
    ] {
        let (mut s, _c) = super::jupiter::on_moon(moon);
        s.clients[0].creative = false;
        let b = super::jupiter::open_ground(&s);
        s.clients[0].phys.pos = s.world.block_centre(b);
        s.clients[0].slots[items::WEAR_AT + 1] = Some(Stack::new(ITEMS.named(suit).unwrap(), 1));
        for _ in 0..30 {
            s.clients[0].vitals.health = engine::vitals::MAX;
            s.tick();
        }
        let p = &engine::radiation::RAD;
        let after = |msv: f64| msv / s.clients[0].rad_rate / 60.0;
        let (at_sick, at_dead) = (after(p.sick_msv), after(p.deadly_msv));
        if !sick.contains(&at_sick) || !dead.contains(&at_dead) {
            wrong.push(format!("{moon} in a {suit}: sick after {at_sick:.1} minutes, dead after {at_dead:.1}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
