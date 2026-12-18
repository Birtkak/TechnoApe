//! The Pillars of Simulation Engine: the game's world, meshing and streaming, with no window or GPU: the client and the server both use it.

/// `eprintln!` and `println!` for the engine, the server and the client: std's panic when the reader of the pipe has
/// gone, and the builds abort on a panic (bugs/2026-12-14_18-21-53-crash). A line nobody can read is dropped.
/// (a crate's own tests keep std's, whose output the test harness catches)
#[macro_export]
macro_rules! eprintln {
    ($($t:tt)*) => {
        if cfg!(test) { std::eprintln!($($t)*) } else { let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{}\n", format_args!($($t)*))); }
    };
}
#[macro_export]
macro_rules! println {
    ($($t:tt)*) => {
        if cfg!(test) { std::println!($($t)*) } else { let _ = std::io::Write::write_fmt(&mut std::io::stdout(), format_args!("{}\n", format_args!($($t)*))); }
    };
}

pub mod atmos;
pub mod bake;
pub mod balloon;
pub mod prof;
pub mod biomes;
pub mod blocks;
pub mod bodies;
pub mod belt;
pub mod boiler;
pub mod caves;
pub mod clutter;
pub mod cooling;
pub mod crash;
pub mod watchdog;
pub mod cut;
pub mod crack;
pub mod ore;
pub mod survey;
pub mod creatures;
pub mod edit;
pub mod fire;
pub mod events;
pub mod farm;
pub mod herds;
pub mod hydro;
pub mod fall;
pub mod fluids;
pub mod gas;
pub mod gravimeter;
pub mod furnace;
pub mod guides;
pub mod hand;
pub mod impact;
pub mod instruments;
pub mod interior;
pub mod items;
pub mod journal;
pub mod lightning;
pub mod lines;
pub mod liquid;
pub mod live;
pub mod map;
pub mod meteorites;
pub mod mesh;
pub mod models;
pub mod multiblocks;
pub mod net;
pub mod palette;
pub mod phys;
pub mod pipes;
pub mod power;
pub mod links;
pub mod shaft;
pub mod radiation;
pub mod rail;
pub mod recipes;
pub mod regolith;
pub mod rigid;
pub mod rock;
pub mod signs;
pub mod sky;
pub mod telescope;
pub mod snow;
pub mod stream;
pub mod structures;
pub mod textures;
pub mod thermal;
pub mod vitals;
pub mod warp;
pub mod waves;
pub mod weather;
pub mod world;
