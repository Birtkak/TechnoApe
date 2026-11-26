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

    /// Stores lake `acct`, of which column c holds water, if it spills over a drop (`store_falls`).
    fn store_fall(&mut self, map: &Map, acct: u32, c: Col) {
        {
            let cols = if falls_over(map, acct) { self.lake_cols(c, FALL_COLS) } else { None };
            let Some(cols) = cols else {
                self.water.falls.insert(acct, false);
                return;
            };
            let World { bodies, edits, water, sky, time, .. } = self;
            let g = Solid::at(bodies, edits, sky, *time);
            let top = g.generated(c).1;
            // (stored already: a save's, its head kept; only its pours are set again)
            let fresh = water.column_open(c).is_none();
            let mut fed: Vec<u32> = Vec::new();
            for &c in &cols {
                water.materialize(&g, c);
                for d in g.neighbours(c).into_iter().flatten() {
                    water.materialize(&g, d);
                    // a river over the lake's level: its open end upstream pours its flow in from the next step
                    let (lo, hi) = g.generated(d);
                    let r = g.reach(d);
                    // (a river that runs into it: one passing by on higher ground does not feed it)
                    if lo < hi && hi > top && r != acct && map.lines.reaches.get(r as usize).is_some_and(|x| x.down == acct) {
                        water.wake_col(d);
                        if !fed.contains(&r) {
                            fed.push(r);
                        }
                    }
                }
            }
            // the rest of its through-flow (its outlet's baked flow) where its other inflows end, by their flow
            let l = &map.lines;
            let flow = |r: u32, end: bool| l.reaches.get(r as usize).and_then(|r| if end { r.segs.last() } else { r.segs.first() }).map_or(0.0, |&k| l.segs[k as usize].q[end as usize] as f64);
            let base = crate::weather::BASE * U as f64;
            let out = flow(l.reaches[acct as usize].down, false) * base - fed.iter().map(|&r| flow(r, true) * base).sum::<f64>();
            let ins: Vec<(Col, f64)> = (0..l.reaches.len() as u32).filter(|&r| l.reaches[r as usize].down == acct && !fed.contains(&r)).filter_map(|r| {
                let k = *l.reaches[r as usize].segs.last()?;
                let (f, i, j) = bodies[0].locate(l.segs[k as usize].b.normalize());
                let near = cols.iter().filter(|d| d.face() as usize == f).min_by_key(|d| (d.i() - i as i32).pow(2) + (d.j() - j as i32).pow(2)).copied().unwrap_or(c);
                Some((near, flow(r, true)))
            }).collect();
            let sum: f64 = ins.iter().map(|x| x.1).sum();
            // generation shows the lake at rest, level with its sills; fed, it stands over them by the head that
            // passes its through-flow (a broad-crested weir: 1.5 times the critical depth of the flow a metre of
            // the sills' width), so it is lifted to it, counted as poured (the water a running lake holds over its
            // lip), and its shore is woken: the fall runs from the first step instead of after the lake has filled
            let lake: FxMap<Col, ()> = cols.iter().map(|&d| (d, ())).collect();
            let surface = |d: Col| g.gaps(d).last().map_or(i64::MAX, |&(f, _)| (f as i64 * U).max(g.generated(d).1));
            let mut shore: Vec<Col> = Vec::new();
            let mut width = 0;
            for &d in &cols {
                for e in g.neighbours(d).into_iter().flatten().filter(|e| !lake.contains_key(e)) {
                    shore.push(d);
                    if surface(e) == top && g.neighbours(e).into_iter().flatten().any(|x| !lake.contains_key(&x) && surface(x) < top) {
                        width += 1;
                    }
                }
            }
            let q = out.max(0.0) / U as f64 / width.max(1) as f64;
            let head = ((1.5 * (q * q / g.g(0)).cbrt()) * U as f64).round() as i64;
            // (in the water cycle the coarse land feeds it, `Liquids::inlets`: nothing is lifted or poured from nowhere)
            let cycle = self.bodies[0].gen >= crate::world::WATER_CYCLE;
            if fresh && width > 0 && head > 0 && !cycle {
                for &d in &cols {
                    if let Some(a) = water.column_open(d) {
                        water.lift(a, head);
                    }
                }
                shore.iter().for_each(|&d| water.wake_col(d));
            }
            if out > 0.0 && !cycle {
                if sum > 0.0 {
                    water.pours.extend(ins.iter().map(|&(d, q)| (d, (out * q / sum).round() as i64)));
                } else {
                    water.pours.push((c, out.round() as i64));
                }
            }
            water.falls.insert(acct, true);
        }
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

/// Whether lake `acct` of `map` spills over a drop: its outlet river starts `FALL_M` or more under its level.
pub fn falls_over(map: &Map, acct: u32) -> bool {
    let l = &map.lines;
    let Some(level) = acct.checked_sub(l.lake_reach).and_then(|k| l.lake_level.get(k as usize)) else { return false };
    let Some(&k) = l.reaches.get(acct as usize).and_then(|r| l.reaches.get(r.down as usize)).and_then(|d| d.segs.first()) else { return false };
    (*level - l.segs[k as usize].wl[0]) as f64 >= FALL_M
}
