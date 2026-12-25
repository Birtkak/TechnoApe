//! Body: column heights and plants, layers, directions, height tiles and chunk bounds.
use crate::same::Same;
use super::*;

/// From this level of far chunks up (8 m cells) a forest's canopy is its ground's top block, not a raised column:
/// a crown is lower than a cell is tall (bug 2026-11-29_15-19-14).
pub const FLAT_CANOPY: u8 = 3;

/// Built tiles that reached over their footprint's ceiling estimate (`Ceiling::raise`), for the tests and gauges.
pub static CEILING_RAISED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Far colour (ADR 0352; `farcolour=0` turns it off; prototypes/far-colour): from `FLAT_CANOPY` up a cell under trees
/// stays its ground and carries its canopy: how many of sixteen points lie under leaves, and the commonest of those
/// leaves. The renderer mixes ground and leaves by that cover. Its ground is its biome's commonest block, the next's
/// share beside it (`biomes::Biome::top_far`, `far_patch`).
// shortcut: one switch for the process, read when a far tile is built; a setting or the only rule once it is chosen
pub static FAR_COVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// the slow path the wet cover cell's skip is held to: its sixteen points asked anyway (a thread's own, as tests run
// side by side)
#[cfg(test)]
thread_local! { pub(super) static COVER_ASKS_WET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
// the slow path the laid trees are held to: every column and point asks for its own plants
#[cfg(test)]
thread_local! { pub(super) static ASKS_EACH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// A tile's trees laid into it, each crown built once (a column at a time built it for every column under it, most of
/// a far forest's job): the blocks over each place of a square, as a list a place.
struct Laid {
    side: i32,
    /// the first of each place's blocks in `blocks` (`NONE`: no plant)
    first: Vec<u32>,
    /// layer, block, wood, the next of that place
    blocks: Vec<(i32, u16, bool, u32)>,
}
impl Laid {
    const NONE: u32 = u32::MAX;
    fn new(side: i32) -> Self {
        Laid { side, first: vec![Self::NONE; (side * side) as usize], blocks: Vec::new() }
    }
    /// The first plant at a layer keeps it unless a later one is wood over its leaves, as in `plants_with`.
    fn put(&mut self, x: i32, y: i32, z: i32, m: u16, wood: bool) {
        let at = (x + y * self.side) as usize;
        let mut k = self.first[at];
        while k != Self::NONE {
            let o = &mut self.blocks[k as usize];
            if o.0 == z {
                if wood && !o.2 {
                    (o.1, o.2) = (m, wood);
                }
                return;
            }
            k = o.3;
        }
        self.blocks.push((z, m, wood, self.first[at]));
        self.first[at] = self.blocks.len() as u32 - 1;
    }
    /// The blocks over a place, by layer.
    fn over(&self, x: i32, y: i32, out: &mut Vec<(i32, u16)>) {
        out.clear();
        let mut k = self.first[(x + y * self.side) as usize];
        while k != Self::NONE {
            let o = self.blocks[k as usize];
            out.push((o.0, o.1));
            k = o.3;
        }
        out.sort_unstable_by_key(|o| o.0);
    }
    /// The highest block over a place.
    fn top(&self, x: i32, y: i32) -> Option<(i32, u16)> {
        let mut k = self.first[(x + y * self.side) as usize];
        let mut best: Option<(i32, u16)> = None;
        while k != Self::NONE {
            let o = self.blocks[k as usize];
            if best.is_none_or(|b| o.0 > b.0) {
                best = Some((o.0, o.1));
            }
            k = o.3;
        }
        best
    }
}

impl Body {
    /// The surface radius at face point (i, j) in columns, as level 0 makes it.
    pub fn ground_r(&self, face: usize, i: f64, j: f64) -> f64 {
        self.height_at(face, i, j, self.dir(face, i, j), 0)
    }
    /// The first generated air layer over a surface at radius h: `material`'s own test.
    pub fn first_air(&self, h: f64) -> i32 {
        // (a height of no number, a NaN or an infinity from a direction gone bad, is never under the air: climbed
        // for billions of layers it hung the server)
        if !h.is_finite() {
            return 0;
        }
        let mut z = ((self.layer_of(h) - 0.5).floor() as i32 + 1).max(0);
        while z > 0 && material(h - self.layer_r(z as f64 - 0.5), &self.ground) == AIR {
            z -= 1;
        }
        while z < self.layers && material(h - self.layer_r(z as f64 + 0.5), &self.ground) != AIR {
            z += 1;
        }
        z
    }
    /// The plant blocks over level-0 column (i, j) of `face`, (layer, block) by layer, from the candidate spots
    /// (face, cx, cy) `cand` gives (`candidate`, or a cache of it): the one function the mesher, physics and the
    /// water read plants through (ADR 0043). Where two plants meet, the first in spot order wins, wood over
    /// leaves. Near a seam the next face's trees reach over it, in their own face's grid (ADR 0100).
    pub fn plants_with(&self, face: usize, i: i32, j: i32, cand: &mut impl FnMut(usize, i32, i32) -> Option<Foot>) -> Vec<(i32, u16)> {
        if let Some(c) = &self.city {
            let (mut out, z0) = (Vec::new(), self.first_air(self.col_height(face as u8, i, j)));
            c.over(face as u8, i, j, 1, z0, |z, m| out.push((z, m)));
            return out;
        }
        let mut out: Vec<(i32, u16, bool)> = Vec::new();
        self.feet_over(face, i, j, cand, |f, p, dx, dz| {
            p.column(f.h, f.v, dx, dz, |z, (m, wood)| match out.iter_mut().find(|o| o.0 == f.z + z) {
                Some(o) => {
                    if wood && !o.2 {
                        *o = (f.z + z, m, wood);
                    }
                }
                None => out.push((f.z + z, m, wood)),
            });
        });
        if let Some((z, m)) = self.ice_sheet(face, i, j) {
            out.push((z, m, false));
        }
        out.sort_unstable_by_key(|o| o.0);
        out.into_iter().map(|o| (o.0, o.1)).collect()
    }
    /// The sheet on the sea or a lake of level-0 column (i, j) (ADR 0107): its water's top layer and its block
    /// where the column's biome is ice and the water stands over the ground, None elsewhere (a river runs open).
    /// The sheet fills the layer the surface lies in, an eighth of a block proud of the sea; its block is the ice
    /// biome's top as on land (snow, patches of bare ice), so the cap reads white from orbit.
    pub(crate) fn ice_sheet(&self, face: usize, i: i32, j: i32) -> Option<(i32, u16)> {
        // a melted sea's lava crusts over by the melt's clock (ADR 0437): a sheet of glowing crust, then of cold rock
        if let Some((sea, stage)) = self.lava_sea(face as u8, i, j) {
            let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
            let z = sea.floor() as i32;
            let d = self.dir(face, ci, cj);
            return (stage > MAGMA && self.height_at(face, ci, cj, d, 0) < self.layer_r(z as f64)).then(|| (z, self.crust(stage, d)));
        }
        let b = self.baked.as_ref()?;
        // maps before the caps (and Luna's) keep their ground to the bit: no sheet on an old map's icy lakes
        if !(7..100).contains(&b.map.version) {
            return None;
        }
        let s = b.map.m as f64 / self.n as f64;
        let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
        // most columns: no ice cell within the biome's jitter
        let ice = |di: f64, dj: f64| {
            let (x, y) = self.map_xy(s, ci + di, cj + dj);
            b.map.biome(face, x, y) == crate::bake::life::ICE
        };
        if !(ice(-JITTER, -JITTER) || ice(JITTER, -JITTER) || ice(-JITTER, JITTER) || ice(JITTER, JITTER) || ice(0.0, 0.0)) {
            return None;
        }
        let d = self.dir(face, ci, cj);
        let (x, y) = self.jittered(b, ci, cj, d);
        let (mx, my) = self.map_xy(s, x, y);
        if b.map.biome(face, mx, my) != crate::bake::life::ICE || self.melt(d).is_some() {
            return None;
        }
        let (top, _, river) = self.water_at(face as u8, i, j)?;
        let z = top.floor() as i32;
        if river.is_some() || self.height_at(face, ci, cj, d, 0) >= self.layer_r(z as f64) {
            return None;
        }
        // the patches' roll of `ground_biome_at`
        let cell = ((x / PATCH).floor() as i64 as u64) ^ ((y / PATCH).floor() as i64 as u64).wrapping_mul(0x9e3779b97f4a7c15);
        let roll = unit(mix(b.seed ^ cell ^ (face as u64) << 56));
        Some((z, ROWS.biomes[crate::bake::life::ICE as usize].top(roll, 0.0)))
    }
    /// The highest of `plants_with`'s plant blocks, `plants_with(..).last()` to the bit leaving out the ice sheet (the
    /// test keeps that as its reference; the far tiles ask `ice_sheet` themselves): each plant's column is walked down
    /// from its top and stops at its first block (ADR 0102).
    pub fn plant_top_with(&self, face: usize, i: i32, j: i32, cand: &mut impl FnMut(usize, i32, i32) -> Option<Foot>) -> Option<(i32, u16)> {
        let mut best: Option<(i32, u16, bool)> = None;
        self.feet_over(face, i, j, cand, |f, p, dx, dz| {
            // (a corner of the square outside the round reach has no block: no crown built for it)
            if (dx * dx + dz * dz) as f32 > (p.radius * p.radius) as f32 + 0.5 {
                return;
            }
            let crown = p.shape_of(f.h, f.v);
            if let Some((z, (m, wood))) = (0..=f.h).rev().find_map(|z| p.cell(&crown, f.h, f.v, dx, dz, z).map(|b| (f.z + z, b))) {
                // the first plant at a layer keeps it unless a later one is wood over its leaves, as in `plants_with`
                if best.is_none_or(|o| z > o.0 || z == o.0 && wood && !o.2) {
                    best = Some((z, m, wood));
                }
            }
        });
        best.map(|o| (o.0, o.1))
    }
    /// Each plant (its foot, row and the column's offset from its trunk) whose square reaches level-0 column
    /// (i, j) of `face`, in spot order: `plants_with`'s walk.
    fn feet_over(&self, face: usize, i: i32, j: i32, cand: &mut impl FnMut(usize, i32, i32) -> Option<Foot>, mut visit: impl FnMut(&Foot, &crate::biomes::Plant, i32, i32)) {
        if self.baked.is_none() {
            return;
        }
        let n = self.n;
        let near = i < REACH || j < REACH || i >= n - REACH || j >= n - REACH;
        // this face's spots and each next face's whose grid, carried over the seam, has this column within reach;
        // by face, so both sides of a seam pick the same plant where two meet
        let grids = (0..6).filter(|&g| g == face || near && AX[g][0].dot(AX[face][0]) == 0).map(|g| if g == face { (g, i, j) } else {
            let (gi, gj) = unfold(g, face, i, j, n);
            (g, gi, gj)
        });
        for (g, i, j) in grids {
            if !((-REACH..n + REACH).contains(&i) && (-REACH..n + REACH).contains(&j)) {
                continue;
            }
            for (cx, cy) in ((j - REACH).div_euclid(SPACING)..=(j + REACH).div_euclid(SPACING)).flat_map(|cy| ((i - REACH).div_euclid(SPACING)..=(i + REACH).div_euclid(SPACING)).map(move |cx| (cx, cy))) {
                let Some(f) = cand(g, cx, cy) else { continue };
                let p = &ROWS.plants[f.plant];
                let (dx, dz) = (i - f.i, j - f.j);
                if dx.abs() > p.radius || dz.abs() > p.radius {
                    continue;
                }
                visit(&f, p, dx, dz);
            }
        }
    }
    /// The plants of `face` over `side` x `side` of its level-0 columns, `step` apart from `from`: `plants_with`'s blocks
    /// without the ice (`tops`: each tree's highest alone, for `plant_top_with`'s, and `cand` not asked), in the same
    /// order, so the same plant wins where two meet. Only the places `need` names, each at least `REACH` inside the face.
    fn lay(&self, face: usize, from: (i32, i32), step: i32, side: i32, tops: bool, need: impl Fn(i32, i32) -> bool, cand: &mut impl FnMut(usize, i32, i32) -> Option<Foot>) -> Laid {
        let mut out = Laid::new(side);
        // a tree's highest block over each place, its layer from the foot
        let mut seen: Vec<(i32, i32, i32, u16, bool)> = Vec::new();
        // the places within columns lo..=hi
        let places = |o: i32, lo: i32, hi: i32| (lo - o + step - 1).div_euclid(step).max(0)..=(hi - o).div_euclid(step).min(side - 1);
        let last = (side - 1) * step + REACH;
        for cy in (from.1 - REACH).div_euclid(SPACING)..=(from.1 + last).div_euclid(SPACING) {
            let ys = places(from.1, cy * SPACING - REACH, cy * SPACING + SPACING - 1 + REACH);
            if ys.is_empty() {
                continue;
            }
            for cx in (from.0 - REACH).div_euclid(SPACING)..=(from.0 + last).div_euclid(SPACING) {
                let mut xs = places(from.0, cx * SPACING - REACH, cx * SPACING + SPACING - 1 + REACH);
                // (a spot only wet cells or a seam's could see is not looked at)
                if !xs.any(|x| ys.clone().any(|y| need(x, y))) {
                    continue;
                }
                // each place under the plant's round reach, with its crown
                let each = |f: &Foot, visit: &mut dyn FnMut(i32, i32, i32, i32, &crate::biomes::Crown)| {
                    let p = &ROWS.plants[f.plant];
                    let mut crown = None;
                    for y in places(from.1, f.j - p.radius, f.j + p.radius) {
                        for x in places(from.0, f.i - p.radius, f.i + p.radius) {
                            let (dx, dz) = (from.0 + x * step - f.i, from.1 + y * step - f.j);
                            if (dx * dx + dz * dz) as f32 <= (p.radius * p.radius) as f32 + 0.5 && need(x, y) {
                                visit(x, y, dx, dz, crown.get_or_insert_with(|| p.shape_of(f.h, f.v)));
                            }
                        }
                    }
                };
                if tops {
                    // the crown first: between points far apart most trees stand under none, and whether one grows at
                    // all is the dear question
                    seen.clear();
                    let foot = self.candidate_of(face, cx, cy, true, |f| {
                        let p = &ROWS.plants[f.plant];
                        each(f, &mut |x, y, dx, dz, crown| {
                            seen.extend((0..=f.h).rev().find_map(|z| p.cell(crown, f.h, f.v, dx, dz, z).map(|(m, wood)| (x, y, z, m, wood))));
                        });
                        !seen.is_empty()
                    });
                    if let Some(f) = foot {
                        seen.iter().for_each(|&(x, y, z, m, wood)| out.put(x, y, f.z + z, m, wood));
                    }
                } else if let Some(f) = cand(face, cx, cy) {
                    let p = &ROWS.plants[f.plant];
                    each(&f, &mut |x, y, dx, dz, crown| {
                        for z in 0..=f.h {
                            if let Some((m, wood)) = p.cell(crown, f.h, f.v, dx, dz, z) {
                                out.put(x, y, f.z + z, m, wood);
                            }
                        }
                    });
                }
            }
        }
        out
    }
    /// The top cell's layer of every generated column (its ground, or its highest plant) of [i0, i1] x [j0, j1] on a face,
    /// i fastest: each cached tile's heights and plants read under one lock, the rest by `col_height` and `col_plants`
    /// (a lightning strike's search, [draft]).
    pub fn col_tops(&self, face: u8, i0: i32, j0: i32, i1: i32, j1: i32) -> Vec<i32> {
        let wide = (i1 - i0 + 1).max(0) as usize;
        let mut out = vec![0; wide * (j1 - j0 + 1).max(0) as usize];
        let mut cold = Vec::new();
        {
            let map = self.tiles.map.lock().unwrap();
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let (x, y) = (i.div_euclid(CS), j.div_euclid(CS));
                    let k = (i - i0) as usize + (j - j0) as usize * wide;
                    let Some(e) = map.get(&(face, 0, x, y)).filter(|_| !self.gas) else {
                        cold.push((i, j, k));
                        continue;
                    };
                    let c = (i - x * CS + 1) as usize + (j - y * CS + 1) as usize * P;
                    let ground = self.first_air(e.0.h[c]) - 1;
                    let p = &e.0.plants;
                    let from = p.partition_point(|q| (q.0 as usize) < c);
                    out[k] = p[from..].iter().take_while(|q| q.0 as usize == c).map(|q| q.1).fold(ground, i32::max);
                }
            }
        }
        for (i, j, k) in cold {
            let ground = self.first_air(self.col_height(face, i, j)) - 1;
            out[k] = self.col_plants(face, i, j).iter().map(|p| p.0).fold(ground, i32::max);
        }
        out
    }
    /// `plants_with` over level-0 column (i, j): from its cached tile, else computed.
    pub fn col_plants(&self, face: u8, i: i32, j: i32) -> Vec<(i32, u16)> {
        if self.baked.is_none() {
            return Vec::new();
        }
        let (x, y) = (i.div_euclid(CS), j.div_euclid(CS));
        if let Some(e) = self.tiles.map.lock().unwrap().get(&(face, 0, x, y)) {
            let k = ((i - x * CS + 1) as usize + (j - y * CS + 1) as usize * P) as u16;
            let p = &e.0.plants;
            let from = p.partition_point(|q| q.0 < k);
            return p[from..].iter().take_while(|q| q.0 == k).map(|q| (q.1, q.2)).collect();
        }
        // (kept as the heat's part is, `heat_part`: the stored water's held rock asks its four neighbours' each second)
        if let Some(v) = self.tiles.plants.lock().unwrap().get(&(face, i, j)) {
            return v.clone();
        }
        let epoch = self.scar_epoch();
        let v = self.col_plants_made(face, i, j);
        let mut m = self.tiles.plants.lock().unwrap();
        if self.scar_epoch() == epoch {
            if m.len() >= 1 << 18 {
                m.clear();
            }
            m.insert((face, i, j), v.clone());
        }
        v
    }
    /// `col_plants` made afresh, its trees' spots kept.
    pub(super) fn col_plants_made(&self, face: u8, i: i32, j: i32) -> Vec<(i32, u16)> {
        let spots = &self.baked.as_ref().unwrap().spots;
        self.plants_with(face as usize, i, j, &mut |g, cx, cy| {
            if let Some(f) = spots.lock().unwrap().get(&(g as u8, cx, cy)) {
                return *f;
            }
            // looked at outside the lock; two threads may both, to the same result
            let epoch = self.scar_epoch();
            let f = self.candidate(g, cx, cy);
            let mut m = spots.lock().unwrap();
            if m.len() >= SPOTS {
                m.clear();
            }
            if self.scar_epoch() == epoch {
                m.insert((g as u8, cx, cy), f);
            }
            f
        })
    }
    /// The ground (`material`) of level-0 column (i, j) of a face: from its cached tile, else computed.
    /// `height`: the column's surface radius when the caller has it (`col_height`'s, to the bit).
    pub fn col_ground(&self, face: u8, i: i32, j: i32, height: Option<f64>) -> [u16; 3] {
        if self.baked.is_none() && !self.struck() {
            return self.ground;
        }
        let (x, y) = (i.div_euclid(CS), j.div_euclid(CS));
        if let Some(e) = self.tiles.map.lock().unwrap().get(&(face, 0, x, y)) {
            return e.0.g[(i - x * CS + 1) as usize + (j - y * CS + 1) as usize * P];
        }
        let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
        let d = self.dir(face as usize, ci, cj);
        let h = height.unwrap_or_else(|| self.height_at(face as usize, ci, cj, d, 0));
        self.ground_at(face as usize, ci, cj, d, h)
    }
    /// The body with continents, oceans and a sea (ADR 0020, 0021), and its spawn on land.
    pub fn with_continents(mut self, seed: i32) -> Self {
        let land = Land::new(seed, self.radius);
        // an eighth of a block under a layer's top: a block at the waterline stands clearly out of the water
        // instead of flickering through it
        self.sea = Some(self.layer_of(land.sea_r).floor() + 0.875);
        self.land = Some(Box::new(land));
        // the land nearest the +y pole, a little above the sea
        let sea_r = self.radius - SEA_DEPTH;
        self.spawn = lattice(4096).filter(|d| d.y > 0.0 && self.height(*d) > sea_r + 2.0).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or(DVec3::Y);
        self
    }
    /// Where a player starts: over the spawn, clear of the highest ground within a metre, so a steep slope
    /// never holds it inside a block; it drops onto the ground from there.
    pub fn spawn_point(&self) -> DVec3 {
        self.stand_point(self.spawn)
    }
    /// Feet on the surface over direction d (from the centre): over the highest ground a step around.
    pub fn stand_point(&self, d: DVec3) -> DVec3 {
        let d = d.normalize();
        let a = d.any_orthonormal_vector();
        let b = d.cross(a);
        let mut top: f64 = 0.0;
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.7, 0.7), (-0.7, 0.7), (0.7, -0.7), (-0.7, -0.7)] {
            top = top.max(self.height((d * self.radius + (a * x + b * y) * (1.5 * BLOCK)).normalize()));
        }
        // (a block's top stands up to half a block over its column's height)
        self.centre + d * (top + 0.6 + 0.5 * BLOCK)
    }
    /// The radius of the surface over direction d: the ground, or the sea over it.
    pub fn top(&self, d: DVec3) -> f64 {
        let h = self.height(d);
        self.lava_top().or(self.sea_level()).or(self.lakes.map(|l| l.0)).map_or(h, |s| h.max(self.layer_r(s)))
    }
    /// Root chunks per face edge.
    pub fn roots(&self) -> i32 {
        (self.n / CS) >> self.root_level
    }
    /// Radius of layer coordinate l (l = 3.5 is the middle of layer 3).
    pub fn layer_r(&self, l: f64) -> f64 {
        self.r0 * (l * self.lnq).exp_same()
    }
    /// The lattice, in cells, that a chunk of `level` merges its quads inside and the renderer places its vertices
    /// on (ADR 0025 I2): 8, halved while a lattice cell's sag off the sphere, (n cell)^2 / 8R, would pass half a
    /// pixel (1.1 mrad at 1080p) at the nearest distance that level is drawn from at the lowest detail, 2 chunk
    /// edges. A function of the body and level alone, so a mesh and its draw always agree.
    pub fn lattice(&self, level: u8) -> u32 {
        let cell = self.radius * std::f64::consts::FRAC_PI_2 / self.n as f64 * (1u64 << level) as f64;
        let near = 2.0 * CS as f64 * cell;
        let mut n = 8;
        while n > 1 && (n as f64 * cell).powi_same(2) / (8.0 * self.radius) > 0.5 * 1.1e-3 * near {
            n /= 2;
        }
        n
    }

    /// Metres point `p` is over the sea level at rest, the air's own zero (none on a body without a sea).
    pub fn over_sea(&self, p: DVec3) -> Option<f64> {
        Some((p - self.centre).length() - self.layer_r(self.sea?))
    }
    pub fn layer_of(&self, r: f64) -> f64 {
        (r / self.r0).ln_same() / self.lnq
    }
    /// Unit direction of grid point (i, j) on a face, in columns (i = 3.5 is the middle of column 3).
    pub fn dir(&self, face: usize, i: f64, j: f64) -> DVec3 {
        if self.warp == 0.0 {
            return self.dir_tan(face, self.col_tan(i), self.col_tan(j));
        }
        let (i, j) = self.warp_col(i, j);
        self.dir_tan(face, self.col_tan(i), self.col_tan(j))
    }
    /// How wide a column is at grid point (i, j) of a face, in metres at the body's radius (the mean of its two
    /// ways). On the old grid 1.09 at a face's middle and less toward its edges; on the conformal one square, and
    /// small near the 8 corners: what is sized in metres (a crater, a cave's reach sideways) asks it there.
    pub fn col_m(&self, face: usize, i: f64, j: f64) -> f64 {
        let w = |di: f64, dj: f64| (self.dir(face, i + di, j + dj) - self.dir(face, i - di, j - dj)).length() * self.radius;
        0.5 * (w(0.5, 0.0) + w(0.0, 0.5))
    }
    /// How far `dir` turns over a column whose middle is grid point (i, j) of any face, along i and along j, radians: the
    /// length of its slope there, from the warp's own derivatives (`dir`s half a column each way cost the physics five times
    /// this). Over one of the warp table's lines the slope jumps, and a player's box, grown in a hair's move, would stand in the
    /// wall it touched: there the two `dir`s, which go over gradually.
    pub fn col_wide(&self, i: f64, j: f64) -> (f64, f64) {
        let h = self.n as f64 * 0.5;
        let (a, b) = ((i - h) / h, (j - h) / h);
        let (v, d) = crate::warp::at(a, b);
        let w = self.warp;
        let (x, y) = (((a + w * v[0]) * std::f64::consts::FRAC_PI_4).tan_same(), ((b + w * v[1]) * std::f64::consts::FRAC_PI_4).tan_same());
        let (xx, yy) = (1.0 + x * x, 1.0 + y * y);
        // `dir` is (1, x, y) made a unit: its slope's length for tangents that go dx, dy
        let k = std::f64::consts::FRAC_PI_4 / h / (xx + y * y);
        let long = |dx: f64, dy: f64| k * (yy * dx * dx - 2.0 * x * y * dx * dy + xx * dy * dy).sqrt();
        let lines = self.n as f64 / (crate::warp::N - 1) as f64;
        let over = |u: f64| w != 0.0 && (u - (u / lines).round() * lines).abs() <= 0.5;
        let across = |di: f64, dj: f64| (self.dir(0, i + di, j + dj) - self.dir(0, i - di, j - dj)).length();
        (
            if over(i) { across(0.5, 0.0) } else { long(xx * (1.0 + w * d[0][0]), yy * w * d[0][1]) },
            if over(j) { across(0.0, 0.5) } else { long(xx * w * d[1][0], yy * (1.0 + w * d[1][1])) },
        )
    }
    /// `dir` from its two tangents: a tile computes them once per row and column, to the same bits.
    pub(super) fn dir_tan(&self, face: usize, ta: f64, tb: f64) -> DVec3 {
        let [n, s, t] = AX[face];
        (n.as_dvec3() + s.as_dvec3() * ta + t.as_dvec3() * tb).normalize()
    }
    pub(super) fn col_tan(&self, i: f64) -> f64 {
        let th = FRAC_PI_2 / self.n as f64;
        let h = self.n as f64 * 0.5;
        ((i - h) * th).tan_same()
    }
    /// The walk's ceiling over every chunk footprint (ADR 0344), made on the first call (a streamer's start).
    pub fn ceiling(&self) -> &Ceiling {
        self.tiles.ceil.get_or_init(|| Ceiling::new(self))
    }
    /// The blocks each ore body holds as generated (`ore::count`), counted on the first call: on the global pool, so a body's loader makes
    /// it and the tick that puts the body in does not wait there behind a bake.
    pub fn ore_blocks(&self) -> &[i64] {
        self.tiles.ores.get_or_init(|| crate::ore::count(self).into_iter().map(|h| h.blocks as i64).collect())
    }
    /// `tile` if it is built already, else None: the frame thread's lookups, which never build one (principle 8).
    pub fn tile_if_built(&self, face: u8, level: u8, x: i32, y: i32) -> Option<Arc<HeightTile>> {
        self.tiles.map.lock().unwrap().get(&(face, level, x, y)).map(|e| e.0.clone())
    }
    /// The height tile under chunk footprint (face, level, x, y), built here on a miss. Only workers and the
    /// server call it: on the frame thread use `col_height`, which never builds one.
    pub fn tile(&self, face: u8, level: u8, x: i32, y: i32) -> Arc<HeightTile> {
        use std::sync::atomic::Ordering::Relaxed;
        let k = (face, level, x, y);
        let epoch = self.scar_epoch();
        let now = self.tiles.tick.fetch_add(1, Relaxed);
        let hit = self.tiles.map.lock().unwrap().get_mut(&k).map(|e| {
            e.1 = now;
            e.0.clone()
        });
        // built outside the lock; two workers may build the same tile, the result is the same
        let tile = hit.clone().unwrap_or_else(|| Arc::new(self.build_tile(face as usize, level, x, y)));
        // every tile asked raises the walk's ceiling, a cached one too (it may be older than the ceiling)
        if let Some(c) = self.tiles.ceil.get() {
            // (4 m over the ground and plants: a river's water, the clutter on the ground)
            if c.raise(face, level, x, y, self.layer_of(tile.max as f64 + 4.0).ceil() as i32 + 1) {
                CEILING_RAISED.fetch_add(1, Relaxed);
            }
        }
        if hit.is_some() {
            return tile;
        }
        let mut m = self.tiles.map.lock().unwrap();
        let mut gone = Vec::new();
        if m.len() >= HEIGHT_TILES {
            // the cut is chosen, and the old tiles freed, outside the lock: the frame thread's physics takes it
            // per column
            let mut ages: Vec<u64> = m.values().map(|e| e.1).collect();
            drop(m);
            let mid = ages.len() / 2;
            let cut = *ages.select_nth_unstable(mid).1;
            m = self.tiles.map.lock().unwrap();
            gone.extend(m.extract_if(|_, e| e.1 <= cut));
        }
        // (not kept when a scar came while it was built: ADR 0351)
        if self.tiles.epoch.load(std::sync::atomic::Ordering::SeqCst) == epoch {
            m.insert(k, (tile.clone(), now));
        }
        drop(m);
        drop(gone);
        tile
    }
    /// What generation shows of a chunk's columns from above (ADR 0609, the map's blocks): from its height tile when the stream
    /// has it, else from one made here and not kept, so a look at the map throws out none of the stream's. A worker's.
    pub fn roofs(&self, face: u8, x: i32, y: i32) -> Roofs {
        let t = self.tile_if_built(face, 0, x, y).unwrap_or_else(|| Arc::new(self.build_tile(face as usize, 0, x, y)));
        let mut out = Roofs { z: [0; P * P], block: [AIR; P * P], water: [f32::MIN; CS as usize * CS as usize] };
        for k in 0..P * P {
            let (i, j) = (x * CS - 1 + (k % P) as i32, y * CS - 1 + (k / P) as i32);
            let (h, g) = (t.h[k], &t.g[k]);
            let mut z = self.first_air(h) - 1;
            let own = (0..self.n).contains(&i) && (0..self.n).contains(&j);
            // (a cave's mouth: its floor. A padding column past the face's seam is the next face's, told by its height alone)
            while let Some(&(lo, _)) = self.col_caves(face, i, j).iter().find(|c| own && (c.0..c.1).contains(&z)) {
                z = lo - 1;
            }
            // (the monolith's top, down past what is carved from its edge)
            let mut tower = own.then(|| self.monolith_at(face, IVec3::new(i, j, z))).flatten();
            while tower == Some(AIR) {
                z -= 1;
                tower = self.monolith_at(face, IVec3::new(i, j, z));
            }
            let r = self.layer_r(z as f64 + 0.5);
            let ore = own.then(|| self.ore_at(face, i, j, z, h)).flatten();
            let m = match ore {
                _ if tower.is_some() => tower.unwrap_or(AIR),
                Some(o) => self.ore_block(o),
                None if z < 0 => g[2],
                None if h - r >= 4.0 => match self.halo_at(face, i, j, z).filter(|_| own) {
                    Some((o, at)) => self.halo_block(o, at),
                    None => self.rock(t.rock[k], r as f32, g[2]),
                },
                None => material(h - r, g),
            };
            (out.z[k], out.block[k]) = (z, m);
        }
        // (by column, then layer: a column's last is its highest)
        for &(k, z, m) in &t.plants {
            let k = k as usize;
            if z > out.z[k] {
                (out.z[k], out.block[k]) = (z, m);
            }
        }
        for (k, w) in out.water.iter_mut().enumerate() {
            let (u, v) = (k as i32 % CS, k as i32 / CS);
            // (as `open_water`: the sea's level is told under dry land too, where a pit is dry)
            let over = self.first_air(t.h[(u + 1) as usize + (v + 1) as usize * P]) as f64;
            *w = self.water_at(face, x * CS + u, y * CS + v).filter(|w| w.0 > over).map_or(f32::MIN, |w| w.0 as f32);
        }
        out
    }
    pub(super) fn build_tile(&self, face: usize, level: u8, x: i32, y: i32) -> HeightTile {
        self.build_tile_as(face, level, x, y, FAR_COVER.load(std::sync::atomic::Ordering::Relaxed))
    }
    /// `build_tile`; `avg`: far colour's spike, a far forest cell carries its canopy cover.
    pub(super) fn build_tile_as(&self, face: usize, level: u8, x: i32, y: i32, avg: bool) -> HeightTile {
        // the leaves a covered cell names by their place (`cover` below)
        let leaves: Vec<u16> = if avg && level > 0 { BLOCKS.cutouts().collect() } else { Vec::new() };
        // the wood of the trees a far cell counts (`counted` below); a standing shape's stone only on the airless bodies that
        // have them: elsewhere the ice on a lake would count as a stem
        let stone = self.sea.is_none();
        let trunks: Vec<u16> = if avg && level > 0 && level < FLAT_CANOPY { ROWS.plants.iter().flat_map(|p| if stone { [p.trunk, p.stone, p.cap] } else { [p.trunk, 0, 0] }).filter(|&m| m != 0).collect() } else { Vec::new() };
        let mixes = if avg && level >= FLAT_CANOPY { ROWS.far_patches() } else { Vec::new() };
        let s = (1i32 << level) as f64;
        let nl = self.n >> level;
        let (c0x, c0y) = (x * CS - 1, y * CS - 1);
        let ta: [f64; P] = std::array::from_fn(|k| self.col_tan(((c0x + k as i32) as f64 + 0.5) * s));
        let tb: [f64; P] = std::array::from_fn(|k| self.col_tan(((c0y + k as i32) as f64 + 0.5) * s));
        let mut t = HeightTile { h: [0.0; P * P], g: [self.ground; P * P], leaf: [0; P * P], rock: [Rock::NONE; P * P], plants: Vec::new(), biome: [0; P * P], trees: Vec::new(), min: f32::MAX, max: f32::MIN };
        // the candidate spots the footprint's plants come from, each looked at once: this face's within reach of the
        // footprint in a grid (a hash map a lookup cost more than the far canopy's whole sample, ADR 0102), the rest
        // (over a seam) in a map; the far tiles ask only for trees
        let ask: fn(&Body, usize, i32, i32) -> Option<Foot> = if level == 0 { Body::candidate } else { Body::tree_candidate };
        let (sx, sy) = (((c0x << level) - REACH).div_euclid(SPACING), ((c0y << level) - REACH).div_euclid(SPACING));
        let sw = (((c0x + P as i32) << level) + REACH).div_euclid(SPACING) - sx + 1;
        let mut grid: Vec<Option<Option<Foot>>> = vec![None; (sw * sw) as usize];
        let mut other: FxMap<(usize, i32, i32), Option<Foot>> = FxMap::default();
        let mut spots = |g: usize, cx: i32, cy: i32| -> Option<Foot> {
            let (a, b) = (cx - sx, cy - sy);
            if g == face && (0..sw).contains(&a) && (0..sw).contains(&b) {
                *grid[(a + b * sw) as usize].get_or_insert_with(|| ask(self, g, cx, cy))
            } else {
                *other.entry((g, cx, cy)).or_insert_with(|| ask(self, g, cx, cy))
            }
        };
        // each column's face and place, direction, height, and whether its trees are laid (below) or asked for one by one:
        // within reach of a seam the next face's trees reach over it
        let q = 1i32 << level;
        let (cover, counted) = (avg && level >= FLAT_CANOPY, avg && level > 0 && level < FLAT_CANOPY);
        let inside = |c: i32| (c << level) >= REACH && ((c + 1) << level) <= self.n - REACH;
        let mut cols = Vec::with_capacity(P * P);
        let mut laid = [false; P * P];
        // the rivers' and lakes' levels under the cells' middles, which `river_quads` asks for next
        let (mut levels, epoch) = (vec![None; if cover { P * P } else { 0 }], self.scar_epoch());
        for v in 0..P {
            for u in 0..P {
                let (ci, cj) = (c0x + u as i32, c0y + v as i32);
                // columns past a seam belong to the neighbouring face
                let (f, fi, fj) = fold(face, ci, cj, nl);
                // (the warped grid is not separable: its directions a point each)
                let d = if (f, fi, fj) == (face, ci, cj) && self.warp == 0.0 { self.dir_tan(face, ta[u], tb[v]) } else { self.dir(f, (fi as f64 + 0.5) * s, (fj as f64 + 0.5) * s) };
                let hv = self.height_at(f, (fi as f64 + 0.5) * s, (fj as f64 + 0.5) * s, d, level);
                // (the middle's water throws the cover away: a sea's cells take no points)
                let (land, water) = if cover && self.baked.is_some() { let (i, j) = ((fi << level) + q / 2, (fj << level) + q / 2); (self.land_water(f as u8, i, j), self.rest_water_at(f as u8, i, j)) } else { (None, None) };
                let wet = water.is_some_and(|w| w.0 > self.layer_of(hv));
                // (`river_quads` reads them, up to level 6)
                if cover && level <= 6 && (0..nl).contains(&ci) && (0..nl).contains(&cj) {
                    levels[u + v * P] = land.map(|w| w.0);
                }
                laid[u + v * P] = !wet && inside(ci) && inside(cj);
                cols.push((f, fi, fj, d, hv, wet));
            }
        }
        if let Some(b) = self.baked.as_ref().filter(|_| levels.iter().any(|l: &Option<f64>| l.is_some())) {
            let mut c = b.levels.lock().unwrap();
            if c.len() >= LEVEL_GRIDS {
                c.clear();
            }
            if self.scar_epoch() == epoch {
                c.insert((face as u8, level, x, y), std::sync::Arc::new(levels));
            }
        }
        #[cfg(test)]
        if ASKS_EACH.get() {
            laid = [false; P * P];
        }
        // (places a cell's side: four points under a far canopy, else its columns)
        let side = if cover { 4 } else { q };
        let trees = (self.baked.is_some() && (level == 0 || cover || counted)).then(|| {
            let (step, off) = if cover { (q / 4, q / 8) } else { (1, 0) };
            self.lay(face, ((c0x << level) + off, (c0y << level) + off), step, side * P as i32, cover, |x, y| laid[(x / side + y / side * P as i32) as usize], &mut spots)
        });
        let mut over: Vec<(i32, u16)> = Vec::new();
        for v in 0..P {
            for u in 0..P {
                let (f, fi, fj, d, hv, wet) = cols[u + v * P];
                // the tile's trees over this column, when they are laid
                let trees = trees.as_ref().filter(|_| laid[u + v * P]).map(|t| (t, u as i32 * side, v as i32 * side));
                let (pi, pj) = ((fi as f64 + 0.5) * s, (fj as f64 + 0.5) * s);
                t.min = t.min.min(hv as f32);
                t.max = t.max.max(hv as f32);
                t.h[u + v * P] = hv;
                if let Some(b) = &self.baked {
                    // one jittered point for the ground and the rock (each looked it up for itself)
                    let at = self.map_point(b, pi, pj, d);
                    (t.g[u + v * P], t.biome[u + v * P]) = self.ground_biome_from(b, f, pi, pj, d, hv, at, level == 0, avg && level >= FLAT_CANOPY);
                    t.rock[u + v * P] = self.rock_from(b, f, pi, pj, d, at);
                    if self.monolith_height(f, pi, pj, level).is_some() {
                        // (no plant, canopy or ice on it: a far cell's trees stand beside it)
                        t.g[u + v * P] = [super::monolith::hull(); 3];
                        continue;
                    }
                    if let Some(c) = &self.city {
                        // (a far cell is what stands at its middle)
                        c.over(f as u8, pi.floor() as i32, pj.floor() as i32, q, self.first_air(hv), |z, m| {
                            t.max = t.max.max(self.layer_r(((z + 1) * q) as f64) as f32);
                            t.plants.push(((u + v * P) as u16, z, m));
                        });
                        continue;
                    }
                    if level == 0 {
                        match trees {
                            Some((laid, x, y)) => {
                                laid.over(x, y, &mut over);
                                if let Some(ice) = self.ice_sheet(f, fi, fj) {
                                    over.push(ice);
                                    over.sort_by_key(|o| o.0);
                                }
                            }
                            None => over = self.plants_with(f, fi, fj, &mut spots),
                        }
                        for &(z, m) in &over {
                            t.max = t.max.max(self.layer_r(z as f64 + 1.0) as f32);
                            t.plants.push(((u + v * P) as u16, z, m));
                        }
                    } else {
                        // far chunks: the trees' canopy is the ground, as tall as the highest real tree over the
                        // coarse column's middle (level 1) or its four quarter points, with that tree's top block,
                        // so a forest reads as one (ADR 0100)
                        if counted {
                            // Far colour's spike: a tree in a 2 m or 4 m cell is its own blocks, counted: the level-0
                            // trees' wood and leaves over the cell's columns, by layer of the larger cells. A cell half
                            // full or more (`full`) is a cell of what it holds most of, so a crown hangs over air and keeps its
                            // volume. A trunk alone is a cell at 2 m and none at 4 m. A column a trunk stands in whose
                            // cells are all thinner keeps its fullest of leaves. The ground keeps its height;
                            // `generate` stamps `plants` into the chunks.
                            // (layer, how many leaves and wood, the last of each, the columns that hold leaves)
                            let mut cells: Vec<(i32, [u16; 2], [u16; 2], u16)> = Vec::new();
                            for k in 0..q * q {
                                match trees {
                                    Some((laid, x, y)) => laid.over(x + k % q, y + k / q, &mut over),
                                    None => over = self.plants_with(f, (fi << level) + k % q, (fj << level) + k / q, &mut spots),
                                }
                                for &(z, m) in &over {
                                    // (a clump may be its own trunk: a cutout block counts as leaves)
                                    let leaf = leaves.contains(&m);
                                    let wood = !leaf && trunks.contains(&m);
                                    if !wood && !leaf {
                                        continue;
                                    }
                                    let zc = z.div_euclid(q);
                                    let at = cells.iter().position(|c| c.0 == zc).unwrap_or_else(|| {
                                        cells.push((zc, [0; 2], [0; 2], 0));
                                        cells.len() - 1
                                    });
                                    cells[at].1[wood as usize] += 1;
                                    cells[at].2[wood as usize] = m;
                                    cells[at].3 |= (leaf as u16) << k;
                                }
                            }
                            // (half full of anything, or a quarter of wood: a trunk of one block through a 2 m cell)
                            // or leaves round a trunk, a sixteenth of it, and at 2 m leaves in two of its four columns (a
                            // willow's strand hangs in one, and is none): a spruce's tiers are thin, and it was a bare pole
                            // at 2 m and cubes in the air at 4 m
                            let crown = |n: [u16; 2]| n[1] as i32 >= q / 2 && n[0] as i32 * 16 >= q * q * q;
                            let full = |c: &(i32, [u16; 2], [u16; 2], u16)| {
                                let n = c.1;
                                crown(n) || q == 2 && c.3.count_ones() >= 2 || (n[0] + n[1]) as i32 >= q * q * q / 2 || n[1] as i32 >= q * q * q / 4
                            };
                            let woods: u16 = cells.iter().map(|c| c.1[1]).sum();
                            let thin = !cells.iter().any(full) && woods >= 2;
                            let fullest = cells.iter().filter(|c| thin && c.1[0] > 0).max_by_key(|c| (c.1[0], c.0)).map(|c| c.0);
                            cells.sort_unstable_by_key(|c| c.0);
                            let mut put: Vec<(i32, u16)> = cells.iter().filter(|c| full(c) || fullest == Some(c.0)).map(|c| (c.0, c.2[(full(c) && !crown(c.1) && c.1[1] > c.1[0]) as usize])).collect();
                            // a trunk's foot: its lowest block in a cell it does not fill, or the trunk stands over the ground (at
                            // 2 m under leaves too: a trunk by its three blocks or more in the column, not a limb's end)
                            let low = cells.iter().find(|c| c.1[1] > 0 && q == 2 && woods >= 3).map(|c| c.0);
                            let feet: Vec<(i32, u16)> = cells.iter().filter(|c| c.1[1] > 0 && !put.iter().any(|p| p.0 == c.0) && put.iter().any(|p| p.0 == c.0 + 1 && (low == Some(c.0) || p.1 == c.2[1]))).map(|c| (c.0, c.2[1])).collect();
                            put.extend(feet);
                            put.sort_unstable();
                            for (zc, m) in put {
                                t.max = t.max.max(self.layer_r(((zc + 1) * q) as f64) as f32);
                                t.plants.push(((u + v * P) as u16, zc, m));
                            }
                        }
                        if cover {
                            // sixteen points, four a side: how many lie under leaves is the cell's cover, the
                            // commonest of those leaves its canopy's (a tie to the lower id); a wet cell has none
                            let mut tops: Vec<(usize, u16)> = Vec::new();
                            #[cfg(test)]
                            let skip = wet && !COVER_ASKS_WET.get();
                            #[cfg(not(test))]
                            let skip = wet;
                            if !skip {
                                for k in 0..16 {
                                    let top = match trees {
                                        Some((laid, x, y)) => laid.top(x + k % 4, y + k / 4),
                                        None => self.plant_top_with(f, (fi << level) + q / 8 + (k % 4) * q / 4, (fj << level) + q / 8 + (k / 4) * q / 4, &mut spots),
                                    };
                                    if let Some(l) = top.filter(|o| self.layer_r(o.0 as f64 + 1.0) > hv).and_then(|o| leaves.iter().position(|&l| l == o.1)) {
                                        match tops.iter_mut().find(|c| c.0 == l) {
                                            Some(c) => c.1 += 1,
                                            None => tops.push((l, 1)),
                                        }
                                    }
                                }
                            }
                            let n: u16 = tops.iter().map(|c| c.1).sum();
                            if let (Some(&(l, _)), false) = (tops.iter().max_by_key(|c| (c.1, std::cmp::Reverse(c.0))), wet) {
                                // the cell stays its ground. Its cover, 1..=15, rides over the block's 12 bits: the
                                // mesher carries them into the quad's bits 20-23; its leaves go beside it, for
                                // `mesh::leaves_onto`. The renderer mixes the ground's colour and the leaves' by the cover
                                t.g[u + v * P][0] |= (n * 15).div_ceil(16) << 12;
                                t.leaf[u + v * P] = l as u8 + 1;
                            }
                        }
                        let at: &[(i32, i32)] = if cover || counted { &[] } else if level == 1 { &[(1, 1)] } else { &[(q / 4, q / 4), (3 * q / 4, q / 4), (q / 4, 3 * q / 4), (3 * q / 4, 3 * q / 4)] };
                        let tops = at.iter().filter_map(|&(a, c)| self.plant_top_with(f, (fi << level) + a, (fj << level) + c, &mut spots));
                        if let Some((z, m)) = tops.max_by_key(|o| o.0) {
                            let top = self.layer_r(z as f64 + 1.0);
                            // not where the coarse column's middle is under water: a lakeside crown would hide the lake
                            let wet = self.rest_water_at(f as u8, (fi << level) + q / 2, (fj << level) + q / 2).is_some_and(|w| w.0 > self.layer_of(hv));
                            if top > hv && !wet && level >= FLAT_CANOPY {
                                // a crown is lower than these cells are tall: raised, each column rounded to a
                                // cell over its ground or none, and a forest was a field of lone cubes from orbit
                                // (bug 2026-11-29_15-19-14); its leaves top the ground instead
                                t.g[u + v * P][0] = m;
                            } else if top > hv && !wet {
                                (t.h[u + v * P], t.g[u + v * P], t.rock[u + v * P]) = (top, [m; 3], Rock::NONE);
                                t.max = t.max.max(top as f32);
                            }
                        }
                        // the ice on a polar sea or lake is the far ground, as the canopy is (ADR 0107)
                        if let Some((z, m)) = self.ice_sheet(f, (fi << level) + q / 2, (fj << level) + q / 2) {
                            // at least up to the middle of the coarse cell the sheet lies in, or that cell stays air
                            // and the far sheet sinks under the sea's surface
                            let mid = (z.div_euclid(q) as f64 + 0.5) * q as f64 + 0.01;
                            let top = self.layer_r((z as f64 + 1.0).max(mid));
                            if top > t.h[u + v * P] {
                                (t.h[u + v * P], t.g[u + v * P], t.rock[u + v * P], t.leaf[u + v * P]) = (top, [m; 3], Rock::NONE, 0);
                                t.max = t.max.max(top as f32);
                            }
                        }
                        // under no canopy the byte is the biome's patch: the block its far cells are mixed with and
                        // its share (`Rows::far_code`), where the top is the biome's own (not a bed, a cone, the ice)
                        if cover && t.leaf[u + v * P] == 0 {
                            let (row, over) = (&ROWS.biomes[t.biome[u + v * P] as usize], (hv - (self.radius - SEA_DEPTH)) as f32);
                            if t.g[u + v * P][0] == row.top_far(over) {
                                t.leaf[u + v * P] = crate::biomes::Rows::far_code(&mixes, row.far_patch(over));
                            }
                        }
                    }
                }
                if self.baked.is_none() {
                    t.g[u + v * P] = self.ground_at(f, pi, pj, d, hv);
                }
            }
        }
        // the trunks among the spots looked at (this face's only: a seam's columns ask their own face)
        if level == 0 {
            let mine = grid.iter().flatten().chain(other.iter().filter(|(k, _)| k.0 == face).map(|(_, f)| f));
            t.trees = mine.flatten().filter(|f| ROWS.plants[f.plant].stem() != 0).map(|f| (f.i, f.j)).collect();
        }
        t.trees.sort_unstable();
        t
    }
    /// The surface radius over level-0 column (i, j) of a face: from its tile when one is cached, else computed,
    /// never building a tile (the frame thread's physics calls it).
    pub fn col_height(&self, face: u8, i: i32, j: i32) -> f64 {
        self.held_height(face, i, j).unwrap_or_else(|| self.made_height(face, i, j))
    }
    /// `col_height`, kept until the land is reshaped: a player's step asks the same few columns some 20 times, and
    /// where no tile holds them each was about 1 us.
    pub(super) fn kept_col_height(&self, face: u8, i: i32, j: i32) -> f64 {
        if let Some(h) = self.held_height(face, i, j) {
            return h;
        }
        let kept = || self.tiles.heights.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&h) = kept().get(&(face, i, j)) {
            return h;
        }
        let epoch = self.scar_epoch();
        let h = self.made_height(face, i, j);
        let mut m = kept();
        if self.scar_epoch() == epoch {
            // (some 12 MB before it starts again)
            if m.len() >= 1 << 18 {
                m.clear();
            }
            m.insert((face, i, j), h);
        }
        h
    }
    /// Column (face, i, j)'s height where a tile or its heat's part holds it, or on a gas body.
    fn held_height(&self, face: u8, i: i32, j: i32) -> Option<f64> {
        if self.gas {
            return Some(self.radius);
        }
        let (x, y) = (i.div_euclid(CS), j.div_euclid(CS));
        if let Some(e) = self.tiles.map.lock().unwrap().get(&(face, 0, x, y)) {
            return Some(e.0.h[(i - x * CS + 1) as usize + (j - y * CS + 1) as usize * P]);
        }
        // (kept with the column's heat: 26 us made in a crater, and the stored water's air asks it every round)
        self.kept_height(face, i, j)
    }
    fn made_height(&self, face: u8, i: i32, j: i32) -> f64 {
        let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
        self.height_at(face as usize, ci, cj, self.dir(face as usize, ci, cj), 0)
    }
    /// Metres from `p` down to the highest place a block can be (the top of the build headroom): above
    /// zero there is nothing but air around, whatever was built or however deep the sea is under it.
    pub fn over_top(&self, p: DVec3) -> f64 {
        (p - self.centre).length() - self.r0 * (self.layers as f64 * self.lnq).exp_same()
    }
    /// Surface radius along unit direction d.
    pub fn height(&self, d: DVec3) -> f64 {
        // a gas body's surface is its cloud tops (step 6a)
        if self.gas {
            return self.radius;
        }
        if self.baked.is_some() {
            let (f, i, j) = self.locate(d);
            return self.height_at(f, i, j, d, 0);
        }
        let p = d * self.radius;
        let h = match &self.land {
            Some(l) => l.sea_r + l.over_sea(p),
            None => self.radius + HILLS * self.noise.get_noise_3d(p.x as f32, p.y as f32, p.z as f32) as f64,
        };
        // (the noise land's scars, ADR 0351; a map's are in `height_at`)
        self.scarred(h, d)
    }
    /// Bounding sphere of a chunk, clamped to the streamed layers.
    pub fn bounds(&self, k: Key) -> Bounds {
        let (b, s) = (k.base(), k.span());
        let (i0, i1, j0, j1) = (b.x as f64, (b.x + s) as f64, b.y as f64, (b.y + s) as f64);
        let r_in = self.layer_r(b.z as f64);
        let r_out = self.layer_r((b.z + s).min(self.layers) as f64);
        let f = k.face as usize;
        let c = self.dir(f, (i0 + i1) * 0.5, (j0 + j1) * 0.5) * ((r_in + r_out) * 0.5);
        // the farthest points of the wedge from its middle are its corners
        let mut rad2 = 0f64;
        for d in [self.dir(f, i0, j0), self.dir(f, i1, j0), self.dir(f, i0, j1), self.dir(f, i1, j1)] {
            rad2 = rad2.max((d * r_in - c).length_squared()).max((d * r_out - c).length_squared());
        }
        Bounds { c: self.centre + c, rad: rad2.sqrt(), near: self.monolith_near(k) }
    }

    /// The chunk's faces' directions, for leaving out those that look away from the camera (`Facing::sees`).
    pub fn facing(&self, k: Key) -> Facing {
        let (b, s, f) = (k.base(), k.span() as f64, k.face as usize);
        let bd = self.bounds(k);
        // the normals of the faces across i, j and the layers at (i, j), toward the larger of each
        let normals = |i: f64, j: f64| {
            let up = self.dir(f, i, j);
            // (the warp is made for the face alone)
            let (lo, hi) = (|x: f64| (x - 0.5).max(0.0), |x: f64| (x + 0.5).min(self.n as f64));
            let (di, dj) = (self.dir(f, hi(i), j) - self.dir(f, lo(i), j), self.dir(f, i, hi(j)) - self.dir(f, i, lo(j)));
            let (ni, nj) = (dj.cross(up).normalize(), di.cross(up).normalize());
            [ni * ni.dot(di).signum(), nj * nj.dot(dj).signum(), up]
        };
        // five lines each way: the middle and the edges, and between, where the warped grid bends
        let at = |t: usize| (b.x as f64 + s * (t % 5) as f64 / 4.0, b.y as f64 + s * (t / 5) as f64 / 4.0);
        let mid = normals(at(12).0, at(12).1);
        let (r_in, r_out) = (self.layer_r(b.z as f64), self.layer_r(b.z as f64 + s));
        let mut n = mid.map(|m| (m, 0f64, 0f64));
        for (i, j) in (0..25).map(at) {
            let (here, up) = (normals(i, j), self.dir(f, i, j));
            for (a, (m, spread, reach)) in n.iter_mut().enumerate() {
                *spread = spread.max((here[a] - *m).length());
                for r in [r_in, r_out] {
                    *reach = reach.max(m.dot(self.centre + up * r - bd.c).abs());
                }
            }
        }
        for (_, spread, reach) in &mut n {
            // a quarter more for what bends between the lines
            *spread = *spread * 1.25 + 1e-3;
            *reach = *reach * 1.05 + *spread * bd.rad;
        }
        Facing { c: bd.c, n }
    }
}
