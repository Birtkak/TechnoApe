// Throwaway spike (docs/design/networks.md): wire networks with rings. The tree's one pass plus one unknown a ring
// (the current round it) and a small dense solve, against Gauss-Seidel relaxation. No dependencies:
// `rustc -O -C target-cpu=native main.rs && ./main`. One JSON line. BREAK=1 flips a sign to show the checks fail.
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

const N: usize = 10_000;
const V: f64 = 240.0;
const RM: f64 = 0.00172; // ohm a metre of 10 mm2 copper
static BREAK: AtomicBool = AtomicBool::new(false);

struct Net {
    n: usize,
    parent: Vec<usize>,
    r: Vec<f64>,
    load: Vec<f64>,
    supply: Vec<f64>,
    ch: Vec<(usize, usize, f64)>,
}

fn rnd(s: &mut u64) -> f64 {
    *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*s >> 33) as f64 / (1u64 << 31) as f64
}

// Same tree as wire-tree, with the node count a parameter.
fn build(n_: usize, reach: usize) -> Net {
    let mut s = 1u64;
    let mut n = Net { n: n_, parent: vec![0; n_], r: vec![0.0; n_], load: vec![0.0; n_], supply: vec![0.0; n_], ch: vec![] };
    for i in 1..n_ {
        let lo = i.saturating_sub(reach);
        n.parent[i] = lo + (rnd(&mut s) * (i - lo) as f64) as usize;
        n.r[i] = RM * (1.0 + rnd(&mut s) * 29.0);
        let k = rnd(&mut s);
        if k < 0.05 {
            n.supply[i] = 3000.0;
        } else if k < 0.65 {
            n.load[i] = 60.0 + rnd(&mut s) * 240.0;
        }
    }
    n
}

/// k chords between random distinct nodes, never a copy of a tree edge; a prefix of a longer list is the shorter list.
fn chords(n: &Net, k: usize) -> Vec<(usize, usize, f64)> {
    let mut s = 77u64;
    let mut out = vec![];
    while out.len() < k {
        let u = (rnd(&mut s) * n.n as f64) as usize;
        let v = (rnd(&mut s) * n.n as f64) as usize;
        let r = RM * (1.0 + rnd(&mut s) * 29.0);
        if u == v || (u > 0 && n.parent[u] == v) || (v > 0 && n.parent[v] == u) {
            continue;
        }
        out.push((u, v, r));
    }
    out
}

/// A g x g grid, 1 m cables, spanning tree = each row hangs from its left neighbour, column 0 hangs down (a comb);
/// the vertical cables of columns 1.. are the chords. One 3 kW source at the corner (the root), 100 W on every 10th node.
fn slab(g: usize) -> Net {
    let n_ = g * g;
    let mut n = Net { n: n_, parent: vec![0; n_], r: vec![RM; n_], load: vec![0.0; n_], supply: vec![0.0; n_], ch: vec![] };
    for y in 0..g {
        for x in 0..g {
            let i = y * g + x;
            if x > 0 {
                n.parent[i] = i - 1;
            } else if y > 0 {
                n.parent[i] = i - g;
            }
            if x > 0 && y > 0 {
                n.ch.push((i, i - g, RM));
            }
            if i > 0 && i % 10 == 0 {
                n.load[i] = 100.0;
            }
        }
    }
    n.supply[0] = 3000.0;
    n
}

/// Amps injected a node (sources positive); sums to zero.
fn inject(n: &Net) -> Vec<f64> {
    let (want, can): (f64, f64) = (n.load.iter().sum(), n.supply.iter().sum());
    let (share, give) = ((can / want).min(1.0), (want / can).min(1.0));
    (0..n.n).map(|i| (n.supply[i] * give - n.load[i] * share) / V).collect()
}

/// In place: w[i] becomes the current from i to its parent (everything injected at or below i).
fn up(parent: &[usize], w: &mut [f64]) {
    for i in (1..w.len()).rev() {
        w[parent[i]] += w[i];
    }
}

/// Potentials from the flows, node 0 at 0 V: current runs from high to low.
fn down(n: &Net, flow: &[f64], phi: &mut [f64]) {
    phi[0] = 0.0;
    for i in 1..n.n {
        phi[i] = phi[n.parent[i]] + n.r[i] * flow[i];
    }
}

struct Fact {
    k: usize,
    l: Vec<f64>,
}

/// Setup, once a topology: A[d][c] = potential across chord d's ends (v minus u) from a unit current round ring c, plus
/// r_c on the diagonal; then Cholesky. Returns the factor and A (the check wants A).
fn setup(net: &Net) -> (Fact, Vec<f64>) {
    let k = net.ch.len();
    let mut a = vec![0.0; k * k];
    let (mut w, mut phi) = (vec![0.0; net.n], vec![0.0; net.n]);
    for c in 0..k {
        w.fill(0.0);
        let (u, v, rc) = net.ch[c];
        w[v] += 1.0;
        w[u] -= 1.0;
        up(&net.parent, &mut w);
        down(net, &w, &mut phi);
        for d in 0..k {
            a[d * k + c] = phi[net.ch[d].1] - phi[net.ch[d].0];
        }
        a[c * k + c] += rc;
    }
    let mut l = a.clone();
    for j in 0..k {
        for i in j..k {
            let mut s = l[i * k + j];
            for m in 0..j {
                s -= l[i * k + m] * l[j * k + m];
            }
            if i == j {
                assert!(s > 0.0, "A not positive definite at {j}");
                l[j * k + j] = s.sqrt();
            } else {
                l[i * k + j] = s / l[j * k + j];
            }
        }
    }
    (Fact { k, l }, a)
}

/// Two triangular solves in place, K^2.
fn chol_solve(f: &Fact, v: &mut [f64]) {
    let k = f.k;
    for i in 0..k {
        let mut s = v[i];
        for m in 0..i {
            s -= f.l[i * k + m] * v[m];
        }
        v[i] = s / f.l[i * k + i];
    }
    for i in (0..k).rev() {
        v[i] /= f.l[i * k + i];
        let xi = v[i];
        for m in 0..i {
            v[m] -= f.l[i * k + m] * xi;
        }
    }
}

struct Work {
    flow: Vec<f64>,
    phi: Vec<f64>,
    x: Vec<f64>,
}

fn work(net: &Net) -> Work {
    Work { flow: vec![0.0; net.n], phi: vec![0.0; net.n], x: vec![0.0; net.ch.len()] }
}

/// Solve: tree pass, one pass down, chord potentials, K^2, tree pass again with the chords' currents injected.
fn solve(net: &Net, f: &Fact, inj: &[f64], w: &mut Work) {
    w.flow.copy_from_slice(inj);
    up(&net.parent, &mut w.flow);
    down(net, &w.flow, &mut w.phi);
    let sg = if BREAK.load(Ordering::Relaxed) { -1.0 } else { 1.0 };
    for (c, &(u, v, _)) in net.ch.iter().enumerate() {
        w.x[c] = sg * (w.phi[u] - w.phi[v]);
    }
    chol_solve(f, &mut w.x);
    w.flow.copy_from_slice(inj);
    for (c, &(u, v, _)) in net.ch.iter().enumerate() {
        w.flow[u] -= w.x[c];
        w.flow[v] += w.x[c];
    }
    up(&net.parent, &mut w.flow);
}

/// Every edge's current: tree edges 1.. (to the parent), then the chords (u to v).
fn currents(w: &Work, n: usize) -> Vec<f64> {
    let mut c: Vec<f64> = w.flow[1..n].to_vec();
    c.extend_from_slice(&w.x);
    c
}

fn resist(net: &Net) -> Vec<f64> {
    net.r[1..].iter().copied().chain(net.ch.iter().map(|c| c.2)).collect()
}

/// (loss W, most W any edge carries)
fn stats(net: &Net, cur: &[f64]) -> (f64, f64) {
    let r = resist(net);
    (cur.iter().zip(&r).map(|(i, r)| i * i * r).sum(), cur.iter().fold(0.0f64, |m, i| m.max(i.abs())) * V)
}

/// Largest current-law residual at a node over the largest current; largest voltage-law residual round a ring over the
/// largest potential.
fn residuals(net: &Net, inj: &[f64], w: &mut Work) -> (f64, f64) {
    let mut res = inj.to_vec();
    for i in 1..net.n {
        res[i] -= w.flow[i];
        res[net.parent[i]] += w.flow[i];
    }
    for (c, &(u, v, _)) in net.ch.iter().enumerate() {
        res[u] -= w.x[c];
        res[v] += w.x[c];
    }
    let big = currents(w, net.n).iter().fold(0.0f64, |m, i| m.max(i.abs()));
    let kcl = res.iter().fold(0.0f64, |m, r| m.max(r.abs())) / big;
    let fl = w.flow.clone();
    down(net, &fl, &mut w.phi);
    let pmax = w.phi.iter().fold(0.0f64, |m, p| m.max(p.abs()));
    let kvl = net.ch.iter().enumerate().fold(0.0f64, |m, (c, &(u, v, r))| m.max((w.phi[u] - w.phi[v] - r * w.x[c]).abs())) / pmax;
    (kcl, kvl)
}

/// Gauss-Seidel on node potentials (node 0 held at 0 V) until no node moves 1 mV.
struct Adj {
    start: Vec<usize>,
    to: Vec<usize>,
    g: Vec<f64>,
    gsum: Vec<f64>,
}

fn adj(net: &Net) -> Adj {
    let mut e: Vec<Vec<(usize, f64)>> = vec![vec![]; net.n];
    for i in 1..net.n {
        e[i].push((net.parent[i], 1.0 / net.r[i]));
        e[net.parent[i]].push((i, 1.0 / net.r[i]));
    }
    for &(u, v, r) in &net.ch {
        e[u].push((v, 1.0 / r));
        e[v].push((u, 1.0 / r));
    }
    let mut a = Adj { start: vec![0], to: vec![], g: vec![], gsum: vec![] };
    for l in &e {
        a.to.extend(l.iter().map(|x| x.0));
        a.g.extend(l.iter().map(|x| x.1));
        a.gsum.push(l.iter().map(|x| x.1).sum());
        a.start.push(a.to.len());
    }
    a
}

fn relax(a: &Adj, inj: &[f64], phi: &mut [f64], cap: usize) -> usize {
    for sweep in 1..=cap {
        let mut moved = 0.0f64;
        for i in 1..phi.len() {
            let mut num = inj[i];
            for j in a.start[i]..a.start[i + 1] {
                num += phi[a.to[j]] * a.g[j];
            }
            let to = num / a.gsum[i];
            moved = moved.max((to - phi[i]).abs());
            phi[i] = to;
        }
        if moved < 1e-3 {
            return sweep;
        }
    }
    cap
}

fn phi_currents(net: &Net, phi: &[f64]) -> Vec<f64> {
    let mut c: Vec<f64> = (1..net.n).map(|i| (phi[i] - phi[net.parent[i]]) / net.r[i]).collect();
    c.extend(net.ch.iter().map(|&(u, v, r)| (phi[u] - phi[v]) / r));
    c
}

fn err_w(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).fold(0.0f64, |m, (x, y)| m.max((x - y).abs())) * V
}

/// Cold, then warm after one load doubles. Returns the JSON fields; `fact` is None when solver A is not wanted (then
/// the error is not reported).
fn relax_runs(net: &mut Net, fact: Option<&Fact>, cur_a: Option<&[f64]>) -> String {
    let a = adj(net);
    let inj = inject(net);
    let mut phi = vec![0.0; net.n];
    let t = Instant::now();
    let cold = relax(&a, &inj, &mut phi, 20_000);
    let cold_ms = t.elapsed().as_secs_f64() * 1e3;
    let cold_err = cur_a.map(|ca| err_w(&phi_currents(net, &phi), ca));
    let big = (1..net.n).find(|&i| net.load[i] > 0.0).unwrap();
    net.load[big] *= 2.0;
    let inj2 = inject(net);
    let t = Instant::now();
    let warm = relax(&a, &inj2, &mut phi, 20_000);
    let warm_ms = t.elapsed().as_secs_f64() * 1e3;
    let warm_err = fact.map(|f| {
        let mut w = work(net);
        solve(net, f, &inj2, &mut w);
        err_w(&phi_currents(net, &phi), &currents(&w, net.n))
    });
    net.load[big] /= 2.0;
    let f = |e: Option<f64>| e.map_or("null".to_string(), |e| format!("{e:.4}"));
    format!(
        ",\"relax_cold_sweeps\":{cold},\"relax_cold_ms\":{cold_ms:.2},\"relax_cold_err_w\":{},\"relax_warm_sweeps\":{warm},\"relax_warm_ms\":{warm_ms:.3},\"relax_warm_err_w\":{}",
        f(cold_err),
        f(warm_err)
    )
}

/// Dense node equations by Gaussian elimination, node 0 at 0 V: every edge current.
fn dense(net: &Net, inj: &[f64]) -> Vec<f64> {
    let m = net.n - 1;
    let mut a = vec![vec![0.0; m + 1]; m];
    let mut edges: Vec<(usize, usize, f64)> = (1..net.n).map(|i| (i, net.parent[i], net.r[i])).collect();
    edges.extend(net.ch.iter().copied());
    for &(p, q, r) in &edges {
        let g = 1.0 / r;
        for (x, y) in [(p, q), (q, p)] {
            if x > 0 {
                a[x - 1][x - 1] += g;
                if y > 0 {
                    a[x - 1][y - 1] -= g;
                }
            }
        }
    }
    for i in 0..m {
        a[i][m] = inj[i + 1];
    }
    for c in 0..m {
        let p = (c..m).max_by(|&x, &y| a[x][c].abs().partial_cmp(&a[y][c].abs()).unwrap()).unwrap();
        a.swap(c, p);
        for r in c + 1..m {
            let f = a[r][c] / a[c][c];
            if f != 0.0 {
                for k in c..=m {
                    a[r][k] -= f * a[c][k];
                }
            }
        }
    }
    let mut phi = vec![0.0; net.n];
    for c in (0..m).rev() {
        let s: f64 = (c + 1..m).map(|k| a[c][k] * phi[k + 1]).sum();
        phi[c + 1] = (a[c][m] - s) / a[c][c];
    }
    phi_currents(net, &phi)
}

fn checks() {
    // 1: N = 300, K = 20 against the dense node equations.
    let mut net = build(300, 50);
    net.ch = chords(&net, 20);
    let inj = inject(&net);
    let (f, a) = setup(&net);
    let asym = (0..20).flat_map(|d| (0..20).map(move |c| (d, c))).fold(0.0f64, |m, (d, c)| m.max((a[d * 20 + c] - a[c * 20 + d]).abs()));
    let amax = a.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    assert!(asym < 1e-12 * amax, "A not symmetric: {asym}");
    let mut w = work(&net);
    solve(&net, &f, &inj, &mut w);
    let (got, want) = (currents(&w, 300), dense(&net, &inj));
    let big = want.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let worst = got.iter().zip(&want).fold(0.0f64, |m, (g, d)| m.max((g - d).abs() - 1e-9 * d.abs()));
    assert!(worst <= 1e-9 * big, "check 1 failed: worst excess {worst:e} of {big:e}");
    // 3: K = 0 is exactly the tree's flows (summed independently, in watts, as wire-tree did).
    let t = build(N, 50);
    let (want, can): (f64, f64) = (t.load.iter().sum(), t.supply.iter().sum());
    let (share, give) = ((can / want).min(1.0), (want / can).min(1.0));
    let mut fw: Vec<f64> = (0..N).map(|i| t.load[i] * share - t.supply[i] * give).collect();
    for i in (1..N).rev() {
        fw[t.parent[i]] += fw[i];
    }
    let (f0, _) = setup(&t);
    let mut w = work(&t);
    solve(&t, &f0, &inject(&t), &mut w);
    for i in 1..N {
        assert!((w.flow[i] + fw[i] / V).abs() <= 1e-9 * (fw[i] / V).abs() + 1e-12, "check 3 failed at {i}");
    }
}

/// Solver A on one network: setup, timed solve, check 2, stats. Returns (json fields, factor, current vector).
fn run_a(net: &Net, label: &str) -> (String, Fact, Vec<f64>) {
    let inj = inject(net);
    let t = Instant::now();
    let (f, _) = setup(net);
    let setup_ms = t.elapsed().as_secs_f64() * 1e3;
    let mut w = work(net);
    let k = net.ch.len();
    let reps = (3e7 / (4.0 * net.n as f64 + 2.0 * (k * k) as f64)).clamp(3.0, 2000.0) as usize;
    let t = Instant::now();
    for _ in 0..reps {
        solve(black_box(net), &f, black_box(&inj), &mut w);
        black_box(&w.flow);
    }
    let solve_us = t.elapsed().as_secs_f64() * 1e6 / reps as f64;
    let (kcl, kvl) = residuals(net, &inj, &mut w);
    assert!(kcl < 1e-6 && kvl < 1e-6, "check 2 failed on {label}: kcl {kcl:e} kvl {kvl:e}");
    let cur = currents(&w, net.n);
    let (loss, most) = stats(net, &cur);
    (
        format!("{label},\"setup_ms\":{setup_ms:.2},\"solve_us\":{solve_us:.1},\"reps\":{reps},\"loss_w\":{loss:.1},\"most_w\":{most:.0},\"kcl\":{kcl:.1e},\"kvl\":{kvl:.1e}"),
        f,
        cur,
    )
}

fn main() {
    if std::env::var("BREAK").is_ok() {
        BREAK.store(true, Ordering::Relaxed);
    }
    checks();
    let mut trees = vec![];
    for reach in [4, 50, 2000] {
        let mut net = build(N, reach);
        let all = chords(&net, 1000);
        for k in [0, 1, 10, 100, 1000] {
            net.ch = all[..k].to_vec();
            let (mut s, f, cur) = run_a(&net, &format!("{{\"reach\":{reach},\"k\":{k}"));
            if k == 0 || k == 10 || k == 1000 {
                s += &relax_runs(&mut net, Some(&f), Some(&cur));
            }
            trees.push(s + "}");
        }
    }
    let mut slabs = vec![];
    for g in [5, 10, 20, 30, 100] {
        let mut net = slab(g);
        let label = format!("{{\"g\":{g},\"k\":{}", net.ch.len());
        let s = if g <= 30 {
            let (mut s, f, cur) = run_a(&net, &label);
            s += &relax_runs(&mut net, Some(&f), Some(&cur));
            s
        } else {
            label + &relax_runs(&mut net, None, None)
        };
        slabs.push(s + "}");
    }
    println!("{{\"nodes\":{N},\"checks\":\"ok\",\"trees\":[{}],\"slab\":[{}]}}", trees.join(","), slabs.join(","));
}
