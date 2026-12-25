//! Simple farming (ADR 0285): a hoe's place button tills dirt or grass with its top open into farmland; a crop's
//! item (data/items.toml `crop`: a potato, wheat grain) planted on it grows a stage at a time, by a roll each look,
//! at half speed out of its best seasons (`season`); in air colder or warmer than it grows in it waits. Every stage
//! is a block of its own, so a save and a replay keep it as they keep any edit. Broken, a ripe crop gives 2 to 4
//! of its item, an unripe one the one planted, a dead one nothing.
use crate::blocks::{Pattern, BLOCKS};
use crate::items::{Crop, ITEMS};
use crate::world::{mix, unit, Block};

/// The block a hoe makes of dirt or grass.
pub const FARMLAND: &str = "farmland";
/// The tray with its own soil, water and light that a crop also grows on (`data/voyage.toml`), in a ship as well.
pub const BED: &str = "garden bed";
/// What a crop the air killed became until crops waited instead: nothing makes it now, old saves hold it.
pub const DEAD: &str = "dead crop";
/// Seconds between two looks at the crops (the server's `grow`).
pub const EVERY_S: f64 = 10.0;
/// Mean seconds a stage takes in a crop's best seasons: planted, it is ripe in about a day (three stages).
pub const STAGE_S: f64 = crate::sky::DAY / 3.0;
/// The share of that speed it grows at in the other seasons: a season is tens of hours of play, none is waited out.
pub const OFF_SEASON: f64 = 0.5;
/// A ripe crop gives this many of its item, by a roll of its cell.
pub const RIPE: (u16, u16) = (2, 4);

/// The crop block `m` is: its item, its stage (0 planted .. the last ripe) and its row.
pub fn crop_of(m: u16) -> Option<(u16, usize, &'static Crop)> {
    let items = ITEMS.now();
    items.defs.iter().find_map(|d| {
        let c = d.crop.as_ref()?;
        Some((d.id, c.stages.iter().position(|&b| b == m)?, c))
    })
}

/// Whether a crop stands on block `m`: farmland or a garden bed.
pub fn is_soil(m: u16) -> bool {
    is_bed(m) || m == BLOCKS.id(FARMLAND)
}

pub fn is_bed(m: u16) -> bool {
    m == BLOCKS.id(BED)
}

/// `grow` on a garden bed: as in its best season `garden.faster` times over, whatever the air is.
pub fn grow_in_bed(m: u16, roll: f64, secs: f64) -> Option<u16> {
    on(m, roll, secs.max(0.0) / STAGE_S * crate::voyage::VOYAGE.garden.faster)
}

/// Crop `m` some stages on: the whole ones of `x`, and one more by the roll's chance, never past ripe.
fn on(m: u16, roll: f64, x: f64) -> Option<u16> {
    let (_, stage, c) = crop_of(m)?;
    c.stages.get(stage + 1)?;
    let on = x.floor() as usize + (roll < x.fract()) as usize;
    (on > 0).then(|| c.stages[(stage + on).min(c.stages.len() - 1)])
}

/// Whether block `m` is dirt or a grass (a grass top over dirt): what a hoe tills.
pub fn tillable(m: u16) -> bool {
    let dirt = BLOCKS.id("dirt");
    m == dirt || BLOCKS.get(m).is_some_and(|d| d.pattern == Pattern::Grass && d.side == dirt)
}

/// The season (0..4, `sky::SEASONS`) a crop has at world time `t` where the body-frame up is `up`; none near the equator, where the
/// compass says there are no seasons (`sky::season_at`).
pub fn season(up: glam::DVec3, t: f64, year: f64) -> Option<u8> {
    (crate::sky::season_at(up, t, year).1 > 0.0).then(|| crate::clutter::season(up, t, year))
}

/// What crop block `m` becomes at a look `secs` world seconds after the last (`EVERY_S` at real time, more under a
/// time warp) in season `season` (`season`: none where the place has none, as good as a best one), in air of `temp` C, with `roll` (0..1, `roll`):
/// `secs / STAGE_S` stages on in its best seasons, `OFF_SEASON` of that in the rest, the whole ones and the rest by
/// the roll's chance, never past ripe; outside the air it grows in it stays (None). None for a block that is no crop.
pub fn grow(m: u16, season: Option<u8>, temp: f64, roll: f64, secs: f64) -> Option<u16> {
    let (_, _, c) = crop_of(m)?;
    if temp < c.air[0] as f64 || temp > c.air[1] as f64 {
        return None;
    }
    on(m, roll, secs.max(0.0) / STAGE_S * if season.is_none_or(|q| c.seasons >> q & 1 == 1) { 1.0 } else { OFF_SEASON })
}

/// The roll of cell `b` at tick `tick` of a world of seed `seed`, 0..1: the same on every run, so a replay grows
/// what the run grew.
pub fn roll(seed: u64, b: Block, tick: u64) -> f64 {
    unit(hash(seed, b, tick)) as f64
}

/// `roll`'s hash.
pub fn hash(seed: u64, b: Block, tick: u64) -> u64 {
    mix(seed ^ 0xfa_4a00_0000 ^ (b.body as u64) << 61 ^ (b.face as u64) << 58 ^ (b.pos.x as u32 as u64) << 29 ^ b.pos.y as u32 as u64 ^ (b.pos.z as u32 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ tick.wrapping_mul(0xc2b2_ae3d_27d4_eb4f))
}

/// What breaking block `m` gives, if it is a crop or the dead crop (None: any other block, which drops as its row
/// says): ripe, `RIPE` of its item by hash `h` (the cell's); unripe, the one planted; dead, nothing.
pub fn drops(m: u16, h: u64) -> Option<Vec<u16>> {
    if m == BLOCKS.id(DEAD) {
        return Some(Vec::new());
    }
    let (item, stage, c) = crop_of(m)?;
    let n = if stage + 1 == c.stages.len() { RIPE.0 + (mix(h ^ 0x41fe) % (RIPE.1 - RIPE.0 + 1) as u64) as u16 } else { 1 };
    Some(vec![item; n as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stages(name: &str) -> &'static Crop {
        ITEMS.get(ITEMS.named(name).unwrap()).unwrap().crop.as_ref().unwrap()
    }

    /// The two crops differ, so a player can alternate them: the potato grows best in spring and autumn and stops in
    /// frost, the carrot in spring and summer and grows through a light one.
    #[test]
    fn the_potato_and_the_carrot_grow_in_seasons_of_their_own() {
        let (p, c) = (stages("potato"), stages("carrot"));
        assert_eq!((p.seasons, c.seasons), (0b0101, 0b0011), "potato spring and autumn, carrot spring and summer");
        assert!(p.air[0] >= 0.0 && c.air[0] < 0.0 && p.air[1] > c.air[1]);
        assert_eq!((p.stages.len(), c.stages.len()), (4, 4));
    }

    /// The crops together: each season is the best of one at least, and one grows in any air from -8 to 40 C.
    #[test]
    fn every_season_and_climate_has_a_crop() {
        let all: Vec<&Crop> = ITEMS.defs.iter().filter_map(|d| d.crop.as_ref()).collect();
        assert_eq!(all.len(), 6);
        assert_eq!(all.iter().fold(0, |s, c| s | c.seasons), 0b1111, "a season with no crop at its best");
        for t in -8..=40 {
            assert!(all.iter().any(|c| c.air[0] <= t as f32 && t as f32 <= c.air[1]), "no crop grows at {t} C");
        }
    }

    /// A crop goes a stage at a time to ripe and no further, in one game day in its season and in two out of it (the
    /// developer, 2026-11-30: no crop waits out a season).
    #[test]
    fn a_crop_grows_through_its_stages_in_a_day_in_season_and_at_half_speed_out_of_it() {
        let p = stages("potato");
        let mut m = p.stages[0];
        for k in 1..p.stages.len() {
            assert_eq!(grow(m, Some(2), 15.0, 0.9, EVERY_S), None, "autumn: a roll over the chance waits");
            for q in [1, 3] {
                assert_eq!(grow(m, Some(q), 15.0, 0.0, EVERY_S), Some(p.stages[k]), "summer and winter grow it too");
            }
            m = grow(m, Some(0), 15.0, 0.0, EVERY_S).expect("spring, a roll under the chance");
            assert_eq!(m, p.stages[k]);
        }
        assert_eq!(grow(m, Some(0), 15.0, 0.0, EVERY_S), None, "ripe stays ripe");
        assert_eq!(grow(BLOCKS.id("dirt"), Some(0), 15.0, 0.0, EVERY_S), None, "dirt is no crop");
        // a look under a time warp: the stages its world seconds make, never past ripe (bugs/2026-11-29_15-23-40)
        assert_eq!(grow(p.stages[0], Some(0), 15.0, 0.99, 2.0 * STAGE_S), Some(p.stages[2]), "two stages' seconds, two stages");
        assert_eq!(grow(p.stages[0], Some(0), 15.0, 0.99, 100.0 * STAGE_S), Some(p.stages[3]), "ripe and no further");
        assert_eq!(grow(p.stages[0], Some(1), 15.0, 0.99, 2.0 * STAGE_S), Some(p.stages[1]), "out of season half as many");
        // the chance makes a crop ripe in a mean of one day in its season, two out of it
        let looks = 20000;
        for (q, days) in [(0, 1.0), (1, 2.0)] {
            let grew = (0..looks).filter(|&t| grow(p.stages[0], Some(q), 15.0, roll(1, Block { body: 0, face: 0, pos: glam::IVec3::ZERO }, t), EVERY_S).is_some()).count() as f64;
            let ripe = 3.0 * EVERY_S * looks as f64 / grew / crate::sky::DAY;
            assert!((ripe / days - 1.0).abs() < 0.15, "season {q}: ripe in {ripe} days, not {days}");
        }
    }

    /// Near the equator there are no seasons, so a crop is at its best all year; further out it has the season its wild plants have.
    #[test]
    fn a_crop_in_the_tropics_is_at_its_best_all_year() {
        let p = stages("potato");
        let year = crate::sky::DAY * 12.0;
        for k in 0..16 {
            let t = k as f64 * year / 16.0;
            for lat in [-9.0f64, 0.0, 9.0] {
                let up = glam::DVec3::new(lat.to_radians().cos(), 0.0, lat.to_radians().sin());
                assert_eq!(season(up, t, year), None, "{lat} degrees at {t} s");
                assert_eq!(grow(p.stages[0], season(up, t, year), 15.0, 0.99, 2.0 * STAGE_S), Some(p.stages[2]), "full speed");
                assert_eq!(grow(p.stages[0], season(up, t, year), -1.0, 0.0, STAGE_S), None, "frost stops it all the same");
            }
            for lat in [-12.0f64, 12.0, 50.0] {
                let up = glam::DVec3::new(lat.to_radians().cos(), 0.0, lat.to_radians().sin());
                assert_eq!(season(up, t, year), Some(crate::clutter::season(up, t, year)), "{lat} degrees at {t} s");
            }
        }
    }

    /// On a garden bed every crop is ripe in the same share of a day, and it stands there as on farmland.
    #[test]
    fn a_garden_bed_is_soil_of_its_own() {
        let c = stages("carrot");
        assert!(is_soil(BLOCKS.id(BED)) && is_soil(BLOCKS.id(FARMLAND)) && !is_soil(BLOCKS.id("dirt")) && !is_bed(BLOCKS.id(FARMLAND)));
        let two = 2.0 * STAGE_S / crate::voyage::VOYAGE.garden.faster;
        assert_eq!(grow_in_bed(c.stages[0], 0.99, two), Some(c.stages[2]));
        assert_eq!((grow_in_bed(c.stages[3], 0.0, two), grow_in_bed(BLOCKS.id("dirt"), 0.0, two)), (None, None));
        let mut w = crate::world::World::new(256, 32, 1337);
        let at = w.block_at(w.bodies[0].spawn_point());
        w.set_block(at, BLOCKS.id(BED));
        let over = Block { pos: at.pos + glam::IVec3::Z, ..at };
        assert!(!crate::fall::hangs_unheld(&w, over, c.stages[0]), "planted on it");
        w.set_block(at, BLOCKS.id("stone"));
        assert!(crate::fall::hangs_unheld(&w, over, c.stages[0]));
    }

    /// Air outside what a crop grows in stops it and never kills it: frost stops the potato, not the carrot.
    #[test]
    fn air_out_of_its_range_stops_a_crop_and_does_not_kill_it() {
        let (p, c) = (stages("potato"), stages("carrot"));
        let long = 100.0 * STAGE_S;
        assert_eq!(grow(p.stages[1], Some(0), -1.0, 0.0, long), None, "frost stops the potato");
        assert_eq!(grow(p.stages[1], Some(0), 35.0, 0.0, long), None, "heat too");
        assert_eq!(grow(p.stages[3], Some(3), -30.0, 0.0, long), None, "a ripe one stands");
        assert_eq!(grow(c.stages[1], Some(0), -1.0, 0.0, EVERY_S), Some(c.stages[2]), "the carrot grows through a light frost");
        assert_eq!(grow(c.stages[1], Some(0), -6.0, 0.0, long), None, "not a hard one");
        assert_eq!(grow(BLOCKS.id(DEAD), Some(0), 15.0, 0.0, long), None, "a dead crop of an old save stays");
    }

    /// Ripe gives 2 to 4 of its item, unripe the one planted, dead nothing; any other block is not asked.
    #[test]
    fn a_ripe_crop_gives_two_to_four_and_an_unripe_one_its_seed() {
        let (potato, p) = (ITEMS.named("potato").unwrap(), stages("potato"));
        let mut seen = [0; 5];
        for h in 0..200 {
            let d = drops(p.stages[3], h).unwrap();
            assert!(d.iter().all(|&i| i == potato));
            seen[d.len()] += 1;
        }
        assert!(seen[..2].iter().all(|&n| n == 0) && seen[2..].iter().all(|&n| n > 0), "{seen:?}");
        assert_eq!(drops(p.stages[0], 7), Some(vec![potato]));
        assert_eq!(drops(p.stages[2], 7), Some(vec![potato]));
        assert_eq!(drops(BLOCKS.id(DEAD), 7), Some(Vec::new()));
        assert_eq!(drops(BLOCKS.id("dirt"), 7), None);
    }

    /// A hoe tills dirt and every grass over dirt, nothing else.
    #[test]
    fn a_hoe_tills_dirt_and_grass() {
        for n in ["dirt", "grass", "meadow grass", "cold grass", "tundra grass"] {
            assert!(tillable(BLOCKS.id(n)), "{n}");
        }
        for n in ["stone", "sand", FARMLAND, "air"] {
            assert!(!tillable(BLOCKS.id(n)), "{n}");
        }
        let hoes: Vec<&str> = ITEMS.defs.iter().filter(|d| d.tool.as_ref().is_some_and(|t| t.tills())).map(|d| d.name.as_str()).collect();
        assert_eq!(hoes, ["flint hoe", "copper hoe", "bronze hoe", "iron hoe", "steel hoe"]);
    }
}
