//! The Pillars of Simulation Engine: the game's world, meshing and streaming, with no window or GPU: the client and the server both use it.

/// `eprintln!` and `println!` in the engine, server and client: a closed pipe must not panic
/// (bugs/2026-12-14_18-21-53-crash; builds abort on panic); unread lines are dropped. Tests keep std's.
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

pub mod airship;
pub mod alarms;
pub mod atmos;
pub mod attitude;
pub mod avatar;
pub mod bake;
pub mod balloon;
pub mod prof;
pub mod biomes;
pub mod blocks;
pub mod blueprint;
pub mod boat;
pub mod breakup;
pub mod bump;
pub mod bodies;
pub mod boost;
pub mod belt;
pub mod belts;
pub mod ringrocks;
pub mod rocks;
pub mod boiler;
pub mod boosts;
pub mod caves;
pub mod clutter;
pub mod comets;
pub mod cooling;
pub mod costs;
pub mod crash;
pub mod watchdog;
pub mod cut;
pub mod deep;
pub mod depths;
pub mod dials;
pub mod crack;
pub mod orbit;
pub mod ore;
pub mod output;
pub mod survey;
pub mod creatures;
pub mod dangers;
pub mod acidrain;
pub mod duststorm;
pub mod drone;
pub mod edit;
pub mod finds;
pub mod fire;
pub mod entry;
pub mod events;
pub mod factory;
pub mod farm;
#[cfg(test)]
mod harsh_tests;
pub mod herds;
pub mod hydro;
pub mod fall;
pub mod floods;
pub mod fluids;
pub mod gas;
pub mod geysers;
pub mod gravimeter;
pub mod grotto;
pub mod furnace;
pub mod guides;
pub mod hand;
pub mod hurricane;
pub mod impact;
pub mod instruments;
pub mod interior;
pub mod items;
pub mod journal;
pub mod landing;
pub mod launches;
pub mod leak;
pub mod liftoff;
pub mod lightning;
pub mod lines;
pub mod liquid;
pub mod methane;
pub mod mirror;
pub mod mist;
pub mod live;
pub mod map;
pub mod megafactory;
pub mod meteorites;
pub mod mesh;
pub mod models;
pub mod multiblocks;
pub mod needs;
pub mod net;
pub mod notice;
pub mod overlay;
pub mod palette;
pub mod people;
pub mod phys;
pub mod pipes;
pub mod pods;
pub mod power;
pub mod lineup;
pub mod links;
pub mod shaft;
pub mod ship;
pub mod quakes;
pub mod radiation;
pub mod rail;
pub mod recipes;
pub mod regolith;
pub mod rigid;
pub mod robots;
pub mod rover;
pub mod rock;
pub mod signal;
pub mod signs;
pub mod site;
pub mod starts;
pub mod rules;
pub mod same;
pub mod sky;
pub mod telescope;
pub mod snow;
pub mod stream;
pub mod strikes;
pub mod stores;
pub mod tally;
pub mod structures;
pub mod tether;
pub mod swell;
pub mod textures;
pub mod thermal;
pub mod transfer;
pub mod trim;
pub mod vents;
pub mod vitals;
pub mod voyage;
pub mod warp;
pub mod waves;
pub mod weather;
pub mod whirl;
pub mod world;
pub mod yardframe;
