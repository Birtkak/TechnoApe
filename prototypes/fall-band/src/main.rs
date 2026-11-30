//! fall-band spike: a river waterfall as a band of stored 1 m water, fed a coarse flow at its upstream edge and
//! drained over a weir at its downstream edge. See README.md.
#[allow(dead_code)]
mod liquid;
use liquid::{Col, Ground, Liquids, OPEN, U};
use std::time::Instant;

const W: i32 = 6; // channel width, columns y = 1..=6; y = 0 and 7 are banks
const BANK: i32 = 50;
const POOL_FLOOR: i32 = 39; // the reach above the sill: a pool 1 m under the lip
const LIP: i32 = 40;
const DROP: i32 = 12;
const PLUNGE: i32 = 8; // plunge pool columns, floor 3 m under the run-out
const RUN: i32 = LIP - DROP; // run-out floor 28, the weir's crest at the band's end
const STEPS: u64 = 60; // a second

struct Band {
    lu: i32, // columns above the lip
    ld: i32, // run-out columns after the plunge pool
    lw: i32, // width of the reach above the lip but its last 8 columns (W: a channel; more: a lake)
}

impl Band {
    fn nx(&self) -> i32 {
        self.lu + 1 + PLUNGE + self.ld
    }
    fn lip(&self) -> i32 {
        self.lu
    }
    fn width(&self, x: i32) -> i32 {
        if x < self.lip() - 8 { self.lw } else { W }
    }
    fn floor(&self, x: i32, y: i32) -> i32 {
        if !(1..=self.width(x)).contains(&y) {
            return BANK;
        }
        let l = self.lip();
        if x < l {
            POOL_FLOOR
        } else if x == l {
            LIP
        } else if x <= l + PLUNGE {
            RUN - 3
        } else {
            RUN
        }
    }
    fn cols(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        (0..self.nx()).flat_map(move |x| (1..=self.width(x)).map(move |y| (x, y)))
    }
}

impl Ground for Band {
    fn gaps(&self, c: Col) -> Vec<(i32, i32)> {
        vec![(self.floor(c.i(), c.j()), OPEN)]
    }
    fn generated(&self, _c: Col) -> (i64, i64) {
        (0, 0)
    }
    fn neighbours(&self, c: Col) -> [Option<Col>; 4] {
        let (x, y) = (c.i(), c.j());
        [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].map(|(a, b)| ((0..self.nx()).contains(&a) && (0..self.lw + 2).contains(&b)).then(|| col(a, b)))
    }
}

fn col(x: i32, y: i32) -> Col {
    Col::new(0, 0, x, y)
}

/// A band and its water, with the ledger of what crossed its edges.
struct Run {
    g: Band,
    w: Liquids,
    q: f64, // m3/s fed
    steps: u64,
    fed: i64,
    drained: i64,
    start: i64,
    /// The downstream edge held at this stage (m), the coarse river's level there, instead of a free overfall.
    hold: Option<f64>,
}

impl Run {
    /// Every column stored; `fill(x)` the level (m) a column starts at, None dry.
    fn new(lu: i32, ld: i32, q: f64, cut: i32, fill: impl Fn(&Band, i32) -> Option<f64>) -> Run {
        Run::make(Band { lu, ld, lw: W }, q, cut, fill)
    }
    fn make(g: Band, q: f64, cut: i32, fill: impl Fn(&Band, i32) -> Option<f64>) -> Run {
        let mut w = Liquids::default();
        w.cut = cut.abs();
        w.cut_fast = cut < 0; // -2: the fall's links and every fast link cut
        w.wake_shore = std::env::var("ENGINE_AS_IS").is_err(); // the second patch off: the engine as it is
        for x in 0..g.nx() {
            for y in 0..g.lw + 2 {
                w.materialize(&g, col(x, y));
            }
        }
        for (x, y) in g.cols().collect::<Vec<_>>() {
            if let Some(l) = fill(&g, x) {
                let f = g.floor(x, y);
                let u = ((l - f as f64) * U as f64).round() as i64;
                if u > 0 {
                    w.pour(&g, col(x, y), f, u);
                }
            }
        }
        let start = w.total();
        Run { g, w, q, steps: 0, fed: 0, drained: 0, start, hold: None }
    }
    /// Sills full: the pool to the lip, the plunge pool to the run-out (what a coarse store knows of its lakes).
    fn at_sills(lu: i32, ld: i32, q: f64, cut: i32) -> Run {
        Run::new(lu, ld, q, cut, |g, x| Some(if x <= g.lip() { LIP as f64 } else { RUN as f64 }))
    }
    fn step(&mut self) {
        // the coarse flow poured in at the upstream edge, whole units, spread over the width
        let per = self.q * U as f64 / STEPS as f64;
        let due = (per * (self.steps + 1) as f64) as i64 - (per * self.steps as f64) as i64;
        let w0 = self.g.width(0);
        for y in 1..=w0 {
            let u = due / w0 as i64 + ((y as i64 - 1) < due % w0 as i64) as i64;
            if u > 0 {
                self.w.pour(&self.g, col(0, y), POOL_FLOOR, u);
                self.fed += u;
            }
        }
        self.w.step(&self.g);
        // a free overfall at the band's end: q = 1.705 h^1.5 m3/s a metre of width (broad-crested weir)
        let x = self.g.nx() - 1;
        if let Some(stage) = self.hold {
            // the engine's downstream open end: put back to the stage after the step, the difference to the coarse store
            for y in 1..=W {
                let d = ((self.surface(x, y) - stage) * U as f64) as i64;
                if d > 0 {
                    self.drained += self.w.scoop(&self.g, col(x, y), RUN, d);
                } else if d < 0 {
                    self.w.pour(&self.g, col(x, y), RUN, -d);
                    self.drained += d;
                }
            }
            self.steps += 1;
            return;
        }
        for y in 1..=W {
            let h = (self.surface(x, y) - RUN as f64).max(0.0);
            let u = (1.705 * h.powf(1.5) / STEPS as f64 * U as f64) as i64;
            if u > 0 {
                self.drained += self.w.scoop(&self.g, col(x, y), RUN, u);
            }
        }
        self.steps += 1;
    }
    fn surface(&self, x: i32, y: i32) -> f64 {
        self.w.column(col(x, y)).unwrap().last().unwrap().surface() as f64 / U as f64
    }
    /// Mean surface across the channel at x.
    fn level(&self, x: i32) -> f64 {
        (1..=self.g.width(x)).map(|y| self.surface(x, y)).sum::<f64>() / self.g.width(x) as f64
    }
    fn ledger(&self) -> i64 {
        self.w.total() - (self.start + self.fed - self.drained)
    }
    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * STEPS as f64) as u64 {
            self.step();
        }
    }
    /// The fall's shape: the 4 columns to the lip, the plunge pool's mean, the run-out's first 3.
    fn shape(&self) -> Vec<f64> {
        let l = self.g.lip();
        let mut s: Vec<f64> = (l - 3..=l).map(|x| self.level(x)).collect();
        s.push((l + 1..=l + PLUNGE).map(|x| self.level(x)).sum::<f64>() / PLUNGE as f64);
        s.extend((l + PLUNGE + 1..=l + PLUNGE + 3).map(|x| self.level(x)));
        s
    }
    /// `shape` averaged over `seconds`, sampled every 6 steps (the plunge pool churns).
    fn mean_shape(&mut self, seconds: f64) -> Vec<f64> {
        let mut acc = vec![0.0; 8];
        let mut n = 0.0;
        for k in 0..(seconds * STEPS as f64) as u64 {
            self.step();
            if k % 6 == 0 {
                acc.iter_mut().zip(self.shape()).for_each(|(a, s)| *a += s);
                n += 1.0;
            }
        }
        acc.iter().map(|a| a / n).collect()
    }
    /// Water of each 8-column coarse cell (x / 8), units: what the band hands back.
    fn cells(&self) -> Vec<i64> {
        let mut v = vec![0i64; (self.g.nx() as usize).div_ceil(8)];
        for (x, y) in self.g.cols() {
            v[(x / 8) as usize] += self.w.column(col(x, y)).unwrap().map(|n| n.water).sum::<i64>();
        }
        v
    }
}

/// The level (m) a cell's water lies at spread flat over its columns' floors, and that per column (a coarse store's
/// drawn surface; a dry column keeps its floor).
fn flat(g: &Band, cell: i32, units: i64) -> f64 {
    let xs: Vec<i32> = (cell * 8..(cell * 8 + 8).min(g.nx())).collect();
    let floors: Vec<f64> = xs.iter().flat_map(|&x| (1..=W).map(move |y| g.floor(x, y) as f64)).collect();
    let vol = units as f64 / U as f64;
    let (mut lo, mut hi) = (0.0, 100.0);
    for _ in 0..60 {
        let m = (lo + hi) / 2.0;
        let need: f64 = floors.iter().map(|f| (m - f).max(0.0)).sum();
        if need <= vol { lo = m } else { hi = m }
    }
    lo
}

fn max_diff(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
}

fn q1_q2(q: f64, cut: i32, hour: bool) {
    let mut r = Run::at_sills(32, 32, q, cut);
    r.run(600.0); // settle
    let (aw, st0) = (r.w.awake(), r.w.stepped);
    let t = Instant::now();
    let mut peak = 0usize;
    for _ in 0..STEPS * 60 {
        r.step();
        peak = peak.max(r.w.awake());
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / (STEPS * 60) as f64;
    let per = (r.w.stepped - st0) as f64 / (STEPS * 60) as f64;
    let l = r.g.lip();
    let probes = [l / 2, l, l + 4, l + PLUNGE + r.g.ld / 2];
    let mut line = format!(
        "{{\"q\":{q},\"cut\":{cut},\"stored\":{},\"awake_after_settle\":{aw},\"awake_peak_60s\":{peak},\"node_steps_a_step\":{per:.0},\"ms_a_step\":{ms:.4},\"ledger\":{}",
        r.g.cols().count(),
        r.ledger()
    );
    if hour {
        let mut lo = [f64::MAX; 4];
        let mut hi = [f64::MIN; 4];
        let (mut vlo, mut vhi) = (i64::MAX, i64::MIN);
        let mut worst_ledger = 0i64;
        let (f0, d0) = (r.fed, r.drained);
        let t = Instant::now();
        for k in 0..STEPS * 3600 {
            r.step();
            if k % 60 == 0 {
                let v = r.w.total();
                (vlo, vhi) = (vlo.min(v), vhi.max(v));
                worst_ledger = worst_ledger.max(r.ledger().abs());
                // levels as 1 s means are noisy in the plunge pool: sample, the spread is what drifts
                for (i, &x) in probes.iter().enumerate() {
                    let s = r.level(x);
                    (lo[i], hi[i]) = (lo[i].min(s), hi[i].max(s));
                }
            }
        }
        let cpu = t.elapsed().as_secs_f64();
        let inq = (r.fed - f0) as f64 / U as f64 / 3600.0;
        let outq = (r.drained - d0) as f64 / U as f64 / 3600.0;
        line += &format!(
            ",\"hour_cpu_s\":{cpu:.1},\"in_m3s\":{inq:.4},\"out_m3s\":{outq:.4},\"stored_m3_lo_hi\":[{:.2},{:.2}],\"worst_ledger_units\":{worst_ledger},\"levels_lo_hi\":{{\"mid_reach\":[{:.3},{:.3}],\"lip\":[{:.3},{:.3}],\"pool\":[{:.3},{:.3}],\"runout\":[{:.3},{:.3}]}}",
            vlo as f64 / U as f64,
            vhi as f64 / U as f64,
            lo[0], hi[0], lo[1], hi[1], lo[2], hi[2], lo[3], hi[3]
        );
    }
    println!("{line}}}");
}

/// Q3: the fall's shape against reach lengths, each against the 64-column reference.
fn q3(q: f64) {
    let shape = |lu: i32, ld: i32| {
        let mut r = Run::at_sills(lu, ld, q, 2);
        r.run(600.0);
        (r.mean_shape(120.0), r.g.cols().count())
    };
    let (refr, _) = shape(64, 64);
    let mut rr = Run::at_sills(64, 64, q, 2);
    rr.run(600.0);
    let base = rr.g.lip() + PLUNGE;
    let mut stage = vec![0.0; 64];
    for _ in 0..200 {
        rr.run(0.5);
        for (k, s) in stage.iter_mut().enumerate() {
            *s += rr.level(base + 1 + k as i32) / 200.0;
        }
    }
    let held = |ld: i32| {
        let mut r = Run::at_sills(64, ld, q, 2);
        r.hold = Some(stage[ld as usize - 1]);
        r.run(600.0);
        (r.mean_shape(120.0), r.ledger())
    };
    let fmt = |s: &[f64]| s.iter().map(|v| format!("{v:.3}")).collect::<Vec<_>>().join(",");
    println!("{{\"q\":{q},\"ref_shape\":[{}]}}", fmt(&refr));
    for n in [4, 8, 16, 32] {
        let (up, cu) = shape(n, 64);
        let (dn, cd) = shape(64, n);
        let (hd, hl) = held(n);
        println!(
            "{{\"q\":{q},\"len\":{n},\"upstream_short_cm\":{:.1},\"upstream_cols\":{cu},\"downstream_short_cm\":{:.1},\"downstream_cols\":{cd},\"downstream_held_cm\":{:.1},\"held_ledger\":{hl},\"up\":[{}],\"dn\":[{}]}}",
            max_diff(&up, &refr) * 100.0,
            max_diff(&dn, &refr) * 100.0,
            max_diff(&hd, &refr) * 100.0,
            fmt(&up),
            fmt(&dn)
        );
    }
}

/// Q4: the band handed back to 8-column coarse cells while it runs, then made again from those cells' water.
fn q4(q: f64) {
    let mut r = Run::at_sills(32, 32, q, 2);
    r.run(600.0);
    let live: Vec<f64> = (0..r.g.nx()).map(|x| r.level(x)).collect();
    // remove: every unit to its cell
    let cells = r.cells();
    let handed: i64 = cells.iter().sum();
    let lost = r.start + r.fed - r.drained - handed;
    let drawn: Vec<f64> = (0..r.g.nx()).map(|x| flat(&r.g, x / 8, cells[(x / 8) as usize]).max(r.g.floor(x, 1) as f64)).collect();
    let l = r.g.lip();
    let fall_cell = l / 8;
    let pop = |pick: &dyn Fn(i32) -> bool| (0..r.g.nx()).filter(|&x| pick(x) && live[x as usize] > r.g.floor(x, 1) as f64 + 0.001).map(|x| (live[x as usize] - drawn[x as usize]).abs()).fold(0.0, f64::max);
    let pop_up = pop(&|x| x / 8 < fall_cell);
    let pop_fall = pop(&|x| (fall_cell..=(l + PLUNGE) / 8).contains(&(x / 8)));
    let pop_down = pop(&|x| x / 8 > (l + PLUNGE) / 8);
    // create again from the cells, water running in at once
    let cells2 = cells.clone();
    let mut b = Run::new(32, 32, q, 2, move |g, x| Some(flat(g, x / 8, cells2[(x / 8) as usize])));
    // each cell's rounding put right in its deepest column, so the band holds every unit handed, cell by cell
    for (k, (&want, have)) in cells.iter().zip(b.cells()).enumerate() {
        let (x, y) = b.g.cols().filter(|&(x, _)| x / 8 == k as i32).max_by_key(|&(x, y)| ((b.surface(x, y) - b.g.floor(x, y) as f64) * 1e4) as i64).unwrap();
        let d = want - have;
        let f = b.g.floor(x, y);
        if d > 0 {
            b.w.pour(&b.g, col(x, y), f, d);
        } else if d < 0 {
            assert_eq!(b.w.scoop(&b.g, col(x, y), f, -d), -d);
        }
    }
    b.start = b.w.total();
    let made = b.w.total();
    let unit_diff = made - handed;
    // how far it swings and how long until every column is within 1 cm of the live profile it left
    let mut worst = 0.0f64;
    let mut back = None;
    let mut out_lo_hi = (f64::MAX, f64::MIN);
    for s in 0..600 {
        let d0 = b.drained;
        b.run(1.0);
        let lv: Vec<f64> = (0..b.g.nx()).map(|x| b.level(x)).collect();
        let off = (0..b.g.nx() as usize).filter(|&x| x as i32 <= l || x as i32 > l + PLUNGE).map(|x| (lv[x] - live[x]).abs()).fold(0.0, f64::max);
        worst = worst.max(off);
        let o = (b.drained - d0) as f64 / U as f64;
        out_lo_hi = (out_lo_hi.0.min(o), out_lo_hi.1.max(o));
        if back.is_none() && off < 0.01 {
            back = Some(s + 1);
        }
    }
    // a cold band: only the flow is known, every column dry
    let mut c = Run::new(32, 32, q, 2, |_, _| None);
    let full = r.w.total();
    let mut filled = None;
    for s in 0..3600 {
        c.run(1.0);
        if filled.is_none() && c.w.total() as f64 >= 0.99 * full as f64 {
            filled = Some(s + 1);
            break;
        }
    }
    println!(
        "{{\"q\":{q},\"handed_units\":{handed},\"lost_units\":{lost},\"rebuilt_minus_handed_units\":{unit_diff},\"pop_on_removal_m\":{{\"upstream_cells\":{pop_up:.3},\"fall_cells\":{pop_fall:.3},\"downstream_cells\":{pop_down:.3}}},\"rebuilt_worst_off_m\":{worst:.3},\"rebuilt_within_1cm_s\":{},\"rebuilt_out_m3s_lo_hi\":[{:.3},{:.3}],\"rebuilt_ledger\":{},\"cold_99pct_s\":{}}}",
        back.map_or("null".into(), |s| s.to_string()),
        out_lo_hi.0,
        out_lo_hi.1,
        b.ledger(),
        filled.map_or("null".into(), |s| s.to_string())
    );
}

fn main() {
    let what = std::env::args().nth(1).unwrap_or_default();
    for q in [0.2, 2.0, 20.0] {
        match what.as_str() {
            "q1" => {
                q1_q2(q, 0, false);
                q1_q2(q, 2, false);
            }
            "q2" => {
                q1_q2(q, 0, true);
                q1_q2(q, 2, true);
                q1_q2(q, -2, true);
            }
            "q3" => q3(q),
            "q4" => q4(q),
            _ => {}
        }
    }
    if what == "profile" {
        lake_profile(2.0, -2);
        lake_profile(0.2, -2);
    }
    if what == "lake" {
        // a lake-like reach: 200 columns above the lip, where the cut lets the far water sleep
        for q in [0.2, 2.0, 20.0] {
            for cut in [0, 2, -2] {
                let mut r = Run::make(Band { lu: 72, ld: 16, lw: 64 }, q, cut, |g, x| Some(if x <= g.lip() { LIP as f64 } else { RUN as f64 }));
                r.run(600.0);
                let st0 = r.w.stepped;
                let t = Instant::now();
                r.run(60.0);
                let ms = t.elapsed().as_secs_f64() * 1000.0 / 3600.0;
                println!("{{\"lake\":\"64x64 + 8x6 outlet\",\"q\":{q},\"cut\":{cut},\"stored\":{},\"awake\":{},\"node_steps_a_step\":{:.0},\"ms_a_step\":{ms:.4},\"ledger\":{}}}", r.g.cols().count(), r.w.awake(), (r.w.stepped - st0) as f64 / 3600.0, r.ledger());
            }
        }
    }
}

/// Diagnosis: the wide lake's surface along its length after settling (the 3 cm `SETTLE_DH` test).
#[allow(dead_code)]
pub fn lake_profile(q: f64, cut: i32) {
    let mut r = Run::make(Band { lu: 72, ld: 16, lw: 64 }, q, cut, |g, x| Some(if x <= g.lip() { LIP as f64 } else { RUN as f64 }));
    r.run(600.0);
    let xs = [0, 1, 2, 8, 16, 32, 48, 63, 64, 68, 71, 72];
    let lv: Vec<String> = xs.iter().map(|&x| format!("{x}:{:.3}", r.level(x))).collect();
    let across: Vec<String> = [1, 16, 32, 48, 64].iter().map(|&y| format!("{:.3}", r.surface(32, y))).collect();
    println!("{{\"q\":{q},\"cut\":{cut},\"along\":\"{}\",\"across_x32\":\"{}\",\"awake\":{}}}", lv.join(" "), across.join(" "), r.w.awake());
}
