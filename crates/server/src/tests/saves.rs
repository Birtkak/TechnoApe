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

/// A region save read and written whole (F9's `world.sav`, the review) is one file that loads alone, away from its
/// regions folder.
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

/// A single-file save (every save before ADR 0466) loads, and its next save is a region save that loads to the same
/// world, to the bit.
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

/// The autosave's cost with 200,000 edits, on the tick thread (the snapshot) and on the writer thread (the files): the
/// single file every save, against a region save's first (every region) and next (one region changed).
/// `cargo test -p server --release -- --ignored --nocapture an_autosave_of_many_edits_costs`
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
