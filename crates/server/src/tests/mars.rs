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

/// The map's wind of another planet: asked for with nobody there, Mars's and Venus's airs are worked out and told, step by step, without
/// their ground coming in or anything on them feeling it; Luna has none to tell of; and a map shut is told no more.
#[test]
fn a_map_is_told_the_air_of_another_planet() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let told = |s: &mut Server, name: &str, steps: usize| {
        let b = engine::bodies::find(name).unwrap() as u16;
        l.send(ToServer::FarSky(Some(b)));
        let (t0, mut got) = (std::time::Instant::now(), Vec::new());
        while got.len() < steps && t0.elapsed().as_secs() < 60 {
            s.tick();
            for m in drain(&l) {
                assert!(engine::net::fits(&s.world, &m));
                if let ToClient::FarSky { body, t, air } = m {
                    assert_eq!(body, b);
                    got.push((t, air));
                }
            }
            if got.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        assert_eq!(got.len(), steps, "{name}");
        assert!(got.windows(2).all(|w| w[1].0 > w[0].0), "{name}: later each time");
        assert!(!s.world.loaded(b as usize) && s.airs.is_empty(), "{name}: its ground stays out");
        let speed: Vec<f32> = got[steps - 1].1.iter().map(|c| c.decode().2).map(|w| w[0].hypot(w[1])).collect();
        let temp: Vec<f32> = got[steps - 1].1.iter().map(|c| c.decode().4).collect();
        let (mean, top) = (speed.iter().sum::<f32>() / speed.len() as f32, speed.iter().fold(0f32, |a, &b| a.max(b)));
        let (lo, hi) = temp.iter().fold((f32::MAX, f32::MIN), |(a, b), &t| (a.min(t), b.max(t)));
        println!("{name}: {} columns, wind mean {mean:.2} top {top:.2} m/s, {lo:.1} to {hi:.1} C", speed.len());
        (mean, top, lo, hi)
    };
    let (mean, top, lo, hi) = told(&mut s, "mars", 40);
    // (a world this small blows softer: 3 m/s in the mean on one of standard size)
    assert!((1.0..8.0).contains(&mean) && top < 15.0, "Mars's wind: {mean} {top}");
    assert!(lo > -140.0 && hi < 30.0 && lo < -60.0, "Mars's cold: {lo} {hi}");
    let (mean, top, lo, hi) = told(&mut s, "venus", 3);
    assert!(mean > 0.005 && top < 6.0 && lo > 420.0 && hi < 480.0, "Venus: {mean} {top} {lo} {hi}");
    assert_eq!(s.shown_airs.airs.len(), 1, "only the one looked at runs");
    // looked at again: its grid is made anew, never on the tick that asks (40 to 95 ms on a full-size world)
    l.send(ToServer::FarSky(Some(engine::bodies::find("mars").unwrap() as u16)));
    // (a tick's messages are read after its airs)
    s.tick();
    s.tick();
    assert!(s.shown_airs.airs.is_empty(), "a worker has it");
    // the map shut before it is made, and opened again
    l.send(ToServer::FarSky(None));
    s.tick();
    s.tick();
    drain(&l);
    told(&mut s, "mars", 2);
    for ask in [Some(1), Some(999), Some(0), None] {
        l.send(ToServer::FarSky(ask));
        for _ in 0..500 {
            s.tick();
        }
        assert!(!drain(&l).iter().any(|m| matches!(m, ToClient::FarSky { .. })), "{ask:?}");
        assert!(s.shown_airs.airs.is_empty());
    }
}

/// At a dust storm's height a machine under the open sky stands still, unharmed, and says why, one of many blocks too; under a roof, of glass too, and what
/// somebody breathes by, runs on; a cable over it is no roof; all run again when it is over, and no alarm is raised.
#[test]
fn a_dust_storm_jams_machines_without_a_roof() {
    use crate::factory::Does::Waits;
    use engine::duststorm::{self, Storm};
    let (mut s, l) = server_with(1);
    // (the test's ground is the home's: it is called Mars)
    s.world.rows[0].name = "Mars".into();
    let calm = (0..).map(|k| k as f64 * 600.0).find(|&t| duststorm::at(&s.world, 0, t) == Storm::Calm && duststorm::at(&s.world, 0, t + 300.0) == Storm::Calm).unwrap();
    let to = |s: &mut Server, t: f64| s.tick0 = ((t * TICK_HZ).round() as u64).wrapping_sub(s.tick);
    to(&mut s, calm);
    s.tick();
    let put = [(0, 0, 0, "electric furnace"), (1, 0, 0, "electric flywheel"), (2, 0, 0, "electric furnace"), (2, 0, 6, "steel"), (0, 1, 0, "habitat air unit"), (1, 1, 0, "electric furnace"), (1, 1, 4, "glass"), (2, 1, 0, "electric furnace"), (2, 1, 3, "copper cable")];
    let p = engine::multiblocks::MULTIBLOCKS.named("sabatier reactor").unwrap();
    let mut put = put.to_vec();
    let heart = put.len() + p.cells(0).position(|(d, _)| d == glam::IVec3::ZERO).unwrap();
    put.extend(p.cells(0).map(|(d, _)| (d.x, d.y + 6, d.z, match d {
        glam::IVec3::ZERO => "sabatier reactor",
        d if d.z == 2 => "sabatier reactor roof",
        _ => "sabatier reactor wall",
    })));
    let b = machines_at(&mut s, &l[0], &put);
    let load = |s: &mut Server| {
        s.restore_charges(&[(b[1], 9.0e6)]);
        for k in [0, 2, 5, 7] {
            s.furnaces.entry(key(b[k])).or_default().slots[IN] = Some(Stack::new(ITEMS.named("hematite rubble").unwrap(), 30));
        }
    };
    load(&mut s);
    wait(&mut s, 4.0);
    let jam = Some(Waits(engine::factory::Why::Jammed, 0));
    let jammed = |s: &Server| [0, 2, 5, 7, heart].map(|k| s.does(b[k]) == jam);
    assert_eq!(jammed(&s), [false; 5]);
    let storm = (0..).map(|k| calm + k as f64 * 60.0).find(|&t| duststorm::thick(&s.world, 0, t) == 1.0).unwrap();
    to(&mut s, storm);
    load(&mut s);
    wait(&mut s, 7.0);
    assert_eq!(jammed(&s), [true, false, false, true, true]);
    let iron = ITEMS.named("iron ingot").unwrap();
    s.alarms.made(s.tick, key(b[0]), &[(iron, 500)]);
    s.tick += 200 * TICK_HZ as u64;
    to(&mut s, storm + 10.0);
    drain(&l[0]);
    wait(&mut s, 12.0);
    assert!(!drain(&l[0]).iter().any(|m| matches!(m, ToClient::Alarms(a) if !a.is_empty())), "a storm raises no alarm");
    assert!(s.elec.share(key(b[0])) == 0.0 && !s.told_to_wait(key(b[4])));
    let over = (0..).map(|k| storm + k as f64 * 60.0).find(|&t| duststorm::at(&s.world, 0, t) == Storm::Calm).unwrap();
    to(&mut s, over);
    load(&mut s);
    wait(&mut s, 4.0);
    assert!(jammed(&s) == [false; 5] && s.elec.share(key(b[0])) > 0.0, "they run again by themselves");
}
