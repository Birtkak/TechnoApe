//! The dev laser and dev heat gun (ADR draft-dev-tools): the power clamped, the laser's blocks a tick within its cap,
//! the heat gun warming rock to lava and boiling water, refused to a player who is no operator.
use super::*;
use crate::devtools::{BEAM_EDITS, HEAT_GUN, LASER};

/// A creative player `at`, looking straight down, the dev tool `tool` in hand.
fn holding(s: &mut Server, l: &Link<ToServer, ToClient>, tool: &str, at: DVec3) -> DVec3 {
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat(format!("/give {tool}")));
    l.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: -90.0 });
    s.tick();
    let id = ITEMS.named(tool).expect("the dev tool's row");
    let k = s.clients[0].slots.iter().position(|x| x.is_some_and(|st| st.item == id)).expect("given");
    assert!(k < items::HOTBAR, "on the hotbar");
    l.send(ToServer::Hand(k as u8));
    s.tick();
    -phys::up(&s.world, at)
}

fn beam(l: &Link<ToServer, ToClient>, down: DVec3, power: f32) {
    l.send(ToServer::Beam(Some((down.as_vec3().to_array(), power))));
}

/// The solid cells of the box `k` cells round cell b.
fn solids(s: &Server, b: Block, k: i32) -> usize {
    (-k..=k).flat_map(|i| (-k..=k).flat_map(move |j| (-k..=k).map(move |l| glam::IVec3::new(i, j, l)))).filter(|&d| BLOCKS.solid(s.world.block(Block { pos: b.pos + d, ..b }))).count()
}

#[test]
fn the_server_clamps_a_beams_power() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], LASER, pole);
    for (sent, took) in [(1e9, 10_000.0), (0.0, 1.0), (-5.0, 1.0), (f32::NAN, 1.0), (f32::INFINITY, 1.0), (340.0, 340.0)] {
        beam(&links[0], down, sent);
        s.tick();
        assert_eq!(s.clients[0].beam.map(|b| b.power), Some(took), "sent {sent}");
    }
    // a direction that is none lets go
    links[0].send(ToServer::Beam(Some(([0.0, 0.0, 0.0], 50.0))));
    s.tick();
    assert_eq!(s.clients[0].beam, None);
}

#[test]
fn a_laser_takes_its_power_in_blocks_a_second_within_its_cap() {
    let (mut s, links) = server_with(1);
    let (pole, ground) = on_land(&s);
    let down = holding(&mut s, &links[0], LASER, pole);
    let floor = Block { pos: ground.pos - glam::IVec3::Z * 2, ..ground };
    let before = solids(&s, floor, 30);
    // 100 blocks a second for a second: 100 blocks, five a tick, out of the ground
    beam(&links[0], down, 100.0);
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    links[0].send(ToServer::Beam(None));
    s.tick();
    assert_eq!(s.dev_taken, 100);
    assert!(before - solids(&s, floor, 30) >= 80, "the ground is short of them (some may slide as bodies)");
    // let go, nothing more
    s.tick();
    assert_eq!(s.dev_taken, 100);
    // the most: 10,000 a second asked, `BEAM_EDITS` a tick taken
    beam(&links[0], down, 10_000.0);
    let t0 = Instant::now();
    s.tick();
    assert_eq!(s.dev_taken - 100, BEAM_EDITS as u64, "a tick at the most takes the cap");
    for _ in 1..10 {
        s.tick();
    }
    let ms = t0.elapsed().as_secs_f64() * 100.0;
    links[0].send(ToServer::Beam(None));
    s.tick();
    let most = s.dev_taken - 100;
    println!("laser at 10,000x: {most} blocks in 10 ticks, {ms:.1} ms a tick");
    // (the test planet's closed floor is a few tens of metres down: the hole meets it, and there takes nothing)
    assert!(most > 9 * BEAM_EDITS as u64 && most <= 10 * BEAM_EDITS as u64, "{most}");
}

#[test]
fn a_dev_tool_is_refused_to_a_player_who_is_no_operator() {
    let (mut s, links) = server_with(1);
    let (pole, ground) = on_land(&s);
    let down = holding(&mut s, &links[0], LASER, pole);
    s.admin_all = false;
    let before = solids(&s, ground, 12);
    beam(&links[0], down, 10_000.0);
    for _ in 0..5 {
        s.tick();
    }
    assert_eq!(solids(&s, ground, 12), before);
    assert_eq!(s.clients[0].beam, None, "the beam is let go");
}

#[test]
fn a_heat_gun_warms_rock_and_melts_it_into_lava_at_the_most() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    let rest = s.dev_heat_at(hit);
    // a gentle warm: 1x for a second, some 3 K
    beam(&links[0], down, 1.0);
    let t0 = Instant::now();
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    let ms1 = t0.elapsed().as_secs_f64() * 1000.0 / TICK_HZ;
    let warm = s.dev_heat_at(hit);
    assert!(warm > rest + 1.0 && warm < rest + 10.0, "{rest} C to {warm} C");
    assert_ne!(s.world.block(hit), AIR);
    // the most: the rock melts within a tick or two, lava where it stood
    let erupted = s.world.water.erupted;
    beam(&links[0], down, 10_000.0);
    let t0 = Instant::now();
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0 / TICK_HZ;
    assert_eq!(s.world.block(hit), AIR, "melted");
    let m3 = (s.world.water.erupted - erupted) / U;
    println!("heat gun on rock: {ms1:.1} ms a tick at 1x, {ms:.1} ms at 10,000x ({m3} m3 melted)");
    assert!(m3 >= 10, "{m3} m3 of lava poured");
}

#[test]
fn a_heat_gun_boils_water_at_high_power() {
    let (mut s, links) = server_with(1);
    let b = s.world.bodies[0].clone();
    let sea = b.layer_r(b.sea.unwrap());
    let d = (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    let down = holding(&mut s, &links[0], HEAT_GUN, b.centre + d * (sea + 2.0));
    let vapour = |s: &Server| s.world.water.vapour.get(&engine::fluids::WATER).copied().unwrap_or(0);
    let v0 = vapour(&s);
    beam(&links[0], down, 10_000.0);
    let t0 = Instant::now();
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0 / TICK_HZ;
    let boiled = (vapour(&s) - v0) as f64 / U as f64;
    println!("heat gun on water at 10,000x: {ms:.1} ms a tick");
    // its steam seen (bugs/2026-12-09_19-03-28: "barely steam coming from water"): the client told of the boil, in
    // many cells, not one
    let steam: std::collections::BTreeSet<_> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v) } else { None }).flatten().filter_map(|e| if let engine::events::Event::Boil { at, .. } = e { Some((at.face, at.pos.to_array())) } else { None }).collect();
    assert!(steam.len() >= 8, "{} cells of steam", steam.len());
    // 100 GW for a second: some 38 m3, as `boil`'s rule reckons it
    assert!(boiled > 30.0 && boiled < 45.0, "{boiled} m3 boiled");
    let _ = down;
}

/// The review of 7e5f621c: a closed floor (ADR 0179) is never dug, so the laser neither takes nor tells it.
#[test]
fn a_laser_on_a_closed_floor_changes_nothing_and_sends_nothing() {
    let (mut s, links) = server_with(1);
    let (pole, ground) = on_land(&s);
    let floor = Block { pos: glam::IVec3::new(ground.pos.x, ground.pos.y, 0), ..ground };
    assert!(s.world.closed_floor(floor), "the test body has no metal sea");
    // a pit down to the floor, 13 x 13 (its walls out of the bowl's reach at 100x)
    for di in -6..=6 {
        for dj in -6..=6 {
            for z in 1..=ground.pos.z + 2 {
                s.world.set_block(Block { pos: glam::IVec3::new(ground.pos.x + di, ground.pos.y + dj, z), ..ground }, AIR);
            }
        }
    }
    let up = phys::up(&s.world, pole);
    let feet = s.world.block_centre(Block { pos: floor.pos + glam::IVec3::Z, ..floor }) - up * 0.45;
    let down = holding(&mut s, &links[0], LASER, feet);
    drain(&links[0]);
    beam(&links[0], down, 100.0);
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    assert_eq!(s.dev_taken, 0);
    let told: usize = drain(&links[0]).iter().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.iter().filter(|e| e.0.pos.z == 0).count()) } else { None }).sum();
    assert_eq!(told, 0, "no floor cell told");
}

/// The review of 7e5f621c: ice the heat gun melts is water where it stood, not lava.
#[test]
fn heated_ice_becomes_water_not_lava() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    s.world.set_block(hit, BLOCKS.id("ice"));
    let erupted = s.world.water.erupted;
    // 10x (100 MW): a block of ice (334 MJ) melts in some 3.3 s, its water boils only in some 26 s
    beam(&links[0], down, 10.0);
    for _ in 0..5 * TICK_HZ as u32 {
        s.tick();
    }
    assert_eq!(s.world.block(hit), AIR, "melted");
    assert_eq!(s.world.water.erupted, erupted, "no lava");
    let g = s.world.ground();
    let wet = (-1..=1).any(|dz| s.world.water.kind_in(&g, World::col(hit), hit.pos.z + dz) == Some(engine::fluids::WATER));
    assert!(wet, "its water lies there");
}

/// Molten metals (ADR draft-molten-metals): a block of copper the heat gun melts is a block of molten copper where it
/// stood, no lava; left alone it freezes back into a block of copper, every unit booked on the way.
#[test]
fn heated_copper_melts_into_molten_copper_and_freezes_back_into_copper() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    let copper = BLOCKS.id("copper");
    s.world.set_block(hit, copper);
    let molten = engine::fluids::FLUIDS.now().kind("molten copper").expect("the molten copper row");
    let ledger = |s: &Server| s.world.water.counted_of(molten) + s.world.water.froze.get(&molten).copied().unwrap_or(0);
    let (erupted, l0) = (s.world.water.erupted, ledger(&s));
    // 1,000x (10 GW): copper's 5.7 GJ in some 0.6 s; let go once it has melted (the rock round it would follow)
    beam(&links[0], down, 1000.0);
    for _ in 0..TICK_HZ as u32 {
        s.tick();
        if s.world.block(hit) != copper {
            break;
        }
    }
    links[0].send(ToServer::Beam(None));
    s.tick();
    assert_ne!(s.world.block(hit), copper, "melted");
    assert_eq!(s.world.water.erupted, erupted, "no lava");
    assert_eq!(s.world.water.total_of(molten), U, "a block of molten copper");
    assert_eq!(ledger(&s), l0, "booked out of what froze, as a thaw is");
    // left to cool (the world's heat at its own pace, coarse steps): it freezes back into one block of copper
    let count = |s: &Server| (-2..=2).flat_map(|i| (-2..=2).flat_map(move |j| (-3..=1).map(move |l| glam::IVec3::new(i, j, l)))).filter(|&d| s.world.block(Block { pos: hit.pos + d, ..hit }) == copper).count();
    let mut t = 0;
    while s.world.water.total_of(molten) > 0 && t < 20_000 {
        s.world.cool_fluids(60.0, |_| false);
        s.world.step_water();
        t += 1;
    }
    assert_eq!(s.world.water.total_of(molten), 0, "frozen through in {t} minutes");
    assert_eq!(count(&s), 1, "the same block of copper");
    assert_eq!(ledger(&s), l0, "every unit booked back to what froze: the metal kept through the whole cycle");
}

/// Other players see the beam (ADR 0361): a second client near the first is told its beam as it starts (who, from its
/// eye, the way, the tool, the power), again when the power changes, and an empty list when it is let go; the one who
/// fires is not told its own. A beam that does not fit is refused where it arrives.
#[test]
fn a_second_client_sees_the_first_players_beam_and_its_end() {
    let (mut s, links) = server_with(2);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], LASER, pole);
    links[1].send(ToServer::hello("other".into()));
    links[1].send(ToServer::Move { pos: (pole + down.cross(DVec3::X).normalize() * 4.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(&links[0]);
    drain(&links[1]);
    // (up, at the sky: the ground under it untouched, its eye still)
    let down = -down;
    let beams = |l: &Link<ToServer, ToClient>| -> Vec<Vec<engine::net::Beam>> { drain(l).into_iter().filter_map(|m| if let ToClient::Beams(v) = m { Some(v) } else { None }).collect() };
    beam(&links[0], down, 100.0);
    s.tick();
    let seen = beams(&links[1]);
    let id = s.clients[0].player.id;
    let b = seen.last().and_then(|v| v.first()).copied().expect("told the beam");
    assert_eq!((b.id, b.tool, b.power), (id, 0, 100.0));
    assert!(DVec3::from_array(b.from).distance(pole + down * phys::EYE) < 0.5, "from the eye");
    assert!(b.dir.iter().zip(down.as_vec3().to_array()).all(|(a, d)| (a - d).abs() < 1e-4), "along its way");
    assert!(engine::net::fits(&s.world, &ToClient::Beams(vec![b])));
    assert!(beams(&links[0]).iter().all(|v| v.is_empty()), "not told its own");
    // nothing new: not sent again until the second's refresh
    s.tick();
    let again = beams(&links[1]);
    assert!(again.is_empty(), "unchanged, not sent: {b:?} then {again:?}");
    beam(&links[0], down, 400.0);
    s.tick();
    assert_eq!(beams(&links[1]).last().and_then(|v| v.first()).map(|b| b.power), Some(400.0), "the change told");
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    assert!(!beams(&links[1]).is_empty(), "the refresh");
    links[0].send(ToServer::Beam(None));
    s.tick();
    assert_eq!(beams(&links[1]).last(), Some(&Vec::new()), "its end told");
    // refused where it arrives: a way that is none, a power past the most, a tool there is not
    for bad in [engine::net::Beam { dir: [f32::NAN, 0.0, 0.0], ..b }, engine::net::Beam { power: 1e9, ..b }, engine::net::Beam { tool: 7, ..b }] {
        assert!(!engine::net::fits(&s.world, &ToClient::Beams(vec![bad])), "{bad:?}");
    }
}

/// Heated rock cools and its heat spreads (ADR 0361's amendment): rock the heat gun left at 800 C over the rest under
/// open air conducts into the rock beside it, which warms; its open face gives heat to the air; every joule is in the
/// cells, lost at the faces, or forgotten at rest; in time the cell is back at rest and the map empty.
#[test]
fn heated_rock_cools_to_rest_warming_its_neighbours_and_its_heat_is_kept() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    let rest = s.dev_heat_at(hit);
    let per_k = crate::devtools::rock_per_k();
    let e0 = 800.0 * per_k;
    s.dev_heat.insert(hit, e0);
    let under = Block { pos: hit.pos - glam::IVec3::Z, ..hit };
    let total = |s: &Server| s.dev_heat.values().sum::<f64>();
    let (mut faces, mut gone) = (0.0, 0.0);
    let mut warmed = false;
    for k in 0..600 {
        let (f, g, m) = s.dev_conduct(1.0, &mut Vec::new());
        assert_eq!(m, 0.0, "rock this warm melts nothing");
        faces += f;
        gone += g;
        warmed |= s.dev_heat_at(under) > rest + 1.0;
        if k < 60 {
            assert!(f > 0.0, "its open face gives heat to the air");
        }
        let err = (total(&s) + faces + gone - e0).abs();
        assert!(err < 1e-6 * e0, "step {k}: {err} J not kept");
    }
    let after = s.dev_heat_at(hit);
    eprintln!("800 K over rest: {:.0} K over after 10 minutes; {:.0} % lost at the faces, {:.1} % forgotten, {} cells", after - rest, 100.0 * faces / e0, 100.0 * gone / e0, s.dev_heat.len());
    assert!(after < rest + 600.0, "cooled: {after} C");
    assert!(warmed, "the rock under it warmed");
    let t0 = Instant::now();
    let mut n = 600;
    let (mut steps, mut most) = (0, 0);
    while !s.dev_heat.is_empty() && n < 2_000_000 {
        most = most.max(s.dev_heat.len());
        s.dev_conduct(60.0, &mut Vec::new());
        n += 60;
        steps += 1;
    }
    eprintln!("back at rest in {n} s; {steps} steps of up to {most} cells, {:.3} ms a step", t0.elapsed().as_secs_f64() * 1000.0 / steps as f64);
    assert!(s.dev_heat.is_empty(), "every cell forgotten at rest");
    // its cost: a step over 32,768 held cells (a 32 m cube under the ground at 100 K), the cap's half
    for i in -16..16 {
        for j in -16..16 {
            for l in -32..0 {
                s.dev_heat.insert(Block { pos: hit.pos + glam::IVec3::new(i, j, l), ..hit }, 100.0 * per_k);
            }
        }
    }
    // (a tick steps a twentieth of them: the slowest of the twenty parts)
    let mut ms: Vec<f64> = Vec::new();
    for part in 0..2 * TICK_HZ as u64 {
        let t0 = Instant::now();
        s.dev_conduct_part(1.0, Some(part % TICK_HZ as u64), &mut { usize::MAX }, &mut Vec::new());
        ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let most = ms.iter().copied().fold(0.0, f64::max);
    ms.sort_by(f64::total_cmp);
    eprintln!("a tick's part of {} cells: median {:.2} ms, {most:.2} ms at the most", 32 * 32 * 32, ms[ms.len() / 2]);
}

/// The review of 82710449: rock heated past a block's melt (conduction into snow) is no store of free energy: the beam
/// spends nothing on a cell already past its melt, which melts on its own heat, and melts nothing more than its own
/// joules pay for.
#[test]
fn a_beam_melts_no_more_than_its_energy_and_the_heat_already_there() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    s.world.set_block(hit, BLOCKS.id("snow"));
    let (_, _, snow) = engine::fluids::melt_of(BLOCKS.id("snow"));
    // 200 snow blocks' melt kept in it (some 8 GJ: more than a block of rock takes)
    s.dev_heat.insert(hit, 200.0 * snow);
    let taken = s.dev_taken;
    // 1x for a tick: 0.5 MJ, not a block of rock's 4.6 GJ
    beam(&links[0], down, 1.0);
    s.tick();
    links[0].send(ToServer::Beam(None));
    s.tick();
    assert_eq!(s.dev_taken - taken, 1, "the snow melted on its own heat, nothing more");
}

/// Conducted heat melts: snow beside rock held hot melts into its water once it has taken its melt.
#[test]
fn snow_beside_hot_rock_melts_by_conduction() {
    let (mut s, _links) = server_with(1);
    let (_, ground) = on_land(&s);
    let snow = Block { pos: ground.pos + glam::IVec3::Z, ..ground };
    s.world.set_block(snow, BLOCKS.id("snow"));
    // (rock: `on_land`'s cell may be the open one over the ground, which no longer conducts as rock)
    s.world.set_block(ground, BLOCKS.id("granite"));
    let per_k = crate::devtools::cap_of(s.world.block(ground));
    let (mut melted, mut changed) = (0.0, Vec::new());
    // (held at 1000 K over its rest: snow passes heat poorly, 0.08 W/(m K), so it takes some fifteen minutes)
    for _ in 0..3600 {
        s.dev_heat.insert(ground, 1000.0 * per_k);
        melted += s.dev_conduct(1.0, &mut changed).2;
        if s.world.block(snow) != BLOCKS.id("snow") {
            break;
        }
    }
    assert_eq!(s.world.block(snow), AIR, "melted");
    assert!(changed.contains(&(snow, AIR)), "told as an edit");
    assert!(melted > 0.0);
}

/// The review of 82710449: a full heat map keeps its hottest cells; a new hot cell evicts the coldest, never all.
#[test]
fn a_full_heat_map_keeps_its_hottest_cells() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    let per_k = crate::devtools::rock_per_k();
    let hot = Block { pos: hit.pos - glam::IVec3::Z * 3, ..hit };
    s.dev_heat.insert(hot, 900.0 * per_k);
    // the rest of the map cold rock far under (2 K over its rest), to the cap
    let mut k = 0;
    while s.dev_heat.len() < crate::devtools::HEAT_CELLS {
        let b = Block { pos: glam::IVec3::new(k % 200, (k / 200) % 200, 5 + k / 40_000), ..hit };
        s.dev_heat.insert(b, 2.0 * per_k);
        k += 1;
    }
    beam(&links[0], down, 1.0);
    s.tick();
    assert!(s.dev_heat.len() <= crate::devtools::HEAT_CELLS && s.dev_heat.len() > crate::devtools::HEAT_CELLS / 2, "{}", s.dev_heat.len());
    assert!(s.dev_heat_at(hot) > 800.0, "the hottest kept");
    assert!(s.dev_heat_at(hit) > s.dev_heat_at(Block { pos: glam::IVec3::new(0, 0, 5), ..hit }), "the beam's cell held");
}

/// The review of 82710449: snow the heat gun melts into water keeps the water ledger whole.
#[test]
fn melted_snow_keeps_the_water_ledger() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    s.world.set_block(hit, BLOCKS.id("snow"));
    let l0 = s.water_ledger();
    beam(&links[0], down, 10.0);
    for _ in 0..TICK_HZ as u32 {
        s.tick();
        if s.world.block(hit) != BLOCKS.id("snow") {
            break;
        }
    }
    links[0].send(ToServer::Beam(None));
    s.tick();
    assert_ne!(s.world.block(hit), BLOCKS.id("snow"), "melted");
    assert_eq!(s.water_ledger(), l0, "its water booked");
}

/// The review of 7e5f621c: a beam held through a tick it cannot fire (dead, a body not in) is kept, not dropped.
#[test]
fn a_beam_survives_a_tick_it_cannot_fire() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], LASER, pole);
    beam(&links[0], down, 100.0);
    s.tick();
    s.clients[0].vitals.dead = Some("a test".into());
    s.tick();
    assert!(s.clients[0].beam.is_some(), "kept while it cannot fire");
    s.clients[0].vitals.dead = None;
    let taken = s.dev_taken;
    s.tick();
    assert!(s.dev_taken > taken, "fires again");
}

/// The six cells beside cell b on its own face (the tests' cells lie away from the edges unless they say so).
fn six(b: Block) -> [Block; 6] {
    [glam::IVec3::X, glam::IVec3::NEG_X, glam::IVec3::Y, glam::IVec3::NEG_Y, glam::IVec3::Z, glam::IVec3::NEG_Z].map(|d| Block { pos: b.pos + d, ..b })
}

/// The heat map is saved (ADR 0361 amended): every held cell's heat and the fluid the melts owe come back from a
/// save, and are kept on the next tick (not forgotten as another world's).
#[test]
fn the_heat_map_is_kept_through_a_save() {
    let (mut s, _links) = server_with(1);
    let (_, ground) = on_land(&s);
    let n = s.world.bodies[0].n;
    let cells = [Block { pos: ground.pos - glam::IVec3::Z * 4, ..ground }, Block { pos: glam::IVec3::new(n - 1, 3, ground.pos.z - 9), ..ground }];
    for (k, b) in cells.into_iter().enumerate() {
        s.dev_heat.insert(b, 4.0e8 * (k + 1) as f64);
    }
    s.dev_owed.insert(2, 0.51);
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.dev_heat, s.dev_heat, "every cell's heat");
    assert_eq!(back.dev_owed, s.dev_owed, "what the melts owe");
    let mut back = back;
    back.tick();
    assert!(cells.iter().all(|b| back.dev_heat.contains_key(b)), "not forgotten as another world's");
}

/// Each material holds and passes heat as it does (ADR 0361 amended, data/thermal.toml): a copper cell 100 K over
/// its rest in granite gives each face the series conductance of the two half-cells times the difference, and each
/// granite cell warms by that over granite's own capacity.
#[test]
fn heat_flows_from_hot_copper_into_cold_rock_at_the_series_rate() {
    use engine::interior::{HEAT_PACE, LIGHT};
    let (mut s, _links) = server_with(1);
    let (_, ground) = on_land(&s);
    let c = Block { pos: ground.pos - glam::IVec3::Z * 6, ..ground };
    let (copper, granite) = (BLOCKS.id("copper"), BLOCKS.id("granite"));
    s.world.set_block(c, copper);
    for b in six(c) {
        s.world.set_block(b, granite);
    }
    let th = &*engine::thermal::THERMAL;
    let ((kc, cc), (kr, cr)) = (th.of(copper), th.of(granite));
    assert!(kc > 100.0 * kr && cc != cr, "copper and rock are not alike");
    let t = 100.0;
    s.dev_heat.insert(c, t * cc);
    let (f, g, _) = s.dev_conduct(1.0, &mut Vec::new());
    let pair = 2.0 * kc * kr / (kc + kr) * HEAT_PACE * LIGHT * t;
    let lost = t * cc - s.dev_heat[&c];
    assert!((lost - 6.0 * pair).abs() < 1e-9 * lost, "{lost} J given, {} J by the series conductance", 6.0 * pair);
    let rest = engine::liquid::AMBIENT as f64;
    for b in six(c) {
        assert!((s.dev_heat_at(b) - rest - pair / cr).abs() < 1e-9, "{:?} warmed {} K, {} K owed", b.pos, s.dev_heat_at(b) - rest, pair / cr);
    }
    assert_eq!((f, g), (0.0, 0.0), "nothing at a face, nothing forgotten");
}

/// Energy is kept across a material boundary: copper at the same temperature as the rock round it passes it
/// nothing (temperature is heat over each one's capacity), and copper hotter than it gives every joule it loses to
/// the cells, the faces or the rest.
#[test]
fn energy_is_kept_across_a_material_boundary() {
    let (mut s, _links) = server_with(1);
    let (_, ground) = on_land(&s);
    let c = Block { pos: ground.pos - glam::IVec3::Z * 6, ..ground };
    let (copper, granite) = (BLOCKS.id("copper"), BLOCKS.id("granite"));
    s.world.set_block(c, copper);
    let th = &*engine::thermal::THERMAL;
    for b in six(c) {
        s.world.set_block(b, granite);
        s.dev_heat.insert(b, 50.0 * th.of(granite).1);
    }
    s.dev_heat.insert(c, 50.0 * th.of(copper).1);
    s.dev_conduct(1.0, &mut Vec::new());
    assert!((s.dev_heat_at(c) - engine::liquid::AMBIENT as f64 - 50.0).abs() < 1e-9, "no flow at one temperature: {} C", s.dev_heat_at(c));
    s.dev_heat.clear();
    let e0 = 600.0 * th.of(copper).1;
    s.dev_heat.insert(c, e0);
    let (mut faces, mut gone) = (0.0, 0.0);
    for k in 0..300 {
        let (f, g, _) = s.dev_conduct(1.0, &mut Vec::new());
        faces += f;
        gone += g;
        let err = (s.dev_heat.values().sum::<f64>() + faces + gone - e0).abs();
        assert!(err < 1e-6 * e0, "step {k}: {err} J not kept");
    }
    assert!(s.dev_heat.keys().any(|b| s.world.block(*b) == granite), "the rock took heat");
}

/// An ore melts into lava and its metal (ADR 0361 amended): a malachite block gives its ingot's kilogram of copper as
/// molten copper (a fraction of a unit, owed, not lost) and lava for the rest; the mass melted is the mass poured.
#[test]
fn a_melted_ore_gives_its_metal_and_keeps_its_mass() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    let ore = BLOCKS.id("malachite");
    s.world.set_block(hit, ore);
    let rows = engine::fluids::FLUIDS.now();
    let (lava, molten) = (rows.kind("lava").unwrap(), rows.kind("molten copper").unwrap());
    let (erupted, taken) = (s.world.water.erupted, s.dev_taken);
    let owed = |s: &Server, k: u8| s.dev_owed.get(&k).copied().unwrap_or(0.0);
    let metal = |s: &Server| s.world.water.total_of(molten) as f64 + owed(s, molten);
    beam(&links[0], down, 1000.0);
    for _ in 0..2 * TICK_HZ as u32 {
        s.tick();
        if s.world.block(hit) != ore {
            break;
        }
    }
    links[0].send(ToServer::Beam(None));
    s.tick();
    assert_ne!(s.world.block(hit), ore, "melted");
    let kg_unit = |k: u8| rows.get(k).density as f64 / U as f64;
    let ingot = engine::recipes::mass(ITEMS.named("copper ingot").unwrap());
    let cu = metal(&s) * kg_unit(molten);
    assert!((cu - ingot).abs() < 1e-9, "{cu} kg of copper, the ingot's {ingot}");
    assert!(owed(&s, molten) > 0.0, "under a unit: owed, not lost");
    let lava_kg = ((s.world.water.erupted - erupted) as f64 + owed(&s, lava)) * kg_unit(lava);
    let melted = (s.dev_taken - taken) as f64 * engine::rigid::BLOCK_KG;
    assert!((lava_kg + cu - melted).abs() < 1e-6, "{lava_kg} kg of lava and {cu} of copper from {melted} kg melted");
}

/// Heat crosses a face's edge (ADR 0361 amended): a hot cell at the last column of its face warms the cell beside it
/// on the next face (`world::fold`, as water flows), and the beam's ball over the edge takes cells on both faces.
#[test]
fn heat_and_the_beams_ball_cross_a_face_edge() {
    let (mut s, _links) = server_with(1);
    let (_, ground) = on_land(&s);
    let n = s.world.bodies[0].n;
    let a = Block { pos: glam::IVec3::new(n - 1, n / 2, ground.pos.z - 8), ..ground };
    let (f, i, j) = engine::world::fold(a.face as usize, n, n / 2, n);
    let b = Block { face: f as u8, pos: glam::IVec3::new(i, j, a.pos.z), ..a };
    assert_ne!(b.face, a.face);
    let granite = BLOCKS.id("granite");
    s.world.set_block(a, granite);
    s.world.set_block(b, granite);
    s.dev_heat.insert(a, 500.0 * engine::thermal::THERMAL.of(granite).1);
    s.dev_conduct(1.0, &mut Vec::new());
    assert!(s.dev_heat_at(b) > engine::liquid::AMBIENT as f64 + 0.01, "the next face's cell warmed: {} C", s.dev_heat_at(b));
    let cells = crate::devtools::ball(&s.world, a, 3.0, |_| true);
    assert!(cells.iter().any(|c| c.face == a.face) && cells.iter().any(|c| c.face == b.face), "both faces");
    let mut once = cells.clone();
    once.sort_by_key(|c| (c.face, c.pos.x, c.pos.y, c.pos.z));
    once.dedup();
    assert_eq!(once.len(), cells.len(), "each cell once");
}

/// The review of 3815b871: a cell whose melt finds no room (its gap at its most layers, none of lava) stays the
/// block it was and keeps its heat; no joule is lost.
#[test]
fn a_melt_with_no_room_keeps_its_heat() {
    let (mut s, _links) = server_with(1);
    let (_, ground) = on_land(&s);
    let (tin, granite) = (BLOCKS.id("tin"), BLOCKS.id("granite"));
    s.world.set_block(ground, tin);
    let rows = engine::fluids::FLUIDS.now();
    {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        for name in ["water", "oil", "molten copper", "molten iron"] {
            assert!(water.pour_kind(&g, World::col(ground), ground.pos.z, 64, rows.kind(name).unwrap()), "{name} poured");
        }
    }
    // tin just short of its melt (no layer of molten tin can be added), warmed past it by hot rock round it
    let melt = engine::fluids::melt_of(tin).2;
    for d in [glam::IVec3::X, glam::IVec3::NEG_X, glam::IVec3::Y, glam::IVec3::NEG_Y, glam::IVec3::NEG_Z] {
        let hot = Block { pos: ground.pos + d, ..ground };
        s.world.set_block(hot, granite);
        s.dev_heat.insert(hot, 1000.0 * crate::devtools::cap_of(granite));
    }
    s.dev_heat.insert(ground, melt - 1.0);
    let e0: f64 = s.dev_heat.values().sum();
    let (f, g, m) = s.dev_conduct(1.0, &mut Vec::new());
    assert_eq!(s.world.block(ground), tin, "no room: not melted");
    assert_eq!(m, 0.0);
    assert!(s.dev_heat.get(&ground).is_some_and(|&e| e >= melt), "its heat kept");
    let err = (s.dev_heat.values().sum::<f64>() + f + g - e0).abs();
    assert!(err < 1e-6 * e0, "{err} J lost");
}

/// The review of 3815b871: every ore a furnace melt turns into an ingot or nugget of a metal with a molten row (by
/// the block's own item or its rubble's) has that metal in `ore_metal`, at the melt's mass a block.
#[test]
fn every_smelted_ore_has_its_metal() {
    let rows = engine::fluids::FLUIDS.now();
    let mut seen = 0;
    for w in engine::recipes::RECIPES.works.iter().filter(|w| w.mould.is_none() && w.with.is_none()) {
        let Some(out) = ITEMS.get(w.out.0) else { continue };
        let Some(metal) = out.name.strip_suffix(" ingot").or_else(|| out.name.strip_suffix(" nugget")) else { continue };
        let Some(k) = rows.kind(&format!("molten {metal}")) else { continue };
        // the block the input is, or the block whose rubble it is
        let Some(d) = BLOCKS.get(w.input.0) else { continue };
        let ore = d.rubble_of.unwrap_or(d.id);
        if engine::fluids::melt_of(ore).0 != rows.kind("lava").unwrap() {
            continue;
        }
        let kg = w.out.1 as f64 * engine::recipes::mass(w.out.0) / w.input.1 as f64;
        assert_eq!(crate::devtools::ore_metal(ore), Some((k, kg)), "{} ({})", BLOCKS.get(ore).unwrap().name, w.name);
        seen += 1;
    }
    for (ore, kg) in [("malachite", 1.0), ("chalcopyrite", 1.0), ("cassiterite", 1.0), ("bog iron", 1.0), ("hematite", 1.0), ("tin gravel", 0.5)] {
        assert_eq!(crate::devtools::ore_metal(BLOCKS.id(ore)).map(|m| m.1), Some(kg), "{ore}");
    }
    assert!(crate::devtools::ore_metal(BLOCKS.id("copper gravel")).is_some_and(|m| (m.1 - 1.0 / 9.0).abs() < 1e-12));
    assert_eq!(crate::devtools::ore_metal(BLOCKS.id("granite")), None, "plain rock holds none");
    assert!(seen >= 7, "{seen} melts");
}

/// Pours `n` units of fluid `k` into cell b's gap.
fn pour(s: &mut Server, b: Block, n: i64, k: u8) {
    let World { bodies, edits, water, sky, time, .. } = &mut s.world;
    let g = engine::world::Solid::at(bodies, edits, sky, *time);
    assert!(water.pour_kind(&g, World::col(b), b.pos.z, n, k), "poured");
}

/// The bug hunt of 2026-12-02 (S3): the heat gun on a trickle of water owes it no more than a unit's boil whatever
/// the water was short of; it grew a tick's heat a tick, and the ball it boiled in with it.
#[test]
fn a_heat_gun_on_a_trickle_of_water_owes_no_more_than_a_unit() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    // a hole a cell deep, a unit of water poured into it each tick
    s.world.set_block(hit, AIR);
    s.world.regap(hit);
    beam(&links[0], down, 10_000.0);
    let tick_j = 10_000.0 * crate::devtools::HEAT_W / TICK_HZ;
    for k in 0..10 {
        pour(&mut s, hit, 1, engine::fluids::WATER);
        s.tick();
        let due = s.clients[0].beam.expect("held").due;
        assert!(due <= tick_j, "tick {k}: {due:e} J owed, a tick's heat is {tick_j:e}");
    }
}

/// The bug hunt of 2026-12-02 (S4): an ore's rubble (a crater's blanket, a fall) holds its ore's metal; `ORES` is by
/// the ore, and the rubble's own id found none, so it melted into lava alone.
#[test]
fn an_ores_rubble_holds_its_metal() {
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let mut seen = 0;
    for d in BLOCKS.placeable().filter(|d| d.rubble_of.is_some()) {
        let ore = d.rubble_of.unwrap();
        assert_eq!(crate::devtools::ore_metal(d.id), crate::devtools::ore_metal(ore), "{}", d.name);
        seen += crate::devtools::ore_metal(ore).is_some() as usize;
    }
    assert!(seen >= 3, "{seen} rubbles of an ore");
    assert_eq!(engine::fluids::melt_of(BLOCKS.id("malachite rubble")).0, lava, "it melts as rock does");
}

/// The bug hunt of 2026-12-02 (S5): a beam that warms a cell to its melt where the melt finds no room keeps the heat
/// it put in (the cell held at its melt); it was lost, the beam's joules spent on nothing.
#[test]
fn a_beams_melt_with_no_room_keeps_the_heat_it_put_in() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    let tin = BLOCKS.id("tin");
    s.world.set_block(hit, tin);
    // a gap of one layer at the most, oil in it over the tin: the tin's melt has no room
    s.world.water.set_layers(1);
    let oil = engine::fluids::FLUIDS.now().kind("oil").unwrap();
    pour(&mut s, Block { pos: hit.pos + glam::IVec3::Z, ..hit }, 16, oil);
    // (on a tick whose conduction does not step it)
    while [s.tick, s.tick + 1].iter().any(|t| crate::devtools::heat_part(hit) == t % TICK_HZ as u64) {
        s.tick();
    }
    let melt = engine::fluids::melt_of(tin).2;
    s.dev_heat.insert(hit, melt - 1000.0);
    beam(&links[0], down, 1.0);
    s.tick();
    assert_eq!(s.world.block(hit), tin, "no room: not melted");
    assert!(s.dev_heat.get(&hit).is_some_and(|&e| e >= melt), "the beam's 1000 J kept: {:?} of {melt}", s.dev_heat.get(&hit));
}

/// The bug hunt of 2026-12-02 (S6): a hot cell dug by hand or taken by the laser keeps no heat, so what is put there
/// next starts at rest; a held cell no longer solid is forgotten as conduction meets it (it conducted as rock).
#[test]
fn a_hot_cell_dug_or_lasered_keeps_no_heat() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], LASER, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    let under = Block { pos: hit.pos - glam::IVec3::Z, ..hit };
    let hot = 3.0e9;
    s.dev_heat.insert(hit, hot);
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(hit), material: AIR, put: None });
    s.tick();
    assert_eq!(s.world.block(hit), AIR, "dug");
    assert!(!s.dev_heat.contains_key(&hit), "the dug cell's heat forgotten");
    // the laser: one block a second for a second, the cell it meets first
    s.dev_heat.insert(under, hot);
    beam(&links[0], down, 1.0);
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    assert_eq!(s.world.block(under), AIR, "lasered");
    assert!(!s.dev_heat.contains_key(&under), "the lasered cell's heat forgotten");
    // an open cell held (a fall's, a crater's) is forgotten by conduction, its heat counted as forgotten
    s.dev_heat.clear();
    s.dev_heat.insert(hit, hot);
    let (_, gone, _) = s.dev_conduct(1.0, &mut Vec::new());
    assert!(s.dev_heat.is_empty() && gone == hot, "{:?}, {gone} J forgotten", s.dev_heat);
}

/// The bug hunt of 2026-12-02 (S7): a closed floor cell (ADR 0179), which `set_block` refuses, warmed past its melt by
/// conduction melts into nothing: it poured its lava while it stayed, a source without end.
#[test]
fn a_closed_floor_cell_pours_no_lava() {
    let (mut s, _links) = server_with(1);
    let (_, ground) = on_land(&s);
    let floor = Block { pos: glam::IVec3::new(ground.pos.x, ground.pos.y, 0), ..ground };
    assert!(s.world.closed_floor(floor), "the test body has no metal sea");
    let m = s.world.block(floor);
    assert!(BLOCKS.solid(m) && engine::fire::catches(m) == 0.0);
    // iron over it 1500 K over the rest (its molten pour is hotter than lava's), the floor cells beside it at their
    // melt's heat, so the floor cell gains
    let iron = BLOCKS.id("iron");
    let over = Block { pos: floor.pos + glam::IVec3::Z, ..floor };
    s.world.set_block(over, iron);
    let e_iron = 1500.0 * crate::devtools::cap_of(iron);
    assert!(e_iron < engine::fluids::melt_of(iron).2);
    s.dev_heat.insert(over, e_iron);
    for d in [glam::IVec3::ZERO, glam::IVec3::X, glam::IVec3::NEG_X, glam::IVec3::Y, glam::IVec3::NEG_Y] {
        let b = Block { pos: floor.pos + d, ..floor };
        s.dev_heat.insert(b, engine::fluids::melt_of(s.world.block(b)).2 - 1.0);
    }
    let erupted = s.world.water.erupted;
    let mut changed = Vec::new();
    // (the review of 38cc9f0f: a cell that cannot melt does not ask, so it spends none of the tick's edits)
    let mut left = 1;
    s.dev_conduct_part(1.0, None, &mut left, &mut changed);
    assert_eq!(left, 1, "no edit spent on the floor");
    assert_eq!(s.world.block(floor), m, "the floor stays");
    assert_eq!(s.world.water.erupted, erupted, "no lava poured");
    assert!(changed.iter().all(|e| e.0.pos.z > 0), "no floor cell told: {changed:?}");
}

/// The bug hunt of 2026-12-02 (S8): conduction's melts are edits within the tick's `BEAM_EDITS` (ADR 0361); and a melt
/// with no room leaves generated ground as it was, no edit of the block it already was.
#[test]
fn conduction_melts_count_against_the_cap_and_a_failed_one_leaves_no_edit() {
    let (mut s, _links) = server_with(1);
    let (_, ground) = on_land(&s);
    let snow = BLOCKS.id("snow");
    let rock = BLOCKS.id("granite");
    let per_k = crate::devtools::cap_of(rock);
    let melt = engine::fluids::melt_of(snow).2;
    let cells = [glam::IVec3::Z, glam::IVec3::Z + glam::IVec3::X * 3].map(|d| Block { pos: ground.pos + d, ..ground });
    for c in cells {
        let under = Block { pos: c.pos - glam::IVec3::Z, ..c };
        s.world.set_block(under, rock);
        s.world.set_block(c, snow);
        s.dev_heat.insert(under, 1000.0 * per_k);
        s.dev_heat.insert(c, melt - 1.0);
    }
    let (mut left, mut changed) = (1, Vec::new());
    s.dev_conduct_part(1.0, None, &mut left, &mut changed);
    assert_eq!(cells.iter().filter(|c| s.world.block(**c) == AIR).count(), 1, "one edit left: one melted");
    assert_eq!(left, 0);
    // a generated cell under oil, the gap at one layer at the most: no room
    let deep = Block { pos: ground.pos - glam::IVec3::Z * 3, ..ground };
    let open = Block { pos: deep.pos + glam::IVec3::Z, ..deep };
    let (m, was) = (s.world.block(deep), s.world.edit(deep));
    assert_eq!(was, None, "generated");
    s.world.set_block(open, AIR);
    s.world.regap(open);
    s.world.water.set_layers(1);
    pour(&mut s, open, 16, engine::fluids::FLUIDS.now().kind("oil").unwrap());
    assert!(!s.melt_cell(deep, m, &mut Vec::new()), "no room");
    assert_eq!((s.world.block(deep), s.world.edit(deep)), (m, None), "as it was, no edit");
}

/// bugs/2026-12-04_18-46-20 ("laser is not hold click anymore"): a beam held for seconds, sent again each second as
/// the client does, keeps taking its power in blocks a second, not only in its first second.
#[test]
fn a_laser_held_for_seconds_keeps_taking_blocks() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], LASER, pole);
    let mut per_s = Vec::new();
    for _ in 0..5 {
        let t0 = s.dev_taken;
        beam(&links[0], down, 200.0);
        for _ in 0..TICK_HZ as u32 {
            s.tick();
        }
        per_s.push(s.dev_taken - t0);
    }
    assert!(per_s.iter().all(|&n| n >= 150), "200 blocks a second asked, each second: {per_s:?}");
}

/// bugs/2026-12-04_18-45-25 ("this sand is not heating up"): the heat gun's heat is the server's alone, so the
/// client's look-at panel showed sand at rest however hot it was. The player is told the cells warmed near it, K over
/// the rest, once a second, and once empty when they have cooled.
#[test]
fn a_player_is_told_the_cells_its_heat_gun_warmed() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let down = holding(&mut s, &links[0], HEAT_GUN, pole);
    let eye = pole + -down * phys::EYE;
    let hit = edit::aim(&s.world, eye, down, 20.0).expect("ground under").0;
    drain(&links[0]);
    beam(&links[0], down, 100.0);
    for _ in 0..2 * TICK_HZ as u32 {
        s.tick();
    }
    // let go: what the next second tells is the cell as the server holds it (a part of its cooling step aside)
    links[0].send(ToServer::Beam(None));
    let told = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::DevHot(v) = m { Some(v) } else { None }).next_back();
    told(&links[0]).expect("the warmed cells told while firing");
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    let hot = told(&links[0]).expect("the warmed cells told");
    let k = hot.iter().find(|c| c.0 == hit).map(|c| c.1 as f64).expect("the cell aimed at among them");
    let held = s.dev_heat_at(hit) - engine::liquid::AMBIENT as f64;
    assert!(k > 100.0 && (k - held).abs() < 0.05 * held, "{k} K over the rest told, {held} K held");
    // forgotten: told once empty, then nothing
    s.dev_heat.clear();
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    assert_eq!(told(&links[0]), Some(Vec::new()));
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    assert_eq!(told(&links[0]), None);
}

/// ADR 0436 (a molten world's magma against -180 C sea ice, neither changing): magma beside ice near a player joins
/// the heat map at its own heat, warms the ice through their shared face until it melts, and is the cooler for it.
#[test]
fn magma_beside_ice_melts_it_and_gives_its_heat() {
    let (mut s, links) = server_with(1);
    let (pole, ground) = on_land(&s);
    links[0].send(ToServer::hello("ape".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    // (sea ice in a pocket of a magma sea: magma under it and round it, a body of it under that)
    let ice = Block { pos: ground.pos + glam::IVec3::Z, ..ground };
    for d in (-2..=2).flat_map(|i| (-2..=2).flat_map(move |j| (-2..=1).map(move |l| glam::IVec3::new(i, j, l)))) {
        s.world.set_block(Block { pos: ground.pos + d, ..ground }, BLOCKS.id("magma"));
    }
    s.world.set_block(ice, BLOCKS.id("ice"));
    // (what a player's look round costs, on a server with nothing held yet)
    let t0 = std::time::Instant::now();
    s.find_hot(pole);
    eprintln!("find_hot: {:.2} ms, {} cells taken", t0.elapsed().as_secs_f64() * 1000.0, s.dev_heat.len());
    s.dev_heat.clear();
    let mut melted = false;
    for k in 0..900 * TICK_HZ as u32 {
        s.tick();
        if s.world.block(ice) != BLOCKS.id("ice") {
            eprintln!("melted in {} s, magma {} C", k / TICK_HZ as u32, s.dev_heat_at(ground));
            melted = true;
            break;
        }
    }
    assert!(melted, "the ice melted");
    assert!(s.dev_heat.contains_key(&ground), "the magma is held");
    assert!(s.dev_heat_at(ground) < 1099.0, "the magma gave heat: {}", s.dev_heat_at(ground));
    // (the review of 8694d53d: magma beside held magma joined as rock at rest, its 1100 C lost, and crusted over)
    let cold: Vec<_> = s.dev_heat.keys().filter(|b| s.dev_heat_at(**b) < 900.0 && (b.pos - ground.pos).abs().max_element() <= 2).map(|b| (b.pos - ground.pos, s.dev_heat_at(*b))).collect();
    assert!(cold.iter().all(|c| c.0.z > 1 || c.0 == glam::IVec3::Z), "the pocket's magma kept its heat: {cold:?}");
}

/// A melted world's magma joined the heat map cell by cell over the whole surface, up to its 59,000 cells, and the tick was
/// 95 ms (the home server, 2026-12-12): it joins within `HOT_SPREAD` of a player only, and is forgotten once every player
/// is `HOT_KEEP` away.
#[test]
fn magma_joins_the_heat_map_only_near_a_player() {
    use crate::devtools::{HEAT_KEEP, HOT_KEEP, HOT_SPREAD};
    let (mut s, links) = server_with(1);
    let (pole, ground) = on_land(&s);
    links[0].send(ToServer::hello("ape".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    // (a strip of magma under the player and off along i, rock under it)
    for d in (0..=HOT_SPREAD as i32 + 12).flat_map(|i| (-1..=1).map(move |j| glam::IVec3::new(i, j, 0))) {
        s.world.set_block(Block { pos: ground.pos + d, ..ground }, BLOCKS.id("magma"));
        s.world.set_block(Block { pos: ground.pos + d - glam::IVec3::Z, ..ground }, BLOCKS.id("granite"));
    }
    for _ in 0..150 * TICK_HZ as u32 {
        s.tick();
    }
    let at = s.clients[0].phys.pos;
    let magma = |s: &Server| s.dev_heat.keys().filter(|b| s.world.block(**b) == BLOCKS.id("magma")).map(|b| (s.world.block_centre(*b) - at).length()).fold(0.0, f64::max);
    let far = magma(&s);
    assert!(far > HOT_SPREAD - 4.0 && far < HOT_SPREAD + 1.0, "the furthest magma held is {far} m off");
    // the player gone, none of it is held
    let up = phys::up(&s.world, at);
    s.clients[0].phys.pos = at + up * (2.0 * HOT_KEEP + HOT_SPREAD);
    s.clients[0].creative = true;
    s.dev_conduct_part(1.0, None, &mut { usize::MAX }, &mut Vec::new());
    let left = s.dev_heat.keys().filter(|b| BLOCKS.get(s.world.block(**b)).is_some_and(|d| d.radiates > 0.0 && d.cools.is_some())).count();
    assert!(left > 0, "a whole step (the tests') forgets none");
    for part in 0..TICK_HZ as u64 {
        s.dev_conduct_part(1.0, Some(part), &mut { usize::MAX }, &mut Vec::new());
    }
    assert_eq!(s.dev_heat.keys().filter(|b| s.world.block(**b) == BLOCKS.id("magma")).count(), 0);
    assert!(!s.dev_heat.is_empty(), "the rock it warmed still cools");
    // and past a beam's reach the rock is at rest too
    s.clients[0].phys.pos = at + up * (HEAT_KEEP + 60.0);
    for part in 0..TICK_HZ as u64 {
        s.dev_conduct_part(1.0, Some(part), &mut { usize::MAX }, &mut Vec::new());
    }
    assert_eq!(s.dev_heat.len(), 0);
    // with nobody on, the heat waits as it is: it neither spreads without an end nor is lost
    s.dev_heat.insert(Block { pos: ground.pos + glam::IVec3::X, ..ground }, crate::devtools::cap_of(BLOCKS.id("magma")) * 1000.0);
    s.clients.clear();
    let held = s.dev_heat.clone();
    for _ in 0..3 * TICK_HZ as u32 {
        s.tick();
    }
    assert!(s.dev_heat == held, "{} cells held with nobody on", s.dev_heat.len());
}

/// ADR 0436: held magma cooled under lava's freeze point is a glowing crust, and under 400 C basalt; its heat kept.
#[test]
fn held_magma_cools_into_crust_then_basalt() {
    let (mut s, _links) = server_with(1);
    let (_, ground) = on_land(&s);
    s.world.set_block(ground, BLOCKS.id("magma"));
    let c = crate::devtools::cap_of(BLOCKS.id("magma"));
    let rest = s.world.rest_temp(ground, None);
    s.dev_heat.insert(ground, c * (1000.5 - rest));
    let mut changed = Vec::new();
    for _ in 0..600 {
        s.dev_conduct(1.0, &mut changed);
        if s.world.block(ground) == BLOCKS.id("basalt") {
            break;
        }
        if s.world.block(ground) == BLOCKS.id("glowing crust") {
            assert!(s.dev_heat_at(ground) < 1000.0 && s.dev_heat_at(ground) > 400.0, "{}", s.dev_heat_at(ground));
        }
    }
    assert!(changed.contains(&(ground, BLOCKS.id("glowing crust"))) && changed.contains(&(ground, BLOCKS.id("basalt"))), "{changed:?}");
    assert!(s.dev_heat_at(ground) < 400.0);
}
