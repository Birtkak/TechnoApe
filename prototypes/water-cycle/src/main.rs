//! Water-cycle spike (ADR 0236 stage 3): the engine's air grid over counted land stores on a real baked map.
//! `cargo run --release -- [years=3] [seed=303036600] [planet=6144] [drain=1]`: a year to settle, a year measured
//! against the bake's rest flows and levels, then (drain=1) the lakes drained and timed back to their spill.
//! One JSON-ish line per finding on stdout.
mod land;

use engine::bake::Map;
use land::{Land, To, U};
use std::path::PathBuf;
use std::time::Instant;

/// The bake's file, looked for in `saves/bakes` of this folder and every folder over it (a worktree's checkout
/// keeps none; the main checkout's is shared).
pub fn find_map(seed: i32, n: i32) -> Option<PathBuf> {
    let name = format!("seed-{seed}-planet-{n}-v{}.map", engine::bake::VERSION);
    let mut d = std::env::current_dir().ok()?;
    loop {
        let p = d.join("saves").join("bakes").join(&name);
        if p.exists() {
            return Some(p);
        }
        if !d.pop() {
            return None;
        }
    }
}

pub fn load(seed: i32, n: i32) -> Map {
    let p = find_map(seed, n).unwrap_or_else(|| panic!("no bake of seed {seed} planet {n}: run the game on it once"));
    Map::from_bytes(&std::fs::read(&p).unwrap()).unwrap()
}

pub fn ledger(air: &engine::bake::air::Air, land: &Land) -> i128 {
    air.ledger() + land.held()
}

fn arg(name: &str, def: f64) -> f64 {
    std::env::args().find_map(|a| a.strip_prefix(&format!("{name}=")).map(|v| v.parse().unwrap())).unwrap_or(def)
}

const DT: f32 = 10.0;

fn main() {
    let (seed, n) = (arg("seed", 303036600.0) as i32, arg("planet", 6144.0) as i32);
    let years = arg("years", 3.0) as usize;
    let t0 = Instant::now();
    let map = load(seed, n);
    let year = map.year();
    let mut air = map.climate.as_ref().unwrap().air().unwrap();
    air.year = year;
    air.t = 0.0;
    let mut land = Land::new(&map, &air);
    let channels = land.channel.iter().filter(|&&c| c).count();
    let outlets = land.lakes.iter().filter(|l| l.outlet.is_some()).count();
    println!(
        "{{\"loaded_s\":{:.1},\"year_s\":{year:.0},\"air_columns\":{},\"map_m\":{},\"river_cells\":{},\"channels\":{channels},\"lakes\":{},\"lakes_with_outlet\":{outlets},\"tau_ground_s\":{:.0}}}",
        t0.elapsed().as_secs_f64(),
        air.n,
        map.m,
        land.s.len(),
        land.lakes.len(),
        land::TAU_GROUND
    );
    let start = ledger(&air, &land);
    if arg("diag", 0.0) > 0.0 {
        diag(&map, &land);
        let (d, l) = land.drained(&air);
        // the bake's own runoff rule over the year's climate (life.rs stage 6), m^3/s over all land
        let (clim, p) = (map.climate.as_ref().unwrap(), &air.p);
        let formula: f64 = (0..air.n)
            .map(|c| {
                let land = air.area[c] as f64 * (1.0 - air.water[c] as f64).max(0.0);
                let temp = clim.theta[c] - p.cool(clim.ground[c]);
                (clim.rain[c] - 0.02 * temp.max(0.0)).max(0.1 * clim.rain[c]) as f64 * 1e-3 * land / engine::bake::air::DAY
            })
            .sum();
        let rain: f64 = (0..air.n).map(|c| clim.rain[c] as f64 * 1e-3 * air.area[c] as f64 * (1.0 - air.water[c] as f64).max(0.0) / engine::bake::air::DAY).sum();
        println!("{{\"land_km2\":{:.1},\"drained_share\":{:.3},\"pit_share\":{:.3},\"rain_on_land_m3s\":{rain:.2},\"bake_rule_runoff_m3s\":{formula:.2}}}", l / 1e6, d / l, land.pit_share);
        return;
    }
    let mouths: Vec<usize> = (0..land.s.len()).filter(|&k| land.to[k] == To::Sea && land.channel[k]).collect();

    // CPU per game second on one thread: the air's step and the land's apart
    {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
        let (mut ta, mut tl) = (0f64, 0f64);
        let k = 200;
        pool.install(|| {
            for _ in 0..k {
                let sea = air.sea;
                let t = Instant::now();
                air.step(DT);
                ta += t.elapsed().as_secs_f64();
                let t = Instant::now();
                land.step(&mut air, sea, DT as f64);
                tl += t.elapsed().as_secs_f64();
            }
        });
        let per = |x: f64| x / (k as f64 * DT as f64) * 1000.0;
        println!("{{\"cpu_one_thread_ms_per_game_s\":{{\"air\":{:.3},\"land\":{:.3}}},\"air_step_ms\":{:.2},\"land_step_ms\":{:.2}}}", per(ta), per(tl), ta / k as f64 * 1000.0, tl / k as f64 * 1000.0);
    }

    let steps_year = (year / DT as f64).round() as usize;
    let drain = arg("drain", 1.0) > 0.0;
    // the lakes drained at the start of the last year, and when each was back at its spill
    let mut refill: Vec<(usize, f64, Option<f64>, Option<f64>)> = Vec::new();
    for y in 0..years {
        land.clear();
        let (mut sea_lo, mut sea_hi) = (f64::MAX, 0f64);
        let mut to_sea_day = 0f64;
        let day_steps = (engine::bake::air::DAY / DT as f64) as usize;
        if drain && y + 1 == years && years > 1 {
            for (l, lake) in land.lakes.iter_mut().enumerate() {
                if lake.outlet.is_some() && lake.rest > 0 {
                    air.sea += lake.v;
                    lake.v = 0;
                    refill.push((l, 0.0, None, None));
                }
            }
        }
        let t = Instant::now();
        for s in 0..steps_year {
            let sea = air.sea;
            air.step(DT);
            let mouth: i64 = mouths.iter().map(|&k| land.out[k]).sum();
            land.step(&mut air, sea, DT as f64);
            let mouth2: i64 = mouths.iter().map(|&k| land.out[k]).sum();
            to_sea_day += (mouth2 - mouth) as f64;
            if (s + 1) % day_steps == 0 {
                let q = to_sea_day / U / engine::bake::air::DAY;
                sea_lo = sea_lo.min(q);
                sea_hi = sea_hi.max(q);
                to_sea_day = 0.0;
            }
            for r in refill.iter_mut() {
                let lake = &land.lakes[r.0];
                let tt = (s + 1) as f64 * DT as f64;
                if r.2.is_none() && lake.v as f64 >= 0.9 * lake.rest as f64 {
                    r.2 = Some(tt);
                }
                if r.3.is_none() && lake.v >= lake.rest {
                    r.3 = Some(tt);
                }
            }
        }
        let wall = t.elapsed().as_secs_f64();
        // the year's mean flows against the bake's
        let mut ratios: Vec<(f64, f64)> = Vec::new();
        let (mut mouth_q, mut mouth_rest) = (0f64, 0f64);
        for k in 0..land.s.len() {
            if !land.channel[k] {
                continue;
            }
            let q = land.out[k] as f64 / U / land.counted;
            let q0 = land.q_rest[k] as f64;
            if land.to[k] == To::Sea {
                mouth_q += q;
                mouth_rest += q0;
            }
            if q0 > 0.01 {
                ratios.push((q / q0, q0));
            }
        }
        ratios.sort_by(|a, b| a.0.total_cmp(&b.0));
        let qtl = |f: f64| ratios[((ratios.len() - 1) as f64 * f) as usize].0;
        let wlog = ratios.iter().map(|r| r.1 * r.0.max(1e-6).ln().abs()).sum::<f64>() / ratios.iter().map(|r| r.1).sum::<f64>();
        // the lakes against their spill
        let mut heads: Vec<f64> = land.lakes.iter().filter(|l| l.outlet.is_some() && l.rest > 0).map(|l| l.level(l.v) - l.spill).collect();
        heads.sort_by(f64::total_cmp);
        let hq = |f: f64| heads[((heads.len() - 1) as f64 * f) as usize];
        let below = heads.iter().filter(|&&h| h < -0.01).count();
        let drift = ledger(&air, &land) - start;
        println!(
            "{{\"year\":{y},\"wall_s\":{wall:.1},\"ledger_drift\":{drift},\"flow_ratio_q10_q50_q90\":[{:.3},{:.3},{:.3}],\"flow_weighted_mean_abs_log\":{wlog:.3},\"cells_compared\":{},\"to_sea_m3s\":{mouth_q:.2},\"to_sea_baked_m3s\":{mouth_rest:.2},\"to_sea_daily_lo_hi\":[{sea_lo:.2},{sea_hi:.2}],\"lake_head_m_q10_q50_q90_max\":[{:.3},{:.3},{:.3},{:.3}],\"lakes_under_spill\":{below},\"lake_evap_short\":{},\"air_runoff_m3s\":{:.2},\"routed_m3s\":{:.2}}}",
            qtl(0.1),
            qtl(0.5),
            qtl(0.9),
            ratios.len(),
            hq(0.1),
            hq(0.5),
            hq(0.9),
            hq(1.0),
            land.short,
            land.ran as f64 / U / land.counted,
            land.routed as f64 / U / land.counted
        );
    }
    if !refill.is_empty() {
        let day = engine::bake::air::DAY;
        let mut back: Vec<f64> = refill.iter().filter_map(|r| r.3).map(|t| t / day).collect();
        back.sort_by(f64::total_cmp);
        let not_back = refill.len() - back.len();
        let q = |f: f64| if back.is_empty() { f64::NAN } else { back[((back.len() - 1) as f64 * f) as usize] };
        println!("{{\"refill_lakes\":{},\"back_to_spill_game_days_q10_q50_q90\":[{:.1},{:.1},{:.1}],\"not_back_in_a_year\":{not_back}}}", refill.len(), q(0.1), q(0.5), q(0.9));
        // the largest few, by hand
        let mut big: Vec<_> = refill.iter().collect();
        big.sort_by(|a, b| land.lakes[b.0].rest.cmp(&land.lakes[a.0].rest));
        for r in big.iter().take(8) {
            let l = &land.lakes[r.0];
            println!(
                "{{\"lake\":{},\"cells\":{},\"area_m2\":{:.0},\"volume_m3\":{:.0},\"to_90pct_days\":{:?},\"to_spill_days\":{:?}}}",
                r.0,
                l.cells,
                l.area(),
                l.rest as f64 / U,
                r.2.map(|t| (t / day * 10.0).round() / 10.0),
                r.3.map(|t| (t / day * 10.0).round() / 10.0)
            );
        }
    }
}

/// Where the bake's flow goes: into lakes with and without an outlet, and to the sea.
fn diag(map: &Map, land: &Land) {
    let (mut into_lake, mut into_closed, mut to_sea, mut inner) = (0f64, 0f64, 0f64, 0usize);
    let mut fed = std::collections::BTreeSet::new();
    for (k, r) in map.rivers.iter().enumerate() {
        if !land.channel[k] {
            inner += 1;
            continue;
        }
        match land.to[k] {
            To::Lake(l) => {
                into_lake += r.flow as f64;
                fed.insert(l);
                if land.lakes[l as usize].outlet.is_none() {
                    into_closed += r.flow as f64;
                }
            }
            To::Sea => to_sea += r.flow as f64,
            _ => {}
        }
    }
    let closed_fed = fed.iter().filter(|&&l| land.lakes[l as usize].outlet.is_none()).count();
    println!("{{\"river_cells_in_lakes\":{inner},\"lakes_fed\":{},\"closed_lakes_fed\":{closed_fed},\"q_into_lakes\":{into_lake:.2},\"q_into_closed_lakes\":{into_closed:.2},\"q_to_sea\":{to_sea:.2}}}", fed.len());
}

#[cfg(test)]
mod tests;
