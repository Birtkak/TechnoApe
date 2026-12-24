//! What a damaged save or a changed client can send the parts of the space age: the server drops it, keeps the rest and runs on.
use super::*;
use crate::robots::{Plan, Want};
use engine::orbit::{Does, Orbit, Sat};
use engine::ship::Crossing;
use glam::IVec3;

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("technoape-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The satellites' file beside a save names bodies, cells and orbits this world has not: those go, a trip to nowhere comes home with its
/// cargo, the good ones stay, and it all runs on.
#[test]
fn a_satellites_file_of_another_world_is_taken_as_far_as_it_fits() {
    let (mut s, _l) = server_with(1);
    let (_, g) = on_land(&s);
    let path = folder("space-bad").join("w.sav");
    let off = Block { body: 99, ..g };
    let orbit = Orbit { body: 0, r: 400.0, period: 600.0, from: DVec3::X, toward: DVec3::Y, t0: 0.0, ecc: 0.0 };
    let sat = |id: u32, orbit: Orbit| Sat { id, kind: Does::Survey, orbit, up: 0.0, until: f64::INFINITY };
    let iron = Stack::new(ITEMS.named("iron ingot").unwrap(), 3);
    let trip = |gantry: Block, to: u16, lands: f64| crate::space::Flight { kind: Does::Supply, gantry, to, lands, cargo: vec![iron] };
    let k = &mut s.space.kept;
    k.sats = vec![sat(1, orbit), sat(2, Orbit { body: 77, ..orbit }), sat(3, Orbit { r: f64::NAN, ..orbit }), sat(4, Orbit { period: 0.0, ..orbit }), sat(5, Orbit { ecc: 1.0, ..orbit })];
    k.flights = vec![trip(g, 1, 1e6), trip(g, 88, f64::NAN), trip(off, 1, 0.0)];
    (k.probe, k.station) = (Some(off), Some(crate::station::Station { id: 5, modules: 200, gantry: off }));
    k.probes.insert(99, off);
    k.bound.extend([(key(g), 200), (key(off), 1)]);
    k.told.insert((60, 1));
    std::fs::write(path.with_extension("space"), k.to_bytes()).unwrap();
    s.space.kept = Default::default();
    s.read_herds(&path);
    let k = &s.space.kept;
    assert_eq!(k.sats.iter().map(|s| s.id).collect::<Vec<_>>(), [1]);
    assert_eq!(k.flights.iter().map(|f| f.to).collect::<Vec<_>>(), [1, 0], "the one to nowhere turns back");
    assert!(k.probe.is_none() && k.probes.is_empty() && k.bound.is_empty() && k.told.is_empty() && k.station.is_none());
    wait(&mut s, 3.0);
    assert_eq!(s.space.kept.flights.len(), 1, "it is home");
    let lie: u32 = s.world.rigid.list.iter().filter_map(|r| r.loose.as_ref()).filter(|l| l.stack.item == iron.item).map(|l| l.stack.n as u32).sum();
    assert_eq!(lie, 3, "with its cargo");
}

/// No satellites' file, or one cut off anywhere: the server starts, and the cut one is kept under another name.
#[test]
fn a_missing_or_cut_off_satellites_file_stops_nothing() {
    let (mut s, _l) = server_with(1);
    let (_, g) = on_land(&s);
    let path = folder("space-cut").join("w.sav");
    s.read_herds(&path);
    assert_eq!(s.space.kept, Default::default());
    s.space.kept.probe = Some(g);
    let whole = s.space.kept.to_bytes();
    for n in 0..whole.len() {
        std::fs::write(path.with_extension("space"), &whole[..n]).unwrap();
        s.space.kept = Default::default();
        s.read_herds(&path);
        assert_eq!(s.space.kept, Default::default(), "{n} bytes");
        assert_eq!(std::fs::read(path.with_extension(format!("space.bad{}", n + 1))).unwrap(), &whole[..n]);
    }
}

/// A ship saved on its way to a body that is not there, with numbers that are none and a chest of the wrong length, comes down by itself and
/// keeps its cargo; the world saves and loads after it.
#[test]
fn a_ship_bound_for_a_body_that_is_not_there_comes_down() {
    let (mut s, l) = server_with(1);
    let helm = ships::built(&mut s);
    l[0].send(ToServer::Use(helm));
    s.tick();
    let mut save = s.snapshot();
    let f = &mut save.ships.flying[0];
    f.to = Some(200);
    f.cross = Some(Crossing { from: 0, to: 200, off: DVec3::ZERO, gone: 1.0, all: 60.0 });
    (f.nose, f.flight.v, f.helm) = (DVec3::NAN, DVec3::INFINITY, IVec3::splat(i32::MAX));
    f.chests[0].1.truncate(5);
    let off = Block { body: 99, ..helm };
    save.ships.tanks.push((off, 5.0));
    save.ships.flown.push(off);
    let mut back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert!(back.ships.len() == 1 && back.snapshot().ships.tanks.iter().all(|t| t.0 != off));
    wait(&mut back, 10.0);
    let iron = ITEMS.named("iron plate").unwrap();
    assert_eq!(back.held_now().get(&iron), Some(&7));
    let again = Save::from_bytes(&back.snapshot().to_bytes()).unwrap();
    assert!(again.players.iter().all(|p| p.pos.iter().all(|x| x.is_finite())));
}

/// A save whose later part cannot be read loads without it, and the save as it was is kept whole, regions too, before an autosave writes over it.
#[test]
fn a_save_read_in_part_is_kept_as_it_was() {
    let (mut s, l) = server_with(1);
    let helm = ships::built(&mut s);
    l[0].send(ToServer::Use(helm));
    s.tick();
    let dir = folder("unread");
    let path = dir.join("w.sav");
    s.autosave = Some((path.clone(), u64::MAX));
    s.save_now();
    let whole = std::fs::read(&path).unwrap();
    Save::read(&path).unwrap();
    assert!(!dir.join("w.unread1").exists(), "a whole save is not copied");
    // the ship's part cut into: nothing after it is there either
    let mut head = s.snapshot();
    let with = postcard::to_allocvec(&head.ships).unwrap();
    let at = whole.windows(with.len()).rposition(|w| w == with).expect("the ships are in the save");
    let cut = &whole[..at + with.len() / 2];
    std::fs::write(&path, cut).unwrap();
    for _ in 0..2 {
        let back = Save::read(&path).unwrap();
        assert!(back.ships.flying.is_empty() && back.edits == head.edits);
    }
    let mut back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    let (_, b) = on_land(&back);
    back.world.set_block(b, BLOCKS.id("planks"));
    back.autosave = Some((path.clone(), u64::MAX));
    back.save_now();
    let kept = dir.join("w.unread1").join("w.sav");
    assert_eq!(std::fs::read(&kept).unwrap(), cut);
    head.edits.sort_unstable_by_key(|(b, _)| key(*b));
    assert_eq!(Save::read(&kept).unwrap().edits, head.edits, "its regions are with it");
    assert!(!dir.join("w.unread2").exists(), "once");
}

/// A damaged robots' part: plans with turns and cells no plan has.
#[test]
fn a_damaged_plan_in_a_save_is_laid_out_without_harm() {
    let (mut s, _l) = server_with(1);
    let (_, b) = on_land(&s);
    let want = || Want { block: BLOCKS.id("planks"), choice: None };
    let mut save = s.snapshot();
    save.robots.drawn = vec![(7, Plan { cells: vec![([0, 0, 0], want()), ([i32::MAX, i32::MIN, i32::MAX], want())], look: 255 }), (u64::MAX, Plan { cells: vec![([0, 0, 0], want())], look: 0 })];
    s = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    let at = Block { pos: b.pos + IVec3::new(0, 0, 8), ..b };
    let said = s.lay_out(at, 7, 1);
    assert!(said.starts_with("Laid out: 1 blocks"), "{said}");
    assert!(s.lay_out(at, u64::MAX, 0).starts_with("Nothing is drawn"));
}

/// What one player can lay out has an end, and so has what can be drawn: the plans nobody has any more make room first.
#[test]
fn plans_have_an_end() {
    let (mut s, _l) = server_with(1);
    let (_, b) = on_land(&s);
    let want = || Want { block: BLOCKS.id("planks"), choice: None };
    let cube = |z: i32| Plan { cells: (0..4096).map(|k| ([k % 16, k / 16 % 16, z + k / 256], want())).collect(), look: 0 };
    s.bots.drawn_as(1, cube(0));
    let mut said = String::new();
    for k in 0..33 {
        let at = Block { pos: IVec3::new(17 * (k % 6), 17 * (k / 6), b.pos.z + 40), ..b };
        said = s.lay_out(at, 1, 0);
        assert_eq!(said.starts_with("Laid out: 4096"), k < 32, "{k}: {said}");
    }
    assert!(said.contains("at most"), "{said}");
    assert_eq!(s.bots.save(0).plans.len(), 32 * 4096);
    s.robots_line("cancel");
    // every plan drawn: number 1 in a chest, the others nowhere
    for k in 2..=(crate::robots::DRAWN / 4096) as u64 {
        s.bots.drawn_as(k, cube(k as i32));
    }
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[0] = Some(engine::robots::drawn(1));
    s.chests.insert(key(b), slots);
    let (lo, hi) = (Block { pos: b.pos + IVec3::new(2, 2, 6), ..b }, Block { pos: b.pos + IVec3::new(3, 2, 6), ..b });
    for c in [lo, hi] {
        s.world.set_block(c, BLOCKS.id("planks"));
    }
    s.clients[0].phys.pos = s.world.block_centre(lo) + phys::up(&s.world, s.world.block_centre(lo));
    let mut draw = |s: &mut Server| {
        s.clients[0].slots[0] = Some(Stack::new(ITEMS.named("building plan").unwrap(), 1));
        s.clients[0].hand = 0;
        for c in [lo, hi] {
            s.tick += 20;
            assert!(s.use_plan(0, c));
        }
        s.clients[0].slots[0].unwrap().payload
    };
    let id = draw(&mut s);
    let left: Vec<u64> = s.bots.save(0).drawn.iter().map(|d| d.0).collect();
    assert_eq!(left, [1, id], "only what somebody has is left");
    assert_eq!(draw(&mut s), id, "the same drawn again is the same plan");
}

/// Dear things asked for many times in a tick are done once.
#[test]
fn a_flood_of_dear_messages_is_heard_once() {
    let (mut s, l) = server_with(1);
    let helm = ships::built(&mut s);
    let door = Block { pos: helm.pos + IVec3::new(0, -1, 0), ..helm };
    let shut = BLOCKS.id("wooden trapdoor");
    s.world.set_block(door, shut);
    l[0].send(ToServer::Use(helm));
    wait(&mut s, 0.5);
    let id = s.ships[0].body;
    let at = {
        let b = s.world.rigid.get(id).unwrap();
        let k = b.cells.iter().position(|m| *m == shut).unwrap() as i32;
        IVec3::new(k % b.dims.x, k / b.dims.x % b.dims.y, k / (b.dims.x * b.dims.y))
    };
    for _ in 0..40 {
        l[0].send(ToServer::Touch { id, at: at.to_array() });
    }
    s.tick();
    assert_eq!(s.world.rigid.get(id).unwrap().cell(at), BLOCKS.get(shut).unwrap().opens.unwrap(), "opened once, not opened and shut");
    wait(&mut s, 0.5);
    drain(&l[0]);
    for _ in 0..40 {
        // (the world the ship stands on: it answers, and stays)
        l[0].send(ToServer::Bound(Some(0)));
    }
    s.tick();
    assert_eq!(chats(&drain(&l[0])).iter().filter(|c| c.starts_with("You are on")).count(), 1);
}

/// A full silo comes back full from a save: packed as a chest is, nearly all of it lay on the ground.
#[test]
fn a_full_silo_loads_full() {
    let (mut s, _l) = server_with(1);
    let (_, b) = on_land(&s);
    let b = Block { pos: b.pos + IVec3::new(4, 4, 4), ..b };
    s.world.set_block(b, BLOCKS.id("silo"));
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[0] = Some(Stack::new(ITEMS.named("iron ingot").unwrap(), 8192));
    s.chests.insert(key(b), slots.clone());
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.chests[&key(b)], slots);
    assert!(lying(&back).is_empty());
}

/// A ship saved with numbers no flight has: a speed its landing would be reckoned through for hours, a crossing without an end or from beyond the
/// stars, more propellant than its tanks. It flies on or comes down with what it can have.
#[test]
fn a_saved_flight_keeps_to_what_a_ship_can_do() {
    let (mut s, l) = server_with(1);
    let helm = ships::built(&mut s);
    l[0].send(ToServer::Use(helm));
    s.tick();
    let good = s.snapshot();
    let read = |f: &dyn Fn(&mut crate::ships::ShipFile)| {
        let mut save = good.clone();
        f(&mut save.ships.flying[0]);
        Save::from_bytes(&save.to_bytes()).unwrap()
    };
    let fast = read(&|f| f.flight.v = DVec3::X * 1e200);
    assert!(fast.ships.flying[0].flight.v.length() <= 2e5 + 1.0);
    let way = Crossing { from: 0, to: 1, off: DVec3::X * 300.0, gone: 5.0, all: 225.0 };
    assert_eq!(read(&|f| f.cross = Some(way)).ships.flying[0].cross, Some(way), "a true one is kept");
    for c in [Crossing { all: 1e300, ..way }, Crossing { gone: -1e300, ..way }, Crossing { off: DVec3::X * 1e200, ..way }] {
        let f = read(&|f| f.cross = Some(c)).ships.flying[0].clone();
        assert!(f.cross.is_none() && f.landing, "{c:?}");
    }
    let tank = s.ships[0].craft.tank;
    for (fuel, want) in [(1e300, tank), (-5.0, 0.0)] {
        let mut back = Server::from_save(read(&|f| f.flight.fuel = fuel), channel().1);
        assert_eq!(back.ships[0].flight.fuel, want);
        back.tick();
        assert!(back.ships[0].flight.v.is_finite());
    }
}
