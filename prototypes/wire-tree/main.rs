// Throwaway spike (docs/research/multiblocks-and-electricity.md): what one wire network of 10,000 nodes costs to solve,
// three ways. No dependencies: `rustc -O main.rs && ./main`. One JSON line.
//   pool:    supply and demand summed, one share for all (what engine::power does today).
//   tree:    the flow in every cable summed up the tree in one pass, its loss I2R at one voltage, twice (the second
//            pass counts the first's loss as demand).
//   relaxed: a voltage a node, Gauss-Seidel sweeps until no node moves 1 mV: cold, and warm after one load doubles.
use std::hint::black_box;
use std::time::Instant;

const N: usize = 10_000;
const V: f64 = 240.0;

struct Net {
    parent: Vec<usize>,
    /// Ohm of the cable from node i to its parent.
    r: Vec<f64>,
    load: Vec<f64>,
    supply: Vec<f64>,
}

fn rnd(s: &mut u64) -> f64 {
    *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*s >> 33) as f64 / (1u64 << 31) as f64
}

/// A tree whose node i hangs from one of the `reach` before it: 5 % sources of 3 kW, 60 % loads of 60 to 300 W, the
/// rest junctions; every cable 1 to 30 m of 10 mm2 copper (1.72 mOhm a metre).
fn build(reach: usize) -> Net {
    let mut s = 1u64;
    let mut n = Net { parent: vec![0; N], r: vec![0.0; N], load: vec![0.0; N], supply: vec![0.0; N] };
    for i in 1..N {
        let lo = i.saturating_sub(reach);
        n.parent[i] = lo + (rnd(&mut s) * (i - lo) as f64) as usize;
        n.r[i] = 0.00172 * (1.0 + rnd(&mut s) * 29.0);
        let k = rnd(&mut s);
        if k < 0.05 {
            n.supply[i] = 3000.0;
        } else if k < 0.65 {
            n.load[i] = 60.0 + rnd(&mut s) * 240.0;
        }
    }
    n
}

fn pool(n: &Net) -> f64 {
    let (want, can): (f64, f64) = (n.load.iter().sum(), n.supply.iter().sum());
    (can / want).min(1.0)
}

/// The share the loads get, the loss (W) and the most any cable carries (W).
fn tree(n: &Net, flow: &mut [f64]) -> (f64, f64, f64) {
    let (want, can): (f64, f64) = (n.load.iter().sum(), n.supply.iter().sum());
    let (mut share, mut loss, mut most) = (1.0, 0.0, 0.0f64);
    for _ in 0..2 {
        share = ((can - loss) / want).clamp(0.0, 1.0);
        let give = ((want * share + loss) / can).min(1.0);
        for i in 0..N {
            flow[i] = n.load[i] * share - n.supply[i] * give;
        }
        (loss, most) = (0.0, 0.0);
        for i in (1..N).rev() {
            flow[n.parent[i]] += flow[i];
            let a = flow[i] / V;
            loss += a * a * n.r[i];
            most = most.max(flow[i].abs());
        }
    }
    (share, loss, most)
}

/// Sweeps until no node's voltage moves 1 mV (at most `cap`): a source is V behind 0.5 Ohm, a load a conductance.
fn relaxed(n: &Net, kids: &[Vec<usize>], v: &mut [f64], cap: usize) -> usize {
    for sweep in 1..=cap {
        let mut moved = 0.0f64;
        for i in 0..N {
            let (mut num, mut den) = (0.0, n.load[i] / (V * V));
            if n.supply[i] > 0.0 {
                num += V / 0.5;
                den += 1.0 / 0.5;
            }
            if i > 0 {
                num += v[n.parent[i]] / n.r[i];
                den += 1.0 / n.r[i];
            }
            for &k in &kids[i] {
                num += v[k] / n.r[k];
                den += 1.0 / n.r[k];
            }
            let to = num / den;
            moved = moved.max((to - v[i]).abs());
            v[i] = to;
        }
        if moved < 1e-3 {
            return sweep;
        }
    }
    cap
}

fn main() {
    let mut out = Vec::new();
    for reach in [4, 50, 2000] {
        let mut n = build(reach);
        let mut depth = vec![0usize; N];
        let mut kids = vec![Vec::new(); N];
        for i in 1..N {
            depth[i] = depth[n.parent[i]] + 1;
            kids[n.parent[i]].push(i);
        }
        let reps = 2000;
        let t = Instant::now();
        for _ in 0..reps {
            black_box(pool(black_box(&n)));
        }
        let pool_us = t.elapsed().as_secs_f64() * 1e6 / reps as f64;
        let mut flow = vec![0.0; N];
        let t = Instant::now();
        let mut got = (0.0, 0.0, 0.0);
        for _ in 0..reps {
            got = tree(black_box(&n), &mut flow);
        }
        let tree_us = t.elapsed().as_secs_f64() * 1e6 / reps as f64;
        let mut v = vec![V; N];
        let t = Instant::now();
        let cold = relaxed(&n, &kids, &mut v, 20_000);
        let cold_ms = t.elapsed().as_secs_f64() * 1e3;
        let big = (1..N).find(|&i| n.load[i] > 0.0).unwrap();
        n.load[big] *= 2.0;
        let t = Instant::now();
        let warm = relaxed(&n, &kids, &mut v, 20_000);
        let warm_ms = t.elapsed().as_secs_f64() * 1e3;
        out.push(format!(
            "{{\"reach\":{reach},\"depth\":{},\"pool_us\":{pool_us:.1},\"tree_us\":{tree_us:.1},\"share\":{:.3},\"loss_w\":{:.0},\"most_w\":{:.0},\"relaxed_cold_sweeps\":{cold},\"relaxed_cold_ms\":{cold_ms:.1},\"relaxed_warm_sweeps\":{warm},\"relaxed_warm_ms\":{warm_ms:.2}}}",
            depth.iter().max().unwrap(),
            got.0,
            got.1,
            got.2
        ));
    }
    println!("{{\"nodes\":{N},\"runs\":[{}]}}", out.join(","));
}
