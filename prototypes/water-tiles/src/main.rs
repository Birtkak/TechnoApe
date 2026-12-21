//! The engine's water beside the same rule on flat tiles: every column compared to the unit, and what a step costs.
mod tiles;
use engine::liquid::{Col, Ground, Liquids, OPEN, U};
use std::cell::Cell;
use std::hint::black_box;
use std::time::Instant;
use tiles::Tiles;

struct Land<'a> {
    n: i32,
    floor: &'a dyn Fn(i32, i32) -> i32,
    /// Every column is stored: a gap asked of now is `forget`'s, which would take thin columns out (the tiles keep them).
    stored: Cell<bool>,
}
impl Ground for Land<'_> {
    fn gaps(&self, c: Col) -> Vec<(i32, i32)> {
        if self.stored.get() { vec![] } else { vec![((self.floor)(c.i(), c.j()), OPEN)] }
    }
    fn generated(&self, _c: Col) -> (i64, i64) {
        (0, 0)
    }
    fn neighbours(&self, c: Col) -> [Option<Col>; 4] {
        let f = |i: i32, j: i32| (i >= 0 && j >= 0 && i < self.n && j < self.n).then(|| Col::new(0, 0, i, j));
        let (i, j) = (c.i(), c.j());
        [f(i - 1, j), f(i + 1, j), f(i, j - 1), f(i, j + 1)]
    }
}

fn hash(x: i32, y: i32) -> u32 {
    let h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d) >> 8
}

/// `w` x `w` tiles of `floor` with `pour` (blocks x U) in each column, `steps` steps.
fn scene(name: &str, w: usize, steps: usize, floor: &dyn Fn(i32, i32) -> i32, pour: &dyn Fn(i32, i32) -> i64) {
    let n = w * tiles::T;
    let mut t = Tiles::new(w, floor);
    let mut cells = Tiles::new(w, floor);
    cells.rows = false;
    let g = Land { n: n as i32, floor, stored: Cell::new(false) };
    let mut l = Liquids::default();
    let col = |t: &Tiles, a: u32| { let (x, y) = t.place(a); Col::new(0, 0, x as i32, y as i32) };
    for a in 0..t.cells() {
        l.materialize(&g, col(&t, a));
    }
    g.stored.set(true);
    for a in 0..t.cells() {
        let c = col(&t, a);
        let u = pour(c.i(), c.j());
        if u > 0 {
            l.pour(&g, c, floor(c.i(), c.j()), u);
            t.pour(a, u);
            cells.pour(a, u);
        }
    }
    let total = t.total();
    let (mut old, mut new, mut one, mut nodes, mut worst) = (0.0, 0.0, 0.0, 0usize, (0.0f64, 0.0f64));
    let mut off = None;
    for s in 0..steps {
        nodes += t.awake();
        let (a, b);
        let k = Instant::now(); l.step(&g); a = k.elapsed().as_secs_f64();
        let k = Instant::now(); t.step(); black_box(&t); b = k.elapsed().as_secs_f64();
        let k = Instant::now(); cells.step(); one += k.elapsed().as_secs_f64();
        (old, new) = (old + a, new + b);
        worst = (worst.0.max(a), worst.1.max(b));
        if s % 20 == 0 {
            assert!((0..t.cells()).all(|a| t.water(a) == cells.water(a)), "by rows as by cells, step {s}");
        }
        if off.is_none() && (s % 20 == 0 || s < 40 || s + 1 == steps) {
            let bad: Vec<u32> = (0..t.cells()).filter(|&a| l.column(col(&t, a)).map_or(0, |mut c| c.next().map_or(0, |n| n.water)) != t.water(a)).collect();
            if let Some(&a) = bad.first() {
                off = Some((s, bad.len(), t.place(a), l.column(col(&t, a)).unwrap().next().unwrap().water, t.water(a)));
            }
        }
    }
    assert_eq!(total, t.total(), "every unit kept");
    let per = |s: f64| s * 1e9 / nodes.max(1) as f64;
    println!("  flows, falls, gather, stay, settle: rows {:?} cells {:?} ns", t.laps.map(|x| per(x).round()), cells.laps.map(|x| per(x).round()));
    println!("{name:16} columns={} node-steps={nodes} awake at end {} / {} engine={:.1} ns ({:.3} ms worst) tiles={:.1} ns ({:.3} ms worst) x{:.1}, a cell at a time {:.1} ns, {}", n * n, l.awake(), t.awake(), per(old), worst.0 * 1e3, per(new), worst.1 * 1e3, old / new, per(one),
        off.map_or("same to the unit".into(), |o| format!("DIFFERS step {} in {} columns, first {:?}: {} / {}", o.0, o.1, o.2, o.3, o.4)));
}

fn main() {
    let u = U;
    scene("deep basin", 6, 600, &|_, _| 1, &|x, _| if x < 48 { 4 * u } else { 2 * u });
    scene("dam break", 8, 1500, &|x, y| 20 - x / 16 + (hash(x / 3, y / 3) % 3) as i32, &|x, _| if x < 16 { 12 * u } else { 0 });
    scene("puddles", 16, 1200, &|x, y| 40 - (x + y) / 16 + (hash(x / 4, y / 4) % 3) as i32, &|x, y| if hash(x, y) % 200 == 0 { u } else { 0 });
    scene("falls", 6, 1500, &|x, y| 60 - x / 12 * 6 + (hash(x / 2, y / 2) % 2) as i32, &|x, _| if x < 12 { 6 * u } else { 0 });
    scene("one drip", 16, 1200, &|x, y| 40 - (x + y) / 16 + (hash(x / 4, y / 4) % 3) as i32, &|x, y| if (x, y) == (90, 90) { 30 * u } else { 0 });
}
