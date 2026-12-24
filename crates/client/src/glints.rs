//! The lights seen from far ([draft]): every lamp, fire and lit window of a base past the few the graphics card traces, and the signal light on every
//! machine (`engine::factory::Sign`). The traced lamps end 48 m off (`gpu::LAMP_REACH`); from there on a lamp throws its light by one square on the
//! screen and is a point with a glow, those too close together to tell apart as one, so a base shows by night from the air and from orbit.
//!
//! The world is asked about a few of them a frame (`Glints::look`), a thread sorts them for the camera (`arrange`), and the frame draws what that
//! thread last made: ten thousand lights cost a frame what ten do. By day, near the camera and in a closed room a point of light is not drawn.
use crate::models::{cell_axes, lean, Loaded};
use engine::blocks::{AIR, BLOCKS};
use engine::factory::Sign;
use engine::world::{Block, World};
use glam::{DVec3, IVec3, Vec3};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

/// The most lights drawn: thrown light, signal lights near, points.
const POOLS: usize = 512;
const BULBS: usize = 512;
const POINTS: usize = 6144;
/// Past this a signal light is not seen, m (glints.wgsl's own fade ends there too).
const SIGN_M: f64 = 1100.0;
/// How far a lamp's room is looked for, cells; 15 in `room` is none.
const ROOM: i32 = 13;
/// How far a light is seen through a window, cells, and the most windows of one light.
const PANE_CELLS: i32 = 8;
const PANES: usize = 4;
/// What one frame spends on looking at lights in the world.
const LOOK_S: f64 = 0.000_15;
/// ... while there are lights it has not seen yet (a world just joined, a great blueprint built).
const LOOK_NEW_S: f64 = 0.000_4;
/// The lights are read again at most this often, and sorted again this often while the camera moves.
const EVERY: Duration = Duration::from_millis(400);
const SORT: Duration = Duration::from_millis(90);

/// What a light is and how it shines, as glints.wgsl has them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Is {
    Lamp = 0,
    Sign = 1,
    Pane = 2,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shines {
    Still = 0,
    Flickers = 1,
    Breathes = 2,
    Blinks = 3,
}

/// One light of the world, sent to the sorting thread.
#[derive(Clone, Copy, Debug)]
struct Light {
    b: Block,
    /// From its body's centre, in its frame.
    at: Vec3,
    col: Vec3,
    is: Is,
    shines: Shines,
    /// Its cell's sides (`oct`) and its room.
    x: u32,
    z: u32,
    room: u32,
    /// Seen from outside: false for a lamp shut in on every side, whose windows are lights of their own.
    open: bool,
    size: f32,
}

/// glints.wgsl `Light`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct LightGpu {
    at: [f32; 3],
    what: u32,
    col: [f32; 4],
    x: u32,
    z: u32,
    room: u32,
    _p: u32,
}

/// What was found round a light when it was last looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    at: Vec3,
    x: u32,
    z: u32,
    room: u32,
    open: bool,
    size: f32,
    /// Out: a flame under water or without oxygen, a machine that is gone.
    out: bool,
    panes: [Option<Vec3>; PANES],
}

struct Job {
    lights: std::sync::Arc<Vec<Light>>,
    /// The camera from each body's centre.
    cams: Vec<Vec3>,
}

/// A frame's lights in the order they are drawn, and where each kind ends.
#[derive(Default)]
struct Sorted {
    all: Vec<(u16, LightGpu)>,
    pools: u32,
    bulbs: u32,
    points: u32,
}

pub(crate) struct Glints {
    signs: HashMap<Block, Sign>,
    looks: HashMap<Block, Look>,
    /// Those to look at, the last first, and where the rounds over the known ones are.
    ask: Vec<Block>,
    /// Where each model's signal light sits, by its name, and of how many models that was.
    perches: HashMap<String, Vec3>,
    models: usize,
    /// The lamps and fires as last read: cell, light, whether it flickers.
    lamps: Vec<(Block, Vec3, bool)>,
    lights: std::sync::Arc<Vec<Light>>,
    /// What changed since they were last read, or last sent off.
    stale: bool,
    fresh: bool,
    lights_rev: u64,
    read_at: Option<Instant>,
    sent_at: Option<Instant>,
    sent_from: Vec<Vec3>,
    busy: bool,
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<Sorted>>,
    sorted: Sorted,
    gpu: Option<Gpu>,
}

struct Gpu {
    pool: wgpu::RenderPipeline,
    bulb: wgpu::RenderPipeline,
    point: wgpu::RenderPipeline,
    lights: wgpu::Buffer,
    view: wgpu::Buffer,
    group: wgpu::BindGroup,
    seen: wgpu::BindGroupLayout,
}

impl Default for Glints {
    fn default() -> Glints {
        Glints { signs: HashMap::new(), looks: HashMap::new(), ask: Vec::new(), perches: HashMap::new(), models: 0, lamps: Vec::new(), lights: Default::default(), stale: false, fresh: false, lights_rev: u64::MAX, read_at: None, sent_at: None, sent_from: Vec::new(), busy: false, tx: None, rx: None, sorted: Sorted::default(), gpu: None }
    }
}

/// A direction on an octahedron, two 16-bit numbers (glints.wgsl `oct`).
fn oct(v: Vec3) -> u32 {
    let v = v / (v.x.abs() + v.y.abs() + v.z.abs()).max(1e-9);
    let s = |a: f32| if a >= 0.0 { 1.0 } else { -1.0 };
    let (x, y) = if v.z >= 0.0 { (v.x, v.y) } else { ((1.0 - v.y.abs()) * s(v.x), (1.0 - v.x.abs()) * s(v.y)) };
    let q = |a: f32| (a.clamp(-1.0, 1.0) * 32767.0).round() as i32 as u16 as u32;
    q(x) | q(y) << 16
}

/// Whether light goes through block `m`: air, glass, water, plants, and what is a model of its own (a pipe, a fence, a chair).
fn clear(m: u16) -> bool {
    m == AIR || !BLOCKS.solid(m) || BLOCKS.glass(m) || BLOCKS.get(m).is_some_and(|d| d.model.is_some())
}

/// Whether block `m` ends a room: what light does not go through, and a window, which shines by itself.
fn shuts(m: u16) -> bool {
    !clear(m) || pane(m)
}

/// Whether a lamp behind block `m` lights it up: glass, and a window's model.
fn pane(m: u16) -> bool {
    BLOCKS.glass(m) || BLOCKS.get(m).is_some_and(|d| d.name.contains("window") || d.name.starts_with("glass pane"))
}

/// The room round cell `at`: how many cells are free from it to the wall on each side (`Light::room`'s order), 15 for none within `ROOM`. By five lines a side,
/// the longest counts: one machine beside a lamp is no wall.
fn room(cell: &dyn Fn(IVec3) -> u16, at: IVec3) -> [u32; 6] {
    // (the cell's x is the grid's j and its z the i, as `cell_axes` has them)
    [IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z, IVec3::X, IVec3::NEG_X].map(|d| {
        let side = if d.z == 0 { IVec3::new(d.y, d.x, 0) } else { IVec3::X };
        let up = if d.z == 0 { IVec3::Z } else { IVec3::Y };
        let free = |from: IVec3| (1..=ROOM).find(|k| shuts(cell(from + d * *k))).map(|k| k as u32 - 1);
        let mut far = 0;
        for off in [IVec3::ZERO, side * 2, side * -2, up * 2, up * -2] {
            if off != IVec3::ZERO && !(clear(cell(at + off)) && clear(cell(at + off / 2))) {
                continue;
            }
            match free(at + off) {
                None => return 15,
                Some(k) => far = far.max(k),
            }
        }
        far
    })
}

/// The first window each of the lines from cell `at` meets, at most `PANES`.
fn panes(cell: &dyn Fn(IVec3) -> u16, at: IVec3) -> Vec<IVec3> {
    let mut out: Vec<IVec3> = Vec::new();
    for i in -2..=2i32 {
        for j in -2..=2i32 {
            // (the ring of 16 ways round it, level and one step up)
            if i.abs().max(j.abs()) != 2 {
                continue;
            }
            for up in [0.0, 0.35, -0.35] {
                let way = Vec3::new(i as f32, j as f32, up * 2.0) / 2.0;
                let hit = (1..=PANE_CELLS).map(|k| at + (way * k as f32).round().as_ivec3()).find(|c| {
                    let m = cell(*c);
                    pane(m) || !clear(m)
                });
                if let Some(c) = hit.filter(|c| pane(cell(*c)) && out.iter().all(|o| (*o - *c).abs().max_element() > 1)) {
                    out.push(c);
                    if out.len() == PANES {
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// Where a machine's signal light sits in its model, in its cell's metres: on the middle of the highest level top wide enough for it, of the parts no
/// clip moves. None for a model without one.
pub(crate) fn perch(model: &engine::models::Model) -> Option<Vec3> {
    let moves = |mut i: usize| loop {
        if model.clips.iter().any(|c| c.key.iter().any(|k| k.part == model.parts[i].name && (k.shift != [0.0; 3] || k.turn != [0.0; 3]))) {
            return true;
        }
        match model.up.get(i).copied().flatten() {
            Some(k) => i = k,
            None => return false,
        }
    };
    let rest = model.pose(None, 0.0);
    let mut best: Option<(f32, Vec3)> = None;
    for (i, p) in model.parts.iter().enumerate().filter(|(i, _)| !moves(*i)) {
        for b in &p.boxes {
            let m = rest[i] * b.frame();
            let s = Vec3::from(b.size.map(|v| v as f32));
            // (level: one of its axes is up)
            let axes = [Vec3::X * s.x, Vec3::Y * s.y, Vec3::Z * s.z].map(|v| m.transform_vector3(v));
            let Some(up) = (0..3).find(|a| axes[*a].y.abs() > 0.999 * axes[*a].length() && axes[*a].length() > 1e-4) else { continue };
            let wide = axes[(up + 1) % 3].length().min(axes[(up + 2) % 3].length());
            if wide < 0.11 {
                continue;
            }
            let mid = m.transform_point3(s * 0.5) + Vec3::Y * axes[up].y.abs() * 0.5;
            // (a wider top a little lower before a narrow one)
            let worth = mid.y + 0.25 * wide.min(0.5);
            if best.is_none_or(|b| worth > b.0) {
                best = Some((worth, mid));
            }
        }
    }
    best.map(|b| b.1)
}

/// The colour and the beat of a signal light.
fn shown(s: Sign) -> (Vec3, Shines) {
    match s {
        Sign::Works => (Vec3::new(0.10, 1.0, 0.28), Shines::Still),
        Sign::Waits => (Vec3::new(1.0, 0.56, 0.05), Shines::Breathes),
        Sign::Stuck => (Vec3::new(1.0, 0.07, 0.04), Shines::Blinks),
    }
}

/// How wide the cells are, as a power of two metres, within which lights `d` metres off are one point: some 6 px of a 1440-line screen.
fn level(d: f32) -> u32 {
    (d * 0.005).max(1.0).log2().floor().min(9.0) as u32
}

/// The lights as the camera sees them: the nearest lamps past the traced ones that throw light, the near signal lights, and the points, merged by distance.
fn arrange(lights: &[Light], cams: &[Vec3]) -> Sorted {
    let far = |l: &Light| cams.get(l.b.body as usize).map(|c| (l.at - *c).length()).filter(|d| d.is_finite());
    let gpu = |l: &Light, many: f32| {
        let beat = (l.b.pos.x * 31 + l.b.pos.y * 57 + l.b.pos.z * 13).rem_euclid(256) as u32;
        (l.b.body, LightGpu { at: l.at.to_array(), what: (l.is as u32) << 8 | (l.shines as u32) << 12 | beat << 16, col: [l.col.x, l.col.y, l.col.z, many], x: l.x, z: l.z, room: l.room, _p: 0 })
    };
    let mut pools: Vec<(f32, u16, LightGpu)> = Vec::new();
    let mut bulbs: Vec<(f32, u16, LightGpu)> = Vec::new();
    let mut points: Vec<(f32, u16, LightGpu)> = Vec::new();
    // (thrown light by the 4 m, so a wall of lamps is a few squares; the points by the level of their distance)
    let mut near: HashMap<(u16, u8, IVec3), (Light, f32, f32)> = HashMap::new();
    let mut merged: HashMap<(u16, u8, u32, IVec3, bool), (Light, Vec3, Vec3, f32, f32)> = HashMap::new();
    for l in lights {
        let Some(d) = far(l) else { continue };
        if l.is == Is::Sign {
            if (d as f64) < SIGN_M {
                let (b, g) = gpu(l, l.size);
                if d < 90.0 {
                    bulbs.push((d, b, g));
                }
                points.push((d, b, g));
            }
            continue;
        }
        if l.is == Is::Lamp && (38.0..400.0).contains(&d) {
            let at = near.entry((l.b.body, l.b.face, l.b.pos >> 2)).or_insert((*l, 0.0, d));
            at.1 += 1.0;
            if at.1 > 1.0 {
                // (more of one kind side by side: brighter, not by each of them)
                at.0.col = at.0.col.max(l.col) * if at.1 < 6.0 { 1.08 } else { 1.0 };
            }
        }
        if !l.open || d < 38.0 {
            continue;
        }
        // (the level by the distance of the whole 64 m or 512 m round it, so the lights of one point agree on it)
        let k = level(if d > 3000.0 { (d / 512.0).round() * 512.0 } else if d > 500.0 { (d / 64.0).round() * 64.0 } else { d });
        let e = merged.entry((l.b.body, l.b.face, k, l.b.pos >> k as i32, l.is == Is::Pane && k == 0)).or_insert((*l, Vec3::ZERO, Vec3::ZERO, 0.0, d));
        let w = if l.is == Is::Pane { 0.4 } else { 1.0 };
        // (placed from the first, or a sum of thousands of metres loses the millimetres)
        e.1 += (l.at - e.0.at) * w;
        e.2 += l.col * w;
        e.3 += w;
        e.4 = e.4.min(d);
    }
    for (l, _, d) in near.into_values() {
        let (b, g) = gpu(&l, 1.0);
        pools.push((d, b, g));
    }
    // (a signal light throws its own little light on its machine)
    pools.extend(bulbs.iter().filter(|b| b.0 < 70.0).copied());
    for (l, at, col, n, d) in merged.into_values() {
        let l = Light { at: l.at + at / n, col: col / n, ..l };
        let (b, g) = gpu(&l, n);
        points.push((d, b, g));
    }
    let mut out = Sorted::default();
    let mut lay = |mut v: Vec<(f32, u16, LightGpu)>, most: usize| {
        if v.len() > most {
            v.select_nth_unstable_by(most, |a, b| a.0.total_cmp(&b.0));
            v.truncate(most);
        }
        out.all.extend(v.iter().map(|l| (l.1, l.2)));
        v.len() as u32
    };
    let (a, b, c) = (lay(pools, POOLS), lay(bulbs, BULBS), lay(points, POINTS));
    (out.pools, out.bulbs, out.points) = (a, b, c);
    out
}

impl Glints {
    /// The server's word on the machines' lights (`ToClient::Signs`).
    pub fn told(&mut self, v: Vec<(Block, Option<Sign>)>) {
        for (b, s) in v {
            match s {
                Some(s) => {
                    if self.signs.insert(b, s).is_none() {
                        self.ask.push(b);
                    }
                }
                None => _ = self.signs.remove(&b),
            }
        }
        self.stale = true;
    }

    /// Whether nothing is drawn yet for want of its pipelines.
    pub fn idle(&self) -> bool {
        self.gpu.is_none()
    }

    /// How many machines show each light, and the lights drawn: the state dump's.
    pub fn counts(&self) -> [usize; 4] {
        let n = |s| self.signs.values().filter(|v| **v == s).count();
        [n(Sign::Works), n(Sign::Waits), n(Sign::Stuck), self.sorted.all.len()]
    }

    /// Light `b` looked at in the world: where it is, its room, its windows.
    fn look(world: &World, perches: &HashMap<String, Vec3>, b: Block, sign: bool) -> Look {
        let body = &world.bodies[b.body as usize];
        let [o, x, y, z] = cell_axes(world, b);
        let from = |p: DVec3| (p - body.centre).as_vec3();
        let mid = o + (x + y + z) * 0.5;
        let cell = |p: IVec3| {
            let n = body.n;
            if (0..n).contains(&p.x) && (0..n).contains(&p.y) && p.z >= 0 { world.block(Block { pos: p, ..b }) } else { AIR }
        };
        let (ox, oz) = (oct(x.as_vec3()), oct(z.as_vec3()));
        let m = cell(b.pos);
        if !sign {
            let r = room(&cell, b.pos);
            let shut = r.iter().all(|k| *k < 15);
            let mut p = [None; PANES];
            for (to, c) in p.iter_mut().zip(if shut || r[2] < 15 { panes(&cell, b.pos) } else { Vec::new() }) {
                *to = Some(from(world.block_centre(Block { pos: c, ..b })));
            }
            let flame = world.models.get(&b).and_then(|m| BLOCKS.get(*m)).is_some_and(|d| d.flame);
            let packed = r.iter().enumerate().fold(0, |w, (k, v)| w | v << (k * 4));
            return Look { at: from(mid), x: ox, z: oz, room: packed, open: !shut, size: 1.0, out: flame && world.flame_out(b), panes: p };
        }
        // a machine: on its model's highest top, a machine of many blocks' on the middle of its roof
        let many = engine::multiblocks::formed(m).map(|_| engine::multiblocks::cells_of(world, b)).filter(|c| c.len() > 1);
        let (at, over, size) = match &many {
            Some(cells) => {
                let (lo, hi) = cells.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), c| (lo.min(c.pos), hi.max(c.pos)));
                let off = |c: &Block| (c.pos * 2 - lo - hi).truncate().abs().element_sum();
                let top = cells.iter().filter(|c| c.pos.z == hi.z).min_by_key(|c| off(c)).copied().unwrap_or(b);
                let [o, x, y, z] = cell_axes(world, top);
                (o + (x + z) * 0.5 + y * 1.09, Block { pos: top.pos + IVec3::Z, ..top }, 2.4)
            }
            None => {
                let spot = BLOCKS.get(m).and_then(|d| d.model.as_deref()).and_then(|n| perches.get(n)).copied().unwrap_or(Vec3::new(0.5, 1.0, 0.5));
                let p = lean(world, b).transform_point3(spot + Vec3::Y * 0.035);
                (o + x * p.x as f64 + y * p.y as f64 + z * p.z as f64, Block { pos: b.pos + IVec3::Z, ..b }, 1.0)
            }
        };
        // (something stands on it: on its front instead, near the top)
        let at = if clear(cell(over.pos)) && BLOCKS.get(cell(over.pos)).is_none_or(|d| d.model.is_none()) {
            at
        } else {
            let p = lean(world, b).transform_point3(Vec3::new(0.86, 0.86, -0.04));
            o + x * p.x as f64 + y * p.y as f64 + z * p.z as f64
        };
        Look { at: from(at), x: ox, z: oz, room: 0xffffff, open: true, size, out: !BLOCKS.solid(m) && m == AIR, panes: [None; PANES] }
    }

    /// The lights read from the world again when they changed (`burning`: the models' own lights, cell and colour), a few looked at, and all sent off to be
    /// sorted when the camera has moved. `cams`: the camera in each body's coordinates.
    pub fn step(&mut self, world: &World, models: &[(Loaded, Vec<(u32, u32)>)], burning: impl FnOnce() -> Vec<(Block, [f32; 3])>, cams: &[(DVec3, glam::DMat3)]) {
        let now = Instant::now();
        let bodies = world.bodies.len();
        if self.lights_rev != world.lights_rev {
            self.stale = true;
        }
        if self.read_at.is_none_or(|t| now - t > EVERY) {
            // (a machine lit or gone out says so by its state alone: read at every turn, they are few)
            let mut lamps: Vec<(Block, Vec3, bool)> = burning().into_iter().map(|(b, l)| (b, Vec3::from(l), true)).collect();
            if std::mem::take(&mut self.stale) || lamps.len() != self.lamps.iter().filter(|l| l.2).count() || self.read_at.is_none() {
                self.lights_rev = world.lights_rev;
                // (the monolith has a light of its own in the air, and under the ground nothing is seen from afar)
                let own = |b: &Block| BLOCKS.get(world.edit(*b).unwrap_or(AIR)).is_some_and(|d| d.name.starts_with("monolith"));
                let lit: std::collections::HashSet<Block> = lamps.iter().map(|l| l.0).collect();
                lamps.extend(world.lights.iter().filter(|(b, _)| (b.body as usize) < bodies && !lit.contains(*b) && !own(b)).map(|(b, l)| (*b, Vec3::from(*l), false)));
                self.ask.extend(lamps.iter().map(|l| l.0).filter(|b| !self.looks.contains_key(b)));
                self.lamps = lamps;
                let known: std::collections::HashSet<Block> = self.lamps.iter().map(|l| l.0).chain(self.signs.keys().copied()).collect();
                self.looks.retain(|b, _| known.contains(b));
                self.fresh = true;
            }
            self.read_at = Some(now);
        }
        self.look_round(world, models, cams, now);
        if self.fresh && self.sent_at.is_none_or(|t| now - t > SORT) && !self.busy {
            self.lights = std::sync::Arc::new(self.gathered());
            self.fresh = false;
            self.send(world, cams, now);
        } else if !self.lights.is_empty() && !self.busy && self.sent_at.is_none_or(|t| now - t > SORT) && self.moved(world, cams) {
            self.send(world, cams, now);
        }
    }

    /// The next few lights looked at, new ones first, then round and round, within a frame's budget; those farther than 4 km not again.
    fn look_round(&mut self, world: &World, models: &[(Loaded, Vec<(u32, u32)>)], cams: &[(DVec3, glam::DMat3)], now: Instant) {
        if self.ask.is_empty() {
            let near = |b: &Block| cams.get(b.body as usize).is_some_and(|c| world.block_centre(*b).distance(c.0) < 4000.0);
            // (a round begins at most as often as they are read)
            if self.read_at == Some(now) {
                self.ask.extend(self.looks.keys().filter(|b| near(b)));
            }
        }
        if self.ask.is_empty() {
            return;
        }
        if self.perches.is_empty() || self.read_at == Some(now) && self.models != models.len() {
            self.models = models.len();
            self.perches = models.iter().filter_map(|(l, _)| Some((l.name.clone(), l.perch?))).collect();
        }
        let began = Instant::now();
        while let Some(b) = self.ask.pop() {
            let new = !self.looks.contains_key(&b);
            if (b.body as usize) < world.bodies.len() && world.loaded(b.body as usize) {
                let look = Glints::look(world, &self.perches, b, self.signs.contains_key(&b));
                if self.looks.insert(b, look) != Some(look) {
                    self.fresh = true;
                }
            }
            if began.elapsed().as_secs_f64() > if new { LOOK_NEW_S } else { LOOK_S } {
                break;
            }
        }
    }

    /// Every light as it was last looked at.
    fn gathered(&self) -> Vec<Light> {
        let mut out = Vec::with_capacity(self.lamps.len() + self.signs.len());
        for (b, col, burns) in &self.lamps {
            // (a machine that burns and has a signal light: its look is the signal's, its fire at the same place)
            let Some(k) = self.looks.get(b).filter(|k| !k.out) else { continue };
            let shines = if *burns { Shines::Flickers } else { Shines::Still };
            let l = Light { b: *b, at: k.at, col: *col, is: Is::Lamp, shines, x: k.x, z: k.z, room: k.room, open: k.open, size: 1.0 };
            out.push(l);
            out.extend(k.panes.iter().flatten().map(|p| Light { at: *p, is: Is::Pane, open: true, room: 0xffffff, ..l }));
        }
        for (b, s) in &self.signs {
            let Some(k) = self.looks.get(b).filter(|k| !k.out) else { continue };
            let (col, shines) = shown(*s);
            out.push(Light { b: *b, at: k.at, col, is: Is::Sign, shines, x: k.x, z: k.z, room: k.room, open: true, size: k.size });
        }
        out
    }

    fn eyes(world: &World, cams: &[(DVec3, glam::DMat3)]) -> Vec<Vec3> {
        world.bodies.iter().zip(cams).map(|(b, c)| (c.0 - b.centre).as_vec3()).collect()
    }

    /// Whether the camera moved enough on its way to be worth a new order: 2 m, or a hundredth of its height over a body with lights.
    fn moved(&self, world: &World, cams: &[(DVec3, glam::DMat3)]) -> bool {
        let at = Glints::eyes(world, cams);
        at.len() != self.sent_from.len() || at.iter().zip(&self.sent_from).zip(world.bodies.iter()).any(|((a, b), w)| (*a - *b).length() > (2.0f32).max((a.length() - w.radius as f32) * 0.01))
    }

    fn send(&mut self, world: &World, cams: &[(DVec3, glam::DMat3)], now: Instant) {
        let tx = self.tx.get_or_insert_with(|| {
            let (tx, jobs) = std::sync::mpsc::channel::<Job>();
            let (done, rx) = std::sync::mpsc::channel();
            self.rx = Some(rx);
            let work = move || {
                for j in jobs {
                    if done.send(arrange(&j.lights, &j.cams)).is_err() {
                        break;
                    }
                }
            };
            std::thread::Builder::new().name("glints".into()).spawn(work).expect("a thread");
            tx
        });
        self.sent_from = Glints::eyes(world, cams);
        self.busy = tx.send(Job { lights: self.lights.clone(), cams: self.sent_from.clone() }).is_ok();
        self.sent_at = Some(now);
    }

    /// What the thread last made to the GPU, and this frame's clock and haze (a metre). `reslot`: bodies changed their GPU slots.
    pub fn upload(&mut self, queue: &wgpu::Queue, reslot: bool, clock: f32, haze: f32, fov_y: f32) {
        let new = self.rx.as_ref().and_then(|rx| rx.try_iter().last());
        let Some(gpu) = &self.gpu else { return };
        let fresh = new.is_some();
        if let Some(s) = new {
            (self.sorted, self.busy) = (s, false);
        }
        if (fresh || reslot) && !self.sorted.all.is_empty() {
            // (a body without a slot is not drawn: its lights out of the picture)
            let all: Vec<LightGpu> = self.sorted.all.iter().map(|(b, l)| crate::gpu::slot(*b).map_or(LightGpu { col: [0.0; 4], ..*l }, |s| LightGpu { what: l.what | s as u32, ..*l })).collect();
            queue.write_buffer(&gpu.lights, 0, bytemuck::cast_slice(&all));
        }
        if !self.sorted.all.is_empty() {
            let (w, h) = (crate::gpu::sw() as f32, crate::gpu::sh() as f32);
            let px = 2.0 * (fov_y * 0.5).tan() / h;
            queue.write_buffer(&gpu.view, 0, bytemuck::cast_slice(&[[clock, haze, px, 1.0], [w, h, 0.0, 0.0]]));
        }
    }

    /// What reads the G-buffer: its colours and its normals with their distance (`Gi::targets`).
    pub fn seen(&self, device: &wgpu::Device, albedo: &wgpu::TextureView, gbuf: &wgpu::TextureView) -> Option<wgpu::BindGroup> {
        let gpu = self.gpu.as_ref().filter(|_| self.sorted.pools > 0)?;
        let entry = |binding, v| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) };
        Some(device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("glints seen"), layout: &gpu.seen, entries: &[entry(0, albedo), entry(1, gbuf)] }))
    }

    /// The thrown light, on the finished land and before the water.
    pub fn pools(&self, rp: &mut wgpu::RenderPass, seen: &wgpu::BindGroup) {
        let Some(gpu) = self.gpu.as_ref().filter(|_| self.sorted.pools > 0) else { return };
        rp.set_pipeline(&gpu.pool);
        rp.set_bind_group(1, &gpu.group, &[]);
        rp.set_bind_group(2, seen, &[]);
        rp.draw(0..6, 0..self.sorted.pools);
    }

    pub fn bulbs(&self, rp: &mut wgpu::RenderPass) {
        let Some(gpu) = self.gpu.as_ref().filter(|_| self.sorted.bulbs > 0) else { return };
        rp.set_pipeline(&gpu.bulb);
        rp.set_bind_group(1, &gpu.group, &[]);
        rp.draw(0..36, self.sorted.pools..self.sorted.pools + self.sorted.bulbs);
    }

    /// The points of light, over the water and the glass.
    pub fn points(&self, rp: &mut wgpu::RenderPass) {
        let Some(gpu) = self.gpu.as_ref().filter(|_| self.sorted.points > 0) else { return };
        let from = self.sorted.pools + self.sorted.bulbs;
        rp.set_pipeline(&gpu.point);
        rp.set_bind_group(1, &gpu.group, &[]);
        rp.draw(0..6, from..from + self.sorted.points);
    }

    /// The pipelines, made beside the first frames; `globals`: the frame's.
    pub fn start(&mut self, g: &crate::gpu::Gpu) {
        let device = &g.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("glints"), source: wgpu::ShaderSource::Wgsl(include_str!("glints.wgsl").into()) });
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let own = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glints"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: both, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: both, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let tex = |binding, sample_type| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None };
        let seen = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("glints seen"), entries: &[tex(0, wgpu::TextureSampleType::Float { filterable: false }), tex(1, wgpu::TextureSampleType::Uint)] });
        let layout = |groups: &[Option<&wgpu::BindGroupLayout>]| device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("glints"), bind_group_layouts: groups, immediate_size: 0 });
        // (laid over what is there: bright ones roll off towards white, never past it)
        let over = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrc, operation: wgpu::BlendOperation::Add };
        let pipe = |vs, fs, layout: &wgpu::PipelineLayout, solid: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(fs), targets: &[Some(wgpu::ColorTargetState { format: g.config.format, blend: (!solid).then_some(wgpu::BlendState { color: over, alpha: over }), write_mask: wgpu::ColorWrites::COLOR })], compilation_options: Default::default() }),
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: Some(solid), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), stencil: Default::default(), bias: Default::default() }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: g.pipes.as_ref(),
            })
        };
        let (two, three) = (layout(&[Some(&g.bgl), Some(&own)]), layout(&[Some(&g.bgl), Some(&own), Some(&seen)]));
        let buf = |label, size, usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let lights = buf("glints", ((POOLS + BULBS + POINTS) * std::mem::size_of::<LightGpu>()) as u64, wgpu::BufferUsages::STORAGE);
        let view = buf("glints view", 32, wgpu::BufferUsages::UNIFORM);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("glints"), layout: &own, entries: &[wgpu::BindGroupEntry { binding: 0, resource: lights.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: view.as_entire_binding() }] });
        self.gpu = Some(Gpu { pool: pipe("pool_vs", "pool_fs", &three, false), bulb: pipe("bulb_vs", "bulb_fs", &two, true), point: pipe("glint_vs", "glint_fs", &two, false), lights, view, group, seen });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(pos: [i32; 3], at: Vec3) -> Light {
        Light { b: Block { body: 0, face: 0, pos: pos.into() }, at, col: Vec3::ONE, is: Is::Lamp, shines: Shines::Still, x: 0, z: 0, room: 0, open: true, size: 1.0 }
    }

    /// A hall of lamps stays that many lights whatever the distance, in fewer and fewer points; near by there is none, the traced lamps are there.
    #[test]
    fn far_lamps_run_together_and_none_is_lost() {
        let v: Vec<Light> = (0..400).map(|k| lamp([k % 20 * 2, k / 20 * 2, 5], Vec3::new((k % 20 * 2) as f32, (k / 20 * 2) as f32, 0.0))).collect();
        let points = |d: f32| {
            let s = arrange(&v, &[Vec3::new(20.0, 20.0, d)]);
            let p = s.all[(s.pools + s.bulbs) as usize..].to_vec();
            (p.len(), p.iter().map(|l| l.1.col[3]).sum::<f32>())
        };
        assert_eq!(points(10.0).0, 0, "the traced ones");
        let (near, far, orbit) = (points(120.0), points(3000.0), points(400_000.0));
        assert!(near.0 == 400 && far.0 < 100 && orbit.0 <= 4, "{near:?} {far:?} {orbit:?}");
        assert!([near, far, orbit].iter().all(|p| (p.1 - 400.0).abs() < 0.5));
    }

    /// More lights than there is room for: the nearest stay.
    #[test]
    fn past_the_room_the_nearest_are_drawn() {
        let v: Vec<Light> = (0..9000).map(|k| Light { is: Is::Sign, ..lamp([k, 0, 0], Vec3::new(50.0 + k as f32 * 0.1, 0.0, 0.0)) }).collect();
        let s = arrange(&v, &[Vec3::ZERO]);
        assert_eq!((s.bulbs, s.points), (400, POINTS as u32));
        assert!(s.all[(s.pools + s.bulbs) as usize..].iter().all(|l| l.1.at[0] <= 50.0 + POINTS as f32 * 0.1));
    }

    /// A lamp in a closed room lights that room alone and shows by its window; one beside a machine out of doors is open.
    #[test]
    fn a_room_keeps_its_light_but_for_its_window() {
        let [stone, glass] = ["stone", "glass"].map(|n| BLOCKS.id(n));
        // (a room of 7 x 7 x 4 free cells, its window in the wall at x = 4)
        let hut = |p: IVec3| match () {
            _ if p == IVec3::new(4, 0, 0) => glass,
            _ if p.x.abs() == 4 || p.y.abs() == 4 || p.z == -2 || p.z == 3 => stone,
            _ => AIR,
        };
        assert_eq!(room(&hut, IVec3::ZERO), [3, 3, 2, 1, 3, 3]);
        assert_eq!(panes(&hut, IVec3::ZERO), vec![IVec3::new(4, 0, 0)]);
        let yard = |p: IVec3| if p == IVec3::X || p.z < 0 { stone } else { AIR };
        let r = room(&yard, IVec3::ZERO);
        assert_eq!((r[4], r[3], r[2]), (15, 0, 15), "a block beside it is no wall, the ground is a floor");
        assert!(panes(&yard, IVec3::ZERO).is_empty());
    }

    /// Every machine's light sits on it: over its foot and in its cell, near its top.
    #[test]
    fn a_light_sits_on_top_of_each_machine() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let pal = engine::palette::Palette::parse(&std::fs::read_to_string(data.join("palette.toml")).unwrap()).unwrap();
        for n in ["assembler", "lathe", "electric furnace", "diesel generator", "chemical reactor", "mining drill", "flux mast", "quarry"] {
            let m = engine::models::Model::parse(n, &std::fs::read_to_string(data.join(format!("models/{n}.toml"))).unwrap(), &pal).unwrap();
            let p = perch(&m).unwrap_or_else(|| panic!("{n} has no top"));
            assert!(p.y > 0.4 && p.y < 4.0 && (-0.1..1.1).contains(&p.x) && (-0.1..1.1).contains(&p.z), "{n}: {p}");
        }
    }

    /// The shader's copies of the frame's numbers and of this file's.
    #[test]
    fn the_shader_has_the_same_numbers() {
        let s = include_str!("glints.wgsl");
        assert!(s.contains(&format!("bodies: array<Body, {}>,", crate::gpu::MAX_BODIES)));
        assert!(s.contains(&format!("const TRACED_M: f32 = {:.1};", crate::gpu::LAMP_REACH)));
        assert_eq!([Is::Lamp as u32, Is::Sign as u32, Is::Pane as u32], [0, 1, 2]);
        assert_eq!([Shines::Still as u32, Shines::Flickers as u32, Shines::Breathes as u32, Shines::Blinks as u32], [0, 1, 2, 3]);
        let v = Vec3::new(-0.3, 0.5, -0.8).normalize();
        let e = oct(v);
        let (x, y) = ((e as u16 as i16) as f32 / 32767.0, ((e >> 16) as u16 as i16) as f32 / 32767.0);
        let z = 1.0 - x.abs() - y.abs();
        let t = (-z).max(0.0);
        let back = Vec3::new(x + if x >= 0.0 { -t } else { t }, y + if y >= 0.0 { -t } else { t }, z).normalize();
        assert!(back.distance(v) < 1e-3, "{back}");
    }

    /// What it costs with ten thousand lights: a sort on its thread, and a frame's own part.
    #[test]
    #[ignore]
    fn ten_thousand_lights_cost() {
        let v: Vec<Light> = (0..10_000).map(|k| Light { is: if k % 2 == 0 { Is::Sign } else { Is::Lamp }, ..lamp([k % 100 * 2, k / 100 * 2, 5], Vec3::new((k % 100 * 2) as f32, (k / 100 * 2) as f32, 0.0)) }).collect();
        for d in [20.0, 300.0, 50_000.0] {
            let t = Instant::now();
            let n = (0..20).map(|_| arrange(&v, &[Vec3::new(100.0, 100.0, d)]).all.len()).sum::<usize>() / 20;
            println!("{d} m off: {:.2} ms to sort, {n} drawn", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
        }
    }
}
