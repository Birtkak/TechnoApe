//! [draft] Cooling, vacuum and the clean room (`server::cooling`, progression.md Electric steps 9 and 10).
use super::*;
use engine::cooling as co;
use engine::furnace::{Furnace, IN, IN2, IN3, INS, OUT};

/// A server on a small baked map: its live air and its weather.
fn baked() -> Server {
    Server::baked(256, 128, 5, channel().1)
}

/// `put` laid down as edits every system notes, the flywheels among it charged; a fab set in its body as the tick would.
fn put(s: &mut Server, put: &[(Block, &str)]) {
    let mut edits: Vec<(Block, u16)> = put.iter().map(|(b, n)| (*b, BLOCKS.id(n))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.boilers(&mut edits);
    s.fabs(&mut edits);
    s.note_power(&edits);
    s.note_shafts(&edits);
    s.note_pipes(&edits);
    s.note_instruments(&edits);
    let wheels: Vec<(Block, f64)> = edits.iter().filter(|e| e.1 == BLOCKS.id("electric flywheel")).map(|e| (e.0, 9.0e7)).collect();
    s.restore_charges(&wheels);
}

/// A cell `x`, `y`, `z` from a corner high in the air over the land.
fn over_land(s: &Server) -> impl Fn(i32, i32, i32) -> Block {
    let (_, under) = on_land(s);
    move |x, y, z| Block { pos: under.pos + glam::IVec3::new(x, y, z + 8), ..under }
}

fn stack(n: &str, k: u16) -> Option<Stack> {
    Some(Stack::new(ITEMS.named(n).unwrap(), k))
}

/// An electrolyser at its 10 kW wastes 5 kW into its casing: it gets hot, past 60 C slows and draws less; a pressure tank of water on two
/// of its faces takes its heat and it comes back to full speed, the water warmer. (The arc furnace was the first subject; since ADR 0506
/// a multiblock, it has its own tests below.)
#[test]
fn a_hot_electrolyser_slows_and_water_on_its_faces_brings_it_back() {
    let mut s = baked();
    let at = over_land(&s);
    put(&mut s, &[(at(0, 0, 0), "electrolyser"), (at(0, 1, 0), "electric flywheel"), (at(0, 2, 0), "electric flywheel"), (at(0, 3, 0), "electric flywheel")]);
    let k = key(at(0, 0, 0));
    // (kept fed: copper refined, an acid and 8 ingots a work)
    let run = |s: &mut Server, secs: u32| {
        for _ in 0..secs / 30 {
            let f = s.furnaces.entry(k).or_default();
            (f.slots[IN], f.slots[IN2], f.slots[OUT]) = (stack("sulfuric acid", 16), stack("copper ingot", 64), None);
            wait(s, 30.0);
        }
    };
    run(&mut s, 600);
    let (t, drawn) = (s.cool.heat[&k], s.cool.drawn[&k]);
    println!("hot: {t:.0} C, drawing {drawn:.2}");
    assert!(t > co::HOT && t < co::CUT && drawn < 0.9 && drawn > 0.2, "{t} {drawn}");
    let g = s.gauge(at(0, 0, 0)).unwrap();
    assert!(g.heat > co::HOT as f32 && g.speed < 0.9 && g.pa.is_none() && g.air.is_none(), "{g:?}");
    // two tanks of water on its faces
    put(&mut s, &[(at(1, 0, 0), "pressure tank"), (at(-1, 0, 0), "pressure tank")]);
    s.pipe_net();
    for b in [at(1, 0, 0), at(-1, 0, 0)] {
        s.pipes.net.add(b, U / 16);
    }
    run(&mut s, 600);
    let (t, drawn) = (s.cool.heat[&k], s.cool.drawn[&k]);
    let water = s.pipes.net.temp(at(1, 0, 0)).unwrap();
    println!("cooled: {t:.0} C, drawing {drawn:.2}, water {water} C");
    assert!(t < co::HOT && drawn > 0.99 && water > pipes_cold(), "{t} {drawn} {water}");
}

fn pipes_cold() -> i64 {
    engine::pipes::COLD
}

/// The multiblock `name` built of its placed pieces (turn 0, its heart at `at(0, 0, 0)`) with `wheels` charged flywheels at y -2 and 2
/// against its walls, its heart kept fed with `ins` every 30 s for `secs`; the casing's heat and the share drawn every 30 s.
fn pot_run(s: &mut Server, name: &str, wheels: i32, ins: &[(&str, u16)], secs: u32) -> Vec<(u32, f64, f64)> {
    let at = over_land(s);
    let p = engine::multiblocks::MULTIBLOCKS.named(name).unwrap();
    let mut v: Vec<(Block, &str)> = p.cells(0).map(|(d, ps)| (at(d.x, d.y, d.z), BLOCKS.get(ps[0].placed(0)).unwrap().name.as_str())).collect();
    let deep = p.cells(0).map(|c| c.0.x).max().unwrap() + 1;
    v.extend((0..wheels).map(|k| (at(k % deep, if k / deep % 2 == 0 { -2 } else { 2 }, k / (2 * deep)), "electric flywheel")));
    put(s, &v);
    assert_eq!(s.world.block(at(0, 0, 0)), BLOCKS.id(name), "it formed");
    let k = key(at(0, 0, 0));
    let mut out = Vec::new();
    for t in 0..secs / 30 {
        let f = s.furnaces.entry(k).or_default();
        for (k, (n, c)) in INS.iter().zip(ins) {
            f.slots[*k] = stack(n, *c);
        }
        f.slots[OUT] = None;
        wait(s, 30.0);
        out.push(((t + 1) * 30, s.cool.heat.get(&k).copied().unwrap_or(0.0), s.cool.drawn.get(&k).copied().unwrap_or(0.0)));
    }
    for (t, h, d) in &out {
        println!("{name} {t:>4} s: {h:.0} C, drawing {d:.2}");
    }
    out
}

/// [draft] ADR 0514 amended: the arc furnace's walls are water-cooled panels, so with no cooling loop it heats up fast, past `HOT` in
/// some two minutes (its silicon wants 95 % of its draw: it stops there), and its draw falls toward nothing near `CUT`.
#[test]
fn a_lone_arc_furnace_overheats_and_cuts_out() {
    let mut s = baked();
    let r = pot_run(&mut s, "arc furnace", 4, &[("quartz", 50), ("coke", 32)], 600);
    let at = |t: u32| r.iter().find(|x| x.0 == t).copied().unwrap();
    assert!(at(150).1 > co::HOT, "hot in two and a half minutes: {:?}", at(150));
    assert!(at(600).1 > co::CUT - 10.0 && at(600).2 < 0.2, "near its cut-out, drawing little: {:?}", at(600));
}

/// A copper pipe full of water at 20 C over each of the arc furnace's 9 roof cells, with three radiators beside them or none.
fn roof(s: &mut Server, radiators: bool) {
    let at = over_land(s);
    let mut v: Vec<(Block, &str)> = (0..3).flat_map(|x| (-1..2).map(move |y| (x, y))).map(|(x, y)| (at(x, y, 2), "copper pipe")).collect();
    if radiators {
        v.extend((0..3).map(|x| (at(x, 2, 2), "radiator")));
    }
    put(s, &v);
    s.pipe_net();
    for (b, _) in &v {
        let n = s.pipes.net.full(*b).unwrap();
        s.pipes.net.add(*b, n);
        s.pipes.net.set_heat(*b, n * 20);
    }
}

/// The arc furnace with a loop on its roof (`roof`, its radiators) holds under `HOT` and draws all its power.
#[test]
fn an_arc_furnace_on_a_cooling_loop_runs_at_full_draw() {
    let mut s = baked();
    let at = over_land(&s);
    roof(&mut s, true);
    let r = pot_run(&mut s, "arc furnace", 4, &[("quartz", 50), ("coke", 32)], 600);
    println!("the roof's water {} C, the radiators' {} C", s.pipes.net.temp(at(1, 0, 2)).unwrap(), s.pipes.net.temp(at(1, 2, 2)).unwrap());
    assert!(r.iter().all(|x| x.1 < co::HOT && x.2 > 0.99), "{r:?}");
}

/// The same roof of water with no radiator or tower on its network is no loop (a bare pipe's own cooling would hold it, so it is not
/// counted): the arc furnace overheats as a lone one.
#[test]
fn an_arc_furnace_under_water_with_no_radiator_overheats() {
    let mut s = baked();
    roof(&mut s, false);
    let r = pot_run(&mut s, "arc furnace", 4, &[("quartz", 50), ("coke", 32)], 600);
    let last = r.last().copied().unwrap();
    assert!(last.1 > co::CUT - 10.0 && last.2 < 0.2, "{r:?}");
}

/// A wall of a hot arc furnace knocked out and put back: the interface keeps the casing's heat (cooling in the air) and the furnace
/// formed again starts from it, not from the air's.
#[test]
fn a_reformed_arc_furnace_keeps_its_heat() {
    let mut s = baked();
    let at = over_land(&s);
    let r = pot_run(&mut s, "arc furnace", 4, &[("quartz", 50), ("coke", 32)], 300);
    let hot = r.last().unwrap().1;
    let (k, wall) = (key(at(0, 0, 0)), at(1, 0, 1));
    put(&mut s, &[(wall, "air")]);
    assert_eq!(s.world.block(at(0, 0, 0)), BLOCKS.id("arc furnace interface"), "parted");
    wait(&mut s, 10.0);
    let parted = s.cool.heat.get(&k).copied();
    put(&mut s, &[(wall, "bus casing")]);
    assert_eq!(s.world.block(at(0, 0, 0)), BLOCKS.id("arc furnace"), "formed again");
    wait(&mut s, 2.0);
    let again = s.cool.heat.get(&k).copied().unwrap_or(0.0);
    println!("hot {hot:.0} C, parted 10 s {parted:?}, formed again {again:.0} C");
    assert!(parted.is_some_and(|t| t > hot - 20.0 && t < hot) && again > hot - 25.0, "{hot} {parted:?} {again}");
}

/// The aluminium smelter stays air-cooled (water is kept from molten aluminium): with no loop its 50 kW of waste over its 24 cells holds
/// it under `HOT`, at full draw.
#[test]
fn a_smelter_runs_with_no_cooling_loop() {
    let mut s = baked();
    let r = pot_run(&mut s, "aluminium smelter", 16, &[("alumina", 16), ("coke", 16), ("cryolite", 4)], 600);
    assert!(r.iter().all(|x| x.1 < co::HOT && x.2 > 0.99), "{r:?}");
}

/// A radiator at the end of a line of warm still water cools the line, a bare pipe there far slower; the heat of the line moves into the
/// radiator by the water's stirring alone (no pump).
#[test]
fn a_radiator_cools_a_still_water_line() {
    let mut s = baked();
    let at = over_land(&s);
    let line = |s: &mut Server, last: &str| {
        put(s, &[(at(0, 0, 2), "copper pipe"), (at(1, 0, 2), "copper pipe"), (at(2, 0, 2), last)]);
        s.pipe_net();
        for b in [at(0, 0, 2), at(1, 0, 2), at(2, 0, 2)] {
            let n = s.pipes.net.full(b).unwrap();
            s.pipes.net.add(b, n);
            s.pipes.net.set_heat(b, n * 80);
        }
    };
    line(&mut s, "radiator");
    // (a machine somewhere so the cooling runs)
    put(&mut s, &[(at(6, 0, 0), "electric flywheel"), (at(6, 1, 0), "electric lamp")]);
    wait(&mut s, 30.0);
    let cooled = s.pipes.net.temp(at(0, 0, 2)).unwrap();
    let mut bare = baked();
    line(&mut bare, "copper pipe");
    put(&mut bare, &[(at(6, 0, 0), "electric flywheel"), (at(6, 1, 0), "electric lamp")]);
    wait(&mut bare, 30.0);
    let slow = bare.pipes.net.temp(at(0, 0, 2)).unwrap();
    println!("the line's far end with a radiator {cooled} C, with a bare pipe {slow} C");
    assert!(cooled < 50 && slow > cooled + 10, "{cooled} {slow}");
}

/// A cooling tower, built of its 27 pieces, forms a tank of the pipes' water; warm water in it is cooled to the air's heat at most, the
/// water it boils off goes into the sky's (`vapour`), what it sheds is what boiling that much takes.
#[test]
fn a_cooling_tower_boils_warm_water_into_the_sky() {
    let mut s = baked();
    let at = over_land(&s);
    let tower = engine::multiblocks::MULTIBLOCKS.named("cooling tower").unwrap();
    let cells: Vec<(Block, &str)> = tower.cells(0).map(|(d, ps)| (at(d.x, d.y, d.z), BLOCKS.get(ps[0].placed(0)).unwrap().name.as_str())).collect();
    put(&mut s, &cells);
    let heart = at(0, 0, 0);
    assert_eq!(s.world.block(heart), BLOCKS.id("cooling tower"), "it formed");
    s.pipe_net();
    s.pipes.net.add(heart, U / 16);
    s.pipes.net.set_heat(heart, U / 16 * 70);
    put(&mut s, &[(at(6, 0, 0), "electric flywheel"), (at(6, 1, 0), "electric lamp")]);
    let vapour = |s: &Server| s.world.water.vapour.get(&engine::fluids::WATER).copied().unwrap_or(0);
    let v0 = vapour(&s);
    wait(&mut s, 120.0);
    let (units, t) = (s.pipes.net.units(heart).unwrap(), s.pipes.net.temp(heart).unwrap());
    let air = s.world.block_temp(heart, crate::tick::felt_live(&s.world, s.skies(), s.world.block_centre(heart)));
    println!("tower: {units} units at {t} C in air at {air:.1} C, boiled {}", s.cool.boiled);
    assert!(s.cool.boiled > 0 && units == U / 16 - s.cool.boiled && vapour(&s) - v0 == s.cool.boiled);
    assert!((t as f64) < air + 3.0 && (t as f64) >= air.floor() - 1.0, "{t} {air}");
    // (what it shed boiled what it boiled: 2 MJ a unit, 540 kg-degrees of water)
    assert!((s.cool.boiled as f64 - s.cool.shed / co::WATER_BOIL_J).abs() < 1.0, "{} {}", s.cool.boiled, s.cool.shed / co::WATER_BOIL_J);
}

/// A vacuum pump pumps its chamber down from the air's pressure; only under 1 Pa does it seal tubes. A crystal puller with no pump on its
/// face draws nothing and works nothing; with one, the pump draws for it and it works once the pump has pumped down.
#[test]
fn the_pump_pumps_down_before_its_tubes_and_the_puller_waits_on_it() {
    let mut s = baked();
    let at = over_land(&s);
    put(&mut s, &[(at(0, 0, 0), "vacuum pump"), (at(0, 1, 0), "electric flywheel"), (at(0, 2, 0), "crystal puller"), (at(0, 3, 0), "electric flywheel")]);
    let mut f = Furnace::default();
    f.slots[IN] = stack("open tube", 4);
    s.furnaces.insert(key(at(0, 0, 0)), f);
    let mut f = Furnace::default();
    f.slots[IN] = stack("silicon", 4);
    s.furnaces.insert(key(at(0, 2, 0)), f);
    wait(&mut s, 30.0);
    let p = s.vacuum(at(0, 0, 0)).unwrap();
    assert!(p > co::TUBE_PA && p < 50_000.0 && s.elec.share(key(at(0, 0, 0))) == 0.0, "pumping, no tube yet: {p}");
    assert_eq!(s.cool.drawn.get(&key(at(0, 2, 0))).copied().unwrap_or(0.0), 0.0, "the puller has no pump: it waits");
    // (under 1 Pa some 150 s on; its four tubes done, it stops and holds its vacuum for the next)
    wait(&mut s, 200.0);
    let f = s.furnaces.get(&key(at(0, 0, 0))).cloned().unwrap_or_default();
    assert!(f.slots.iter().flatten().any(|x| x.item == ITEMS.named("vacuum tube").unwrap() && x.n == 4) && s.vacuum(at(0, 0, 0)).unwrap() < co::TUBE_PA, "{:?} {f:?}", s.vacuum(at(0, 0, 0)));
    // (minutes later the next tubes are sealed at once)
    wait(&mut s, 120.0);
    s.furnaces.get_mut(&key(at(0, 0, 0))).unwrap().slots[IN] = stack("open tube", 1);
    wait(&mut s, 15.0);
    let f = s.furnaces.get(&key(at(0, 0, 0))).cloned().unwrap_or_default();
    assert!(f.slots.iter().flatten().any(|x| x.item == ITEMS.named("vacuum tube").unwrap() && x.n == 5), "a held vacuum: {f:?}");
    // a pump on the puller's other face: it pumps for the puller, which then works
    put(&mut s, &[(at(1, 2, 0), "vacuum pump")]);
    wait(&mut s, 5.0);
    assert!(s.cool.drawn.get(&key(at(1, 2, 0))).is_some_and(|d| *d > 0.9), "the pump draws for the puller");
    wait(&mut s, 120.0);
    assert!(s.vacuum(at(0, 2, 0)).unwrap() < co::PULLER_PA && s.cool.drawn.get(&key(at(0, 2, 0))).is_some_and(|d| *d > 0.0), "the puller works: {:?}", s.vacuum(at(0, 2, 0)));
    let g = s.gauge(at(1, 2, 0)).unwrap();
    assert!(g.pa.is_some_and(|p| p < 10.0), "{g:?}");
}

/// A chip fab takes its power at any side of its body, as a multiblock does at its walls, and so does the pump set against it.
#[test]
fn a_chip_fab_takes_power_at_any_side() {
    let mut s = baked();
    let at = over_land(&s);
    let (fab, pump) = (at(0, 0, 0), at(-1, 1, 2));
    put(&mut s, &[(fab, "chip fab"), (pump, "vacuum pump"), (at(3, 3, 0), "electric flywheel")]);
    let mut f = Furnace::default();
    (f.slots[IN], f.slots[IN2], f.slots[engine::furnace::IN3]) = (stack("silicon wafer", 4), stack("gold nugget", 4), stack("plastic", 4));
    s.furnaces.insert(key(fab), f);
    assert_eq!(engine::multiblocks::of(&s.world, at(3, 2, 3)), Some(fab), "a click, a belt or a look on any of its cells is the fab's");
    assert_eq!(engine::multiblocks::of(&s.world, pump), None);
    wait(&mut s, 5.0);
    assert!(s.vacuum(fab).is_some_and(|p| p < 9.0e4), "its pump pumps: {:?}", s.vacuum(fab));
    s.cool.pa.insert(key(pump), 0.5);
    wait(&mut s, 5.0);
    assert!(s.furnaces[&key(fab)].work > 0.0 && s.elec.share(key(fab)) > 0.0, "it works, slowly: its air is dusty");
}

/// [draft] Belts feed a chip fab and take its chips at any cell of its body.
#[test]
fn belts_feed_and_empty_a_chip_fab_at_its_body() {
    let mut s = baked();
    let at = over_land(&s);
    let fab = at(0, 0, 0);
    let belts = [(at(-4, 1, 0), "chest"), (at(-3, 1, 0), "conveyor"), (at(-2, 1, 0), "conveyor"), (at(-1, 1, 0), "conveyor"), (at(4, 2, 0), "conveyor"), (at(5, 2, 0), "conveyor"), (at(6, 2, 0), "chest")];
    put(&mut s, &[(fab, "chip fab"), (at(3, 3, 0), "electric flywheel")]);
    put(&mut s, &belts);
    super::funnels::fit(&mut s, &belts.map(|b| b.0));
    let mut f = Furnace::default();
    f.slots[engine::furnace::OUT] = stack("chip", 8);
    s.furnaces.insert(key(fab), f);
    let mut from = vec![None; items::CHEST_SLOTS];
    (from[0], from[1], from[2]) = (stack("silicon wafer", 4), stack("gold nugget", 4), stack("plastic", 4));
    s.chests.insert(key(at(-4, 1, 0)), from);
    wait(&mut s, 20.0);
    let got = &s.furnaces[&key(fab)].slots;
    let n = |i: &str| got.iter().flatten().filter(|x| ITEMS.name(x.item) == i).map(|x| x.n).sum::<u16>();
    assert!(["silicon wafer", "gold nugget", "plastic"].iter().all(|i| n(i) >= 2), "{got:?}");
    let chips = s.chests.get(&key(at(6, 2, 0))).into_iter().flatten().flatten().map(|x| x.n).sum::<u16>();
    assert_eq!(chips, 8, "{got:?}");
}

/// A chip fab stands in a 4 x 4 x 4 body; one put where that is not free comes back out; dug at any cell it goes whole. In the open air
/// few chips are good; shut in a room, more; with the air filters it wants at work, nearly all.
#[test]
fn a_chip_fab_in_a_filtered_sealed_room_makes_good_chips() {
    let mut s = baked();
    let at = over_land(&s);
    let fab = BLOCKS.id("chip fab");
    put(&mut s, &[(at(0, 0, 0), "chip fab")]);
    let body = crate::cooling::fab_cells(at(0, 0, 0), fab);
    assert!(body[1..].iter().all(|c| s.world.block(*c) == BLOCKS.id("chip fab body")) && body.len() == 64);
    assert!(body.iter().any(|c| *c == at(3, 2, 3)) && body.iter().any(|c| *c == at(0, -1, 0)), "4 deep, one left and two right, 4 high");
    // a second one into it comes back out
    put(&mut s, &[(at(1, 8, 0), "granite"), (at(0, 8, 0), "chip fab")]);
    assert_eq!(s.world.block(at(0, 8, 0)), AIR, "no room: knocked off");
    put(&mut s, &[(at(1, 8, 0), "air")]);
    // the room: walls a cell off the fab, the flywheel and two filters on its floor inside
    let (lo, hi) = (glam::IVec3::new(-2, -3, -1), glam::IVec3::new(5, 4, 5));
    let mut walls = Vec::new();
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                if [x == lo.x || x == hi.x, y == lo.y || y == hi.y, z == lo.z || z == hi.z].iter().any(|e| *e) {
                    walls.push((at(x, y, z), "granite"));
                }
            }
        }
    }
    let ticks = |s: &mut Server| wait(s, 6.0);
    let air = |s: &Server| s.cool.air[&key(at(0, 0, 0))];
    ticks(&mut s);
    let open = air(&s);
    // (with its work in it and a pump that has its vacuum, it wants power first, as its filters would; then all it wants is clean air)
    put(&mut s, &[(at(-1, 0, 0), "vacuum pump")]);
    let mut f = Furnace::default();
    (f.slots[IN], f.slots[IN2], f.slots[engine::furnace::IN3]) = (stack("silicon wafer", 4), stack("gold nugget", 4), stack("plastic", 4));
    s.furnaces.insert(key(at(0, 0, 0)), f);
    let says = |s: &mut Server| {
        s.cool.pa.insert(key(at(-1, 0, 0)), 0.5);
        match s.does(at(0, 0, 0)) {
            Some(crate::factory::Does::Waits(why, _)) => why.needs(None),
            _ => String::new(),
        }
    };
    wait(&mut s, 1.0);
    let dark = says(&mut s);
    assert!(dark.contains("power"), "a dark clean room is no dust: {dark}");
    put(&mut s, &[(at(-1, 0, 1), "electric flywheel")]);
    wait(&mut s, 1.0);
    assert_eq!(says(&mut s), "Needs clean air: seal it in a room with an air filter");
    put(&mut s, &walls);
    ticks(&mut s);
    let shut = air(&s);
    put(&mut s, &[(at(-1, -2, 0), "electric flywheel"), (at(-1, -1, 0), "air filter"), (at(-1, 1, 0), "air filter")]);
    ticks(&mut s);
    let clean = air(&s);
    assert!(!says(&mut s).contains("clean air"), "{}", says(&mut s));
    println!("open {open:.3e} ({:.2}), shut {shut:.3e} ({:.2}), filtered {clean:.3e} ({:.3})", co::good(open), co::good(shut), co::good(clean));
    assert!(co::good(open) < 0.05 && co::good(shut) > co::good(open) && co::good(shut) < 0.2 && co::good(clean) > 0.99);
    let g = s.gauge(at(2, 1, 3)).unwrap();
    assert!(g.air.is_some_and(|a| a.0 <= 5.5 && a.1 > 0.99) && g.pa.is_some(), "a body cell reads as its fab and its pump: {g:?}");
    // a wall opened: the open air again
    put(&mut s, &[(at(hi.x, 0, 1), "air")]);
    ticks(&mut s);
    assert!(co::good(air(&s)) < 0.05);
    // dug at a body cell, the fab goes whole
    let mut dug = vec![(at(2, 1, 3), AIR)];
    s.world.set_block(at(2, 1, 3), AIR);
    s.fabs(&mut dug);
    assert!(body.iter().all(|c| s.world.block(*c) == AIR), "the whole fab gone");
    assert!(s.cool.fabs.is_empty());
}

/// The cost of the second of cooling in a base: 40 electrolysers and pumps at work, a fab in a room, a hundred radiators and a tower;
/// the mean tick's cooling time on stderr. Run: `cargo test --profile play -p server cooling_costs -- --ignored --nocapture`.
#[test]
#[ignore]
fn cooling_costs_in_a_base() {
    let mut s = baked();
    let at = over_land(&s);
    let mut v: Vec<(Block, &str)> = Vec::new();
    for k in 0..40 {
        v.extend([(at(2 * k, 0, 0), "electrolyser"), (at(2 * k, 1, 0), "electric flywheel"), (at(2 * k, 2, 0), "vacuum pump"), (at(2 * k, -1, 0), "radiator"), (at(2 * k, -2, 0), "radiator")]);
    }
    v.push((at(0, 10, 0), "chip fab"));
    put(&mut s, &v);
    for k in 0..40 {
        let mut f = Furnace::default();
        (f.slots[IN], f.slots[IN2]) = (stack("sulfuric acid", 16), stack("copper ingot", 64));
        s.furnaces.insert(key(at(2 * k, 0, 0)), f);
    }
    wait(&mut s, 10.0);
    let t0 = std::time::Instant::now();
    let (n, mut worst) = (600, 0.0f64);
    for _ in 0..n {
        s.tick += 1;
        let t = std::time::Instant::now();
        s.cooling();
        worst = worst.max(t.elapsed().as_secs_f64());
    }
    eprintln!("cooling: {:.1} us a tick on average, {:.0} us the worst ({} machines warm)", t0.elapsed().as_secs_f64() * 1e6 / n as f64, worst * 1e6, s.cool.heat.len());
    let t = std::time::Instant::now();
    for _ in 0..20 {
        std::hint::black_box(s.fab_air(at(0, 10, 0)));
    }
    eprintln!("an open-air fab's look: {:.0} us", t.elapsed().as_secs_f64() * 1e6 / 20.0);
}

/// The chip fab items lying loose in `s`.
fn fabs_lying(s: &Server) -> u32 {
    loose_at(s).iter().filter(|l| l.2.item == BLOCKS.id("chip fab")).map(|l| l.2.n as u32).sum()
}

/// A fab one cell from a face's seam: its body would leave the face, so it comes back out and nothing is written past the seam.
#[test]
fn a_chip_fab_by_a_face_seam_comes_back_out() {
    let mut s = baked();
    let (_, under) = on_land(&s);
    let n = s.world.bodies[under.body as usize].n;
    let b = Block { pos: glam::IVec3::new(n - 1, under.pos.y, under.pos.z + 8), ..under };
    put(&mut s, &[(b, "chip fab")]);
    assert!(s.world.block(b) == AIR && s.cool.fabs.is_empty() && fabs_lying(&s) == 1, "{} {:?}", fabs_lying(&s), s.cool.fabs);
}

/// A fab on a body not loaded (Luna after a restart) reads as air there: it stays known, its body not taken away.
#[test]
fn a_chip_fab_on_an_unloaded_body_stays_known() {
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, channel().1);
    let i = (0..s.world.lazy.len()).find(|i| s.world.lazy[*i].is_some()).expect("a lazy body");
    s.world.lazy[i].as_mut().unwrap().loaded = false;
    let b = Block { body: i as _, face: 0, pos: glam::IVec3::new(5, 5, 5) };
    s.cool.fabs.insert(key(b));
    s.fabs(&mut Vec::new());
    assert!(s.cool.fabs.contains(&key(b)) && s.vacuum(b).is_none());
}

/// Whatever takes a fab, one fab comes back: a body cell gone with no drop (lava, a meteor), or the fab and a body cell dug together.
#[test]
fn a_chip_fab_comes_back_once_whatever_takes_it() {
    let mut s = baked();
    let at = over_land(&s);
    put(&mut s, &[(at(0, 0, 0), "chip fab")]);
    let cells = crate::cooling::fab_cells(at(0, 0, 0), BLOCKS.id("chip fab"));
    put(&mut s, &[(cells[5], "air")]);
    assert!(s.world.block(at(0, 0, 0)) == AIR && fabs_lying(&s) == 1, "{}", fabs_lying(&s));
    // dug by a survival player, the fab and the body cell beside it in one shape
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let f = Block { pos: under.pos + glam::IVec3::new(2, 2, 3), ..under };
    put(&mut s, &[(f, "chip fab")]);
    let cells = crate::cooling::fab_cells(f, BLOCKS.id("chip fab"));
    assert!(s.cool.fabs.contains(&key(f)));
    let shape = Shape { min: f.pos.min(cells[1].pos), max: f.pos.max(cells[1].pos), ..Shape::one(f) };
    l.send(ToServer::Dig(Some(shape)));
    s.tick();
    let need = edit::dig_time_with(&s.world, &shape, None) * 1.1;
    wait(&mut s, need);
    l.send(ToServer::Edit { seq: 1, shape, material: AIR, put: None });
    wait(&mut s, 1.0);
    let got: u32 = s.clients[0].slots.iter().flatten().filter(|x| x.item == BLOCKS.id("chip fab")).map(|x| x.n as u32).sum();
    assert!(s.world.block(f) == AIR && got + fabs_lying(&s) == 1, "{got} in hand, {} lying", fabs_lying(&s));
}

/// A fab's footprint must be clear: a stack lying in it, and it comes back out.
#[test]
fn a_chip_fab_needs_its_footprint_clear() {
    let mut s = baked();
    let at = over_land(&s);
    s.lay(at(2, 1, 2), vec![Stack::new(ITEMS.named("stick").unwrap(), 1)], (0, 0));
    put(&mut s, &[(at(0, 0, 0), "chip fab")]);
    assert!(s.world.block(at(0, 0, 0)) == AIR && s.cool.fabs.is_empty());
}

/// [draft] The developer, 2026-12-18: a save keeps the casings' heat and the pumps' pressure. A hot arc furnace loaded is as hot, and a
/// seconds on still near it; a pumped-down vacuum pump loaded is as low, and far under the air two seconds on; a save without the tail loads with the air's heat and pressure.
#[test]
fn heat_and_vacuum_survive_save_and_load() {
    let mut s = baked();
    let at = over_land(&s);
    let r = pot_run(&mut s, "arc furnace", 4, &[("quartz", 50), ("coke", 32)], 300);
    let (hot, k) = (r.last().unwrap().1, key(at(0, 0, 0)));
    assert!(hot > co::HOT, "{hot}");
    let pump = at(0, 6, 0);
    put(&mut s, &[(pump, "vacuum pump"), (at(0, 7, 0), "electric flywheel")]);
    let mut f = Furnace::default();
    f.slots[IN] = stack("open tube", 4);
    s.furnaces.insert(key(pump), f);
    wait(&mut s, 60.0);
    let pa = s.cool.pa.get(&key(pump)).copied().unwrap();
    assert!(pa < 50_000.0, "pumped down: {pa}");
    let save = s.snapshot();
    let mut back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.cool.heat.get(&k).copied(), s.cool.heat.get(&k).copied(), "the furnace's heat");
    assert_eq!(back.cool.pa.get(&key(pump)).copied(), Some(pa), "the pump's pressure");
    assert_eq!(back.hash(), Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1).hash());
    wait(&mut back, 2.0);
    let (h, p) = (back.cool.heat.get(&k).copied().unwrap_or(0.0), back.cool.pa.get(&key(pump)).copied().unwrap_or(f64::MAX));
    assert!(h > hot - 10.0 && p < 10_000.0, "kept a second on (no more than 2 s of leak): {h} C, {p} Pa (saved {hot} C, {pa} Pa)");
    let mut old = save;
    old.cooling = Default::default();
    let old = Server::from_save(Save::from_bytes(&old.to_bytes()).unwrap(), channel().1);
    assert!(old.cool.heat.is_empty() && old.cool.pa.is_empty(), "a save without the tail starts at the air's");
}

/// [draft] Cryolite (the developer, 2026-12-18): the smelter splits alumina only in a bath of it. With alumina and coke and no cryolite it
/// stands warm and makes nothing; given a charge of two, a batch of 8 alumina takes one of them and gives 32 ingots.
#[test]
fn the_smelter_needs_its_cryolite_bath_and_uses_it_slowly() {
    let mut s = baked();
    let at = over_land(&s);
    pot_run(&mut s, "aluminium smelter", 16, &[], 0);
    let k = key(at(0, 0, 0));
    let mut f = Furnace::default();
    (f.slots[IN], f.slots[IN2]) = (stack("alumina", 16), stack("coke", 16));
    s.furnaces.insert(k, f);
    wait(&mut s, 300.0);
    let f = s.furnaces.get(&k).cloned().unwrap_or_default();
    assert!(f.slots[OUT].is_none() && f.slots[IN].is_some_and(|x| x.n == 16), "no aluminium without a bath: {f:?}");
    s.furnaces.get_mut(&k).unwrap().slots[IN3] = stack("cryolite", 2);
    wait(&mut s, 180.0);
    let f = s.furnaces.get(&k).cloned().unwrap_or_default();
    let n = |k: usize| f.slots[k].map_or(0, |x| x.n);
    println!("after 180 s with the bath: {} alumina, {} cryolite, {} ingots", n(IN), n(IN3), n(OUT));
    assert!(f.slots[OUT].is_some_and(|x| x.item == ITEMS.named("aluminium ingot").unwrap() && x.n == 32), "{f:?}");
    assert_eq!((n(IN), n(IN3)), (8, 1), "8 alumina and 1 cryolite a batch");
}

/// A pump dug with the last machine leaves no pressure behind: the second of cooling forgets it though nothing else is left to cool.
#[test]
fn a_dug_pump_leaves_no_pressure_behind() {
    let mut s = baked();
    let at = over_land(&s);
    put(&mut s, &[(at(0, 0, 0), "vacuum pump"), (at(0, 1, 0), "electric flywheel")]);
    wait(&mut s, 3.0);
    assert!(s.cool.pa.contains_key(&key(at(0, 0, 0))), "an idle pump holds the air's pressure");
    put(&mut s, &[(at(0, 0, 0), "air"), (at(0, 1, 0), "air")]);
    wait(&mut s, 3.0);
    assert!(s.cool.pa.is_empty(), "{:?}", s.cool.pa);
}

/// An ammonia radiator on a hot electrolyser's side carries its heat off with no water and no pipe, and it runs at full speed.
#[test]
fn an_ammonia_radiator_cools_a_machine_without_water() {
    let mut s = baked();
    let at = over_land(&s);
    let mut cells = vec![(at(0, 0, 0), "electrolyser"), (at(0, 1, 0), "electric flywheel"), (at(0, 2, 0), "electric flywheel"), (at(0, 3, 0), "electric flywheel")];
    cells.push((at(1, 0, 0), "ammonia radiator"));
    put(&mut s, &cells);
    let k = key(at(0, 0, 0));
    for _ in 0..20 {
        let f = s.furnaces.entry(k).or_default();
        (f.slots[IN], f.slots[IN2], f.slots[OUT]) = (stack("sulfuric acid", 16), stack("copper ingot", 64), None);
        wait(&mut s, 30.0);
    }
    let (t, drawn) = (s.cool.heat[&k], s.cool.drawn[&k]);
    println!("one ammonia radiator: {t:.0} C, drawing {drawn:.2}");
    assert!(t < co::HOT && drawn > 0.99, "{t} {drawn}");
}

/// It carries heat out alone: at Mercury's noon a cold casing with one on it warms no faster than a bare one.
#[test]
fn an_ammonia_radiator_lets_no_heat_in() {
    let mut s = baked();
    let at = over_land(&s);
    put(&mut s, &[(at(0, 0, 0), "electrolyser"), (at(1, 0, 0), "ammonia radiator"), (at(8, 0, 0), "electrolyser")]);
    let ks = [key(at(0, 0, 0)), key(at(8, 0, 0))];
    for k in ks {
        s.cool.heat.insert(k, -60.0);
    }
    wait(&mut s, 5.0);
    let t = ks.map(|k| s.cool.heat[&k]);
    assert!(t[0] > -60.0 && (t[0] - t[1]).abs() < 0.1, "{t:?}");
}
