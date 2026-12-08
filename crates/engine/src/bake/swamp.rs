//! Swamps stand in water (the developer, 2026-12-07: "have swamps be 1 to 4 blocks deep of water"): the last step of
//! Terra's bake from map version 21. The wet flats (`life::SWAMP`, and `life::WETLAND`, the same in temperate heat) are
//! cut into pools, each a lake of the map like any other (`Map::lakes`): level, held by its own ground, and parted from
//! the next by a strip of land, so every later reader (sills, the water cycle, the mesher) knows it already.
use super::{life, rivers, rivers::Reach};
use crate::world::fold;

/// A pool's water over its bed, m: between the two by a hash, met halfway by the cells round it.
const DEPTH: (f32, f32) = (1.6, 4.0);
/// A pool takes in ground this much higher or lower than where it began, m: past it the next pool starts, a step down.
const SPAN: f32 = 1.6;
/// The most cells one pool covers (50 m across): a swamp is pools and land between, not one lake.
const MOST: usize = 40;

/// Cuts the pools into `h` and adds them to `lakes` (kept sorted); `m` cells a face edge.
pub fn pools(seed: i32, m: u32, h: &mut [f32], biome: &[u8], rivers: &[Reach], lakes: &mut Vec<(u32, f32)>) {
    let around = |c: u32| {
        let (f, i, j) = ((c / (m * m)) as usize, (c % m) as i32, (c / m % m) as i32);
        [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)].map(|(di, dj)| {
            let (f, i, j) = fold(f, i + di, j + dj, m as i32);
            (f as u32 * m + j as u32) * m + i as u32
        })
    };
    // ground no pool may touch: a lake's and its ring; a river's as far as it cuts its banks (cells of 8 m or more), and
    // a cell more, for a pool's water reaches into the next cell
    let mut shut = vec![false; h.len()];
    let cut = |r: &Reach| ((rivers::half_width_at(r.area, super::VERSION) + rivers::BANK) / 8.0).ceil() as usize + 1;
    let taken: Vec<(u32, usize)> = rivers.iter().map(|r| (r.cell, cut(r))).chain(lakes.iter().map(|l| (l.0, 1))).collect();
    for (c, rings) in taken {
        let mut edge = vec![c];
        shut[c as usize] = true;
        for _ in 0..rings {
            edge = edge.into_iter().flat_map(around).collect();
            edge.sort_unstable();
            edge.dedup();
            edge.iter().for_each(|&d| shut[d as usize] = true);
        }
    }
    let ok = |c: u32, shut: &[bool], h: &[f32]| !shut[c as usize] && matches!(biome[c as usize], life::SWAMP | life::WETLAND) && around(c).into_iter().all(|d| h[d as usize] > 0.5);
    for c0 in 0..h.len() as u32 {
        if !ok(c0, &shut, h) {
            continue;
        }
        let h0 = h[c0 as usize];
        let (mut pool, mut k) = (vec![c0], 0);
        while k < pool.len() && pool.len() < MOST {
            for d in &around(pool[k])[..4] {
                if pool.len() < MOST && !pool.contains(d) && ok(*d, &shut, h) && (h[*d as usize] - h0).abs() < SPAN {
                    pool.push(*d);
                }
            }
            k += 1;
        }
        // the lowest ground in it or round it: nothing beside the water lies under it
        let level = pool.iter().flat_map(|&c| around(c).into_iter().chain([c])).map(|c| h[c as usize]).fold(f32::MAX, f32::min);
        for &c in &pool {
            shut[c as usize] = true;
            around(c).into_iter().for_each(|d| shut[d as usize] = true);
            let r = (c as u64 ^ (seed as u32 as u64) << 32).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
            h[c as usize] = level - DEPTH.0 - (DEPTH.1 - DEPTH.0) * (r as f32 / (1u64 << 24) as f32);
            lakes.push((c, level));
        }
    }
    lakes.sort_unstable_by_key(|l| l.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sloping swamp with a river through it: pools 1 to 4 m deep cover a good part of it, each of one level that
    /// no ground beside it lies under, no two touching, none at the river; dry biomes keep their ground.
    #[test]
    fn a_swamp_is_cut_into_level_pools_its_ground_holds() {
        let m = 48u32;
        let n = (6 * m * m) as usize;
        let mut h: Vec<f32> = (0..n as u32).map(|c| 10.0 + 0.1 * (c % m) as f32).collect();
        let was = h.clone();
        let biome: Vec<u8> = (0..n as u32).map(|c| if c / (m * m) == 0 && c / m % m < 24 { life::SWAMP } else { life::GRASSLAND }).collect();
        let rivers: Vec<Reach> = (0..m).rev().map(|i| Reach { cell: 12 * m + i, to: 12 * m + i.saturating_sub(1), area: 1e7, flow: 0.1 }).collect();
        let mut lakes = Vec::new();
        pools(7, m, &mut h, &biome, &rivers, &mut lakes);
        assert!(lakes.len() as u32 > 24 * m / 8, "{} of {} swamp cells under water", lakes.len(), 24 * m);
        assert!(lakes.windows(2).all(|w| w[0].0 < w[1].0), "sorted, each cell once");
        let level: std::collections::HashMap<u32, f32> = lakes.iter().copied().collect();
        for (&c, &l) in &level {
            let d = l - h[c as usize];
            assert!((1.0..=4.0).contains(&d) && biome[c as usize] == life::SWAMP, "cell {c}: {d} m deep");
            assert!((c / m % m).abs_diff(12) > 4, "cell {c} at the river, 10 m to a side and its bank");
            let (f, i, j) = ((c / (m * m)) as usize, (c % m) as i32, (c / m % m) as i32);
            for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                let (f, i, j) = fold(f, i + di, j + dj, m as i32);
                let e = (f as u32 * m + j as u32) * m + i as u32;
                match level.get(&e) {
                    Some(&o) => assert_eq!(o, l, "two pools touch at {c}"),
                    None => assert!(h[e as usize] >= l && h[e as usize] == was[e as usize], "cell {e} beside the pool at {l} lies at {}", h[e as usize]),
                }
            }
        }
    }
}
