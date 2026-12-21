//! The engine's water rule (`liquid.rs`: `flows`, `carry_out`, `stay`, `settle`) on flat 16 x 16 tiles, for the common
//! column: one gap open to the sky, water alone. The same numbers to the unit; only where they lie differs.
pub const T: usize = 16;
pub const N: usize = T * T;
const U: i64 = 1 << 12;
const VF: u32 = 20;
const CG: i64 = (9.81 / 3600.0 * (1u64 << VF) as f64) as i64;
const VMAX: i64 = 1 << (VF - 1);
const ACAP: i64 = 16 * U;
const MIN: i64 = U / 32;
const SPREAD: i64 = 3 * U / 16;
const FRICTION: u32 = 9;
const VSTOP: i64 = 4;
const VSLOW: i64 = 1 << 11;
const SETTLE_DH: i64 = U / 32;
const SETTLE_MAX: usize = 200_000;
const QUIET: u8 = 30;
const ASLEEP: u8 = 255;
const NONE: u32 = u32::MAX;
/// Awake cells from which a tile is worked on whole.
const FULL: u32 = 48;

#[derive(Clone)]
pub struct Tile {
    /// The tile beside it on each side (i - 1, i + 1, j - 1, j + 1), NONE without one.
    nb: [u32; 4],
    /// Awake cells, a bit each, a word a row.
    awake: [u16; T],
    floor: [i32; N],
    water: [i32; N],
    quiet: [u8; N],
    /// `drops`' answers of this step (floors do not change in one).
    near: [u8; N],
    /// By side, then by cell: whole rows are worked on at once (`flow_tile`, `gather_tile`).
    v: [[i32; N]; 4],
    frac: [[i32; N]; 4],
    fin: [[i32; N]; 4],
    vin: [[i32; N]; 4],
    /// What each link lets out this step.
    out: [[i32; N]; 4],
}

pub struct Tiles {
    pub w: usize,
    t: Vec<Tile>,
    steps: u64,
    seen: Vec<bool>,
    /// Whole tiles of deep water by rows (false: a cell at a time, the reference).
    pub rows: bool,
    /// Seconds in the flows, the falls, the gathering, who stays awake, the settling.
    pub laps: [f64; 5],
}

/// The four sides' numbers of cell `c`, and put back.
fn of(a: &[[i32; N]; 4], c: usize) -> [i32; 4] {
    std::array::from_fn(|d| a[d][c])
}
fn put(a: &mut [[i32; N]; 4], c: usize, v: [i32; 4]) {
    for d in 0..4 {
        a[d][c] = v[d];
    }
}

/// A tile with a cell of each neighbour round it: a cell's neighbours are at fixed steps.
const P: usize = T + 2;
const OFF: [usize; 4] = [P - 1, P + 1, 0, 2 * P]; // from the cell's place less P
struct Pad {
    floor: [i32; P * P],
    water: [i32; P * P],
    /// 1 awake, 0 asleep, 2 no cell.
    up: [u8; P * P],
}

fn moves(dh: i64) -> bool {
    (dh * CG) >> 12 > VSTOP
}
fn fall_cap(h: i64) -> i64 {
    let m = h.max(U / 8) as f64 / U as f64;
    ((2.0 * 9.81 * m).sqrt() / 60.0 * U as f64) as i64
}

impl Tiles {
    /// `w` x `w` tiles of the floors `floor` gives.
    pub fn new(w: usize, floor: impl Fn(i32, i32) -> i32) -> Tiles {
        let t = (0..w * w)
            .map(|k| {
                let (x, y) = (k % w, k / w);
                let id = |ok: bool, k: usize| if ok { k as u32 } else { NONE };
                Tile {
                    nb: [id(x > 0, k.wrapping_sub(1)), id(x + 1 < w, k + 1), id(y > 0, k.wrapping_sub(w)), id(y + 1 < w, k + w)],
                    awake: [0; T],
                    floor: std::array::from_fn(|c| floor((x * T + c % T) as i32, (y * T + c / T) as i32)),
                    water: [0; N],
                    quiet: [ASLEEP; N],
                    near: [0; N],
                    v: [[0; N]; 4],
                    frac: [[0; N]; 4],
                    fin: [[0; N]; 4],
                    vin: [[0; N]; 4],
                    out: [[0; N]; 4],
                }
            })
            .collect();
        Tiles { w, t, steps: 0, seen: vec![false; w * w * N], rows: true, laps: [0.0; 5] }
    }
    pub fn at(&self, x: usize, y: usize) -> u32 {
        ((y / T * self.w + x / T) * N + y % T * T + x % T) as u32
    }
    /// The column a cell id is.
    pub fn place(&self, a: u32) -> (usize, usize) {
        let (t, c) = (a as usize / N, a as usize % N);
        (t % self.w * T + c % T, t / self.w * T + c / T)
    }
    pub fn cells(&self) -> u32 {
        (self.t.len() * N) as u32
    }
    pub fn water(&self, a: u32) -> i64 {
        self.t[a as usize / N].water[a as usize % N] as i64
    }
    pub fn total(&self) -> i64 {
        self.t.iter().flat_map(|t| t.water).map(|w| w as i64).sum()
    }
    pub fn awake(&self) -> usize {
        self.t.iter().flat_map(|t| t.awake).map(|r| r.count_ones() as usize).sum()
    }
    pub fn pour(&mut self, a: u32, units: i64) {
        self.t[a as usize / N].water[a as usize % N] += units as i32;
        self.wake(a);
    }
    fn wake(&mut self, a: u32) {
        let (t, c) = (&mut self.t[a as usize / N], a as usize % N);
        t.quiet[c] = 0;
        t.awake[c / T] |= 1 << (c % T);
    }
    fn is_up(&self, a: u32) -> bool {
        self.t[a as usize / N].awake[a as usize % N / T] >> (a as usize % T) & 1 != 0
    }
    /// The cell beside `a` on side `d`.
    fn beside(&self, a: u32, d: usize) -> Option<u32> {
        let (t, c) = (a as usize / N, a as usize % N);
        let (x, y) = (c % T, c / T);
        let inside = [x > 0, x + 1 < T, y > 0, y + 1 < T][d];
        if inside {
            return Some([a.wrapping_sub(1), a + 1, a.wrapping_sub(T as u32), a + T as u32][d]);
        }
        let n = self.t[t].nb[d];
        (n != NONE).then(|| n * N as u32 + [c + T - 1, c + 1 - T, c + N - T, c + T - N][d] as u32)
    }
    /// `a`'s links in the engine's order there (each column was linked as it was stored, by id).
    fn links(&self, a: u32) -> impl Iterator<Item = (usize, u32)> {
        let mut l: [(u32, usize); 4] = std::array::from_fn(|d| (self.beside(a, d).unwrap_or(NONE), d));
        l.sort_unstable();
        l.into_iter().filter(|x| x.0 != NONE).map(|(b, d)| (d, b))
    }
    fn floor(&self, a: u32) -> i32 {
        self.t[a as usize / N].floor[a as usize % N]
    }
    fn surface(&self, a: u32) -> i64 {
        self.floor(a) as i64 * U + self.water(a)
    }
    fn drops(&mut self, b: u32, far: u32) -> bool {
        let (t, c) = (b as usize / N, b as usize % N);
        let m = self.t[t].near[c];
        if m >> (far - 1) & 1 != 0 {
            return m >> (far + 3) & 1 != 0;
        }
        let f = self.floor(b);
        let nb: [Option<u32>; 4] = std::array::from_fn(|d| self.beside(b, d));
        let mut yes = nb.iter().flatten().any(|&x| self.floor(x) < f);
        if !yes && far > 1 {
            for x in nb.into_iter().flatten() {
                if self.floor(x) == f && self.drops(x, far - 1) {
                    yes = true;
                    break;
                }
            }
        }
        self.t[t].near[c] |= 1 << (far - 1) | (yes as u8) << (far + 3);
        yes
    }
    fn nearer(&mut self, a: u32, b: u32) -> bool {
        for k in 1..=4 {
            if self.drops(b, k) {
                return !self.drops(a, k);
            }
        }
        false
    }
    fn spreads(&mut self, a: u32, b: u32, (fa, wa): (i32, i64), (fb, wb): (i32, i64)) -> bool {
        fb < fa || wa >= SPREAD || wa >= MIN && (wb != 0 || fb == fa && self.nearer(a, b))
    }
    fn pushes(&mut self, a: u32, b: u32) -> bool {
        let (x, y) = ((self.floor(a), self.water(a)), (self.floor(b), self.water(b)));
        let lo = x.0.max(y.0) as i64 * U;
        let (sa, sb) = (x.0 as i64 * U + x.1, y.0 as i64 * U + y.1);
        sa > lo && moves(sa - sb.max(lo)) && self.spreads(a, b, x, y)
    }
    fn pad(&self, k: usize, p: &mut Pad) {
        let t = &self.t[k];
        for y in 0..T {
            let (a, b) = ((y + 1) * P + 1, y * T);
            p.floor[a..a + T].copy_from_slice(&t.floor[b..b + T]);
            p.water[a..a + T].copy_from_slice(&t.water[b..b + T]);
            for x in 0..T {
                p.up[a + x] = (t.awake[y] >> x & 1) as u8;
            }
        }
        for d in 0..4 {
            for s in 0..T {
                let (at, c) = [((s + 1) * P, s * T + T - 1), ((s + 1) * P + T + 1, s * T), (s + 1, N - T + s), ((T + 1) * P + s + 1, s)][d];
                if t.nb[d] == NONE {
                    p.up[at] = 2;
                } else {
                    let n = &self.t[t.nb[d] as usize];
                    (p.floor[at], p.water[at], p.up[at]) = (n.floor[c], n.water[c], (n.awake[c / T] >> (c % T) & 1) as u8);
                }
            }
        }
    }

    pub fn step(&mut self) {
        let mut lap = std::time::Instant::now();
        let mut laps = self.laps;
        let mut lap = |k: usize| laps[k] += std::mem::replace(&mut lap, std::time::Instant::now()).elapsed().as_secs_f64();
        let up: Vec<usize> = (0..self.t.len()).filter(|&k| self.t[k].awake != [0; T]).collect();
        let mut p = Pad { floor: [0; P * P], water: [0; P * P], up: [0; P * P] };
        // what falls into a cell (its id, units, the highest head over the opening), and the links it comes by
        let mut falls: Vec<(u32, u32, u8, i32, i64)> = Vec::new();
        let mut reached: Vec<u32> = Vec::new();
        for &k in &up {
            self.pad(k, &mut p);
            let done = if self.rows { self.flow_tile(k, &p, &mut falls, &mut reached) } else { [0; T] };
            for y in 0..T {
                let mut row = self.t[k].awake[y] & !done[y];
                while row != 0 {
                    let x = row.trailing_zeros() as usize;
                    row &= row - 1;
                    self.flow(k, y * T + x, y * P + x + 1, &p, &mut falls, &mut reached);
                }
            }
        }
        lap(0);
        // 1b: what falls into a cell is held to what fits one block
        falls.sort_unstable();
        for f in falls.chunk_by(|a, b| a.0 == b.0) {
            let sum: i64 = f.iter().map(|x| x.3 as i64).sum();
            let cap = fall_cap(f.iter().map(|x| x.4).max().unwrap_or(0));
            if sum > cap {
                for &(_, a, d, out, _) in f {
                    let (t, c, d) = (&mut self.t[a as usize / N], a as usize % N, d as usize);
                    t.out[d][c] = (out as i64 * cap / sum) as i32;
                    t.v[d][c] = (t.v[d][c] as i64 * cap / sum) as i32;
                }
            }
        }
        // (a link the cap closed reaches nobody)
        reached.sort_unstable();
        reached.dedup();
        reached.retain(|&b| (0..4).any(|d| self.beside(b, d).is_some_and(|a| self.is_up(a) && self.t[a as usize / N].out[d ^ 1][a as usize % N] > 0)));

        lap(1);
        // 2: each cell gathers what came in and went out
        let mut look: Vec<(u32, bool)> = Vec::new();
        for &k in &up {
            if self.rows && self.t[k].awake.iter().map(|r| r.count_ones()).sum::<u32>() >= FULL {
                self.gather_tile(k, &mut look);
                continue;
            }
            for y in 0..T {
                let mut row = self.t[k].awake[y];
                while row != 0 {
                    let x = row.trailing_zeros() as usize;
                    row &= row - 1;
                    self.gather(k, y * T + x, true, &mut look);
                }
            }
        }
        for &a in &reached {
            self.gather(a as usize / N, a as usize % N, false, &mut look);
        }
        lap(2);
        // 3: who stays awake
        let (mut woken, mut slept) = (reached, Vec::new());
        for (a, mv) in look {
            let mut pull = false;
            for d in 0..4 {
                let Some(b) = self.beside(a, d) else { continue };
                let up = self.is_up(b);
                if mv && up {
                    continue;
                }
                if self.pushes(a, b) || self.pushes(b, a) {
                    pull = true;
                    if !up {
                        woken.push(b);
                    }
                }
            }
            if !mv {
                let q = &mut self.t[a as usize / N].quiet[a as usize % N];
                *q = if pull { 0 } else { q.saturating_add(1) };
                if *q >= QUIET {
                    slept.push(a);
                }
            }
        }
        for a in slept {
            self.sleep(a);
        }
        for a in woken {
            let (t, c) = (&mut self.t[a as usize / N], a as usize % N);
            if t.quiet[c] == ASLEEP {
                t.quiet[c] = 0;
            }
            t.awake[c / T] |= 1 << (c % T);
        }
        lap(3);
        self.steps += 1;
        if self.steps % 15 == 0 {
            self.settle();
        }
        lap(4);
        self.laps = laps;
    }
    fn sleep(&mut self, a: u32) {
        let (t, c) = (&mut self.t[a as usize / N], a as usize % N);
        t.quiet[c] = ASLEEP;
        t.awake[c / T] &= !(1 << (c % T));
        for a in [&mut t.v, &mut t.out, &mut t.frac, &mut t.fin, &mut t.vin] {
            put(a, c, [0; 4]);
        }
    }

    /// What cell `c` of tile `k`, awake, lets out by each side.
    #[inline(always)]
    fn flow(&mut self, k: usize, c: usize, at: usize, p: &Pad, falls: &mut Vec<(u32, u32, u8, i32, i64)>, reached: &mut Vec<u32>) {
        let (fa, wa) = (p.floor[at + P], p.water[at + P] as i64);
        let ground = fa as i64 * U;
        let sa = ground + wa;
        let t = &self.t[k];
        let (v0, frac0, fin, vin) = (of(&t.v, c), of(&t.frac, c), of(&t.fin, c), of(&t.vin, c));
        let (mut v1, mut out, mut frac) = ([0i32; 4], [0i32; 4], [0i32; 4]);
        let (mut total, mut edges, mut fall) = (0i64, 0u8, 0u8);
        for d in 0..4 {
            let b = at + OFF[d];
            if p.up[b] == 2 || wa == 0 {
                continue;
            }
            let (fb, wb) = (p.floor[b], p.water[b] as i64);
            let sb = fb as i64 * U + wb;
            let lo = fa.max(fb) as i64 * U;
            let area = (sa - lo).clamp(0, ACAP);
            if area == 0 {
                // (nothing flows, and no speed is kept; what was left of a unit goes with it)
                continue;
            }
            if !(fb < fa || wa >= SPREAD || wa >= MIN && wb != 0) {
                let (a, b) = ((k * N + c) as u32, self.beside((k * N + c) as u32, d).unwrap_or(NONE));
                if !self.spreads(a, b, (fa, wa), (fb, wb)) {
                    continue;
                }
            }
            edges |= ((sb < ground) as u8) << d;
            let mut v = v0[d] as i64 + (((sa - sb.max(lo)) * CG) >> 12);
            if fin[d ^ 1] > 0 {
                v += (vin[d ^ 1] as i64 - v) * (fin[d ^ 1] as i64).min(wa) / wa;
            }
            v -= (v >> FRICTION).max(1);
            if area < U {
                v -= v * (U - area) / (128 * U);
            }
            v = if v < VSTOP { 0 } else { v.min(VMAX) };
            let flow = v * area + frac0[d] as i64;
            (v1[d], out[d], frac[d]) = (v as i32, (flow >> VF) as i32, (flow & ((1 << VF) - 1)) as i32);
            fall |= ((sb < lo) as u8) << d;
            total += flow >> VF;
        }
        if edges != 0 && fin == [0; 4] && wa < 2 * MIN {
            // a film drips off its edges at once
            let n = edges.count_ones() as i64;
            let mut e = 0;
            let order = self.links((k * N + c) as u32);
            for (d, _) in order {
                let share = if edges >> d & 1 != 0 { e += 1; wa / n + (e <= wa % n) as i64 } else { 0 };
                (v1[d], out[d], frac[d]) = (if share > 0 { v1[d].max(VSTOP as i32 + 1) } else { 0 }, share as i32, 0);
            }
            total = wa;
        }
        if total > wa {
            for o in &mut out {
                *o = (*o as i64 * wa / total) as i32;
            }
        }
        for d in 0..4 {
            if v1[d] == 0 {
                frac[d] = 0;
            }
            if out[d] > 0 && (fall >> d & 1 != 0 || p.up[at + OFF[d]] == 0) {
                let a = (k * N + c) as u32;
                let b = self.beside(a, d).unwrap_or(NONE);
                if fall >> d & 1 != 0 {
                    let lo = fa.max(p.floor[at + OFF[d]]) as i64 * U;
                    falls.push((b, a, d as u8, out[d], sa - lo));
                }
                if p.up[at + OFF[d]] == 0 {
                    reached.push(b);
                }
            }
        }
        let t = &mut self.t[k];
        put(&mut t.v, c, v1);
        put(&mut t.out, c, out);
        put(&mut t.frac, c, frac);
    }

    /// `flow` for every awake cell of tile `k` over SPREAD deep, by rows; the rows' cells done. Whole numbers all under
    /// 2^53, so f64 gives the engine's integers to the unit, and a compiler makes them wide.
    fn flow_tile(&mut self, k: usize, p: &Pad, falls: &mut Vec<(u32, u32, u8, i32, i64)>, reached: &mut Vec<u32>) -> [u16; T] {
        let t = &mut self.t[k];
        let mut done = [0u16; T];
        for c in 0..N {
            done[c / T] |= (((t.awake[c / T] >> (c % T)) & 1) & (t.water[c] as i64 >= SPREAD) as u16) << (c % T);
        }
        if done.iter().map(|r| r.count_ones()).sum::<u32>() < FULL {
            return [0; T];
        }
        const UF: f64 = U as f64;
        let on: [f64; N] = std::array::from_fn(|c| (done[c / T] >> (c % T) & 1) as f64);
        let wa: [f64; N] = std::array::from_fn(|c| t.water[c] as f64);
        let mut total = [0f64; N];
        let mut out = [[0f64; N]; 4];
        let mut v1 = [[0f64; N]; 4];
        let mut flag = [0u8; N];
        for d in 0..4 {
            let (mut fb, mut wb, mut up) = ([0i32; N], [0i32; N], [0u8; N]);
            for y in 0..T {
                let at = (y + 1) * P + 1 + OFF[d] - P;
                fb[y * T..][..T].copy_from_slice(&p.floor[at..at + T]);
                wb[y * T..][..T].copy_from_slice(&p.water[at..at + T]);
                up[y * T..][..T].copy_from_slice(&p.up[at..at + T]);
            }
            let (v0, frac, fin, vin) = (&t.v[d], &mut t.frac[d], &t.fin[d ^ 1], &t.vin[d ^ 1]);
            let (out, v1) = (&mut out[d], &mut v1[d]);
            for c in 0..N {
                let (fa, fb) = (t.floor[c] as f64 * UF, fb[c] as f64 * UF);
                let (sa, sb, lo) = (fa + wa[c], fb + wb[c] as f64, fa.max(fb));
                let area = (sa - lo).max(0.0).min(ACAP as f64);
                let open = if area > 0.0 && up[c] != 2 { on[c] } else { 0.0 };
                let mut v = v0[c] as f64 + ((sa - sb.max(lo)) * (CG as f64 / 4096.0)).floor();
                v += ((vin[c] as f64 - v) * (fin[c] as f64).min(wa[c]) / wa[c].max(1.0)).trunc();
                v -= (v * (1.0 / (1u32 << FRICTION) as f64)).floor().max(1.0);
                v -= (v * (UF - area).max(0.0) * (1.0 / (128.0 * UF))).trunc();
                v = if v < VSTOP as f64 { 0.0 } else { v.min(VMAX as f64) } * open;
                let flow = v * area + frac[c] as f64 * open;
                let o = (flow * (1.0 / (1u64 << VF) as f64)).floor();
                let left = if v == 0.0 { 0.0 } else { flow - o * (1u64 << VF) as f64 };
                out[c] = o;
                v1[c] = v;
                total[c] += o;
                frac[c] = if on[c] != 0.0 { left as i32 } else { frac[c] };
                flag[c] |= ((o > 0.0 && (sb < lo || up[c] == 0)) as u8) << d;
            }
        }
        for d in 0..4 {
            for c in 0..N {
                let o = if total[c] > wa[c] { (out[d][c] * wa[c] / total[c].max(1.0)).trunc() } else { out[d][c] };
                t.out[d][c] = if on[c] != 0.0 { o as i32 } else { t.out[d][c] };
                t.v[d][c] = if on[c] != 0.0 { v1[d][c] as i32 } else { t.v[d][c] };
            }
        }
        for c in (0..N).filter(|&c| flag[c] != 0) {
            let at = c / T * P + c % T + 1;
            for d in (0..4).filter(|d| flag[c] >> d & 1 != 0) {
                let (a, out) = ((k * N + c) as u32, self.t[k].out[d][c]);
                if out == 0 {
                    continue;
                }
                let b = self.beside(a, d).unwrap_or(NONE);
                let n = at + OFF[d];
                let lo = p.floor[at + P].max(p.floor[n]) as i64 * U;
                if (p.floor[n] as i64 * U + p.water[n] as i64) < lo {
                    falls.push((b, a, d as u8, out, p.floor[at + P] as i64 * U + p.water[at + P] as i64 - lo));
                }
                if p.up[n] == 0 {
                    reached.push(b);
                }
            }
        }
        done
    }
    /// `gather` for the awake cells of tile `k`, by rows.
    fn gather_tile(&mut self, k: usize, look: &mut Vec<(u32, bool)>) {
        let on: [i32; N] = std::array::from_fn(|c| -((self.t[k].awake[c / T] >> (c % T) & 1) as i32));
        let (mut fin, mut vin, mut all) = ([[0i32; N]; 4], [[0i32; N]; 4], [-1i32; N]);
        for d in 0..4 {
            // the tile, moved a cell over, and the row of the tile beside it
            for own in [true, false] {
                let n = if own { k } else if self.t[k].nb[d] != NONE { self.t[k].nb[d] as usize } else { continue };
                let n = &self.t[n];
                let (o, v) = (&n.out[d ^ 1], &n.v[d ^ 1]);
                for y in 0..T {
                    let (to, from, len) = match (d, own) {
                        (0, true) => (y * T + 1, y * T, T - 1),
                        (0, false) => (y * T, y * T + T - 1, 1),
                        (1, true) => (y * T, y * T + 1, T - 1),
                        (1, false) => (y * T + T - 1, y * T, 1),
                        (2, true) if y > 0 => (y * T, y * T - T, T),
                        (2, false) if y == 0 => (0, N - T, T),
                        (3, true) if y + 1 < T => (y * T, y * T + T, T),
                        (3, false) if y + 1 == T => (y * T, 0, T),
                        _ => continue,
                    };
                    let bits = n.awake[from / T] >> (from % T);
                    for i in 0..len {
                        let up = -((bits >> i & 1) as i32);
                        fin[d][to + i] = o[from + i] & up;
                        vin[d][to + i] = v[from + i] & up;
                        all[to + i] &= up;
                    }
                }
            }
        }
        let t = &mut self.t[k];
        let mut mv = [0i32; N];
        for d in 0..4 {
            for c in 0..N {
                t.water[c] += (fin[d][c] - t.out[d][c]) & on[c];
                mv[c] |= fin[d][c] | t.out[d][c] | t.v[d][c];
                t.fin[d][c] = (fin[d][c] & on[c]) | (t.fin[d][c] & !on[c]);
                t.vin[d][c] = (vin[d][c] & on[c]) | (t.vin[d][c] & !on[c]);
            }
        }
        for c in 0..N {
            if on[c] != 0 {
                if mv[c] != 0 {
                    t.quiet[c] = 0;
                }
                if all[c] == 0 || mv[c] == 0 {
                    look.push(((k * N + c) as u32, mv[c] != 0));
                }
            }
        }
    }

    #[inline(always)]
    fn gather(&mut self, k: usize, c: usize, up: bool, look: &mut Vec<(u32, bool)>) {
        let (x, y) = (c % T, c / T);
        let (mut fin, mut vin) = ([0i32; 4], [0i32; 4]);
        let mut shore = false;
        let t = &self.t[k];
        for d in 0..4 {
            let inside = [x > 0, x + 1 < T, y > 0, y + 1 < T][d];
            let (n, b) = if inside {
                (t, [c.wrapping_sub(1), c + 1, c.wrapping_sub(T), c + T][d])
            } else if t.nb[d] != NONE {
                (&self.t[t.nb[d] as usize], [c + T - 1, c.wrapping_sub(T - 1), c + N - T, c.wrapping_sub(N - T)][d])
            } else {
                continue;
            };
            if n.awake[b / T] >> (b % T) & 1 != 0 {
                (fin[d], vin[d]) = (n.out[d ^ 1][b], n.v[d ^ 1][b]);
            } else {
                shore = true;
            }
        }
        let t = &mut self.t[k];
        let out = if up { of(&t.out, c) } else { [0; 4] };
        let v = of(&t.v, c);
        let mv = v != [0; 4] || out != [0; 4] || fin != [0; 4];
        t.water[c] += fin.iter().sum::<i32>() - out.iter().sum::<i32>();
        put(&mut t.fin, c, fin);
        put(&mut t.vin, c, vin);
        if mv {
            t.quiet[c] = 0;
        }
        if shore || !mv {
            look.push(((k * N + c) as u32, mv));
        }
    }

    fn fall(&self, a: u32, b: u32) -> bool {
        let (hi, lo) = if self.floor(a) > self.floor(b) { (a, b) } else { (b, a) };
        self.floor(hi) - self.floor(lo) > 2 && self.surface(lo) < self.floor(hi) as i64 * U
    }
    fn pours(&self, a: u32) -> bool {
        (0..4).any(|d| self.t[a as usize / N].v[d][a as usize % N] as i64 >= VSLOW && self.beside(a, d).is_some_and(|b| self.fall(a, b)))
    }
    fn settle(&mut self) {
        let mut seen = std::mem::take(&mut self.seen);
        let mut marked: Vec<u32> = Vec::new();
        let starts: Vec<u32> = (0..self.t.len()).filter(|&k| self.t[k].awake != [0; T]).flat_map(|k| (0..N).map(move |c| (k * N + c) as u32)).filter(|&a| self.is_up(a)).collect();
        for a in starts {
            if seen[a as usize] {
                continue;
            }
            let Some(body) = self.body(a, &mut seen, &mut marked) else { continue };
            if body.len() >= 2 {
                self.lay(&body);
            }
        }
        for a in marked {
            seen[a as usize] = false;
        }
        self.seen = seen;
    }
    fn body(&self, a: u32, seen: &mut [bool], marked: &mut Vec<u32>) -> Option<Vec<u32>> {
        let mut body = vec![a];
        seen[a as usize] = true;
        marked.push(a);
        if self.pours(a) {
            return None;
        }
        let (mut k, mut calm, mut lo, mut hi) = (0, true, i64::MAX, i64::MIN);
        while k < body.len() && calm {
            let a = body[k];
            k += 1;
            if self.water(a) == 0 {
                continue;
            }
            let h = self.surface(a);
            (lo, hi) = (lo.min(h), hi.max(h));
            for (d, b) in self.links(a) {
                if self.fall(a, b) || self.pours(b) {
                    continue;
                }
                calm &= (self.t[a as usize / N].v[d][a as usize % N] as i64) < VSLOW;
                let l = self.floor(a).max(self.floor(b)) as i64 * U;
                if h > l && self.surface(b) > l && !seen[b as usize] {
                    seen[b as usize] = true;
                    marked.push(b);
                    body.push(b);
                }
            }
            calm &= hi - lo < SETTLE_DH && body.len() <= SETTLE_MAX;
        }
        calm.then(|| {
            body.sort_unstable();
            body
        })
    }
    fn lay(&mut self, body: &[u32]) {
        let total: i64 = body.iter().map(|&a| self.water(a)).sum();
        let ground = |a: &u32| self.floor(*a) as i64 * U;
        let mut lo = body.iter().map(ground).min().unwrap();
        let mut hi = body.iter().map(ground).max().unwrap() + total * 16 + 1;
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if body.iter().map(|a| (mid - ground(a)).max(0)).sum::<i64>() <= total { lo = mid } else { hi = mid }
        }
        let mut left = total - body.iter().map(|a| (lo - ground(a)).max(0)).sum::<i64>();
        let feeds: Vec<[bool; 4]> = body.iter().map(|&a| std::array::from_fn(|d| self.beside(a, d).is_some_and(|b| self.pours(b)))).collect();
        let mut keep = Vec::new();
        for (&a, f) in body.iter().zip(feeds) {
            let g = self.floor(a) as i64 * U;
            let (now, up) = ((lo - g).max(0), (lo + 1 - g).max(0));
            let extra = (up - now).min(left);
            left -= extra;
            let v = of(&self.t[a as usize / N].v, a as usize % N);
            self.sleep(a);
            let (t, c) = (&mut self.t[a as usize / N], a as usize % N);
            t.water[c] = (now + extra) as i32;
            put(&mut t.v, c, std::array::from_fn(|d| if f[d] { v[d] } else { 0 }));
            if of(&t.v, c) != [0; 4] {
                keep.push(a);
            }
        }
        for a in keep {
            self.wake(a);
        }
        for &a in body {
            if self.water(a) >= 2 * MIN && (0..4).any(|d| self.beside(a, d).is_some_and(|b| body.binary_search(&b).is_err() && self.pushes(a, b))) {
                self.wake(a);
            }
        }
    }
}
