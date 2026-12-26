//! The water mesh (ADR 0020): every tile that holds stored water, rebuilt when the server sends it. The
//! water is one surface: it passes through every wet column's level at its middle and meets its neighbours' on the edges
//! and corners they share (`Near::point`), bends down where it ends on dry ground to a low front (a side), and over a lip
//! into a sheet (a side) where it falls to lower water or a lower floor. Heights move
//! from the last state to the new one over a tick on the GPU, so 20 updates a second look continuous.
use engine::liquid::{Col, OPEN, TILE, U};
use engine::world::{FxMap, World};

/// One quad of the water mesh, as the shader reads it: column (i, j; j's top byte the body's high 4 bits, `col_j`),
/// info = face | body's low 4 bits << 3 | kind << 7 (`info`)
/// | a glowing fluid's light << 10 (`glow`)
/// (0 the top, 1..=4 a side toward -i, +i, -j, +j), the time its move starts, and its heights in layers
/// before and after: a top's corners (0,0) (1,0) (1,1) (0,1); a side's top and bottom at its two ends. i's top byte is
/// the part of the column it covers: 0 all of it, a top's quarter 1..=4 (+i first), a side's half 1..=2; and `ROOFED`. `slope` is the
/// surface's slope at a top's corners, layers a column along i and j, and `flow` the water's speed there along them, m/s
/// (both `pack`ed), smooth from column to column.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WQuad {
    pub i: i32,
    pub j: i32,
    pub info: u32,
    pub t0: f32,
    pub prev: [f32; 4],
    pub cur: [f32; 4],
    pub slope: [u32; 4],
    pub flow: [u32; 4],
}

/// Two numbers of -4..4 in 16 bits each, as WGSL's `unpack2x16snorm` reads them (over 4).
fn pack(v: [f32; 2]) -> u32 {
    let q = |v: f32| ((v / 4.0).clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16 as u32;
    q(v[0]) | q(v[1]) << 16
}

/// A water quad's `info` (shader_water.wgsl): its face, its body's low 4 bits and its kind.
pub(crate) const fn info(face: u8, body: u16, kind: u32) -> u32 {
    face as u32 | (body as u32 & 15) << 3 | kind << 7
}
/// A water quad's `j`: its column, the body's high 4 bits in the top byte (`info` is full; a column is < 2^24), so a
/// body under 16 leaves it the column.
pub(crate) const fn col_j(j: i32, body: u16) -> i32 {
    j | ((body >> 4) as i32) << 24
}

/// In the part of the column a quad covers (`WQuad`): the water lies in under a roof, so it mirrors no sky.
const ROOFED: i32 = 8;

/// A water quad's kind (`info`'s bits 7..10) that is a far tile's coarse cell: a flat top FAR_CELL columns a side.
const FAR: u32 = 5;
/// Seconds a move takes: one server tick.
pub const MOVE_S: f32 = 1.0 / engine::net::TICK_HZ as f32;
/// Water in a column dry before rises from this far (layers) under its floor, never in the ground's plane.
const SINK: f32 = 0.02;
/// The water's edge on dry ground stands this share of its depth over it, its edge over a fall `LIP`: a body with a
/// rounded rim. Run out to nothing it looked like a stain (the developer, 2026-12-07: "super thin").
const EDGE: f32 = 0.6;
const LIP: f32 = 0.75;
/// A column's top is one quad where its middle and its edges lie this close (layers) to the quad's, else four.
const FLAT: f32 = 0.005;
/// Water is drawn at least this deep (layers): its top this far over its floor, so a film reads as water and not as a
/// texture on the block under it (the developer, 2026-11-28).
const THICK: f32 = 0.2;

#[derive(Default)]
pub struct WaterMesh {
    tiles: FxMap<Col, Vec<WQuad>>,
    /// The water surface (layers) of every column in a wet tile: what it was, what it is, since when; and the
    /// floor and the ceiling of the gap it lies in (`f32::MAX` open).
    surf: FxMap<Col, (f32, f32, f32, f32, f32)>,
    /// The quads of all tiles, rebuilt when one changed.
    pub all: Vec<WQuad>,
    pub changed: bool,
    /// Ranges of `all` rewritten in place since the last upload (when `changed` is false).
    pub dirty: Vec<std::ops::Range<usize>>,
    /// Each tile's range of `all`.
    at: FxMap<Col, std::ops::Range<usize>>,
    /// The buffer's cap cut `all` once: said once.
    pub cut_told: bool,
    /// The spray's numbers (ADR 0020, its droplets ADR 0031).
    rng: u32,
    /// Volcano lava-lake tiles (`Body::lava_tiles`), meshed as stored ones are; None until the home's ground is in.
    lava: Option<Vec<Col>>,
    /// The tiles of the rivers' falls near the eye (`falls::Falls`), meshed as stored ones are.
    falls: std::collections::BTreeMap<Col, Surfaces>,
    /// The coarse copies of far tiles (ADR 0250, `ToClient::FarWater`), meshed: one top a cell, drawn while the tile is
    /// not held whole.
    far: FxMap<Col, Vec<WQuad>>,
    /// Tiles meshed (tests).
    pub(crate) meshed: usize,
    /// The wet tiles' two border rings of columns as `edge_sig` last saw them (none: 0).
    edges: FxMap<Col, u64>,
}

impl WaterMesh {
    /// Tiles `ts` arrived (already in `world.water`): their surfaces move from what is shown now, and they
    /// and their neighbours are meshed again.
    pub fn update(&mut self, world: &World, ts: &[Col], now: f32) {
        self.update_with(world, ts, now, FxMap::default());
    }

    /// `update`, what generation puts in some columns known already.
    fn update_with(&mut self, world: &World, ts: &[Col], now: f32, known: Surfaces) {
        if ts.is_empty() {
            return;
        }
        let g = world.ground();
        // what generation's water is in the dry columns the meshes look at: asked once an update (uncached heights
        // beside a scar's pool, 67 ms a frame; docs/perf-debt.md)
        let memo = std::cell::RefCell::new(known);
        let mut again: Vec<Col> = Vec::new();
        for &t in ts {
            let wet = self.shown(world, t);
            // in a tile drawn whole already, water in a dry column rises from its floor
            let held = tile_cols(t).any(|c| self.surf.contains_key(&c));
            let stored = world.water.wet(t);
            again.push(t);
            for c in tile_cols(t) {
                // a neighbour tile reads t's two border rings (`Near`: the second for its border columns' slope and
                // flow, the ripples): it is meshed again when one of those changed
                let (li, lj) = (c.i() - t.i() * TILE, c.j() - t.j() * TILE);
                if li <= 1 || lj <= 1 || li >= TILE - 2 || lj >= TILE - 2 {
                    let s = edge_sig(world, c, stored);
                    let was = if s == 0 { self.edges.remove(&c) } else { self.edges.insert(c, s) };
                    if was.unwrap_or(0) != s {
                        for (di, dj) in [(-2, 0), (2, 0), (0, -2), (0, 2), (-2, -2), (2, 2), (-2, 2), (2, -2)] {
                            if c.i() + di >= 0 && c.j() + dj >= 0 {
                                again.push(Col::new(t.body(), t.face(), c.i() + di, c.j() + dj).tile());
                            }
                        }
                    }
                }
                match wet.then(|| surface_in(&memo, world, &g, c)).flatten() {
                    Some((h, f, top)) => {
                        let shown = self.surf.get(&c).map(|&(p, q, t0, _, _)| shown(p, q, t0, now));
                        self.surf.insert(c, (shown.unwrap_or(if held { f } else { h }), h, now, f, top));
                    }
                    _ => {
                        self.surf.remove(&c);
                    }
                }
            }
        }
        again.sort_unstable();
        again.dedup();
        // a tile with as many quads as before is rewritten in place and only its range uploaded; else all is
        // rebuilt (the reference)
        let mut rebuild = false;
        // (a fall's tile meshed again beside water that moves: its dry columns are known)
        for s in again.iter().filter_map(|t| self.falls.get(t)) {
            memo.borrow_mut().extend(s.iter().filter(|x| world.water.column(*x.0).is_none()));
        }
        for t in again {
            let q = if self.shown(world, t) {
                self.meshed += 1;
                Some(self.mesh(world, t, &memo, now))
            } else {
                self.far.get(&t).cloned()
            };
            if let Some(q) = q {
                match self.at.get(&t) {
                    Some(r) if r.len() == q.len() => {
                        self.all[r.clone()].copy_from_slice(&q);
                        self.dirty.push(r.clone());
                    }
                    _ => rebuild = true,
                }
                self.tiles.insert(t, q);
            } else {
                rebuild |= self.tiles.remove(&t).is_some();
            }
        }
        if rebuild {
            self.rebuild();
        }
    }

    /// `all` from the tiles: a body without a GPU slot (ADR 0356) is left out.
    fn rebuild(&mut self) {
        self.all.clear();
        self.at.clear();
        self.dirty.clear();
        for (t, q) in &self.tiles {
            if crate::gpu::slot(t.body()).is_some() {
                self.at.insert(*t, self.all.len()..self.all.len() + q.len());
                self.all.extend_from_slice(q);
            }
        }
        self.changed = true;
    }

    /// Bodies `moved` changed their GPU slot (`gpu::set_slots`): their quads take the new one (a quad's body is its
    /// slot: low 4 bits in `info`, high in `j`'s top byte), and `all` is built again.
    pub fn reslot(&mut self, moved: &[u16]) {
        if moved.is_empty() {
            return;
        }
        for (t, q) in self.tiles.iter_mut().chain(self.far.iter_mut()).filter(|(t, _)| moved.contains(&t.body())) {
            let s = crate::gpu::gpu_body(t.body());
            for w in q {
                (w.j, w.info) = (col_j(w.j & 0xFF_FFFF, s), w.info & !(15 << 3) | info(0, s, 0));
            }
        }
        self.rebuild();
    }

    /// Far tile t's coarse copy came (ADR 0250): what the client held of it whole is dropped (the server sends it again
    /// in reach), and its cells are drawn, a top of FAR_CELL x FAR_CELL columns each, flat at their surface, once
    /// `update` meshes t (one call for a message's tiles). Whether a whole tile was dropped.
    pub fn set_far(&mut self, world: &mut World, t: Col, cells: &[(u8, f32, u8)]) -> bool {
        let held = world.water.wet(t);
        if held {
            world.water.set_tile(t, &[]);
        }
        let k = engine::net::FAR_CELL;
        let m = world.bodies[t.body() as usize].mantle as f32;
        let q: Vec<WQuad> = cells
            .iter()
            .map(|&(c, h, kind)| {
                let (i, j) = (t.i() * TILE + (c as i32 % (TILE / k)) * k, t.j() * TILE + (c as i32 / (TILE / k)) * k);
                WQuad { i, j: col_j(j, crate::gpu::gpu_body(t.body())), info: info(t.face(), crate::gpu::gpu_body(t.body()), FAR) | look(kind), t0: 0.0, prev: [h - m; 4], cur: [h - m; 4], slope: [0; 4], flow: [0; 4] }
            })
            .collect();
        if q.is_empty() {
            self.far.remove(&t);
        } else {
            self.far.insert(t, q);
        }
        held
    }

    /// Tile t came whole (`ToClient::Water`): its far copy is stale, and must not show once the tile drains.
    pub fn whole(&mut self, t: Col) {
        self.far.remove(&t);
    }

    /// The lava lakes once the home's ground is in (`Body::lava_tiles`): generated, so no message brings them.
    pub fn load_lava(&mut self, world: &World, now: f32) {
        if self.lava.is_none() && world.loaded(0) {
            let ts = world.bodies[0].lava_tiles(0);
            self.lava = Some(ts.clone());
            self.update(world, &ts, now);
        }
    }

    /// Tile `t` of a river's fall is drawn from now on, `s` what generation puts in it and round it (`surfaces_round`).
    pub fn show_fall(&mut self, world: &World, t: Col, s: Surfaces, now: f32) {
        // (a column stored since it was looked up shows what it holds)
        let known = s.iter().filter(|x| world.water.column(*x.0).is_none()).map(|(c, s)| (*c, *s)).collect();
        self.falls.insert(t, s);
        self.update_with(world, &[t], now, known);
    }

    /// It is not, the eye far off.
    pub fn hide_fall(&mut self, world: &World, t: Col, now: f32) {
        if self.falls.remove(&t).is_some() {
            self.update(world, &[t], now);
        }
    }

    /// Whether tile t is meshed: it holds stored fluid, a lava lake or a river's fall.
    fn shown(&self, world: &World, t: Col) -> bool {
        // (a fall whose tile the server told a coarse copy of was touched: that is what stands there)
        world.water.wet(t) || self.falls.contains_key(&t) && !self.far.contains_key(&t) || self.lava.as_ref().is_some_and(|l| l.binary_search(&t).is_ok())
    }

    /// Whether the water of column `c` lies in under a roof: a ceiling over it, and no open sky one or two columns off on any
    /// side with no wall between, for what stands under a bridge or at a hall's mouth has the sky's light yet.
    fn roofed(&self, over: &impl Fn(Col, f32) -> Over, c: Col) -> bool {
        let Some(level) = self.surf.get(&c).filter(|s| s.4 != f32::MAX).map(|s| s.1) else { return false };
        let at = |di: i32, dj: i32| if c.i() + di < 0 || c.j() + dj < 0 { Over::Wall } else { over(Col::new(c.body(), c.face(), c.i() + di, c.j() + dj), level) };
        let lit = |(di, dj): (i32, i32)| match at(di, dj) {
            Over::Sky => true,
            Over::Wall => false,
            Over::Roof => at(2 * di, 2 * dj) == Over::Sky,
        };
        over(c, level) == Over::Roof && !(-1..=1).flat_map(|i| (-1..=1).map(move |j| (i, j))).filter(|d| *d != (0, 0)).any(lit)
    }

    /// What is over column `c` for water beside it that stands at layer `level`. What can be seen through (glass, leaves) is no
    /// roof.
    fn over(&self, world: &World, g: &impl engine::liquid::Ground, c: Col, level: f32) -> Over {
        let sky = |ceil: i32| {
            let b = engine::world::Block { body: c.body(), face: c.face(), pos: glam::IVec3::new(c.i(), c.j(), ceil) };
            ceil == OPEN || engine::blocks::BLOCKS.get(world.block(b)).is_some_and(|d| d.see != engine::blocks::See::Opaque)
        };
        let of = |ceil: i32| if sky(ceil) { Over::Sky } else { Over::Roof };
        if let Some(s) = self.surf.get(&c) {
            return if s.4 == f32::MAX { Over::Sky } else { of(s.4 as i32) };
        }
        // dry: the gap the air over the water goes on into
        let next = |floor: i32, ceil: i32| (floor as f32) <= level + 1.0 && ceil as f32 > level;
        let ceil = match world.water.column(c) {
            Some(mut ns) => ns.find(|n| next(n.floor, n.ceil)).map(|n| n.ceil),
            None => g.gaps(c).iter().find(|n| next(n.0, n.1)).map(|n| n.1),
        };
        ceil.map_or(Over::Wall, of)
    }

    fn mesh(&self, world: &World, t: Col, memo: &Memo, now: f32) -> Vec<WQuad> {
        let slot = crate::gpu::gpu_body(t.body());
        let info = info(t.face(), slot, 0);
        let g = world.ground();
        let near = Near::of(self, world, t, &g, memo, now);
        // every wet column's slope and flow, a ring past the tile's too: a point's are the mean of its columns'
        // (a neighbour's from its two border rings, which `edges` watches)
        let mut lean = vec![([0.0; 2], [0.0; 2]); Near::N * Near::N];
        for (x, y) in (-1..=TILE).flat_map(|y| (-1..=TILE).map(move |x| (x, y))) {
            if near.wet(x, y, 1).is_some() && !near.level(x, y) {
                lean[Near::at(x, y)] = near.lean(x, y);
            }
        }
        // (each column's roof asked once a mesh)
        let roofs = std::cell::RefCell::new(FxMap::default());
        let over = |c: Col, level: f32| {
            let known = roofs.borrow().get(&c).copied();
            known.unwrap_or_else(|| {
                let o = self.over(world, &g, c, level);
                roofs.borrow_mut().insert(c, o);
                o
            })
        };
        let mut out = Vec::new();
        for c in tile_cols(t) {
            let (i, j) = (c.i(), c.j());
            let (x, y) = (i - t.i() * TILE, j - t.j() * TILE);
            if !self.surf.contains_key(&c) {
                continue;
            }
            let Some(w) = near.wet(x, y, 1) else { continue };
            let info = info | if self.falls.contains_key(&t) && world.water.column(c).is_none() { 0 } else { glow(world, &g, c) };
            let roof = if self.roofed(&over, c) { ROOFED } else { 0 };
            let quad = |part: i32, kind: u32, prev, cur, slope, flow| WQuad { i: i | (part | roof) << 24, j: col_j(j, slot), info: info | kind << 7, t0: now, prev, cur, slope, flow };
            if near.level(x, y) {
                out.push(quad(0, 0, [w.0; 4], [w.0; 4], [0; 4], [0; 4]));
                continue;
            }
            // the surface at the column's nine points, half a column apart, before and now
            let mut p = [[(0.0, 0.0, 0, 0); 3]; 3];
            for (a, b) in (0..3).flat_map(|a| (0..3).map(move |b| (a, b))) {
                let ((was, _), (is, of)) = (near.point(x, y, (a, b), (x, y), 0), near.point(x, y, (a, b), (x, y), 1));
                let (mut s, mut f, mut n) = ([0.0; 2], [0.0; 2], 0.0);
                for (x, y) in of.into_iter().flatten() {
                    let l = lean[Near::at(x, y)];
                    (s, f, n) = ([s[0] + l.0[0], s[1] + l.0[1]], [f[0] + l.1[0], f[1] + l.1[1]], n + 1.0);
                }
                p[a as usize][b as usize] = (was, is, pack(s.map(|v| v / n)), pack(f.map(|v| v / n)));
            }
            let top = |part: i32, a: usize, b: usize, k: usize| {
                let q = [p[a][b], p[a + k][b], p[a + k][b + k], p[a][b + k]];
                quad(part, 0, q.map(|v| v.0), q.map(|v| v.1), q.map(|v| v.2), q.map(|v| v.3))
            };
            let bent = |h: &dyn Fn(usize, usize) -> f32| {
                let off = |a: f32, b: f32, m: f32| ((a + b) * 0.5 - m).abs() > FLAT;
                let (c0, c1, c2, c3) = (h(0, 0), h(2, 0), h(2, 2), h(0, 2));
                off(c0, c1, h(1, 0)) || off(c1, c2, h(2, 1)) || off(c2, c3, h(1, 2)) || off(c3, c0, h(0, 1)) || off(c0, c2, h(1, 1)) || off(c1, c3, h(1, 1))
            };
            if bent(&|a, b| p[a][b].0) || bent(&|a, b| p[a][b].1) {
                out.extend([(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().zip(1..).map(|((a, b), part)| top(part, a, b, 1)));
            } else {
                out.push(top(0, 0, 0, 2));
            }
            // the sheets and fronts: toward -i, +i, -j, +j, over the two halves of that edge
            for (kind, (dx, dy), ends) in [(1u32, (-1, 0), [(0, 0), (0, 1), (0, 2)]), (2, (1, 0), [(2, 0), (2, 1), (2, 2)]), (3, (0, -1), [(0, 0), (1, 0), (2, 0)]), (4, (0, 1), [(0, 2), (1, 2), (2, 2)])] {
                // (a fall's `flow` is not 0: the shader's streaks run down it, a front on the ground has none)
                let side = |d: (i32, i32), s: usize| match near.beside((x, y), (x + d.0, y + d.1), s) {
                    Beside::Fall(_) => Some(1),
                    Beside::Shore(_) => Some(0),
                    _ => None,
                };
                // (one that was there closes the move till it is done)
                let Some(runs) = side((dx, dy), 1).or_else(|| side((dx, dy), 0)) else { continue };
                // what it falls to at a point of the edge: the lower water's surface there, or the floor
                let foot = |(a, b): (i32, i32), s: usize| {
                    let top = if s == 0 { p[a as usize][b as usize].0 } else { p[a as usize][b as usize].1 };
                    match near.beside((x, y), (x + dx, y + dy), s) {
                        Beside::Fall(f) => near.wet(x + dx, y + dy, s).filter(|w| w.0 == f).map_or(f, |_| near.point(x, y, (a, b), (x + dx, y + dy), s).0).min(top),
                        Beside::Shore(f) => f.min(top),
                        // (it does not fall yet, or no more: from the lip, or up to it)
                        _ => top,
                    }
                };
                // where the next side round the corner falls too, both feet leap out along both (the shader): no wedge opens
                let turn = |(a, b): (i32, i32)| {
                    let d = if dx != 0 { (0, b - 1) } else { (a - 1, 0) };
                    if d != (0, 0) && side(d, 1).is_some() { pack([d.0 as f32, d.1 as f32]) } else { 0 }
                };
                for (half, e) in (1..).zip(ends.windows(2)) {
                    let at = |s: usize| {
                        let top = |(a, b): (i32, i32)| if s == 0 { p[a as usize][b as usize].0 } else { p[a as usize][b as usize].1 };
                        [top(e[0]), top(e[1]), foot(e[0], s), foot(e[1], s)]
                    };
                    out.push(quad(half, kind, at(0), at(1), [turn(e[0]), turn(e[1]), 0, 0], [runs; 4]));
                }
            }
        }
        // the GPU counts a body's layers from the floor of the worlds before the mantle (`frame::gpu_r0`, ADR 0152):
        // absolute layers drew stored water `mantle` layers up, out of sight
        let m = world.bodies[t.body() as usize].mantle as f32;
        for q in &mut out {
            for h in q.prev.iter_mut().chain(q.cur.iter_mut()) {
                *h -= m;
            }
        }
        out
    }
}

/// What is over a column (`WaterMesh::over`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Over {
    Sky,
    Roof,
    /// No air at the water's height.
    Wall,
}

/// A film's depth, layers: less than the sim spreads (`liquid::MIN`). What is left on a ledge, until it evaporates, is
/// not drawn: a puddle cut off on every step.
const FILM: f32 = engine::liquid::MIN as f32 / U as f32;

/// What lies beside a wet column (`Near::beside`).
enum Beside {
    /// Water that meets its own: one surface.
    Same,
    /// A dry floor no lower than its own: it ends on it.
    Shore(f32),
    /// Water or a dry floor (at this height) under its own floor: it falls there.
    Fall(f32),
    /// Ground, a wall, water over it, or nothing known.
    Shut,
}

/// The columns of a tile and two round it, as `mesh` reads them: each one's surface before and now, its gap's floor and
/// its ceiling, layers; by their place (x, y) in the tile.
struct Near<'a> {
    world: &'a World,
    t: Col,
    cols: Vec<Option<([f32; 2], f32, f32)>>,
}

impl<'a> Near<'a> {
    const N: usize = TILE as usize + 4;
    fn at(x: i32, y: i32) -> usize {
        (x + 2) as usize + (y + 2) as usize * Self::N
    }
    fn col(&self, x: i32, y: i32) -> Option<Col> {
        let (n, i, j) = (self.world.bodies[self.t.body() as usize].n, self.t.i() * TILE + x, self.t.j() * TILE + y);
        // shortcut: columns past the face's edge count as dry, so a cube edge has a seam
        ((0..n).contains(&i) && (0..n).contains(&j)).then(|| Col::new(self.t.body(), self.t.face(), i, j))
    }
    fn of(m: &WaterMesh, world: &'a World, t: Col, g: &impl engine::liquid::Ground, memo: &Memo, now: f32) -> Near<'a> {
        let mut near = Near { world, t, cols: vec![None; Self::N * Self::N] };
        for (x, y) in (-2..TILE + 2).flat_map(|y| (-2..TILE + 2).map(move |x| (x, y))) {
            let Some(c) = near.col(x, y) else { continue };
            near.cols[Self::at(x, y)] = match m.surf.get(&c) {
                Some(&(p, q, t0, f, top)) => Some(([shown(p, q, t0, now), q], f, top)),
                // past the wet tiles: the generated sea, still
                None if !world.water.wet(c.tile()) => surface_in(memo, world, g, c).map(|(h, f, top)| ([h, h], f, top)),
                None => None,
            };
        }
        near
    }
    /// Column (x, y)'s water before (s 0) or now (1): its surface as drawn (`THICK` deep at least), its floor, and its
    /// surface.
    fn wet(&self, x: i32, y: i32, s: usize) -> Option<(f32, f32, f32)> {
        self.cols[Self::at(x, y)].filter(|c| c.0[s] - c.1 >= FILM).map(|(h, f, _)| (h[s].max(f + THICK), f, h[s]))
    }
    /// Whether (x, y)'s water lies level and still with all eight round it (most of a lake: one flat quad).
    fn level(&self, x: i32, y: i32) -> bool {
        let Some(([p, q], ..)) = self.cols[Self::at(x, y)] else { return false };
        p == q && (-1..=1).flat_map(|b| (-1..=1).map(move |a| (a, b))).all(|(a, b)| self.cols[Self::at(x + a, y + b)].is_some_and(|(h, f, _)| h == [q, q] && q > f + THICK))
    }
    /// What lies beside wet column a, in column b.
    fn beside(&self, a: (i32, i32), b: (i32, i32), s: usize) -> Beside {
        let Some((_, fl, h)) = self.wet(a.0, a.1, s) else { return Beside::Shut };
        let top = self.cols[Self::at(a.0, a.1)].map_or(f32::MAX, |c| c.2);
        // b's water or dry floor, if its gap meets a's: a cave's water under a shore is not the lake's neighbour
        let floor = match self.cols[Self::at(b.0, b.1)] {
            Some((_, f, t)) if f < top && t > fl => match self.wet(b.0, b.1, s) {
                Some((_, f, o)) if h.min(o) > fl.max(f) => return Beside::Same,
                Some((drawn, _, o)) if o <= fl => return Beside::Fall(drawn),
                Some(_) => return Beside::Shut,
                None => Some(f),
            },
            _ => self.col(b.0, b.1).and_then(|c| floor(self.world, c, h)),
        };
        match floor {
            Some(f) if f < fl => Beside::Fall(f),
            Some(f) if f < h => Beside::Shore(f),
            _ => Beside::Shut,
        }
    }
    /// Surface at (a, b) of column (x, y), in half columns from its low corner, as column `of`'s water has it: the mean
    /// of water round it (`Beside::Same`), so no seam opens; lower at ground (`EDGE`) or a fall (`LIP`).
    fn point(&self, x: i32, y: i32, (a, b): (i32, i32), of: (i32, i32), s: usize) -> (f32, [Option<(i32, i32)>; 4]) {
        let mut on = [None; 4];
        let Some((h, fl, _)) = self.wet(of.0, of.1, s) else {
            on[0] = Some(of);
            return (self.cols[Self::at(of.0, of.1)].map_or(0.0, |c| c.1) - SINK, on);
        };
        if (a, b) == (1, 1) {
            on[0] = Some(of);
            return (h, on);
        }
        // the columns round the point, in a ring (two on an edge)
        let (x0, x1, y0, y1) = (x - (a == 0) as i32, x + (a == 2) as i32, y - (b == 0) as i32, y + (b == 2) as i32);
        let ring = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        let k0 = ring.iter().position(|&c| c == of).unwrap_or(0);
        on[k0] = Some(of);
        for turn in [1, 3] {
            let mut k = k0;
            for _ in 0..3 {
                let next = (k + turn) % 4;
                if ring[next] != ring[k] && !matches!(self.beside(ring[k], ring[next], s), Beside::Same) {
                    break;
                }
                on[next] = Some(ring[next]);
                k = next;
            }
        }
        // then what lies beside them all, so each of them finds the same (two may meet only round the point, past a third)
        let (mut shore, mut falls) = (f32::MIN, false);
        for (k, next) in (0..4).flat_map(|k| [(k, (k + 1) % 4), (k, (k + 3) % 4)]) {
            if on[k].is_some() && !on.contains(&Some(ring[next])) {
                match self.beside(ring[k], ring[next], s) {
                    Beside::Shore(f) => shore = shore.max(f),
                    Beside::Fall(_) => falls = true,
                    _ => {}
                }
            }
        }
        // (an edge's two columns stand twice in its ring: the mean is the same)
        let (mut sum, mut n, mut floor) = (0.0, 0.0, fl);
        for (x, y) in on.into_iter().flatten() {
            if let Some((h, f, _)) = self.wet(x, y, s) {
                (sum, n, floor) = (sum + h, n + 1.0, floor.max(f));
            }
        }
        let mean = sum / n;
        let h = if shore > f32::MIN {
            shore + (mean - shore) * EDGE
        } else if falls {
            floor + (mean - floor) * LIP
        } else {
            mean
        };
        (h.min(mean), on)
    }
    /// Wet column (x, y)'s drawn slope (layers along i and j) and flow (m/s): downhill by level and neighbours', as
    /// fast as a river of that fall (`vs_sea`); a shore edge makes none, so a puddle stays still.
    fn lean(&self, x: i32, y: i32) -> ([f32; 2], [f32; 2]) {
        let e = |p| self.point(x, y, p, (x, y), 1).0;
        let slope = [e((2, 1)) - e((0, 1)), e((1, 2)) - e((1, 0))];
        let Some((_, fl, h)) = self.wet(x, y, 1) else { return (slope, [0.0; 2]) };
        let to = |dx: i32, dy: i32| match self.beside((x, y), (x + dx, y + dy), 1) {
            Beside::Same => self.wet(x + dx, y + dy, 1).map_or(0.0, |w| w.2 - h),
            Beside::Fall(_) => -(h - fl).min(0.5),
            _ => 0.0,
        };
        let d = [(to(1, 0) - to(-1, 0)) * 0.5, (to(0, 1) - to(0, -1)) * 0.5];
        let g = d[0].hypot(d[1]);
        // (under 2 mm a column it stands)
        let speed = if g < 0.002 { 0.0 } else { (60.0 * g).min(0.5 + 30.0 * g).min(3.0) };
        (slope, d.map(|v| -v / g.max(1e-6) * speed))
    }
}

/// Wind seas from the server (ADR 0255, `ToClient::Waves`), per body in six layers for `waves_tex` (`gpu::WAVES_TEX` a
/// side): Hs in 4 cm, peak period in 0.1 s, direction's cosine and sine along +i and +j as 0.5 + 0.5 x. Nearest bodies
/// get a GPU block (`place`, ADR 0359: block x 6 + face); unsent bodies m 0.
#[derive(Default)]
pub struct Sea {
    pub bodies: Vec<SeaBody>,
    /// Each body's layer block (`place`), `gpu::NO_SLOT` none.
    block: Vec<u16>,
}

#[derive(Default)]
pub struct SeaBody {
    pub m: usize,
    pub texels: Vec<[u8; 4]>,
    pub dirty: bool,
}

impl Sea {
    pub fn take(&mut self, body: usize, m: usize, cells: &[(u32, [u8; 3])]) {
        if self.bodies.len() <= body {
            self.bodies.resize_with(body + 1, SeaBody::default);
        }
        let s = &mut self.bodies[body];
        if m != s.m {
            (s.m, s.texels) = (m, vec![[0, 0, 128, 128]; 6 * m * m]);
        }
        let b = |v: f32| ((0.5 + 0.5 * v) * 255.0).round() as u8;
        for &(id, [hs, tp, dir]) in cells {
            let a = dir as f32 / 256.0 * std::f32::consts::TAU;
            if let Some(t) = s.texels.get_mut(id as usize) {
                *t = [hs, tp, b(a.cos()), b(a.sin())];
            }
        }
        s.dirty = true;
    }

    /// The slow waves of a world of lakes (engine `swell`), which no server sends: its share of their height in place of a wind sea's.
    pub fn swell(&mut self, body: usize, s: &engine::swell::Swell) {
        if self.m(body) == 0 {
            let cells: Vec<(u32, [u8; 3])> = s.cells.iter().enumerate().map(|(k, h)| (k as u32, [*h, 0, 0])).collect();
            self.take(body, s.m as usize, &cells);
        }
    }

    /// Body `body`'s cells a face edge (0: none came).
    pub fn m(&self, body: usize) -> usize {
        self.bodies.get(body).map_or(0, |s| s.m)
    }

    /// The layer blocks this frame (ADR 0359): `n` of them to the nearest bodies with a sea (`dist` by body), each
    /// kept while its body stays among them (`gpu::keep_nearest`); a body that takes one is uploaded again.
    pub fn place(&mut self, dist: &[f64], n: usize) {
        let d: Vec<f64> = dist.iter().enumerate().map(|(b, &d)| if self.m(b) > 0 && self.m(b) <= crate::gpu::WAVES_TEX as usize { d } else { f64::INFINITY }).collect();
        let now = crate::gpu::keep_nearest(&self.block, &d, n);
        for (b, &k) in now.iter().enumerate() {
            if k != crate::gpu::NO_SLOT && self.block.get(b) != Some(&k) {
                self.bodies[b].dirty = true;
            }
        }
        self.block = now;
    }

    /// How many blocks `waves_tex` must have for those held now.
    pub fn blocks(&self) -> u32 {
        self.block.iter().filter(|&&k| k != crate::gpu::NO_SLOT).max().map_or(0, |&k| k as u32 + 1)
    }

    /// Every sea is to be written again: its texture is new.
    pub fn redo(&mut self) {
        self.bodies.iter_mut().for_each(|s| s.dirty = true);
    }

    /// Body `body`'s first layer in `waves_tex`, None without a block.
    pub fn layer(&self, body: usize) -> Option<u32> {
        self.block.get(body).filter(|&&k| k != crate::gpu::NO_SLOT).map(|&k| 6 * k as u32)
    }

    /// The seas to write again (body, first layer): those holding a block whose cells changed or that took it.
    pub fn due(&mut self) -> Vec<(usize, u32)> {
        let mut out = Vec::new();
        for b in 0..self.bodies.len() {
            let m = self.bodies[b].m;
            if let Some(l) = self.layer(b).filter(|_| self.bodies[b].dirty && m > 0 && m <= crate::gpu::WAVES_TEX as usize) {
                self.bodies[b].dirty = false;
                out.push((b, l));
            }
        }
        out
    }

    /// The texture's layers written again where they changed.
    pub fn upload(&mut self, queue: &wgpu::Queue, tex: &wgpu::Texture) {
        for (body, z) in self.due() {
            let (m, s) = (self.bodies[body].m as u32, &self.bodies[body]);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z }, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&s.texels),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(m * 4), rows_per_image: Some(m) },
                wgpu::Extent3d { width: m, height: m, depth_or_array_layers: 6 },
            );
        }
    }
}

impl WaterMesh {
    /// The spray over every side that drops more than half a block (a fall or a front): droplets of the
    /// effects' `spray` row (ADR 0031), which splash where they land.
    /// A quad's body word is a GPU slot (ADR 0356): `of_slot` (`gpu::set_slots`) is each slot's body.
    pub fn spray(&mut self, world: &World, of_slot: &[u16; crate::gpu::MAX_BODIES], dt: f32, fx: &mut crate::fx::Fx) {
        let mut r = self.rng.max(1);
        let mut rnd = move || {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            (r as f32 / u32::MAX as f32, r)
        };
        let spray = crate::fx::id("spray");
        for q in &self.all {
            let kind = q.info >> 7 & 7;
            let fall = (q.cur[0] + q.cur[1] - q.cur[2] - q.cur[3]) * 0.5;
            // (a glowing fluid's fall throws no water's spray)
            if !(1..=4).contains(&kind) || q.info >> 10 != 0 || fall < 1.0 || rnd().0 > dt * 6.0 * fall.min(8.0) {
                continue;
            }
            let (face, slot) = ((q.info & 7) as usize, (q.info >> 3 & 15 | (q.j as u32 >> 24) << 4) as usize);
            let bi = of_slot[slot] as usize;
            let Some(b) = world.bodies.get(bi) else { continue };
            // (the quad's layers count from the GPU's floor, `mesh`)
            let m = b.mantle as f64;
            let (out_u, out_v, edge_u, edge_v) = match kind {
                1 => (-1.0, 0.0, 0.0, 1.0),
                2 => (1.0, 0.0, 0.0, 1.0),
                3 => (0.0, -1.0, 1.0, 0.0),
                _ => (0.0, 1.0, 1.0, 0.0),
            };
            // (a half of the edge, `WQuad`)
            let along = ((q.i >> 24 & 7) as f64 - 1.0 + rnd().0 as f64) * 0.5;
            let (u, v) = ((q.i & 0xff_ffff) as f64 + 0.5 + out_u * 0.5 + edge_u * (along - 0.5), (q.j & 0xff_ffff) as f64 + 0.5 + out_v * 0.5 + edge_v * (along - 0.5));
            let up = b.dir(face, u, v);
            let out = (b.dir(face, u + out_u * 0.01, v + out_v * 0.01) - up).normalize();
            let p = up * b.layer_r(q.cur[0] as f64 + m - 0.05);
            let vel = out * (0.6 + rnd().0 as f64) + up * (rnd().0 as f64 * 0.25);
            fx.play(spray, &crate::fx::At::point(bi as u16, p, vel, b.layer_r(q.cur[2].min(q.cur[3]) as f64 + m)));
        }
        self.rng = rnd().1;
    }
}

fn shown(p: f32, q: f32, t0: f32, now: f32) -> f32 {
    p + (q - p) * ((now - t0) / MOVE_S).clamp(0.0, 1.0)
}

fn tile_cols(t: Col) -> impl Iterator<Item = Col> {
    (0..TILE * TILE).map(move |k| Col::new(t.body(), t.face(), t.i() * TILE + k % TILE, t.j() * TILE + k / TILE))
}

/// The water surface of column c in layers, and its floor: stored fluid (the top of the highest gap that holds any), else the
/// generated sea, else the lava generation keeps in its open gap (a volcano's lake).
fn surface(world: &World, g: &impl engine::liquid::Ground, c: Col) -> Option<(f32, f32, f32)> {
    match world.water.column(c) {
        // the highest gap's that holds any: a tunnel's water under the ground is drawn too
        Some(ns) => ns.filter(|n| n.water > 0).last().map(|n| (n.surface() as f32 / U as f32, n.floor as f32, if n.ceil == OPEN { f32::MAX } else { n.ceil as f32 })),
        None => {
            let (lo, hi) = g.generated(c);
            if lo < hi {
                return Some((hi as f32 / U as f32, lo as f32 / U as f32, f32::MAX));
            }
            open_other(g, c).map(|(lo, hi, _)| (hi as f32 / U as f32, lo as f32 / U as f32, f32::MAX))
        }
    }
}

/// `surface` of the columns an update asked already.
type Memo = std::cell::RefCell<Surfaces>;
pub type Surfaces = FxMap<Col, Option<(f32, f32, f32)>>;

/// What generation puts in tile t's columns and the two round it (`Near`), edits aside: water an edit touches is stored.
pub fn surfaces_round(bodies: &[std::sync::Arc<engine::world::Body>], time: f64, t: Col) -> Surfaces {
    use engine::liquid::Ground;
    let edits = FxMap::default();
    let g = engine::world::Solid::at(bodies, &edits, time);
    let n = bodies[t.body() as usize].n;
    let mut out = Surfaces::default();
    for (i, j) in (-2..TILE + 2).flat_map(|y| (-2..TILE + 2).map(move |x| (t.i() * TILE + x, t.j() * TILE + y))) {
        if (0..n).contains(&i) && (0..n).contains(&j) {
            let c = Col::new(t.body(), t.face(), i, j);
            let (lo, hi) = g.generated(c);
            out.insert(c, (lo < hi).then_some((hi as f32 / U as f32, lo as f32 / U as f32, f32::MAX)));
        }
    }
    out
}

/// `surface`, asked once an update (`Memo`).
fn surface_in(memo: &Memo, world: &World, g: &impl engine::liquid::Ground, c: Col) -> Option<(f32, f32, f32)> {
    if let Some(&s) = memo.borrow().get(&c) {
        return s;
    }
    let s = surface(world, g, c);
    memo.borrow_mut().insert(c, s);
    s
}

/// What a neighbour tile's mesh reads of column c of a tile (`stored`: it holds stored fluid), as a number: its
/// stored nodes' floors, ceilings, units and fluids; 1 for none in a stored tile; 0 for none.
fn edge_sig(world: &World, c: Col, stored: bool) -> u64 {
    match world.water.column(c) {
        Some(ns) => ns.fold(2, |h, n| (h ^ (n.floor as u64) ^ (n.ceil as u64) << 20 ^ (n.water as u64) << 40 ^ (n.kind as u64) << 58).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 2),
        None => stored as u64,
    }
}

/// The interval of another fluid generation keeps in column c's open gap (bottom, top, kind), if any.
fn open_other(g: &impl engine::liquid::Ground, c: Col) -> Option<(i64, i64, u8)> {
    let floor = g.gaps(c).last()?.0 as i64 * U;
    g.generated_other(c).into_iter().find(|w| w.0 == floor).map(|w| (w.0, w.1, w.3))
}

/// A quad's look in `info`'s bits 10.. (shader_water.wgsl `vs_water`), by the fluid on top of column c's open gap
/// (`data/fluids.toml`): a glowing one's light, 7 bits a channel over 0..4; another fluid than water its colour in the
/// same bits (over 0..1) and bit 31 set, drawn opaque in the sun as it is (oil); 0 for water.
fn glow(world: &World, g: &impl engine::liquid::Ground, c: Col) -> u32 {
    let k = match world.water.column(c) {
        Some(ns) => ns.filter(|n| n.water > 0).last().map(|n| n.kind),
        None => open_other(g, c).map(|w| w.2),
    };
    k.map_or(0, look)
}

/// A quad's look (`glow`) for fluid k: 0 for water.
fn look(k: u8) -> u32 {
    if k == engine::fluids::WATER {
        return 0;
    }
    let row = engine::fluids::FLUIDS.get(k);
    let q = |v: f32| ((v / 4.0 * 127.0).round() as u32).min(127);
    let bits = |l: [f32; 3]| (q(l[0]) | q(l[1]) << 7 | q(l[2]) << 14) << 10;
    // (the last bit of a tinted one's blue: whether a rainbow film spreads on it, as on crude oil; not on methane)
    if row.glows() { bits(row.light) } else { bits(row.colour.map(|v| v * 4.0)) & !(1 << 24) | ((row.name != "methane") as u32) << 24 | 1 << 31 }
}

/// What a neighbour's water, its surface at layer `level`, falls down to in stored column c: the dry floor of the gap there, or the
/// water that stands in it (under a higher pocket, the one `surface` shows: taken for dry, Europa's sea stood in walls 100 m high
/// round every crack with water in it, bug 2026-12-25_23-27-24); None where the column is solid there.
fn floor(world: &World, c: Col, level: f32) -> Option<f32> {
    world.water.column(c)?.find(|n| (n.floor as f32) < level && (n.ceil == OPEN || n.ceil as f32 > level)).map(|n| if n.water > 0 { n.surface() as f32 / U as f32 } else { n.floor as f32 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A column in the middle of a tile all on land, and its ground's top layer.
    fn on_dry_land(w: &World) -> (Col, i32) {
        use engine::liquid::Ground;
        let n = w.bodies[0].n / TILE;
        let g = w.ground();
        let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
        let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| dry(t)).expect("a dry tile");
        let c = Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8);
        (c, g.gaps(c).last().unwrap().0)
    }

    /// Water poured on land: the tile is meshed with a top per wet column and sides at its edge, and the move starts
    /// from what was shown. On a body with a mantle (ADR 0152) the GPU counts layers from the old floor
    /// (`frame::gpu_r0`), else a wet top is drawn `mantle` layers up, unseen.
    #[test]
    fn a_wet_tile_on_a_deep_body_is_meshed_in_the_gpus_layers() {
        let mut w = World::new(256, 512, 1);
        std::sync::Arc::get_mut(&mut std::sync::Arc::make_mut(&mut w.bodies)[0]).expect("one owner").mantle = 1280;
        let (c, floor) = on_dry_land(&w);
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        assert_eq!(m.all[0].cur, [(floor - 1280) as f32 + 0.5; 4]);
    }

    /// A sea under a roof meets the sea beside it though that column holds a pocket of water higher up too: no wall between them.
    #[test]
    fn water_under_a_higher_pocket_is_no_dry_shaft() {
        let mut w = World::new(256, 512, 1);
        let (c, floor) = on_dry_land(&w);
        let sea = |up: i32| (floor, floor + up, up as i64 * U);
        for (i, j) in (-4..5).flat_map(|i| (-4..5).map(move |j| (i, j))) {
            let mut gaps = vec![sea(20)];
            if (i, j) == (0, 0) {
                gaps = vec![sea(21), (floor + 30, floor + 34, 4 * U)];
            }
            w.water.set_column(&(Col::new(0, 2, c.i() + i, c.j() + j), gaps));
        }
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let near = |q: &&WQuad| ((q.i & 0xff_ffff) - c.i()).abs() <= 2 && ((q.j & 0xff_ffff) - c.j()).abs() <= 2;
        let walls: Vec<_> = m.all.iter().filter(near).filter(|q| (1..=4).contains(&(q.info >> 7 & 7)) && q.cur[0] - q.cur[2] > 10.0).map(|q| q.cur).collect();
        assert!(walls.is_empty(), "{walls:?}");
    }

    /// A far tile's coarse copy (ADR 0250) replaces the whole tile held: dropped, each cell one flat top FAR_CELL
    /// columns a side at its corner, in the GPU's layers and fluid look; an empty copy clears it.
    #[test]
    fn a_far_copy_replaces_the_whole_tile_with_a_top_a_cell() {
        let mut w = World::new(256, 512, 1);
        let (c, floor) = on_dry_land(&w);
        let t = c.tile();
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[t], 1.0);
        let lava = engine::fluids::FLUIDS.kind("lava").unwrap();
        // cell 6: the second row's third, columns 8.. and 4.. of the tile
        assert!(m.set_far(&mut w, t, &[(6, floor as f32 + 0.25, lava)]), "the whole tile was held");
        m.update(&w, &[t], 2.0);
        assert!(!w.water.wet(t), "and is dropped");
        assert_eq!(m.all.len(), 1, "one top: {:?}", m.all.iter().map(|q| (q.i, q.j, q.info >> 7 & 7)).collect::<Vec<_>>());
        let q = m.all[0];
        assert_eq!((q.i, q.j, q.info >> 7 & 7, q.cur), (t.i() * TILE + 8, t.j() * TILE + 4, FAR, [floor as f32 + 0.25; 4]));
        assert_eq!(q.info >> 10, look(lava) >> 10, "in lava's light");
        assert!(!m.set_far(&mut w, t, &[]));
        m.update(&w, &[t], 3.0);
        assert!(m.all.is_empty(), "an empty copy clears it");
        // near again (the review): the whole tile comes, then drains; the old far copy must not come back
        m.set_far(&mut w, t, &[(6, floor as f32 + 0.25, lava)]);
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        m.whole(t);
        m.update(&w, &[t], 4.0);
        w.water.set_tile(t, &[]);
        m.whole(t);
        m.update(&w, &[t], 5.0);
        assert!(m.all.is_empty(), "a drained whole tile shows nothing: {:?}", m.all.iter().map(|q| q.info >> 7 & 7).collect::<Vec<_>>());
    }

    /// The wind sea's cells land in their face's layer at (i, j), the direction as its cosine and sine (ADR 0255).
    #[test]
    fn the_sea_takes_a_cell_into_its_texel() {
        let mut sea = Sea::default();
        sea.take(2, 4, &[(2 * 16 + 3 * 4 + 1, [25, 31, 64])]);
        assert_eq!((sea.m(0), sea.m(2), sea.m(5)), (0, 4, 0), "only the body sent has a sea");
        let s = &sea.bodies[2];
        assert_eq!(s.texels.len(), 6 * 16);
        let t = s.texels[2 * 16 + 3 * 4 + 1];
        assert!(t[..2] == [25, 31] && (127..=128).contains(&t[2]) && t[3] == 255, "a quarter turn: along +j: {t:?}");
        assert_eq!(s.texels[0], [0, 0, 128, 128], "a cell never sent is calm");
    }

    /// ADR 0359: the waves' layer blocks go to the bodies with a sea, the nearest first, each keeping its block while
    /// it stays among them; a body's six layers are uploaded into its own block, again when it takes another.
    #[test]
    fn the_nearest_seas_hold_the_layer_blocks() {
        let mut sea = Sea::default();
        // bodies 0..50 have a sea, 50 none; body b at distance 100 - b, so 49 down to 8 are the 42 nearest seas
        for b in 0..50 {
            sea.take(b, 2, &[(0, [10, 20, 30])]);
        }
        let mut dist: Vec<f64> = (0..51).map(|b| 100.0 - b as f64).collect();
        sea.place(&dist, 42);
        let first: Vec<Option<u32>> = (0..51).map(|b| sea.layer(b)).collect();
        assert!((0..8).chain([50]).all(|b| first[b].is_none()), "the far seas and the sea-less body hold none: {first:?}");
        let mut held: Vec<u32> = (8..50).map(|b| first[b].expect("a near sea holds a block")).collect();
        assert!(held.iter().all(|l| l % 6 == 0 && *l < 6 * 42), "{held:?}");
        held.sort();
        held.dedup();
        assert_eq!(held.len(), 42, "each block once");
        assert_eq!(sea.blocks(), 42);
        let mut due = sea.due();
        due.sort();
        assert_eq!(due, (8..50).map(|b| (b, first[b].unwrap())).collect::<Vec<_>>(), "each uploads into its own block");
        assert!(sea.due().is_empty(), "once");
        sea.redo();
        assert_eq!(sea.due().len(), 42, "a new texture takes every sea that holds a block");
        // body 8 goes far, body 0 comes near: 0 takes 8's block, the rest keep theirs, and only 0 uploads
        (dist[8], dist[0]) = (1e9, 0.5);
        sea.place(&dist, 42);
        assert_eq!((sea.layer(0), sea.layer(8)), (first[8], None));
        assert!((9..50).all(|b| sea.layer(b) == first[b]), "the blocks that stay do not move");
        assert_eq!(sea.due(), vec![(0, first[8].unwrap())]);
        // a new cell of a held sea uploads it again; one of a sea without a block waits for one
        sea.take(20, 2, &[(1, [1, 2, 3])]);
        sea.take(8, 2, &[(1, [1, 2, 3])]);
        assert_eq!(sea.due(), vec![(20, first[20].unwrap())]);
    }

    /// Oil on water (liquids.md step 4): the column's top is the stack's, drawn in oil's own colour (bit 31 and its
    /// colour in the glow bits); water alone carries none of them.
    #[test]
    fn oil_on_water_is_meshed_at_the_stacks_top_in_its_colour() {
        let mut w = World::new(256, 512, 1);
        let (c, floor) = on_dry_land(&w);
        let oil = engine::fluids::FLUIDS.kind("oil").unwrap();
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2), (floor, OPEN, engine::liquid::pack(oil, U / 4))]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let top = m.all.iter().find(|q| q.info >> 7 & 7 == 0).unwrap();
        assert_eq!(top.cur, [floor as f32 + 0.75; 4], "the oil's top");
        let col = engine::fluids::FLUIDS.get(oil).colour.map(|v| (v * 127.0).round() as u32);
        assert_eq!((top.info >> 31, top.info >> 10 & 0x1F_FFFF), (1, col[0] | col[1] << 7 | (col[2] | 1) << 14), "drawn in its colour, blue's last bit saying it is no methane");
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        m.update(&w, &[c.tile()], 2.0);
        assert_eq!(m.all[0].info >> 10, 0, "water alone: no look bits");
    }

    /// Water in a tunnel under ground (closed gap, dry open one over it) is drawn at its own surface; the mesh drew
    /// only open gaps, so water placed in a dug tunnel vanished (F9 2026-11-26_14-48-38).
    #[test]
    fn water_in_a_closed_gap_under_the_ground_is_meshed() {
        let mut w = World::new(256, 512, 1);
        let (c, floor) = on_dry_land(&w);
        w.water.set_column(&(c, vec![(floor - 12, floor - 6, U / 2), (floor, OPEN, 0)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let top = m.all.iter().find(|q| q.info >> 7 & 7 == 0).expect("the tunnel's water has a top");
        assert_eq!(top.cur, [(floor - 12) as f32 + 0.5; 4]);
        // beside it a dry tunnel whose floor is lower: the water's front has a side down to that floor, not to the
        // neighbour's open floor over it (the review of the fix)
        let d = Col::new(0, 2, c.i() + 1, c.j());
        w.water.set_column(&(d, vec![(floor - 14, floor - 6, 0), (floor, OPEN, 0)]));
        m.update(&w, &[c.tile()], 2.0);
        let side = m.all.iter().find(|q| q.info >> 7 & 7 == 2).expect("a side toward the lower tunnel");
        assert_eq!(side.cur[2], (floor - 14) as f32);
    }

    /// Water a player dug into in a cave, or built a roof over, mirrored the blue sky with ray tracing off: its quads say that a
    /// roof is over it. Not those at the rim, nor what lies under a plank bridge or glass.
    #[test]
    fn water_in_under_a_roof_says_so() {
        let (stone, glass) = (engine::blocks::BLOCKS.id("granite"), engine::blocks::BLOCKS.id("glass"));
        // a pool over the whole tile and two columns round it, wet where `wet` says, a wall where it doesn't
        let dark = |roof: &dyn Fn(i32, i32) -> Option<u16>, wet: &dyn Fn(i32, i32) -> bool| {
            let mut w = World::new(256, 512, 1);
            let (c, floor) = on_dry_land(&w);
            let t = c.tile();
            for (x, y) in (-2..TILE + 2).flat_map(|x| (-2..TILE + 2).map(move |y| (x, y))) {
                let c = Col::new(0, 2, t.i() * TILE + x, t.j() * TILE + y);
                let ceil = roof(x, y).map_or(OPEN, |m| {
                    w.set_block(engine::world::Block { body: 0, face: 2, pos: glam::IVec3::new(c.i(), c.j(), floor + 4) }, m);
                    floor + 4
                });
                w.water.set_column(&(c, if wet(x, y) { vec![(floor, ceil, U)] } else { vec![(floor + 5, OPEN, 0)] }));
            }
            let mut m = WaterMesh::default();
            m.update(&w, &[t], 1.0);
            assert!(m.all.iter().all(|q| q.i >> 24 & 7 <= 4), "the part is still told");
            let at = |q: &WQuad| ((q.i & 0xff_ffff) - t.i() * TILE, q.j - t.j() * TILE);
            m.all.iter().filter(|q| q.i >> 24 & ROOFED != 0).map(at).collect::<std::collections::BTreeSet<_>>()
        };
        let all = (TILE * TILE) as usize;
        assert!(dark(&|_, _| None, &|_, _| true).is_empty(), "an open pool");
        assert_eq!(dark(&|_, _| Some(stone), &|_, _| true).len(), all, "a hall's");
        assert!(dark(&|_, _| Some(glass), &|_, _| true).is_empty(), "under glass");
        assert!(dark(&|x, _| (3..5).contains(&x).then_some(stone), &|_, _| true).is_empty(), "under a bridge");
        let half = dark(&|x, _| (x < 5).then_some(stone), &|_, _| true);
        assert!(half.contains(&(2, 4)) && !half.contains(&(3, 4)) && !half.contains(&(6, 4)), "dark from two in: {half:?}");
        let house = dark(&|x, _| (x < 5).then_some(stone), &|x, _| x != 4);
        assert!(house.contains(&(3, 4)) && !house.contains(&(5, 4)), "a wall keeps the sky out: {house:?}");
    }

    /// A lake column beside a shore column whose open gap is dry and whose cave under it holds water: the shore stands
    /// over the lake, so no side is drawn down to the cave's water (the review of the fix: a false fall and its spray).
    #[test]
    fn water_in_a_cave_under_a_shore_is_not_the_lakes_neighbour() {
        let mut w = World::new(256, 512, 1);
        let (c, floor) = on_dry_land(&w);
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        let d = Col::new(0, 2, c.i() + 1, c.j());
        w.water.set_column(&(d, vec![(floor - 20, floor - 14, U / 2), (floor + 3, OPEN, 0)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let sides: Vec<_> = m.all.iter().filter(|q| q.info >> 7 & 7 == 2 && q.i == c.i()).map(|q| q.cur).collect();
        assert!(sides.is_empty(), "no side from the lake down to the cave: {sides:?}");
    }

    #[test]
    fn a_wet_tile_is_meshed_with_tops_and_sides() {
        let mut w = World::new(256, 512, 1);
        let (c, floor) = on_dry_land(&w);
        w.water.set_column(&(c, vec![(floor, OPEN, U / 2)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let tops = m.all.iter().filter(|q| q.info >> 7 == 0).count();
        let sides = m.all.iter().filter(|q| q.info >> 7 != 0).count();
        assert_eq!(tops, 1);
        assert_eq!(sides, 0, "unstored dry land around it is higher, or it would have flowed there");
        let top = m.all[0];
        assert_eq!(top.cur, [floor as f32 + 0.5; 4]);
        // it drains to a quarter: the move starts at the half that was shown
        w.water.set_column(&(c, vec![(floor, OPEN, U / 4)]));
        m.update(&w, &[c.tile()], 1.01);
        let top = m.all[0];
        assert_eq!((top.prev[0], top.cur[0], top.t0), (floor as f32 + 0.5, floor as f32 + 0.25, 1.01));
        // a stored dry neighbour lower down gets a side over it
        let d = Col::new(0, 2, c.i() + 1, c.j());
        w.water.set_column(&(d, vec![(floor - 2, OPEN, 0)]));
        m.update(&w, &[c.tile()], 2.0);
        let side = m.all.iter().find(|q| q.info >> 7 == 2).unwrap_or_else(|| panic!("a side toward +i: {:?}", m.all.iter().map(|q| (q.i, q.j, q.info, q.cur)).collect::<Vec<_>>()));
        assert_eq!(side.cur[2], (floor - 2) as f32);
        // dry again: nothing is drawn
        w.water.set_tile(c.tile(), &[]);
        m.update(&w, &[c.tile()], 3.0);
        assert!(m.all.is_empty());
    }

    /// The film the sim leaves on a ledge (`liquid::water_runs_off_a_ledge`; bug 2026-11-28_22-36-24: 2 units on a
    /// block's top for days) is not drawn, no fall and no spray. A puddle is a body of water, not a stain (the developer,
    /// 2026-12-07: "super thin"): `THICK` over its floor, its edge `EDGE` of that, with a front down to the ground.
    #[test]
    fn a_film_on_a_ledge_is_not_drawn_and_a_puddle_has_a_body() {
        let mut w = World::new(256, 512, 1);
        let (c, floor) = on_dry_land(&w);
        let m0 = w.bodies[0].mantle as f32;
        w.water.set_column(&(c, vec![(floor, OPEN, 2)]));
        for (i, j, f) in [(1, 0, floor - 3), (-1, 0, floor), (0, 1, floor), (0, -1, floor)] {
            w.water.set_column(&(Col::new(0, 2, c.i() + i, c.j() + j), vec![(f, OPEN, 0)]));
        }
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        assert!(m.all.is_empty(), "a film of 2 units is drawn");
        w.water.set_column(&(c, vec![(floor, OPEN, U / 16)]));
        w.water.set_column(&(Col::new(0, 2, c.i() + 1, c.j()), vec![(floor, OPEN, 0)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        let over = |q: &WQuad| q.cur.map(|h| h + m0 - floor as f32);
        let top: Vec<_> = m.all.iter().filter(|q| q.info >> 7 & 7 == 0).collect();
        assert_eq!(top.len(), 4);
        for mut h in top.into_iter().map(over) {
            h.sort_by(f32::total_cmp);
            assert!((h[3] - THICK).abs() < 1e-3 && h[..3].iter().all(|h| (h - THICK * EDGE).abs() < 1e-3), "a puddle drawn at {h:?} over its floor");
        }
        let sides: Vec<_> = m.all.iter().filter(|q| q.info >> 7 & 7 != 0).collect();
        assert_eq!(sides.len(), 8, "a front of two halves on every side");
        for q in sides {
            let h = over(q);
            assert!(q.flow == [0; 4] && (h[0] - THICK * EDGE).abs() < 1e-3 && h[2].abs() < 1e-3 && h[3].abs() < 1e-3, "its front {h:?}");
        }
        // more beside it is one sheet: no wall between them (the review's)
        w.water.set_column(&(Col::new(0, 2, c.i() - 1, c.j()), vec![(floor, OPEN, U / 16)]));
        let mut m = WaterMesh::default();
        m.update(&w, &[c.tile()], 1.0);
        assert!(!m.all.iter().any(|q| q.i & 0xff_ffff == c.i() && q.j == c.j() && q.info >> 7 & 7 == 1), "a wall inside a sheet");
        let edge = m.all.iter().find(|q| q.i == c.i() | 1 << 24 && q.j == c.j() && q.info >> 7 & 7 == 0).unwrap().cur[3] + m0 - floor as f32;
        assert!((edge - THICK).abs() < 1e-3, "the two meet on their edge, at {edge}");
    }

    /// Settling water is one surface (2026-12-07): where two columns' water meets they draw the same height at every
    /// shared point; where one falls past the other, the sheet between starts at its edge and ends at the other's, so
    /// no slit opens. A level step flows downhill.
    #[test]
    fn settling_water_is_one_surface_without_slits() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let (t, floor) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| dry(t)).expect("a dry tile");
            (t, g.gaps(Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8)).last().unwrap().0)
        };
        let (mut seed, mut falls, mut meets) = (1u32, 0, 0);
        let mut rnd = |n: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) % n
        };
        for c in tile_cols(t) {
            let units = [0, 2, U / 8, U / 2, U, 2 * U][rnd(6) as usize] + rnd(400) as i64;
            w.water.set_column(&(c, vec![(floor + rnd(3) as i32, OPEN, if units < 400 { 0 } else { units })]));
        }
        let mut m = WaterMesh::default();
        m.update(&w, &[t], 1.0);
        // each column's height at the ends of the halves of its edges: (column, edge, point along it)
        let mut top: std::collections::HashMap<(i32, i32, i32, i32), f32> = Default::default();
        for q in m.all.iter().filter(|q| q.info >> 7 & 7 == 0) {
            let (part, i) = (q.i >> 24, q.i & 0xff_ffff);
            let (o, k) = if part == 0 { ((0, 0), 2) } else { (((part - 1) & 1, (part - 1) >> 1), 1) };
            for ((a, b), h) in [(0, 0), (k, 0), (k, k), (0, k)].into_iter().zip(q.cur) {
                top.insert((i, q.j, o.0 + a, o.1 + b), h);
            }
        }
        // (a whole quad's edge middles lie on its edges)
        let at = |i: i32, j: i32, a: i32, b: i32| top.get(&(i, j, a, b)).copied().or_else(|| if b == 1 { Some((top.get(&(i, j, a, 0))? + top.get(&(i, j, a, 2))?) * 0.5) } else { None });
        for c in tile_cols(t).filter(|c| c.i() < t.i() * TILE + TILE - 1) {
            let of = |c: Col| w.water.column(c).unwrap().last().map(|n| (n.floor as f32, n.surface() as f32 / U as f32)).unwrap();
            let d = Col::new(0, 2, c.i() + 1, c.j());
            let ((fa, ha), (fb, hb)) = (of(c), of(d));
            if ha - fa < FILM || hb - fb < FILM {
                continue;
            }
            for b in 0..3 {
                let (x, y) = (at(c.i(), c.j(), 2, b).unwrap(), at(d.i(), d.j(), 0, b).unwrap());
                if ha.min(hb) > fa.max(fb) {
                    meets += 1;
                    assert!((x - y).abs() <= 2.0 * FLAT, "a slit between {c:?} and its neighbour at {b}: {x} and {y}");
                } else {
                    let (hi, kind, up) = if ha > hb { (c, 2, (x, y)) } else { (d, 1, (y, x)) };
                    let half = if b == 2 { 2 } else { 1 };
                    let Some(q) = m.all.iter().find(|q| (q.i, q.j, q.info >> 7 & 7) == (hi.i() | half << 24, hi.j(), kind)) else {
                        panic!("no sheet from {hi:?}");
                    };
                    falls += 1;
                    let e = (b != 0) as usize;
                    assert!((q.cur[e] - up.0).abs() <= 2.0 * FLAT && (q.cur[2 + e] - up.1.min(up.0)).abs() <= 2.0 * FLAT, "the sheet {:?} between {up:?}", q.cur);
                }
            }
        }
        assert!(meets > 50 && falls > 20, "{meets} points met, {falls} fell");
        // a slope down +i: it runs that way; level, it stands
        for (drop, runs) in [(U / 16, true), (0, false)] {
            for c in tile_cols(t) {
                w.water.set_column(&(c, vec![(floor, OPEN, 2 * U - (c.i() - t.i() * TILE) as i64 * drop)]));
            }
            m.update(&w, &[t], 2.0);
            let q = m.all.iter().find(|q| q.i & 0xff_ffff == t.i() * TILE + 8 && q.j == t.j() * TILE + 8).unwrap();
            let (fi, fj) = ((q.flow[0] & 0xffff) as u16 as i16, (q.flow[0] >> 16) as u16 as i16);
            assert!((fi > 1000) == runs && fj == 0, "drop {drop}: flows {fi}, {fj}");
        }
    }

    /// Where two tiles meet, water is one surface whichever changed: after a change sent for one tile, every quad of
    /// both draws what both draw when meshed again (heights, slope, flow), so no seam opens and ripples run across.
    #[test]
    fn a_change_in_one_tile_leaves_no_seam_with_its_neighbour() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let (t, u, floor) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| t.i() + 1 < n && dry(t) && dry(Col::new(0, 2, t.i() + 1, t.j()))).expect("two dry tiles");
            let floor = g.gaps(Col::new(0, 2, t.i() * TILE + TILE - 1, t.j() * TILE + 8)).last().unwrap().0;
            (t, Col::new(0, 2, t.i() + 1, t.j()), floor)
        };
        let mut seed = 7u32;
        let mut rnd = |n: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) % n
        };
        // a slope down +i over both, and some columns of u a little off it
        let fill = |w: &mut World, c: Col, extra: i64| w.water.set_column(&(c, vec![(floor, OPEN, 3 * U - (c.i() - t.i() * TILE) as i64 * U / 32 + extra)]));
        for c in tile_cols(t).chain(tile_cols(u)) {
            fill(&mut w, c, 0);
        }
        // (the reference meshes both tiles at every update: the same moves under way)
        let (mut m, mut both) = (WaterMesh::default(), WaterMesh::default());
        m.update(&w, &[t, u], 1.0);
        both.update(&w, &[t, u], 1.0);
        // each top's corners by column and point (a whole top's or a quarter's: one may be split while the other moves)
        // and each sheet by its place: what it draws now
        let points = |m: &WaterMesh| {
            let mut out: FxMap<(i32, i32, u32, i32, i32), ([f32; 1], [u32; 1], [u32; 1])> = FxMap::default();
            for q in &m.all {
                let (part, i, kind) = (q.i >> 24, q.i & 0xff_ffff, q.info >> 7 & 7);
                if kind != 0 {
                    for k in 0..4 {
                        out.insert((i, q.j, kind, part, k), ([q.cur[k as usize]], [q.slope[k as usize]], [q.flow[k as usize]]));
                    }
                    continue;
                }
                let (o, k) = if part == 0 { ((0, 0), 2) } else { (((part - 1) & 1, (part - 1) >> 1), 1) };
                for (e, (a, b)) in [(0, 0), (k, 0), (k, k), (0, k)].into_iter().enumerate() {
                    out.insert((i, q.j, 0, o.0 + a, o.1 + b), ([q.cur[e]], [q.slope[e]], [q.flow[e]]));
                }
            }
            out
        };
        for round in 0..20 {
            // u's columns change, the server sends u alone
            for _ in 0..12 {
                let c = Col::new(0, 2, u.i() * TILE + rnd(3) as i32, u.j() * TILE + rnd(TILE as u32) as i32);
                fill(&mut w, c, rnd(U as u32 / 4) as i64);
            }
            let now = 2.0 + round as f32;
            m.update(&w, &[u], now);
            both.update(&w, &[t, u], now);
            let (got, want) = (points(&m), points(&both));
            let mut met = 0;
            for (k, v) in &got {
                let Some(w) = want.get(k) else { continue };
                met += 1;
                let tile = if k.0 < u.i() * TILE { "t" } else { "u" };
                assert_eq!(v, w, "round {round}: column {} {} kind {} point {} {} of {tile}", k.0, k.1, k.2, k.3, k.4);
            }
            assert!(met > 1000, "round {round}: {met} points compared");
            // (a top may be split in one and whole in the other while it moves; a sheet or front is in both or neither)
            let sheets = |p: &FxMap<(i32, i32, u32, i32, i32), _>| p.keys().filter(|k| k.2 != 0).copied().collect::<std::collections::BTreeSet<_>>();
            assert_eq!(sheets(&got), sheets(&want), "round {round}: the same sheets");
        }
    }

    /// No slit opens while water moves: when a front takes the next column its old front stays, from where it stood down
    /// to nothing, and a far lake that comes whole stands at its level at once, not up from its bed.
    #[test]
    fn a_front_stays_closed_while_it_moves_and_a_far_lake_keeps_its_level() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let (t, floor) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).find(|&t| dry(t)).expect("a dry tile");
            (t, g.gaps(Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8)).last().unwrap().0)
        };
        for c in tile_cols(t) {
            w.water.set_column(&(c, vec![(floor, OPEN, if c.i() <= t.i() * TILE + 8 { U } else { 0 })]));
        }
        let mut m = WaterMesh::default();
        m.update(&w, &[t], 1.0);
        let c = Col::new(0, 2, t.i() * TILE + 9, t.j() * TILE + 8);
        w.water.set_column(&(c, vec![(floor, OPEN, U)]));
        m.update(&w, &[t], 2.0);
        let front: Vec<&WQuad> = m.all.iter().filter(|q| (q.i & 0xff_ffff, q.j, q.info >> 7 & 7) == (c.i() - 1, c.j(), 2)).collect();
        assert_eq!(front.len(), 2, "both halves of the old front");
        for q in front {
            assert!(q.prev[0] - q.prev[2] > 0.5 && q.cur[0] == q.cur[2] && q.cur[1] == q.cur[3], "{:?} to {:?}", q.prev, q.cur);
        }
        // the same tile far off, then whole
        let mut m = WaterMesh::default();
        let cols: Vec<_> = tile_cols(t).map(|c| (c, vec![(floor, OPEN, 4 * U)])).collect();
        m.set_far(&mut w, t, &[(0, floor as f32 + 4.0, engine::fluids::WATER)]);
        m.update(&w, &[t], 3.0);
        assert_eq!(m.all.len(), 1, "its coarse cell");
        cols.iter().for_each(|c| w.water.set_column(c));
        m.whole(t);
        m.update(&w, &[t], 4.0);
        assert!(m.all.iter().all(|q| q.info >> 7 & 7 != 0 || q.prev == q.cur), "it rises from its bed");
    }

    /// A re-meshed tile with as many quads as before is rewritten in place, its range alone to upload; any
    /// sequence of updates leaves `all` holding the quads of the full rebuild (the reference: every tile's).
    #[test]
    fn a_remeshed_tile_of_the_same_size_is_rewritten_in_place() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let cols: Vec<(Col, i32)> = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let ts: Vec<Col> = (0..n * n).map(|k| Col::new(0, 2, k % n, k / n)).filter(|&t| dry(t)).step_by(3).take(3).collect();
            ts.iter().map(|t| Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8)).map(|c| (c, g.gaps(c).last().unwrap().0)).collect()
        };
        assert_eq!(cols.len(), 3);
        let bytes = |v: &mut dyn Iterator<Item = &WQuad>| {
            let mut v: Vec<Vec<u8>> = v.map(|q| bytemuck::bytes_of(q).to_vec()).collect();
            v.sort();
            v
        };
        let check = |m: &WaterMesh, step: &str| assert_eq!(bytes(&mut m.all.iter()), bytes(&mut m.tiles.values().flatten()), "{step}");
        let mut m = WaterMesh::default();
        for (c, f) in &cols {
            w.water.set_column(&(*c, vec![(*f, OPEN, U / 2)]));
        }
        m.update(&w, &cols.iter().map(|c| c.0.tile()).collect::<Vec<_>>(), 1.0);
        check(&m, "three new tiles");
        assert!(m.changed);
        // the same quads, other heights: in place
        let same = |m: &mut WaterMesh, w: &mut World, k: usize, water: i64, now: f32| {
            let (c, f) = cols[k];
            w.water.set_column(&(c, vec![(f, OPEN, water)]));
            m.changed = false;
            m.dirty.clear();
            m.update(w, &[c.tile()], now);
            assert!(!m.changed && !m.dirty.is_empty(), "tile {k}: rebuilt");
            let want = f as f32 + (water as f32 / U as f32).max(THICK);
            let got: Vec<f32> = m.dirty.iter().flat_map(|r| m.all[r.clone()].iter().map(|q| q.cur[0])).collect();
            // (a wet neighbour of its tile is re-meshed too)
            assert!(got.iter().any(|h| (h - want).abs() < 1e-3), "tile {k}: another range, tops at {got:?}, not {want}");
        };
        same(&mut m, &mut w, 1, U / 4, 1.1);
        check(&m, "tile 1 drained");
        // a stored dry neighbour lower down adds a side: rebuilt
        let (c0, f0) = cols[0];
        w.water.set_column(&(Col::new(0, 2, c0.i() + 1, c0.j()), vec![(f0 - 2, OPEN, 0)]));
        m.update(&w, &[c0.tile()], 1.2);
        assert!(m.changed);
        check(&m, "a side added");
        same(&mut m, &mut w, 2, U / 3, 1.3);
        check(&m, "tile 2 drained");
        same(&mut m, &mut w, 1, U / 8, 1.4);
        check(&m, "tile 1 again");
        w.water.set_tile(c0.tile(), &[]);
        m.update(&w, &[c0.tile()], 1.5);
        check(&m, "tile 0 dry");
        assert_eq!(m.all.len(), 2);
    }

    /// A tile whose border columns did not change is meshed alone, its neighbours reading only those (a flowing scar
    /// pool's 3 tiles a tick meshed 27, 67 ms a frame; docs/perf-debt.md); quads equal a fresh mesh of every tile.
    #[test]
    fn a_tile_changed_inside_is_meshed_alone() {
        use engine::liquid::Ground;
        let mut w = World::new(256, 512, 1);
        let n = w.bodies[0].n / TILE;
        let (t, u, f) = {
            let g = w.ground();
            let dry = |t: Col| tile_cols(t).all(|c| { let (lo, hi) = g.generated(c); lo >= hi });
            let t = (0..n * (n - 1)).map(|k| Col::new(0, 2, k % (n - 1), k / (n - 1))).find(|&t| dry(t) && dry(Col::new(0, 2, t.i() + 1, t.j()))).expect("two dry tiles");
            let c = Col::new(0, 2, t.i() * TILE + 8, t.j() * TILE + 8);
            (t, Col::new(0, 2, t.i() + 1, t.j()), g.gaps(c).last().unwrap().0)
        };
        let at = |t: Col, i: i32| Col::new(0, 2, t.i() * TILE + i, t.j() * TILE + 8);
        let pour = |w: &mut World, c: Col, water: i64| {
            let floor = w.ground().gaps(c).last().unwrap().0;
            w.water.set_column(&(c, vec![(floor, OPEN, water)]));
        };
        let _ = f;
        pour(&mut w, at(t, 8), U / 2);
        pour(&mut w, at(t, TILE - 1), U / 2);
        pour(&mut w, at(u, 0), U / 2);
        let mut m = WaterMesh::default();
        m.update(&w, &[t, u], 1.0);
        let quads = |m: &WaterMesh| {
            let mut v: Vec<(i32, i32, u32, [u32; 4])> = m.tiles.values().flatten().map(|q| (q.i, q.j, q.info, q.cur.map(f32::to_bits))).collect();
            v.sort();
            v
        };
        let fresh = |w: &World| {
            let mut r = WaterMesh::default();
            r.update(w, &[t, u], 1.0);
            quads(&r)
        };
        // inside: t alone
        pour(&mut w, at(t, 8), U / 4);
        m.meshed = 0;
        m.update(&w, &[t], 1.1);
        assert_eq!(m.meshed, 1, "tiles meshed for a change inside one");
        assert_eq!(quads(&m), fresh(&w), "inside");
        // on its border with u: both
        pour(&mut w, at(t, TILE - 1), U / 4);
        m.meshed = 0;
        m.update(&w, &[t], 1.2);
        assert_eq!(m.meshed, 2, "tiles meshed for a change on the border");
        assert_eq!(quads(&m), fresh(&w), "the border");
    }
}
