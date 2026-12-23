//! Fire that spreads (ADR 0286) on the server: what sets it going, and the edits everyone is told.
use super::*;
use engine::fire;
use glam::IVec3;

fn fire() -> u16 {
    engine::fire::id()
}

/// Whether cell b burns (it keeps its block: bugs/2026-11-29_15-09-43).
fn alight(s: &Server, b: Block) -> bool {
    s.burning.get(b).is_some() && s.world.fires.contains(&b)
}

/// Lava poured into a pit beside a log sets the log alight within seconds, and the client hears of it as an edit.
#[test]
fn lava_beside_a_log_sets_it_alight() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies[0].clone();
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = spread(2000)
        .find(|&d| b.height(d) > sea + 3.0)
        .expect("the planet has land");
    let top = s.world.air_over_ground(0, d);
    for (di, dj, dz) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| [(i, j, 1), (i, j, 2)])) {
        let c = Block { pos: top.pos + IVec3::new(di, dj, -dz), ..top };
        s.world.set_block(c, AIR);
        s.world.regap(c);
    }
    // the log in the pit's wall, beside the lava at its floor
    let log = Block { pos: top.pos + IVec3::new(2, 0, -2), ..top };
    s.world.set_block(log, BLOCKS.id("log"));
    let at = Block { pos: top.pos + IVec3::new(0, 0, -2), ..top };
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat("/fluid lava".into()));
    for seq in 1..=3 {
        l.send(ToServer::Bucket { seq, at, fill: false });
    }
    s.tick();
    let mut heard = false;
    for _ in 0..10 {
        wait(&mut s, 1.0);
        heard |= drain(l).iter().any(|m| matches!(m, ToClient::Fires(v) if v.contains(&(log, true))));
        if alight(&s, log) {
            break;
        }
    }
    assert!(alight(&s, log) && s.world.block(log) == BLOCKS.id("log"), "the log beside the lava is alight, a log still");
    assert!(heard || drain(l).iter().any(|m| matches!(m, ToClient::Fires(v) if v.contains(&(log, true)))), "the client is told");
}

/// A lit campfire with planks on its four sides burns for two minutes and sets none of them alight (it heats only
/// the cell over it, and that rarely).
#[test]
fn a_campfire_does_not_set_the_walls_beside_it_alight() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    let walls: Vec<Block> = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y].iter().map(|d| Block { pos: at.pos + *d, ..at }).collect();
    for &w in &walls {
        s.world.set_block(w, BLOCKS.id("planks"));
    }
    feed(&mut s, l, 0, at, "oak log", 3, FUEL as u16);
    light(&mut s, l, 0, at, true);
    for _ in 0..12 {
        wait(&mut s, 10.0);
        assert!(furnace_of(&s, at).burning(), "the fire burns on");
        assert!(walls.iter().all(|w| s.world.block(*w) == BLOCKS.id("planks")), "no wall alight");
    }
}

/// The bow drill struck on a log sets it alight; the fire spreads to leaves over it, and someone standing on a
/// burning cell is hurt.
#[test]
fn a_bow_drill_sets_a_log_alight_and_standing_in_fire_hurts() {
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    s.world.set_block(at, BLOCKS.id("log"));
    let over = Block { pos: at.pos + IVec3::Z, ..at };
    s.world.set_block(over, BLOCKS.id("oak leaves"));
    light(&mut s, l, 0, at, true);
    assert!(alight(&s, at), "struck alight");
    wait(&mut s, 10.0);
    assert!(alight(&s, over) || s.world.block(over) == AIR, "the leaves over it caught");
    // a player on the burning log
    s.world.set_block(at, BLOCKS.id("log"));
    let mut f = std::mem::take(&mut s.burning);
    f.light(&mut s.world, at, s.seed, s.tick);
    s.burning = f;
    let feet = s.world.block_centre(at) + phys::up(&s.world, s.world.block_centre(at)) * 0.5;
    l.send(ToServer::Move { pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Input(Input { fwd: [1.0, 0.0, 0.0], ..Default::default() }));
    s.tick();
    let hp = s.clients[0].vitals.health;
    wait(&mut s, 2.0);
    assert!(s.clients[0].vitals.health < hp, "the fire hurts: {hp} -> {}", s.clients[0].vitals.health);
}

/// No fire without oxygen (bugs/2026-11-29_15-25-59): a log alight in a sealed pocket of stone breathes the pocket's
/// oxygen out of the near gas (a 0.5 MW fire, 38 g a second) and goes out once under 14 %, the log left; the same log
/// under the open sky burns on, the air flowing back in. The gas store's ledger closes throughout.
#[test]
fn a_fire_in_a_sealed_pocket_breathes_its_air_out_and_goes_out() {
    for sealed in [true, false] {
        let (mut s, _links, at, _) = at_crucible(1);
        let cell = |di: i32, dj: i32, dz: i32| Block { pos: at.pos + IVec3::new(di, dj, dz), ..at };
        // (a box of stone round the log and the cell over it; under the open sky only its floor)
        for di in -1..=1 {
            for dj in -1..=1 {
                for dz in -1..=4 {
                    let inside = di == 0 && dj == 0 && (0..=1).contains(&dz);
                    let open_sky = !sealed && dz >= 0;
                    s.world.set_block(cell(di, dj, dz), if inside || open_sky { AIR } else { BLOCKS.id("stone") });
                }
                s.world.regap(cell(di, dj, 0));
            }
        }
        s.world.set_block(at, BLOCKS.id("log"));
        let (seed, tick) = (s.seed, s.tick);
        s.burning.light(&mut s.world, at, seed, tick);
        wait(&mut s, 15.0);
        assert!(s.gas.closes(), "the gas's ledger");
        if sealed {
            assert!(s.world.block(at) == BLOCKS.id("log") && !alight(&s, at), "the sealed pocket's fire is out, the log left");
            let g = s.world.ground();
            let o2 = s.gas.o2_share(&g, World::col(cell(0, 0, 1)), at.pos.z + 1, false).unwrap();
            assert!(o2 < fire::MIN_O2 + 0.02, "the pocket's air breathed down to {o2:.3}");
        } else {
            let g = s.world.ground();
            let o2 = s.gas.o2_share(&g, World::col(cell(0, 0, 1)), at.pos.z + 1, false);
            assert!(alight(&s, at), "under the open sky it burns on ({o2:?} oxygen over it)");
        }
    }
}

/// The near gas hears of edits (bug hunt S10): a stone placed into a pocket whose fire breathed its air out displaces
/// the pocket's gas cell there (its air given back, nothing read in the stone), and the gas's ledger holds.
#[test]
fn a_block_placed_in_a_gas_cell_takes_its_place() {
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    l.send(ToServer::Creative(true));
    s.tick();
    let cell = |dz: i32| Block { pos: at.pos + IVec3::new(0, 0, dz), ..at };
    for di in -1..=1 {
        for dj in -1..=1 {
            for dz in -1..=2 {
                let inside = di == 0 && dj == 0 && (0..=1).contains(&dz);
                s.world.set_block(Block { pos: at.pos + IVec3::new(di, dj, dz), ..at }, if inside { AIR } else { BLOCKS.id("stone") });
            }
            s.world.regap(Block { pos: at.pos + IVec3::new(di, dj, 0), ..at });
        }
    }
    s.world.set_block(at, BLOCKS.id("log"));
    let (seed, tick) = (s.seed, s.tick);
    s.burning.light(&mut s.world, at, seed, tick);
    wait(&mut s, 15.0);
    let o2 = |s: &Server| s.gas.o2_share(&s.world.ground(), World::col(cell(1)), at.pos.z + 1, false);
    assert!(!alight(&s, at) && o2(&s).is_some_and(|o| o < fire::MIN_O2 + 0.02), "burnt out: {:?}", o2(&s));
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(cell(1)), material: BLOCKS.id("stone"), put: None });
    s.tick();
    assert_eq!(s.world.block(cell(1)), BLOCKS.id("stone"), "placed");
    assert_eq!(o2(&s), None, "no air read in the stone");
    wait(&mut s, 1.0);
    assert!(s.gas.closes(), "the gas's ledger");
}

/// A furnace's fire needs oxygen as fire does (ADR 0311, bug hunt S11): a campfire on Luna does not light, its tinder
/// kept; one lit in a sealed pocket of stone breathes the pocket out and chokes, its fuel left.
#[test]
fn a_campfire_needs_oxygen_to_light_and_to_burn() {
    use engine::furnace::FUEL;
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat("/goto luna".into()));
    wait(&mut s, 2.0);
    let me = s.world.block_at(s.clients[0].phys.pos);
    let top = |x: i32| (me.pos.z - 30..me.pos.z + 30).rev().find(|&z| BLOCKS.solid(s.world.block(Block { pos: IVec3::new(x, 16, z), ..me }))).expect("ground");
    let feet = Block { pos: IVec3::new(16, 16, top(16) + 1), ..me };
    let at = Block { pos: IVec3::new(18, 16, top(18) + 1), ..me };
    l.send(ToServer::Move { pos: (s.world.block_centre(feet) - phys::up(&s.world, s.world.block_centre(feet)) * 0.45).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.world.set_block(at, BLOCKS.id("campfire"));
    s.tick();
    feed(&mut s, l, 0, at, "stick", 2, FUEL as u16);
    light(&mut s, l, 0, at, true);
    assert!(!furnace_of(&s, at).burning(), "no fire in Luna's vacuum: {:?}", furnace_of(&s, at));
    assert_eq!(items::count(&s.clients[0].slots, ITEMS.named("tinder").unwrap()), 1, "the tinder kept");
    assert!(drain(l).iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("oxygen"))), "the player is told why");

    // Terra: a campfire in a sealed pocket of stone lights, then chokes
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    for di in -1..=1 {
        for dj in -1..=1 {
            for dz in -1..=2 {
                let inside = di == 0 && dj == 0 && (0..=1).contains(&dz);
                s.world.set_block(Block { pos: at.pos + IVec3::new(di, dj, dz), ..at }, if inside { AIR } else { BLOCKS.id("stone") });
            }
            s.world.regap(Block { pos: at.pos + IVec3::new(di, dj, 0), ..at });
        }
    }
    s.world.set_block(at, BLOCKS.id("campfire"));
    feed(&mut s, l, 0, at, "oak log", 9, FUEL as u16);
    light(&mut s, l, 0, at, true);
    assert!(furnace_of(&s, at).burning(), "lit while the pocket holds air");
    wait(&mut s, 300.0);
    let f = furnace_of(&s, at);
    assert!(!f.burning() && f.slots[FUEL].is_some(), "choked, its fuel left: {f:?}");
    assert!(s.gas.closes(), "the gas's ledger");
}

/// Nothing burns over Terra's air (it did, by its oxygen's share, however thin), but in a room a habitat air unit keeps it does, there too.
#[test]
fn a_fire_burns_by_the_oxygen_there_is_and_in_a_kept_room_over_the_air() {
    let (mut s, _links) = server_with(1);
    let b = s.world.bodies[0].clone();
    let at = |m: f64| Block { body: 0, face: 2, pos: IVec3::new(40, 40, b.layer_of(b.radius + m) as i32) };
    let o2 = |s: &Server, m: f64| (crate::fire::breath(&s.world, &s.gas, at(m)), crate::fire::furnace_breath(&s.world, &s.world.ground(), &s.gas, at(m)));
    let burns = |(a, b): (f64, f64)| (a >= fire::MIN_O2, b >= fire::MIN_O2);
    assert_eq!([600.0, 1200.0, 1450.0, 2500.0].map(|m| burns(o2(&s, m))), [(true, true), (false, false), (false, false), (false, false)]);
    s.world.rooms.insert(at(2500.0));
    assert_eq!(burns(o2(&s, 2500.0)), (true, true), "in a room with air");
    let beside = Block { pos: at(2500.0).pos + IVec3::X, ..at(2500.0) };
    assert!(crate::fire::breath(&s.world, &s.gas, beside) >= fire::MIN_O2, "a fire standing in the room's edge");
}

/// Review of S11: a campfire breathes at its own heat release (40 kW, data/recipes.toml, ADR 0471), not a spreading
/// fire's 500 kW: in a sealed hut of 4 x 4 x 3 m of air it burns on for five minutes (its air lasts tens of them).
#[test]
fn a_campfire_in_a_sealed_hut_burns_for_minutes() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    for di in -1..=4 {
        for dj in -2..=3 {
            for dz in -1..=3 {
                let inside = (0..=3).contains(&di) && (-1..=2).contains(&dj) && (0..=2).contains(&dz);
                s.world.set_block(Block { pos: at.pos + IVec3::new(di, dj, dz), ..at }, if inside { AIR } else { BLOCKS.id("stone") });
            }
            s.world.regap(Block { pos: at.pos + IVec3::new(di, dj, 0), ..at });
        }
    }
    s.world.set_block(at, BLOCKS.id("campfire"));
    feed(&mut s, l, 0, at, "oak log", 9, FUEL as u16);
    light(&mut s, l, 0, at, true);
    wait(&mut s, 300.0);
    assert!(furnace_of(&s, at).burning(), "five minutes on in the hut: {:?}", furnace_of(&s, at));
    assert!(s.gas.closes(), "the gas's ledger");
}

/// Review of S11: a bloomery packed in among other furnaces (no open cell beside it) burns on: it draws the air at
/// rest of its place (its chimney and draught), not none.
#[test]
fn a_bloomery_among_furnaces_stays_lit() {
    let (mut s, _links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("bloomery"));
    for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y] {
        s.world.set_block(Block { pos: at.pos + d, ..at }, BLOCKS.id("bloomery"));
    }
    s.world.set_block(Block { pos: at.pos + IVec3::Z, ..at }, BLOCKS.id("crucible"));
    s.world.set_block(Block { pos: at.pos - IVec3::Z, ..at }, BLOCKS.id("stone"));
    s.furnaces.insert(key(at), engine::furnace::Furnace { burn: 60.0, flame: 1200.0, heat: 900.0, ..Default::default() });
    wait(&mut s, 2.0);
    assert!(furnace_of(&s, at).burning(), "lit among the furnaces: {:?}", furnace_of(&s, at));
}

/// A log alight in a ball of leaves (the heart of a tree's crown) burns on: leaves and plants let the air through, so
/// a crown's fire is not choked for want of an open cell beside it (no fire without oxygen must not weaken spread).
#[test]
fn a_fire_in_a_crown_of_leaves_breathes_through_them() {
    let (mut s, _links, at, _) = at_crucible(1);
    let at = Block { pos: at.pos + IVec3::new(0, 0, 2), ..at };
    for d in [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y, IVec3::Z, -IVec3::Z] {
        s.world.set_block(Block { pos: at.pos + d, ..at }, BLOCKS.id("oak leaves"));
    }
    s.world.set_block(at, BLOCKS.id("log"));
    s.world.regap(at);
    let (seed, tick) = (s.seed, s.tick);
    s.burning.light(&mut s.world, at, seed, tick);
    wait(&mut s, 3.0);
    assert!(alight(&s, at), "the log in the crown burns on");
    // (the review) and once the leaves round it burn too, it breathes through them still
    let leaves: Vec<Block> = [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y, IVec3::Z, -IVec3::Z].iter().map(|d| Block { pos: at.pos + *d, ..at }).collect();
    for &b in &leaves {
        s.burning.light(&mut s.world, b, seed, tick);
    }
    wait(&mut s, 4.0);
    assert!(alight(&s, at), "the log in a burning crown burns on");
}

/// `/ignite [r]` (a dev command, to film and try fire): what burns within r m of the player is set alight, its block
/// kept; stone is not; a bad r says how.
#[test]
fn ignite_sets_alight_what_burns_near_the_player() {
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    let (log, stone) = (at, Block { pos: at.pos + IVec3::Y, ..at });
    s.world.set_block(log, BLOCKS.id("log"));
    s.world.set_block(stone, BLOCKS.id("stone"));
    drain(l);
    let said = |s: &mut Server, line: &str| {
        l.send(ToServer::Chat(line.into()));
        s.tick();
        drain(l).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect::<Vec<_>>().join("
")
    };
    assert!(said(&mut s, "/ignite 99").contains("usage: /ignite"));
    assert!(said(&mut s, "/ignite 4").contains("set alight"));
    assert!(alight(&s, log) && s.world.block(log) == BLOCKS.id("log"), "the log alight, a log still");
    assert!(!alight(&s, stone), "stone does not burn");
}

/// The review: a shovel takes no fire whole (digging a fire puts it out and gives nothing).
#[test]
fn a_shovel_does_not_take_a_fire() {
    let shovel = items::tool(Some(Stack::new(ITEMS.named("flint shovel").unwrap(), 1))).unwrap();
    assert!(!shovel.takes(BLOCKS.get(fire()).unwrap()), "a fire is never taken whole");
    assert!(shovel.takes(BLOCKS.get(BLOCKS.id("dirt")).unwrap()));
}

/// The review: a fire placed by hand (creative) burns out like any other, never forever.
#[test]
fn a_fire_placed_by_hand_burns_out() {
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    s.world.set_block(at, AIR);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(at), material: fire(), put: None });
    s.tick();
    assert_eq!(s.world.block(at), fire(), "placed");
    wait(&mut s, 60.0);
    assert_eq!(s.world.block(at), AIR, "burnt out");
}

/// The review: an open door a player stands in does not catch (a fire is solid), though one beside it would.
#[test]
fn the_cell_a_player_stands_in_does_not_catch() {
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    s.world.set_block(Block { pos: at.pos - IVec3::Z, ..at }, BLOCKS.id("stone"));
    s.world.set_block(at, BLOCKS.id("open wooden door"));
    s.world.set_block(Block { pos: at.pos + IVec3::Z, ..at }, BLOCKS.id("open wooden door top"));
    let feet = s.world.block_centre(at) - phys::up(&s.world, s.world.block_centre(at)) * 0.45;
    l.send(ToServer::Move { pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Input(Input { fwd: [1.0, 0.0, 0.0], ..Default::default() }));
    s.tick();
    s.tick();
    let (seed, tick) = (s.seed, s.tick);
    let lit = s.burning.heat(&mut s.world, &[at], 100.0, seed, tick);
    assert!(lit.is_empty() && s.world.block(at) == BLOCKS.id("open wooden door"), "the door the player stands in: {lit:?}");
}

/// The review: the bow drill lights a block only with a tinder from the pack, which it uses, and wears a use.
#[test]
fn the_bow_drill_needs_a_tinder_to_light_a_log_and_wears() {
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    s.world.set_block(at, BLOCKS.id("log"));
    let k = light(&mut s, l, 0, at, false);
    assert!(s.world.block(at) == BLOCKS.id("log") && !alight(&s, at), "no tinder: nothing");
    light(&mut s, l, 0, at, true);
    assert!(alight(&s, at) && s.world.block(at) == BLOCKS.id("log"), "a tinder: alight, a log still");
    assert_eq!(items::count(&s.clients[0].slots, ITEMS.named("tinder").unwrap()), 0, "the tinder used");
    assert_eq!(s.clients[0].slots[k].unwrap().payload, 1, "the drill worn a use");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A fire warms the air, and the air warms the ape (ADR 0303): an ape a metre from a campfire in freezing winter air
/// (laid 13 K colder; seed 5's spot some 3 K colder again) loses body heat before it is lit; once lit, its felt
/// temperature reads the fire's light and warmed air, and the core holds (ADR 0471: a 40 kW fire's 12 kW of light). The
/// gas ledger closes.
#[test]
fn an_ape_beside_a_campfire_in_freezing_air_holds_its_core() {
    use engine::furnace::FUEL;
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let (pole, under) = on_land(&s);
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/heat -13".into()));
    l.send(ToServer::Chat("/time set winter".into()));
    wait(&mut s, 3.0);
    // a level pad of stone with open air over it round the ape, whatever the land there (the land under seed 5 changed
    // with the island chains, ADR 0324, and buried the fire under a block of sand)
    for (dx, dy) in (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y))) {
        s.world.set_block(Block { pos: under.pos + IVec3::new(dx, dy, 0), ..under }, BLOCKS.id("stone"));
        for dz in 1..=4 {
            s.world.set_block(Block { pos: under.pos + IVec3::new(dx, dy, dz), ..under }, AIR);
        }
    }
    let at = Block { pos: under.pos + IVec3::new(1, 0, 1), ..under };
    s.world.set_block(at, BLOCKS.id("campfire"));
    // (stood on the pad, a metre from the fire's middle: the pole is over the land's height, in the air)
    let up = phys::up(&s.world, pole);
    l.send(ToServer::Move { pos: (s.world.block_centre(under) + up * 0.5).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    // (the felt temperature worked out again over the pad, not the land before it)
    wait(&mut s, 1.0);
    let felt = |s: &Server| s.clients[0].felt.expect("worked out within AIR_EVERY ticks");
    let rate = |s: &Server| s.clients[0].core.rate(felt(s), 0.0);
    let (cold, fall) = (felt(&s), rate(&s));
    assert!(cold < 0.0 && fall < 0.0, "freezing, the core falling: {cold:.1} C");
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, &l, 0, at, "oak log", 2, FUEL as u16);
    light(&mut s, &l, 0, at, true);
    wait(&mut s, 30.0);
    let eye = s.clients[0].phys.pos + phys::up(&s.world, s.clients[0].phys.pos) * phys::EYE;
    let air = s.world.warm_air.iter().filter(|(b, _)| (s.world.block_centre(**b) - eye).length() < 3.0).fold(f32::MIN, |a, (_, &t)| a.max(t)) as f64;
    eprintln!("freezing {cold:.1} C felt; beside the fire {:.1} C felt, the air {air:.1} C", felt(&s));
    assert!(s.gas.closes(), "the gas's ledger");
    assert!(air > cold + 3.0, "the fire warmed the air within 3 m of the eye: {air:.1} C, {cold:.1} C felt before");
    assert!(felt(&s) > cold + 1.0 && rate(&s) > fall, "beside the fire the core falls slower: {cold:.1} C then {:.1} C felt, the warmest air {air:.1} C", felt(&s));
    // (held: its rest at least 36.5 C, where the body's pull back to 37 meets the cold's)
    let held = engine::vitals::Core::default().rate(felt(&s), 0.0);
    assert!(held >= -0.5 * engine::vitals::BACK, "beside the fire the core holds: {cold:.1} C then {:.1} C felt, {held:.5} C/s at 37", felt(&s));
}

/// What one campfire beside a player costs the near gas, in the open, under a roof and in a closed room (`PLACE=` one of
/// them), `FIRE_S` s (180) alight and as long after it is out: every 10 s the store's cells and the ticks' mean, p99 and
/// worst, ms. A small planet's air differs by the metre: `PLANET=6144` is the 4 km one, its bake kept in the working folder.
/// cargo test -p server --profile play --lib a_campfires_near_gas_cost -- --ignored --nocapture
#[test]
#[ignore]
fn a_campfires_near_gas_cost() {
    use engine::furnace::FUEL;
    let secs: u32 = std::env::var("FIRE_S").ok().and_then(|v| v.parse().ok()).unwrap_or(180);
    let (n, moon, seed) = std::env::var("PLANET").ok().and_then(|v| v.parse().ok()).map_or((256, 128, 5), |n| (n, 192, 1337));
    for place in ["open", "roof", "room"].into_iter().filter(|p| std::env::var("PLACE").map_or(true, |v| v == *p)) {
        let (tx, rx) = channel();
        let mut s = Server::baked(n, moon, seed, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        s.tick();
        let (pole, under) = on_land(&s);
        l.send(ToServer::hello("ape".into()));
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        wait(&mut s, 1.0);
        let stone = BLOCKS.id("stone");
        for (dx, dy) in (-4i32..=4).flat_map(|x| (-4i32..=4).map(move |y| (x, y))) {
            for dz in 0..=5 {
                let wall = dz == 0 || (dz == 5 && place != "open") || (place == "room" && dx.abs().max(dy.abs()) == 4);
                s.world.set_block(Block { pos: under.pos + IVec3::new(dx, dy, dz), ..under }, if wall { stone } else { AIR });
            }
        }
        let at = Block { pos: under.pos + IVec3::new(2, 0, 1), ..under };
        s.world.set_block(at, BLOCKS.id("campfire"));
        wait(&mut s, 1.0);
        l.send(ToServer::Use(at));
        s.tick();
        feed(&mut s, &l, 0, at, "oak log", 20, FUEL as u16);
        light(&mut s, &l, 0, at, true);
        wait(&mut s, 5.0);
        for k in 1..=2 * secs / 10 {
            if k == secs / 10 + 1 {
                s.furnaces.get_mut(&key(at)).unwrap().douse();
            }
            let mut ms: Vec<f64> = (0..200)
                .map(|_| {
                    let t = std::time::Instant::now();
                    s.tick();
                    t.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            ms.sort_by(f64::total_cmp);
            let lit = s.furnaces.get(&key(at)).is_some_and(|f| f.burning());
            println!("{{\"place\":\"{place}\",\"s\":{},\"lit\":{lit},\"cells\":{},\"tick_mean\":{:.2},\"p99\":{:.2},\"worst\":{:.2}}}", k * 10, s.gas.len(), ms.iter().sum::<f64>() / 200.0, ms[197], ms[199]);
            assert!(s.gas.closes());
            drain(&l);
        }
    }
}

/// A campfire burning in the open and then put out holds a plume's few thousand near-gas cells, never the store's cap (the
/// bug: the game's air cools 0.1 K a metre and warms through the day, so a fire's stirring fed itself until the store was
/// full, 15 to 25 ms a tick while it burned and for minutes after).
#[test]
fn a_campfire_never_fills_the_near_gas() {
    use engine::furnace::FUEL;
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let (pole, under) = on_land(&s);
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    wait(&mut s, 1.0);
    let at = Block { pos: under.pos + IVec3::new(2, 0, 1), ..under };
    for (dx, dy) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
        s.world.set_block(Block { pos: at.pos + IVec3::new(dx, dy, -1), ..at }, BLOCKS.id("stone"));
        for dz in 0..3 {
            s.world.set_block(Block { pos: at.pos + IVec3::new(dx, dy, dz), ..at }, AIR);
        }
    }
    s.world.set_block(at, BLOCKS.id("campfire"));
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, &l, 0, at, "oak log", 4, FUEL as u16);
    light(&mut s, &l, 0, at, true);
    let mut most = 0;
    for k in 0..100 {
        if k == 60 {
            s.furnaces.get_mut(&key(at)).unwrap().douse();
        }
        wait(&mut s, 1.0);
        most = most.max(s.gas.len());
    }
    assert!(s.gas.closes(), "the gas's ledger");
    assert!(most > 500 && most < 8_000, "{most} cells at most");
}

/// ADR 0333: a log alight breathes its oxygen out of the planet's whole air, 38 g a second, and gives it back as CO2
/// mole for mole; once a second the world's air at rest is the whole air's, and every `SEND_S` seconds everyone is
/// told the totals (this test's noise land has no map, so no seas in them).
#[test]
fn a_fire_burns_the_planets_oxygen_to_co2() {
    use engine::gas::{CO2, O2, SPECIES};
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    s.world.set_block(at, BLOCKS.id("log"));
    let a0 = *s.atmos_mut(0).expect("Terra has air");
    light(&mut s, l, 0, at, true);
    wait(&mut s, 3.0);
    let a = s.atmos[0].unwrap();
    let o2 = -a.change[O2];
    assert!(o2 >= fire::HRR / fire::J_PER_KG_O2 * 2.0, "at least two seconds of a burning cell's oxygen: {o2} kg");
    assert!((a.change[CO2] - o2 / SPECIES[O2].molar * SPECIES[CO2].molar).abs() < 1e-9, "{:?}", a.change);
    let row = engine::bodies::BODIES[0].gases.unwrap();
    let live = s.world.gases[0].expect("the world's air is the whole air's");
    assert!(live.mix[O2] < row.mix[O2] && live.mix[CO2] > row.mix[CO2], "{live:?}");
    assert!(a0.change == [0.0; 4]);
    drain(l);
    wait(&mut s, engine::atmos::SEND_S as f32);
    let told = drain(l).into_iter().filter_map(|m| if let ToClient::Totals(t) = m { Some(t) } else { None }).next_back().expect("the totals were sent");
    assert!(told[0].air.is_some_and(|t| t.change[O2] < a.change[O2]), "Terra's air as it burns on");
}

/// The review of ADR 0333: a stick lit by the bow drill (`Furnace::kindle`, not a step) gives its carbon's oxygen to
/// the air as CO2 at once.
#[test]
fn a_campfire_lit_by_a_drill_books_its_fuel() {
    use engine::furnace::FUEL;
    use engine::gas::O2;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "stick", 1, FUEL as u16);
    let before = s.atmos_mut(0).unwrap().change[O2];
    light(&mut s, l, 0, at, true);
    let stick = engine::recipes::mass(ITEMS.named("stick").unwrap());
    let want = stick * engine::atmos::FUEL_CARBON / 0.012_011 * 0.031_998;
    let took = before - s.atmos[0].unwrap().change[O2];
    assert!(stick > 0.0 && took >= want * 0.999, "the stick's {want} kg of oxygen, took {took}");
}

/// The review of ADR 0333: the bodies' air is kept beside the save, and a recording that carries on from that save
/// carries it too (`Ev::Atmos`), so its replay burns on from the same air.
#[test]
fn burnt_air_is_kept_beside_the_save_and_replays() {
    let (mut s, _links) = server_with(0);
    s.tick();
    s.atmos_mut(0).unwrap().burn(1e9);
    let dir = std::env::temp_dir().join(format!("technoape-atmos-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("a.sav");
    s.autosave = Some((path.clone(), u64::MAX));
    s.save_now();
    let mut back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    back.read_herds(&path);
    assert_eq!(back.atmos, s.atmos, "through the save");
    let rec = dir.join("a.rec");
    back.record(&rec).unwrap();
    for _ in 0..3 * TICK_HZ as usize {
        back.tick();
    }
    let r = replay(&rec, None).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(r.diverged.is_none(), "diverged {:?}", r.diverged);
    assert_eq!(r.server.atmos, back.atmos, "the replay's air is the run's");
}

/// ADR 0334: Terra's own air harms nobody; with most of its oxygen burnt to CO2 an ape standing in it dies within
/// seconds, of the thin oxygen or the CO2 (two deadly harms, each its own point a second), told as such.
#[test]
fn an_ape_dies_of_air_burnt_too_far() {
    let (mut s, links, _, _) = at_crucible(1);
    s.clients[0].vitals.hunger = vitals::MAX as f64;
    // (a player steps, and lives, by its inputs)
    links[0].send(ToServer::Input(Input::default()));
    wait(&mut s, 25.0);
    assert_eq!(s.clients[0].vitals.health, vitals::MAX, "Terra's air is fine");
    let o2 = s.atmos_mut(0).unwrap().kg0[engine::gas::O2];
    s.atmos_mut(0).unwrap().burn(o2 * 0.7);
    wait(&mut s, 1.0);
    let t0 = s.tick;
    while s.clients[0].vitals.dead.is_none() {
        s.tick();
        assert!(s.tick - t0 < 15 * TICK_HZ as u64, "dead within 15 s: {}", s.clients[0].vitals.health);
    }
    let why = s.clients[0].vitals.dead.clone().unwrap();
    assert!(why.ends_with("suffocated in thin air") || why.ends_with("choked on carbon dioxide"), "{why}");
    assert!(drain(&links[0]).iter().any(|m| matches!(m, ToClient::Chat(l) if l.contains(&why))), "told");
}

/// ADR 0335: an ape shut in a stone room with a log burning breathes the room's own air: the fire takes its oxygen and
/// gives back CO2 and smoke, and the ape dies of that air, not of the fire, while the same ape in the open lives.
#[test]
fn an_ape_shut_in_with_a_fire_dies_of_the_rooms_air() {
    let (mut s, links, at, _) = at_crucible(1);
    let cell = |di: i32, dj: i32, dz: i32| Block { pos: at.pos + IVec3::new(di, dj, dz), ..at };
    // a room 3 x 3 x 3 inside, stone round it
    for di in -2i32..=2 {
        for dj in -2i32..=2 {
            for dz in -1..=3 {
                let inside = di.abs() <= 1 && dj.abs() <= 1 && (0..=2).contains(&dz);
                s.world.set_block(cell(di, dj, dz), if inside { AIR } else { BLOCKS.id("stone") });
            }
            s.world.regap(cell(di, dj, 0));
        }
    }
    let up = phys::up(&s.world, s.world.block_centre(cell(-1, -1, 0)));
    let feet = s.world.block_centre(cell(-1, -1, 0)) - up * 0.45;
    links[0].send(ToServer::Move { pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Input(Input::default()));
    s.clients[0].vitals.hunger = vitals::MAX as f64;
    s.tick();
    s.world.set_block(cell(1, 1, 0), BLOCKS.id("log"));
    let (seed, tick) = (s.seed, s.tick);
    s.burning.light(&mut s.world, cell(1, 1, 0), seed, tick);
    let t0 = s.tick;
    while s.clients[0].vitals.dead.is_none() {
        s.tick();
        s.clients[0].vitals.hunger = vitals::MAX as f64;
        assert!(s.tick - t0 < 180 * TICK_HZ as u64, "dead within 3 minutes: {} health, {:?}", s.clients[0].vitals.health, s.clients[0].air.seen);
    }
    let why = s.clients[0].vitals.dead.clone().unwrap();
    assert!(["suffocated in thin air", "choked on carbon dioxide", "choked on smoke"].iter().any(|w| why.ends_with(w)), "{why}");
    eprintln!("{why} after {:.0} s: the air last read {:?}", (s.tick - t0) as f64 / TICK_HZ, s.clients[0].air.seen);
    assert!(s.gas.closes(), "the gas's ledger");
}

/// ADR 0335: under a liquid its weight over the eye presses on the ape: at the bottom of a 10 m shaft of water the
/// pressure read is the air's and some 8 m of water's.
#[test]
fn the_water_over_a_divers_eye_presses_on_it() {
    let (mut s, links, at, _) = at_crucible(1);
    let cell = |dz: i32| Block { pos: at.pos + IVec3::new(0, 0, dz), ..at };
    for dz in -10..=0 {
        s.world.set_block(cell(dz), AIR);
    }
    s.world.regap(cell(0));
    {
        let engine::world::World { bodies, edits, water, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, *time);
        assert!(water.pour(&g, World::col(cell(0)), cell(-10).pos.z, 10 * U));
    }
    let up = phys::up(&s.world, s.world.block_centre(cell(-10)));
    let feet = s.world.block_centre(cell(-10)) - up * 0.45;
    links[0].send(ToServer::Move { pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    // (the down key held: a body under water rises of itself)
    links[0].send(ToServer::Input(Input { down: true, ..Default::default() }));
    wait(&mut s, 2.0);
    let g = engine::liquid::Ground::g(&s.world.ground(), at.body);
    let (pa, _, _) = s.clients[0].air.seen;
    assert!(pa > 101325.0 * 0.95 + 1000.0 * g * 7.0 && pa < 101325.0 * 1.05 + 1000.0 * g * 9.5, "{pa} Pa at the bottom");
}

/// ADR 0335: a meteorite into limestone drives its CO2 off into the near gas and, for good, into the planet's whole air.
#[test]
fn a_meteorite_into_limestone_adds_its_co2_to_the_planets_air() {
    let (mut s, links) = server_with(1);
    let (pole, top) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    for (di, dj, dz) in (-3..=3).flat_map(|i| (-3..=3).flat_map(move |j| (1..=6).map(move |k| (i, j, k)))) {
        s.world.set_block(Block { pos: top.pos + IVec3::new(di, dj, -dz), ..top }, BLOCKS.id("limestone"));
    }
    let hit = Block { pos: top.pos - IVec3::Z * 3, ..top };
    let before = s.atmos_mut(0).unwrap().change[engine::gas::CO2];
    let d = (s.world.block_centre(hit) - s.world.bodies[0].centre).normalize();
    // (a 20 km/s strike: the slow default one shocks the ground far under what drives CO2 off; its crater forms over
    // ticks, ADR 0338)
    s.meteor_strike(hit, -d, &engine::impact::Strike { size: 2.0, speed: 20_000.0, angle: 90.0 }, s.tick, None);
    s.tick();
    while !s.forming.is_empty() {
        s.tick();
    }
    let added = s.atmos[0].unwrap().change[engine::gas::CO2] - before;
    let made = s.gas.made[engine::gas::CO2] as f64 / engine::gas::MU_PER_KG as f64;
    // (all of it into the planet's air, the near gas taking at most `NEAR_KG` of it, nearest first: ADR 0338)
    let near = added.min(crate::commands::NEAR_KG);
    assert!(added > 1.0 && (near - made).abs() < 1e-3 * near, "{added} kg into the planet's air, {made} into the near gas");
}

/// The review of ADR 0335: a log burning under the open sky beside a player gives its CO2 and smoke to cells that
/// blow away and go back to rest: the near gas stays the size of the fire's warm plume (about 5,000 cells with or
/// without its products, measured 2026-12-01), far under its cap, and does not keep growing.
#[test]
fn a_fire_in_the_open_keeps_the_near_gas_small() {
    let (mut s, _links, at, _) = at_crucible_of(1, 0);
    s.world.set_block(at, BLOCKS.id("log"));
    let (seed, tick) = (s.seed, s.tick);
    s.burning.light(&mut s.world, at, seed, tick);
    let mut most = 0;
    for _ in 0..180 * TICK_HZ as usize {
        s.tick();
        most = most.max(s.gas.len());
    }
    eprintln!("the near gas held at most {most} cells over three minutes of an open fire");
    assert!(most < engine::gas::MAX_CELLS / 3, "{most} cells");
}

/// ADR 0341: stacks let go over a 5 m pool are loose stacks that fall into it: within a few seconds a log floats at its
/// surface and an iron ingot lies on its floor; drained, the log comes down to the floor too.
#[test]
fn a_log_let_go_over_a_pool_floats_and_iron_sinks() {
    let (mut s, _links, at, _) = at_crucible(1);
    let cell = |dz: i32| Block { pos: at.pos + IVec3::new(0, 0, dz), ..at };
    for dz in -5..=2 {
        s.world.set_block(cell(dz), AIR);
    }
    s.world.regap(cell(0));
    {
        let engine::world::World { bodies, edits, water, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, *time);
        assert!(water.pour(&g, World::col(cell(0)), cell(-5).pos.z, 5 * U));
    }
    let (log, iron) = (BLOCKS.id("log"), engine::items::ITEMS.named("iron ingot").unwrap());
    s.lay(cell(1), vec![Stack::new(log, 1), Stack::new(iron, 1)], (0, 0));
    let (centre, top) = (s.world.bodies[at.body as usize].centre, s.world.fluid_surface(s.world.block_centre(cell(-3))).expect("the pool").0);
    let floor = s.world.bodies[at.body as usize].layer_r(cell(-5).pos.z as f64);
    // (the pool is one column: the water is not stepped by the server's tick here, so it stays)
    let held = |s: &Server, item: u16| s.world.rigid.list.iter().find(|b| b.loose.is_some_and(|l| l.stack.item == item)).map(|b| (b.pos - centre).length()).expect("its loose stack");
    for _ in 0..8 * TICK_HZ as usize {
        let mut r = std::mem::take(&mut s.world.rigid);
        r.tick(&s.world);
        s.world.rigid = r;
    }
    eprintln!("the log {:.2} m from the surface, the iron {:.2} over the floor", held(&s, log) - top, held(&s, iron) - floor);
    assert!((held(&s, log) - top).abs() < 0.1, "the log floats");
    assert!(held(&s, iron) - floor < 0.1, "the iron on the floor");
}

/// The flint and steel (the developer, 2026-12-09): one strike lights a log or a campfire with fuel, no tinder needed,
/// the tool worn a use each time; the ledger stays exact.
#[test]
fn a_flint_and_steel_lights_a_fire_at_one_strike_without_tinder() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    let fs = ITEMS.named("flint and steel").expect("an item");
    l.send(ToServer::Chat("/give flint_and_steel 1".into()));
    s.tick();
    let k = (0..items::HOTBAR).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == fs)).unwrap();
    l.send(ToServer::Hand(k as u8));
    s.world.set_block(at, BLOCKS.id("log"));
    l.send(ToServer::Strike(at));
    s.tick();
    assert!(alight(&s, at), "the log struck alight");
    assert_eq!(s.clients[0].slots[k].unwrap().payload, 1, "worn a use");
    s.burning = Default::default();
    s.world.fires.clear();
    s.world.set_block(at, BLOCKS.id("campfire"));
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "stick", 2, FUEL as u16);
    l.send(ToServer::Strike(at));
    s.tick();
    assert!(furnace_of(&s, at).burning(), "the campfire lit");
    assert_eq!(s.clients[0].slots[k].unwrap().payload, 2, "worn another");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}
