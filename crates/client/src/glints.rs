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

/// What the sorting thread is told: it keeps its own copy of all the lights, so the frame thread only passes on what changed.
enum Say {
    Sign(Block, Option<Sign>),
    /// A machine that glows at work, a lit furnace.
    Fire(Block, Option<Vec3>),
    /// The lamps that changed, those that are gone with none; `true`: these are all there are.
    Lamps(bool, Vec<(Block, Option<Vec3>)>),
    /// What was found round a light; `true`: round a machine's signal light, which is another place than its fire.
    Look(Block, bool, Look),
    /// Sort them for a camera, from each body's centre.
    Sort(Vec<Vec3>),
}

#[derive(Default)]
struct Sorter {
    signs: HashMap<Block, Sign>,
    fires: HashMap<Block, Vec3>,
    lamps: HashMap<Block, Vec3>,
    looks: HashMap<(Block, bool), Look>,
    lights: Vec<Light>,
    stale: bool,
}

/// A frame's lights in the order they are drawn, and where each kind ends.
#[derive(Default)]
struct Sorted {
    all: Vec<(u16, LightGpu)>,
    pools: u32,
    bulbs: u32,
    points: u32,
}

#[derive(Default)]
pub(crate) struct Glints {
    signs: HashMap<Block, Sign>,
    fires: HashMap<Block, Vec3>,
    lamps: HashMap<Block, Vec3>,
    looks: HashMap<(Block, bool), Look>,
    /// Those to look at for the first time, the last first; those looked at, and how far the round over them is.
    ask: Vec<(Block, bool)>,
    ring: Vec<(Block, bool)>,
    at: usize,
    /// Models whose state changed, still to ask for their light.
    turned: Vec<Block>,
    later: Vec<Block>,
    /// Which bodies are here: what stands on one that came since is asked for then.
    here: Vec<bool>,
    /// Where each model's signal light sits, by its name, and of how many models that was.
    perches: HashMap<String, Vec3>,
    models: usize,
    /// Up to which change of the world's lamps they were read (`Lights::mark`).
    lights_rev: Option<(u64, u64)>,
    /// Something was told since the last sort.
    fresh: bool,
    read_at: Option<Instant>,
    sent_at: Option<Instant>,
    sent_from: Vec<Vec3>,
    busy: bool,
    tx: Option<Sender<Say>>,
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
    let mut called: HashMap<(u16, u8, u32, IVec3, u8), (f32, u16, LightGpu)> = HashMap::new();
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
                // (past where they can be told apart, one of a colour for each few cells)
                let k = level(d * 2.0);
                match called.entry((l.b.body, l.b.face, k, l.b.pos >> k as i32, l.shines as u8)) {
                    std::collections::hash_map::Entry::Vacant(e) => _ = e.insert((d, b, g)),
                    std::collections::hash_map::Entry::Occupied(mut e) => e.get_mut().2.col[3] = e.get().2.col[3].max(l.size),
                }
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
    // (each its own room: a factory's signal lights never push out the lamps behind it)
    let (a, b, c) = (lay(pools, POOLS), lay(bulbs, BULBS), lay(called.into_values().collect(), POINTS / 3) + lay(points, POINTS - POINTS / 3));
    (out.pools, out.bulbs, out.points) = (a, b, c);
    out
}

impl Sorter {
    /// One thing told; a camera to sort for, if that is what it was.
    fn hear(&mut self, what: Say) -> Option<Vec<Vec3>> {
        self.stale |= !matches!(what, Say::Sort(_));
        match what {
            Say::Sign(b, Some(s)) => _ = self.signs.insert(b, s),
            Say::Sign(b, None) => {
                self.signs.remove(&b);
                self.looks.remove(&(b, true));
            }
            Say::Fire(b, Some(l)) => _ = self.fires.insert(b, l),
            Say::Fire(b, None) => {
                self.fires.remove(&b);
                self.gone(b);
            }
            Say::Lamps(all, v) => {
                if all {
                    let old = std::mem::take(&mut self.lamps);
                    self.lamps = v.into_iter().filter_map(|(b, l)| Some((b, l?))).collect();
                    old.into_keys().for_each(|b| self.gone(b));
                    return None;
                }
                for (b, l) in v {
                    match l {
                        Some(l) => _ = self.lamps.insert(b, l),
                        None => {
                            self.lamps.remove(&b);
                            self.gone(b);
                        }
                    }
                }
            }
            Say::Look(b, sign, l) => _ = self.looks.insert((b, sign), l),
            Say::Sort(cams) => return Some(cams),
        }
        None
    }

    /// What was seen round a lamp forgotten, unless it is there still or a fire is.
    fn gone(&mut self, b: Block) {
        if !self.lamps.contains_key(&b) && !self.fires.contains_key(&b) {
            self.looks.remove(&(b, false));
        }
    }

    fn sort(&mut self, cams: &[Vec3]) -> Sorted {
        if std::mem::take(&mut self.stale) {
            self.lights = self.gathered();
        }
        arrange(&self.lights, cams)
    }

    /// Every light as it was last looked at.
    fn gathered(&self) -> Vec<Light> {
        let mut out = Vec::with_capacity(self.lamps.len() + self.fires.len() + self.signs.len());
        let lamps = self.lamps.iter().filter(|l| !self.fires.contains_key(l.0)).map(|l| (*l.0, *l.1, Shines::Still));
        for (b, col, shines) in lamps.chain(self.fires.iter().map(|(b, l)| (*b, *l, Shines::Flickers))) {
            let Some(k) = self.looks.get(&(b, false)).filter(|k| !k.out) else { continue };
            let l = Light { b, at: k.at, col, is: Is::Lamp, shines, x: k.x, z: k.z, room: k.room, open: k.open, size: 1.0 };
            out.push(l);
            out.extend(k.panes.iter().flatten().map(|p| Light { at: *p, is: Is::Pane, open: true, room: 0xffffff, ..l }));
        }
        for (b, s) in &self.signs {
            let Some(k) = self.looks.get(&(*b, true)).filter(|k| !k.out) else { continue };
            let (col, shines) = shown(*s);
            out.push(Light { b: *b, at: k.at, col, is: Is::Sign, shines, x: k.x, z: k.z, room: k.room, open: true, size: k.size });
        }
        out
    }
}

impl Glints {
    pub fn signs(&self) -> &HashMap<Block, Sign> {
        &self.signs
    }

    /// The server's word on the machines' lights (`ToClient::Signs`).
    pub fn told(&mut self, v: Vec<(Block, Option<Sign>)>) {
        for (b, s) in v {
            match s {
                Some(s) => {
                    if self.signs.insert(b, s).is_none() {
                        self.ask.push((b, true));
                    }
                }
                None => {
                    self.signs.remove(&b);
                    self.looks.remove(&(b, true));
                }
            }
            self.say(Say::Sign(b, s));
        }
    }

    fn say(&mut self, what: Say) {
        let tx = self.tx.get_or_insert_with(|| {
            let (tx, told) = std::sync::mpsc::channel::<Say>();
            let (done, rx) = std::sync::mpsc::channel();
            self.rx = Some(rx);
            let work = move || {
                let mut all = Sorter::default();
                for what in told {
                    if let Some(cams) = all.hear(what) {
                        if done.send(all.sort(&cams)).is_err() {
                            break;
                        }
                    }
                }
            };
            std::thread::Builder::new().name("glints".into()).spawn(work).expect("a thread");
            tx
        });
        _ = tx.send(what);
        self.fresh = true;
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
            return Look { at: from(mid), x: ox, z: oz, room: packed, open: !shut, size: 1.0, out: m == AIR || flame && world.flame_out(b), panes: p };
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
        // (something stands on it: on its front instead, near the top, a low model's a hand under its own top)
        let at = if clear(cell(over.pos)) && BLOCKS.get(cell(over.pos)).is_none_or(|d| d.model.is_none()) {
            at
        } else {
            let top = BLOCKS.get(m).and_then(|d| d.model.as_deref()).and_then(|n| perches.get(n)).map_or(1.0, |p| p.y);
            let p = lean(world, b).transform_point3(Vec3::new(0.86, (top - 0.1).clamp(0.1, 0.86), -0.04));
            o + x * p.x as f64 + y * p.y as f64 + z * p.z as f64
        };
        Look { at: from(at), x: ox, z: oz, room: 0xffffff, open: true, size, out: !BLOCKS.solid(m) && m == AIR, panes: [None; PANES] }
    }

    /// What changed in the world passed on, a few lights looked at, and all sorted again when that or the camera asks for it. `cams`: the camera in each
    /// body's coordinates.
    pub fn step(&mut self, world: &World, models: &mut crate::models::Models, cams: &[(DVec3, glam::DMat3)]) {
        let now = Instant::now();
        self.turned.append(&mut models.turned);
        if self.read_at.is_none_or(|t| now - t > EVERY) {
            self.read_at = Some(now);
            self.read(world, &models.list);
        }
        self.look_round(world, models, cams, now);
        if !self.busy && self.sent_at.is_none_or(|t| now - t > SORT) && (self.fresh || self.moved(world, cams)) {
            self.sent_from = Glints::eyes(world, cams);
            self.say(Say::Sort(self.sent_from.clone()));
            (self.busy, self.fresh, self.sent_at) = (true, false, Some(now));
        }
    }

    /// The world's lamps where they changed, and what stands on a body that came in since.
    fn read(&mut self, world: &World, models: &[(Loaded, Vec<(u32, u32)>)]) {
        if self.models != models.len() {
            self.models = models.len();
            self.perches = models.iter().filter_map(|(l, _)| Some((l.name.clone(), l.perch?))).collect();
        }
        let was = self.lights_rev.replace(world.lights.mark());
        if was != self.lights_rev {
            // (the monolith has a light of its own in the air)
            let own = |b: &Block| BLOCKS.get(world.edit(*b).unwrap_or(AIR)).is_some_and(|d| d.name.starts_with("monolith"));
            let light = |b: Block| world.lights.get(&b).filter(|_| (b.body as usize) < world.bodies.len() && !own(&b)).map(|l| Vec3::from(*l));
            // (only those that changed: a city has thirty thousand)
            let some: Option<Vec<Block>> = was.and_then(|w| Some(world.lights.since(w)?.collect()));
            let all = some.is_none();
            let mut told: Vec<(Block, Option<Vec3>)> = match some {
                Some(v) => v.into_iter().map(|b| (b, light(b))).collect(),
                None => {
                    let gone: Vec<_> = self.lamps.keys().filter(|b| light(**b).is_none()).map(|b| (*b, None)).collect();
                    world.lights.keys().filter_map(|b| Some((*b, Some(light(*b)?)))).chain(gone).collect()
                }
            };
            for (b, l) in &told {
                match l {
                    Some(l) => {
                        if self.lamps.insert(*b, *l).is_none() && !self.looks.contains_key(&(*b, false)) {
                            self.ask.push((*b, false));
                        }
                    }
                    None => {
                        self.lamps.remove(b);
                        if !self.fires.contains_key(b) {
                            self.looks.remove(&(*b, false));
                        }
                    }
                }
            }
            told.retain(|l| !all || l.1.is_some());
            self.say(Say::Lamps(all, told));
        }
        let here: Vec<bool> = (0..world.bodies.len()).map(|b| world.loaded(b)).collect();
        if here != self.here {
            self.turned.append(&mut self.later);
            let new = |b: &Block| here.get(b.body as usize) == Some(&true) && self.here.get(b.body as usize) != Some(&true);
            let all = self.signs.keys().map(|b| (*b, true)).chain(self.lamps.keys().chain(self.fires.keys()).map(|b| (*b, false)));
            self.ask.extend(all.filter(|l| new(&l.0) && !self.looks.contains_key(l)));
            self.here = here;
        }
    }

    /// The models whose state changed asked for their light, then the next few lights looked at: new ones first, then round and round, within a frame's
    /// budget; those farther than 4 km not again.
    fn look_round(&mut self, world: &World, models: &crate::models::Models, cams: &[(DVec3, glam::DMat3)], now: Instant) {
        while let Some(b) = self.turned.pop() {
            if (b.body as usize) < world.bodies.len() && world.loaded(b.body as usize) {
                let l = models.glow(world, b).map(Vec3::from);
                if l != self.fires.get(&b).copied() {
                    match l {
                        Some(l) => _ = self.fires.insert(b, l),
                        None => _ = self.fires.remove(&b),
                    }
                    if l.is_some() && !self.looks.contains_key(&(b, false)) {
                        self.ask.push((b, false));
                    } else if l.is_none() && !self.lamps.contains_key(&b) {
                        self.looks.remove(&(b, false));
                    }
                    self.say(Say::Fire(b, l));
                }
            } else {
                // (kept until its body comes in: `read`)
                self.later.push(b);
            }
            if now.elapsed().as_secs_f64() > LOOK_NEW_S {
                break;
            }
        }
        let began = Instant::now();
        while let Some(l) = self.ask.pop() {
            if self.looks.contains_key(&l) || !self.known(l) {
                continue;
            }
            // (one of a body that is not here is asked for as that comes in: `read`)
            if (l.0.body as usize) < world.bodies.len() && world.loaded(l.0.body as usize) {
                self.look_at(world, l);
                self.ring.push(l);
            }
            if began.elapsed().as_secs_f64() > LOOK_NEW_S {
                return;
            }
        }
        for _ in 0..self.ring.len().min(256) {
            if began.elapsed().as_secs_f64() > LOOK_S {
                break;
            }
            if self.at >= self.ring.len() {
                self.at = 0;
            }
            let l = self.ring[self.at];
            if !self.looks.contains_key(&l) {
                self.ring.swap_remove(self.at);
                continue;
            }
            self.at += 1;
            let b = l.0;
            if world.loaded(b.body as usize) && cams.get(b.body as usize).is_some_and(|c| world.block_centre(b).distance(c.0) < 4000.0) {
                self.look_at(world, l);
            }
        }
    }

    fn known(&self, (b, sign): (Block, bool)) -> bool {
        if sign { self.signs.contains_key(&b) } else { self.lamps.contains_key(&b) || self.fires.contains_key(&b) }
    }

    fn look_at(&mut self, world: &World, l: (Block, bool)) {
        let look = Glints::look(world, &self.perches, l.0, l.1);
        if self.looks.insert(l, look) != Some(look) {
            self.say(Say::Look(l.0, l.1, look));
        }
    }

    fn eyes(world: &World, cams: &[(DVec3, glam::DMat3)]) -> Vec<Vec3> {
        world.bodies.iter().zip(cams).map(|(b, c)| (c.0 - b.centre).as_vec3()).collect()
    }

    /// Whether the camera moved enough on its way to be worth a new order: 2 m, or a hundredth of its height over a body with lights.
    fn moved(&self, world: &World, cams: &[(DVec3, glam::DMat3)]) -> bool {
        let at = Glints::eyes(world, cams);
        at.len() != self.sent_from.len() || at.iter().zip(&self.sent_from).zip(world.bodies.iter()).any(|((a, b), w)| (*a - *b).length() > (2.0f32).max((a.length() - w.radius as f32) * 0.01))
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
        assert_eq!((s.bulbs, s.points), (400, POINTS as u32 / 3));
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
        // a battery's on the post drawn for it, over its terminals and bars and not in between them
        for (n, y) in [("lead-acid battery", 25.0), ("nickel-iron battery", 27.0), ("electric flywheel", 32.4)] {
            let m = engine::models::Model::parse(n, &std::fs::read_to_string(data.join(format!("models/{n}.toml"))).unwrap(), &pal).unwrap();
            let p = perch(&m).unwrap();
            assert!((p.y - y / 32.0).abs() < 1e-3, "{n}: {p}");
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

    fn no_models() -> crate::models::Models {
        crate::models::Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()))
    }

    fn cell(body: u16, x: i32, y: i32) -> Block {
        Block { body, face: 0, pos: IVec3::new(300 + x, 300 + y, 700) }
    }

    /// The lights of a body that comes in later are looked at then (told of at the join, they come once).
    #[test]
    fn a_body_that_comes_in_later_gets_its_lights() {
        let (mut w, mut m, mut g) = (World::new(768, 256, 1), no_models(), Glints::default());
        let mut all = w.bodies.to_vec();
        let far = cell(all.len() as u16, 0, 0);
        w.set_block(cell(0, 0, 0), BLOCKS.id("stone"));
        g.told(vec![(cell(0, 0, 0), Some(Sign::Works)), (far, Some(Sign::Stuck))]);
        let cams = |w: &World| vec![(w.block_centre(cell(0, 0, 9)), glam::DMat3::IDENTITY); w.bodies.len()];
        g.step(&w, &mut m, &cams(&w));
        assert!(g.looks.contains_key(&(cell(0, 0, 0), true)) && !g.looks.contains_key(&(far, true)));
        all.push(all[0].clone());
        w.bodies = all.into();
        g.read_at = None;
        g.step(&w, &mut m, &cams(&w));
        assert!(g.looks.contains_key(&(far, true)));
    }

    /// A machine that glows and has a signal light shows both: its fire stays in its room, its signal does not.
    #[test]
    fn a_fire_and_a_signal_at_one_machine_are_two_lights() {
        let b = cell(0, 0, 0);
        let mut s = Sorter::default();
        let look = |open| Look { at: Vec3::ZERO, x: 0, z: 0, room: 7, open, size: 1.0, out: false, panes: [None; PANES] };
        for t in [Say::Sign(b, Some(Sign::Works)), Say::Fire(b, Some(Vec3::ONE)), Say::Look(b, true, look(true)), Say::Look(b, false, look(false))] {
            assert!(s.hear(t).is_none());
        }
        let mut v: Vec<_> = s.gathered().iter().map(|l| (l.is as u32, l.open)).collect();
        v.sort();
        assert_eq!(v, [(Is::Lamp as u32, false), (Is::Sign as u32, true)]);
        s.hear(Say::Fire(b, None));
        s.hear(Say::Lamps(true, vec![]));
        assert_eq!(s.gathered().len(), 1, "the fire went out");
    }

    /// Lamps placed, changed and dug while others stand: those told by what changed are the world's, here and on the sorting thread.
    #[test]
    fn the_lamps_told_by_their_changes_are_the_worlds() {
        let (mut w, mut g, mut there) = (World::new(768, 256, 1), Glints::default(), Sorter::default());
        let (tx, told) = std::sync::mpsc::channel();
        (g.tx, g.rx) = (Some(tx), Some(std::sync::mpsc::channel().1));
        let (lamp, blue) = (BLOCKS.id("lamp"), BLOCKS.id("blue lamp"));
        let same = |w: &World, g: &Glints, there: &Sorter| {
            let all: HashMap<Block, Vec3> = w.lights.iter().map(|(b, l)| (*b, Vec3::from(*l))).collect();
            assert!(g.lamps == all && there.lamps == all, "{} here, {} there of {}", g.lamps.len(), there.lamps.len(), all.len());
        };
        for round in 0..30 {
            for k in 0..(if round == 20 { 6000 } else { 50 }) {
                let j = round * 37 + k * 3;
                w.set_block(cell(0, j % 90, j / 90 % 80), [lamp, blue, AIR][(j % 3) as usize]);
            }
            g.read(&w, &[]);
            told.try_iter().for_each(|t| _ = there.hear(t));
            same(&w, &g, &there);
            if round == 10 {
                // (another world in its place)
                w = World::new(768, 256, 1);
                w.set_block(cell(0, 1, 1), lamp);
            }
        }
        assert!(g.lamps.len() > 50);
    }

    /// One lamp lit in a city of thirty thousand: what the frame thread takes to follow it and to find those near.
    #[test]
    #[ignore = "a time"]
    fn a_lamp_lit_among_thirty_thousand() {
        let (mut w, mut g) = (World::new(3072, 1024, 1), Glints::default());
        (g.tx, g.rx) = (Some(std::sync::mpsc::channel().0), Some(std::sync::mpsc::channel().1));
        let at = |k: i32| Block { body: 0, face: 0, pos: IVec3::new(1200 + k % 60 * 11, 1200 + k / 60 % 60 * 11, 1100 + k / 3600 * 4) };
        let light = [1.0, 0.9, 0.7];
        (0..30_000).for_each(|k| w.lights.set(at(k), light));
        g.read(&w, &[]);
        let cams = vec![w.block_centre(at(1830)); w.bodies.len()];
        let mut ms = [0.0f64; 4];
        for k in 0..20 {
            (0..200).for_each(|j| w.lights.set(at(30_000 + k * 200 + j), light));
            let mut lap = |i: usize, f: &mut dyn FnMut()| {
                let t = Instant::now();
                f();
                ms[i] += t.elapsed().as_secs_f64() * 1000.0 / 20.0;
            };
            lap(0, &mut || g.read(&w, &[]));
            // (as it was: all of them again)
            lap(1, &mut || {
                let all: HashMap<Block, Vec3> = w.lights.iter().map(|(b, l)| (*b, Vec3::from(*l))).collect();
                let ask: Vec<_> = all.keys().filter(|b| !g.looks.contains_key(&(**b, false))).map(|b| (*b, false)).collect();
                let say: Vec<_> = all.iter().map(|(b, l)| (*b, *l)).collect();
                std::hint::black_box((ask, say));
            });
            lap(2, &mut || _ = std::hint::black_box(w.lights_near(&cams, 48.0).count()));
            lap(3, &mut || _ = std::hint::black_box(w.lights.keys().filter(|b| (w.block_centre(**b) - cams[0]).length() < 48.0).count()));
        }
        println!("follow: {:.3} ms, all again {:.3}; near: {:.3} ms, a walk over all {:.3}", ms[0], ms[1], ms[2], ms[3]);
    }

    /// The frame's own part does not grow with the factory: it is a budget, whatever number of machines stand there.
    #[test]
    #[ignore = "a time"]
    fn a_frame_costs_the_same_with_ten_thousand() {
        let (w, mut m) = (World::new(768, 256, 1), no_models());
        for n in [100, 10_000, 40_000] {
            let mut g = Glints::default();
            g.told((0..n).map(|k| (cell(0, k % 200, k / 200), Some(Sign::Works))).collect());
            let mut ms: Vec<f64> = (0..3000)
                .map(|k| {
                    if k % 10 == 0 {
                        g.told((0..n / 100).map(|j| (cell(0, j % 200, j / 200), Some(if k % 20 == 0 { Sign::Waits } else { Sign::Works }))).collect());
                    }
                    if let Some(s) = g.rx.as_ref().and_then(|r| r.try_recv().ok()) {
                        (g.sorted, g.busy) = (s, false);
                    }
                    let at = w.block_centre(cell(0, k % 50, 0));
                    let t = Instant::now();
                    g.step(&w, &mut m, &[(at, glam::DMat3::IDENTITY)]);
                    t.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            let looked = g.looks.len();
            ms.sort_by(f64::total_cmp);
            println!("{n}: {:.3} ms in the middle, {:.3} at 99 of 100, {:.3} at most; {looked} looked at", ms[1500], ms[2970], ms[2999]);
        }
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
