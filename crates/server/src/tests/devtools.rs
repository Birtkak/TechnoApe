//! The dev laser and dev heat gun (ADR draft-dev-tools): the power clamped, the laser's blocks a tick within its cap,
//! the heat gun warming rock to lava and boiling water, refused to a player who is no operator.
use super::*;
use crate::devtools::{BEAM_EDITS, HEAT_GUN, LASER};

/// A creative player `at`, looking straight down, the dev tool `tool` in hand.
fn holding(s: &mut Server, l: &Link<ToServer, ToClient>, tool: &str, at: DVec3) -> DVec3 {
    l.send(ToServer::Hello { name: "ape".into() });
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
    // a pit down to the floor, 9 x 9
    for di in -4..=4 {
        for dj in -4..=4 {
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
