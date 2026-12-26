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

/// Every body's ground (`lines`), every map's hash and the cave lakes of a world of generation `gen`.
fn whole(gen: u8) -> Vec<String> {
    let w = World::baked_warp(1536, 384, 7, 0.0, gen);
    let mut now = lines(gen);
    now.extend(w.bodies.iter().filter_map(|b| b.map().map(|m| format!("{} map {} {:016x}", b.name, m.version, m.hash))));
    // (the small world above has hardly a lake in its caves)
    let mut lakes: Vec<_> = w.bodies[0].pool_columns().collect();
    lakes.sort_unstable();
    let mut h = std::hash::DefaultHasher::new();
    lakes.hash(&mut h);
    now.push(format!("Terra cave lakes {} {:016x}", lakes.len(), h.finish()));
    now
}
/// Every body's ground and map of a new world, the same on Windows and Linux: caves and ores to the last bit of their numbers.
/// Another hash on one system alone: something asks that system for its maths (`engine::same`). Another on both: the ground
/// moved, so raise the generation, then write the new numbers here (from any system).
#[test]
fn a_new_world_is_the_same_on_every_system() {
    let now = whole(engine::world::GENERATION);
    assert_eq!(now, with(&LOCKED, &FALLEN), "{now:#?}");
}

/// A world from before the kinder start and the loose roofs' fall (`world::KIND_START`), the home server's among them, keeps its ground, block for
/// block, its ores and its start (its caves: below).
#[test]
fn an_older_world_keeps_its_start() {
    let now = whole(engine::world::CLOSE_ORES);
    assert_eq!(now, LOCKED, "{now:#?}");
    let w = World::baked_warp(1536, 384, 7, 0.0, engine::world::CLOSE_ORES);
    let b = &w.bodies[0];
    assert_eq!(start(b), r#"["bfd3e8686cfbd72b", "3fed6c937c9d4acb", "bfcec2d6a80de1aa"] d3dac4753cbaa872"#);
}

/// A new world's start is the same on every system, and so are the ores laid round it.
#[test]
fn a_new_worlds_start_is_the_same_on_every_system() {
    let w = World::baked_warp(1536, 384, 7, 0.0, engine::world::GENERATION);
    assert_eq!(start(&w.bodies[0]), r#"["3fd9d224fd8c54fd", "3feb2ab73c210217", "bfd5d7e2299f8788"] 88476d05646c1903"#);
}

/// The start of `b` and a hash of its ores, to the last bit.
fn start(b: &engine::world::Body) -> String {
    let mut h = std::hash::DefaultHasher::new();
    format!("{:?}", b.ores).hash(&mut h);
    format!("{:?} {:016x}", b.spawn.to_array().map(|v| format!("{:016x}", v.to_bits())), h.finish())
}

/// What generation 42 (`world::KIND_START`) has other than `LOCKED`, line for line; Europa of 44, one sea under its ice (`world::SHELL_SEA`), and Terra of `world::CLAY_BEDS`.
const FALLEN: [&str; 8] = [
    "Europa 120 fe36907eeb4b9174",
    "Terra 1920 bf44f5e30cd4bcf2",
    "Tethys 30 be4d9c7ebeee4433",
    "Dione 30 658a677909dcf60f",
    "Rhea 30 cccb4bcd5730aeb9",
    "Ariel 30 46edbd17081f4bcf",
    "Titania 120 e504d3e211b7145a",
    "Proteus 30 05516baedd658102",
];

/// `old` with the lines of `new` in place of those that begin with the same words (all but a line's last one).
fn with<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<&'a str> {
    let of = |l: &'a str| l.split(' ').take_while(|w| !w.starts_with(|c: char| c.is_ascii_digit())).collect::<Vec<_>>();
    old.iter().map(|o| *new.iter().find(|n| of(n) == of(o)).unwrap_or(o)).collect()
}

/// A world from before the first ores lay near the start (`world::CLOSE_ORES`) keeps its ores where they were; all else is the same in both.
#[test]
fn an_older_world_keeps_its_ores() {
    let mut old = LOCKED;
    old[0] = "Terra 1920 14ffb8aa6991ac9f";
    let now = whole(engine::world::LIVELY);
    assert_eq!(now, old, "{now:#?}");
}

/// A world from before the small moons had their own ground (`world::LANDMARKS`) keeps every world as it was, block for block.
#[test]
fn an_older_world_keeps_its_moons() {
    let now = whole(engine::world::RISING_SEA);
    assert_eq!(now, BEFORE_LANDMARKS, "{now:#?}");
}
fn lines(gen: u8) -> Vec<String> {
    ground(256, gen).iter().map(|b| format!("{} {} {:016x}", b.0, b.1, b.2)).collect()
}

const LOCKED: [&str; 67] = [
    "Terra 1920 38deabd6456f846a",
    "Luna 120 700561fcf6cdc244",
    "Mars 480 fb926d8b445a5767",
    "Callisto 120 3df9454768c33403",
    "Venus 1920 4c0a09bbeeb4b1ad",
    "Mercury 270 0e41142f815659d9",
    "Io 120 e0223eb3946ecf74",
    "Europa 120 073647e0833f72c0",
    "Ganymede 270 51a5cca6196f682c",
    "Amalthea 30 05e021eb69d15f93",
    "Mimas 30 3c8a299e142a22ed",
    "Enceladus 30 acb3f249e2a1b93b",
    "Tethys 30 59119012ea4deb1c",
    "Dione 30 991dc17496608e9c",
    "Rhea 30 37d1ce90121c0167",
    "Titan 270 fd2175b86c893a05",
    "Iapetus 30 3cd70022cee50a23",
    "Hyperion 30 626c1ce52894bcf4",
    "Phoebe 30 5173d0019024a577",
    "Miranda 30 c75cb23d64cff57d",
    "Ariel 30 52351f40d38f2bac",
    "Umbriel 30 3e06c3e328e4afc5",
    "Titania 120 b091395fa0a2d29f",
    "Oberon 30 4eb54d01b3afaad5",
    "Puck 30 eeef107b935ed65e",
    "Triton 120 248a766203dc497f",
    "Proteus 30 d4eca118a0f56c6e",
    "Nereid 30 e16cdd0a66d4ceb9",
    "Pluto 30 9bf50bd57870e766",
    "Charon 30 17d48e7936fcb64a",
    "Ceres 30 18df0d879a036f0e",
    "Phobos 30 fafc2682133cd897",
    "Deimos 30 b3c8375b83f35be3",
    "Terra map 26 c60f55c35471d8be",
    "Luna map 105 a38e4e203c100510",
    "Mars map 203 385e821f2edc43b2",
    "Callisto map 303 85f1b8f1376cd42e",
    "Venus map 403 32b5aee5e5621a30",
    "Mercury map 502 ec55cb2389e904b8",
    "Io map 601 ef96fbbb3715e238",
    "Europa map 621 39bc8b76bd7f4569",
    "Ganymede map 641 74f90dbc6a3b3ca5",
    "Amalthea map 661 de4dce3f5a7e0120",
    "Mimas map 711 852d6e528bbebc34",
    "Enceladus map 721 0491836fff74d31e",
    "Tethys map 731 8f4022fd6780a691",
    "Dione map 741 ed9cdc15ca833694",
    "Rhea map 752 b4216eff833ad970",
    "Titan map 701 8119a530a4b65757",
    "Iapetus map 761 d042d1b7d7e7e727",
    "Hyperion map 771 e9017098973e8c6e",
    "Phoebe map 781 785b296fa1f440a4",
    "Miranda map 811 ad691a9dcf9837ae",
    "Ariel map 821 ec1f977e820b7fb9",
    "Umbriel map 831 62a841b0d1c2b7b5",
    "Titania map 841 e4dc9628cbb14ea3",
    "Oberon map 851 10d711952c0e1b51",
    "Puck map 861 cdb6be12732c7256",
    "Triton map 801 2231e8dd47833c38",
    "Proteus map 871 3e6276d9e59bb74d",
    "Nereid map 881 a4d6a8a2146b719b",
    "Pluto map 901 b287c1bc9fde3524",
    "Charon map 911 f713b1f28eab39fe",
    "Ceres map 921 06fc5644a0da166a",
    "Phobos map 931 d0d108b8dc4b2154",
    "Deimos map 941 4c6614ab9dac1fbb",
    "Terra cave lakes 6692 8258734ef1a85ff2",
];

const BEFORE_LANDMARKS: [&str; 61] = [
    "Terra 1920 14ffb8aa6991ac9f",
    "Luna 120 700561fcf6cdc244",
    "Mars 480 fb926d8b445a5767",
    "Callisto 120 963c6921bb126150",
    "Venus 1920 4c0a09bbeeb4b1ad",
    "Mercury 270 0e41142f815659d9",
    "Io 120 e0223eb3946ecf74",
    "Europa 120 073647e0833f72c0",
    "Ganymede 270 51a5cca6196f682c",
    "Amalthea 30 4ac475232a8c651d",
    "Mimas 30 ef3f1b77eabe6037",
    "Enceladus 30 acb3f249e2a1b93b",
    "Tethys 30 22a31772d42bfdec",
    "Dione 30 a71a8d75b2824e4e",
    "Rhea 30 29185def07b4c2c0",
    "Titan 270 fd2175b86c893a05",
    "Iapetus 30 29c55bd3c5d5039a",
    "Hyperion 30 aad8269936e24353",
    "Phoebe 30 c1cce9081b4ae73e",
    "Miranda 30 c75cb23d64cff57d",
    "Ariel 30 27b9ff0730362613",
    "Umbriel 30 9dcb0a469d90d517",
    "Titania 120 7219e554cb01230f",
    "Oberon 30 ddd4c692b7996223",
    "Puck 30 b305d23fdd574944",
    "Triton 120 248a766203dc497f",
    "Proteus 30 208601893cf6b903",
    "Nereid 30 eda2acbba266ed0b",
    "Pluto 30 9bf50bd57870e766",
    "Charon 30 17d48e7936fcb64a",
    "Ceres 30 18df0d879a036f0e",
    "Phobos 30 fafc2682133cd897",
    "Deimos 30 b3c8375b83f35be3",
    "Terra map 26 c60f55c35471d8be",
    "Luna map 105 a38e4e203c100510",
    "Mars map 203 385e821f2edc43b2",
    "Callisto map 302 7183b9bcd1d51110",
    "Venus map 403 32b5aee5e5621a30",
    "Mercury map 502 ec55cb2389e904b8",
    "Io map 601 ef96fbbb3715e238",
    "Europa map 621 39bc8b76bd7f4569",
    "Ganymede map 641 74f90dbc6a3b3ca5",
    "Mimas map 711 852d6e528bbebc34",
    "Enceladus map 721 0491836fff74d31e",
    "Tethys map 731 8f4022fd6780a691",
    "Dione map 741 ed9cdc15ca833694",
    "Rhea map 751 8d246e8bbcbf3c23",
    "Titan map 701 8119a530a4b65757",
    "Iapetus map 761 d042d1b7d7e7e727",
    "Miranda map 811 ad691a9dcf9837ae",
    "Ariel map 821 ec1f977e820b7fb9",
    "Umbriel map 831 62a841b0d1c2b7b5",
    "Titania map 841 e4dc9628cbb14ea3",
    "Oberon map 851 10d711952c0e1b51",
    "Triton map 801 2231e8dd47833c38",
    "Pluto map 901 b287c1bc9fde3524",
    "Charon map 911 f713b1f28eab39fe",
    "Ceres map 921 06fc5644a0da166a",
    "Phobos map 931 d0d108b8dc4b2154",
    "Deimos map 941 4c6614ab9dac1fbb",
    "Terra cave lakes 6692 8258734ef1a85ff2",
];

/// A world from before the solar system (`world::PLANETS`) keeps its six worlds, their ground and their trees, block for block.
#[test]
fn an_older_world_keeps_its_ground() {
    let now = lines(engine::world::SAME_MATHS);
    assert_eq!(
        now,
        [
            "Terra 1920 75c1719d5007cda1",
            "Luna 120 700561fcf6cdc244",
            "Mars 480 fb926d8b445a5767",
            "Callisto 120 bc199ee6f9f17e0d",
            "Venus 1920 76bd27920d51b94f",
            "Mercury 270 0e41142f815659d9",
        ]
    );
}

/// Every body's caves, to the last bit of their numbers.
fn caves(gen: u8) -> Vec<String> {
    let w = World::baked_warp(1536, 384, 7, 0.0, gen);
    w.bodies
        .iter()
        .filter(|b| !b.caves.is_empty())
        .map(|b| {
            let mut h = std::hash::DefaultHasher::new();
            format!("{:?}", b.caves).hash(&mut h);
            format!("{} {} {:016x}", b.name, b.caves.len(), h.finish())
        })
        .collect()
}

/// A world from before the other worlds' great caves (`world::LANDMARKS`) keeps the caves it was made with, on every body.
#[test]
fn an_older_world_keeps_its_caves() {
    let now = caves(engine::world::LANDMARKS - 1);
    assert_eq!(now, OLD_CAVES, "{now:#?}");
}
const OLD_CAVES: [&str; 5] = [
    "Terra 12797 8d3e0d27e2a6f44f",
    "Mars 173 25181947ad2a20bb",
    "Mercury 1305 4e594052233515c0",
    "Io 62 4eee13707db56f46",
    "Europa 155 39cbda07a02dd2a8",
];

/// A new world's, the same on every system (see `a_new_world_is_the_same_on_every_system`).
#[test]
fn a_new_worlds_caves_are_the_same_on_every_system() {
    let now = caves(engine::world::GENERATION);
    assert_eq!(now, with(&NEW_CAVES, &FALLEN_CAVES), "{now:#?}");
    let older = caves(engine::world::CLOSE_ORES);
    assert_eq!(older, NEW_CAVES, "a world of the generation before: {older:#?}");
}
/// What generation 42 (`world::KIND_START`) has other than `NEW_CAVES`; and Europa of 44, chasms for halls.
const FALLEN_CAVES: [&str; 3] = [
    "Europa 1238 68c095b4d5175a59",
    "Luna 5712 3e71e07b6baf49eb",
    "Io 2855 66b6d33097ca549a",
];
const NEW_CAVES: [&str; 10] = [
    "Terra 12797 8d3e0d27e2a6f44f",
    "Luna 5712 0d9dbdb3aff0b40e",
    "Mars 3567 335f0ac0e1e84fbb",
    "Mercury 1305 4e594052233515c0",
    "Io 2855 340c3711550de0ce",
    "Europa 1405 f436438a4721ab05",
    "Ganymede 14851 9a582b51d185a5ea",
    "Triton 3918 ea8979af94de2910",
    "Proteus 248 9ae1e12a5837ce2c",
    "Pluto 181 64f36fe3479b8da6",
];

/// A world from before the plumes (`world::PLUMES`) keeps the Venus it was made with.
#[test]
fn an_older_world_keeps_its_venus() {
    let w = World::baked_warp(1536, 384, 7, 0.0, engine::world::SAME_MATHS);
    let m = w.bodies.iter().find(|b| b.name == "Venus").unwrap().map().unwrap();
    assert_eq!((m.version, format!("{:016x}", m.hash)), (402, "64c9c8e6e98be301".into()));
}

/// A world from before the steep rivers fell (`bake::BEFORE_FALLS`) keeps the Terra map it was made with, and no river of it falls.
#[test]
fn an_older_world_keeps_its_rivers() {
    let w = World::baked_warp(1536, 384, 7, 0.0, engine::world::SAME_MATHS);
    let m = w.bodies[0].map().unwrap();
    assert_eq!((m.version, format!("{:016x}", m.hash)), (25, "88eb0a3b4857586d".into()));
    assert!(w.bodies[0].fall_sites(0).is_empty());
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

/// What a chunk of the airless moons costs with their standing shapes and before them, µs, the mean over the chunks at their
/// surface: `cargo test --profile play -p engine --test same_ground -- --ignored --nocapture what_a_moons_chunk_costs`.
#[test]
#[ignore]
fn what_a_moons_chunk_costs() {
    let run = |w: &World, name: &str| {
        let k = w.bodies.iter().position(|b| b.name == name).unwrap();
        let b = &w.bodies[k];
        let side = b.n / 32;
        let mut keys = Vec::new();
        for face in 0..6u8 {
            for (i, j) in (0..side).flat_map(|i| (0..side).map(move |j| (i, j))) {
                let z = b.first_air(b.col_height(face, i * 32 + 16, j * 32 + 16)) / 32;
                keys.extend((0..=1).map(|dz| Key { body: k as u16, face, level: 0, pos: IVec3::new(i, j, z + dz) }));
            }
        }
        // (its caves' and ores' tables are built by the first ones)
        let every = (keys.len() / 1500).max(1);
        keys.iter().step_by(every * 9).for_each(|&k| drop(generate(b, k, &[])));
        let t = std::time::Instant::now();
        let n = keys.iter().step_by(every).map(|&k| std::hint::black_box(generate(b, k, &[]))).count();
        t.elapsed().as_secs_f64() * 1e6 / n as f64
    };
    let of = |gen: u8| World::baked_warp(4096, 1024, 1, 0.0, gen);
    let (old, new) = (of(engine::world::LANDMARKS - 1), of(engine::world::LANDMARKS));
    for name in ["Callisto", "Umbriel", "Rhea", "Hyperion", "Puck", "Luna"] {
        let best = |w: &World| (0..3).map(|_| run(w, name)).fold(f64::MAX, f64::min);
        println!("{name}: {:.0} us a chunk before, {:.0} now", best(&old), best(&new));
    }
}
