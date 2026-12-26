//! The flying robots ([draft], `crate::robots`): carrying, building, clearing, repair and their save.
use super::power::machines_at;
use super::*;
use crate::robots::{Plan, Want};
use engine::robots::ASKS;

fn n_of(s: &Server, b: Block, item: &str) -> u32 {
    let id = ITEMS.named(item).unwrap_or_else(|| BLOCKS.id(item));
    s.chests.get(&key(b)).into_iter().flatten().flatten().filter(|s| s.item == id).map(|s| s.n as u32).sum()
}

pub(super) fn put(s: &mut Server, b: Block, slot: usize, item: &str, n: u16) {
    let id = ITEMS.named(item).unwrap_or_else(|| BLOCKS.id(item));
    s.chests.entry(key(b)).or_insert_with(|| vec![None; items::CHEST_SLOTS])[slot] = Some(Stack::new(id, n));
}

/// A charged flywheel against a station, with the chests and blocks of `more` round it: their cells, the station's first.
pub(super) fn yard(s: &mut Server, l: &Link<ToServer, ToClient>, more: &[(i32, i32, i32, &str)]) -> Vec<Block> {
    let all: Vec<_> = [(1, 0, 0, "robot station"), (0, 0, 0, "electric flywheel")].into_iter().chain(more.iter().copied()).collect();
    let b = machines_at(s, l, &all);
    let edits: Vec<(Block, u16)> = b.iter().map(|b| (*b, s.world.block(*b))).collect();
    s.note_robots(&edits);
    b
}

/// Runs until `done`, at most `secs`: whether it came to it.
pub(super) fn until(s: &mut Server, secs: u32, done: impl Fn(&Server) -> bool) -> bool {
    (0..secs * TICK_HZ as u32).any(|_| {
        s.tick();
        done(s)
    })
}

/// One ingot in a request chest's top row asks for a stack: the robots bring it out of the supply chest and no more, leave the top row be,
/// and lie in their station again. A save on the way loses nothing.
#[test]
fn cargo_robots_bring_what_a_request_chest_asks_for() {
    let (mut s, l) = server_with(1);
    let b = yard(&mut s, &l[0], &[(12, 0, 0, "supply chest"), (12, 12, 0, "request chest")]);
    let (station, supply, request) = (b[0], b[2], b[3]);
    let full = ITEMS.stack(ITEMS.named("iron ingot").unwrap()) as u32;
    put(&mut s, station, 0, "cargo robot", 3);
    for k in 0..3 {
        put(&mut s, supply, k, "iron ingot", full as u16);
    }
    put(&mut s, request, 0, "iron ingot", 1);
    assert!(until(&mut s, 20, |s| s.bots.save(0).robots.iter().any(|r| !r.cargo().is_empty())), "{}", s.robots_line(""));
    let ingot = ITEMS.named("iron ingot").unwrap();
    assert_eq!(s.held_now().get(&ingot).copied(), Some(3 * full as i64 + 1), "on the way they are held");
    assert!(drain(&l[0]).iter().any(|m| matches!(m, ToClient::Robots { seen, .. } if !seen.is_empty())), "the clients are told");
    let save = s.snapshot().to_bytes();
    let mut back = Server::from_save(Save::from_bytes(&save).unwrap(), channel().1);
    for s in [&mut s, &mut back] {
        assert!(until(s, 120, |s| n_of(s, station, "cargo robot") == 3 && n_of(s, request, "iron ingot") == full + 1), "{} {}", s.robots_line(""), n_of(s, request, "iron ingot"));
        wait(s, 3.0);
        assert_eq!((n_of(s, supply, "iron ingot"), n_of(s, request, "iron ingot")), (2 * full, full + 1), "no more than asked");
        assert_eq!(s.chests[&key(request)][0].map(|s| s.n), Some(1), "the top row is left alone");
        assert_eq!(s.chests[&key(request)][1..ASKS].iter().flatten().count(), 0);
    }
}

/// The windows of the station and the robot chests say what they lack; the client is told as it opens one, and again only when that changes.
#[test]
fn a_station_and_its_chests_say_what_they_lack() {
    let (mut s, l) = server_with(1);
    let b = yard(&mut s, &l[0], &[(12, 0, 0, "supply chest"), (12, 12, 0, "request chest"), (2, 0, 0, "chest")]);
    let (station, supply, request, plain) = (b[0], b[2], b[3], b[4]);
    wait(&mut s, 2.0);
    assert!(s.doing(station).starts_with("Needs robots"), "{}", s.doing(station));
    put(&mut s, station, 0, "cargo robot", 3);
    assert!(s.doing(station).starts_with("3 robots at home, charged ") && s.doing(station).ends_with("%, 2 robot chests in reach"), "{}", s.doing(station));
    assert_eq!(s.doing(supply), "Served by 3 robots");
    assert!(s.doing(request).contains("top row"), "{}", s.doing(request));
    put(&mut s, request, 0, "iron ingot", 1);
    assert_eq!((s.doing(request).as_str(), s.doing(plain).as_str()), ("Served by 3 robots", ""));
    s.world.set_block(station, AIR);
    s.note_robots(&[(station, AIR)]);
    assert_eq!(s.doing(supply), "Needs a robot station within 32 blocks");
    // over the wire
    let told = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Doing { at, line, .. } = m { Some((at, line)) } else { None }).collect::<Vec<_>>();
    s.clients[0].phys.pos = s.world.block_centre(supply);
    l[0].send(ToServer::Use(supply));
    s.tick();
    assert_eq!(told(&l[0]), [(supply, "Needs a robot station within 32 blocks".to_string())]);
    s.clients[0].phys.pos = s.world.block_centre(supply);
    (0..2 * TICK_HZ as u32).for_each(|_| s.tick());
    assert_eq!(told(&l[0]), [], "not again while nothing changes");
    s.world.set_block(station, BLOCKS.id("robot station"));
    s.note_robots(&[(station, BLOCKS.id("robot station"))]);
    (0..2 * TICK_HZ as u32).for_each(|_| s.tick());
    // (its robots were laid down with the station)
    assert!(matches!(&told(&l[0])[..], [(at, t)] if *at == supply && t.starts_with("Needs robots")));
    put(&mut s, station, 0, "cargo robot", 3);
    (0..2 * TICK_HZ as u32).for_each(|_| s.tick());
    assert_eq!(told(&l[0]), [(supply, "Served by 3 robots".to_string())]);
}

/// A robot whose nearest station is full goes home to the next one with room, also when that filled up while it flew: none ends on the ground.
#[test]
fn a_robot_goes_home_to_a_station_with_room() {
    let (mut s, l) = server_with(1);
    let b = yard(&mut s, &l[0], &[(12, 0, 0, "supply chest"), (12, 12, 0, "request chest"), (12, 14, 0, "robot station")]);
    let (station, supply, request, full) = (b[0], b[2], b[3], b[4]);
    put(&mut s, station, 0, "cargo robot", 2);
    (0..items::CHEST_SLOTS).for_each(|k| put(&mut s, full, k, "stone", 64));
    put(&mut s, supply, 0, "iron ingot", 16);
    put(&mut s, request, 0, "iron ingot", 1);
    let home = |s: &Server| n_of(s, station, "cargo robot") == 2 && n_of(s, request, "iron ingot") == 17;
    assert!(until(&mut s, 60, home) && s.world.rigid.list.is_empty(), "{} {}", s.robots_line(""), s.world.rigid.list.len());
    // (it had room as they set off, and none as they came)
    put(&mut s, supply, 0, "iron ingot", 16);
    s.chests.get_mut(&key(request)).unwrap()[ASKS..].fill(None);
    s.chests.insert(key(full), vec![None; items::CHEST_SLOTS]);
    let homing = |s: &Server| s.bots.save(0).robots.iter().any(|r| r.cargo().is_empty()) && n_of(s, request, "iron ingot") == 17;
    assert!(until(&mut s, 60, homing), "{}", s.robots_line(""));
    (0..items::CHEST_SLOTS).for_each(|k| put(&mut s, full, k, "stone", 64));
    assert!(until(&mut s, 60, home) && s.world.rigid.list.is_empty(), "{} {}", s.robots_line(""), s.world.rigid.list.len());
}

/// Of two request chests that never have enough of one thing, each used up as it comes, neither gets it all.
#[test]
fn request_chests_share_what_is_short() {
    let (mut s, l) = server_with(1);
    let b = yard(&mut s, &l[0], &[(8, 0, 0, "supply chest"), (8, 6, 0, "request chest"), (10, 6, 0, "request chest")]);
    put(&mut s, b[0], 0, "cargo robot", 10);
    put(&mut s, b[3], 0, "iron ingot", 1);
    put(&mut s, b[4], 0, "iron ingot", 1);
    let mut got = [0, 0];
    for _ in 0..40 {
        put(&mut s, b[2], 0, "iron ingot", 8);
        wait(&mut s, 1.0);
        for (k, g) in got.iter_mut().enumerate() {
            let c = &mut s.chests.get_mut(&key(b[3 + k])).unwrap()[ASKS..];
            *g += c.iter().flatten().map(|s| s.n as u32).sum::<u32>();
            c.fill(None);
        }
    }
    assert!(got.iter().all(|g| *g * 4 >= got[0] + got[1]), "{got:?}");
}

/// Without power no robot leaves.
#[test]
fn a_station_without_power_sends_nothing() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(1, 0, 0, "robot station"), (6, 0, 0, "supply chest"), (6, 6, 0, "request chest")]);
    let edits: Vec<(Block, u16)> = b.iter().map(|b| (*b, s.world.block(*b))).collect();
    s.note_robots(&edits);
    put(&mut s, b[0], 0, "cargo robot", 1);
    put(&mut s, b[1], 0, "iron ingot", 8);
    put(&mut s, b[2], 0, "iron ingot", 1);
    wait(&mut s, 5.0);
    assert_eq!((n_of(&s, b[0], "cargo robot"), n_of(&s, b[1], "iron ingot")), (1, 8));
}

/// A wall laid out is built out of the supply chest, block for block; marked to go, it ends in the storage chest; a loss nobody
/// caused is built again, a block a player takes is not.
#[test]
fn builder_robots_build_clear_and_repair() {
    let (mut s, l) = server_with(1);
    let b = yard(&mut s, &l[0], &[(8, 0, 0, "supply chest"), (8, 4, 0, "storage chest")]);
    let (station, supply, storage) = (b[0], b[2], b[3]);
    put(&mut s, station, 0, "builder robot", 2);
    put(&mut s, supply, 0, "planks", 20);
    let at = Block { pos: b[2].pos + glam::IVec3::new(4, 0, -1), ..b[2] };
    let planks = BLOCKS.id("planks");
    let cells: Vec<_> = (0..12).map(|k| ([0, k % 4, k / 4], Want { block: planks, choice: None })).collect();
    s.bots.drawn_as(7, Plan { cells, look: 0 });
    let said = s.lay_out(at, 7, 0);
    assert!(said.starts_with("Laid out: 12"), "{said}");
    let wall = |k: i32| Block { pos: at.pos + glam::IVec3::new(0, k % 4, 1 + k / 4), ..at };
    let built = |s: &Server| (0..12).filter(|k| s.world.block(wall(*k)) == planks).count();
    assert!(until(&mut s, 120, |s| built(s) == 12), "{} built, {}", built(&s), s.robots_line(""));
    assert!(until(&mut s, 60, |s| n_of(s, station, "builder robot") == 2), "home again: {}", s.robots_line(""));
    assert_eq!(n_of(&s, supply, "planks") + n_of(&s, storage, "planks"), 8);
    // a loss by nobody's hand
    s.world.set_block(wall(5), AIR);
    s.events.push(Event::Edit { at: wall(5), was: planks, now: AIR, by: None });
    s.tick();
    assert!(until(&mut s, 60, |s| built(s) == 12), "repaired: {}", s.robots_line(""));
    assert!(until(&mut s, 60, |s| n_of(s, station, "builder robot") == 2));
    // cleared away again
    let said = s.lay_clear(at, wall(0).pos, wall(11).pos);
    assert!(said.starts_with("To be taken away: 12"), "{said}");
    assert!(until(&mut s, 120, |s| built(s) == 0 && n_of(s, station, "builder robot") == 2), "{} left, {}", built(&s), s.robots_line(""));
    assert_eq!(n_of(&s, supply, "planks") + n_of(&s, storage, "planks"), 19, "all but the one lost");
    wait(&mut s, 3.0);
    assert_eq!(built(&s), 0, "what the robots took is no loss");
}

/// A station whose robots can't build all that is laid out says why, in its window, looked at and in the factory overview: no builder robot, then so many
/// of the block the chests are shortest of, before they run out; nothing once it is there. Another network with neither says it of itself.
#[test]
fn a_station_says_what_its_builders_lack() {
    use crate::factory::Does::{self, Waits, Works};
    use engine::factory::Why;
    let (mut s, l) = server_with(1);
    let on = [(8, 0, 0, "supply chest"), (8, 4, 0, "storage chest"), (5, 0, 0, "robot station"), (5, 1, 0, "electric flywheel"), (150, 0, 0, "robot station"), (150, 1, 0, "electric flywheel")];
    let b = yard(&mut s, &l[0], &on);
    let (far, supply, station, other) = (b[0], b[2], b[4], b[6]);
    let at = Block { pos: supply.pos + glam::IVec3::new(4, 0, -1), ..supply };
    let block = |n: &str| Want { block: BLOCKS.id(n), choice: None };
    let cells: Vec<_> = (0..12).map(|k| ([0, k % 4, k / 4], block(if k < 5 { "glass" } else { "planks" }))).collect();
    s.bots.drawn_as(7, Plan { cells, look: 0 });
    put(&mut s, far, 0, "cargo robot", 1);
    put(&mut s, supply, 0, "glass", 3);
    assert!(s.lay_out(at, 7, 0).starts_with("Laid out: 12"));
    s.bots.plan(key(Block { pos: other.pos + glam::IVec3::new(2, 0, 0), ..other }), block("glass"));
    wait(&mut s, 2.0);
    let waits = |s: &Server, at: Block, what: &str| s.does(at) == Some(Waits(Why::NoInput, item_named(what)));
    assert!(waits(&s, station, "builder robot") && waits(&s, other, "builder robot"), "{:?} {:?}", s.does(station), s.does(other));
    assert!(s.doing(station).starts_with("Needs builder robots"), "{}", s.doing(station));
    let fine = |d: Option<Does>| matches!(d, None | Some(Works));
    assert!(fine(s.does(far)), "the nearest alone: {:?}", s.does(far));
    put(&mut s, far, 1, "builder robot", 2);
    wait(&mut s, 1.0);
    // (told at once, the panes there are not yet used; steady while the robots are at it)
    assert_eq!(s.doing(station), "Needs 7 more planks in its chests");
    for _ in 0..200 {
        s.tick();
        assert!(waits(&s, station, "planks") && waits(&s, other, "builder robot"), "{:?} {:?}", s.does(station), s.does(other));
    }
    put(&mut s, supply, 1, "planks", 7);
    wait(&mut s, 1.0);
    assert_eq!(s.doing(station), "Needs 2 more glass in its chests");
    put(&mut s, supply, 2, "glass", 2);
    wait(&mut s, 1.0);
    assert!(fine(s.does(station)) && !s.doing(station).starts_with("Needs"), "{}", s.doing(station));
    assert!(until(&mut s, 120, |s| s.bots.plans.len() == 1), "all but the other's built");
    // (more than one count takes, and what is missing named the same all along)
    for k in 0..3000 {
        s.bots.plan(key(Block { pos: at.pos + glam::IVec3::new(k % 15, k / 15 % 14, 5 + k / 210), ..at }), block(if k % 3 == 0 { "glass" } else { "planks" }));
    }
    wait(&mut s, 3.0);
    // (what stands in the way of some, or is out of reach, is not counted)
    let p = |b: Block| s.world.block_centre(b);
    let open = |k: &PileKey| s.world.block(unkey(*k)) == AIR && [far, station].iter().any(|st| p(*st).distance(p(unkey(*k))) <= engine::robots::REACH_M);
    let n = s.bots.plans.iter().filter(|(k, w)| w.block == BLOCKS.id("planks") && open(k)).count() as u32;
    assert!(n > 1500 && n_of(&s, supply, "planks") + n_of(&s, b[3], "planks") == 0, "{n}");
    assert_eq!(s.doing(station), format!("Needs {n} more planks in its chests"));
    for _ in 0..100 {
        s.tick();
        assert!(waits(&s, station, "planks"), "{:?}", s.does(station));
    }
}

/// With just enough in the chests nothing is ever called short while the robots build a plan that takes several counts; conveyors that are only turned
/// give back what they take; and a station taken away takes its word with it.
#[test]
fn just_enough_is_never_short() {
    let (mut s, l) = server_with(1);
    let b = yard(&mut s, &l[0], &[(8, 0, 0, "supply chest"), (8, 2, 0, "supply chest"), (8, 4, 0, "supply chest"), (8, 6, 0, "supply chest"), (8, 8, 0, "storage chest")]);
    let (station, stack) = (b[0], ITEMS.stack(item_named("planks")));
    put(&mut s, station, 0, "builder robot", 20);
    let slots = engine::items::CHEST_SLOTS;
    for k in 0..4 * slots {
        put(&mut s, b[2 + k / slots], k % slots, "planks", stack);
    }
    let want = |n: &str| Want { block: BLOCKS.id(n), choice: None };
    let cell = |k: i32| Block { pos: station.pos + glam::IVec3::new(k % 20 - 5, k / 20 % 20 - 5, 4 + k / 400), ..station };
    let n = (4 * slots as i32 * stack as i32).min(4500);
    assert!(n > 2 * 2048, "{n}: more than two counts");
    for k in 0..n {
        assert_eq!(s.world.block(cell(k)), AIR);
        s.bots.plan(key(cell(k)), want("planks"));
    }
    // (what is over goes: just enough is left)
    let mut over = 4 * slots as i32 * stack as i32 - n;
    for c in &b[2..6] {
        for slot in s.chests.get_mut(&key(*c)).unwrap() {
            let have = slot.map_or(0, |s| s.n as i32);
            let less = have.min(over);
            over -= less;
            *slot = slot.filter(|_| have > less).map(|s| Stack { n: (have - less) as u16, ..s });
        }
    }
    let was = s.bots.plans.len();
    for t in 0..600 {
        s.bots.fill_store(key(station));
        s.tick();
        assert!(s.bots.lack(key(station)).is_none(), "tick {t}: {:?}", s.bots.lack(key(station)));
    }
    assert!(s.bots.plans.len() < was - 100, "they build meanwhile: {} of {was}", s.bots.plans.len());
    let all: Vec<PileKey> = s.bots.plans.keys().copied().collect();
    all.into_iter().for_each(|k| s.bots.unplan(k));
    let turned = |k: i32| Block { pos: station.pos + glam::IVec3::new(k - 5, -8, 1), ..station };
    let (id, other) = (BLOCKS.id("conveyor"), engine::robots::turned(BLOCKS.id("conveyor"), 1));
    assert_ne!(id, other);
    for k in 0..20 {
        s.world.set_block(turned(k), id);
        s.bots.plan(key(turned(k)), Want { block: engine::robots::planned(other), choice: None });
        s.bots.marks.over.insert(key(turned(k)));
    }
    wait(&mut s, 1.0);
    assert_eq!(s.bots.lack(key(station)), None);
    s.bots.plan(key(cell(4499)), want("glass"));
    wait(&mut s, 1.0);
    assert!(s.bots.lack(key(station)).is_some());
    s.world.set_block(station, AIR);
    s.note_robots(&[(station, AIR)]);
    assert!(s.bots.lack(key(station)).is_none());
}

fn item_named(n: &str) -> u16 {
    ITEMS.named(n).unwrap_or_else(|| BLOCKS.id(n))
}

/// A glass roof holed by a slow meteorite's pit, and by a faster one's crater, is closed again.
#[test]
fn builder_robots_close_a_roof_a_meteorite_holed() {
    for (size, speed) in [(1.0, 30.0), (0.2, 1000.0)] {
        let (mut s, l) = server_with(1);
        let b = yard(&mut s, &l[0], &[(5, 0, 0, "supply chest"), (5, 4, 0, "storage chest")]);
        put(&mut s, b[0], 0, "builder robot", 2);
        put(&mut s, b[2], 0, "glass", 64);
        put(&mut s, b[2], 1, "glass", 64);
        let glass = BLOCKS.id("glass");
        // (low over the ground: a crater takes what stands on it, not what hangs high over it)
        let mid = Block { pos: b[2].pos + glam::IVec3::new(15, 0, 0), ..b[2] };
        let body = &s.world.bodies[0];
        let low = s.world.air_over_ground(0, (s.world.block_centre(mid) - body.centre).normalize()).pos.z + 3;
        let roof: Vec<Block> = (0..49).map(|k| Block { pos: glam::IVec3::new(mid.pos.x + k % 7 - 3, mid.pos.y + k / 7 - 3, low), ..mid }).collect();
        roof.iter().for_each(|c| s.world.set_block(*c, glass));
        let whole = |s: &Server| roof.iter().filter(|c| s.world.block(**c) == glass).count();
        assert_eq!(whole(&s), 49);
        let (hit, p) = (roof[24], s.world.block_centre(roof[24]));
        let up = phys::up(&s.world, p);
        let over = Block { pos: hit.pos + glam::IVec3::Z, ..hit };
        s.meteor_contact(hit, over, engine::impact::Meteoroid { p: p + up, v: -up * speed, size }, None, None, &mut Vec::new());
        // (a crater forms in the next ticks)
        let mut least = whole(&s);
        (0..20).for_each(|_| {
            s.tick();
            least = least.min(whole(&s));
        });
        assert!((1..49).contains(&least), "{speed} m/s: {least} of 49 left");
        assert!(until(&mut s, 120, |s| whole(s) == 49), "{speed} m/s: {} of 49, {least} at the least, {}", whole(&s), s.robots_line(""));
        println!("{size} m at {speed} m/s left {least} of 49 panes, all whole again");
    }
}

/// What a few hundred robots in the air cost the server a tick (`cargo test -p server --lib robots_cost -- --ignored --nocapture`).
#[test]
#[ignore]
fn robots_cost() {
    for n in [0, 100, 400] {
        let (mut s, l) = server_with(1);
        let mut more: Vec<(i32, i32, i32, &str)> = Vec::new();
        more.extend((0..4).map(|k| (2, k, 0, "robot station")));
        more.extend((0..20).flat_map(|k| [(24, k, 0, "supply chest"), (-20, k, 0, "request chest")]));
        let b = yard(&mut s, &l[0], &more);
        let kinds = ["iron ingot", "copper ingot", "tin ingot", "planks", "stone"];
        for (k, c) in b[6..].chunks(2).enumerate() {
            for j in 0..18 {
                put(&mut s, c[0], j, kinds[k % 5], 60);
            }
            for j in 0..5 {
                put(&mut s, c[1], j, kinds[(k + j) % 5], 9);
            }
        }
        for st in [b[0], b[2], b[3], b[4], b[5]] {
            for j in 0..18 {
                if n > 0 && j < n / 100 {
                    put(&mut s, st, j, "cargo robot", 20);
                }
            }
            s.bots.fill_store(key(st));
        }
        wait(&mut s, 6.0);
        let (mut spent, mut most, mut air) = (0.0f64, 0.0f64, 0);
        for _ in 0..400 {
            for st in [b[0], b[2], b[3], b[4], b[5]] {
                s.bots.fill_store(key(st));
            }
            let t = std::time::Instant::now();
            let mut changed = Vec::new();
            s.robots(&mut changed);
            s.tell_robots();
            let ms = t.elapsed().as_secs_f64() * 1e3;
            (spent, most, air) = (spent + ms, most.max(ms), air.max(s.bots.stacks().filter(|s| s.item == ITEMS.named("cargo robot").unwrap()).count()));
            s.tick();
            drain(&l[0]);
        }
        println!("{n} robots, {air} in the air at most: {:.4} ms a tick, the longest {most:.3} ms", spent / 400.0);
    }
}

/// With its own station full a robot comes down beside it, not off to a network out of its reach.
#[test]
fn a_robot_stays_with_its_own_network() {
    let (mut s, l) = server_with(1);
    let b = yard(&mut s, &l[0], &[(12, 0, 0, "supply chest"), (12, 12, 0, "request chest"), (150, 0, 0, "robot station")]);
    let (station, far) = (b[0], b[4]);
    put(&mut s, station, 0, "cargo robot", 1);
    put(&mut s, b[2], 0, "iron ingot", 16);
    put(&mut s, b[3], 0, "iron ingot", 1);
    assert!(until(&mut s, 60, |s| n_of(s, station, "cargo robot") == 0), "it set off");
    (0..items::CHEST_SLOTS).for_each(|k| put(&mut s, station, k, "stone", 64));
    assert!(until(&mut s, 60, |s| !s.world.rigid.list.is_empty()), "{}", s.robots_line(""));
    assert_eq!(n_of(&s, far, "cargo robot"), 0);
}

/// What a late game's thousand cost (the developer, 2026-12-23: "a 1000 robots going around"): 60 stations and 400 chests in one network,
/// four players, every request chest emptied as it fills. The server a tick, and what one client is sent a second
/// (`cargo test -p server --lib a_thousand_robots_cost -- --ignored --nocapture`).
#[test]
#[ignore]
fn a_thousand_robots_cost() {
    let (mut s, l) = server_with(4);
    let mut more: Vec<(i32, i32, i32, &str)> = Vec::new();
    more.extend((0..60).map(|k| (-20 + k % 10 * 4, 4 + k / 10 * 8, 0, "robot station")));
    more.extend((0..200).flat_map(|k| [(24 + k % 10 * 2, k / 10 * 2, 0, "supply chest"), (-26 - k % 10 * 2, k / 10 * 2, 0, "request chest")]));
    let b = yard(&mut s, &l[0], &more);
    let kinds = ["iron ingot", "copper ingot", "tin ingot", "planks", "stone"];
    let (stations, chests) = b[2..].split_at(60);
    for st in stations {
        put(&mut s, *st, 0, "cargo robot", 20);
    }
    let (mut spent, mut worst, mut air, mut sent, mut flights) = (Vec::new(), 0.0f64, 0, 0, 0);
    for t in 0..1200 {
        for st in stations {
            s.bots.fill_store(key(*st));
        }
        if t % 20 == 0 {
            for (k, c) in chests.chunks(2).enumerate() {
                for j in 0..18 {
                    put(&mut s, c[0], j, kinds[k % 5], 60);
                    if j < 5 {
                        put(&mut s, c[1], j, kinds[(k + j) % 5], 9);
                    } else if let Some(slots) = s.chests.get_mut(&key(c[1])).filter(|_| j >= robots::ASKS) {
                        slots[j] = None;
                    }
                }
            }
        }
        l.iter().for_each(|l| drop(drain(l)));
        let at = std::time::Instant::now();
        let mut changed = Vec::new();
        s.robots(&mut changed);
        s.tell_robots();
        let ms = at.elapsed().as_secs_f64() * 1e3;
        let told = drain(&l[1]);
        s.tick();
        if t >= 600 {
            (worst, air) = (worst.max(ms), air.max(s.bots.flying()));
            spent.push(ms);
            for m in told.iter().filter(|m| matches!(m, ToClient::Robots { .. })) {
                sent += postcard::to_stdvec(m).unwrap().len();
                if let ToClient::Robots { seen, .. } = m {
                    flights += seen.len();
                }
            }
        }
    }
    let secs = spent.len() as f64 / TICK_HZ;
    spent.sort_by(f64::total_cmp);
    println!("{air} in the air: {:.3} ms a tick, p95 {:.3}, the longest {worst:.3}; a client is told of {:.0} flights and {:.1} KB a second", spent.iter().sum::<f64>() / spent.len() as f64, spent[spent.len() * 95 / 100], flights as f64 / secs, sent as f64 / secs / 1e3);
}

/// What a big blueprint with nothing to build it from costs at the ticks that count it (`cargo test -p server --lib laid_out_cost -- --ignored --nocapture`).
#[test]
#[ignore]
fn laid_out_cost() {
    let (mut s, l) = server_with(1);
    let on: Vec<_> = (0..20).map(|k| (3 + k % 5 * 2, k / 5 * 2, 0, "robot station")).collect();
    let b = yard(&mut s, &l[0], &on);
    put(&mut s, b[0], 0, "builder robot", 20);
    for k in 0..100_000 {
        s.bots.plan(key(Block { pos: b[0].pos + glam::IVec3::new(k % 50 - 25, k / 50 % 50 - 25, 3 + k / 2500), ..b[0] }), Want { block: BLOCKS.id("planks"), choice: None });
    }
    s.tick();
    let mut ms: Vec<f64> = (0..400)
        .map(|_| {
            s.tick += 1;
            let t = std::time::Instant::now();
            s.robots(&mut Vec::new());
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    println!("100,000 blocks laid out, 21 stations: {:.3} ms a tick, the longest {:.3}", ms.iter().sum::<f64>() / 400.0, ms[399]);
}
