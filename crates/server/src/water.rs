//! Server: the item ledger, the water and sky sent to players, the bucket and shape checks.
use engine::notice::{Notice, Tone};
use super::*;

/// The units of water a stack holds: a bucket's of water (`Items::held_fluid`), else none.
pub(super) fn water_in(st: &Stack) -> i64 {
    ITEMS.held_fluid(*st).filter(|h| h.0 == engine::fluids::WATER).map_or(0, |h| h.1)
}

/// The empty bucket a bucket stack is ([draft]): a bucket kind's own item, or a full row's empty one.
fn empty_of(d: &engine::items::Def) -> Option<u16> {
    if d.melts.is_some() { Some(d.id) } else { d.full.as_ref().map(|f| f.1) }
}

/// Tile t's coarse copy (`ToClient::FarWater`, ADR 0250): each cell of FAR_CELL x FAR_CELL columns of which a quarter
/// or more hold stored fluid over what generation shows there (dry land, or a stored sea a quarter layer over its
/// level), the cell, the mean surface of those (layers, their gap open to the sky's: water in a cave under it is not
/// seen from afar) and the fluid of the last.
/// shortcut: a stored sea drained under its level is not in it, so far away it still shows full; a cell's mark of
/// lower water when a drained sea is seen from afar
fn far_cells(world: &World, g: &impl engine::liquid::Ground, t: Col) -> Vec<(u8, f32, u8)> {
    let (k, row) = (engine::net::FAR_CELL, TILE / engine::net::FAR_CELL);
    let mut out = Vec::new();
    for cell in 0..row * row {
        let (i0, j0) = (t.i() * TILE + cell % row * k, t.j() * TILE + cell / row * k);
        let (mut sum, mut n, mut kind) = (0.0, 0, 0);
        for m in 0..k * k {
            let c = Col::new(t.body(), t.face(), i0 + m % k, j0 + m / k);
            let Some(top) = world.water.column(c).and_then(|ns| ns.filter(|n| n.water > 0 && n.ceil == engine::liquid::OPEN).last()) else { continue };
            let s = top.surface() as f64 / U as f64;
            let (lo, hi) = g.generated(c);
            if lo < hi && s < hi as f64 / U as f64 + 0.25 {
                continue;
            }
            (sum, n, kind) = (sum + s, n + 1, top.kind);
        }
        if n * 4 >= k * k {
            out.push((cell as u8, (sum / n as f64) as f32, kind));
        }
    }
    out
}

impl Server {
    /// Every stack there is: every player's (online or not), every pile's and chest's, what lies loose, on belts and under way.
    pub(super) fn stacks_held(&self) -> impl Iterator<Item = Stack> + '_ {
        let slots = self.clients.iter().map(|c| &c.slots).chain(self.absent.values().map(|p| &p.slots)).chain(self.piles.values().map(|p| &p.slots)).chain(self.furnaces.values().map(|f| &f.slots)).chain(self.chests.values()).chain(self.ships.iter().flat_map(|s| s.cargo())).chain(self.yard_cargo());
        // and every loose stack (ADR 0341) and what lies on the belts
        let loose = self.world.rigid.list.iter().filter_map(|b| b.loose.map(|l| l.stack)).chain(self.world.belts.stacks()).chain(self.bots.stacks());
        // (and what the space elevators' pods bring)
        let loose = loose.chain(self.lifters.pods.iter().flat_map(|p| p.2.iter().copied()));
        slots.flatten().flatten().copied().chain(loose)
    }

    /// Of each item, how many every player (online or not) and every pile holds.
    pub(super) fn held_now(&self) -> BTreeMap<u16, i64> {
        let mut h: BTreeMap<u16, i64> = BTreeMap::new();
        // (a sign's text is kept as stacks and is no thing: `signs`)
        for st in self.stacks_held().filter(|st| !engine::signs::is_text(st)) {
            *h.entry(st.item).or_default() += st.n as i64;
        }
        h
    }

    /// The units of `fluid` every full bucket holds (its payload), wherever it lies (ADR 0217).
    pub(super) fn in_buckets(&self, fluid: &str) -> i64 {
        let slots = self.clients.iter().map(|c| &c.slots).chain(self.absent.values().map(|p| &p.slots)).chain(self.piles.values().map(|p| &p.slots)).chain(self.furnaces.values().map(|f| &f.slots)).chain(self.chests.values()).chain(self.ships.iter().flat_map(|s| s.cargo())).chain(self.yard_cargo());
        let loose = self.world.rigid.list.iter().filter_map(|b| b.loose.map(|l| l.stack)).chain(self.world.belts.stacks()).chain(self.bots.stacks());
        let kind = engine::fluids::FLUIDS.now().kind(fluid);
        slots.flatten().flatten().copied().chain(loose).filter(|st| !engine::signs::is_text(st)).filter_map(|st| ITEMS.held_fluid(st)).filter(|h| Some(h.0) == kind).map(|h| h.1).sum()
    }

    /// The items' conservation law (ADR 0074, fundamentals 4.8): each item whose count over every player and
    /// pile is not what digs, places, creative's grid and /give made of it, as (item, held, made).
    /// The matter they weigh is `matter`'s; the planet's material ledger (ore-budget.md) counts the ground only.
    pub fn item_ledger(&self) -> Vec<(u16, i64, i64)> {
        let held = self.held_now();
        let ids: std::collections::BTreeSet<u16> = held.keys().chain(self.item_made.keys()).copied().collect();
        ids.into_iter().map(|k| (k, held.get(&k).copied().unwrap_or(0), self.item_made.get(&k).copied().unwrap_or(0))).filter(|(_, a, b)| a != b).collect()
    }

    /// The matter's ledger (lane C): what every item held or lying weighs, kg, with what fires, wear, knapping and
    /// eating took from them (`matter_out`). Crafting, melting, casting, dropping and taking leave it as it was;
    /// a dig, a pick-up, a kill or /give adds to it what came into the items.
    /// shortcut: what left is booked, not put anywhere (no ash, slag or chips lie in the world; the fire's air
    /// is not the weather's), and a dug block is its whole cell (`recipes::mass`), a block placed its item's.
    pub fn matter(&self) -> f64 {
        let held: f64 = self.held_now().iter().map(|(k, n)| engine::recipes::mass(*k) * *n as f64).sum();
        held + self.matter_out.values().sum::<f64>()
    }

    /// The water tiles client `i` has the latest version of.
    pub fn water_seen(&self, i: usize) -> Vec<Col> {
        let mut v: Vec<Col> = self.clients[i].tiles.iter().filter(|(t, v)| self.tiles[*t].0 == **v).map(|(t, _)| *t).collect();
        v.sort_unstable();
        v
    }

    /// Columns whose water changed: their tiles get this tick as version.
    pub(super) fn water_changed(&mut self, cols: &[Col]) {
        for c in cols {
            let t = c.tile();
            let b = &self.world.bodies[t.body() as usize];
            let mid = (TILE as f64) * 0.5;
            let at = b.centre + b.dir(t.face() as usize, (t.i() * TILE) as f64 + mid, (t.j() * TILE) as f64 + mid) * b.radius;
            let near = &mut self.near;
            self.tiles
                .entry(t)
                .or_insert_with(|| {
                    near.entry(cell(at)).or_default().push(t);
                    (0, at)
                })
                .0 = self.tick + 1;
        }
    }

    /// Sends every client the water tiles it lacks, nearest first, within WATER_RANGE, until WATER_BYTES; the rest wait
    /// a tick. Air columns go to every client when the grid landed a step or forced weather changed (ADR 0076), those
    /// moved past a byte's step since sent.
    pub(super) fn send_sky(&mut self) {
        let Some(w) = &self.weather else { return };
        if self.sky_at == Some(w.view().hash) {
            return;
        }
        self.sky_at = Some(w.view().hash);
        let cells = w.cells(self.force.as_ref());
        if self.sky.len() != cells.len() {
            self.sky = cells;
            for c in &self.clients {
                c.link.send(ToClient::Sky { t: self.world.time, all: self.sky.clone(), changed: Vec::new() });
            }
            return;
        }
        let mut changed = Vec::new();
        for (k, (old, new)) in self.sky.iter_mut().zip(&cells).enumerate() {
            if old.iter().zip(new).any(|(a, b)| a.abs_diff(*b) > 1) {
                *old = *new;
                changed.push((k as u32, *new));
            }
        }
        if !changed.is_empty() {
            for c in &self.clients {
                c.link.send(ToClient::Sky { t: self.world.time, all: Vec::new(), changed: changed.clone() });
            }
        }
    }

    pub(super) fn send_water(&mut self) {
        self.send_water_until(WATER_BYTES)
    }

    /// The water tiles client `c` lacks (`wanted`), round its feet and round the camera drone it flies, nearest first.
    fn lacks(&self, c: &Client) -> Vec<(u64, Col)> {
        let mut want: Vec<(u64, Col)> = c.stands().flat_map(|p| wanted(&self.tiles, &self.near, p, &c.tiles)).collect();
        if c.drone.is_some() {
            want.sort_unstable();
            // (one near both, once)
            let mut had: FxMap<Col, ()> = FxMap::default();
            want.retain(|w| had.insert(w.1, ()).is_none());
        }
        want
    }

    /// `send_water` with `cap` for WATER_BYTES (a test's small one reaches it).
    fn send_water_until(&mut self, cap: usize) {
        // Each tile built once a tick however many clients get it; copies were most of the pass.
        let mut built: FxMap<Col, (Vec<engine::liquid::ColWater>, usize, usize)> = FxMap::default();
        // What each client lacks, nearest first: the tiles of the 27 cells round it. On this thread, not rayon's global
        // pool (a game server's is full of chunk jobs; a sim's 50 bots' held ticks ran 100 to 600 ms).
        let wants: Vec<Vec<(u64, Col)>> = self.clients.iter().map(|c| self.lacks(c)).collect();
        // first what each gets (until WATER_BYTES), then the messages
        let gets: Vec<(Vec<Col>, usize)> = wants
            .into_iter()
            .map(|want| {
                let (mut ts, mut bytes) = (Vec::new(), 0);
                for (_, t) in want {
                    let (_, n, uses) = built.entry(t).or_insert_with(|| {
                        let cols = self.world.water.tile_sent(t);
                        let n = postcard::experimental::serialized_size(&(t, &cols)).unwrap_or(0);
                        (cols, n, 0)
                    });
                    (bytes, *uses) = (bytes + *n, *uses + 1);
                    ts.push(t);
                    if bytes >= cap {
                        break;
                    }
                }
                (ts, bytes)
            })
            .collect();
        for (c, (ts, bytes)) in self.clients.iter_mut().zip(gets) {
            if ts.is_empty() {
                continue;
            }
            let mut msg = Vec::with_capacity(ts.len());
            for t in ts {
                let (cols, _, uses) = built.get_mut(&t).expect("a tile built for each that gets it");
                *uses -= 1;
                c.tiles.insert(t, self.tiles[&t].0);
                c.far.remove(&t);
                msg.push((t, if *uses == 0 { std::mem::take(cols) } else { cols.clone() }));
            }
            self.water_bytes += bytes as u64;
            c.link.send(ToClient::Water(msg));
        }
    }

    /// `send_water` as first written, each tile copied for every client (tests: its reference).
    #[cfg(test)]
    pub(super) fn send_water_ref(&mut self, cap: usize) {
        let mut built: FxMap<Col, (Vec<engine::liquid::ColWater>, usize)> = FxMap::default();
        // What each client lacks, nearest first: the tiles of the 27 cells round it. On this thread, not rayon's global
        // pool (a game server's is full of chunk jobs; a sim's 50 bots' held ticks ran 100 to 600 ms).
        let wants: Vec<Vec<(u64, Col)>> = self.clients.iter().map(|c| self.lacks(c)).collect();
        for (c, want) in self.clients.iter_mut().zip(wants) {
            if want.is_empty() {
                continue;
            }
            let (mut msg, mut bytes) = (Vec::new(), 0);
            for (_, t) in want {
                let (cols, n) = built.entry(t).or_insert_with(|| {
                    let cols = self.world.water.tile_sent(t);
                    let n = postcard::to_allocvec(&(t, &cols)).map_or(0, |b| b.len());
                    (cols, n)
                });
                bytes += *n;
                c.tiles.insert(t, self.tiles[&t].0);
                c.far.remove(&t);
                msg.push((t, cols.clone()));
                if bytes >= cap {
                    break;
                }
            }
            self.water_bytes += bytes as u64;
            c.link.send(ToClient::Water(msg));
        }
    }

    /// Every FAR_TICKS: each client the coarse copy of the tiles past WATER_RANGE it lacks the latest of (ADR 0250),
    /// whole tiles it holds past FAR_EVICT ranges taken back for theirs, until FAR_BYTES. A copy not made yet of the
    /// tile's latest version is queued for `build_far`: the newest made goes out meanwhile, a round later the first.
    pub(super) fn send_far(&mut self) {
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let from: Vec<DVec3> = c.stands().collect();
            // nearest first, as the whole tiles: a big flood's near end before its far one
            let mut due: Vec<(u64, Col, u64, bool)> = self
                .tiles
                .iter()
                .filter_map(|(&t, &(v, at))| {
                    let d = from.iter().map(|p| at.distance(*p)).fold(f64::INFINITY, f64::min);
                    let held = c.tiles.contains_key(&t);
                    (d >= WATER_RANGE * if held { FAR_EVICT } else { 1.0 } && (held || c.far.get(&t) != Some(&v))).then_some(((d * 16.0) as u64, t, v, held))
                })
                .collect();
            due.sort_unstable();
            let (mut msg, mut bytes) = (Vec::new(), 0);
            for (_, t, v, held) in due {
                // the newest copy made goes out (a flowing flood's is a round old), and one of now is queued
                let built = self.far_built.get(&t);
                if built.is_none_or(|b| b.0 != v) && self.far_queued.insert(t, ()).is_none() {
                    self.far_queue.push_back(t);
                }
                let Some(&(made, ref cells, n)) = built else { continue };
                let c = &mut self.clients[i];
                if !held && c.far.get(&t) == Some(&made) {
                    continue;
                }
                // a copy with nothing to show goes only to clear what the client was shown before
                if c.far.insert(t, made).is_none() && !held && cells.is_empty() {
                    continue;
                }
                c.tiles.remove(&t);
                bytes += n;
                msg.push((t, cells.clone()));
                if bytes >= FAR_BYTES {
                    break;
                }
            }
            if !msg.is_empty() {
                self.water_bytes += bytes as u64;
                self.clients[i].link.send(ToClient::FarWater(msg));
            }
        }
    }

    /// The wind seas (ADR 0255, 0258): one for each body with seas or lakes of its liquid and an air grid over them.
    pub(super) fn seas(world: &engine::world::World, weather: Option<&engine::weather::Weather>) -> Vec<Sea> {
        let fluids = engine::fluids::FLUIDS.now();
        // shortcut: generation fills every body's seas and lakes with water; take the body's own liquid once its row
        // names one (liquid ammonia, methane): the field reads its density and viscosity from that liquid's row
        let liquid = fluids.get(engine::fluids::WATER);
        (world.bodies.iter().enumerate())
            .filter_map(|(body, b)| {
                let air = Self::air_of(body, weather)?;
                let gases = world.rows.get(body)?.gases?;
                let waves = engine::waves::Waves::new(b, liquid)?;
                let cols = std::sync::Arc::new(waves.up.iter().map(|&d| air.column(d)).collect());
                Some(Sea { body, waves: Some(waves), cols, gases, t: f64::NAN, job: None })
            })
            .collect()
    }

    /// Body `body`'s air grid. shortcut: the planet's alone has one (`weather`, lane B); a body given its own grid
    /// joins here and its seas and lakes get their wind sea.
    fn air_of(body: usize, weather: Option<&engine::weather::Weather>) -> Option<&engine::weather::Weather> {
        weather.filter(|_| body == 0)
    }

    /// Every WAVE_TICKS: the wind seas on to the world's time, each with its air's surface wind and density over each
    /// cell, on a worker (`land_waves` takes it back: a step is 14 to 36 ms on the 12,288-column planet, once a second).
    /// A sea's first job lays its rest state (WAVE_SPIN steps of WAVE_SPIN_S of the wind there is).
    pub(super) fn step_waves(&mut self) {
        let (time, tick) = (self.world.time, self.tick);
        for s in &mut self.seas {
            let Some(air) = Self::air_of(s.body, self.weather.as_ref()) else { continue };
            // (out still on a busy PC: the next step takes the time it missed)
            let Some(waves) = s.waves.take() else { continue };
            let (wind, theta) = (air.view().wind.clone(), air.view().theta.clone());
            let (cols, gases, cells) = (s.cols.clone(), s.gases, waves.cells.len() as u64);
            let rest = s.t.is_nan();
            let dt = time - s.t;
            // (kept here too, for when the system gives no thread: the sea steps later then)
            let held = std::sync::Arc::new(std::sync::Mutex::new(Some(waves)));
            let its = held.clone();
            let work = std::thread::Builder::new().name("a wind sea".into()).spawn(move || {
                let mut waves = its.lock().unwrap().take().expect("the sea handed over");
                // east and north as the air grid has them (`Air::surface_wind`); the density from the body's gases at
                // the pressure over the surface's height and the air's temperature there
                let air: Vec<(DVec3, f64)> = (waves.up.iter().zip(cols.iter()).zip(&waves.over))
                    .map(|((&d, &c), &over)| {
                        let e = DVec3::Z.cross(d).try_normalize().unwrap_or(DVec3::X);
                        let [u, n] = wind[c].map(f64::from);
                        let t = theta[c] as f64;
                        let pa = engine::liquid::phases::pressure(&gases, over, t, waves.g);
                        (e * u + d.cross(e) * n, engine::waves::Waves::air_density(&gases, pa, t))
                    })
                    .collect();
                for _ in 0..if rest { WAVE_SPIN } else { 1 } {
                    waves.step(if rest { WAVE_SPIN_S } else { dt }, |k| air[k]);
                }
                waves
            });
            let lag = if rest { WAVE_SPIN_LAG + cells / WAVE_SPIN_CELLS } else { WAVE_LAG };
            let Ok(work) = work else {
                s.waves = held.lock().unwrap().take();
                continue;
            };
            s.job = Some(SeaJob { work, due: tick + lag, to: if rest { f64::NAN } else { time } });
        }
    }

    /// Every tick: the wind seas whose job is due and done, back. Never waited for: on a busy PC the 8 km planet's rest
    /// state took 32 s and froze the tick 7 s (2026-12-15).
    pub(super) fn land_waves(&mut self) {
        for s in &mut self.seas {
            if let Some(j) = s.job.take_if(|j| self.tick >= j.due && j.work.is_finished()) {
                s.waves = Some(j.work.join().expect("the wind sea's job"));
                s.t = if j.to.is_nan() { self.world.time } else { j.to };
            }
        }
    }

    /// Every FAR_TICKS, half a round after the far water's: `send_waves`, put off while a step of a sea already sent is out.
    pub(super) fn waves_round(&mut self) {
        self.waves_owed |= self.tick % FAR_TICKS == FAR_TICKS / 2;
        if self.waves_owed && self.seas.iter().all(|s| s.waves.is_some() || s.t.is_nan()) {
            self.waves_owed = false;
            self.send_waves();
        }
    }

    /// Each client every wind sea's cells within WAVE_RANGE that moved past a step since it was told
    /// (`Waves::moved`), nearest first, until WAVE_BYTES a sea.
    pub(super) fn send_waves(&mut self) {
        for s in &self.seas {
            let Some(waves) = &s.waves else { continue };
            let (b, bi) = (&self.world.bodies[s.body], s.body as u16);
            // each cell's sea as sent, made once a round for the cells some client is near
            let mut sent: Vec<Option<[u8; 3]>> = vec![None; waves.cells.len()];
            for c in &mut self.clients {
                let me = DVec3::from_array(c.player.pos);
                // shortcut: every cell of every sea is measured from every client each round (perf-debt: the wind
                // sea); only those in range are looked up in what it was told (50 players' look-ups of all 30,000
                // were 50 ms of a tick every 5 s, `run=sim` 2026-11-28)
                let mut due: Vec<(u64, u32, [u8; 3])> = (0..waves.cells.len())
                    .filter_map(|k| {
                        let d2 = (b.centre + waves.up[k] * b.radius).distance_squared(me);
                        if d2 >= WAVE_RANGE * WAVE_RANGE {
                            return None;
                        }
                        let d = d2.sqrt();
                        let q = *sent[k].get_or_insert_with(|| waves.sent(k));
                        let told = c.waves.get(&(bi, waves.cells[k])).copied().unwrap_or([0; 3]);
                        engine::waves::Waves::moved(told, q).then_some((d as u64, waves.cells[k], q))
                    })
                    .collect();
                due.sort_unstable();
                // (a cell's id, 3 bytes and the varint's length)
                due.truncate(WAVE_BYTES / 8);
                if due.is_empty() {
                    continue;
                }
                let cells: Vec<(u32, [u8; 3])> = due.into_iter().map(|(_, id, q)| (id, q)).collect();
                c.waves.extend(cells.iter().map(|&(id, q)| ((bi, id), q)));
                self.water_bytes += postcard::to_allocvec(&cells).map_or(0, |v| v.len()) as u64;
                c.link.send(ToClient::Waves { body: bi, m: waves.m as u16, cells });
            }
        }
    }

    /// Makes the queued far copies (`send_far`) of their tiles' latest versions, until FAR_BUILD_MS.
    pub(super) fn build_far(&mut self) {
        if self.far_queue.is_empty() {
            return;
        }
        let (start, g) = (std::time::Instant::now(), self.world.ground());
        while start.elapsed().as_secs_f64() * 1e3 < FAR_BUILD_MS {
            let Some(t) = self.far_queue.pop_front() else { break };
            self.far_queued.remove(&t);
            let v = self.tiles[&t].0;
            if self.far_built.get(&t).is_some_and(|b| b.0 == v) {
                continue;
            }
            let cells = far_cells(&self.world, &g, t);
            let n = postcard::to_allocvec(&(t, &cells)).map_or(0, |b| b.len());
            self.far_built.insert(t, (v, cells, n));
        }
    }

    /// Client `i`'s bucket at block `at`: `fill` scoops up to a full bucket from the water there, else the
    /// bucket is poured out there (into the gap that holds `at`, which must be air). Creative scoops and pours
    /// a full bucket every time, holds nothing, and the ledger counts it.
    pub(super) fn bucket(&mut self, i: usize, at: Block, fill: bool) -> bool {
        let body = self.world.bodies.get(at.body as usize);
        // a gas body holds no water (step 6a): it would sink through its air cells for ever
        let inside = body.is_some_and(|b| !b.gas && at.face < 6 && (0..b.n).contains(&at.pos.x) && (0..b.n).contains(&at.pos.y) && (0..b.layers).contains(&at.pos.z));
        let inside = inside && self.avatar_reaches(i, at);
        let feet = DVec3::from_array(self.clients[i].player.pos);
        // (a steel boiler's own water store, bugs/2026-12-12: pouring a full water bucket at its casing fills its
        // formed intake tank at once and gives the empty bucket straight back; no pipe or falling pour needed)
        if inside && !fill && self.clients[i].vitals.dead.is_none() && self.world.block_centre(at).distance(feet) <= REACH {
            let k = self.clients[i].hand as usize;
            let water_bucket = self.clients[i].slots.get(k).copied().flatten().and_then(|s| ITEMS.get(s.item).map(|d| (s, d)));
            let units = water_bucket.map_or(0, |(s, _)| water_in(&s));
            if units == U {
                let boilers: Vec<Block> = super::pipes::FACES.iter().flat_map(|d| engine::multiblocks::owners(&self.world, Block { pos: at.pos + *d, ..at }))
                    .filter(|heart| engine::boiler::formed(self.world.block(*heart)))
                    .collect();
                if !boilers.is_empty() {
                    self.pipe_net();
                    // (the first with room: a wall may be two boilers', ADR 0477)
                    let found = boilers.iter().map(|heart| engine::boiler::inlets(&self.world, *heart)).filter(|inlets| inlets.iter().all(|b| self.pipes.net.takes(*b, engine::fluids::WATER))).find(|inlets| inlets.iter().map(|b| {
                        (self.pipes.net.full(*b).unwrap_or(0) - self.pipes.net.units(*b).unwrap_or(0)).max(0)
                    }).sum::<i64>() >= units);
                    if let Some(inlets) = found {
                        let mut left = units;
                        for inlet in inlets {
                            let free = (self.pipes.net.full(inlet).unwrap_or(0) - self.pipes.net.units(inlet).unwrap_or(0)).max(0);
                            let put = free.min(left);
                            if put > 0 {
                                self.pipes.net.add(inlet, put);
                                left -= put;
                            }
                            if left == 0 { break; }
                        }
                        if left == 0 {
                            let (water_item, empty) = (water_bucket.unwrap().0.item, empty_of(water_bucket.unwrap().1).unwrap());
                            self.clients[i].slots[k] = Some(Stack::new(empty, 1));
                            *self.item_made.entry(water_item).or_default() -= 1;
                            *self.item_made.entry(empty).or_default() += 1;
                            self.clients[i].inv_dirty = true;
                            return true;
                        }
                    }
                    return false;
                }
            }
        }
        if !inside || self.clients[i].vitals.dead.is_some() || self.world.block_centre(at).distance(feet) > REACH || BLOCKS.solid(self.world.block(at)) {
            return false;
        }
        // a pipe or tank on a face of the cell: the bucket pours into its line or scoops from it ([draft], any liquid in the pipes)
        if let Some(done) = self.bucket_pipe(i, at, fill) {
            return done;
        }
        let col = World::col(at);
        // how far a pour falls to the first solid block under it: it lands after the fall's real time (`land_pours`)
        // (to the first fluid too: a pour at a pool's top lands at once, and is refused at once when it does not fit)
        // shortcut: one that no longer fits where it lands (the gap filled meanwhile) is spilt, booked; rare
        let below = |d: i32| Block { pos: at.pos - glam::IVec3::Z * d, ..at };
        let drop = (1..=at.pos.z).take_while(|&d| !BLOCKS.solid(self.world.block(below(d))) && self.world.water_surface(self.world.block_centre(below(d))).is_none()).count();
        let land = self.tick + ((2.0 * drop as f64 / engine::phys::G).sqrt() * engine::net::TICK_HZ).round() as u64;
        let c = &mut self.clients[i];
        let World { bodies, edits, water, time, .. } = &mut self.world;
        let g = engine::world::Solid::at(bodies, edits, *time);
        // survival's bucket is the one in hand (ADR 0217): an empty one takes a block of the fluid
        // there into the full bucket of that fluid, a full one pours its block out and is empty again
        let k = c.hand as usize;
        let held = c.slots.get(k).copied().flatten().and_then(|s| ITEMS.get(s.item));
        // a bucket in hand keeps its own rule in creative too (bugs/2026-11-29_15-13-57); creative's tool is the empty hand's
        let tool = c.creative && !held.is_some_and(|d| d.melts.is_some() || d.full.is_some());
        let ok = match (fill, tool) {
            (true, false) => {
                // Empty, or part-full taking more of its fluid (bugs/2026-11-30_18-39-32: a block is U units, 1000 mB).
                let Some((d, st)) = held.zip(c.slots[k]) else { return false };
                let Some(empty) = empty_of(d) else { return false };
                let melts = ITEMS.get(empty).and_then(|e| e.melts).unwrap_or(0.0);
                let had = ITEMS.held_fluid(st);
                // the fluid anywhere in the cell: a film under its middle is water too
                let Some(kind) = water.kind_in(&g, col, at.pos.z) else { return false };
                let fluids = engine::fluids::FLUIDS.now();
                let f = fluids.get(kind);
                // its heat where it lies ([draft]), else its pour heat: at or over the bucket's metal's melting point the bucket
                // melts in it, what it held with it, and the fluid stays
                let heat = water.temp_at(col, at.pos.z).map_or(f.heat.as_ref().map_or(15.0, |h| h.pour), |t| t as f32);
                if heat >= melts {
                    c.slots[k] = None;
                    c.inv_dirty = true;
                    *self.item_made.entry(st.item).or_default() -= 1;
                    *self.matter_out.entry("melted").or_default() += engine::recipes::mass(st.item);
                    self.removed += water_in(&st);
                    c.tell(Notice::new(Tone::Bad, "bucket", format!("The {} melted", ITEMS.name(empty)), format!("The {} is too hot for it", f.name)));
                    return false;
                }
                // a part full bucket of another fluid takes none of this one
                let (had_units, had_heat) = had.map_or((0, heat), |h| (h.1, h.2));
                if had.is_some_and(|h| h.0 != kind && h.1 > 0) {
                    return false;
                }
                // up to a block: a shallow cell fills it part way, the units it holds kept in the stack's payload
                let took = water.scoop_kind(&g, col, at.pos.z, U - had_units, kind);
                if took <= 0 {
                    return false;
                }
                // the item in hand becomes the full bucket: a row of its own (water in the copper bucket: the water bucket,
                // which boilers and recipes take), else the bucket kind with the fluid, its units and their mixed heat in its payload
                let was = st.item;
                let units = had_units + took;
                let (full, payload) = match ITEMS.filled(empty, &f.name) {
                    Some(row) => (row, units as u64),
                    None => (empty, engine::items::bucket_payload(kind, units, (had_heat * had_units as f32 + heat * took as f32) / units as f32)),
                };
                c.slots[k] = Some(Stack { payload, ..Stack::new(full, 1) });
                if was != full {
                    *self.item_made.entry(was).or_default() -= 1;
                    *self.item_made.entry(full).or_default() += 1;
                }
                true
            }
            (false, false) if c.slots[k].is_some_and(|st| ITEMS.held_fluid(st).is_some()) => {
                let d = held.unwrap();
                let empty = empty_of(d).unwrap();
                // shortcut: the poured fluid takes the sim's heat for it, not the bucket's; give it the payload's when a cooled melt is poured
                let (kind, units, _) = ITEMS.held_fluid(c.slots[k].unwrap()).unwrap();
                // (one /give or creative's grid made holds nothing: it pours nothing and is empty again)
                if units > 0 && land > self.tick + 1 {
                    // in the air until it lands (water booked as taken out meanwhile, so the ledger holds)
                    self.pours.push((land, at, units, kind));
                    self.removed += if kind == engine::fluids::WATER { units } else { 0 };
                } else if units > 0 && !water.pour_kind(&g, col, at.pos.z, units, kind) {
                    return false;
                }
                c.slots[k] = Some(Stack::new(empty, 1));
                if d.id != empty {
                    *self.item_made.entry(d.id).or_default() -= 1;
                    *self.item_made.entry(empty).or_default() += 1;
                }
                true
            }
            // creative's bucket takes and gives the fluid `/fluid` chose; `made` and `removed` count water's only
            // shortcut: another fluid's units creative made have no server ledger (`Liquids::counted_of` keeps them exact)
            (true, true) => {
                let took = water.scoop_kind(&g, col, at.pos.z, U, c.fluid);
                self.removed += if c.fluid == engine::fluids::WATER { took } else { 0 };
                true
            }
            // (emptied only once poured: a gap that holds its most layers refuses it, and the bucket keeps it)
            (false, false) => c.water > 0 && water.pour(&g, col, at.pos.z, c.water as i64) && std::mem::take(&mut c.water) > 0,
            (false, true) => {
                let ok = water.pour_kind(&g, col, at.pos.z, U, c.fluid);
                self.made += if ok && c.fluid == engine::fluids::WATER { U } else { 0 };
                ok
            }
        };
        // a bucket in hand changed its slot, in creative too (the client does not predict the swap)
        c.inv_dirty |= ok && !tool;
        ok
    }

    /// The bucket's pours that have fallen as far as they fall (`pours`) land: poured where they were let go, the gap's
    /// floor taking them as any pour. One that no longer fits (the gap filled meanwhile) is spilt.
    pub(super) fn land_pours(&mut self) {
        let tick = self.tick;
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pours).into_iter().partition(|f| f.0 <= tick);
        self.pours = later;
        for (_, at, units, kind) in now {
            let World { bodies, edits, water, time, .. } = &mut self.world;
            let g = engine::world::Solid::at(bodies, edits, *time);
            if water.pour_kind(&g, World::col(at), at.pos.z, units, kind) && kind == engine::fluids::WATER {
                self.made += units;
            }
        }
    }

    /// The trust boundary: a box within size limits on a face that exists, a known block, every cell in reach. A block
    /// a client named must exist (body, face, cell), checked before anything indexes by it (a made-up `Use` or `Take`
    /// took the server down).
    pub(super) fn exists(&self, b: Block) -> bool {
        self.world.bodies.get(b.body as usize).is_some_and(|w| b.face < 6 && (0..w.n).contains(&b.pos.x) && (0..w.n).contains(&b.pos.y) && (0..w.layers).contains(&b.pos.z))
    }

    pub(super) fn valid_shape(&self, s: &Shape, m: u16, at: DVec3) -> bool {
        s.fits(&self.world)
            && BLOCKS.get(m).is_some()
            && s.cells().all(|b| self.world.block_centre(b).distance(at) <= REACH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::net::{Link, Recv, ToServer, local};

    /// `send_water` sends every client what `send_water_ref` does, byte for byte, and leaves each client's tiles, far
    /// copies and the bytes counted as it does: four players by a pit creative's bucket pours into, every other one's
    /// tiles forgotten now and then so it wants them all again, the same tiles going to several.
    #[test]
    fn each_client_is_sent_the_water_the_reference_sends() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut s = Server::with_world(World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
        let links: Vec<Link<ToServer, ToClient>> = (0..4)
            .map(|_| {
                let (c, sv) = local();
                tx.send(sv).unwrap();
                c
            })
            .collect();
        s.tick();
        let b = s.world.bodies[0].clone();
        let sea = b.radius - engine::world::SEA_DEPTH;
        let d = (0..2000)
            .map(|k| {
                let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
                let t = k as f64 * 2.4;
                DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
            })
            .find(|&d| b.height(d) > sea + 3.0)
            .expect("the planet has land");
        let top = s.world.air_over_ground(0, d);
        for (di, dj, dz) in (-2..=2).flat_map(|i| (-2..=2).flat_map(move |j| [(i, j, 1), (i, j, 2)])) {
            let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -dz), ..top };
            s.world.set_block(c, 0);
            s.world.regap(c);
        }
        let at = Block { pos: top.pos + glam::IVec3::new(0, 0, -2), ..top };
        for (k, l) in links.iter().enumerate() {
            l.send(ToServer::hello(format!("ape{k}")));
            let p = Block { pos: top.pos + glam::IVec3::new(k as i32 - 2, 3, 0), ..top };
            l.send(ToServer::Move { pos: s.world.block_centre(p).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
            l.send(ToServer::Creative(true));
        }
        let heard = |links: &[Link<ToServer, ToClient>]| -> Vec<Vec<Vec<u8>>> {
            (links.iter())
                .map(|l| {
                    let mut v = Vec::new();
                    while let Recv::Msg(m) = l.try_recv() {
                        v.push(postcard::to_allocvec(&m).unwrap());
                    }
                    v
                })
                .collect()
        };
        // (every other pass with a cap a tile or two long, so a client's message is cut where the reference cuts it)
        const CAP: usize = 300;
        let (mut msgs, mut shared, mut capped) = (0, 0, 0);
        for tick in 0..240u32 {
            if tick % 8 == 0 && tick < 120 {
                links[(tick / 8) as usize % 4].send(ToServer::Bucket { seq: tick + 1, at, fill: false });
            }
            s.tick();
            heard(&links);
            if tick % 5 == 2 {
                s.clients.iter_mut().skip((tick / 5) as usize % 2).step_by(2).for_each(|c| c.tiles.clear());
            }
            let cap = if (tick / 5) % 2 == 0 { WATER_BYTES } else { CAP };
            let was: Vec<_> = s.clients.iter().map(|c| (c.tiles.clone(), c.far.clone())).collect();
            let bytes = s.water_bytes;
            s.send_water_ref(cap);
            let a = (heard(&links), s.clients.iter().map(|c| (c.tiles.clone(), c.far.clone())).collect::<Vec<_>>(), s.water_bytes);
            for (c, (tiles, far)) in s.clients.iter_mut().zip(was) {
                (c.tiles, c.far) = (tiles, far);
            }
            s.water_bytes = bytes;
            s.send_water_until(cap);
            let b = (heard(&links), s.clients.iter().map(|c| (c.tiles.clone(), c.far.clone())).collect::<Vec<_>>(), s.water_bytes);
            assert!(a == b, "tick {tick}: the messages, the tiles held or the bytes differ");
            // (the tiles sent, and those sent to two or more clients in the same pass)
            let water: Vec<Vec<(Col, Vec<engine::liquid::ColWater>)>> =
                (a.0.iter().flatten()).filter_map(|m| if let ToClient::Water(v) = postcard::from_bytes::<ToClient>(m).unwrap() { Some(v) } else { None }).collect();
            capped += water.iter().filter(|v| v.iter().map(|t| postcard::experimental::serialized_size(t).unwrap()).sum::<usize>() >= cap).count();
            let mut sent: Vec<Col> = (water.into_iter())
                .flatten()
                .filter(|(_, cols)| !cols.is_empty())
                .map(|(t, _)| t)
                .collect();
            msgs += sent.len();
            sent.sort_unstable();
            shared += sent.windows(2).filter(|w| w[0] == w[1]).count();
        }
        assert!(msgs > 20 && shared > 10 && capped > 5, "{msgs} tiles sent, {shared} tiles shared, {capped} messages cut at the cap: the run shows too little");
    }
}
