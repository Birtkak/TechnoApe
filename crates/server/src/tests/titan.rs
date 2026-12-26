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
    // (matter and an orbit, or the pull there is no number: some fall and walk on her)
    b.interior = w.bodies[0].interior.clone();
    (b.interior.surface_g, b.interior.radius, b.air) = (1.35, b.radius, true);
    (b.orbit, b.period) = (1.0e6, 1.0e5);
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
    // (who walks in later hears it as they come in, once)
    at(&mut s, t, -v.mid, None, 2);
    chat(&l);
    at(&mut s, t, low, None, 2);
    let said = chat(&l);
    assert_eq!(said.iter().filter(|l| l.contains("floods in")).count(), 1, "{said:?}");
    at(&mut s, t, -v.mid, Some(f.start - 40.0), 2);
    at(&mut s, t, low, None, 2);
    let said = chat(&l);
    assert!(said.iter().any(|l| l.contains("floods in 3") && l.contains(" s.")), "{said:?}");
    at(&mut s, t, low, Some(f.start + 2.0), 2);
    let said = chat(&l);
    at(&mut s, t, low, Some(f.start + RISE_S + 1.0), 6);
    assert!(said.iter().any(|l| l.contains("rising")), "{said:?}");
    assert_eq!([wash, safe, wall, high].map(|c| s.world.block(c)), [AIR, chest, steel, chest]);
    // (nor is one who walks in when it stands high told it floods at times)
    at(&mut s, t, -v.mid, None, 2);
    chat(&l);
    at(&mut s, t, low, None, 2);
    let said = chat(&l);
    assert_eq!(s.world.flood_now(t, 0).unwrap().phase(s.world.time), Phase::Stands);
    assert!(said.iter().any(|l| l.contains("is flooded")), "{said:?}");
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

/// A hurricane is told ahead to who is in its way; it takes along who walks, jumps or sails in it, not who stands, crouches, brakes or has a roof; no wind blows in
/// its eye nor out of its reach.
#[test]
fn a_hurricane_pushes_who_is_out_in_it() {
    use engine::duststorm::Storm;
    use engine::hurricane::{self, HURRICANES};
    use engine::phys::{self, Input, Player};
    let (mut s, l, t) = on_titan();
    s.world.rows[t].name = "Titan".into();
    let row = &HURRICANES[0];
    let body = s.world.bodies[t].clone();
    let rest = body.layer_r(body.lakes.unwrap().0);
    // the first by either pole, its middle time, and round it at the hardest wind a flat dry place and one far out at sea
    let on = |w: &World, clock: f64, p: usize| hurricane::all(w, t, clock)[p].filter(|n| matches!(n.storm, Storm::On { thick, .. } if thick == 1.0));
    let round = |eye: DVec3| {
        let (a, b) = eye.any_orthonormal_pair();
        let (r, m) = (row.reach_m * 0.27 / body.radius, body.radius);
        (0..720).map(move |k| k as f64 / 720.0 * std::f64::consts::TAU).map(move |k| (eye + (a * k.cos() + b * k.sin()) * r).normalize()).map(move |d| (d, m))
    };
    let mut found = None;
    for k in 0..400 {
        let clock = 60.0 + k as f64 * 100.0;
        for p in [0, 1] {
            let Some(n) = on(&s.world, clock, p) else { continue };
            let flat = |d: DVec3| {
                let (a, b) = d.any_orthonormal_pair();
                let h = body.height(d);
                h > rest + 2.0 && (0..16).all(|k| (body.height((d + (a * (k as f64 * 0.4).cos() + b * (k as f64 * 0.4).sin()) * 12.0 / body.radius).normalize()) - h).abs() < 0.8)
            };
            let dry = round(n.eye).map(|d| d.0).find(|d| flat(*d));
            let sea = round(n.eye).map(|d| d.0).find(|d| body.height(*d) < rest - 25.0);
            if let (Some(dry), Some(sea)) = (dry, sea) {
                found = found.or(Some((clock, p, n.eye, dry, sea)));
            }
        }
    }
    let (clock, p, eye, dry, sea) = found.expect("a hurricane over a coast");
    // told: ahead, as it comes and as it goes
    let begins = (0..400).map(|k| clock - k as f64).find(|&c| matches!(hurricane::all(&s.world, t, c)[p].unwrap().storm, Storm::Warn(_))).unwrap();
    s.clients[0].spectator = true;
    drain(&l);
    let ahead = hurricane::all(&s.world, t, begins)[p].unwrap().eye;
    at(&mut s, t, ahead, Some(begins - 30.0), 3);
    assert!(chat(&l).iter().any(|c| c.contains("Hurricane in")), "told ahead");
    // (and so is who is out of its reach where it begins, but in its way)
    let way = (1..=300).map(|k| hurricane::all(&s.world, t, begins + k as f64)[p]).filter_map(|n| n.filter(|n| matches!(n.storm, Storm::On { .. }))).last().unwrap().eye;
    let far = (ahead + (way - ahead) * ((row.reach_m + 200.0) / ((way - ahead).length() * body.radius))).normalize();
    assert_eq!((hurricane::comes(&s.world, body.centre + far * body.radius, begins - 100.0, 0.0), hurricane::comes(&s.world, body.centre - eye * body.radius, begins, 0.0)), (None, None));
    let soon = (0..300).map(|k| begins - 100.0 + k as f64).find(|c| hurricane::comes(&s.world, body.centre + far * body.radius, *c, 0.0).is_some()).expect("it comes this way");
    assert!((60.0..=row.warn_s).contains(&hurricane::comes(&s.world, body.centre + far * body.radius, soon, 0.0).unwrap()), "told in time");
    at(&mut s, t, eye, Some(clock), 3);
    assert!(chat(&l).iter().any(|c| c.contains("Stand still or crouch")));
    // one who goes out of it is not told it is over
    at(&mut s, t, -eye, None, 3);
    assert!(chat(&l).iter().all(|c| !c.contains("is past")));
    at(&mut s, t, eye, Some(clock), 3);
    let over = (0..400).map(|k| clock + k as f64).find(|&c| hurricane::all(&s.world, t, c)[p].is_none()).unwrap();
    at(&mut s, t, eye, Some(over + 1.0), 3);
    assert!(chat(&l).iter().any(|c| c.contains("is past")));
    // the wind
    let w = &mut s.world;
    w.time = clock;
    let (c, high) = (body.centre, |d: DVec3| body.centre + d * (body.height(d).max(rest) + 1.0));
    assert!(hurricane::wind(w, high(eye)).length() < 0.1, "its eye is still");
    assert_eq!(hurricane::wind(w, high(-eye)), DVec3::ZERO);
    let wind = hurricane::wind(w, high(dry));
    assert!((8.0..=row.wind).contains(&wind.length()), "{wind}");
    // on foot, a quarter of a second of each (no step of the ground in the way): how far the wind took them
    let blown = |w: &World, inp: Input, up_by: f64| {
        let start = w.block_centre(w.air_over_ground(t, dry)) + dry * (up_by - 0.45);
        let mut p = Player { on_ground: up_by == 0.0, ..Player::at(start, dry.any_orthonormal_vector()) };
        (0..20).for_each(|_| drop(phys::step(w, &mut p, &Input { mv: [0.0; 2], ..inp }, 1.0 / 60.0)));
        let was = p.pos;
        (0..15).for_each(|_| drop(phys::step(w, &mut p, &inp, 1.0 / 60.0)));
        (p.pos - was).dot(wind.normalize())
    };
    let side = |z: f32| Input { mv: [z, 0.0], fwd: wind.normalize().as_vec3().to_array(), ..Default::default() };
    let still = blown(w, side(0.0), 0.0);
    let (with, against) = (blown(w, side(1.0), 0.0), blown(w, side(-1.0), 0.0));
    let falls = blown(w, side(0.0), 9.0);
    let crouched = blown(w, Input { down: true, ..side(1.0) }, 0.0);
    let calm = { w.time = over + 1.0; let far = blown(w, Input { down: true, ..side(1.0) }, 0.0); w.time = clock; far };
    assert!((crouched - calm).abs() < 0.05, "a crouch holds: {crouched:.2} for {calm:.2} m");
    println!("still {still:.2}, with it {with:.2}, against it {against:.2}, falling {falls:.2} m");
    assert!(still.abs() < 0.1, "who stands holds on");
    assert!(with + against > 0.5 && against < -0.3, "a walk is pushed, and can be made against it");
    assert!(falls > 0.5);
    let feet = w.air_over_ground(t, dry);
    w.set_block(Block { pos: feet.pos + IVec3::Z * 12, ..feet }, BLOCKS.id("glass"));
    assert_eq!(hurricane::felt(w, w.block_centre(feet)), DVec3::ZERO, "under a roof");
    // a boat drifts, one with its brake held does not; the sea runs at its most
    assert_eq!(w.sea_runs(t), 1.0);
    let drift = |w: &mut World, st: Stick| {
        w.time = clock;
        let mut d = boat::put(w, c + sea * (rest + w.heave(t, sea) - 0.2), sea.any_orthonormal_vector()).expect("room at sea");
        let was = d.pos;
        for _ in 0..600 {
            w.time += 1.0 / 60.0;
            boat::step(w, &mut d, st, 1.0 / 60.0);
        }
        assert!(d.sound() && d.vel.reject_from(sea).length() < boat::FAST);
        (d.pos - was).reject_from(sea).length()
    };
    let (free, braked) = (drift(w, Stick::default()), drift(w, Stick { brake: true, ..Default::default() }));
    println!("a boat drifts {free:.1} m in 10 s, braked {braked:.1}");
    assert!(free > 15.0 && braked < 1.0);
}
