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
    /// columns and dry shore, awake where a river pours in, so the baked flow is poured in (`Liquids::poured`); the
    /// lake rises over its sill and the overflow falls. Held after (`Liquids::falls`). shortcut: once stored it stays
    /// stored after the players leave; give it back to generation when stage 3's hand-over can take a running river.
    pub fn store_falls(&mut self, at: &[DVec3]) {
        let b = self.bodies[0].clone();
        let Some(map) = b.map().cloned() else { return };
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

    /// After a load: every stored lake that spills over a drop is held again (`Liquids::falls` is not
    /// saved), whether or not a player is near.
    pub fn restore_falls(&mut self) {
        let b = self.bodies[0].clone();
        let Some(map) = b.map().cloned() else { return };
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

    /// Starts storing lake `acct` if it spills over a drop (`store_falls`): `work_falls` does a few columns a tick, so
    /// the tick never stalls on a big lake; held (`Liquids::falls`) from the start.
    fn store_fall(&mut self, map: &Map, acct: u32, c: Col) {
        if !falls_over(map, acct) {
            self.water.falls.insert(acct, false);
            return;
        }
        self.water.falls.insert(acct, true);
        let top = self.ground().generated(c).1;
        let seen = std::iter::once((c, ())).collect();
        self.fall_jobs.push(FallJob { acct, top, cols: vec![c], seen, bfs: 0, mat: 0, wake: Vec::new() });
    }

    /// Works the fall jobs (`store_fall`) for `budget` steps, a step a lake column found or stored (about 30 us of
    /// the play build); whether any is left. By count, not time, so a replay steps the same.
    pub fn work_falls(&mut self, mut budget: usize) -> bool {
        while budget > 0 && !self.fall_jobs.is_empty() {
            let Some(map) = self.bodies[0].map().cloned() else { return true };
            let mut j = self.fall_jobs.remove(0);
            let World { bodies, edits, water, time, .. } = self;
            let g = Solid::at(bodies, edits, *time);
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
            // upstream pours its flow in (one passing by on higher ground does not feed it)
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

/// A river's fall, as the client draws and sounds it.
pub struct FallSite {
    /// its lip at the river's middle, from the body's centre, and how high it is, m
    pub at: DVec3,
    pub high: f64,
    /// the water tiles its lip lies in
    pub tiles: Vec<Col>,
}

impl Body {
    /// Every fall of this body's rivers that carries water (`bake::rivers`), as body `body`.
    pub fn fall_sites(&self, body: u16) -> Vec<FallSite> {
        let Some(map) = self.map() else { return Vec::new() };
        let mut out = Vec::new();
        for g in map.lines.segs.iter().filter(|g| g.falls() > 0.5 && g.fill[0] > 0.0) {
            let along = (g.b - g.a).normalize();
            let lip = g.a + (g.b - g.a) * g.lip as f64;
            let across = along.cross(lip.normalize());
            let hw = g.hw[0].max(g.hw[1]) as f64 + 1.0;
            let mut tiles: Vec<Col> = Vec::new();
            for (a, c) in [-2.0, -1.0, 0.0, 1.0, 2.0].into_iter().flat_map(|a| (0..=(2.0 * hw) as i32 + 1).map(move |c| (a, c as f64 - hw))) {
                let (f, x, y) = self.locate((lip + along * a + across * c.min(hw)).normalize());
                tiles.push(Col::new(body, f as u8, (x as i32).clamp(0, self.n - 1), (y as i32).clamp(0, self.n - 1)).tile());
            }
            tiles.sort_unstable();
            tiles.dedup();
            let d = lip.normalize();
            // (a crater or a melt took its river: none falls)
            let (f, x, y) = self.locate((lip - along).normalize());
            if self.scar_epoch() != 0 && !self.water_at(f as u8, x as i32, y as i32).is_some_and(|w| w.0 > self.first_air(self.col_height(f as u8, x as i32, y as i32)) as f64) {
                continue;
            }
            out.push(FallSite { at: d * (self.radius - SEA_DEPTH + g.wl[0] as f64), high: g.falls() as f64, tiles });
        }
        out
    }
}

/// A lake being stored (`World::store_fall`): its columns found by their neighbours (`bfs` of them looked round),
/// then stored (`mat` of them), then its rivers woken.
pub(crate) struct FallJob {
    acct: u32,
    top: i64,
    cols: Vec<Col>,
    seen: FxMap<Col, ()>,
    bfs: usize,
    mat: usize,
    wake: Vec<Col>,
}

/// Whether lake `acct` of `map` spills over a drop: its outlet river starts `FALL_M` or more under its level.
pub fn falls_over(map: &Map, acct: u32) -> bool {
    let l = &map.lines;
    let Some(level) = acct.checked_sub(l.lake_reach).and_then(|k| l.lake_level.get(k as usize)) else { return false };
    let Some(&k) = l.reaches.get(acct as usize).and_then(|r| l.reaches.get(r.down as usize)).and_then(|d| d.segs.first()) else { return false };
    (*level - l.segs[k as usize].wl[0]) as f64 >= FALL_M
}
