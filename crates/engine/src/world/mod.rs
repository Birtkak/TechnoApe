//! Terrain: bodies on the equi-angular cube-sphere grid (ADR 0003), generated from the seed, plus a sparse
//! edit map. A block is (face, column i, column j, layer); layers are geometric shells, so blocks stay cubic.
use crate::same::Same;
use crate::bake::{life, Map};
use crate::biomes::{REACH, ROWS, SPACING, TALLEST};
use crate::blocks::{AIR, BLOCKS};
use crate::rock::{Rock, ROCKS};
use crate::bodies::{Generator, Row, BODIES};
use crate::interior::Interior;
use crate::liquid::{Col, Ground, Liquids, OPEN, TILE, U};
use crate::sky::{Pose, Sky};
use fastnoise_lite::{FastNoiseLite, FractalType, NoiseType};
use glam::{DQuat, DVec3, IVec3};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::f64::consts::{FRAC_PI_2, PI};
use std::sync::Arc;
mod body;
mod heights;
mod city;
mod monolith;
pub use city::{City, Mend, Stuff, BEDS, HALL, HOMES, LOT, MENDED, WORKS, WORKS_SIZE};
pub use monolith::{Monolith, WIDE as MONOLITH_WIDE};
pub use heights::{CEILING_RAISED, FAR_COVER, FLAT_CANOPY};
mod ceiling;
pub use ceiling::Ceiling;
mod solid;
pub use solid::*;
mod frames;
pub use frames::{lazy_row, unmade_row, UNMADE};
mod reach;
pub(crate) use reach::Reach;
mod edits;
mod lights;
pub use lights::Lights;
mod far;
mod water;
mod falls;
pub mod tide;
pub mod weight;
pub use falls::{FallSite, FALL_WORK};
pub use water::*;
mod generate;
pub use generate::*;
mod volcano;
pub use volcano::{Chamber, Crater, Stage, BARE, BOMBS};
mod felt;
pub use felt::{operative, ray_dir, Dust, Felt, Rays, FELT_AT, FRAME_PROBES, RAYS, RAY_CELLS, RAY_REACH, S0, SIGMA};
mod ground;
mod pools;
mod shell_sea;
pub use shell_sea::Spans;
#[cfg(test)]
pub(crate) use body::fibonacci;

pub const BLOCK: f64 = 1.0;
/// The planet's sea lies this far under its nominal radius (ADR 0020); the continents decide how much of it
/// is sea (ADR 0021).
pub const SEA_DEPTH: f64 = 4.0;
/// Beds under water (ADR 0086, `Body::bed`): ground steeper than this (rise over run, across the map's cells)
/// is bare rock under any water: past sediment's angle of repose, about 35 degrees, nothing settles.
pub const BED_STEEP: f64 = 0.7;
/// Dry alpine ground steeper than this on the map (rise over run, about 50 degrees: the steepest quarter of the
/// heights on the 4 km planet) is the province's bare rock: crags (ADR 0327).
pub const ALPINE_CRAG: f64 = 1.2;
/// A river falling this much a metre or more runs fast enough to leave gravel; under BED_SLOW it drops clay,
/// as it does BED_DEEP_RIVER metres down.
pub const BED_RAPID: f64 = 0.01;
pub const BED_SLOW: f64 = 0.002;
pub const BED_DEEP_RIVER: f64 = 2.0;
/// A lake's shallows are sand to this depth, its middle clay; the sea's beach and shelf sand to BED_SHELF, mud on
/// clay further out.
pub const BED_SHALLOW_LAKE: f64 = 1.5;
pub const BED_SHELF: f64 = 8.0;
/// Fresh water shallower than this over land whose band is dirt lies on that soil: a pond's edge, and a stream
/// carrying under BED_STREAM m^2/s a metre of its width.
pub const BED_SOIL: f64 = 0.5;
pub const BED_STREAM: f64 = 0.05;
/// The share of the planet's surface the continents leave to the sea (ADR 0021).
pub const OCEAN: f64 = 0.55;
pub const CS: i32 = 32; // cells per chunk edge
pub const P: usize = 34; // padded edge
/// No generated surface lies farther than this from a body's radius (m), plants included: a baked planet's
/// stretched peaks (350 m on the 4 km planet, ADR 0105; 140 before) and its tallest tree.
pub const AMP: f64 = 400.0;
/// The noise land's bound (ADR 0021), AMP before ADR 0043.
const NOISE_AMP: f64 = 80.0;
/// The deepest a baked sea floor lies under the sea level, metres: the bake's 60 m would reach `r0`.
const FLOOR: f64 = CRUST - SEA_DEPTH - 4.0;
/// The coast's cliff (ADR 0222, `Body::cliff`): its face stands where the map's smooth ground is this many metres over
/// the sea; how open the sea is is read from the map blurred over `CLIFF_BLUR` m, all of it where the blurred ground
/// lies `CLIFF_SEA` m or more under the sea, none at `CLIFF_LAND` or over.
const CLIFF_FOOT: f64 = 0.3;
const CLIFF_BLUR: f64 = 128.0;
const CLIFF_SEA: f64 = -8.0;
const CLIFF_LAND: f64 = 0.0;
/// How far under a natural cliff's foot (metres of the smooth ground) its scree reaches.
const SCREE: f64 = 0.5;
/// How far out from a fall's lip its face is weathered back (`Body::sill_face`), columns.
const FACE_REACH: i32 = 4;
/// Biome borders and ground patches wander by about this many columns (ADR 0043).
const JITTER: f64 = 6.0;
/// A ground patch is about this many columns across.
const PATCH: f64 = 3.0;
/// The relief of a body without continents (the moon): +-30 m of hills.
const HILLS: f64 = 30.0;
pub const CRUST: f64 = 64.0;
/// How deep the ground goes (W4, ADR 0063): at least this far under the radius.
pub const DEEP: f64 = 192.0;
/// The mantle's rock is asked for only under this many metres over `DEEP` (`Body::rock`): the crust's floor
/// rises about 40 m under the hottest rift, so above this it is crust everywhere.
pub const MANTLE_LIFT: f64 = 64.0;
/// One atmosphere, MPa, and fresh water's density, kg/m3 (`Body::pressure`).
pub const ATM: f64 = 0.101_325;
pub const WATER_DENSITY: f64 = 1000.0;
/// The width of the slow wave on the mantle's boundaries, metres (`Rock::wobble`).
const WOBBLE_M: f64 = 600.0;

/// The layers under the old 64 m `CRUST` on a body of `n` columns per face edge, so the crust is `DEEP` m: on
/// one big enough to keep half its radius (Terra, and Luna from the 4 km planet up), else none. Every layer
/// above keeps its radius and gains this in index (saves of version 8 and older shift their cells).
pub fn deep_layers(n: i32) -> i32 {
    let radius = n as f64 * BLOCK / (2.0 * PI / 3.0).sqrt();
    if radius < 4.0 * DEEP {
        return 0;
    }
    // layers thin with depth: whole ones down to DEEP
    let old = radius - CRUST;
    (-(1.0 - (DEEP - CRUST) / old).ln_same() / (1.0 + BLOCK / radius).ln_same()).ceil() as i32
}

/// The layers of the mantle (ADR 0152, step 1) under the crust's `DEEP` m on a body of `n` columns per face edge
/// that has a deep crust (`deep_layers`), else none: the same grid carried on down to about its core's top, `core`
/// of its radius (`Interior::core_share`; R/sqrt 2 on Terra), a whole number
/// of `MANTLE_STEP` layers, so the coarse levels' chunks and cells stand on the layers they stood on before the
/// mantle and a deep world's surface is drawn as an old one's (1280 on the 4 km planet, 4 m under R/sqrt 2).
pub const MANTLE_STEP: i32 = 256;

/// A new world's generation (`Body::gen`): 1 the mantle and the caves by rock (ADR 0152, 0159), 2 the arcs'
/// basalt flows and lava tubes as one round passage (ADR 0160-generation-number-and-arc-basalt), 3 dry karst in
/// the basins' limestone in place of ADR 0063's worm (0161-karst-caves), 4 Luna's rock field (0165-bake-stages:
/// anorthosite highlands, mare basalt over anorthosite in the maria; Terra as at 3), 5 Mars, the third body
/// (`bodies::Row::since`; Terra and Luna as at 4), 6 the gas giant, the fourth (step 6a; the three as at 5),
/// 7 desert-specific gentler hills (all bodies carry generation 7; only Terra's map version changes).
pub const GENERATION: u8 = SWARM_20;
/// The generation of real gravity (ADR 0181): every body's pull from its own mass (Luna of the Moon's make-up,
/// `bodies::Row::makeup_at`), periods by Kepler's law, the sun's mass from its row,
/// water by its body's pull, and Terra's map baked over that year. Earlier worlds keep it all as it was.
pub const REAL: u8 = 8;
/// The generation of the deep grid on every body (the developer, 2026-11-23: "everything gets a deep grid"): every
/// body with blocks big enough for the deep crust, not the home alone, has its grid carried down to its core's top
/// (`Body::with_mantle`); a liquid core is a metal sea under it, a solid one a closed floor of metal.
pub const DEEP_BODIES: u8 = 9;
/// The generation of the conformal grid (ADR 0131, the developer's 2026-11-15 choice, the default from 2026-11-24):
/// every body's block grid is warped by the table (`Body::warp` 1), so block tops are square but near the cube's 8
/// corners. A world of an earlier generation keeps the equi-angular grid to the bit (`grid_warp`).
pub const CONFORMAL: u8 = 13;
/// The generation of rivers that widen with what they drain (ADR 0295): a spring 1 block, the largest 20 to 30 m
/// (map version 18, the same bake as 17). A world of generation 26 plays on a map of version 17.
pub const WIDE_RIVERS: u8 = 27;
/// The generation of the 8 km planet's land scaled with it (ADR 0320, bugs/2026-11-30_18-30-59): 48 fine erosion
/// steps and the gentle rise as wide as the planet (map version 19; the same land up to 4 km). A world of generation 27
/// plays on a map of version 18.
pub const SCALED_LAND: u8 = 28;
/// The generation of the island chains (ADR 0328): hotspot islands in the open ocean (map version 20). A world of
/// generation 28 plays on a map of version 19.
pub const ISLES: u8 = 29;
/// The generation of swamps that stand in water, pools 1 to 4 m deep (`bake::swamp`, map version 21). A world of
/// generation 29 plays on a map of version 20.
pub const SWAMPS: u8 = 30;
/// The generation whose climate is baked over half the year (ADR 0456, `bake::land::Params::half_year`, map version
/// 22): the same climate in the mean, another world of a seed. A world of generation 30 plays on a map of version 21;
/// generation 31 plays on version 22.
pub const SHORT_YEAR: u8 = 31;
/// Desert hills are gently relaxed after biome selection (Terra's map version 23). Earlier generations keep
/// their original terrain and play on the version 22 bake.
pub const DESERT_HILLS: u8 = 32;
/// The generation of the deep water table (ADR 0461, the developer 2026-12-12: "ease up on the water table too"): the table
/// lies at least `ground::DEEP_DRY` under the ground away from open water and wetland, and caves are made dry. (The
/// desert hills' own number: the same day.)
pub const DEEP_TABLE: u8 = 32;
/// The generation of the water table solved coarse to fine (ADR 0465, Terra's map version 24). A world of generation
/// 32 plays on a map of version 23.
pub const NESTED_WATER: u8 = 33;
/// Venus, the sixth body, under a real air of 92 bar (`bodies::Row::since`, `bake::venus`); the others as at 33.
pub const VENUS: u8 = 34;
/// The generation Mercury came in (`data/bodies.toml`): the ground of every other body as generation 34 left it.
pub const MERCURY: u8 = 35;
/// The generation of the monolith on the home (`monolith`): every body's ground as at `MERCURY` but where it stands.
pub const MONOLITH: u8 = 36;
/// The generation of maths that rounds the same on every system (`crate::same`): a seed's maps are the same bytes on Windows
/// and Linux (Terra's version 25, every other body's next one). Earlier worlds keep the maps their own system's maths baked.
pub const SAME_MATHS: u8 = 37;
/// The generation of the whole solar system (the developer, 2026-12-23: "all the planets and moons from the solar system"):
/// thirty more bodies, some with a least pull (`Makeup::pull`), a lean (`Row::tilt`) or an orbit of their own; and a
/// moon's sphere of influence holds the space a ship uses round it (`World::soi`). The ground of the rest as before.
pub const PLANETS: u8 = 38;
/// The generation of the plumes under Venus's crust (`bake::venus`): every other body's ground as at `SAME_MATHS`.
pub const PLUMES: u8 = 38;
/// The generation fruit trees grow wild from (`since` in data/biomes.toml), one with `PLUMES` and the whole solar system: Terra's map and its other trees as at 37.
pub const ORCHARDS: u8 = 38;
/// The generation of small lakes on the floors of the home's caves (`pools`); every map and cave as without them. It shares
/// the number with `PLUMES`: they came the same night.
pub const CAVE_LAKES: u8 = 38;
/// The generation of a sea that stands where its water puts it (`tide`): every body's ground as at `PLANETS`. In an older world the sea keeps its level.
pub const RISING_SEA: u8 = 39;
/// The generation of bodies that pull with the mass they have left (`weight`), one with `RISING_SEA`.
pub const COUNTED_MASS: u8 = 39;
/// The generation of the small moons' own ground (`bake::small`; hills of noise before, `bodies::Row::hills`), Callisto's spires
/// (`bake::icy`), Rhea's cliffs, and formations of ice and stone standing on the airless worlds (`biomes::Shape::stone`);
/// and the caves of the other worlds (`caves::hollows`), with the trenches under Europa's sea (`caves::Shape::Abyss`).
pub const LANDMARKS: u8 = 40;
/// The generation of worlds that turn, lean and crack as the real ones (the developer, 2026-12-24: "all moons and planets also get
/// their relevant atmospheres, tectonics actions, magnetic field, rotation etc"): `bodies::Later`, and the
/// marked faults (`vents::faults`). Every body's ground as at `PLANETS`.
pub const LIVELY: u8 = 40;
/// The generation of a first tin vein, bog iron and lead pocket near the start (`ore::Kind::near_since`; the developer, 2026-12-24).
/// The ground itself is as at `LIVELY`.
pub const CLOSE_ORES: u8 = 41;
/// The generation of a first malachite near the start (`ore::Kind::near_since`) and a start chosen away from cold hills (`bake::start`; the developer,
/// 2026-12-25). Whatever else changes the ground of a new world in the same round asks for this number too.
pub const KIND_START: u8 = 42;
/// The generation of one sea under all of Europa's ice (`shell_sea`; the developer, 2026-12-25: "i cannot find underground oceans on europa", "a couple super small ones").
pub const SHELL_SEA: u8 = SWARM_1;
/// The generation whose iron craters on Luna hold iron and nickel a pick takes (`Body::struck_iron`), one with `KIND_START`.
pub const IRON_CRATERS: u8 = 42;
/// The generation of the second round of 2026-12-26 (43 was handed over with the ground of `KIND_START`). It is handed over: ask for `SWARM_20`.
pub const SWARM_1: u8 = 44;
/// The generation of the third round of 2026-12-26, handed over with the ground of `SWARM_1`: ask for `SWARM_20`.
pub const SWARM_2: u8 = 45;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_3: u8 = 46;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_4: u8 = 47;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_5: u8 = 48;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_6: u8 = 49;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_7: u8 = 50;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_8: u8 = 51;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_9: u8 = 52;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_10: u8 = 53;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_11: u8 = 54;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_12: u8 = 55;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_13: u8 = 56;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_14: u8 = 57;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_15: u8 = 58;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_16: u8 = 59;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_17: u8 = 60;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_18: u8 = 61;
/// Handed over as the round before: ask for `SWARM_20`.
pub const SWARM_19: u8 = 62;
/// The generation of the round open now: the ground is as at `SWARM_19` until something asks for it. Who changes new worlds' ground
/// in that round names a constant of its own, equal to this one, and asks for that, so one that comes too late moves to the next number by itself.
pub const SWARM_20: u8 = 63;
/// The generation of more vents on Venus and more moving faults and cracks on the other worlds (`vents::on`, `quakes::Row::more`; the developer, 2026-12-26:
/// "is environment on alien worlds harsh enough"). They are marked from the start, so an older world keeps what it has.
pub const HARSH: u8 = SWARM_1;
/// The generation of clay under the sand and soil of every bed (`Body::bed`): before it, clay lay only in slow rivers, deep lakes and swamps, 107 and
/// 268 m from the start in two of nine worlds whose nearest water was the sea, and without clay there is no crucible.
pub const CLAY_BEDS: u8 = SWARM_12;
/// The block grid's warp of a world of generation `gen` (`Body::warp`): the save and the welcome carry the
/// generation, so the grid follows from it.
pub fn grid_warp(gen: u8) -> f64 {
    if gen >= CONFORMAL { 1.0 } else { 0.0 }
}

/// The home's year in a world of generation `gen` whose home has `planet_n` columns and its moon its row's,
/// seconds: the sky's own (built without a map), which the bake runs its climate over (`bake::Map::year`).
pub fn year_of(planet_n: i32, gen: u8) -> f64 {
    World::with_grid(planet_n, crate::bodies::moon_columns(planet_n), 0, None, None, 0.0, gen).sky.year
}

/// The flat world's generation (the developer, 2026-12-09: "a super smooth world creation option where everything is
/// just smooth and in layers, no mountains and clutter getting in the way", for tests and views): Terra on
/// `bake::flat`, one height everywhere, grass over dirt over rock, no cave, ore, plant, clutter, sea or river; every
/// other rule as the newest generation's (a rule asks `gen >=`, and this is past them all). Not a step in the line:
/// a flat world stays flat.
pub const FLAT: u8 = u8::MAX;

/// The Indigenti's world (`city`, docs/design/indigenti-world.md "The first piece"): the flat world's ground under a ruined city, with its own
/// two bodies (`bodies::of`) and a sky that stands still, the sun on the horizon (`sky::Sky::held`). As `FLAT` no step in the line.
pub const CITY: u8 = u8::MAX - 1;

/// The oldest generation still played (ADR 0470, the developer 2026-12-15: "yes drop older versions"): Terra's maps of
/// versions 1 to 17 and the worlds before this generation are no longer made or read. What came in before it holds in
/// every world. Only the grid (`CONFORMAL`, `DEEP_BODIES`) and gravity (`REAL`) still ask for less: the tests' bare
/// worlds of generation 0 stand on the plain grid without a mantle.
pub const OLDEST: u8 = WIDE_RIVERS;

/// Refuses a world of a generation newer than this build's (it would generate other ground under the edits), and one
/// older than `OLDEST` (its maps are no longer baked).
pub fn known_generation(gen: u8) -> Result<u8, String> {
    if gen == FLAT || gen == CITY || (OLDEST..=GENERATION).contains(&gen) {
        Ok(gen)
    } else if gen < OLDEST {
        Err(format!("made by an older build: generation {gen} is no longer played"))
    } else {
        Err(format!("this world is generation {gen}, this build knows up to {GENERATION}: update the game"))
    }
}
pub fn mantle_layers(n: i32, core: f64) -> i32 {
    let deep = deep_layers(n);
    if deep == 0 {
        return 0;
    }
    let radius = n as f64 * BLOCK / (2.0 * PI / 3.0).sqrt();
    let lnq = (1.0 + BLOCK / radius).ln_same();
    let floor = (radius - CRUST) * (-lnq * deep as f64).exp_same();
    ((floor / (radius * core)).ln_same() / lnq / MANTLE_STEP as f64).round() as i32 * MANTLE_STEP
}

/// FxHash-style hasher for the maps keyed by chunks and cells: SipHash cost a third of the streamer's selection
/// time, and every block lookup goes through `World::edits`.
#[derive(Default)]
pub struct Fx(u64);
impl Hasher for Fx {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        for x in b {
            self.write_u64(*x as u64);
        }
    }
    fn write_u8(&mut self, v: u8) {
        self.write_u64(v as u64)
    }
    // a body (u16 since ADR 0355) hashes as the byte it was: maps keyed by blocks keep their order, and with it the
    // ground generated from them
    fn write_u16(&mut self, v: u16) {
        self.write_u64(v as u64)
    }
    fn write_i32(&mut self, v: i32) {
        self.write_u64(v as u32 as u64)
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}
pub type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;

/// FNV-1a: stable across runs, builds and compiler versions, so a hash can be stored next to a replay (ADR 0011).
pub fn fnv(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}
pub const FNV0: u64 = 0xcbf29ce484222325;

fn fnv_ivec(h: u64, p: IVec3) -> u64 {
    [p.x, p.y, p.z].iter().fold(h, |h, c| fnv(h, &c.to_le_bytes()))
}
/// Builds may rise this far above the highest terrain and still be streamed.
pub const BUILD_HEADROOM: f64 = 16.0;
/// Border walls reach this many cells under the surface (see `generate`).
pub const SKIRT: usize = 2;

const fn v(x: i32, y: i32, z: i32) -> IVec3 {
    IVec3::new(x, y, z)
}
/// [face][n, s, t]: the face normal and its two in-face axes, s x t = n. Columns i run along s, j along t.
pub const AX: [[IVec3; 3]; 6] = [
    [v(1, 0, 0), v(0, 1, 0), v(0, 0, 1)],
    [v(-1, 0, 0), v(0, 0, 1), v(0, 1, 0)],
    [v(0, 1, 0), v(0, 0, 1), v(1, 0, 0)],
    [v(0, -1, 0), v(1, 0, 0), v(0, 0, 1)],
    [v(0, 0, 1), v(1, 0, 0), v(0, 1, 0)],
    [v(0, 0, -1), v(0, 1, 0), v(1, 0, 0)],
];

/// Column (i, j) of a face with `n` columns per edge, folded onto the neighbouring face when it lies outside.
/// Only one of i, j may be outside: the diagonal across a cube corner does not exist (it gets some valid cell).
pub fn fold(face: usize, i: i32, j: i32, n: i32) -> (usize, i32, i32) {
    if (0..n).contains(&i) && (0..n).contains(&j) {
        return (face, i, j);
    }
    let [nn, s, t] = AX[face];
    // cell centre as an integer point on the cube of half-size n; the part past the edge bends down the side
    let (a, b) = (2 * i + 1 - n, 2 * j + 1 - n);
    let p = if a.abs() > n {
        s * a.signum() * n + nn * (2 * n - a.abs()) + t * b.clamp(1 - n, n - 1)
    } else {
        t * b.signum() * n + nn * (2 * n - b.abs()) + s * a
    };
    let f = (0..6).find(|f| AX[*f][0].dot(p) == n).unwrap();
    (f, (AX[f][1].dot(p) + n - 1) / 2, (AX[f][2].dot(p) + n - 1) / 2)
}

/// Column (i, j) of `face` in the grid of `g`, a face next to it, carried on over their seam: `fold`'s inverse,
/// past one edge of `g` (ADR 0100).
pub fn unfold(g: usize, face: usize, i: i32, j: i32, n: i32) -> (i32, i32) {
    let [nf, s, t] = AX[face];
    let p = nf * n + s * (2 * i + 1 - n) + t * (2 * j + 1 - n);
    let k = AX[g][0].dot(p);
    // the part of the side face below g's edge bends up into g's plane, past the edge
    let q = p + (AX[g][0] + nf) * (n - k);
    ((AX[g][1].dot(q) + n - 1).div_euclid(2), (AX[g][2].dot(q) + n - 1).div_euclid(2))
}

/// A ball of air in the ground, in a face's grid: `at` is (column i, column j, layer), `r` in blocks. A kind's
/// (`data/caves.toml`) may stretch it: `h` layers up and down instead of `r` (a fissure's tall slot), and cut
/// flat `floor` layers under its middle (a tube's floor); a plain ball has both `r` and `kind` `Cave::BALL`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cave {
    pub face: u8,
    pub at: DVec3,
    pub r: f64,
    pub h: f64,
    pub floor: f64,
    pub kind: u8,
}

impl Cave {
    /// ADR 0063's caves and Luna's: no row of `data/caves.toml`.
    pub const BALL: u8 = u8::MAX;
    pub fn ball(face: u8, at: DVec3, r: f64) -> Cave {
        Cave { face, at, r, h: r, floor: r, kind: Cave::BALL }
    }
    /// The layers [lo, hi) of column (i, j) it hollows, at layer 0 and up: the cells whose middle lies inside it.
    pub fn span(&self, i: i32, j: i32) -> Option<(i32, i32)> {
        let d2 = (i as f64 + 0.5 - self.at.x).powi_same(2) + (j as f64 + 0.5 - self.at.y).powi_same(2);
        if d2 >= self.r * self.r {
            return None;
        }
        // (h / r is 1 on a ball, to the bit)
        let hh = (self.r * self.r - d2).sqrt() * (self.h / self.r);
        let (lo, hi) = (((self.at.z - hh - 0.5).ceil() as i32).max(0), (self.at.z + hh - 0.5).floor() as i32 + 1);
        let lo = lo.max((self.at.z - self.floor - 0.5).ceil() as i32);
        (lo < hi).then_some((lo, hi))
    }
}

/// One footprint's cave spans by column (`Body::cave_cols`): the columns any cave hollows, sorted, each with
/// the start of its spans in `spans` (the next entry's start ends them; the last entry is an end mark), its
/// spans the union of every cave's there, sorted and disjoint: a tube's column holds some 190 balls' spans.
#[derive(Default)]
pub(crate) struct CaveCols {
    cols: Vec<(u16, u32)>,
    spans: Vec<(i32, i32)>,
}

impl CaveCols {
    /// Footprint (x, y)'s columns that any of `caves` hollows; None where none does.
    fn of<'a>(x: i32, y: i32, caves: impl Iterator<Item = &'a Cave>) -> Option<CaveCols> {
        let mut v: Vec<(u16, i32, i32)> = Vec::new();
        for c in caves {
            let r = c.r.ceil() as i32 + 1;
            let (ci, cj) = (c.at.x.floor() as i32 - x * CS, c.at.y.floor() as i32 - y * CS);
            for j in (cj - r).max(0)..=(cj + r).min(CS - 1) {
                for i in (ci - r).max(0)..=(ci + r).min(CS - 1) {
                    if let Some((lo, hi)) = c.span(x * CS + i, y * CS + j) {
                        v.push(((i + j * CS) as u16, lo, hi));
                    }
                }
            }
        }
        v.sort_unstable();
        let mut t = CaveCols::default();
        for (col, lo, hi) in v {
            match t.spans.last_mut() {
                Some(last) if t.cols.last().is_some_and(|c| c.0 == col) && lo <= last.1 => last.1 = last.1.max(hi),
                _ => {
                    if t.cols.last().is_none_or(|c| c.0 != col) {
                        t.cols.push((col, t.spans.len() as u32));
                    }
                    t.spans.push((lo, hi));
                }
            }
        }
        (!t.cols.is_empty()).then(|| {
            t.cols.push((u16::MAX, t.spans.len() as u32));
            t
        })
    }
    /// A whole footprint's `spans`, a column each in order, merged with the caves' of `on`.
    fn with(on: Option<&CaveCols>, spans: impl Iterator<Item = (i32, i32)>) -> CaveCols {
        let mut t = CaveCols { cols: Vec::with_capacity((CS * CS) as usize + 1), spans: Vec::with_capacity((CS * CS) as usize) };
        let mut here: Vec<(i32, i32)> = Vec::new();
        for (k, s) in spans.enumerate() {
            here.clear();
            here.extend(on.map_or(&[][..], |c| c.get(k as u16)));
            here.extend((s.0 < s.1).then_some(s));
            here.sort_unstable();
            t.cols.push((k as u16, t.spans.len() as u32));
            let first = t.spans.len();
            for &(lo, hi) in &here {
                match t.spans[first..].last_mut() {
                    Some(last) if lo <= last.1 => last.1 = last.1.max(hi),
                    _ => t.spans.push((lo, hi)),
                }
            }
        }
        t.cols.push((u16::MAX, t.spans.len() as u32));
        t
    }
    /// Digs column k's span whose floor is `level` or a step over it down to `lo`.
    fn dig(&mut self, k: u16, lo: i32, level: i32) {
        let n = self.cols[..self.cols.len() - 1].binary_search_by_key(&k, |c| c.0).expect("a column of a cave");
        let s = &mut self.spans[self.cols[n].1 as usize..self.cols[n + 1].1 as usize];
        s.iter_mut().find(|s| (level..=level + 1).contains(&s.0)).expect("its floor").0 = lo;
    }
    /// Column k's spans (k = di + dj CS inside the footprint).
    fn get(&self, k: u16) -> &[(i32, i32)] {
        match self.cols[..self.cols.len() - 1].binary_search_by_key(&k, |c| c.0) {
            Ok(n) => &self.spans[self.cols[n].1 as usize..self.cols[n + 1].1 as usize],
            Err(_) => &[],
        }
    }
}

/// The light a layer-0 cell open down to the metal sea gives (draft the metal sea): a warm lamp's, as strong as the lamp block (25 open cells at 3.0 burnt a 5 x 5 shaft white).
pub const CORE_LIGHT: [f32; 3] = [1.0, 0.66, 0.26];
/// The irons that fell from the sky: what an iron crater's lens and the lumps under it are of.
static FALLEN_IRON: std::sync::LazyLock<[u16; 2]> = std::sync::LazyLock::new(|| ["meteoric iron", "taenite"].map(|n| BLOCKS.id(n)));
/// A solid core's metal: layer 0 of a deep body without a metal sea (`Body::rock`).
pub(crate) static CORE_METAL: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("iron-nickel"));

pub struct Body {
    /// Its row's name in `data/bodies.toml`: Terra, Luna.
    pub name: String,
    /// Whether it has air (the sky's colour, ADR 0022).
    pub air: bool,
    /// A gas body (its row's `kind`, step 6a): no blocks. Its grid's numbers are only its radius's; every cell
    /// is air and takes no edit (`World::block`, `set_block`), its surface is its cloud tops (`height`), nothing
    /// streams it, and under its cloud tops is air (deep.rs) down to `World::gas_floor`.
    pub gas: bool,
    /// An icy body (its row's `kind`): its core is rock, not metal (`rock`'s floor).
    pub icy: bool,
    /// The body it circles (its row's `parent`, 0163-n-bodies); INERTIAL: the sun.
    pub parent: usize,
    /// How far out it circles its parent, centre to centre, metres (the sun's distance for one that circles the
    /// sun); and once in how many seconds (`sky::period`). The home's are the sky's.
    pub orbit: f64,
    pub period: f64,
    /// Its world's year (the home's period, `sky::Sky::year`), seconds: what its seasons and its plants' year
    /// turn by (`clutter::part`), so the mesher that has only the body has it.
    pub year: f64,
    /// Its turn in seconds, a whole fraction of `sky::PERIOD`, for one that circles the sun and is not home, from
    /// its row's `day` (0: it does not turn; the giant's bands turn in the client, so its pose does not).
    pub day: f64,
    /// For a moon with a `day` of its own that tumbles (`sky::Sky::free`): how far the axis it turns on leans, radians, and the seconds in which that goes round.
    pub tumble: Option<[f64; 2]>,
    /// How far its axis leans, radians, on one that circles the sun and is not home (its row's `tilt`); a moon's: the lean
    /// of the plane it circles in, off the ecliptic (`sky::INCLINATION`, or its row's `incline` off its tilted planet).
    pub lean: f64,
    pub centre: DVec3,
    /// Nominal surface radius: the mean block there is BLOCK wide.
    pub radius: f64,
    /// Columns per face edge: 32 * m * 2^root_level with a small m, so the chunk quadtree tiles the face.
    pub n: i32,
    pub root_level: u8,
    /// Radius of the bottom of layer 0. Nothing below it is stored, meshed or dug.
    pub r0: f64,
    /// Each layer is exp(lnq) times thicker than the one below.
    pub lnq: f64,
    /// The block grid's warp towards the conformal cube-sphere (a trial, ADR 0131; `warp.rs`): 0 today's
    /// equi-angular grid, to the bit; 1 square block tops everywhere. Set before the body is given its map.
    pub warp: f64,
    /// Layers 0..layers are streamed (terrain plus build headroom).
    pub layers: i32,
    /// The mantle's layers under the crust (ADR 0152; `with_mantle`): a new world's planet has `mantle_layers`,
    /// a body of a save from before and every other body none. Layer z here is layer z - mantle of the body
    /// without it, at the same radius.
    pub mantle: i32,
    /// The world's generation (ADR 0160-generation-number-and-arc-basalt): which generation rules its ground
    /// was made by, kept in its save and sent to every client. 0 the worlds before the mantle, 1 the mantle's
    /// (ADR 0154), `GENERATION` a new world's. A rule new in a generation asks `gen >=` it. Every body has its world's (before 4, the planet's alone was set).
    pub gen: u8,
    noise: FastNoiseLite,
    /// The sea level as a layer coordinate; generation fills every column lower than it with water.
    pub sea: Option<f64>,
    /// The liquid metal sea's level under the mantle as a layer coordinate (draft the metal sea): one level for the
    /// whole body, generated and stored nowhere, like `sea`; a body with a mantle has it at the bottom of layer 0.
    pub core: Option<f64>,
    /// What lies under its ground, from its row (0162-planet-interior): zones, mass, gravity, the weight of rock.
    pub interior: Interior,
    /// Continents and oceans (ADR 0021): the planet has them, the moon is all hills.
    land: Option<Box<Land>>,
    /// Where players start: the land nearest the +y pole (a direction from the centre).
    pub spawn: DVec3,
    /// What generation lays down: the top, the band under it, the rock below (block ids).
    pub ground: [u16; 3],
    /// Generated hollows in the ground (ADR 0062, 0063), in the order they were made: every reader asks
    /// `col_caves`, none looks here itself. Set with `set_caves`.
    pub caves: Vec<Cave>,
    /// The caves by (face, level-0 chunk x, y) of every footprint a ball reaches, with a column to spare.
    cave_tiles: FxMap<(u8, i32, i32), Vec<u32>>,
    /// Every column's cave spans, merged (`col_caves`), by the same footprints: made once in `set_caves`.
    cave_cols: FxMap<(u8, i32, i32), CaveCols>,
    /// The one sea under its ice, where a world has it so (`shell_sea`).
    shell_sea: Option<shell_sea::ShellSea>,
    /// The places over it where the ice is thinnest (`Body::broken_ice`), once asked.
    thin: std::sync::OnceLock<Vec<DVec3>>,
    /// The lakes on the caves' floors, their pits dug in `cave_cols` (`with_pools`).
    pools: pools::Pools,
    /// Ore bodies (ADR 0063), in the order they were made: their index is their id in the ledger. Every reader
    /// asks `ore_at` or `col_ores`. Set with `set_ores`.
    pub ores: Vec<crate::ore::OreBody>,
    ore_tiles: FxMap<(u8, i32, i32), Vec<u32>>,
    /// Each body's layers at most, [lo, hi]: a chunk outside them keeps its shortcuts (`generate`).
    ore_z: Vec<(f64, f64)>,
    /// The column heights of chunk footprints, shared by every consumer (ADR 0025, E).
    tiles: HeightCache,
    /// Its geysers (`geysers`): where its map has them, set with it.
    pub jets: Arc<[crate::geysers::Jet]>,
    /// What fills all of its ground under a level (Titan's methane, `bake::crusts::lakes`): the level as a layer coordinate and the fluid.
    pub lakes: Option<(f64, u8)>,
    /// The home's tower (`monolith`), from `MONOLITH` on.
    pub monolith: Option<Monolith>,
    /// The Indigenti's city, on the home of a `CITY` world.
    pub city: Option<City>,
    /// Impacts too wide for blocks (ADR 0351): the ground lowered in a bowl and raised in a rim round each
    /// (`Body::add_scar`), in every height made after; and whether each is dry (`Body::scar_dry`).
    scars: std::sync::RwLock<Vec<(Scar, bool)>>,
    /// The ground impacts melted (`Body::set_melt`).
    melts: std::sync::RwLock<Vec<Melt>>,
    /// A baked planet's map and the noise over it (ADR 0043); None: the noise land of ADR 0021.
    baked: Option<Box<Baked>>,
}

struct Baked {
    /// `Body::faults`.
    faults: Vec<DVec3>,
    map: Arc<Map>,
    /// `candidate` by (face, cx, cy), for lookups without a cached tile (the server's physics builds none);
    /// past `SPOTS` it is emptied.
    spots: std::sync::Mutex<FxMap<(u8, i32, i32), Option<Foot>>>,
    /// `river_quads`' level grid by chunk column (face, level, x, y): generated water, which edits never change,
    /// so a chunk meshed again after an edit looks nothing up; past `LEVEL_GRIDS` it is emptied.
    levels: std::sync::Mutex<FxMap<(u8, u8, i32, i32), Arc<Vec<Option<f64>>>>>,
    detail: FastNoiseLite,
    jitter: FastNoiseLite,
    /// The rock layers' folds (`rock_at`), frequency 1: sampled at metres over a province's wavelength.
    fold: FastNoiseLite,
    /// Each province's lava flow's cut on its noise (`Body::flow`); infinite without one.
    flow_cut: Vec<f32>,
    /// Its map's volcanoes in the grid (`Body::craters`; a map of version 9 on).
    craters: Vec<Crater>,
    /// The marked places where its crust erupts (`vents`).
    vents: Vec<crate::vents::Vent>,
    /// The valleys that flood and how high its lakes' waves run, each read off the map when first asked for (`floods`, `swell`).
    floods: std::sync::OnceLock<crate::floods::Floods>,
    swell: std::sync::OnceLock<Option<crate::swell::Swell>>,
    seed: u64,
}

/// No plant block stands higher than this over the ground of its own column, metres: the tallest plant on
/// ground up to 8 m higher a column out, which the map's 8 m spline never makes (the test checks the margin).
/// shortcut: a margin, not a bound; a cliff steeper than 8 under a crown would lose its leaves to physics.
pub const PLANT_TOP: f64 = (TALLEST + 2 + 8 * REACH) as f64;

/// Plant spots kept per body for lookups without a tile: about 2 MB.
const SPOTS: usize = 65536;
/// Level grids kept per body: 18 KB each, 9 MB at most (only chunks near a river or a lake get one).
const LEVEL_GRIDS: usize = 512;

/// A plant's place (ADR 0043): its kind (`biomes::ROWS.plants`), height in blocks, trunk column and the layer
/// of its foot, the first air over the ground there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foot {
    pub plant: usize,
    pub h: i32,
    /// The tree's own hash: where its limbs go, which leaves its crown lets fall (ADR 0092).
    pub v: u32,
    pub i: i32,
    pub j: i32,
    pub z: i32,
}

pub fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

/// A number in 0..1 from a hash.
pub fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// The surface radius of every column of a chunk's footprint with its padding (`generate`'s P x P), a pure
/// function of (face, level, x, y): the chunks stacked over it, its remeshes and its sea share one.
pub struct HeightTile {
    pub h: [f64; P * P],
    /// Each column's ground (`material`): the top, the band, the rock.
    pub g: [[u16; 3]; P * P],
    /// Far colour's spike (`FAR_COVER`): the leaves over each column that carries a canopy's cover, their place
    /// among the cutout blocks + 1 (`blocks::Registry::cutouts`); under no canopy the biome's patch
    /// (`biomes::Rows::far_code`), else 0.
    pub leaf: [u8; P * P],
    /// Each column's rock under the band (`rock::Rocks::at`).
    pub rock: [Rock; P * P],
    /// Plant blocks over the ground (level 0 of a baked planet; with far colour's spike the trees of levels 1 and 2
    /// too, in cells and cell layers of that level): (column, layer, block), by column then layer. They stand where
    /// the generated ground is air; an edit wins over them.
    pub plants: Vec<(u16, i32, u16)>,
    /// Each column's biome (0 on a planet with no map), and the trunks of the plants within `REACH` of the
    /// footprint (level 0 of a baked planet): what clutter asks (ADR 0082).
    pub biome: [u8; P * P],
    pub trees: Vec<(i32, i32)>,
    /// Of the heights as `f32`, for `generate`'s early-outs.
    pub min: f32,
    pub max: f32,
}

/// A chunk's columns as generation shows them from above (`Body::roofs`), `HeightTile`'s P x P with its padding: the
/// highest block's layer and what it is, the plants with the ground, and of its own CS x CS columns the generated water's top as
/// a layer coordinate (`f32::MIN`: none).
pub struct Roofs {
    pub z: [i32; P * P],
    pub block: [u16; P * P],
    pub water: [f32; CS as usize * CS as usize],
}

/// An impact's scar on a body's land (ADR 0351): a crater too wide to dig in blocks, made by reshaping the ground's
/// height, a simple crater's form: a paraboloid bowl `depth` deep to the rim `rim` over the old ground at `radius`
/// m from the middle (unit direction `dir` from the body's centre), the rim's blanket falling off as the cube of the
/// distance out to three radii (`impact::BLANKET`).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Scar {
    pub dir: DVec3,
    pub radius: f64,
    pub depth: f64,
    pub rim: f64,
}

impl Scar {
    /// How far from its middle it moves the ground, m along the surface: its blanket's edge.
    pub fn reach(&self) -> f64 {
        3.0 * self.radius.max(1.0)
    }
    /// What it adds to the ground `s` m along the surface from its middle.
    pub fn offset(&self, s: f64) -> f64 {
        let r = self.radius.max(1.0);
        if s < r {
            -self.depth + (self.depth + self.rim) * (s / r).powi_same(2)
        } else if s < 3.0 * r {
            self.rim * ((r / s).powi_same(3) - 1.0 / 27.0) * 27.0 / 26.0
        } else {
            0.0
        }
    }
}

/// Ground an impact melted (the molten world): everything within `reach` m along the surface of unit direction `dir`,
/// a crater's floor or a whole planet (`Melt::whole`). The blocks are worked out from it wherever the ground is made
/// (`Body::melt_ground`), so it is a few bytes to keep and to send whatever its size, and nothing of it is simulated.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Melt {
    pub dir: DVec3,
    pub reach: f64,
    /// How far it will reach: past `reach` while its front still runs round the body (`Melt::at`).
    pub end: f64,
    /// The world's time it melted at, s.
    pub born: f64,
    /// How far it has cooled (`Melt::stage_at`). A crater's floor all at once: `MAGMA`, `CRUSTED`, `COLD`. A whole
    /// planet's in `STEPS` steps, each place by its height (`Melt::stage_on`); at the last its seas are back.
    pub stage: u8,
}

/// What melted ground is at a place: a magma sea, a crust with glowing cracks, cold basalt.
pub const MAGMA: u8 = 0;
pub const CRUSTED: u8 = 1;
pub const COLD: u8 = 2;

/// What lies this many blocks under a melting planet's ground or deeper lives through it (the melt is 4 m deep), and an
/// ape under a roof there is out of its heat and foul air (`World::sheltered`).
pub const SAFE_M: i32 = 8;

/// Seconds after the strike a crater's floor is crusted over, and cold: half a day and three days. A taste default.
pub const CRUSTS_S: f64 = 900.0;
pub const COLD_S: f64 = 5400.0;

/// Seconds a melted planet takes to cool, 20 days (the developer's call), and the steps it does it in.
pub const COOL_S: f64 = 36_000.0;
pub const STEPS: u8 = 40;
/// Its lava seas stand this many layers over the old sea's level: they fill the low land.
pub const LAVA_RISE: f64 = 8.0;
/// Metres over the lava seas from which the ground cools soonest.
const PEAK_M: f64 = 150.0;
/// Steps a place cools sooner or later than its height says: the crust spreads in patches.
const WANDER: f64 = 1.6;

/// Seconds a world-melting strike's front takes to the far side of the body. A taste default: time to run for a cellar.
pub const FRONT_S: f64 = 40.0;

impl Melt {
    /// A crater's floor: `reach` m, all of it at once.
    pub fn sheet(dir: DVec3, reach: f64, born: f64) -> Melt {
        Melt { dir, reach, end: reach, born, stage: 0 }
    }
    /// All of a body `radius` m in radius, from the strike's `reach` m on as its front runs (`FRONT_S`).
    pub fn whole(dir: DVec3, radius: f64, reach: f64, born: f64) -> Melt {
        Melt { dir, reach, end: radius * 4.0, born, stage: 0 }
    }
    /// Whether it is a whole planet's (of `radius` m), not a crater's floor.
    pub fn is_whole(&self, radius: f64) -> bool {
        self.end > radius * std::f64::consts::PI
    }
    /// Whether it has cooled as far as it does.
    pub fn done(&self, radius: f64) -> bool {
        self.stage >= if self.is_whole(radius) { STEPS } else { COLD }
    }
    /// The steps at which ground `rise` m over a melted planet's lava seas crusts over and goes cold: the peaks crusted
    /// from the start, the seas (`rise` 0 and under) last.
    fn turns(rise: f64) -> [f64; 2] {
        let n = STEPS as f64;
        if rise <= 0.0 {
            return [0.45 * n, 0.75 * n];
        }
        let u = (rise / PEAK_M).min(1.0);
        [(0.40 - 1.1 * u) * n, (0.70 - 0.5 * u) * n]
    }
    /// What it is (`MAGMA`, `CRUSTED`, `COLD`) on ground `rise` m over the lava seas of a body `radius` m in radius, at a
    /// place whose patch is `wander` (-1 to 1).
    pub fn stage_on(&self, radius: f64, rise: f64, wander: f64) -> u8 {
        if !self.is_whole(radius) {
            return self.stage.min(COLD);
        }
        let at = self.stage as f64 + wander * WANDER;
        Self::turns(rise).iter().filter(|t| at >= **t).count() as u8
    }
    /// Whether any ground from `lo` to `hi` m over the lava seas may turn as it cools from step `was` to its own.
    pub fn turns_between(&self, was: u8, lo: f64, hi: f64) -> bool {
        let (from, to) = (was as f64 - WANDER, self.stage as f64 + WANDER);
        let on = |a: f64, b: f64| a.min(b) <= to && a.max(b) > from;
        let (a, b) = (Self::turns(lo.max(1e-3)), Self::turns(hi));
        (lo <= 0.0 && Self::turns(0.0).iter().any(|&t| on(t, t))) || (hi > 0.0 && (on(a[0], b[0]) || on(a[1], b[1])))
    }
    /// 1 while a whole planet's surface is molten, falling to 0 as its seas go cold: its heat, its ash and its glow.
    pub fn blaze(&self, radius: f64) -> f64 {
        if !self.is_whole(radius) || self.done(radius) {
            return 0.0;
        }
        // (it comes with the front)
        let round = (self.reach / (radius * std::f64::consts::PI)).min(1.0);
        round * (1.0 - self.stage as f64 / (0.85 * STEPS as f64)).clamp(0.0, 1.0)
    }
    /// How far its front has run by world time `t`, m: `end` once it is round the body.
    pub fn front(&self, t: f64, radius: f64) -> f64 {
        let far = radius * std::f64::consts::PI;
        let run = far * (t - self.born) / FRONT_S;
        if self.end <= self.reach || run >= far || self.undone(t) { self.end } else { self.reach.max(run) }
    }
    /// It at world time `t`: its front a step a second, its surface cooled to its stage.
    pub fn at(&self, t: f64, radius: f64) -> Melt {
        Melt { reach: self.front(self.born + (t - self.born).floor(), radius), stage: self.stage_at(t, radius), ..*self }
    }
    /// Whether the clock was set back to before it: it is over then, run round and cold, rather than held half way until
    /// its hour comes again. (A minute's grace: a client's clock may be a little behind the server's.)
    fn undone(&self, t: f64) -> bool {
        t < self.born - 60.0
    }
    /// Whether unit direction `d` of a body `radius` m in radius lies on it.
    pub fn over(&self, d: DVec3, radius: f64) -> bool {
        d.dot(self.dir).clamp(-1.0, 1.0).acos_same() * radius < self.reach
    }
    /// The stage it has cooled to at world time `t`; never hotter than it was (`/time` set back).
    pub fn stage_at(&self, t: f64, radius: f64) -> u8 {
        let age = if self.undone(t) { COOL_S } else { t - self.born };
        if self.is_whole(radius) {
            return self.stage.max((age.max(0.0) / COOL_S * STEPS as f64).min(STEPS as f64) as u8);
        }
        self.stage.max((age >= CRUSTS_S) as u8 + (age >= COLD_S) as u8)
    }
}

/// Tiles by (face, level, x, y) with the tick each was last used; past `HEIGHT_TILES` the older half goes.
/// The seam for world generation: per-column layers computed once, then sampled by every consumer.
#[derive(Default)]
struct HeightCache {
    map: std::sync::Mutex<FxMap<(u8, u8, i32, i32), (Arc<HeightTile>, u64)>>,
    tick: std::sync::atomic::AtomicU64,
    /// Moves with every scar and melt (ADR 0351), and as the sea's ice goes to another layer (`Body::set_tide`): a tile, plant spot or water
    /// level made while it changed is not kept (it may have been made without the new scar).
    epoch: std::sync::atomic::AtomicU64,
    /// Whether it has had a scar or a melt: not, the heights' fast path.
    struck: std::sync::atomic::AtomicBool,
    /// What its edits weigh over its generated ground, kg (`Body::mass_left`).
    gone: std::sync::atomic::AtomicI64,
    /// The sea's steps over its rest (`tide::STEPS_A_LAYER` a layer).
    tide: std::sync::atomic::AtomicI32,
    /// The walk's ceiling (`Body::ceiling`), made when a streamer first asks; built tiles raise it.
    ceil: std::sync::OnceLock<Ceiling>,
    /// The blocks of each ore body as generated (`Body::ore_blocks`).
    ores: std::sync::OnceLock<Vec<i64>>,
    /// Each column's part of the rock's heat (`Body::heat_part`) by (face, i, j), dropped with the tiles.
    heat: std::sync::Mutex<FxMap<(u8, i32, i32), Option<(f32, f32, f64)>>>,
    /// Each column's height as the world's look-ups asked it (`Body::kept_col_height`), dropped with the tiles.
    heights: std::sync::Mutex<FxMap<(u8, i32, i32), f64>>,
    /// Each column's plants (`Body::col_plants`) where no tile holds them, the same way.
    plants: std::sync::Mutex<FxMap<(u8, i32, i32), Vec<(i32, u16)>>>,
    /// The pocket and the patch of each footprint with a cave (`Body::kept_spots`), the same way.
    grottos: std::sync::Mutex<FxMap<(u8, i32, i32), crate::grotto::Spots>>,
    /// What grows in each cave column a click asked (`Body::kept_grown`), the same way: a ray asks its columns many times a frame.
    grown: std::sync::Mutex<FxMap<(u8, i32, i32), Arc<[crate::grotto::Grown]>>>,
    /// Each column's baked year (`Body::col_climate`): the map's alone, which no scar changes.
    climate: std::sync::Mutex<FxMap<(u8, i32, i32), Option<(f32, f32, f32)>>>,
}

/// About 9 KB each: 37 MB at most, more than the streamer's footprints at default detail.
const HEIGHT_TILES: usize = 4096;

/// Continents, oceans and islands (ADR 0021). Heights are metres over the sea level. The continents' sizes
/// scale with the planet (3 to 5 of them on any size); hills, mountains, islands and depths are in metres.
struct Land {
    warp: FastNoiseLite,
    cont: FastNoiseLite,
    hills: FastNoiseLite,
    ridge: FastNoiseLite,
    isle: FastNoiseLite,
    /// The continent value at the coast: OCEAN of the surface lies under it.
    cut: f32,
    /// The sea level's radius.
    sea_r: f64,
    /// Heights are in metres from 1 km radius up; a smaller (test) planet is flatter in proportion.
    relief: f64,
}

fn noise(seed: i32, freq: f64, octaves: i32) -> FastNoiseLite {
    let mut n = FastNoiseLite::with_seed(seed);
    n.set_noise_type(Some(NoiseType::OpenSimplex2));
    n.set_fractal_type(Some(FractalType::FBm));
    n.set_fractal_octaves(Some(octaves));
    n.set_frequency(Some(freq as f32));
    n
}

/// The detail of ground `a` metres rough (`bake::rough`) at detail noise `n` (ADR 00XX): rounded swells on gentle
/// ground, sharp-crested crags (the noise folded at 0) where rougher than a metre.
fn detail(a: f64, n: f64) -> f64 {
    let c = smooth01((a - 1.0) / 1.5);
    a * ((1.0 - c) * n + c * 1.6 * (0.25 - n.abs()))
}

fn smooth01(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Directions spread evenly over the sphere (a Fibonacci lattice).
fn lattice(n: usize) -> impl Iterator<Item = DVec3> {
    let ga = PI * (3.0 - 5f64.sqrt());
    (0..n).map(move |k| {
        let y = 1.0 - 2.0 * (k as f64 + 0.5) / n as f64;
        let r = (1.0 - y * y).sqrt();
        DVec3::new(r * (ga * k as f64).cos_same(), y, r * (ga * k as f64).sin_same())
    })
}

impl Land {
    fn new(seed: i32, radius: f64) -> Land {
        let mut l = Land {
            warp: noise(seed ^ 0x51, 1.6 / radius, 2),
            cont: noise(seed ^ 0x52, 0.75 / radius, 3),
            hills: noise(seed ^ 0x53, 1.0 / 140.0, 4),
            ridge: noise(seed ^ 0x54, 1.0 / 650.0, 4),
            isle: noise(seed ^ 0x55, 1.0 / 260.0, 3),
            cut: 0.0,
            sea_r: radius - SEA_DEPTH,
            relief: (radius / 1000.0).min(1.0),
        };
        let mut v: Vec<f32> = lattice(4096).map(|d| l.continent(d * radius)).collect();
        v.sort_by(f32::total_cmp);
        l.cut = v[(OCEAN * v.len() as f64) as usize];
        l
    }
    /// The continent value at p (m from the centre), its coasts warped so they wander.
    fn continent(&self, p: DVec3) -> f32 {
        let (x, y, z) = (p.x as f32, p.y as f32, p.z as f32);
        let k = 0.22 * p.length() as f32;
        let w = |o: f32| self.warp.get_noise_3d(x + o, y - o, z + 2.0 * o) * k;
        self.cont.get_noise_3d(x + w(0.0), y + w(311.0), z + w(-517.0))
    }
    /// Metres over the sea level at p.
    fn over_sea(&self, p: DVec3) -> f64 {
        let (x, y, z) = (p.x as f32, p.y as f32, p.z as f32);
        let e = (self.continent(p) - self.cut) as f64;
        let hills = self.hills.get_noise_3d(x, y, z) as f64;
        let h = if e >= 0.0 {
            // plains rising inland, hills, and mountain ranges well inside the continents
            let inland = smooth01(e / 0.15);
            let mut h = 14.0 * inland + hills * (1.0 + 9.0 * smooth01(e / 0.06));
            if e > 0.06 {
                let r = 1.0 - (self.ridge.get_noise_3d(x, y, z) as f64).abs();
                h += 45.0 * r * r * r * smooth01((e - 0.06) / 0.15);
            }
            h
        } else {
            // a shelf off the coast, then the deep; islands rise from it
            let mut h = -23.0 * smooth01(-e / 0.1) + 1.5 * hills;
            if e > -0.25 {
                let i = self.isle.get_noise_3d(x, y, z) as f64 - 0.3;
                if i > 0.0 {
                    h += i * 110.0 * (1.0 - 0.5 * smooth01(-e / 0.25));
                }
            }
            h
        };
        // the bound before the bake raised AMP: old worlds keep their heights to the bit
        (h * self.relief).clamp(SEA_DEPTH - NOISE_AMP + 2.0, NOISE_AMP - SEA_DEPTH - 2.0)
    }
}

#[derive(Clone, Copy)]
pub struct Bounds {
    pub c: DVec3,
    pub rad: f64,
    /// How many times nearer it counts for its detail (`Body::monolith_near`): 1 for all but the monolith's.
    pub near: f64,
}

/// Which ways a chunk's faces look (`Body::facing`): per axis of the grid, the middle's normal, how far any face's
/// normal in the chunk lies from it, and how far the chunk reaches along any of them. In the body's frame.
#[derive(Clone, Copy, Default)]
pub struct Facing {
    c: DVec3,
    n: [(DVec3, f64, f64); 3],
}

impl Facing {
    /// Whether any face of direction `dir` (`Mesh::counts`' order) can be seen from `cam`, in the body's frame: false
    /// only when every one of them looks away from it.
    pub fn sees(&self, dir: usize, cam: DVec3) -> bool {
        let (v, (n, spread, reach)) = (cam - self.c, self.n[dir / 2]);
        let s = if dir.is_multiple_of(2) { 1.0 } else { -1.0 };
        s * n.dot(v) + spread * v.length() + reach > 0.0
    }
}

/// The blocks generation names, looked up once in the registry: grass, dirt, stone.
/// The beds' blocks (ADR 0086, `Body::bed`), looked up once: sand, clay, mud, gravel, dirt.
static BED: std::sync::LazyLock<[u16; 5]> =
    std::sync::LazyLock::new(|| ["sand", "clay", "mud", "gravel", "dirt"].map(|n| BLOCKS.id(n)));
/// Melted ground's blocks (`Body::melt_ground`): the magma, the crust with glowing cracks, the cold rock.
static MOLTEN: std::sync::LazyLock<[u16; 3]> = std::sync::LazyLock::new(|| ["magma", "glowing crust", "basalt"].map(|n| BLOCKS.id(n)));
/// The same where it is ice that melts (`Body::cold_melt`): slush, a crust of it over what still runs, the bedrock.
static SLUSH: std::sync::LazyLock<[u16; 3]> = std::sync::LazyLock::new(|| ["ice slush", "slush crust", "stained ice"].map(|n| BLOCKS.id(n)));
static GEN: std::sync::LazyLock<[u16; 3]> =
    std::sync::LazyLock::new(|| [BLOCKS.id("grass"), BLOCKS.id("dirt"), BLOCKS.id("stone")]);

/// The generated block `depth` metres under the surface, from a body's `ground`.
pub fn material(depth: f64, ground: &[u16; 3]) -> u16 {
    if depth < 0.0 {
        AIR
    } else if depth < BLOCK {
        // the top block, wherever its middle lies under the surface: the mesh draws it so too (`generate`)
        ground[0]
    } else if depth < 4.0 {
        ground[1]
    } else {
        ground[2]
    }
}

/// One block of a body: pos = (column i, column j, layer).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct Block {
    pub body: u16,
    pub face: u8,
    pub pos: IVec3,
}

impl Block {
    fn chunk(&self) -> Key {
        Key { body: self.body, face: self.face, level: 0, pos: self.pos.div_euclid(IVec3::splat(CS)) }
    }
}

/// The moon's grid lies here in the shared coordinates, far from the planet's, so a position names its frame by
/// where it is (ADR 0022). The moon really orbits elsewhere: `sky::Sky::moon_orbit`. 10,000 km: past the
/// planet's frame on the largest planet (1.5 x 0.6 of a 60 radii orbit, 920 km at 24576 columns; ADR 0041,
/// it was 1,000 km before Luna moved out to 60 radii).
pub const MOON_AT: DVec3 = DVec3::new(1.0e7, 0.0, 0.0);
/// A gas body's grid lies its index times this out instead (step 6a): its sphere of influence from its mass
/// (`World::soi`, 7.5 Mm for the giant) would reach the grids MOON_AT apart.
pub const GAS_AT: DVec3 = DVec3::new(1.0e8, 0.0, 0.0);
/// Where the row of the grids of the bodies from generation `PLANETS` on starts (`frames::grid_at`).
pub const ROW2_AT: DVec3 = DVec3::new(0.0, -1.0e9, 0.0);
/// The inertial frame's origin (the sun's centre) in the shared coordinates: far enough that the sun's
/// surroundings (/goto sun, some million km out at 23,500 planet radii) never fall in a body's frame.
pub const INERTIAL_AT: DVec3 = DVec3::new(0.0, 0.0, -1.0e10);
/// The inertial frame's index; the bodies' frames are their indices.
pub const INERTIAL: usize = usize::MAX;
/// Where the air ends, metres over a body with air (needs.md "Breath": 1,500 m, where the sky thins to none):
/// above it the ape cannot breathe (`World::over_air`).
pub const AIR_TOP_M: f64 = 1500.0;
/// Up to where the air is whole, over every mountain; from there it thins to none at `AIR_TOP_M`.
pub const AIR_WHOLE_M: f64 = 800.0;
/// The share of the air's own density and pressure still there `high` m over a body's datum, one curve for all that breathes, burns, floats, falls
/// or drifts: none from `AIR_TOP_M` on, so what goes round a body over that is never slowed. (The real air thins over 8 km; these planets are a
/// thousandth of theirs.)
pub fn air_left(high: f64) -> f64 {
    let k = ((AIR_TOP_M - high) / (AIR_TOP_M - AIR_WHOLE_M)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Every whole place from `a` to `b`, both with.
pub(crate) fn boxed(a: IVec3, b: IVec3) -> impl Iterator<Item = IVec3> {
    (a.z..=b.z).flat_map(move |z| (a.y..=b.y).flat_map(move |y| (a.x..=b.x).map(move |x| IVec3::new(x, y, z))))
}

impl World {
    /// The share of the air there is for smoke to hang in and dust to drift in, 0 to 1, `r` m from the middle of body `b`: `air_left`, 0 on a
    /// body without air. A thin air (Mars's) counts as one: its dust blows.
    pub fn air_share(&self, b: usize, r: f64) -> f64 {
        if self.bodies[b].air || self.gases.get(b).is_some_and(|g| g.is_some()) { air_left(r - self.bodies[b].radius) } else { 0.0 }
    }
}

pub struct World {
    /// Its own among this process's worlds, another once a body of it is changed: whose the poses `pose` keeps are.
    id: u64,
    pub bodies: Arc<Vec<Arc<Body>>>,
    /// The rows its bodies were built of (`bodies::of` the generation's, a test's).
    pub rows: Vec<crate::bodies::Row>,
    /// The sky's mechanics, and the world's time in seconds that poses them (ADR 0022).
    pub sky: Sky,
    /// The home's first moon (`bodies::moon`): the body the sky's eclipses and moonlight are of.
    pub moon: usize,
    pub time: f64,
    /// Edits bucketed by level 0 chunk; value = material that replaces the generated one.
    pub edits: FxMap<Key, FxMap<IVec3, u16>>,
    pub edit_count: usize,
    /// The cells last edited and how many edits there were in all (`edited_since`).
    pub(crate) edit_log: (u64, std::collections::VecDeque<Block>),
    /// The chunks whose edits changed since the server's last save took them (incremental saves, ADR 0466): only
    /// those regions are written again.
    pub touched: std::collections::HashSet<Key, BuildHasherDefault<Fx>>,
    /// The edits that give light: the client's lamps come from here, so nothing scans the edits (ADR 0025, H).
    pub lights: Lights,
    /// The cells whose block names a model (ADR 0047), with the block: drawn as models, not cubes.
    pub models: FxMap<Block, u16>,
    /// The BlockCutter's pieces (ADR 0420): what each piece's id in a cell is. The server's makes them; a client's is
    /// as the server told it (`net::ToClient::Cuts`).
    pub cuts: crate::cut::Cuts,
    /// The pole lines' solid parts ([draft], `lines`): the spans strung and every pole's post, bucketed.
    pub lines: crate::lines::Lines,
    /// The shipyards' arms, towers and wings, solid (ADR 0659, `yardframe`).
    pub frames: crate::yardframe::Frames,
    /// The furnaces' cells whose fire burns now (ADR 0251) and the cells of fire that spreads that burn (their blocks
    /// kept, `fire::Fires`): the server's from its furnaces and fires each tick, a client's from `ToClient::Fires`. An
    /// open one's flame, and a burning cell's, is what the felt temperature's rays see.
    pub fires: std::collections::HashSet<Block>,
    /// Each body's air at rest as its whole air holds it now (`atmos`, ADR 0333; set by the server): empty, or None for a
    /// body, its row's.
    pub gases: Vec<Option<crate::bodies::Gases>>,
    /// The air warmer than at rest near this client, C (ADR 0257: `ToClient::WarmAir`, the near gas over lava): what
    /// the felt temperature and the look-at panel read for the air in those cells.
    pub warm_air: FxMap<Block, f32>,
    /// The cells of the sealed rooms a habitat air unit keeps breathable ([draft], the server's `luna`; a client is told those near it,
    /// and their air's heat as `warm_air`).
    pub rooms: std::collections::HashSet<Block>,
    /// The blocks the dev heat gun has warmed near this client, K over the place's rest (`ToClient::DevHot`): what the
    /// look-at panel adds to their temperature. Empty on the server, whose heat is `Server::dev_heat`.
    pub dev_hot: FxMap<Block, f32>,
    /// On the client, each warm furnace's heat as the server told it, C (`net::ToClient::Heats`): a boiler's is its pressure.
    pub told_heat: FxMap<Block, u16>,
    /// Each copper pipe's fill, percent, pressure and steam pressure (ADR 0425), hundredths of a bar, as the server told it (`ToClient::Pipes`,
    /// ADR 0418), with its water's heat, what moves through it and its liquid ([draft]); an empty one is not kept.
    pub told_pipes: FxMap<Block, (u8, u16, u16, i16, [i8; 3], u8)>,
    /// What the dials show, as the server told it (ADR 0615, `ToClient::Dials`).
    pub told_dials: crate::dials::Told,
    /// Each steel boiler's water and demand, percent of its full power, by its heart, as the server told it (`ToClient::Boilers`, ADR
    /// 0430); one at full power is not kept.
    pub told_boilers: FxMap<Block, (u8, u8)>,
    /// The cable cell this client looks at, as the server last read it (`ToClient::Cable`, ADR 0443): flow, limit and loss, W,
    /// heat percent, leak W; forgotten when the look leaves that cell. A machine's: its watts now and its rating ([draft], the meter).
    pub told_cable: Option<(Block, f32, f32, f32, u8, f32)>,
    /// Whether this client's player holds the multimeter ([draft], Electric step 2): the look-at panel reads numbers only then.
    pub meter: bool,
    /// The machine this client looks at, as the server last read it (`ToClient::Gauge`, [draft]); forgotten when the look leaves it.
    pub told_gauge: Option<(Block, crate::cooling::Gauge)>,
    /// Why it stands still and the item that is about (`ToClient::Needs`); forgotten with it.
    pub told_needs: Option<(Block, crate::factory::Why, u16)>,
    /// What the chest looked at holds, as the server told it.
    pub told_inside: Option<(Block, crate::stores::Inside)>,
    /// The shafts' parts that turn, and how fast (`shaft::level`), the same on the server and its clients.
    pub turning: FxMap<Block, u8>,
    /// What lies on the conveyors: the server's, and a client's copy of what is near it.
    pub belts: crate::belt::Belts,
    /// Water (ADR 0020): on the server it flows; a client keeps the server's copy.
    pub water: Liquids,
    /// Snow, and ice and rock short of a block, in eighths (ADR 0189): the server's live columns; what every
    /// column shows, a client's copy from the wire.
    pub snow: crate::snow::Snow,
    /// The ore left in each of the planet's bodies (ADR 0063), blocks, as edits change it: the server's, opened
    /// with `open_ledger` before any edit; None where nothing counts it (a client).
    pub ore_left: Option<Vec<i64>>,
    /// The server's: what the edits weigh (`weight`). None on a client, and in an older world.
    pub weigh: Option<weight::Weigh>,
    /// Per chunk of every level, the block each edited cell shows (ADR 0109), kept up to date per edit: what a
    /// mesh job reads, so the frame thread only hands it the shared maps. The client's, opened with `open_far`;
    /// None where nothing meshes far chunks (the server), and then level 0 reads the edits.
    pub far: Option<FxMap<Key, FarChunk>>,
    /// Per body, Some for one whose ground comes in on approach (step 6b, `World::of_sources`): its map's hash
    /// and whether it is in. One not in is a stub, the body before its map (no heights, caves or ores).
    pub lazy: Vec<Option<Lazy>>,
    /// The rigid bodies (ADR 0226): the server's own, stepped each tick; a client's as the server last told it
    /// (`Bodies::news`). Players stand on them and aim at them (bugs/2026-11-26_14-51-04).
    pub rigid: crate::rigid::Bodies,
    /// Whom one bumps into (`bump`): the server's each tick, a client's each frame as it was last told. Not saved.
    pub bumps: Vec<crate::bump::Bump>,
    /// The player a client's own world moves, whom none of them is.
    pub bumps_me: u32,
    /// The places, by body, whose vents never erupt (`vents`): someone had built there before there were marks. A body in it has been judged.
    pub quiet: std::collections::BTreeMap<u16, Vec<[f64; 3]>>,
    /// Fall lakes being stored a few columns a tick (`World::work_falls`, ADR 0236 stage 1): the server's.
    pub(crate) fall_jobs: Vec<falls::FallJob>,
}

/// A body loaded on approach (step 6b): the hash of the map it stands on, the world's seed, and whether its
/// ground is in (`World::loader`, `put`, `unload`).
#[derive(Clone)]
pub struct Lazy {
    pub hash: u64,
    pub seed: i32,
    pub loaded: bool,
    /// The body before its map, what it is while not loaded and what its loader builds on.
    stub: Arc<Body>,
}

/// What a body of `World::of_sources` stands on: a map now (None: its seed's noise), or the map of this hash
/// later, when something nears it (step 6b).
pub enum Source {
    Now(Option<Arc<Map>>),
    Later(u64),
}

/// Whether a placed block counts towards a far cell (ADR 0109): opaque and not a model.
fn far_counts(reg: &crate::blocks::Registry, m: u16) -> bool {
    reg.opaque(m) && reg.get(m).is_none_or(|d| d.model.is_none())
}
/// Whether an edit at a far cell's middle shows there, as before ADR 0109: a dig or any block but a model, or a lamp (it would be a white cube
/// as wide as the cell; lava, no solid, does show).
fn far_mid(reg: &crate::blocks::Registry, m: u16) -> bool {
    m == AIR || reg.get(m).is_none_or(|d| d.model.is_none() && !(d.solid && d.light != [0.0; 3]))
}

/// The block each edited cell of one chunk shows, shared with the mesh jobs that read it (copied on write).
pub type Picks = Arc<FxMap<IVec3, u16>>;

/// What the edits in one coarse cell come to (ADR 0109): the edit at its middle, and how many of each counting
/// block it holds.
#[derive(Default)]
struct CellSum {
    mid: Option<u16>,
    counts: Vec<(u16, u32)>,
}

impl CellSum {
    /// The middle's edit; else, once the cell holds s counting blocks (s its edge), the most common, a tie to
    /// the lower id; else none (the generated cell).
    fn pick(&self, s: i32) -> Option<u16> {
        if self.mid.is_some() {
            return self.mid;
        }
        if self.counts.iter().map(|c| c.1).sum::<u32>() < s as u32 {
            return None;
        }
        self.counts.iter().copied().reduce(|a, b| if b.1 > a.1 || (b.1 == a.1 && b.0 < a.0) { b } else { a }).map(|c| c.0)
    }
    fn count(&mut self, m: u16, d: i32) {
        match self.counts.iter().position(|c| c.0 == m) {
            Some(i) => {
                self.counts[i].1 = (self.counts[i].1 as i32 + d) as u32;
                if self.counts[i].1 == 0 {
                    self.counts.swap_remove(i);
                }
            }
            None => {
                debug_assert!(d > 0, "block {m} taken from a cell that counts none");
                self.counts.push((m, d as u32))
            }
        }
    }
}

/// One chunk's far cells: their sums (levels over 0) and the block each shows; at level 0, per edited block,
/// the levels its last edit changed (`World::far_levels`).
#[derive(Default)]
pub struct FarChunk {
    cells: FxMap<IVec3, CellSum>,
    pub picks: Picks,
    changed: FxMap<IVec3, u32>,
}

/// What a mesh job needs of the edits (ADR 0109): the picks of the chunks its padded cells lie in, taken on the
/// frame thread in a few lookups, read on the worker.
pub struct FarSnap {
    key: Key,
    nl: i32,
    maps: Vec<(Key, Picks)>,
}

/// A chunk of the LOD octree in grid space: level L has cells of 2^L columns and layers, 32 cells per edge.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    pub body: u16,
    pub face: u8,
    pub level: u8,
    pub pos: IVec3,
}

impl Key {
    /// Columns and layers along one edge.
    pub fn span(&self) -> i32 {
        CS << self.level
    }
    /// Minimum corner in columns and layers.
    pub fn base(&self) -> IVec3 {
        self.pos * self.span()
    }
    /// Nominal edge in metres.
    pub fn edge(&self) -> f64 {
        BLOCK * self.span() as f64
    }
    pub fn child(&self, i: i32) -> Key {
        Key { level: self.level - 1, pos: self.pos * 2 + IVec3::new(i & 1, (i >> 1) & 1, (i >> 2) & 1), ..*self }
    }
}

pub enum Gen {
    Empty,
    Solid,
    Cells(Box<[u16; P * P * P]>),
}

pub fn pidx(x: usize, y: usize, z: usize) -> usize {
    x + y * P + z * P * P
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod water_tests;

#[cfg(test)]
mod frame_tests {
    use super::*;

    /// Positions go to the inertial frame and back exactly; `place` agrees; leaving a body keeps its motion.
    #[test]
    fn frames_round_trip_and_carry_their_motion() {
        let mut w = World::with_grid(12288, 512, 1337, None, None, 0.0, 0);
        w.time = 777.0;
        let (p0, m0) = (w.bodies[0].centre, w.bodies[1].centre);
        let near_moon = m0 + DVec3::new(0.0, 250.0, 40.0);
        for p in [DVec3::new(10.0, 4300.0, -20.0), near_moon] {
            let f = w.frame_at(p);
            assert!((w.from_inertial(f, w.to_inertial(p)) - p).length() < 1e-6);
        }
        assert_eq!((w.frame_at(p0 + DVec3::Y * 4300.0), w.frame_at(near_moon)), (0, 1));
        // the moon's grid placed in the planet's frame is where the inertial frame says
        let (rot, off) = w.place(1, 0);
        assert!(((rot * (near_moon - m0) + off) - w.from_inertial(0, w.to_inertial(near_moon))).length() < 1e-6);

        // at rest on the planet past its sphere of influence: into the inertial frame, moving with the spin
        let up = DVec3::Y * (w.soi(0) * 1.01);
        let (mut pos, mut vel) = (up, DVec3::ZERO);
        let x = w.to_inertial(pos);
        assert!(w.reframe(&mut pos, &mut vel).is_some());
        assert_eq!(w.frame_at(pos), INERTIAL);
        assert!((w.to_inertial(pos) - x).length() < 1e-6, "the place does not move");
        let spin = std::f64::consts::TAU * (1.0 / crate::sky::DAY + 1.0 / crate::sky::YEAR) * up.length();
        // the planet's own motion around the sun, taken out to see the spin
        let pv = w.sky.planet(w.time + 0.5).centre - w.sky.planet(w.time - 0.5).centre;
        assert!((pv.length() - std::f64::consts::TAU * w.sky.sun_dist / crate::sky::YEAR).abs() < 0.01);
        assert!(((vel - pv).length() - spin).abs() < 0.01 * spin, "{} against {spin}", (vel - pv).length());
        // and back into the planet's frame at rest
        let back = DVec3::Y * (w.soi(0) * 0.9);
        let (mut q, mut v2) = (w.from_inertial(INERTIAL, w.to_inertial(back)), vel);
        assert!(w.reframe(&mut q, &mut v2).is_some());
        assert_eq!(w.frame_at(q), 0);
        // lower down the spin is slower: what is left is that difference
        let left = spin * (1.0 - 0.9 / 1.01);
        assert!((v2.length() - left).abs() < 0.02 * spin, "{} against {left}", v2.length());

        // at rest on the moon past its sphere of influence: the moon's orbital speed carries on
        let (mut pos, mut vel) = (m0 + DVec3::Z * (w.soi(1) * 1.01), DVec3::ZERO);
        assert!(w.reframe(&mut pos, &mut vel).is_some());
        let orbit = std::f64::consts::TAU * w.sky.moon_orbit * (1.0 / crate::sky::MONTH + 1.0 / crate::sky::YEAR);
        assert!((vel - pv).length() > 0.8 * orbit, "{} against the orbit's {orbit}", (vel - pv).length());
    }
}

#[cfg(test)]
mod lattice_tests {
    use super::*;
    // 8 cells near the ground, never growing with the level, a power of two that divides a chunk
    #[test]
    fn the_lattice_shrinks_with_the_level() {
        for n in [1536, 12288, 24576] {
            let b = Body::new(DVec3::ZERO, n, 1);
            assert_eq!(b.lattice(0), 8, "planet {n}");
            let l: Vec<u32> = (0..=12).map(|lv| b.lattice(lv)).collect();
            assert!(l.windows(2).all(|w| w[1] <= w[0]) && l.iter().all(|x| x.is_power_of_two() && CS as u32 % x == 0), "{l:?}");
            assert!(l[12] < 8, "planet {n}: {l:?}");
        }
    }
}

#[cfg(test)]
mod baked_tests;

#[cfg(test)]
mod record_tests;

#[cfg(test)]
mod gravity_tests;

#[cfg(test)]
mod ground_tests;
#[cfg(test)]
mod cycle_tests;
#[cfg(test)]
mod tide_tests;
