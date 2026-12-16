//! The erosion's steps, fast: `land::erode_step`'s heights to the bit (its reference), by work that follows what a
//! step changes instead of sorting the whole land again.
//! - The filled surface is the one fixed point of w = max(h, the lowest neighbour's w + EPS) with the coast at its
//!   ground (`land::flood_tiled` says why). Nearly all land already stands an epsilon over a neighbour, so w is h
//!   there; the cells water raises (some 6 % of the land) are kept as lakes from step to step, each solved from its
//!   rim and then held against that equation: a rim cell that fails it joins the lake. That every cell holds it is
//!   the proof, however the lakes were guessed.
//! - A cell's receiver is the slot of its neighbour (0 to 7), its donors a bit a slot: each basin is walked from the
//!   sea up its donors on its own thread, with no order of the land kept.
//! - Distances and the diffusion's shares are laid once, and the passes over the grid go many cells at a time.
use super::grid::{Grid, NONE, OFFS};
use super::land::{key, quantile_without, Params, Shared, EPS, LAKE};
use rayon::prelude::*;
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicU32, Ordering::{Relaxed, SeqCst}};
use std::time::Instant;

/// Cells taken at a time along a row.
const L: usize = 16;
/// No receiver (the sea).
const NO: u8 = 255;

/// The lanes of `v` from `i`.
#[inline(always)]
fn lanes<T>(v: &[T], i: usize) -> &[T; L] {
    v[i..i + L].try_into().unwrap()
}

/// The step in cells to the neighbour of slot `k`, inside a face of `m` cells an edge.
#[inline(always)]
fn step(m: usize, k: usize) -> i64 {
    OFFS[k].0 + OFFS[k].1 * m as i64
}

/// Calls `f(first, fresh)` for pieces of L cells that cover `a..b`; the last piece overlaps the one before it, and only
/// its lanes from `fresh` on are new. False, and nothing called, when the span is shorter than a piece.
#[inline(always)]
fn pieces(a: usize, b: usize, mut f: impl FnMut(usize, usize)) -> bool {
    if b < a + L {
        return false;
    }
    let mut x = a;
    while x + L <= b {
        f(x, 0);
        x += L;
    }
    if x < b {
        f(b - L, x - (b - L));
    }
    true
}

/// Connected cells the flood raises (one lake, or a few that met), and cells at their own ground that were tried with
/// them.
#[derive(Default)]
struct Lake {
    cells: Vec<u32>,
    /// to be settled in the next round
    busy: bool,
    /// the lowest cell round it that runs out elsewhere, where it spills
    lowest: u32,
}

impl Lake {
    fn new(cells: Vec<u32>) -> Lake {
        Lake { cells, busy: true, lowest: NONE }
    }
}

/// What a lake's settling leaves to the round's end: the cells of other lakes it met (a cell of one beside a cell of
/// the other), and the cells round it that only another lake's water may hold.
#[derive(Default)]
struct Ends {
    met: Vec<u32>,
    hung: Vec<u32>,
}

/// `Steps::own` of a cell in no lake yet, while last step's are parted: not reached, reached.
const WAITS: u32 = NONE - 1;
const TAKEN: u32 = NONE - 2;

/// `Steps::w` and `Steps::lvl`, for the lakes' threads.
#[derive(Clone, Copy)]
struct Levels {
    w: Shared<f32>,
    lvl: Shared<f32>,
}

/// The order the flood settles cells in: by level, then by cell.
#[inline(always)]
fn at(level: f32, c: u32) -> u64 {
    (key(level) as u64) << 32 | c as u64
}

/// A run of a row's cells under the sea level: a..b.
#[derive(Clone, Copy)]
struct Run {
    a: u32,
    b: u32,
}

/// A cell of a basin on its walk: its receiver's place in the walk and the metres to it, what it drains, the spill
/// level there (`Drainage::lvl`), its height.
#[derive(Clone, Copy)]
struct Walked {
    c: u32,
    to: u32,
    dist: f32,
    area: f32,
    lvl: f32,
    h: f32,
}

#[derive(Default)]
struct Walk {
    stack: Vec<(u32, u32, f32)>,
    cells: Vec<Walked>,
}

thread_local! {
    static HEAP: RefCell<BinaryHeap<Reverse<u64>>> = RefCell::default();
    static WALK: RefCell<Walk> = RefCell::default();
}

pub(super) struct Steps<'a> {
    g: &'a Grid,
    u: &'a [f32],
    skip: &'a [bool],
    dt: f32,
    /// `dt` times the stream power's K, and its exponent
    k: f32,
    m_exp: f32,
    share: f32,
    /// rows a task takes
    rows: usize,
    /// metres to the neighbours of slots 4 to 7, where they lie in the cell's face (slot k < 4 is 7 - k from the other)
    len: [Vec<f32>; 4],
    /// how far the diffusion moves a cell toward its neighbours, a step
    ease: Vec<f32>,
    /// the pairs of cells that are neighbours over a seam
    seams: Vec<(u32, u32)>,
    pub ocean: Vec<bool>,
    /// the filled surface, the sea an epsilon under its level; after `cut` the heights the diffusion reads
    w: Vec<f32>,
    /// the spill level where w stands over the ground (elsewhere it is the ground)
    lvl: Vec<f32>,
    /// the lake a cell is listed in
    own: Vec<AtomicU32>,
    /// the slot of the receiver
    slot: Vec<u8>,
    /// a bit for each slot whose neighbour drains into the cell
    from: Vec<u8>,
    lakes: Vec<Lake>,
    /// the last step's sea level and how far it had moved; none before the first step
    last: Option<(f32, f32)>,
    /// the parts of a step and the seconds in each so far (BAKE_LAPS=1 prints them)
    pub spent: [(&'static str, f64); 7],
}

impl<'a> Steps<'a> {
    pub fn new(g: &'a Grid, u: &'a [f32], p: &Params, dt: f32, skip: &'a [bool]) -> Steps<'a> {
        let (n, m) = (g.n(), g.m);
        let len = [4, 5, 6, 7].map(|k| {
            let there = |c: u32| {
                let (i, j) = ((c as usize % m) as i64 + OFFS[k].0, (c as usize / m % m) as i64 + OFFS[k].1);
                let inside = (0..m as i64).contains(&i) && (0..m as i64).contains(&j);
                if inside { g.dist(c, (c as i64 + step(m, k)) as u32) } else { 0.0 }
            };
            (0..n as u32).into_par_iter().map(there).collect::<Vec<f32>>()
        });
        let ease = |c: u32| {
            let wsum = g.around(c).fold(0.0, |s, o| s + 1.0 / g.dist(c, o).powi(2));
            (dt * p.kappa * wsum).min(0.5) / wsum.max(1e-12)
        };
        let mut seams = Vec::new();
        for c in (0..n as u32).filter(|&c| !g.inner(c)) {
            seams.extend(g.around(c).filter(|&o| o > c && o as usize / (m * m) != c as usize / (m * m)).map(|o| (c, o)));
        }
        Steps {
            g,
            u,
            skip,
            dt,
            k: dt * p.k,
            m_exp: p.m_exp,
            share: p.ocean_share,
            rows: (16384 / m).max(1),
            len,
            ease: (0..n as u32).into_par_iter().map(ease).collect(),
            seams,
            ocean: vec![false; n],
            w: vec![0.0; n],
            lvl: vec![0.0; n],
            own: (0..n).map(|_| AtomicU32::new(NONE)).collect(),
            slot: vec![NO; n],
            from: vec![0; n],
            lakes: Vec::new(),
            last: None,
            spent: ["sea level", "sea", "lakes", "receivers", "donors", "basins", "diffusion"].map(|s| (s, 0.0)),
        }
    }

    /// One step on `h`. False, and nothing done, when a height is not a number or stands too high for an epsilon to
    /// move it: `land::erode_step` takes those.
    pub fn step(&mut self, h: &mut [f32]) -> bool {
        let t = Instant::now();
        let Some(sea) = self.sea(h) else {
            self.last = None;
            return false;
        };
        let mut at = [t; 8];
        let mut lap = |k: usize| at[k] = Instant::now();
        lap(1);
        self.lay_sea(h, sea);
        lap(2);
        self.fill(h);
        lap(3);
        self.receivers();
        lap(4);
        self.donors();
        lap(5);
        self.cut(h, sea);
        lap(6);
        self.smooth(h, sea);
        lap(7);
        for (s, a) in self.spent.iter_mut().zip(at.windows(2)) {
            s.1 += (a[1] - a[0]).as_secs_f64();
        }
        true
    }

    /// The sea's level: the cells under a window round the last one counted, those in it collected and the one sought
    /// chosen among them (`land::quantile_without` when it lies outside). None when a height is out of range.
    fn sea(&mut self, h: &[f32]) -> Option<f32> {
        let (near, wide) = self.last.map_or((0.0, -1.0), |(s, moved)| (s, (4.0 * moved).max(0.02)));
        let (lo, hi) = (near - wide, near + wide);
        let skip = self.skip;
        let part = |(k, ch): (usize, &[f32])| {
            let (mut below, mut v, mut ok) = (0usize, Vec::new(), true);
            for (x, part) in ch.chunks(L).enumerate() {
                let (at, len) = ((k << 15) + x * L, part.len());
                let mut a = [f32::NAN; L]; // (the lanes past the end count nowhere)
                a[..len].copy_from_slice(part);
                ok &= a[..len].iter().fold(true, |ok, x| ok & (x.abs() < 1024.0));
                if !skip.is_empty() {
                    a[..len].iter_mut().zip(&skip[at..at + len]).for_each(|(x, &s)| *x = if s { f32::NEG_INFINITY } else { *x });
                }
                let (mut under, mut inside) = (0u32, 0u32);
                for x in a {
                    under += (x < lo) as u32;
                    inside += (x >= lo && x <= hi) as u32;
                }
                below += under as usize;
                if inside > 0 {
                    v.extend(a.into_iter().filter(|&x| x >= lo && x <= hi));
                }
            }
            (below, v, ok)
        };
        let (below, mut v, ok) = h.par_chunks(1 << 15).enumerate().map(part).reduce(
            || (0, Vec::new(), true),
            |mut a, mut b| {
                a.1.append(&mut b.1);
                (a.0 + b.0, a.1, a.2 && b.2)
            },
        );
        if !ok {
            return None;
        }
        let k = ((h.len() as f32 * self.share) as usize).min(h.len() - 1);
        let sea = if (below..below + v.len()).contains(&k) {
            *v.select_nth_unstable_by(k - below, f32::total_cmp).1
        } else {
            quantile_without(h, self.share, skip)
        };
        self.last = Some((sea, self.last.map_or(1.0, |(s, _)| (sea - s).abs())));
        Some(sea)
    }

    /// `ocean` (`land::oceans`' cells) and `w` before the lakes: the ground, the sea an epsilon under its level. The
    /// groups under the sea level by their runs along the rows.
    fn lay_sea(&mut self, h: &[f32], sea: f32) {
        let (n, m, rows) = (self.g.n(), self.g.m, self.rows);
        let bands: Vec<(Vec<Run>, Vec<u32>)> = h
            .par_chunks(rows * m)
            .enumerate()
            .map(|(b, band)| {
                let (mut runs, mut count): (Vec<Run>, Vec<u32>) = (Vec::new(), Vec::new());
                for (j, row) in band.chunks(m).enumerate() {
                    let (base, had, mut open) = (((b * rows + j) * m) as u32, runs.len(), false);
                    for (x, part) in row.chunks(L).enumerate() {
                        let under = part.iter().fold(0usize, |s, &v| s + (v < sea) as usize);
                        let same = if open { part.len() } else { 0 };
                        if under == same {
                            continue; // the run, or the land, goes on
                        }
                        for (i, &v) in part.iter().enumerate() {
                            if (v < sea) != open {
                                let c = base + (x * L + i) as u32;
                                match open {
                                    true => runs.last_mut().unwrap().b = c,
                                    false => runs.push(Run { a: c, b: 0 }),
                                }
                                open = !open;
                            }
                        }
                    }
                    if open {
                        runs.last_mut().unwrap().b = base + m as u32;
                    }
                    count.push((runs.len() - had) as u32);
                }
                (runs, count)
            })
            .collect();
        // the rows' first runs
        let (mut runs, mut start): (Vec<Run>, Vec<usize>) = (Vec::new(), vec![0]);
        for (r, count) in bands {
            runs.extend(r);
            count.iter().for_each(|&k| start.push(start[start.len() - 1] + k as usize));
        }
        fn find(up: &mut [u32], mut r: u32) -> u32 {
            while up[r as usize] != r {
                up[r as usize] = up[up[r as usize] as usize];
                r = up[r as usize];
            }
            r
        }
        fn join(up: &mut [u32], a: u32, b: u32) {
            let (a, b) = (find(up, a), find(up, b));
            up[a.max(b) as usize] = a.min(b);
        }
        let mut up: Vec<u32> = (0..runs.len() as u32).collect();
        for row in (0..6 * m).filter(|r| r % m > 0) {
            let (mut x, mut y) = (start[row - 1], start[row]);
            while x < start[row] && y < start[row + 1] {
                // (the row under moved a row up; cells that touch at a corner are neighbours)
                let (p, q) = (Run { a: runs[x].a + m as u32, b: runs[x].b + m as u32 }, runs[y]);
                if p.a <= q.b && q.a <= p.b {
                    join(&mut up, x as u32, y as u32);
                }
                if p.b < q.b {
                    x += 1;
                } else {
                    y += 1;
                }
            }
        }
        let run_of = |c: u32| {
            let row = c as usize / m;
            (start[row] + runs[start[row]..start[row + 1]].partition_point(|r| r.a <= c) - 1) as u32
        };
        for &(a, b) in &self.seams {
            if h[a as usize] < sea && h[b as usize] < sea {
                join(&mut up, run_of(a), run_of(b));
            }
        }
        let mut size = vec![0usize; runs.len()];
        for (r, run) in runs.iter().enumerate() {
            size[find(&mut up, r as u32) as usize] += (run.b - run.a) as usize;
        }
        let big: Vec<bool> = (0..runs.len() as u32).map(|r| size[find(&mut up, r) as usize] * 500 >= n).collect();
        self.ocean.par_chunks_mut(rows * m).zip(self.w.par_chunks_mut(rows * m)).enumerate().for_each(|(b, (ocean, w))| {
            let base = b * rows * m;
            ocean.fill(false);
            w.copy_from_slice(&h[base..base + w.len()]);
            for r in start[b * rows]..start[((b + 1) * rows).min(6 * m)] {
                if big[r] {
                    let span = runs[r].a as usize - base..runs[r].b as usize - base;
                    ocean[span.clone()].fill(true);
                    w[span].fill(sea - EPS);
                }
            }
        });
    }

    fn coast(&self, c: u32) -> bool {
        self.g.around(c).any(|o| self.ocean[o as usize])
    }

    /// The land cells, off the coast, that stand an epsilon over no neighbour's ground (`w` as `lay_sea` leaves it).
    fn pits(&self) -> Vec<u32> {
        let (g, m, w, rows) = (self.g, self.g.m, &self.w, self.rows);
        let look = |c: u32, out: &mut Vec<u32>| {
            if !self.ocean[c as usize] && !self.coast(c) && !g.around(c).any(|o| w[o as usize] + EPS <= w[c as usize]) {
                out.push(c);
            }
        };
        let band = |b: usize| {
            let mut out = Vec::new();
            for row in b * rows..((b + 1) * rows).min(6 * m) {
                let (c0, j) = (row * m, row % m);
                let wide = j > 0 && j + 1 < m && pieces(c0 + 1, c0 + m - 1, |c, fresh| {
                    let (wc, mut low) = (lanes(w, c), [f32::INFINITY; L]);
                    for k in 0..8 {
                        let wo = lanes(w, (c as i64 + step(m, k)) as usize);
                        for l in 0..L {
                            low[l] = if wo[l] < low[l] { wo[l] } else { low[l] };
                        }
                    }
                    let mut any = 0u32;
                    for l in 0..L {
                        any += (low[l] + EPS > wc[l]) as u32;
                    }
                    // (the open sea's neighbours all stand level with it)
                    if any > 0 && !lanes(&self.ocean, c).iter().all(|&o| o) {
                        (fresh..L).filter(|&l| low[l] + EPS > wc[l]).for_each(|l| look((c + l) as u32, &mut out));
                    }
                });
                if wide {
                    look(c0 as u32, &mut out);
                    look((c0 + m - 1) as u32, &mut out);
                } else {
                    (c0..c0 + m).for_each(|c| look(c as u32, &mut out));
                }
            }
            out
        };
        (0..(6 * m).div_ceil(rows)).into_par_iter().map(band).collect::<Vec<_>>().concat()
    }

    /// Raises `w` from the ground to the filled surface, and lays `lvl` where it did.
    fn fill(&mut self, h: &[f32]) {
        // the last step's raised cells, less those the sea or the coast took, a lake for each connected group
        let old = std::mem::take(&mut self.lakes);
        let mut lakes: Vec<Lake> = old.into_par_iter().with_min_len(8).flat_map_iter(|lake| self.groups(lake)).collect();
        lakes.par_iter().enumerate().with_min_len(8).for_each(|(id, l)| l.cells.iter().for_each(|&c| self.own[c as usize].store(id as u32, Relaxed)));
        for c in self.pits() {
            if self.owner(c) == NONE {
                self.found(c, &mut lakes);
            }
        }
        let levels = Levels { w: Shared(self.w.as_mut_ptr()), lvl: Shared(self.lvl.as_mut_ptr()) };
        let mut hung: Vec<u32> = Vec::new();
        while lakes.iter().any(|l| l.busy) {
            let ends: Vec<(u32, Ends)> = lakes
                .par_iter_mut()
                .enumerate()
                .with_min_len(8)
                .filter(|(_, l)| l.busy)
                .map(|(id, lake)| {
                    let mut ends = Ends::default();
                    // SAFETY: a lake reads and writes the levels of its own cells alone
                    unsafe { self.settle(h, id as u32, lake, levels, &mut ends) };
                    lake.busy = false;
                    (lake.cells[0], ends)
                })
                .collect();
            for (c, ends) in ends {
                hung.extend(ends.hung);
                self.join(c, &ends.met, &mut lakes);
            }
            if lakes.iter().any(|l| l.busy) {
                continue;
            }
            // every lake's water is known: the cells that hang on another lake's
            hung.retain(|&c| self.owner(c) == NONE);
            // SAFETY: no lake runs
            let fail: Vec<u32> = hung.iter().copied().filter(|&c| !unsafe { self.stands(h, c, NONE, levels, true) }.unwrap()).collect();
            for c in fail {
                if self.owner(c) == NONE {
                    self.found(c, &mut lakes);
                }
            }
        }
        // SAFETY: as above
        lakes.par_iter_mut().with_min_len(8).for_each(|lake| unsafe { self.rest(h, lake, levels) });
        lakes.retain(|l| !l.cells.is_empty());
        self.lakes = lakes;
    }

    fn owner(&self, c: u32) -> u32 {
        self.own[c as usize].load(Relaxed)
    }

    /// The raised cells of `lake` that are still land off the coast, by connected group.
    fn groups(&self, mut lake: Lake) -> Vec<Lake> {
        let mark = |c: u32, v: u32| self.own[c as usize].store(v, Relaxed);
        lake.cells.retain(|&c| {
            let keep = !self.ocean[c as usize] && !self.coast(c);
            mark(c, if keep { WAITS } else { NONE });
            keep
        });
        let mut out = Vec::new();
        for c in lake.cells {
            if self.owner(c) != WAITS {
                continue;
            }
            mark(c, TAKEN);
            let (mut cells, mut k) = (vec![c], 0);
            while k < cells.len() {
                for o in self.g.around(cells[k]) {
                    if self.owner(o) == WAITS {
                        mark(o, TAKEN);
                        cells.push(o);
                    }
                }
                k += 1;
            }
            out.push(Lake::new(cells));
        }
        out
    }

    /// A new lake at cell `c`, and with it every lake it touches.
    fn found(&self, c: u32, lakes: &mut Vec<Lake>) {
        let id = lakes.len() as u32;
        self.own[c as usize].store(id, Relaxed);
        lakes.push(Lake::new(vec![c]));
        self.join(c, &self.g.around(c).filter(|&o| self.owner(o) != NONE).collect::<Vec<u32>>(), lakes);
    }

    /// One lake, to be solved anew, of those that hold cell `c` and the cells `met`.
    fn join(&self, c: u32, met: &[u32], lakes: &mut [Lake]) {
        let mut id = self.owner(c);
        for &c in met {
            let mut other = self.owner(c);
            if other == id {
                continue;
            }
            if lakes[other as usize].cells.len() > lakes[id as usize].cells.len() {
                std::mem::swap(&mut id, &mut other);
            }
            let cells = std::mem::take(&mut lakes[other as usize]).cells;
            cells.iter().for_each(|&c| self.own[c as usize].store(id, Relaxed));
            let lake = &mut lakes[id as usize];
            lake.cells.extend(cells);
            lake.busy = true;
        }
    }

    /// Solves lake `id` and takes in the cells round it that fail the surface's equation, until none does, or until it
    /// meets another lake.
    /// SAFETY: no other thread touches the levels of the lake's cells.
    unsafe fn settle(&self, h: &[f32], id: u32, lake: &mut Lake, v: Levels, ends: &mut Ends) {
        self.solve(h, id, lake, v, ends);
        if !ends.met.is_empty() {
            return;
        }
        // (no cell that ran out is taken in later: its way down keeps running out, so none stands on a level since raised)
        let level = |o: u32| if self.owner(o) == id { v.w.get(o as usize) } else { h[o as usize] };
        debug_assert!(lake.cells.iter().all(|&c| self.g.around(c).any(|o| level(o) + EPS <= v.w.get(c as usize))));
        let mut fail = self.failing(h, id, &lake.cells, v, &mut ends.hung);
        while !fail.is_empty() {
            let had = lake.cells.len();
            let spilt = fail.contains(&lake.lowest);
            fail.into_iter().for_each(|c| self.claim(h, c, id, lake, v, &mut ends.met));
            if spilt {
                self.rise(h, id, lake, v, &mut ends.met);
            }
            if !ends.met.is_empty() {
                return;
            }
            let moved = self.lift(h, id, &lake.cells[had..], v);
            fail = self.failing(h, id, &moved, v, &mut ends.hung);
        }
    }

    /// The cells round `cells` of lake `id`, in no lake, that neither are on the coast nor stand an epsilon over a
    /// neighbour (`hung`: but may over another lake's water).
    /// SAFETY: as `settle`.
    unsafe fn failing(&self, h: &[f32], id: u32, cells: &[u32], v: Levels, hung: &mut Vec<u32>) -> Vec<u32> {
        let mut out = Vec::new();
        for &c in cells {
            let up = v.w.get(c as usize) + EPS;
            for o in self.g.around(c) {
                if h[o as usize] < up && self.owner(o) == NONE {
                    match self.stands(h, o, id, v, false) {
                        Some(true) => {}
                        Some(false) => out.push(o),
                        None => hung.push(o),
                    }
                }
            }
        }
        out
    }

    /// Cell `c`, in no lake, is on the coast or stands an epsilon over a neighbour. None: not over the ground or lake
    /// `id`, but over another lake it may (its water is read only if `all`).
    /// SAFETY: as `settle`; `all`: no lake runs.
    unsafe fn stands(&self, h: &[f32], c: u32, id: u32, v: Levels, all: bool) -> Option<bool> {
        let mut known = true;
        for o in self.g.around(c) {
            let level = match self.owner(o) {
                _ if self.ocean[o as usize] => return Some(true),
                NONE => h[o as usize],
                i if i == id || all => v.w.get(o as usize),
                _ => {
                    known = false;
                    continue;
                }
            };
            if level + EPS <= h[c as usize] {
                return Some(true);
            }
        }
        known.then_some(false)
    }

    /// Lists cell `c` in lake `id`, at its ground, unless another lake has it; `met`: the cells of others at it or round
    /// it. (Two lakes that take touching cells at once: each marks its own before it looks, so one of them sees the
    /// other.)
    /// SAFETY: as `settle`.
    unsafe fn claim(&self, h: &[f32], c: u32, id: u32, lake: &mut Lake, v: Levels, met: &mut Vec<u32>) {
        match self.own[c as usize].compare_exchange(NONE, id, SeqCst, SeqCst) {
            Ok(_) => {
                lake.cells.push(c);
                v.w.set(c as usize, h[c as usize]);
                met.extend(self.g.around(c).filter(|&o| !matches!(self.own[o as usize].load(SeqCst), i if i == NONE || i == id)));
            }
            Err(i) if i == id => {}
            Err(_) => met.push(c),
        }
    }

    /// Takes the lowest cell round lake `id` into it, again and again, until that one runs out another way: where it
    /// spills. (A guess: `lift` and `failing` say whether it holds.)
    /// SAFETY: as `settle`.
    unsafe fn rise(&self, h: &[f32], id: u32, lake: &mut Lake, v: Levels, met: &mut Vec<u32>) {
        HEAP.with_borrow_mut(|rim| {
            rim.clear();
            let mut k = 0;
            loop {
                while k < lake.cells.len() {
                    let round = self.g.around(lake.cells[k]).filter(|&o| self.owner(o) == NONE);
                    rim.extend(round.map(|o| Reverse(at(h[o as usize], o))));
                    k += 1;
                }
                let Some(Reverse(x)) = rim.pop() else { return };
                let c = x as u32;
                if self.owner(c) == id {
                    continue;
                }
                // (it runs out over the ground round it, or into another lake)
                let out = |o: u32| self.ocean[o as usize] || match self.owner(o) {
                    NONE => h[o as usize] + EPS <= h[c as usize],
                    i => i != id,
                };
                if self.g.around(c).any(out) {
                    lake.lowest = c;
                    return;
                }
                self.claim(h, c, id, lake, v, met);
                if !met.is_empty() {
                    return;
                }
            }
        })
    }

    /// Lake `id` is solved but for the cells `new`, too low (a cell just listed, at its ground): raises those and every
    /// cell that stood on them, and returns the raised. (Cells that stand on others still stay as they are: no level falls.)
    /// SAFETY: as `settle`.
    unsafe fn lift(&self, h: &[f32], id: u32, new: &[u32], v: Levels) -> Vec<u32> {
        let w = |c: u32| v.w.get(c as usize);
        let level = |o: u32| if self.owner(o) == id { w(o) } else { h[o as usize] };
        HEAP.with_borrow_mut(|q| {
            q.clear();
            q.extend(new.iter().map(|&c| Reverse(at(w(c), c))));
            let mut moved = Vec::new();
            // from the lowest up: a cell no neighbour holds any more hangs (infinite), and those over it are asked
            while let Some(Reverse(x)) = q.pop() {
                let c = x as u32;
                let wc = w(c);
                if wc == f32::INFINITY || self.g.around(c).any(|o| level(o) + EPS <= wc) {
                    continue;
                }
                v.w.set(c as usize, f32::INFINITY);
                moved.push(c);
                q.extend(self.g.around(c).filter(|&o| self.owner(o) == id && w(o) < f32::INFINITY && w(o) >= wc + EPS).map(|o| Reverse(at(w(o), o))));
            }
            for &c in &moved {
                let low = self.g.around(c).fold(f32::INFINITY, |a, o| a.min(level(o)));
                if low < f32::INFINITY {
                    v.w.set(c as usize, h[c as usize].max(low + EPS));
                    q.push(Reverse(at(w(c), c)));
                }
            }
            self.spread(h, id, v, q);
            moved
        })
    }

    /// Lowers the cells of lake `id` to what the cells in `q` give them, from the lowest up.
    /// SAFETY: as `settle`.
    unsafe fn spread(&self, h: &[f32], id: u32, v: Levels, q: &mut BinaryHeap<Reverse<u64>>) {
        while let Some(Reverse(x)) = q.pop() {
            let c = x as u32;
            if at(v.w.get(c as usize), c) != x {
                continue; // (lowered since)
            }
            let up = v.w.get(c as usize) + EPS;
            for o in self.g.around(c) {
                if self.owner(o) == id {
                    let nw = h[o as usize].max(up);
                    if nw < v.w.get(o as usize) {
                        v.w.set(o as usize, nw);
                        q.push(Reverse(at(nw, o)));
                    }
                }
            }
        }
    }

    /// Lake `id`'s filled surface from the cells round it, lowest first (`land::flood_ref`'s way). A cell round it counts
    /// from its ground if it runs out elsewhere, or once it stands an epsilon over the water; the water that reaches one
    /// that does neither takes it in.
    /// SAFETY: as `settle`.
    unsafe fn solve(&self, h: &[f32], id: u32, lake: &mut Lake, v: Levels, ends: &mut Ends) {
        self.rise(h, id, lake, v, &mut ends.met);
        if !ends.met.is_empty() {
            return;
        }
        let floor = if lake.lowest == NONE { f32::INFINITY } else { h[lake.lowest as usize] };
        let w = |c: u32| v.w.get(c as usize);
        HEAP.with_borrow_mut(|q| {
            q.clear();
            lake.cells.iter().for_each(|&c| v.w.set(c as usize, f32::INFINITY));
            for &c in &lake.cells {
                for o in self.g.around(c) {
                    // (its water will ask the cells that stand higher)
                    if self.owner(o) == NONE && h[c as usize].max(h[o as usize] + EPS) < w(c) && self.runs_out(h, o, id, floor) {
                        v.w.set(c as usize, h[c as usize].max(h[o as usize] + EPS));
                    }
                }
                if w(c) < f32::INFINITY {
                    q.push(Reverse(at(w(c), c)));
                }
            }
            while let Some(Reverse(x)) = q.pop() {
                let c = x as u32;
                if at(w(c), c) != x {
                    continue; // (lowered since)
                }
                let up = w(c) + EPS;
                let lower = |o: u32, up: f32, q: &mut BinaryHeap<Reverse<u64>>| {
                    let nw = h[o as usize].max(up);
                    if nw < w(o) {
                        v.w.set(o as usize, nw);
                        q.push(Reverse(at(nw, o)));
                    }
                };
                for o in self.g.around(c) {
                    if self.owner(o) == id {
                        lower(o, up, q);
                        continue;
                    }
                    // (the lowest water beside it, c's or other: what it stands on, or is filled from)
                    let up = self.g.around(o).filter(|&n| self.owner(n) == id).fold(up, |a, n| a.min(w(n) + EPS));
                    if h[o as usize] >= up || self.runs_out(h, o, id, floor) {
                        for n in self.g.around(o) {
                            if self.owner(n) == id {
                                lower(n, h[o as usize] + EPS, q);
                            }
                        }
                    } else {
                        self.claim(h, o, id, lake, v, &mut ends.met);
                        if self.owner(o) != id {
                            continue;
                        }
                        v.w.set(o as usize, up);
                        q.push(Reverse(at(up, o)));
                    }
                }
            }
        })
    }

    /// The way down from cell `c` over ground in no lake comes under `floor`, to the coast or beside a lake other
    /// than `id`.
    fn runs_out(&self, h: &[f32], mut c: u32, id: u32, floor: f32) -> bool {
        loop {
            let mut low = (h[c as usize], NONE);
            for o in self.g.around(c) {
                let own = self.owner(o);
                if self.ocean[o as usize] || own != NONE && own != id {
                    return true;
                }
                if own == NONE && h[o as usize] + EPS <= h[c as usize] && h[o as usize] < low.0 {
                    low = (h[o as usize], o);
                }
            }
            match low {
                (_, NONE) => return false,
                (h, _) if h < floor => return true,
                (_, o) => c = o,
            }
        }
    }

    /// A solved lake's spill levels, each cell's from the lowest neighbour (settled before it: the one the flood fills it
    /// from); keeps the raised cells.
    /// SAFETY: as `settle`.
    unsafe fn rest(&self, h: &[f32], lake: &mut Lake, v: Levels) {
        let w = |c: u32| v.w.get(c as usize);
        lake.cells.sort_unstable_by_key(|&c| at(w(c), c));
        for &c in &lake.cells {
            let from = self.g.around(c).map(|o| at(if self.owner(o) == NONE { h[o as usize] } else { w(o) }, o)).min().unwrap() as u32;
            let low = if self.owner(from) == NONE { h[from as usize] } else { v.lvl.get(from as usize) };
            v.lvl.set(c as usize, h[c as usize].max(low));
        }
        lake.cells.retain(|&c| {
            let raised = w(c) > h[c as usize];
            if !raised {
                self.own[c as usize].store(NONE, Relaxed);
            }
            raised
        });
    }

    /// Each land cell's receiver: the steepest way down the filled surface, the lowest cell of equals (the slots of a
    /// cell inside its face go up by cell).
    fn receivers(&mut self) {
        let (g, m, w, ocean, len, rows) = (self.g, self.g.m, &self.w, &self.ocean, &self.len, self.rows);
        let one = |c: u32| {
            if ocean[c as usize] {
                return NO;
            }
            let mut best = (0.0f32, NONE, NO);
            for (k, o) in g.around(c).enumerate() {
                let s = (w[c as usize] - w[o as usize]) / g.dist(c, o);
                if s > best.0 || (s == best.0 && s > 0.0 && o < best.1) {
                    best = (s, o, k as u8);
                }
            }
            best.2
        };
        self.slot.par_chunks_mut(m).enumerate().with_min_len(rows).for_each(|(row, out)| {
            let (c0, j) = (row * m, row % m);
            let wide = j > 0 && j + 1 < m && pieces(c0 + 1, c0 + m - 1, |c, _| {
                let (sea, out) = (lanes(ocean, c), &mut out[c - c0..c - c0 + L]);
                if sea.iter().all(|&o| o) {
                    return out.fill(NO);
                }
                let (wc, mut best, mut slot) = (lanes(w, c), [0f32; L], [NO as u32; L]);
                for k in 0..8 {
                    let o = (c as i64 + step(m, k)) as usize;
                    let (wo, d) = (lanes(w, o), if k < 4 { lanes(&len[3 - k], o) } else { lanes(&len[k - 4], c) });
                    for l in 0..L {
                        let s = (wc[l] - wo[l]) / d[l];
                        let up = s > best[l];
                        best[l] = if up { s } else { best[l] };
                        slot[l] = if up { k as u32 } else { slot[l] };
                    }
                }
                for l in 0..L {
                    out[l] = if sea[l] { NO } else { slot[l] as u8 };
                }
            });
            if wide {
                out[0] = one(c0 as u32);
                out[m - 1] = one((c0 + m - 1) as u32);
            } else {
                out.iter_mut().enumerate().for_each(|(i, v)| *v = one((c0 + i) as u32));
            }
        });
    }

    /// Each cell's donors, from the receivers.
    fn donors(&mut self) {
        let (g, m, slot, rows) = (self.g, self.g.m, &self.slot, self.rows);
        let one = |c: u32| {
            g.around(c).enumerate().fold(0u8, |bits, (k, o)| {
                let s = slot[o as usize];
                bits | ((s != NO && g.nth(o, s as usize) == c) as u8) << k
            })
        };
        self.from.par_chunks_mut(m).enumerate().with_min_len(rows).for_each(|(row, out)| {
            let (c0, j) = (row * m, row % m);
            // (two cells from its face's border a cell's neighbours all have the slots of the inside)
            let wide = j > 1 && j + 2 < m && pieces(c0 + 2, c0 + m - 2, |c, _| {
                let mut bits = [0u8; L];
                for k in 0..8 {
                    let s = lanes(slot, (c as i64 + step(m, k)) as usize);
                    for l in 0..L {
                        bits[l] |= ((s[l] == 7 - k as u8) as u8) << k;
                    }
                }
                out[c - c0..c - c0 + L].copy_from_slice(&bits);
            });
            let edges = if wide { (0..2).chain(m - 2..m) } else { (0..m).chain(0..0) };
            edges.for_each(|i| out[i] = one((c0 + i) as u32));
        });
    }

    /// The uplift against the stream power, solved from the sea up each basin, and the sea floor's rise.
    fn cut(&mut self, h: &mut [f32], sea: f32) {
        let n = h.len();
        let mouths = |b: usize| (b << 14..((b + 1) << 14).min(n)).filter(|&c| self.from[c] != 0 && self.ocean[c]).map(|c| c as u32);
        let mouths: Vec<u32> = (0..n.div_ceil(1 << 14)).into_par_iter().flat_map_iter(mouths).collect();
        let hs = Shared(h.as_mut_ptr());
        // SAFETY: a basin's cells are reached from its mouth alone, each once
        mouths.par_iter().with_min_len(4).for_each(|&c| WALK.with_borrow_mut(|walk| unsafe { self.basins(c, sea, hs, walk) }));
        // the sea floor rises with the arcs and sinks into the trenches, within bounds
        h.par_chunks_mut(1 << 14).enumerate().for_each(|(b, h)| {
            let at = b << 14;
            let (u, ocean) = (&self.u[at..at + h.len()], &self.ocean[at..at + h.len()]);
            for i in 0..h.len() {
                h[i] = if ocean[i] { (h[i] + self.dt * u[i] * 0.5).max(-120.0) } else { h[i] };
            }
        });
    }

    /// The basins that drain into the sea at cell `mouth`: the cells up their donors; the areas gathered from the last
    /// one back (a cell's donors from the highest by (w, cell) down, as the reference adds them: float sums depend on
    /// the order); then the heights from the sea up.
    /// SAFETY: no other thread touches these basins' heights.
    unsafe fn basins(&self, mouth: u32, sea: f32, h: Shared<f32>, walk: &mut Walk) {
        let g = self.g;
        let Walk { stack, cells } = walk;
        cells.clear();
        let push = |c: u32, to: u32, stack: &mut Vec<(u32, u32, f32)>| {
            let (mut bits, had, inner) = (self.from[c as usize], stack.len(), g.inner(c));
            while bits != 0 {
                let k = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let o = g.nth(c, k);
                let dist = match k {
                    _ if !inner => g.dist(o, c),
                    0..4 => self.len[3 - k][o as usize],
                    _ => self.len[k - 4][c as usize],
                };
                stack.push((o, to, dist));
            }
            if stack.len() > had + 1 {
                stack[had..].sort_unstable_by_key(|&(o, ..)| Reverse(at(self.w[o as usize], o)));
            }
        };
        push(mouth, NONE, stack);
        while let Some((c, to, dist)) = stack.pop() {
            let hc = h.get(c as usize);
            let lvl = if self.w[c as usize] > hc { self.lvl[c as usize] } else { hc };
            push(c, cells.len() as u32, stack);
            cells.push(Walked { c, to, dist, area: g.area(c), lvl, h: hc });
        }
        for i in (0..cells.len()).rev() {
            let Walked { to, area, .. } = cells[i];
            if to != NONE {
                cells[to as usize].area += area;
            }
        }
        for i in 0..cells.len() {
            let Walked { c, to, dist, area, lvl, h: hc } = cells[i];
            let u = self.u[c as usize];
            let new = if lvl - hc > LAKE {
                // a lake floor: it fills, nothing cuts it
                hc + self.dt * u.max(0.0)
            } else {
                let base = if to == NONE {
                    sea
                } else {
                    let r = &cells[to as usize];
                    if r.lvl - r.h > LAKE { r.lvl } else { r.h }
                };
                let f = self.k * area.powf(self.m_exp) / dist;
                ((hc + self.dt * u) + f * base) / (1.0 + f)
            };
            cells[i].h = new;
            h.set(c as usize, new);
        }
    }

    /// Hillslope diffusion on land; the sea's neighbours count at the waterline, so coasts stay.
    fn smooth(&mut self, h: &mut [f32], sea: f32) {
        let (g, m, ocean, len, ease, rows) = (self.g, self.g.m, &self.ocean, &self.len, &self.ease, self.rows);
        self.w.par_chunks_mut(rows * m).enumerate().for_each(|(b, z)| {
            let at = b * rows * m;
            let (h, ocean) = (&h[at..at + z.len()], &ocean[at..at + z.len()]);
            for i in 0..z.len() {
                z[i] = if ocean[i] { sea.max(h[i]) } else { h[i] };
            }
        });
        let z = &self.w;
        let one = |c: u32, v: &mut f32| {
            if !ocean[c as usize] {
                let s = g.around(c).fold(0.0, |s, o| s + (z[o as usize] - z[c as usize]) / g.dist(c, o).powi(2));
                *v = z[c as usize] + ease[c as usize] * s;
            }
        };
        h.par_chunks_mut(m).enumerate().with_min_len(rows).for_each(|(row, out)| {
            let (c0, j) = (row * m, row % m);
            let wide = j > 0 && j + 1 < m && pieces(c0 + 1, c0 + m - 1, |c, _| {
                let sea = lanes(ocean, c);
                if sea.iter().all(|&o| o) {
                    return;
                }
                let (zc, e, mut s) = (lanes(z, c), lanes(ease, c), [0f32; L]);
                for k in 0..8 {
                    let o = (c as i64 + step(m, k)) as usize;
                    let (zo, d) = (lanes(z, o), if k < 4 { lanes(&len[3 - k], o) } else { lanes(&len[k - 4], c) });
                    for l in 0..L {
                        s[l] += (zo[l] - zc[l]) / (d[l] * d[l]);
                    }
                }
                let out = &mut out[c - c0..c - c0 + L];
                for l in 0..L {
                    out[l] = if sea[l] { out[l] } else { zc[l] + e[l] * s[l] };
                }
            });
            if wide {
                one(c0 as u32, &mut out[0]);
                one((c0 + m - 1) as u32, &mut out[m - 1]);
            } else {
                out.iter_mut().enumerate().for_each(|(i, v)| one((c0 + i) as u32, v));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::land::{at, crust, erode_step, noise};
    use super::*;

    /// `steps` steps on `h` both ways, every height and the sea's cells the same bits after each one, on the pool and on
    /// one thread; the most cells raised at once.
    fn hold(name: &str, g: &Grid, h: &[f32], u: &[f32], p: &Params, skip: &[bool], steps: usize) -> usize {
        let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
        let (mut slow, mut fast, mut lone) = (h.to_vec(), h.to_vec(), h.to_vec());
        let (mut f, mut l) = (Steps::new(g, u, p, p.coarse_dt, skip), Steps::new(g, u, p, p.coarse_dt, skip));
        let same = |a: &[f32], b: &[f32]| a.iter().zip(b).position(|(a, b)| a.to_bits() != b.to_bits());
        let mut most = 0;
        for k in 0..steps {
            let ocean = erode_step(g, &mut slow, u, p, p.coarse_dt, skip);
            assert!(f.step(&mut fast) && one.install(|| l.step(&mut lone)), "{name}: step {k} left to the slow way");
            assert_eq!(same(&fast, &slow), None, "{name}: step {k}, the first cell that differs");
            assert_eq!(same(&lone, &slow), None, "{name}: step {k} on one thread");
            assert!(f.ocean == ocean, "{name}: step {k}, the sea");
            most = most.max(f.lakes.iter().map(|l| l.cells.len()).sum());
        }
        most
    }

    /// The fast steps are the reference's to the bit: on the crust as the plates leave it, with its islands left out of
    /// the sea's count, on noise (lakes in lakes, all over), on terraces (ties and flats), with little sea and nearly
    /// all sea, on grids too narrow for a piece of cells, and on one thread.
    #[test]
    fn the_fast_steps_are_the_slow_ones() {
        let p = Params { volcanoes: false, ..Params::default() };
        let c = crust(1536, 7, &p);
        let isle: Vec<bool> = (0..c.gc.n()).map(|c| c % 11 == 0).collect();
        assert!(hold("crust", &c.gc, &c.tc.h0, &c.tc.uplift, &p, &c.tc.isle, 30) > 100);
        hold("crust, cells left out", &c.gc, &c.tc.h0, &c.tc.uplift, &p, &isle, 10);
        let mut raised = 0;
        for (m, share) in [(12, 0.5), (17, 0.3), (37, 0.55), (64, 0.02), (64, 0.5), (50, 0.97)] {
            let g = Grid::new(m, 40.0 * m as f64);
            let (broad, rough) = (noise(3, 2), noise(5, 3));
            let rise = |c: u32| 0.5 + 0.5 * at(&broad, g.d(c), 2.0);
            let u: Vec<f32> = (0..g.n() as u32).map(rise).collect();
            let wild: Vec<f32> = (0..g.n() as u32).map(|c| 200.0 * at(&broad, g.d(c), 3.0) + 150.0 * at(&rough, g.d(c), 60.0)).collect();
            let flat: Vec<f32> = wild.iter().map(|v| (v / 25.0).round() * 25.0).collect();
            let p = Params { ocean_share: share, ..p.clone() };
            raised += hold(&format!("noise, m {m} sea {share}"), &g, &wild, &u, &p, &[], 12);
            hold(&format!("terraces, m {m} sea {share}"), &g, &flat, &u, &p, &[], 12);
        }
        assert!(raised > 500, "few lakes to test: {raised} cells");
        // (more left out than the sea's share: its level is minus infinity)
        let g = Grid::new(5, 200.0);
        let (h, u) = ((0..g.n()).map(|c| (c * 37 % 100) as f32).collect::<Vec<f32>>(), vec![0.5; g.n()]);
        let most: Vec<bool> = (0..g.n()).map(|c| c % 5 != 0).collect();
        hold("most left out", &g, &h, &u, &Params { ocean_share: 0.5, ..p }, &most, 6);
    }

    /// Heights an epsilon may not move, or that are no numbers, are left as they are for the slow step.
    #[test]
    fn a_height_out_of_range_is_left_to_the_slow_step() {
        let g = Grid::new(24, 1000.0);
        let u = vec![0.1; g.n()];
        let p = Params::default();
        for bad in [1500.0, f32::NAN, f32::INFINITY] {
            let mut h: Vec<f32> = (0..g.n()).map(|c| (c % 100) as f32).collect();
            h[77] = bad;
            let before = h.clone();
            assert!(!Steps::new(&g, &u, &p, 1.0, &[]).step(&mut h));
            assert!(h.iter().zip(&before).all(|(a, b)| a.to_bits() == b.to_bits()));
        }
    }
}
