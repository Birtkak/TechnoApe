//! A new body in the list leaves the ground of the others alone: Terra, Luna and the rest come out block for block the
//! same in the generation before it and in its own. `SAME_N=1536` a bigger world, `--nocapture` prints a hash per body to
//! hold two builds against each other. From generation 37 (`world::SAME_MATHS`) a seed is the same ground on every system, and
//! the lock on it holds on every one; the older worlds' lock is for Windows, whose maths baked their maps.
use engine::world::{generate, Gen, Key, World};
use glam::IVec3;
use std::hash::{Hash, Hasher};

/// (name, chunks hashed, hash) of every body with ground in a world of generation `gen`: chunks spread over each face, from
/// well under the ground to over it, with the caves and ore bodies the world has.
fn ground(n: i32, gen: u8) -> Vec<(String, usize, u64)> {
    let w = World::baked_warp(n, n / 4, 1, 0.0, gen);
    let mut out = Vec::new();
    for (k, b) in w.bodies.iter().enumerate().filter(|(_, b)| !b.gas) {
        let mut h = std::hash::DefaultHasher::new();
        (format!("{:?}", b.caves).hash(&mut h), format!("{:?}", b.ores).hash(&mut h));
        let (side, mut count) = (b.n / 32, 0);
        let step = (side / 5).max(1) as usize;
        for face in 0..6u8 {
            for i in (0..side).step_by(step) {
                for j in (0..side).step_by(step) {
                    let top = b.col_height(face, i * 32 + 16, j * 32 + 16);
                    let z = b.first_air(top) / 32;
                    for dz in -3..=1 {
                        let key = Key { body: k as u16, face, level: 0, pos: IVec3::new(i, j, (z + dz).max(0)) };
                        match generate(b, key, &[]) {
                            Gen::Cells(c) => c.hash(&mut h),
                            Gen::Solid => 1u8.hash(&mut h),
                            Gen::Empty => 0u8.hash(&mut h),
                        }
                        count += 1;
                    }
                }
            }
        }
        out.push((b.name.clone(), count, h.finish()));
    }
    out
}

#[test]
fn a_new_planet_leaves_the_other_worlds_ground_alone() {
    let n = std::env::var("SAME_N").map_or(256, |v| v.parse().unwrap());
    let mut before = ground(n, 33);
    before.iter().for_each(|b| println!("{} {} chunks {:016x}", b.0, b.1, b.2));
    if let Ok(g) = std::env::var("SAME_GEN") {
        ground(n, g.parse().unwrap()).iter().for_each(|b| println!("{} {} chunks {:016x} of generation {g}", b.0, b.1, b.2));
    }
    for (gen, new) in [(engine::world::VENUS, "Venus"), (engine::world::MERCURY, "Mercury")] {
        let after = ground(n, gen);
        assert_eq!(after[..before.len()], before[..], "a body before {new} changed");
        assert_eq!(after[before.len()..].iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), [new]);
        before = after;
    }
}

/// Every body's ground and map of a new world, the same on Windows and Linux: caves and ores to the last bit of their numbers.
/// Another hash on one system alone: something asks that system for its maths (`engine::same`). Another on both: the ground
/// moved, so raise the generation, then write the new numbers here (from any system).
#[test]
fn a_new_world_is_the_same_on_every_system() {
    let w = World::baked_warp(1536, 384, 7, 0.0, engine::world::GENERATION);
    let mut now = lines(engine::world::GENERATION);
    now.extend(w.bodies.iter().filter_map(|b| b.map().map(|m| format!("{} map {} {:016x}", b.name, m.version, m.hash))));
    // (the small world above has hardly a lake in its caves)
    let mut lakes: Vec<_> = w.bodies[0].pool_columns().collect();
    lakes.sort_unstable();
    let mut h = std::hash::DefaultHasher::new();
    lakes.hash(&mut h);
    now.push(format!("Terra cave lakes {} {:016x}", lakes.len(), h.finish()));
    assert_eq!(now, LOCKED, "{now:#?}");
}

fn lines(gen: u8) -> Vec<String> {
    ground(256, gen).iter().map(|b| format!("{} {} {:016x}", b.0, b.1, b.2)).collect()
}

/// A world of generation 37 keeps the ground and the trees it had when that was the newest.
#[test]
fn a_world_of_generation_37_is_as_it_was() {
    assert_eq!(lines(engine::world::SAME_MATHS), ["Terra 1920 75c1719d5007cda1", "Luna 120 700561fcf6cdc244", "Mars 480 fb926d8b445a5767", "Callisto 120 bc199ee6f9f17e0d", "Venus 1920 76bd27920d51b94f", "Mercury 270 0e41142f815659d9"]);
}
const LOCKED: [&str; 13] = [
    "Terra 1920 14ffb8aa6991ac9f",
    "Luna 120 700561fcf6cdc244",
    "Mars 480 fb926d8b445a5767",
    "Callisto 120 bc199ee6f9f17e0d",
    "Venus 1920 4c0a09bbeeb4b1ad",
    "Mercury 270 0e41142f815659d9",
    "Terra map 25 88eb0a3b4857586d",
    "Luna map 105 a38e4e203c100510",
    "Mars map 203 385e821f2edc43b2",
    "Callisto map 302 7183b9bcd1d51110",
    "Venus map 403 32b5aee5e5621a30",
    "Mercury map 502 ec55cb2389e904b8",
    "Terra cave lakes 6692 8258734ef1a85ff2",
];

/// A world from before the plumes (`world::PLUMES`) keeps the Venus it was made with.
#[test]
fn an_older_world_keeps_its_venus() {
    let w = World::baked_warp(1536, 384, 7, 0.0, engine::world::SAME_MATHS);
    let m = w.bodies.iter().find(|b| b.name == "Venus").unwrap().map().unwrap();
    assert_eq!((m.version, format!("{:016x}", m.hash)), (402, "64c9c8e6e98be301".into()));
}

/// Terra's and Luna's ground, locked at what it was before the night of 2026-12-22 (tag before-night-2026-12-22). A change meant to
/// move their ground raises the generation instead (a world made before keeps its own). On Windows alone: a map from before
/// generation 37 is baked with the system's own maths.
#[cfg(windows)]
#[test]
fn terra_and_luna_are_as_locked() {
    let now: Vec<String> = ground(256, 33).iter().take(2).map(|b| format!("{} {} {:016x}", b.0, b.1, b.2)).collect();
    assert_eq!(now, ["Terra 1920 03f43d13dfd99ded", "Luna 120 700561fcf6cdc244"]);
}
