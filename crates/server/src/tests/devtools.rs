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
    for _ in 0..10 {
        s.tick();
    }
    let ms = t0.elapsed().as_secs_f64() * 100.0;
    links[0].send(ToServer::Beam(None));
    s.tick();
    let most = s.dev_taken - 100;
    println!("laser at 10,000x: {most} blocks in 10 ticks, {ms:.1} ms a tick");
    assert_eq!(most, 10 * BEAM_EDITS as u64);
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
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    let warm = s.dev_heat_at(hit);
    assert!(warm > rest + 1.0 && warm < rest + 10.0, "{rest} C to {warm} C");
    assert_ne!(s.world.block(hit), AIR);
    // the most: the rock melts within a tick or two, lava where it stood
    let erupted = s.world.water.erupted;
    beam(&links[0], down, 10_000.0);
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    assert_eq!(s.world.block(hit), AIR, "melted");
    let m3 = (s.world.water.erupted - erupted) / U;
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
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    let boiled = (vapour(&s) - v0) as f64 / U as f64;
    // 100 GW for a second: some 38 m3, as `boil`'s rule reckons it
    assert!(boiled > 30.0 && boiled < 45.0, "{boiled} m3 boiled");
    let _ = down;
}
