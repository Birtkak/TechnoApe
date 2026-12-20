use super::*;
use engine::net::local;
use std::sync::mpsc::channel;

mod looks;
mod spectator;
mod bodies;
mod melts;
mod fire;
mod farm;
mod devtools;
mod power;
mod lightning;
mod radiation;
mod machines;
mod instruments;
mod oil;
mod cooling;
mod wind;
mod leaves;
mod building;
mod saves;
mod crowd;
mod pipe_liquids;

fn server_with(n: usize) -> (Server, Vec<Link<ToServer, ToClient>>) {
    server_of(n, engine::world::GENERATION)
}

/// `server_with` on a world of generation `gen`: a test whose numbers were taken from generation 0's sky, air or
/// ground names it (`World::new` makes the newest since 2026-12-05).
fn server_of(n: usize, gen: u8) -> (Server, Vec<Link<ToServer, ToClient>>) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(256, 32, 1, None, None, 0.0, gen), 1, rx);
    let links = (0..n)
        .map(|_| {
            let (c, sv) = local();
            tx.send(sv).unwrap();
            c
        })
        .collect();
    s.tick();
    (s, links)
}

/// Each item and how many of it the slots hold, by id (an ape's grid cells not counted, as `items::count`).
fn held(slots: &[Slot]) -> Vec<(u16, u32)> {
    let mut ids: Vec<u16> = slots.iter().take(items::APE_SLOTS).flatten().map(|s| s.item).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter().map(|m| (m, items::count(slots, m))).collect()
}

/// What every `Inventory` among `got` held (`held`).
fn invs(got: &[ToClient]) -> Vec<Vec<(u16, u32)>> {
    got.iter().filter_map(|m| if let ToClient::Inventory { slots, .. } = m { Some(held(slots)) } else { None }).collect()
}

fn drain(l: &Link<ToServer, ToClient>) -> Vec<ToClient> {
    let mut v = Vec::new();
    while let Recv::Msg(m) = l.try_recv() {
        v.push(m);
    }
    v
}

/// The events among `got`, in order (ADR 0149).
fn events(got: &[ToClient]) -> Vec<Event> {
    got.iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().collect()
}

/// A tick never waits on rayon's global pool: in a game's own server that pool is the client's, full of chunk
/// jobs and of every world build's cave walk (a sim's 50 bots' held the tick 100 to 600 ms). With every thread of
/// the pool held, a tick of a server with many players (the water pass went side by side from 8) and a flood
/// (the water's step from 2048 awake nodes) still ends.
#[test]
fn a_tick_does_not_wait_on_the_global_pool() {
    let (mut s, _links) = server_with(9);
    // and a flood: the water steps side by side from 2048 awake nodes
    flood(&mut s, 25);
    s.world.step_water();
    assert!(s.world.water.awake() > 2048, "{} awake", s.world.water.awake());
    let threads = rayon::current_num_threads();
    let gate = std::sync::Arc::new(std::sync::RwLock::new(()));
    let held = gate.write().unwrap();
    let (started_tx, started) = channel();
    for _ in 0..threads {
        let (gate, started_tx) = (gate.clone(), started_tx.clone());
        rayon::spawn(move || {
            started_tx.send(()).unwrap();
            drop(gate.read().unwrap());
        });
    }
    // every pool thread is in a task that waits on the gate
    for _ in 0..threads {
        started.recv().unwrap();
    }
    let (done_tx, done) = channel();
    let t = std::thread::spawn(move || {
        s.tick();
        done_tx.send(()).unwrap();
    });
    // generous: a tick here is about a millisecond; one that needs the pool never ends while it is held
    let ended = done.recv_timeout(std::time::Duration::from_secs(10)).is_ok();
    drop(held);
    t.join().unwrap();
    assert!(ended, "the tick waited on rayon's global pool");
}

/// The event list (ADR 0149): a dig is an event, with what was there and who dug, sent to every player
/// before the edit that shows it, far ones too; a death is told only within `PERCEIVE`.
#[test]
fn a_dig_is_an_event_for_every_player_before_its_edit_and_a_death_only_near() {
    let (mut s, links) = server_with(3);
    let (pole, over) = on_land(&s);
    let under = Block { pos: over.pos - glam::IVec3::Z, ..over };
    let b = &s.world.bodies[0];
    // high over the pole, in the air
    let far = b.centre + (pole - b.centre) * 2.0;
    for (l, p) in links.iter().zip([pole, pole + DVec3::X * 3.0, far]) {
        l.send(ToServer::Creative(true));
        l.send(ToServer::Move { pos: p.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    s.tick();
    links.iter().for_each(|l| drop(drain(l)));
    assert!(s.clients[2].phys.pos.distance(pole) > engine::events::PERCEIVE + 10.0);
    let was = s.world.block(under);
    assert_ne!(was, AIR);
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(under), material: AIR, put: None });
    s.tick();
    let dug = Event::Edit { at: under, was, now: AIR, by: Some(s.clients[0].player.id) };
    for (k, l) in links.iter().enumerate() {
        let got = drain(l);
        let edit = got.iter().position(|m| matches!(m, ToClient::Edits(v) if v.contains(&(under, AIR)))).expect("everyone is sent the edit");
        let told = got.iter().position(|m| matches!(m, ToClient::Events(v) if v.contains(&dug)));
        // (the review: an edit's and a fall's event go wherever their edit goes, far too, as before the list
        // every edit played for every client)
        assert!(told.is_some_and(|e| e < edit), "{k}: the event before its edit: {got:?}");
    }
    // the other kinds only within PERCEIVE: a death near the pole is not told high over it
    let id = s.clients[0].player.id;
    s.send_events(&[Event::Died { by: id }]);
    let told: Vec<bool> = links.iter().map(|l| !events(&drain(l)).is_empty()).collect();
    assert_eq!(told, vec![true, true, false]);
}

/// The review of the event list: a tick's events, more than one message holds, come in parts of at most
/// `EDITS_PART`, in order, every one of them.
#[test]
fn many_events_come_in_parts_in_order() {
    let (s, links) = server_with(1);
    let at = |k: i32| Block { body: 0, face: 0, pos: glam::IVec3::new(k % 256, (k / 256) % 256, 200) };
    let ev: Vec<Event> = (0..EDITS_PART as i32 + 5).map(|k| Event::Edit { at: at(k), was: AIR, now: 1, by: None }).collect();
    drain(&links[0]);
    s.send_events(&ev);
    let parts: Vec<Vec<Event>> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v) } else { None }).collect();
    assert!(parts.len() > 1 && parts.iter().all(|p| p.len() <= EDITS_PART), "{:?}", parts.iter().map(Vec::len).collect::<Vec<_>>());
    assert_eq!(parts.concat(), ev);
}

/// The review of the event list: a falling stack of three (the lowest moves first, each above it into the
/// cell the one under it left, `Falls::step`), through the protocol: every move is a `Fall` sent before its
/// edits, and the edit that brings its block to its cell comes after the edit that emptied the cell.
#[test]
fn a_falling_stack_is_a_fall_for_each_move_before_its_edits() {
    let (mut s, links) = server_with(2);
    let (pole, under) = on_land(&s);
    let shelf = Block { pos: under.pos + glam::IVec3::new(3, 0, 5), ..under };
    let at = |k: i32| Block { pos: shelf.pos + glam::IVec3::Z * k, ..shelf };
    let (stone, sand, gravel) = (BLOCKS.id("stone"), BLOCKS.id("sand"), BLOCKS.id("gravel"));
    s.world.set_block(shelf, stone);
    for (k, m) in [(1, sand), (2, sand), (3, gravel)] {
        s.world.set_block(at(k), m);
    }
    links[0].send(ToServer::Creative(true));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(&links[1]);
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(shelf), material: AIR, put: None });
    let mut got = Vec::new();
    for _ in 0..80 {
        s.tick();
        got.extend(drain(&links[1]));
    }
    let falls: Vec<(usize, Block, Block, u16)> = got.iter().enumerate().filter_map(|(i, m)| if let ToClient::Events(v) = m { Some((i, v.clone())) } else { None }).flat_map(|(i, v)| v.into_iter().filter_map(move |e| if let Event::Fall { from, to, block } = e { Some((i, from, to, block)) } else { None })).collect();
    assert!(falls.iter().any(|f| f.3 == gravel) && falls.iter().filter(|f| f.3 == sand).count() >= 2, "every block of the stack fell: {falls:?}");
    // in the first tick of the fall, the three move together: the stack's cells each emptied and filled
    let first: Vec<_> = falls.iter().filter(|f| f.0 == falls[0].0).collect();
    assert_eq!(first.iter().map(|f| (f.1, f.2, f.3)).collect::<Vec<_>>(), vec![(at(1), shelf, sand), (at(2), at(1), sand), (at(3), at(2), gravel)], "lowest first");
    for &(i, from, to, block) in &falls {
        // the edits after the event's message, up to the next events
        let edits: Vec<(Block, u16)> = got[i + 1..].iter().take_while(|m| !matches!(m, ToClient::Events(_))).filter_map(|m| if let ToClient::Edits(v) = m { Some(v.clone()) } else { None }).flatten().collect();
        let left = edits.iter().position(|e| *e == (from, AIR)).unwrap_or_else(|| panic!("{from:?} left: {edits:?}"));
        let came = edits.iter().position(|e| *e == (to, block)).unwrap_or_else(|| panic!("{to:?} came: {edits:?}"));
        assert_eq!(came, left + 1, "a move's two edits side by side: {from:?} -> {to:?}");
    }
}

/// The live air (W3): a server on a baked map runs it, sends each player the air where it stands every
/// `AIR_EVERY` ticks, and a save carries it on to the same weather as the server that kept running.
#[test]
fn a_player_is_sent_the_live_air_and_a_save_carries_it_on() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    for _ in 0..engine::net::AIR_EVERY * 3 {
        s.tick();
    }
    let airs: Vec<engine::weather::Here> = drain(&c).into_iter().filter_map(|m| if let ToClient::Air(h) = m { h } else { None }).collect();
    assert_eq!(airs.len(), 3, "one at ticks 0, 40 and 80");
    assert!((-40.0..50.0).contains(&airs[0].temp) && (0.0..=1.0).contains(&airs[0].cover), "{:?}", airs[0]);
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert!(save.air.is_some());
    let mut back = Server::from_save(save, channel().1);
    for _ in 0..200 {
        s.tick();
        back.tick();
    }
    let view = |s: &Server| s.weather.as_ref().map(|w| (w.view().t, w.view().hash));
    assert_eq!(view(&back), view(&s));
    assert_eq!(view(&s).unwrap().0, 10.0, "the step to 10 s handed over at tick 200 and shown at 220");
    // the air at the player's height over the sea in metres, not over the sea's layer number (ADR 0072):
    // the one sent at tick 320 against where the player stands then
    s.tick();
    let sent = drain(&c).into_iter().filter_map(|m| if let ToClient::Air(h) = m { h } else { None }).next_back().unwrap();
    let b = &s.world.bodies[0];
    let pos = s.clients[0].phys.pos;
    let want = s.weather.as_ref().unwrap().here((pos - b.centre).normalize(), b.over_sea(pos).unwrap());
    assert!((sent.temp - want.temp).abs() < 0.05, "sent {} C, the air {} m over the sea is {} C", sent.temp, b.over_sea(pos).unwrap(), want.temp);
}

/// No air off the planet (bug 2026-12-09_19-42-20, "there is no wind on the moon"): a player on Luna, which has no
/// air grid, is told there is none, so the wind it last had on Terra does not blow its flags and chimes there.
#[test]
fn a_player_on_an_airless_body_is_sent_no_air() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&c);
    let luna = &s.world.bodies[1];
    s.clients[0].phys.pos = luna.centre + glam::DVec3::X * (luna.radius + 3.0);
    assert_ne!(s.world.frame_at(s.clients[0].phys.pos), 0);
    for _ in 0..engine::net::AIR_EVERY {
        s.tick();
    }
    let airs: Vec<Option<engine::weather::Here>> = drain(&c).into_iter().filter_map(|m| if let ToClient::Air(h) = m { Some(h) } else { None }).collect();
    assert_eq!(airs, vec![None], "told once a round that there is no air");
}

/// The live rain feeds the rivers (W5, ADR 0059; in the water cycle the coarse land, ADR 0236 stage 3): the air hands
/// its runoff on, and the air's ledger plus the water's stays whole every tick.
#[test]
fn the_live_rain_feeds_the_rivers_and_both_ledgers_hold() {
    // (seed 5: on hill country seed 7's small planet has its reaches under 3 air cells, none rained on in 400 ticks;
    // generation 14's had them under 8, one handed a single unit. Seed 5's has them under 24 and they take 2,951)
    let mut s = Server::baked(1536, 32, 5, channel().1);
    for _ in 0..400 {
        s.tick();
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
    }
    // (in the water cycle, ADR 0236 stage 3, the runoff feeds the coarse land, not the reaches: stored water takes
    // from it only at a hand-over, `world::cycle_tests`)
    assert!(s.weather.as_ref().unwrap().land_state().is_some(), "the coarse land steps under the air");
}

/// A save mid-air-job carries on (W5): saved while an air job is out (and, under the water cycle, the coarse land's
/// runoff on its way), the loaded server lands that job when the running one does, and its water and air stay the same.
/// (Until ADR 0470 on a world of generation 13, whose reaches were fed rain; every generation played has the cycle.)
#[test]
fn a_save_mid_rain_carries_on_to_the_same_water() {
    let mut s = Server::baked_warp(1536, 32, 7, 0.0, engine::world::GENERATION, channel().1);
    while s.tick < 400 || s.tick % 200 != 10 {
        s.tick();
    }
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let state = |s: &Server| {
        let w = &s.world.water;
        (postcard::to_allocvec(&(w.all(), w.sea_extra, &w.reach_extra, &w.rain_held, w.rained, w.cycle_in, w.cycle_out)).unwrap(), s.weather.as_ref().map(|w| (w.view().hash, w.ledger())))
    };
    for t in 0..400 {
        s.tick();
        back.tick();
        if t >= 12 && state(&back) != state(&s) {
            let (a, b) = (state(&back), state(&s));
            let (wa, wb) = (&back.world.water, &s.world.water);
            panic!("{t} ticks after the save (tick {} / {}): water {} air {:?} / {:?}; rained {} / {}, extra {} / {}, sea {} / {}, stored {} / {}", back.tick, s.tick, a.0 == b.0, a.1, b.1, wa.rained, wb.rained, wa.reach_extra.values().sum::<i64>(), wb.reach_extra.values().sum::<i64>(), wa.sea_extra, wb.sea_extra, wa.stored(), wb.stored());
        }
    }
    assert!(s.world.water.cycle_out != 0 || s.world.water.cycle_in != 0 || s.weather.as_ref().is_some_and(|w| w.land_state().is_some()), "the cycle ran");
    assert_eq!((back.air_ledger(), back.water_ledger()), (Some(0), 0));
}

#[test]
fn edit_reaches_the_other_player_and_a_late_joiner() {
    let (mut s, links) = server_with(2);
    for l in &links {
        assert!(matches!(drain(l)[0], ToClient::Welcome { seed: 1, ref bodies, .. } if bodies[0].0 == 256));
    }
    // stand on the +z pole and toggle the block under the feet
    let (pole, under) = on_land(&s);
    let stone = BLOCKS.id("stone");
    let m = if s.world.block(under) == stone { AIR } else { stone };
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Creative(true));
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(under), material: m, put: None });
    s.tick();
    assert!(drain(&links[0]).contains(&ToClient::Done { seq: 1, ok: true }));
    assert_eq!(s.world.block(under), m);
    assert!(drain(&links[1]).contains(&ToClient::Edits(vec![(under, m)])));
    // a third player joining later gets the edit in the initial sync
    let (tx, rx) = channel();
    let mut s2 = Server { accept: rx, ..s };
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s2.tick();
    assert!(drain(&c).contains(&ToClient::Edits(vec![(under, m)])));
}

/// A spot on dry land away from the spawn (out of a new player's reach), 2 m over the middle of a column,
/// and the air cell on the ground under it (placing fills air only).
/// Animals (ADR 0083): a real one spawned by command reaches the player near it as a delta, goes when the
/// player leaves, is kept beside the save, and a recording from that save replays with it.
#[test]
fn animals_reach_the_player_near_them_and_keep_beside_the_save() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/spawn deer live".into()));
    links[0].send(ToServer::Chat("/spawn unicorn live".into()));
    for _ in 0..10 {
        s.tick();
    }
    let got = drain(&links[0]);
    let said: Vec<&String> = got.iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert!(said.iter().any(|t| t.starts_with("a deer")) && said.iter().any(|t| t.contains("no creature 'unicorn'")), "{said:?}");
    let kinds = got.iter().find_map(|m| if let ToClient::Kinds(k) = m { Some(k.clone()) } else { None }).expect("kinds on join");
    let seen: Vec<engine::net::Animal> = got.iter().filter_map(|m| if let ToClient::Animals { seen, .. } = m { Some(seen.clone()) } else { None }).flatten().collect();
    let deer = seen.iter().find(|a| kinds[a.kind as usize] == "deer" && (DVec3::from_array(a.pos) - pole).length() < 6.0).expect("the spawned deer is seen");
    // only deltas: a standing deer is not sent again every tick
    assert!(seen.iter().filter(|a| a.id == deer.id).count() < 10);
    // under /timewarp the herds' clock still counts ticks: their looks ahead and minds keep their pace
    let c0 = s.herds.clock;
    links[0].send(ToServer::Chat("/timewarp 100".into()));
    s.tick();
    s.tick();
    assert_eq!(s.herds.clock, c0 + 2);
    let far = s.world.bodies[0].centre - (pole - s.world.bodies[0].centre);
    links[0].send(ToServer::Move { pos: far.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    s.tick();
    assert!(drain(&links[0]).iter().any(|m| matches!(m, ToClient::Animals { gone, .. } if gone.contains(&deer.id))));
    // kept beside the save, and replayed from it
    let dir = std::env::temp_dir().join(format!("technoape-herds-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("w.sav");
    s.autosave = Some((path.clone(), u64::MAX));
    s.save_now();
    let (tx, rx) = channel();
    let mut back = Server::from_save(Save::read(&path).unwrap(), rx);
    back.read_herds(&path);
    assert_eq!(back.herds.to_bytes(), s.herds.to_bytes());
    assert!(back.herds.all().any(|a| a.id == deer.id));
    let rec = dir.join("w.rec");
    back.record(&rec).unwrap();
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello("a".into()));
    for _ in 0..60 {
        back.tick();
        drain(&c);
    }
    let r = replay(&rec, Some(60)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((r.diverged, r.checks), (None, 2));
    assert_eq!(r.server.herds.to_bytes(), back.herds.to_bytes());
}

fn on_land(s: &Server) -> (DVec3, Block) {
    let b = &s.world.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    let d = (10..400).map(|t| (b.spawn + DVec3::X * 0.02 * t as f64).normalize()).find(|d| b.height(*d) > sea + 1.0).unwrap();
    let k = s.world.block_at(b.centre + d * b.radius);
    let d = b.dir(k.face as usize, k.pos.x as f64 + 0.5, k.pos.y as f64 + 0.5);
    let h = b.height(d);
    (b.centre + d * (h + 2.0), s.world.block_at(b.centre + d * (h + 0.6)))
}

/// Sand on a shelf in the air, the shelf dug out from under it: it falls to the ground, and the other
/// player is told each move as two edits (ADR 0079).
#[test]
fn sand_dug_from_under_falls_and_every_player_sees_it() {
    let (mut s, links) = server_with(2);
    let (pole, under) = on_land(&s);
    let shelf = Block { pos: under.pos + glam::IVec3::new(3, 0, 5), ..under };
    let over = Block { pos: shelf.pos + glam::IVec3::Z, ..shelf };
    let (stone, sand) = (BLOCKS.id("stone"), BLOCKS.id("sand"));
    s.world.set_block(shelf, stone);
    s.world.set_block(over, sand);
    links[0].send(ToServer::Creative(true));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(&links[1]);
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(shelf), material: AIR, put: None });
    let mut got = Vec::new();
    for _ in 0..80 {
        s.tick();
        got.extend(drain(&links[1]));
    }
    assert_eq!(s.world.block(over), AIR, "it fell");
    // where it lies: the one edit that made sand (it may have slid down the slope it landed on)
    let lands: Vec<Block> = s.world.edits.iter().flat_map(|(k, c)| c.iter().map(move |(p, m)| (Block { body: k.body, face: k.face, pos: *p }, *m))).filter(|(b, m)| *m == sand && s.world.generated_block(*b) != sand).map(|(b, _)| b).collect();
    assert_eq!(lands.len(), 1, "one sand: {lands:?}");
    let rest = lands[0];
    assert!(rest.pos.z < shelf.pos.z && (rest.pos - shelf.pos).abs().max_element() < 8, "under the shelf: {rest:?}");
    assert!(BLOCKS.solid(s.world.block(Block { pos: rest.pos - glam::IVec3::Z, ..rest })), "on the ground");
    assert_eq!(s.falls.awake(), 0, "and asleep");
    let edits: Vec<(Block, u16)> = got.iter().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    assert!(edits.contains(&(over, AIR)) && edits.contains(&(rest, sand)), "{edits:?}");
    // the events (ADR 0149): the shelf's dig, then every move a fall, from the sand's cell to where it lies
    let ev = events(&got);
    assert_eq!(ev.first(), Some(&Event::Edit { at: shelf, was: stone, now: AIR, by: Some(s.clients[0].player.id) }), "{ev:?}");
    let falls: Vec<(Block, Block, u16)> = ev.iter().filter_map(|e| if let Event::Fall { from, to, block } = *e { Some((from, to, block)) } else { None }).collect();
    assert!(falls.first().is_some_and(|f| f.0 == over) && falls.last().is_some_and(|f| f.1 == rest) && falls.iter().all(|f| f.2 == sand), "{falls:?}");
    assert!(falls.windows(2).all(|w| w[0].1 == w[1].0), "one cell to the next: {falls:?}");
    assert_eq!(ev.len(), falls.len() + 1, "nothing else: {ev:?}");
}

#[test]
fn bad_edits_are_dropped() {
    let (mut s, links) = server_with(1);
    drain(&links[0]);
    let (pole, under) = on_land(&s);
    let before = s.world.block(under);
    let one = Shape::one(under);
    links[0].send(ToServer::Edit { seq: 1, shape: one, material: 0, put: None }); // player still at the origin: out of reach
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Edit { seq: 2, shape: one, material: 200, put: None }); // unknown material
    links[0].send(ToServer::Edit { seq: 3, shape: Shape { body: 9, ..one }, material: 0, put: None }); // no such body
    let far = Shape { max: one.min + glam::IVec3::new(0, 0, 40), ..one };
    links[0].send(ToServer::Edit { seq: 4, shape: far, material: 0, put: None }); // too long, and reaching the sky
    let wide = Shape { min: one.min - glam::IVec3::new(31, 31, 0), ..one };
    links[0].send(ToServer::Edit { seq: 5, shape: wide, material: 0, put: None }); // in size, but 22 m away at one corner
    links[0].send(ToServer::Edit { seq: 6, shape: one, material: BLOCKS.id("stone"), put: None }); // survival, nothing held
    s.tick();
    assert_eq!(s.world.block(under), before);
    assert_eq!(s.world.edit_count, 0);
    let got = drain(&links[0]);
    assert!(!got.iter().any(|m| matches!(m, ToClient::Edits(_))));
    for seq in 1..=6 {
        assert!(got.contains(&ToClient::Done { seq, ok: false }), "edit {seq} refused: {:?}", got.iter().filter(|m| matches!(m, ToClient::Done { .. })).collect::<Vec<_>>());
    }
}

#[test]
fn survival_digs_into_the_inventory_and_pays_for_what_it_places() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let ground = s.world.bodies[0].centre + DVec3::Z * s.world.bodies[0].height(DVec3::Z);
    let pole = ground + DVec3::Z;
    let deep = s.world.block_at(ground - DVec3::Z * 6.0); // below the dirt: stone
    let stone = BLOCKS.id("stone");
    assert_eq!(s.world.block(deep), stone);
    let brush = Shape { max: deep.pos + 1, ..Shape::one(deep) };
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    // held for the stone's time: dug into rubble (ADR 0093), and the rubble dug: bare hands take it, never the
    // stone itself (ADR 0034); stone is given instead
    let rubble = BLOCKS.id("stone rubble");
    for (seq, left) in [(1, rubble), (4, AIR)] {
        l.send(ToServer::Dig(Some(brush)));
        s.tick();
        let t = edit::dig_time(&s.world, &brush);
        wait(&mut s, t);
        l.send(ToServer::Edit { seq, shape: brush, material: AIR, put: None });
        s.tick();
        assert!(brush.cells().all(|b| s.world.block(b) == left));
    }
    assert_eq!((items::count(&s.clients[0].slots, stone), items::count(&s.clients[0].slots, rubble)), (0, 8));
    assert!(s.item_ledger().is_empty() && lying(&s).is_empty(), "into the slots, not a pile");
    s.clients[0].slots = items::ape();
    s.item_made.clear();
    l.send(ToServer::Chat("/give stone 8".into()));
    s.tick();
    let got = drain(l);
    assert!(invs(&got).contains(&vec![]), "sent on join");
    assert!(invs(&got).contains(&vec![(stone, 8)]));
    // eight dirt are not held, so none of them goes in; the eight stone are
    l.send(ToServer::Edit { seq: 2, shape: brush, material: BLOCKS.id("dirt"), put: None });
    l.send(ToServer::Edit { seq: 3, shape: brush, material: stone, put: None });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 2, ok: false }) && got.contains(&ToClient::Done { seq: 3, ok: true }));
    assert!(invs(&got).contains(&vec![]));
    assert!(brush.cells().all(|b| s.world.block(b) == stone));
    assert_eq!(s.world.edit_count, 8, "the world is as generated again, but the cells stay recorded");
}

/// ADR 0117: a torch goes onto a floor or beside a wall, never into the open air or into water; a survival
/// player pays one for it, and its wall dug it drops as one torch in a pile, the items' ledger exact.
#[test]
fn a_torch_needs_a_floor_or_a_wall_and_drops_when_it_goes() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let (torch, stone) = (BLOCKS.id("torch"), BLOCKS.id("stone"));
    let at = |di: i32, dl: i32| Block { pos: dirt.pos + glam::IVec3::new(di, 0, dl), ..dirt };
    // a column of air two over, a stone floor at its foot and a stone wall beside it higher up
    for dl in 0..=6 {
        for di in 1..=3 {
            s.world.set_block(at(di, dl), AIR);
        }
    }
    s.world.set_block(at(2, 0), stone);
    s.world.set_block(at(3, 3), stone);
    l.send(ToServer::Chat("/give torch 3".into()));
    s.tick();
    drain(l);
    let (floor, wall, open) = (at(2, 1), at(2, 3), at(2, 5));
    for (seq, b) in [(1, floor), (2, wall), (3, open)] {
        l.send(ToServer::Edit { seq, shape: Shape::one(b), material: torch, put: None });
    }
    s.tick();
    let got = drain(l);
    for (seq, ok) in [(1, true), (2, true), (3, false)] {
        assert!(got.contains(&ToClient::Done { seq, ok }), "{seq}: {ok}");
    }
    assert_eq!((s.world.block(floor), s.world.block(wall), s.world.block(open)), (torch, torch, AIR));
    assert_eq!(items::count(&s.clients[0].slots, torch), 1, "two paid for, the third kept");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the wall dug (creative, so it leaves no pile of its own): the torch on it drops as one torch
    l.send(ToServer::Creative(true));
    l.send(ToServer::Edit { seq: 4, shape: Shape::one(at(3, 3)), material: AIR, put: None });
    s.tick();
    let got = drain(l);
    assert_eq!(s.world.block(wall), AIR, "nothing holds it");
    assert_eq!(s.world.block(floor), torch, "the floor's stays");
    // the dig is the player's event, the torch's drop the world's (ADR 0149)
    let by = Some(s.clients[0].player.id);
    assert_eq!(events(&got), vec![Event::Edit { at: at(3, 3), was: stone, now: AIR, by }, Event::Edit { at: wall, was: torch, now: AIR, by: None }]);
    assert_eq!(loose_in(&got), vec![Stack::new(torch, 1)], "one torch lies");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A hanging lantern goes only under a solid block, never onto a floor; the block over it dug, it drops as one
/// lantern (it stayed in the air).
#[test]
fn a_hanging_lantern_hangs_from_a_roof_and_drops_when_it_goes() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let (lamp, stone) = (BLOCKS.id("hanging lantern"), BLOCKS.id("stone"));
    let at = |di: i32, dl: i32| Block { pos: dirt.pos + glam::IVec3::new(di, 0, dl), ..dirt };
    for dl in 0..=6 {
        for di in 1..=3 {
            s.world.set_block(at(di, dl), AIR);
        }
    }
    s.world.set_block(at(2, 0), stone);
    s.world.set_block(at(2, 5), stone);
    l.send(ToServer::Chat("/give hanging_lantern 2".into()));
    s.tick();
    drain(l);
    let (floor, roof) = (at(2, 1), at(2, 4));
    for (seq, b) in [(1, floor), (2, roof)] {
        l.send(ToServer::Edit { seq, shape: Shape::one(b), material: lamp, put: None });
    }
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: false }) && got.contains(&ToClient::Done { seq: 2, ok: true }), "on the floor refused, under the roof placed");
    assert_eq!((s.world.block(floor), s.world.block(roof)), (AIR, lamp));
    l.send(ToServer::Creative(true));
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(at(2, 5)), material: AIR, put: None });
    s.tick();
    let got = drain(l);
    assert_eq!(s.world.block(roof), AIR, "nothing holds it");
    assert_eq!(loose_in(&got), vec![Stack::new(lamp, 1)], "one lantern lies");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// ADR 0117 (review): a torch a falling block lands in, or that water covers, drops as one torch, the ledger
/// exact; a survival player's click takes one at once, as itself.
#[test]
fn a_torch_is_knocked_off_by_sand_and_water_and_taken_by_hand() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let (torch, stone, sand) = (BLOCKS.id("torch"), BLOCKS.id("stone"), BLOCKS.id("sand"));
    let at = |di: i32, dl: i32| Block { pos: dirt.pos + glam::IVec3::new(di, 0, dl), ..dirt };
    for dl in 0..=6 {
        for di in 1..=3 {
            s.world.set_block(at(di, dl), AIR);
        }
    }
    s.world.set_block(at(2, 0), stone);
    s.world.set_block(at(3, 0), stone);
    l.send(ToServer::Chat("/give torch 2".into()));
    s.tick();
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(at(2, 1)), material: torch, put: None });
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(at(3, 1)), material: torch, put: None });
    s.tick();
    assert_eq!((s.world.block(at(2, 1)), s.world.block(at(3, 1))), (torch, torch));
    // sand over the first falls into its cell: the torch is knocked off and lies as one
    s.world.set_block(at(2, 4), sand);
    s.falls.wake(&s.world, at(2, 4));
    for _ in 0..40 {
        s.tick();
    }
    assert_eq!(s.world.block(at(2, 1)), sand);
    let lying = |s: &Server| lying(s).iter().flatten().filter(|st| st.item == torch).map(|st| st.n as u32).sum::<u32>();
    assert_eq!(lying(&s), 1, "the knocked-off torch lies");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a survival click on the second takes it at once (no time held), as one torch
    drain(l);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(at(3, 1)), material: AIR, put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 3, ok: true }));
    assert_eq!(s.world.block(at(3, 1)), AIR);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a torch under the sea (put there, as a flood would) pops off within a second
    let b = &s.world.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    let d = (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    let wet = s.world.block_at(b.centre + d * (sea - 1.5));
    s.world.set_block(Block { pos: wet.pos - glam::IVec3::Z, ..wet }, stone);
    s.world.set_block(wet, torch);
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    assert_eq!(s.world.block(wet), AIR, "out of the water");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// ADR 0117 (review): taking a torch into the hand sends the roster at once, not at the next second.
#[test]
fn a_change_of_hand_is_sent_at_once() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::Chat("/give torch 1".into()));
    s.tick();
    let k = s.clients[0].slots.iter().position(|x| x.is_some_and(|st| st.item == BLOCKS.id("torch"))).unwrap();
    // first an empty slot in hand
    let empty = (0..items::HOTBAR).find(|&j| s.clients[0].slots[j].is_none()).unwrap();
    l.send(ToServer::Hand(empty as u8));
    s.tick();
    while s.tick % TICK_HZ as u64 != 1 {
        s.tick();
    }
    drain(l);
    assert!(k < items::HOTBAR, "the torch is on the hotbar");
    l.send(ToServer::Hand(k as u8));
    s.tick();
    let hands: Vec<u16> = drain(l).iter().filter_map(|m| if let ToClient::Players(v) = m { Some(v[0].hand) } else { None }).collect();
    assert_eq!(hands, vec![BLOCKS.id("torch")], "sent in the tick the hand changed");
}

/// ADR 0117: a torch is never placed in water, held up by a floor or not.
#[test]
fn a_torch_is_never_placed_in_water() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = &s.world.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    // (a spiral of directions over the whole planet, the first over deep sea)
    let d = (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    let wet = s.world.block_at(b.centre + d * (sea - 1.5));
    assert!(s.world.water_surface(s.world.block_centre(wet)).is_some(), "the cell is under water");
    s.world.set_block(Block { pos: wet.pos - glam::IVec3::Z, ..wet }, BLOCKS.id("stone"));
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: (s.world.block_centre(wet) + d * 3.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(wet), material: BLOCKS.id("torch"), put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: false }));
    assert_eq!(s.world.block(wet), AIR);
}

/// Ticks for `s` seconds.
fn wait(s: &mut Server, secs: f32) {
    for _ in 0..(secs as f64 * TICK_HZ).round() as u32 {
        s.tick();
    }
}

/// The fuel item burning in the furnace at `at` has a second left, and that second passes: a stick burns six minutes in a
/// campfire and a log eight in a boiler (ADR 0414), which no test waits out.
fn burn_out(s: &mut Server, at: Block) {
    s.furnaces.get_mut(&key(at)).unwrap().burn = 1.0;
    wait(s, 2.0);
}

/// A survival player on dry land over a dirt cell (made dirt), and the cell.
fn over_dirt(s: &mut Server, l: &Link<ToServer, ToClient>) -> Block {
    let (pole, under) = on_land(s);
    let cell = Block { pos: under.pos - glam::IVec3::Z, ..under };
    s.world.set_block(cell, BLOCKS.id("dirt"));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    cell
}

/// The loose stacks `got`'s `Rigid` messages made (ADR 0341), in order.
fn loose_in(got: &[ToClient]) -> Vec<Stack> {
    got.iter().flat_map(|m| if let ToClient::Rigid { loose, .. } = m { loose.iter().map(|(_, l)| l.stack).collect() } else { Vec::new() }).collect()
}

/// Every loose stack lying in `s` (ADR 0341): its body's id, the cell its centre is in, its stack.
fn loose_at(s: &Server) -> Vec<(u32, Block, Stack)> {
    s.world.rigid.list.iter().filter_map(|b| Some((b.id, s.world.block_at(b.pos), b.loose?.stack))).collect()
}

/// A survival player (ADR 0047, 0074): dirt dug falls to the ground as a pile where it was, and walking over
/// it picks it up; a pile left lying falls when its floor is dug. The items' ledger holds throughout.
#[test]
fn a_dug_block_falls_as_a_pile_and_walking_over_it_picks_it_up() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    // two dirt blocks under the first, so the pile has something to fall through later
    let below = Block { pos: dirt.pos - glam::IVec3::Z, ..dirt };
    s.world.set_block(below, BLOCKS.id("dirt"));
    let one = Shape::one(dirt);
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    let need = edit::dig_time(&s.world, &one);
    wait(&mut s, need * 1.05);
    l.send(ToServer::Edit { seq: 1, shape: one, material: AIR, put: None });
    s.tick();
    let got = drain(l);
    let d = BLOCKS.id("dirt");
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }), "{got:?}");
    assert_eq!(loose_in(&got), vec![Stack::new(d, 1)], "the dirt is let go as a loose stack");
    wait(&mut s, 1.0);
    assert_eq!(loose_at(&s).iter().map(|l| (l.1, l.2)).collect::<Vec<_>>(), vec![(dirt, Stack::new(d, 1))], "it lies where the block was");
    assert_eq!((items::count(&s.clients[0].slots, d), s.item_ledger()), (0, vec![]), "2 m down: not picked up yet");
    // the floor under it dug (creative, so no second pile): it falls a block
    l.send(ToServer::Creative(true));
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(below), material: AIR, put: None });
    wait(&mut s, 2.0);
    let id = loose_at(&s)[0].0;
    assert_eq!(loose_at(&s), vec![(id, below, Stack::new(d, 1))], "it fell a block");
    drain(l);
    // the player comes down onto it: taken
    l.send(ToServer::Move { pos: s.world.block_centre(below).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let got = drain(l);
    let gone = got.iter().any(|m| matches!(m, ToClient::Rigid { gone, .. } if gone.contains(&id)));
    assert_eq!((invs(&got).last().cloned(), gone), (Some(vec![(d, 1)]), true), "{got:?}");
    assert!(lying(&s).is_empty() && s.item_ledger().is_empty());
}

/// The move message (ADR 0074): within the slots, onto the ground ahead and back, refused for creative's grid in
/// survival, for a pile out of reach and for a pack taken off while its rows hold things.
#[test]
fn moves_follow_the_rule_and_a_refused_one_changes_nothing() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/give snow 70".into()));
    s.tick();
    let stone = BLOCKS.id("snow");
    let mv = |seq, from, to, n| ToServer::Items { seq, from, to, n };
    l.send(mv(1, (Holder::Ape, 1), (Holder::Ape, 4), 3));
    l.send(mv(2, (Holder::Ape, 0), (Holder::Grid, 0), 1));
    l.send(mv(3, (Holder::Grid, stone), (Holder::Ape, 5), 1));
    // past every slot (40 was before the crafting grid's cells took 37..45)
    l.send(mv(4, (Holder::Ape, 0), (Holder::Ape, items::SLOTS as u16), 1));
    s.tick();
    let got = drain(l);
    let done: Vec<bool> = got.iter().filter_map(|m| if let ToClient::Done { ok, .. } = m { Some(*ok) } else { None }).collect();
    assert_eq!(done, [true, false, false, false]);
    assert_eq!((s.clients[0].slots[1], s.clients[0].slots[4]), (Some(Stack::new(stone, 3)), Some(Stack::new(stone, 3))));
    // thrown: two metres ahead, not taken back at once, taken once its wait is over and the player is there
    l.send(mv(5, (Holder::Ape, 0), (Holder::Ground, 0), 10));
    s.tick();
    assert_eq!(items::count(&s.clients[0].slots, stone), 60);
    // (only the bodies stepped: the throw's wait does not pass)
    settle(&mut s, 2.0);
    let lie = loose_at(&s);
    let at = s.world.rigid.get(lie[0].0).unwrap().pos;
    assert!(lie.len() == 1 && (1.0..5.0).contains(&at.distance(pole)) && lie[0].2 == Stack::new(stone, 10), "{at} from {pole}");
    assert!(s.item_ledger().is_empty());
    // a loose stack is no holder (ADR 0341): a move out of its cell from 6 m off is refused
    l.send(ToServer::Move { pos: (at + (at - s.world.bodies[0].centre).normalize() * 6.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(mv(6, (Holder::Pile(lie[0].1), 0), (Holder::Ape, 8), 10));
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 6, ok: false }));
    l.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    assert_eq!(items::count(&s.clients[0].slots, stone), 60, "its own throw waits");
    wait(&mut s, 2.0);
    assert_eq!((items::count(&s.clients[0].slots, stone), lying(&s).len()), (70, 0));
    // a basket worn opens nine slots; off again while they hold things: refused
    l.send(ToServer::Chat("/give basket".into()));
    s.tick();
    let b = s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == ITEMS.named("basket").unwrap())).unwrap() as u16;
    l.send(mv(7, (Holder::Ape, b), (Holder::Ape, items::WORN as u16), 1));
    l.send(ToServer::Chat("/give snow 1000".into()));
    l.send(mv(8, (Holder::Ape, items::WORN as u16), (Holder::Ape, b), 1));
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 7, ok: true }) && got.contains(&ToClient::Done { seq: 8, ok: false }));
    assert_eq!(items::count(&s.clients[0].slots, stone), 1070, "nine slots and nine more");
    assert_eq!(s.item_ledger(), vec![], "all given and held");
}

/// A held thing that is no block is put down (bugs/2026-11-26_14-45-48: a loose stone could not be put back): a
/// move from the hand to a pile in an air cell within reach makes that pile, which the player does not take back
/// while standing at it, only once it has stepped away and comes back.
#[test]
fn a_held_thing_is_put_down_as_a_pile() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    let pole = phys::open_ground(&s.world, pole).unwrap();
    let up = phys::up(&s.world, pole);
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    l.send(ToServer::Chat("/give loose stone 2".into()));
    wait(&mut s, 1.0);
    drain(l);
    let rock = ITEMS.named("loose stone").unwrap();
    let k = s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == rock)).unwrap() as u16;
    let feet = s.clients[0].phys.pos;
    let at = s.world.block_at(feet + t * 1.0 + up * 0.5);
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, k), to: (Holder::Pile(at), 0), n: 1 });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }));
    assert_eq!(items::count(&s.clients[0].slots, rock), 1);
    let lie = loose_at(&s);
    assert_eq!(lie.iter().map(|l| l.2).collect::<Vec<_>>(), vec![Stack::new(rock, 1)]);
    assert!(s.world.rigid.get(lie[0].0).unwrap().pos.distance(feet) < 2.0, "where it was put");
    wait(&mut s, 3.0);
    assert_eq!(items::count(&s.clients[0].slots, rock), 1, "not taken back while standing at it");
    // too far, or into a solid cell: refused
    let far = s.world.block_at(feet + t * 6.0 + up * 0.5);
    let under = s.world.block_at(feet - up * 3.0);
    l.send(ToServer::Items { seq: 2, from: (Holder::Ape, k), to: (Holder::Pile(far), 0), n: 1 });
    l.send(ToServer::Items { seq: 3, from: (Holder::Ape, k), to: (Holder::Pile(under), 0), n: 1 });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 2, ok: false }) && got.contains(&ToClient::Done { seq: 3, ok: false }), "{got:?}");
    // away and back: taken
    l.send(ToServer::Move { pos: (feet - t * 6.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    s.tick();
    l.send(ToServer::Move { pos: feet.to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    wait(&mut s, 0.5);
    assert_eq!((items::count(&s.clients[0].slots, rock), lying(&s).len()), (2, 0));
    assert!(s.item_ledger().is_empty());
}

/// Creative's grid (ADR 0075): a click takes a stack of anything, a stack put back is gone; survival has none.
#[test]
fn creative_takes_from_the_grid_and_puts_back_into_nothing() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let lamp = BLOCKS.id("blue lamp");
    let pack = ITEMS.named("frame pack").unwrap();
    l.send(ToServer::Creative(true));
    let mv = |seq, from, to, n| ToServer::Items { seq, from, to, n };
    l.send(mv(1, (Holder::Grid, lamp), (Holder::Ape, 2), 64));
    l.send(mv(2, (Holder::Grid, pack), (Holder::Ape, 3), 2));
    l.send(mv(3, (Holder::Grid, pack), (Holder::Ape, 3), 1));
    l.send(mv(4, (Holder::Ape, 2), (Holder::Grid, 0), 14));
    l.send(mv(5, (Holder::Grid, 0x7fff), (Holder::Ape, 4), 1));
    s.tick();
    let done: Vec<bool> = drain(l).iter().filter_map(|m| if let ToClient::Done { ok, .. } = m { Some(*ok) } else { None }).collect();
    assert_eq!(done, [true, false, true, true, false], "a pack stacks by one; no item 0x7fff");
    assert_eq!(held(&s.clients[0].slots), vec![(lamp, 50), (pack, 1)]);
    assert!(s.item_ledger().is_empty());
    l.send(ToServer::Creative(false));
    l.send(mv(6, (Holder::Grid, lamp), (Holder::Ape, 5), 1));
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 6, ok: false }));
}

/// A player that leaves before it has a name has no save to keep its things in: they lie where it stood.
#[test]
fn an_unnamed_leaver_leaves_its_things_lying() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/give dirt 20".into()));
    s.tick();
    drop(links);
    s.tick();
    assert!(s.clients.is_empty() && s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    assert_eq!(counted(lying(&s).iter()), [(BLOCKS.id("dirt"), 20)].into());
}

/// A save keeps the piles and the slots, and one from before slots puts what did not fit at its feet.
/// What the rivers poured into stored water (ADR 0236 stage 1, `Liquids::poured`) is saved among the reaches' extras
/// under `POURED` and read back into `poured`, not into a reach; a save without it reads 0.
#[test]
fn what_the_rivers_poured_is_saved() {
    let (mut s, _links) = server_with(0);
    s.world.water.poured = 12_345;
    s.world.water.reach_extra.insert(7, -3);
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.world.water.poured, back.world.water.reach_extra.get(&7), back.world.water.reach_extra.get(&engine::liquid::POURED)), (12_345, Some(&-3), None));
    s.world.water.poured = 0;
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.world.water.poured, back.snapshot().reaches.1.len()), (0, 1));
}

#[test]
fn piles_and_slots_are_saved_and_old_counts_overflow_to_the_feet() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/give dirt 20".into()));
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, 0), to: (Holder::Ground, 0), n: 5 });
    s.tick();
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    // (a wait is the session's own: its tick starts at 0 again)
    let mut was = s.snapshot();
    was.rigid.list.iter_mut().filter_map(|b| b.loose.as_mut()).for_each(|l| l.wait = (0, 0));
    assert_eq!((back.snapshot(), loose_at(&back).len()), (was, 1));
    let mut old = s.snapshot();
    old.players[0].slots = items::from_counts(&[(BLOCKS.id("snow"), 64 * 27 + 1)]);
    let back = Server::from_save(old, channel().1);
    // (the hotbar and the ape's own two rows, ADR 0288)
    assert_eq!(held(&back.absent["ape"].slots), vec![(BLOCKS.id("snow"), 64 * 27)]);
    assert_eq!(loose_at(&back).len(), 2, "the throw's and the overflow's");
    assert!(back.item_ledger().is_empty());
    // exactly 37 stacks, as many as the ape has slots, and a stack over its size (a smaller `stack` in
    // data/items.toml): re-packed all the same, nothing stuck in rows no pack opens, nothing lost
    let mut old = s.snapshot();
    old.players[0].slots = items::from_counts(&[(BLOCKS.id("snow"), 64 * 37)]);
    old.players[0].slots[0] = Some(Stack::new(BLOCKS.id("snow"), 100));
    let back = Server::from_save(old, channel().1);
    assert!(items::ape_fits(&back.absent["ape"].slots));
    assert_eq!(held(&back.absent["ape"].slots), vec![(BLOCKS.id("snow"), 64 * 27)]);
    assert!(back.item_ledger().is_empty());
    let n: u32 = lying(&back).iter().flatten().filter(|s| s.item == BLOCKS.id("snow")).map(|s| s.n as u32).sum();
    assert_eq!(n, 64 * 36 + 100 - 64 * 27, "the rest at its feet");
}

#[test]
fn a_survival_dig_takes_its_time_and_stone_by_hand_gives_nothing() {
    let (mut s, links) = server_with(2);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let one = Shape::one(dirt);
    let need = edit::dig_time(&s.world, &one);
    // at once: refused, as is a dig held for 40 % of its time
    l.send(ToServer::Edit { seq: 1, shape: one, material: AIR, put: None });
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    wait(&mut s, need * 0.4);
    l.send(ToServer::Edit { seq: 2, shape: one, material: AIR, put: None });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: false }) && got.contains(&ToClient::Done { seq: 2, ok: false }), "{got:?}");
    assert_eq!(s.world.block(dirt), BLOCKS.id("dirt"));
    // the other player sees the cracks: the shape, how far it was and how fast it goes
    let id = s.clients[0].player.id;
    assert!(drain(&links[1]).iter().any(|m| matches!(m, ToClient::Digging { id: i, at: Some((sh, done, rate)) } if *i == id && *sh == one && *done == 0.0 && (*rate - 1.0 / need).abs() < 1e-6)));
    // held on for its time: dug, and the dirt falls to the ground as a pile (ADR 0074)
    wait(&mut s, need * 0.6);
    l.send(ToServer::Edit { seq: 3, shape: one, material: AIR, put: None });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 3, ok: true }), "{got:?}");
    assert_eq!(loose_in(&got), vec![Stack::new(BLOCKS.id("dirt"), 1)], "{got:?}");
    assert!(drain(&links[1]).contains(&ToClient::Digging { id, at: None }), "the cracks end with the dig");
    // stone by hand: slow, and it leaves rubble, not a pile (ADR 0093)
    let stone = Block { pos: dirt.pos - glam::IVec3::Z, ..dirt };
    s.world.set_block(stone, BLOCKS.id("stone"));
    let one = Shape::one(stone);
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    let t = edit::dig_time(&s.world, &one);
    wait(&mut s, t);
    l.send(ToServer::Edit { seq: 4, shape: one, material: AIR, put: None });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 4, ok: true }) && s.world.block(stone) == BLOCKS.id("stone rubble"), "{got:?}");
    assert_eq!(items::count(&s.clients[0].slots, BLOCKS.id("stone")), 0);
    assert!(loose_in(&got).is_empty());
    // creative does not wait
    l.send(ToServer::Creative(true));
    let below = Block { pos: stone.pos - glam::IVec3::Z, ..stone };
    l.send(ToServer::Edit { seq: 5, shape: Shape::one(below), material: AIR, put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 5, ok: true }));
}

/// bugs/2026-11-30_20-32-19: coal dug in survival gives coal lumps, the fuel, and leaves no rubble; the coal rubble
/// in worlds from before gives them too. The items' ledger stays even.
#[test]
fn coal_dug_gives_coal_lumps_not_rubble() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    s.world.set_block(dirt, AIR);
    let lump = ITEMS.named("coal lump").unwrap();
    let lumps = |s: &Server| lying(s).iter().flatten().filter(|x| x.item == lump).map(|x| x.n as u32).sum::<u32>() + items::count(&s.clients[0].slots, lump);
    let mut seq = 0;
    for (k, block) in ["coal", "coal rubble"].into_iter().enumerate() {
        let cell = Block { pos: dirt.pos - glam::IVec3::Z * (k as i32 + 1), ..dirt };
        s.world.set_block(cell, BLOCKS.id(block));
        let one = Shape::one(cell);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        let t = edit::dig_time(&s.world, &one);
        wait(&mut s, t * 1.05);
        seq += 1;
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        let got = drain(l);
        assert!(got.contains(&ToClient::Done { seq, ok: true }), "{block}: {got:?}");
        assert_eq!(s.world.block(cell), AIR, "{block} leaves no rubble");
        assert_eq!(lumps(&s), 2 * (k as u32 + 1), "{block} gives two lumps");
        assert_eq!(items::count(&s.clients[0].slots, BLOCKS.id("coal rubble")), 0);
    }
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Mining (ADR 0093, mining.md 4): granite dug in survival leaves granite rubble in its cell, which falls
/// into the open cell under it and blocks the way; digging the rubble puts it into the slots, no pile.
/// Creative digs it away as before.
/// Flint in gravel (ADR 0097): about one generated gravel cell in four holds a flint; a survival dig of one
/// gives the gravel and the flint, of another the gravel alone, and gravel put back into the flint's cell
/// gives none (no farming). The items' ledger stays even.
#[test]
fn generated_gravel_holds_flint_and_gravel_put_back_none() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let (gravel, flint) = (BLOCKS.id("gravel"), ITEMS.named("flint").unwrap());
    // the generated gravel at the top of columns over the sea (alpine ground, river beds)
    let cells: Vec<Block> = {
        let b = &s.world.bodies[0];
        let sea = b.sea.unwrap();
        (0..6u8)
            .flat_map(|f| (40..b.n - 40).step_by(3).flat_map(move |i| (40..b.n - 40).step_by(3).map(move |j| (f, i, j))))
            .filter_map(|(f, i, j)| {
                let top = s.world.air_over_ground(0, b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5));
                let c = Block { pos: top.pos - glam::IVec3::Z, ..top };
                (c.face == f && c.pos.x == i && c.pos.y == j && c.pos.z as f64 > sea && s.world.block(c) == gravel).then_some(c)
            })
            .take(400)
            .collect()
    };
    let with: Vec<Block> = cells.iter().copied().filter(|&c| edit::held(&s.world, c, gravel) == Some(flint)).collect();
    assert!(cells.len() >= 100, "{} gravel cells", cells.len());
    let share = with.len() as f64 / cells.len() as f64;
    assert!((0.15..0.35).contains(&share), "{share} of gravel holds flint");
    let without = *cells.iter().find(|c| !with.contains(c)).unwrap();
    let flints = |s: &Server| lying(s).iter().flatten().filter(|x| x.item == flint).map(|x| x.n as u32).sum::<u32>() + items::count(&s.clients[0].slots, flint);
    let mut seq = 0;
    let mut dig = |s: &mut Server, cell: Block| {
        let b = &s.world.bodies[0];
        let up = b.dir(cell.face as usize, cell.pos.x as f64 + 0.5, cell.pos.y as f64 + 0.5);
        let pos = b.centre + up * (b.layer_r(cell.pos.z as f64) + 2.5) + up.any_orthonormal_vector() * 1.5;
        l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        s.tick();
        let one = Shape::one(cell);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, edit::dig_time(&s.world, &one) * 1.05);
        seq += 1;
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        let got = drain(&l);
        assert!(got.contains(&ToClient::Done { seq, ok: true }), "{got:?}");
    };
    dig(&mut s, with[0]);
    assert_eq!(flints(&s), 1, "the flint's cell gives one");
    dig(&mut s, without);
    assert_eq!(flints(&s), 1, "the other cell none");
    s.world.set_block(with[0], gravel);
    dig(&mut s, with[0]);
    assert_eq!(flints(&s), 1, "gravel put back holds none");
    let mut ledger = s.item_ledger();
    ledger.retain(|x| x.0 != gravel);
    assert!(ledger.is_empty(), "{ledger:?}");
}

#[test]
fn a_survival_dig_leaves_rock_as_rubble_and_digging_that_takes_it() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_dirt(&mut s, l);
    let (granite, rubble) = (BLOCKS.id("granite"), BLOCKS.id("granite rubble"));
    let below = Block { pos: cell.pos - glam::IVec3::Z, ..cell };
    s.world.set_block(cell, granite);
    s.world.set_block(below, AIR);
    let dig = |s: &mut Server, b: Block, seq: u32| {
        let one = Shape::one(b);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, edit::dig_time(&s.world, &one) * 1.05);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        drain(l)
    };
    let got = dig(&mut s, cell, 1);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }), "{got:?}");
    assert!(got.iter().any(|m| matches!(m, ToClient::Edits(v) if v.contains(&(cell, rubble)))), "the digger is told the rubble");
    assert_eq!(items::count(&s.clients[0].slots, granite) + items::count(&s.clients[0].slots, rubble), 0);
    assert!(lying(&s).is_empty());
    wait(&mut s, 1.0);
    assert_eq!((s.world.block(cell), s.world.block(below)), (AIR, rubble), "it fell into the open cell");
    assert!(edit::dig_time(&s.world, &Shape::one(below)) < 1.0, "rubble goes fast by hand");
    let got = dig(&mut s, below, 2);
    assert!(got.contains(&ToClient::Done { seq: 2, ok: true }) && s.world.block(below) == AIR, "{got:?}");
    assert_eq!(items::count(&s.clients[0].slots, rubble), 1);
    assert!(lying(&s).is_empty() && s.item_ledger().is_empty());
    // a full pack: the rubble is not dug, it stays a block (nothing lost, no pile; the developer, via the lead)
    let snow = BLOCKS.id("snow");
    let full = s.clients[0].slots.clone();
    for k in 0..items::open(&full) {
        s.clients[0].slots[k] = Some(Stack::new(snow, 64));
    }
    *s.item_made.entry(snow).or_default() += 64 * items::open(&full) as i64;
    s.item_made.remove(&rubble);
    s.world.set_block(below, rubble);
    let got = dig(&mut s, below, 9);
    assert!(got.contains(&ToClient::Done { seq: 9, ok: false }) && s.world.block(below) == rubble, "{got:?}");
    assert!(lying(&s).is_empty() && s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    s.world.set_block(below, AIR);
    // creative is unchanged: a dig takes the cell away
    l.send(ToServer::Creative(true));
    let deeper = Block { pos: below.pos - glam::IVec3::Z, ..below };
    s.world.set_block(deeper, granite);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(deeper), material: AIR, put: None });
    s.tick();
    assert_eq!(s.world.block(deeper), AIR);
}

/// Knapping is retired (the flint pick is a recipe): flint struck on hard rock stays flint, however often.
#[test]
fn flint_struck_on_rock_stays_flint() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_dirt(&mut s, l);
    let flint = ITEMS.named("flint").unwrap();
    l.send(ToServer::Chat("/give flint 2".into()));
    l.send(ToServer::Hand(0));
    s.tick();
    s.world.set_block(cell, BLOCKS.id("granite"));
    for _ in 0..6 {
        l.send(ToServer::Strike(cell));
        wait(&mut s, 0.5);
    }
    assert_eq!(held(&s.clients[0].slots), vec![(flint, 2)]);
}

/// The tool in hand (ADR 0110): the flint pick digs a pick's block in `hardness / speed`, which bare hands
/// cannot; it takes a block hands only break (dolomite: no rubble, so it lies as a pile) but not one over its
/// grade (copper); every dig costs one use, and at the last it is gone with the ledger exact. Creative is as it
/// was: an instant dig that wears nothing.
#[test]
fn the_flint_pick_digs_faster_takes_more_and_wears_out() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_dirt(&mut s, l);
    let axe = ITEMS.named("flint pick").unwrap();
    let t = ITEMS.get(axe).unwrap().tool.clone().unwrap();
    l.send(ToServer::Chat("/give flint_pick".into()));
    s.tick();
    let (mut seq, mut seen) = (0, Vec::new());
    let mut dig = |s: &mut Server, b: Block, secs: f32| {
        seq += 1;
        let one = Shape::one(b);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, secs);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        l.send(ToServer::Dig(None));
        let got = drain(l);
        seen.extend(events(&got));
        got.contains(&ToClient::Done { seq, ok: true })
    };
    let granite = BLOCKS.id("granite");
    s.world.set_block(cell, granite);
    let one = Shape::one(cell);
    let (hand, with) = (edit::dig_time(&s.world, &one), edit::dig_time_with(&s.world, &one, Some(&t)));
    assert!((with - hand / t.speed).abs() < 1e-4 && with < hand, "{with} s against {hand} s");
    // in hand slot 1 (empty): bare hands, too soon
    l.send(ToServer::Hand(1));
    assert!(!dig(&mut s, cell, with * 1.1), "bare hands in the axe's time");
    // the half-dug cell's kept seconds run out first
    wait(&mut s, edit::DIG_KEEP_S + 1.0);
    l.send(ToServer::Hand(0));
    assert!(dig(&mut s, cell, with * 1.1) && s.world.block(cell) == BLOCKS.id("granite rubble"), "the axe in its time, and rock leaves its rubble");
    let used = |s: &Server| s.clients[0].slots[0].map(|x| x.payload);
    assert_eq!(used(&s), Some(1));
    // a block hands only break: the axe takes it whole
    let dolomite = BLOCKS.id("dolomite");
    s.world.set_block(cell, dolomite);
    let n = edit::dig_time_with(&s.world, &one, Some(&t)) * 1.1;
    assert!(dig(&mut s, cell, n));
    let piled = |s: &Server, m: u16| lying(s).iter().flatten().filter(|x| x.item == m).count();
    assert_eq!(piled(&s, dolomite), 1, "dolomite lies dug");
    // over its grade: broken, nothing
    let copper = BLOCKS.id("copper");
    s.world.set_block(cell, copper);
    let n = edit::dig_time_with(&s.world, &one, Some(&t)) * 1.1;
    assert!(dig(&mut s, cell, n) && s.world.block(cell) == AIR);
    assert_eq!(piled(&s, copper), 0, "copper wants grade 2");
    assert_eq!(used(&s), Some(3));
    // the last use: gone, leaving its stick, and the ledger knows
    s.clients[0].slots[0].as_mut().unwrap().payload = t.uses as u64 - 1;
    s.world.set_block(cell, BLOCKS.id("stone"));
    let n = edit::dig_time_with(&s.world, &one, Some(&t)) * 1.1;
    assert!(dig(&mut s, cell, n));
    assert_eq!(s.clients[0].slots[0], Some(Stack::new(ITEMS.named("stick").unwrap(), 1)), "worn away to its stick");
    assert!(s.item_ledger().iter().all(|x| x.0 != axe), "{:?}", s.item_ledger());
    // the wear is an event, once, at the last use (ADR 0149: the client's snap plays from it)
    let worn: Vec<&Event> = seen.iter().filter(|e| matches!(e, Event::Worn { .. })).collect();
    assert_eq!(worn, vec![&Event::Worn { item: axe, by: s.clients[0].player.id }]);
    // creative: instant, and its axe wears nothing
    l.send(ToServer::Chat("/give flint_pick".into()));
    l.send(ToServer::Creative(true));
    s.tick();
    s.world.set_block(cell, granite);
    seq += 1;
    l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
    s.tick();
    assert_eq!((s.world.block(cell), used(&s)), (AIR, Some(0)));
}

/// A shape dug at once (the build hammer's) wears the tool a use for every cell it fits (the review of ADR 0110).
#[test]
fn a_shape_dug_with_a_tool_costs_a_use_a_cell() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_dirt(&mut s, l);
    let next = Block { pos: cell.pos + glam::IVec3::X, ..cell };
    s.world.set_block(next, BLOCKS.id("dirt"));
    l.send(ToServer::Chat("/give flint_shovel".into()));
    s.tick();
    let shape = Shape { min: cell.pos, max: next.pos, ..Shape::one(cell) };
    let t = ITEMS.get(ITEMS.named("flint shovel").unwrap()).unwrap().tool.clone().unwrap();
    l.send(ToServer::Dig(Some(shape)));
    s.tick();
    let need = edit::dig_time_with(&s.world, &shape, Some(&t)) * 1.1;
    wait(&mut s, need);
    l.send(ToServer::Edit { seq: 1, shape, material: AIR, put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }));
    assert_eq!(s.clients[0].slots[0].map(|x| x.payload), Some(2), "two cells, two uses");
}

/// A tool's wear is its stack's payload (ADR 0110), so a save keeps it as it keeps the stack.
#[test]
fn a_save_keeps_a_tools_wear() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Chat("/give flint_pick".into()));
    s.tick();
    s.clients[0].slots[0].as_mut().unwrap().payload = 7;
    drop(links);
    s.tick();
    let path = std::env::temp_dir().join(format!("technoape-wear-{}.sav", std::process::id()));
    s.snapshot().write(&path).unwrap();
    let back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    std::fs::remove_file(&path).unwrap();
    let st = back.absent["ape"].slots[0].unwrap();
    assert_eq!((st.item, st.payload, items::left(Some(st))), (ITEMS.named("flint pick").unwrap(), 7, Some(ITEMS.get(st.item).unwrap().tool.as_ref().unwrap().uses - 7)));
}

/// [draft] Battery tools on the server: the electric drill digs granite in its own time with a pack carried, its watts for that time out
/// of the pack; with the pack empty it is too slow in that time. The pack's charge goes with it moved to another slot, and a save keeps it.
#[test]
fn an_electric_drill_digs_on_its_pack_and_the_pack_keeps_its_charge() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    let cell = over_dirt(&mut s, l);
    l.send(ToServer::Chat("/give electric_drill".into()));
    l.send(ToServer::Chat("/give battery_pack".into()));
    s.tick();
    let pack = ITEMS.named("battery pack").unwrap();
    let at = |s: &Server| s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == pack)).unwrap();
    let k = at(&s);
    let t = ITEMS.get(ITEMS.named("electric drill").unwrap()).unwrap().tool.clone().unwrap();
    let granite = BLOCKS.id("granite");
    let one = Shape::one(cell);
    let mut seq = 0;
    let mut dig = |s: &mut Server, secs: f32| {
        seq += 1;
        s.world.set_block(cell, granite);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, secs);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        l.send(ToServer::Dig(None));
        s.tick();
        let ok = drain(l).contains(&ToClient::Done { seq, ok: true });
        wait(s, edit::DIG_KEEP_S + 1.0);
        ok
    };
    s.world.set_block(cell, granite);
    let with = edit::dig_time_with(&s.world, &one, Some(&t));
    assert!(with < 0.5 * edit::dig_time(&s.world, &one), "{with} s");
    assert!(dig(&mut s, with * 1.1 + edit::DIG_LAG_S), "the drill in its time");
    let left = items::charge_left(s.clients[0].slots[k].unwrap()).unwrap();
    let drawn = 300_000.0 - left;
    assert!((drawn - t.watts * with as f64).abs() < 1.0, "{drawn} J for {with} s at {} W", t.watts);
    // moved to another slot, it keeps its charge
    shift(&mut s, l, k, items::ROWS_AT + 5, 1);
    assert_eq!(s.clients[0].slots[items::ROWS_AT + 5].and_then(items::charge_left), Some(left), "moved");
    s.clients[0].slots[items::ROWS_AT + 5].as_mut().unwrap().payload = 300_000;
    assert!(!dig(&mut s, with * 1.1 + edit::DIG_LAG_S), "an empty pack: too slow in the drill's time");
    // a save keeps it
    s.clients[0].slots[items::ROWS_AT + 5].as_mut().unwrap().payload = 12_345;
    drop(links);
    s.tick();
    let path = std::env::temp_dir().join(format!("technoape-pack-{}.sav", std::process::id()));
    s.snapshot().write(&path).unwrap();
    let back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(back.absent["ape"].slots[items::ROWS_AT + 5].and_then(items::charge_left), Some(300_000.0 - 12_345.0), "saved");
}

/// Moves `n` from slot `a` to slot `b` of the ape, as the client sends it, and a tick.
fn shift(s: &mut Server, l: &Link<ToServer, ToClient>, a: usize, b: usize, n: u16) {
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, a as u16), to: (Holder::Ape, b as u16), n });
    s.tick();
}

/// The crafting grid (ADR 0140): the pattern moved into the grid's cells is taken as its output,
/// as many of n times as the cells hold and the slots have room for; another recipe's name, an empty grid or no
/// room changes nothing. The ledger is exact throughout; creative crafts the same way.
#[test]
fn the_grid_makes_its_pattern_from_its_cells_or_nothing_changes() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    let (head, stick, pick, flint) = (id("copper pick head"), id("stick"), id("copper pick"), id("flint"));
    l.send(ToServer::Chat("/give copper_pick_head 1".into()));
    l.send(ToServer::Chat("/give stick 3".into()));
    s.tick();
    // the head above the sticks, in the 2 x 2's right column
    shift(&mut s, l, 0, items::CRAFT_AT + 1, 1);
    shift(&mut s, l, 1, items::CRAFT_AT + 4, 3);
    assert_eq!((s.clients[0].slots[items::CRAFT_AT + 1], s.clients[0].slots[items::CRAFT_AT + 4]), (Some(Stack::new(head, 1)), Some(Stack::new(stick, 3))));
    let craft = |s: &mut Server, recipe: &str, n: u16| {
        drain(l);
        l.send(ToServer::Craft { recipe: recipe.into(), n });
        s.tick();
        (held(&s.clients[0].slots), engine::recipes::grid(&s.clients[0].slots))
    };
    assert_eq!(craft(&mut s, "copper axe", 1).0, vec![], "the grid holds no axe: nothing");
    assert!(events(&drain(l)).is_empty(), "nothing made, no event");
    // three asked: one made (heads stack 1, ADR 0323), then the head's cell is empty
    let (got, cells) = craft(&mut s, "copper pick", 3);
    assert_eq!((got, cells[1], cells[4]), (vec![(pick, 1)], None, Some(stick)));
    assert_eq!(events(&drain(l)), vec![Event::Craft { recipe: "copper pick".into(), n: 1, by: s.clients[0].player.id }], "a craft is an event (ADR 0149)");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    assert_eq!(craft(&mut s, "copper pick", 1).0, vec![(pick, 1)], "no head: nothing");
    // no room: every usable slot full
    l.send(ToServer::Chat("/give copper_pick_head 1".into()));
    s.tick();
    let k = (0..items::HOTBAR).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == head)).unwrap();
    shift(&mut s, l, k, items::CRAFT_AT + 1, 1);
    for k in items::usable(&s.clients[0].slots.clone()) {
        if s.clients[0].slots[k].is_none() {
            s.clients[0].slots[k] = Some(Stack::new(flint, 16));
            *s.item_made.entry(flint).or_default() += 16;
        }
    }
    let full = s.clients[0].slots.clone();
    craft(&mut s, "copper pick", 1);
    assert_eq!(s.clients[0].slots, full, "no room: nothing");
    // creative alike, once room is made
    s.clients[0].slots[8] = None;
    *s.item_made.entry(flint).or_default() -= 16;
    l.send(ToServer::Creative(true));
    s.tick();
    assert!(craft(&mut s, "copper pick", 1).0.contains(&(pick, 2)));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A wooden door (ADR 0213; ADR 0215, bug 2026-11-25_20-00-42): one item, placed two blocks tall (its
/// top half over it, only where that cell is free), the place button on either half swings both, never shut on a
/// player; digging either half takes both and drops one door.
#[test]
fn a_wooden_door_is_two_high_swings_as_one_and_digs_as_one() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| BLOCKS.id(n);
    let (door, top, open, open_top) = (id("wooden door"), id("wooden door top"), id("open wooden door"), id("open wooden door top"));
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let low = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    let high = Block { pos: low.pos + glam::IVec3::Z, ..low };
    let over = |b: Block| Block { pos: b.pos + glam::IVec3::Z, ..b };
    for b in [low, high, over(high)] {
        s.world.set_block(b, AIR);
    }
    s.world.set_block(under_of(low), BLOCKS.id("stone"));
    l.send(ToServer::Chat("/give wooden_door 2".into()));
    s.tick();
    // placed: two high, one door taken (as the client drew it; by the look alone it faces that, tests/building.rs)
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(low), material: door, put: Some(door) });
    s.tick();
    assert_eq!((s.world.block(low), s.world.block(high)), (door, top));
    assert_eq!(items::count(&s.clients[0].slots, door), 1);
    // the place button on the top half swings both, on the lower both back
    l.send(ToServer::Use(high));
    s.tick();
    assert_eq!((s.world.block(low), s.world.block(high)), (open, open_top));
    l.send(ToServer::Use(low));
    s.tick();
    assert_eq!((s.world.block(low), s.world.block(high)), (door, top));
    // not where the cell over it is taken
    let beside = Block { pos: low.pos + glam::IVec3::new(0, 2, 0), ..low };
    for b in [beside, over(beside)] {
        s.world.set_block(b, AIR);
    }
    s.world.set_block(under_of(beside), BLOCKS.id("stone"));
    s.world.set_block(over(beside), BLOCKS.id("stone"));
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(beside), material: door, put: None });
    s.tick();
    assert_eq!(s.world.block(beside), AIR, "no room for its top half");
    // dug open by its top half: both go, one door drops
    l.send(ToServer::Use(low));
    s.tick();
    assert_eq!(s.world.block(high), open_top);
    // held for its time: open, it digs as the shut door (bugs/2026-11-30_20-26-26)
    l.send(ToServer::Dig(Some(Shape::one(high))));
    s.tick();
    let t = edit::dig_time(&s.world, &Shape::one(high));
    assert_eq!(t, BLOCKS.get(door).unwrap().hardness);
    wait(&mut s, t * 1.05);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(high), material: AIR, put: None });
    s.tick();
    assert_eq!((s.world.block(low), s.world.block(high)), (AIR, AIR));
    let dropped: Vec<(u16, u16)> = lying(&s).iter().flatten().map(|x| (x.item, x.n)).collect();
    assert_eq!(dropped, vec![(door, 1)], "one door drops");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // an open door where the player stands stays open
    let p = s.clients[0].phys.pos;
    let feet = s.world.block_at(p + engine::phys::up(&s.world, p) * 0.5);
    s.world.set_block(feet, open);
    l.send(ToServer::Use(feet));
    s.tick();
    assert_eq!(s.world.block(feet), open, "it would shut on the player");
}

/// The two-cell bed (the developer, 2026-11-28): the bed item places its foot in the aimed cell turned the way
/// the player looks and its head one cell on, one bed taken; refused when the head's cell is taken; lain on from
/// either half, on the head half and Home; digging either half takes both and drops one bed.
#[test]
fn a_bed_is_two_cells_placed_along_the_look_and_dug_as_one() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let bed = BLOCKS.id("bed");
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let foot = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    let at = |b: Block, d: glam::IVec3| Block { pos: b.pos + d, ..b };
    // room all round, two cells high, on stone
    for di in -1..=1 {
        for dj in -1..=1 {
            for dl in 0..3 {
                s.world.set_block(at(foot, glam::IVec3::new(di, dj, dl)), AIR);
            }
            s.world.set_block(at(foot, glam::IVec3::new(di, dj, -1)), BLOCKS.id("stone"));
        }
    }
    l.send(ToServer::Chat("/give bed 2".into()));
    s.tick();
    let put = engine::edit::facing(&s.world, foot, bed, s.clients[0].phys.fwd, None);
    let (head, hid) = engine::edit::other_half(&s.world, foot, put).expect("a head half");
    assert_ne!(put, bed, "a two-cell bed's foot, not the old one-cell bed");
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(foot), material: bed, put: None });
    s.tick();
    assert_eq!((s.world.block(foot), s.world.block(head)), (put, hid), "foot and head");
    assert_eq!(items::count(&s.clients[0].slots, bed), 1, "one bed taken");
    // lain on from its foot: on the head half, and Home
    l.send(ToServer::Use(foot));
    s.tick();
    let seat = s.clients[0].seat.expect("lying").0;
    assert_eq!(s.world.block_at(seat), head);
    assert_eq!(s.clients[0].marks.home, Some(foot));
    l.send(ToServer::Steps { first: 1, inputs: vec![Input { jump: true, t: s.world.time + phys::DT, ..Default::default() }] });
    s.tick();
    s.tick();
    // dug by its head: both go, one bed drops
    l.send(ToServer::Dig(Some(Shape::one(head))));
    s.tick();
    let need = edit::dig_time(&s.world, &Shape::one(head));
    wait(&mut s, need * 1.05);
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(head), material: AIR, put: None });
    s.tick();
    assert_eq!((s.world.block(foot), s.world.block(head)), (AIR, AIR));
    let dropped: Vec<(u16, u16)> = lying(&s).iter().flatten().map(|x| (x.item, x.n)).collect();
    assert_eq!(dropped, vec![(bed, 1)], "one bed drops");
    // refused where the head's cell is taken
    s.world.set_block(head, BLOCKS.id("stone"));
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(foot), material: bed, put: None });
    s.tick();
    assert_eq!(s.world.block(foot), AIR, "no room for its head");
}

/// [draft] offshore pump: the pump places its base in the aimed cell turned the way the player looks and its intake one cell on (over the
/// water), one pump taken; refused when the intake's cell is taken; digging the intake takes both and drops one pump.
#[test]
fn an_offshore_pump_is_two_cells_and_refused_without_room_for_its_intake() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let pump = BLOCKS.id("pump");
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let base = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    let at = |b: Block, d: glam::IVec3| Block { pos: b.pos + d, ..b };
    for di in -1..=1 {
        for dj in -1..=1 {
            for dl in 0..3 {
                s.world.set_block(at(base, glam::IVec3::new(di, dj, dl)), AIR);
            }
            s.world.set_block(at(base, glam::IVec3::new(di, dj, -1)), BLOCKS.id("stone"));
        }
    }
    l.send(ToServer::Chat("/give pump 2".into()));
    s.tick();
    let put = engine::edit::facing(&s.world, base, pump, s.clients[0].phys.fwd, None);
    let (intake, hid) = engine::edit::other_half(&s.world, base, put).expect("an intake");
    // (the client's turned pump is taken as it drew it, every turn)
    for d in BLOCKS.placeable().filter(|d| d.faces == Some(pump)) {
        assert!(engine::edit::turns_into(pump, d.id), "{}", d.name);
    }
    // refused where the intake's cell is taken
    s.world.set_block(intake, BLOCKS.id("stone"));
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(base), material: pump, put: Some(put) });
    s.tick();
    assert_eq!(s.world.block(base), AIR, "no room for its intake");
    s.world.set_block(intake, AIR);
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(base), material: pump, put: Some(put) });
    s.tick();
    assert_eq!((s.world.block(base), s.world.block(intake)), (put, hid), "base and intake");
    assert_eq!(items::count(&s.clients[0].slots, pump), 1, "one pump taken");
    // dug by its intake: both go, one pump drops
    l.send(ToServer::Dig(Some(Shape::one(intake))));
    s.tick();
    let need = edit::dig_time(&s.world, &Shape::one(intake));
    wait(&mut s, need * 1.05);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(intake), material: AIR, put: None });
    s.tick();
    assert_eq!((s.world.block(base), s.world.block(intake)), (AIR, AIR));
    let dropped: Vec<(u16, u16)> = lying(&s).iter().flatten().map(|x| (x.item, x.n)).collect();
    assert_eq!(dropped, vec![(pump, 1)], "one pump drops");
}

/// A chair is sat on (ADR 0216, bug 2026-11-25_20-00-56): the place button on one within reach
/// puts the feet on its seat and tells the client; walking moves it nowhere; the jump stands it up where it stood.
#[test]
fn a_chair_is_sat_on_and_the_jump_stands_up() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let chair = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    s.world.set_block(chair, BLOCKS.id("chair"));
    // (a step first: it steps by `Steps` from here)
    let t0 = s.world.time;
    let inp = |k: u32, jump: bool| Input { mv: [1.0, 0.0], jump, fwd: [1.0, 0.0, 0.0], t: t0 + k as f64 * phys::DT, ..Default::default() };
    l.send(ToServer::Steps { first: 1, inputs: vec![inp(1, false)] });
    s.tick();
    let stood = s.clients[0].phys.pos;
    drain(l);
    l.send(ToServer::Use(chair));
    s.tick();
    let seat = phys::seat_at(&s.world, chair);
    assert!(s.clients[0].phys.pos.distance(seat) < 1e-9, "on the seat");
    assert!(drain(l).contains(&ToClient::Seat(Some((seat.to_array(), stood.to_array())))), "told it sits");
    l.send(ToServer::Steps { first: 2, inputs: (2..40).map(|k| inp(k, false)).collect() });
    for _ in 0..16 {
        s.tick();
    }
    assert_eq!(s.clients[0].acked, 39);
    assert!(s.clients[0].phys.pos.distance(seat) < 1e-9, "walking moves it nowhere");
    l.send(ToServer::Steps { first: 40, inputs: vec![inp(40, true)] });
    s.tick();
    s.tick();
    assert!(s.clients[0].phys.pos.distance(stood) < 1e-9, "stood up where it stood");
    assert!(drain(l).contains(&ToClient::Seat(None)));
}

/// Seated (the review of sit-on-a-chair): a second sit keeps where it stood; the seat goes, and the player is saved
/// standing, when the chair is dug, it is put elsewhere or it dies; Seat is told before the step's You; a stand point
/// walled up since stands it on the chair.
#[test]
fn a_seat_keeps_its_stand_point_and_ends_when_it_must() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    let chair = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    // (room over the chair to stand on it: the land may rise there)
    for (di, dj, dl) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (1..=3).map(move |l| (i, j, l)))) {
        s.world.set_block(Block { pos: chair.pos + glam::IVec3::new(di, dj, dl), ..chair }, AIR);
    }
    s.world.set_block(chair, BLOCKS.id("chair"));
    let t0 = s.world.time;
    let inp = |k: u32, jump: bool| Input { fwd: [1.0, 0.0, 0.0], jump, t: t0 + k as f64 * phys::DT, ..Default::default() };
    let mut k = 1;
    let mut step = |s: &mut Server, jump: bool| {
        l.send(ToServer::Steps { first: k, inputs: vec![inp(k, jump)] });
        k += 1;
        s.tick();
    };
    step(&mut s, false);
    let stood = s.clients[0].phys.pos;
    l.send(ToServer::Use(chair));
    s.tick();
    l.send(ToServer::Use(chair));
    s.tick();
    assert_eq!(s.clients[0].seat.map(|x| x.1), Some(stood), "a second sit keeps where it stood");
    // saved seated: saved where it stood, not in the chair
    assert_eq!(saved(&s.clients[0]).pos, stood.to_array());
    // the jump: Seat(None) is told before the You that stands it
    drain(l);
    step(&mut s, true);
    let got = drain(l);
    let (seat_at, you_at) = (got.iter().position(|m| *m == ToClient::Seat(None)), got.iter().position(|m| matches!(m, ToClient::You { .. })));
    assert!(seat_at.is_some() && seat_at < you_at, "Seat before You: {seat_at:?} {you_at:?}");
    // the stand point walled up since: it stands on the chair
    l.send(ToServer::Use(chair));
    s.tick();
    let wall = s.world.block_at(stood + phys::up(&s.world, stood) * 0.5);
    s.world.set_block(wall, BLOCKS.id("stone"));
    step(&mut s, true);
    assert_eq!(s.clients[0].seat, None);
    let (_, _, g) = s.world.grid_at(s.clients[0].phys.pos);
    assert!(!phys::blocked(&s.world, s.clients[0].phys.pos) && (g.z - (chair.pos.z as f64 + 1.0)).abs() < 0.01, "on the chair, not in the stone: {g:?}");
    s.world.set_block(wall, AIR);
    // the chair dug while seated: it stands and falls as ever
    l.send(ToServer::Move { pos: stood.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Use(chair));
    s.tick();
    assert!(s.clients[0].seat.is_some());
    s.world.set_block(chair, AIR);
    step(&mut s, false);
    assert_eq!(s.clients[0].seat, None, "no chair, no seat");
    // put elsewhere (a teleport) while seated
    s.world.set_block(chair, BLOCKS.id("chair"));
    l.send(ToServer::Use(chair));
    s.tick();
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    assert_eq!(s.clients[0].seat, None, "put elsewhere, no seat");
    // dead while seated
    l.send(ToServer::Move { pos: stood.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Use(chair));
    s.tick();
    assert!(s.clients[0].seat.is_some());
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    step(&mut s, false);
    assert_eq!(s.clients[0].seat, None, "dead, no seat");
}

/// An open wooden door is knocked off by a falling block as one door, its other half with it (the review of
/// one-wooden-door: the top was knocked off, then the sand fell on into the lower half for a second door).
#[test]
fn an_open_door_knocked_off_by_sand_drops_one_door() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let (open, open_top, sand) = (BLOCKS.id("open wooden door"), BLOCKS.id("open wooden door top"), BLOCKS.id("sand"));
    let at = |dl: i32| Block { pos: dirt.pos + glam::IVec3::new(2, 0, dl), ..dirt };
    for dl in 1..=6 {
        s.world.set_block(at(dl), AIR);
    }
    s.world.set_block(at(0), BLOCKS.id("stone"));
    s.world.set_block(at(1), open);
    s.world.set_block(at(2), open_top);
    s.world.set_block(at(5), sand);
    s.falls.wake(&s.world, at(5));
    for _ in 0..60 {
        s.tick();
    }
    assert_eq!((s.world.block(at(1)), s.world.block(at(2))), (sand, AIR));
    let door = BLOCKS.id("wooden door");
    let lying: u32 = lying(&s).iter().flatten().filter(|st| st.item == door).map(|st| st.n as u32).sum();
    assert_eq!(lying, 1, "one door knocked off");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// An old save's doors (ADR 0213 before one-wooden-door): a block table naming `door` and `open door` loads as the
/// wooden door, and doors stacked one high each swing alone (no top half: no partner).
#[test]
fn an_old_saves_one_high_doors_load_and_swing_alone() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let (door, open) = (BLOCKS.id("wooden door"), BLOCKS.id("open wooden door"));
    let low = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    let high = Block { pos: low.pos + glam::IVec3::Z, ..low };
    s.world.set_block(low, door);
    s.world.set_block(high, door);
    let mut save = s.snapshot();
    for (id, name) in &mut save.blocks {
        if *id == door {
            *name = "door".into();
        } else if *id == open {
            *name = "open door".into();
        }
    }
    let back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert_eq!((back.world.block(low), back.world.block(high)), (door, door));
    l.send(ToServer::Use(low));
    s.tick();
    assert_eq!((s.world.block(low), s.world.block(high)), (open, door), "the lower swings alone");
}

fn under_of(b: Block) -> Block {
    Block { pos: b.pos - glam::IVec3::Z, ..b }
}

/// The workbench (ADR 0140): the grid's cells outside the 2 x 2 take nothing until the player uses
/// a workbench within `BENCH_REACH` (a use from too far, or of another block, opens nothing); there a pick is
/// made in the far column. Walking away puts the cells back into the pack and the far column refuses again.
#[test]
fn the_bench_cells_count_only_at_a_workbench() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let bench = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    s.world.set_block(bench, BLOCKS.id("workbench"));
    l.send(ToServer::Chat("/give copper_pick_head 1".into()));
    l.send(ToServer::Chat("/give stick 1".into()));
    s.tick();
    let far = |s: &Server| (s.clients[0].slots[items::CRAFT_AT + 2], s.clients[0].slots[items::CRAFT_AT + 5]);
    shift(&mut s, l, 0, items::CRAFT_AT + 2, 1);
    assert_eq!(far(&s), (None, None), "no bench open: the far column takes nothing");
    // a use of another block, or of the bench from too far, opens nothing
    l.send(ToServer::Use(under));
    s.tick();
    shift(&mut s, l, 0, items::CRAFT_AT + 2, 1);
    assert_eq!(far(&s), (None, None));
    let away = pole + DVec3::X * 20.0;
    l.send(ToServer::Move { pos: away.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Use(bench));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    shift(&mut s, l, 0, items::CRAFT_AT + 2, 1);
    assert_eq!(far(&s), (None, None), "used from 20 m: nothing opened");
    // at the bench: the head over the stick in the far column makes a pick
    l.send(ToServer::Use(bench));
    s.tick();
    shift(&mut s, l, 0, items::CRAFT_AT + 2, 1);
    shift(&mut s, l, 1, items::CRAFT_AT + 5, 1);
    assert_eq!(far(&s), (Some(Stack::new(id("copper pick head"), 1)), Some(Stack::new(id("stick"), 1))));
    l.send(ToServer::Craft { recipe: "copper pick".into(), n: 1 });
    s.tick();
    assert_eq!(held(&s.clients[0].slots), vec![(id("copper pick"), 1)]);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // walking away: what lies in the cells goes back into the pack, and the far column refuses again
    l.send(ToServer::Chat("/give stick 2".into()));
    s.tick();
    let k = (0..items::HOTBAR).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == id("stick"))).unwrap();
    shift(&mut s, l, k, items::CRAFT_AT + 8, 2);
    assert_eq!(s.clients[0].slots[items::CRAFT_AT + 8], Some(Stack::new(id("stick"), 2)));
    l.send(ToServer::Move { pos: away.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    assert_eq!((engine::recipes::grid(&s.clients[0].slots), items::count(&s.clients[0].slots, id("stick"))), ([None; items::CRAFT], 2));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    shift(&mut s, l, k, items::CRAFT_AT + 2, 1);
    assert_eq!(far(&s), (None, None), "the bench closed when it was left");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// What lies in the grid's cells is never lost (ADR 0140): closing the screen puts it back into
/// the pack, what does not fit at the feet; so does a death and a leave; a save keeps it in the cells and the
/// join after puts it into the pack; a save from before the grid (37 slots) loads with empty cells.
#[test]
fn the_cells_go_back_on_close_death_and_leaving_and_a_save_keeps_them() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    let (stick, flint, log) = (id("stick"), id("flint"), id("oak log"));
    let (pole, _) = on_land(&s);
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/give stick 5".into()));
    s.tick();
    let cell = |s: &Server, k: usize| s.clients[0].slots[items::CRAFT_AT + k];
    // close: back into the pack
    shift(&mut s, l, 0, items::CRAFT_AT, 5);
    assert_eq!((cell(&s, 0), items::count(&s.clients[0].slots, stick)), (Some(Stack::new(stick, 5)), 0));
    l.send(ToServer::Close);
    s.tick();
    assert_eq!((cell(&s, 0), items::count(&s.clients[0].slots, stick)), (None, 5));
    // close with a full pack: the sticks at the feet, nothing lost
    shift(&mut s, l, 0, items::CRAFT_AT + 3, 5);
    for k in items::usable(&s.clients[0].slots.clone()) {
        s.clients[0].slots[k] = Some(Stack::new(flint, 16));
        *s.item_made.entry(flint).or_default() += 16;
    }
    l.send(ToServer::Close);
    s.tick();
    let lying = |s: &Server, m: u16| lying(s).iter().flatten().filter(|x| x.item == m).map(|x| x.n as u32).sum::<u32>();
    assert_eq!((cell(&s, 3), lying(&s, stick)), (None, 5));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a death: the cells into the pack at once (the pack lies where it fell after the respawn, ADR 0040)
    for k in items::usable(&s.clients[0].slots.clone()) {
        s.clients[0].slots[k] = None;
        *s.item_made.entry(flint).or_default() -= 16;
    }
    l.send(ToServer::Chat("/give oak_log 4".into()));
    s.tick();
    shift(&mut s, l, 0, items::CRAFT_AT + 4, 4);
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    assert!(s.clients[0].vitals.dead.is_some());
    assert_eq!((cell(&s, 4), items::count(&s.clients[0].slots, log)), (None, 4));
    l.send(ToServer::Respawn);
    s.tick();
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a save with logs in a cell keeps them there; the join after puts them into the pack
    l.send(ToServer::Chat("/give oak_log 3".into()));
    s.tick();
    shift(&mut s, l, 0, items::CRAFT_AT + 1, 3);
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!(save.players[0].slots[items::CRAFT_AT + 1], Some(Stack::new(log, 3)));
    let (tx, rx) = channel();
    let mut back = Server::from_save(save, rx);
    assert!(back.item_ledger().is_empty(), "{:?}", back.item_ledger());
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello("ape".into()));
    back.tick();
    assert_eq!((back.clients[0].slots[items::CRAFT_AT + 1], items::count(&back.clients[0].slots, log)), (None, 3));
    assert!(back.item_ledger().is_empty(), "{:?}", back.item_ledger());
    // a leave: into the pack before the save remembers it
    shift(&mut s, l, 0, items::CRAFT_AT, 3);
    drop(links);
    s.tick();
    assert_eq!((s.absent["ape"].slots[items::CRAFT_AT], items::count(&s.absent["ape"].slots, log)), (None, 3));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a save from before the two rows without a pack (bugs/2026-11-28_22-33-58): 46 slots, the grid's cells at 37;
    // its rows and cells keep what they held
    let mut old = s.snapshot();
    let p = &mut old.players[0].slots;
    p.truncate(items::HOTBAR + 1);
    p.resize(46, None);
    (p[0], p[37 + 1]) = (Some(Stack::new(log, 1)), Some(Stack::new(log, 2)));
    let back = Server::from_save(old, channel().1);
    let got = &back.absent["ape"].slots;
    assert_eq!((got.len(), got[0], got[items::CRAFT_AT + 1]), (items::SLOTS, Some(Stack::new(log, 1)), Some(Stack::new(log, 2))));
    // a save from before the grid: 37 slots, the cells empty
    let mut old = s.snapshot();
    old.players[0].slots.truncate(37);
    let back = Server::from_save(old, channel().1);
    assert_eq!((back.absent["ape"].slots.len(), items::count(&back.absent["ape"].slots, log)), (items::SLOTS, 3));
    assert!(back.item_ledger().is_empty(), "{:?}", back.item_ledger());
}

/// Each copper tool (draft ADR recipe-list-and-copper-tools) digs a block of its kind in `hardness / speed`
/// and wears a use; the pick takes copper (grade 2) whole, and a tool's last use leaves a stick in its slot,
/// the ledger exact. A save keeps the crafted tools and their wear.
#[test]
fn copper_tools_dig_their_kind_take_copper_and_leave_a_stick() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    let cell = over_dirt(&mut s, l);
    let one = Shape::one(cell);
    let mut seq = 0;
    let mut dig = |s: &mut Server, secs: f32| {
        seq += 1;
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, secs);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        l.send(ToServer::Dig(None));
        drain(l).contains(&ToClient::Done { seq, ok: true })
    };
    let kinds = [("copper pick", "granite"), ("copper axe", "log"), ("copper shovel", "dirt"), ("copper knife", "shrub")];
    for (tool, _) in kinds {
        l.send(ToServer::Chat(format!("/give {}", tool.replace(' ', "_"))));
    }
    s.tick();
    for (k, (tool, block)) in kinds.into_iter().enumerate() {
        let t = ITEMS.get(ITEMS.named(tool).unwrap()).unwrap().tool.clone().unwrap();
        l.send(ToServer::Hand(k as u8));
        s.world.set_block(cell, BLOCKS.id(block));
        let (hand, with) = (edit::dig_time(&s.world, &one), edit::dig_time_with(&s.world, &one, Some(&t)));
        assert!((with - hand / 4.0).abs() < 1e-4, "{tool} on {block}: {with} s against {hand} s");
        assert!(dig(&mut s, with * 1.1) && s.world.block(cell) != BLOCKS.id(block), "{tool} digs {block} in its time");
        assert_eq!(s.clients[0].slots[k].map(|x| (x.item, x.payload)), Some((ITEMS.named(tool).unwrap(), 1)), "{tool} wore a use");
        s.world.set_block(cell, AIR);
    }
    // the pick takes copper whole, and its last use leaves a stick
    let pick = ITEMS.get(ITEMS.named("copper pick").unwrap()).unwrap().tool.clone().unwrap();
    l.send(ToServer::Hand(0));
    let copper = BLOCKS.id("copper");
    s.world.set_block(cell, copper);
    let need = edit::dig_time_with(&s.world, &one, Some(&pick)) * 1.1;
    assert!(dig(&mut s, need));
    let piled = lying(&s).iter().flatten().filter(|x| x.item == copper).count();
    assert_eq!(piled, 1, "copper lies dug");
    s.clients[0].slots[0].as_mut().unwrap().payload = pick.uses as u64 - 1;
    s.world.set_block(cell, BLOCKS.id("granite"));
    let need = edit::dig_time_with(&s.world, &one, Some(&pick)) * 1.1;
    assert!(dig(&mut s, need));
    let stick = ITEMS.named("stick").unwrap();
    assert_eq!(s.clients[0].slots[0], Some(Stack::new(stick, 1)), "worn away, the stick left");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a save keeps the tools and their wear
    let kept: Vec<Slot> = s.clients[0].slots.clone();
    drop(links);
    s.tick();
    let path = std::env::temp_dir().join(format!("technoape-copper-{}.sav", std::process::id()));
    s.snapshot().write(&path).unwrap();
    let back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(back.absent["ape"].slots, kept);
}

#[test]
fn a_half_dug_block_waits_five_seconds_for_its_digger() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let one = Shape::one(dirt);
    let need = edit::dig_time(&s.world, &one);
    let other = Shape::one(Block { pos: dirt.pos + glam::IVec3::X, ..dirt });
    // half, a look elsewhere for 2 s, back for the other half: dug
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    wait(&mut s, need * 0.5);
    l.send(ToServer::Dig(Some(other)));
    s.tick();
    wait(&mut s, 2.0);
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    wait(&mut s, need * 0.5);
    l.send(ToServer::Edit { seq: 1, shape: one, material: AIR, put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }));
    // half, let go for longer than DIG_KEEP_S: it starts over
    let below = Block { pos: dirt.pos - glam::IVec3::Z, ..dirt };
    s.world.set_block(below, BLOCKS.id("dirt"));
    let next = Shape::one(below);
    l.send(ToServer::Dig(Some(next)));
    s.tick();
    wait(&mut s, need * 0.6);
    l.send(ToServer::Dig(None));
    s.tick();
    wait(&mut s, edit::DIG_KEEP_S + 1.0);
    l.send(ToServer::Dig(Some(next)));
    s.tick();
    wait(&mut s, need * 0.4);
    l.send(ToServer::Edit { seq: 2, shape: next, material: AIR, put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 2, ok: false }));
}

#[test]
fn a_dig_held_on_nothing_gathers_no_time_and_a_leaver_s_cracks_end() {
    let (mut s, mut links) = server_with(2);
    let dirt = over_dirt(&mut s, &links[0]);
    let air = Block { pos: dirt.pos + glam::IVec3::Z, ..dirt };
    assert_eq!(s.world.block(air), AIR);
    // held on the air, then a block lands there: it takes its whole time from then
    links[0].send(ToServer::Dig(Some(Shape::one(air))));
    s.tick();
    wait(&mut s, 2.0);
    s.world.set_block(air, BLOCKS.id("dirt"));
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(air), material: AIR, put: None });
    s.tick();
    assert!(drain(&links[0]).contains(&ToClient::Done { seq: 1, ok: false }));
    // the other player sees a dig, and its end when the digger leaves
    links[0].send(ToServer::Dig(Some(Shape::one(dirt))));
    s.tick();
    let id = s.clients[0].player.id;
    assert!(drain(&links[1]).iter().any(|m| matches!(m, ToClient::Digging { id: d, at: Some(_) } if *d == id)));
    drop(links.remove(0));
    s.tick();
    assert!(drain(&links[0]).contains(&ToClient::Digging { id, at: None }));
}

/// A save from before ADR 0041 moved Luna's grid and the inertial frame in the shared coordinates (version 5
/// and older): a player on Luna is moved with it, one in space goes to the spawn, keeping what it held; in a
/// save of this version the same places are left alone.
#[test]
fn players_of_a_save_before_the_frames_moved_are_moved_with_them() {
    let (s, _links) = server_with(0);
    let mut save = s.snapshot();
    let player = |name: &str, at: DVec3| save::Saved {
        name: name.into(), pos: at.to_array(), fwd: [1.0, 0.0, 0.0], creative: false, slots: items::from_counts(&[(2, 5)]), water: 0, vitals: Default::default(), marks: Default::default(), journal: Vec::new(),
    };
    let on_luna = engine::world::OLD_MOON_AT + DVec3::Y * 30.0;
    let in_space = DVec3::new(500.0, 0.0, -1.0e6);
    save.players = vec![player("luna", on_luna), player("space", in_space)];
    let at = |sv: &Server, name: &str| DVec3::from(sv.absent[name].pos);
    let now = Server::from_save(save.clone(), channel().1);
    assert_eq!((at(&now, "luna"), at(&now, "space")), (on_luna, in_space), "this version's save is left alone");
    save.version = 5;
    let old = Server::from_save(save, channel().1);
    assert_eq!(at(&old, "luna"), on_luna - engine::world::OLD_MOON_AT + engine::world::MOON_AT);
    assert_eq!((at(&old, "space"), held(&old.absent["space"].slots)), (old.spawn(), vec![(2, 5)]));
}

#[test]
fn a_saved_player_comes_back_with_what_it_held() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let ground = s.world.bodies[0].centre + DVec3::Z * s.world.bodies[0].height(DVec3::Z);
    let deep = s.world.block_at(ground - DVec3::Z * 6.0);
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: (ground + DVec3::Z).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    // stone by hand gives nothing (ADR 0034): the stone it holds is given, and the dig still changes the world
    l.send(ToServer::Chat("/give stone 1".into()));
    l.send(ToServer::Creative(true));
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(deep), material: AIR, put: None });
    l.send(ToServer::Creative(false));
    s.tick();
    drop(links); // the player leaves; the server keeps it by name
    s.tick();
    assert_eq!(s.players(), 0);
    let path = std::env::temp_dir().join(format!("technoape-test-{}.sav", std::process::id()));
    s.snapshot().write(&path).unwrap();
    let (tx, rx) = channel();
    let mut back = Server::from_save(Save::read(&path).unwrap(), rx);
    std::fs::remove_file(&path).unwrap();
    assert_eq!((back.world.hash(), back.snapshot()), (s.world.hash(), s.snapshot()));
    let rec = path.with_extension("rec");
    back.record(&rec).unwrap();
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello("ape".into()));
    back.tick();
    let got = drain(&c);
    // a recording of a server that began from a save replays from that save
    for _ in 0..40 {
        back.tick();
    }
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert_eq!((r.diverged, r.checks, r.server.world.hash()), (None, 2, back.world.hash()));
    assert!(invs(&got).contains(&vec![(BLOCKS.id("stone"), 1)]), "{got:?}");
    assert!(DVec3::from_array(back.clients[0].player.pos).distance(ground + DVec3::Z) < 0.01);
    assert!(Save::from_bytes(b"not a save").is_err());
}

/// The grid follows from the generation (ADR 0131, `world::CONFORMAL`): a world of 13 on is on the conformal grid (every
/// generation still played, ADR 0470); a client told the generation builds the server's grid (the same block at the
/// same place, the same ground), and a save and its reload keep it.
#[test]
fn the_grid_follows_the_generation_through_the_welcome_and_the_save() {
    use engine::world::{grid_warp, GENERATION, OLDEST};
    for gen in [OLDEST, GENERATION] {
        let (tx, rx) = channel();
        let mut s = Server::baked_warp(256, 64, 3, 0.0, gen, rx);
        let (c, sv) = local();
        tx.send(sv).unwrap();
        s.tick();
        let (seed, bodies, told) = drain(&c)
            .into_iter()
            .find_map(|m| match m {
                ToClient::Welcome { seed, bodies, gen, .. } => Some((seed, bodies, gen)),
                _ => None,
            })
            .expect("a welcome");
        assert_eq!(told, gen);
        // as the client does on a welcome (lib.rs): every body of its size and map, by the generation told
        let rows = engine::bodies::of(told);
        let list = bodies.iter().enumerate().map(|(i, &(n, _))| (n, (i == 0).then(|| engine::bake::get_at(seed, n, told)))).collect();
        let w = World::of(rows, list, seed, 0.0, told);
        let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
        for (k, b) in s.world.bodies.iter().enumerate() {
            assert_eq!(b.warp, grid_warp(gen), "generation {gen}: body {k}'s warp");
            assert_eq!((w.bodies[k].warp, back.world.bodies[k].warp), (b.warp, b.warp), "generation {gen}: body {k}: the client's and the reload's warp");
        }
        // the same place is the same block, the same ground under it, on the server, the client and the reload
        let b = &s.world.bodies[0];
        let n = b.n as f64;
        for (f, i, j) in [(0, n / 2.0, n / 2.0), (1, n - 0.7, n / 2.0), (2, n * 0.8, n * 0.3), (4, 3.3, 2.6)] {
            let d = b.dir(f, i, j);
            let p = b.centre + d * b.top(d);
            let at = s.world.block_at(p);
            assert_eq!((w.block_at(p), back.world.block_at(p)), (at, at), "generation {gen}: at face {f} ({i}, {j})");
            assert_eq!((w.block(at), back.world.block(at)), (s.world.block(at), s.world.block(at)));
            assert_eq!(w.bodies[0].col_height(at.face, at.pos.x, at.pos.y).to_bits(), b.col_height(at.face, at.pos.x, at.pos.y).to_bits());
        }
        assert_eq!(back.world.hash(), s.world.hash(), "generation {gen}: the reload is the same world");
    }
}

/// A recording from the seed replays by the generation it was made by (ADR 0152; ADR 0160-generation-number-and-arc-basalt),
/// the oldest still played and the newest (ADR 0470); a dig in each at the same cell.
#[test]
fn a_recording_replays_with_its_generation() {
    for gen in [engine::world::OLDEST, engine::world::GENERATION] {
        let (tx, rx) = channel();
        let mut s = Server::baked_warp(256, 64, 3, 0.0, gen, rx);
        let rec = std::env::temp_dir().join(format!("technoape-test-{}-{gen}.rec", std::process::id()));
        s.record(&rec).unwrap();
        let (c, sv) = local();
        tx.send(sv).unwrap();
        let b = &s.world.bodies[0];
        let ground = b.centre + b.spawn * b.top(b.spawn);
        let deep = s.world.block_at(ground - b.spawn * 3.0);
        c.send(ToServer::Move { pos: (ground + b.spawn).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        c.send(ToServer::Creative(true));
        c.send(ToServer::Edit { seq: 1, shape: Shape::one(deep), material: AIR, put: None });
        for _ in 0..41 {
            s.tick();
        }
        assert_eq!(s.world.block(deep), AIR);
        let r = replay(&rec, None).unwrap();
        std::fs::remove_file(&rec).unwrap();
        assert_eq!((r.diverged, r.server.world.bodies[0].gen, r.server.world.bodies[0].mantle, r.server.world.hash()), (None, gen, s.world.bodies[0].mantle, s.world.hash()), "generation {gen}");
    }
}

/// A player digs an ore body out (ADR 0063, ore-budget.md "Checks"): its ledger goes from the count to zero,
/// and the recount from the edits (the soak's check) agrees.
#[test]
fn a_player_digs_an_ore_body_out_and_its_ledger_reaches_zero() {
    use engine::ore::{OreBody, MINERALS};
    let mut world = World::new(256, 32, 1);
    let b0 = &world.bodies[0];
    let top = world.air_over_ground(0, DVec3::Z);
    let ground = b0.centre + b0.dir(top.face as usize, top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5) * b0.col_height(top.face, top.pos.x, top.pos.y);
    let kind = MINERALS.kinds.iter().position(|k| k.name == "lead pocket").unwrap() as u16;
    let lump = OreBody { kind, face: top.face, at: DVec3::new(top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5, top.pos.z as f64 - 6.0), a: 2.5, b: 2.5, h: 2.0, angle: 0.0 };
    world.body_mut(0).set_ores(vec![lump]);
    let (tx, rx) = channel();
    let mut s = Server::with_world(world, 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let cells = engine::ore::cells(&s.world.bodies[0], 0);
    assert!(s.ore_open == vec![cells.len() as i64] && cells.len() > 20, "{:?} for {} cells", s.ore_open, cells.len());
    l.send(ToServer::hello("miner".into()));
    l.send(ToServer::Move { pos: (ground + (ground - s.world.bodies[0].centre).normalize()).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Creative(true));
    // from the top down, so every cell is reached through the hole over it
    let mut order = cells.clone();
    order.sort_by_key(|c| -c.z);
    for (k, c) in order.iter().enumerate() {
        l.send(ToServer::Edit { seq: k as u32 + 1, shape: Shape::one(Block { body: 0, face: top.face, pos: *c }), material: AIR, put: None });
    }
    s.tick();
    assert_eq!((s.world.ore_left.clone(), s.ore_ledger()), (Some(vec![0]), vec![]), "dug out");
}

/// Prospecting (ADR 0138): the flint pick struck on rock over a lead lump 3.5 m down
/// answers that player "lead: strong" and costs a use; a strike sooner than a second after is not answered and
/// costs nothing; soil and creative answer nothing; a body the ledger has dug out leaves the rock ringing empty.
#[test]
fn a_prospecting_strike_hears_the_ore_below_and_costs_a_use() {
    use engine::ore::{OreBody, MINERALS};
    let mut world = World::new(256, 32, 1);
    let b0 = &world.bodies[0];
    let top = world.air_over_ground(0, DVec3::Z);
    let ground = b0.centre + b0.dir(top.face as usize, top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5) * b0.col_height(top.face, top.pos.x, top.pos.y);
    let kind = MINERALS.kinds.iter().position(|k| k.name == "lead pocket").unwrap() as u16;
    let lump = OreBody { kind, face: top.face, at: DVec3::new(top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5, top.pos.z as f64 - 6.0), a: 2.5, b: 2.5, h: 2.0, angle: 0.0 };
    world.body_mut(0).set_ores(vec![lump]);
    let (tx, rx) = channel();
    let mut s = Server::with_world(world, 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::hello("prospector".into()));
    l.send(ToServer::Move { pos: (ground + (ground - s.world.bodies[0].centre).normalize()).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let cell = Block { pos: top.pos - glam::IVec3::Z, ..top };
    s.world.set_block(cell, BLOCKS.id("granite"));
    l.send(ToServer::Chat("/give flint_pick 1".into()));
    l.send(ToServer::Hand(0));
    s.tick();
    drain(&l);
    let axe = ITEMS.named("flint pick").unwrap();
    let uses = ITEMS.get(axe).unwrap().tool.as_ref().unwrap().uses;
    let strike = |s: &mut Server| {
        l.send(ToServer::Strike(cell));
        s.tick();
        drain(&l).into_iter().filter_map(|m| if let ToClient::Prospect(v, ..) = m { Some(v) } else { None }).collect::<Vec<_>>()
    };
    let lead = vec![("lead".to_string(), 2u8)];
    assert_eq!(strike(&mut s), vec![lead.clone()]);
    wait(&mut s, 0.5);
    assert!(strike(&mut s).is_empty(), "a second strike within the second is not answered");
    wait(&mut s, 0.6);
    assert_eq!(strike(&mut s), vec![lead]);
    let left = |s: &Server| items::left(s.clients[0].slots.iter().flatten().copied().find(|x| x.item == axe));
    assert_eq!(left(&s), Some(uses - 2), "a use a strike answered");
    s.world.set_block(cell, BLOCKS.id("dirt"));
    wait(&mut s, 1.1);
    assert!(strike(&mut s).is_empty(), "soil is not struck");
    s.world.set_block(cell, BLOCKS.id("granite"));
    s.world.ore_left = Some(vec![s.ore_open[0] / 2 - 1]);
    wait(&mut s, 1.1);
    assert_eq!(strike(&mut s), vec![vec![("lead".to_string(), 1u8)]], "over half mined: a band weaker");
    s.world.ore_left = Some(vec![0]);
    wait(&mut s, 1.1);
    assert_eq!(strike(&mut s), vec![vec![]], "dug out: the rock rings empty");
    l.send(ToServer::Creative(true));
    wait(&mut s, 1.1);
    assert!(strike(&mut s).is_empty(), "creative does not prospect");
    assert_eq!(left(&s), Some(uses - 4));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Rubber (the developer, 2026-12-09): a knife struck on a standing rubber tree's log taps a latex into the pack and
/// wears a use; the tree stays; one tap every `items::TAP_WAIT_S`; another log, or another tool, gives nothing.
#[test]
fn a_knife_taps_latex_from_a_rubber_log() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::hello("tapper".into()));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let log = Block { pos: under.pos + glam::IVec3::X, ..under };
    s.world.set_block(log, BLOCKS.id("rubber log"));
    l.send(ToServer::Chat("/give flint_knife 1".into()));
    l.send(ToServer::Hand(0));
    s.tick();
    let (knife, latex) = (ITEMS.named("flint knife").unwrap(), ITEMS.named("latex").unwrap());
    let uses = ITEMS.get(knife).unwrap().tool.as_ref().unwrap().uses;
    let tap = |s: &mut Server| {
        l.send(ToServer::Strike(log));
        s.tick();
        items::count(&s.clients[0].slots, latex)
    };
    assert_eq!(tap(&mut s), 1, "a latex");
    assert_eq!(s.world.block(log), BLOCKS.id("rubber log"), "the tree stays");
    assert_eq!(tap(&mut s), 1, "not again at once");
    wait(&mut s, items::TAP_WAIT_S as f32 + 0.1);
    assert_eq!(tap(&mut s), 2);
    let left = items::left(s.clients[0].slots.iter().flatten().copied().find(|x| x.item == knife));
    assert_eq!(left, Some(uses - 2), "a use a tap");
    s.world.set_block(log, BLOCKS.id("oak log"));
    wait(&mut s, items::TAP_WAIT_S as f32 + 0.1);
    assert_eq!(tap(&mut s), 2, "an oak gives none");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Ore samples (ADR 0138): a sample lying over a body is taken by hand like any
/// pick-up, once; the ore ledger does not move, and the items' ledger counts the sample as made.
#[test]
fn an_ore_sample_is_taken_once_and_the_ore_ledger_holds() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let open = s.world.ore_left.clone();
    let (at, row) = {
        let b = &s.world.bodies[0];
        b.ores.iter().filter_map(|o| Some((o, engine::clutter::SAMPLES[o.kind as usize]?))).find_map(|(o, row)| {
            o.columns().find_map(|(i, j)| {
                let tile = b.tile(o.face, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
                let (z, _, _) = engine::clutter::ground(b, &tile, o.face, i, j)?;
                let at = Block { body: 0, face: o.face, pos: glam::IVec3::new(i, j, z) };
                engine::clutter::pickup_at(&s.world, at, 0.0).filter(|t| t.row == row).map(|_| (at, row))
            })
        }).expect("a sample over a body")
    };
    let item = engine::clutter::CLUTTER[row].item().unwrap().0;
    let b = &s.world.bodies[0];
    let up = b.dir(at.face as usize, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5);
    let pos = b.centre + up * (b.layer_r(at.pos.z as f64) + 0.5) + up.any_orthonormal_vector() * 1.5;
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Take { seq: 1, at });
    l.send(ToServer::Take { seq: 2, at });
    s.tick();
    let got = drain(&l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }) && got.contains(&ToClient::Done { seq: 2, ok: false }), "{got:?}");
    assert_eq!(items::count(&s.clients[0].slots, item), 1);
    assert_eq!(s.world.ore_left, open, "a sample holds no ore");
    assert!(s.ore_ledger().is_empty() && s.item_ledger().is_empty(), "{:?} {:?}", s.ore_ledger(), s.item_ledger());
}

/// Fallen leaves are broken by hand (the developer, 2026-12-01): a take removes them for the year, saved as taken
/// as a pick-up is, and gives nothing.
#[test]
fn fallen_leaves_break_and_give_nothing() {
    use engine::clutter::{pickup_at, CLUTTER};
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let leaves = CLUTTER.iter().position(|r| r.name == "fallen leaves").unwrap();
    let year = s.world.sky.year;
    let found = {
        let b = &s.world.bodies[0];
        let (f, si, sj) = b.locate(b.spawn);
        let (f, si, sj) = (f as u8, si as i32, sj as i32);
        (-200..=200).flat_map(|a| (-200..=200).map(move |c| (si + a, sj + c))).find_map(|(i, j)| {
            let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
            let (z, _, _) = engine::clutter::ground(b, &tile, f, i, j)?;
            let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
            // an autumn time of this column's hemisphere
            let t = (0..8).map(|k| (k as f64 + 0.5) * year / 8.0).find(|&t| engine::clutter::season(b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5), t, year) == 2)?;
            // (no grass on the column: that is cut by the next take, ADR 0385)
            let bare = engine::clutter::thing_at(&s.world, at, t, engine::clutter::VEGETATION[2], true, |_, _| false).is_none();
            pickup_at(&s.world, at, t).filter(|th| th.row == leaves && bare).map(|_| (at, t))
        })
    };
    let (at, t) = found.expect("fallen leaves near the spawn in autumn");
    s.world.time = t;
    let b = &s.world.bodies[0];
    let up = b.dir(at.face as usize, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5);
    let pos = b.centre + up * (b.layer_r(at.pos.z as f64) + 0.5) + up.any_orthonormal_vector() * 1.5;
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let before = s.clients[0].slots.clone();
    l.send(ToServer::Take { seq: 1, at });
    l.send(ToServer::Take { seq: 2, at });
    s.tick();
    let got = drain(&l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }) && got.contains(&ToClient::Done { seq: 2, ok: false }), "broken once: {got:?}");
    assert_eq!(s.clients[0].slots, before, "fallen leaves give nothing");
    assert!(s.taken.contains_key(&key(at)), "saved as taken");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Things on the ground aimed at by their own faces (ADR 0144): a take aimed past a pick-up, at the
/// ground beside it, names a cell where nothing lies and the server refuses it; one aimed at it takes it.
#[test]
fn a_take_aimed_at_a_thing_takes_it_and_one_aimed_past_it_does_not() {
    use engine::clutter::{aim_thing, pickup_at, Still, CLUTTER};
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let pal = engine::palette::Palette::parse(&std::fs::read_to_string(data.join("palette.toml")).unwrap()).unwrap();
    let still = Still::load(&data.join("models"), &data.join("plants"), &pal).0;
    let w = &s.world;
    let b = &w.bodies[0];
    let (f, si, sj) = b.locate(b.spawn);
    let (f, si, sj) = (f as u8, si as i32, sj as i32);
    let mut found = None;
    'search: for (i, j) in (-80..=80).flat_map(|a| (-80..=80).map(move |c| (si + a, sj + c))) {
        let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
        let Some((z, _, _)) = engine::clutter::ground(b, &tile, f, i, j) else { continue };
        let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
        let Some(th) = pickup_at(w, at, 0.0).filter(|th| CLUTTER[th.row].gives.is_some()) else { continue };
        let up = b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5);
        let eye = w.block_centre(at) + up * 1.8 + up.any_orthonormal_vector() * 0.3;
        let mid = engine::clutter::thing_faces(w, &still, at, &th).iter().flatten().sum::<DVec3>() / (engine::clutter::thing_faces(w, &still, at, &th).len() * 3) as f64;
        if aim_thing(w, &still, eye, (mid - eye).normalize(), 8.0, 0.0, 0.0, |_, _| true).map(|a| a.0) != Some(at) {
            continue;
        }
        // past it: the ground of a neighbour column where nothing lies, the block ray's cell before it
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let side = Block { pos: at.pos + glam::IVec3::new(di, dj, 0), ..at };
            let dir = (w.block_centre(side) - up * 0.45 - eye).normalize();
            if pickup_at(w, side, 0.0).is_some() || aim_thing(w, &still, eye, dir, 8.0, 0.0, 0.0, |_, _| true).is_some() {
                continue;
            }
            // (nothing in that cell either: a take there cuts a plant the ray passed beside)
            if let Some((_, before)) = engine::edit::aim(w, eye, dir, 8.0).filter(|(_, b)| engine::clutter::thing_at(w, *b, 0.0, engine::clutter::VEGETATION[engine::clutter::VEGETATION.len() - 1], false, |_, _| true).is_none()) {
                found = Some((at, th, eye - up * engine::phys::EYE, before));
                break 'search;
            }
        }
    }
    let (at, th, feet, past) = found.expect("a pick-up with open ground beside it near the spawn");
    let item = CLUTTER[th.row].item().unwrap().0;
    l.send(ToServer::Move { pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Take { seq: 1, at: past });
    s.tick();
    assert!(drain(&l).contains(&ToClient::Done { seq: 1, ok: false }), "aimed past it: refused");
    assert_eq!(items::count(&s.clients[0].slots, item), 0);
    l.send(ToServer::Take { seq: 2, at });
    s.tick();
    let got = drain(&l);
    assert!(got.contains(&ToClient::Done { seq: 2, ok: true }), "aimed at it: taken");
    assert_eq!(events(&got), vec![Event::Taken { at, row: th.row as u16, by: s.clients[0].player.id }], "a take is an event (ADR 0149)");
    assert_eq!(items::count(&s.clients[0].slots, item), 1);
}

/// What clutter a column holds at time 0, for the plant tests (ADR 0147): its air cell over the ground, a
/// pick-up lying there now, whether a pick-up that gives something lies there in any season, and the plant at the most Vegetation. Columns within `r` of the spawn, near first.
struct Col0 {
    at: Block,
    now: Option<engine::clutter::Thing>,
    any: bool,
    plant: Option<engine::clutter::Thing>,
}
fn columns_near_spawn(s: &Server, r: i32) -> Vec<Col0> {
    use engine::clutter::{pick, pickup_at, plant, CLUTTER, VEGETATION, WADE};
    let w = &s.world;
    let b = &w.bodies[0];
    let seed = b.baked_seed().unwrap();
    let (f, si, sj) = b.locate(b.spawn);
    let (f, si, sj) = (f as u8, si as i32, sj as i32);
    let mut cells: Vec<(i32, i32)> = (-r..=r).flat_map(|a| (-r..=r).map(move |c| (si + a, sj + c))).collect();
    cells.sort_by_key(|&(i, j)| (i - si).pow(2) + (j - sj).pow(2));
    cells
        .into_iter()
        .filter_map(|(i, j)| {
            let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
            let (z, top, biome) = engine::clutter::ground_under(b, &tile, f, i, j, WADE)?;
            let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
            // the first air over the generated ground (not a trunk's cell)
            if w.block(at) != 0 || w.block(Block { pos: at.pos - glam::IVec3::Z, ..at }) != top {
                return None;
            }
            let wet = b.water_at(f, i, j).is_some_and(|w| z as f64 <= w.0);
            let any = !wet && (0..4).any(|k| pick(b, seed, f, i, j, biome, top, k, &tile.trees).is_some_and(|t| CLUTTER[t.row].gives.is_some()));
            let up = b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5);
            let plant = plant(seed, f, i, j, biome, top, engine::clutter::part(up, 0.0, b.year) / 2, VEGETATION[2], &tile.trees).filter(|g| !wet || CLUTTER[g.row].wades);
            Some(Col0 { at, now: pickup_at(w, at, 0.0), any, plant })
        })
        .collect()
}

/// A server with one player standing beside air cell `at`, and that player's link.
fn beside(at_of: impl Fn(&Server) -> Block) -> (Server, Link<ToServer, ToClient>, Block) {
    beside_in(7, |s| Some(at_of(s))).unwrap()
}

/// As `beside` on the world of `seed`, None when `at_of` finds nothing there.
fn beside_in(seed: i32, at_of: impl Fn(&Server) -> Option<Block>) -> Option<(Server, Link<ToServer, ToClient>, Block)> {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, seed, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let at = at_of(&s)?;
    let b = &s.world.bodies[0];
    let up = b.dir(at.face as usize, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5);
    let pos = b.centre + up * (b.layer_r(at.pos.z as f64) + 0.5) + up.any_orthonormal_vector() * 1.5;
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(&l);
    Some((s, l, at))
}

/// A take, a tick: whether the server took or cut, and whether it sent an edit.
fn take_once(s: &mut Server, l: &Link<ToServer, ToClient>, seq: u32, at: Block) -> (bool, bool) {
    l.send(ToServer::Take { seq, at });
    s.tick();
    let got = drain(l);
    (got.contains(&ToClient::Done { seq, ok: true }), got.iter().any(|m| matches!(m, ToClient::Edits(v) if v.iter().any(|e| e.0 == at))))
}

/// The developer, 2026-12-12: what comes to lie in the world is picked up a second later, by anyone; a thrown stack by its
/// thrower after two.
#[test]
fn a_dropped_stack_lies_a_second_before_it_is_taken() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    links[0].send(ToServer::Input(Input::default()));
    s.tick();
    let id = s.clients[0].player.id;
    let dirt = BLOCKS.id("dirt");
    let at = s.world.block_at(s.clients[0].phys.pos + phys::up(&s.world, s.clients[0].phys.pos) * 0.5);
    *s.item_made.entry(dirt).or_default() += 1;
    s.lay(at, vec![Stack::new(dirt, 1)], (0, 0));
    let had = items::count(&s.clients[0].slots, dirt);
    let ticks = (1..100).find(|_| { s.tick(); items::count(&s.clients[0].slots, dirt) > had }).expect("picked up in the end");
    assert!((DROP_WAIT as i32 - 1..=DROP_WAIT as i32 + 2).contains(&ticks), "after {ticks} ticks");
    assert!(waits((id, 100), id, 99) && waits((id, 100), id + 1, 79), "its thrower two seconds, another one");
    assert!(!waits((id, 100), id, 100) && !waits((id, 100), id + 1, 80) && !waits((0, 0), id, 0));
}

/// The tick starts at 0 again on a load: a stack dropped late in a session is taken after a reload too, not hours on.
#[test]
fn a_dropped_stack_is_taken_after_a_reload() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    let dirt = BLOCKS.id("dirt");
    s.tick = 200_000;
    let at = s.world.block_at(s.clients[0].phys.pos + phys::up(&s.world, s.clients[0].phys.pos) * 0.5);
    s.lay(at, vec![Stack::new(dirt, 1)], (0, 0));
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let waits: Vec<_> = back.world.rigid.list.iter().filter_map(|b| b.loose.as_ref()).map(|l| l.wait).collect();
    assert_eq!(waits, [(0, 0)]);
}

/// How many of `item` lie on the ground, with none of it in the first player's slots.
fn fallen(s: &Server, item: u16) -> u32 {
    assert_eq!(items::count(&s.clients[0].slots, item), 0, "in the slots at once");
    lying(s).iter().flatten().filter(|st| st.item == item).map(|st| st.n as u32).sum()
}

/// No plant stands on a column that holds a pick-up in any season (ADR 0147, `clutter::stands`; the mesher draws none
/// there): the cut's air edit would hide the pick-up for good. `c.plant` is the roll's, before that rule: the stone is
/// taken and nothing is left to cut; where the pick-up is out in another season there is nothing now. No plant
/// gives nothing (ADR 0376: no fake clutter).
#[test]
fn no_plant_is_cut_where_a_pick_up_lies() {
    use engine::clutter::CLUTTER;
    // (every plant gives, so a column with a plant is one whose plant gives; `parse` holds it)
    assert!(CLUTTER.iter().filter(|r| r.kind == engine::clutter::Kind::Plant).all(|r| r.item().is_some()), "no fake clutter");
    let gives = |c: &Col0| c.plant.is_some_and(|p| CLUTTER[p.row].item().is_some());
    // the stone under the grass: taken, then the grass is refused
    let (mut s, l, at) = beside(|s| columns_near_spawn(s, 80).into_iter().find(|c| c.now.is_some() && c.any && gives(c)).expect("a pick-up under a plant that gives").at);
    assert_eq!(take_once(&mut s, &l, 1, at), (true, false), "the pick-up is taken");
    assert_eq!(take_once(&mut s, &l, 2, at), (false, false), "no plant stood over it");
    // a pick-up of another season: the plant is refused now
    let (mut s, l, at) = beside(|s| columns_near_spawn(s, 80).into_iter().find(|c| c.now.is_none() && c.any && gives(c)).expect("a plant on a column with a pick-up in another season").at);
    assert_eq!(take_once(&mut s, &l, 1, at), (false, false), "nor where the pick-up is out in another season");
    assert!(s.clients[0].slots.iter().all(|x| x.is_none()), "nothing given");
    // fallen leaves give nothing: they are broken, then the grass over them is cut
    let (mut s, l, at) = beside(|s| columns_near_spawn(s, 80).into_iter().find(|c| c.now.is_some() && !c.any && gives(c)).expect("fallen leaves under a plant").at);
    assert_eq!(take_once(&mut s, &l, 1, at), (true, false), "the leaves are broken");
    assert_eq!(take_once(&mut s, &l, 2, at), (true, true), "the grass over them is cut");
}

/// Reeds standing in water are cut (ADR 0147): the fibre arrives and the water in and around the cell is
/// as it was, nothing woken.
#[test]
fn reeds_in_water_are_cut_and_the_water_is_unchanged() {
    use engine::clutter::CLUTTER;
    // reeds grow only in wetland, rare on the small planet: every face's fresh water columns (asked first:
    // cheap), seed after seed
    let (mut s, l, at) = (1..40)
        .find_map(|seed| {
            beside_in(seed, |s| {
                let w = &s.world;
                let b = &w.bodies[0];
                let n = b.n;
                // (not on a face's edge: `around` below asks the eight columns about it by the face's own numbers)
                (0..6u8)
                    .flat_map(|f| (1..n - 1).flat_map(move |i| (1..n - 1).map(move |j| (f, i, j))))
                    .filter(|&(f, i, j)| b.water_at(f, i, j).is_some_and(|w| w.1 != engine::liquid::SEA))
                    .find_map(|(f, i, j)| {
                        let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
                        let (z, _, _) = engine::clutter::ground_under(b, &tile, f, i, j, engine::clutter::WADE)?;
                        let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
                        let th = engine::clutter::thing_at(w, at, 0.0, engine::clutter::VEGETATION[2], false, |_, _| true)?;
                        (CLUTTER[th.row].wades && b.water_at(f, i, j).is_some_and(|w| (z as f64) < w.0)).then_some(at)
                    })
            })
        })
        .expect("reeds in water");
    // the water in and around the cell, as the game sees it: a stored column's surface, else generation's
    let around = |s: &Server| {
        use engine::liquid::Ground;
        let w = &s.world;
        let g = engine::world::Solid::at(&w.bodies, &w.edits, &w.sky, w.time);
        let mut v = Vec::new();
        for (di, dj) in (-1..=1).flat_map(|a| (-1..=1).map(move |c| (a, c))) {
            let c = engine::world::World::col(Block { pos: at.pos + glam::IVec3::new(di, dj, 0), ..at });
            let (lo, hi) = g.generated(c);
            v.push(match w.water.column(c) {
                Some(mut n) => n.find(|n| n.water > 0).map(|n| n.surface()),
                None => (lo < hi).then_some(hi),
            });
        }
        (v, w.water.counted())
    };
    let (before, awake) = (around(&s), s.world.water.awake());
    assert!(before.0[4].is_some(), "water over the reeds' cell");
    let (fibre, n) = CLUTTER[engine::clutter::thing_at(&s.world, at, 0.0, engine::clutter::VEGETATION[2], false, |_, _| true).unwrap().row].item().unwrap();
    assert_eq!(take_once(&mut s, &l, 1, at), (true, true), "the reeds are cut");
    assert_eq!(fallen(&s, fibre), n as u32, "on the ground, not in the slots");
    assert_eq!(around(&s), before, "the water in and around the cell is as it was");
    assert!(s.world.water.awake() <= awake, "nothing woken: {} awake, {awake} before", s.world.water.awake());
}

/// A plant cut (ADR 0147): a take named at a plant that gives fibre puts the fibre in the slots, sends
/// the cell to everyone as an edit, leaves nothing there to cut again, and the save keeps it cut.
#[test]
fn a_plant_cut_gives_fibre_is_gone_for_everyone_and_stays_gone_in_the_save() {
    use engine::clutter::{thing_at, Kind, CLUTTER, VEGETATION};
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    let (l2, sv2) = local();
    tx.send(sv2).unwrap();
    s.tick();
    drain(&l);
    drain(&l2);
    let veg = VEGETATION[2];
    let (at, th) = {
        let w = &s.world;
        let b = &w.bodies[0];
        let (f, si, sj) = b.locate(b.spawn);
        let (f, si, sj) = (f as u8, si as i32, sj as i32);
        (-60..=60)
            .flat_map(|a| (-60..=60).map(move |c| (si + a, sj + c)))
            .find_map(|(i, j)| {
                let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
                let (z, _, _) = engine::clutter::ground_under(b, &tile, f, i, j, engine::clutter::WADE)?;
                let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
                let th = thing_at(w, at, 0.0, veg, false, |_, _| true)?;
                (CLUTTER[th.row].kind == Kind::Plant && CLUTTER[th.row].item().is_some()).then_some((at, th))
            })
            .expect("a plant giving fibre near the spawn")
    };
    let (fibre, n) = CLUTTER[th.row].item().unwrap();
    assert_eq!(fibre, items::ITEMS.named("plant fibre").unwrap());
    let b = &s.world.bodies[0];
    let up = b.dir(at.face as usize, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5);
    let pos = b.centre + up * (b.layer_r(at.pos.z as f64) + 0.5) + up.any_orthonormal_vector() * 1.5;
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Take { seq: 1, at });
    s.tick();
    let got = drain(&l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }), "{got:?}");
    // a cut is an event; and its cell's edit too, sent before the edit (the review: as every edit's; the cell was
    // air and is air, so as before the list nothing breaks and nothing is heard)
    let by = s.clients[0].player.id;
    assert_eq!(events(&got), vec![Event::Edit { at, was: engine::blocks::AIR, now: engine::blocks::AIR, by: Some(by) }, Event::Taken { at, row: th.row as u16, by }], "{got:?}");
    let first = |p: &dyn Fn(&ToClient) -> bool| got.iter().position(p).unwrap();
    assert!(first(&|m| matches!(m, ToClient::Events(_))) < first(&|m| matches!(m, ToClient::Edits(v) if v.contains(&(at, engine::blocks::AIR)))));
    assert_eq!(fallen(&s, fibre), n as u32, "on the ground, not in the slots");
    assert!(drain(&l2).iter().any(|m| matches!(m, ToClient::Edits(v) if v.contains(&(at, engine::blocks::AIR)))), "the other player is sent the cut");
    assert!(thing_at(&s.world, at, 0.0, veg, false, |_, _| true).is_none(), "nothing left to cut");
    l.send(ToServer::Take { seq: 2, at });
    s.tick();
    assert!(drain(&l).contains(&ToClient::Done { seq: 2, ok: false }), "a second cut takes nothing");
    assert_eq!(fallen(&s, fibre), n as u32, "on the ground, not in the slots");
    let path = std::env::temp_dir().join(format!("technoape-fibre-{}.sav", std::process::id()));
    s.snapshot().write(&path).unwrap();
    let back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    std::fs::remove_file(&path).unwrap();
    assert!(thing_at(&back.world, at, 0.0, veg, false, |_, _| true).is_none(), "the save keeps it cut");
}

/// A bucket scoops a block of sea and pours it back; creative water is counted as made. Through all of it,
/// a save and a load, not a unit appears or vanishes (the ledger stays 0).
/// Bug (the developer, 2026-12-09): water poured from a bucket high on a tree's side was on the ground at once, before
/// it could be seen falling (a pour went straight to its gap's floor). It lands after the fall's real time, sqrt(2h/g),
/// and the water ledger holds while it is in the air.
#[test]
fn water_poured_high_up_lands_after_its_fall() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let floor = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    s.world.set_block(under_of(floor), BLOCKS.id("stone"));
    let h = 6;
    for dz in 0..=h + 1 {
        s.world.set_block(Block { pos: floor.pos + glam::IVec3::Z * dz, ..floor }, AIR);
    }
    let k = s.clients[0].hand as usize;
    s.clients[0].slots[k] = Some(Stack { payload: engine::liquid::U as u64, ..Stack::new(ITEMS.named("water bucket").unwrap(), 1) });
    s.tick();
    let (ledger, had) = (s.water_ledger(), s.world.water.counted());
    let at = Block { pos: floor.pos + glam::IVec3::Z * h, ..floor };
    l.send(ToServer::Bucket { seq: 1, at, fill: false });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }), "poured");
    assert_eq!(s.clients[0].slots[k].map(|t| t.item), ITEMS.named("bucket"), "the bucket empty at once");
    let fall = (2.0 * h as f64 / engine::phys::G).sqrt();
    let mut landed = None;
    for t in 1..60 {
        assert_eq!(s.water_ledger(), ledger, "the ledger holds at tick {t}");
        if landed.is_none() && s.world.water.counted() != had {
            landed = Some(t as f64 / engine::net::TICK_HZ);
        }
        s.tick();
    }
    let landed = landed.expect("it lands");
    assert!((landed - fall).abs() < 0.15, "landed after {landed} s, a fall of {h} m takes {fall} s");
}

#[test]
fn the_bucket_carries_water_and_none_is_lost() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    // a spot over 2 m of sea
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) < sea - 2.0)
        .expect("the planet has sea");
    let at = s.world.block_at(b.centre + d * (sea - 0.25));
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: (b.centre + d * (sea + 1.0)).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    // (survival scoops into a bucket in hand, ADR 0217)
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give bucket 1".into()));
    s.tick();
    l.send(ToServer::Bucket { seq: 1, at, fill: true });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }), "{got:?}");
    assert_eq!(s.clients[0].slots[s.clients[0].hand as usize].map(|st| st.item), ITEMS.named("water bucket"));
    assert!(got.iter().any(|m| matches!(m, ToClient::Water(v) if !v.is_empty())), "the scoop is sent");
    assert_eq!(s.water_ledger(), 0);
    // a second scoop fills nothing: the bucket is full
    l.send(ToServer::Bucket { seq: 2, at, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 2, ok: false }));
    for _ in 0..100 {
        s.tick();
        assert_eq!(s.water_ledger(), 0);
    }
    // a spectator's bucket does nothing (the server checks every scoop of a held right click, 2026-12-09)
    s.clients[0].spectator = true;
    l.send(ToServer::Bucket { seq: 20, at, fill: false });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 20, ok: false }), "a spectator pours nothing");
    s.clients[0].spectator = false;
    l.send(ToServer::Bucket { seq: 3, at, fill: false });
    l.send(ToServer::Creative(true));
    s.tick();
    // creative with a copper bucket in hand: the bucket's own rule, scooped into it (bugs/2026-11-29_15-13-57)
    l.send(ToServer::Bucket { seq: 6, at, fill: true });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 3, ok: true }) && got.contains(&ToClient::Done { seq: 6, ok: true }), "{got:?}");
    assert_eq!(s.clients[0].slots[s.clients[0].hand as usize].map(|st| st.item), ITEMS.named("water bucket"), "creative fills the bucket in hand");
    // the client is told: it does not predict the bucket's swap (review of the branch)
    assert!(got.iter().any(|m| matches!(m, ToClient::Inventory { .. })), "creative's filled bucket is sent: {got:?}");
    l.send(ToServer::Bucket { seq: 7, at, fill: false });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 7, ok: true }) && got.iter().any(|m| matches!(m, ToClient::Inventory { .. })), "{got:?}");
    assert_eq!(s.clients[0].slots[s.clients[0].hand as usize].map(|st| st.item), ITEMS.named("bucket"));
    // creative's bucket tool, no bucket in hand: the `/fluid` chosen, made from nothing
    empty_hands(&mut s, 0);
    l.send(ToServer::Bucket { seq: 4, at, fill: false });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 4, ok: true }));
    assert_eq!((s.clients[0].water, s.made), (0, U));
    // stored while it moves: a save and a load keep it
    assert!(s.world.water.stored() > 0);
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.hash() == s.hash(), back.water_ledger()), (false, 0), "players differ, water does not");
    assert_eq!(back.world.water.all(), s.world.water.all());
    for _ in 0..200 {
        s.tick();
        assert_eq!(s.water_ledger(), 0);
    }
    // far out of reach: refused
    l.send(ToServer::Bucket { seq: 5, at: s.world.block_at(b.centre - d * sea), fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 5, ok: false }));
    // settled level with the sea again: forgotten, what it brought booked to the sea
    assert_eq!((s.world.water.stored(), s.world.water.sea_extra), (0, U));
}

/// Thin water is scooped too (bugs/2026-11-30_18-39-32 "I cant pick up smaller bits of water"): a film a few
/// centimetres deep in a pit fills the bucket part way, a bucket part full takes more until it holds a block (a bucket
/// is a cubic metre, 1000 mB), and a full one takes no more. No unit appears or vanishes.
#[test]
fn a_bucket_takes_thin_water_and_tops_up_to_a_block() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let dry = (0..4000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 4000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) > sea + 3.0)
        .unwrap();
    let top = s.world.air_over_ground(0, dry);
    // two pits a block deep and a column wide, apart
    let pits: Vec<Block> = [0, 3].into_iter().map(|i| Block { pos: top.pos + glam::IVec3::new(i, 0, -1), ..top }).collect();
    for &p in &pits {
        s.world.set_block(p, 0);
        s.world.regap(p);
    }
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give bucket 1".into()));
    s.tick();
    // a film in each pit: an eighth of a block, and three quarters
    let made = U / 8 + 3 * U / 4;
    {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        assert!(water.pour(&g, World::col(pits[0]), pits[0].pos.z, U / 8));
        assert!(water.pour(&g, World::col(pits[1]), pits[1].pos.z, 3 * U / 4));
    }
    s.made += made;
    for _ in 0..20 {
        s.tick();
    }
    let payload = |s: &Server| s.clients[0].slots[s.clients[0].hand as usize].map(|st| (st.item, st.payload));
    let full = ITEMS.named("water bucket").unwrap();
    l.send(ToServer::Bucket { seq: 1, at: pits[0], fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }), "the film is scooped");
    assert_eq!(payload(&s), Some((full, (U / 8) as u64)));
    l.send(ToServer::Bucket { seq: 2, at: pits[1], fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 2, ok: true }), "a bucket part full takes more");
    assert_eq!(payload(&s), Some((full, made as u64)));
    assert_eq!(s.water_ledger(), 0);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a full bucket /give made holds none: it scoops as an empty one would, and no bucket appears or vanishes
    // (the review: it was booked as an empty one used up)
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give water bucket 1".into()));
    s.tick();
    {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        assert!(water.pour(&g, World::col(pits[0]), pits[0].pos.z, U / 4));
    }
    s.made += U / 4;
    l.send(ToServer::Bucket { seq: 3, at: pits[0], fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 3, ok: true }));
    assert_eq!(payload(&s), Some((full, (U / 4) as u64)));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Real buckets (ADR 0217, bug 2026-11-25_20-17-58): a copper bucket in hand takes a block of water
/// from the sea (the bucket in hand becomes a water bucket) and pours it on land, where the water enters the liquid
/// sim; no unit or item appears or vanishes. Without a bucket in hand survival scoops nothing, and the copper bucket
/// melts in lava (copper melts at 1085 C, lava pours at 1150 C) while a steel one carries it ([draft]).
#[test]
fn a_copper_bucket_carries_a_block_of_water_and_refuses_lava() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let dirs = |want: &dyn Fn(f64) -> bool| {
        (0..4000)
            .map(|k| {
                let z = 1.0 - 2.0 * (k as f64 + 0.5) / 4000.0;
                let t = k as f64 * 2.4;
                DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
            })
            .find(|&d| want(b.height(d)))
            .unwrap()
    };
    let wet = dirs(&|h| h < sea - 2.0);
    let at = s.world.block_at(b.centre + wet * (sea - 0.25));
    let (bucket, full) = (ITEMS.named("bucket").unwrap(), ITEMS.named("water bucket").unwrap());
    let hand = |s: &Server| s.clients[0].slots[s.clients[0].hand as usize].map(|st| st.item);
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: (b.centre + wet * (sea + 1.0)).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    empty_hands(&mut s, 0);
    // no bucket in hand: nothing scooped
    l.send(ToServer::Bucket { seq: 1, at, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: false }));
    l.send(ToServer::Chat("/give bucket 1".into()));
    s.tick();
    assert_eq!(hand(&s), Some(bucket));
    let water0 = s.world.water.counted();
    l.send(ToServer::Bucket { seq: 2, at, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 2, ok: true }));
    assert_eq!((hand(&s), s.clients[0].water), (Some(full), 0), "the bucket in hand is full");
    assert_eq!(s.clients[0].slots[s.clients[0].hand as usize].map(|st| st.payload), Some(U as u64), "a block of water in it");
    assert_eq!(s.world.water.counted(), water0 - U, "a block of water left the sea");
    assert_eq!(s.water_ledger(), 0);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a full one scoops no more
    l.send(ToServer::Bucket { seq: 3, at, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 3, ok: false }));
    // poured on land, in a pit: the water is there, the bucket empty again
    let dry = dirs(&|h| h > sea + 3.0);
    let top = s.world.air_over_ground(0, dry);
    // (two pits a column wide, apart: a block poured stays a block in its column)
    for (di, dj, dz) in [0, 3].into_iter().flat_map(|i| [(i, 0, 1), (i, 0, 2)]) {
        let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -dz), ..top };
        s.world.set_block(c, 0);
        s.world.regap(c);
    }
    let pit = Block { pos: top.pos + glam::IVec3::new(0, 0, -2), ..top };
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Bucket { seq: 4, at: pit, fill: false });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 4, ok: true }));
    assert_eq!(hand(&s), Some(bucket));
    assert!(s.world.water.stored() > 0, "the water is in the pit's columns");
    for _ in 0..100 {
        s.tick();
        assert_eq!(s.water_ledger(), 0);
    }
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // and taken back up from the pit: a block of it, as it went in
    l.send(ToServer::Bucket { seq: 5, at: pit, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 5, ok: true }));
    assert_eq!(hand(&s), Some(full));
    l.send(ToServer::Bucket { seq: 6, at: pit, fill: false });
    s.tick();
    drain(l);
    // lava in the pit: the copper bucket refuses it, and says why
    let lava = engine::fluids::FLUIDS.kind("lava").unwrap();
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat("/fluid lava".into()));
    s.tick();
    let over = Block { pos: pit.pos + glam::IVec3::new(3, 0, 0), ..pit };
    // (creative's tool pours from an empty hand: the copper bucket in hand keeps its own rule)
    let k = s.clients[0].hand;
    let free = (0..9u8).find(|&j| s.clients[0].slots[j as usize].is_none()).unwrap();
    l.send(ToServer::Hand(free));
    l.send(ToServer::Bucket { seq: 7, at: over, fill: false });
    l.send(ToServer::Hand(k));
    l.send(ToServer::Creative(false));
    s.tick();
    let col = World::col(over);
    let g = engine::world::Solid::at(&s.world.bodies, &s.world.edits, &s.world.sky, s.world.time);
    let z = (0..3).map(|dz| over.pos.z + dz).find(|&z| s.world.water.kind_at(&g, col, z as f64 + 0.5) == Some(lava));
    let lava_at = Block { pos: glam::IVec3::new(over.pos.x, over.pos.y, z.expect("lava in the pit")), ..over };
    drain(l);
    l.send(ToServer::Bucket { seq: 8, at: lava_at, fill: true });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 8, ok: false }), "{got:?}");
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("melted"))), "{got:?}");
    // ([draft] any liquid: the lava there is hotter than copper melts, so the copper bucket is gone and the lava stays)
    assert_eq!(hand(&s), None, "the copper bucket melted in the lava");
    let g = engine::world::Solid::at(&s.world.bodies, &s.world.edits, &s.world.sky, s.world.time);
    assert_eq!(s.world.water.kind_at(&g, col, lava_at.pos.z as f64 + 0.5), Some(lava), "the lava stays");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a steel bucket (steel melts at 1480 C) takes it, the lava and its heat in its payload, and pours it back
    let steel = ITEMS.named("steel bucket").unwrap();
    l.send(ToServer::Chat("/give steel_bucket 1".into()));
    s.tick();
    l.send(ToServer::Bucket { seq: 80, at: lava_at, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 80, ok: true }));
    let held = s.clients[0].slots[s.clients[0].hand as usize].unwrap();
    let (kind, units, heat) = ITEMS.held_fluid(held).expect("lava in the steel bucket");
    assert!(held.item == steel && kind == lava && units > 0 && heat > 1085.0, "{held:?} {heat}");
    l.send(ToServer::Bucket { seq: 81, at: lava_at, fill: false });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 81, ok: true }));
    assert_eq!(s.clients[0].slots[s.clients[0].hand as usize], Some(Stack::new(steel, 1)), "empty again");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    let k = s.clients[0].hand as usize;
    s.clients[0].slots[k] = Some(Stack::new(bucket, 1));
    *s.item_made.entry(steel).or_default() -= 1;
    *s.item_made.entry(bucket).or_default() += 1;
    // a full one thrown onto creative's grid: its water is booked as removed, the ledger holds (the review)
    l.send(ToServer::Bucket { seq: 9, at: pit, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 9, ok: true }));
    assert_eq!(hand(&s), Some(full));
    l.send(ToServer::Creative(true));
    l.send(ToServer::Items { seq: 10, from: (Holder::Ape, s.clients[0].hand as u16), to: (Holder::Grid, 0), n: 1 });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 10, ok: true }));
    assert_eq!(hand(&s), None);
    assert_eq!(s.water_ledger(), 0, "the thrown bucket's water is booked");
    // a full bucket holding nothing (/give, creative's grid) pours nothing and is an empty bucket again
    l.send(ToServer::Creative(false));
    let k = s.clients[0].hand as usize;
    s.clients[0].slots[k] = Some(Stack::new(full, 1));
    *s.item_made.entry(full).or_default() += 1;
    l.send(ToServer::Bucket { seq: 11, at: pit, fill: false });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 11, ok: true }));
    assert_eq!(hand(&s), Some(bucket));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    assert_eq!(s.water_ledger(), 0);
}

/// Creative's bucket pours lava (`/fluid lava`) on land: a client told of it over the wire (the messages through
/// postcard, as a socket carries them) holds the very units the server does, and a save and a load keep it, with
/// water's ledger untouched.
#[test]
fn lava_poured_on_land_reaches_the_client_and_the_save() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) > sea + 3.0)
        .expect("the planet has land");
    // a pit 3 x 3 and two deep, so the lava comes to rest (on a slope it creeps on for minutes)
    let top = s.world.air_over_ground(0, d);
    for (di, dj, dz) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| [(i, j, 1), (i, j, 2)])) {
        let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -dz), ..top };
        s.world.set_block(c, 0);
        s.world.regap(c);
    }
    let at = Block { pos: top.pos + glam::IVec3::new(0, 0, -2), ..top };
    let lava = engine::fluids::FLUIDS.kind("lava").unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat("/fluid lava".into()));
    for seq in 1..=3 {
        l.send(ToServer::Bucket { seq, at, fill: false });
    }
    let mut client = engine::liquid::Liquids::default();
    let hear = |client: &mut engine::liquid::Liquids, got: Vec<ToClient>| {
        for m in got {
            let bytes = postcard::to_allocvec(&m).unwrap();
            if let ToClient::Water(v) = postcard::from_bytes::<ToClient>(&bytes).unwrap() {
                for (t, cols) in &v {
                    client.set_tile(*t, cols);
                }
            }
        }
    };
    s.tick();
    let got = drain(l);
    assert!((1..=3).all(|seq| got.contains(&ToClient::Done { seq, ok: true })), "{got:?}");
    hear(&mut client, got);
    assert_eq!(s.world.water.counted_of(lava), 3 * U);
    // until it lies still and the client has heard the last of it
    for _ in 0..2000 {
        s.tick();
        hear(&mut client, drain(l));
        if s.world.water.awake() == 0 && client.all() == s.world.water.all() {
            break;
        }
    }
    assert_eq!(s.world.water.awake(), 0, "the lava settles");
    // (its thinnest edge may have crusted over already: the heat steps a twentieth of the nodes a tick, so some come
    // before the second is out)
    let (held, froze) = (s.world.water.counted_of(lava), s.world.water.froze.get(&lava).copied().unwrap_or(0));
    assert_eq!((client.all(), client.counted_of(lava)), (s.world.water.all(), held), "the client holds what the server does");
    assert_eq!((held + froze, s.water_ledger(), s.world.water.counted()), (3 * U, 0, 0), "water's ledger is untouched");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.world.water.all(), back.world.water.counted_of(lava)), (s.world.water.all(), held), "the save keeps the lava");
}

/// Oil poured on water in a pit lies on it, and the client and the save hold the two layers (liquids.md step 4); then
/// lava poured in boils water off: the clients hear of the steam (an `Event::Boil`), basalt is set through the edits,
/// and water's ledger, its steam counted, holds through a save.
#[test]
fn oil_on_water_reaches_the_client_and_lava_into_it_makes_basalt_and_steam() {
    let (mut s, links) = server_of(1, engine::world::GENERATION);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) > sea + 3.0)
        .expect("the planet has land");
    let top = s.world.air_over_ground(0, d);
    for (di, dj, dz) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| [(i, j, 1), (i, j, 2)])) {
        let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -dz), ..top };
        s.world.set_block(c, 0);
        s.world.regap(c);
    }
    let at = Block { pos: top.pos + glam::IVec3::new(0, 0, -2), ..top };
    let fluids = engine::fluids::FLUIDS.now();
    let (oil, lava) = (fluids.kind("oil").unwrap(), fluids.kind("lava").unwrap());
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Creative(true));
    for seq in 1..=9 {
        l.send(ToServer::Bucket { seq, at, fill: false });
    }
    l.send(ToServer::Chat("/fluid oil".into()));
    l.send(ToServer::Bucket { seq: 10, at, fill: false });
    let mut client = engine::liquid::Liquids::default();
    let mut events: Vec<engine::events::Event> = Vec::new();
    let mut hear = |client: &mut engine::liquid::Liquids, got: Vec<ToClient>| {
        for m in got {
            let bytes = postcard::to_allocvec(&m).unwrap();
            match postcard::from_bytes::<ToClient>(&bytes).unwrap() {
                ToClient::Water(v) => v.iter().for_each(|(t, cols)| client.set_tile(*t, cols)),
                ToClient::Events(v) => events.extend(v),
                _ => {}
            }
        }
    };
    s.tick();
    let got = drain(l);
    assert!((1..=10).all(|seq| got.contains(&ToClient::Done { seq, ok: true })), "{got:?}");
    hear(&mut client, got);
    for _ in 0..3000 {
        s.tick();
        hear(&mut client, drain(l));
        if s.world.water.awake() == 0 && client.all() == s.world.water.all() {
            break;
        }
    }
    let two = |w: &engine::liquid::Liquids| w.all().iter().filter(|(_, g)| g.len() > 1).count();
    assert!(two(&s.world.water) > 0, "a gap of oil on water: {:?}", s.world.water.all());
    assert_eq!((client.all(), client.counted_of(oil)), (s.world.water.all(), U), "the client holds both layers as the server does");
    assert_eq!((s.world.water.counted_of(oil), s.water_ledger()), (U, 0));
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.world.water.all(), back.world.water.counted_of(oil)), (s.world.water.all(), U), "the save keeps the layers");
    // lava into the pool
    l.send(ToServer::Chat("/fluid lava".into()));
    l.send(ToServer::Bucket { seq: 11, at, fill: false });
    let basalt = engine::blocks::BLOCKS.id("basalt");
    for _ in 0..5 * TICK_HZ as usize {
        s.tick();
        hear(&mut client, drain(l));
    }
    let boiled = s.world.water.vapour.get(&engine::fluids::WATER).copied().unwrap_or(0);
    assert!(boiled > 0 && events.iter().any(|e| matches!(e, engine::events::Event::Boil { .. })), "steam: {boiled} units, the client told");
    assert!(s.gas.made[engine::gas::H2O] > 0, "the steam into the near gas (ADR 0332)");
    assert!(events.iter().any(|e| matches!(e, engine::events::Event::Edit { now, .. } if *now == basalt)), "basalt through the edits");
    assert_eq!(s.water_ledger(), 0, "water's ledger, its steam counted");
    assert_eq!(s.world.water.counted_of(lava) + s.world.water.froze.get(&lava).copied().unwrap_or(0), U, "lava's");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.water_ledger(), back.world.water.vapour.clone()), (0, s.world.water.vapour.clone()), "the steam booked through the save");
}

#[test]
fn walking_input_moves_the_player_on_the_ground() {
    let (mut s, links) = server_with(1);
    drain(&links[0]);
    let start = DVec3::from_array(s.clients[0].player.pos);
    links[0].send(ToServer::Input(Input { mv: [1.0, 0.0], jump: true, fwd: [1.0, 0.0, 0.0], pitch: 0.0, ..Default::default() }));
    for _ in 0..60 {
        s.tick(); // 3 s at the default 20 Hz
    }
    let p = &s.clients[0].phys;
    let up = phys::up(&s.world, p.pos);
    // the spawn faces a steep slope that takes a jump per wall; walking speed is phys's test
    assert!((p.pos - start).reject_from(up).length() > 3.0, "moved {:?}", p.pos - start);
    assert!(!phys::inside(&s.world, p));
    let seen = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::You { me, .. } = m { Some(me) } else { None }).next_back().unwrap();
    assert_eq!(seen.pos, p.pos, "clients get the server's position");
}

#[test]
fn steps_are_taken_once_in_order_and_replay_to_the_same_place() {
    let (mut s, links) = server_with(1);
    drain(&links[0]);
    let l = &links[0];
    let start = s.clients[0].phys;
    // each step at its own time near the server's clock, as a client sends it: the moon's pull moves with
    // the clock (ADR 0024)
    let t0 = s.world.time + 0.5;
    let inp = |k: u32| Input { mv: [1.0, (k % 7) as f32 / 7.0 - 0.5], jump: k.is_multiple_of(40), fwd: [1.0, 0.0, 0.2], pitch: 0.0, t: t0 + k as f64 * phys::DT, ..Default::default() };
    // 3 s of steps in batches of three, one batch a tick, with a duplicate and an old one thrown in
    let mut me = start;
    for t in 0..60u32 {
        l.send(ToServer::Steps { first: t * 3 + 1, inputs: (t * 3 + 1..t * 3 + 4).map(inp).collect() });
        if t == 30 {
            l.send(ToServer::Steps { first: 2, inputs: vec![inp(2)] });
        }
        for k in t * 3 + 1..t * 3 + 4 {
            phys::step_at(&mut s.world, &mut me, &inp(k), phys::DT);
        }
        s.tick();
    }
    let you = drain(l).into_iter().filter_map(|m| if let ToClient::You { step, me, .. } = m { Some((step, me)) } else { None }).next_back().unwrap();
    assert_eq!(you, (180, me), "the server took every step once and lands where the client predicted");
    // a client ten seconds ahead is held to real time: QUEUE_MAX steps waiting at most, and in one tick the
    // three of this tick, the three it had left over and the one more of a late queue (`QUEUE_LATE`)
    l.send(ToServer::Steps { first: 181, inputs: (181..181 + QUEUE_MAX as u32 + 40).map(inp).collect() });
    s.tick();
    assert_eq!((s.clients[0].acked, s.clients[0].queue.len()), (187, QUEUE_MAX - 7));
    // and the wait shortens, where it stood for good: in step with real time it is under a second's again
    for t in 0..(QUEUE_MAX as u32) {
        let first = 181 + QUEUE_MAX as u32 + t * 3;
        l.send(ToServer::Steps { first, inputs: (first..first + 3).map(inp).collect() });
        s.tick();
    }
    assert!(s.clients[0].queue.len() <= QUEUE_LATE, "{} steps still waiting", s.clients[0].queue.len());
    assert!((start.pos - me.pos).length() > 3.0);
}

/// A shaft goes down as the client drew it, whatever way the server still has the player looking
/// (bugs/2026-12-06_15-04-53: its steps lay 6.6 s behind, and the shaft turned a moment after it was placed); a turn the
/// item cannot have is not taken, and one item is paid.
#[test]
fn a_place_keeps_the_turn_the_client_chose() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    s.tick();
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give wooden shaft 4".into()));
    s.tick();
    let shaft = BLOCKS.id("wooden shaft");
    for (k, put) in [shaft, BLOCKS.id("wooden shaft 1")].into_iter().enumerate() {
        let at = Block { pos: under.pos + glam::IVec3::new(2, k as i32, 2), ..under };
        s.world.set_block(at, AIR);
        l.send(ToServer::Edit { seq: k as u32 + 1, shape: Shape::one(at), material: shaft, put: Some(put) });
        s.tick();
        assert_eq!(s.world.block(at), put);
    }
    let at = Block { pos: under.pos + glam::IVec3::new(2, 2, 2), ..under };
    s.world.set_block(at, AIR);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(at), material: shaft, put: Some(BLOCKS.id("stone")) });
    s.tick();
    assert_eq!(engine::edit::turned_of(s.world.block(at)), shaft, "a shaft for a shaft, not stone");
    assert_eq!(items::count(&s.clients[0].slots, shaft), 1);
}

/// Sprint (ADR 0118): a survival player sprinting 100 ticks ends where the engine's step puts it and has lost
/// the sprint's hunger; at the floor the bit is refused and it walks; creative sprints for nothing.
#[test]
fn a_sprint_lands_where_predicted_costs_hunger_and_stops_at_the_floor() {
    let (mut s, links) = server_with(1);
    drain(&links[0]);
    let l = &links[0];
    let mut seq = 0u32;
    // 100 ticks of sprinting steps sent as a client sends them; `predict` the sprint bit the client steps with
    let mut go = |s: &mut Server, predict: bool| {
        let (mut me, mut sprinted) = (s.clients[0].phys, 0);
        for _ in 0..100 {
            let t0 = s.world.time + 0.5;
            // as a client steers: by turning, with a jump now and then
            let inp = |k: u32, sprint: bool| Input { mv: [1.0, 0.0], jump: k.is_multiple_of(40), turn: if k.is_multiple_of(50) { 0.4 } else { 0.0 }, t: t0 + (k % 3) as f64 * phys::DT, sprint, ..Default::default() };
            let inputs: Vec<Input> = (seq + 1..seq + 4).map(|k| inp(k, true)).collect();
            for k in seq + 1..seq + 4 {
                sprinted += phys::step_at(&mut s.world, &mut me, &inp(k, predict), phys::DT) as u32;
            }
            l.send(ToServer::steps(seq + 1, inputs));
            seq += 3;
            s.tick();
        }
        let you = drain(l).into_iter().filter_map(|m| if let ToClient::You { me, .. } = m { Some(me) } else { None }).next_back().unwrap();
        (you, me, sprinted)
    };
    let h0 = s.clients[0].vitals.hunger;
    let (you, me, sprinted) = go(&mut s, true);
    assert_eq!(you, me, "the server sprinted where the client predicted");
    // a sprint's drain for each step that sprinted (not a ledge's, which stopped it), a walk's for the rest
    let lost = h0 - s.clients[0].vitals.hunger;
    let want = vitals::DRAIN * vitals::WALK_DRAIN * (sprinted as f64 * 3.0 + (300 - sprinted) as f64);
    assert!(sprinted > 200 && (lost - want).abs() < 1e-9, "lost {lost}, the rule says {want} ({sprinted} of 300 sprinted)");
    s.clients[0].vitals.hunger = 6.0;
    let (you, me, _) = go(&mut s, false);
    assert_eq!(you, me, "at 6 of 20 the bit is refused and the player walks");
    l.send(ToServer::Creative(true));
    s.tick();
    let h = s.clients[0].vitals.hunger;
    let (you, me, _) = go(&mut s, true);
    assert_eq!((you, s.clients[0].vitals.hunger), (me, h), "creative sprints at the floor and for nothing");
}

/// Swimming (ADR 0118): a dive along the look, a turn under water and a stroke back up to the surface land
/// where the client predicted, step for step, and the stroke costs a sprint's hunger.
#[test]
fn a_dive_turn_and_surfacing_land_where_predicted() {
    // (a planet whose sea is deeper than the test planet's 4 m)
    let (tx, rx) = channel();
    let mut s = Server::new(1536, 32, 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let l = &l;
    let b = &s.world.bodies[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = (0..4000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 4000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .min_by(|a, c| b.height(*a).total_cmp(&b.height(*c)))
        .unwrap();
    assert!(b.height(d) < sea - 6.0, "the deepest sea is {} m", sea - b.height(d));
    let at = b.centre + d * (sea - 1.0);
    l.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    let mut me = s.clients[0].phys;
    let h0 = s.clients[0].vitals.hunger;
    let t0 = s.world.time + 0.5;
    // 2 s down at a pitch of -0.9, a turn, 6 s up at +0.7 with a little strafe: 160 ticks of 3 steps
    let inp = |k: u32| {
        let pitch = if k < 120 { -0.9 } else { 0.7 };
        Input { mv: [1.0, if k >= 120 { 0.2 } else { 0.0 }], sprint: true, pitch, turn: if k == 120 { 1.2 } else { 0.0 }, t: t0 + k as f64 * phys::DT, ..Default::default() }
    };
    let (mut deepest, mut strokes) = (0f64, 0);
    for t in 0..160u32 {
        let (first, inputs): (u32, Vec<Input>) = (t * 3 + 1, (t * 3 + 1..t * 3 + 4).map(inp).collect());
        for i in &inputs {
            strokes += phys::step_at(&mut s.world, &mut me, i, phys::DT) as u32;
        }
        deepest = deepest.max(sea - (me.pos - s.world.bodies[0].centre).length());
        l.send(ToServer::steps(first, inputs));
        s.tick();
    }
    let you = drain(l).into_iter().filter_map(|m| if let ToClient::You { step, me, .. } = m { Some((step, me)) } else { None }).next_back().unwrap();
    assert_eq!(you, (480, me), "the server swam where the client predicted");
    let feet = sea - (me.pos - s.world.bodies[0].centre).length();
    eprintln!("dived to {deepest:.2} m, came up to {feet:.2} m under");
    assert!(deepest > 4.0 && feet < 1.8, "dived to {deepest} m and came up to {feet} m under");
    let lost = h0 - s.clients[0].vitals.hunger;
    // every step that stroked (or sprinted) drains at the sprint's rate, the rest as a walk
    let want = vitals::DRAIN * vitals::WALK_DRAIN * (strokes as f64 * vitals::SPRINT_DRAIN + (480 - strokes) as f64);
    assert!(strokes > 300 && (lost - want).abs() < 1e-9, "lost {lost}, {want} for {strokes} strokes");
}

/// The review of ADR 0118: a client that predicts hunger across its steps with the server's drain refuses the
/// sprint at the very step the server does, so a run through the floor reconciles with no correction.
#[test]
fn a_sprint_through_the_hunger_floor_needs_no_correction() {
    let (mut s, links) = server_with(1);
    drain(&links[0]);
    let l = &links[0];
    s.clients[0].vitals.hunger = 6.0507; // (the floor falls inside a tick)
    let (mut me, mut h) = (s.clients[0].phys, 6.0507);
    let t0 = s.world.time + 0.5;
    let inp = |k: u32| Input { mv: [1.0, 0.0], jump: k.is_multiple_of(40), turn: if k.is_multiple_of(50) { 0.4 } else { 0.0 }, t: t0 + k as f64 * phys::DT, sprint: true, ..Default::default() };
    let mut refused = 0;
    for t in 0..40u32 {
        let inputs: Vec<Input> = (t * 3 + 1..t * 3 + 4).map(inp).collect();
        // the client's prediction: each step gated at the hunger it predicts, then drained as the server drains
        for i in &inputs {
            let g = vitals::gate(*i, h, false);
            refused += !g.sprint as u32;
            let sprinted = phys::step_at(&mut s.world, &mut me, &g, phys::DT);
            h = vitals::drained(h, vitals::rate(&g, sprinted));
        }
        l.send(ToServer::steps(t * 3 + 1, inputs));
        s.tick();
        let you = drain(l).into_iter().filter_map(|m| if let ToClient::You { step, me, hunger, .. } = m { Some((step, me, hunger)) } else { None }).next_back().unwrap();
        assert_eq!(you, (t * 3 + 3, me, h), "tick {t}: a correction");
    }
    assert!(refused > 30 && refused < 110, "the floor was crossed on the way: {refused} steps refused");
}

/// The review of ADR 0118: a sprint held in the sea drains as a sprint only on the steps that stroke along the
/// look, the rest (the body not yet deep enough in) as a walk.
#[test]
fn a_sprint_held_in_the_sea_drains_only_where_it_strokes() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = &s.world.bodies[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) < sea - 3.0)
        .expect("the planet has sea");
    l.send(ToServer::Move { pos: (b.centre + d * (sea - 1.0)).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    let (h0, mut me, mut strokes) = (s.clients[0].vitals.hunger, s.clients[0].phys, 0);
    let inp = Input { mv: [1.0, 0.0], sprint: true, ..Default::default() };
    for t in 0..20u32 {
        for _ in 0..3 {
            strokes += phys::step_at(&mut s.world, &mut me, &inp, phys::DT) as u32;
        }
        l.send(ToServer::steps(t * 3 + 1, vec![inp; 3]));
        s.tick();
    }
    let lost = h0 - s.clients[0].vitals.hunger;
    let want = vitals::DRAIN * vitals::WALK_DRAIN * (strokes as f64 * vitals::SPRINT_DRAIN + (60 - strokes) as f64);
    assert!((lost - want).abs() < 1e-9, "lost {lost}, {want} for {strokes} strokes");
}

#[test]
fn a_client_whose_clock_is_off_lands_where_it_predicted_in_space() {
    // out of a body's frame, up and the way ahead follow where the bodies are: the server must step at
    // the client's time, or every flight there is corrected (the camera glitch of bugs/2026-11-10_19-03-47)
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::Creative(true));
    s.tick();
    let w = &s.world;
    let (pc, mc) = (w.sky.planet(w.time).centre, w.sky.moon(w.time).centre);
    // (past Terra's frame: as far out as Luna, on the other side; ADR 0041 moved Luna to 60 radii)
    let (pos, f) = w.locate(pc + (pc - mc).normalize() * w.sky.moon_orbit);
    assert_eq!(f, engine::world::INERTIAL);
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    let mut me = s.clients[0].phys;
    let mut cw = World::new(256, 32, 1);
    for t in 0..40u32 {
        cw.time = s.world.time - 0.04; // the client's clock a little behind the server's
        let inp = Input { mv: [1.0, 0.3], fwd: [0.0, 1.0, 0.0], fly: 1000.0, jump: t % 2 == 0, t: cw.time, ..Default::default() };
        for _ in 0..3 {
            phys::step(&cw, &mut me, &inp, phys::DT);
        }
        l.send(ToServer::Steps { first: t * 3 + 1, inputs: vec![inp; 3] });
        s.tick();
    }
    let (step, server) = drain(l).into_iter().filter_map(|m| if let ToClient::You { step, me, .. } = m { Some((step, me)) } else { None }).next_back().unwrap();
    assert_eq!(step, 120);
    assert!((server.pos - me.pos).length() < 1e-9, "the server is {} m off", (server.pos - me.pos).length());
    assert!((me.pos - pos).length() > 100.0, "it flew");
}

#[test]
fn chat_reaches_everyone_and_commands_answer_their_sender() {
    let (mut s, links) = server_of(2, 0);
    links[0].send(ToServer::hello("ape".into()));
    links[1].send(ToServer::hello("bot".into()));
    s.tick();
    let chat = |l: &Link<ToServer, ToClient>| -> Vec<String> {
        drain(l).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect()
    };
    assert!(chat(&links[1]).contains(&"ape joined".to_string()));
    chat(&links[0]);
    links[0].send(ToServer::Chat("hello there".into()));
    links[0].send(ToServer::Chat("/time set noon".into()));
    links[0].send(ToServer::Chat("/give Blue Lamp 5".into()));
    links[0].send(ToServer::Chat("/give stone".into()));
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/nope".into()));
    s.tick();
    let (a, b) = (chat(&links[0]), chat(&links[1]));
    assert_eq!(b, vec!["<ape> hello there".to_string()], "commands answer only their sender");
    assert_eq!(a.len(), 6, "{a:?}");
    assert!(a[1].starts_with("time set to 12:00 here on "), "{}", a[1]);
    assert_eq!((a[2].as_str(), a[3].as_str()), ("gave 5 blue lamp: 5 held", "gave 16 stone: 16 held"));
    assert!(a[5].starts_with("unknown command"));
    s.tick();
    assert!(s.world.time > 0.0 && s.world.time <= sky::DAY + 1.0, "the next noon here: {}", s.world.time);
    let c = &s.clients.iter().find(|c| c.player.name == "ape").unwrap();
    assert!(c.creative && items::count(&c.slots, BLOCKS.id("blue lamp")) == 5 && items::count(&c.slots, BLOCKS.id("stone")) == 16);
    // time runs on from where it was set, and survives a save
    assert!(s.snapshot().tick as f64 / TICK_HZ >= s.world.time - 0.1);
    links[0].send(ToServer::Chat("/time set 10".into()));
    links[0].send(ToServer::Chat("/time".into()));
    s.tick();
    let a = chat(&links[0]);
    assert!(a.iter().any(|l| l.contains("(day 1, 09:08 at the spawn")), "{a:?}");
    s.tick();
    assert!((s.world.time - 10.0).abs() < 0.2, "a time before the session's start: {}", s.world.time);
    // a season (ADR 0055): whole days on, so the hour stays; the summer solstice is 13.5 days in
    links[0].send(ToServer::Chat("/time set summer".into()));
    s.tick();
    let a = chat(&links[0]);
    assert!(a.iter().any(|l| l.contains("(day 14, 09:08 at the spawn")), "{a:?}");
    // and the season where the player stands (bugs/2026-11-25_20-12-18)
    s.tick();
    let me = s.clients.iter().find(|c| c.player.name == "ape").unwrap().phys.pos;
    let up = (me - s.world.bodies[0].centre).normalize();
    let season = sky::season_name(up, s.world.time, s.world.sky.year);
    assert!(a.iter().any(|l| l.contains(&format!("here on Terra, {season} (day 14"))), "{season}: {a:?}");
}

/// `/time` is the clock where the player stands, on any body: noon set on the far side of the home and on Luna is
/// noon there, by the sun.
#[test]
fn time_set_noon_is_noon_where_the_player_stands() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    drain(&links[0]);
    for (body, dir) in [(0, DVec3::new(-0.3, -0.8, 0.5)), (s.world.moon, DVec3::new(0.2, 0.9, -0.4))] {
        let up = dir.normalize();
        let (centre, radius, name) = (s.world.bodies[body].centre, s.world.bodies[body].radius, s.world.bodies[body].name.clone());
        s.clients[0].phys.pos = centre + up * (radius + 30.0);
        links[0].send(ToServer::Chat("/time set noon".into()));
        s.tick();
        let said: Vec<String> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
        assert!(said.iter().any(|l| l.starts_with(&format!("time set to 12:00 here on {name}"))), "{said:?}");
        let h = s.world.local_hour(body, s.world.time, up);
        assert!((h - 12.0).abs() < 0.1, "on {name} it is {h:.2} after noon was set");
    }
    // at a pole every hour is the same: no time is found there (the command takes the spawn's clock)
    assert!(s.world.next_local_hour(0, s.world.time, DVec3::Z, 12.0).is_none());
}

#[test]
fn timewarp_runs_the_clock_faster() {
    let (mut s, links) = server_with(1);
    s.tick();
    links[0].send(ToServer::Chat("/timewarp 100".into()));
    s.tick();
    let t0 = s.world.time;
    for _ in 0..10 {
        s.tick();
    }
    assert!((s.world.time - t0 - 10.0 * 100.0 / TICK_HZ).abs() < 1e-6, "{}", s.world.time - t0);
    let you = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::You { warp, .. } = m { Some(warp) } else { None }).next_back();
    assert_eq!(you, Some(100.0));
    links[0].send(ToServer::Chat("/timewarp up".into()));
    links[0].send(ToServer::Chat("/timewarp 0".into()));
    s.tick();
    assert_eq!(s.warp, 1000, "0 is refused, up is ten times");
}

/// `/heat <K>` warms (or with a minus cools) the whole planet's air by about K (bugs/2026-11-29_15-18-00: to see
/// what melts and what freezes); `/heat 0` gives the sun's own back.
#[test]
fn heat_warms_and_cools_the_whole_planet() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&c);
    let said = |s: &mut Server, line: &str| {
        c.send(ToServer::Chat(line.into()));
        s.tick();
        drain(&c).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect::<Vec<_>>().join("\n")
    };
    assert!(said(&mut s, "/heat").contains("the planet's air is as the sun leaves it"), "no heat laid on at first");
    assert!(said(&mut s, "/heat +20").contains("20 K warmer"));
    assert_eq!(s.weather.as_ref().unwrap().heat, 20.0);
    assert!(said(&mut s, "/heat -15").contains("15 K colder"));
    assert_eq!(s.weather.as_ref().unwrap().heat, -15.0);
    assert!(said(&mut s, "/heat hot").contains("usage"));
    assert!(said(&mut s, "/heat 0").contains("as the sun leaves it"));
    assert_eq!(s.weather.as_ref().unwrap().heat, 0.0);
}

/// /meteor's size and speed take a unit or none (the developer, 2026-12-03): a plain number is metres and m/s.
#[test]
fn meteor_numbers_take_their_units() {
    use super::commands::{with_unit, SIZE_UNITS, SPEED_UNITS};
    let size = |t: &str| with_unit(t, SIZE_UNITS);
    let speed = |t: &str| with_unit(t, SPEED_UNITS);
    assert_eq!((size("100"), size("1km"), size("1.5KM"), size("30cm"), size("2m"), size("500mm")), (Some(100.0), Some(1000.0), Some(1500.0), Some(0.3), Some(2.0), Some(0.5)));
    assert_eq!((speed("1000"), speed("1km/s"), speed("20km/s"), speed("3600km/h"), speed("250m/s")), (Some(1000.0), Some(1000.0), Some(20000.0), Some(1000.0), Some(250.0)));
    // a unit of the other kind, an unknown one, or none of a number: not taken
    assert_eq!((size("1km/s"), speed("1km"), size("1parsec"), size("km"), size(""), speed("fast")), (None, None, None, None, None, None));
}

#[test]
fn commands_complete_to_known_words() {
    // every line the completion list builds (engine::net::complete) is one the commands know
    let mut lines = vec!["/".to_string()];
    let mut full = Vec::new();
    while let Some(l) = lines.pop() {
        let (at, opts) = engine::net::complete(&l);
        // (the planet destroyer is never set off here, whatever the player's mode)
        if opts.is_empty() && !l.contains("destroyer") {
            full.push(l.trim_end().to_string());
        }
        lines.extend(opts.iter().map(|o| format!("{}{o} ", &l[..at])));
    }
    assert!(full.len() > 15, "{full:?}");
    let (mut s, links) = server_with(1);
    s.tick();
    drain(&links[0]);
    for l in &full {
        links[0].send(ToServer::Chat(l.clone()));
    }
    for _ in 0..full.len().div_ceil(MSGS_PER_TICK) {
        s.tick();
    }
    let answers: Vec<String> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert_eq!(answers.len(), full.len(), "{answers:?}");
    for (l, a) in full.iter().zip(&answers) {
        assert!(!["unknown command", "no play mode", "no block", "not a", "no fluid"].iter().any(|bad| a.starts_with(bad)), "{l}: {a}");
    }
}

#[test]
fn goto_takes_a_player_to_the_bodies_and_the_sun() {
    let (mut s, links) = server_with(1);
    let me = |s: &Server| s.clients[0].phys.pos;
    for (to, body) in [("Luna", 1), ("home", 0), ("luna", 1), ("terra", 0)] {
        links[0].send(ToServer::Chat(format!("/goto {to}")));
        s.tick();
        let b = &s.world.bodies[body];
        let r = (me(&s) - b.centre).length();
        assert!((r - b.top((me(&s) - b.centre) / r)).abs() < 3.0, "{to}: {r}");
        assert!(!phys::inside(&s.world, &s.clients[0].phys));
    }
    links[0].send(ToServer::Chat("/goto sun".into()));
    s.tick();
    assert!(me(&s).distance(s.world.bodies[0].spawn_point()) < 3.0, "survival stays");
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/goto sun".into()));
    s.tick();
    let x = s.world.to_inertial(me(&s));
    let d = (x - s.world.sky.sun(s.world.time)).length() / s.world.sky.sun_radius;
    assert!((d - SUN_VIEW).abs() < 0.1, "{d} sun radii away");
    let got: Vec<ToClient> = drain(&links[0]);
    for line in ["gone to the sun", "gone to Luna", "gone to Terra"] {
        assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t == line)), "{line}");
    }
}

/// /goto x,y,z (bugs/2026-11-25_20-15-07, a click on a place in the chat): creative stands on Terra's ground
/// over that direction; survival stays.
#[test]
fn goto_a_place_stands_creative_on_the_ground_there() {
    let (mut s, links) = server_with(1);
    let me = |s: &Server| s.clients[0].phys.pos;
    let d = (s.world.bodies[0].spawn + s.world.bodies[0].spawn.any_orthonormal_vector() * 0.05).normalize();
    let to = format!("/goto {:.3},{:.3},{:.3}", d.x, d.y, d.z);
    links[0].send(ToServer::Chat(to.clone()));
    s.tick();
    let b = &s.world.bodies[0];
    assert!(((me(&s) - b.centre).normalize() - b.spawn.normalize()).length() < 0.01, "survival stays");
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat(to));
    s.tick();
    let b = &s.world.bodies[0];
    let r = me(&s) - b.centre;
    assert!((r.normalize() - d).length() < 1e-3, "{r}");
    assert!((r.length() - b.top(r.normalize())).abs() < 3.0, "on the ground: {}", r.length() - b.top(r.normalize()));
    assert!(!phys::inside(&s.world, &s.clients[0].phys));
    let got: Vec<ToClient> = drain(&links[0]);
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t.starts_with("going to a place is creative's"))));
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t.starts_with("gone to ") && t.ends_with("on Terra"))));
}

/// Step 6a: what is laid on the giant (a death's pile, a throw, a dug block's drop) rests at the cloud tops where its
/// player stands, not up to FALL layers under them for ever; a bucket is not poured there (nothing holds water).
#[test]
fn a_death_on_the_giant_leaves_its_pile_on_the_cloud_tops_and_no_water_is_poured() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/goto jupiter".into()));
    l.send(ToServer::Chat("/playmode survival".into()));
    for _ in 0..60 {
        s.tick();
    }
    let feet = s.clients[0].phys.pos;
    assert_eq!(s.world.frame_at(feet), 3);
    l.send(ToServer::Chat("/give oak_log 5".into()));
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    assert!(s.clients[0].vitals.dead.is_some(), "dead");
    l.send(ToServer::Respawn);
    s.tick();
    // (its loose stacks given time to come to rest, ADR 0341)
    wait(&mut s, 3.0);
    let at = s.world.rigid.list.iter().find(|b| b.loose.is_some() && s.world.block_at(b.pos).body == 3).expect("a pile on the giant").pos;
    // within a pick-up of a player standing on the cloud tops over it
    let j = &s.world.bodies[3];
    let tops = j.centre + (at - j.centre).normalize() * j.radius;
    assert!(at.distance(tops) < 1.0 && at.distance(tops) < PICK, "the pile lies at the cloud tops: {} m from them", at.distance(tops));
    // the bucket: a creative pour at the feet is refused, no water is made
    l.send(ToServer::Chat("/playmode creative".into()));
    l.send(ToServer::Chat("/goto jupiter".into()));
    s.tick();
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), 3);
    let at = s.world.block_at(s.clients[0].phys.pos);
    let made = s.made;
    assert!(!s.bucket(0, at, false), "no water is poured on a gas body");
    assert_eq!(s.made, made);
}

/// Step 6a: a world of generation 6 welcomes with four bodies; /goto jupiter stands the player on the giant's cloud
/// tops (they hold it: the dive is not built), in its frame, out of every block; nothing can be dug or placed there;
/// the save keeps the giant as columns and no map, and loads again with the player where it was.
#[test]
fn goto_jupiter_stands_on_the_cloud_tops_and_saves() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let welcome = drain(&c).into_iter().find_map(|m| if let ToClient::Welcome { bodies, gen, .. } = m { Some((bodies, gen)) } else { None }).unwrap();
    assert_eq!((welcome.0.len(), welcome.1), (5, engine::world::GENERATION));
    assert_eq!(welcome.0[3], (256 * 11, None), "the giant: its columns' worth of radius and no map");
    assert!(engine::bodies::known_bodies(welcome.0.len(), welcome.1).is_ok());
    c.send(ToServer::Chat("/goto jupiter".into()));
    c.send(ToServer::Input(Input::default())); // walking, so the server steps the fall
    for _ in 0..120 {
        s.tick();
    }
    let got = drain(&c);
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t == "gone to Jupiter")), "{got:?}");
    let (w, me) = (&s.world, s.clients[0].phys);
    let j = &w.bodies[3];
    let over = (me.pos - j.centre).length() - j.radius;
    assert!(w.frame_at(me.pos) == 3 && (0.0..2.0).contains(&over) && me.on_ground, "{over} m over the cloud tops");
    assert!(!phys::inside(w, &s.clients[0].phys));
    // nothing to dig or place: /place under the feet does nothing
    c.send(ToServer::Chat("/place stone".into()));
    s.tick();
    assert_eq!(s.world.edit_count, 0);
    let save = s.snapshot();
    assert_eq!((save.gen, save.bodies.len(), save.bodies[3]), (engine::world::GENERATION, 5, (256 * 11, None)));
    let back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.bodies.len(), 5);
    for p in &save.players {
        let at = glam::DVec3::from_array(p.pos);
        assert_eq!(back.world.frame_at(at), 3, "{}", p.name);
        assert!(!phys::blocked(&back.world, at));
    }
}

/// Step 6b: on a new server Mars is a stub (its hash in the welcome, no map). /goto mars answers that its ground is
/// loading and leaves the player where it was; the ticks meanwhile do not wait, not even with rayon's global pool
/// held; once the ground is in (on a thread of its own) the player stands on Mars. The recording puts it in at the
/// same tick and replays to the same hash.
#[test]
fn goto_mars_waits_for_its_ground_off_the_tick_and_replays() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let rec = std::env::temp_dir().join(format!("technoape-lazy-{}.rec", std::process::id()));
    s.record(&rec).unwrap();
    assert!(!s.world.loaded(2) && s.world.bodies[2].map().is_none() && s.world.loader(2).is_some(), "Mars a stub at the start");
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    let welcome = drain(&c).into_iter().find_map(|m| if let ToClient::Welcome { bodies, .. } = m { Some(bodies) } else { None }).unwrap();
    assert_eq!(welcome[2].1, s.world.map_hash(2), "the welcome says Mars's hash");
    assert!(welcome[2].1.is_some());
    let before = s.clients[0].phys.pos;
    // every pool thread waits on a gate while Mars loads: the ticks still end
    let threads = rayon::current_num_threads();
    let gate = std::sync::Arc::new(std::sync::RwLock::new(()));
    let held = gate.write().unwrap();
    let (started_tx, started) = channel();
    for _ in 0..threads {
        let (gate, started_tx) = (gate.clone(), started_tx.clone());
        rayon::spawn(move || {
            started_tx.send(()).unwrap();
            drop(gate.read().unwrap());
        });
    }
    for _ in 0..threads {
        started.recv().unwrap();
    }
    c.send(ToServer::Chat("/goto mars".into()));
    let (done_tx, done) = channel();
    let t = std::thread::spawn(move || {
        for _ in 0..5 {
            s.tick();
        }
        done_tx.send(()).unwrap();
        s
    });
    let ended = done.recv_timeout(std::time::Duration::from_secs(10)).is_ok();
    drop(held);
    let mut s = t.join().unwrap();
    assert!(ended, "a tick waited on the global pool while Mars loaded");
    let got = drain(&c);
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t == "going to Mars: its ground is loading")), "{got:?}");
    // (the ground loads on its own thread, not the gated pool: a fast load can land within these ticks and send the
    // player on, so "waits" holds only while Mars is still out)
    assert!(s.world.loaded(2) || s.clients[0].phys.pos.distance(before) < 1.0, "the player waits where it was");
    let t0 = std::time::Instant::now();
    while !s.world.loaded(2) {
        assert!(t0.elapsed().as_secs() < 120, "Mars never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for _ in 0..60 {
        s.tick();
    }
    // (a fast load sends "gone" within the first ticks, in the drain above)
    let got: Vec<_> = got.into_iter().chain(drain(&c)).collect();
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t == "gone to Mars")), "{got:?}");
    let (w, me) = (&s.world, s.clients[0].phys);
    let m = &w.bodies[2];
    let over = (me.pos - m.centre).length() - m.top((me.pos - m.centre).normalize());
    assert!(w.frame_at(me.pos) == 2 && over.abs() < 3.0 && !phys::inside(w, &me), "{over} m over Mars's ground");
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    // (its checkpoints, every CHECK_EVERY ticks, hash the players too: the last ones are on Mars)
    assert!(r.server.world.loaded(2), "the replay put Mars in");
    assert_eq!((r.diverged, r.server.world.hash()), (None, s.world.hash()));
    assert!(r.checks >= 3, "{} checks", r.checks);
    let at = |s: &Server| s.clients.iter().map(|c| s.world.frame_at(c.phys.pos)).collect::<Vec<_>>();
    assert_eq!(at(&r.server), vec![2], "the replayed player is on Mars too");
}

/// Step 6c: a world of generation 7 welcomes with five bodies, the giant's icy moon a stub; /goto callisto waits for
/// its ground (off the tick) and leaves the player standing on it, in its frame, the giant over it; the save keeps
/// it and loads again with the player there. A generation 6 world still welcomes with four.
#[test]
fn goto_callisto_waits_for_its_ground_and_leaves_the_player_on_it() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    assert!(!s.world.loaded(4) && s.world.loader(4).is_some(), "the icy moon a stub at the start");
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    let welcome = drain(&c).into_iter().find_map(|m| if let ToClient::Welcome { bodies, gen, .. } = m { Some((bodies, gen)) } else { None }).unwrap();
    assert_eq!((welcome.0.len(), welcome.1), (5, engine::world::GENERATION));
    assert_eq!((welcome.0[4].0, welcome.0[4].1), (64, s.world.map_hash(4)));
    assert!(welcome.0[4].1.is_some() && engine::bodies::known_bodies(5, engine::world::GENERATION).is_ok());
    c.send(ToServer::Chat("/goto callisto".into()));
    s.tick();
    let got = drain(&c);
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t == "going to Callisto: its ground is loading")) || s.world.loaded(4), "{got:?}");
    let t0 = std::time::Instant::now();
    while !s.world.loaded(4) {
        assert!(t0.elapsed().as_secs() < 120, "the icy moon never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for _ in 0..60 {
        s.tick();
    }
    let got = drain(&c);
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t == "gone to Callisto")), "{got:?}");
    let (w, me) = (&s.world, s.clients[0].phys);
    let b = &w.bodies[4];
    let over = (me.pos - b.centre).length() - b.top((me.pos - b.centre).normalize());
    // (as Mars's test: stood just over its ground, not in it; with no input sent the player is not stepped down)
    assert!(w.frame_at(me.pos) == 4 && over.abs() < 3.0 && !phys::inside(w, &me), "{over} m over its ground");
    let save = s.snapshot();
    assert_eq!((save.gen, save.bodies.len()), (engine::world::GENERATION, 5));
    let back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.bodies.len(), 5);
    assert!(save.players.iter().all(|p| back.world.frame_at(glam::DVec3::from_array(p.pos)) == 4));
    assert_eq!(engine::bodies::find("callisto"), Some(4));
}

/// Step 6b review: with Mars's map on no disk its loader bakes it, and the bake runs on rayon's global pool; the
/// ticks still never wait for it (the pool held through five of them), and Mars comes in once the pool is free.
#[test]
fn a_mars_baked_on_arrival_does_not_hold_the_tick() {
    let seed = 4000 + (std::process::id() % 1000) as i32;
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, seed, 0.0, engine::world::GENERATION, rx);
    let file = engine::bodies::of(6)[2].bake.as_ref().unwrap().file(seed, s.world.bodies[2].n);
    let _ = std::fs::remove_file(&file);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    let threads = rayon::current_num_threads();
    let gate = std::sync::Arc::new(std::sync::RwLock::new(()));
    let held = gate.write().unwrap();
    let (started_tx, started) = channel();
    for _ in 0..threads {
        let (gate, started_tx) = (gate.clone(), started_tx.clone());
        rayon::spawn(move || {
            started_tx.send(()).unwrap();
            drop(gate.read().unwrap());
        });
    }
    for _ in 0..threads {
        started.recv().unwrap();
    }
    c.send(ToServer::Chat("/goto mars".into()));
    let (done_tx, done) = channel();
    let t = std::thread::spawn(move || {
        for _ in 0..5 {
            s.tick();
        }
        done_tx.send(()).unwrap();
        s
    });
    let ended = done.recv_timeout(std::time::Duration::from_secs(10)).is_ok();
    std::thread::sleep(std::time::Duration::from_millis(200));
    drop(held);
    let mut s = t.join().unwrap();
    assert!(ended, "a tick waited on the pool while Mars's map was baked");
    let t0 = std::time::Instant::now();
    while !s.world.loaded(2) {
        assert!(t0.elapsed().as_secs() < 300, "Mars never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    println!("Mars baked and in after {:.2} s with the pool free", t0.elapsed().as_secs_f64());
    let _ = std::fs::remove_file(&file);
}

/// Step 6b review: a body whose ground cannot be loaded (a map this build does not make) does not keep a player
/// held by it for ever: the held one goes back to the spawn, told why; the /goto that waited for it, and one after,
/// answer plainly that it cannot be loaded.
#[test]
fn a_body_that_cannot_be_loaded_lets_its_players_go() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    s.world.lazy[2].as_mut().unwrap().hash ^= 1;
    let rec = std::env::temp_dir().join(format!("technoape-failed-{}.rec", std::process::id()));
    s.record(&rec).unwrap();
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    drain(&c);
    let m = &s.world.bodies[2];
    let at = m.centre + DVec3::Y * (m.radius + engine::world::AMP + 50.0);
    c.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    c.send(ToServer::Chat("/goto mars".into()));
    for _ in 0..400 {
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
        if s.loads.failed.contains(&2) {
            break;
        }
    }
    for _ in 0..3 {
        s.tick();
    }
    let said: Vec<String> = drain(&c).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), 0, "back at the spawn, not held: {said:?}");
    assert!(s.loads.gotos.is_empty() && said.iter().filter(|t| t.contains("Mars's ground cannot be loaded")).count() >= 2, "{said:?}");
    c.send(ToServer::Chat("/goto mars".into()));
    s.tick();
    let said: Vec<String> = drain(&c).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert!(said.iter().any(|t| t.contains("Mars's ground cannot be loaded")) && s.loads.gotos.is_empty(), "{said:?}");
    for _ in 0..60 {
        s.tick();
    }
    // (the recording carries the hash this build cannot make: its replay fails at the same tick, `Ev::Body`)
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert_eq!((r.diverged, r.server.clients[0].phys.pos), (None, s.clients[0].phys.pos));
}

/// Step 6b review: a body whose ground is not in yet has no ground: its cells read as air (as a gas body's), and a
/// player there (a client may put itself anywhere) changes nothing on it: edits, buckets, pick-ups and items to the
/// ground are refused with a word why, so no hole or floating pile is left for the real ground to meet.
#[test]
fn nothing_is_changed_on_a_body_not_in_yet() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    c.send(ToServer::Creative(true));
    c.send(ToServer::Chat("/give stone 8".into()));
    s.tick();
    drain(&c);
    let deep = Block { body: 2, face: 0, pos: glam::IVec3::new(10, 10, 1) };
    assert_eq!(s.world.block(deep), AIR, "a stub's cells are air, not the seed's noise land");
    let m = &s.world.bodies[2];
    let at = m.centre + DVec3::Y * (m.radius + 2.0);
    let under = s.world.block_at(at - DVec3::Y * 1.5);
    c.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    c.send(ToServer::Edit { seq: 1, shape: Shape::one(under), material: BLOCKS.id("stone"), put: None });
    c.send(ToServer::Edit { seq: 2, shape: Shape::one(under), material: AIR, put: None });
    c.send(ToServer::Items { seq: 3, from: (Holder::Ape, 0), to: (Holder::Ground, 0), n: 8 });
    c.send(ToServer::Bucket { seq: 4, at: under, fill: false });
    c.send(ToServer::Take { seq: 5, at: under });
    s.tick();
    let got = drain(&c);
    for seq in 1..=5 {
        assert!(got.contains(&ToClient::Done { seq, ok: false }), "{seq} refused: {:?}", got.iter().filter(|m| matches!(m, ToClient::Done { .. })).collect::<Vec<_>>());
    }
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("Mars's ground is not in yet"))), "told why");
    assert!(s.world.edits.keys().all(|k| k.body != 2) && s.piles.keys().all(|b| b.0 != 2), "nothing left on the stub");
}

/// Step 6b review: a server whose bodies are all in from the start (`Server::baked`: the soak, the bots' tests)
/// records no `Ev::Lazy`, so its replay has Mars in from the start too: a player gone to Mars falls the same.
/// (The lazy recording's replay: `goto_mars_waits_for_its_ground_off_the_tick_and_replays`.)
#[test]
fn an_eager_recording_with_a_player_on_mars_replays() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 64, 3, rx);
    assert!(s.world.loaded(2) && s.world.bodies[2].map().is_some(), "Mars in from the start");
    let rec = std::env::temp_dir().join(format!("technoape-eager-{}.rec", std::process::id()));
    s.record(&rec).unwrap();
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    c.send(ToServer::Chat("/goto mars".into()));
    for _ in 0..200 {
        s.tick();
    }
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), 2, "on Mars");
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert_eq!((r.diverged, r.server.world.hash(), r.server.clients[0].phys.pos), (None, s.world.hash(), s.clients[0].phys.pos));
}

/// Step 6b review: a map asked for again and again while its body loads is queued once and sent once; one whose
/// body cannot be loaded is dropped, not kept in the queue for ever.
#[test]
fn a_map_asked_for_a_loading_body_is_queued_and_sent_once() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    drain(&c);
    let h = s.world.map_hash(2).unwrap();
    for _ in 0..5 {
        c.send(ToServer::Map(h));
    }
    s.tick();
    assert_eq!(s.loads.maps.len(), 1, "one entry for five asks");
    let t0 = std::time::Instant::now();
    while !s.world.loaded(2) {
        assert!(t0.elapsed().as_secs() < 120, "Mars never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.tick();
    c.send(ToServer::Map(h));
    s.tick();
    let firsts = drain(&c).into_iter().filter(|m| matches!(m, ToClient::Map { piece: 0, .. })).count();
    assert_eq!((firsts, s.loads.maps.len()), (1, 0), "the map sent once");
    // a body this build cannot load (another map's hash): its asks are dropped
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    s.world.lazy[2].as_mut().unwrap().hash ^= 1;
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    c.send(ToServer::Map(s.world.map_hash(2).unwrap()));
    for _ in 0..200 {
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
        if s.loads.failed.contains(&2) {
            break;
        }
    }
    s.tick();
    assert!(s.loads.failed.contains(&2) && s.loads.maps.is_empty(), "the failed body's asks are dropped: {:?}", s.loads.maps);
}

#[test]
fn goto_knows_the_bodies_by_name_only() {
    // bugs/2026-11-11_13-10-42: planet and moon are gone, Terra and Luna are the names
    let (mut s, links) = server_with(1);
    s.tick();
    drain(&links[0]);
    for to in ["planet", "moon"] {
        links[0].send(ToServer::Chat(format!("/goto {to}")));
    }
    links[0].send(ToServer::Chat("/help".into()));
    s.tick();
    let a: Vec<String> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert!(a[0].starts_with("usage: /goto") && a[1].starts_with("usage: /goto"), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("planet") || l.contains("moon")), "{a:?}");
    // the usage names this world's bodies, the help Mars too (a new world's)
    let names: Vec<String> = s.world.bodies.iter().map(|b| b.name.to_lowercase()).collect();
    assert!(a[0].starts_with(&format!("usage: /goto {}|sun\n", names.join("|"))), "{a:?}");
    assert!(a[2].contains("luna, mars"), "{a:?}");
}

#[test]
fn place_puts_a_block_under_the_player_or_where_it_is_told() {
    // bugs/2026-11-11_13-03-12
    let (mut s, links) = server_with(2);
    s.tick();
    drain(&links[0]);
    drain(&links[1]);
    let feet = s.clients[0].phys.pos;
    let under = s.world.block_at(feet - phys::up(&s.world, feet) * 0.5);
    let there = Block { pos: under.pos + glam::IVec3::new(3, 0, 4), ..under };
    let (p, q) = (under.pos, there.pos);
    links[0].send(ToServer::Chat("/place blue lamp".into()));
    links[0].send(ToServer::Chat(format!("/place copper {} {} {} {}", there.face, q.x, q.y, q.z)));
    links[0].send(ToServer::Chat("/place nothing".into()));
    links[0].send(ToServer::Chat(format!("/place stone {} {} {} {}", under.face, p.x, p.y, p.z + 1)));
    // (the review) a face that is none, a negative one too, and a place off the grid are refused
    for bad in ["-1 5 5 0", "6 5 5 0", "0 5 5 2000000000", "0 -5 5 0"] {
        links[0].send(ToServer::Chat(format!("/place stone {bad}")));
    }
    s.tick();
    assert_eq!((s.world.block(under), s.world.block(there)), (BLOCKS.id("blue lamp"), BLOCKS.id("copper")));
    let a: Vec<String> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert_eq!(a.len(), 8, "{a:?}");
    assert!(a[4..].iter().all(|t| t.starts_with("no such block on")), "{a:?}");
    assert!(a[0].starts_with("placed blue lamp at face") && a[1].starts_with("placed copper"), "{a:?}");
    assert!(a[2].starts_with("no block 'nothing'"), "{a:?}");
    assert!(a[3].starts_with("a player stands there"), "a solid block never traps a player: {a:?}");
    let edits: usize = drain(&links[1]).into_iter().map(|m| if let ToClient::Edits(e) = m { e.len() } else { 0 }).sum();
    assert_eq!(edits, 2, "everyone sees the blocks");
}

/// Puts player 0 `metres` over the ground at `on_land`'s spot, walking (an empty input), and ticks until
/// it has stood still on the ground for a second; its health then.
fn drop_from(s: &mut Server, l: &Link<ToServer, ToClient>, metres: f64) -> u8 {
    let (pole, _) = on_land(s);
    let up = phys::up(&s.world, pole);
    l.send(ToServer::Move { pos: (pole + up * (metres - 2.0)).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Input(Input::default()));
    for _ in 0..140 {
        s.tick();
    }
    assert!(s.clients[0].phys.on_ground, "landed");
    s.clients[0].vitals.health
}

/// Drops `n` layers of sand on a survival player standing on the ground (the developer, 2026-11-13: sand
/// buries and hurts, ADR 0079) and waits `secs`; its health then and the sand's cells.
fn bury(n: i32, secs: f64) -> (u8, Option<String>, Vec<u16>) {
    bury_in(BLOCKS.id("sand"), n, secs)
}

/// `bury` with layers of block `sand`.
fn bury_in(sand: u16, n: i32, secs: f64) -> (u8, Option<String>, Vec<u16>) {
    let (mut s, links) = server_with(1);
    drop_from(&mut s, &links[0], 0.0);
    let pos = s.clients[0].phys.pos;
    let up = phys::up(&s.world, pos);
    let feet = s.world.block_at(pos + up * 0.5);
    // a slab 3 x 3 wide (a single column two high would slide off itself, to its angle of rest)
    for k in 0..n {
        for (di, dj) in (-1..=1).flat_map(|i| (-1..=1).map(move |j| (i, j))) {
            let b = Block { pos: feet.pos + glam::IVec3::new(di, dj, 4 + k), ..feet };
            s.world.set_block(b, sand);
            s.falls.poke(b);
        }
    }
    for _ in 0..(secs * 20.0) as usize {
        s.tick();
    }
    let cells = (0..3).map(|k| s.world.block(Block { pos: feet.pos + glam::IVec3::Z * k, ..feet })).collect();
    (s.clients[0].vitals.health, s.clients[0].vitals.dead.clone(), cells)
}

#[test]
fn sand_over_the_head_takes_breath_then_health() {
    let sand = BLOCKS.id("sand");
    let (health, _, cells) = bury(2, 25.0);
    assert_eq!(cells, [sand, sand, AIR], "the sand settles in the player's cells, feet and head");
    assert!(health < vitals::MAX, "buried to the eyes for 25 s hurts: health {health}");
    let (early, _, _) = bury(2, 5.0);
    assert_eq!(early, vitals::MAX, "a breath held: the first seconds cost nothing");
    let (_, dead, _) = bury(2, 60.0);
    assert!(dead.is_some_and(|d| d.contains("buried")), "staying under kills, by burial");
}

/// ADR 0094 (mining.md 2: a drop hurts who is under it): rock falling through a player's head hits it once, by
/// `ROCK_HIT`; one layer then lies at the feet, which costs no breath. Sand hits nothing (it only buries).
#[test]
fn falling_rock_hits_the_head_it_falls_through() {
    let rubble = BLOCKS.id("granite rubble");
    let (health, _, cells) = bury_in(rubble, 1, 5.0);
    assert_eq!(cells[..2], [rubble, AIR], "it fell through the head to the feet");
    assert_eq!(health, vitals::MAX - ROCK_HIT);
}

/// ADR 0094: a survival dig of granite on a joint loosens 2 to 5 more of it along the joint into rubble; a dig off
/// every crack takes the one block.
#[test]
fn a_dig_on_a_crack_drops_rubble_along_it() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    let granite = BLOCKS.id("granite");
    let rubble = BLOCKS.get(granite).unwrap().rubble.unwrap();
    // the ground under the player (whose feet are in `under`) made a granite floor three deep
    let cell = |di: i32, dj: i32, dl: i32| Block { pos: under.pos + glam::IVec3::new(di, dj, -dl), ..under };
    let near: Vec<Block> = (-6..=6).flat_map(|di| (-6..=6).flat_map(move |dj| (1..=3).map(move |dl| cell(di, dj, dl)))).collect();
    for &b in &near {
        s.world.set_block(b, granite);
    }
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let mut seq = 0;
    let mut dig = |s: &mut Server, b: Block| {
        seq += 1;
        let one = Shape::one(b);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, edit::dig_time(&s.world, &one) * 1.05);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        assert!(drain(l).contains(&ToClient::Done { seq, ok: true }), "dug {b:?}");
    };
    let reach = |b: &&Block| s.world.block_centre(**b).distance(pole) < 6.0 && b.pos.z == under.pos.z - 1;
    let on = *near.iter().filter(reach).find(|b| engine::crack::of(&s.world, **b) & engine::crack::HIT != 0).expect("a joint near");
    let off = *near.iter().filter(reach).find(|b| engine::crack::of(&s.world, **b) & engine::crack::HIT == 0).expect("solid rock near");
    let loose = engine::crack::drop(&s.world, on, granite);
    assert!((2..=5).contains(&loose.len()));
    dig(&mut s, on);
    let count = |s: &Server| near.iter().filter(|b| s.world.block(**b) == rubble).count();
    assert_eq!(count(&s), 1 + loose.len(), "the dug block and its neighbours along the joint");
    assert!(loose.iter().all(|b| s.world.block(*b) == rubble));
    if !loose.contains(&off) {
        dig(&mut s, off);
        assert_eq!(count(&s), 2 + loose.len(), "off the cracks: the one block");
    }
    assert!(s.item_ledger().is_empty());
}

/// ADR 0112 (mining.md 2, undercut and drop): a survival player who digs the last cell of a 3 x 3 room under shale
/// (span 1) brings the slab over its centre down as rubble; in creative the roof stays.
#[test]
fn digging_out_a_room_under_shale_drops_its_roof() {
    for creative in [false, true] {
        let (mut s, links) = server_with(1);
        let l = &links[0];
        let (pole, under) = on_land(&s);
        let shale = BLOCKS.id("shale");
        let rubble = BLOCKS.get(shale).unwrap().rubble.unwrap();
        // under the ground beside the player: shale 6 deep, a room at its 5th layer dug out but for one corner
        let cell = |di: i32, dj: i32, dl: i32| Block { pos: under.pos + glam::IVec3::new(di, dj, -dl), ..under };
        let near: Vec<Block> = (2..=8).flat_map(|di| (-3..=3).flat_map(move |dj| (1..=6).map(move |dl| cell(di, dj, dl)))).collect();
        for &b in &near {
            let room = b.pos.z == under.pos.z - 5 && (b.pos.x - under.pos.x - 5).abs() <= 1 && (b.pos.y - under.pos.y).abs() <= 1;
            s.world.set_block(b, if room { AIR } else { shale });
        }
        let last = cell(4, -1, 5);
        s.world.set_block(last, shale);
        if creative {
            l.send(ToServer::Chat("/playmode creative".into()));
        }
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        s.tick();
        let loose = engine::crack::drop(&s.world, last, shale);
        let slab = engine::crack::undercut(&s.world, &[last], &loose);
        assert!(!slab.is_empty() && slab.iter().all(|b| (b.pos.x, b.pos.y) == (cell(5, 0, 0).pos.x, cell(5, 0, 0).pos.y)), "{slab:?}");
        let one = Shape::one(last);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        let t = edit::dig_time(&s.world, &one) * 1.05;
        wait(&mut s, t);
        l.send(ToServer::Edit { seq: 1, shape: one, material: AIR, put: None });
        s.tick();
        assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }));
        let count = near.iter().filter(|b| s.world.block(**b) == rubble).count();
        if creative {
            assert_eq!(count, 0, "creative takes the one block");
            assert!(slab.iter().all(|b| s.world.block(*b) == shale), "and the roof stays");
        } else {
            assert_eq!(count, 1 + loose.len() + slab.len(), "the dug block, its crack's and the slab, as rubble");
            assert!(s.item_ledger().is_empty());
        }
    }
}

#[test]
fn sand_at_the_feet_only_does_not_hurt() {
    let (health, _, cells) = bury(1, 25.0);
    assert_eq!(cells[..2], [BLOCKS.id("sand"), AIR], "one block settles at the feet");
    assert_eq!(health, vitals::MAX);
}

fn vitals_of(got: &[ToClient]) -> Vec<(u8, u8, Option<String>)> {
    got.iter().filter_map(|m| if let ToClient::Vitals { health, hunger, dead, .. } = m { Some((*health, *hunger, dead.clone())) } else { None }).collect()
}

fn chats(got: &[ToClient]) -> Vec<String> {
    got.iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t.clone()) } else { None }).collect()
}

#[test]
fn a_hard_landing_hurts_by_its_speed_and_a_soft_one_or_creative_does_not() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    assert_eq!(vitals_of(&drain(l)), vec![(20, 20, None)], "sent on join");
    assert_eq!(drop_from(&mut s, l, 2.5), 20, "a short drop is free");
    let h = drop_from(&mut s, l, 13.0);
    assert!((9..=11).contains(&(20 - h)), "13 m costs about 10: {h} left");
    let got = drain(l);
    assert!(vitals_of(&got).iter().any(|v| v.0 == h), "the client is told: {:?}", vitals_of(&got));
    l.send(ToServer::Creative(true));
    assert_eq!(drop_from(&mut s, l, 30.0), h, "creative takes no impact");
}

#[test]
fn a_cliff_on_luna_costs_what_its_landing_speed_says() {
    // whatever Luna's pull is: the damage follows the speed, so a weak pull lands softly
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::Chat("/goto luna".into()));
    s.tick();
    let feet = s.clients[0].phys.pos;
    let (up, g) = phys::pull(&s.world, feet);
    l.send(ToServer::Move { pos: (feet + up * 18.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Input(Input::default()));
    // Luna has no air and a vacuum harms on its own clock (ADR 0334): only the landing tick's loss is the impact
    // (give or take a point of the vacuum's, the tolerance below)
    let mut before = s.clients[0].vitals.health;
    for _ in 0..400 {
        before = s.clients[0].vitals.health;
        s.tick();
        if s.clients[0].phys.on_ground {
            break;
        }
    }
    let want = vitals::impact_damage((2.0 * g * 18.0).sqrt());
    assert!(s.clients[0].phys.on_ground);
    assert!(before.saturating_sub(s.clients[0].vitals.health).abs_diff(want) <= 1, "{} left of {before}, {want} expected under a pull of {g}", s.clients[0].vitals.health);
}

/// Luna's suit: on Luna a suited player breathes from its tank past the 30 s a breath lasts and the vacuum does
/// nothing, the tank down by the time spent; without it the vacuum and the held breath hurt. The place button with
/// an oxygen tank in hand (`ToServer::Eat`) fills the suit again.
#[test]
fn a_suit_breathes_on_luna_and_an_oxygen_tank_fills_it() {
    let on_luna_for = |suited: Option<u64>, secs: usize| {
        let (mut s, links) = server_with(1);
        links[0].send(ToServer::Chat("/goto luna".into()));
        s.tick();
        let suit = ITEMS.named("space suit").unwrap();
        if let Some(payload) = suited {
            s.clients[0].slots[items::WEAR_AT + 1] = Some(Stack { payload, ..Stack::new(suit, 1) });
        }
        links[0].send(ToServer::Input(Input::default()));
        for _ in 0..secs * 20 {
            s.tick();
        }
        (s, links)
    };
    let on_luna = |suited: bool| on_luna_for(suited.then_some(0), 40);
    // a suit out of air is no gas mask: the vacuum hurts within seconds, before the held breath runs out
    let (e, _) = on_luna_for(Some(0xffff_ffff), 5);
    assert!(e.clients[0].vitals.health < vitals::MAX, "an empty tank shields nothing");
    let (mut s, links) = on_luna(true);
    assert_eq!((s.clients[0].vitals.health, s.clients[0].breath.shown()), (vitals::MAX, vitals::MAX), "suited: no harm, a full breath");
    let (k, suit) = items::suit_worn(&s.clients[0].slots).unwrap();
    let air = items::suit_left(&suit, s.clients[0].slots[k].unwrap().payload).0;
    assert!((suit.air_s - air - 40.0).abs() < 1.0, "the tank down by the 40 s: {air} s left");
    let (b, _) = on_luna(false);
    assert!(b.clients[0].vitals.health < vitals::MAX, "bare: the vacuum hurts");
    let tank = ITEMS.named("oxygen tank").unwrap();
    s.clients[0].slots[0] = Some(Stack::new(tank, 1));
    s.clients[0].hand = 0;
    links[0].send(ToServer::Eat);
    s.tick();
    let air = items::suit_left(&suit, s.clients[0].slots[k].unwrap().payload).0;
    assert!(air > suit.air_s - 0.5, "filled: {air} s");
    assert!(s.clients[0].slots[0].is_some_and(|t| t.item == tank && t.payload > 0), "the tank keeps what it gave");
}

#[test]
fn landing_in_water_costs_nothing() {
    let (mut s, links) = server_with(1);
    let b = &s.world.bodies[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) < sea - 3.0)
        .expect("the planet has sea");
    let at = b.centre + d * (sea + 15.0);
    links[0].send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Input(Input::default()));
    for _ in 0..200 {
        s.tick();
    }
    assert_eq!(s.clients[0].vitals.health, 20);
}

#[test]
fn death_stops_the_player_tells_everyone_and_lasts_until_a_respawn() {
    let (mut s, links) = server_with(2);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    drain(&links[1]);
    assert_eq!(drop_from(&mut s, &links[0], 45.0), 0);
    let cause = s.clients[0].vitals.dead.clone().expect("dead");
    assert!(cause.starts_with("ape hit the ground at ") && cause.ends_with(" m/s"), "{cause}");
    let got = drain(&links[1]);
    assert!(chats(&got).contains(&cause), "everyone is told");
    assert_eq!(events(&got), vec![Event::Died { by: s.clients[0].player.id }], "a death is an event (ADR 0149)");
    assert!(vitals_of(&drain(&links[0])).contains(&(0, 20, Some(cause.clone()))));
    // dead, it moves nothing and edits nothing
    let at = s.clients[0].phys.pos;
    let (_, under) = on_land(&s);
    links[0].send(ToServer::Move { pos: (at + DVec3::X * 50.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Input(Input { mv: [1.0, 0.0], jump: true, ..Default::default() }));
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(under), material: AIR, put: None });
    links[0].send(ToServer::Chat("/heal".into()));
    for _ in 0..20 {
        s.tick();
    }
    assert!(s.clients[0].phys.pos.distance(at) < 0.05, "moved {}", s.clients[0].phys.pos.distance(at));
    let got = drain(&links[0]);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: false }));
    assert!(chats(&got).contains(&"you are dead: respawn first".to_string()));
    // a dead player who leaves is dead when it comes back, through a save too
    drop(links);
    s.tick();
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let (tx, rx) = channel();
    back.accept = rx;
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello("ape".into()));
    back.tick();
    assert_eq!(back.clients[0].vitals.dead.as_ref(), Some(&cause));
    assert!(vitals_of(&drain(&c)).contains(&(0, 20, Some(cause.clone()))));
    // a respawn: at the spawn, full again, and what it carried left lying where it died (ADR 0047)
    let dirt = Some(Stack::new(BLOCKS.id("dirt"), 5));
    back.clients[0].slots[3] = dirt;
    c.send(ToServer::Respawn);
    back.tick();
    let me = &back.clients[0];
    assert!(held(&me.slots).is_empty() && lying(&back) == vec![dirt], "{:?}", held(&me.slots));
    assert!(me.phys.pos.distance(back.world.bodies[0].spawn_point()) < 1.0);
    assert_eq!(me.vitals, Vitals::default());
    let got = drain(&c);
    assert_eq!(vitals_of(&got), vec![(20, 20, None)]);
    // the pile laid is an event, at the death mark's cell (ADR 0149)
    assert_eq!(events(&got), vec![Event::Laid { at: me.marks.death[0], by: me.player.id }]);
}

#[test]
fn hunger_follows_the_player_s_steps_not_the_warped_clock() {
    let (mut s, links) = server_with(2);
    links[0].send(ToServer::Chat("/timewarp 10000".into()));
    links[0].send(ToServer::Input(Input { mv: [1.0, 0.0], jump: true, fwd: [1.0, 0.0, 0.0], ..Default::default() }));
    links[1].send(ToServer::Creative(true));
    links[1].send(ToServer::Input(Input { mv: [1.0, 0.0], ..Default::default() }));
    for _ in 0..200 {
        s.tick(); // 10 s, more than 3 game years at the warp
    }
    let lost = 20.0 - s.clients[0].vitals.hunger;
    let want = 10.0 / engine::phys::DT * vitals::WALK_DRAIN * vitals::DRAIN; // a bar in a day and a half standing (2026-11-29)
    assert!((lost - want).abs() < 1e-6, "walking 10 s costs {want}, not {lost}");
    assert_eq!(s.clients[1].vitals, Vitals::default(), "creative drains nothing");
    // a block dug costs a twentieth of a point
    let ground = s.world.bodies[0].centre + DVec3::Z * s.world.bodies[0].height(DVec3::Z);
    let deep = s.world.block_at(ground - DVec3::Z * 6.0);
    links[0].send(ToServer::Move { pos: (ground + DVec3::Z).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Input(Input::default()));
    s.tick();
    let h = s.clients[0].vitals.hunger;
    // (a survival dig is held for its time first, ADR 0034; standing that long drains a little too)
    let brush = Shape { max: deep.pos + 1, ..Shape::one(deep) };
    links[0].send(ToServer::Dig(Some(brush)));
    s.tick();
    let t = edit::dig_time(&s.world, &brush);
    wait(&mut s, t);
    links[0].send(ToServer::Edit { seq: 1, shape: brush, material: AIR, put: None });
    s.tick();
    let (lost, stood) = (h - s.clients[0].vitals.hunger, (t as f64 + 1.0) * 20.0 / sky::DAY);
    assert!(lost > 8.0 * vitals::DIG - 1e-9 && lost < 8.0 * vitals::DIG + stood, "{h} to {}: {lost}", s.clients[0].vitals.hunger);
}

#[test]
fn structure_stands_a_structure_file_near_the_player_and_refuses_what_is_no_name() {
    let (mut s, links) = server_with(1);
    s.data = "../../data".into();
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    s.tick();
    drain(l);
    let log = BLOCKS.placeable().find(|d| d.name == "log").unwrap().id;
    let here = s.world.block_at(s.clients[0].phys.pos);
    let logs = |s: &Server| (-12..=12).flat_map(|i| (-12..=12).flat_map(move |j| (-4..=14).map(move |k| glam::IVec3::new(i, j, k)))).filter(|d| s.world.block(Block { pos: here.pos + *d, ..here }) == log).count();
    let before = logs(&s);
    for line in ["/structure oak 3", "/structure", "/structure ../Cargo", "/structure no_such", "/structure oak x", "/structure CON"] {
        l.send(ToServer::Chat(line.into()));
    }
    s.tick();
    let got = drain(l);
    let a = chats(&got);
    assert!(a[0].starts_with("placed oak: "), "{a:?}");
    assert!(logs(&s) >= before + 3, "an oak's trunk stands near: {} logs, {before} before", logs(&s));
    // the players are told of every block, as of any edit
    assert!(got.iter().any(|m| matches!(m, ToClient::Edits { .. })), "no edits were sent");
    assert!([1, 2, 4, 5].iter().all(|i| a[*i].starts_with("usage: /structure")), "{a:?}");
    assert!(a[3].starts_with("no structure 'no_such'"), "{a:?}");
}

/// ADR 0298: a killed deer leaves its hide beside its meat (half its meat), the ledger exact; clothes go into their
/// part's slot and nowhere else, and a save from before the clothes slots loads with none worn.
#[test]
fn a_deer_leaves_a_hide_and_clothes_go_on_their_part() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let feet = s.clients[0].phys.pos;
    let d = (feet - s.world.bodies[0].centre).normalize();
    let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
    let deer = s.herds.add(&s.world, "deer", (d + fwd * 2.0 / s.world.bodies[0].radius).normalize(), DVec3::X, s.herds.clock).unwrap();
    let meat_n = s.herds.kinds[s.herds.find(deer).unwrap().kind as usize].meat as u16;
    let hand = s.clients[0].hand as usize;
    let axe = ITEMS.named("flint pick").unwrap();
    // (wounded to one point short of death: the blow that kills is the one looked at)
    let health = s.herds.kinds[s.herds.find(deer).unwrap().kind as usize].health;
    s.herds.wounds.insert(deer, engine::herds::Wound { taken: health - 1, hit: 0, bite: 0 });
    s.clients[0].slots[hand] = Some(items::Stack::new(axe, 1));
    *s.item_made.entry(axe).or_default() += 1;
    l.send(ToServer::Hit(deer));
    s.tick();
    assert!(s.herds.find(deer).is_none(), "the deer died");
    let laid = |item: u16| lying(&s).iter().flatten().filter(|st| st.item == item).map(|st| st.n).sum::<u16>();
    let hide = ITEMS.named("hide").unwrap();
    assert!(meat_n >= 2 && laid(hide) == meat_n / 2, "{} hides for {meat_n} meat", laid(hide));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    drain(l);
    // a fibre cap onto the head: taken; leather boots onto the head: refused; onto the feet: taken
    l.send(ToServer::Chat("/give fibre cap".into()));
    l.send(ToServer::Chat("/give leather boots".into()));
    s.tick();
    let at = |s: &Server, n: &str| s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == ITEMS.named(n).unwrap())).unwrap() as u16;
    let (cap, boots) = (at(&s, "fibre cap"), at(&s, "leather boots"));
    let mv = |seq, from, to, n| ToServer::Items { seq, from, to, n };
    l.send(mv(1, (Holder::Ape, cap), (Holder::Ape, items::WEAR_AT as u16), 1));
    l.send(mv(2, (Holder::Ape, boots), (Holder::Ape, items::WEAR_AT as u16 + 1), 1));
    l.send(mv(3, (Holder::Ape, boots), (Holder::Ape, items::WEAR_AT as u16 + 3), 1));
    s.tick();
    let got = drain(l);
    for (seq, ok) in [(1, true), (2, false), (3, true)] {
        assert!(got.contains(&ToClient::Done { seq, ok }), "move {seq}");
    }
    let w = items::warmth(&s.clients[0].slots);
    assert!((w - (ITEMS.get(ITEMS.named("fibre cap").unwrap()).unwrap().warmth + ITEMS.get(ITEMS.named("leather boots").unwrap()).unwrap().warmth) as f64).abs() < 1e-6, "{w}");
    // a save of before: its slots end at the grid's cells; loaded, the clothes slots are there and empty
    let mut old = s.snapshot();
    old.players[0].slots.truncate(items::WEAR_AT);
    let back = Server::from_save(old, channel().1);
    let got = &back.absent["ape"].slots;
    assert!(got.len() == items::SLOTS && got[items::WEAR_AT..].iter().all(Option::is_none) && items::count(got, ITEMS.named("fibre cap").unwrap()) == 0);
}

/// The offhand (bugs/2026-11-30_18-41-54): a slot after the clothes that takes any item; a torch moved into it
/// stays the player's; a save of before (its slots ending at the clothes) loads with it empty, the clothes kept.
#[test]
fn the_offhand_takes_any_item_and_an_old_save_gets_one() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Chat("/give torch 3".into()));
    l.send(ToServer::Chat("/give fibre cap".into()));
    s.tick();
    let at = |s: &Server, n: &str| s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == ITEMS.named(n).unwrap())).unwrap() as u16;
    let mv = |seq, from, to, n| ToServer::Items { seq, from, to, n };
    l.send(mv(1, (Holder::Ape, at(&s, "torch")), (Holder::Ape, items::OFFHAND as u16), 3));
    l.send(mv(2, (Holder::Ape, at(&s, "fibre cap")), (Holder::Ape, items::WEAR_AT as u16), 1));
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }) && got.contains(&ToClient::Done { seq: 2, ok: true }), "{got:?}");
    assert_eq!(s.clients[0].slots[items::OFFHAND], Some(Stack::new(ITEMS.named("torch").unwrap(), 3)));
    // the others see it in the left hand (and its light): the roster names it
    assert!(got.iter().any(|m| matches!(m, ToClient::Players(v) if v[0].off == ITEMS.named("torch").unwrap())), "the roster's offhand");
    let mut old = s.snapshot();
    old.players[0].slots.truncate(items::OFFHAND);
    let back = Server::from_save(old, channel().1);
    let got = &back.absent["ape"].slots;
    assert!(got.len() == items::SLOTS && got[items::OFFHAND].is_none() && got[items::WEAR_AT].is_some(), "{got:?}");
    // a save from before the armour's own slots (ADR 0479): a chest plate worn in the shirt's slot moves to its own
    let mut old = s.snapshot();
    old.players[0].slots.truncate(items::ARMOUR_AT);
    old.players[0].slots[items::WEAR_AT + 1] = Some(Stack::new(ITEMS.named("copper chestplate").unwrap(), 1));
    let back = Server::from_save(old, channel().1);
    let got = &back.absent["ape"].slots;
    assert!(got.len() == items::SLOTS && got[items::ARMOUR_AT] == Some(Stack::new(ITEMS.named("copper chestplate").unwrap(), 1)) && got[items::WEAR_AT + 1].is_none() && got[items::OFFHAND].is_some(), "{got:?}");
    // and from before the helmet's and boots' own (ADR 0481): a helmet worn in the cap's slot moves to its own
    let mut old = s.snapshot();
    old.players[0].slots.truncate(items::ARMOUR_AT + 2);
    old.players[0].slots[items::WEAR_AT] = Some(Stack::new(ITEMS.named("iron helmet").unwrap(), 1));
    let back = Server::from_save(old, channel().1);
    let got = &back.absent["ape"].slots;
    assert!(got.len() == items::SLOTS && got[items::ARMOUR_AT + 2] == Some(Stack::new(ITEMS.named("iron helmet").unwrap(), 1)) && got[items::WEAR_AT].is_none(), "{got:?}");
}

/// ADR 0211: `Hit` with the flint pick kills a hare in one blow, its meat laid in a pile, the ledger exact and
/// the axe worn; out of reach or too soon after the last, nothing; a fist on a deer only hurts it.
#[test]
fn a_hare_hit_with_the_flint_pick_dies_and_leaves_meat() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let feet = s.clients[0].phys.pos;
    let d = (feet - s.world.bodies[0].centre).normalize();
    let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
    let hare = s.herds.add(&s.world, "hare", (d + fwd * 2.0 / s.world.bodies[0].radius).normalize(), DVec3::X, s.herds.clock).unwrap();
    let far = s.herds.add(&s.world, "deer", (d + fwd * 30.0 / s.world.bodies[0].radius).normalize(), DVec3::X, s.herds.clock).unwrap();
    let hand = s.clients[0].hand as usize;
    let axe = ITEMS.named("flint pick").unwrap();
    s.clients[0].slots[hand] = Some(items::Stack::new(axe, 1));
    *s.item_made.entry(axe).or_default() += 1;
    l.send(ToServer::Hit(far));
    s.tick();
    assert!(s.herds.find(far).is_some() && s.herds.wounds.is_empty(), "out of reach: nothing");
    l.send(ToServer::Hit(hare));
    s.tick();
    assert!(s.herds.find(hare).is_none(), "one blow of 4 kills a hare");
    // ADR 0231: the players near are told where it fell
    let killed = events(&drain(l)).into_iter().find_map(|e| if let Event::Killed { id, kind, .. } = e { Some((id, kind)) } else { None });
    assert_eq!(killed.map(|k| (k.0, s.herds.kinds[k.1 as usize].name.as_str())), Some((hare, "hare")), "the kill is an event");
    let meat = ITEMS.named("raw meat").unwrap();
    let laid: u16 = lying(&s).iter().flatten().filter(|st| st.item == meat).map(|st| st.n).sum();
    assert_eq!(laid, 1, "a hare's meat lies there");
    assert!(s.clients[0].slots[hand].is_some_and(|st| st.payload == 1), "the axe wore a use");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a fist on a deer near: hurt, not killed, and a second hit at once is too soon
    let deer = s.herds.add(&s.world, "deer", (d + fwd * 2.0 / s.world.bodies[0].radius).normalize(), DVec3::X, s.herds.clock).unwrap();
    s.clients[0].slots[hand] = None;
    for _ in 0..10 {
        s.tick();
    }
    l.send(ToServer::Hit(deer));
    l.send(ToServer::Hit(deer));
    s.tick();
    assert_eq!(s.herds.wounds.get(&deer).map(|w| w.taken), Some(1), "a fist is a point, once");
    // ADR 0229: the players are told how hurt it is
    let health = s.herds.kinds[s.herds.find(deer).unwrap().kind as usize].health;
    s.tick();
    let told = drain(l).iter().rev().find_map(|m| if let ToClient::Animals { seen, .. } = m { seen.iter().find(|a| a.id == deer).copied() } else { None });
    assert_eq!(told.map(|a| a.hurt), Some(engine::net::hurt_share(1, health)), "the deer's hurt is sent");
}

/// bugs/2026-12-12_09-26-31: a blow throws the one it hits off it, the animal a player strikes and the player a wolf
/// bites; a point of health lost to anything else throws nobody.
#[test]
fn a_blow_knocks_back_the_one_it_hits() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    for _ in 0..20 {
        s.tick();
    }
    let feet = s.clients[0].phys.pos;
    let d = (feet - s.world.bodies[0].centre).normalize();
    let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
    let clock = s.herds.clock;
    let at = |m: f64| (d + fwd * m / s.world.bodies[0].radius).normalize();
    let (near, by) = (at(2.0), at(1.0));
    let deer = s.herds.add(&s.world, "deer", near, DVec3::X, clock).unwrap();
    l.send(ToServer::Hit(deer));
    // where it stands, not how fast it goes: a step used to throw the push away. Struck it would flee; held still here
    let stood = s.herds.find(deer).unwrap().p.pos;
    let kinds = s.herds.kinds.clone();
    s.herds.kinds.iter_mut().for_each(|k| k.run = 0.0);
    for _ in 0..20 {
        s.tick();
    }
    let off = (s.herds.find(deer).unwrap().p.pos - stood).dot(fwd);
    assert!(off > 0.6, "the deer is thrown {off} m off");
    s.herds.kinds = kinds;
    s.herds.remove_where(|_| true);
    s.clients[0].vitals.hurt(1, || "hunger".into());
    s.tick();
    assert!(s.clients[0].phys.vel.length() < 0.5, "hunger throws nobody: {}", s.clients[0].phys.vel);
    let wolf = s.herds.add(&s.world, "wolf", by, -fwd, s.herds.clock).unwrap();
    s.herds.strike(&s.world, wolf, 1, feet, s.herds.clock);
    let thrown = (0..60).map(|_| { s.tick(); (feet - s.clients[0].phys.pos).dot(fwd) }).fold(0.0, f64::max);
    assert!(s.clients[0].vitals.health < vitals::MAX - 1, "bitten");
    assert!(thrown > 0.8, "the player is thrown {thrown} m off the wolf");
}

/// Fish (the developer, 2026-11-29): a killed fish leaves its row's `meat_item`, raw fish, not raw meat.
#[test]
fn a_killed_fish_leaves_raw_fish() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let feet = s.clients[0].phys.pos;
    let d = (feet - s.world.bodies[0].centre).normalize();
    let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
    // no deep water by the test spawn: a hare made there becomes a fish, which lies on land as one out of water does
    let id = s.herds.add(&s.world, "hare", (d + fwd * 2.0 / s.world.bodies[0].radius).normalize(), DVec3::X, s.herds.clock).unwrap();
    let fish = s.herds.kinds.iter().position(|k| k.name == "fish").unwrap() as u16;
    s.herds.sites.values_mut().flat_map(|h| h.animals.iter_mut()).find(|a| a.id == id).unwrap().kind = fish;
    let hand = s.clients[0].hand as usize;
    let axe = ITEMS.named("flint pick").unwrap();
    s.clients[0].slots[hand] = Some(items::Stack::new(axe, 1));
    *s.item_made.entry(axe).or_default() += 1;
    l.send(ToServer::Hit(id));
    s.tick();
    assert!(s.herds.find(id).is_none(), "one blow kills a fish");
    let laid = |name: &str| lying(&s).iter().flatten().filter(|st| st.item == ITEMS.named(name).unwrap()).map(|st| st.n).sum::<u16>();
    assert_eq!((laid("raw fish"), laid("raw meat")), (1, 0), "a fish leaves raw fish");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// ADR 0231: a death by `/hurt` is a `Died` event, as every other death is: its body falls where it stood.
#[test]
fn a_death_by_command_is_an_event() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode survival".into()));
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    let id = s.clients[0].player.id;
    assert!(s.clients[0].vitals.dead.is_some());
    assert!(events(&drain(l)).contains(&Event::Died { by: id }), "the death is told");
}

/// ADR 0210: `Eat` with a food in hand eats one of it and fills hunger by its `feeds`; full, creative,
/// dead or with no food in hand, nothing is eaten.
#[test]
fn a_player_eats_the_food_in_hand_one_at_a_time() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let (berries, flint) = (ITEMS.named("berries").unwrap(), ITEMS.named("flint").unwrap());
    let feeds = ITEMS.get(berries).unwrap().feeds as f64;
    let hand = s.clients[0].hand as usize;
    let eat = |s: &mut Server| {
        l.send(ToServer::Eat);
        s.tick();
        (s.clients[0].vitals.hunger, s.clients[0].slots[hand].map_or(0, |st| st.n))
    };
    s.clients[0].slots[hand] = Some(items::Stack::new(berries, 3));
    s.clients[0].vitals.hunger = 5.0;
    let (h, n) = eat(&mut s);
    assert!((h - (5.0 + feeds)).abs() < 0.01 && n == 2, "one eaten: hunger {h}, {n} left");
    let told: Vec<u8> = drain(l).iter().filter_map(|m| if let ToClient::Vitals { hunger, .. } = m { Some(*hunger) } else { None }).collect();
    assert!(told.last().is_some_and(|t| *t as f64 >= 5.0 + feeds - 0.5), "the client is told: {told:?}");
    s.clients[0].vitals.hunger = vitals::MAX as f64;
    assert_eq!(eat(&mut s).1, 2, "full: nothing eaten");
    s.clients[0].vitals.hunger = 5.0;
    s.clients[0].slots[hand] = Some(items::Stack::new(berries, 1));
    assert_eq!(eat(&mut s).1, 0, "the last one eaten empties the slot");
    s.clients[0].slots[hand] = Some(items::Stack::new(flint, 1));
    s.clients[0].vitals.hunger = 5.0;
    let (h, n) = eat(&mut s);
    assert!(h < 5.0 + 0.01 && n == 1, "flint is not food");
    s.clients[0].slots[hand] = Some(items::Stack::new(berries, 3));
    s.clients[0].creative = true;
    assert_eq!(eat(&mut s).1, 3, "creative eats nothing");
    s.clients[0].creative = false;
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    assert_eq!(eat(&mut s).1, 3, "the dead eat nothing");
}

/// ADR 0296: the server works the felt temperature out at a survival player's eye, the core body temperature
/// follows it and the client is told; a core under hypothermia takes health; creative holds it at 37.
#[test]
fn the_core_body_temperature_follows_the_felt_and_hypothermia_hurts() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    for _ in 0..(3.0 * TICK_HZ) as u32 {
        s.tick();
    }
    let felt = s.clients[0].felt.expect("worked out within AIR_EVERY ticks");
    assert!((-60.0..60.0).contains(&felt), "{felt}");
    let rate = s.clients[0].core.rate(felt, 0.0);
    let was = s.clients[0].core.c;
    s.tick();
    let moved = (s.clients[0].core.c - was) * TICK_HZ;
    assert!((moved - rate).abs() < 0.05, "the core moves at its rate: {moved} {rate}");
    s.clients[0].core.c = 33.0;
    drain(l);
    for _ in 0..(6.0 * TICK_HZ) as u32 {
        s.tick();
    }
    assert!(s.clients[0].vitals.health < vitals::MAX, "hypothermia hurts");
    let told: Vec<i16> = drain(l).iter().filter_map(|m| if let ToClient::Vitals { core, .. } = m { Some(*core) } else { None }).collect();
    assert!(told.first().is_some_and(|c| (330..=340).contains(c)), "the client is told: {told:?}");
    s.clients[0].creative = true;
    s.tick();
    assert_eq!(s.clients[0].core, vitals::Core::default(), "creative holds it");
}

/// The felt temperature's rays are marched a few a tick, not all in one tick a player (the spike of a whole set every
/// `AIR_EVERY` ticks), and a still player's set is the one marched all at once, to the bit, within `AIR_EVERY` ticks.
#[test]
fn the_felt_rays_are_spread_over_the_ticks_and_give_the_whole_set() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    links[0].send(ToServer::Input(Input::default()));
    for _ in 0..(3.0 * TICK_HZ) as u32 {
        s.tick();
    }
    // a set begins on the player's own tick of AIR_EVERY
    while s.clients[0].rays.done != 0 {
        s.tick();
    }
    s.clients[0].felt = None;
    let mut ticks = 0;
    while s.clients[0].rays.done == 0 {
        s.tick();
        ticks += 1;
        assert!(ticks <= engine::net::AIR_EVERY, "a set begun within AIR_EVERY ticks");
    }
    let done = s.clients[0].rays.done;
    assert!(done < engine::world::RAYS, "a tick marches some of the rays, not all: {done}");
    let mut ticks = 1;
    while s.clients[0].felt.is_none() {
        let before = s.clients[0].rays.probes;
        s.tick();
        let r = s.clients[0].rays;
        assert!(r.done == 0 || r.probes - before <= tick::FELT_PROBES, "a tick's cells within the budget");
        ticks += 1;
        assert!(ticks <= engine::net::AIR_EVERY, "a whole set within AIR_EVERY ticks");
    }
    let c = &s.clients[0];
    let eye = c.phys.pos + phys::up(&s.world, c.phys.pos) * engine::world::FELT_AT;
    assert_eq!(c.felt, Some(s.world.felt(eye, tick::felt_live(&s.world, s.weather.as_ref(), c.phys.pos)).temp), "the set marched at once");
    // one set every AIR_EVERY ticks, not one after another without end
    let mut sets = 0;
    for _ in 0..2 * engine::net::AIR_EVERY {
        let before = s.clients[0].rays.done;
        s.tick();
        sets += usize::from(before > 0 && s.clients[0].rays.done == 0);
    }
    assert!(sets <= 2, "a set every AIR_EVERY ticks: {sets} in {}", 2 * engine::net::AIR_EVERY);
}

/// Breath through the protocol (draft breath): held under the sea, the breath goes in 30 s and then health a
/// point a second, and the client is told both; surfaced, the breath is back in 2 s; held under, it drowns.
#[test]
fn under_water_the_breath_goes_then_health_and_air_brings_it_back() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let b = &s.world.bodies[0];
    let (sea, centre) = (b.layer_r(b.sea.unwrap()), b.centre);
    let dirs = || (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) });
    let d = dirs().find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    let land = dirs().find(|d| b.height(*d) > sea + 6.0).expect("land");
    // (the dry spot in the open air over the land, clear of any plant)
    let (deep, dry) = (centre + d * (b.height(d) + 0.1), centre + land * (b.height(land) + 4.0));
    let hold = |s: &mut Server, at: DVec3, secs: f64| {
        for _ in 0..(secs * TICK_HZ) as u32 {
            (s.clients[0].phys.pos, s.clients[0].phys.vel) = (at, DVec3::ZERO);
            s.tick();
        }
    };
    let breaths = |got: &[ToClient]| got.iter().filter_map(|m| if let ToClient::Vitals { breath, .. } = m { Some(*breath) } else { None }).collect::<Vec<u8>>();
    drain(l);
    hold(&mut s, deep, 29.0);
    let got = drain(l);
    assert!(s.clients[0].vitals.health == vitals::MAX && breaths(&got).last().is_some_and(|&b| b > 0 && b < 5), "held: {:?}", breaths(&got));
    hold(&mut s, deep, 5.0);
    let h = s.clients[0].vitals.health;
    assert!((15..=17).contains(&h) && breaths(&drain(l)).last() == Some(&0), "then a point a second: health {h}");
    hold(&mut s, dry, 2.5);
    assert_eq!((s.clients[0].vitals.health, breaths(&drain(l)).last()), (h, Some(&vitals::MAX)), "air: the breath back in 2 s");
    hold(&mut s, deep, 60.0);
    assert_eq!(s.clients[0].vitals.dead.as_deref(), Some("ape drowned"));
}

#[test]
fn heal_feed_and_hurt_try_the_overlay_and_the_death_screen() {
    let (mut s, links) = server_with(2);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    s.tick();
    drain(l);
    drain(&links[1]);
    for line in ["/hurt 5", "/hurt", "/hurt x", "/heal", "/hurt 7", "/playmode creative", "/hurt 3", "/heal", "/playmode survival"] {
        l.send(ToServer::Chat(line.into()));
    }
    s.clients[0].vitals.hunger = 3.0;
    l.send(ToServer::Chat("/feed".into()));
    s.tick();
    let got = drain(l);
    let a = chats(&got);
    assert_eq!(a[0], "took 5: health 15 of 20");
    assert!(a[1].starts_with("usage: /hurt") && a[2].starts_with("usage: /hurt"), "{a:?}");
    assert_eq!((a[3].as_str(), a[4].as_str()), ("health full", "took 7: health 13 of 20"));
    assert!(a[6].starts_with("creative has no health") && a[7].starts_with("creative has no health"), "{a:?}");
    assert_eq!(a[9], "hunger full");
    assert!(s.clients[0].vitals.health == 13 && s.clients[0].vitals.hunger > 19.99, "{:?}", s.clients[0].vitals);
    l.send(ToServer::Chat("/feed 0".into()));
    l.send(ToServer::Chat("/feed 21".into()));
    s.tick();
    let got = drain(l);
    assert_eq!(chats(&got), vec!["hunger 0 of 20".to_string(), "usage: /feed [0 to 20]".to_string()]);
    assert!(vitals_of(&got).contains(&(13, 0, None)), "{:?}", vitals_of(&got));
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    assert_eq!(s.clients[0].vitals.dead.as_deref(), Some("ape was hurt by a command"));
    assert!(chats(&drain(&links[1])).contains(&"ape was hurt by a command".to_string()));
    assert!(vitals_of(&drain(l)).contains(&(0, 0, Some("ape was hurt by a command".into()))));
}

/// Two clients of one name are two saved players; a second `Hello` changes nothing; a name is cleaned.
#[test]
fn equal_names_are_kept_apart_and_a_second_hello_changes_nothing() {
    let (mut s, links) = server_with(3);
    s.absent.insert("bob".into(), saved(&s.clients[0]));
    links[0].send(ToServer::hello("ape".into()));
    links[0].send(ToServer::Chat("/give stone 1".into()));
    links[1].send(ToServer::hello("ape".into()));
    links[1].send(ToServer::Chat("/give dirt 2".into()));
    links[0].send(ToServer::hello("bob".into()));
    links[2].send(ToServer::hello("a\npe\u{7}".into()));
    s.tick();
    let names: Vec<&str> = s.clients.iter().map(|c| c.player.name.as_str()).collect();
    assert_eq!(names, ["ape", "ape-2", "ape-3"]);
    assert!(s.absent.contains_key("bob"), "a second Hello took nobody's saved state");
    drop(links);
    s.tick();
    let inv = |n: &str| held(&s.absent[n].slots);
    assert_eq!((inv("ape"), inv("ape-2")), (vec![(BLOCKS.id("stone"), 1)], vec![(BLOCKS.id("dirt"), 2)]));
}

/// A player whose connection went quiet (a laptop asleep) and who joins again under its name takes itself
/// over, place and slots, instead of becoming `name-2`; the quiet connection is closed.
#[test]
fn a_hello_takes_over_its_own_quiet_ghost() {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    let rec = std::env::temp_dir().join(format!("technoape-ghost-{}.rec", std::process::id()));
    s.record(&rec).unwrap();
    let links: Vec<Link<ToServer, ToClient>> = (0..2)
        .map(|_| {
            let (c, sv) = local();
            tx.send(sv).unwrap();
            c
        })
        .collect();
    s.tick();
    links[0].send(ToServer::hello("ape".into()));
    links[0].send(ToServer::Chat("/give stone 3".into()));
    s.tick();
    let at = s.clients[0].phys.pos;
    for _ in 0..GHOST_TICKS {
        s.tick();
    }
    links[1].send(ToServer::hello("ape".into()));
    s.tick();
    let names: Vec<&str> = s.clients.iter().map(|c| c.player.name.as_str()).collect();
    assert_eq!(names, ["ape"]);
    assert_eq!(s.clients[0].player.id, 2, "the new connection is the one kept");
    assert_eq!(held(&s.clients[0].slots), vec![(BLOCKS.id("stone"), 3)]);
    assert!((s.clients[0].phys.pos - at).length() < 1.0, "{} {}", s.clients[0].phys.pos, at);
    drain(&links[0]);
    assert!(matches!(links[0].try_recv(), Recv::Closed), "the ghost's link is closed");
    // the takeover is judged in ticks: its replay takes over the same way
    s.tick();
    let r = replay(&rec, Some(s.tick)).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert_eq!((r.diverged, r.server.clients.len(), r.server.hash()), (None, 1, s.hash()));
}

/// A takeover handles every other client once in its tick, whichever side of the ghost and the new
/// connection it stands: no one is read twice or skipped because someone else took over.
#[test]
fn a_takeover_neither_skips_nor_repeats_another_client() {
    // (the ghost's, the other's and the new connection's link)
    for (a, c, b) in [(0, 1, 2), (0, 2, 1)] {
        let (mut s, links) = server_with(3);
        links[a].send(ToServer::hello("ape".into()));
        links[c].send(ToServer::hello("cat".into()));
        s.tick();
        for _ in 0..GHOST_TICKS {
            links[c].send(ToServer::Hand(0));
            s.tick();
        }
        let cat = s.clients.iter().find(|x| x.player.name == "cat").unwrap().player.id;
        links[b].send(ToServer::hello("ape".into()));
        for _ in 0..200 {
            links[c].send(ToServer::Hand(0));
        }
        s.tick();
        let names: Vec<&str> = s.clients.iter().map(|x| x.player.name.as_str()).collect();
        assert!(names.len() == 2 && names.contains(&"ape") && names.contains(&"cat"), "{names:?}");
        let other = s.clients.iter().find(|x| x.player.id == cat).unwrap();
        let mut left = 0;
        while let Recv::Msg(_) = other.link.try_recv() {
            left += 1;
        }
        assert_eq!(200 - left, MSGS_PER_TICK, "messages taken from the other client, order {:?}", (a, c, b));
    }
}

/// Singleplayer's recordings keep the newest few; files of any other name stay.
#[test]
fn old_play_recordings_are_pruned_and_nothing_else() {
    let dir = std::env::temp_dir().join(format!("technoape-rec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("play-5.rec")).unwrap(); // a folder of the name: left alone
    for t in [100, 20, 3000, 400, 50] {
        std::fs::write(dir.join(format!("play-{t}.rec")), b"x").unwrap();
    }
    for other in ["server-1.rec", "play-1.txt", "play-x.rec", "notes.md"] {
        std::fs::write(dir.join(other), b"x").unwrap();
    }
    assert_eq!(prune_recordings(&dir, 2).unwrap(), 3);
    let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(left, ["notes.md", "play-1.txt", "play-3000.rec", "play-400.rec", "play-5.rec", "play-x.rec", "server-1.rec"]);
}

/// A client gets each map once a connection, however often it asks: 64 asks a tick would queue a GB.
#[test]
fn a_map_is_sent_once_however_often_it_is_asked() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(1536, 32, 7, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let h = s.world.bodies[0].map().unwrap().hash;
    for _ in 0..3 {
        c.send(ToServer::Map(h));
    }
    s.tick();
    c.send(ToServer::Map(h));
    s.tick();
    let pieces = drain(&c).iter().filter(|m| matches!(m, ToClient::Map { .. })).count();
    assert_eq!(pieces, engine::net::map_pieces(s.world.bodies[0].map().unwrap()).len());
}

/// The quit save waits for an autosave still writing: the two never share the temp file, and when
/// `save_now` returns the save is whole and nothing writes any more.
#[test]
fn save_now_right_after_an_autosave_leaves_a_whole_save() {
    let (mut s, _links) = server_with(1);
    let path = std::env::temp_dir().join(format!("technoape-autosave-{}.sav", std::process::id()));
    s.autosave = Some((path.clone(), 1));
    for _ in 0..100 {
        s.tick();
        s.save_now();
        assert!(!path.with_extension("tmp").exists(), "an autosave still writes after save_now");
        assert!(Save::read(&path).is_ok());
    }
    std::fs::remove_file(&path).unwrap();
}

/// ADR 0109: the far cells' summary is the client's (its far chunks); the server's World keeps none, and
/// its state hash is the one a world with the summary has.
#[test]
fn the_server_world_keeps_no_far_summary() {
    let (mut s, _links) = server_with(0);
    let mut client = World::new(256, 32, 1);
    client.open_far();
    for z in 0..8 {
        let b = Block { body: 0, face: 0, pos: glam::IVec3::new(100, 98, 3000 + z) };
        s.world.set_block(b, BLOCKS.id("lamp"));
        client.set_block(b, BLOCKS.id("lamp"));
    }
    assert!(s.world.far.is_none(), "the server keeps no far summary");
    assert!(client.far.as_ref().is_some_and(|f| !f.is_empty()));
    assert_eq!(s.world.hash(), client.hash());
}

/// A world of more edited cells than one `Edits` part carries reaches a joining client whole, in parts
/// that each stay under the TCP frame limit.
#[test]
fn a_join_to_a_world_of_many_edits_receives_them_all_in_parts() {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    for k in 0..EDITS_PART as i32 + 5 {
        s.world.set_block(Block { body: 0, face: 0, pos: glam::IVec3::new(k % 256, (k / 256) % 256, 200 + k / 65536) }, BLOCKS.id("stone"));
    }
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let parts: Vec<usize> = drain(&c).into_iter().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.len()) } else { None }).collect();
    assert!(parts.len() > 1 && parts.iter().all(|n| *n <= EDITS_PART), "{parts:?}");
    assert_eq!(parts.iter().sum::<usize>(), s.world.edit_count);
}

/// The player list goes out when it changes (a join, a name, a leave), not every tick.
#[test]
fn the_player_list_is_sent_when_it_changes_only() {
    let (mut s, mut links) = server_with(2);
    let lists = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Players(v) = m { Some(v.len()) } else { None }).collect::<Vec<_>>();
    assert_eq!(lists(&links[1]), [2], "the join");
    for _ in 0..5 {
        s.tick();
    }
    assert_eq!(lists(&links[1]), [0usize; 0], "nothing changed");
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    assert_eq!(lists(&links[1]), [2], "a name");
    drop(links.remove(0));
    s.tick();
    s.tick();
    assert_eq!(lists(&links[0]), [1], "a leave");
}

/// A client that floods the server gets MSGS_PER_TICK messages handled a tick, the rest on later ticks in
/// order; its leave is still seen once they are done.
#[test]
fn a_flood_of_messages_is_handled_a_part_a_tick_in_order() {
    let (mut s, mut links) = server_with(2);
    for k in 0..1000 {
        links[0].send(ToServer::Chat(format!("{k}")));
    }
    drop(links.remove(0));
    drain(&links[0]);
    s.tick();
    let mut got = chats(&drain(&links[0]));
    assert_eq!(got.len(), MSGS_PER_TICK);
    while s.players() == 2 {
        s.tick();
    }
    got.extend(chats(&drain(&links[0])));
    let want: Vec<String> = (0..1000).map(|k| format!("<?> {k}")).collect();
    assert_eq!(got, want);
    assert_eq!(s.tick, 1 + 1000_u64.div_ceil(MSGS_PER_TICK as u64));
}

/// The water tiles a client lacks, found from the cells near it, are the old scan over every tile's:
/// on a random set of tiles, versions, places and what each client has.
#[test]
fn water_wanted_from_near_cells_equals_the_scan_of_every_tile() {
    let (mut s, _links) = server_with(0);
    let mut r = 12345u64;
    let mut rnd = |n: u64| {
        r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (r >> 33) % n
    };
    for t in 0..20 {
        s.tick = t;
        let cols: Vec<Col> = (0..200).map(|_| Col::new(0, rnd(6) as u8, rnd(256) as i32, rnd(256) as i32)).collect();
        s.water_changed(&cols);
    }
    let all: Vec<(Col, (u64, DVec3))> = s.tiles.iter().map(|(t, v)| (*t, *v)).collect();
    for _ in 0..50 {
        let (_, (_, at)) = all[rnd(all.len() as u64) as usize];
        let me = at + DVec3::new(rnd(200) as f64, rnd(200) as f64, rnd(200) as f64) - DVec3::splat(100.0);
        let have: FxMap<Col, u64> = all.iter().filter_map(|(t, _)| (rnd(3) == 0).then_some(*t)).collect::<Vec<_>>().into_iter().map(|t| (t, rnd(22))).collect();
        // the old scan: every tile, nearest first
        let mut old: Vec<(u64, Col)> = all
            .iter()
            .filter(|(t, (v, _))| have.get(t).is_none_or(|s| s < v))
            .map(|(t, (_, at))| ((at.distance(me) * 16.0) as u64, *t))
            .filter(|(d, _)| (*d as f64) < WATER_RANGE * 16.0)
            .collect();
        old.sort_unstable();
        assert!(!old.is_empty());
        assert_eq!(wanted(&s.tiles, &s.near, me, &have), old);
    }
}

/// An eruption's lava 138 m from a player looking at the volcano reached the server's world and never the client
/// (F9 2026-11-26_14-53-31: smoke and sound, no lava): fluid is sent as far as an eruption is watched from.
#[test]
fn fluid_a_few_hundred_metres_off_is_sent() {
    let (mut s, _links) = server_with(0);
    let t = Col::new(0, 2, 100, 100);
    s.water_changed(&[t]);
    let at = s.tiles[&t.tile()].1;
    let up = at.normalize();
    let side = up.cross(DVec3::X).normalize();
    for (d, h) in [(130.0, 80.0), (180.0, 120.0)] {
        let me = at + side * d + up * h;
        assert!(wanted(&s.tiles, &s.near, me, &FxMap::default()).iter().any(|w| w.1 == t.tile()), "a tile {d} m off and {h} m under is sent");
    }
}

#[test]
fn a_closed_link_removes_the_player() {
    let (mut s, mut links) = server_with(2);
    drop(links.remove(0));
    s.tick();
    assert_eq!(s.players(), 1);
}

/// Review of the crafting grid (2026-11-16): a client names a block; one on no body, no face or outside the grid
/// must be refused, not indexed (a made-up `Use` or `Take` took the server down).
#[test]
fn a_block_that_does_not_exist_is_refused_not_indexed() {
    let (mut s, links) = server_with(1);
    let (pole, under) = on_land(&s);
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    for bad in [Block { body: 9, ..under }, Block { face: 7, ..under }, Block { pos: glam::IVec3::new(-1, 0, 1 << 20), ..under }] {
        links[0].send(ToServer::Use(bad));
        links[0].send(ToServer::Take { seq: 1, at: bad });
        s.tick();
        assert!(s.clients[0].bench.is_none());
    }
}

/// The crucible's tests (ADR 0141): `n` survival players on land beside a campfire two cells off
/// (within `BENCH_REACH`) with a crucible in it (ADR 0324), and its cell.
fn at_crucible(n: usize) -> (Server, Vec<Link<ToServer, ToClient>>, Block, DVec3) {
    at_crucible_of(n, engine::world::GENERATION)
}

/// `at_crucible` on a world of generation `gen` (`server_of`).
fn at_crucible_of(n: usize, gen: u8) -> (Server, Vec<Link<ToServer, ToClient>>, Block, DVec3) {
    let (mut s, links) = server_of(n, gen);
    let (pole, under) = on_land(&s);
    for l in &links {
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    let at = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    s.world.set_block(at, BLOCKS.id("campfire"));
    let mut f = engine::furnace::Furnace::default();
    f.slots[engine::furnace::CRUCIBLE] = Some(Stack::new(ITEMS.named("crucible").unwrap(), 1));
    s.furnaces.insert(key(at), f);
    *s.item_made.entry(ITEMS.named("crucible").unwrap()).or_default() += 1;
    s.tick();
    (s, links, at, pole)
}

/// Gives player `i` n of `item` (/give) and moves them into slot k of the furnace at `at`.
fn feed(s: &mut Server, l: &Link<ToServer, ToClient>, i: usize, at: Block, item: &str, n: u16, k: u16) {
    let id = ITEMS.named(item).unwrap();
    l.send(ToServer::Chat(format!("/give {} {n}", item.replace(' ', "_"))));
    s.tick();
    let a = (0..items::APE_SLOTS).find(|&a| s.clients[i].slots[a].is_some_and(|t| t.item == id && t.n >= n)).unwrap();
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, a as u16), to: (Holder::Furnace(at), k), n });
    s.tick();
}

fn furnace_of(s: &Server, at: Block) -> engine::furnace::Furnace {
    s.furnaces.get(&key(at)).cloned().unwrap_or_default()
}

/// Player i takes a bow drill in hand (given one, and a tinder when `tinder`) and strikes it on the furnace at `at`
/// (ADR 0283); returns the drill's slot.
fn light(s: &mut Server, l: &Link<ToServer, ToClient>, i: usize, at: Block, tinder: bool) -> usize {
    let drill = ITEMS.named("bow drill").unwrap();
    if !s.clients[i].slots.iter().flatten().any(|t| t.item == drill) {
        l.send(ToServer::Chat("/give bow_drill 1".into()));
    }
    if tinder {
        l.send(ToServer::Chat("/give tinder 1".into()));
    }
    s.tick();
    let k = (0..items::HOTBAR).find(|&k| s.clients[i].slots[k].is_some_and(|t| t.item == drill)).unwrap();
    l.send(ToServer::Hand(k as u8));
    l.send(ToServer::Strike(at));
    s.tick();
    k
}

/// ADR 0283: fuel in a campfire waits unlit; the bow drill struck on it without tinder does nothing; with a tinder in
/// the pack it lights at one strike, the tinder used and the drill a use worn, the world told; tinder lying in the
/// fuel slot lights without one in the pack. The ledger is exact throughout.
#[test]
fn a_bow_drill_lights_a_campfire_with_tinder_and_wears() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    let tinder = ITEMS.named("tinder").unwrap();
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "stick", 2, FUEL as u16);
    wait(&mut s, 2.0);
    assert!(!furnace_of(&s, at).burning(), "unlit: it waits");
    let k = light(&mut s, l, 0, at, false);
    assert!(!furnace_of(&s, at).burning() && s.clients[0].slots[k].unwrap().payload == 0, "no tinder: no fire, no wear");
    drain(l);
    light(&mut s, l, 0, at, true);
    let f = furnace_of(&s, at);
    assert!(f.burning() && f.slots[FUEL].is_some_and(|t| t.n == 1), "lit: {f:?}");
    assert_eq!(items::count(&s.clients[0].slots, tinder), 0, "the tinder used");
    assert_eq!(s.clients[0].slots[k].unwrap().payload, 1, "the drill worn a use");
    assert!(drain(l).iter().any(|m| matches!(m, ToClient::Fires(v) if v.contains(&(at, true)))), "the world told");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // burnt out and cold (both sticks, then the embers): tinder in the fuel slot lights by itself, none in the pack
    burn_out(&mut s, at);
    burn_out(&mut s, at);
    wait(&mut s, 56.0);
    assert!(!furnace_of(&s, at).lit(), "{:?}", furnace_of(&s, at));
    feed(&mut s, l, 0, at, "tinder", 2, FUEL as u16);
    light(&mut s, l, 0, at, false);
    assert!(furnace_of(&s, at).burning() && furnace_of(&s, at).slots[FUEL] == Some(Stack::new(tinder, 1)));
    assert_eq!(s.clients[0].slots[k].unwrap().payload, 2);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// ADR 0283 (the review): a creative player lights a fire with the drill as well, and the drill does not wear; a
/// spectator's strike lights nothing.
#[test]
fn a_creative_player_lights_a_campfire_without_wear_and_a_spectator_cannot() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    feed(&mut s, l, 0, at, "stick", 2, FUEL as u16);
    l.send(ToServer::Chat("/give bow_drill 1".into()));
    l.send(ToServer::Chat("/give tinder 1".into()));
    s.tick();
    s.clients[0].spectator = true;
    light(&mut s, l, 0, at, false);
    assert!(!furnace_of(&s, at).burning(), "a spectator lights nothing");
    s.clients[0].spectator = false;
    s.clients[0].creative = true;
    let k = light(&mut s, l, 0, at, false);
    assert!(furnace_of(&s, at).burning(), "creative lights it: {:?}", furnace_of(&s, at));
    assert_eq!(s.clients[0].slots[k].unwrap().payload, 0, "no wear in creative");
}

/// ADR 0251: a cooking fire fed a log burns with nothing in it to cook; the world knows the cell burns (what the
/// felt temperature's rays see), and forgets it when the fire is out.
#[test]
fn a_campfire_burns_its_log_and_the_world_knows_it() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "stick", 1, FUEL as u16);
    light(&mut s, l, 0, at, true);
    assert!(furnace_of(&s, at).burning() && s.world.fires.contains(&at), "lit, and the world knows");
    burn_out(&mut s, at);
    wait(&mut s, 8.0);
    assert!(!furnace_of(&s, at).burning() && !s.world.fires.contains(&at), "burnt out");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// bugs/2026-11-30_19-47-34: a campfire is walked into, not stood on (it is not solid), and a lit one burns the feet
/// in it as fire that spreads does; out, it burns nothing.
#[test]
fn a_lit_campfire_is_walked_into_and_burns_the_feet_in_it() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    let centre = s.world.block_centre(at);
    let up = (centre - s.world.bodies[at.body as usize].centre).normalize();
    assert!(!phys::blocked(&s.world, centre), "a campfire is no wall");
    l.send(ToServer::Input(Input::default()));
    let hold = |s: &mut Server, secs: f64| {
        for _ in 0..(secs * TICK_HZ) as u32 {
            (s.clients[0].phys.pos, s.clients[0].phys.vel) = (centre - up * 0.45, DVec3::ZERO);
            s.tick();
        }
    };
    hold(&mut s, 1.0);
    assert_eq!(s.clients[0].vitals.health, vitals::MAX, "an unlit campfire burns nothing");
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "stick", 1, FUEL as u16);
    light(&mut s, l, 0, at, true);
    assert!(s.world.fires.contains(&at));
    hold(&mut s, 1.0);
    assert!(s.clients[0].vitals.health < vitals::MAX, "a lit one burns: {}", s.clients[0].vitals.health);
}

/// The review of bugs/2026-11-30_19-47-34: a campfire not solid lets water into its cell, and water there puts a lit
/// one out (as it does a torch), its embers cold, so it neither cooks, lights nor burns a swimmer.
#[test]
fn water_in_a_campfires_cell_puts_it_out() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "log", 1, FUEL as u16);
    light(&mut s, l, 0, at, true);
    assert!(furnace_of(&s, at).burning());
    // walled in, so the water poured stays in its cell
    for d in [glam::IVec3::X, glam::IVec3::NEG_X, glam::IVec3::Y, glam::IVec3::NEG_Y, glam::IVec3::NEG_Z] {
        s.world.set_block(Block { pos: at.pos + d, ..at }, BLOCKS.id("stone"));
    }
    {
        let c = engine::liquid::Col::new(at.body, at.face, at.pos.x, at.pos.y);
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        water.regap(&g, c);
        assert!(water.pour_kind(&g, c, at.pos.z, U / 2, engine::fluids::WATER));
    }
    assert!(s.world.water_surface(s.world.block_centre(at) - (s.world.block_centre(at) - s.world.bodies[0].centre).normalize() * 0.4).is_some(), "water in the campfire's cell");
    s.tick();
    assert!(!furnace_of(&s, at).lit() && !s.world.fires.contains(&at), "put out and cold");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A crucible used and fed malachite rubble and a log melts it at 1085 C into ingots, the open window told the heat
/// as it rises, everyone told the fire; a mould and a cast chosen make a pick head and keep the mould. The
/// items' ledger is exact at every step; the fire goes out and the heat falls when the work is done.
#[test]
fn a_crucible_melts_gravel_and_casts_a_head_with_the_ledger_exact() {
    use engine::furnace::{FUEL, IN, MOULD, OUT};
    let (mut s, links, at, _) = at_crucible(2);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    l.send(ToServer::Use(at));
    s.tick();
    assert_eq!(s.clients[0].furnace, Some(at));
    feed(&mut s, l, 0, at, "malachite rubble", 2, IN as u16);
    drain(&links[1]);
    assert!(!furnace_of(&s, at).burning(), "no fuel, no fire");
    // the log in: the fire is lit and everyone hears of it; the window's heat rises
    feed(&mut s, l, 0, at, "oak log", 2, FUEL as u16);
    assert!(!furnace_of(&s, at).burning(), "unlit");
    light(&mut s, l, 0, at, true);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    let got = drain(&links[1]);
    assert!(got.iter().any(|m| matches!(m, ToClient::Fires(v) if v.contains(&(at, true)))));
    // the heat to everyone as it rises, in steps (ADR 0276): the other player hears it warm
    wait(&mut s, 3.0);
    let heats: Vec<u16> = drain(&links[1]).into_iter().filter_map(|m| if let ToClient::Heats(v) = m { v.into_iter().find(|h| h.0 == at).map(|h| h.1) } else { None }).collect();
    assert!(heats.len() >= 2 && heats.windows(2).all(|w| w[1] > w[0]) && heats.iter().all(|h| h % 25 == 0 || h % 2 == 0 && *h as f32 > engine::boiler::STEAM - 7.0), "{heats:?}");
    assert!(events(&got).contains(&Event::Fire { at, on: true }), "a fire lit is an event (ADR 0149)");
    drain(l);
    wait(&mut s, 5.0);
    let heats: Vec<f32> = drain(l).iter().filter_map(|m| if let ToClient::Furnace { at: b, f } = m { (*b == at).then_some(f.heat) } else { None }).collect();
    assert!(heats.len() > 50 && heats.windows(2).all(|w| w[1] > w[0]) && heats[0] < 1085.0, "{heats:?}");
    // two ingots by 17.8 + 2 x 8 s (a campfire heats 60 C a second, ADR 0324), the next log not yet lit
    wait(&mut s, 30.0);
    let f = furnace_of(&s, at);
    assert_eq!((f.slots[IN], f.slots[OUT], f.slots[FUEL]), (None, Some(Stack::new(id("copper ingot"), 2)), Some(Stack::new(id("oak log"), 1))), "{f:?}");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the ingots back into the input, the pick head's mould (ADR 0323: the mould is the shape): one head, the mould kept
    l.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), OUT as u16), to: (Holder::Furnace(at), IN as u16), n: 2 });
    s.tick();
    l.send(ToServer::Chat("/give pick_head_mould 1".into()));
    s.tick();
    let m = (0..9).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == id("pick head mould"))).unwrap();
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, m as u16), to: (Holder::Furnace(at), MOULD as u16), n: 1 });
    wait(&mut s, 6.0);
    let f = furnace_of(&s, at);
    assert_eq!((f.slots[IN], f.slots[OUT], f.slots[MOULD]), (None, Some(Stack::new(id("copper pick head"), 1)), Some(Stack::new(id("pick head mould"), 1))), "{f:?}");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the head taken out; nothing put into the output; the fire out and the heat back at the air's in time
    l.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), OUT as u16), to: (Holder::Ape, 8), n: 1 });
    s.tick();
    assert_eq!(s.clients[0].slots[8], Some(Stack::new(id("copper pick head"), 1)));
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, 8), to: (Holder::Furnace(at), OUT as u16), n: 1 });
    s.tick();
    assert_eq!(furnace_of(&s, at).slots[OUT], None);
    drain(&links[1]);
    // (each log burns half an hour in the campfire under it, ADR 0414, and an open fire burns on with nothing to work)
    burn_out(&mut s, at);
    burn_out(&mut s, at);
    wait(&mut s, 120.0);
    let f = furnace_of(&s, at);
    assert!(!f.burning() && f.heat == engine::furnace::AIR_C, "{f:?}");
    assert!(drain(&links[1]).iter().any(|m| matches!(m, ToClient::Fires(v) if v.contains(&(at, false)))));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Draft ADR tin-and-bronze: over the wire, copper ingots into the second input and tin into the first melt
/// into bronze; the pick head's mould casts a bronze head from it (ADR 0323). The ledger is exact throughout.
#[test]
fn a_crucible_alloys_bronze_from_both_inputs_and_casts_it_by_its_mould() {
    use engine::furnace::{FUEL, IN, IN2, MOULD, OUT};
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "copper ingot", 3, IN2 as u16);
    feed(&mut s, l, 0, at, "oak log", 1, FUEL as u16);
    wait(&mut s, 30.0);
    assert!(!furnace_of(&s, at).burning() && furnace_of(&s, at).slots[OUT].is_none(), "copper alone: nothing");
    feed(&mut s, l, 0, at, "tin ingot", 1, IN as u16);
    light(&mut s, l, 0, at, true);
    wait(&mut s, 30.0);
    let f = furnace_of(&s, at);
    assert_eq!((f.slots[IN], f.slots[IN2], f.slots[OUT]), (None, None, Some(Stack::new(id("bronze ingot"), 4))), "{f:?}");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the window told the second input as it changed
    assert!(drain(l).iter().any(|m| matches!(m, ToClient::Furnace { f, .. } if f.slots[IN2] == Some(Stack::new(id("copper ingot"), 3)))));
    l.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), OUT as u16), to: (Holder::Furnace(at), IN as u16), n: 4 });
    feed(&mut s, l, 0, at, "pick head mould", 1, MOULD as u16);
    feed(&mut s, l, 0, at, "oak log", 1, FUEL as u16);
    wait(&mut s, 30.0);
    let f = furnace_of(&s, at);
    assert_eq!((f.slots[IN], f.slots[OUT]), (Some(Stack::new(id("bronze ingot"), 2)), Some(Stack::new(id("bronze pick head"), 1))), "{f:?}");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// The cost of 200 burning crucibles on the server's tick, once (principle 14): `cargo test --release -p server
/// two_hundred_crucibles -- --ignored --nocapture`. Prints ms per tick without and with them.
#[test]
#[ignore]
fn two_hundred_crucibles_cost() {
    use engine::furnace::{FUEL, IN};
    let (mut s, _links, at, _) = at_crucible(1);
    let time = |s: &mut Server| {
        let t = std::time::Instant::now();
        for _ in 0..600 {
            s.tick();
        }
        t.elapsed().as_secs_f64() * 1e3 / 600.0
    };
    let bare = time(&mut s);
    for k in 0..200 {
        let b = Block { pos: at.pos + glam::IVec3::new(k % 20, 0, 3 + k / 20), ..at };
        s.world.set_block(b, BLOCKS.id("campfire"));
        let mut f = engine::furnace::Furnace::default();
        f.slots[engine::furnace::CRUCIBLE] = Some(Stack::new(ITEMS.named("crucible").unwrap(), 1));
        f.slots[IN] = Some(Stack::new(ITEMS.named("malachite rubble").unwrap(), 16));
        f.slots[FUEL] = Some(Stack::new(ITEMS.named("oak log").unwrap(), 64));
        f.kindle(engine::recipes::RECIPES.furnace(BLOCKS.id("campfire")).unwrap(), &engine::recipes::RECIPES, &mut Vec::new());
        s.furnaces.insert(key(b), f);
    }
    s.tick();
    let burning = s.furnaces.values().filter(|f| f.burning()).count();
    let with = time(&mut s);
    println!("{{\"crucibles\":{burning},\"tick_ms_bare\":{bare:.4},\"tick_ms_with\":{with:.4},\"per_crucible_us\":{:.3}}}", (with - bare) * 1e3 / burning as f64);
    assert_eq!(burning, 200);
}

/// Two players at one crucible: both may fill it and take from it, and each open window sees the other's move.
#[test]
fn two_players_work_one_crucible() {
    let (mut s, links, at, _) = at_crucible(2);
    for l in &links {
        l.send(ToServer::Use(at));
    }
    s.tick();
    feed(&mut s, &links[0], 0, at, "copper gravel", 2, 0);
    feed(&mut s, &links[1], 1, at, "copper gravel", 3, 0);
    let gravel = Stack::new(ITEMS.named("copper gravel").unwrap(), 5);
    assert_eq!(furnace_of(&s, at).slots[0], Some(gravel));
    for l in &links {
        let seen = drain(l).into_iter().filter_map(|m| if let ToClient::Furnace { f, .. } = m { Some(f.slots[0]) } else { None }).next_back();
        assert_eq!(seen, Some(Some(gravel)));
    }
    links[1].send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), 0), to: (Holder::Ape, 5), n: 5 });
    s.tick();
    assert_eq!((furnace_of(&s, at).slots[0], s.clients[1].slots[5]), (None, Some(gravel)));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A campfire with a crucible (ADR 0324) dug with all six slots full drops everything it held and itself; nothing is
/// lost, the ledger exact.
#[test]
fn a_crucible_dug_full_drops_all_it_held() {
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    // (flint and tin in: nothing to work, so no log burns while it is dug)
    let held: [(&str, u16); 6] = [("flint", 3), ("oak log", 2), ("pick head mould", 1), ("copper ingot", 4), ("tin ingot", 2), ("crucible", 1)];
    let mut f = engine::furnace::Furnace::default();
    for (k, (n, c)) in held.iter().enumerate() {
        f.slots[k] = Some(Stack::new(id(n), *c));
    }
    // (the crucible at_crucible put in is booked already)
    for (n, c) in &held[..5] {
        *s.item_made.entry(id(n)).or_default() += *c as i64;
    }
    s.furnaces.insert(key(at), f);
    assert!(s.item_ledger().is_empty());
    let one = Shape::one(at);
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    let need = edit::dig_time(&s.world, &one);
    wait(&mut s, need + 0.2);
    l.send(ToServer::Edit { seq: 1, shape: one, material: AIR, put: None });
    s.tick();
    assert_eq!(s.world.block(at), AIR);
    assert!(s.furnaces.is_empty());
    let all: Vec<(u16, u32)> = {
        let mut m: BTreeMap<u16, u32> = BTreeMap::new();
        for st in lying(&s).iter().flatten().chain(s.clients[0].slots.iter().flatten()) {
            *m.entry(st.item).or_default() += st.n as u32;
        }
        m.into_iter().collect()
    };
    for (n, c) in held.iter().chain(&[("campfire", 1)]) {
        assert!(all.contains(&(id(n), *c as u32)), "{n} x {c}: {all:?}");
    }
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A save mid-melt loads to the same furnace (slots, heat, fire, work) and both carry on alike; the ledger holds.
#[test]
fn a_save_mid_melt_carries_on() {
    let (mut s, links, at, _) = at_crucible(1);
    feed(&mut s, &links[0], 0, at, "copper nugget", 9, 0);
    feed(&mut s, &links[0], 0, at, "pine log", 1, 1);
    light(&mut s, &links[0], 0, at, true);
    wait(&mut s, 22.0);
    let f = furnace_of(&s, at);
    assert!(f.burning() && f.heat >= 1085.0 && f.work > 0.0 && f.slots[3].is_none(), "{f:?}");
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(furnace_of(&back, at), f);
    assert!(back.item_ledger().is_empty(), "{:?}", back.item_ledger());
    for _ in 0..200 {
        s.tick();
        back.tick();
    }
    assert_eq!(furnace_of(&back, at), furnace_of(&s, at));
    assert!(furnace_of(&back, at).slots[3].is_some_and(|o| o.n >= 1));
    assert!(back.item_ledger().is_empty(), "{:?}", back.item_ledger());
}

/// ADR 0325: a campfire's crucible is told to everyone (drawn in the fire) as it goes in and out; without it the
/// fire refuses tin in its input, with it takes it; the ledger holds.
#[test]
fn a_crucible_in_the_fire_is_told_and_decides_what_goes_in() {
    use engine::furnace::{CRUCIBLE, IN};
    let (mut s, links, at, _) = at_crucible(2);
    let pots = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Pots(v) = m { Some(v) } else { None }).flatten().collect::<Vec<_>>();
    assert_eq!(pots(&links[1]), [(at, true)], "the other player told of the crucible in the fire");
    let l = &links[0];
    l.send(ToServer::Use(at));
    s.tick();
    l.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), CRUCIBLE as u16), to: (Holder::Ape, 0), n: 1 });
    s.tick();
    assert!(furnace_of(&s, at).slots[CRUCIBLE].is_none() && s.clients[0].slots[0].is_some_and(|t| t.item == ITEMS.named("crucible").unwrap()));
    assert_eq!(pots(&links[1]), [(at, false)], "and of it taken out");
    l.send(ToServer::Chat("/give tin_pebble 4".into()));
    s.tick();
    let a = (0..items::APE_SLOTS).find(|&a| s.clients[0].slots[a].is_some_and(|t| t.item == ITEMS.named("tin pebble").unwrap())).unwrap();
    l.send(ToServer::Items { seq: 2, from: (Holder::Ape, a as u16), to: (Holder::Furnace(at), IN as u16), n: 4 });
    s.tick();
    assert!(furnace_of(&s, at).slots[IN].is_none(), "no tin in a fire without a crucible");
    l.send(ToServer::Items { seq: 3, from: (Holder::Ape, 0), to: (Holder::Furnace(at), CRUCIBLE as u16), n: 1 });
    l.send(ToServer::Items { seq: 4, from: (Holder::Ape, a as u16), to: (Holder::Furnace(at), IN as u16), n: 4 });
    s.tick();
    assert_eq!(furnace_of(&s, at).slots[IN].map(|t| t.n), Some(4), "with one, it goes in");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A furnace's slots and choice are reached only within `BENCH_REACH` of a crucible there: a use, a move or a
/// choice from 20 m, at a block that is no crucible, or at a made-up block, changes nothing and opens nothing.
#[test]
fn a_far_or_made_up_crucible_is_refused() {
    let (mut s, links, at, pole) = at_crucible(1);
    let l = &links[0];
    l.send(ToServer::Chat("/give copper_gravel 4".into()));
    s.tick();
    let near = s.clients[0].slots.clone();
    let tries = |s: &mut Server, b: Block| {
        l.send(ToServer::Use(b));
        l.send(ToServer::Items { seq: 1, from: (Holder::Ape, 0), to: (Holder::Furnace(b), 0), n: 4 });
        l.send(ToServer::Choose { at: b, cast: Some("cast pick head".into()) });
        s.tick();
    };
    let under = Block { pos: at.pos - glam::IVec3::Z, ..at };
    for b in [under, Block { body: 9, ..at }, Block { face: 7, ..at }, Block { pos: glam::IVec3::new(-1, 0, 1 << 20), ..at }] {
        tries(&mut s, b);
    }
    let away = pole + DVec3::X * 20.0;
    l.send(ToServer::Move { pos: away.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    tries(&mut s, at);
    assert!(s.furnaces.len() == 1 && furnace_of(&s, at).slots[..engine::furnace::CRUCIBLE].iter().all(Option::is_none) && s.clients[0].furnace.is_none() && s.clients[0].slots == near);
    // a cast that is no cast is refused at the crucible too
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Choose { at, cast: Some("copper from gravel".into()) });
    s.tick();
    assert!(furnace_of(&s, at).choice.is_none());
    // and walking away closes an open one
    l.send(ToServer::Use(at));
    s.tick();
    assert_eq!(s.clients[0].furnace, Some(at));
    l.send(ToServer::Move { pos: away.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    assert!(s.clients[0].furnace.is_none());
}

/// The items as (item, count) over some slots.
/// Every stack lying in the world: in the old piles and loose (ADR 0341).
fn lying(s: &Server) -> Vec<Slot> {
    let loose = s.world.rigid.list.iter().filter_map(|b| b.loose.map(|l| Some(l.stack)));
    s.piles.values().flat_map(|p| p.slots.iter().copied()).filter(|x| x.is_some()).chain(loose).collect()
}

/// The loose stacks' bodies stepped `secs` seconds (only them, not the rest of a tick).
fn settle(s: &mut Server, secs: f64) {
    for _ in 0..(secs * TICK_HZ) as usize {
        let mut r = std::mem::take(&mut s.world.rigid);
        r.tick(&s.world);
        s.world.rigid = r;
    }
}

fn counted<'a>(slots: impl Iterator<Item = &'a Slot>) -> std::collections::BTreeMap<u16, u32> {
    let mut m = std::collections::BTreeMap::new();
    for st in slots.flatten() {
        *m.entry(st.item).or_insert(0) += st.n as u32;
    }
    m
}

/// Client i's slots emptied by the test's own hand, the items' ledger told.
fn empty_hands(s: &mut Server, i: usize) {
    for st in s.clients[i].slots.iter_mut().filter_map(Option::take) {
        *s.item_made.entry(st.item).or_default() -= st.n as i64;
    }
    s.clients[i].inv_dirty = true;
}

/// The last marks a client was told of.
fn marks_of(got: &[ToClient]) -> Option<(Option<Block>, Option<Block>)> {
    got.iter().filter_map(|m| if let ToClient::Marks { death, home } = m { Some((*death, *home)) } else { None }).next_back()
}

/// Death's cost (needs.md, ADR 0047): what a survival ape carried lies where it died, exactly that, nothing lost
/// or made, on the ground, on the sea bed, in the air and out of the block it was buried in; its client is told
/// the pile's cell as its death mark, which goes when another empties the pile.
#[test]
fn a_death_leaves_exactly_what_was_carried_in_a_marked_pile_wherever_it_died() {
    let (mut s, links) = server_with(2);
    let (l, other) = (&links[0], &links[1]);
    l.send(ToServer::hello("ape".into()));
    other.send(ToServer::hello("other".into()));
    l.send(ToServer::Input(Input::default()));
    other.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    let b = &s.world.bodies[0];
    let (sea, centre) = (b.layer_r(b.sea.unwrap()), b.centre);
    let dirs = || (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) });
    let d = dirs().find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    // (dry land away from the spawn, where the respawned ape would pick its pile up at once)
    let land = dirs().find(|d| b.height(*d) > sea + 6.0 && (*d - DVec3::Y).length() > 0.2).expect("land");
    let ground = centre + land * (b.height(land) + 0.1);
    let up = phys::up(&s.world, ground);
    let places = [("ground", ground), ("sea bed", centre + d * (b.height(d) + 0.1)), ("air", ground + up * 200.0), ("buried", ground)];
    let hold = |s: &mut Server, at: DVec3| {
        (s.clients[0].phys.pos, s.clients[0].phys.vel) = (at, DVec3::ZERO);
        s.tick();
    };
    let mut cell = None;
    for (name, at) in places {
        l.send(ToServer::Chat("/give oak_log 5".into()));
        hold(&mut s, at);
        if name == "buried" {
            let stone = BLOCKS.id("stone");
            for h in [0.5, 1.5] {
                let c = s.world.block_at(at + up * h);
                s.world.set_block(c, stone);
            }
        }
        let carried = counted(s.clients[0].slots.iter());
        assert!(!carried.is_empty(), "{name}: it carries something");
        let before = counted(lying(&s).iter());
        let old: Vec<u32> = loose_at(&s).iter().map(|l| l.0).collect();
        l.send(ToServer::Chat("/hurt 40".into()));
        hold(&mut s, at);
        assert!(s.clients[0].vitals.dead.is_some(), "{name}: dead");
        drain(l);
        l.send(ToServer::Respawn);
        s.tick();
        let now = counted(lying(&s).iter());
        let added: std::collections::BTreeMap<u16, u32> = now.iter().map(|(k, n)| (*k, n - before.get(k).copied().unwrap_or(0))).filter(|(_, n)| *n > 0).collect();
        assert_eq!(added, carried, "{name}: the piles hold exactly what it carried");
        assert!(s.clients[0].slots.iter().all(Option::is_none), "{name}: it wakes with empty hands");
        assert!(s.item_ledger().is_empty(), "{name}: {:?}", s.item_ledger());
        let (death, _) = marks_of(&drain(l)).expect("its marks are told");
        let c = death.expect("a death mark");
        // its loose stacks (ADR 0341): the mark is on one of their cells
        let new: Vec<u32> = loose_at(&s).iter().map(|l| l.0).filter(|id| !old.contains(id)).collect();
        assert!(s.cells_of(&new).contains(&c), "{name}: the mark is on its stacks");
        // (let go inside the stone, they are pushed out of it within a second or two)
        if name == "buried" {
            wait(&mut s, 2.0);
        }
        assert!(s.cells_of(&new).iter().all(|c| !BLOCKS.solid(s.world.block(*c))), "{name}: the pile lies in an open cell");
        if name == "sea bed" {
            // its logs float: given time they rise to the sea's surface over where it died
            wait(&mut s, 20.0);
            for id in &new {
                let p = s.world.rigid.get(*id).expect("lying").pos - centre;
                assert!(p.normalize().distance(d) * sea < 3.0 && (p.length() - sea).abs() < 2.0, "{name}: on the surface over it, {} m from the centre", p.length());
            }
        } else {
            assert!(s.cells_of(&new).iter().all(|c| s.world.block_centre(*c).distance(at) < 3.0) || name == "air", "{name}: where it died");
        }
        cell = Some(new);
    }
    // another player empties the last pile: the mark goes
    let new = cell.unwrap();
    for _ in 0..3 * TICK_HZ as usize {
        let Some(at) = new.iter().find_map(|id| s.world.rigid.get(*id)).map(|b| b.pos) else { break };
        // (picked up where it lies: the buried ones lie in the pocket the ape died in, which a player's head does not fit)
        (s.clients[1].phys.pos, s.clients[1].phys.vel) = (at, DVec3::ZERO);
        s.pick_up();
        s.tick();
    }
    assert!(new.iter().all(|id| s.world.rigid.get(*id).is_none()), "taken");
    wait(&mut s, 1.0);
    assert_eq!(marks_of(&drain(l)).map(|m| m.0), Some(None), "the death mark goes with its pile");
}

/// The sleeping place (needs.md): the use button on a bed of leaves beside a fire claims it, a respawn wakes the
/// ape on it while it stands, and at the spawn once it is gone.
#[test]
fn a_respawn_wakes_at_the_claimed_sleeping_place_while_it_stands_else_at_the_spawn() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    let spawn = s.spawn();
    let feet = s.world.block_at(spawn + phys::up(&s.world, spawn) * 0.5);
    let at = |d: glam::IVec3| Block { pos: feet.pos + d, ..feet };
    let (bed, torch) = (at(glam::IVec3::new(3, 0, 0)), at(glam::IVec3::new(4, 0, 0)));
    for z in 1..4 {
        s.world.set_block(at(glam::IVec3::new(3, 0, z)), AIR);
    }
    s.world.set_block(bed, BLOCKS.id("oak leaves"));
    s.world.set_block(torch, BLOCKS.id("torch"));
    let joined = drain(l);
    assert!(marks_of(&joined).is_none(), "no empty marks on join");
    let said = |got: &[ToClient], what: &str| got.iter().any(|m| matches!(m, ToClient::Chat(t) if t.starts_with(what)));
    // the review: through a wall it is no claim
    let wall: Vec<Block> = (-1..=1).flat_map(|j| (0..4).map(move |z| glam::IVec3::new(2, j, z))).map(at).collect();
    let stone = BLOCKS.id("stone");
    for &c in &wall {
        s.world.set_block(c, stone);
    }
    l.send(ToServer::Use(bed));
    s.tick();
    let got = drain(l);
    assert!(said(&got, "no sleeping place") && marks_of(&got).is_none() && s.clients[0].marks.home.is_none(), "not through a wall");
    for &c in &wall {
        s.world.set_block(c, AIR);
    }
    let claim = |s: &mut Server| {
        l.send(ToServer::Use(bed));
        s.tick();
        let got = drain(l);
        assert!(said(&got, "you will wake here"), "claimed");
        assert_eq!(marks_of(&got).map(|m| m.1), Some(Some(bed)));
    };
    claim(&mut s);
    let die = |s: &mut Server| {
        l.send(ToServer::Chat("/hurt 40".into()));
        s.tick();
        l.send(ToServer::Respawn);
        s.tick();
        s.clients[0].phys.pos
    };
    let woke = die(&mut s);
    assert!(woke.distance(vitals::wake_at(&s.world, bed)) < 0.01, "on the bed: {woke:?}");
    // the review: a block placed on the bed after the claim leaves no room: the spawn, and Home is forgotten
    let top = at(glam::IVec3::new(3, 0, 1));
    s.world.set_block(top, stone);
    drain(l);
    let woke = die(&mut s);
    assert!(woke.distance(s.spawn()) < 0.01, "at the spawn: {woke:?}");
    assert_eq!(marks_of(&drain(l)).map(|m| m.1), Some(None));
    // room again, claimed again; the fire gone, it is no sleeping place
    s.world.set_block(top, AIR);
    claim(&mut s);
    s.world.set_block(torch, AIR);
    let woke = die(&mut s);
    assert!(woke.distance(s.spawn()) < 0.01, "at the spawn: {woke:?}");
    assert_eq!(marks_of(&drain(l)).map(|m| m.1), Some(None));
}

/// The review: the death mark follows its pile. Dug under, the pile falls and the mark is on its new cell; once
/// it is taken, another's item dropped in the old cell does not bring the mark back.
#[test]
fn the_death_mark_follows_its_pile_down_and_goes_when_it_is_taken() {
    let (mut s, links) = server_with(2);
    let (l, other) = (&links[0], &links[1]);
    l.send(ToServer::hello("ape".into()));
    other.send(ToServer::hello("other".into()));
    l.send(ToServer::Input(Input::default()));
    other.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    let b = &s.world.bodies[0];
    let (sea, centre) = (b.layer_r(b.sea.unwrap()), b.centre);
    let dirs = || (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) });
    let land = dirs().find(|d| b.height(*d) > sea + 6.0 && (*d - DVec3::Y).length() > 0.2).expect("land");
    let ground = centre + land * (b.height(land) + 0.1);
    // (it carries five logs only: one pile; the other stands far off, at the spawn)
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give oak_log 5".into()));
    s.tick();
    let carried = counted(s.clients[0].slots.iter());
    let log = *carried.keys().next().unwrap();
    l.send(ToServer::Chat("/hurt 40".into()));
    (s.clients[0].phys.pos, s.clients[0].phys.vel) = (ground, DVec3::ZERO);
    s.tick();
    l.send(ToServer::Respawn);
    s.tick();
    // its loose stacks settled where it died (ADR 0341): the mark on their cells
    wait(&mut s, 2.0);
    let ids: Vec<u32> = loose_at(&s).iter().map(|l| l.0).collect();
    assert_eq!(counted(lying(&s).iter()), carried);
    let cells = s.cells_of(&ids);
    let pile = cells[0];
    assert_eq!(s.clients[0].marks.death, cells);
    // dug under (and the bodies woken, as the tick does for a dug cell): two cells down
    for k in 1..=2 {
        for c in &cells {
            for (dx, dy) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
                let under = Block { pos: c.pos + glam::IVec3::new(dx, dy, -k), ..*c };
                s.world.set_block(under, AIR);
                let mut r = std::mem::take(&mut s.world.rigid);
                r.wake_near(&s.world, under);
                s.world.rigid = r;
            }
        }
    }
    drain(l);
    wait(&mut s, 3.0);
    let fell = s.cells_of(&ids);
    assert!(fell.iter().all(|c| c.pos.z == pile.pos.z - 2), "the stacks fell two cells: {fell:?} from {pile:?}");
    assert_eq!(marks_of(&drain(l)).map(|m| m.0), Some(Some(fell[0])), "the mark went with it");
    let fell = fell[0];
    // taken by the other, then the other drops a thing in the old and the new cell: no stale mark
    for _ in 0..3 * TICK_HZ as usize {
        let Some(at) = ids.iter().find_map(|id| s.world.rigid.get(*id)).map(|b| b.pos) else { break };
        (s.clients[1].phys.pos, s.clients[1].phys.vel) = (at, DVec3::ZERO);
        s.tick();
    }
    wait(&mut s, 1.0);
    assert!(lying(&s).is_empty() && s.clients[0].marks.death.is_empty(), "taken: the mark goes");
    s.clients[1].phys.pos = s.spawn();
    s.lay(fell, vec![Stack::new(log, 1)], (0, 0));
    s.lay(pile, vec![Stack::new(log, 1)], (0, 0));
    *s.item_made.entry(log).or_default() += 2;
    wait(&mut s, 1.0);
    assert!(s.clients[0].marks.death.is_empty(), "another's pile in its cell does not keep the mark");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// The review: what is in a workbench's grid when the ape dies goes into its pile, and an ape that leaves
/// while dead keeps its things until it comes back and respawns: nothing lost, nothing doubled.
#[test]
fn a_death_with_the_grid_full_and_a_leave_while_dead_lose_and_double_nothing() {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    let join = |s: &mut Server| {
        let (c, sv) = local();
        tx.send(sv).unwrap();
        c.send(ToServer::hello("ape".into()));
        c.send(ToServer::Input(Input::default()));
        s.tick();
        c
    };
    let l = join(&mut s);
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give oak_log 4".into()));
    s.tick();
    // the logs into a grid cell (as a workbench's window holds them)
    let k = s.clients[0].slots.iter().position(Option::is_some).unwrap();
    s.clients[0].slots[items::CRAFT_AT + 2] = s.clients[0].slots[k].take();
    let all = counted(s.clients[0].slots.iter());
    assert_eq!(all.values().sum::<u32>(), 4);
    // (it dies on land away from the spawn, where the respawned ape would pick its pile up at once)
    let b = &s.world.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    let land = (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).find(|d| b.height(*d) > sea + 6.0 && (*d - DVec3::Y).length() > 0.2).expect("land");
    let ground = b.centre + land * (b.height(land) + 0.1);
    l.send(ToServer::Chat("/hurt 40".into()));
    (s.clients[0].phys.pos, s.clients[0].phys.vel) = (ground, DVec3::ZERO);
    s.tick();
    assert!(s.clients[0].vitals.dead.is_some() && s.item_ledger().is_empty());
    // gone while dead: kept with its name, still dead, ledger exact
    drop(l);
    s.tick();
    s.tick();
    assert!(s.clients.is_empty() && s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    let l = join(&mut s);
    assert!(s.clients[0].vitals.dead.is_some(), "back, still dead");
    // (what it got on joining again, before its name, was laid at its feet: it is in `before`)
    let before = counted(lying(&s).iter());
    l.send(ToServer::Respawn);
    s.tick();
    let after = counted(lying(&s).iter());
    let laid: std::collections::BTreeMap<u16, u32> = after.iter().map(|(k, n)| (*k, n - before.get(k).copied().unwrap_or(0))).filter(|(_, n)| *n > 0).collect();
    assert_eq!(laid, all, "the pile holds all of it, the grid's too");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Creative loses nothing (needs.md: creative is unhurt): held under the sea it does not drown, and so never
/// leaves a pile.
#[test]
fn creative_never_dies_so_never_leaves_a_pile() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode creative".into()));
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    let b = &s.world.bodies[0];
    let (sea, centre) = (b.layer_r(b.sea.unwrap()), b.centre);
    let dirs = || (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) });
    let d = dirs().find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    let deep = centre + d * (b.height(d) + 0.1);
    let slots = s.clients[0].slots.clone();
    for _ in 0..(60.0 * TICK_HZ) as u32 {
        (s.clients[0].phys.pos, s.clients[0].phys.vel) = (deep, DVec3::ZERO);
        s.tick();
    }
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].slots == slots && lying(&s).is_empty());
}

/// `ToClient::Marks` keeps its tag on the wire: 24 (21 when it was appended after `Fires`; three variants were
/// since put before it, 2026-11-28: a new variant goes last, or this test moves with it on purpose).
#[test]
fn the_marks_message_keeps_its_tag() {
    let at = Block { body: 0, face: 2, pos: glam::IVec3::new(1, 2, 3) };
    assert_eq!(postcard::to_allocvec(&ToClient::Marks { death: Some(at), home: None }).unwrap(), vec![24, 1, 0, 2, 2, 4, 6, 0]);
}

/// The journal changes among `got` (ADR 0150), one list a message.
fn journals(got: &[ToClient]) -> Vec<Vec<(String, engine::journal::State)>> {
    got.iter().filter_map(|m| if let ToClient::Journal(v) = m { Some(v.clone()) } else { None }).collect()
}

/// The journal's ticks (ADR 0405): a named survival ape is told nothing done (one empty word at the join) while it holds nothing, then the
/// entries about a thing it comes to hold, once; a creative ape's slots tick nothing; the done entries are in its
/// save and told again when it comes back, an old save's noticed entry not one; the journal is in no state hash.
#[test]
fn an_ape_is_told_an_entry_done_once_it_holds_its_thing() {
    use engine::journal::{State::*, JOURNAL};
    let (mut s, links) = server_with(3);
    let (l, friend, late) = (&links[0], &links[1], &links[2]);
    let told = |l: &Link<ToServer, ToClient>| -> Vec<String> { journals(&drain(l)).concat().into_iter().inspect(|(_, t)| assert_eq!(*t, Known)).map(|(n, _)| n).collect() };
    friend.send(ToServer::Chat("/playmode creative".into()));
    l.send(ToServer::hello("ape".into()));
    friend.send(ToServer::hello("friend".into()));
    s.tick();
    assert_eq!(journals(&drain(l)), [Vec::new()], "nothing done: the join's word is empty (the client's mark of a save's ticks, [draft])");
    l.send(ToServer::Chat("/give clay 1".into()));
    friend.send(ToServer::Chat("/give clay 1".into()));
    wait(&mut s, 0.2);
    assert_eq!(told(l), ["clay"]);
    assert!(s.clients[1].slots.iter().flatten().next().is_some() && told(friend).is_empty(), "a builder's slots tick nothing");
    wait(&mut s, 0.2);
    assert!(told(l).is_empty(), "told once");
    let mut sv = saved(&s.clients[0]);
    assert_eq!(sv.journal, [("clay".to_string(), Known)], "kept in its save");
    // back with empty hands, from a save that also names an entry noticed (before ADR 0302)
    sv.slots = engine::items::ape();
    sv.journal.push(("flint".into(), Noticed));
    s.absent.insert("bob".into(), sv.clone());
    late.send(ToServer::hello("bob".into()));
    s.tick();
    assert_eq!(told(late), ["clay"], "a returning ape's done entries");
    let k = JOURNAL.index("flint").unwrap();
    assert_eq!(s.hash(), { s.clients[0].journal[k] = Known; s.hash() }, "the journal is not in the state hash");
    assert_eq!(crate::state::hashed(&sv), crate::state::hashed(&save::Saved { journal: Vec::new(), ..sv.clone() }), "nor an absent ape's");
}

/// The feel run's correction after a dig (ADR 0015, 0019): the steps a client sent before its edit were taken
/// in the world before it, so the server takes them before the edit too, however few of them it had stepped
/// when the edit came. It had stepped none of them here, dug first, and they fell where the client stood.
#[test]
fn the_steps_sent_before_an_edit_are_taken_before_it() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, over) = on_land(&s);
    let ground = Block { pos: over.pos - glam::IVec3::Z, ..over };
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    // steps standing, all taken: it lands on the ground
    l.send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); 60] });
    wait(&mut s, 2.0);
    drain(l);
    assert!(s.clients[0].phys.on_ground && s.clients[0].queue.is_empty() && s.world.block(ground) != AIR);
    // what the client predicted: six steps standing on the ground, then the dig under its feet
    let (first, inputs) = (s.clients[0].acked + 1, vec![Input::default(); 6]);
    let mut truth = s.clients[0].phys;
    for inp in &inputs {
        phys::step_at(&mut s.world, &mut truth, inp, phys::DT);
    }
    let last = first + inputs.len() as u32 - 1;
    l.send(ToServer::Steps { first, inputs });
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(ground), material: AIR, put: None });
    for _ in 0..20 {
        s.tick();
        if s.clients[0].acked == last {
            break;
        }
    }
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }));
    assert_eq!((s.clients[0].acked, s.world.block(ground)), (last, AIR));
    let d = s.clients[0].phys.pos.distance(truth.pos);
    assert!(d < 1e-9, "after step {last} the server's player is {d:.3} m from where the client's steps took it");
}

/// The same for a place (the feel run's hammer box over the feet): a cell the player walked into before the
/// place is kept clear on the server as in the client's prediction, judged where the steps took it.
#[test]
fn a_place_is_kept_clear_of_where_the_steps_before_it_took_the_player() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); 60] });
    wait(&mut s, 2.0);
    drain(l);
    // half a second walking ahead, then stone placed in the cell its body is in by then
    let (first, inputs) = (s.clients[0].acked + 1, vec![Input { mv: [1.0, 0.0], ..Default::default() }; 30]);
    let (start, mut truth) = (s.clients[0].phys, s.clients[0].phys);
    for inp in &inputs {
        phys::step_at(&mut s.world, &mut truth, inp, phys::DT);
    }
    let cell = s.world.block_at(truth.pos + phys::up(&s.world, truth.pos) * 0.5);
    assert!(s.world.block(cell) == AIR && phys::holds(&s.world, &truth, cell) && !phys::holds(&s.world, &start, cell));
    l.send(ToServer::Steps { first, inputs });
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(cell), material: BLOCKS.id("stone"), put: None });
    wait(&mut s, 1.0);
    assert_eq!(s.world.block(cell), AIR, "stone placed in the cell the player had walked into");
}

/// The review: steps taken ahead of the credit at an edit stop at its floor, so a flood of a second of steps
/// and an edit, again and again in one tick, takes no more steps in that tick than a full queue and the credit.
#[test]
fn a_flood_of_steps_and_edits_takes_a_bounded_number_of_steps() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, over) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let before = s.clients[0].acked;
    let mut first = before + 1;
    for k in 0..MSGS_PER_TICK as u32 / 2 {
        l.send(ToServer::Steps { first, inputs: vec![Input { mv: [1.0, 0.0], ..Default::default() }; QUEUE_MAX] });
        // refused (survival, nothing held), which must not matter
        l.send(ToServer::Edit { seq: k + 1, shape: Shape::one(over), material: BLOCKS.id("stone"), put: None });
        first += QUEUE_MAX as u32;
    }
    s.tick();
    let taken = (s.clients[0].acked - before) as usize;
    assert!(taken <= (EDIT_FLOOR + CREDIT_MAX) as usize, "{taken} steps in one tick");
}

/// The mantle (ADR 0152): on a new world a player in a hollow at the planet's floor, hundreds of metres down,
/// digs a cell and is sent it back; a dig under the floor is refused. The save keeps the deep grid and the dug
/// cell; a save from before (no mantle) loads on its 192 m floor with its edits at the layers they were at.
#[test]
fn a_player_digs_at_the_mantles_floor_and_not_under_it() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let b = &s.world.bodies[0];
    assert!(b.mantle > 0, "a new world's planet has a mantle");
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let at = |di: i32, z: i32| Block { body: 0, face: f, pos: glam::IVec3::new(i + di, j, z) };
    let feet = b.centre + b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5) * (b.layer_r(1.0) + 0.05);
    let depth = b.radius - b.layer_r(1.0);
    for z in 1..5 {
        s.world.set_block(at(0, z), AIR);
    }
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&c);
    c.send(ToServer::Move { pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    c.send(ToServer::Creative(true));
    let (wall, under) = (at(1, 2), at(0, -1));
    assert!(BLOCKS.solid(s.world.block(wall)), "the hollow's wall is rock");
    c.send(ToServer::Edit { seq: 1, shape: Shape::one(wall), material: AIR, put: None });
    c.send(ToServer::Edit { seq: 2, shape: Shape::one(under), material: AIR, put: None });
    s.tick();
    let got = drain(&c);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }) && got.contains(&ToClient::Edits(vec![(wall, AIR)])), "{depth:.0} m down: {:?}", got.iter().filter(|m| matches!(m, ToClient::Done { .. })).collect::<Vec<_>>());
    assert!(got.contains(&ToClient::Done { seq: 2, ok: false }), "a dig under the floor is refused");
    assert!(depth > 300.0, "{depth} m");
    // the save keeps the deep grid (one from before the mantle, generation 0, is no longer played: ADR 0470)
    let snap = s.snapshot();
    let back = Server::from_save(Save::from_bytes(&snap.to_bytes()).unwrap(), channel().1);
    assert_eq!((back.world.bodies[0].mantle, back.world.block(wall)), (s.world.bodies[0].mantle, AIR));
}

/// The metal sea burns (draft the metal sea): a survival player whose feet are in a layer-0 cell opened down to it
/// loses a point every `vitals::BURN` steps and dies of it; on the floor where it is whole, and in creative, nothing.
#[test]
fn the_metal_sea_burns_a_player_who_steps_into_it() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let b = &s.world.bodies[0];
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let at = |di: i32, z: i32| Block { body: 0, face: f, pos: glam::IVec3::new(i + di, j, z) };
    let feet = |di: i32, z: f64| b.centre + b.dir(f as usize, (i + di) as f64 + 0.5, j as f64 + 0.5) * (b.layer_r(z) + 0.05);
    let (hole, floor) = (feet(0, 0.0), feet(4, 1.0));
    for z in 0..5 {
        s.world.set_block(at(0, z), AIR);
        s.world.set_block(at(4, z + 1), AIR);
    }
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let hold = |s: &mut Server, at: DVec3, secs: f64| {
        for _ in 0..(secs * TICK_HZ) as u32 {
            (s.clients[0].phys.pos, s.clients[0].phys.vel) = (at, DVec3::ZERO);
            s.tick();
        }
    };
    hold(&mut s, floor, 2.0);
    assert_eq!(s.clients[0].vitals.health, vitals::MAX, "the whole floor does not burn");
    l.send(ToServer::Creative(true));
    hold(&mut s, hole, 2.0);
    assert_eq!(s.clients[0].vitals.health, vitals::MAX, "creative is unhurt");
    l.send(ToServer::Creative(false));
    s.tick();
    hold(&mut s, hole, 1.0);
    let lost = vitals::MAX - s.clients[0].vitals.health;
    let want = (1.0 / phys::DT) as u32 / vitals::BURN;
    assert!((want - 1..=want + 1).contains(&(lost as u32)), "lost {lost} in a second, want {want}");
    hold(&mut s, hole, 3.0);
    assert_eq!(s.clients[0].vitals.dead.as_deref(), Some("ape burned in the liquid metal"));
}

/// Lava burns by the metal sea's rule (volcanoes.md step 2): a survival player whose feet are in lava loses a point
/// every `vitals::BURN` steps and dies of it; with dry feet in the pit beside it, nothing.
#[test]
fn lava_burns_a_player_whose_feet_are_in_it() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let z0 = b.layer_of(b.col_height(f, i, j)).floor() as i32 - 3;
    // two pits three deep, walled apart: lava poured in one, the other dry
    for (di, z) in (0..3).flat_map(|z| [(0, z), (3, z)]) {
        s.world.set_block(Block { body: 0, face: f, pos: glam::IVec3::new(i + di, j, z0 + z) }, AIR);
    }
    {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        assert!(water.pour_kind(&g, engine::liquid::Col::new(0, f, i, j), z0, 2 * U, lava));
    }
    let feet = |di: i32| b.centre + b.dir(f as usize, (i + di) as f64 + 0.5, j as f64 + 0.5) * (b.layer_r(z0 as f64) + 0.3);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let hold = |s: &mut Server, at: DVec3, secs: f64| {
        for _ in 0..(secs * TICK_HZ) as u32 {
            (s.clients[0].phys.pos, s.clients[0].phys.vel) = (at, DVec3::ZERO);
            s.tick();
        }
    };
    hold(&mut s, feet(3), 2.0);
    assert_eq!(s.clients[0].vitals.health, vitals::MAX, "dry feet do not burn");
    hold(&mut s, feet(0), 1.0);
    let lost = vitals::MAX - s.clients[0].vitals.health;
    let want = (1.0 / phys::DT) as u32 / vitals::BURN;
    assert!((want - 1..=want + 1).contains(&(lost as u32)), "lost {lost} in a second, want {want}");
    hold(&mut s, feet(0), 3.0);
    assert_eq!(s.clients[0].vitals.dead.as_deref(), Some("ape burned in lava"));
}

/// The metal sea lights the hole (draft the metal sea): a layer-0 cell opened down to it is a light, a cell over it
/// is not, and a save keeps it so.
#[test]
fn a_hole_to_the_metal_sea_is_a_light_and_stays_one_through_a_save() {
    let mut s = Server::baked(1536, 32, 7, channel().1);
    let b = &s.world.bodies[0];
    let (f, i, j) = b.locate(b.spawn);
    let at = |z: i32| Block { body: 0, face: f as u8, pos: glam::IVec3::new(i as i32, j as i32, z) };
    s.world.set_block(at(0), AIR);
    s.world.set_block(at(1), AIR);
    assert_eq!((s.world.lights.get(&at(0)), s.world.lights.get(&at(1))), (Some(&engine::world::CORE_LIGHT), None));
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.lights.get(&at(0)), Some(&engine::world::CORE_LIGHT));
}

/// A save and three recordings written by the build before the bodies were a list (save version 21, generation 0,
/// `tests/fixtures`) are refused with words (ADR 0470: generations before `world::OLDEST` are no longer played).
#[test]
fn a_version_21_save_and_recordings_are_refused_made_by_an_older_build() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    assert_eq!(Save::read(&dir.join("v21.sav")).unwrap_err(), "made by an older build: generation 0 is no longer played");
    for name in ["v21-save.rec", "v21-seed.rec", "v21-moving.rec"] {
        let e = replay(&dir.join(name), None).err().unwrap_or_else(|| panic!("{name} replayed"));
        // (the seed's recording is of generation 2, the others of 0)
        assert!(e.to_string().starts_with("made by an older build: generation ") && e.to_string().ends_with(" is no longer played"), "{name}: {e}");
    }
}

/// A corrupt save with no bodies is refused with the count, not an index out of range.
#[test]
#[should_panic(expected = "this world has 0 bodies")]
fn a_save_without_bodies_says_so() {
    Server::on_map(&[], 3, engine::world::GENERATION, channel().1);
}

/// The bug hunt of 2026-12-02 (S2): `/time set` or `/time add` past any world's clock is held short of `T_MAX`,
/// and its save loads again. 1e12 itself was let through.
#[test]
fn the_clock_set_far_ahead_keeps_the_world_loadable() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    for cmd in ["/time set 1e12", "/time add 1e15", "/time set 99999999999999"] {
        links[0].send(ToServer::Chat(cmd.into()));
        s.tick();
        assert!(s.world.time < engine::bodies::T_MAX, "{cmd}: {}", s.world.time);
        assert!(Save::from_bytes(&s.snapshot().to_bytes()).is_ok(), "{cmd}: the save loads");
    }
}

/// The bug hunt of 2026-12-02 (S1): a forged `Strike` with a fire tool on a cell of no body, face or column here
/// changes nothing; it indexed past the bodies and took the server (and singleplayer's game) down.
#[test]
fn a_strike_on_a_cell_that_does_not_exist_is_ignored() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    let ok = Block { body: 0, face: 0, pos: glam::IVec3::new(1, 1, 1) };
    for bad in [Block { body: 900, ..ok }, Block { face: 9, ..ok }, Block { pos: glam::IVec3::new(-1, 1, 1), ..ok }, Block { pos: glam::IVec3::new(1, 1, i32::MAX), ..ok }] {
        light(&mut s, &links[0], 0, bad, true);
    }
    assert_eq!(s.clients.len(), 1, "still served");
}

/// The review of 38cc9f0f: a recording's Hello written before the wire's version (its frame ends at the name) reads as
/// this build's client; one recorded since keeps the version it came with, so an old client refused live is refused
/// again on replay.
#[test]
fn a_recordings_hello_keeps_its_version_unless_it_is_from_before_it() {
    let old = postcard::to_stdvec(&(3u32, 5u64, 1u32, 0u32, "ape".to_string())).unwrap();
    let new = postcard::to_stdvec(&Ev::Msg { tick: 6, id: 2, m: ToServer::Hello { name: "bob".into(), version: 0 } }).unwrap();
    let mut bytes = Vec::new();
    for f in [&old, &new] {
        bytes.extend((f.len() as u32).to_le_bytes());
        bytes.extend(f);
    }
    let path = std::env::temp_dir().join(format!("technoape-hello-{}.rec", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let evs = crate::replay::read_recording(&path).unwrap();
    std::fs::remove_file(&path).ok();
    let versions: Vec<u32> = evs.iter().filter_map(|e| if let Ev::Msg { m: ToServer::Hello { version, .. }, .. } = e { Some(*version) } else { None }).collect();
    assert_eq!(versions, vec![engine::net::PROTOCOL, 0]);
}

/// The wire's version (ADR [number at merge, 2026-12-03], the bug hunt of 2026-12-02's N1): a client's Hello of
/// another version is answered with the reason, and the client let go; its Welcome named the server's version.
#[test]
fn a_client_of_another_wire_version_is_told_why_and_let_go() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::Hello { name: "ape".into(), version: engine::net::PROTOCOL + 1 });
    s.tick();
    let got = drain(&links[0]);
    assert!(matches!(got.first(), Some(ToClient::Welcome { version, .. }) if *version == engine::net::PROTOCOL), "{:?}", got.first());
    let why = format!("server is version {}, client {}: update", engine::net::PROTOCOL, engine::net::PROTOCOL + 1);
    assert!(got.contains(&ToClient::Chat(why)), "told why");
    assert!(s.clients.is_empty(), "let go");
    assert!(matches!(links[0].try_recv(), Recv::Closed), "its link closed");
}

/// A baked world of generation 4 saved by the build before Mars (`tests/fixtures/v22-gen4.sav`) is refused with words
/// (ADR 0470), not baked on a map this build no longer makes.
#[test]
fn a_generation_4_save_is_refused_made_by_an_older_build() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    assert_eq!(Save::read(&dir.join("v22-gen4.sav")).unwrap_err(), "made by an older build: generation 4 is no longer played");
}

/// A still view (`still_water`, the client's `flow=0`): the water lies as it was, however many ticks a load took
/// (the lake's fixed view differed by its shore from run to run, 1.7 to 2 % of its pixels), and moves again once
/// the switch is off.
#[test]
fn still_water_lies_as_it_was() {
    let (mut s, _links) = server_with(1);
    flood(&mut s, 6);
    let before = s.world.water.all();
    s.still_water = true;
    for _ in 0..40 {
        s.tick();
    }
    assert!(s.world.water.all() == before, "the water moved under still_water");
    s.still_water = false;
    for _ in 0..40 {
        s.tick();
    }
    assert!(s.world.water.all() != before, "the water stayed with still_water off");
}

/// A still view sends no wind sea either: the sea's rest state was laid on a worker over a few ticks, so a view's
/// sea showed waves or none by how long its load took (the coast view, 11.6 % of its pixels from run to run).
#[test]
fn still_water_sends_no_wind_sea() {
    let (tx, rx) = channel();
    let mut s = banded(rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.still_water = true;
    for _ in 0..=2 * FAR_TICKS + FAR_TICKS / 2 {
        s.tick();
    }
    assert!(!drain(&c).iter().any(|m| matches!(m, ToClient::Waves { .. })), "a wind sea was sent under still_water");
}

/// Pours a fresh U into each land column of a square `r` columns round the first land off the spawn.
fn flood(s: &mut Server, r: i32) {
    let (_, k) = on_land(s);
    for (di, dj) in (-r..=r).flat_map(|a| (-r..=r).map(move |c| (a, c))) {
        let b = &s.world.bodies[0];
        let d = b.dir(k.face as usize, (k.pos.x + di) as f64 + 0.5, (k.pos.y + dj) as f64 + 0.5);
        let at = s.world.block_at(b.centre + d * (b.height(d) + 0.6));
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        water.pour(&engine::world::Solid::at(bodies, edits, sky, *time), World::col(at), at.pos.z, 4 * engine::liquid::U);
    }
}

/// Frozen lava short of a block survives a save (the review of the two constants): a sheet of half a block frozen
/// through, with no lava beside it, is a column's remainder, booked, that a save and a load keep.
#[test]
fn a_frozen_sheet_short_of_a_block_survives_a_save() {
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let mut s = Server::baked(1536, 32, 7, channel().1);
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let z0 = b.layer_of(b.col_height(f, i, j)).floor() as i32 - 3;
    for z in 0..3 {
        s.world.set_block(Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z0 + z) }, AIR);
    }
    let col = engine::liquid::Col::new(0, f, i, j);
    {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        assert!(water.pour_kind(&g, col, z0, U / 2, lava));
    }
    for _ in 0..3600 {
        s.world.cool_fluids(1.0, |_| false);
        if s.world.water.total_of(lava) == 0 {
            break;
        }
    }
    assert_eq!(s.world.water.total_of(lava), 0, "it froze through");
    let held = s.world.water.crust.clone();
    assert_eq!(held.values().map(|x| x.1).sum::<i64>(), s.world.water.froze[&lava], "what froze is held, short of a block: {held:?}");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.water.crust, held, "through the save");
}

/// Lava's heat survives a save (lava basics, draft decision): poured lava cooled a minute keeps its temperature and
/// what froze through a save and a load, as bytes after the layout; a world of water alone writes the layout's very
/// bytes, nothing after them.
#[test]
fn poured_lavas_heat_survives_a_save_and_water_alone_writes_the_bytes_it_did() {
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    for kind in [lava, engine::fluids::WATER] {
        let mut s = Server::baked(1536, 32, 7, channel().1);
        let b = s.world.bodies[0].clone();
        let (f, i0, j0) = b.locate(b.spawn);
        let (f, i0, j0) = (f as u8, i0 as i32, j0 as i32);
        let z_of = |i: i32, j: i32| b.layer_of(b.col_height(f, i, j)).floor() as i32 - 3;
        // (a hole under the table near the spawn: the land decides where the table stands, so it is looked for)
        let (i, j) = (0..64 * 64)
            .map(|k| (i0 + k % 64 - 32, j0 + k / 64 - 32))
            .find(|&(i, j)| b.aquifer(f, i, j).is_some() && b.table_at(f, i, j).is_some_and(|t| t > z_of(i, j) as f64 + 0.5))
            .expect("a column near the spawn whose table stands in a 3 m hole");
        let z0 = z_of(i, j);
        for z in 0..3 {
            s.world.set_block(Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z0 + z) }, AIR);
        }
        let col = engine::liquid::Col::new(0, f, i, j);
        {
            let World { bodies, edits, water, sky, time, .. } = &mut s.world;
            let g = engine::world::Solid::at(bodies, edits, sky, *time);
            assert!(water.pour_kind(&g, col, z0, U / 2, kind));
        }
        // (a minute: on the world's heat, 2026-11-24, half a block of lava freezes through in minutes)
        for _ in 0..60 {
            s.world.cool_fluids(1.0, |_| false);
        }
        let snap = s.snapshot();
        let bytes = snap.to_bytes();
        if kind == engine::fluids::WATER {
            // (the hole lies under the table: its water trades with the aquifer, ADR 0190, whose tail is the last)
            assert!(snap.ground != save::GroundTail::default(), "the dug hole's water touched the aquifer");
            // (and its stored columns' generated shares, the tail after it: kept so a load counts the water as it was)
            assert_eq!(snap.gens.len(), snap.water.len(), "a generated share a stored column");
            let snap = Save { ground: Default::default(), gens: Vec::new(), land: None, ..snap };
            assert!(snap.heat == save::Heat::default() && snap.to_bytes() == postcard::to_allocvec(&snap).unwrap(), "water alone: the layout's bytes");
            continue;
        }
        let t = s.world.water.temp_at(col, z0).expect("the lava's heat");
        assert!(t < 1150.0, "cooled from its pour: {t} C");
        let back = Server::from_save(Save::from_bytes(&bytes).unwrap(), channel().1);
        assert_eq!(back.world.water.temp_at(col, z0), Some(t), "its heat through the save");
        assert_eq!(back.world.water.froze, s.world.water.froze, "what froze through the save");
        assert_eq!(back.world.water.counted_of(lava), s.world.water.counted_of(lava));
        // a short or corrupt heat tail loads the save without it, and the lava takes its pour heat again rather
        // than lying liquid for ever with none
        let layout = postcard::to_allocvec(&snap).unwrap();
        // (one cut in the last tail, the heats' fluids, keeps the heats: a save before them names none, lava's)
        let cut = Server::from_save(Save::from_bytes(&bytes[..bytes.len() - 1]).unwrap(), channel().1);
        assert_eq!(cut.world.water.temp_at(col, z0), Some(t), "its heat without the fluids' tail");
        let heat = postcard::to_allocvec(&snap.heat).unwrap();
        for bad in [[layout.clone(), heat[..heat.len() - 1].to_vec()].concat(), [layout.clone(), vec![0xff; 3]].concat()] {
            let back = Server::from_save(Save::from_bytes(&bad).expect("loads without the heat"), channel().1);
            assert_eq!(back.world.water.temp_at(col, z0), Some(1150.0), "the pour heat on a lava with none");
            assert_eq!(back.world.water.counted_of(lava), s.world.water.counted_of(lava));
        }
    }
}

/// Ice blocks of the edits are followed again on load (water's phases): saved and restored twice, each is followed
/// once, the list grows by nothing, and water's ledger is exact.
#[test]
fn ice_edits_reloaded_twice_are_each_followed_once_and_the_ledger_holds() {
    let (mut s, _links) = server_with(1);
    let ice = engine::blocks::BLOCKS.id("ice");
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let top = b.layer_of(b.col_height(f, i, j)).ceil() as i32 + 2;
    let at = |k: i32| Block { body: 0, face: f, pos: glam::IVec3::new(i + k, j, top + 2) };
    for k in 0..3 {
        s.world.set_block(at(k), ice);
    }
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let again = Server::from_save(Save::from_bytes(&back.snapshot().to_bytes()).unwrap(), channel().1);
    let watched = |s: &Server| (0..3).filter(|&k| s.world.water.ice_melted(engine::world::World::col(at(k)), top + 2).is_some()).count();
    assert_eq!((watched(&back), back.world.water.watched_ice(), back.water_ledger()), (3, 3, 0));
    assert_eq!((watched(&again), again.world.water.watched_ice(), again.water_ledger()), (3, 3, 0));
}

/// Eruptions on the server (draft eruptions): `/erupt` fills the nearest live chamber to bursting, the next heat step
/// opens it and its lava pours by the world's clock, told in the chat; two servers of one seed erupt the same to the
/// tick.
#[test]
fn an_eruption_on_the_server_comes_the_same_to_the_tick_twice() {
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let run = || {
        let (tx, rx) = channel();
        let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        l.send(ToServer::Chat("/erupt".into()));
        let mut log = Vec::new();
        for _ in 0..120 * TICK_HZ as usize {
            s.tick();
            log.extend(drain(&l).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some((s.tick, t)) } else { None }));
            log.push((s.tick, format!("{} {}", s.world.water.erupted, s.world.water.total_of(lava))));
        }
        (log, s.world.water.all(), s.world.water.erupted)
    };
    let (a, b) = (run(), run());
    let said: Vec<&(u64, String)> = a.0.iter().filter(|l| !l.1.starts_with(|c: char| c.is_ascii_digit())).collect();
    eprintln!("{said:?}, {} m3 poured", a.2 as f64 / U as f64);
    assert!(said.iter().any(|l| l.1.contains("chamber is full")) && said.iter().any(|l| l.1.ends_with("erupts")) && said.iter().any(|l| l.1.ends_with("quiet again")), "{said:?}");
    assert!(a.2 > 10 * U, "lava poured: {}", a.2);
    assert!(a == b, "the same eruption twice");
}

/// An eruption is an event (bugs/2026-11-25_20-16-52, ADR 0220): each second its conduit is open
/// every client within `events::ERUPT_SEEN` (beyond `PERCEIVE`) is told of it at its crater's lake (`Event::Erupt`, its plume, glow and rumble), and
/// its lava pours fast enough to run down the cone while one watches (tens of cubic metres a second, not one).
#[test]
fn an_eruption_tells_the_clients_in_sight_each_second_and_pours_fast() {
    let (tx, rx) = channel();
    let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    let k = s.world.force_eruption(s.world.bodies[0].centre).expect("a live volcano");
    let c = s.world.bodies[0].craters()[k].clone();
    let lake = engine::world::Block { body: 0, face: c.face, pos: glam::IVec3::new(c.at.0.floor() as i32, c.at.1.floor() as i32, c.lake.unwrap()) };
    let (mut told, mut open_s, mut poured_5s) = (0, 0, None);
    for _ in 0..30 * TICK_HZ as usize {
        s.tick();
        for m in drain(&l) {
            if let ToClient::Events(v) = m {
                told += v.iter().filter(|e| **e == engine::events::Event::Erupt { at: lake }).count();
            }
        }
        if s.tick.is_multiple_of(TICK_HZ as u64) && s.world.water.chambers[k].1 {
            open_s += 1;
            if open_s == 5 {
                poured_5s = Some(s.world.water.erupted);
            }
        }
    }
    let far = s.world.block_centre(lake).distance(s.clients[0].phys.pos);
    assert!(far > engine::events::PERCEIVE, "the client stands {far:.0} m off");
    assert!(open_s > 0 && told >= open_s, "told {told} times over {open_s} open seconds");
    // (a chamber spent within five seconds poured faster still)
    assert!(poured_5s.map_or(open_s < 5, |n| n >= 50 * U), "five seconds poured {poured_5s:?}");
    // and a client beyond `ERUPT_SEEN` (on another body) is not told (the review of ADR 0220: Luna heard Terra's)
    while s.world.water.chambers[k].1 {
        s.tick();
        drain(&l);
    }
    s.world.force_eruption(s.world.bodies[0].centre).unwrap();
    let (mut away, mut open) = (0, 0);
    for _ in 0..5 * TICK_HZ as usize {
        s.clients[0].phys.pos = s.world.bodies[0].centre + glam::DVec3::X * 1e7;
        s.tick();
        open += s.world.water.chambers[k].1 as usize;
        away += drain(&l).iter().map(|m| if let ToClient::Events(v) = m { v.iter().filter(|e| matches!(e, engine::events::Event::Erupt { .. })).count() } else { 0 }).sum::<usize>();
    }
    assert!(open > 0 && away == 0, "told {away} times from {} m off", 1e7);
}

/// A recording started from a save taken mid-eruption replays to the same hash: the recording carries the save's
/// tails (the chambers, the heats, what was booked), so the replay's chamber is open and pours as the recorded one.
#[test]
fn a_recording_from_a_save_taken_mid_eruption_replays_to_the_same_hash() {
    let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, channel().1);
    let k = s.world.force_eruption(s.world.bodies[0].centre).expect("a live volcano");
    while !(s.world.water.chambers[k].1 && s.world.water.erupted > 4 * U && s.tick.is_multiple_of(TICK_HZ as u64)) {
        s.tick();
        assert!(s.tick < 60 * TICK_HZ as u64, "it erupted");
    }
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let dir = std::env::temp_dir().join(format!("technoape-erupt-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let rec = dir.join("e.rec");
    back.record(&rec).unwrap();
    for _ in 0..40 * TICK_HZ as usize {
        back.tick();
    }
    let r = replay(&rec, None).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(r.checks >= 39 && r.diverged.is_none(), "{} checks, diverged {:?}", r.checks, r.diverged);
    assert_eq!((r.server.hash(), r.server.world.water.erupted), (back.hash(), back.world.water.erupted));
}

/// The chambers through a save (draft eruptions): saved mid-eruption, the loaded server carries the fill, the open
/// conduit and the lava poured on as the running one does; a save without the chambers' tail (one from before
/// eruptions) loads with every chamber where the seed starts it; a world with no live volcano saves no chamber.
#[test]
fn a_chamber_survives_a_save_and_a_save_without_it_loads() {
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, channel().1);
    let k = s.world.force_eruption(s.world.bodies[0].centre).expect("a live volcano");
    // (saved on a second, so the loaded server's heat steps, from its tick 0, fall where the running one's do)
    while !(s.world.water.chambers[k].1 && s.world.water.erupted > 4 * U && s.tick.is_multiple_of(TICK_HZ as u64)) {
        s.tick();
        assert!(s.tick < 60 * TICK_HZ as u64, "it erupted");
    }
    let snap = s.snapshot();
    let bytes = snap.to_bytes();
    let mut back = Server::from_save(Save::from_bytes(&bytes).unwrap(), channel().1);
    // (the chambers to the bit, and lava's ledger whole in both: where a loaded server's stored lava runs after a load
    // is the liquid save's, not this)
    let state = |s: &Server| {
        let w = &s.world.water;
        let booked = w.counted_of(lava) + w.froze.get(&lava).copied().unwrap_or(0) + w.vapour.get(&lava).copied().unwrap_or(0);
        (w.chambers.iter().map(|c| (c.0.to_bits(), c.1)).collect::<Vec<_>>(), w.erupted, booked - w.erupted)
    };
    assert_eq!(state(&back), state(&s), "through the save");
    // (an eruption of 83 % of the chamber pours some 67 s on this planet: ADR 0236 stage 4)
    for _ in 0..120 * TICK_HZ as usize {
        s.tick();
        back.tick();
        assert_eq!(state(&back), state(&s), "carried on, tick {}", s.tick);
        if !s.world.water.chambers[k].1 {
            break;
        }
    }
    assert!(!s.world.water.chambers[k].1, "and ended");
    let tail = postcard::to_allocvec(&snap.chambers).unwrap();
    // (an old save ends before the chambers: without the stored columns' generated shares, the bodies (the lava
    // bombs in flight) or the coarse land, later tails, either)
    let bytes = Save { gens: Vec::new(), rigid: Default::default(), land: None, ..snap }.to_bytes();
    let old = Server::from_save(Save::from_bytes(&bytes[..bytes.len() - tail.len()]).unwrap(), channel().1);
    assert!(old.world.water.chambers.is_empty() && old.world.water.erupted == 0, "an old save: no chambers");
    assert_eq!(old.world.chamber(k).map(|c| c.fill), Server::baked(768, engine::bodies::moon_columns(768), 2, channel().1).world.chamber(k).map(|c| c.fill), "where the seed starts it");
    let mut quiet = Server::new(256, 32, 1, channel().1);
    for _ in 0..5 * TICK_HZ as usize {
        quiet.tick();
    }
    let snap = quiet.snapshot();
    assert!(snap.chambers == save::Chambers::default() && snap.to_bytes() == postcard::to_allocvec(&snap).unwrap(), "no live volcano: the layout's bytes");
}

/// Lays three eighths on every live column of `s` with a place, taken from its air column's account as a snowfall
/// takes them (the test's stand-in for an hour's heavy snow at a cold place).
fn snow_on(s: &mut Server) -> Vec<Col> {
    let e = 3 * engine::snow::EIGHTH;
    let cols: Vec<Col> = s.world.snow.cols.iter().filter(|(_, l)| l.floor != engine::snow::NOWHERE).map(|(c, _)| *c).collect();
    for &k in &cols {
        let l = s.world.snow.cols.get_mut(&k).unwrap();
        l.units += e;
        let cell = l.cell;
        s.world.snow.lent += e;
        s.world.snow.owed.entry(cell).or_default().0 += e;
    }
    cols
}

/// Snow in eighths on the server (ADR 0189): the columns round a player are live, three eighths laid on them
/// are sent to the client, survive a save and a load, and leave the live set with every unit back to the air on a
/// server with no player; two runs of one seed agree to the hash; both ledgers hold every tick; a dig on the ground
/// under three eighths takes the snow and leaves the block.
#[test]
fn live_snow_is_sent_saved_reloaded_and_replays_to_the_same_hash() {
    let start = || {
        let (tx, rx) = channel();
        let mut s = Server::baked(1536, 32, 7, rx);
        // (the snow's own mechanics: its second on every live column, whatever the air)
        s.snow_always = true;
        let (c, sv) = local();
        tx.send(sv).unwrap();
        for _ in 0..TICK_HZ as u64 + 1 {
            s.tick();
        }
        (s, c)
    };
    let (mut s, c) = start();
    assert_eq!(s.world.snow.cols.len(), 33 * 33, "the live square round the player");
    let cols = snow_on(&mut s);
    drain(&c);
    s.tick();
    while s.tick % TICK_HZ as u64 != 1 {
        s.tick();
    }
    assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0));
    let sent: Vec<_> = drain(&c).into_iter().filter_map(|m| if let ToClient::Layers(v) = m { Some(v) } else { None }).flatten().collect();
    assert!(sent.len() >= cols.len() * 9 / 10 && sent.iter().all(|(_, x)| x.is_some_and(|x| x.eighths >= 2)), "{} of {} columns sent", sent.len(), cols.len());
    let snap = s.snapshot();
    assert!(snap.snow != engine::snow::State::default() && snap.to_bytes().len() > postcard::to_allocvec(&snap).unwrap().len(), "a tail");
    let mut back = Server::from_save(Save::from_bytes(&snap.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.snow.state(), s.world.snow.state(), "the snow through the save");
    assert_eq!(back.world.snow.seen, s.world.snow.seen, "and what it shows");
    assert_eq!((back.air_ledger(), back.water_ledger()), (Some(0), 0));
    for _ in 0..3 * TICK_HZ as u64 {
        back.tick();
        assert_eq!((back.air_ledger(), back.water_ledger()), (Some(0), 0), "tick {}", back.tick);
    }
    assert!(back.world.snow.cols.is_empty() && back.world.snow.lent == back.world.snow.owing(), "no player: all of it given back");
    // two runs of one seed agree
    let (mut again, _c2) = start();
    snow_on(&mut again);
    while again.tick < s.tick {
        again.tick();
    }
    for _ in 0..30 * TICK_HZ as u64 {
        s.tick();
        again.tick();
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
    }
    assert_eq!((again.hash(), again.world.snow.state()), (s.hash(), s.world.snow.state()), "two runs of one seed");
    // a dig of the ground under three eighths takes the snow, not the block
    let me = s.world.block_at(s.clients[0].phys.pos);
    let (&k, l) = s.world.snow.cols.iter().filter(|(_, l)| l.units >= engine::snow::EIGHTH).min_by_key(|(k, _)| (k.i() - me.pos.x).abs() + (k.j() - me.pos.y).abs() + 1000 * (k.i() == me.pos.x && k.j() == me.pos.y) as i32).expect("snow left after 30 s");
    let b = Block { body: 0, face: k.face(), pos: glam::IVec3::new(k.i(), k.j(), l.floor - 1) };
    let was = s.world.block(b);
    let mut changed = Vec::new();
    assert!(s.edit(0, &engine::edit::Shape::one(b), AIR, None, &mut changed));
    assert_eq!((s.world.block(b), s.world.snow.cols[&k].units, changed.len()), (was, 0, 0), "the snow went, the block stayed");
    assert_eq!(s.water_ledger(), 0);
}

/// A snapshot early in a snowfall, when the columns hold only parts of a unit, keeps them (the review: a bare save
/// dropped `Lay::part`, so a reload parted from the run): the snow through the save is the snow.
#[test]
fn a_save_keeps_the_snow_short_of_a_unit() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    // (the snow's own mechanics: its second on every live column, whatever the air)
    s.snow_always = true;
    let (_c, sv) = local();
    tx.send(sv).unwrap();
    for _ in 0..TICK_HZ as u64 + 1 {
        s.tick();
    }
    let k = *s.world.snow.cols.keys().next().expect("live columns");
    s.world.snow.cols.get_mut(&k).unwrap().part = 0.5;
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.snow.state(), s.world.snow.state(), "the part of a unit through the save");
}

/// Snow through `Server::tick` (the review; plants under snow, the developer's call 2026-11-24): `/weather snow` at a
/// time warp lays eighths round a player until a column with a clutter plant is a block of snow, the plant not drawn
/// while buried; a torch's cell and the player's own feet keep theirs at seven eighths (nothing erased, no one buried).
/// The world is saved and loaded while the plant is buried, a player joins it, and warm air melts it all back: the
/// cell generation's again (no edit), the same plant there, the torch still there. Both ledgers hold at every tick.
#[test]
fn snow_buries_a_plant_through_a_save_and_melts_back_to_the_same_plant() {
    use engine::clutter::{thing_at, VEGETATION};
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    // (the snow's own mechanics: its second on every live column, whatever the air)
    s.snow_always = true;
    let (c, sv) = local();
    tx.send(sv).unwrap();
    for _ in 0..TICK_HZ as u64 + 1 {
        s.tick();
    }
    let me = s.world.block_at(s.clients[0].phys.pos + engine::phys::up(&s.world, s.clients[0].phys.pos) * 0.2);
    let plant = |s: &Server, b: Block| thing_at(&s.world, b, 0.0, VEGETATION[2], false, |_, _| true).map(|t| (t.row, t.h));
    let cols: Vec<(Col, Block)> = (-12..=12)
        .flat_map(|i| (-12..=12).map(move |j| (i, j)))
        .filter(|&(i, j)| i * i + j * j <= 144 && (i, j) != (0, 0))
        .filter_map(|(i, j)| {
            let k = Col::new(0, me.face, me.pos.x + i, me.pos.y + j);
            let z = s.world.snow.cols.get(&k)?.floor;
            let b = Block { body: 0, face: me.face, pos: glam::IVec3::new(k.i(), k.j(), z) };
            (z != engine::snow::NOWHERE && s.world.block(b) == AIR && s.world.edit(b).is_none()).then_some((k, b))
        })
        .collect();
    let &(green, green_b) = cols.iter().find(|(_, b)| plant(&s, *b).is_some()).expect("a column with a plant");
    let grows = plant(&s, green_b);
    let mut bare = cols.iter().filter(|(k, _)| *k != green);
    let (lit, lit_b) = *bare.next().unwrap();
    let (mine, mine_b) = *bare.next().unwrap();
    let torch = BLOCKS.id("torch");
    s.world.set_block(lit_b, torch);
    // the player stands on another open column, feet in its floor's cell
    let up = engine::phys::up(&s.world, s.world.block_centre(mine_b));
    s.clients[0].phys.pos = s.world.block_centre(mine_b) - up * 0.45;
    for _ in 0..TICK_HZ as u64 {
        s.tick();
    }
    assert_eq!(s.world.block_at(s.clients[0].phys.pos + up * 0.2), mine_b, "the feet stand in the floor's cell");
    c.send(ToServer::Chat("/weather snow".into()));
    c.send(ToServer::Chat("/timewarp 10000".into()));
    let snow = BLOCKS.id("snow");
    let mut t = 0;
    while s.world.block(green_b) != snow && t < 120 * TICK_HZ as u64 {
        s.tick();
        t += 1;
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
    }
    assert_eq!((s.world.block(green_b), plant(&s, green_b)), (snow, None), "a block of snow over the plant, the plant not drawn");
    for _ in 0..20 * TICK_HZ as u64 {
        s.tick();
    }
    let l = |s: &Server, k: Col| s.world.snow.cols[&k];
    assert_eq!((s.world.block(lit_b), l(&s, lit).units), (torch, engine::snow::BLOCK - 1), "the torch kept, the snow at seven eighths");
    assert_eq!((l(&s, mine).floor, l(&s, mine).units, s.world.block(mine_b)), (mine_b.pos.z, engine::snow::BLOCK - 1, AIR), "no one buried");
    assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0));
    // saved and loaded while buried; a player joins the loaded world
    let (tx, rx) = channel();
    let mut s = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), rx);
    assert_eq!((s.world.block(green_b), s.world.snow.packed.get(&(green, green_b.pos.z)).map(|p| p.1)), (snow, Some(true)), "buried through the save");
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&c);
    // warm air melts it back
    s.force = Some(engine::weather::Force { temp: Some(20.0), ..engine::weather::Force::named("clear").unwrap().unwrap() });
    c.send(ToServer::Chat("/timewarp 10000".into()));
    let mut t = 0;
    // (blocks packed out of this player's live square stay blocks: only live columns melt)
    while s.world.block(green_b) != AIR && t < 60 * TICK_HZ as u64 {
        s.tick();
        t += 1;
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
    }
    // (and a second on: each column steps at its own turn of the second, `snow::turn`)
    for _ in 0..TICK_HZ as u64 {
        s.tick();
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
    }
    assert!(drain(&c).iter().any(|m| matches!(m, ToClient::Unedit(v) if v.contains(&green_b))), "the client is told the cell is generation's again");
    assert_eq!((s.world.block(green_b), s.world.edit(green_b), plant(&s, green_b)), (AIR, None, grows), "melted back, the same plant there");
    assert_eq!((s.world.block(lit_b), s.world.snow.cols[&lit].units), (torch, 0), "the torch still there, its snow melted");
}

/// Where it cannot snow (no snow held, none lying in the air's cells round any player, the air there over
/// freezing) the snow's second is passed over: no live columns are made, and the rest of the world is the one
/// the full step leaves, to the hash (bare snow is in no hash: this proves a warm second does nothing else, not
/// that a skipped stretch and then a cold one ends as the full step would; it does not, see `snow_due`).
/// It is 54,000 columns a second with 50 players, each stepped once a second at its turn (`snow::turn`), a
/// twentieth of them a tick.
#[test]
fn the_snows_second_is_passed_over_in_warm_air_to_the_same_hash() {
    let run = |always: bool| {
        let (tx, rx) = channel();
        let mut s = Server::baked(1536, 32, 7, rx);
        s.snow_always = always;
        let (_c, sv) = local();
        tx.send(sv).unwrap();
        for _ in 0..3 * TICK_HZ as u64 + 1 {
            s.tick();
        }
        (s.hash(), s.world.snow.cols.len())
    };
    let (slow, fast) = (run(true), run(false));
    assert_eq!(slow.1, 33 * 33, "the reference steps the live square");
    assert_eq!(fast, (slow.0, 0), "the same world, and no column stepped");
}

/// A player sent to the spawn (a new one, a respawn with no home, a body let go) stands on what is there now:
/// the soak of 2026-11-25 put a bot that died back at the spawn inside a leaf block another bot had placed there.
#[test]
fn the_spawn_is_never_inside_what_was_built_on_it() {
    let (mut s, _links) = server_with(1);
    let at = s.spawn();
    assert!(!phys::blocked(&s.world, at), "the spawn as made is free");
    let up = phys::up(&s.world, at);
    for k in 0..2 {
        let b = s.world.block_at(at + up * (0.5 + k as f64));
        s.world.set_block(b, 3);
    }
    assert!(phys::blocked(&s.world, at), "built on");
    let now = s.spawn();
    assert!(!phys::blocked(&s.world, now), "standing in what was built on the spawn");
    // /goto terra goes there too
    assert_eq!(s.goto("terra").map(|g| g.0), Some(now));
    assert!((now - at).dot(up) > 1.9 && (now - at).reject_from(up).length() < 0.5, "on top of it: {:?} from {:?}", now, at);
}

/// A player the save remembers comes back where it left; where someone built since, on the open ground of that
/// column (as the spawn, `the_spawn_is_never_inside_what_was_built_on_it`), not inside the blocks. A free place is
/// the same point to the bit.
#[test]
fn a_player_coming_back_where_someone_built_since_stands_free() {
    let (mut s, links) = server_with(2);
    let left = s.spawn();
    let up = phys::up(&s.world, left);
    s.absent.insert("free".into(), saved(&s.clients[0]));
    links[0].send(ToServer::hello("free".into()));
    s.tick();
    assert_eq!(s.clients[0].phys.pos, left, "nothing built: the same point");
    s.absent.insert("bob".into(), saved(&s.clients[0]));
    for k in 0..2 {
        let b = s.world.block_at(left + up * (0.5 + k as f64));
        s.world.set_block(b, 3);
    }
    assert!(phys::blocked(&s.world, left), "built on");
    links[1].send(ToServer::hello("bob".into()));
    s.tick();
    let now = s.clients[1].phys.pos;
    assert!(!phys::blocked(&s.world, now), "back inside what was built there");
    assert!((now - left).dot(up) > 1.9 && (now - left).reject_from(up).length() < 0.5, "on top of it: {now:?} from {left:?}");
    assert_eq!(DVec3::from_array(s.clients[1].player.pos), now, "the others are told the same place");
}

/// The review of the volcano fixes: `/spawn <creature> live` onto lava (or a live volcano's hot ground) says so,
/// not "(water)" (every generation still played is past hot ground's, `world::HOT_GROUND`).
#[test]
fn spawn_live_onto_lava_says_so() {
    {
        let gen = engine::world::GENERATION;
        let (tx, rx) = channel();
        let mut s = Server::baked_warp(256, 64, 3, 0.0, gen, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        s.tick();
        l.send(ToServer::hello("ape".into()));
        s.tick();
        // a pit a cell deep three metres ahead, a cell of lava in it
        let c = &s.clients[0];
        let d = (c.phys.pos + c.phys.fwd * 3.0 - s.world.bodies[0].centre).normalize();
        let top = s.world.air_over_ground(0, d);
        let pit = Block { pos: top.pos - glam::IVec3::Z, ..top };
        s.world.set_block(pit, AIR);
        s.world.regap(pit);
        {
            let engine::world::World { bodies, edits, water, sky, time, .. } = &mut s.world;
            let g = engine::world::Solid::at(bodies, edits, sky, *time);
            assert!(water.pour_kind(&g, engine::world::World::col(pit), pit.pos.z, engine::liquid::U, engine::fluids::FLUIDS.now().kind("lava").unwrap()));
        }
        drain(&l);
        l.send(ToServer::Chat("/spawn hare live".into()));
        s.tick();
        let said = chats(&drain(&l));
        assert!(said.iter().any(|t| t.contains("lava")) && !said.iter().any(|t| t.contains("(water)")), "generation {gen}: {said:?}");
    }
}


/// Rigid bodies (ADR 0226): `/body` drops one ahead; the player is told it whole, then its poses as it falls; debris
/// at rest goes into the grid as edits and is gone, a build stays a body and is kept in the save.
#[test]
fn a_body_falls_debris_snaps_into_the_grid_and_a_build_is_saved() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/body 1 sand".into()));
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/body 1 stone".into()));
    links[0].send(ToServer::Chat("/body 2 dirt build".into()));
    links[0].send(ToServer::Chat("/body 9".into()));
    for _ in 0..600 {
        s.tick();
    }
    let got = drain(&links[0]);
    let said: Vec<&String> = got.iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert!(said.iter().any(|t| t.starts_with("body 0: 1x1x1 stone")) && said.iter().any(|t| t.contains("usage: /body")), "{said:?}");
    assert!(said.iter().any(|t| t.contains("/body is creative's")), "survival makes no blocks from nothing: {said:?}");
    let rigid: Vec<_> = got.iter().filter_map(|m| if let ToClient::Rigid { full, poses, gone, .. } = m { Some((full.clone(), poses.clone(), gone.clone())) } else { None }).collect();
    assert!(rigid.iter().any(|(f, _, _)| f.iter().any(|b| b.id == 0)), "told the debris whole");
    assert!(rigid.iter().filter(|(_, p, _)| p.iter().any(|(id, _, _)| *id == 0)).count() > 10, "and its poses as it fell");
    assert!(rigid.iter().any(|(_, _, g)| g.contains(&0)), "and that it is gone");
    let stone = BLOCKS.id("stone");
    let placed = got.iter().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.clone()) } else { None }).flatten().any(|(b, m)| m == stone && s.world.block(b) == stone && (s.world.block_centre(b) - pole).length() < 12.0);
    assert!(placed, "the debris's block is in the grid near the player");
    assert_eq!(s.world.rigid.list.len(), 1, "the build stays a body");
    assert!(s.world.rigid.list[0].asleep, "asleep on the ground");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.rigid.list, s.world.rigid.list, "kept in the save");
}

/// The meteorite playtest (ADR 0230): `/meteor ahead` is told to the player as it comes, strikes
/// `METEOR_S` later, digs its crater as edits (the impactor's iron-nickel in the floor) and throws ejecta as bodies.
#[test]
fn a_meteorite_strikes_digs_its_crater_and_throws_ejecta() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/meteor ahead".into()));
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/meteor ahead 200000".into()));
    links[0].send(ToServer::Chat("/meteor ahead".into()));
    for _ in 0..(crate::commands::METEOR_S * TICK_HZ) as usize + 30 {
        s.tick();
    }
    let got = drain(&links[0]);
    let said: Vec<&String> = got.iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert!(said.iter().any(|t| t.contains("/meteor is a playtest's")), "survival makes no iron from nothing: {said:?}");
    assert!(said.iter().any(|t| t.contains("usage: /meteor")), "{said:?}");
    assert!(said.iter().any(|t| t.starts_with("meteorite: 1.9 m of meteoric iron")), "{said:?}");
    let struck = said.iter().find(|t| t.starts_with("meteorite struck")).unwrap_or_else(|| panic!("{said:?}"));
    let events: Vec<Event> = got.iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    assert!(events.iter().any(|e| matches!(e, Event::Meteoroid { secs, .. } if (*secs - crate::commands::METEOR_S as f32).abs() < 0.2)));
    let Some(Event::Impact { at, radius, .. }) = events.iter().find(|e| matches!(e, Event::Impact { .. })) else { panic!("no impact told") };
    assert!((10.0..20.0).contains(radius), "{radius}: {struck}");
    let edits: Vec<(Block, u16)> = got.iter().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    let iron = BLOCKS.id(engine::impact::IMPACTOR);
    assert!(edits.iter().filter(|e| e.1 == AIR).count() > 1000, "the bowl dug: {struck}");
    assert!(edits.iter().any(|e| e.1 == iron && s.world.block(e.0) == iron && (s.world.block_centre(e.0) - s.world.block_centre(*at)).length() < 12.0), "iron-nickel in its floor");
    let thrown: usize = struck.split(" thrown").next().and_then(|t| t.rsplit(' ').next()).and_then(|n| n.parse().ok()).unwrap();
    // (the rubble's yields are loose stacks, ADR 0341: not ejecta)
    let born: usize = got.iter().filter_map(|m| if let ToClient::Rigid { full, loose, .. } = m { Some(full.len() - loose.len()) } else { None }).sum();
    assert!(thrown > 50 && born == thrown, "{thrown} thrown, {born} bodies told: {struck}");
    assert!((50.0..72.0).contains(&(s.world.block_centre(*at) - pole).length()), "60 m ahead");
}

/// bugs/2026-11-30_19-28-58 ("deer survived meteor") and 19-04-25 ("crater should be hot"): a deer standing where
/// the meteorite strikes is killed by it, one far off is not; a strike at a real meteorite's speed (12 km/s, about the
/// least one arrives at) melts enough of the ground to lie in the crater's floor as lava.
#[test]
fn a_meteorite_kills_what_stands_in_its_blast_and_leaves_its_crater_hot() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/meteor ahead 1 12000".into()));
    for _ in 0..3 {
        s.tick();
    }
    let hit = s.meteors[0].0;
    let c = s.world.block_centre(hit);
    let d = (c - s.world.bodies[0].centre).normalize();
    let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
    let r = s.world.bodies[0].radius;
    let near = s.herds.add(&s.world, "deer", (d + fwd * 4.0 / r).normalize(), DVec3::X, s.herds.clock).unwrap();
    let far = s.herds.add(&s.world, "deer", (d + fwd * 200.0 / r).normalize(), DVec3::X, s.herds.clock).unwrap();
    let lava = engine::fluids::FLUIDS.now().kind("lava");
    for _ in 0..(crate::commands::METEOR_S * TICK_HZ) as usize + 30 {
        s.tick();
    }
    let got = drain(&links[0]);
    let struck = got.iter().find_map(|m| if let ToClient::Chat(t) = m { t.starts_with("meteorite struck").then(|| t.clone()) } else { None }).expect("no strike told");
    let events: Vec<Event> = got.into_iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v) } else { None }).flatten().collect();
    assert!(s.herds.find(near).is_none(), "the deer in the blast lives");
    assert!(events.iter().any(|e| matches!(e, Event::Killed { id, .. } if *id == near)), "its death not told");
    assert!(s.herds.find(far).is_some(), "a deer 200 m off died");
    let near_hit = |dx: i32, dy: i32, dz: i32| s.world.block_centre(Block { pos: hit.pos + glam::IVec3::new(dx, dy, dz), ..hit });
    let cells: Vec<DVec3> = (-10..=10).flat_map(|x| (-10..=10).flat_map(move |y| (-16..=4).map(move |z| (x, y, z)))).map(|(x, y, z)| near_hit(x, y, z)).collect();
    let hot = cells.iter().filter(|&&p| s.world.fluid_at(p) == lava).count();
    assert!(hot >= 10, "{hot} cells of melt in the crater's floor: {struck}");
}

/// ADR 0332: a meteorite into a pond boils its water with its heat: the steam goes into the near gas, water's
/// ledger holds (the steam counted), and lava boiling water off puts its steam there too.
#[test]
fn a_meteorite_boils_a_pond_into_the_air() {
    let (mut s, links) = server_with(1);
    let (pole, top) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    // a pond 5 x 5 x 2 at the strike
    for (di, dj, dz) in (-2..=2).flat_map(|i| (-2..=2).flat_map(move |j| [(i, j, 1), (i, j, 2)])) {
        let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -dz), ..top };
        s.world.set_block(c, 0);
        s.world.regap(c);
    }
    let hit = Block { pos: top.pos - glam::IVec3::Z * 3, ..top };
    {
        let engine::world::World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        for (di, dj) in (-2..=2).flat_map(|i| (-2..=2).map(move |j| (i, j))) {
            let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -2), ..top };
            assert!(water.pour(&g, engine::world::World::col(c), c.pos.z, 2 * U));
        }
    }
    let ledger = s.water_ledger();
    let d = (s.world.block_centre(hit) - s.world.bodies[0].centre).normalize();
    s.meteor_strike(hit, -d, &engine::impact::DEFAULT, s.tick, None);
    s.tick();
    let steam = s.world.water.vapour.get(&engine::fluids::WATER).copied().unwrap_or(0);
    // the pond's share of the default strike's heat (about 4 GJ, the pond a few % of the bowl) boils some of it
    assert!(steam > 0 && steam < 2 * U, "{} m³ of the pond's 50 boiled", steam as f64 / U as f64);
    assert_eq!(s.water_ledger(), ledger, "the steam counted");
    s.tick();
    let h2o = s.gas.made[engine::gas::H2O] as f64 / engine::gas::MU_PER_KG as f64;
    assert!((h2o - steam as f64 / U as f64 * 1000.0).abs() < 1.0, "{h2o} kg of steam in the air for {steam} units");
    assert!(s.gas.closes());
}

/// ADR 0343: a meteoroid is a body in flight: a pillar built where it was foreseen to strike, after it was sent, is
/// what it strikes, not the ground under it.
#[test]
fn a_meteoroid_strikes_a_pillar_built_in_its_path() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/meteor ahead 1 1000 90".into()));
    s.tick();
    let hit = s.meteors[0].0;
    let top = Block { pos: hit.pos + glam::IVec3::Z * 8, ..hit };
    for z in 1..=8 {
        s.world.set_block(Block { pos: hit.pos + glam::IVec3::Z * z, ..hit }, BLOCKS.id("stone"));
    }
    for _ in 0..(crate::commands::METEOR_S * TICK_HZ) as usize + 30 {
        s.tick();
    }
    assert!(s.meteors.is_empty());
    let events: Vec<Event> = drain(&links[0]).iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    let Some(Event::Impact { at, .. }) = events.iter().find(|e| matches!(e, Event::Impact { .. })) else { panic!("no impact told") };
    assert_eq!(*at, top, "struck the pillar's top, not {hit:?}");
}

/// ADR 0343 review: the cell it was foreseen to strike dug out while it flies, it strikes the cell under; that is
/// near enough to make the crater foreseen (a big one's dug on its worker), told at the foreseen cell.
#[test]
fn a_meteoroid_striking_next_to_its_foreseen_cell_makes_the_crater_foreseen() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/meteor ahead 1 1000 90".into()));
    s.tick();
    let (hit, due) = (s.meteors[0].0, s.meteors[0].2);
    s.world.set_block(hit, AIR);
    while !s.meteors.is_empty() {
        assert!(s.tick <= due + 1, "struck by the tick after its foreseen {due} (its cell gone, the next under)");
        s.tick();
    }
    let events: Vec<Event> = drain(&links[0]).iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    let Some(Event::Impact { at, .. }) = events.iter().find(|e| matches!(e, Event::Impact { .. })) else { panic!("no impact told") };
    assert_eq!(*at, hit);
}

/// ADR 0345: one contact rule. A 1 m iron rock dropped at 5 m/s meets the ground whole and goes on as a body of
/// iron-nickel, the ground untouched; at 30 m/s it crushes a pit and lodges in it; neither makes a blast.
#[test]
fn a_slow_meteorite_rests_whole_a_faster_one_crushes_a_pit() {
    for (speed, pit) in [(5.0, false), (30.0, true)] {
        let (mut s, links) = server_with(1);
        let (pole, _) = on_land(&s);
        links[0].send(ToServer::hello("a".into()));
        links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        links[0].send(ToServer::Chat("/playmode creative".into()));
        let bodies = s.world.rigid.list.len();
        links[0].send(ToServer::Chat(format!("/meteor ahead 1 {speed} 90")));
        s.tick();
        let first = drain(&links[0]);
        let Some(Event::Meteoroid { at: hit, secs, .. }) = first.iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().find(|e| matches!(e, Event::Meteoroid { .. })) else { panic!("{first:?}") };
        let fall = speed * speed / (2.0 * 9.81 * 2.0);
        assert!(secs >= 0.05 || speed < 4.0, "{speed} m/s: dropped from some {fall:.1} m, {secs} s");
        let was = s.world.block(hit);
        let iron = BLOCKS.id(engine::impact::IMPACTOR);
        for _ in 0..(crate::commands::METEOR_S * TICK_HZ) as usize + 10 {
            s.tick();
        }
        assert!(s.meteors.is_empty());
        let got = [first, drain(&links[0])].concat();
        let said: Vec<&String> = got.iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
        let events: Vec<Event> = got.iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().collect();
        assert!(!events.iter().any(|e| matches!(e, Event::Impact { .. })), "{speed} m/s: no blast");
        // (a body still, or at rest laid in the grid as a block of iron-nickel near where it met the ground)
        let c = s.world.block_centre(hit);
        let laid = (-3..=3).any(|x| (-3..=3).any(|y| (-3..=3).any(|z| s.world.block(s.world.block_at(c + DVec3::new(x as f64, y as f64, z as f64))) == iron)));
        assert!(laid || s.world.rigid.list.iter().any(|b| b.cells.contains(&iron)), "{speed} m/s: the rock goes on as a body ({bodies} before)");
        if pit {
            assert!(said.iter().any(|t| t.contains("crushed a pit")), "{said:?}");
            assert!(was != iron && [AIR, iron].contains(&s.world.block(hit)), "the cell it met crushed, the rock lodged there or near");
        } else {
            assert!(said.iter().any(|t| t.contains("met the ground whole")), "{said:?}");
            assert_eq!(s.world.block(hit), was, "the ground untouched");
        }
    }
}

/// ADR 0345 review: a rock met in the cell it is already in (a slow one dropped from under half a cell, a corner
/// its path's 5 cm steps clipped) is made a body in the open cell over it, not in the ground.
#[test]
fn a_rock_met_inside_its_cell_is_made_over_it() {
    let (mut s, _links) = server_with(1);
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let (hit, _) = engine::edit::aim(&s.world, pole + up * 20.0, -up, 100.0).expect("ground");
    let m = engine::impact::Meteoroid { p: s.world.block_centre(hit), v: -up * 3.0, size: 1.0 };
    let before = s.world.rigid.list.len();
    let mut changed = Vec::new();
    s.meteor_contact(hit, hit, m, None, None, &mut changed);
    let b = s.world.rigid.list.last().filter(|_| s.world.rigid.list.len() > before).expect("the rock a body");
    assert!(!BLOCKS.solid(s.world.block(s.world.block_at(b.pos))), "made in the ground at {:?}", s.world.block_at(b.pos));
}

/// ADR 0338: a crater too wide to dig in a tick is dug on a worker while its meteorite comes in, and forms over
/// ticks, `FORM_EDITS` a tick, the bowl first: every edit of its dig is in the world when it is told.
#[test]
fn a_wide_crater_is_dug_on_a_worker_and_forms_over_ticks() {
    let (tx, rx) = channel();
    let mut s = Server::new(2048, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let (pole, _) = on_land(&s);
    c.send(ToServer::hello("a".into()));
    c.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    c.send(ToServer::Chat("/playmode creative".into()));
    c.send(ToServer::Chat("/meteor ahead 6 1400 60".into()));
    s.tick();
    assert_eq!((s.digs.len(), s.meteors.len()), (1, 1), "dug on a worker: {:?}", drain(&c));
    while !s.meteors.is_empty() {
        s.tick();
    }
    assert_eq!((s.digs.len(), s.forming.len()), (0, 1), "struck and forming");
    let f = &s.forming[0];
    let (all, ticks) = (f.c.edits.clone(), f.c.edits.len().div_ceil(crate::commands::FORM_EDITS));
    assert!(ticks >= 3 && f.next == crate::commands::FORM_EDITS, "{} edits, {} in", all.len(), f.next);
    for _ in 1..ticks {
        assert_eq!(s.forming.len(), 1);
        s.tick();
    }
    assert!(s.forming.is_empty(), "formed in {ticks} ticks");
    let mut last = FxMap::default();
    for &(b, m) in &all {
        last.insert(b, m);
    }
    let off = last.iter().filter(|(b, m)| s.world.block(**b) != **m).count();
    assert!(off * 1000 < all.len(), "{off} of {} cells not as dug", all.len());
    let said: Vec<String> = drain(&c).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert!(said.iter().any(|t| t.starts_with("meteorite struck")), "{said:?}");
}

/// bugs/2026-11-29_15-27-54 ("I cannot even see it arrive on the moon"): a meteorite's fireball and its impact are
/// seen from afar, as an eruption's plume is: a watcher who moved 400 m off to see it pass is told both.
#[test]
fn a_meteorite_is_seen_coming_from_afar() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/meteor ahead".into()));
    let up = phys::up(&s.world, pole);
    let side = up.cross(DVec3::X).normalize();
    links[0].send(ToServer::Move { pos: (pole + side * 400.0 + up * 60.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    for _ in 0..(crate::commands::METEOR_S * TICK_HZ) as usize + 30 {
        s.tick();
    }
    let events: Vec<Event> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v) } else { None }).flatten().collect();
    assert!(events.iter().any(|e| matches!(e, Event::Meteoroid { .. })), "the fireball not told 400 m off");
    assert!(events.iter().any(|e| matches!(e, Event::Impact { .. })), "the impact not told 400 m off");
}

/// bugs/2026-11-30_18-28-02: a player holding the down key on the ground is sent to the others as crouching
/// (`Mover::CROUCH`), so their figure sneaks; let go, it stands.
#[test]
fn a_crouch_is_sent_to_the_others() {
    let (mut s, links) = server_with(2);
    let (pole, _) = on_land(&s);
    for l in &links {
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    let crouched = |s: &mut Server, down: bool| {
        for _ in 0..4 {
            s.clients[1].last.down = down;
            s.clients[1].phys.on_ground = true;
            s.tick();
        }
        let other = s.clients[1].player.id;
        drain(&links[0]).iter().rev().find_map(|m| match m {
            ToClient::Near(v) => v.iter().find(|n| n.id == other).map(|n| n.state & engine::net::Mover::CROUCH != 0),
            _ => None,
        })
    };
    crouched(&mut s, false);
    assert_eq!(crouched(&mut s, true), Some(true), "crouching");
    assert_eq!(crouched(&mut s, false), Some(false), "standing");
}

/// The dev telescope (bugs/2026-11-29_15-30-09): a creative player's watch point makes what is near it near the
/// player too: another player standing there, 500 m off, is sent as a mover; in survival the point counts for nothing.
#[test]
fn a_watch_point_sends_what_is_near_it() {
    let (mut s, links) = server_with(2);
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let far = pole + up.cross(DVec3::X).normalize() * 500.0;
    for (k, l) in links.iter().enumerate() {
        l.send(ToServer::hello(format!("p{k}")));
    }
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[1].send(ToServer::Chat("/playmode creative".into()));
    links[1].send(ToServer::Move { pos: far.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let sees = |s: &mut Server| {
        for _ in 0..5 {
            s.tick();
        }
        let other = s.clients[1].player.id;
        drain(&links[1]);
        drain(&links[0]).iter().any(|m| matches!(m, ToClient::Near(v) if v.iter().any(|n| n.id == other)))
    };
    sees(&mut s); // (the first ticks: both still at the spawn until their moves are taken)
    assert!(!sees(&mut s), "500 m off, nothing is sent");
    links[0].send(ToServer::Watch(Some(far.to_array())));
    assert!(sees(&mut s), "watched, the player there is sent");
    links[0].send(ToServer::Chat("/playmode survival".into()));
    assert!(!sees(&mut s), "in survival the watch point counts for nothing");
}

/// Stored fluid past WATER_RANGE is seen from afar (far water): a player who rose 1 km over the lava they poured
/// is sent its coarse copy, 4 x 4 columns a cell at the lava's surface, and the whole tile is taken back; back
/// down, the whole tile comes again.
#[test]
fn far_lava_is_sent_as_a_coarse_copy_and_the_whole_tile_comes_back_near() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) > sea + 3.0)
        .expect("the planet has land");
    // a pit 6 x 6 and one deep: it holds a whole cell of 4 x 4 columns wherever it lies
    let top = s.world.air_over_ground(0, d);
    for (di, dj) in (-3..=2).flat_map(|i| (-3..=2).map(move |j| (i, j))) {
        let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -1), ..top };
        s.world.set_block(c, 0);
        s.world.regap(c);
    }
    let at = Block { pos: top.pos + glam::IVec3::new(0, 0, -1), ..top };
    let lava = engine::fluids::FLUIDS.kind("lava").unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat("/fluid lava".into()));
    for seq in 1..=18 {
        l.send(ToServer::Bucket { seq, at, fill: false });
    }
    for _ in 0..3000 {
        s.tick();
        drain(l);
        if s.world.water.awake() == 0 {
            break;
        }
    }
    s.tick();
    drain(l);
    let lit: Vec<Col> = s.world.water.all().iter().map(|w| w.0.tile()).collect();
    assert!(!lit.is_empty() && lit.iter().all(|t| s.water_seen(0).contains(t)), "the client holds the lava's tiles");
    let near = s.clients[0].player.pos;
    let up = DVec3::from_array(near).normalize();
    l.send(ToServer::Move { pos: (DVec3::from_array(near) + up * 1000.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let mut far: Vec<(Col, Vec<(u8, f32, u8)>)> = Vec::new();
    for _ in 0..=2 * FAR_TICKS {
        s.tick();
        far.extend(drain(l).into_iter().filter_map(|m| if let ToClient::FarWater(v) = m { Some(v) } else { None }).flatten());
    }
    let cells: Vec<(u8, f32, u8)> = far.iter().filter(|f| lit.contains(&f.0)).flat_map(|f| f.1.clone()).collect();
    assert!(!cells.is_empty(), "the far copy holds the lava: {far:?}");
    let z = at.pos.z as f32;
    assert!(cells.iter().all(|c| c.2 == lava && c.1 > z && c.1 < z + 1.0), "at the lava's surface, in the pit's layer {z}: {cells:?}");
    assert!(lit.iter().all(|t| !s.water_seen(0).contains(t)), "the whole tiles are taken back");
    l.send(ToServer::Move { pos: near, fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    for _ in 0..5 {
        s.tick();
        drain(l);
    }
    assert!(lit.iter().all(|t| s.water_seen(0).contains(t)), "near again, the whole tiles come back");
}

/// Far water's cost (`cargo test --profile play -p server far_water_cost -- --ignored --nocapture`): one `send_far`
/// round to a client 1 km over 1,536 far tiles of a flood (every tile of the small planet, a third of their columns wet) (first round: every copy built; then: nothing new), and
/// the bytes.
#[test]
#[ignore]
fn far_water_cost() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: (pole * 10.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    let g_cols: Vec<Col> = (0..1536i32).flat_map(|k| { let t = Col::new(0, (k % 6) as u8, (k / 6) % 16, (k / 96) % 16); (0..TILE * TILE).step_by(3).map(move |m| Col::new(0, t.face(), t.i() * TILE + m % TILE, t.j() * TILE + m / TILE)) }).collect();
    for &c in &g_cols {
        let floor = engine::liquid::Ground::gaps(&s.world.ground(), c).last().unwrap().0;
        s.world.water.set_column(&(c, vec![(floor, engine::liquid::OPEN, U / 2)]));
    }
    s.water_changed(&g_cols);
    for round in 0..4 {
        let t = std::time::Instant::now();
        s.send_far();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let bytes: usize = drain(l).iter().map(|m| postcard::to_allocvec(m).unwrap().len()).sum();
        let (t, mut ticks, mut most) = (std::time::Instant::now(), 0, 0.0f64);
        while !s.far_queue.is_empty() {
            let b = std::time::Instant::now();
            s.build_far();
            (ticks, most) = (ticks + 1, most.max(b.elapsed().as_secs_f64() * 1e3));
        }
        eprintln!("round {round}: send {ms:.2} ms, {bytes} bytes; then {ticks} ticks' build_far, the longest {most:.2} ms, {:.1} ms in all", t.elapsed().as_secs_f64() * 1e3);
    }
}

/// ADR 0257: lava poured into a pit beside a player warms the air over it, the near gas's plume, and the player is
/// sent that warm air once a second: what its felt temperature and look-at panel read there.
#[test]
fn lava_beside_a_player_warms_the_air_it_feels() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let top = |x: i32, y: i32| b.first_air(b.col_height(f, x, y));
    let pit: Vec<(i32, i32)> = (0..3).flat_map(|di| (0..3).map(move |dj| (i + 3 + di, j + dj))).collect();
    for &(x, y) in &pit {
        for z in 1..=2 {
            s.world.set_block(Block { body: 0, face: f, pos: glam::IVec3::new(x, y, top(x, y) - z) }, AIR);
        }
    }
    for &(x, y) in &pit {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        assert!(water.pour_kind(&g, engine::liquid::Col::new(0, f, x, y), top(x, y) - 2, U, lava));
    }
    l.send(ToServer::hello("ape".into()));
    let stand = s.world.block_centre(Block { body: 0, face: f, pos: glam::IVec3::new(i, j, top(i, j)) });
    l.send(ToServer::Move { pos: stand.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    for _ in 0..(10 * TICK_HZ as usize) {
        s.tick();
    }
    let warm: Vec<(Block, f32)> = drain(l).into_iter().filter_map(|m| if let ToClient::WarmAir(v) = m { Some(v) } else { None }).next_back().expect("warm air sent");
    let (x, y) = pit[4];
    let over = warm.iter().filter(|(c, _)| (c.pos.x, c.pos.y) == (x, y)).map(|&(c, t)| (c.pos.z - top(x, y), t)).max_by(|a, b| a.1.total_cmp(&b.1));
    eprintln!("{} warm cells sent, {} in the store; the hottest over the pit's middle: {over:?}", warm.len(), s.gas.len());
    let (dz, t) = over.expect("air over the lava warmer");
    assert!(t > 40.0 && dz >= -1, "the air over the lava is hot: {t} C, {dz} layers over the ground");
    // a client's world given it reads it as the air there
    let (cell, t) = *warm.iter().find(|(c, _)| (c.pos.x, c.pos.y) == (x, y)).unwrap();
    s.world.warm_air = warm.into_iter().collect();
    assert_eq!(s.world.block_temp(cell, None), t as f64, "the look-at panel's air");
}

/// Lane C: matter is kept. What the items weigh with what fires, wear, knapping and eating took from them
/// (`Server::matter`) is the same after a melt and its fuel burnt, a cast, a grid's craft, knapping and a meal.
#[test]
fn melting_casting_crafting_and_eating_keep_the_matter() {
    use engine::furnace::{FUEL, IN, MOULD, OUT};
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "malachite rubble", 1, IN as u16);
    feed(&mut s, l, 0, at, "oak log", 2, FUEL as u16);
    feed(&mut s, l, 0, at, "knife blade mould", 1, MOULD as u16);
    light(&mut s, l, 0, at, true);
    let kept = |s: &Server, m: f64, why: &str| assert!((s.matter() - m).abs() < 1e-6 * m, "{why}: {} kg, was {m} kg ({:?})", s.matter(), s.matter_out);
    let m = s.matter();
    wait(&mut s, 28.0);
    assert_eq!(furnace_of(&s, at).slots[OUT], Some(Stack::new(id("copper ingot"), 1)), "{:?}", furnace_of(&s, at));
    assert!(s.matter_out.get("fire").is_some_and(|x| *x > 0.0), "the rubble's slag and the log's ash left: {:?}", s.matter_out);
    kept(&s, m, "melted");
    // the ingot cast into a knife blade, the blade hafted on a stick at the grid
    l.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), OUT as u16), to: (Holder::Furnace(at), IN as u16), n: 1 });
    wait(&mut s, 30.0);
    kept(&s, m, "cast");
    l.send(ToServer::Chat("/give stick 1".into()));
    l.send(ToServer::Chat("/give flint 1".into()));
    l.send(ToServer::Chat("/give berries 1".into()));
    s.tick();
    let m = s.matter();
    let at_ape = |s: &Server, item: &str| (0..items::APE_SLOTS).find(|&a| s.clients[0].slots[a].is_some_and(|t| t.item == id(item))).unwrap();
    let (fl, st) = (at_ape(&s, "flint"), at_ape(&s, "stick"));
    shift(&mut s, l, fl, items::CRAFT_AT + 1, 1);
    shift(&mut s, l, st, items::CRAFT_AT + 4, 1);
    l.send(ToServer::Craft { recipe: "flint knife".into(), n: 1 });
    s.tick();
    assert!(s.clients[0].slots.iter().flatten().any(|t| t.item == id("flint knife")), "crafted");
    kept(&s, m, "crafted");
    let hand = s.clients[0].hand as usize;
    let b = at_ape(&s, "berries");
    s.clients[0].slots.swap(b, hand);
    s.clients[0].vitals.hunger = 1.0;
    l.send(ToServer::Eat);
    s.tick();
    assert!(s.matter_out.get("eaten").is_some_and(|x| *x > 0.0), "{:?}", s.matter_out);
    kept(&s, m, "eaten");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// The 256 planet of seed 5 as the newest generation bakes it (map version 24, its label true: land, rivers and pools
/// today's) but for its year's wind by the bands, as generation 22's was (ADR 0470 dropped that generation): under the
/// forces (ADR 0264) this small air is near calm, so the wind sea's tests stand on this.
fn banded(accept: Receiver<ServerLink>) -> Server {
    use std::sync::{Arc, LazyLock};
    static MAP: LazyLock<Arc<engine::bake::Map>> = LazyLock::new(|| Arc::new(engine::bake::Map::bake_with(5, 256, &engine::bake::land::Params { wind_forces: false, ..Default::default() })));
    let gen = engine::world::GENERATION;
    Server::with_world(World::with_grid_lazy(256, 128, 5, Some(MAP.clone()), Some(engine::bake::luna::get_at(5, 128, gen)), 0.0, gen, true), 5, accept)
}

/// The wind sea (ADR 0255): a baked world's open sea carries waves from the air's wind from the first second (the
/// field spun up to its rest state), the same on two servers of the same ticks, and a client is sent the cells
/// near it, quantised (Hs in 4 cm, the peak period in 0.1 s, the direction in 256ths of a turn). On `banded`'s map,
/// the wind by the bands: under the forces (ADR 0264) this small planet's air is near calm (1.1 m/s at
/// most), under the wind the viscosity takes faster than it gives (about 1.2 m/s), so no sea at all.
#[test]
fn the_wind_sea_is_sent_to_the_clients_near_it() {
    let (tx, rx) = channel();
    let mut s = banded(rx);
    let mut t = banded(channel().1);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    // past its rest state's laying, to a round's sending tick: the sea steps every WAVE_TICKS, so it stands as sent
    // (the rest state lands at its tick only if done: both wait for theirs, so both land at the same tick)
    let done = |x: &Server| x.seas.iter().flat_map(|q| &q.spin).all(|(j, ..)| j.is_finished());
    for _ in 0..=2 * FAR_TICKS + FAR_TICKS / 2 {
        while !done(&s) || !done(&t) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        s.tick();
        t.tick();
    }
    let w = s.seas.iter().find(|s| s.body == 0).and_then(|s| s.waves.as_ref()).expect("the planet has a sea and air");
    assert!(w.e.iter().any(|&e| e > 0.0), "the wind made a sea");
    assert_eq!((w.e.clone(), w.d.clone()), (t.seas[0].waves.as_ref().unwrap().e.clone(), t.seas[0].waves.as_ref().unwrap().d.clone()), "deterministic");
    let sent: Vec<(u32, [u8; 3])> = drain(&c).into_iter().filter_map(|m| if let ToClient::Waves { body: 0, cells, .. } = m { Some(cells) } else { None }).flatten().collect();
    // (this small planet's air makes a sea of a centimetre or two: under Hs's 4 cm step, but its period shows it)
    assert!(sent.iter().any(|c| c.1[1] > 0), "a client is sent the sea near it: {} cells", sent.len());
    // what the client last heard of each cell is the field now, to within the threshold it is sent past
    let told: std::collections::BTreeMap<u32, [u8; 3]> = sent.iter().copied().collect();
    for (id, q) in &told {
        let k = w.cells.iter().position(|c| c == id).expect("a sea cell");
        assert!(!engine::waves::Waves::moved(*q, w.sent(k)), "cell {id}: told {q:?}, now {:?}", w.sent(k));
    }
}

/// Lane C: a wooden chest holds `items::CHEST_SLOTS` stacks. Used, it opens and its player is told what it
/// holds; what goes in stays (the ledger exact), is kept by a save, and lies where it stood when it is broken.
#[test]
fn a_chest_keeps_its_stacks_through_a_save_and_spills_them_broken() {
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("chest"));
    let l = &links[0];
    let stick = ITEMS.named("stick").unwrap();
    drain(l);
    l.send(ToServer::Use(at));
    s.tick();
    let told = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Chest { at: b, slots } = m { (b == at).then_some(slots) } else { None }).next_back();
    assert_eq!(told(l), Some(vec![None; items::CHEST_SLOTS]), "opened empty, and told so");
    l.send(ToServer::Chat("/give stick 10".into()));
    s.tick();
    let a = (0..items::APE_SLOTS).find(|&a| s.clients[0].slots[a].is_some_and(|t| t.item == stick)).unwrap();
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, a as u16), to: (Holder::Chest(at), items::CHEST_SLOTS as u16), n: 10 });
    s.tick();
    assert!(s.clients[0].slots[a].is_some(), "no slot past its last");
    l.send(ToServer::Items { seq: 2, from: (Holder::Ape, a as u16), to: (Holder::Chest(at), 17), n: 10 });
    s.tick();
    let mut want = vec![None; items::CHEST_SLOTS];
    want[17] = Some(Stack::new(stick, 10));
    assert_eq!(told(l), Some(want.clone()), "the window told what went in");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.chests.get(&key(at)), Some(&want), "kept by a save");
    s.world.set_block(at, AIR);
    s.tick();
    // (laid where it stood, the pile falls to the floor, or the ape beside it takes it up)
    let lying = lying(&s).contains(&Some(Stack::new(stick, 10))) || items::count(&s.clients[0].slots, stick) == 10;
    assert!(s.chests.is_empty() && lying, "broken, it spills where it stood");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A player in space is in no body's frame (`INERTIAL`): the planet destroyer asked for there is refused in words, and
/// ice carried there is left alone, neither takes the server down.
#[test]
fn a_player_in_space_is_on_no_body_for_the_destroyer_and_its_ice() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat("/give ice 5".into()));
    s.tick();
    let w = &s.world;
    let (pc, mc) = (w.sky.planet(w.time).centre, w.sky.moon(w.time).centre);
    let (pos, f) = w.locate(pc + (pc - mc).normalize() * w.sky.moon_orbit);
    assert_eq!(f, engine::world::INERTIAL);
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    l.send(ToServer::Chat("/meteor destroyer".into()));
    s.tick();
    assert!(drain(l).iter().any(|m| matches!(m, ToClient::Chat(c) if c.contains("stand on a body"))));
    assert!(s.meteors.is_empty());
    // in survival the ice is looked at every AIR_EVERY ticks
    s.clients[0].creative = false;
    for _ in 0..2 * engine::net::AIR_EVERY {
        s.clients[0].phys.pos = pos;
        s.tick();
    }
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), engine::world::INERTIAL);
    assert_eq!(items::count(&s.clients[0].slots, BLOCKS.id("ice")), 5);
}

/// A move whose pitch is no number is dropped whole, as one whose place is: the pitch goes to every other client.
#[test]
fn a_move_with_a_pitch_that_is_no_number_is_dropped() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: f32::NAN });
    s.tick();
    assert!(s.clients[0].player.pitch.is_finite());
}

/// A chest whose stacks are over their size (a smaller `stack` in data/items.toml) is packed again at a load, once: its
/// things are not laid on the ground as a pile's too.
#[test]
fn a_chest_packed_again_at_a_load_is_not_laid_out_as_well() {
    let (mut s, _links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("chest"));
    let snow = BLOCKS.id("snow");
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[0] = Some(Stack::new(snow, 100));
    s.chests.insert(key(at), slots);
    let back = Server::from_save(s.snapshot(), channel().1);
    assert_eq!(items::count(&back.chests[&key(at)], snow), 100);
    let out: u32 = lying(&back).iter().flatten().filter(|t| t.item == snow).map(|t| t.n as u32).sum();
    assert_eq!(out, 0, "laid beside the chest too");
}

/// Lane C, roles (the developer's call): on a server that gives no one admin by default (a dedicated one), a
/// player not an operator plays survival and runs no world-changing command; the console's `op <name>` makes one,
/// kept beside the save (`<save>.ops`) and read again by the next server; `deop` takes it back and the player is in
/// survival again.
#[test]
fn only_an_operator_runs_the_creative_commands_and_the_ops_are_kept() {
    let (mut s, links) = server_with(1);
    let dir = std::env::temp_dir().join(format!("technoape-ops-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let save = dir.join("world.sav");
    s.autosave = Some((save.clone(), u64::MAX));
    s.admin_all = false;
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let said = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect::<Vec<_>>().join("\n");
    drain(l);
    l.send(ToServer::Chat("/playmode creative".into()));
    l.send(ToServer::Chat("/give stick 5".into()));
    s.tick();
    assert!(!s.clients[0].creative && items::count(&s.clients[0].slots, ITEMS.named("stick").unwrap()) == 0, "refused");
    assert!(said(l).contains("operator"), "and told why");
    // nor by the creative switch's own message (the review: it went round the commands)
    l.send(ToServer::Creative(true));
    s.tick();
    assert!(!s.clients[0].creative, "no creative by its message either");
    l.send(ToServer::Chat("/help".into()));
    s.tick();
    assert!(!said(l).contains("operator"), "help is anyone's");
    assert!(s.console("op ape").contains("ape"));
    l.send(ToServer::Chat("/playmode creative".into()));
    s.tick();
    assert!(s.clients[0].creative, "an operator may");
    assert_eq!(std::fs::read_to_string(dir.join("world.ops")).unwrap().trim(), "ape", "kept beside the save");
    let (mut t, _) = server_with(0);
    (t.autosave, t.admin_all) = (Some((save.clone(), u64::MAX)), false);
    t.read_ops();
    assert!(t.ops.contains("ape"), "read again");
    s.console("deop ape");
    s.tick();
    assert!(!s.clients[0].creative, "no longer an operator: survival");
    assert!(std::fs::read_to_string(dir.join("world.ops")).unwrap().trim().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Lane C, roles (the review): a recording of a server that gives no one admin by default replays its refusals and
/// its console's `op` at the tick it came, so the replay holds what the server held.
#[test]
fn a_recording_replays_its_roles() {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    s.admin_all = false;
    let rec = std::env::temp_dir().join(format!("technoape-roles-{}.rec", std::process::id()));
    s.record(&rec).unwrap();
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello("ape".into()));
    c.send(ToServer::Chat("/give stone 3".into()));
    for _ in 0..10 {
        s.tick();
    }
    s.console("op ape");
    c.send(ToServer::Chat("/give stone 2".into()));
    for _ in 0..50 {
        s.tick();
        drain(&c);
    }
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    let stone = |s: &Server| items::count(&s.clients[0].slots, BLOCKS.id("stone"));
    assert_eq!(stone(&s), 2, "refused, then given as an operator");
    assert_eq!((r.diverged, stone(&r.server)), (None, 2), "replayed the same");
}

/// The near gas's lava found once a second (ADR 0257): a live crater's lake beside a player is its own square of
/// columns, the same surfaces as asking every column of the lake (the reference here), which for 50 players held
/// a tick 220 to 410 ms once a second (`run=sim`, 2026-11-28).
#[test]
fn lava_near_a_player_is_the_lakes_columns_within_reach() {
    let (tx, rx) = channel();
    let mut s = Server::baked(768, 256, 2, rx);
    let b = s.world.bodies[0].clone();
    let c = b.craters().iter().find(|c| c.lake.is_some()).expect("a live crater with a lake").clone();
    let (lake, (i, j)) = (c.lake.unwrap(), c.lake_cols[c.lake_cols.len() / 2]);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let stand = s.world.block_centre(Block { body: 0, face: c.face, pos: glam::IVec3::new(i, j, lake + 2) });
    s.clients[0].phys.pos = stand;
    let found: std::collections::BTreeSet<(i32, i32, i32)> = s.lava_near().iter().map(|(c, z, _)| (c.i(), c.j(), *z)).collect();
    let g = s.world.ground();
    let want: std::collections::BTreeSet<(i32, i32, i32)> = c
        .lake_cols
        .iter()
        .filter(|&&(i, j)| {
            let near = (s.world.block_centre(Block { body: 0, face: c.face, pos: glam::IVec3::new(i, j, lake) }) - stand).length() < 24.0;
            near && engine::liquid::Ground::gaps(&g, engine::liquid::Col::new(0, c.face, i, j)).iter().any(|&(f, top)| lake >= f && lake < top)
        })
        .map(|&(i, j)| (i, j, lake))
        .collect();
    assert!(want.len() > 100, "a lake round the player: {}", want.len());
    assert_eq!(found, want);
}

/// Fire's lava heat (`fire::by_lava`, once a second) asks the air only of cells that can catch: a scar's pool held its
/// second's tick 30-42 ms, every cell round 1,800 surfaces breathing seven cells' air (docs/perf-debt.md). What it gives
/// is the slow path's (every cell round the surfaces with air enough) that can catch, which is all `Fires::heat` lights.
#[test]
fn fires_lava_heat_asks_the_air_only_of_what_can_catch() {
    let (tx, rx) = channel();
    let mut s = Server::baked(768, 256, 2, rx);
    let c = s.world.bodies[0].craters().iter().find(|c| c.lake.is_some()).expect("a live crater with a lake").clone();
    let (lake, (i, j)) = (c.lake.unwrap(), c.lake_cols[c.lake_cols.len() / 2]);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    s.clients[0].phys.pos = s.world.block_centre(Block { body: 0, face: c.face, pos: glam::IVec3::new(i, j, lake + 2) });
    let sources = s.lava_near();
    // logs over the surfaces' edges, where lava's heat reaches them
    let log = BLOCKS.id("oak log");
    for &(col, z, _) in sources.iter().step_by(7) {
        let b = Block { body: col.body(), face: col.face(), pos: glam::IVec3::new(col.i(), col.j(), z) };
        if s.world.block(b) == AIR {
            s.world.set_block(b, log);
        }
    }
    let w = &s.world;
    let mut slow: Vec<Block> = sources
        .iter()
        .flat_map(|&(c, z, _)| {
            let over = Block { body: c.body(), face: c.face(), pos: glam::IVec3::new(c.i(), c.j(), z) };
            let lava = Block { pos: over.pos - glam::IVec3::Z, ..over };
            engine::fire::beside(w, lava).chain(engine::fire::beside(w, over).filter(move |b| b.pos.z == over.pos.z)).collect::<Vec<_>>()
        })
        .collect();
    slow.sort_by_key(|b| (b.body, b.face, b.pos.x, b.pos.y, b.pos.z));
    slow.dedup();
    let near = slow.len();
    slow.retain(|&b| crate::fire::breath(w, &s.gas, b) >= engine::fire::MIN_O2 && engine::fire::catches(w.block(b)) > 0.0);
    let fast = crate::fire::by_lava(w, &s.gas, &sources);
    eprintln!("{} surfaces, {near} cells round them, {} can catch", sources.len(), fast.len());
    assert!(!slow.is_empty(), "logs by the lava");
    assert_eq!(fast, slow);
}

/// The height tiles round a player are built for the server's physics (`warm_tiles`): from a built tile a step's
/// column look-ups are look-ups, not the bake worked out again (a walking step 13.3 against 4.4 us).
#[test]
fn the_tiles_round_a_player_are_built() {
    let (tx, rx) = channel();
    let mut s = Server::baked(768, 256, 2, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let (bi, face, g) = s.world.grid_at(s.clients[0].phys.pos);
    let (x, y) = ((g.x.floor() as i32).div_euclid(engine::world::CS), (g.y.floor() as i32).div_euclid(engine::world::CS));
    let built = |s: &Server| s.world.bodies[bi].tile_if_built(face as u8, 0, x, y).is_some();
    for _ in 0..200 {
        if built(&s) {
            break;
        }
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(built(&s), "the tile under the player");
}

/// A bed (the developer, 2026-11-28): lying on it, `/sleep <hours>` moves the clock on that many hours once more than
/// half the players say yes, as a time warp over `SLEEP_S` (so the world goes on through the night); one player alone
/// sleeps at once; off a bed, or a second yes, does nothing.
#[test]
fn a_bed_sleeps_the_hours_more_than_half_the_players_vote_for() {
    let (mut s, links) = server_with(3);
    s.admin_all = false;
    let (pole, under) = on_land(&s);
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let bed = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    for (di, dj, dl) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (1..=3).map(move |l| (i, j, l)))) {
        s.world.set_block(Block { pos: bed.pos + glam::IVec3::new(di, dj, dl), ..bed }, AIR);
    }
    s.world.set_block(bed, BLOCKS.id("bed"));
    let said = |l: &Link<ToServer, ToClient>, what: &str| drain(l).iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains(what)));
    links[1].send(ToServer::Chat("/sleep 8".into()));
    s.tick();
    assert!(said(&links[1], "lie on a bed"), "off a bed");
    links[0].send(ToServer::Use(bed));
    s.tick();
    assert!(s.clients[0].seat.is_some() && s.clients[0].marks.home == Some(bed), "lying on it, and it wakes there");
    let t0 = s.world.time;
    links[0].send(ToServer::Chat("/sleep 8".into()));
    s.tick();
    assert!(said(&links[2], "/sleep yes"), "the others are asked");
    assert!(s.world.time - t0 < 1.0, "one yes of three is not more than half");
    links[0].send(ToServer::Chat("/sleep yes".into()));
    s.tick();
    assert!(s.world.time - t0 < 1.0, "a second yes from the same player counts once");
    links[1].send(ToServer::Chat("/sleep yes".into()));
    s.tick();
    // (a sleep is a time warp, not a jump of the clock: the crops, the snow and the air go on through it)
    let hours = 8.0 / 24.0 * sky::DAY;
    assert!(s.warp > 1 && s.world.time - t0 < hours, "two of three: the hours pass warped ({}x), not at once", s.warp);
    wait(&mut s, commands::SLEEP_S as f32 + 1.0);
    let slept = s.world.time - t0;
    // (landed on the hour, then the wait's last real second or so at 1x)
    assert!((0.0..2.0).contains(&(slept - hours)) && s.warp == 1, "eight hours on, the warp back: {slept} s, {}x", s.warp);
    assert!(said(&links[2], "slept 8 hours"));
    links[2].send(ToServer::Chat("/sleep yes".into()));
    s.tick();
    assert!(said(&links[2], "no sleep to vote on"), "the vote is over");
    // (the review) a /timewarp in a sleep ends it, the warp asked stays; a /time set ends it, the warp before back
    s.admin_all = true;
    for (say, warp) in [("/timewarp 3", 3), ("/time set 10", 3)] {
        links[0].send(ToServer::Chat("/sleep 8".into()));
        s.tick();
        links[1].send(ToServer::Chat("/sleep yes".into()));
        s.tick();
        assert!(s.warp > 3, "sleeping");
        links[0].send(ToServer::Chat(say.into()));
        s.tick();
        wait(&mut s, commands::SLEEP_S as f32 + 1.0);
        assert_eq!(s.warp, warp, "{say} woke the sleep");
    }
    (s.warp, s.admin_all) = (1, false);
    // (bugs/2026-11-30_18-47-46) waking, off the bed before the hours are up, ends the warp at once
    links[0].send(ToServer::Chat("/sleep 8".into()));
    s.tick();
    links[1].send(ToServer::Chat("/sleep yes".into()));
    s.tick();
    assert!(s.warp > 1, "sleeping");
    let t2 = s.world.time;
    s.clients[0].seat = None;
    s.tick();
    assert!(s.warp == 1 && s.sleeping.is_none() && s.world.time - t2 < hours / 2.0, "woke: {}x", s.warp);
    links[0].send(ToServer::Use(bed));
    s.tick();
    // (a sleep asked, then the asker off the bed: a yes after it sleeps nothing)
    links[0].send(ToServer::Chat("/sleep 8".into()));
    s.tick();
    s.clients[0].seat = None;
    let t1 = s.world.time;
    links[1].send(ToServer::Chat("/sleep yes".into()));
    s.tick();
    assert!(said(&links[1], "no sleep to vote on") && s.world.time - t1 < 1.0, "the asker left the bed");
}

/// A server that never waits for its air (`air_ready`, the running loops') lands each job on the first tick it is
/// back by and records it (`Ev::Air`); its replay lands each on the same tick and comes to the same hash and weather.
#[test]
fn a_late_air_job_is_recorded_and_replays_to_the_same_hash() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    s.air_ready = true;
    let rec = std::env::temp_dir().join(format!("technoape-test-{}-air.rec", std::process::id()));
    s.record(&rec).unwrap();
    let (_c, sv) = local();
    tx.send(sv).unwrap();
    assert!(s.weather.is_some(), "a baked planet keeps a climate");
    // (ticks run faster than real time: past 30 s of them, they wait a little for the air's thread, which a
    // busy PC may hold back)
    let lands = loop {
        s.tick();
        if s.tick > 30 * TICK_HZ as u64 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        if s.tick.is_multiple_of(100) {
            let lands: Vec<u64> = crate::read_recording(&rec).unwrap().iter().filter_map(|e| if let Ev::Air { tick } = e { Some(*tick) } else { None }).collect();
            if lands.len() >= 2 || s.tick > 300 * TICK_HZ as u64 {
                break lands;
            }
        }
    };
    assert!(lands.len() >= 2, "jobs landed at {lands:?}");
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert!(r.checks > 0);
    assert_eq!(r.diverged, None);
    assert_eq!((r.server.hash(), r.server.weather.as_ref().map(|w| w.view().hash)), (s.hash(), s.weather.as_ref().map(|w| w.view().hash)));
    // saved with a late job back (the review: it landed at a loaded server's tick 0, recorded before the
    // recording's head), its recording replays too
    // (the test planet's job is too quick to be late by itself: the save's is made due at once)
    let mut snap = loop {
        s.tick();
        if s.weather.as_ref().unwrap().busy() {
            let snap = s.snapshot();
            if snap.rain.1.is_some() {
                break snap;
            }
        }
        assert!(s.tick < 200 * TICK_HZ as u64, "no job back at a save");
    };
    snap.rain.1.as_mut().unwrap().0 = 0;
    let mut b = Server::from_save(Save::from_bytes(&snap.to_bytes()).unwrap(), channel().1);
    b.air_ready = true;
    b.record(&rec).unwrap();
    for _ in 0..15 * TICK_HZ as u64 {
        b.tick();
    }
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert_eq!((r.diverged, r.server.hash()), (None, b.hash()));
}

/// The developer, 2026-11-30: one need, hunger. Fed and still, a player at the bottom of what was thirst loses
/// nothing and heals ("/thirst" is no command any more).
#[test]
fn no_one_is_harmed_by_thirst() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/thirst 0".into()));
    l.send(ToServer::Chat("/hurt 3".into()));
    s.tick();
    let hurt = s.clients[0].vitals.health;
    for _ in 0..(30.0 * TICK_HZ) as usize {
        s.tick();
    }
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].vitals.health >= hurt, "{:?}", s.clients[0].vitals);
}

/// The developer, 2026-11-30: the water pouch and the pot still are deleted ("just keep buckets"). A save whose
/// slots, piles or chests hold one loads with that slot empty, its other stacks kept, the water a full one held booked
/// as removed.
#[test]
fn a_save_holding_a_deleted_item_loads_it_as_an_empty_slot() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let mut save = s.snapshot();
    let gone = engine::items::ITEM_BASE + 3000;
    save.held.items.push((gone, "water pouch".into()));
    let flint = ITEMS.named("flint").unwrap();
    save.players[0].slots[0] = Some(Stack::new(gone, 1));
    save.players[0].slots[1] = Some(Stack::new(flint, 2));
    // a chest holding a full pouch: emptied, and the water it held booked as removed so the ledger stays exact
    let full = gone + 1;
    save.held.items.push((full, "full water pouch".into()));
    let mut chest = vec![None; engine::items::CHEST_SLOTS];
    chest[4] = Some(Stack { payload: 16, ..Stack::new(full, 1) });
    let at = s.world.block_at(s.world.bodies[0].spawn_point());
    save.held.piles.push((at, chest));
    let back = Save::from_bytes(&save.to_bytes()).expect("the save loads");
    assert_eq!((back.players[0].slots[0], back.players[0].slots[1].map(|s| (s.item, s.n))), (None, Some((flint, 2))));
    assert!(back.held.piles.iter().find(|p| p.0 == at).unwrap().1.iter().all(|s| s.is_none()), "the chest's pouch is gone");
    assert_eq!(back.removed, save.removed + 16, "the pouch's water is booked as removed");
}

/// ADR 0418: the copper pipe was an item and is a block now. A save whose slots hold copper pipe items loads them as
/// the block.
#[test]
fn a_save_holding_an_item_that_became_a_block_loads_it_as_the_block() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let mut save = s.snapshot();
    let was = engine::items::ITEM_BASE + 3000;
    save.held.items.push((was, "copper pipe".into()));
    save.players[0].slots[0] = Some(Stack::new(was, 5));
    let back = Save::from_bytes(&save.to_bytes()).expect("the save loads");
    assert_eq!(back.players[0].slots[0].map(|s| (s.item, s.n)), Some((BLOCKS.id("copper pipe"), 5)));
}

/// What a player has charted on the map (bugs/2026-11-30_20-01-19: a survival player's map was blank again after a
/// rejoin on a remote server): kept by name beside the save (`<save>.charts`) and sent back when it joins again.
#[test]
fn a_players_charts_are_kept_beside_the_save_and_sent_on_join() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Charts(vec![1, 2, 3]));
    s.tick();
    s.tick();
    let dir = std::env::temp_dir().join(format!("technoape-charts-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("w.sav");
    s.autosave = Some((path.clone(), u64::MAX));
    s.save_now();
    let (tx, rx) = channel();
    let mut back = Server::from_save(Save::read(&path).unwrap(), rx);
    back.read_herds(&path);
    for ext in ["sav", "cuts", "herds", "charts", "atmos"] {
        let _ = std::fs::remove_file(path.with_extension(ext));
    }
    let (a, b) = (local(), local());
    tx.send(a.1).unwrap();
    tx.send(b.1).unwrap();
    a.0.send(ToServer::hello("a".into()));
    b.0.send(ToServer::hello("b".into()));
    back.tick();
    back.tick();
    assert!(drain(&a.0).contains(&ToClient::Charts(vec![1, 2, 3])), "its own charts back");
    assert!(!drain(&b.0).iter().any(|m| matches!(m, ToClient::Charts(_))), "another name has none");
}

/// The water on a block in the sea in bugs/2026-11-30_18-37-16's save (and 18-32-47's): what the columns there hold, and
/// whether it runs off. `cargo test -p server --profile play --lib probe_bug_water -- --ignored --nocapture` with the
/// map in saves/bakes.
#[test]
#[ignore]
fn probe_bug_water() {
    let dir = std::env::var("BUG").unwrap_or("../../bugs/2026-11-30_18-37-16".into());
    let (f, i, j) = (4u8, 6826, 11779);
    let (f, i, j) = (std::env::var("F").map_or(f, |v| v.parse().unwrap()), std::env::var("I").map_or(i, |v| v.parse().unwrap()), std::env::var("J").map_or(j, |v| v.parse().unwrap()));
    let bytes = std::fs::read(format!("{dir}/world.sav")).unwrap();
    let mut s = Server::from_save(Save::from_bytes(&bytes).unwrap(), channel().1);
    let show = |s: &Server, t: &str| {
        for dj in -2..=2 {
            for di in -2..=2 {
                let c = engine::liquid::Col::new(0, f, i + di, j + dj);
                if let Some(ns) = s.world.water.column(c) {
                    let v: Vec<_> = ns.filter(|n| n.water > 0).map(|n| (n.floor, n.ceil, n.water, n.kind)).collect();
                    if !v.is_empty() {
                        println!("{t} ({di},{dj}): {v:?}");
                    }
                }
            }
        }
    };
    show(&s, "load");
    if let Ok(r) = std::env::var("SCAN") {
        // thin water standing over a lower neighbour, within r columns, now and after 10 s of ticks
        let r: i32 = r.parse().unwrap();
        let scan = |s: &Server, t: &str| {
            let mut n = 0;
            for dj in -r..=r {
                for di in -r..=r {
                    let c = engine::liquid::Col::new(0, f, i + di, j + dj);
                    let Some(ns) = s.world.water.column(c) else { continue };
                    for x in ns.filter(|x| x.water > 0 && x.water < 2 * engine::liquid::MIN) {
                        let low = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(a, b)| s.world.water.column(engine::liquid::Col::new(0, f, i + di + a, j + dj + b)).is_some_and(|mut m| m.any(|y| y.floor < x.floor && y.surface() < x.floor as i64 * U)));
                        if low {
                            n += 1;
                            if n <= 12 {
                                println!("{t} film ({di},{dj}) floor {} water {}", x.floor, x.water);
                            }
                        }
                    }
                }
            }
            println!("{t}: {n} films over an edge");
        };
        scan(&s, "load");
        for _ in 0..200 {
            s.tick();
        }
        scan(&s, "10 s");
        return;
    }
    for _ in 0..200 {
        s.tick();
    }
    show(&s, "10 s");
    // dug out, the sea settled, and set back block by block as a player places them (WAIT ticks apart)
    let wait: usize = std::env::var("WAIT").map_or(4, |v| v.parse().unwrap());
    let b = |z: i32| Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
    let (m6, m7) = (s.world.block(b(3006)), s.world.block(b(3007)));
    println!("pillar blocks {m6} {m7}");
    for z in [3007, 3006] {
        s.world.set_block(b(z), 0);
        s.world.regap(b(z));
    }
    for _ in 0..400 {
        s.tick();
    }
    show(&s, "dug");
    for (z, m) in [(3006, m6), (3007, m7)] {
        s.world.set_block(b(z), m);
        s.world.regap(b(z));
        for _ in 0..wait {
            s.tick();
        }
    }
    show(&s, "placed");
    for _ in 0..200 {
        s.tick();
    }
    show(&s, "placed 10 s");
}

/// ADR 0337: gas let out beside a player is sent to it once a second, each cell's excess over the air at rest: what
/// the 3D gas overlay draws.
#[test]
fn gas_beside_a_player_is_sent_for_the_overlay() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let top = b.first_air(b.col_height(f, i + 2, j));
    l.send(ToServer::hello("ape".into()));
    let stand = s.world.block_centre(Block { body: 0, face: f, pos: glam::IVec3::new(i, j, b.first_air(b.col_height(f, i, j))) });
    l.send(ToServer::Move { pos: stand.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let at = Block { body: 0, face: f, pos: glam::IVec3::new(i + 2, j, top) };
    s.gas_due.push((at, engine::gas::CO2, 2.0, 300.0));
    for _ in 0..(2 * TICK_HZ as usize) {
        s.tick();
    }
    let sent = drain(l).into_iter().filter_map(|m| if let ToClient::Gas(v) = m { Some(v) } else { None }).next_back().expect("the gas sent");
    let co2: f32 = sent.iter().map(|c| c.1[engine::gas::CO2]).sum();
    eprintln!("{} cells in the store, {} sent, {co2} kg of CO2 in them", s.gas.len(), sent.len());
    assert!(co2 > 0.5 && sent.iter().all(|c| engine::gas::seen(&c.1, c.2).is_some()), "the CO2 beside the player: {co2} kg in {} cells", sent.len());
    assert!(sent.len() < 2000, "not the release's pressure wave: {} cells", sent.len());
}

/// bugs/2026-12-09_19-36-03: steam from lava meeting the sea far from every player made gas cells all over the
/// planet each tick, and the store's step grew to seconds a tick (the dev laser barely dug, the camera jittered).
/// Gas let out farther than `gas::KEEP` from every player is given to the air at rest: no cell is made.
#[test]
fn gas_let_out_far_from_every_player_makes_no_cell() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    l.send(ToServer::hello("ape".into()));
    let stand = s.world.block_centre(Block { body: 0, face: f, pos: glam::IVec3::new(i, j, b.first_air(b.col_height(f, i, j))) });
    l.send(ToServer::Move { pos: stand.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let far = Block { body: 0, face: f, pos: glam::IVec3::new(i + 60, j, b.first_air(b.col_height(f, i + 60, j))) };
    s.gas_due.push((far, engine::gas::CO2, 2.0, 300.0));
    s.tick();
    assert_eq!(s.gas.len(), 0, "a cell made {} m from the player", s.world.block_centre(far).distance(stand));
}

/// ADR 0341 review: a loose stack over a body whose ground is not in yet (Mars before anyone goes) is held where it
/// is, not let fall through the missing ground; and a player walks through loose stacks.
#[test]
fn a_loose_stack_over_an_unloaded_body_waits_for_its_ground_and_never_bars_a_walk() {
    let (_tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    assert!(!s.world.loaded(2), "Mars is not in");
    let m = &s.world.bodies[2];
    let p = m.centre + DVec3::X * (m.radius + 2.0);
    let r0 = (p - m.centre).length();
    let id = s.let_go(p, DVec3::ZERO, vec![Stack::new(BLOCKS.id("dirt"), 3)], (0, 0), 0)[0];
    settle(&mut s, 3.0);
    let b = s.world.rigid.get(id).expect("still there");
    let r = (b.pos - s.world.bodies[2].centre).length();
    assert!((r - r0).abs() < 0.01, "held: {r} m from Mars's centre, was {r0}");
    assert!(!b.asleep, "held, not at rest: asleep it would hang there once the ground is in");
    assert!(!engine::phys::in_a_body(&s.world, b.pos - DVec3::X * 0.05), "walked through");
}

/// ADR 0396: a thrown block that comes down in water far from every player sinks unseen: no crater, no body, the water
/// not stored or woken (a lake 750 m off ran for the rest of the run, 2026-12-08); beside one it is there.
#[test]
fn ejecta_far_off_sink_without_waking_the_water() {
    for near in [false, true] {
        let (tx, rx) = channel();
        let mut s = Server::new(1536, 32, 1, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        s.tick();
        let b = &s.world.bodies[0];
        let (centre, sea) = (b.centre, b.layer_r(b.sea.unwrap()));
        let d = (0..4000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 2000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).min_by(|a, c| b.height(*a).total_cmp(&b.height(*c))).unwrap();
        let side = d.any_orthonormal_vector();
        let at = centre + (if near { (d * 1000.0 + side * 20.0).normalize() } else { -d }) * (sea + 1.0);
        l.send(ToServer::Creative(true));
        l.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        s.tick();
        let id = s.throw_body(&engine::impact::Thrown { block: BLOCKS.id("stone"), pos: centre + d * (sea + 30.0), v: -d * 100.0, w: DVec3::ZERO });
        s.flying.push((id, s.tick));
        let stored = s.world.water.stored();
        for _ in 0..400 {
            s.tick();
            if s.flying.is_empty() {
                break;
            }
        }
        assert!(s.flying.is_empty(), "it met the floor");
        let there = !s.world.rigid.list.is_empty() || !s.forming.is_empty() || s.world.water.stored() > stored;
        assert_eq!(there, near, "{} bodies, {} forming, {} columns stored", s.world.rigid.list.len(), s.forming.len(), s.world.water.stored() - stored);
    }
}

/// ADR 0396: a small meteorite called down on the sea is slowed by it and still arrives (the review: it ran out of the
/// time it was foreseen in, "it would miss the ground").
#[test]
fn a_small_meteorite_is_foreseen_through_the_sea() {
    let (tx, rx) = channel();
    let mut s = Server::new(1536, 32, 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let b = &s.world.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    let d = (0..4000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 2000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).min_by(|a, c| b.height(*a).total_cmp(&b.height(*c))).unwrap();
    let at = b.centre + d * (sea + 2.0);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: at.to_array(), fwd: d.any_orthonormal_vector().as_vec3().to_array(), pitch: 0.0 });
    s.tick();
    l.send(ToServer::Chat("/meteor ahead 0.3 300 10".into()));
    s.tick();
    assert_eq!(s.meteors.len(), 1, "{:?}", drain(&l).iter().filter(|m| matches!(m, ToClient::Chat(_))).collect::<Vec<_>>());
}

/// ADR 0350: ejecta faster than the rigid bodies' solver holds fly by gravity alone, as a meteoroid does, until they
/// meet the ground, where the contact rule makes them a body or a crater of their own matter (never the meteorite's
/// iron), which throws nothing (the review: craters bred craters).
#[test]
fn fast_ejecta_fly_by_gravity_and_meet_the_ground_as_their_own_matter() {
    let (mut s, _links) = server_with(1);
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let stone = BLOCKS.id("stone");
    let t = engine::impact::Thrown { block: stone, pos: pole + up * 5.0, v: up * 60.0, w: DVec3::new(1.0, 0.0, 0.0) };
    let id = s.throw_body(&t);
    s.flying.push((id, s.tick));
    // on the path by gravity alone a client draws (`impact::flight`), not the solver's
    let path = engine::impact::flight(&s.world, t.pos, t.v, engine::impact::block_size(), 1.0 / TICK_HZ, 20);
    for _ in 0..20 {
        s.tick();
    }
    let b = s.world.rigid.list.iter().find(|b| b.id == id).expect("still flying");
    assert!(b.pos.distance(path[20]) < 0.1, "a second up: {:.2} m off its path", b.pos.distance(path[20]));
    for _ in 0..2000 {
        s.tick();
        if s.flying.is_empty() {
            break;
        }
    }
    assert!(s.flying.is_empty() && s.world.rigid.list.iter().all(|b| b.id != id), "it met the ground");
    let iron = BLOCKS.id(engine::impact::IMPACTOR);
    // (on this small, weakly pulling planet a block at 60 m/s craters its dirt: its floor gets its stone)
    let body = s.world.rigid.list.iter().any(|b| b.cells.contains(&stone));
    let crater = s.forming.iter().any(|f| f.block == Some(stone) && f.c.edits.iter().all(|e| e.1 != iron) && f.c.thrown.is_empty());
    assert!(body || crater, "a body of its stone, or a crater of its own: {} forming", s.forming.len());
    assert!(s.world.rigid.list.iter().all(|b| !b.cells.contains(&iron)), "no meteorite's iron");
}

/// ADR 0351: a strike whose crater would pass the blocks' limit reshapes the land itself: a scar on the body's heights,
/// nothing dug, its bowl's ground thrown, every client told, and the scar kept by a save.
#[test]
fn a_strike_past_the_blocks_limit_reshapes_the_land() {
    let (tx, rx) = channel();
    let mut s = Server::new(2048, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    s.tick();
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let (hit, _) = engine::edit::aim(&s.world, pole + up * 50.0, -up, 200.0).expect("ground");
    let d = (s.world.block_centre(hit) - s.world.bodies[0].centre).normalize();
    let h0 = s.world.bodies[0].height(d);
    let m = engine::impact::Meteoroid { p: s.world.block_centre(hit) + up * 5.0, v: -up * 20_000.0, size: 40.0 };
    let g = s.world.gravity(pole).length();
    let full = engine::impact::crater_full(&m.strike(&s.world, hit).0, g, engine::impact::ground_strength(&s.world, hit));
    assert!(full > engine::impact::MAX_DIAMETER, "{full:.0} m");
    drain(&c);
    let mut changed = Vec::new();
    let lava0 = s.world.water.erupted;
    s.meteor_contact(hit, hit, m, None, None, &mut changed);
    assert_eq!(s.world.bodies[0].scars().len(), 1, "a scar");
    // its melt is its floor, a record too: no live lava (`world::Melt`)
    let melts = s.world.bodies[0].melts();
    assert!(melts.len() == 1 && melts[0].reach > 50.0 && melts[0].reach < full / 2.0, "{melts:?}");
    let floor = s.world.air_over_ground(0, d);
    assert!(BLOCKS.get(s.world.block(Block { pos: floor.pos - glam::IVec3::Z, ..floor })).unwrap().radiates > 0.0, "its floor glows");
    assert!(s.pouring.is_empty() && s.world.water.erupted == lava0);
    // (at 20 km/s its iron is vaporised: none laid in the floor)
    assert!(s.forming.is_empty() && changed.is_empty(), "nothing dug in blocks");
    let h1 = s.world.bodies[0].height(d);
    assert!(h1 < h0 - 50.0, "the middle lowered: {h0:.0} -> {h1:.0}");
    assert!(!s.flying.is_empty(), "its ground thrown, flying");
    assert!(drain(&c).iter().any(|m| matches!(m, ToClient::Scars(v) if v.len() == 1)), "told");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.bodies[0].scars(), s.world.bodies[0].scars(), "kept by a save");
}

/// Sea stored before a strike reshaped its bed loads as the sea there (`Liquids::level_reshaped`), the count held: it
/// stood over the raised bed as a mound, and ran out over the sea (the report's world, 2026-12-08).
#[test]
fn the_sea_over_a_scar_loads_level() {
    use engine::liquid::{Col, Ground, U};
    let mut s = Server::new(2048, 32, 1, channel().1);
    let b = s.world.bodies[0].clone();
    let c = {
        let g = s.world.ground();
        (0..6u8).flat_map(|f| (1..20).flat_map(move |i| (1..20).map(move |j| Col::new(0, f, i * 100, j * 100)))).find(|&c| {
            let (lo, hi) = g.generated(c);
            hi - lo > 12 * U && g.gaps(c).len() == 1
        }).expect("deep sea")
    };
    let cols: Vec<Col> = (-12..=12).flat_map(|x| (-12..=12).map(move |y| Col::new(0, c.face(), c.i() + x, c.j() + y))).collect();
    for &c in &cols {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        water.materialize(&engine::world::Solid::at(bodies, edits, sky, *time), c);
    }
    let stored = s.world.water.stored();
    s.world.add_scar(0, engine::world::Scar { dir: b.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5), radius: 8.0, depth: 5.0, rim: 2.0 });
    let was = s.world.water.counted();
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let (g, w) = (back.world.ground(), &back.world.water);
    let off: Vec<i64> = cols.iter().filter_map(|&c| Some(w.column(c)?.last()?.surface() - g.generated(c).1)).filter(|d| d.abs() > U / 64).collect();
    assert!(off.is_empty(), "{} columns off the sea's level: {off:?}", off.len());
    assert!(w.stored() < stored, "those over the moved bed are the sea's again: {} of {stored} stored", w.stored());
    assert_eq!(w.counted(), was);
}

/// A strike that reshapes the land buries what lies loose within its lethal reach (bugs/2026-12-03_14-40-19:
/// left there, 1,605 stacks woke in the new rock and over the new bowl, were thrown out at up to 486 m/s and held the
/// tick at half a second); stacks beyond it stay.
#[test]
fn a_scar_buries_the_loose_stacks_near_it() {
    let (tx, rx) = channel();
    let mut s = Server::new(2048, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    s.tick();
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let (hit, _) = engine::edit::aim(&s.world, pole + up * 50.0, -up, 200.0).expect("ground");
    let mid = s.world.block_centre(hit);
    let dirt = Stack::new(BLOCKS.id("dirt"), 4);
    let near = s.let_go(mid + up * 3.0, DVec3::ZERO, vec![dirt; 5], (0, 0), 0);
    let far_at = s.world.bodies[0].centre - (mid - s.world.bodies[0].centre);
    let far = s.let_go(far_at, DVec3::ZERO, vec![dirt; 2], (0, 0), 0);
    let m = engine::impact::Meteoroid { p: mid + up * 5.0, v: -up * 2_500.0, size: 60.0 };
    s.meteor_contact(hit, hit, m, None, None, &mut Vec::new());
    assert_eq!(s.world.bodies[0].scars().len(), 1, "a scar");
    assert!(near.iter().all(|id| s.world.rigid.get(*id).is_none()), "the stacks at its middle buried");
    assert!(far.iter().all(|id| s.world.rigid.get(*id).is_some()), "the stacks round the planet left");
}

/// A saved world's tick, part by part (bugs/2026-12-09_19-45-46, "insane lag" in a melted world): `LAG_SAVE=<save>`
/// (its bake read from the repository's root), its first saved player joined where it stood, `LAG_TICKS=` ticks (60).
/// Run: `cargo test --profile play -p server saved_worlds_tick -- --ignored --nocapture`.
#[test]
#[ignore]
fn a_saved_worlds_tick_parts() {
    let (tx, rx) = channel();
    let p = std::env::var("LAG_SAVE").expect("LAG_SAVE");
    let n: usize = std::env::var("LAG_TICKS").ok().and_then(|v| v.parse().ok()).unwrap_or(60).max(1);
    std::env::set_current_dir("../..").unwrap();
    let save = Save::read(std::path::Path::new(&p)).unwrap();
    let name = save.players.first().map_or("a".to_string(), |p| p.name.clone());
    let mut s = Server::from_save(save, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello(name));
    // (and every tick's parts, not only the slow ones: the `tick_laps` line on stderr at the end)
    s.laps = Some(Laps::default());
    let mut parts: BTreeMap<&'static str, Vec<f32>> = BTreeMap::new();
    let (mut total, mut edits) = (Vec::new(), Vec::new());
    for _ in 0..n {
        let t0 = std::time::Instant::now();
        s.tick();
        total.push(t0.elapsed().as_secs_f64() * 1000.0);
        for (_, lap) in s.slow.drain(..) {
            for (k, ms) in lap.parts {
                parts.entry(k).or_default().push(ms);
            }
        }
        // the edits sent a tick after the join's (a melt that never settles sends some every tick)
        let mut sent = 0;
        while let Recv::Msg(m) = c.try_recv() {
            if let ToClient::Edits(e) = m {
                sent += e.len();
            }
        }
        edits.push(sent);
    }
    eprintln!("edits sent a tick: {:?}", &edits[edits.len().min(5)..]);
    total.sort_by(f64::total_cmp);
    eprintln!("ticks {n}: median {:.1} ms, max {:.1}; gas cells {}, edits {}", total[n / 2], total[n - 1], s.gas.len(), s.world.edit_count);
    let r = &s.world.rigid;
    let awake: Vec<_> = r.list.iter().filter(|b| !b.asleep).collect();
    let big = awake.iter().map(|b| b.shape.as_ref().map_or(0, |s| s.count)).max().unwrap_or(0);
    eprintln!("bodies {}, awake {}, loose awake {}, most blocks in one awake {big}", r.list.len(), awake.len(), awake.iter().filter(|b| b.loose.is_some()).count());
    // (a part's mean over the ticks over `SLOW_MS`, the only ones whose parts are kept)
    let mut top: Vec<_> = parts.into_iter().map(|(k, v)| (k, v.iter().sum::<f32>() / v.len() as f32, v.iter().copied().fold(0.0, f32::max), v.len())).collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (k, mean, max, slow) in top.iter().take(8) {
        eprintln!("  {k}: {mean:.1} ms mean of {slow} slow ticks, max {max:.1}");
    }
}

/// TICK_LAPS (`Laps`): a few ticks give one line whose parts are named once each and add up to no more than the ticks.
#[test]
fn the_tick_laps_name_each_part_once_and_add_up() {
    let (mut s, _l) = server_with(1);
    s.laps = Some(Laps::default());
    wait(&mut s, 0.5);
    let l = s.laps.take().unwrap();
    assert_eq!(l.ticks.len(), 10);
    let names: BTreeSet<&str> = l.parts.iter().map(|p| p.0).collect();
    assert_eq!(names.len(), l.parts.len(), "{:?}", l.parts);
    assert!(names.contains("water") && names.contains("send_events"));
    let (all, parts) = (l.ticks.iter().map(|&t| t as f64).sum::<f64>(), l.parts.iter().map(|p| p.2).sum::<f64>());
    assert!(parts <= all * 1.0001 + 1e-6, "{parts} ms of parts in {all} ms of ticks");
    let line = l.line();
    assert!(line.starts_with("{\"tick_laps\":{\"ticks\":10,") && line.matches("\"name\"").count() == l.parts.len(), "{line}");
}

/// The cost of a scar's iron laid over ticks (bugs/2026-12-05_23-04-35: 100 m of iron-nickel at 1000 m/s held the
/// tick at 1.5 s for 30 ticks: each edit asked its scarred column's height for nothing): the strike's ticks timed
/// until its iron is in and its melt poured. Run: `cargo test --profile play -p server scar_iron_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn scar_iron_cost() {
    let (tx, rx) = channel();
    // `SCAR_SAVE=<save>` strikes in that world instead (its bake read from the repository's root), over
    // `SCAR_CELL=face,i,j` (the bug's: its world.sav, `SCAR_CELL=2,2942,6635`)
    let save = std::env::var("SCAR_SAVE").ok();
    let mut s = match &save {
        Some(p) => {
            std::env::set_current_dir("../..").unwrap();
            Server::from_save(Save::read(std::path::Path::new(p)).unwrap(), rx)
        }
        None => Server::new(2048, 32, 1, rx),
    };
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    s.tick();
    let pole = match std::env::var("SCAR_CELL") {
        Ok(v) => {
            let d: Vec<i32> = v.split(',').map(|x| x.parse().unwrap()).collect();
            let c = Block { body: 0, face: d[0] as u8, pos: glam::IVec3::new(d[1], d[2], 0) };
            let b = &s.world.bodies[0];
            b.centre + (s.world.block_centre(c) - b.centre).normalize() * (b.radius + 600.0)
        }
        Err(_) => on_land(&s).0,
    };
    let up = phys::up(&s.world, pole);
    let (hit, _) = engine::edit::aim(&s.world, pole + up * 50.0, -up, 2000.0).expect("ground");
    let m = engine::impact::Meteoroid { p: s.world.block_centre(hit) + up * 5.0, v: -up * 1_000.0, size: 100.0 };
    s.meteor_contact(hit, hit, m, None, None, &mut Vec::new());
    let iron: usize = s.forming.iter().map(|f| f.c.edits.len()).sum();
    // (the ticks laying its iron, then those pouring its melt: the melt's spread is perf-debt's "A scar's strike and
    // its heat")
    let (mut laying, mut pour) = (Vec::new(), Vec::new());
    while (!s.forming.is_empty() || !s.pouring.is_empty()) && laying.len() + pour.len() < 3000 {
        let forming = !s.forming.is_empty();
        let t0 = std::time::Instant::now();
        s.tick();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if forming { laying.push(ms) } else { pour.push(ms) }
    }
    let stats = |v: &[f64]| (v.len(), v.iter().sum::<f64>() / v.len().max(1) as f64, v.iter().copied().fold(0.0, f64::max));
    let (l, p) = (stats(&laying), stats(&pour));
    eprintln!("{iron} iron edits laid over {} ticks, {:.1} ms mean, {:.1} max; melt poured over {} ticks, {:.1} ms mean, {:.1} max", l.0, l.1, l.2, p.0, p.1, p.2);
    // (the bug's world: a mean of 814 ms before, 107 after; each edit asked its scarred column's height, 58 us, the
    // ore ledger's and the water's, where neither needed it)
    assert!(l.1 < 4.0 * 1000.0 / TICK_HZ, "laying its iron, a tick within four of its time: {:.1} ms mean", l.1);
}

/// ADR 0351: a slower scar's iron is left in its floor, laid over ticks (at most `LENS_MAX` of it).
#[test]
fn a_scars_iron_lies_in_its_floor() {
    let (tx, rx) = channel();
    let mut s = Server::new(2048, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    s.tick();
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let (hit, _) = engine::edit::aim(&s.world, pole + up * 50.0, -up, 200.0).expect("ground");
    let m = engine::impact::Meteoroid { p: s.world.block_centre(hit) + up * 5.0, v: -up * 2_500.0, size: 60.0 };
    let mut changed = Vec::new();
    s.meteor_contact(hit, hit, m, None, None, &mut changed);
    assert_eq!(s.world.bodies[0].scars().len(), 1, "a scar");
    assert!(!s.forming.is_empty(), "its iron forming");
    for _ in 0..200 {
        if s.forming.is_empty() {
            break;
        }
        s.form(&mut changed);
    }
    let iron = BLOCKS.id(engine::impact::IMPACTOR);
    let n = changed.iter().filter(|e| e.1 == iron).count() as f64;
    let want = 20_000.0;
    assert!((n - want).abs() < want * 0.25, "{n} iron cells for {want:.0} m3");
    let d = (s.world.block_centre(hit) - s.world.bodies[0].centre).normalize();
    let floor = s.world.air_over_ground(0, d);
    assert_eq!(s.world.block(Block { pos: floor.pos - glam::IVec3::Z, ..floor }), iron, "iron under its middle");
    // its bowl under the sea's level stays dry: no sea in it
    let body = &s.world.bodies[0];
    assert!(body.sea.is_some_and(|sea| (floor.pos.z as f64) < sea), "the floor under the sea's level ({} against {:?})", floor.pos.z, body.sea);
    assert_eq!(body.sea_tide(floor.face, floor.pos.x, floor.pos.y, None), None, "no sea in the bowl");
}

/// The BlockCutter (ADR 0420): a cut is refused away from a cutter, with an empty shape and with a block that cannot be
/// cut; at the cutter the input's block is used up and a piece comes out, the clients told of its entry. A design is
/// saved for its player, kept beside the save, and sent back. The piece goes down turned to the look, collides by
/// its shape, and dug gives the same piece back; the ledger stays exact.
#[test]
fn the_blockcutter_cuts_a_piece_that_is_placed_and_dug_back() {
    use engine::cut::{Cut, Shape as Form};
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let (pole, under) = on_land(&s);
    let fwd = [1.0, 0.0, 0.0];
    l.send(ToServer::Move { pos: pole.to_array(), fwd, pitch: 0.0 });
    let cutter = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    s.world.set_block(cutter, BLOCKS.id("blockcutter"));
    let granite = BLOCKS.id("granite");
    l.send(ToServer::Chat("/give granite 2".into()));
    l.send(ToServer::Chat("/give sand 1".into()));
    s.tick();
    let slot_of = |s: &Server, m: u16| (0..items::APE_SLOTS).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == m)).unwrap();
    let k = slot_of(&s, granite);
    shift(&mut s, &l, k, items::CRAFT_AT, 2);
    let stairs = Form::preset("stairs").unwrap();
    let pieces = |s: &Server| held(&s.clients[0].slots).into_iter().filter(|(m, _)| engine::cut::is(*m)).collect::<Vec<_>>();
    l.send(ToServer::Cut { shape: stairs });
    s.tick();
    assert!(pieces(&s).is_empty(), "no cutter open: nothing");
    l.send(ToServer::Use(cutter));
    l.send(ToServer::Cut { shape: Form::default() });
    s.tick();
    assert!(pieces(&s).is_empty(), "an empty shape: nothing");
    drain(&l);
    l.send(ToServer::Cut { shape: stairs });
    s.tick();
    let got = pieces(&s);
    assert_eq!(got.len(), 1, "one piece out");
    let piece = got[0].0;
    assert_eq!(s.world.cuts.get(piece), Some(&Cut { block: granite, turn: 0, shape: stairs }));
    assert_eq!(s.clients[0].slots[items::CRAFT_AT], Some(Stack::new(granite, 1)), "one block used up");
    assert!(drain(&l).iter().any(|m| matches!(m, ToClient::Cuts(v) if v.iter().any(|c| c.0 == piece))), "told of the entry");
    // sand falls: no piece of it
    let empty = (0..items::HOTBAR).find(|&k| s.clients[0].slots[k].is_none()).unwrap();
    shift(&mut s, &l, items::CRAFT_AT, empty, 1);
    let sand = slot_of(&s, BLOCKS.id("sand"));
    shift(&mut s, &l, sand, items::CRAFT_AT, 1);
    l.send(ToServer::Cut { shape: stairs });
    s.tick();
    assert_eq!(pieces(&s), vec![(piece, 1)], "sand is not cut");
    // a design kept for its player
    l.send(ToServer::Design { name: "steps".into(), shape: Some(stairs) });
    l.send(ToServer::Design { name: "".into(), shape: Some(stairs) });
    s.tick();
    assert!(drain(&l).contains(&ToClient::Designs(vec![("steps".into(), stairs)])));
    // placed in front of the cutter's side: turned by the look, colliding as stairs
    let at = Block { pos: under.pos + glam::IVec3::new(-2, 0, 1), ..under };
    s.world.set_block(at, AIR);
    s.world.set_block(Block { pos: at.pos + glam::IVec3::Z, ..at }, AIR);
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(at), material: piece, put: None });
    s.tick();
    let put = s.world.block(at);
    let turn = edit::look_turn(&s.world, at, s.clients[0].phys.fwd) as u8;
    assert_eq!(s.world.cuts.get(put), Some(&Cut { block: granite, turn, shape: stairs }), "down turned to the look");
    assert!(pieces(&s).is_empty(), "the piece paid");
    // dug: the same piece as it was cut
    let one = Shape::one(at);
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    let t = edit::dig_time(&s.world, &one);
    wait(&mut s, t);
    l.send(ToServer::Edit { seq: 2, shape: one, material: AIR, put: None });
    s.tick();
    assert_eq!(s.world.block(at), AIR);
    assert_eq!(lying(&s), vec![Some(Stack::new(piece, 1))], "dug back as the piece that was cut, lying where it was");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the table and the designs beside the save
    let path = std::env::temp_dir().join(format!("technoape-cuts-{}.sav", std::process::id()));
    s.autosave = Some((path.clone(), u64::MAX));
    s.save_now();
    let mut back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    back.read_herds(&path);
    for ext in ["sav", "cuts", "herds", "charts", "atmos"] {
        let _ = std::fs::remove_file(path.with_extension(ext));
    }
    assert_eq!(back.world.cuts.get(put), s.world.cuts.get(put));
    assert_eq!(back.designs.get("ape"), Some(&vec![("steps".to_string(), stairs)]));
}

/// A copper wrench (the developer, 2026-12-13): turns one pipe segment clear and back, its water kept across the
/// change; refused with no wrench in hand, on a lagged pipe or from too far.
#[test]
fn a_copper_wrench_turns_one_pipe_segment_clear_and_back() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let at = Block { pos: under.pos + glam::IVec3::X, ..under };
    let (copper, clear) = (BLOCKS.id("copper pipe"), BLOCKS.id("clear copper pipe"));
    s.world.set_block(at, copper);
    s.note_pipes(&[(at, copper)]);
    s.tick();
    // no wrench: nothing
    l.send(ToServer::Wrench(at));
    s.tick();
    assert_eq!(s.world.block(at), copper, "bare hands turn nothing");
    // a wrench in hand: clear, then back, the water staying in the cell
    l.send(ToServer::Chat("/give copper_wrench 1".into()));
    s.tick();
    let k = (0..items::HOTBAR).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == ITEMS.named("copper wrench").unwrap())).unwrap();
    l.send(ToServer::Hand(k as u8));
    s.tick();
    s.pipe_net();
    s.pipes.net.add(at, 10);
    l.send(ToServer::Wrench(at));
    s.tick();
    assert_eq!(s.world.block(at), clear, "one segment clear");
    assert_eq!(s.pipes.net.units(at), Some(10), "its water stayed");
    l.send(ToServer::Wrench(at));
    s.tick();
    assert_eq!(s.world.block(at), copper, "and back");
    assert_eq!(s.pipes.net.units(at), Some(10), "still its water");
    // a lagged pipe is not a clear one and a clear pipe out of reach is left alone
    let lagged = BLOCKS.id("lagged pipe");
    s.world.set_block(at, lagged);
    l.send(ToServer::Wrench(at));
    s.tick();
    assert_eq!(s.world.block(at), lagged);
}

/// A wind sea's rest state laid slower than its tick (a busy PC: 7 s on the 8 km planet, 2026-12-15) never holds the
/// tick: it lands at the first wave step after it is done.
#[test]
fn a_slow_wind_sea_never_holds_the_tick() {
    let mut s = banded(channel().1);
    while s.seas.iter().all(|x| x.spin.is_none()) {
        s.tick();
    }
    let sea = s.seas.iter_mut().find(|x| x.spin.is_some()).unwrap();
    let (job, at, cells) = sea.spin.take().unwrap();
    let w = job.join().unwrap();
    sea.spin = Some((std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(3)); w }), at, cells));
    s.tick = at + WAVE_SPIN_LAG + cells / WAVE_SPIN_CELLS;
    let t0 = std::time::Instant::now();
    s.step_waves();
    assert!(t0.elapsed().as_secs_f64() < 1.0, "the tick waited {:.1} s for the sea", t0.elapsed().as_secs_f64());
    assert!(s.seas.iter().any(|x| x.spin.is_some()), "not landed before it is done");
    while !s.seas.iter().flat_map(|x| &x.spin).all(|(j, ..)| j.is_finished()) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    s.step_waves();
    assert!(s.seas.iter().all(|x| x.spin.is_none()) && s.seas.iter().any(|x| x.waves.is_some()), "landed once done");
}

/// [draft] the meteorite falls: from the seed and the clock alone a meteorite falls by itself (`data/bodies.toml`
/// `falls`), seen coming `meteorites::COMING_S` from space, never within `CLEAR_M` of a home or a built block (its first
/// place, on a home here, and its second, by a built block, are passed over for the slot's next); it leaves meteoric iron in its crater, says nothing to everyone, and
/// tells each player who saw it where it fell.
#[test]
fn a_fall_passed_over_is_not_told_to_its_asker_later() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/playmode creative".into()));
    // four meteors in the air: the slot's fall is passed over
    for _ in 0..4 {
        links[0].send(ToServer::Chat("/meteor ahead".into()));
    }
    links[0].send(ToServer::Chat("/fall".into()));
    for _ in 0..(2.0 * TICK_HZ) as usize {
        s.tick();
    }
    assert_eq!(s.meteors.len(), 4);
    assert_eq!(s.fall_asker, None, "the asker kept for a later fall");
}

#[test]
fn a_meteorite_falls_by_itself_clear_of_homes_and_is_told_to_those_who_saw_it() {
    use engine::meteorites as mf;
    // the world up to the fall's coming, with a block put at `built` first: where it will strike
    let fall = |built: Option<(Block, &str)>| {
        let (mut s, links) = server_with(2);
        let (pole, _) = on_land(&s);
        for (k, l) in links.iter().enumerate() {
            l.send(ToServer::hello(format!("ape{k}")));
            l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        }
        s.tick();
        let per = mf::slot_s(s.world.rows[0].falls, s.world.bodies[0].year).expect("Terra has falls");
        let now = s.world.time;
        let k = mf::due(s.seed, now, now + 2.0 * per, per).expect("a fall within two slots");
        let first = mf::fall(s.seed, k, per, 0);
        // a home where its first place would strike, the second player on it, the first one round the far side
        let b = &s.world.bodies[0];
        let home = s.world.block_at(b.stand_point(first.dir));
        s.clients[0].marks.home = Some(home);
        let far = b.stand_point(-first.dir);
        links[0].send(ToServer::Move { pos: far.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        links[1].send(ToServer::Move { pos: b.stand_point(first.dir).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        if let Some((at, block)) = built {
            s.world.set_block(at, BLOCKS.id(block));
        }
        // the clock to half a second before it
        s.tick0 = ((first.t - 0.5) * TICK_HZ).round() as u64 - s.tick;
        for _ in 0..(TICK_HZ as usize) {
            s.tick();
        }
        assert_eq!(s.meteors.len(), 1, "no fall came");
        let hit = s.meteors[0].0;
        let at = s.world.block_centre(hit);
        assert!(at.distance(s.world.block_centre(home)) > mf::CLEAR_M, "it fell {} m from a home", at.distance(s.world.block_centre(home)));
        (s, links, hit)
    };
    // a block built where it would strike (any built block is a base): it strikes elsewhere, clear of it
    let (_, _, was) = fall(None);
    // (a block no one makes, as a crater's ejecta lay, is no base: it strikes there all the same)
    assert_eq!(fall(Some((was, "stone"))).2, was, "a stone put counted as a base");
    let (mut s, links, hit) = fall(Some((was, "planks")));
    let at = s.world.block_centre(hit);
    assert!(at.distance(s.world.block_centre(was)) > mf::CLEAR_M, "it fell {} m from a built block", at.distance(s.world.block_centre(was)));
    let c0 = s.world.bodies[0].centre;
    assert!(s.world.fluid_surface(at + (at - c0).normalize()).is_none(), "it fell into a sea, where nothing is found");
    for _ in 0..((mf::COMING_S + 5.0) * TICK_HZ) as usize {
        s.tick();
    }
    assert!(s.meteors.is_empty(), "it never struck");
    let iron = BLOCKS.id("meteoric iron");
    let got: Vec<Vec<ToClient>> = links.iter().map(drain).collect();
    let said = |k: usize| got[k].iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t.clone()) } else { None }).collect::<Vec<_>>();
    let edits: Vec<(Block, u16)> = got.iter().flatten().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    // (a small one's one cell of it may be taenite, `meteorites::RARE`)
    let taenite = BLOCKS.id("taenite");
    assert!(edits.iter().any(|e| [iron, taenite].contains(&e.1) && s.world.block(e.0) == e.1), "no meteoric iron in its floor");
    assert!(edits.iter().filter(|e| e.1 == 0).count() > 8, "no crater dug");
    let events: Vec<Event> = got.iter().flatten().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    // (seen coming from as far out as it was flown back: `COMING_S`, or less where `Meteoroid::aimed` stopped early, as it
    // does some 9 km out over this small test world)
    assert!(events.iter().any(|e| matches!(e, Event::Meteoroid { secs, .. } if *secs > 5.0 && (*secs as f64) < mf::COMING_S + 1.0)), "not seen coming: {:?}", events.iter().filter(|e| matches!(e, Event::Meteoroid { .. })).collect::<Vec<_>>());
    for k in 0..2 {
        assert!(!said(k).iter().any(|t| t.starts_with("meteorite")), "a fall's numbers said to everyone: {:?}", said(k));
    }
    // who is told is told the way from where it stands
    let c = s.world.bodies[0].centre;
    for k in 0..2 {
        let eye = s.clients[k].phys.pos + phys::up(&s.world, s.clients[k].phys.pos) * phys::EYE;
        assert!(said(k).iter().filter(|t| t.starts_with("a meteorite fell ")).all(|t| t.contains(&mf::way(c, eye, at))), "ape{k}: {:?}", said(k));
    }
    // (the two stand on opposite sides: one of them has it over the horizon)
    assert!((0..2).any(|k| said(k).iter().any(|t| t.starts_with("a meteorite fell "))), "nobody saw it: {:?} {:?}", said(0), said(1));
}

/// A save made while an air job is back but not shown keeps that job's view whole: its winds aloft (a balloon's,
/// not serialized) come back from the job's air, so a save and a load leave the rain's pending view as it was.
#[test]
fn a_save_with_an_air_job_back_loads_its_winds_aloft() {
    let (_tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    s.air_ready = true;
    let snap = loop {
        s.tick();
        if s.weather.as_ref().unwrap().busy() {
            let snap = s.snapshot();
            if snap.rain.1.is_some() {
                break snap;
            }
        }
        assert!(s.tick < 200 * TICK_HZ as u64, "no job back at a save");
    };
    assert!(!snap.rain.1.as_ref().unwrap().1.aloft.is_empty());
    let b = Server::from_save(Save::from_bytes(&snap.to_bytes()).unwrap(), channel().1);
    assert!(b.snapshot().rain == snap.rain, "the pending view changed in a save and a load");
}
