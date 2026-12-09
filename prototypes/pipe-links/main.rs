// Throwaway spike (docs/plans/power.md, part 2): what a pipe network costs a step when it runs on the water's own
// scheme (liquid.rs, ADR 0020: a node holds units, a half-link a speed that is never negative, every flow taken from
// the old state and then moved, one scaling a node so none goes under zero), and what a long pipe does on it.
// No dependencies: `rustc --edition 2021 -O -C target-cpu=native main.rs`, then run it (an argument sets the water's
// stiffness, 16 without one). One JSON line a network.
//   cells: every pipe block is a node.
//   runs:  a straight run between two junctions is one node as long as the run; its links weigh that length.
// Left out: the water's carried momentum (`vin`), layers, heat, steam. A pipe holds one fluid here.
use std::time::Instant;

const UB: u32 = 12;
/// Units in a full block, `liquid::U`.
const U: i64 = 1 << UB;
/// Speeds are 1/2^VF blocks a step, `liquid::VF`.
const VF: u32 = 20;
/// g dt2 / dx in speed units, dt 1/60 s: `liquid::cg(9.81)`.
const CG: i64 = 2857;
const FRICTION: u32 = 9;
const VSTOP: i64 = 4;
const VMAX: i64 = 1 << (VF - 1);
/// A pipe's bore: a quarter block high, a sixteenth of a block's face.
const BORE_H: i64 = U / 4;
const AREA: i64 = U / 16;
/// A link's pull keeps this many bits under one, so a run of thousands of blocks still feels its head.
const GB: u32 = 10;
const STEPS_A_SECOND: usize = 60;

struct Node {
    water: i64,
    /// Units it holds full: its bore times its length.
    cap: i64,
    /// A sea or a tank's inlet stands at this head whatever it holds.
    fixed: Option<i64>,
}

struct Link {
    to: u32,
    v: i32,
    frac: i32,
    out: i32,
    area: i32,
    /// `CG << GB` over the blocks of fluid between the two nodes' middles.
    g: i32,
    /// A pump's head, added on its way out.
    lift: i64,
}

struct Net {
    nodes: Vec<Node>,
    head: Vec<i64>,
    /// Node a's half-links are `links[first[a]..first[a + 1]]`.
    first: Vec<u32>,
    links: Vec<Link>,
    tanks: Vec<usize>,
    /// Head a unit over full: how stiff the water is. `liquid::K` is 16.
    k: i64,
}

fn head(n: &Node, k: i64) -> i64 {
    match n.fixed {
        Some(h) => h,
        None if n.water <= n.cap => n.water * BORE_H / n.cap,
        None => BORE_H + (n.water - n.cap) * k * U / n.cap,
    }
}

impl Net {
    /// `len` blocks a node (0: a sea or a tank), `edges` as (a, b, the pump's head from a to b; a pump lets nothing back).
    fn new(len: &[i64], full: bool, tanks: Vec<usize>, edges: &[(usize, usize, i64)], k: i64) -> Net {
        let nodes: Vec<Node> = len
            .iter()
            .enumerate()
            .map(|(i, &l)| match (l, tanks.contains(&i)) {
                (0, true) => Node { water: 0, cap: 1, fixed: Some(BORE_H) },
                (0, false) => Node { water: 1 << 50, cap: 1, fixed: Some(0) },
                _ => Node { water: if full { AREA * l } else { 0 }, cap: AREA * l, fixed: None },
            })
            .collect();
        let mut of: Vec<Vec<Link>> = (0..len.len()).map(|_| Vec::new()).collect();
        for &(a, b, lift) in edges {
            let g = (((CG << GB) * 2) / (len[a] + len[b]).max(2)) as i32;
            of[a].push(Link { to: b as u32, v: 0, frac: 0, out: 0, area: AREA as i32, g, lift });
            of[b].push(Link { to: a as u32, v: 0, frac: 0, out: 0, area: if lift > 0 { 0 } else { AREA as i32 }, g, lift: 0 });
        }
        let mut first = vec![0u32];
        let mut links = Vec::new();
        for l in of {
            links.extend(l);
            first.push(links.len() as u32);
        }
        Net { head: vec![0; nodes.len()], nodes, first, links, tanks, k }
    }

    fn step(&mut self) {
        for (h, n) in self.head.iter_mut().zip(&self.nodes) {
            *h = head(n, self.k);
        }
        // every flow from the old state
        for a in 0..self.nodes.len() {
            let (ha, wa) = (self.head[a], self.nodes[a].water);
            let mine = &mut self.links[self.first[a] as usize..self.first[a + 1] as usize];
            let mut total = 0i64;
            for l in mine.iter_mut() {
                let dh = ha + l.lift - self.head[l.to as usize];
                let mut v = l.v as i64 + ((dh * l.g as i64) >> (UB + GB));
                v -= (v >> FRICTION).max(1);
                v = if v < VSTOP { 0 } else { v.min(VMAX) };
                let flow = v * l.area as i64 + l.frac as i64;
                (l.v, l.out, l.frac) = (v as i32, (flow >> VF) as i32, (flow & ((1 << VF) - 1)) as i32);
                total += l.out as i64;
            }
            if total > wa {
                for l in mine.iter_mut() {
                    l.out = (l.out as i64 * wa / total) as i32;
                }
            }
        }
        // then moved
        for a in 0..self.nodes.len() {
            for l in &self.links[self.first[a] as usize..self.first[a + 1] as usize] {
                self.nodes[a].water -= l.out as i64;
                self.nodes[l.to as usize].water += l.out as i64;
            }
        }
    }

    fn held(&self) -> i64 {
        self.nodes.iter().map(|n| n.water).sum()
    }
}

/// A sea, a pump of `lift`, `n` blocks of pipe, a tank.
fn line(n: usize, runs: bool, full: bool, lift: i64, k: i64) -> Net {
    let mid: Vec<i64> = if runs { vec![n as i64] } else { vec![1; n] };
    let len: Vec<i64> = std::iter::once(0).chain(mid).chain(std::iter::once(0)).collect();
    let edges: Vec<_> = (0..len.len() - 1).map(|i| (i, i + 1, if i == 0 { lift } else { 0 })).collect();
    Net::new(&len, full, vec![len.len() - 1], &edges, k)
}

/// A sea and a pump on a trunk of `trunk` blocks, each with a branch of `branch` blocks to a tank of its own.
fn tree(trunk: usize, branch: usize, runs: bool, lift: i64, k: i64) -> Net {
    let mut len = vec![0i64];
    let (mut edges, mut tanks) = (Vec::new(), Vec::new());
    for t in 0..trunk {
        let at = len.len();
        len.push(1);
        edges.push((if t == 0 { 0 } else { at - if runs { 3 } else { branch + 2 } }, at, if t == 0 { lift } else { 0 }));
        let mut last = at;
        for l in if runs { vec![branch as i64] } else { vec![1; branch] } {
            len.push(l);
            edges.push((last, len.len() - 1, 0));
            last = len.len() - 1;
        }
        len.push(0);
        edges.push((last, len.len() - 1, 0));
        tanks.push(len.len() - 1);
    }
    Net::new(&len, true, tanks, &edges, k)
}

fn measure(name: &str, mut net: Net, limit_s: usize) {
    let before = net.held();
    let got = |net: &Net| -> Vec<i64> { net.tanks.iter().map(|&t| net.nodes[t].water).collect() };
    // steady: what the tanks take in a second within 1 % of what the pump gave in it, three seconds running (a take
    // that no longer changes is no proof: a long pipe still swelling changes under 1 % a second)
    let (mut was, mut rate, mut calm, mut steady_s, mut first_s, mut sea) = (got(&net), 0i64, 0, None, None, net.nodes[0].water);
    let mut each = vec![0i64; net.tanks.len()];
    for s in 1..=limit_s {
        for _ in 0..STEPS_A_SECOND {
            net.step();
        }
        let now = got(&net);
        each = now.iter().zip(&was).map(|(a, b)| a - b).collect();
        let r: i64 = each.iter().sum();
        if r > 0 && first_s.is_none() {
            first_s = Some(s);
        }
        let gave = sea - net.nodes[0].water;
        calm = if r > 0 && (r - gave).abs() * 100 <= r { calm + 1 } else { 0 };
        (was, rate, sea) = (now, r, net.nodes[0].water);
        if calm == 3 {
            steady_s = Some(s);
            break;
        }
    }
    let steps = 6000;
    let t = Instant::now();
    for _ in 0..steps {
        net.step();
    }
    let ns = t.elapsed().as_nanos() as f64 / steps as f64;
    let pipes = net.nodes.iter().filter(|n| n.fixed.is_none()).count();
    println!(
        "{{\"net\":\"{name}\",\"k\":{},\"nodes\":{pipes},\"links\":{},\"first_water_s\":{first_s:?},\"steady_s\":{steady_s:?},\"units_a_s\":{rate},\"blocks_a_min\":{:.2},\"first_tank\":{},\"last_tank\":{},\"us_a_step\":{:.2},\"ns_a_node_step\":{:.1},\"ms_a_game_second\":{:.3},\"units_lost\":{}}}",
        net.k,
        net.links.len(),
        rate as f64 * 60.0 / U as f64,
        each[0],
        each[each.len() - 1],
        ns / 1e3,
        ns / pipes as f64,
        ns * STEPS_A_SECOND as f64 / 1e6,
        before - net.held()
    );
}

fn main() {
    let lift = 10 * U;
    // (the stiffness as an argument: 16 is the water's own)
    let k: i64 = std::env::args().nth(1).map_or(16, |a| a.parse().unwrap());
    measure("line 100, cells, from empty", line(100, false, false, lift, k), 1800);
    measure("line 100, runs, from empty", line(100, true, false, lift, k), 1800);
    for n in [100, 1000, 10_000] {
        measure(&format!("line {n}, cells"), line(n, false, true, lift, k), 1800);
        measure(&format!("line {n}, runs"), line(n, true, true, lift, k), 1800);
    }
    measure("tree 100 x 99, cells", tree(100, 99, false, lift, k), 1800);
    measure("tree 100 x 99, runs", tree(100, 99, true, lift, k), 1800);
}
