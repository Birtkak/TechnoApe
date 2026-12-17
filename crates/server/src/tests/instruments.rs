//! [draft] The air and the rock worked (`server::instruments`): the weather station, the geothermal well, the air liquefier.
use super::*;
use engine::instruments::{self as ins, Panel};

/// A server on a small baked map: its live air, its rock's heat, its whole air.
fn baked() -> Server {
    Server::baked(256, 128, 5, channel().1)
}

/// `put` laid down as edits every system notes.
fn put(s: &mut Server, put: &[(Block, &str)]) {
    let edits: Vec<(Block, u16)> = put.iter().map(|(b, n)| (*b, BLOCKS.id(n))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    s.note_shafts(&edits);
    s.note_pipes(&edits);
    s.note_instruments(&edits);
}

/// The air over the land: a cell beside it `x` along i and `z` up.
fn over_land(s: &Server) -> impl Fn(i32, i32) -> Block {
    let (_, under) = on_land(s);
    move |x, z| Block { pos: under.pos + glam::IVec3::new(x, 0, z), ..under }
}

/// A weather station reads the live air grid where it stands (its heat and wind are the grid's, its pressure an air's at its height),
/// keeps a barometer's three-hour trend; its own panel is it alone, and a screen on a Compute Box's network shows it and the liquefier
/// there.
#[test]
fn a_weather_station_reads_the_air_grid_and_a_screen_shows_it() {
    let mut s = baked();
    let at = over_land(&s);
    // (three flywheels: two give the liquefier's 20 kW and no more)
    put(&mut s, &[(at(0, 3), "electric flywheel"), (at(1, 3), "electric flywheel"), (at(1, 4), "electric flywheel"), (at(2, 3), "compute box"), (at(3, 3), "screen"), (at(4, 3), "weather station"), (at(5, 3), "air liquefier")]);
    s.restore_charges(&[(at(0, 3), 9.0e6), (at(1, 3), 9.0e6), (at(1, 4), 9.0e6)]);
    wait(&mut s, (ins::TREND_S + 3.0 * ins::SAMPLE_S) as f32);
    let Some(Ok(Panel::Station(st))) = s.panel(at(4, 3)) else { panic!("{:?}", s.panel(at(4, 3))) };
    let (pos, b) = (s.world.block_centre(at(4, 3)), &s.world.bodies[0]);
    let here = s.weather.as_ref().unwrap().here((pos - b.centre).normalize(), b.over_sea(pos).unwrap());
    assert_eq!((st.temp, st.wind, st.rain), (here.temp, here.wind, here.rain));
    assert!((60_000.0..130_000.0).contains(&st.pa) && st.trend.is_some() && st.smog >= 0.0 && st.rain_hour >= 0.0, "{st:?}");
    println!("station: {st:?}, {}", st.forecast());
    // one with no power reads nothing
    put(&mut s, &[(at(0, 6), "weather station")]);
    wait(&mut s, 2.0);
    assert!(s.panel(at(0, 6)).unwrap().is_err_and(|e| e.contains("power")), "{:?}", s.panel(at(0, 6)));
    let own = s.screen_reading(at(4, 3)).unwrap();
    assert!(own.own && own.panels.len() == 1, "{own:?}");
    let r = s.screen_reading(at(3, 3)).expect("the screen reads");
    assert!(!r.own && r.users.iter().any(|u| u.0 == "air liquefier" && u.2 > 1000.0), "the liquefier drawn: {:?}", r.users);
    assert!(r.panels.iter().any(|p| matches!(p, Panel::Station(_))) && r.panels.iter().any(|p| matches!(p, Panel::Liquefier(_))), "{:?}", r.panels);
}

/// A drill head on a turning shaft bores a cased well; a well head set on it, fed water by pipe, turns its shaft on the rock's heat, the
/// rock cools by exactly what it drew, its heat fades, and the rock's loss is kept beside the save.
#[test]
fn a_well_bores_turns_its_shaft_and_cools_its_rock() {
    let mut s = baked();
    s.ins.rock = Some(220.0);
    let over = over_land(&s);
    // on the ground itself: the first air over solid rock under the drill head's cell
    let mut z = 0;
    while !BLOCKS.get(s.world.block(over(1, z - 1))).is_some_and(|d| d.solid) {
        z -= 1;
    }
    let at = |x, _| over(x, z);
    let side = |b: Block| Block { pos: b.pos + glam::IVec3::Y, ..b };
    put(&mut s, &[(at(0, 0), "electric motor"), (side(at(0, 0)), "electric flywheel"), (at(1, 0), "drill head")]);
    s.restore_charges(&[(side(at(0, 0)), 9.0e6)]);
    wait(&mut s, 30.0);
    let depth = s.bore(at(1, 0));
    let under = Block { pos: at(1, 0).pos - glam::IVec3::Z, ..at(1, 0) };
    assert!(depth >= 10, "bored {depth} m in 30 s: turning {}, drive {}, bores {}, under {} built {}", s.shaft_speed(at(1, 0)), s.shafts.drive(key(at(1, 0))), s.bores_now(at(1, 0)), BLOCKS.get(s.world.block(under)).map_or("?", |d| d.name.as_str()), s.built(under));
    let Some(Ok(Panel::Well(w))) = s.panel(at(1, 0)) else { panic!() };
    assert_eq!((w.depth, w.rest, w.heat), (depth, 220.0, 0.0), "a drill head reads its bore and draws nothing");
    // the well head on the bore, a tank of water by it; nothing else on its shaft: it turns, and draws only its own friction's heat
    put(&mut s, &[(at(0, 0), "air"), (side(at(0, 0)), "air"), (at(1, 0), "well head"), (side(at(1, 0)), "pressure tank")]);
    let tank = side(at(1, 0));
    s.pipe_net();
    let run = |s: &mut Server, secs: usize| {
        let (mut drawn, mut work) = (0.0, 0.0);
        for _ in 0..secs {
            let have = s.pipes.net.units(tank).unwrap_or(0);
            s.pipes.net.add(tank, engine::liquid::U - have);
            let w0 = s.shaft_ledger().put;
            wait(s, 1.0);
            let Some(Ok(Panel::Well(w))) = s.panel(at(1, 0)) else { panic!() };
            (drawn, work) = (drawn + w.heat as f64, work + s.shaft_ledger().put - w0);
        }
        (drawn, work)
    };
    let (idle, idle_work) = run(&mut s, 60);
    assert!(s.shaft_speed(at(1, 0)) > 0.5, "its steam turns its shaft: {} rad/s", s.shaft_speed(at(1, 0)));
    assert!(idle < 0.05 * ins::FULL_W * 60.0, "idle it drew {} W", idle / 60.0);
    // a dynamo on its shaft lighting lamps: what its shaft gives, at a steel boiler's 300 kW of heat for 3 kW of shaft
    let dyn_at = |k: i32| at(2 + k, 0);
    let mut lamps = vec![(dyn_at(0), "dynamo"), (dyn_at(1), "copper cable")];
    lamps.extend((2..6).map(|k| (dyn_at(k), "electric lamp")));
    put(&mut s, &lamps);
    run(&mut s, 30);
    let taken0 = s.ins.taken.values().sum::<f64>();
    let back0 = s.ins.back;
    let (drawn, work) = run(&mut s, 120);
    let full_mech = 8000.0 * 1.5 / 4.0;
    assert!(drawn > 3.0 * idle * 2.0 && (drawn - ins::FULL_W * work / full_mech).abs() < 0.02 * drawn, "{} W of heat for {} W of shaft", drawn / 120.0, work / 120.0);
    // the rock lost what it drew, less what flowed back in
    let lost = s.ins.taken.values().sum::<f64>() - taken0;
    assert!((lost - (drawn - (s.ins.back - back0))).abs() < 1e-3 * drawn, "the rock lost {lost} J, the well drew {drawn} J");
    let Some(Ok(Panel::Well(w))) = s.panel(at(1, 0)) else { panic!() };
    println!("well: {:.0} W of heat for {:.0} W of shaft (idle {:.0} W), the rock {} C to {} C", drawn / 120.0, work / 120.0, idle / 60.0, w.rest, w.rock);
    // left alone a day, the rock around warms it back by conduction
    put(&mut s, &[(at(1, 0), "air")]);
    let left = s.ins.taken.values().sum::<f64>();
    wait(&mut s, engine::sky::DAY as f32);
    let now = s.ins.taken.values().sum::<f64>();
    let want = ins::recovered(left, engine::sky::DAY as f64);
    assert!(now < left && (now - want).abs() < 0.01 * left, "{left} J short, a day later {now} J against {want}");
    // kept beside the save
    let path = std::env::temp_dir().join(format!("technoape-works-{}.sav", std::process::id()));
    Server::write_herds(&s.beside(), &path).unwrap();
    let mut back = baked();
    back.read_herds(&path);
    assert_eq!(back.ins.taken, s.ins.taken);
    for e in ["herds", "charts", "survey", "works", "atmos"] {
        let _ = std::fs::remove_file(path.with_extension(e));
    }
}

/// The air liquefier on its power makes liquid nitrogen, oxygen and argon by the air's mix, takes their mass out of the planet's air, fills
/// an empty bucket from its fullest tank, and the bucket boils off in the warm, its gas back in the air; in a fridge liquid nitrogen keeps
/// it cold and it draws nothing.
#[test]
fn an_air_liquefier_splits_the_air_and_its_liquid_boils_back() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let at = over_land(&s);
    put(&mut s, &[(at(0, 3), "electric flywheel"), (at(1, 3), "electric flywheel"), (at(2, 3), "electric flywheel"), (at(3, 3), "air liquefier")]);
    s.restore_charges(&[(at(0, 3), 9.0e6), (at(1, 3), 9.0e6), (at(2, 3), 9.0e6)]);
    let kg0 = s.atmos_mut(0).unwrap().kg();
    wait(&mut s, 120.0);
    let t = s.ins.tanks[&key(at(3, 3))];
    let made: f64 = t.iter().sum::<f64>() / engine::liquid::U as f64;
    assert!((made - 2.0 * ins::LIQUID_A_MIN).abs() < 0.05 * ins::LIQUID_A_MIN, "{made} m3 in two minutes");
    assert!(t[0] > 3.0 * t[1] && t[1] > 10.0 * t[2] && t[2] > 0.0, "nitrogen, oxygen, argon: {t:?}");
    let kg = s.atmos_mut(0).unwrap().kg();
    for g in 0..3 {
        assert!((kg0[g] - kg[g] - s.ins.liquefied[g]).abs() < 1e-6 * s.ins.liquefied[g].max(1.0), "gas {g}: the air lost what it liquefied");
    }
    println!("liquefier: {t:?} units in 120 s, {:?} kg", s.ins.liquefied);
    // an empty steel bucket used on it: filled with liquid nitrogen at its boiling point
    let i = 0;
    s.clients[i].phys.pos = s.world.block_centre(at(3, 4));
    let hand = s.clients[i].hand as usize;
    s.clients[i].slots[hand] = Some(Stack::new(ITEMS.named("steel bucket").unwrap(), 1));
    assert!(s.fill_from_liquefier(i, at(3, 3)));
    let (kind, units, heat) = ITEMS.held_fluid(s.clients[i].slots[hand].unwrap()).expect("full");
    assert_eq!(engine::fluids::FLUIDS.now().get(kind).name, "liquid nitrogen");
    assert!(units > 0 && heat < -190.0, "{units} units at {heat} C");
    // in the warm it boils off, its gas back in the air
    let back0 = s.ins.boiled_off[0];
    wait(&mut s, 60.0);
    let left = ITEMS.held_fluid(s.clients[i].slots[hand].unwrap()).map_or(0, |h| h.1);
    let gone = (units - left) as f64 / engine::liquid::U as f64 * 808.0;
    assert!(left < units && (s.ins.boiled_off[0] - back0 - gone).abs() < 1e-6 * gone, "{units} to {left} units, {} kg back", s.ins.boiled_off[0] - back0);
    // in a fridge on the network it keeps it cold and the fridge draws nothing
    let fridge = at(4, 3);
    put(&mut s, &[(fridge, "fridge")]);
    let bucket = s.clients[i].slots[hand].take().unwrap();
    s.chests.insert(key(fridge), { let mut v = vec![None; 27]; v[0] = Some(bucket); v });
    wait(&mut s, 3.0);
    assert!(s.fridge_cold(fridge));
    let _ = c;
}
