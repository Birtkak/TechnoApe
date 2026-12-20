//! Ground water's table (ADR 0190; the spike `prototypes/ground-water`): the rest state of Dupuit-Darcy flow with
//! the rain's recharge, solved on `EDGE` cells a face edge with the sea, the lakes and the rivers as fixed heads and the ground
//! as a ceiling. Where the solve presses against the ground the cell seeps: a spring, whose flow is the recharge
//! uphill of it. Steady, unconfined, one head a cell:
//!
//! ```text
//! div(K b grad h) + R = 0   under the ground;   h = ground, spring = R + div(K b grad h) >= 0 where it would rise over it
//! ```
//!
//! with b = h - base the saturated thickness. A link's conductance is the harmonic mean of the two cells' K times
//! their mean thickness over the higher of their two floors (with equal floors the spike's, whose rest is the Dupuit
//! parabola exactly; over the higher floor, a cell's outflow only grows with its head, so each cell's balance has one
//! root: with each cell's own floor two cells on a step between floors can hold two, and the sweep never settles).
use super::grid::NONE;
use rayon::prelude::*;

/// A cell with no aquifer under it (tight rock at the ground): no table, no ground water.
pub const DRY: f32 = -1.0e4;
/// A spring giving at least this, m^3/s, starts a visible stream (ADR 0190, "springs start visible streams"): a litre
/// a second, a spring a walker sees run. shortcut: one threshold; by the stream's look once small streams have one.
pub const STREAM: f64 = 1.0e-3;
/// The bake's solve stops when no cell's balance asks for more than this, metres (a millimetre: over-relaxed sweeps
/// on the planets settle to a fifth of it, then a few cells by a seeping edge swing by 0.1 mm for good).
pub const TOL: f64 = 1.0e-3;
/// The most sweeps the bake's solve takes (the planets settle in about 3,000); a field not settled by then is kept
/// as it stands, deterministic all the same.
pub const SWEEPS: usize = 20_000;

/// The cells as the solve sees them: ground (the ceiling) and the aquifer's floor, metres; conductivity, m/s (0: no
/// aquifer); recharge, m^3/s a cell; a fixed head, metres (NaN: free); the four neighbours (NONE: none); the cell's
/// width, m.
pub struct Aquifer {
    pub ground: Vec<f64>,
    pub base: Vec<f64>,
    pub k: Vec<f64>,
    pub q: Vec<f64>,
    pub fixed: Vec<f64>,
    pub nb: Vec<[u32; 4]>,
}

impl Aquifer {
    /// The conductance of the link between cells i and j at heads hi, hj, m^2/s: flow i -> j is c (hi - hj).
    pub fn cond(&self, i: usize, j: usize, hi: f64, hj: f64) -> f64 {
        let fl = self.base[i].max(self.base[j]);
        let bi = (hi.min(self.ground[i]) - fl).max(0.0);
        let bj = (hj.min(self.ground[j]) - fl).max(0.0);
        self.kl(i, j) * 0.5 * (bi + bj)
    }
    /// The link's K: the harmonic mean of its cells' (0 where either has no aquifer).
    fn kl(&self, i: usize, j: usize) -> f64 {
        let (ki, kj) = (self.k[i], self.k[j]);
        if ki > 0.0 && kj > 0.0 { 2.0 * ki * kj / (ki + kj) } else { 0.0 }
    }
    fn free(&self, i: usize) -> bool {
        self.fixed[i].is_nan() && self.k[i] > 0.0
    }
    fn links(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.nb[i].iter().filter(|&&j| j != NONE).map(|&j| j as usize)
    }

    /// The rest: Gauss-Seidel with over-relaxation `omega` from the ground, in index order (deterministic), each cell
    /// moved toward the head that rights its own balance (`root`), until no free cell's imbalance asks it to move more
    /// than `tol` metres (`residual`), at most `max` sweeps. Heads, sweeps. Every 100 sweeps the balance is weighed and
    /// when it has not shrunk the over-relaxation is halved toward 1: over-relaxed, a seeping edge on a planet can
    /// swing for good (metres after 20,000 sweeps on the 512 and 1536 planets), while plain Gauss-Seidel on this balance (each
    /// cell's outflow grows with its head and falls with its neighbours') only closes in on the rest.
    pub fn solve(&self, omega: f64, tol: f64, max: usize) -> (Vec<f64>, usize) {
        self.solve_by(omega, tol, max, false)
    }

    /// `solve`; `by_balance`: done when the balance is within `tol` at a 25th sweep, whatever the last sweep
    /// moved. Over-relaxed, a sweep moves a cell up to 1.9 times what its balance asks, so on a small grid the
    /// moves can circle just over `tol` for good with the balance under it: the 256 planet of seed 71317 ran its
    /// 20,000 sweeps, 57 s, to end 0.7 mm off. (`table` asks it for maps of fewer cells than `EDGE`; the big
    /// planets' solves stop as they did, to the bit.)
    pub fn solve_by(&self, omega: f64, tol: f64, max: usize, by_balance: bool) -> (Vec<f64>, usize) {
        let h: Vec<f64> = (0..self.k.len()).map(|i| if self.fixed[i].is_nan() { self.ground[i].max(self.base[i]) } else { self.fixed[i] }).collect();
        self.solve_from(h, omega, tol, max, by_balance)
    }

    /// `solve_by` from heads `h` (a free cell's held to its floor and ground; a fixed cell's must be its fixed head).
    pub fn solve_from(&self, mut h: Vec<f64>, omega: f64, tol: f64, max: usize, by_balance: bool) -> (Vec<f64>, usize) {
        let (mut omega, mut last) = (omega, f64::INFINITY);
        let l = self.held();
        for sweep in 1..=max {
            if sweep % 100 == 0 {
                let r = self.residual_by(&l, &h);
                if r >= last {
                    omega = 1.0 + 0.5 * (omega - 1.0);
                }
                last = r;
            }
            let mut moved = 0.0f64;
            for i in 0..h.len() {
                if !l.free[i] {
                    continue;
                }
                let target = self.root_by(&l, i, &h);
                let new = (h[i] + omega * (target - h[i])).clamp(self.base[i], self.ground[i]);
                moved = moved.max((new - h[i]).abs());
                h[i] = new;
            }
            // a small move a sweep is no proof under over-relaxation: the balance is
            if (moved < tol || by_balance) && sweep % 25 == 0 && self.residual_by(&l, &h) < tol {
                return (h, sweep);
            }
        }
        (h, max)
    }

    /// `solve_from` in red-black order on the pool (map version 24): each sweep moves the cells of one colour
    /// (`colours`: no two neighbours share one), then the next's, each cell from the heads as they stood before its
    /// colour's pass, so the same bits on any number of threads. The cells lie in blocks worked out side by side
    /// (`Laid`); `red_black_by_cells` in the tests is its reference.
    pub fn solve_red_black(&self, h: Vec<f64>, colour: &[u8], omega: f64, tol: f64, max: usize) -> (Vec<f64>, usize) {
        // (on a thread of the pool: from outside, each pass was handed over through the pool's door)
        rayon::scope(|_| self.sweep_blocks(h, colour, omega, tol, max))
    }

    fn sweep_blocks(&self, h: Vec<f64>, colour: &[u8], omega: f64, tol: f64, max: usize) -> (Vec<f64>, usize) {
        let l = self.laid(colour);
        let mut heads: Vec<f64> = l.from.iter().map(|&c| h[c as usize]).collect();
        // (the largest of the moves is the same in any order)
        let residual = |heads: &[f64]| {
            let most = |p: &std::ops::Range<usize>| {
                let others = Others { before: &heads[..p.start * LANES], after: &heads[p.end * LANES..], from: p.end * LANES };
                let of = |(blocks, own): (&[Block], &[f64])| {
                    let (mut late, mut root) = (Vec::new(), vec![0.0; own.len()]);
                    roots(blocks, own, others, &mut late, &mut root);
                    root.iter().zip(own).fold(0.0, |m: f64, (r, h)| m.max((r - h).abs()))
                };
                l.blocks[p.clone()].par_chunks(PIECE).zip(heads[p.start * LANES..p.end * LANES].par_chunks(PIECE * LANES)).map(of).reduce(|| 0.0, f64::max)
            };
            l.passes.iter().map(most).fold(0.0, f64::max)
        };
        let back = |heads: &[f64]| l.at.iter().map(|&p| heads[p as usize]).collect();
        let (mut omega, mut last) = (omega, f64::INFINITY);
        // each piece's working room
        let mut rooms: Vec<(Vec<Late>, Vec<f64>)> = (0..l.blocks.len().div_ceil(PIECE)).map(|_| (Vec::new(), vec![0.0; PIECE * LANES])).collect();
        for sweep in 1..=max {
            if sweep % 100 == 0 {
                let r = residual(&heads);
                if r >= last {
                    omega = 1.0 + 0.5 * (omega - 1.0);
                }
                last = r;
            }
            for p in &l.passes {
                let (before, rest) = heads.split_at_mut(p.start * LANES);
                let (own, after) = rest.split_at_mut(p.len() * LANES);
                let others = Others { before, after, from: p.end * LANES };
                let run = |((blocks, own), (late, root)): ((&[Block], &mut [f64]), &mut (Vec<Late>, Vec<f64>))| {
                    let root = &mut root[..own.len()];
                    roots(blocks, own, others, late, root);
                    for ((block, own), root) in blocks.iter().zip(own.as_chunks_mut::<LANES>().0).zip(root.as_chunks::<LANES>().0) {
                        for i in 0..LANES {
                            own[i] = (own[i] + omega * (root[i] - own[i])).max(block.lo[i]).min(block.hi[i]);
                        }
                    }
                };
                if p.len() < 3 * PIECE {
                    l.blocks[p.clone()].chunks(PIECE).zip(own.chunks_mut(PIECE * LANES)).zip(&mut rooms).for_each(run);
                } else {
                    l.blocks[p.clone()].par_chunks(PIECE).zip(own.par_chunks_mut(PIECE * LANES)).zip(&mut rooms).for_each(run);
                }
            }
            if sweep % 25 == 0 && residual(&heads) < tol {
                return (back(&heads), sweep);
            }
        }
        (back(&heads), max)
    }

    /// The cells laid out for `sweep_blocks`: a whole cube's, four neighbours each.
    fn laid(&self, colour: &[u8]) -> Laid {
        assert!(self.nb.iter().flatten().all(|&j| j != NONE), "a cell of a cube without a neighbour");
        let n = self.k.len();
        let (mut from, mut passes): (Vec<u32>, Vec<_>) = (Vec::new(), Vec::new());
        for k in 0..=colour.iter().copied().max().unwrap_or(0) {
            let start = from.len();
            from.extend((0..n as u32).filter(|&i| self.free(i as usize) && colour[i as usize] == k));
            if let Some(&last) = from[start..].last() {
                from.resize(from.len().next_multiple_of(LANES), last);
            }
            passes.push(start / LANES..from.len() / LANES);
        }
        let free = from.len();
        from.extend((0..n as u32).filter(|&i| !self.free(i as usize)));
        let mut at = vec![0; n];
        for (p, &c) in from.iter().enumerate() {
            at[c as usize] = p as u32;
        }
        let blocks = from[..free]
            .as_chunks::<LANES>().0.iter()
            .map(|cells| {
                let lane = |f: &dyn Fn(usize) -> f64| -> Lanes { std::array::from_fn(|i| f(cells[i] as usize)) };
                let to = |i: usize, k: usize| self.nb[i][k] as usize;
                let links = |f: &dyn Fn(usize, usize) -> f64| -> [Lanes; 4] { std::array::from_fn(|k| lane(&|i| f(i, to(i, k)))) };
                let to_at: [[u32; LANES]; 4] = std::array::from_fn(|k| std::array::from_fn(|i| at[to(cells[i] as usize, k)]));
                Block {
                    lo: lane(&|i| self.base[i]),
                    hi: lane(&|i| self.ground[i]),
                    q: lane(&|i| self.q[i]),
                    half_k: std::array::from_fn(|k| lane(&|i| self.kl(i, to(i, k)) * 0.5)),
                    floor: links(&|i, j| self.base[i].max(self.base[j])),
                    top: links(&|_, j| self.ground[j]),
                    in_row: to_at.map(|to| (0..LANES).all(|i| to[i] == to[0] + i as u32)),
                    to: to_at,
                }
            })
            .collect();
        Laid { blocks, passes, at, from }
    }

    /// What the solve reads of each cell's links, made once (the sweeps' Newton steps worked out each link's K and
    /// floor some 10 times a cell a sweep: the small planet's solve was two thirds of its bake).
    fn held(&self) -> Held {
        let links = (0..self.k.len())
            .map(|i| {
                let mut l = [(0usize, 0.0, 0.0, 0.0); 4];
                let mut k = 0;
                for j in self.links(i) {
                    l[k] = (j, self.kl(i, j), self.base[i].max(self.base[j]), self.ground[j]);
                    k += 1;
                }
                (l, k)
            })
            .collect();
        Held { links, free: (0..self.k.len()).map(|i| self.free(i)).collect() }
    }

    /// `balance` by `held`'s links: the same sums in the same order, so the same bits.
    fn balance_by(&self, l: &Held, i: usize, h: &[f64], x: f64) -> (f64, f64) {
        let (mut f, mut df) = (self.q[i], 0.0);
        let (links, n) = &l.links[i];
        let gi = self.ground[i];
        for &(j, kl, fl, gj) in &links[..*n] {
            // `cond`
            let bi = (x.min(gi) - fl).max(0.0);
            let bj = (h[j].min(gj) - fl).max(0.0);
            let c = kl * 0.5 * (bi + bj);
            let dc = if x > fl && x < gi { 0.5 * kl } else { 0.0 };
            f -= c * (x - h[j]);
            df -= c + dc * (x - h[j]);
        }
        (f, df)
    }

    /// `root` by `held`'s links.
    fn root_by(&self, l: &Held, i: usize, h: &[f64]) -> f64 {
        let (mut lo, mut hi) = (self.base[i], self.ground[i]);
        if self.balance_by(l, i, h, hi).0 >= 0.0 {
            return hi;
        }
        if self.balance_by(l, i, h, lo).0 <= 0.0 {
            return lo;
        }
        let mut x = h[i].clamp(lo, hi);
        for _ in 0..40 {
            let (f, df) = self.balance_by(l, i, h, x);
            if f > 0.0 { lo = x } else { hi = x }
            let n = if df < 0.0 { x - f / df } else { f64::NAN };
            let next = if n > lo && n < hi { n } else { 0.5 * (lo + hi) };
            if (next - x).abs() < 1e-9 || hi - lo < 1e-9 {
                return next;
            }
            x = next;
        }
        x
    }

    /// `residual` by `held`'s links, on the pool (the largest of the moves is the same in any order).
    fn residual_by(&self, l: &Held, h: &[f64]) -> f64 {
        (0..h.len()).into_par_iter().filter(|&i| l.free[i]).map(|i| (self.root_by(l, i, h) - h[i]).abs()).reduce(|| 0.0, f64::max)
    }

    /// Cell i's own balance f(x) = q - sum c(x) (x - hj) at head x with its neighbours' heads held, and its slope.
    /// (`balance_by` is the solve's; this one its reference.)
    fn balance(&self, i: usize, h: &[f64], x: f64) -> (f64, f64) {
        let (mut f, mut df) = (self.q[i], 0.0);
        for j in self.links(i) {
            let fl = self.base[i].max(self.base[j]);
            let c = self.cond(i, j, x, h[j]);
            let dc = if x > fl && x < self.ground[i] { 0.5 * self.kl(i, j) } else { 0.0 };
            f -= c * (x - h[j]);
            df -= c + dc * (x - h[j]);
        }
        (f, df)
    }

    /// The head that rights cell i's balance with its neighbours' held: f falls as the head rises (over the link's
    /// floor, a link's outflow only grows with it), so its one root lies in [floor, ground], or the cell seeps at the
    /// ground or lies dry on its floor. Newton inside a bisection bracket: a single Newton step overshoots where f is
    /// flat (a cell far under a neighbour) or quadratic (by a dry one), and the sweep then swings in a checkerboard.
    fn root(&self, i: usize, h: &[f64]) -> f64 {
        let (mut lo, mut hi) = (self.base[i], self.ground[i]);
        if self.balance(i, h, hi).0 >= 0.0 {
            return hi;
        }
        if self.balance(i, h, lo).0 <= 0.0 {
            return lo;
        }
        let mut x = h[i].clamp(lo, hi);
        for _ in 0..40 {
            let (f, df) = self.balance(i, h, x);
            if f > 0.0 { lo = x } else { hi = x }
            let n = if df < 0.0 { x - f / df } else { f64::NAN };
            let next = if n > lo && n < hi { n } else { 0.5 * (lo + hi) };
            if (next - x).abs() < 1e-9 || hi - lo < 1e-9 {
                return next;
            }
            x = next;
        }
        x
    }

    /// The largest move a free cell's own balance asks of its head with its neighbours' held (`root`), metres: a cell
    /// held at the ground that gains, or one on its floor that loses, asks none. (The imbalance over the links'
    /// conductance asked metres of a cell lying dry on its floor, where no water flows at all.)
    pub fn residual(&self, h: &[f64]) -> f64 {
        (0..h.len()).filter(|&i| self.free(i)).map(|i| (self.root(i, h) - h[i]).abs()).fold(0.0, f64::max)
    }

    /// Each seeping cell's spring, m^3/s (0 elsewhere): its recharge and what flows into it, held at the ground.
    pub fn springs(&self, h: &[f64]) -> Vec<f64> {
        (0..h.len())
            .map(|i| {
                if !self.free(i) || h[i] < self.ground[i] - 1e-6 {
                    return 0.0;
                }
                (self.q[i] + self.links(i).map(|j| self.cond(i, j, h[i], h[j]) * (h[j] - h[i])).sum::<f64>()).max(0.0)
            })
            .collect()
    }
}

/// Each cell's links as the solve reads them (`Aquifer::held`): the neighbour, the link's K, its floor (the higher of
/// the two cells') and the neighbour's ground, and how many; and whether the cell is free.
struct Held {
    links: Vec<([(usize, f64, f64, f64); 4], usize)>,
    free: Vec<bool>,
}

/// `solve_red_black`'s cells side by side: each one's root is worked out in a lane of its own, every value by `root`'s
/// operations in their order, so the same bits.
const LANES: usize = 8;
type Lanes = [f64; LANES];
/// The least blocks a pool's thread takes at a time, some 10 us; a pass of under three times as many stays on this thread.
const PIECE: usize = 128;
/// The Newton steps a block takes together: four cells in five are there by then. The rest, rounding keeping them from the stop,
/// bisect away and come back, up to 40 steps: they go on in lanes refilled as each comes out (`finish`).
const TOGETHER: usize = 2;

/// Up to `LANES` free cells of one colour (a colour's last block filled up with its last cell) and all their roots
/// read: floor, ground and recharge; a link's neighbour (as a place in `Laid`), half its K, its floor and
/// the neighbour's ground.
struct Block {
    lo: Lanes,
    hi: Lanes,
    q: Lanes,
    half_k: [Lanes; 4],
    floor: [Lanes; 4],
    top: [Lanes; 4],
    to: [[u32; LANES]; 4],
    /// each link's neighbours lie in a row
    in_row: [bool; 4],
}

/// The cells laid out for the sweeps: the free ones colour by colour in index order, `LANES` a block, then the rest.
struct Laid {
    blocks: Vec<Block>,
    /// each colour's blocks
    passes: Vec<std::ops::Range<usize>>,
    /// each cell's place in the heads, and the cell at each place
    at: Vec<u32>,
    from: Vec<u32>,
}

/// The heads as one colour's blocks read them: their own cells' aside (the pool moves those), the others' before and
/// after them in `Laid::at`'s order.
#[derive(Clone, Copy)]
struct Others<'a> {
    before: &'a [f64],
    after: &'a [f64],
    /// the place of `after`'s first
    from: usize,
}
impl Others<'_> {
    #[inline(always)]
    fn at(&self, p: usize) -> f64 {
        if p < self.before.len() { self.before[p] } else { self.after[p - self.from] }
    }
    /// The heads at `to`: where they lie in a row, read in one go.
    #[inline(always)]
    fn eight(&self, to: &[u32; LANES], in_row: bool) -> Lanes {
        if in_row {
            let p = to[0] as usize;
            let row = if p < self.before.len() { &self.before[p..p + LANES] } else { &self.after[p - self.from..p - self.from + LANES] };
            row.try_into().unwrap()
        } else {
            std::array::from_fn(|i| self.at(to[i] as usize))
        }
    }
}

/// A link's neighbour's thickness over the link's floor, at its head `h` under its ground `top`.
#[inline(always)]
fn thick(h: f64, top: f64, floor: f64) -> f64 {
    let b = if h < top { h } else { top } - floor;
    if b > 0.0 { b } else { 0.0 }
}

/// A cell not at its root after `TOGETHER` steps: its place among its blocks' cells, and where it stands.
struct Late {
    at: usize,
    x: f64,
    lo: f64,
    hi: f64,
}

/// What a cell under way to its root holds (`T` f64), or `LANES` of them: where it stands, its bracket, and its
/// balance's terms (`over`: each link's neighbour's thickness over the link's floor, `h` its head).
#[derive(Clone, Copy, Default)]
struct Cell<T> {
    x: T,
    lo: T,
    hi: T,
    q: T,
    ground: T,
    half_k: [T; 4],
    floor: [T; 4],
    over: [T; 4],
    h: [T; 4],
}

impl Cell<Lanes> {
    /// Cell `late.at` of `blocks` (the first at place 0) goes on in lane i.
    fn set(&mut self, i: usize, late: &Late, blocks: &[Block], heads: Others) {
        let (b, j) = (&blocks[late.at / LANES], late.at % LANES);
        (self.x[i], self.lo[i], self.hi[i], self.q[i], self.ground[i]) = (late.x, late.lo, late.hi, b.q[j], b.hi[j]);
        for k in 0..4 {
            let h = heads.at(b.to[k][j] as usize);
            (self.half_k[k][i], self.floor[k][i], self.h[k][i]) = (b.half_k[k][j], b.floor[k][j], h);
            self.over[k][i] = thick(h, b.top[k][j], b.floor[k][j]);
        }
    }

    /// One step of each lane as `Aquifer::root` takes it, `x` to the next; whether it is there.
    #[inline(always)]
    fn step(&mut self) -> Mask {
        let (mut f, mut df) = (self.q, [0.0; LANES]);
        for k in 0..4 {
            let (half_k, floor, over, h) = (&self.half_k[k], &self.floor[k], &self.over[k], &self.h[k]);
            for i in 0..LANES {
                let b = self.x[i] - floor[i];
                let c = half_k[i] * (if b > 0.0 { b } else { 0.0 } + over[i]);
                let dc = if (self.x[i] > floor[i]) & (self.x[i] < self.ground[i]) { half_k[i] } else { 0.0 };
                let d = self.x[i] - h[i];
                f[i] -= c * d;
                df[i] -= c + dc * d;
            }
        }
        let rises = mask(|i| f[i] > 0.0);
        self.lo = pick(&rises, &self.x, &self.lo);
        self.hi = pick(&rises, &self.hi, &self.x);
        let (mut n, mut mid) = ([0.0; LANES], [0.0; LANES]);
        for i in 0..LANES {
            n[i] = self.x[i] - f[i] / df[i];
            mid[i] = 0.5 * (self.lo[i] + self.hi[i]);
        }
        let next = pick(&mask(|i| (df[i] < 0.0) & (n[i] > self.lo[i]) & (n[i] < self.hi[i])), &n, &mid);
        let there = mask(|i| ((next[i] - self.x[i]).abs() < 1e-9) | (self.hi[i] - self.lo[i] < 1e-9));
        self.x = next;
        there
    }
}

/// A yes or no a lane, all its bits or none: LLVM keeps these in one register with the f64s, bools it took apart.
type Mask = [u64; LANES];
#[inline(always)]
fn mask(f: impl Fn(usize) -> bool) -> Mask {
    let mut m = [0; LANES];
    for (i, m) in m.iter_mut().enumerate() {
        *m = if f(i) { u64::MAX } else { 0 };
    }
    m
}
#[inline(always)]
fn pick(m: &Mask, yes: &Lanes, no: &Lanes) -> Lanes {
    let mut o = [0.0; LANES];
    for i in 0..LANES {
        o[i] = f64::from_bits((yes[i].to_bits() & m[i]) | (no[i].to_bits() & !m[i]));
    }
    o
}

/// The root (`Aquifer::root`) of each cell of `blocks` from its own head and the others', into `root`; `late` is
/// working room.
fn roots(blocks: &[Block], own: &[f64], heads: Others, late: &mut Vec<Late>, root: &mut [f64]) {
    late.clear();
    for (b, ((block, own), root)) in blocks.iter().zip(own.as_chunks::<LANES>().0).zip(root.as_chunks_mut::<LANES>().0).enumerate() {
        let h: [Lanes; 4] = std::array::from_fn(|k| heads.eight(&block.to[k], block.in_row[k]));
        let mut over = [[0.0; LANES]; 4];
        let (mut at_hi, mut at_lo) = (block.q, block.q);
        for k in 0..4 {
            let (half_k, floor) = (&block.half_k[k], &block.floor[k]);
            for i in 0..LANES {
                over[k][i] = thick(h[k][i], block.top[k][i], floor[i]);
            }
            for i in 0..LANES {
                let b = block.hi[i] - floor[i];
                at_hi[i] -= half_k[i] * (if b > 0.0 { b } else { 0.0 } + over[k][i]) * (block.hi[i] - h[k][i]);
                // (a link's floor is never under its cell's own: nothing of the cell's is over it there)
                at_lo[i] -= half_k[i] * over[k][i] * (block.lo[i] - h[k][i]);
            }
        }
        let full = mask(|i| at_hi[i] >= 0.0);
        let mut done = mask(|i| (at_hi[i] >= 0.0) | (at_lo[i] <= 0.0));
        let mut out = pick(&full, &block.hi, &block.lo);
        let mut c = Cell { x: [0.0; LANES], lo: block.lo, hi: block.hi, q: block.q, ground: block.hi, half_k: block.half_k, floor: block.floor, over, h };
        for i in 0..LANES {
            let x = if own[i] < block.lo[i] { block.lo[i] } else { own[i] };
            c.x[i] = if x > block.hi[i] { block.hi[i] } else { x };
        }
        for _ in 0..TOGETHER {
            let there = c.step();
            out = pick(&done, &out, &c.x);
            for i in 0..LANES {
                done[i] |= there[i];
            }
        }
        *root = out;
        if done.iter().fold(u64::MAX, |a, d| a & d) == 0 {
            for i in (0..LANES).filter(|&i| done[i] == 0) {
                late.push(Late { at: b * LANES + i, x: c.x[i], lo: c.lo[i], hi: c.hi[i] });
            }
        }
    }
    finish(blocks, heads, late, root);
}

/// The cells not at their roots after `TOGETHER` steps, each on from there to its root, at most `root`'s 40 steps in all.
fn finish(blocks: &[Block], heads: Others, late: &mut Vec<Late>, root: &mut [f64]) {
    let mut c = Cell::<Lanes>::default();
    // a lane's cell (none: it idles) and the steps it has left
    let (mut at, mut left) = ([usize::MAX; LANES], [0; LANES]);
    let mut fill = |i: usize, c: &mut Cell<Lanes>, at: &mut [usize; LANES], left: &mut [usize; LANES]| {
        let next = late.pop();
        (at[i], left[i]) = (next.as_ref().map_or(usize::MAX, |n| n.at), 40 - TOGETHER);
        next.map(|n| c.set(i, &n, blocks, heads)).is_some()
    };
    let mut under_way = (0..LANES).filter(|&i| fill(i, &mut c, &mut at, &mut left)).count();
    while under_way > 0 {
        let there = c.step();
        for i in 0..LANES {
            left[i] = left[i].wrapping_sub(1);
            if (there[i] != 0 || left[i] == 0) && at[i] != usize::MAX {
                root[at[i]] = c.x[i];
                under_way -= !fill(i, &mut c, &mut at, &mut left) as usize;
            }
        }
    }
}

/// Recharge, m/s (real time), of rain `rain` mm a day less evaporation `pet` mm a day: `share` of what runs off or
/// soaks in (`life`'s rule, at least a tenth of the rain).
pub fn recharge(rain: f32, pet: f32, share: f32) -> f64 {
    share as f64 * (rain - pet).max(0.1 * rain) as f64 * 1e-3 / 86400.0
}

/// The table's own grid, cells a face edge on every planet (ADR 0190 as built). The solve's sweeps go as the square of
/// the cells along an edge and each sweep as their number, so its time goes as the edge's fourth power: 96 an edge
/// (the small planet at 8 m) settles in 4.3 s, 768 (the 4 km planet at 8 m) ran 3 hours unsettled. At 160 it is about
/// half a minute on every planet. The table is a smooth surface between drains hundreds of metres apart (cells of
/// 38 m on the 4 km planet, 5 m on the small one, 77 m on the huge one); where it meets the ground (springs, flooded
/// caves, a dug hole) is read from the bilinear head against each column's own ground, not from these cells.
/// A map with fewer cells a face edge (a planet under 1280 columns) is solved on its own.
pub const EDGE: usize = 160;

/// The table of a bake on plates once its `life` has run, metres over the sea a map cell (`DRY` on tight rock), and
/// each map cell's spring, m^3/s. `n`: the planet's columns per face edge; `pet_per_c` the life's evaporation a
/// degree. Solved on `EDGE` cells a face edge: each the mean of the map cells it covers (ground, the floor and K of
/// those with an aquifer, their recharge), held at the lowest drain among them (sea, lake, river); read back at each
/// map cell's middle bilinearly, under its own ground. A solve cell's spring goes to the lowest map cell under it
/// where the table so read meets the ground (`outlet`). Last, how the solve ended: its sweeps and residual (`Map::solve`).
pub fn table(b: &super::land::Bake, l: &super::life::Life, n: u32, pet_per_c: f32, nested: bool) -> (Vec<f32>, Vec<f64>, (u32, f32)) {
    let t = std::time::Instant::now();
    let (g, rocks) = (&b.g, &*crate::rock::ROCKS);
    // (no more cells than the map has: a small planet's map, 32 to 96 cells a face edge, on 160 was each map cell
    // solved several times over, thousands of sweeps and minutes of every test's and soak's bake)
    let (m, cells, e) = (g.m, g.n(), EDGE.min(g.m));
    let bottom = -(crate::world::DEEP - crate::world::SEA_DEPTH) as f32;
    let mut river = vec![false; cells];
    for r in &b.rivers {
        river[r.cell as usize] = true;
    }
    // each map cell: its aquifer (K, floor), its drain's head (NaN: none), its recharge, m/s
    let aq: Vec<Option<(f64, f64)>> = (0..cells).map(|c| b.rock.get(c).and_then(|&p| rocks.aquifer(p, b.h[c], bottom)).map(|(k, _, f)| (k as f64, f as f64))).collect();
    let drain: Vec<f64> = (0..cells)
        .map(|c| if b.ocean[c] { 0.0 } else if b.lake(c) { b.lvl[c] as f64 } else if river[c] { b.h[c] as f64 } else { f64::NAN })
        .collect();
    // the map cells under solve cell c of a grid of e cells a face edge
    let under_of = |e: usize, c: usize| {
        let span = move |a: usize| a * m / e..((a + 1) * m).div_ceil(e).clamp(a * m / e + 1, m);
        let (f, x, y) = (c / (e * e), c % e, (c / e) % e);
        span(y).flat_map(move |j| span(x).map(move |i| (f * m + j) * m + i))
    };
    let under = |c: usize| under_of(e, c);
    let build = |e: usize| {
        let under = |c: usize| under_of(e, c);
        let k = e * e * 6;
        let dx = n as f64 / e as f64;
        let mut a = Aquifer { ground: vec![0.0; k], base: vec![0.0; k], k: vec![0.0; k], q: vec![0.0; k], fixed: vec![f64::NAN; k], nb: links(e) };
        for c in 0..k {
            let (mut ground, mut cnt, mut kk, mut base, mut wet, mut rain, mut dry, mut low) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, f64::INFINITY);
            for i in under(c) {
                (ground, cnt) = (ground + b.h[i] as f64, cnt + 1.0);
                if let Some((ki, fi)) = aq[i] {
                    (kk, base, wet) = (kk + ki, base + fi, wet + 1.0);
                }
                if drain[i].is_nan() {
                    rain += recharge(l.rain[i], pet_per_c * l.temp[i].max(0.0), rocks.recharge);
                    dry += 1.0;
                } else {
                    low = low.min(drain[i]);
                }
            }
            a.ground[c] = ground / cnt;
            if wet > 0.0 {
                (a.k[c], a.base[c]) = (kk / wet, (base / wet).min(a.ground[c]));
            } else {
                a.base[c] = a.ground[c];
            }
            if low.is_finite() {
                a.fixed[c] = low;
            } else {
                a.q[c] = rain / dry * dx * dx;
            }
        }
        a
    };
    let a = build(e);
    let (h, sweeps) = if nested { solve_nested(&build, &a, e) } else { a.solve_by(1.9, TOL, SWEEPS, e < EDGE) };
    let solved = a.springs(&h);
    let table: Vec<f32> = (0..cells)
        .map(|c| {
            if aq[c].is_none() {
                return DRY;
            }
            if !drain[c].is_nan() {
                return drain[c] as f32;
            }
            read_back(e, m, c, |s| (a.k[s] > 0.0).then_some(h[s])).map_or(DRY, |hs| hs.min(b.h[c] as f64) as f32)
        })
        .collect();
    let mut springs = vec![0.0; cells];
    for c in 0..a.k.len() {
        if solved[c] > 0.0 {
            // (a free solve cell has no drain under it: a drain holds its head)
            if let Some(i) = outlet(under(c), &b.h, &table) {
                springs[i] += solved[c];
            }
        }
    }
    let residual = a.residual(&h);
    eprintln!("[bake] ground water: {sweeps} sweeps on {e} cells a face edge, residual {residual:.1e} m, {} seeping cells: {:.1} s", solved.iter().filter(|&&s| s > 0.0).count(), t.elapsed().as_secs_f64());
    (table, springs, (sweeps as u32, residual as f32))
}

/// The nested solve's tolerance, m: warm-started and at 1.6 a sweep moves the smooth error left from the coarse grid
/// little, so at `TOL` it stopped 6.7 cm from the exact rest where the one-grid solve stopped 5 mm from it (the test's
/// cube); at 3e-4 1.9 cm, under a fiftieth of a block, in a seventh to a quarter of the old time.
/// (1e-4 came to 8 mm but the planets' seeping edges swing about it: the 1536 planet ran all 20,000 sweeps.)
pub const NEST_TOL: f64 = 3.0e-4;

/// Each cell's colour for `solve_red_black`: the least none of its neighbours before it in index order took, so no
/// two neighbours share one. (The faces' checkerboard alone gave neighbours across a folded edge one colour, moved
/// together from each other's old heads: over-relaxed, the 768 planet's pair swung 48 m for 20,000 sweeps.) Two
/// colours inside a face, a third or fourth along the folds.
fn colours(a: &Aquifer) -> Vec<u8> {
    let mut c = vec![u8::MAX; a.k.len()];
    for i in 0..c.len() {
        let taken: Vec<u8> = a.links(i).map(|j| c[j]).collect();
        c[i] = (0..).find(|k| !taken.contains(k)).unwrap();
    }
    c
}

/// The coarsest grid `solve_nested` solves from, cells a face edge.
const NEST_FROM: usize = 20;

/// Aquifer `a` of `e` cells a face edge (`build(e)` makes it, and the coarser ones) solved coarse to fine (map
/// version 24): on half as many cells an edge first, down to `NEST_FROM`, each finer solve starting from the coarser
/// one's heads, in red-black order on the pool (`solve_red_black`). Gauss-Seidel's sweeps go as the square of the
/// cells along an edge because the far, smooth part of the error crosses a cell a sweep; the coarse solves carry it,
/// the fine one only the near. To `NEST_TOL` by the balance; its last sweeps, the fine grid's. The 1536 planet's
/// table took 53 s and now 2.6 s, the 4 km planet's 21.5 s and now 1.3 s (2026-12-15).
fn solve_nested(build: &dyn Fn(usize) -> Aquifer, a: &Aquifer, e: usize) -> (Vec<f64>, usize) {
    // (1.9 swung on the 1536 planet's seeping edges warm-started: 6,675 fine sweeps; 1.6 took 1,825, 1.8 3,375)
    let om = 1.6;
    let colour = colours(a);
    if !e.is_multiple_of(2) || e / 2 < NEST_FROM {
        let h = (0..a.k.len()).map(|i| if a.fixed[i].is_nan() { a.ground[i].max(a.base[i]) } else { a.fixed[i] }).collect();
        return a.solve_red_black(h, &colour, om, NEST_TOL, SWEEPS);
    }
    let c = e / 2;
    let coarse = build(c);
    let (hc, _) = solve_nested(build, &coarse, c);
    let h0 = (0..a.k.len())
        .map(|i| {
            if !a.fixed[i].is_nan() {
                return a.fixed[i];
            }
            let (f, x, y) = (i / (e * e), i % e, (i / e) % e);
            hc[(f * c + y / 2) * c + x / 2].clamp(a.base[i], a.ground[i])
        })
        .collect();
    a.solve_red_black(h0, &colour, om, NEST_TOL, SWEEPS)
}

/// The table at map cell `c` of a grid of `m` cells a face edge, from the solve's on `e` cells an edge (`head`: a solve
/// cell's head, None where it holds no aquifer): bilinear between the four solve cells round the map cell's middle,
/// the nearest one's where one of them is dry; None where that one is dry too. Past a face's edge it takes the
/// neighbouring face's cell, as the solve links them (`fold`; at a corner, the cell `fold` gives).
fn read_back(e: usize, m: usize, c: usize, head: impl Fn(usize) -> Option<f64>) -> Option<f64> {
    let cell = |f: usize, x: i64, y: i64| {
        let (f, x, y) = crate::world::fold(f, x as i32, y as i32, e as i32);
        head((f * e + y as usize) * e + x as usize)
    };
    let (f, i, j) = (c / (m * m), c % m, (c / m) % m);
    let (u, v) = ((i as f64 + 0.5) * e as f64 / m as f64 - 0.5, (j as f64 + 0.5) * e as f64 / m as f64 - 0.5);
    let (x0, y0) = (u.floor() as i64, v.floor() as i64);
    let (fx, fy) = (u - x0 as f64, v - y0 as f64);
    match [cell(f, x0, y0), cell(f, x0 + 1, y0), cell(f, x0, y0 + 1), cell(f, x0 + 1, y0 + 1)] {
        [Some(a0), Some(a1), Some(a2), Some(a3)] => Some((a0 * (1.0 - fx) + a1 * fx) * (1.0 - fy) + (a2 * (1.0 - fx) + a3 * fx) * fy),
        _ => cell(f, (u + 0.5).floor() as i64, (v + 0.5).floor() as i64),
    }
}

/// Each cell's four neighbours on a grid of `m` cells a face edge, folded over the seams.
fn links(m: usize) -> Vec<[u32; 4]> {
    let m = m as i32;
    (0..6 * m * m)
        .map(|c| {
            let (f, i, j) = ((c / (m * m)) as usize, c % m, (c / m) % m);
            [(i - 1, j), (i + 1, j), (i, j - 1), (i, j + 1)].map(|(x, y)| {
                let (f, x, y) = crate::world::fold(f, x, y, m);
                ((f as i32 * m + y) * m + x) as u32
            })
        })
        .collect()
}

/// The streams the springs start (ADR 0190): from each spring giving `STREAM` or more, in index order, its cells
/// down the drainage (`recv`) until a river, a lake, the sea or a stream already laid; downstream first, as the
/// bake's rivers are, to go after them.
pub fn streams(b: &super::land::Bake, springs: &[f64]) -> Vec<super::land::River> {
    lay(springs, &b.recv, |c| b.ocean[c] || b.lake(c), b.rivers.iter().map(|r| r.cell))
        .into_iter()
        .map(|k| super::land::River { cell: k, to: b.recv[k as usize], area: b.area[k as usize] })
        .collect()
}

/// `streams`' cells in the order laid, on the drainage `recv` where `end` holds (the sea, a lake) and `rivers` run.
fn lay(springs: &[f64], recv: &[u32], end: impl Fn(usize) -> bool, rivers: impl Iterator<Item = u32>) -> Vec<u32> {
    let mut wet = vec![false; recv.len()];
    for r in rivers {
        wet[r as usize] = true;
    }
    let mut out = Vec::new();
    for c in 0..springs.len() {
        if springs[c] < STREAM || wet[c] || end(c) {
            continue;
        }
        let mut chain = Vec::new();
        let mut at = c as u32;
        while at != NONE && !wet[at as usize] && !end(at as usize) {
            wet[at as usize] = true;
            chain.push(at);
            at = recv[at as usize];
        }
        // a chain that runs off the drainage (no receiver) ends at its last cell's: it is not laid, nor kept as wet
        // (a later stream reaching it would end on dry land)
        if at == NONE {
            for &k in &chain {
                wet[k as usize] = false;
            }
            continue;
        }
        out.extend(chain.iter().rev());
    }
    out
}

/// The map cell a seeping solve cell's spring goes to, among the map cells `under` it: the lowest where the table
/// meets the ground, else the lowest with an aquifer (the solve's cell meets its mean ground where none of its own
/// does: its flow is still the recharge uphill, and goes where the table stands highest against the ground).
fn outlet(under: impl Iterator<Item = usize> + Clone, h: &[f32], table: &[f32]) -> Option<usize> {
    let low = |it: &mut dyn Iterator<Item = usize>| it.min_by(|&x, &y| h[x].total_cmp(&h[y]).then(x.cmp(&y)));
    low(&mut under.clone().filter(|&i| table[i] != DRY && table[i] >= h[i] - 1e-3)).or_else(|| low(&mut under.filter(|&i| table[i] != DRY)))
}

#[cfg(test)]
mod tests {
    /// The table read back onto the map's cells runs on smoothly over the cube's twelve edges (the solve links its
    /// cells across them): on a smooth field (a tilted plane through the sphere, given at the solve cells' middles), no
    /// step between two map cells either side of an edge is over 1.5 times the largest between two inside a face.
    #[test]
    fn the_table_read_onto_the_map_runs_on_across_the_cube_edges() {
        let (e, m) = (16usize, 64usize);
        let at = |n: usize, c: usize| {
            let (f, i, j, nn) = (c / (n * n), (c % n) as i32, ((c / n) % n) as i32, n as i32);
            let [a, s, t] = crate::world::AX[f];
            (a * nn + s * (2 * i + 1 - nn) + t * (2 * j + 1 - nn)).as_dvec3().normalize()
        };
        let field = |p: glam::DVec3| 100.0 * (p.x + 2.0 * p.y + 3.0 * p.z);
        let v: Vec<f64> = (0..6 * m * m).map(|c| super::read_back(e, m, c, |s| Some(field(at(e, s)))).unwrap()).collect();
        let (mut inside, mut edge) = (0.0f64, 0.0f64);
        for c in 0..6 * m * m {
            let (f, i, j) = (c / (m * m), (c % m) as i32, ((c / m) % m) as i32);
            for (x, y) in [(i + 1, j), (i, j + 1), (i - 1, j), (i, j - 1)] {
                let (g, x, y) = crate::world::fold(f, x, y, m as i32);
                let step = (v[c] - v[(g * m + y as usize) * m + x as usize]).abs();
                if g == f { inside = inside.max(step) } else { edge = edge.max(step) }
            }
        }
        println!("the largest step between map cells: {inside:.3} inside a face, {edge:.3} over an edge");
        assert!(edge <= 1.5 * inside, "a step over the edge {edge:.3} against {inside:.3} inside");
    }

    use super::*;

    /// A strip of `n` cells `dx` wide between two streams at its ends whose surface stands `b0` over a flat floor at
    /// 0, the ground far over it, rock of `k`, recharge `r` m/s.
    fn strip(n: usize, dx: f64, b0: f64, k: f64, r: f64) -> Aquifer {
        let mut a = Aquifer { ground: vec![1000.0; n], base: vec![0.0; n], k: vec![k; n], q: vec![r * dx * dx; n], fixed: vec![f64::NAN; n], nb: vec![[NONE; 4]; n] };
        for i in 0..n {
            a.nb[i] = [if i > 0 { i as u32 - 1 } else { NONE }, if i + 1 < n { i as u32 + 1 } else { NONE }, NONE, NONE];
        }
        a.fixed[0] = b0;
        a.fixed[n - 1] = b0;
        a
    }
    /// A cube's cells with uneven ground, floors, K (some none), recharge and drains, and heads, some dry on the floor, some at
    /// the ground.
    fn uneven(e: usize) -> (Aquifer, Vec<f64>) {
        let n = 6 * e * e;
        let mut x = 12345u64;
        let mut rnd = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut a = Aquifer { ground: vec![0.0; n], base: vec![0.0; n], k: vec![0.0; n], q: vec![0.0; n], fixed: vec![f64::NAN; n], nb: links(e) };
        for i in 0..n {
            a.ground[i] = 50.0 + 200.0 * rnd();
            a.base[i] = a.ground[i] - 5.0 - 150.0 * rnd();
            a.k[i] = if rnd() < 0.1 { 0.0 } else { 1e-5 * (0.1 + rnd()) };
            a.q[i] = 1e-3 * rnd();
            if rnd() < 0.05 {
                a.fixed[i] = a.base[i] + (a.ground[i] - a.base[i]) * rnd();
            }
        }
        let h: Vec<f64> = (0..n).map(|i| match rnd() { r if r < 0.1 => a.base[i], r if r < 0.2 => a.ground[i], r => a.base[i] + (a.ground[i] - a.base[i]) * r }).collect();
        (a, h)
    }

    /// The solve's links made once (`held`) give each cell's root and the residual to the bit of the reference's,
    /// which work them out link by link.
    #[test]
    fn the_held_links_root_as_the_reference_does_to_the_bit() {
        let (a, h) = uneven(12);
        let l = a.held();
        for i in (0..h.len()).filter(|&i| a.free(i)) {
            assert_eq!(a.root_by(&l, i, &h).to_bits(), a.root(i, &h).to_bits(), "cell {i}");
        }
        assert_eq!(a.residual_by(&l, &h).to_bits(), a.residual(&h).to_bits());
    }

    /// `solve_red_black` a cell at a time, every cell every sweep: its reference.
    fn red_black_by_cells(a: &Aquifer, mut h: Vec<f64>, colour: &[u8], omega: f64, tol: f64, max: usize) -> (Vec<f64>, usize) {
        let (mut omega, mut last) = (omega, f64::INFINITY);
        let l = a.held();
        let passes: Vec<Vec<usize>> = (0..=colour.iter().copied().max().unwrap_or(0)).map(|k| (0..h.len()).filter(|&i| l.free[i] && colour[i] == k).collect()).collect();
        for sweep in 1..=max {
            if sweep % 100 == 0 {
                let r = a.residual_by(&l, &h);
                if r >= last {
                    omega = 1.0 + 0.5 * (omega - 1.0);
                }
                last = r;
            }
            for pass in &passes {
                let new: Vec<f64> = pass.par_iter().with_min_len(256).map(|&i| (h[i] + omega * (a.root_by(&l, i, &h) - h[i])).clamp(a.base[i], a.ground[i])).collect();
                for (&i, v) in pass.iter().zip(new) {
                    h[i] = v;
                }
            }
            if sweep % 25 == 0 && a.residual_by(&l, &h) < tol {
                return (h, sweep);
            }
        }
        (h, max)
    }

    /// The sweeps by blocks are the sweeps cell by cell to the bit, stopped at any sweep: on uneven ground with some cells tight, dry or at the ground, and on the cube's rolling land to its rest.
    #[test]
    fn the_blocks_sweeps_are_the_cells_to_the_bit() {
        let bits = |(h, n): &(Vec<f64>, usize)| (h.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), *n);
        for (a, max) in [(uneven(12).0, 1), (uneven(12).0, 130), (uneven(11).0, 2000), (cube(40), SWEEPS)] {
            let h: Vec<f64> = (0..a.k.len()).map(|i| if a.fixed[i].is_nan() { a.ground[i].max(a.base[i]) } else { a.fixed[i] }).collect();
            let colour = colours(&a);
            let (by_cells, by_blocks) = (red_black_by_cells(&a, h.clone(), &colour, 1.6, NEST_TOL, max), a.solve_red_black(h, &colour, 1.6, NEST_TOL, max));
            assert!(bits(&by_cells) == bits(&by_blocks), "{} cells, {} and {} sweeps", a.k.len(), by_cells.1, by_blocks.1);
        }
    }

    /// Dupuit's parabola between two equal heads l apart on a flat floor: b^2 = b0^2 + (R/K) x (l - x).
    fn dupuit(b0: f64, r: f64, k: f64, x: f64, l: f64) -> f64 {
        (b0 * b0 + r / k * x * (l - x)).sqrt()
    }

    /// A cube's aquifer of `e` cells a face edge: rolling ground 2 km round a face, drains where it lies low, rain
    /// on the rest; the same land at every size (`solve_nested`'s grids).
    fn cube(e: usize) -> Aquifer {
        let g = super::super::grid::Grid::new(e, 1000.0);
        let k = 6 * e * e;
        let dx = 2000.0 / e as f64;
        let mut a = Aquifer { ground: vec![0.0; k], base: vec![0.0; k], k: vec![1e-5; k], q: vec![0.0; k], fixed: vec![f64::NAN; k], nb: links(e) };
        for c in 0..k {
            let d = g.d(c as u32);
            a.ground[c] = 40.0 + 30.0 * (3.0 * d.x).sin() * (2.0 * d.y).cos() + 20.0 * d.z;
            a.base[c] = a.ground[c] - 40.0;
            if a.ground[c] < 22.0 {
                a.fixed[c] = a.ground[c];
            } else {
                a.q[c] = recharge(3.0, 1.0, 0.4) * dx * dx;
            }
        }
        a
    }

    /// The nested red-black solve (map version 24) rests where the one-grid solve does, within 3 cm, and within 2.5 cm
    /// of the exact rest (a solve to 1e-9), with the
    /// same cells seeping but for a few on the edge of it, and to the bit on one thread as on the pool.
    #[test]
    fn the_nested_solve_rests_where_the_one_grid_solve_does() {
        let e = 40;
        let a = cube(e);
        let (old, _) = a.solve_by(1.9, TOL, SWEEPS, true);
        let (new, sweeps) = solve_nested(&cube, &a, e);
        let off = (0..old.len()).map(|i| (old[i] - new[i]).abs()).fold(0.0, f64::max);
        let seeps = |h: &[f64]| a.springs(h).iter().map(|&s| s > 0.0).collect::<Vec<_>>();
        let (so, sn) = (seeps(&old), seeps(&new));
        let (n, differ) = (so.iter().filter(|&&s| s).count(), so.iter().zip(&sn).filter(|(x, y)| x != y).count());
        println!("nested: {sweeps} sweeps, {off:.4} m off at most, {n} seeping, {differ} differ");
        let (exact, _) = a.solve_by(1.9, 1e-9, 400_000, true);
        let to = |h: &[f64]| (0..h.len()).map(|i| (exact[i] - h[i]).abs()).fold(0.0, f64::max);
        println!("from the exact rest: one grid {:.4} m, nested {:.4} m", to(&old), to(&new));
        assert!(off < 0.03 && to(&new) < 0.025 && n > 20 && differ * 20 < n, "{off} m off the one grid's, {} off the exact rest; {differ} of {n} seeping cells differ", to(&new));
        let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| solve_nested(&cube, &a, e));
        assert!(one.0.iter().zip(&new).all(|(x, y)| x.to_bits() == y.to_bits()), "the same bits on one thread");
    }

    /// A ridge between two streams 800 m apart, 10 m of water over a flat floor at each, 600 mm a year of recharge
    /// in fine sand: the table is Dupuit's parabola (within a unit of water, 1/4096 m, everywhere).
    #[test]
    fn a_ridge_between_two_streams_stands_on_dupuits_parabola() {
        let (n, dx, k, r) = (101, 8.0, 1e-5, 0.6 / (365.25 * 86400.0));
        let a = strip(n, dx, 10.0, k, r);
        let (h, sweeps) = a.solve(1.9, 1e-9, 200_000);
        let l = (n - 1) as f64 * dx;
        let off = (0..n).map(|i| (h[i] - dupuit(10.0, r, k, i as f64 * dx, l)).abs()).fold(0.0, f64::max);
        println!("ridge: {sweeps} sweeps, the middle {:.4} m (Dupuit {:.4}), {:.3} units off at most", h[n / 2], dupuit(10.0, r, k, l / 2.0, l), off * 4096.0);
        assert!(off * 4096.0 < 1.0, "{off} m off the parabola");
        assert!(h[n / 2] > 10.0 + 1.0, "a mound between the streams");
    }

    /// A dry climate's table is deeper than a wet one's by the rule: the mound over the streams goes as R / K
    /// (b^2 - b0^2 = R/K x (l - x)), so a quarter of the recharge gives a quarter of b^2 - b0^2 in the middle, and
    /// the table stands that much deeper under the same ground.
    #[test]
    fn a_dry_climates_table_is_deeper_than_a_wet_ones_by_the_rule() {
        let (n, dx, k) = (101, 8.0, 1e-5);
        // rain less evaporation 3 mm a day in the wet one, a quarter of it in the dry one (the share of rocks.toml)
        let share = crate::rock::ROCKS.recharge;
        let (wet, dry) = (recharge(4.0, 1.0, share), recharge(1.75, 1.0, share));
        assert!((wet / dry - 4.0).abs() < 1e-9, "{wet} {dry}");
        let mid = |r: f64| strip(n, dx, 10.0, k, r).solve(1.9, 1e-9, 200_000).0[n / 2];
        let (hw, hd) = (mid(wet), mid(dry));
        let ratio = (hw * hw - 100.0) / (hd * hd - 100.0);
        println!("the middle's table: wet {hw:.3} m, dry {hd:.3} m over the floor; b^2 - b0^2 in the ratio {ratio:.4}");
        assert!(hd < hw && (ratio - 4.0).abs() < 1e-3, "{hw} {hd} {ratio}");
    }

    /// Every link the solve sees runs both ways, over the face seams too (a one-way link makes the system
    /// unsymmetric, and over-relaxation then diverges).
    #[test]
    fn the_cells_links_run_both_ways() {
        let m = 96;
        let nb = links(m);
        let mut bad = Vec::new();
        for c in 0..nb.len() {
            for &j in &nb[c] {
                if !nb[j as usize].contains(&(c as u32)) {
                    bad.push((c, j));
                }
            }
        }
        assert!(bad.is_empty(), "{} one-way links, first {:?}", bad.len(), &bad[..bad.len().min(6)]);
    }

    /// A slope from a divide down to a cut where the ground meets the table: the cut seeps (a spring) and gives exactly
    /// what rained in uphill of it; nothing seeps uphill.
    #[test]
    fn a_spring_gives_the_recharge_uphill_of_it() {
        let (n, dx, k, r) = (40, 8.0, 1e-5, 1.0 / (365.25 * 86400.0));
        let mut a = strip(n, dx, 0.0, k, r);
        a.fixed[0] = f64::NAN;
        a.fixed[n - 1] = f64::NAN;
        a.nb[n - 1][1] = NONE;
        for i in 0..n {
            a.ground[i] = 4.0 + 1.6 * (n - 1 - i) as f64;
        }
        let (h, _) = a.solve(1.9, 1e-9, 400_000);
        let s = a.springs(&h);
        let rain: f64 = a.q.iter().sum();
        println!("spring {:.6e} m3/s against {rain:.6e} rained in; seeping {:?}", s[n - 1], (0..n).filter(|&i| s[i] > 0.0).collect::<Vec<_>>());
        assert!((s.iter().sum::<f64>() / rain - 1.0).abs() < 1e-6);
        assert!(s[..n - 3].iter().all(|&s| s == 0.0) && s[n - 1] > 0.0, "the spring at the foot of the slope only");
    }

    /// A stream that runs off the drainage is not laid and leaves no wet cells behind: a later spring's stream down
    /// onto its cells is not laid either (it would end on dry land), while one down to the sea is.
    #[test]
    fn a_stream_off_the_drainage_leaves_nothing_for_a_later_one_to_end_on() {
        // 0 -> 1 -> off; 2 -> 1; 3 -> 4 -> 5, the sea
        let recv = [1, NONE, 1, 4, 5, NONE];
        let springs = [STREAM, 0.0, STREAM, STREAM, 0.0, 0.0];
        assert_eq!(lay(&springs, &recv, |c| c == 5, std::iter::empty()), vec![4, 3]);
    }

    /// A seeping solve cell whose map cells all stand over the table read back still gives its spring to one: the
    /// lowest with an aquifer; one that meets the ground goes first, and a cell on tight rock never gets it.
    #[test]
    fn a_spring_with_no_map_cell_at_the_ground_still_goes_to_one() {
        let (h, table) = ([5.0, 3.0, 2.0, 4.0], [4.0, 2.5, DRY, 4.0]);
        assert_eq!(outlet(0..4, &h, &table), Some(3), "the one that meets the ground");
        assert_eq!(outlet(0..3, &h, &table), Some(1), "none meets it: the lowest with an aquifer, not the tight one");
        assert_eq!(outlet(2..3, &h, &table), None);
    }
}
