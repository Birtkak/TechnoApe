//! Titan (`server::floods`, `server::vents`, `server::rovers`): her valleys flood, her volcanoes spit slush, a boat sails her seas.
use super::*;
use engine::floods::{Phase, RISE_S, WARN_S};
use engine::items::{Stack, ITEMS};
use engine::rover::{Drive, Order, Stick};
use engine::{boat, vents};
use glam::IVec3;

type L = Link<ToServer, ToClient>;

/// A server of a small world whose moon is Titan at her size in the game (a small world's own is too small for a valley), one creative
/// player over her landing place, and which body she is.
fn on_titan() -> (Server, L, usize) {
    use engine::bake::{crusts::Order, titan, Stage};
    let map = titan::bake(&Order { stages: &[Stage::Crust, Stage::Impacts, Stage::Volcanism, Stage::Erosion, Stage::Climate], seed: 1, n: 4864, age: 0.05, high: 0.03, version: titan::CRUST.version });
    let mut w = World::new(256, 64, 7);
    let mut b = engine::world::Body::new(w.bodies[1].centre, 4864, 1).with_map(std::sync::Arc::new(map));
    (b.interior.surface_g, b.air) = (1.35, true);
    let spawn = DVec3::from_array(b.map().unwrap().spawn);
    *w.body_mut(1) = b;
    let (tx, rx) = channel();
    let mut s = Server::with_world(w, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello("ape".into()));
    s.tick();
    c.send(ToServer::Chat("/playmode spectator".into()));
    s.tick();
    at(&mut s, 1, spawn, None, 2);
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), 1);
    s.clients[0].spectator = false;
    drain(&c);
    (s, c, 1)
}

fn chat(l: &L) -> Vec<String> {
    drain(l).into_iter().filter_map(|m| m.told()).collect()
}

/// The clock set, the player hung 30 m over unit direction `d`, and `secs` seconds run.
fn at(s: &mut Server, t: usize, d: DVec3, clock: Option<f64>, secs: usize) {
    if let Some(c) = clock {
        s.set_clock(c);
        s.tick();
    }
    let b = &s.world.bodies[t];
    s.clients[0].phys.pos = b.centre + d * (b.height(d).max(b.radius) + 30.0);
    (0..secs * 20).for_each(|_| s.tick());
}

/// A flood warns who is in its valley, washes the machines and belts it reaches loose and leaves walls, and all outside its marks, alone.
#[test]
fn a_flood_washes_its_valley_and_no_more() {
    let (mut s, l, t) = on_titan();
    let body = s.world.bodies[t].clone();
    let valleys = s.world.valleys(t).to_vec();
    println!("{} valleys on a world {:.0} m in radius, {} vents", valleys.len(), body.radius, s.world.vents(t).len());
    assert!(!valleys.is_empty() && s.world.valleys(0).is_empty());
    let v = valleys[0].clone();
    let rest = body.layer_r(body.lakes.unwrap().0);
    // on its low ground, clear of its mouths, and on the first ground outside the marks
    let (a, b) = v.mid.any_orthonormal_pair();
    let round: Vec<DVec3> = (0..64).flat_map(|k| (0..200).map(move |r| (k as f64 / 64.0 * std::f64::consts::TAU, r as f64 * 3.0))).map(|(k, r)| (v.mid + (a * k.cos() + b * k.sin()) * (r / body.radius)).normalize()).collect();
    let low = *round.iter().filter(|d| s.world.valley_of(t, **d) == Some(0) && v.share(**d, body.radius) > 0.95 && (rest + 0.5..rest + 2.0).contains(&body.height(**d))).min_by(|a, b| body.height(**a).total_cmp(&body.height(**b))).expect("a bank");
    let dry = *round.iter().find(|d| s.world.valley_of(t, **d).is_none() && body.height(**d) > rest + 1.0).expect("dry land");
    let (steel, chest) = (BLOCKS.id("steel"), BLOCKS.id("chest"));
    let cell = |s: &Server, d: DVec3| s.world.air_over_ground(t, d);
    let (wash, safe) = (cell(&s, low), cell(&s, dry));
    let wall = Block { pos: wash.pos + IVec3::X * 2, ..wash };
    let high = Block { pos: wash.pos + IVec3::Z * 9, ..wash };
    for (c, m) in [(wash, chest), (safe, chest), (wall, steel), (high, chest)] {
        s.world.set_block(c, m);
    }
    s.clients[0].valley = None;
    let f = s.world.flood_now(t, 0).unwrap();
    at(&mut s, t, low, Some(f.start - WARN_S - 5.0), 2);
    let said = chat(&l);
    assert!(said.iter().any(|l| l.contains("valley floods at times")), "{said:?}");
    assert_eq!(s.world.block(wash), chest);
    at(&mut s, t, low, Some(f.start - WARN_S + 1.0), 2);
    let said = chat(&l);
    assert!(said.iter().any(|l| l.contains("floods in 5 minutes")), "{said:?}");
    assert_eq!((s.world.flood_now(t, 0).unwrap().phase(s.world.time), s.world.block(wash)), (Phase::Gathers, chest));
    at(&mut s, t, low, Some(f.start + 2.0), 2);
    let said = chat(&l);
    at(&mut s, t, low, Some(f.start + RISE_S + 1.0), 6);
    assert!(said.iter().any(|l| l.contains("rising")), "{said:?}");
    assert_eq!([wash, safe, wall, high].map(|c| s.world.block(c)), [AIR, chest, steel, chest]);
}

/// A river somebody had built by before floods were known never floods, nor do those it joins, and it is told and kept as the quiet vents are.
#[test]
fn a_valley_with_an_older_base_stays_dry() {
    let (mut s, l, t) = on_titan();
    // (by its bank: the first marked ground out of its middle)
    let v = s.world.valleys(t)[1].clone();
    let side = v.mid.any_orthonormal_vector();
    let d = (0..200).map(|r| (v.mid + side * (r as f64 / s.world.bodies[t].radius)).normalize()).find(|d| s.world.valley_of(t, *d) == Some(1)).expect("its ground");
    let home = s.world.air_over_ground(t, d);
    s.world.set_block(home, BLOCKS.id("steel"));
    s.world.quiet.clear();
    (0..25).for_each(|_| s.tick());
    let with = s.world.valleys(t)[1].with;
    for (n, o) in s.world.valleys(t).iter().enumerate() {
        assert_eq!(s.world.flood_now(t, n).is_none(), o.with == with, "valley {n}");
    }
    assert!(drain(&l).iter().any(|m| matches!(m, ToClient::QuietVents(_))));
}

/// An ice volcano shakes, warns, lays its slush over what is built in its area, and nothing burns.
#[test]
fn an_ice_volcano_buries_its_area_in_slush() {
    let (mut s, l, t) = on_titan();
    let body = s.world.bodies[t].clone();
    let all = s.world.vents(t).to_vec();
    assert!(!all.is_empty(), "no ice volcano");
    let (k, v) = (0, all[0]);
    let e = v.eruption(body.map().unwrap().seed as u64, k, 2.0 * v.every());
    let round = |far: f64| (v.dir + v.dir.any_orthonormal_vector() * (far / body.radius).tan()).normalize();
    let steel = BLOCKS.id("steel");
    let (inside, outside) = (s.world.air_over_ground(t, round(e.flow * 0.4)), s.world.air_over_ground(t, round(v.reach + 3.0)));
    s.world.set_block(inside, steel);
    s.world.set_block(outside, steel);
    s.clients[0].vent = None;
    at(&mut s, t, v.dir, Some(e.start - vents::WARN_S - 5.0), 2);
    let said = chat(&l);
    assert!(said.iter().any(|l| l.contains("ice volcano: slush")), "{said:?}");
    at(&mut s, t, v.dir, Some(e.start - vents::WARN_S + 1.0), 2);
    let said = chat(&l);
    assert!(said.iter().any(|l| l.to_lowercase().contains("ice volcano erupts")), "{said:?}");
    at(&mut s, t, v.dir, Some(e.start + vents::LASTS_S - 4.0), 6);
    // (the ground there is slush now, what stood on it gone in it)
    let d = (s.world.block_centre(inside) - s.world.bodies[t].centre).normalize();
    let ground = s.world.air_over_ground(t, d);
    let ground = s.world.block(Block { pos: ground.pos - IVec3::Z, ..ground });
    let name = BLOCKS.get(ground).unwrap().name.as_str();
    assert!(["ice slush", "slush crust"].contains(&name) && s.world.block(inside) != steel && s.world.block(outside) == steel, "{name}");
    assert!(s.world.bodies[t].melts().iter().any(|m| m.dir == v.dir));
}

/// A boat is put down on the sea alone, and sailed by the client in its seat.
#[test]
fn a_boat_sails_the_methane_sea() {
    let (mut s, l, t) = on_titan();
    let body = s.world.bodies[t].clone();
    let shore = DVec3::from_array(body.map().unwrap().spawn);
    let rest = body.layer_r(body.lakes.unwrap().0);
    let (a, b) = shore.any_orthonormal_pair();
    let sea = (2..200).flat_map(|r| (0..32).map(move |k| (k as f64 / 32.0 * std::f64::consts::TAU, r as f64 * 3.0))).map(|(k, r)| (shore + (a * k.cos() + b * k.sin()) * (r / body.radius)).normalize()).find(|d| (0..32).all(|k| { let t = k as f64 * std::f64::consts::FRAC_PI_4; body.height((*d + (a * t.cos() + b * t.sin()) * ((k / 8) as f64 * 15.0 / body.radius)).normalize()) < rest - 3.0 })).expect("the sea by the landing place");
    let on = s.world.block_at(body.centre + sea * (rest - 0.6));
    s.clients[0].phys.pos = body.centre + sea * (rest + 0.5) + a * 2.0;
    s.clients[0].slots[0] = Some(Stack::new(ITEMS.named(boat::ITEM).unwrap(), 1));
    s.clients[0].hand = 0;
    assert!(s.put_rover(0, on));
    let told = chat(&l);
    assert_eq!(s.rovers.list.len(), 1, "{told:?}");
    let (id, from) = (s.rovers.list[0].id, s.rovers.list[0].at);
    l.send(ToServer::Rover(Order::Ride(id)));
    s.tick();
    assert_eq!(s.rovers.list[0].seats[0], Some(s.clients[0].player.id));
    let mut d: Drive = from;
    for _ in 0..80 {
        for _ in 0..3 {
            boat::step(&s.world, &mut d, Stick { go: 1.0, ..Default::default() }, 1.0 / (3.0 * TICK_HZ));
        }
        let (put, was) = (s.rovers.list[0].put, s.rovers.list[0].at);
        let ok = (boat::clear(&s.world, was.pos, d.pos), d.sound(), s.world.frame_at(d.pos));
        l.send(ToServer::Rover(Order::Drive { id, at: d, lamp: false, up: false }));
        s.tick();
        let r = &s.rovers.list[0];
        assert_eq!(r.put, put, "refused: clear, sound, frame {ok:?}, {:.2} m on, {:.2} m up", was.pos.distance(d.pos), (d.pos - was.pos).dot(phys::up(&s.world, d.pos)));
    }
    let now = s.rovers.list[0].at;
    println!("sailed {:.1} m, the server {:.1} m off, over the sea by {:.2} m", now.pos.distance(from.pos), now.pos.distance(d.pos), d.pos.distance(body.centre) - rest);
    assert!(now.pos.distance(d.pos) < 0.5 && now.pos.distance(from.pos) > 15.0);
    // it is saved as a boat
    assert_eq!(s.crafts_file().into_iter().map(|c| c.1).collect::<Vec<_>>(), [boat::ITEM]);
}
