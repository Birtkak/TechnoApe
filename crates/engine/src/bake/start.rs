//! Where players start in a world of `world::KIND_START` and newer (the developer, 2026-12-25: "the first good copper closer" and "never start on
//! cold hills"): read off the finished map when a body is built, so a seed's map stays the one an older world plays on. The bake's own
//! score (`super::spawn`: gentle ground in grassland or temperate forest near water, nearest 14 C) less what makes the first hour hard: cold or
//! high ground within a walk, and no rock near that the first malachite or lead forms in (each lies in its ring round the start, `ore`).
use super::{grid::Grid, life, Map};
use crate::same::Same;
use glam::DVec3;
use rayon::prelude::*;

/// Ground colder than this in the year's mean, C, or this many metres over the start, is hill country to keep away from, within `WALK` metres.
pub const COLD: f32 = 10.0;
pub const HIGH: f32 = 120.0;
pub const WALK: f64 = 1000.0;
/// What a start all among such ground loses, in the score's degrees off 14 C, and one with no rock of an ore of `ORES` in that ore's ring; none of the
/// latter from `ENOUGH` of the ring on: the first body finds a place there then.
const HILLS: f32 = 12.0;
const NO_ROCK: f32 = 4.0;
const ENOUGH: f32 = 0.3;
/// The kinds whose rock is not everywhere: malachite's shields, belts and arcs, lead's basins. A start by the edge of both is best.
const ORES: [&str; 2] = ["copper cap", "lead pocket"];

/// The best start of `map`, a Terra map of a planet of radius `r` metres: a direction from its centre, a cell's middle. None where no cell
/// will do (a tiny test planet): the bake's own then.
pub fn kind(map: &Map, r: f64) -> Option<DVec3> {
    let m = map.m as usize;
    let g = Grid::bare(m, r);
    let lake = |c: usize| map.lakes.binary_search_by_key(&(c as u32), |l| l.0).is_ok();
    // each cell that will do by itself, with the most it can score
    let mut cells: Vec<(f32, u32)> = (0..map.h.len())
        .into_par_iter()
        .filter_map(|c| {
            if !matches!(map.biome[c], life::GRASSLAND | life::TEMPERATE_FOREST) || map.h[c] <= 2.0 {
                return None;
            }
            let (f, i, j) = g.fij(c as u32);
            let (x, y) = (i as f64 + 0.5, j as f64 + 0.5);
            let slope = map.slope(f, x, y);
            if slope >= 0.08 || lake(c) {
                return None;
            }
            let d = g.dir_at(f, x, y);
            if (d.y.atan2_same(d.x) - std::f64::consts::FRAC_PI_2).abs() > super::SPAWN_LON {
                return None;
            }
            let t = map.temp(f, x, y)?;
            Some((-(t - 14.0).abs() - 40.0 * slope, c as u32))
        })
        .collect();
    cells.par_sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let ores = ORES.map(|n| crate::ore::MINERALS.kinds.iter().find(|k| k.name == n).expect("data/minerals.toml has the kind"));
    let mut best: Option<(f32, u32)> = None;
    for &(most, c) in &cells {
        if best.is_some_and(|b| b.0 >= most) {
            break;
        }
        let (f, i, j) = g.fij(c);
        let d = g.dir_at(f, i as f64 + 0.5, j as f64 + 0.5);
        let (u, v) = (d.any_orthonormal_vector(), d.cross(d.any_orthonormal_vector()));
        // the cells on a circle of `at` metres
        let round = |at: f64, n: usize| {
            let (g, r) = (&g, r);
            (0..n).map(move |k| {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                g.locate_xy((d + (u * a.cos_same() + v * a.sin_same()) * (at / r)).normalize())
            })
        };
        let cell = |(f, x, y): (usize, f64, f64)| {
            let k = |v: f64| (v.floor().max(0.0) as usize).min(m - 1);
            g.idx(f, k(x), k(y)) as usize
        };
        // how far the water is: as the bake's score, within 160 m
        let Some(water) = (1..=8).map(|k| k as f64 * 20.0).find(|&at| round(at, 12).any(|p| map.h[cell(p)] < 0.0 || lake(cell(p)))) else { continue };
        let mut score = most - water as f32 / 80.0;
        let hills = (1..=5).flat_map(|k| round(WALK * k as f64 / 5.0, 16)).filter(|&(f, x, y)| {
            let h = map.h[cell((f, x, y))];
            h > map.h[c as usize] + HIGH || h > 0.0 && map.temp(f, x, y).is_some_and(|t| t < COLD)
        });
        score -= HILLS * hills.count() as f32 / 80.0;
        // (`ore` lays a ring's body on the start's own face alone)
        for o in ores {
            let [near, far] = o.near.expect("a kind of `ORES` has a ring");
            let rock = (0..4).flat_map(|k| round(near + (far - near) * (k as f64 + 0.5) / 4.0, 12)).filter(|&(e, x, y)| e == f && map.h[cell((e, x, y))] > 2.0 && map.rock(e, x, y).is_some_and(|p| o.provinces.contains(&p)));
            score -= NO_ROCK * (1.0 - (rock.count() as f32 / 48.0 / ENOUGH).min(1.0));
        }
        if best.is_none_or(|b| score > b.0) {
            best = Some((score, c));
        }
    }
    let (f, i, j) = g.fij(best?.1);
    Some(g.dir_at(f, i as f64 + 0.5, j as f64 + 0.5))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{World, GENERATION, KIND_START};

    /// A new world starts on mild, low ground (the developer, 2026-12-25: "never start on cold hills"), with rock near it that malachite forms in; the
    /// world of the generation before starts where the bake said.
    #[test]
    fn a_new_world_starts_on_mild_ground_near_copper() {
        for seed in [1, 2, 7] {
            let map = crate::bake::get(seed, 1536);
            let world = |gen: u8| World::with_grid(1536, 32, seed, Some(map.clone()), None, 1.0, gen);
            let (old, new) = (world(KIND_START - 1), world(GENERATION));
            let b = &new.bodies[0];
            let near = |a: DVec3, d: DVec3| a.angle_between(d) * b.radius;
            assert!(near(old.bodies[0].spawn, DVec3::from_array(map.spawn)) < 20.0, "seed {seed}: an older world starts where it did");
            let to = kind(&map, b.radius).expect("a start");
            assert!(near(b.spawn, to) < 20.0, "seed {seed}: {:.0} m off", near(b.spawn, to));
            let g = Grid::bare(map.m as usize, b.radius);
            let (f, x, y) = g.locate_xy(b.spawn);
            let (t, h) = (map.temp(f, x, y).unwrap(), b.height(b.spawn) - b.layer_r(b.sea.unwrap()));
            let near_ore = |n: &str| b.ores.iter().filter(|o| crate::ore::MINERALS.kinds[o.kind as usize].name == n).map(|o| near(b.dir(o.face as usize, o.at.x, o.at.y), b.spawn)).fold(f64::MAX, f64::min);
            assert!(near_ore("copper cap") < 550.0, "seed {seed}: malachite at {:.0} m", near_ore("copper cap"));
            assert!((9.0..19.0).contains(&t) && h > 1.0 && h < 150.0, "seed {seed}: {t:.1} C at {h:.0} m");
        }
    }

    /// Cold or high ground beside it moves a start away: with the ground round the best start lifted into hills, a planet's start is elsewhere.
    #[test]
    fn hills_beside_it_move_the_start() {
        let mut map = Map::from_bytes(&crate::bake::get(7, 1536).to_bytes()).unwrap();
        // (its cells read as eight times as wide: a walk is half way round the small planet itself)
        let r = 8.0 * crate::world::Body::radius_of(1536);
        let was = kind(&map, r).unwrap();
        let g = Grid::bare(map.m as usize, r);
        let off = |d: DVec3| d.angle_between(was) * r;
        // (the start itself and its shore stay as they are)
        for c in 0..map.h.len() {
            let (f, i, j) = g.fij(c as u32);
            if (170.0..WALK).contains(&off(g.dir_at(f, i as f64 + 0.5, j as f64 + 0.5))) && map.h[c] > 0.0 {
                map.h[c] += 400.0;
            }
        }
        let now = off(kind(&map, r).unwrap());
        assert!(now > 170.0, "still at the foot of cold hills, {now:.0} m on");
    }
}
