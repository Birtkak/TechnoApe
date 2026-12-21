use super::*;

#[test]
fn a_hard_landing_hurts_by_its_speed_and_a_soft_one_or_creative_does_not() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    assert_eq!(vitals_of(&drain(l)), vec![(20, 20, None)], "sent on join");
    assert_eq!(drop_from(&mut s, l, 2.5), 20, "a short drop is free");
    let h = drop_from(&mut s, l, 13.0);
    assert!((9..=11).contains(&(20 - h)), "13 m costs about 10: {h} left");
    let got = drain(l);
    assert!(vitals_of(&got).iter().any(|v| v.0 == h), "the client is told: {:?}", vitals_of(&got));
    l.send(ToServer::Creative(true));
    assert_eq!(drop_from(&mut s, l, 30.0), h, "creative takes no impact");
}

#[test]
fn a_cliff_on_luna_costs_what_its_landing_speed_says() {
    // whatever Luna's pull is: the damage follows the speed, so a weak pull lands softly
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::Chat("/goto luna".into()));
    s.tick();
    let feet = s.clients[0].phys.pos;
    let (up, g) = phys::pull(&s.world, feet);
    l.send(ToServer::Move { pos: (feet + up * 18.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Input(Input::default()));
    // Luna has no air and a vacuum harms on its own clock (ADR 0334): only the landing tick's loss is the impact
    // (give or take a point of the vacuum's, the tolerance below)
    let mut before = s.clients[0].vitals.health;
    for _ in 0..400 {
        before = s.clients[0].vitals.health;
        s.tick();
        if s.clients[0].phys.on_ground {
            break;
        }
    }
    let want = vitals::impact_damage((2.0 * g * 18.0).sqrt());
    assert!(s.clients[0].phys.on_ground);
    assert!(before.saturating_sub(s.clients[0].vitals.health).abs_diff(want) <= 1, "{} left of {before}, {want} expected under a pull of {g}", s.clients[0].vitals.health);
}

/// Luna's suit: on Luna a suited player breathes from its tank past the 30 s a breath lasts and the vacuum does
/// nothing, the tank down by the time spent; without it the vacuum and the held breath hurt. The place button with
/// an oxygen tank in hand (`ToServer::Eat`) fills the suit again.
#[test]
fn a_suit_breathes_on_luna_and_an_oxygen_tank_fills_it() {
    let on_luna_for = |suited: Option<u64>, secs: usize| {
        let (mut s, links) = server_with(1);
        links[0].send(ToServer::Chat("/goto luna".into()));
        s.tick();
        let suit = ITEMS.named("space suit").unwrap();
        if let Some(payload) = suited {
            s.clients[0].slots[items::WEAR_AT + 1] = Some(Stack { payload, ..Stack::new(suit, 1) });
        }
        links[0].send(ToServer::Input(Input::default()));
        for _ in 0..secs * 20 {
            s.tick();
        }
        (s, links)
    };
    let on_luna = |suited: bool| on_luna_for(suited.then_some(0), 40);
    // a suit out of air is no gas mask: the vacuum hurts within seconds, before the held breath runs out
    let (e, _) = on_luna_for(Some(0xffff_ffff), 5);
    assert!(e.clients[0].vitals.health < vitals::MAX, "an empty tank shields nothing");
    let (mut s, links) = on_luna(true);
    assert_eq!((s.clients[0].vitals.health, s.clients[0].breath.shown()), (vitals::MAX, vitals::MAX), "suited: no harm, a full breath");
    let (k, suit) = items::suit_worn(&s.clients[0].slots).unwrap();
    let air = items::suit_left(&suit, s.clients[0].slots[k].unwrap().payload).0;
    assert!((suit.air_s - air - 40.0).abs() < 1.0, "the tank down by the 40 s: {air} s left");
    let (b, _) = on_luna(false);
    assert!(b.clients[0].vitals.health < vitals::MAX, "bare: the vacuum hurts");
    let tank = ITEMS.named("oxygen tank").unwrap();
    s.clients[0].slots[0] = Some(Stack::new(tank, 1));
    s.clients[0].hand = 0;
    links[0].send(ToServer::Eat);
    s.tick();
    let air = items::suit_left(&suit, s.clients[0].slots[k].unwrap().payload).0;
    assert!(air > suit.air_s - 0.5, "filled: {air} s");
    assert!(s.clients[0].slots[0].is_some_and(|t| t.item == tank && t.payload > 0), "the tank keeps what it gave");
}

#[test]
fn landing_in_water_costs_nothing() {
    let (mut s, links) = server_with(1);
    let b = &s.world.bodies[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) < sea - 3.0)
        .expect("the planet has sea");
    let at = b.centre + d * (sea + 15.0);
    links[0].send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Input(Input::default()));
    for _ in 0..200 {
        s.tick();
    }
    assert_eq!(s.clients[0].vitals.health, 20);
}

#[test]
fn death_stops_the_player_tells_everyone_and_lasts_until_a_respawn() {
    let (mut s, links) = server_with(2);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    drain(&links[1]);
    assert_eq!(drop_from(&mut s, &links[0], 45.0), 0);
    let cause = s.clients[0].vitals.dead.clone().expect("dead");
    assert!(cause.starts_with("ape hit the ground at ") && cause.ends_with(" m/s"), "{cause}");
    let got = drain(&links[1]);
    assert!(chats(&got).contains(&cause), "everyone is told");
    assert_eq!(events(&got), vec![Event::Died { by: s.clients[0].player.id }], "a death is an event (ADR 0149)");
    assert!(vitals_of(&drain(&links[0])).contains(&(0, 20, Some(cause.clone()))));
    // dead, it moves nothing and edits nothing
    let at = s.clients[0].phys.pos;
    let (_, under) = on_land(&s);
    links[0].send(ToServer::Move { pos: (at + DVec3::X * 50.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Input(Input { mv: [1.0, 0.0], jump: true, ..Default::default() }));
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(under), material: AIR, put: None });
    links[0].send(ToServer::Chat("/heal".into()));
    for _ in 0..20 {
        s.tick();
    }
    assert!(s.clients[0].phys.pos.distance(at) < 0.05, "moved {}", s.clients[0].phys.pos.distance(at));
    let got = drain(&links[0]);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: false }));
    assert!(chats(&got).contains(&"you are dead: respawn first".to_string()));
    // a dead player who leaves is dead when it comes back, through a save too
    drop(links);
    s.tick();
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let (tx, rx) = channel();
    back.accept = rx;
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello("ape".into()));
    back.tick();
    assert_eq!(back.clients[0].vitals.dead.as_ref(), Some(&cause));
    assert!(vitals_of(&drain(&c)).contains(&(0, 20, Some(cause.clone()))));
    // a respawn: at the spawn, full again, and what it carried left lying where it died (ADR 0047)
    let dirt = Some(Stack::new(BLOCKS.id("dirt"), 5));
    back.clients[0].slots[3] = dirt;
    c.send(ToServer::Respawn);
    back.tick();
    let me = &back.clients[0];
    assert!(held(&me.slots).is_empty() && lying(&back) == vec![dirt], "{:?}", held(&me.slots));
    assert!(me.phys.pos.distance(back.world.bodies[0].spawn_point()) < 1.0);
    assert_eq!(me.vitals, Vitals::default());
    let got = drain(&c);
    assert_eq!(vitals_of(&got), vec![(20, 20, None)]);
    // the pile laid is an event, at the death mark's cell (ADR 0149)
    assert_eq!(events(&got), vec![Event::Laid { at: me.marks.death[0], by: me.player.id }]);
}

#[test]
fn hunger_follows_the_player_s_steps_not_the_warped_clock() {
    let (mut s, links) = server_with(2);
    links[0].send(ToServer::Chat("/timewarp 10000".into()));
    links[0].send(ToServer::Input(Input { mv: [1.0, 0.0], jump: true, fwd: [1.0, 0.0, 0.0], ..Default::default() }));
    links[1].send(ToServer::Creative(true));
    links[1].send(ToServer::Input(Input { mv: [1.0, 0.0], ..Default::default() }));
    for _ in 0..200 {
        s.tick(); // 10 s, more than 3 game years at the warp
    }
    let lost = 20.0 - s.clients[0].vitals.hunger;
    let want = 10.0 / engine::phys::DT * vitals::WALK_DRAIN * vitals::DRAIN; // a bar in a day and a half standing (2026-11-29)
    assert!((lost - want).abs() < 1e-6, "walking 10 s costs {want}, not {lost}");
    assert_eq!(s.clients[1].vitals, Vitals::default(), "creative drains nothing");
    // a block dug costs a twentieth of a point
    let ground = s.world.bodies[0].centre + DVec3::Z * s.world.bodies[0].height(DVec3::Z);
    let deep = s.world.block_at(ground - DVec3::Z * 6.0);
    links[0].send(ToServer::Move { pos: (ground + DVec3::Z).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Input(Input::default()));
    s.tick();
    let h = s.clients[0].vitals.hunger;
    // (a survival dig is held for its time first, ADR 0034; standing that long drains a little too)
    let brush = Shape { max: deep.pos + 1, ..Shape::one(deep) };
    links[0].send(ToServer::Dig(Some(brush)));
    s.tick();
    let t = edit::dig_time(&s.world, &brush);
    wait(&mut s, t);
    links[0].send(ToServer::Edit { seq: 1, shape: brush, material: AIR, put: None });
    s.tick();
    let (lost, stood) = (h - s.clients[0].vitals.hunger, (t as f64 + 1.0) * 20.0 / sky::DAY);
    assert!(lost > 8.0 * vitals::DIG - 1e-9 && lost < 8.0 * vitals::DIG + stood, "{h} to {}: {lost}", s.clients[0].vitals.hunger);
}

/// ADR 0210: `Eat` with a food in hand eats one of it and fills hunger by its `feeds`; full, creative,
/// dead or with no food in hand, nothing is eaten.
#[test]
fn a_player_eats_the_food_in_hand_one_at_a_time() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let (berries, flint) = (ITEMS.named("berries").unwrap(), ITEMS.named("flint").unwrap());
    let feeds = ITEMS.get(berries).unwrap().feeds as f64;
    let hand = s.clients[0].hand as usize;
    let eat = |s: &mut Server| {
        l.send(ToServer::Eat);
        s.tick();
        (s.clients[0].vitals.hunger, s.clients[0].slots[hand].map_or(0, |st| st.n))
    };
    s.clients[0].slots[hand] = Some(items::Stack::new(berries, 3));
    s.clients[0].vitals.hunger = 5.0;
    let (h, n) = eat(&mut s);
    assert!((h - (5.0 + feeds)).abs() < 0.01 && n == 2, "one eaten: hunger {h}, {n} left");
    let told: Vec<u8> = drain(l).iter().filter_map(|m| if let ToClient::Vitals { hunger, .. } = m { Some(*hunger) } else { None }).collect();
    assert!(told.last().is_some_and(|t| *t as f64 >= 5.0 + feeds - 0.5), "the client is told: {told:?}");
    s.clients[0].vitals.hunger = vitals::MAX as f64;
    assert_eq!(eat(&mut s).1, 2, "full: nothing eaten");
    s.clients[0].vitals.hunger = 5.0;
    s.clients[0].slots[hand] = Some(items::Stack::new(berries, 1));
    assert_eq!(eat(&mut s).1, 0, "the last one eaten empties the slot");
    s.clients[0].slots[hand] = Some(items::Stack::new(flint, 1));
    s.clients[0].vitals.hunger = 5.0;
    let (h, n) = eat(&mut s);
    assert!(h < 5.0 + 0.01 && n == 1, "flint is not food");
    s.clients[0].slots[hand] = Some(items::Stack::new(berries, 3));
    s.clients[0].creative = true;
    assert_eq!(eat(&mut s).1, 3, "creative eats nothing");
    s.clients[0].creative = false;
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    assert_eq!(eat(&mut s).1, 3, "the dead eat nothing");
}

/// ADR 0296: the server works the felt temperature out at a survival player's eye, the core body temperature
/// follows it and the client is told; a core under hypothermia takes health; creative holds it at 37.
#[test]
fn the_core_body_temperature_follows_the_felt_and_hypothermia_hurts() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    for _ in 0..(3.0 * TICK_HZ) as u32 {
        s.tick();
    }
    let felt = s.clients[0].felt.expect("worked out within AIR_EVERY ticks");
    assert!((-60.0..60.0).contains(&felt), "{felt}");
    let rate = s.clients[0].core.rate(felt, 0.0);
    let was = s.clients[0].core.c;
    s.tick();
    let moved = (s.clients[0].core.c - was) * TICK_HZ;
    assert!((moved - rate).abs() < 0.05, "the core moves at its rate: {moved} {rate}");
    s.clients[0].core.c = 33.0;
    drain(l);
    for _ in 0..(6.0 * TICK_HZ) as u32 {
        s.tick();
    }
    assert!(s.clients[0].vitals.health < vitals::MAX, "hypothermia hurts");
    let told: Vec<i16> = drain(l).iter().filter_map(|m| if let ToClient::Vitals { core, .. } = m { Some(*core) } else { None }).collect();
    assert!(told.first().is_some_and(|c| (330..=340).contains(c)), "the client is told: {told:?}");
    s.clients[0].creative = true;
    s.tick();
    assert_eq!(s.clients[0].core, vitals::Core::default(), "creative holds it");
}

/// The felt temperature's rays are marched a few a tick, not all in one tick a player (the spike of a whole set every
/// `AIR_EVERY` ticks), and a still player's set is the one marched all at once, to the bit, within `AIR_EVERY` ticks.
#[test]
fn the_felt_rays_are_spread_over_the_ticks_and_give_the_whole_set() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    links[0].send(ToServer::Input(Input::default()));
    for _ in 0..(3.0 * TICK_HZ) as u32 {
        s.tick();
    }
    // a set begins on the player's own tick of AIR_EVERY
    while s.clients[0].rays.done != 0 {
        s.tick();
    }
    s.clients[0].felt = None;
    let mut ticks = 0;
    while s.clients[0].rays.done == 0 {
        s.tick();
        ticks += 1;
        assert!(ticks <= engine::net::AIR_EVERY, "a set begun within AIR_EVERY ticks");
    }
    let done = s.clients[0].rays.done;
    assert!(done < engine::world::RAYS, "a tick marches some of the rays, not all: {done}");
    let mut ticks = 1;
    while s.clients[0].felt.is_none() {
        let before = s.clients[0].rays.probes;
        s.tick();
        let r = s.clients[0].rays;
        assert!(r.done == 0 || r.probes - before <= tick::FELT_PROBES, "a tick's cells within the budget");
        ticks += 1;
        assert!(ticks <= engine::net::AIR_EVERY, "a whole set within AIR_EVERY ticks");
    }
    let c = &s.clients[0];
    let eye = c.phys.pos + phys::up(&s.world, c.phys.pos) * engine::world::FELT_AT;
    assert_eq!(c.felt, Some(s.world.felt(eye, tick::felt_live(&s.world, s.weather.as_ref(), c.phys.pos)).temp), "the set marched at once");
    // one set every AIR_EVERY ticks, not one after another without end
    let mut sets = 0;
    for _ in 0..2 * engine::net::AIR_EVERY {
        let before = s.clients[0].rays.done;
        s.tick();
        sets += usize::from(before > 0 && s.clients[0].rays.done == 0);
    }
    assert!(sets <= 2, "a set every AIR_EVERY ticks: {sets} in {}", 2 * engine::net::AIR_EVERY);
}

/// Breath through the protocol (draft breath): held under the sea, the breath goes in 30 s and then health a
/// point a second, and the client is told both; surfaced, the breath is back in 2 s; held under, it drowns.
#[test]
fn under_water_the_breath_goes_then_health_and_air_brings_it_back() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let b = &s.world.bodies[0];
    let (sea, centre) = (b.layer_r(b.sea.unwrap()), b.centre);
    let dirs = || (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) });
    let d = dirs().find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    let land = dirs().find(|d| b.height(*d) > sea + 6.0).expect("land");
    // (the dry spot in the open air over the land, clear of any plant)
    let (deep, dry) = (centre + d * (b.height(d) + 0.1), centre + land * (b.height(land) + 4.0));
    let hold = |s: &mut Server, at: DVec3, secs: f64| {
        for _ in 0..(secs * TICK_HZ) as u32 {
            (s.clients[0].phys.pos, s.clients[0].phys.vel) = (at, DVec3::ZERO);
            s.tick();
        }
    };
    let breaths = |got: &[ToClient]| got.iter().filter_map(|m| if let ToClient::Vitals { breath, .. } = m { Some(*breath) } else { None }).collect::<Vec<u8>>();
    drain(l);
    hold(&mut s, deep, 29.0);
    let got = drain(l);
    assert!(s.clients[0].vitals.health == vitals::MAX && breaths(&got).last().is_some_and(|&b| b > 0 && b < 5), "held: {:?}", breaths(&got));
    hold(&mut s, deep, 5.0);
    let h = s.clients[0].vitals.health;
    assert!((15..=17).contains(&h) && breaths(&drain(l)).last() == Some(&0), "then a point a second: health {h}");
    hold(&mut s, dry, 2.5);
    assert_eq!((s.clients[0].vitals.health, breaths(&drain(l)).last()), (h, Some(&vitals::MAX)), "air: the breath back in 2 s");
    hold(&mut s, deep, 60.0);
    assert_eq!(s.clients[0].vitals.dead.as_deref(), Some("ape drowned"));
}

/// The metal sea burns (draft the metal sea): a survival player whose feet are in a layer-0 cell opened down to it
/// loses a point every `vitals::BURN` steps and dies of it; on the floor where it is whole, and in creative, nothing.
#[test]
fn the_metal_sea_burns_a_player_who_steps_into_it() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let b = &s.world.bodies[0];
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let at = |di: i32, z: i32| Block { body: 0, face: f, pos: glam::IVec3::new(i + di, j, z) };
    let feet = |di: i32, z: f64| b.centre + b.dir(f as usize, (i + di) as f64 + 0.5, j as f64 + 0.5) * (b.layer_r(z) + 0.05);
    let (hole, floor) = (feet(0, 0.0), feet(4, 1.0));
    for z in 0..5 {
        s.world.set_block(at(0, z), AIR);
        s.world.set_block(at(4, z + 1), AIR);
    }
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let hold = |s: &mut Server, at: DVec3, secs: f64| {
        for _ in 0..(secs * TICK_HZ) as u32 {
            (s.clients[0].phys.pos, s.clients[0].phys.vel) = (at, DVec3::ZERO);
            s.tick();
        }
    };
    hold(&mut s, floor, 2.0);
    assert_eq!(s.clients[0].vitals.health, vitals::MAX, "the whole floor does not burn");
    l.send(ToServer::Creative(true));
    hold(&mut s, hole, 2.0);
    assert_eq!(s.clients[0].vitals.health, vitals::MAX, "creative is unhurt");
    l.send(ToServer::Creative(false));
    s.tick();
    hold(&mut s, hole, 1.0);
    let lost = vitals::MAX - s.clients[0].vitals.health;
    let want = (1.0 / phys::DT) as u32 / vitals::BURN;
    assert!((want - 1..=want + 1).contains(&(lost as u32)), "lost {lost} in a second, want {want}");
    hold(&mut s, hole, 3.0);
    assert_eq!(s.clients[0].vitals.dead.as_deref(), Some("ape burned in the liquid metal"));
}

/// Lava burns by the metal sea's rule (volcanoes.md step 2): a survival player whose feet are in lava loses a point
/// every `vitals::BURN` steps and dies of it; with dry feet in the pit beside it, nothing.
#[test]
fn lava_burns_a_player_whose_feet_are_in_it() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let z0 = b.layer_of(b.col_height(f, i, j)).floor() as i32 - 3;
    // two pits three deep, walled apart: lava poured in one, the other dry
    for (di, z) in (0..3).flat_map(|z| [(0, z), (3, z)]) {
        s.world.set_block(Block { body: 0, face: f, pos: glam::IVec3::new(i + di, j, z0 + z) }, AIR);
    }
    {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        assert!(water.pour_kind(&g, engine::liquid::Col::new(0, f, i, j), z0, 2 * U, lava));
    }
    let feet = |di: i32| b.centre + b.dir(f as usize, (i + di) as f64 + 0.5, j as f64 + 0.5) * (b.layer_r(z0 as f64) + 0.3);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let hold = |s: &mut Server, at: DVec3, secs: f64| {
        for _ in 0..(secs * TICK_HZ) as u32 {
            (s.clients[0].phys.pos, s.clients[0].phys.vel) = (at, DVec3::ZERO);
            s.tick();
        }
    };
    hold(&mut s, feet(3), 2.0);
    assert_eq!(s.clients[0].vitals.health, vitals::MAX, "dry feet do not burn");
    hold(&mut s, feet(0), 1.0);
    let lost = vitals::MAX - s.clients[0].vitals.health;
    let want = (1.0 / phys::DT) as u32 / vitals::BURN;
    assert!((want - 1..=want + 1).contains(&(lost as u32)), "lost {lost} in a second, want {want}");
    hold(&mut s, feet(0), 3.0);
    assert_eq!(s.clients[0].vitals.dead.as_deref(), Some("ape burned in lava"));
}

/// The metal sea lights the hole (draft the metal sea): a layer-0 cell opened down to it is a light, a cell over it
/// is not, and a save keeps it so.
#[test]
fn a_hole_to_the_metal_sea_is_a_light_and_stays_one_through_a_save() {
    let mut s = Server::baked(1536, 32, 7, channel().1);
    let b = &s.world.bodies[0];
    let (f, i, j) = b.locate(b.spawn);
    let at = |z: i32| Block { body: 0, face: f as u8, pos: glam::IVec3::new(i as i32, j as i32, z) };
    s.world.set_block(at(0), AIR);
    s.world.set_block(at(1), AIR);
    assert_eq!((s.world.lights.get(&at(0)), s.world.lights.get(&at(1))), (Some(&engine::world::CORE_LIGHT), None));
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.lights.get(&at(0)), Some(&engine::world::CORE_LIGHT));
}

/// ADR 0257: lava poured into a pit beside a player warms the air over it, the near gas's plume, and the player is
/// sent that warm air once a second: what its felt temperature and look-at panel read there.
#[test]
fn lava_beside_a_player_warms_the_air_it_feels() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let top = |x: i32, y: i32| b.first_air(b.col_height(f, x, y));
    let pit: Vec<(i32, i32)> = (0..3).flat_map(|di| (0..3).map(move |dj| (i + 3 + di, j + dj))).collect();
    for &(x, y) in &pit {
        for z in 1..=2 {
            s.world.set_block(Block { body: 0, face: f, pos: glam::IVec3::new(x, y, top(x, y) - z) }, AIR);
        }
    }
    for &(x, y) in &pit {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        assert!(water.pour_kind(&g, engine::liquid::Col::new(0, f, x, y), top(x, y) - 2, U, lava));
    }
    l.send(ToServer::hello("ape".into()));
    let stand = s.world.block_centre(Block { body: 0, face: f, pos: glam::IVec3::new(i, j, top(i, j)) });
    l.send(ToServer::Move { pos: stand.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    for _ in 0..(10 * TICK_HZ as usize) {
        s.tick();
    }
    let warm: Vec<(Block, f32)> = drain(l).into_iter().filter_map(|m| if let ToClient::WarmAir(v) = m { Some(v) } else { None }).next_back().expect("warm air sent");
    let (x, y) = pit[4];
    let over = warm.iter().filter(|(c, _)| (c.pos.x, c.pos.y) == (x, y)).map(|&(c, t)| (c.pos.z - top(x, y), t)).max_by(|a, b| a.1.total_cmp(&b.1));
    eprintln!("{} warm cells sent, {} in the store; the hottest over the pit's middle: {over:?}", warm.len(), s.gas.len());
    let (dz, t) = over.expect("air over the lava warmer");
    assert!(t > 40.0 && dz >= -1, "the air over the lava is hot: {t} C, {dz} layers over the ground");
    // a client's world given it reads it as the air there
    let (cell, t) = *warm.iter().find(|(c, _)| (c.pos.x, c.pos.y) == (x, y)).unwrap();
    s.world.warm_air = warm.into_iter().collect();
    assert_eq!(s.world.block_temp(cell, None), t as f64, "the look-at panel's air");
}

/// The developer, 2026-11-30: one need, hunger. Fed and still, a player at the bottom of what was thirst loses
/// nothing and heals ("/thirst" is no command any more).
#[test]
fn no_one_is_harmed_by_thirst() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/thirst 0".into()));
    l.send(ToServer::Chat("/hurt 3".into()));
    s.tick();
    let hurt = s.clients[0].vitals.health;
    for _ in 0..(30.0 * TICK_HZ) as usize {
        s.tick();
    }
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].vitals.health >= hurt, "{:?}", s.clients[0].vitals);
}
