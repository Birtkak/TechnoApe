//! Venus: her air is real, and it kills.
use super::*;
use engine::items::{self, Stack, ITEMS};
use engine::vitals;

/// A server of a small new world with one player stood on Venus's ground, her live air running; `wear` is worn.
fn on_venus(wear: Option<&str>) -> (Server, Link<ToServer, ToClient>) {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    // (creative while her ground loads and the feet find it, so the clocks below start on the ground)
    c.send(ToServer::Chat("/creative".into()));
    c.send(ToServer::Chat("/goto venus".into()));
    let v = engine::bodies::find("venus").unwrap();
    let t0 = std::time::Instant::now();
    while !s.world.loaded(v) {
        assert!(t0.elapsed().as_secs() < 120, "Venus never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    c.send(ToServer::Input(Input::default()));
    for _ in 0..60 {
        s.tick();
    }
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), v, "on Venus");
    if let Some(name) = wear {
        s.clients[0].slots[items::WEAR_AT + 1] = Some(Stack::new(ITEMS.named(name).unwrap(), 1));
    }
    s.clients[0].creative = false;
    s.clients[0].vitals.health = vitals::MAX;
    drain(&c);
    (s, c)
}

/// The seconds a player lives there, up to `max`, and what it died of.
fn lives(s: &mut Server, max: usize) -> Option<(f64, String)> {
    for k in 0..max * 20 {
        s.tick();
        if let Some(d) = s.clients[0].vitals.dead.clone() {
            return Some((k as f64 / 20.0, format!("{d:?}")));
        }
    }
    None
}

/// Bare she kills in seconds; a space suit's joints and its skin give out in a little longer; the hard suit holds a minute
/// without a scratch, its battery and tank going down together. The air sent is hers: 460 C, overcast, a slow wind.
#[test]
fn venus_kills_all_but_a_hard_suit() {
    let (mut s, c) = on_venus(None);
    assert_eq!(s.airs.len(), 1, "her live air runs");
    let bare = lives(&mut s, 60).expect("bare: dead");
    let here = drain(&c).into_iter().filter_map(|m| if let ToClient::Air(Some(h)) = m { Some(h) } else { None }).last().expect("her air is sent");
    println!("bare {bare:?}; the air {here:?}");
    assert!((420.0..480.0).contains(&here.temp) && here.cover == 1.0 && here.rain == 0.0 && here.wind[0].hypot(here.wind[1]) < 6.0, "{here:?}");
    assert!(bare.0 < 8.0, "{bare:?}");
    let (mut s, _c) = on_venus(Some("space suit"));
    let soft = lives(&mut s, 60).expect("a space suit gives way");
    println!("space suit {soft:?}");
    assert!(soft.0 > bare.0 && soft.0 < 20.0, "{soft:?}");
    let (mut s, _c) = on_venus(Some("hard suit"));
    let end = lives(&mut s, 60);
    let (k, suit) = items::suit_worn(&s.clients[0].slots).unwrap();
    let left = items::suit_left(&suit, s.clients[0].slots[k].unwrap().payload);
    println!("hard suit {end:?}, health {}, air {:.0} s, battery {:.0} kJ left", s.clients[0].vitals.health, left.0, left.1 / 1000.0);
    assert!(end.is_none() && s.clients[0].vitals.health == vitals::MAX, "{end:?}");
    assert!((suit.air_s - left.0 - 60.0).abs() < 2.0 && left.1 < suit.battery_j - 15_000.0, "{left:?}");
}

/// The tick never waits for her air's job either (bugs/2026-12-23_20-08-35-freeze-server-tick: 13 s for one): each lands
/// on the first tick it is back by, recorded (`Ev::AirOf`), and the replay lands it there too.
#[test]
fn her_air_is_never_waited_for_and_replays_to_the_same_hash() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    s.air_ready = true;
    let rec = std::env::temp_dir().join(format!("technoape-test-{}-venus-air.rec", std::process::id()));
    s.record(&rec).unwrap();
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::Chat("/creative".into()));
    c.send(ToServer::Chat("/goto venus".into()));
    let lands = loop {
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(2));
        if s.tick.is_multiple_of(100) {
            let n = crate::read_recording(&rec).unwrap().iter().filter(|e| matches!(e, Ev::AirOf { .. })).count();
            if n >= 2 || s.tick > 600 * TICK_HZ as u64 {
                break n;
            }
        }
    };
    assert!(lands >= 2, "{lands} jobs landed");
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert_eq!(r.diverged, None);
    let seen = |s: &Server| (s.hash(), s.airs.iter().map(|a| (a.0, a.1.view().hash)).collect::<Vec<_>>());
    assert_eq!(seen(&r.server), seen(&s));
}
