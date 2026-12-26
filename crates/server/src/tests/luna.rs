//! [draft] Luna's industry (`server::luna`): the harvester, the extractor and the reactors.
use super::power::machines_at;
use super::*;
use engine::furnace::{Furnace, IN, OUT};

fn stack(n: &str, k: u16) -> Slot {
    Some(Stack::new(ITEMS.named(n).unwrap(), k))
}

fn held(s: &Server, b: Block, n: &str) -> u16 {
    s.chests.get(&key(b)).map_or(0, |c| c.iter().flatten().filter(|t| t.item == ITEMS.named(n).unwrap()).map(|t| t.n).sum())
}

/// A harvester on a charged flywheel strips the dust round it, layers and all, into the chest behind it, but no dust with something on it and
/// no rock; one with no power strips nothing.
#[test]
fn a_harvester_strips_the_dust_round_it_into_the_chest_behind() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 1, 1, "electric flywheel"), (0, 0, 1, "regolith harvester 2"), (1, 0, 1, "chest")];
    let dust = [(-4, 0, 1), (-4, 0, 0), (-4, 1, 0), (5, 3, -1)];
    put.extend(dust.map(|(x, y, z)| (x, y, z, "mare regolith")));
    put.extend([(-6, 0, 0, "regolith"), (-6, 0, 1, "chest"), (-5, 2, 0, "stone"), (0, 0, 0, "regolith")]);
    let b = machines_at(&mut s, &l[0], &put);
    let at = |x: i32, y: i32, z: i32| b[put.iter().position(|p| (p.0, p.1, p.2) == (x, y, z)).unwrap()];
    wait(&mut s, 20.0);
    for (x, y, z) in dust {
        assert_eq!(s.world.block(at(x, y, z)), AIR, "stripped {x} {y} {z}");
    }
    assert_eq!(held(&s, at(1, 0, 1), "mare regolith"), 4, "into the chest behind");
    assert_eq!(s.world.block(at(-6, 0, 0)), BLOCKS.id("regolith"), "a chest stands on it");
    assert_eq!(s.world.block(at(0, 0, 0)), BLOCKS.id("regolith"), "its own footing");
    assert_eq!(s.world.block(at(-5, 2, 0)), BLOCKS.id("stone"), "no rock");
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "regolith harvester"), (4, 0, 0, "regolith")]);
    wait(&mut s, 5.0);
    assert_eq!(s.world.block(b[1]), BLOCKS.id("regolith"), "no power, no strip");
}

/// The reactors formed, their pattern laid at turn 0, `loads` against their walls, `fuel` in the heart: the server and the heart's cell.
fn reactor(name: &str, wall: &str, loads: &[(i32, i32, i32, &str)], fuel: Option<&str>) -> (Server, Vec<Block>) {
    let (mut s, l) = server_with(1);
    let p = engine::multiblocks::MULTIBLOCKS.named(name).unwrap();
    let mut put: Vec<(i32, i32, i32, &str)> = p.cells(0).map(|(d, _)| (d.x, d.y + 2, d.z, if d == glam::IVec3::ZERO { name } else { wall })).collect();
    let n = put.len();
    put.extend(loads);
    let mut b = machines_at(&mut s, &l[0], &put);
    let heart = put.iter().position(|q| q.3 == name).unwrap();
    if let Some(f) = fuel {
        let mut u = Furnace::default();
        u.slots[IN] = stack(f, 2);
        s.furnaces.insert(key(b[heart]), u);
    }
    let mut out = vec![b[heart]];
    out.extend(b.drain(n..));
    (s, out)
}

/// A thorium reactor lights a lamp on its wall by its rod alone, no shaft and no sun, and burns the rod only for the share it is asked;
/// with no rod it gives nothing.
#[test]
fn a_thorium_reactor_burns_its_rod_only_for_what_it_is_asked() {
    let lamp = [(1, 0, 0, "electric lamp")];
    let (mut s, b) = reactor("thorium reactor", "shielded wall", &lamp, Some("thorium fuel rod"));
    wait(&mut s, 20.0);
    assert_eq!(s.world.block(b[1]), BLOCKS.id("electric lamp lit"), "lit");
    let work = s.furnaces[&key(b[0])].work;
    // (60 W of 100 kW: under a hundredth of a second of the rod's work in 20)
    assert!(work > 0.0 && work < 0.2, "{work}");
    let (mut s, b) = reactor("thorium reactor", "shielded wall", &lamp, None);
    wait(&mut s, 5.0);
    assert_eq!(s.world.block(b[1]), BLOCKS.id("electric lamp"), "no rod, no light");
}

/// A thorium reactor asked for all it has heats past 60 C and slows, and gives some 60 to 100 kW still; its rod burns as fast as it gives.
#[test]
fn a_thorium_reactor_at_full_load_heats_and_slows() {
    // (twelve all but empty flywheels take 10 kW each)
    let loads: Vec<(i32, i32, i32, &str)> = (0..12).map(|k| (k % 3, if k / 3 % 2 == 0 { 0 } else { 4 }, k / 6, "electric flywheel")).collect();
    let (mut s, b) = reactor("thorium reactor", "shielded wall", &loads, Some("thorium fuel rod"));
    let empty: Vec<(Block, f64)> = b[1..].iter().map(|c| (*c, 1.0)).collect();
    s.restore_charges(&empty);
    wait(&mut s, 60.0);
    let (made, work) = (s.power_ledger().made, s.furnaces[&key(b[0])].work);
    assert!(made > 5.0e6 && made <= 6.1e6, "a minute of 100 kW: {made} J");
    assert!((work as f64 - made / 1.0e5).abs() < 4.0, "{work} s of its rod for {made} J");
    for _ in 0..10 {
        s.restore_charges(&empty);
        wait(&mut s, 60.0);
    }
    let heat = s.cool.heat[&key(b[0])];
    println!("thorium reactor at full load: {heat:.0} C");
    assert!(heat > engine::cooling::HOT && heat < engine::cooling::CUT, "{heat}");
    assert!(s.furnaces[&key(b[0])].slots[OUT].is_some_and(|o| o.item == ITEMS.named("spent fuel rod").unwrap()), "a rod spent");
}

/// A fusion reactor gives an aluminium smelter's load twice over through superconducting cable that stays whole.
#[test]
fn a_fusion_reactor_gives_through_superconducting_cable() {
    let mut loads = vec![(5, 2, 0, "superconducting cable"), (6, 2, 0, "superconducting cable")];
    loads.extend((-6..=6).flat_map(|y| [(7, y, 0, "superconducting cable"), (8, y, 0, "electric flywheel"), (7, y, 1, "electric flywheel")]));
    let (mut s, b) = reactor("fusion reactor", "fusion wall", &loads, Some("fusion cell"));
    let empty: Vec<(Block, f64)> = b[1..].iter().filter(|c| s.world.block(**c) == BLOCKS.id("electric flywheel")).map(|c| (*c, 1.0)).collect();
    s.restore_charges(&empty);
    wait(&mut s, 30.0);
    let l = s.power_ledger();
    assert!(l.charged > 26.0 * 10_000.0 * 27.0, "26 flywheels at 10 kW: {l:?}");
    assert!(l.lost < l.charged * 1e-3, "next to no loss: {l:?}");
    assert_eq!(s.world.block(b[1]), BLOCKS.id("superconducting cable"), "unmelted");
}

/// The extractor works with no pump on Luna, whose vacuum is free, and waits at home.
#[test]
fn an_extractor_works_in_lunas_own_vacuum_and_waits_at_home() {
    let run = |luna: bool| {
        let (mut s, l) = server_with(1);
        if luna {
            l[0].send(ToServer::Chat("/goto luna".into()));
            wait(&mut s, 3.0);
        }
        let b = if luna {
            let under = s.world.block_at(s.clients[0].phys.pos);
            let at = |x: i32, z: i32| Block { pos: under.pos + glam::IVec3::new(x, 0, z + 6), ..under };
            // (under a roof: in Luna's shade)
            let edits = [(at(0, 0), BLOCKS.id("electric flywheel")), (at(1, 0), BLOCKS.id("helium extractor")), (at(2, 0), BLOCKS.id("electric flywheel")), (at(0, 1), BLOCKS.id("stone")), (at(1, 1), BLOCKS.id("stone")), (at(2, 1), BLOCKS.id("stone"))];
            for &(b, m) in &edits {
                s.world.set_block(b, m);
            }
            s.note_power(&edits);
            s.restore_charges(&[(edits[0].0, 9.0e6), (edits[2].0, 9.0e6)]);
            edits[1].0
        } else {
            machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "helium extractor"), (2, 0, 0, "electric flywheel")])[1]
        };
        let mut f = Furnace::default();
        f.slots[IN] = stack("mare regolith", 16);
        s.furnaces.insert(key(b), f);
        wait(&mut s, 60.0);
        s.furnaces[&key(b)].slots[OUT].map_or(0, |o| o.n)
    };
    assert_eq!((run(true), run(false)), (16, 0));
}

/// On Luna, in a stone room with a habitat air unit in its wall, an ape with no suit stays whole and feels 20 C; the wall opened, the air is
/// gone and the vacuum hurts; closed again, the room is filled anew out of the tank.
#[test]
fn a_habitat_air_unit_keeps_a_sealed_room_on_luna_breathable() {
    let (mut s, l) = server_with(1);
    l[0].send(ToServer::Chat("/goto luna".into()));
    s.tick();
    // (the test's Luna is 32 columns a face: its middle, clear of an edge, where no room seals)
    let land = s.world.block_at(s.clients[0].phys.pos);
    let mid = s.world.block_centre(Block { pos: glam::IVec3::new(15, 15, land.pos.z), ..land }) - s.world.bodies[land.body as usize].centre;
    let feet = s.world.air_over_ground(land.body as usize, mid.normalize());
    let at = |x: i32, y: i32, z: i32| Block { pos: feet.pos + glam::IVec3::new(x, y, z), ..feet };
    let (stone, mut edits) = (BLOCKS.id("stone"), Vec::new());
    for z in -1..=3 {
        for y in -2..=2 {
            for x in -2i32..=2 {
                let shell = x.abs() == 2 || (y as i32).abs() == 2 || z == -1 || z == 3;
                edits.push((at(x, y, z), if shell { stone } else { AIR }));
            }
        }
    }
    let (unit, wheel, hole) = (at(2, 0, 1), at(3, 0, 1), at(-2, 0, 1));
    edits.extend([(unit, BLOCKS.id("habitat air unit")), (wheel, BLOCKS.id("electric flywheel"))]);
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    s.restore_charges(&[(wheel, 9.0e6)]);
    let mut tank = vec![None; items::CHEST_SLOTS];
    tank[0] = stack("oxygen tank", 1);
    s.chests.insert(key(unit), tank);
    let up = phys::up(&s.world, s.world.block_centre(feet));
    s.clients[0].phys.pos = s.world.block_centre(feet) - up * 0.49;
    l[0].send(ToServer::Input(Input::default()));
    wait(&mut s, 3.0);
    let (hurt, room) = (s.clients[0].vitals.health, s.world.rooms.len());
    let left = |s: &Server| s.chests[&key(unit)][0].unwrap().payload;
    let one = left(&s);
    assert_eq!(s.doing(unit), "Keeps 27 blocks of room in air");
    assert_eq!(room, 27, "3 x 3 x 3 cells");
    assert!((7_560..7_580).contains(&one), "27 m3 at 0.28 kg: {one} g");
    wait(&mut s, 40.0);
    assert!(s.clients[0].vitals.health >= hurt, "breathing: {} from {hurt}", s.clients[0].vitals.health);
    assert!(s.clients[0].felt.is_some_and(|t| (t - 20.0).abs() < 0.1), "{:?}", s.clients[0].felt);
    let breathed = left(&s) - one;
    assert!((15..=20).contains(&breathed), "an ape's 25 g a minute: {breathed} g in 40 s");
    let well = s.clients[0].vitals.health;
    s.world.set_block(hole, AIR);
    wait(&mut s, 12.0);
    assert!(s.world.rooms.is_empty() && s.clients[0].vitals.health < well, "open: the vacuum hurts");
    assert_eq!(s.doing(unit), "Needs a closed room: shut the doors and close every gap");
    s.world.set_block(hole, stone);
    wait(&mut s, 2.0);
    assert_eq!(s.world.rooms.len(), 27);
    assert!(left(&s) >= one * 2 - 20, "filled anew");
    // (a second unit set in its wall is a spare, one in the open is none; and the room is found, full or not)
    assert!(s.beside_kept(at(0, 2, 1)) && !s.beside_kept(at(0, 5, 1)) && s.finds_room(at(0, 2, 1)) && !s.finds_room(at(0, 5, 1)));
    // (what is missing is told in its window: [draft], `doing`)
    s.world.set_block(wheel, AIR);
    s.note_power(&[(wheel, AIR)]);
    wait(&mut s, 2.0);
    assert!(s.doing(unit).starts_with("Needs power"), "{}", s.doing(unit));
    s.chests.remove(&key(unit));
    assert_eq!(s.doing(unit), "Needs an oxygen tank with oxygen in it");
}

/// The lunar armour flies its player at its own speed whatever is asked, burning helium-3; dry it drops, helium-3 in hand fills it, and a
/// plain suit never flies.
#[test]
fn lunar_armour_flies_on_helium_and_is_filled_from_the_hand() {
    let (mut s, l) = server_with(1);
    let (feet, _) = on_land(&s);
    let up = phys::up(&s.world, feet);
    let chest = items::WEAR_AT + 1;
    s.clients[0].phys.pos = feet;
    s.clients[0].input = Some(Input { jump: true, fly: 300.0, ..Default::default() });
    let high = |s: &Server| (s.clients[0].phys.pos - feet).dot(up);
    s.clients[0].slots[chest] = stack("space suit", 1);
    wait(&mut s, 2.0);
    assert!(high(&s) < 3.0, "a plain suit: {}", high(&s));
    s.clients[0].slots[chest] = stack("lunar armour", 1);
    wait(&mut s, 5.0);
    let h = high(&s);
    assert!((45.0..55.0).contains(&h), "5 s at 10 m/s: {h} m");
    let left = |s: &Server| {
        let (k, suit) = items::suit_worn(&s.clients[0].slots).unwrap();
        items::suit_left(&suit, s.clients[0].slots[k].unwrap().payload).1 / suit.battery_j
    };
    assert!((left(&s) - (1.0 - 5.0 / 600.0)).abs() < 0.002, "{}", left(&s));
    // held along the ground it does not slide free of its helium
    let mut low = s.clients[0].phys;
    (low.on_ground, low.vel) = (true, DVec3::ZERO);
    let slide = items::flown(&s.world, &low, &s.clients[0].slots, Input { fly: 10.0, mv: [1.0, 0.0], ..Default::default() });
    assert_eq!(slide.fly, 0.0);
    // dry: it rises on what speed it has, then falls
    let (k, suit) = items::suit_worn(&s.clients[0].slots).unwrap();
    s.clients[0].slots[k].as_mut().unwrap().payload = items::suit_payload(&suit, suit.air_s, 0.0);
    wait(&mut s, 2.5);
    assert!(high(&s) < h - 3.0, "{} from {h}", high(&s));
    // filled from the hand, it flies again
    s.clients[0].slots[0] = stack("helium-3", 70);
    s.clients[0].hand = 0;
    l[0].send(ToServer::Eat);
    s.tick();
    assert_eq!(s.clients[0].slots[0].map(|t| t.n), Some(6));
    let h = high(&s);
    wait(&mut s, 2.0);
    assert!(high(&s) > h + 10.0 && s.clients[0].last.fly == 10.0);
}

/// A mass driver on Luna throws a stack every ten seconds into the catcher with power at home, nothing with its muzzle shut or with the catcher
/// dark, and a full catcher leaves the cargo where it is; one at home, in the air, throws nothing.
#[test]
fn a_mass_driver_throws_lunas_cargo_home() {
    let (mut s, l) = server_with(1);
    let home = machines_at(&mut s, &l[0], &[(0, 0, 0, "cargo catcher"), (1, 0, 0, "electric flywheel")]);
    l[0].send(ToServer::Chat("/creative on".into()));
    l[0].send(ToServer::Chat("/goto luna".into()));
    s.tick();
    let feet = s.world.block_at(s.clients[0].phys.pos);
    let n = s.world.bodies[feet.body as usize].n;
    let at = |x: i32, y: i32, z: i32| Block { pos: glam::IVec3::new(n / 2 - 8 + x, n / 2 + y, feet.pos.z + 10 + z), ..feet };
    let wheels: Vec<Block> = (1..=8).flat_map(|x| [at(x, 1, 0), at(x, -1, 0)]).collect();
    let mut edits = vec![(at(0, 0, 0), BLOCKS.id("mass driver"))];
    edits.extend(wheels.iter().map(|b| (*b, BLOCKS.id("electric flywheel"))));
    edits.extend((1..=8).map(|x| (at(x, 0, 0), BLOCKS.id("driver rail"))));
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    s.tick();
    assert_eq!((s.world.block(at(0, 0, 0)), s.world.block(at(8, 0, 0))), (BLOCKS.id("mass driver"), BLOCKS.id("driver rail")), "whole");
    let charge = |s: &mut Server| s.restore_charges(&wheels.iter().chain([&home[1]]).map(|b| (*b, 9.0e6)).collect::<Vec<_>>());
    let mut hold = vec![None; items::CHEST_SLOTS];
    (hold[0], hold[1]) = (stack("helium-3", 64), stack("titanium ingot", 30));
    s.chests.insert(key(at(0, 0, 0)), hold);
    let stone = BLOCKS.id("stone");
    s.world.set_block(at(11, 0, 0), stone);
    let driver = at(0, 0, 0);
    assert!(s.doing(driver).starts_with("Needs a clear way"), "{}", s.doing(driver));
    charge(&mut s);
    wait(&mut s, 25.0);
    assert_eq!(held(&s, home[0], "helium-3"), 0, "its muzzle shut");
    s.world.set_block(at(11, 0, 0), AIR);
    charge(&mut s);
    wait(&mut s, 0.5);
    assert_eq!(s.doing(driver), "Charges its next throw");
    assert!(s.doing(home[0]).starts_with("Ready to catch"), "{}", s.doing(home[0]));
    for _ in 0..140 {
        charge(&mut s);
        wait(&mut s, 1.0);
        if held(&s, home[0], "helium-3") > 0 {
            break;
        }
    }
    assert_eq!((held(&s, home[0], "helium-3"), held(&s, at(0, 0, 0), "helium-3")), (64, 0), "thrown whole");
    // told with the way it flew: along the rail, away from the interface
    let along = (s.world.block_centre(at(8, 0, 0)) - s.world.block_centre(at(0, 0, 0))).normalize().as_vec3();
    let told = events(&drain(&l[0]));
    assert!(told.iter().any(|e| matches!(e, Event::Shot { at: m, dir } if *m == at(8, 0, 0) && glam::Vec3::from(*dir).dot(along) > 0.999)), "{told:?}");
    assert_eq!(held(&s, at(0, 0, 0), "titanium ingot"), 30, "one stack a shot");
    // full: the cargo waits
    s.chests.insert(key(home[0]), vec![stack("stick", 64); items::CHEST_SLOTS]);
    for _ in 0..140 {
        charge(&mut s);
        wait(&mut s, 1.0);
    }
    assert_eq!(held(&s, at(0, 0, 0), "titanium ingot"), 30, "no room");
    assert_eq!(s.doing(driver), "Waits for room in a cargo catcher");
    s.chests.insert(key(home[0]), vec![None; items::CHEST_SLOTS]);
    wait(&mut s, 2.0);
    assert_eq!(held(&s, home[0], "titanium ingot"), 30);
    assert!(s.doing(driver).starts_with("Needs cargo"), "{}", s.doing(driver));
}
