//! A new body in the list leaves the ground of the others alone: Terra, Luna and the rest come out block for block the
//! same in the generation before it and in its own. `SAME_N=1536` a bigger world, `--nocapture` prints a hash per body to
//! hold two builds against each other on one machine (a bake differs between systems, so the lock below is for Windows).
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
    for (gen, new) in [(engine::world::VENUS, "Venus"), (engine::world::MERCURY, "Mercury")] {
        let after = ground(n, gen);
        assert_eq!(after[..before.len()], before[..], "a body before {new} changed");
        assert_eq!(after[before.len()..].iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), [new]);
        before = after;
    }
}

/// Terra's and Luna's ground, locked at what it was before the night of 2026-12-22 (tag before-night-2026-12-22). A change meant to
/// move their ground raises the generation instead (a world made before keeps its own). On Windows alone: a bake differs between systems.
#[cfg(windows)]
#[test]
fn terra_and_luna_are_as_locked() {
    let now: Vec<String> = ground(256, 33).iter().take(2).map(|b| format!("{} {} {:016x}", b.0, b.1, b.2)).collect();
    assert_eq!(now, ["Terra 1920 03f43d13dfd99ded", "Luna 120 700561fcf6cdc244"]);
}
