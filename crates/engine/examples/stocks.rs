//! What every world but the home gives a player who lands somewhere on it: how much of each of its ores the ground really holds, and how
//! far the nearest lies from a landing place, over worlds as they are made today.
//!   cargo run --profile play -p engine --example stocks -- seeds=1,2,3 only=Mars,Titan planet=12288
//! A line an ore: bodies, blocks and ingots in the ground, and metres over the ground to the nearest body from 400 places spread evenly
//! (half of them, nine in ten, the worst), then from places on the kind of ground it keeps to, which the map and the journal show. A line a block that lies on or just under the ground and is found nowhere at home: its share of the
//! ground, and the same distances. Marks: `NONE` nothing of it is there, `FAR` from nine in ten places on its own ground it is over 1,500 m.
use engine::{blocks::BLOCKS, bodies, costs::COSTS, items::ITEMS, ore, ore::MINERALS, world::World};
use glam::DVec3;
use std::collections::BTreeMap;

const PLACES: usize = 400;
const LOOKED: usize = 30_000;
const FAR: f64 = 1500.0;

/// `n` ways spread evenly over the ball.
fn spread(n: usize) -> impl Iterator<Item = DVec3> {
    let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    (0..n).map(move |k| {
        let z = 1.0 - (2.0 * k as f64 + 1.0) / n as f64;
        let (r, a) = ((1.0 - z * z).sqrt(), golden * k as f64);
        DVec3::new(r * a.cos(), r * a.sin(), z)
    })
}

/// Metres from each landing place to the nearest of `at`: the middle one, nine in ten, the worst.
fn far(radius: f64, at: &[DVec3]) -> (f64, f64, f64) {
    far_from(&spread(PLACES).collect::<Vec<_>>(), radius, at)
}

fn far_from(places: &[DVec3], radius: f64, at: &[DVec3]) -> (f64, f64, f64) {
    let mut m: Vec<f64> = places.iter().map(|p| radius * at.iter().map(|d| d.dot(*p)).fold(-1.0, f64::max).clamp(-1.0, 1.0).acos()).collect();
    m.sort_by(f64::total_cmp);
    (m[m.len() / 2], m[m.len() * 9 / 10], m[m.len() - 1])
}

/// How a small ship finds the ground where it happens to come down on body `i`: level, too steep, in water or in lava; and whether there is a level
/// place within reach of `site::Search`.
fn land(w: &mut World, i: usize, body: std::sync::Arc<engine::world::Body>) {
    use engine::landing::Spot;
    w.put(i, body);
    let b = w.bodies[i].clone();
    let (mut even, mut steep, mut wet, mut hot, mut none, mut worst) = (0, 0, 0, 0, 0, 0);
    let dirs: Vec<DVec3> = spread(PLACES).collect();
    for &d in &dirs {
        // (the first place looked at is the one under it)
        let mut s = engine::site::Search::new(i, d, 4.0);
        let found = s.step(w, usize::MAX).expect("it looks until it knows");
        let moved = found.0.distance(d.normalize()) * b.radius > 0.5;
        let burns = |d: DVec3| w.fluid_surface(b.centre + d * (b.height(d) + 0.5)).is_some() && w.water_surface(b.centre + d * (b.height(d) + 0.5)).is_none();
        if burns(d) {
            hot += 1;
        } else if !moved && found.1 == Spot::Even {
            even += 1;
        } else if w.water_surface(b.centre + d * (b.height(d) + 0.5)).is_some() {
            wet += 1;
        } else {
            steep += 1;
        }
        match found.1 {
            Spot::Even if !burns(found.0) => {}
            Spot::Uneven(n) => (none, worst) = (none + 1, worst.max(n)),
            _ => none += 1,
        }
    }
    let p = |n: i32| 100.0 * n as f64 / PLACES as f64;
    println!("  landing: {:.0}% level, {:.0}% uneven, {:.0}% in water, {:.0}% in another liquid; no level ground within 48 m of {:.0}% (worst {worst} m)", p(even), p(steep), p(wet), p(hot), p(none));
}

fn main() {
    let arg = |k: &str, or: &str| std::env::args().find_map(|a| a.strip_prefix(&format!("{k}=")).map(str::to_string)).unwrap_or(or.into());
    let n: i32 = arg("planet", &bodies::NEW_TERRA.to_string()).parse().expect("planet=columns");
    let only = arg("only", "");
    for seed in arg("seeds", "1,2,3").split(',').map(|s| s.parse::<i32>().expect("seeds=1,2,3")) {
        let mut w = World::baked_lazy(n, bodies::moon_columns(n), seed, 1.0, engine::world::GENERATION, true);
        for i in 1..w.bodies.len() {
            if !only.is_empty() && !only.split(',').any(|o| o == w.bodies[i].name) {
                continue;
            }
            let made = w.loader(i).map(|l| std::sync::Arc::new(l().expect("its map")));
            let b = made.as_ref().unwrap_or(&w.bodies[i]).clone();
            let b = &b;
            if b.gas {
                continue;
            }
            println!("== {} (seed {seed}): {:.0} m through, map {}", b.name, 2.0 * b.radius, b.map().is_some());
            for (k, kind) in MINERALS.kinds.iter().enumerate().filter(|(_, k)| k.body == i) {
                let of: Vec<usize> = (0..b.ores.len()).filter(|&o| b.ores[o].kind as usize == k).collect();
                let (mut blocks, mut ingots, mut at, mut least) = (0, 0, Vec::new(), usize::MAX);
                for &o in &of {
                    let cells = ore::cells(b, o);
                    least = least.min(cells.len());
                    blocks += cells.len();
                    ingots += cells.iter().map(|c| b.ores[o].grade(c.x, c.y) as usize).sum::<usize>();
                    if !cells.is_empty() {
                        at.push(b.dir(b.ores[o].face as usize, b.ores[o].at.x, b.ores[o].at.y));
                    }
                }
                if at.is_empty() {
                    println!("  {:22} NONE of {} bodies", kind.name, of.len());
                    continue;
                }
                let (mid, most, worst) = far(b.radius, &at);
                let own: Vec<DVec3> = spread(LOOKED).filter(|d| { let (f, x, y) = b.locate(*d); kind.provinces.contains(&b.col_rock(f as u8, x as i32, y as i32).province) }).collect();
                let on = if own.is_empty() { (0.0, 0.0, 0.0) } else { far_from(&own, b.radius, &at) };
                println!("  {:22} {:4} bodies {blocks:7} blocks (least {least}) {ingots:8} ingots  {mid:5.0} {most:5.0} {worst:5.0} m, on its own ground ({:.1}%) {:.0} {:.0} {:.0} m {}", kind.name, at.len(), 100.0 * own.len() as f64 / LOOKED as f64, on.0, on.1, on.2, if on.1 > FAR { "FAR" } else { "" });
            }
            if let Some(made) = made.clone() {
                land(&mut w, i, made);
            }
            if arg("land", "") == "only" {
                continue;
            }
            let mut lies: BTreeMap<(u16, bool), Vec<DVec3>> = BTreeMap::new();
            for d in spread(LOOKED) {
                let (f, x, y) = b.locate(d);
                let g = b.col_ground(f as u8, x as i32, y as i32, None);
                lies.entry((g[0], true)).or_default().push(d);
                for u in [g[1], g[2]] {
                    if u != g[0] && lies.get(&(u, false)).and_then(|v| v.last()) != Some(&d) {
                        lies.entry((u, false)).or_default().push(d);
                    }
                }
            }
            for ((g, top), at) in &lies {
                let Some(def) = BLOCKS.get(*g) else { continue };
                let (item, _) = engine::edit::yields(*g).unwrap_or((def.rubble.or(def.drops).unwrap_or(*g), 1));
                let (mid, most, worst) = far(b.radius, at);
                println!("  {} {:22} {:5.1}%  {mid:5.0} {most:5.0} {worst:5.0} m  gives {} grade {:?}{}{}", if *top { "top  " } else { "under" }, def.name, 100.0 * at.len() as f64 / LOOKED as f64, ITEMS.name(item), def.grade, if def.later { " NO TOOL" } else { "" }, if COSTS.worlds(item).is_some_and(|v| !v.is_empty()) { " foreign" } else { "" });
            }
        }
    }
}
