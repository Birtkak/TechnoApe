//! Venus: her air is real, and it kills.
use super::power::machines_at;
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

/// A vent's eruption burns what is built in its flow and nothing outside its marked area, warns whoever is there, and in the end its ground
/// falls in. Its lava is one sheet however often it erupts.
#[test]
fn a_vent_burns_its_own_area_and_no_more() {
    use engine::vents::{Phase, LASTS_S, WARN_S};
    let (mut s, c) = on_venus(None);
    s.clients[0].creative = true;
    let b = engine::bodies::find("venus").unwrap();
    let body = s.world.bodies[b].clone();
    let vents = s.world.vents(b).to_vec();
    println!("{} vents on a world {:.0} m in radius: {:?}", vents.len(), body.radius, vents.iter().map(|v| v.reach as i32).collect::<Vec<_>>());
    assert!(!vents.is_empty() && s.world.vents(0).is_empty());
    let (k, v) = vents.iter().copied().enumerate().find(|(_, v)| v.kind == engine::vents::Kind::Lava).unwrap();
    let seed = body.map().unwrap().seed as u64;
    // an eruption the ground falls in after, some hours on
    let e = (2..200).map(|w| v.eruption(seed, k, w as f64 * engine::vents::EVERY_S)).find(|e| e.collapse).unwrap();
    let side = v.dir.any_orthonormal_vector();
    let steel = BLOCKS.id("steel");
    let mut put = |far: f64| {
        let at = s.world.air_over_ground(b, (v.dir + side * (far / body.radius).tan()).normalize());
        s.world.set_block(at, steel);
        at
    };
    let (inside, outside) = (put(e.flow * 0.4), put(v.reach + 3.0));
    // (she may have come down in this very area)
    s.clients[0].vent = None;
    let mut run = |t: f64, secs: usize| {
        s.set_clock(t);
        s.tick();
        // (the worlds went on in their orbits with the clock)
        let at = &s.world.bodies[b];
        s.clients[0].phys.pos = at.centre + v.dir * (at.height(v.dir) + 40.0);
        (0..secs * 20).for_each(|_| s.tick());
        let said: Vec<String> = drain(&c).into_iter().filter_map(|m| m.told()).collect();
        (said, s.world.vent_now(b, k).unwrap().1, s.world.block(inside), s.world.block(outside), s.world.bodies[b].melts().iter().filter(|m| m.dir == v.dir).count(), s.world.bodies[b].scars().iter().filter(|p| v.far(p.dir, body.radius) < v.reach).count())
    };
    let quiet = run(e.start - WARN_S - 5.0, 2);
    assert!(quiet.0.iter().any(|l| l.starts_with("Lava comes up here")), "{quiet:?}");
    assert_eq!((quiet.1, quiet.2, quiet.3), (Phase::Quiet, steel, steel));
    let stirs = run(e.start - WARN_S + 1.0, 2);
    assert!(stirs.1 == Phase::Stirs && stirs.0.iter().any(|l| l.contains("erupts in 5 minutes")), "{stirs:?}");
    let first = run(e.start + 1.0, 2);
    assert_eq!((first.1, first.4), (Phase::Erupts(1), 1), "{first:?}");
    let full = run(e.start + LASTS_S - 4.0, 6);
    assert!(full.2 != steel && full.3 == steel && full.4 == 1 && full.5 == 0, "{full:?}");
    let fallen = run(e.start + LASTS_S + engine::vents::FALLS_S - 1.0, 4);
    assert!(fallen.1 == Phase::Fallen && fallen.3 == steel && fallen.5 == 1, "{fallen:?}");
}

/// Only who is close to a vent hears that it stirs. Who walks into its ring later, told of nothing yet, hears at once to leave it: while it stirs and while it erupts.
#[test]
fn a_vent_warns_who_is_close_and_who_walks_in() {
    use engine::vents::{Phase, WARN_S};
    let (mut s, c) = on_venus(None);
    s.clients[0].creative = true;
    let b = engine::bodies::find("venus").unwrap();
    let (body, vents) = (s.world.bodies[b].clone(), s.world.vents(b).to_vec());
    let seed = body.map().unwrap().seed as u64;
    let (k, v) = vents.iter().copied().enumerate().find(|(_, v)| v.kind == engine::vents::Kind::Lava).unwrap();
    let side = v.dir.any_orthonormal_vector();
    let e = v.eruption(seed, k, 3.0 * engine::vents::EVERY_S);
    // what one `far` m from its middle is told of it in the two seconds from world time `t` (on this small Venus other vents lie about)
    let mut run = |t: f64, far: f64| {
        s.set_clock(t);
        s.tick();
        let (at, d) = (&s.world.bodies[b], (v.dir + side * (far / body.radius).tan()).normalize());
        s.clients[0].phys.pos = at.centre + d * (at.height(d) + 40.0);
        drain(&c);
        (0..40).for_each(|_| s.tick());
        (drain(&c).into_iter().filter_map(|m| m.told()).filter(|l| l.contains("vent erupts") && (l.contains("Leave its ring") || l.contains(&format!(" {far:.0} m from here")))).collect::<Vec<_>>(), s.world.vent_now(b, k).unwrap().1)
    };
    let stirs = e.start - WARN_S;
    for (far, hears) in [(v.reach + 400.0, false), (v.reach + 100.0, true)] {
        run(stirs - 10.0, far);
        let told = run(stirs + 1.0, far);
        assert_eq!(told.1, Phase::Stirs);
        assert_eq!(told.0.iter().any(|l| l.contains("You are safe")), hears, "{far} m off: {told:?}");
    }
    run(stirs + 60.0, v.reach + 400.0);
    let told = run(stirs + 100.0, 5.0);
    assert!(told.0.len() == 1 && told.0[0].contains("in 4 minutes") && told.0[0].contains("Leave its ring"), "walks in as it stirs: {told:?}");
    assert!(run(stirs + 110.0, 5.0).0.is_empty(), "once");
    run(stirs + 120.0, v.reach + 400.0);
    let told = run(e.start + 5.0, 5.0);
    assert!(matches!(told.1, Phase::Erupts(_)) && told.0.len() == 1 && told.0[0].contains("now") && told.0[0].contains("Leave its ring"), "walks in as it erupts: {told:?}");
}

/// Where the crust's root peels off the ground goes down in steps, what stands there with it, then lava floods what sank; the land round
/// its marked area stays as it was.
#[test]
fn the_crust_sinks_away_in_its_area_alone() {
    use engine::vents::{DROPS, LASTS_S, SPREADS};
    let (mut s, c) = on_venus(None);
    s.clients[0].creative = true;
    let b = engine::bodies::find("venus").unwrap();
    let body = s.world.bodies[b].clone();
    let (k, v) = s.world.vents(b).iter().copied().enumerate().find(|(_, v)| v.kind == engine::vents::Kind::Sinks).expect("a highland's edge");
    let e = v.eruption(body.map().unwrap().seed as u64, k, 5.0 * v.every());
    let round = |far: f64| (v.dir + v.dir.any_orthonormal_vector() * (far / body.radius).tan()).normalize();
    let (mid, off) = (body.height(v.dir), body.height(round(v.reach + 4.0)));
    let steel = BLOCKS.id("steel");
    let built = s.world.air_over_ground(b, round(v.reach * 0.5));
    s.world.set_block(built, steel);
    s.set_clock(e.start - 3.0);
    (0..5 * 20).for_each(|_| s.tick());
    let one = mid - s.world.bodies[b].height(v.dir);
    assert!(one > 1.0, "down {one}");
    for n in 2..=SPREADS {
        s.set_clock(e.start + LASTS_S * (n as f64 - 0.9) / SPREADS as f64);
        (0..2 * 20).for_each(|_| s.tick());
    }
    let now = &s.world.bodies[b];
    let down = mid - now.height(v.dir);
    assert!((down - one * DROPS as f64).abs() < 0.1 && now.height(round(v.reach + 4.0)) == off, "down {down}, {one} a step");
    assert!(now.melts().iter().any(|m| m.dir == v.dir && m.reach < v.reach) && s.world.block(built) != steel);
    let told = drain(&c).into_iter().filter(|m| matches!(m, ToClient::Scars(v) if v.len() == 1)).count();
    assert!(told >= DROPS as usize, "{told}");
}

/// In a world from before the vents somebody may have built where one now is: that one never erupts, is not marked and says so to every
/// client, through a save too. What is built in the others' areas from then on is not spared.
#[test]
fn a_vent_under_an_older_base_stays_quiet() {
    let (mut s, c) = on_venus(None);
    s.clients[0].creative = true;
    let b = engine::bodies::find("venus").unwrap();
    assert_eq!(s.world.quiet.get(&(b as u16)), Some(&Vec::new()), "a new world's are all awake");
    let vents = s.world.vents(b).to_vec();
    let (body, steel) = (s.world.bodies[b].clone(), BLOCKS.id("steel"));
    let far = |v: &engine::vents::Vent, d: DVec3| v.far(d, body.radius);
    let home = vents[1].dir;
    let at = s.world.air_over_ground(b, home);
    s.world.set_block(at, steel);
    // (as a save of an older build comes in: nobody judged them yet)
    s.world.quiet.clear();
    (0..25).for_each(|_| s.tick());
    let quiet = |s: &Server| vents.iter().map(|v| s.world.vent_quiet(b, v)).collect::<Vec<_>>();
    let want: Vec<bool> = vents.iter().map(|v| far(v, home) < v.reach + 8.0).collect();
    assert!(want[1] && want.iter().filter(|w| **w).count() < vents.len());
    assert_eq!(quiet(&s), want);
    assert!(s.world.vent_now(b, 1).is_none() && drain(&c).iter().any(|m| matches!(m, ToClient::QuietVents(v) if v.iter().any(|q| q.0 as usize == b && q.1.len() == want.iter().filter(|w| **w).count()))));
    // its hour comes, and nothing happens
    let e = vents[1].eruption(body.map().unwrap().seed as u64, 1, 3.0 * vents[1].every());
    s.set_clock(e.start + engine::vents::LASTS_S * 0.9);
    (0..45).for_each(|_| s.tick());
    assert!(s.world.block(at) == steel && s.world.bodies[b].melts().iter().all(|m| m.dir != vents[1].dir));
    // a later build in another's area wakes nobody's mercy, and the save keeps it all
    let other = want.iter().position(|w| !w).unwrap();
    let late = s.world.air_over_ground(b, vents[other].dir);
    s.world.set_block(late, steel);
    (0..25).for_each(|_| s.tick());
    assert_eq!(quiet(&s), want);
    let save = crate::save::Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!(save.quiet, s.world.quiet.clone().into_iter().collect::<Vec<_>>());
}

/// `/erupt go` puts a creative player on open ground just outside the ring of the next vent due, facing it.
#[test]
fn erupt_go_stands_you_at_the_ring() {
    let (mut s, c) = on_venus(None);
    let b = engine::bodies::find("venus").unwrap();
    let go = |s: &mut Server| {
        c.send(ToServer::Chat("/erupt go".into()));
        s.tick();
        s.clients[0].phys.pos
    };
    s.clients[0].creative = false;
    let was = s.clients[0].phys.pos;
    assert!((go(&mut s) - was).length() < 1.0, "creative's alone");
    s.clients[0].creative = true;
    let at = go(&mut s);
    let body = s.world.bodies[b].clone();
    let d = (at - body.centre).normalize();
    let near = s.world.vents(b).iter().map(|v| v.far(d, body.radius) - v.reach).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap();
    assert!((3.0..9.0).contains(&near), "{near} m outside its ring");
    assert!(!engine::phys::blocked(&s.world, at));
}

/// Venus's air is a number still after her last visitor was away for a while, or the clock was set on: it was none, and a ship that flew
/// into it lost its place, its crew with it.
#[test]
fn venus_air_outlasts_a_jump_of_the_clock() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let v = engine::bodies::find("Venus").unwrap();
    while !s.world.loaded(v) {
        s.want_body(v);
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::Input(Input::default()));
    l.send(ToServer::Chat("/playmode creative".into()));
    l.send(ToServer::Chat("/goto venus".into()));
    wait(&mut s, 2.0);
    let mean = |s: &Server| {
        let w = s.skies().of(v).expect("her air runs");
        (w.view().t, w.view().theta.iter().sum::<f32>() / w.view().theta.len() as f32, w.view().theta.iter().all(|t| (400.0..530.0).contains(t)))
    };
    let (_, first, _) = mean(&s);
    assert!(first > 400.0);
    for away in [true, false] {
        l.send(ToServer::Chat(if away { "/goto terra" } else { "/time add 40000" }.into()));
        wait(&mut s, 0.1);
        if away {
            // (ten minutes of the clock with nobody there)
            l.send(ToServer::Chat("/time add 600".into()));
            wait(&mut s, 0.1);
            l.send(ToServer::Chat("/goto venus".into()));
        }
        wait(&mut s, 5.0);
        let (t, now, sane) = mean(&s);
        assert!(s.world.time - t < 200.0, "her air follows the clock: {t} of {}", s.world.time);
        assert!(sane && (now - first).abs() < 10.0, "{first} C to {now} C");
        let p = s.world.bodies[v].centre + DVec3::Y * (s.world.bodies[v].radius + 1000.0);
        assert!(s.air_at(p).unwrap().rho > 1.0);
    }
}

/// Acid rain is told ahead; it takes health from who stands out in it and none under a roof; it stops a machine without a roof, only while somebody is near, no
/// more than its most; a steel plate mends it, and a save keeps it.
#[test]
fn acid_rain_burns_and_stops_what_has_no_roof() {
    use crate::factory::Does::Waits;
    use engine::acidrain::{self, RAINS};
    use engine::duststorm::Storm;
    use engine::factory::Why;
    let (mut s, l) = server_with(1);
    s.world.rows[0].name = "Venus".into();
    let row = &RAINS[0];
    let to = |s: &mut Server, t: f64| s.tick0 = ((t * TICK_HZ).round() as u64).wrapping_sub(s.tick);
    let calm = (0..).map(|k| k as f64 * 100.0).find(|&t| acidrain::at(&s.world, 0, t) == Storm::Calm).unwrap();
    to(&mut s, calm);
    s.tick();
    let mut put: Vec<(i32, i32, i32, &str)> = (0..6).map(|k| (k, 0, 0, "electric furnace")).collect();
    put.extend([(0, 3, 0, "electric furnace"), (0, 3, 5, "glass")]);
    let b = machines_at(&mut s, &l[0], &put);
    for k in 0..7 {
        s.furnaces.entry(key(b[k])).or_default().slots[engine::furnace::IN] = Some(Stack::new(ITEMS.named("hematite rubble").unwrap(), 30));
    }
    // (whose: all but the last this player's, by using them; a solar furnace and a reactor are nobody's, for the rain spares them)
    for k in 0..7 {
        s.note_owner(0, b[k]);
    }
    assert_eq!(s.acid.own.len(), 7);
    assert!(engine::recipes::RECIPES.furnaces.iter().filter(|d| d.suns > 0.0 || crate::luna::is_reactor(d.block)).all(|d| !crate::acidrain::eats(d.block)));
    s.clients[0].creative = false;
    l[0].send(ToServer::Chat("/time set storm".into()));
    s.tick();
    let soon = s.tick0.wrapping_add(s.tick) as f64 / TICK_HZ;
    assert!(acidrain::at(&s.world, 0, soon) == Storm::Calm && matches!(acidrain::at(&s.world, 0, soon + 30.0), Storm::Warn(_)), "{soon}");
    let begins = (0..).map(|k| calm + k as f64).find(|&t| matches!(acidrain::at(&s.world, 0, t), Storm::On { .. })).unwrap();
    drain(&l[0]);
    to(&mut s, begins - row.warn_s - 2.0);
    wait(&mut s, 4.0);
    assert!(drain(&l[0]).iter().any(|m| m.told().is_some_and(|t| t.contains("Acid rain in"))), "told ahead");
    // nobody there: nothing is stopped
    let at = s.clients[0].phys.pos;
    let keep = |s: &mut Server, p: DVec3| {
        s.clients[0].phys.pos = p;
        s.clients[0].phys.vel = DVec3::ZERO;
    };
    s.clients[0].creative = true;
    to(&mut s, calm);
    wait(&mut s, 1.5);
    to(&mut s, begins + 10.0);
    wait(&mut s, row.eats_s as f32 + 5.0);
    assert!(s.acid.eaten.is_empty() && s.clients[0].vitals.health == engine::vitals::MAX);
    s.clients[0].creative = false;
    to(&mut s, begins + 10.0);
    keep(&mut s, at);
    wait(&mut s, 20.0);
    let hurt = engine::vitals::MAX - s.clients[0].vitals.health;
    assert!((2..=5).contains(&hurt), "{hurt}");
    // (under a roof it takes none; its machines are stopped all the same)
    let up = s.world.block_at(at);
    s.world.set_block(Block { pos: up.pos + glam::IVec3::Z * 6, ..up }, BLOCKS.id("steel"));
    s.clients[0].vitals.health = engine::vitals::MAX;
    let rain = |s: &mut Server, from: f64| {
        to(s, from);
        for _ in 0..14 {
            wait(s, 10.0);
            keep(s, at);
        }
    };
    // one the clock was set into stops nothing: nobody was told
    assert!(s.acid.eaten.is_empty());
    // another's machines are spared
    let mine = std::mem::replace(&mut s.clients[0].player.name, "somebody else".into());
    rain(&mut s, begins - 3.0);
    assert!(s.acid.eaten.is_empty(), "their owner is away");
    s.clients[0].player.name = mine;
    to(&mut s, calm);
    wait(&mut s, 1.5);
    rain(&mut s, begins - 3.0);
    assert_eq!((s.clients[0].vitals.health, s.acid.eaten.len()), (engine::vitals::MAX, row.most));
    assert!(!s.acid.eaten.contains(&key(b[6])), "glass over it");
    let k = *s.acid.eaten.first().unwrap();
    assert_eq!(s.does(unkey(k)), Some(Waits(Why::Eaten, 0)));
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!((save.acid.len(), save.acid.iter().filter(|m| m.2).count()), (7, row.most));
    // mended by a plate, which goes; with none in hand its window opens as ever
    let by = s.world.block_centre(unkey(k)) + DVec3::splat(0.5);
    keep(&mut s, by);
    s.mend_eaten(0, unkey(k));
    assert!(s.acid.eaten.contains(&k));
    drain(&l[0]);
    let hand = s.clients[0].hand as usize;
    s.clients[0].slots[hand] = Some(Stack::new(ITEMS.named("steel plate").unwrap(), 2));
    l[0].send(ToServer::Use(unkey(k)));
    s.tick();
    assert!(!s.told_to_wait(k) && s.clients[0].slots[hand].unwrap().n == 1);
    wait(&mut s, 0.5);
    assert!(s.clients[0].furnace == Some(unkey(k)) && drain(&l[0]).iter().any(|m| matches!(m, ToClient::Furnace { .. })), "its window opens, with its goods");
    // one taken away is forgotten
    s.note_acid(&[(b[0], engine::blocks::AIR)]);
    assert!(!s.acid.own.contains_key(&key(b[0])) && !s.acid.eaten.contains(&key(b[0])));
}

/// The acid rain on Venus herself, on furnaces a survival player set down by hand, with no setup of whose they are: it stops the open one and spares the one under a
/// roof; a plate mends the first, and with a roof over it the next rain spares it too.
#[test]
fn acid_rain_on_venus_stops_what_a_player_set_down_in_the_open() {
    use engine::acidrain::{self, RAINS};
    use engine::duststorm::Storm;
    let (mut s, c) = on_venus(Some("hard suit"));
    let b = engine::bodies::find("venus").unwrap();
    let furnace = BLOCKS.id("electric furnace");
    let steel = BLOCKS.id("steel");
    let feet = s.world.block_at(s.clients[0].phys.pos);
    let cell = |x: i32, y: i32, z: i32| Block { pos: feet.pos + glam::IVec3::new(x, y, z), ..feet };
    // (level, empty ground round their feet)
    for x in -4..=4 {
        for y in -4..=4 {
            s.world.set_block(cell(x, y, -1), steel);
            (0..8).for_each(|z| s.world.set_block(cell(x, y, z), AIR));
        }
    }
    s.tick();
    let home = s.world.block_centre(cell(0, 0, 0)) - phys::up(&s.world, s.clients[0].phys.pos) * 0.5;
    s.clients[0].slots[0] = Some(Stack::new(furnace, 2));
    s.clients[0].slots[1] = Some(Stack::new(steel, 8));
    s.clients[0].slots[2] = Some(Stack::new(ITEMS.named("steel plate").unwrap(), 2));
    let mut seq = 0;
    let mut place = |s: &mut Server, at: Block, m: u16| {
        s.clients[0].phys.pos = home;
        seq += 1;
        c.send(ToServer::Edit { seq, shape: Shape::one(at), material: m, put: None });
        (0..5).for_each(|_| s.tick());
        assert_eq!(engine::edit::turned_of(s.world.block(at)), m, "set down");
    };
    let (open, under) = (cell(2, 0, 0), cell(-2, 0, 0));
    place(&mut s, open, furnace);
    place(&mut s, under, furnace);
    // (a post beside it to hold the roof)
    (0..2).for_each(|z| place(&mut s, cell(-3, 0, z), steel));
    place(&mut s, cell(-3, 0, 2), steel);
    place(&mut s, cell(-2, 0, 2), steel);
    let start = s.world.time;
    let starts: Vec<f64> = (0..40_000).map(|k| start + 60.0 + k as f64).filter(|&t| matches!(acidrain::at(&s.world, b, t), Storm::On { .. }) && !matches!(acidrain::at(&s.world, b, t - 1.0), Storm::On { .. })).take(2).collect();
    assert_eq!(starts.len(), 2, "two rains to come");
    let rain = |s: &mut Server, from: f64| {
        s.set_clock(from - RAINS[0].warn_s / 2.0);
        let mut said = Vec::new();
        while s.world.time < from + 125.0 {
            // (alive, and kept where they stand: what the rain does to them is another test's)
            let p = s.world.block_centre(cell(0, 0, 0));
            let up = phys::up(&s.world, p);
            (s.clients[0].phys.pos, s.clients[0].phys.vel, s.clients[0].vitals.health) = (p - up * 0.5, DVec3::ZERO, vitals::MAX);
            s.tick();
            said.extend(drain(&c).into_iter().filter_map(|m| m.told()));
        }
        said
    };
    let said = rain(&mut s, starts[0]);
    println!("{said:?}");
    assert!(s.acid.eaten.contains(&key(open)) && !s.acid.eaten.contains(&key(under)), "{:?}", s.acid.eaten);
    assert_eq!(said.iter().filter(|l| l.contains("Acid stopped a machine")).count(), 1, "{said:?}");
    // a plate mends it, through the wire, and a roof keeps it whole
    c.send(ToServer::Hand(2));
    s.tick();
    c.send(ToServer::Use(open));
    (0..5).for_each(|_| s.tick());
    assert!(s.acid.eaten.is_empty() && s.clients[0].slots[2].unwrap().n == 1, "mended");
    (0..3).for_each(|z| place(&mut s, cell(3, 0, z), steel));
    place(&mut s, cell(2, 0, 2), steel);
    let said = rain(&mut s, starts[1]);
    assert!(s.acid.eaten.is_empty() && !said.iter().any(|l| l.contains("Acid stopped")), "{said:?}");
}

/// Machines set down on Venus are made for her 460 C: a furnace's casing counts its heat over her air's, so it draws its power all the time and not in fits, and says no
/// "too hot". One that gets hot by its own work slows there as at home.
#[test]
fn machines_work_in_the_heat_of_venus() {
    use engine::furnace::{Furnace, IN};
    let (mut s, _c) = on_venus(None);
    s.clients[0].creative = true;
    let feet = s.world.block_at(s.clients[0].phys.pos);
    let at = Block { pos: feet.pos + glam::IVec3::new(6, 0, 6), ..feet };
    let on = super::worlds::set_up(&mut s, at, &[(0, 0, 0, "electric flywheel"), (0, 1, 0, "electric furnace"), (0, 1, 2, "glass")]);
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(ITEMS.named("hematite rubble").unwrap(), 64));
    s.furnaces.insert(key(on[1]), f);
    wait(&mut s, 60.0);
    let m = s.world.block(on[1]);
    let (mut full, mut said) = (0, BTreeSet::new());
    for _ in 0..60 {
        wait(&mut s, 1.0);
        full += (s.drawn_share(on[1], m) > 0.95) as u32;
        said.insert(format!("{:?}", s.does(on[1])));
    }
    let heat = s.cool.heat.get(&key(on[1])).copied();
    println!("{full} of 60 s at its full power, casing {heat:?} C, air {:.0} C, says {said:?}", s.air_c(on[1]));
    assert!(full == 60 && !said.iter().any(|d| d.contains("Hot")), "{full}, {said:?}");
    // (its casing as hot over her air as one at home that has stopped)
    let air = s.air_c(on[1]);
    s.cool.heat.insert(key(on[1]), air + engine::cooling::CUT);
    assert!(s.drawn_share(on[1], m) < 0.05, "it still gets too hot");
    // (and so does one in rock far hotter than her air)
    s.world.dev_hot.insert(on[1], 400.0);
    let rock = s.air_c(on[1]);
    s.cool.heat.insert(key(on[1]), rock);
    assert!(rock > air + 300.0 && s.drawn_share(on[1], m) == 0.0, "{rock} C round it");
}

/// What gives power on Venus: her air holds no oxygen, so diesel and coal burn there no more than on Luna and say so; isotopes and a thorium reactor
/// need none.
#[test]
fn fires_give_no_power_on_venus_and_isotopes_do() {
    use engine::factory::Why;
    use engine::furnace::{Furnace, FUEL, IN};
    let (mut s, _c) = on_venus(None);
    s.clients[0].creative = true;
    let feet = s.world.block_at(s.clients[0].phys.pos);
    let at = Block { pos: feet.pos + glam::IVec3::new(6, 0, 6), ..feet };
    let fuels = [("diesel generator", "diesel"), ("steam plant", "coal lump"), ("steel boiler", "coal lump"), ("thorium reactor", "thorium fuel rod"), ("radioisotope generator", "")];
    let on: Vec<_> = (0..5).flat_map(|k| [(k * 4, 0, 0, fuels[k as usize].0), (k * 4, 1, 0, "electric heater")]).collect();
    let on = super::worlds::set_up(&mut s, at, &on);
    for (k, (_, fuel)) in fuels.iter().enumerate().filter(|f| !f.1 .1.is_empty()) {
        let mut f = Furnace::default();
        f.slots[if *fuel == "thorium fuel rod" { IN } else { FUEL }] = Some(Stack::new(ITEMS.named(fuel).unwrap_or_else(|| panic!("{fuel}")), 1));
        s.furnaces.insert(key(on[k * 2]), f);
    }
    let mut gave = [0.0f64; 5];
    for _ in 0..200 {
        s.tick();
        for (k, g) in gave.iter_mut().enumerate() {
            *g = g.max(s.machine_flow(on[k * 2]).map_or(0.0, |f| f.0));
        }
    }
    let why: Vec<_> = (0..5).map(|k| s.stands_still(on[k * 2]).map(|w| w.0)).collect();
    println!("{gave:.0?} W, {why:?}");
    assert_eq!(why, [Some(Why::NoAir), Some(Why::NoAir), Some(Why::NoAir), None, None]);
    assert!(gave[0] < 1.0 && gave[1] < 1.0 && gave[3] > 1900.0 && gave[4] > 490.0, "{gave:?}");
    let left = |k: usize| s.furnaces[&key(on[k * 2])].slots[FUEL].map(|s| s.n);
    assert_eq!([left(0), left(1), left(2)], [Some(1); 3], "none of it burnt for nothing");
    // (a base that goes dark there is told of the reactor's last rod, not of the fires that never burnt)
    let v = on[0].body;
    assert_eq!(s.why_no_power(v).map(|w| w.0), Some(Why::NoAir));
    s.furnaces.insert(key(on[6]), Furnace::default());
    assert_eq!(s.why_no_power(v), Some((Why::NoFuel, on[6])));
}
