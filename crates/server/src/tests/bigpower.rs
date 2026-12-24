//! [draft] Big power (docs/plans/electric-to-space.md): generators that burn their own fuel at the share asked of them, and the reactor.
use super::*;
use engine::furnace::{FUEL, OUT};
use engine::recipes::RECIPES;

fn stack(n: &str, k: u16) -> Option<Stack> {
    Some(Stack::new(ITEMS.named(n).unwrap(), k))
}

/// Edits every system notes, as the tick would.
fn put(s: &mut Server, v: &[(Block, &str)]) {
    let mut edits: Vec<(Block, u16)> = v.iter().map(|(b, n)| (*b, BLOCKS.id(n))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.boilers(&mut edits);
    s.note_power(&edits);
    s.note_shafts(&edits);
    s.note_pipes(&edits);
}

/// The multiblock `name`, built of its placed pieces with its heart at `at(0, 0, 0)`, high in the air over the land.
fn built(s: &mut Server, name: &str) -> impl Fn(i32, i32, i32) -> Block {
    let (_, under) = on_land(s);
    let at = move |x: i32, y: i32, z: i32| Block { pos: under.pos + glam::IVec3::new(x, y, z + 8), ..under };
    let p = engine::multiblocks::MULTIBLOCKS.named(name).unwrap();
    let v: Vec<(Block, &str)> = p.cells(0).map(|(d, ps)| (at(d.x, d.y, d.z), BLOCKS.get(ps[0].placed(0)).unwrap().name.as_str())).collect();
    put(s, &v);
    assert_eq!(s.world.block(at(0, 0, 0)), BLOCKS.id(name), "it formed");
    at
}

/// A diesel generator with a can in it lights itself when a heater on its network asks for power, and burns by what is asked.
#[test]
fn a_diesel_generator_starts_itself_and_burns_what_is_asked() {
    let mut s = Server::baked(256, 128, 5, channel().1);
    let (_, under) = on_land(&s);
    let at = |x: i32| Block { pos: under.pos + glam::IVec3::new(x, 0, 8), ..under };
    put(&mut s, &[(at(0), "diesel generator")]);
    let k = key(at(0));
    s.furnaces.entry(k).or_default().slots[FUEL] = stack("diesel", 4);
    wait(&mut s, 20.0);
    assert!(!s.furnaces[&k].burning(), "nothing asks: it stands");
    put(&mut s, &[(at(1), "electric heater")]);
    wait(&mut s, 30.0);
    let (f, share) = (s.furnaces[&k].clone(), s.elec.share(key(at(1))));
    println!("burn {:.0} s, {:.0} C, the heater's share {share:.2}, asked {:.2}", f.burn, f.heat, s.elec.asked(k));
    assert!(f.burning() && f.slots[FUEL].unwrap().n == 3 && share > 0.99);
    let was = f.burn;
    wait(&mut s, 20.0);
    let used = (was - s.furnaces[&k].burn) / 20.0;
    assert!(used > 0.05 && used < 0.5, "a small load burns a small share of its fuel: {used}");
}

/// Units of smoke in the planet's air and washed out of it.
fn smoke(s: &Server) -> u32 {
    let a = s.weather.as_ref().unwrap().state();
    a.dirt.iter().chain(&a.dirt_down).sum()
}

/// A steam plant forms, burns coal, gives its power off any wall, and its smoke is in the air.
#[test]
fn a_steam_plant_powers_a_load_on_its_wall() {
    let mut s = Server::baked(256, 128, 5, channel().1);
    let at = built(&mut s, "steam plant");
    let k = key(at(0, 0, 0));
    s.furnaces.entry(k).or_default().slots[FUEL] = stack("coal lump", 8);
    put(&mut s, &[(at(4, 0, 0), "electric heater")]);
    wait(&mut s, 90.0);
    println!("{:.0} C, share {:.2}", s.furnaces[&k].heat, s.elec.share(key(at(4, 0, 0))));
    assert!(s.furnaces[&k].burning() && s.elec.share(key(at(4, 0, 0))) > 0.99);
    println!("{} units of smoke", smoke(&s));
    assert!(smoke(&s) > 0, "coal smokes");
}

/// The reactor burns its rods alone, leaves each spent, takes no coal and no air, and doses who stands at its front, not who stands behind it.
#[test]
fn a_reactor_burns_rods_leaves_them_spent_and_radiates_forward() {
    let mut s = Server::baked(256, 128, 5, channel().1);
    let at = built(&mut s, "uranium reactor");
    let k = key(at(0, 0, 0));
    let def = RECIPES.furnace(s.world.block(at(0, 0, 0))).unwrap();
    assert!(def.fuel(&RECIPES, ITEMS.named("coal lump").unwrap()).is_none() && def.fuel(&RECIPES, ITEMS.named("uranium rod").unwrap()).is_some());
    assert!(RECIPES.furnace(BLOCKS.id("campfire")).unwrap().fuel(&RECIPES, ITEMS.named("uranium rod").unwrap()).is_none(), "no rod in a campfire");
    s.furnaces.entry(k).or_default().slots[FUEL] = stack("uranium rod", 1);
    put(&mut s, &[(at(5, 0, 0), "electric heater")]);
    wait(&mut s, 90.0);
    let f = &s.furnaces[&k];
    assert!(f.burning() && f.slots[FUEL].is_none() && f.slots[OUT] == stack("spent uranium rod", 1), "{:?}", f.slots);
    assert!(s.elec.share(key(at(5, 0, 0))) > 0.99);
    assert_eq!(smoke(&s), 0, "a rod gives no smoke");
    let dose = |b: Block| engine::radiation::reactor(&s.world, s.world.block_centre(b), at(0, 0, 0));
    let (front, back) = (dose(at(-3, 0, 0)), dose(at(7, 0, 0)));
    println!("front {front:.3} mSv/s, back {back:.2e}");
    assert!(front > 1.0 && back < 0.001);
}

/// A radioisotope generator gives its half kilowatt with nothing at all.
#[test]
fn a_radioisotope_generator_needs_nothing() {
    let mut s = Server::baked(256, 128, 5, channel().1);
    let (_, under) = on_land(&s);
    let at = |x: i32| Block { pos: under.pos + glam::IVec3::new(x, 0, 8), ..under };
    put(&mut s, &[(at(0), "radioisotope generator"), (at(1), "electric lamp")]);
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(at(1)), BLOCKS.id("electric lamp lit"));
}

/// What a large factory's networks cost the server ([draft], docs/perf-debt.md): `n` machines in rows of 20 cable cells with a machine on both sides of
/// each, a rung of cable between the rows: one network of lathes at work, lamps, generators that burn, flywheels, and heaters. `FACTORY=lamps` runs one of
/// them, `ROWS=25` one size; `LAPS=1` gives each part's mean. Numbers, no bound.
#[test]
#[ignore = "a measurement"]
fn cost_of_a_factorys_network() {
    use super::power::machines_at;
    use engine::furnace::{Furnace, IN};
    let kinds: [(&str, &[&str]); 3] = [("factory", &["lathe", "lathe", "crusher", "electric lamp", "lathe", "diesel generator", "lathe", "electric flywheel"]), ("lamps", &["electric lamp", "electric lamp", "electric lamp", "electric flywheel"]), ("heaters", &["electric heater", "electric heater", "electric heater", "electric flywheel"])];
    let only = |name: &str, v: &str| std::env::var(name).is_ok_and(|o| o != v);
    for (what, these) in kinds.into_iter().filter(|k| !only("FACTORY", k.0)) {
        for rows in [3, 25, 100].into_iter().filter(|r| !only("ROWS", &r.to_string())) {
            let (mut s, l) = server_with(1);
            let mut put: Vec<(i32, i32, i32, &str)> = Vec::new();
            for r in 0..rows {
                let (y, z) = (3 * (r % 25) - 36, 4 * (r / 25) + 12);
                for x in 0..20 {
                    put.push((x, y, z, "bus bar"));
                    put.push((x, y + 1, z, these[(x as usize + r as usize) % these.len()]));
                    put.push((x, y - 1, z, these[(x as usize + r as usize + 3) % these.len()]));
                }
                // the rung to the next row and the next floor, at the rows' end
                (-1..2).for_each(|k| put.push((-1, y + k, z, "bus bar")));
                if r % 25 == 0 && r > 0 {
                    (1..4).for_each(|k| put.push((-1, y, z - k, "bus bar")));
                }
            }
            let b = machines_at(&mut s, &l[0], &put);
            for (&c, p) in b.iter().zip(&put) {
                let mut f = Furnace::default();
                match p.3 {
                    "lathe" => f.slots[IN] = Some(Stack::new(ITEMS.named("steel ingot").unwrap(), 64)),
                    "crusher" => f.slots[IN] = Some(Stack::new(ITEMS.named("chalcopyrite rubble").unwrap(), 64)),
                    "diesel generator" => f.slots[FUEL] = Some(Stack::new(ITEMS.named("diesel").unwrap(), 1)),
                    _ => continue,
                }
                s.furnaces.insert(key(c), f);
            }
            wait(&mut s, 3.0);
            // (each part's mean over the ticks, on stderr at the end)
            s.laps = std::env::var_os("LAPS").map(|_| Laps::default());
            let (mut step, mut idle) = (Vec::new(), Vec::new());
            for _ in 0..8 * TICK_HZ as u32 {
                let t = std::time::Instant::now();
                s.tick();
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                if s.elec.t == s.world.time { step.push(ms) } else { idle.push(ms) }
            }
            step.sort_by(f64::total_cmp);
            idle.sort_by(f64::total_cmp);
            eprintln!("{what} {} machines, {} cells, {} at work: the step's tick {:.2} ms (most {:.2}), any other {:.2} (most {:.2}); gas cells {}", 40 * rows, b.len(), s.elec.working().count(), step[step.len() / 2], step[step.len() - 1], idle[idle.len() / 2], idle[idle.len() - 1], s.gas.len());
        }
    }
}

/// A diesel generator and a heater 28 m from the player: in a shut room their smoke and heat gather; out in the open
/// they make no air cells at all, and do within a player's reach (`gas::Watched`). (The far room is some 6 C cooler than the same
/// room beside the player: a burning machine's shell heats the air only within `REACH`, `fires_near`, ADR 0303.)
#[test]
fn a_far_shut_room_fills_with_smoke_and_warmth_and_the_open_air_costs_nothing() {
    use super::power::machines_at;
    let run = |shut: bool, by: bool| {
        let x0 = 18;
        let (mut s, l) = server_with(1);
        let mut put = vec![(x0, 0, 8, "diesel generator"), (x0 + 1, 0, 8, "electric heater")];
        if shut {
            for (x, y, z) in (-2..=3i32).flat_map(|x| (-2..=2i32).flat_map(move |y| (7..=11).map(move |z| (x, y, z)))) {
                if x == -2 || x == 3 || y.abs() == 2 || z == 7 || z == 11 {
                    put.push((x0 + x, y, z, "stone"));
                }
            }
        }
        let b = machines_at(&mut s, &l[0], &put);
        if by {
            s.clients[0].phys.pos = s.world.block_centre(Block { pos: b[0].pos - glam::IVec3::X * 6, ..b[0] });
        }
        s.furnaces.entry(key(b[0])).or_default().slots[FUEL] = stack("diesel", 4);
        wait(&mut s, 60.0);
        assert!(s.furnaces[&key(b[0])].burning() && s.elec.share(key(b[1])) > 0.99);
        let over = Block { pos: b[1].pos + glam::IVec3::Z, ..b[1] };
        let (far, p) = (s.world.block_centre(b[1]).distance(s.clients[0].phys.pos), s.gas.probe(World::col(over), over.pos.z));
        (far, s.gas.len(), s.gas.warm(2.0).len(), p.map_or(0.0, |p| p.t - 273.15), s.gas.breath_at(World::col(over), over.pos.z).map_or(0.0, |b| b.2 * 1e6))
    };
    let (shut, beside, open, near) = (run(true, false), run(true, true), run(false, false), run(false, true));
    println!("(m, cells, those 2 K warmer than the air outside, C over the heater, mg/m3 of smoke): shut {shut:?}, beside the player {beside:?}, open {open:?}, near {near:?}");
    assert!(shut.0 > 24.0 && shut.0 < 40.0 && near.0 < 24.0, "{} {}", shut.0, near.0);
    assert!(shut.2 * 4 > shut.1 * 3 && shut.4 > 50.0, "it gathers in the room");
    assert!(beside.2 * 4 > beside.1 * 3 && beside.4 > 30.0, "and beside the player");
    assert_eq!(open.1, 0, "gone in the sky");
    assert!(near.1 > 10, "near the player it is followed");
}
