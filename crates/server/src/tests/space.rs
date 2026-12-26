//! [draft] Unmanned flight (`server::space`): the gantry's launch, what each satellite does on the ground, the trips to Luna.
use super::*;
use crate::space::Kept;
use engine::instruments::Panel;
use engine::orbit::{self, Does};

/// A server with a gantry on the land under open sky, `load` in it, and its player.
pub(super) fn pad(load: &[(&str, u16)]) -> (Server, Vec<Link<ToServer, ToClient>>, Block) {
    let (mut s, l) = server_with(1);
    let (_, b) = on_land(&s);
    let b = Block { pos: b.pos + glam::IVec3::new(6, 6, 6), ..b };
    put(&mut s, b, "launch gantry");
    fill(&mut s, b, load);
    (s, l, b)
}

pub(super) fn put(s: &mut Server, b: Block, name: &str) {
    let e = [(b, BLOCKS.id(name))];
    s.world.set_block(b, e[0].1);
    s.note_power(&e);
    s.note_space(&e);
}

pub(super) fn fill(s: &mut Server, b: Block, load: &[(&str, u16)]) {
    let mut v: Vec<Slot> = load.iter().map(|(n, k)| Some(Stack::new(ITEMS.named(n).unwrap_or_else(|| panic!("{n}")), *k))).collect();
    v.resize(items::CHEST_SLOTS, None);
    s.chests.insert(key(b), v);
}

pub(super) fn secs(s: &mut Server, n: usize) {
    for _ in 0..n * TICK_HZ as usize {
        s.tick();
    }
}

fn rows(s: &Server, b: Block) -> String {
    match s.control_panel(b) {
        Ok(Panel::Space(v)) => v.iter().flat_map(|x| x.rows.iter().map(|r| r.0.clone())).collect::<Vec<_>>().join("\n"),
        o => format!("{o:?}"),
    }
}

/// A loaded gantry stands its rocket up, counts down and launches; the rocket, its propellant (eight of nine, in two slots) and the satellite are gone
/// from it, what it did not need stays; the satellite is kept in the save's bytes and its rocket has left the world.
#[test]
fn a_loaded_gantry_launches_its_satellite() {
    let (mut s, _l, b) = pad(&[("carrier rocket", 1), ("propellant canister", 5), ("propellant canister", 4), ("survey satellite", 1)]);
    secs(&mut s, 3);
    assert!(s.world.rigid.list.len() == 1 && s.space.kept.sats.is_empty(), "it stands and counts");
    let at = s.world.rigid.list[0].pos;
    secs(&mut s, 12);
    assert_eq!((s.space.kept.sats.len(), s.space.kept.launched), (1, 1));
    assert!(s.world.rigid.list[0].pos.distance(at) > 1.0, "it climbs");
    let left: Vec<_> = s.chests[&key(b)].iter().flatten().map(|x| (ITEMS.name(x.item), x.n)).collect();
    assert_eq!(left, [("propellant canister", 1)]);
    assert_eq!(Kept::from_bytes(&s.space.kept.to_bytes()).unwrap(), s.space.kept);
    secs(&mut s, 26);
    assert!(s.world.rigid.list.is_empty(), "out of sight");
}

/// Belts bringing rockets, satellites and propellant for ever, one after the other, never fill a gantry with one of them: it keeps launching.
#[test]
fn belts_never_jam_a_gantry_with_one_thing() {
    let (mut s, _l, b) = pad(&[]);
    let item = |n: &str| ITEMS.named(n).unwrap();
    let mut bring = |s: &mut Server| ["carrier rocket", "survey satellite", orbit::FUEL].map(|n| 200 - s.fill(b, Stack::new(item(n), 200)));
    assert_eq!(bring(&mut s), [2, 2, 64], "enough for the longest trip and two launches' worth");
    for _ in 0..3 {
        secs(&mut s, 20);
        bring(&mut s);
    }
    assert!(s.space.kept.launched >= 3, "{}", s.space.kept.launched);
}

/// Solid booster charges (of Mars's salt) stand in for half of a launch's canisters, two each, and no more of them burn than that.
#[test]
fn booster_charges_launch_a_satellite_on_half_the_canisters() {
    let (mut s, _l, b) = pad(&[("carrier rocket", 1), ("propellant canister", 4), ("solid booster charge", 3), ("survey satellite", 1)]);
    secs(&mut s, 15);
    assert_eq!(s.space.kept.launched, 1);
    let left: Vec<_> = s.chests[&key(b)].iter().flatten().map(|x| (ITEMS.name(x.item), x.n)).collect();
    assert_eq!(left, [("solid booster charge", 1)]);
}

/// One good on a belt fills a supply pod's nine stacks, and propellant a tanker's four over what its launch burns, beside all else the launch
/// takes; what a flight brings home goes in over a belt's share.
#[test]
fn belts_fill_a_pod_and_a_tanker() {
    let item = |n: &str| ITEMS.named(n).unwrap();
    let (mut s, _l, b) = pad(&[]);
    let mut bring = |n: &str| 999 - s.fill(b, Stack::new(item(n), 999));
    let stack = |n: &str| ITEMS.stack(item(n));
    assert_eq!([orbit::BOOSTER, "carrier rocket", "supply pod", orbit::FUEL, "stone"].map(&mut bring), [stack(orbit::BOOSTER), 2, 2, 64, 9 * stack("stone")]);
    let (mut s, _l, b) = pad(&[("fuel tanker", 1)]);
    assert_eq!(999 - s.fill(b, Stack::new(item(orbit::FUEL), 999)), 128);
    assert_eq!((s.fill(b, Stack::new(item("carrier rocket"), 3)), s.fill_home(b, Stack::new(item("carrier rocket"), 1))), (1, 0));
}

/// What a gantry lacks is said in plain words and it does not launch: no rocket, too little propellant, something built over it, its window
/// open, a supply pod with no probe on Luna.
#[test]
fn a_gantry_says_what_it_lacks_and_waits() {
    let (mut s, _l, b) = pad(&[("weather station", 1), ("weather satellite", 1), ("propellant canister", 1)]);
    let c = Block { pos: b.pos + glam::IVec3::new(4, 0, 0), ..b };
    put(&mut s, c, "mission control");
    assert!(rows(&s, c).contains("needs power"), "{}", rows(&s, c));
    let f = Block { pos: c.pos + glam::IVec3::X, ..c };
    put(&mut s, f, "electric flywheel");
    s.restore_charges(&[(f, 9.0e6)]);
    secs(&mut s, 3);
    let r = rows(&s, c);
    assert!(r.contains("propellant canister: 1 of 10") && r.contains("A carrier rocket"), "{r}");
    fill(&mut s, b, &[("weather satellite", 1), ("propellant canister", 10), ("carrier rocket", 1)]);
    let roof = Block { pos: b.pos + glam::IVec3::Z * 20, ..b };
    put(&mut s, roof, "steel");
    assert!(rows(&s, c).contains("Open sky"), "{}", rows(&s, c));
    s.world.set_block(roof, AIR);
    s.clients[0].chest = Some(b);
    s.clients[0].phys.pos = s.world.block_centre(b) + phys::up(&s.world, s.world.block_centre(b)) * 1.5;
    s.gantry(key(b));
    assert!(s.space.kept.sats.is_empty() && rows(&s, c).contains("Close the gantry"), "{}", rows(&s, c));
    fill(&mut s, b, &[("supply pod", 1)]);
    assert!(rows(&s, c).contains("A probe or a landing pad on Luna"), "{}", rows(&s, c));
}

/// A gantry closed with something still missing says at once what, once; one closed empty says nothing.
#[test]
fn a_gantry_closed_too_soon_says_what_it_needs() {
    let (mut s, l, b) = pad(&[("survey satellite", 1), ("propellant canister", 3), ("carrier rocket", 1)]);
    s.clients[0].phys.pos = s.world.block_centre(b) + phys::up(&s.world, s.world.block_centre(b)) * 1.5;
    let mut close = |s: &mut Server| {
        s.clients[0].chest = Some(b);
        s.gantry(key(b));
        drain(&l[0]);
        s.clients[0].chest = None;
        s.gantry(key(b));
        s.gantry(key(b));
        drain(&l[0]).into_iter().filter_map(|m| if let ToClient::Notice(n) = m { Some(n.line()) } else { None }).collect::<Vec<_>>()
    };
    assert_eq!(close(&mut s), ["The rocket waits. Still needs propellant canister: 3 of 8"]);
    fill(&mut s, b, &[]);
    assert!(close(&mut s).is_empty(), "nothing in it, nothing to say");
}

/// A power satellite over a rectenna's side gives it its share, two rectennas
/// half each; out of fuel it is gone.
#[test]
fn a_power_satellite_feeds_its_rectennas() {
    let (mut s, _l, b) = pad(&[]);
    let t = s.world.time;
    let sat = |kind, orbit, until| orbit::Sat { id: 1, kind, orbit, up: t, until };
    let at = s.world.block_centre(b);
    let still = orbit::Orbit::still(&s.world, 0, at, t).expect("Terra turns fast enough");
    s.space.kept.sats = vec![sat(Does::Survey, orbit::Orbit::polar(&s.world, 0, at, 900.0, t), f64::INFINITY), sat(Does::Power, still, t + 1000.0)];
    let r = Block { pos: b.pos + glam::IVec3::X * 3, ..b };
    put(&mut s, r, "rectenna");
    secs(&mut s, 2);
    assert_eq!((s.beam(key(r)), s.stands_still(r)), (1.0, None));
    assert!(!s.relayed(0));
    let o = s.space.kept.sats[1].orbit.clone();
    s.space.kept.sats.push(sat(Does::Relay, o, t + 1000.0));
    assert!(s.relayed(0) && !s.relayed(1));
    s.space.kept.sats.pop();
    let r2 = Block { pos: r.pos + glam::IVec3::X * 3, ..r };
    put(&mut s, r2, "rectenna");
    secs(&mut s, 2);
    assert_eq!((s.beam(key(r)), s.beam(key(r2))), (0.5, 0.5));
    // (on the other side of Terra it waits; with none up it asks for one)
    let over = std::mem::replace(&mut s.space.kept.sats[1].orbit, orbit::Orbit::still(&s.world, 0, 2.0 * s.world.bodies[0].centre - at, s.world.time).unwrap());
    secs(&mut s, 2);
    assert_eq!(s.stands_still(r).map(|w| w.0), Some(engine::factory::Why::Below));
    s.space.kept.sats[1].orbit = over;
    s.space.kept.sats[1].until = s.world.time;
    secs(&mut s, 2);
    assert!(s.space.kept.sats.len() == 1 && s.beam(key(r)) == 0.0, "its tanks are empty");
    assert_eq!(s.stands_still(r).map(|w| w.0), Some(engine::factory::Why::NoBeam));
}

/// A probe lands on Luna, its samples come home into the gantry, and a pod with what was put beside it comes down near the probe.
#[test]
fn a_probe_lands_and_a_pod_follows_it() {
    let (mut s, _l, b) = pad(&[("luna probe", 1), ("carrier rocket", 1)]);
    let fuel = |s: &mut Server| s.chests.get_mut(&key(b)).unwrap().iter_mut().filter(|x| x.is_none()).take(3).for_each(|x| *x = Some(Stack::new(ITEMS.named("propellant canister").unwrap(), 8)));
    fuel(&mut s);
    secs(&mut s, 13);
    assert_eq!(s.space.kept.flights.len(), 1);
    let land = |s: &mut Server| {
        for f in &mut s.space.kept.flights {
            f.lands = s.world.time;
        }
        for _ in 0..60 {
            secs(s, 1);
            if s.space.kept.flights.iter().all(|f| f.lands > s.world.time) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    };
    land(&mut s);
    let probe = s.space.kept.probe.expect("it stands");
    assert!(probe.body != b.body && s.world.block(probe) == BLOCKS.id("luna probe lander"));
    land(&mut s);
    assert!(s.chests[&key(b)].iter().flatten().map(|x| x.n as u32).sum::<u32>() >= 16, "samples are home");
    fill(&mut s, b, &[("supply pod", 1), ("carrier rocket", 1), ("steel plate", 40)]);
    fuel(&mut s);
    secs(&mut s, 13);
    land(&mut s);
    let pod = s.chests.keys().map(|k| unkey(*k)).find(|k| k.body == probe.body).expect("a pod is down");
    assert_eq!(s.world.block(pod), BLOCKS.id("landed pod"));
    assert_eq!(s.chests[&key(pod)][0], Some(Stack::new(ITEMS.named("steel plate").unwrap(), 40)));
    let (p, q) = (s.world.block_centre(probe), s.world.block_centre(pod));
    assert!(p.distance(q) < 15.0, "{}", p.distance(q));
}

/// A survey satellite marks big ore bodies along its track, once each.
#[test]
fn a_survey_satellite_finds_ore_along_its_track() {
    let mut s = Server::baked(256, 128, 5, channel().1);
    let (at, _) = on_land(&s);
    let t = s.world.time;
    let o = orbit::Orbit::polar(&s.world, 0, at, 900.0, t);
    s.space.kept.sats = vec![orbit::Sat { id: 1, kind: Does::Survey, orbit: o.clone(), up: t, until: f64::INFINITY }];
    let mut whole = std::collections::BTreeSet::new();
    let mut round = |s: &mut Server| {
        for _ in 0..200 {
            s.world.time += o.period / 200.0;
            for _ in 0..TICK_HZ as usize {
                s.tick += 1;
                s.survey_pass();
            }
            // the reference: every ore body at once, its middle at its true height
            let b = &s.world.bodies[0];
            let rel = o.at(&s.world, s.world.time) - b.centre;
            let (p, high) = (orbit::of(Does::Survey), rel.length() - b.radius);
            for (k, ore) in b.ores.iter().enumerate() {
                let big = engine::ore::MINERALS.kinds[ore.kind as usize].blocks >= p.makes_out(high, orbit::SEEN_BLOCKS);
                if big && ore.middle(b).normalize().dot(rel.normalize()) > p.sees(high, b.radius).cos() {
                    whole.insert((0u16, k as u32));
                }
            }
            assert_eq!(s.space.kept.told, whole);
        }
        s.findings.len()
    };
    let (one, ores) = (round(&mut s), s.world.bodies[0].ores.len());
    let more = (0..10).map(|_| round(&mut s)).last().unwrap();
    println!("{one} ore bodies after one time round in {:.0} s, {more} after eleven, of {ores}", o.period);
    assert!(one > 0 && more >= one && more <= ores, "{one} {more} {ores}");
    let mut at: Vec<_> = s.findings.iter().map(|f| key(f.at)).collect();
    at.sort();
    at.dedup();
    assert_eq!(at.len(), more, "once each");
}

/// A module begins the station over the gantry's side, a second makes it longer with what a crew built kept; a capsule takes the ape
/// beside the gantry up into it, where there is air, and its hatch brings it home; its lab's crystals come down to the gantry.
#[test]
fn a_station_is_built_visited_and_grows_crystals() {
    let (mut s, l, b) = pad(&[("crew capsule", 1), ("carrier rocket", 1), ("propellant canister", 16)]);
    let c = Block { pos: b.pos + glam::IVec3::new(4, 0, 0), ..b };
    let load = |s: &mut Server, what: &str| fill(s, b, &[(what, 1), ("carrier rocket", 1), ("propellant canister", 16)]);
    let due = |s: &mut Server| {
        secs(s, 13);
        let t = s.world.time;
        s.space.kept.flights.iter_mut().for_each(|f| f.lands = t);
        secs(s, 2);
    };
    secs(&mut s, 13);
    assert_eq!(s.space.kept.launched, 0, "nowhere to go yet");
    load(&mut s, "station module");
    due(&mut s);
    let st = s.space.kept.station.clone().expect("begun");
    let r = s.world.rigid.get(st.id).unwrap().clone();
    let g = s.world.block_centre(b);
    assert!(orbit::height_over(s.world.bodies[0].centre, g, r.pos) > -1.0 && r.asleep);
    let wall = (0..r.cells.len()).filter(|k| r.cells[*k] == BLOCKS.id("white steel")).count();
    // built on: a block on its roof, before its corner, so its cells are numbered anew
    let built = glam::IVec3::new(-1, 6, 0);
    let was = r.to_world(DVec3::new(2.5, 6.5, 1.0));
    assert!(s.world.rigid.get_mut(st.id).unwrap().set_cell(built, BLOCKS.id("planks")));
    load(&mut s, "station module");
    due(&mut s);
    let r = s.world.rigid.get(st.id).unwrap().clone();
    assert_eq!((s.space.kept.station.as_ref().unwrap().modules, r.dims), (2, glam::IVec3::new(18, 37, 9)));
    assert!(r.cells.contains(&BLOCKS.id("planks")) && r.cells.iter().filter(|m| **m == BLOCKS.id("white steel")).count() > wall);
    assert!(r.to_world(DVec3::new(3.5, 6.5, 1.0)).distance(was) < 1e-6, "it did not shift");
    // a survival ape beside the gantry rides up
    s.clients[0].creative = false;
    load(&mut s, "crew capsule");
    let feet = g + phys::tangent(DVec3::X, phys::up(&s.world, g), DVec3::Y) * 3.0;
    for _ in 0..13 * TICK_HZ as usize {
        if s.space.riding.is_empty() {
            s.clients[0].phys.pos = feet;
            s.clients[0].phys.vel = DVec3::ZERO;
        }
        s.tick();
    }
    assert!(s.clients[0].seat.is_some() && s.clients[0].aired && s.clients[0].phys.pos.distance(g) > 5.0, "it rides: {:?} {:?} {} m, launched {}, dead {:?}", s.space.riding, s.clients[0].seat, s.clients[0].phys.pos.distance(g), s.space.kept.launched, s.clients[0].vitals.dead);
    secs(&mut s, 26);
    let r = s.world.rigid.get(st.id).unwrap().clone();
    println!("aboard at {:?}", r.to_local(s.clients[0].phys.pos));
    assert!(s.clients[0].phys.pos.distance(r.pos) < 10.0 && s.clients[0].aired, "aboard");
    let hatch = r.cells.iter().position(|m| *m == BLOCKS.id("docking hatch")).unwrap() as i32;
    let hatch = r.to_world(glam::IVec3::new(hatch % r.dims.x, hatch / r.dims.x % r.dims.y, hatch / (r.dims.x * r.dims.y)).as_dvec3() + 0.5) - s.clients[0].phys.pos;
    assert!(phys::tangent(hatch, r.rot * DVec3::Z, DVec3::X).dot(s.clients[0].phys.fwd) > 0.9, "it looks along the room at its hatch, not at the wall behind it");
    assert_eq!(engine::journal::places(&s.world, s.clients[0].phys.pos), Some(engine::journal::Place::Space), "the guide counts the visit as a flight above the air");
    secs(&mut s, 20);
    let at = r.to_local(s.clients[0].phys.pos);
    assert!((at.z - 1.0).abs() < 0.1 && s.clients[0].vitals.dead.is_none() && s.clients[0].aired, "it stands on the floor and breathes: {at}");
    // and a world loaded with it aboard has it in the station's air still
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let feet = s.clients[0].phys.pos;
    let mut kept = Kept::from_bytes(&s.space.kept.to_bytes()).unwrap();
    kept.check(&back.world);
    back.space.kept = kept;
    assert_eq!(back.in_station(feet), Some((true, false)));
    // the hatch
    s.put(0, r.to_world(DVec3::new(7.5, 18.5, 1.02)), DVec3::X);
    secs(&mut s, 8);
    assert!(s.clients[0].phys.pos.distance(g) < 15.0 && !s.clients[0].aired, "home, {:.0} m off", s.clients[0].phys.pos.distance(g));
    // the lab
    load(&mut s, "lab capsule");
    due(&mut s);
    let crystals = Stack::new(ITEMS.named("space-grown crystal").unwrap(), 16);
    assert!(s.chests[&key(b)].contains(&Some(crystals)));
    put(&mut s, c, "mission control");
    assert_eq!(Kept::from_bytes(&s.space.kept.to_bytes()).unwrap(), s.space.kept);
    drop(l);
}

/// A cargo route: a pod for a body with a landing pad comes down in the pad's chest with its rocket, to fly again; from Luna it goes home to
/// the pad there; a full pad holds the next one on the ground.
#[test]
fn rockets_fly_a_route_between_landing_pads() {
    let (mut s, l, b) = pad(&[]);
    let i = s.moon(0) as u16;
    s.want_body(i as usize);
    for _ in 0..200 {
        s.tick();
        if s.world.loaded(i as usize) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let site = s.landing_site(i as usize);
    let there = s.free_ground(i as usize, site).expect("ground on Luna");
    let lift = |b: Block, x: i32| Block { pos: b.pos + glam::IVec3::new(x, 0, 4), ..b };
    let (far, back, home) = (lift(there, 0), lift(there, 4), Block { pos: b.pos + glam::IVec3::X * 4, ..b });
    put(&mut s, far, "landing pad");
    put(&mut s, back, "launch gantry");
    let load = [("supply pod", 1), ("carrier rocket", 1), ("propellant canister", 16), ("propellant canister", 8), ("steel plate", 30), ("steel plate", 7)];
    let fly = |s: &mut Server| {
        // (closed by hand: it goes with what it has)
        s.space.hand.extend([key(b), key(back)]);
        secs(s, 13);
        let t = s.world.time;
        let n = s.space.kept.flights.len();
        s.space.kept.flights.iter_mut().for_each(|f| f.lands = t);
        secs(s, 2);
        n
    };
    let holds = |s: &Server, b: Block| s.chests.get(&key(b)).map_or(Vec::new(), |v| v.iter().flatten().map(|x| (ITEMS.name(x.item).to_string(), x.n)).collect::<Vec<_>>());
    fill(&mut s, b, &load);
    assert_eq!(fly(&mut s), 1);
    let got = holds(&s, far);
    assert!(got.contains(&("supply pod".into(), 1)) && got.contains(&("carrier rocket".into(), 1)) && got.iter().filter(|x| x.0 == "steel plate").map(|x| x.1).sum::<u16>() == 37, "{got:?}");
    // fed by belts it waits for a full load, or its five minutes; its route's stop is said with the reason
    fill(&mut s, far, &[]);
    fill(&mut s, b, &load);
    s.space.hand.clear();
    secs(&mut s, 13);
    assert!(s.space.kept.flights.is_empty(), "it waits to be full");
    for _ in 0..300 {
        s.gantry(key(b));
    }
    assert_eq!(s.space.kept.flights.len(), 1, "it left with what it had");
    // its rocket is seen coming down on the pad in its last half minute, told once
    let aways = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Aways(v) = m { Some(v) } else { None }).flatten().collect::<Vec<_>>();
    aways(&l[0]);
    s.clients[0].falls_told = true;
    s.space.kept.flights[0].lands = s.world.time + 60.0;
    secs(&mut s, 3);
    assert_eq!(aways(&l[0]), [], "too far off yet");
    // (a time warp shows it for the real seconds that are left)
    s.warp = 10;
    s.space.kept.flights[0].lands = s.world.time + 500.0;
    let told = |s: &mut Server| {
        s.tick = s.tick.next_multiple_of(TICK_HZ as u64);
        s.rockets_in();
        aways(&l[0])
    };
    assert_eq!(told(&mut s), []);
    s.space.kept.flights[0].lands = s.world.time + 200.0;
    let warped = told(&mut s);
    assert!(warped.len() == 1 && (warped[0].left - 20.0).abs() < 1e-6, "{warped:?}");
    s.warp = 1;
    s.space.kept.flights[0].lands = s.world.time + 30.0;
    secs(&mut s, 5);
    let seen = aways(&l[0]);
    assert!(seen.len() == 1 && seen[0].pad == far && seen[0].what == engine::pods::What::Rocket && (28.0..=30.0).contains(&seen[0].left), "{seen:?}");
    s.space.kept.flights.clear();
    drain(&l[0]);
    for _ in 0..900 {
        s.gantry(key(b));
    }
    let said: Vec<String> = drain(&l[0]).into_iter().filter_map(|m| m.told()).collect();
    assert!(said.iter().filter(|t| t.contains("to Luna. It lacks: a payload")).count() == 1, "{said:?}");
    // seven stacks free is no room for the next
    fill(&mut s, far, &[("steel plate", 1); 11]);
    fill(&mut s, b, &load);
    assert_eq!(fly(&mut s), 0, "it waits");
    // and home from Luna, once there is a pad
    fill(&mut s, back, &load);
    assert_eq!(fly(&mut s), 0, "no pad at home");
    put(&mut s, home, "landing pad");
    assert_eq!(fly(&mut s), 1);
    assert!(holds(&s, home).contains(&("carrier rocket".into(), 1)), "{:?}", holds(&s, home));
}

/// Mission control's orbit buttons: the paths by name and back to the satellite's own, then its heights and tilt step by step; the panel says
/// what each gives, the one who looks at the gantry is told the path planned, and what is launched flies it. It is in the save; an older file's circles too.
#[test]
fn an_orbit_is_picked_at_mission_control_and_flown() {
    let (mut s, l, b) = pad(&[]);
    let c = Block { pos: b.pos + glam::IVec3::new(4, 0, 0), ..b };
    put(&mut s, c, "mission control");
    let f = Block { pos: c.pos + glam::IVec3::X, ..c };
    put(&mut s, f, "electric flywheel");
    s.restore_charges(&[(f, 9.0e6)]);
    secs(&mut s, 2);
    s.clients[0].phys.pos = s.world.block_centre(c) + phys::up(&s.world, s.world.block_centre(c)) * 1.5;
    let k = key(b);
    assert!(rows(&s, c).contains("the satellite's own"), "{}", rows(&s, c));
    for (name, shape) in orbit::SHAPES {
        s.turn_knob(b, "path");
        assert_eq!(s.space.kept.shapes[&k], shape.fit(&s.world, 0));
        assert!(rows(&s, c).contains(&format!("Path: {name}")), "{}", rows(&s, c));
    }
    s.turn_knob(b, "path");
    assert!(s.space.kept.shapes.is_empty());
    for _ in 0..2 {
        s.turn_knob(b, "high");
    }
    s.turn_knob(b, "tilt");
    s.turn_knob(b, "tilt");
    s.turn_knob(b, "nonsense");
    let set = s.space.kept.shapes[&k];
    assert!(set.high > set.low && set.tilt == 15.0, "{set:?}");
    drain(&l[0]);
    s.see_launches(0, true, Some(b));
    let plan = drain(&l[0]).into_iter().filter_map(|m| if let ToClient::Launches(o) = m { o.plan } else { None }).last().expect("told");
    assert!(plan.id == orbit::PLANNED && (plan.orbit.ends(&s.world).1 - set.high).abs() < 1.0);
    // dug up, it is forgotten with its gantry
    let again = s.space.kept.shapes.clone();
    s.note_space(&[(b, AIR)]);
    assert!(s.space.kept.shapes.is_empty() && drain(&l[0]).iter().any(|m| matches!(m, ToClient::Satellites(v) if v.is_empty())));
    s.note_space(&[(b, BLOCKS.id("launch gantry"))]);
    s.space.kept.shapes = again;
    // more fuel than its own low circle, said and burnt
    let p = orbit::of(Does::Survey);
    fill(&mut s, b, &[("survey satellite", 1), ("carrier rocket", 1), ("propellant canister", 8), ("propellant canister", 8)]);
    let need = s.course(b, p).2;
    assert!(need > p.fuel && need < p.fuel * 2, "{need}");
    println!("{}", rows(&s, c));
    assert!(rows(&s, c).contains("Makes out ore bodies"));
    secs(&mut s, 13);
    let up = s.space.kept.sats[0];
    let (low, high) = up.orbit.ends(&s.world);
    assert!(up.id != orbit::PLANNED && (low - set.low).abs() < 1.0 && (high - set.high).abs() < 1.0, "{low} {high}");
    let left: u16 = s.chests[&k].iter().flatten().filter(|x| ITEMS.name(x.item) == "propellant canister").map(|x| x.n).sum();
    assert_eq!(left, 16 - need);
    assert_eq!(Kept::from_bytes(&s.space.kept.to_bytes()).unwrap(), s.space.kept);
    // a file of before: a circle in the air is lifted over it
    let at = s.world.block_centre(b);
    let o = orbit::Orbit::polar(&s.world, 0, at, 900.0, 0.0);
    let mut old = vec![3u8];
    let sat = (1u32, Does::Survey, (o.body, o.r, o.period, o.from, o.toward, o.t0), 0.0f64, 1e9f64);
    let file = (vec![sat], 3u32, Vec::<(Does, Block, u16, f64, Vec<(String, u16, u64)>)>::new(), None::<Block>, Vec::<(u16, u32)>::new(), 7u32);
    old.extend(postcard::to_allocvec(&(file, None::<crate::station::Station>, (Vec::<Block>::new(), vec![(b, 1u16)]))).unwrap());
    let mut k = Kept::from_bytes(&old).unwrap();
    assert!(k.sats[0].orbit == o && k.bound.len() == 1);
    k.check(&s.world);
    assert!((k.sats[0].orbit.ends(&s.world).0 - p.height).abs() < 1.0 && k.sats[0].orbit.from == o.from);
}

/// A gantry is set to fly to any world in reach, never to a gas body or home. A probe
/// for Mars takes the longer trip and the larger load, lands there, and pods follow it; the setting and both probes are in the save.
#[test]
fn a_gantry_set_to_mars_flies_there() {
    let (mut s, l, b) = pad(&[]);
    let c = Block { pos: b.pos + glam::IVec3::new(4, 0, 0), ..b };
    put(&mut s, c, "mission control");
    let f = Block { pos: c.pos + glam::IVec3::X, ..c };
    put(&mut s, f, "electric flywheel");
    s.restore_charges(&[(f, 9.0e6)]);
    secs(&mut s, 2);
    s.clients[0].phys.pos = s.world.block_centre(c) + phys::up(&s.world, s.world.block_centre(c)) * 1.5;
    s.see_launches(0, true, Some(b));
    let goals: Vec<String> = drain(&l[0]).into_iter().filter_map(|m| if let ToClient::Launches(o) = m { Some(o.goals) } else { None }).last().unwrap().iter().map(|g| s.world.bodies[g.to as usize].name.clone()).collect();
    assert!(["Luna", "Mars"].iter().all(|n| goals.iter().any(|g| g == n)) && !goals.iter().any(|n| ["Terra", "Jupiter", "Callisto"].contains(&n.as_str())), "{goals:?}");
    let mars = s.world.bodies.iter().position(|b| b.name == "Mars").unwrap() as u16;
    s.aim_gantry(b, mars);
    // (nor home, nor to a body of gas)
    for to in [0, s.world.bodies.iter().position(|b| b.gas).unwrap() as u16, 9999] {
        s.aim_gantry(b, to);
    }
    assert_eq!(s.space.kept.bound[&key(b)], mars);
    assert!(rows(&s, c).contains("fly to Mars: 20 min, 48 canisters"), "{}", rows(&s, c));
    drain(&l[0]);
    s.space.kept.probe = Some(Block { body: 1, ..b });
    let load = |s: &mut Server, what: &str, n: u16| {
        let mut v = vec![(what, 1), ("carrier rocket", 1), ("steel plate", 5)];
        v.extend([("propellant canister", n / 4); 4]);
        fill(s, b, &v);
    };
    load(&mut s, "luna probe", 24);
    secs(&mut s, 13);
    assert!(s.space.kept.launched == 0 && rows(&s, c).contains("24 of 48"), "{}", rows(&s, c));
    load(&mut s, "luna probe", 48);
    secs(&mut s, 13);
    let flight = s.space.kept.flights[0].clone();
    let mars = flight.to;
    assert_eq!(s.world.bodies[mars as usize].name, "Mars");
    assert!((flight.lands - s.world.time - 1200.0).abs() < 20.0 && rows(&s, c).contains("Mars probe to Mars"), "{}", rows(&s, c));
    s.want_body(mars as usize);
    for _ in 0..4000 {
        s.tick();
        if s.world.loaded(mars as usize) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let due = |s: &mut Server| {
        let t = s.world.time;
        s.space.kept.flights.iter_mut().for_each(|f| f.lands = t);
        secs(s, 1);
    };
    due(&mut s);
    let probe = s.beacon(mars).expect("it stands on Mars");
    assert!(s.space.kept.probe.is_some_and(|p| p.body == 1) && s.world.block(probe) == BLOCKS.id("luna probe lander"));
    assert!((s.space.kept.flights[0].lands - s.world.time - 1200.0).abs() < 20.0, "its samples take as long home");
    assert_eq!(Kept::from_bytes(&s.space.kept.to_bytes()).unwrap(), s.space.kept);
    s.space.kept.flights.clear();
    load(&mut s, "supply pod", 48);
    secs(&mut s, 13);
    due(&mut s);
    assert!(s.chests.keys().any(|k| unkey(*k).body == mars), "a pod is down on Mars");
    // a file from before the destinations still reads
    let mut old = vec![2u8];
    let file = (Vec::<orbit::Sat>::new(), 3u32, Vec::<(Does, Block, u16, f64, Vec<(String, u16, u64)>)>::new(), Some(probe), Vec::<(u16, u32)>::new(), 7u32);
    old.extend(postcard::to_allocvec(&(file, None::<crate::station::Station>)).unwrap());
    let k = Kept::from_bytes(&old).unwrap();
    assert!((k.next, k.launched, k.probe) == (3, 7, Some(probe)) && k.bound.is_empty());
}

/// A station from before the wings and the tunnel, one box of 6 x 13 x 5: a ship's port is its end wall, and a module added has the wings.
#[test]
fn an_old_station_is_docked_at_and_grows() {
    let (mut s, _l, b) = pad(&[]);
    s.dock(b);
    let id = s.space.kept.station.as_ref().unwrap().id;
    let (pos, rot) = s.world.rigid.get(id).map(|r| (r.pos, r.rot)).unwrap();
    s.world.rigid.remove(id);
    let cell = |x: i32, y: i32, z: i32| match (x, y, z) {
        (1, 6, 0) => BLOCKS.id("docking hatch"),
        (_, 4..=8, _) if y == 4 || y == 8 || z == 0 || z == 4 || x == 0 || x == 5 => BLOCKS.id("white steel"),
        (1..=5, _, 2) if !(3..=9).contains(&y) => BLOCKS.id("solar panel"),
        (3, 3 | 9, 2) => BLOCKS.id("steel"),
        _ => AIR,
    };
    let cells = (0..5).flat_map(|z| (0..13).flat_map(move |y| (0..6).map(move |x| cell(x, y, z)))).collect();
    let id = s.world.rigid.spawn(glam::IVec3::new(6, 13, 5), cells, pos, rot, false);
    s.space.kept.station.as_mut().unwrap().id = id;
    let r = s.world.rigid.get(id).unwrap().clone();
    let wall = r.to_world(DVec3::new(0.0, 6.5, 2.5));
    assert!(s.port().unwrap().1.distance(wall) < 1e-6);
    println!("{}", s.dock(b));
    let r = s.world.rigid.get(id).unwrap();
    assert_eq!((s.space.kept.station.as_ref().unwrap().modules, r.dims), (2, glam::IVec3::new(12, 37, 5)));
    assert!(s.port().unwrap().1.distance(wall) < 1e-6, "it did not shift");
    assert_eq!(r.cells.iter().filter(|m| **m == BLOCKS.id("docking hatch")).count(), 1);
}

/// A fuel tanker takes the canisters its launch does not burn up to the station, leaves them empty in the gantry, and its rocket comes back to a
/// landing pad; with no station, no fuel or full tanks it waits and says why; a version 3 file reads with empty tanks.
#[test]
fn a_tanker_fills_the_stations_tanks() {
    let (mut s, _l, b) = pad(&[("fuel tanker", 1), ("carrier rocket", 1), ("propellant canister", 8)]);
    let c = Block { pos: b.pos + glam::IVec3::new(0, 4, 0), ..b };
    put(&mut s, c, "mission control");
    let f = Block { pos: c.pos + glam::IVec3::Y, ..c };
    put(&mut s, f, "electric flywheel");
    s.restore_charges(&[(f, 9.0e6)]);
    secs(&mut s, 3);
    assert!(rows(&s, c).contains("A space station to fly to"), "{}", rows(&s, c));
    println!("{}", s.dock(b));
    secs(&mut s, 13);
    assert!(s.space.kept.launched == 0 && rows(&s, c).contains("Fuel to bring"), "{}", rows(&s, c));
    let home = Block { pos: b.pos + glam::IVec3::new(4, 0, 0), ..b };
    put(&mut s, home, "landing pad");
    // (closed by a hand, it goes with what it has)
    s.space.hand.insert(key(b));
    fill(&mut s, b, &[("fuel tanker", 1), ("carrier rocket", 1), ("propellant canister", 16), ("propellant canister", 12)]);
    secs(&mut s, 13);
    let has = |s: &Server, at: Block, n: &str| s.chests.get(&key(at)).map_or(0, |v| v.iter().flatten().filter(|x| ITEMS.name(x.item) == n).map(|x| x.n).sum::<u16>());
    assert_eq!((s.space.kept.launched, has(&s, b, "empty canister"), has(&s, b, "propellant canister")), (1, 20, 0));
    assert_eq!(s.depot_room("chemical"), 80_000.0 - 5_000.0, "what is on its way counts");
    let t = s.world.time;
    s.space.kept.flights.iter_mut().for_each(|f| f.lands = t);
    secs(&mut s, 2);
    assert_eq!(s.space.kept.fuel.get("chemical"), Some(&5_000.0));
    assert_eq!((has(&s, home, "carrier rocket"), has(&s, home, "fuel tanker")), (1, 1));
    assert_eq!(Kept::from_bytes(&s.space.kept.to_bytes()).unwrap(), s.space.kept);
    // fusion cells go in tanks of their own
    s.space.hand.insert(key(b));
    s.chests.remove(&key(b));
    fill(&mut s, b, &[("fuel tanker", 1), ("carrier rocket", 1), ("propellant canister", 8), ("fusion cell", 9)]);
    secs(&mut s, 13);
    let t = s.world.time;
    s.space.kept.flights.iter_mut().for_each(|f| f.lands = t);
    secs(&mut s, 2);
    assert_eq!((s.space.kept.fuel.get("fusion"), s.space.kept.fuel.get("chemical")), (Some(&108.0), Some(&5_000.0)));
    // full
    s.space.kept.fuel.insert("chemical".into(), 80_000.0);
    s.space.kept.fuel.insert("fusion".into(), 648.0);
    fill(&mut s, b, &[("fuel tanker", 1), ("carrier rocket", 1), ("propellant canister", 16), ("propellant canister", 16)]);
    secs(&mut s, 13);
    assert!(s.space.kept.launched == 2 && rows(&s, c).contains("tanks are full"), "{}", rows(&s, c));
    // a damaged file: no more than fits, and nothing that is no number
    s.space.kept.fuel = [("chemical".to_string(), 1e9), ("fusion".into(), f64::NAN), ("steam".into(), 5.0)].into();
    let mut k = s.space.kept.clone();
    k.check(&s.world);
    assert_eq!(k.fuel, [("chemical".to_string(), 80_000.0)].into());
}

/// The developer, 2026-12-24: Mars's reward. A methane rocket takes sixteen stacks and no canister; it lands empty on a pad that has room for all of it.
#[test]
fn a_methane_rocket_carries_sixteen_stacks_and_lands_empty() {
    let (mut s, l, b) = pad(&[]);
    let i = s.moon(0) as u16;
    s.want_body(i as usize);
    for _ in 0..200 {
        s.tick();
        if s.world.loaded(i as usize) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let site = s.landing_site(i as usize);
    let there = s.free_ground(i as usize, site).expect("ground on Luna");
    let far = Block { pos: there.pos + glam::IVec3::Z * 4, ..there };
    put(&mut s, far, "landing pad");
    let mut load = vec![("supply pod", 1), ("methane rocket", 1)];
    load.extend([("steel plate", 7); 16]);
    let count = |s: &Server, b: Block, n: &str| s.chests.get(&key(b)).map_or(0, |v| v.iter().flatten().filter(|x| x.item == ITEMS.named(n).unwrap()).map(|x| x.n).sum::<u16>());
    let ledger = |s: &Server| s.item_made.get(&ITEMS.named("steel plate").unwrap()).copied().unwrap_or(0);
    // a pad with one thing on it is no room for so much
    fill(&mut s, b, &load);
    fill(&mut s, far, &[("coal", 1)]);
    s.space.hand.insert(key(b));
    secs(&mut s, 13);
    assert!(s.space.kept.flights.is_empty(), "it waits for a clear pad");
    s.chests.remove(&key(far));
    let had = ledger(&s);
    secs(&mut s, 13);
    assert_eq!(s.space.kept.flights.len(), 1, "{:?}", rows(&s, b));
    assert!(s.chests.get(&key(b)).is_none_or(|v| v.iter().all(Option::is_none)), "all of it left");
    let t = s.world.time;
    s.space.kept.flights[0].lands = t;
    secs(&mut s, 2);
    assert_eq!((count(&s, far, "steel plate"), count(&s, far, "supply pod"), count(&s, far, "empty methane rocket"), count(&s, far, "methane rocket")), (112, 1, 1, 0));
    assert_eq!(ledger(&s), had, "none made or lost on the way");
    // empties are cargo like any other: a carrier rocket that brings some comes back itself, and takes the pad that is no use to a methane rocket
    let part = Block { pos: far.pos + glam::IVec3::X * 4, ..far };
    put(&mut s, part, "landing pad");
    fill(&mut s, far, &[]);
    fill(&mut s, part, &[("coal", 1)]);
    let fly = |s: &mut Server| {
        s.space.hand.insert(key(b));
        secs(s, 13);
        let t = s.world.time;
        s.space.kept.flights.iter_mut().for_each(|f| f.lands = t);
        let n = s.space.kept.flights.len();
        secs(s, 2);
        n
    };
    let empties = [("supply pod", 1), ("carrier rocket", 1), ("propellant canister", 16), ("propellant canister", 8), ("empty methane rocket", 1), ("empty methane rocket", 1)];
    fill(&mut s, b, &empties);
    assert_eq!(fly(&mut s), 1, "{:?}", rows(&s, b));
    assert_eq!((count(&s, part, "empty methane rocket"), count(&s, part, "carrier rocket"), count(&s, far, "carrier rocket")), (2, 1, 0));
    // down with no pad left the hull that flew is lost, and nothing else
    fill(&mut s, b, &[("supply pod", 1), ("methane rocket", 1), ("empty methane rocket", 1), ("steel plate", 5)]);
    s.space.hand.insert(key(b));
    secs(&mut s, 13);
    assert_eq!(s.space.kept.flights.len(), 1, "{:?}", rows(&s, b));
    for p in [far, part] {
        put(&mut s, p, "air");
        s.chests.remove(&key(p));
    }
    let t = s.world.time;
    s.space.kept.flights[0].lands = t;
    secs(&mut s, 2);
    let pod = s.chests.iter().filter(|c| c.0 != &key(b)).flat_map(|c| c.1.iter().flatten()).filter(|x| x.item == ITEMS.named("empty methane rocket").unwrap()).map(|x| (x.n, x.payload)).collect::<Vec<_>>();
    assert_eq!(pod, [(1, 0)], "{:?}", s.space.kept.flights.len());
    drop(l);
}
