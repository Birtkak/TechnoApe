//! Mars's reactor (`furnaces`, `Work::breathes`) and her dust storms as a server runs them.
use super::power::machines_at;
use super::*;
use engine::furnace::{Furnace, IN, IN2, OUT};

/// The sabatier reactor makes methane and oxygen of a tank of water where the air is carbon dioxide, and in Terra's air stands idle on
/// the same power.
#[test]
fn the_sabatier_reactor_works_marss_air_and_idles_in_terras() {
    let run = |co2: bool| {
        let (mut s, l) = server_with(1);
        if co2 {
            let r = s.world.bodies[0].radius;
            let mars = engine::bodies::BODIES[engine::bodies::find("mars").unwrap()].gases.unwrap();
            s.atmos[0] = Some(engine::atmos::Atmos::new(&mars, 4.0 * std::f64::consts::PI * r * r, s.world.surface_g(0)));
        }
        let p = engine::multiblocks::MULTIBLOCKS.named("sabatier reactor").unwrap();
        let mut put: Vec<(i32, i32, i32, &str)> = p.cells(0).map(|(d, _)| (d.x, d.y + 2, d.z, match d {
            glam::IVec3::ZERO => "sabatier reactor",
            d if d.z == 2 => "sabatier reactor roof",
            _ => "sabatier reactor wall",
        })).collect();
        let heart = put.iter().position(|q| q.3 == "sabatier reactor").unwrap();
        let n = put.len();
        put.extend([(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric flywheel"), (2, 0, 0, "electric flywheel")]);
        let b = machines_at(&mut s, &l[0], &put);
        let full: Vec<(Block, f64)> = b[n..].iter().map(|c| (*c, 9.0e6)).collect();
        s.restore_charges(&full);
        let mut f = Furnace::default();
        let tank = |n: &str| Some(Stack::new(ITEMS.named(n).unwrap(), 1));
        (f.slots[IN], f.slots[IN2]) = (tank("water tank"), tank("empty tank"));
        s.furnaces.insert(key(b[heart]), f);
        for _ in 0..4 {
            wait(&mut s, 30.0);
            s.restore_charges(&full);
        }
        let f = &s.furnaces[&key(b[heart])];
        (f.slots[OUT].map(|o| ITEMS.name(o.item).to_string()), f.slots.iter().flatten().any(|o| ITEMS.name(o.item) == "methane tank"), f.heat)
    };
    let (out, methane, heat) = run(true);
    assert_eq!((out.as_deref(), methane), (Some("oxygen tank"), true), "{heat}");
    let (out, methane, heat) = run(false);
    assert!(out.is_none() && !methane, "{out:?} {heat}");
}
