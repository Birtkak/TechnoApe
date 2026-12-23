//! [draft] Mercury's machines: the solar furnace (`furnaces::sun_drive`) and the solar dish.
use super::power::machines_at;
use super::*;
use engine::furnace::{Furnace, IN};

/// The solar furnace heats by the sun alone, no fuel and no wire, to what the light where it stands gives; a roof over it leaves it cold.
#[test]
fn a_solar_furnace_heats_in_the_sun_and_not_under_a_roof() {
    let mut heat = [0.0; 2];
    for (roofed, heat) in [false, true].into_iter().zip(&mut heat) {
        let (mut s, l) = server_with(1);
        let mut put = vec![(0, 0, 0, "solar furnace")];
        if roofed {
            put.push((0, 0, 1, "stone"));
        }
        let b = machines_at(&mut s, &l[0], &put)[0];
        let mut f = Furnace::default();
        f.slots[IN] = Some(Stack::new(ITEMS.named("oldhamite rubble").unwrap(), 2));
        s.furnaces.insert(key(b), f);
        let (flux, cos, seen) = engine::power::sunlight(&s.world, b);
        assert!(flux > 1000.0 && cos > 0.0 && seen != roofed, "{flux} {cos} {seen}");
        wait(&mut s, 30.0);
        let f = &s.furnaces[&key(b)];
        *heat = f.heat;
        assert!(f.slots[IN].is_some_and(|t| t.n == 2), "no samarium at home");
    }
    assert!(heat[0] > 900.0 && heat[0] < 1000.0 && heat[1] < 30.0, "{heat:?}");
}
