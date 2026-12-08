//! Simple farming (ADR 0285): a hoe's place button tills dirt or grass with its top open into farmland; a crop's
//! item (data/items.toml `crop`: a potato, a carrot) planted on it grows a stage at a time, by a roll each look,
//! in the seasons it grows in, waiting out the rest; air colder or warmer than it lives in kills it. Every stage
//! is a block of its own, so a save and a replay keep it as they keep any edit. Broken, a ripe crop gives 2 to 4
//! of its item, an unripe one the one planted, a dead one nothing.
use crate::blocks::{Pattern, BLOCKS};
use crate::items::{Crop, ITEMS};
use crate::world::{mix, unit, Block};

/// The block a hoe makes of dirt or grass.
pub const FARMLAND: &str = "farmland";
/// What a crop the air killed becomes.
pub const DEAD: &str = "dead crop";
/// Seconds between two looks at the crops (the server's `grow`).
pub const EVERY_S: f64 = 10.0;
/// Mean seconds in season a stage takes: a crop planted is ripe in about a day and a half of its season
/// (three stages; a day is 1800 s).
pub const STAGE_S: f64 = 900.0;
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

/// Whether block `m` is dirt or a grass (a grass top over dirt): what a hoe tills.
pub fn tillable(m: u16) -> bool {
    let dirt = BLOCKS.id("dirt");
    m == dirt || BLOCKS.get(m).is_some_and(|d| d.pattern == Pattern::Grass && d.side == dirt)
}

/// What crop block `m` becomes at a look `secs` world seconds after the last (`EVERY_S` at real time, more under a
/// time warp) in season `season` (0..4, `sky::SEASONS`), in air of `temp` C, with `roll` (0..1, `roll`): the dead
/// crop outside the air it lives in; in its season `secs / STAGE_S` stages on, the whole ones and the rest by the
/// roll's chance, never past ripe; else it stays (None). None for a block that is no crop.
pub fn grow(m: u16, season: u8, temp: f64, roll: f64, secs: f64) -> Option<u16> {
    let (_, stage, c) = crop_of(m)?;
    if temp < c.lives[0] as f64 || temp > c.lives[1] as f64 {
        return Some(BLOCKS.id(DEAD));
    }
    c.stages.get(stage + 1)?;
    let x = secs.max(0.0) / STAGE_S;
    let on = x.floor() as usize + (roll < x.fract()) as usize;
    (c.seasons >> season & 1 == 1 && on > 0).then(|| c.stages[(stage + on).min(c.stages.len() - 1)])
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

    /// The two crops differ, so a player can alternate them: the potato grows in spring and autumn and dies in
    /// frost, the carrot in spring and summer and lives through a light one.
    #[test]
    fn the_potato_and_the_carrot_grow_in_seasons_of_their_own() {
        let (p, c) = (stages("potato"), stages("carrot"));
        assert_eq!((p.seasons, c.seasons), (0b0101, 0b0011), "potato spring and autumn, carrot spring and summer");
        assert!(p.lives[0] >= 0.0 && c.lives[0] < 0.0 && p.lives[1] > c.lives[1]);
        assert_eq!((p.stages.len(), c.stages.len()), (4, 4));
    }

    /// In season a crop goes a stage at a time to ripe and no further; out of season it waits, whatever the roll.
    #[test]
    fn a_crop_grows_through_its_stages_in_season_and_waits_out_of_it() {
        let p = stages("potato");
        let mut m = p.stages[0];
        for k in 1..p.stages.len() {
            assert_eq!(grow(m, 2, 15.0, 0.9, EVERY_S), None, "autumn: a roll over the chance waits");
            assert_eq!(grow(m, 1, 15.0, 0.0, EVERY_S), None, "summer is not the potato's");
            assert_eq!(grow(m, 3, 15.0, 0.0, EVERY_S), None, "nor winter");
            m = grow(m, 0, 15.0, 0.0, EVERY_S).expect("spring, a roll under the chance");
            assert_eq!(m, p.stages[k]);
        }
        assert_eq!(grow(m, 0, 15.0, 0.0, EVERY_S), None, "ripe stays ripe");
        assert_eq!(grow(BLOCKS.id("dirt"), 0, 15.0, 0.0, EVERY_S), None, "dirt is no crop");
        // a look under a time warp: the stages its world seconds make, never past ripe (bugs/2026-11-29_15-23-40)
        assert_eq!(grow(p.stages[0], 0, 15.0, 0.99, 2.0 * STAGE_S), Some(p.stages[2]), "two stages' seconds, two stages");
        assert_eq!(grow(p.stages[0], 0, 15.0, 0.99, 100.0 * STAGE_S), Some(p.stages[3]), "ripe and no further");
        assert_eq!(grow(p.stages[0], 1, 15.0, 0.0, 100.0 * STAGE_S), None, "out of season it waits however long");
        // the chance makes a stage about STAGE_S long: over a season's looks most rolls wait
        let looks = 2000;
        let grew = (0..looks).filter(|&t| grow(p.stages[0], 0, 15.0, roll(1, Block { body: 0, face: 0, pos: glam::IVec3::ZERO }, t), EVERY_S).is_some()).count() as f64;
        assert!((grew / looks as f64 - EVERY_S / STAGE_S).abs() < 0.01, "{grew} of {looks}");
    }

    /// Air outside what a crop lives in kills it, ripe or not: frost kills the potato, not the carrot.
    #[test]
    fn air_out_of_its_range_kills_a_crop() {
        let (p, c, dead) = (stages("potato"), stages("carrot"), BLOCKS.id(DEAD));
        assert_eq!(grow(p.stages[1], 0, -1.0, 0.9, EVERY_S), Some(dead), "frost kills the potato");
        assert_eq!(grow(p.stages[3], 3, 35.0, 0.9, EVERY_S), Some(dead), "heat too, out of season and ripe");
        assert_ne!(grow(c.stages[1], 0, -1.0, 0.9, EVERY_S), Some(dead), "the carrot lives through a light frost");
        assert_eq!(grow(c.stages[1], 0, -6.0, 0.9, EVERY_S), Some(dead), "not a hard one");
        assert_eq!(grow(dead, 0, 15.0, 0.0, EVERY_S), None, "the dead crop stays");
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
