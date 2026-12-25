//! Incremental saves (ADR 0466, `save::Regions`): a header and one file per region of edits, only changed regions
//! written again.
use super::*;

fn region_files(path: &std::path::Path) -> std::collections::BTreeSet<String> {
    std::fs::read_dir(path.with_extension("regions")).map_or_else(|_| Default::default(), |d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("technoape-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What a load of `path` makes: the world's hash and the edits as a snapshot lists them.
fn loaded(path: &std::path::Path) -> (u64, Vec<(Block, u16)>) {
    let back = Server::from_save(Save::read(path).unwrap(), channel().1);
    (back.world.hash(), back.snapshot().edits)
}

#[test]
fn an_autosave_writes_again_only_the_regions_whose_edits_changed() {
    let (mut s, _links) = server_with(0);
    let dir = temp_dir("regions");
    let path = dir.join("w.sav");
    s.autosave = Some((path.clone(), u64::MAX));
    let at = |x: i32, y: i32| Block { body: 0, face: 0, pos: glam::IVec3::new(x, y, 200) };
    let stone = BLOCKS.id("stone");
    for k in 0..5 {
        s.world.set_block(at(10 + k, 10), stone);
        s.world.set_block(at(200 + k, 200), stone);
    }
    s.save_now();
    let first = region_files(&path);
    assert_eq!(first.len(), 2, "one file per region with edits: {first:?}");
    assert_eq!(loaded(&path), (s.world.hash(), s.snapshot().edits));
    // one region changed: only its file is written again
    s.world.set_block(at(201, 201), stone);
    s.save_now();
    let second = region_files(&path);
    assert_eq!((second.len(), second.intersection(&first).count()), (2, 1), "{first:?} then {second:?}");
    assert_eq!(loaded(&path), (s.world.hash(), s.snapshot().edits));
    // a region whose edits are all taken back has no file; a file no header names (a crash's) is swept
    for b in [at(200, 200), at(201, 200), at(202, 200), at(203, 200), at(204, 200), at(201, 201)] {
        s.world.put_edit(b, None);
    }
    std::fs::write(path.with_extension("regions").join("0_0_0_0_0_00000000000000ff.r"), b"half").unwrap();
    s.save_now();
    let third = region_files(&path);
    assert_eq!(third, first.intersection(&second).cloned().collect(), "only the untouched region's first file is left");
    assert_eq!(loaded(&path), (s.world.hash(), s.snapshot().edits));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A whole-region save (F9's `world.sav`) is one file that loads alone, away from its regions folder.
#[test]
fn a_region_save_kept_as_one_file_loads_without_its_regions() {
    let (mut s, _links) = server_with(0);
    let dir = temp_dir("one-file");
    let path = dir.join("w.sav");
    s.autosave = Some((path.clone(), u64::MAX));
    s.world.set_block(Block { body: 0, face: 0, pos: glam::IVec3::new(10, 10, 200) }, BLOCKS.id("stone"));
    s.save_now();
    let copy = dir.join("bug").join("world.sav");
    Save::read(&path).unwrap().write(&copy).unwrap();
    assert!(!copy.with_extension("regions").exists());
    assert_eq!(loaded(&copy), (s.world.hash(), s.snapshot().edits));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pre-ADR 0466 single-file saves load; their next save is a region save, the same world to the bit.
#[test]
fn an_old_single_file_save_is_written_again_as_regions() {
    let dir = temp_dir("convert");
    let path = dir.join("w.sav");
    {
        let (mut old, _links) = server_with(0);
        let top = old.world.air_over_ground(0, glam::DVec3::Z);
        old.world.set_block(Block { pos: top.pos - glam::IVec3::Z, ..top }, AIR);
        old.snapshot().write(&path).unwrap();
    }
    assert!(region_files(&path).is_empty(), "one file");
    let mut s = Server::from_save(Save::read(&path).unwrap(), channel().1);
    let hash = s.world.hash();
    assert!(!s.snapshot().edits.is_empty());
    s.autosave = Some((path.clone(), u64::MAX));
    s.save_now();
    assert!(!region_files(&path).is_empty(), "the edits went into region files");
    assert_eq!(loaded(&path), (hash, s.snapshot().edits));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Autosave cost, 200,000 edits: single file vs region save, on tick and writer. `cargo test -p server --release --
/// --ignored --nocapture an_autosave_of_many_edits_costs`
#[test]
#[ignore]
fn an_autosave_of_many_edits_costs() {
    let (mut s, _links) = server_with(0);
    let dir = temp_dir("save-cost");
    let path = dir.join("w.sav");
    let stone = BLOCKS.id("stone");
    for k in 0..200_000i32 {
        let c = k / 6;
        s.world.set_block(Block { body: 0, face: (k % 6) as u8, pos: glam::IVec3::new(c % 256, (c / 256) % 256, 200 + c / 65536) }, stone);
    }
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let one = s.snapshot();
    let (tick, t) = (ms(t), std::time::Instant::now());
    one.write(&dir.join("one.sav")).unwrap();
    eprintln!("single file: tick {tick:.1} ms, writer {:.1} ms, {} bytes", ms(t), std::fs::metadata(dir.join("one.sav")).unwrap().len());
    for what in ["regions, first", "regions, one edit"] {
        let t = std::time::Instant::now();
        let r = s.snapshot_regions(&path);
        let (tick, t) = (ms(t), std::time::Instant::now());
        r.write(&path).unwrap();
        eprintln!("{what}: tick {tick:.1} ms, writer {:.1} ms, {} region files written of {}", ms(t), r.fresh.len(), r.index.len());
        s.world.set_block(Block { body: 0, face: 0, pos: glam::IVec3::new(3, 3, 200) }, BLOCKS.id("dirt"));
    }
    let _ = std::fs::remove_dir_all(&dir);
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

/// The grid follows the generation (ADR 0131, `world::CONFORMAL`): generation 13 and later are conformal (every
/// generation still played, ADR 0470); a client builds the server's grid, and a save and its reload keep it.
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
                (CLUTTER[th.row].kind == Kind::Plant && CLUTTER[th.row].item().is_some_and(|i| Some(i.0) == items::ITEMS.named("plant fibre"))).then_some((at, th))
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

/// A save and three recordings written by the build before the bodies were a list (save version 21, `tests/fixtures`) are
/// refused with words (ADR 0470: generations before `world::OLDEST` are no longer played).
#[test]
fn a_version_21_save_and_recordings_are_refused_made_by_an_older_build() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    assert_eq!(Save::read(&dir.join("v21.sav")).unwrap_err(), "made by an older build: a save of version 21 is no longer played");
    for name in ["v21-save.rec", "v21-seed.rec", "v21-moving.rec"] {
        let e = replay(&dir.join(name), None).err().unwrap_or_else(|| panic!("{name} replayed"));
        assert_eq!(e.to_string(), "made by an older build: this recording is no longer played", "{name}");
    }
}

/// A corrupt save with no bodies is refused with the count, not an index out of range.
#[test]
#[should_panic(expected = "this world has 0 bodies")]
fn a_save_without_bodies_says_so() {
    Server::on_map(&[], 3, engine::world::GENERATION, channel().1);
}

/// Review of 38cc9f0f: a recording's Hello from before the wire's version reads as this build's client; one recorded
/// since keeps its version, so a client refused live is refused again on replay.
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

/// A baked world of generation 4 saved by the build before Mars (`tests/fixtures/v22-gen4.sav`) is refused with words
/// (ADR 0470), not baked on a map this build no longer makes.
#[test]
fn a_generation_4_save_is_refused_made_by_an_older_build() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    assert_eq!(Save::read(&dir.join("v22-gen4.sav")).unwrap_err(), "made by an older build: generation 4 is no longer played");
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

/// Developer, 2026-11-30: the water pouch and the pot are deleted ("just keep buckets"). A save holding one loads with
/// that slot empty, its other stacks kept; a full one's water is booked as removed.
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

/// An operators' file that cannot be read is kept under another name: the next `op` wrote over it.
#[test]
fn an_unreadable_operators_file_is_kept() {
    let dir = std::env::temp_dir().join(format!("technoape-ops-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("w.sav");
    std::fs::write(path.with_extension("ops"), b"ape\n\xff\n").unwrap();
    let (mut s, _links) = server_with(0);
    s.autosave = Some((path.clone(), u64::MAX));
    s.read_ops();
    s.console("op bob");
    assert_eq!(std::fs::read(path.with_extension("ops.bad1")).ok(), Some(b"ape\n\xff\n".to_vec()));
    assert_eq!(std::fs::read_to_string(path.with_extension("ops")).unwrap(), "bob\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A file beside the save that another program holds, so it can be neither read nor set aside: the server stops, for its
/// next autosave would write over the only copy.
#[cfg(windows)]
#[test]
#[should_panic(expected = "could not be set aside")]
fn a_held_file_beside_a_save_stops_the_server() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!("technoape-held-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("w.sav");
    let _held = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(path.with_extension("cuts")).unwrap();
    server_with(0).0.read_herds(&path);
}

/// A file beside the save that cannot be read is kept under another name: the next autosave wrote over the only copy, and
/// every cut piece of the world lost its shape for good.
#[test]
fn an_unreadable_file_beside_a_save_is_kept() {
    let (mut s, _links) = server_with(1);
    let dir = std::env::temp_dir().join(format!("technoape-beside-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("w.sav");
    s.autosave = Some((path.clone(), u64::MAX));
    s.save_now();
    let exts = ["atmos", "charts", "cuts", "survey", "herds"];
    for ext in exts {
        std::fs::write(path.with_extension(ext), [0xff; 7]).unwrap();
    }
    let mut back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    back.read_herds(&path);
    back.autosave = Some((path.clone(), u64::MAX));
    back.save_now();
    for ext in exts {
        assert_eq!(std::fs::read(path.with_extension(format!("{ext}.bad1"))).ok(), Some(vec![0xff; 7]), "{ext}");
        assert_ne!(std::fs::read(path.with_extension(ext)).unwrap(), [0xff; 7], "{ext} is written anew");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A ship in flight, robots on their way and a space elevator with a pod under way lie one after the other at a save's end: each comes back
/// whole, whichever of the others are there.
#[test]
fn a_ship_robots_and_an_elevator_share_a_save() {
    let (mut s, l) = server_with(1);
    let b = robots::yard(&mut s, &l[0], &[(12, 0, 0, "supply chest"), (12, 12, 0, "request chest")]);
    robots::put(&mut s, b[0], 0, "cargo robot", 3);
    robots::put(&mut s, b[2], 0, "iron ingot", 50);
    robots::put(&mut s, b[3], 0, "iron ingot", 1);
    let helm = ships::built(&mut s);
    l[0].send(ToServer::Use(helm));
    assert!(robots::until(&mut s, 20, |s| s.bots.save(0).robots.iter().any(|r| !r.cargo().is_empty())), "{}", s.robots_line(""));
    let at = elevator::high(&s, 0.0);
    elevator::anchor(&mut s, at);
    s.lifters.pods.push((at, 90.0, vec![elevator::stack("iron ingot", 7)]));
    let whole = s.snapshot();
    assert!(whole.ships.flying.len() == 1 && !whole.robots.robots.is_empty() && whole.elevators.1.len() == 1);
    for k in 0..8 {
        let mut save = whole.clone();
        if k & 1 == 0 {
            save.ships = Default::default();
        }
        if k & 2 == 0 {
            save.robots = Default::default();
        }
        if k & 4 == 0 {
            save.elevators = Default::default();
        }
        let back = Save::from_bytes(&save.to_bytes()).unwrap();
        assert_eq!(back.ships, save.ships, "{k}");
        assert!(back.robots == save.robots, "{k}");
        assert_eq!(back.elevators, save.elevators, "{k}");
        assert_eq!(back.land.is_some(), save.land.is_some(), "what follows them is still found, {k}");
    }
    let back = Server::from_save(Save::from_bytes(&whole.to_bytes()).unwrap(), channel().1);
    assert_eq!((back.ships.len(), back.lifters.pods.len()), (1, 1));
    assert!(back.bots.save(0).robots.iter().any(|r| !r.cargo().is_empty()));
}

/// A save with a ship in flight, written by the first build that had ships (`tests/fixtures/v28-ship.sav`, before the robots and the
/// elevator followed the ships in it), loads with the ship and flies on.
#[test]
fn a_save_of_the_first_ships_still_loads() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let save = Save::from_bytes(&std::fs::read(dir.join("v28-ship.sav")).unwrap()).unwrap();
    assert_eq!(save.ships.flying.len(), 1);
    assert!(save.robots == Default::default() && save.elevators == Default::default());
    let mut s = Server::from_save(save, channel().1);
    assert_eq!(s.ships.len(), 1);
    s.tick();
    assert_eq!(s.ships.len(), 1);
}

/// A server killed between the save and the files beside it: what a rocket carries is in the save itself, so it is not lost (loaded since) nor
/// doubled (landed since). A save of before that, without it, reads the file.
#[test]
fn a_kill_between_the_save_and_its_files_keeps_a_rockets_cargo() {
    let dir = temp_dir("killed");
    let path = dir.join("w.sav");
    let (mut s, _links) = server_with(1);
    s.autosave = Some((path.clone(), u64::MAX));
    let ingot = ITEMS.named("iron ingot").unwrap();
    let gantry = Block { body: 0, face: 2, pos: glam::IVec3::new(9, 9, 90) };
    let flies = |s: &mut Server| {
        s.space.kept.flights.push(crate::space::Flight { kind: engine::orbit::Does::Probe, gantry, to: 1, lands: 1e9, cargo: vec![Stack::new(ingot, 40)] });
    };
    let load = || {
        let mut back = Server::from_save(Save::read(&path).unwrap(), channel().1);
        back.read_herds(&path);
        back.space.kept.flights.iter().flat_map(|f| &f.cargo).filter(|c| c.item == ingot).map(|c| c.n).sum::<u16>()
    };
    s.save_now();
    flies(&mut s);
    // (the first half of `save_now`)
    s.snapshot_regions(&path).write(&path).unwrap();
    assert_eq!(load(), 40, "sent up since the last whole save: not lost");
    s.save_now();
    assert_eq!(load(), 40);
    let old = Save { out: None, ..s.snapshot() };
    old.write(&path).unwrap();
    assert_eq!(load(), 40, "an older build's save: the file");
    s.save_now();
    s.space.kept.flights.clear();
    s.snapshot_regions(&path).write(&path).unwrap();
    assert_eq!(load(), 0, "used up since: not back");
    let _ = std::fs::remove_dir_all(&dir);
}
