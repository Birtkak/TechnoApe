//! Radiation from the sky on the server (Luna features 5 and 6): the dose a survival player takes, what shields it,
//! and the solar storms' warning.
use super::*;
use engine::radiation::{self, RAD};
use glam::IVec3;

fn open() -> f64 {
    radiation::rate([1.0; 2], false, 0.0)
}

fn run(s: &mut Server, secs: f64) {
    for _ in 0..(secs * TICK_HZ) as u32 {
        s.tick();
    }
}

/// Terra's air and field leave nothing at her surface; on Luna the dose builds in the open, and not in a room under
/// 5 m of rock (the rays up through the rock, nothing special-cased); the client is told the dose and the rate.
#[test]
fn the_dose_builds_on_luna_in_the_open_and_not_under_rock_and_terra_shields() {
    let (mut s, links) = server_of(1, 0);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    run(&mut s, 2.0);
    assert!(s.dose_rate(0) < 1e-3 * open(), "Terra's surface: {} of {}", s.dose_rate(0), open());
    l.send(ToServer::Chat("/goto luna".into()));
    l.send(ToServer::Input(Input::default()));
    run(&mut s, 2.0);
    let rate = s.dose_rate(0);
    assert!(rate > 0.5 * open() && rate <= open() * 1.0001, "Luna in the open: {rate} of {}", open());
    let was = s.clients[0].dose.msv;
    run(&mut s, 1.0);
    assert!(s.clients[0].dose.msv > was, "it builds: {} then {}", was, s.clients[0].dose.msv);
    let told = drain(l).iter().filter_map(|m| if let ToClient::Radiation { dose, rate, .. } = m { Some((*dose, *rate)) } else { None }).next_back();
    assert!(told.is_some_and(|(d, r)| d > 0.0 && r > 0.0), "the client is told: {told:?}");
    // a room of air two cells high in rock: 5 m over the head and 6 m to every side, in the middle of a face (this
    // test's Luna is 32 columns a face: a box over a face's edge would not be made)
    let at = s.world.block_at(s.clients[0].phys.pos);
    let ground = (at.pos.z - 30..at.pos.z + 30).rev().find(|&z| BLOCKS.solid(s.world.block(Block { pos: IVec3::new(16, 16, z), ..at }))).expect("ground");
    let feet = Block { pos: IVec3::new(16, 16, ground + 1), ..at };
    l.send(ToServer::Move { pos: (s.world.block_centre(feet) - phys::up(&s.world, s.world.block_centre(feet)) * 0.45).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Input(Input::default()));
    run(&mut s, 1.0);
    assert_eq!(s.world.block_at(s.clients[0].phys.pos), feet, "stands in the cell over the ground");
    let rock = BLOCKS.id("basalt");
    for dx in -6..=6 {
        for dy in -6..=6 {
            for dz in -1..=7 {
                if !(dx == 0 && dy == 0 && (dz == 0 || dz == 1)) {
                    s.world.set_block(Block { pos: feet.pos + IVec3::new(dx, dy, dz), ..feet }, rock);
                }
            }
        }
    }
    run(&mut s, 2.0);
    assert!(s.dose_rate(0) < 1e-3 * open(), "under rock: {} of {}", s.dose_rate(0), open());
}

/// Bug hunt S13: a player who goes creative on Luna takes no dose, and the HUD is told so (the rate 0), not left on
/// the last survival numbers.
#[test]
fn going_creative_tells_the_hud_the_rate_is_gone() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Chat("/goto luna".into()));
    l.send(ToServer::Input(Input::default()));
    run(&mut s, 3.0);
    assert!(s.dose_rate(0) > 0.5 * open(), "Luna in the open");
    drop(drain(l));
    l.send(ToServer::Chat("/playmode creative".into()));
    run(&mut s, 2.0);
    let told = drain(l).iter().filter_map(|m| if let ToClient::Radiation { rate, storm, .. } = m { Some((*rate, *storm)) } else { None }).next_back();
    assert_eq!(told, Some((0.0, None)), "the HUD is told the rate is gone");
}

/// The storms are the seed's: the warning reaches every client exposed to them in chat and on the HUD before one,
/// the rate is the storm's while it is on, and it is said when it is over.
#[test]
fn a_solar_storm_is_warned_then_bites_on_luna() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    l.send(ToServer::Chat("/goto luna".into()));
    l.send(ToServer::Input(Input::default()));
    run(&mut s, 1.0);
    let start = radiation::storm_start(s.seed, 0);
    let ticks = ((start - RAD.warn_s - 1.0) * TICK_HZ).round() as u64;
    s.tick0 = ticks.wrapping_sub(s.tick);
    drain(l);
    run(&mut s, 3.0);
    let got = drain(l);
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("solar storm"))), "warned in chat");
    assert!(got.iter().any(|m| matches!(m, ToClient::Radiation { storm: Some((false, secs)), .. } if (*secs as f64) < RAD.warn_s)), "on the HUD");
    let calm = s.dose_rate(0);
    s.tick0 = ((start + 10.0) * TICK_HZ).round() as u64 - s.tick;
    run(&mut s, 2.0);
    assert!(s.dose_rate(0) > 20.0 * calm, "the storm's rate: {} against {calm}", s.dose_rate(0));
    let got = drain(l);
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("solar storm"))), "told it is here");
    // the HUD's line about once a second, not every tick, though the dose moves every tick in a storm
    let told = got.iter().filter(|m| matches!(m, ToClient::Radiation { .. })).count();
    assert!((1..=4).contains(&told), "{told} Radiation messages in 2 s");
    // a server started (or loaded) in a running storm does not say it again: it was said when it began
    s.storm_phase = None;
    run(&mut s, 1.0);
    assert!(!drain(l).iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("solar storm"))), "not said again on a start");
}
