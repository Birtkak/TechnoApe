//! World: lakes that spill over a drop, stored near players so their outflow falls (ADR 0236 stage 1).
use super::*;
use crate::liquid::Ground;

/// A lake whose outlet river starts this many metres or more under the lake's level spills over a drop: its sill
/// (`Body::sill`) is the lip of a fall, which generation cannot draw, so the lake is stored near a player.
pub const FALL_M: f64 = 2.0;
/// How far round a player lakes are looked for, columns, and the step between the columns looked at.
const FALL_REACH: i32 = 128;
const FALL_STEP: usize = 8;
/// The most columns a fall lake may have to be stored. shortcut: a bigger one stays generated (its fall unseen);
/// store its part near the sill when lakes that large spill over drops.
const FALL_COLS: usize = 60_000;
/// The steps of storing fall lakes (`World::work_falls`) the server does a tick: a step a lake column found or
/// stored, about 30 us of the play build, so some 12 ms of a 50 ms tick; lake 816 (45,000 columns) takes 11 s.
pub const FALL_WORK: usize = 400;

impl World {
    /// Stores every lake within `FALL_REACH` of a point of `at` that spills over a drop (`FALL_M`), whole, once: its
    /// columns and their dry shore, the sill among them, awake where a river pours in, so the river's baked flow is
    /// poured in (`Liquids::poured`), the lake rises over its sill and the overflow falls. Held stored after
    /// (`Liquids::falls`). shortcut: a fall lake once stored stays stored, its fall running, after the players leave;
    /// give it back to generation when the hand-over of stage 3 can take a running river.
    pub fn store_falls(&mut self, at: &[DVec3]) {
        let b = self.bodies[0].clone();
        let Some(map) = b.map().cloned() else { return };
        if b.gen < LAKE_SILLS {
            return;
        }
        let mut found: Vec<(u32, Col)> = Vec::new();
        for &p in at {
            let (bi, face, gp) = self.grid_at(p);
            if bi != 0 {
                continue;
            }
            let (i0, j0) = (gp.x.floor() as i32, gp.y.floor() as i32);
            for di in (-FALL_REACH..=FALL_REACH).step_by(FALL_STEP) {
                for dj in (-FALL_REACH..=FALL_REACH).step_by(FALL_STEP) {
                    let (f, i, j) = fold(face, i0 + di, j0 + dj, b.n);
                    let Some((top, acct, _)) = b.water_at(f as u8, i, j) else { continue };
                    if self.water.falls.contains_key(&acct) || found.iter().any(|x| x.0 == acct) || !map.lines.reaches.get(acct as usize).is_some_and(|r| r.lake) {
                        continue;
                    }
                    if top > b.first_air(b.col_height(f as u8, i, j)) as f64 {
                        found.push((acct, Col::new(0, f as u8, i, j)));
                    }
                }
            }
        }
        for (acct, c) in found {
            self.store_fall(&map, acct, c);
        }
    }

    /// After a load: every stored lake that spills over a drop is held and fed again (`Liquids::falls` and `pours` are
    /// not saved), its head as saved, whether or not a player is near.
    pub fn restore_falls(&mut self) {
        let b = self.bodies[0].clone();
        let Some(map) = b.map().cloned() else { return };
        if b.gen < LAKE_SILLS {
            return;
        }
        let mut found: Vec<(u32, Col)> = Vec::new();
        {
            let g = self.ground();
            for (c, _) in self.water.all() {
                let acct = g.reach(c);
                if c.body() == 0 && !found.iter().any(|x| x.0 == acct) && map.lines.reaches.get(acct as usize).is_some_and(|r| r.lake) && falls_over(&map, acct) && g.generated(c).0 < g.generated(c).1 {
                    found.push((acct, c));
                }
            }
        }
        for (acct, c) in found {
            self.store_fall(&map, acct, c);
        }
    }

    /// Starts storing lake `acct`, of which column c holds water, if it spills over a drop (`store_falls`): a job
    /// `work_falls` does a few columns a tick, so the tick never stalls on a big lake. It is held (`Liquids::falls`)
    /// from the start, so nothing gives its stored columns back while the job runs.
    fn store_fall(&mut self, map: &Map, acct: u32, c: Col) {
        if !falls_over(map, acct) {
            self.water.falls.insert(acct, false);
            return;
        }
        self.water.falls.insert(acct, true);
        let (lo, top) = self.ground().generated(c);
        // (a lake that holds more than generation's water stands over its sills already: a save's, its head kept,
        // only its pours set again; one saved before its job ended holds no more, and is lifted)
        let fresh = self.water.column(c).map_or(true, |ns| ns.map(|n| n.water).sum::<i64>() <= top - lo);
        let seen = std::iter::once((c, ())).collect();
        self.fall_jobs.push(FallJob { acct, c, top, fresh, cols: vec![c], seen, bfs: 0, mat: 0, fed: Vec::new(), wake: Vec::new(), shore: Vec::new(), width: 0 });
    }

    /// Works the fall jobs (`store_fall`) for `budget` steps, a step a lake column found or stored (about 30 us of
    /// the play build); whether any is left. By count, not time, so a replay steps the same.
    pub fn work_falls(&mut self, mut budget: usize) -> bool {
        while budget > 0 && !self.fall_jobs.is_empty() {
            let Some(map) = self.bodies[0].map().cloned() else { return true };
            let mut j = self.fall_jobs.remove(0);
            let World { bodies, edits, water, sky, time, .. } = self;
            let g = Solid::at(bodies, edits, sky, *time);
            // its columns, by their four neighbours (generation's water of its account)
            let wet = |c: Col| {
                let (lo, hi) = g.generated(c);
                lo < hi && g.reach(c) == j.acct
            };
            while budget > 0 && j.bfs < j.cols.len() {
                for d in g.neighbours(j.cols[j.bfs]).into_iter().flatten() {
                    if !j.seen.contains_key(&d) && wet(d) {
                        j.seen.insert(d, ());
                        j.cols.push(d);
                    }
                }
                j.bfs += 1;
                budget -= 1;
            }
            if j.cols.len() > FALL_COLS {
                // shortcut: a bigger one stays generated (its fall unseen); store its part near the sill when lakes
                // that large spill over drops
                water.falls.insert(j.acct, false);
                continue;
            }
            // stored, with its dry shore; a river over the lake's level that runs into it is woken, so its open end
            // upstream pours its flow in (one passing by on higher ground does not feed it); and the sills' width
            let surface = |d: Col| g.gaps(d).last().map_or(i64::MAX, |&(f, _)| (f as i64 * U).max(g.generated(d).1));
            while budget > 0 && j.bfs == j.cols.len() && j.mat < j.cols.len() {
                let c = j.cols[j.mat];
                water.materialize(&g, c);
                for d in g.neighbours(c).into_iter().flatten() {
                    water.materialize(&g, d);
                    if j.seen.contains_key(&d) {
                        continue;
                    }
                    let (lo, hi) = g.generated(d);
                    let r = g.reach(d);
                    if lo < hi && hi > j.top && r != j.acct && map.lines.reaches.get(r as usize).is_some_and(|x| x.down == j.acct) {
                        j.wake.push(d);
                        if !j.fed.contains(&r) {
                            j.fed.push(r);
                        }
                    }
                    j.shore.push(c);
                    if surface(d) == j.top && g.neighbours(d).into_iter().flatten().any(|x| !j.seen.contains_key(&x) && surface(x) < j.top) {
                        j.width += 1;
                    }
                }
                j.mat += 1;
                budget -= 1;
            }
            if j.mat < j.cols.len() {
                self.fall_jobs.insert(0, j);
                return true;
            }
            // (its rivers woken only now, the lake whole: none pours into part of it while the job runs)
            j.wake.iter().for_each(|&d| water.wake_col(d));
            // the rest of its through-flow (its outlet's baked flow) where its other inflows end, by their flow
            let l = &map.lines;
            let flow = |r: u32, end: bool| l.reaches.get(r as usize).and_then(|r| if end { r.segs.last() } else { r.segs.first() }).map_or(0.0, |&k| l.segs[k as usize].q[end as usize] as f64);
            let base = crate::weather::BASE * U as f64;
            let out = flow(l.reaches[j.acct as usize].down, false) * base - j.fed.iter().map(|&r| flow(r, true) * base).sum::<f64>();
            let ins: Vec<(Col, f64)> = (0..l.reaches.len() as u32).filter(|&r| l.reaches[r as usize].down == j.acct && !j.fed.contains(&r)).filter_map(|r| {
                let k = *l.reaches[r as usize].segs.last()?;
                let (f, i, jj) = bodies[0].locate(l.segs[k as usize].b.normalize());
                let near = j.cols.iter().filter(|d| d.face() as usize == f).min_by_key(|d| (d.i() - i as i32).pow(2) + (d.j() - jj as i32).pow(2)).copied().unwrap_or(j.c);
                Some((near, flow(r, true)))
            }).collect();
            let sum: f64 = ins.iter().map(|x| x.1).sum();
            // generation shows the lake at rest, level with its sills; fed, it stands over them by the head that
            // passes its through-flow (a broad-crested weir: 1.5 times the critical depth of the flow a metre of
            // the sills' width), so it is lifted to it, counted as poured (the water a running lake holds over its
            // lip), and its shore is woken: the fall runs from the first step instead of after the lake has filled
            let q = out.max(0.0) / U as f64 / j.width.max(1) as f64;
            let head = ((1.5 * (q * q / g.g(0)).cbrt()) * U as f64).round() as i64;
            // (in the water cycle the coarse land feeds it, `Liquids::inlets`: nothing is lifted or poured from nowhere)
            let cycle = self.bodies[0].gen >= crate::world::WATER_CYCLE;
            if j.fresh && j.width > 0 && head > 0 && !cycle {
                for &d in &j.cols {
                    if let Some(a) = water.column_open(d) {
                        water.lift(a, head);
                    }
                }
                j.shore.iter().for_each(|&d| water.wake_col(d));
            }
            if out > 0.0 && !cycle {
                if sum > 0.0 {
                    water.pours.extend(ins.iter().map(|&(d, q)| (d, (out * q / sum).round() as i64)));
                } else {
                    water.pours.push((j.c, out.round() as i64));
                }
            }
        }
        !self.fall_jobs.is_empty()
    }

    /// The columns the lake over column c holds (generation's water of c's account), by their four neighbours; None
    /// past `cap`.
    pub fn lake_cols(&self, c: Col, cap: usize) -> Option<Vec<Col>> {
        let g = self.ground();
        let acct = g.reach(c);
        let wet = |c: Col| {
            let (lo, hi) = g.generated(c);
            lo < hi && g.reach(c) == acct
        };
        let mut seen: FxMap<Col, ()> = FxMap::default();
        let mut out = vec![c];
        seen.insert(c, ());
        let mut k = 0;
        while k < out.len() {
            for d in g.neighbours(out[k]).into_iter().flatten() {
                if !seen.contains_key(&d) && wet(d) {
                    seen.insert(d, ());
                    out.push(d);
                    if out.len() > cap {
                        return None;
                    }
                }
            }
            k += 1;
        }
        Some(out)
    }
}

/// A lake being stored (`World::store_fall`): its columns found by their neighbours (`bfs` of them looked round),
/// then stored (`mat` of them), then fed and lifted.
pub(crate) struct FallJob {
    acct: u32,
    c: Col,
    top: i64,
    fresh: bool,
    cols: Vec<Col>,
    seen: FxMap<Col, ()>,
    bfs: usize,
    mat: usize,
    fed: Vec<u32>,
    wake: Vec<Col>,
    shore: Vec<Col>,
    width: usize,
}

/// Whether lake `acct` of `map` spills over a drop: its outlet river starts `FALL_M` or more under its level.
pub fn falls_over(map: &Map, acct: u32) -> bool {
    let l = &map.lines;
    let Some(level) = acct.checked_sub(l.lake_reach).and_then(|k| l.lake_level.get(k as usize)) else { return false };
    let Some(&k) = l.reaches.get(acct as usize).and_then(|r| l.reaches.get(r.down as usize)).and_then(|d| d.segs.first()) else { return false };
    (*level - l.segs[k as usize].wl[0]) as f64 >= FALL_M
}
