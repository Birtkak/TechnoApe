//! The overlays a player chose to see over the world ([draft], `engine::overlay`, docs/design/overlays.md): the page to choose them on (F7), the marks
//! drawn on the cables, shafts, pipes, belts and machines, seen through walls but fainter there, and the pane at the left that says what is shown, what
//! the colours mean and how to turn it off. They stay on until switched off.
//! Each cell's boxes keep a place of their own in one buffer and only a cell that changed is made again, for a millisecond a frame at most (`A_FRAME`): a big factory
//! costs the frame thread nothing while it runs on.
use crate::app::App;
use crate::hud::{self, GhostVert, Paint};
use crate::menu::Menu;
use crate::settings::Act;
use engine::blocks::BLOCKS;
use engine::factory::Sign;
use engine::net::ToServer;
use engine::overlay::{Layer, Line, Mark, Told, Tone, FULL, LAYERS, MOST, REACH};
use engine::power::{self, MACHINES};
use engine::world::{Block, FxMap, World};
use glam::{DVec3, IVec3, Vec3};
use std::collections::{HashMap, VecDeque};
use std::time::Instant;

/// Vertices of a box, the unit the buffer is given out in; the most of them.
const BOX: usize = 36;
const BOXES: usize = 24_000;
/// How long a frame makes changed cells anew, s: what is left waits for the next.
const A_FRAME: f64 = 0.001;
/// How often the machines' lights and the pole lines are looked over, s: no message says that the player walked up to one.
const SWEEP_S: f32 = 1.0;

/// What has boxes of its own: a thing in a cell, or the line between two poles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Thing {
    Cell(Layer, Block),
    Span(Block, Block),
}

#[derive(Default)]
pub(crate) struct Overlays {
    /// The overlays that are on (`Layer::bit`).
    on: u8,
    marks: FxMap<(Layer, Block), Mark>,
    /// The poles' lines near, by the worse of their two ends.
    spans: FxMap<(Block, Block), Mark>,
    line: Option<Line>,
    /// What is drawn: the solid runs, fills and arrows, then the see-through shells round machines, which hide nothing.
    solid: Pool,
    shells: Pool,
    /// What is still to be made anew.
    todo: VecDeque<Thing>,
    queued: FxMap<Thing, ()>,
    swept: Option<Instant>,
}

/// Boxes that keep their places in a buffer, `BOX` vertices each, so that only what changed is written.
#[derive(Default)]
struct Pool {
    places: FxMap<Thing, Vec<u32>>,
    free: Vec<u32>,
    verts: Vec<GhostVert>,
    /// The places written since the buffer was.
    dirty: Vec<u32>,
}

impl Pool {
    /// Thing `t` is drawn as `v`, whole boxes, from now on; none: no more.
    fn set(&mut self, t: Thing, v: &[GhostVert]) {
        let mut places = self.places.remove(&t).unwrap_or_default();
        // (places it needs no more: empty, and another's)
        for p in places.drain((v.len() / BOX).min(places.len())..) {
            self.verts[p as usize * BOX..][..BOX].fill(hud::NO_VERT);
            self.dirty.push(p);
            self.free.push(p);
        }
        // (room for all at once: a list this long moved as it grows is a frame of 12 ms)
        self.verts.reserve_exact(BOXES * BOX - self.verts.len());
        for (k, part) in v.chunks_exact(BOX).enumerate() {
            if k == places.len() {
                let new = self.free.pop().or_else(|| {
                    let p = self.verts.len() / BOX;
                    (p < BOXES).then(|| self.verts.resize(self.verts.len() + BOX, hud::NO_VERT))?;
                    Some(p as u32)
                });
                let Some(p) = new else { break };
                places.push(p);
            }
            self.verts[places[k] as usize * BOX..][..BOX].copy_from_slice(part);
            self.dirty.push(places[k]);
        }
        if !places.is_empty() {
            self.places.insert(t, places);
        }
    }

    /// Writes what changed to `at` on the card.
    fn write(&mut self, gpu: &crate::gpu::Gpu, at: &std::cell::RefCell<wgpu::Buffer>) {
        if self.dirty.is_empty() {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(&self.verts);
        if bytes.len() as u64 > at.borrow().size() {
            // (at its largest at once, for the same reason)
            let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
            let size = (BOXES * BOX * size_of::<GhostVert>()) as u64;
            *at.borrow_mut() = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("marks"), size, usage, mapped_at_creation: false });
            gpu.queue.write_buffer(&at.borrow(), 0, bytes);
        } else {
            let buf = at.borrow();
            let one = BOX * size_of::<GhostVert>();
            // (neighbours in one go)
            self.dirty.sort_unstable();
            self.dirty.dedup();
            for run in self.dirty.chunk_by(|a, b| a + 1 == *b) {
                let (a, z) = (run[0] as usize * one, (run[run.len() - 1] as usize + 1) * one);
                gpu.queue.write_buffer(&buf, a as u64, &bytes[a..z]);
            }
        }
        self.dirty.clear();
    }

    fn count(&self) -> u32 {
        if self.places.is_empty() { 0 } else { self.verts.len() as u32 }
    }
}

/// An overlay's name, what it shows (the page's line under the title), and its colour on the page.
fn named(l: Layer) -> (&'static str, &'static str, [f32; 4]) {
    match l {
        Layer::Power => ("Power", "Which machines have power, what makes it, and cables near their limit.", rgba(Tone::Care)),
        Layer::Shafts => ("Turning shafts", "What turns, what drives it, and machines turned too slowly.", rgba(Tone::Good)),
        Layer::Pipes => ("Pipes", "What is in each pipe and tank, and pipes about to burst.", rgba(Tone::Holds(engine::fluids::WATER))),
        Layer::Belts => ("Belts", "Which way belts run, where they stand full and where they have no power.", rgba(Tone::Gives)),
        Layer::Machines => ("Machines", "Which machines work, which wait and which are stuck.", rgba(Tone::Bad)),
        Layer::Gases => ("Gases", "The gases in the air round you, and how much of each.", [0.55, 0.9, 0.6, 1.0]),
        Layer::Heat => ("Heat", "Air that fires and machines warmed: warm, hot or dangerous.", [1.0, 0.5, 0.2, 1.0]),
    }
}

/// What a tone's colour is.
fn rgb(t: Tone) -> [u8; 3] {
    match t {
        Tone::Idle => [150, 160, 172],
        Tone::Good => [60, 225, 105],
        Tone::Care => [255, 180, 40],
        Tone::Bad => [255, 55, 45],
        Tone::Gives => [90, 225, 255],
        Tone::Stores => [90, 125, 255],
        Tone::Steam => [235, 240, 250],
        // (a liquid's own colour, light enough to be told from the dark of a cellar)
        Tone::Holds(k) => {
            let c = engine::fluids::FLUIDS.now().get(k).colour;
            let up = 0.85 / c.iter().copied().fold(0.05, f32::max);
            c.map(|v| ((v * up.max(1.0)).min(1.0) * 255.0) as u8)
        }
    }
}

fn rgba(t: Tone) -> [f32; 4] {
    let c = rgb(t).map(|v| v as f32 / 255.0);
    [c[0], c[1], c[2], 1.0]
}

/// The words for an overlay's colours, as many as fit two lines of the pane.
fn legend(l: Layer) -> &'static [(Tone, &'static str)] {
    match l {
        Layer::Power => &[(Tone::Good, "Has power"), (Tone::Care, "Short, near limit"), (Tone::Bad, "None, overload"), (Tone::Gives, "Makes it"), (Tone::Stores, "Battery"), (Tone::Idle, "Idle")],
        Layer::Shafts => &[(Tone::Good, "Turns"), (Tone::Care, "Too slow"), (Tone::Gives, "Drives"), (Tone::Idle, "Stands")],
        Layer::Pipes => &[(Tone::Steam, "Steam"), (Tone::Bad, "Will burst"), (Tone::Idle, "Empty")],
        Layer::Belts => &[(Tone::Good, "Moves"), (Tone::Care, "Stands full"), (Tone::Bad, "No power"), (Tone::Idle, "Empty")],
        Layer::Machines => &[(Tone::Good, "Works"), (Tone::Care, "Waits"), (Tone::Bad, "Stuck")],
        Layer::Gases => &[],
        Layer::Heat => &[(Tone::Good, "Warm"), (Tone::Care, "Hot"), (Tone::Bad, "Dangerous")],
    }
}

/// How air at `t` C is shown on the heat overlay: pleasant, hot (35 C), or so hot that one does not last in it (60 C); None when it is cold still.
fn heat(t: f32) -> Option<Tone> {
    (t >= 10.0).then_some(if t >= 60.0 { Tone::Bad } else if t >= 35.0 { Tone::Care } else { Tone::Good })
}

/// The heat overlay's clouds: the air the server told is warmer than it would be, by how hot it is.
pub(crate) fn heat_clouds(world: &World, at: Block) -> Vec<GhostVert> {
    let shown = world.warm_air.iter().filter_map(|(b, t)| heat(*t).map(|h| (*b, h))).take(engine::gas::SENT_MAX);
    let cloud = shown.map(|(b, h)| {
        let [r, g, bl] = rgb(h);
        (b, (match h { Tone::Good => 0, Tone::Care => 1, _ => 2 }, [r, g, bl, if h == Tone::Good { 40 } else { 75 }], false))
    });
    hud::clouds(world, &cloud.collect(), at)
}

/// The mark of a machine by its light.
fn sign(s: Sign) -> Mark {
    Mark { tone: match s { Sign::Works => Tone::Good, Sign::Waits => Tone::Care, Sign::Stuck => Tone::Bad }, level: FULL }
}

/// Whether a thing of overlay `l` in a cell is drawn as a run that joins the cells beside it (a cable, a shaft, a pipe), and whether block `m` there is one;
/// anything else is a box round it.
fn runs(l: Layer, m: u16) -> bool {
    match l {
        Layer::Power => matches!(MACHINES.of(m).map(|r| r.kind), Some(power::Kind::Wire { .. })) || engine::belt::runs(m).is_some(),
        Layer::Shafts => engine::shaft::SHAFTS.of(m).is_some_and(|p| !p.load() && !matches!(p.kind, engine::shaft::Kind::Wheel { .. } | engine::shaft::Kind::Engine { .. })),
        Layer::Pipes => engine::pipes::is_cell(m) && !tank(m),
        _ => false,
    }
}

fn tank(m: u16) -> bool {
    engine::pipes::is_cell(m) && BLOCKS.get(m).is_some_and(|d| d.name.ends_with("tank"))
}

/// Whether the blocks `a` and `b`, `b` a step `d` from `a`, hang together on overlay `l`.
fn joined(l: Layer, a: u16, b: u16, d: IVec3) -> bool {
    match l {
        Layer::Power => matches!((MACHINES.of(a), MACHINES.of(b)), (Some(a), Some(b)) if power::joins(a.kind, b.kind)),
        Layer::Shafts => engine::shaft::linked(a, b, d),
        Layer::Pipes => true,
        _ => false,
    }
}

/// A cell's own corners, by which a box in it is bent with the ground; a box past them too.
struct Bent {
    body: u32,
    at: [Vec3; 4],
}

impl Bent {
    fn new(world: &World, b: Block) -> Bent {
        let p = hud::grid_point(world, b.body, b.face);
        // (a cell is so near square that three of its edges do: under a millimetre off)
        let [o, x, y, z] = [IVec3::ZERO, IVec3::X, IVec3::Y, IVec3::Z].map(|d| Vec3::from(p(b.pos + d)));
        Bent { body: crate::gpu::gpu_body(b.body) as u32, at: [o, x - o, y - o, z - o] }
    }

    fn vert(&self, p: Vec3, colour: [u8; 4]) -> GhostVert {
        let [o, x, y, z] = self.at;
        GhostVert { pos: (o + x * p.x + y * p.y + z * p.z).to_array(), body: self.body, colour }
    }

    /// The box from `lo` to `hi` (0 to 1 the cell), its sides shaded so it reads as a shape.
    fn cuboid(&self, lo: Vec3, hi: Vec3, colour: [u8; 4], out: &mut Vec<GhostVert>) {
        sides(|k| self.vert(Vec3::select(glam::BVec3::new(k & 1 == 1, k & 2 == 2, k & 4 == 4), hi, lo), [0; 4]), colour, out);
    }
}

/// The six faces of a box whose corner `k` (a bit an axis) is `corner(k)`.
fn sides(corner: impl Fn(usize) -> GhostVert, colour: [u8; 4], out: &mut Vec<GhostVert>) {
    let c: [GhostVert; 8] = std::array::from_fn(corner);
    for ax in 0..3 {
        let (u, v) = (1 << ((ax + 1) % 3), 1 << ((ax + 2) % 3));
        for side in 0..2 {
            let lit = [[0.86, 0.86], [0.74, 0.74], [0.6, 1.0]][ax][side];
            let o = side << ax;
            let [r, g, b, a] = colour;
            let shade = [r, g, b].map(|c| (c as f32 * lit) as u8);
            let q = [o, o | u, o | u | v, o | v].map(|k| GhostVert { colour: [shade[0], shade[1], shade[2], a], ..c[k] });
            out.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
        }
    }
}

/// How solid a run is, and a machine's shell. 255 (overlay.wgsl `mark_fs`) is one that needs someone: it beats.
const RUN: u8 = 225;
const SHELL: u8 = 85;
const INSIDE: u8 = 170;
const BEATS: u8 = 255;

/// The boxes of overlay `l`'s mark in cell `b`: vertices, whole `BOX`es of them, the solid ones and its shell.
fn shape(world: &World, l: Layer, b: Block, mark: Mark, marks: &FxMap<(Layer, Block), Mark>) -> [Vec<GhostVert>; 2] {
    let m = world.block(b);
    let bent = Bent::new(world, b);
    let [r, g, bl] = rgb(mark.tone);
    let coat = |a: u8| [r, g, bl, if mark.tone == Tone::Bad { BEATS } else { a }];
    let full = mark.level as f32 / FULL as f32;
    let (mut out, mut shell) = (Vec::new(), Vec::new());
    if l == Layer::Belts {
        // an arrow the way it runs, over what lies on it (a belt fills its cell to the top)
        let Some(d) = engine::belt::runs(m) else { return [out, shell] };
        let (d, side) = (d.as_vec3(), IVec3::new(-d.y, d.x, 0).as_vec3());
        let mid = Vec3::new(0.5, 0.5, 1.28);
        let p = |along: f32, across: f32| bent.vert(mid + d * along + side * across, coat(RUN));
        let wing = |s: f32| [p(0.36, 0.0), p(-0.06, 0.34 * s), p(-0.3, 0.34 * s), p(0.36, 0.0), p(-0.3, 0.34 * s), p(0.1, 0.0)];
        out.extend(wing(1.0));
        out.extend(wing(-1.0));
        // (from low down an arrow is a line: the belt is tinted too)
        bent.cuboid(Vec3::splat(-0.02), Vec3::splat(1.02), coat(SHELL), &mut shell);
    } else if runs(l, m) {
        // (a cable is as thick as its load, so the run that carries most stands out)
        let w = match l {
            Layer::Power => 0.07 + 0.09 * full,
            Layer::Shafts => 0.1,
            _ => 0.17,
        };
        let coat = coat(if mark.tone == Tone::Idle { SHELL } else { RUN });
        let to = |d: IVec3| {
            let n = Block { pos: b.pos + d, ..b };
            marks.contains_key(&(l, n)) && joined(l, m, world.block(n), d)
        };
        for ax in 0..3 {
            let mut d = IVec3::ZERO;
            d[ax] = 1;
            let (lo, hi) = (to(-d), to(d));
            if lo || hi {
                let (mut a, mut z) = (Vec3::splat(0.5 - w), Vec3::splat(0.5 + w));
                a[ax] = if lo { 0.0 } else { 0.5 - w };
                z[ax] = if hi { 1.0 } else { 0.5 + w };
                bent.cuboid(a, z, coat, &mut out);
            }
        }
        if out.is_empty() {
            bent.cuboid(Vec3::splat(0.5 - w), Vec3::splat(0.5 + w), coat, &mut out);
        }
    } else {
        // (each overlay's shell a little wider than the one before: two on one machine both show)
        let grow = 0.02 + 0.02 * l as u8 as f32;
        let (mut lo, mut hi) = (Vec3::ZERO, Vec3::ONE);
        for c in engine::multiblocks::cells_of(world, b) {
            let c = (c.pos - b.pos).as_vec3();
            (lo, hi) = (lo.min(c), hi.max(c + 1.0));
        }
        // a store and a tank: how full, inside its shell
        if matches!(mark.tone, Tone::Stores | Tone::Holds(_)) && full > 0.0 {
            let top = Vec3::new(hi.x - 0.08, hi.y - 0.08, lo.z + (hi.z - lo.z) * full);
            bent.cuboid(lo + Vec3::new(0.08, 0.08, 0.0), top, [r, g, bl, INSIDE], &mut out);
        }
        bent.cuboid(lo - grow, hi + grow, coat(SHELL), &mut shell);
    }
    out.resize(out.len().next_multiple_of(BOX), hud::NO_VERT);
    [out, shell]
}

/// A pole line's boxes: thicker than the line, along its sag.
fn wire(world: &World, a: Block, b: Block, mark: Mark) -> Vec<GhostVert> {
    let centre = world.bodies[a.body as usize].centre;
    let [r, g, bl] = rgb(mark.tone);
    let colour = [r, g, bl, match mark.tone { Tone::Bad => BEATS, Tone::Idle => SHELL, _ => RUN }];
    let w = 0.06 + 0.08 * mark.level as f64 / FULL as f64;
    let body = crate::gpu::gpu_body(a.body) as u32;
    let mut out = Vec::new();
    for s in engine::lines::curve(world, a, b).windows(2) {
        let z = (s[1] - s[0]).normalize_or(DVec3::Z);
        let x = z.any_orthonormal_vector();
        let y = z.cross(x);
        let corner = |k: usize| {
            let side = |bit: usize| if k & bit != 0 { w } else { -w };
            let p = s[k >> 2] + x * side(1) + y * side(2);
            GhostVert { pos: (p - centre).as_vec3().to_array(), body, colour }
        };
        sides(corner, colour, &mut out);
    }
    out
}

/// The worse of a line's two ends; a line is as loaded as the more loaded.
fn worse(a: Mark, b: Mark) -> Mark {
    let rank = |t: Tone| match t { Tone::Bad => 3, Tone::Care => 2, Tone::Good => 1, _ => 0 };
    Mark { tone: if rank(a.tone) >= rank(b.tone) { a.tone } else { b.tone }, level: a.level.max(b.level) }
}

impl Overlays {
    pub(crate) fn shows(&self, l: Layer) -> bool {
        self.on & l.bit() != 0
    }

    pub(crate) fn any(&self) -> bool {
        self.on != 0
    }

    /// Switches overlay `l`; what the server is to be asked for from now on.
    pub(crate) fn switch(&mut self, l: Layer) -> u8 {
        self.on ^= l.bit();
        if !self.shows(l) {
            self.forget(|k| k == l);
        }
        self.swept = None;
        self.on
    }

    pub(crate) fn clear(&mut self) {
        self.on = 0;
        self.forget(|_| true);
    }

    fn forget(&mut self, off: impl Fn(Layer) -> bool) {
        let gone: Vec<(Layer, Block)> = self.marks.keys().filter(|k| off(k.0)).copied().collect();
        gone.into_iter().for_each(|k| self.mark(k, None));
        if off(Layer::Power) {
            self.line = None;
            self.lines(FxMap::default());
        }
    }

    fn ask(&mut self, t: Thing) {
        if self.queued.insert(t, ()).is_none() {
            self.todo.push_back(t);
        }
    }

    /// Cell `k` shows `m` from now on; the runs beside one that came or went join it or let it go.
    fn mark(&mut self, k: (Layer, Block), m: Option<Mark>) {
        let was = match m {
            Some(m) => self.marks.insert(k, m),
            None => self.marks.remove(&k),
        };
        if was == m {
            return;
        }
        self.ask(Thing::Cell(k.0, k.1));
        if was.is_some() != m.is_some() {
            for d in engine::pipes::FACES {
                let n = Block { pos: k.1.pos + d, ..k.1 };
                if self.marks.contains_key(&(k.0, n)) {
                    self.ask(Thing::Cell(k.0, n));
                }
            }
        }
    }

    /// What the server told: of an overlay switched off since, nothing is kept.
    pub(crate) fn told(&mut self, t: Told) {
        for (l, b, m) in t.marks {
            if self.shows(l) || m.is_none() {
                self.mark((l, b), m);
            }
        }
        self.line = t.line.filter(|_| self.shows(Layer::Power));
    }

    fn lines(&mut self, now: FxMap<(Block, Block), Mark>) {
        let was = std::mem::replace(&mut self.spans, now);
        let changed: Vec<_> = was.keys().filter(|k| !self.spans.contains_key(k)).chain(self.spans.iter().filter(|(k, m)| was.get(k) != Some(m)).map(|s| s.0)).copied().collect();
        changed.into_iter().for_each(|(a, b)| self.ask(Thing::Span(a, b)));
    }

    /// Looks over the machines' lights and the pole lines once a second, from `pos`.
    fn sweep(&mut self, world: &World, signs: &HashMap<Block, Sign>, pos: DVec3) {
        if !(self.shows(Layer::Machines) || self.shows(Layer::Power)) || self.swept.is_some_and(|t| t.elapsed().as_secs_f32() < SWEEP_S) {
            return;
        }
        self.swept = Some(Instant::now());
        if self.shows(Layer::Machines) {
            let at = world.block_at(pos);
            // (by the grid first: the lights of every world are among them)
            let near = |b: &Block| b.body == at.body && (b.face != at.face || (b.pos - at.pos).abs().max_element() <= 2 * REACH as i32) && world.block_centre(*b).distance(pos) <= REACH;
            let now: FxMap<Block, Mark> = signs.iter().filter(|(b, _)| near(b)).take(MOST).map(|(b, s)| (*b, sign(*s))).collect();
            let gone: Vec<Block> = self.marks.keys().filter(|k| k.0 == Layer::Machines && !now.contains_key(&k.1)).map(|k| k.1).collect();
            gone.into_iter().for_each(|b| self.mark((Layer::Machines, b), None));
            now.into_iter().for_each(|(b, m)| self.mark((Layer::Machines, b), Some(m)));
        }
        if self.shows(Layer::Power) {
            let end = |b: Block| self.marks.get(&(Layer::Power, b)).copied();
            let now = world.lines.spans().filter_map(|(a, b)| {
                let m = match (end(a), end(b)) {
                    (Some(a), Some(b)) => worse(a, b),
                    (a, b) => a.or(b)?,
                };
                Some(((a, b), m))
            });
            let now = now.collect();
            self.lines(now);
        }
    }

    /// Makes some of what changed anew.
    fn make(&mut self, world: &World) {
        let began = Instant::now();
        while began.elapsed().as_secs_f64() < A_FRAME {
            let Some(t) = self.todo.pop_front() else { return };
            self.queued.remove(&t);
            let v = match t {
                Thing::Cell(l, b) => self.marks.get(&(l, b)).map(|m| shape(world, l, b, *m, &self.marks)),
                Thing::Span(a, b) => self.spans.get(&(a, b)).map(|m| [wire(world, a, b, *m), Vec::new()]),
            }
            .unwrap_or_default();
            self.solid.set(t, &v[0]);
            self.shells.set(t, &v[1]);
        }
    }

    /// The block at `b` changed: what is drawn there and beside it is made again, though it may do as well as before (a belt turned, a cable whose mark
    /// came before the cable).
    pub(crate) fn edited(&mut self, b: Block) {
        if self.marks.is_empty() {
            return;
        }
        for l in LAYERS {
            for d in engine::pipes::FACES.into_iter().chain([IVec3::ZERO]) {
                let n = Block { pos: b.pos + d, ..b };
                if self.marks.contains_key(&(l, n)) {
                    self.ask(Thing::Cell(l, n));
                }
            }
        }
    }

    /// A frame's step, seen from `pos`: what changed is made, and written to the card.
    pub(crate) fn step(&mut self, world: &World, signs: &HashMap<Block, Sign>, pos: DVec3, gpu: &crate::gpu::Gpu) {
        self.sweep(world, signs, pos);
        self.make(world);
        self.solid.write(gpu, &gpu.mark_bufs[0]);
        self.shells.write(gpu, &gpu.mark_bufs[1]);
    }

    /// The vertices to draw, of the solid marks and of the shells; none while nothing is on.
    pub(crate) fn count(&self) -> [u32; 2] {
        [self.solid.count(), self.shells.count()]
    }
}

/// `n` watts as the pane says them.
fn watts(n: f32) -> String {
    match n {
        n if n >= 9.95e8 => format!("{:.1} GW", n / 1e9),
        n if n >= 9.95e5 => format!("{:.1} MW", n / 1e6),
        n if n >= 995.0 => format!("{:.1} kW", n / 1e3),
        n => format!("{n:.0} W"),
    }
}

/// The network looked at, in words: two short lines.
fn network(l: &Line) -> [String; 2] {
    let made = if l.made > 0.0 { format!("Makes {}, uses {}", watts(l.made), watts(l.used)) } else { format!("Makes nothing, uses {}", watts(l.used)) };
    let left = match (l.stored, l.short) {
        (Some(s), false) => format!("Batteries {:.0} %", s * 100.0),
        (Some(s), true) => format!("Power is short. {:.0} % stored", s * 100.0),
        (None, false) => "No batteries".into(),
        (None, true) => "Power is short. No batteries".into(),
    };
    [made, left]
}

const ROW: f32 = 22.0;
pub(crate) const WIDE: f32 = 376.0;
/// Under the minimap, and over the cards at the lower left.
const TOP: f32 = 200.0;
const FOOT: f32 = 140.0;

/// A line of the pane.
enum Said {
    Head(String),
    /// Swatches with their words, each at its place along the line.
    Colours(Vec<(f32, [f32; 4], String)>),
    Words(String),
    /// A gas's swatch, name and how much of it.
    Read([f32; 4], String, String),
}

/// `parts` in lines no wider than the pane.
fn flow(parts: Vec<([f32; 4], String)>) -> Vec<Said> {
    let (mut out, mut line, mut x) = (Vec::new(), Vec::new(), 10.0);
    for (c, words) in parts {
        let w = 20.0 + hud::text_width(&words);
        if x + w > WIDE - 8.0 && !line.is_empty() {
            out.push(Said::Colours(std::mem::take(&mut line)));
            x = 10.0;
        }
        line.push((x, c, words));
        x += w + 12.0;
    }
    if !line.is_empty() {
        out.push(Said::Colours(line));
    }
    out
}

impl App {
    /// The key that opens the page, as the player set it.
    fn overlay_key(&self) -> String {
        self.settings.binds[Act::Overlays as usize].iter().flatten().next().map_or("the menu".into(), |b| b.label())
    }

    /// The page's rows, each with its tone and its overlay's colour.
    pub(crate) fn overlay_rows(&self) -> Vec<(String, u8, hud::Pic)> {
        let all = LAYERS.iter().map(|&l| {
            let (name, _, c) = named(l);
            let on = self.overlays.shows(l);
            (format!("{name}: {:pic$}{}", "", if on { "shown" } else { "off" }, pic = hud::PIC), if on { 7 } else { 4 }, Some((name.len() + 2, hud::SWATCH, [c[0], c[1], c[2], if on { 1.0 } else { 0.25 }])))
        });
        all.chain([("Turn all off".into(), 0, None), ("Back".into(), 0, None)]).collect()
    }

    /// The line under the page's title: what the row pointed at shows.
    pub(crate) fn overlay_hint(&self) -> String {
        let row = self.lit.0.map(|k| k + self.scroll).and_then(|k| LAYERS.get(k));
        row.map_or("What you switch on stays in view while you walk and build.".into(), |l| named(*l).1.into())
    }

    pub(crate) fn overlay_press(&mut self, k: usize) {
        match LAYERS.get(k) {
            Some(l) => self.overlay_switch(*l),
            None if k == LAYERS.len() => {
                self.overlays.clear();
                self.gas_dirty = true;
                self.link.send(ToServer::Overlays(0));
            }
            None => self.set_menu(None),
        }
    }

    pub(crate) fn overlay_switch(&mut self, l: Layer) {
        let on = self.overlays.switch(l);
        self.gas_dirty = true;
        self.link.send(ToServer::Overlays(on));
    }

    /// The scripted input `overlay:<name>` ("power", "gases", "off").
    pub(crate) fn overlay_act(&mut self, what: &str) {
        match LAYERS.iter().find(|l| named(**l).0.to_lowercase().starts_with(what)) {
            Some(l) => self.overlay_switch(*l),
            None => self.overlay_press(LAYERS.len()),
        }
    }

    /// The pane at the left while an overlay is on, on a screen `h` high whose cards stand `cards` up from its foot, under what the keys
    /// switched on and the ship's checklist, which end at `list`: which, what its colours mean, and
    /// how to change it or turn it off.
    pub(crate) fn overlay_pane(&self, p: &mut Paint, h: f32, list: f32, cards: f32) {
        let o = &self.overlays;
        if !o.any() || self.menu.is_some() || self.f3 || self.typing.is_some() {
            return;
        }
        let top = TOP.max(list + 8.0);
        let mut said: Vec<Vec<Said>> = Vec::new();
        for l in LAYERS.into_iter().filter(|l| o.shows(*l)) {
            let mut part = vec![Said::Head(named(l).0.to_string())];
            let mut keys: Vec<([f32; 4], String)> = legend(l).iter().map(|(t, w)| (rgba(*t), w.to_string())).collect();
            match l {
                Layer::Pipes => {
                    // (the liquids that are there)
                    let mut held: Vec<u8> = o.marks.iter().filter_map(|(k, m)| if let (Layer::Pipes, Tone::Holds(f)) = (k.0, m.tone) { Some(f) } else { None }).collect();
                    held.sort_unstable();
                    held.dedup();
                    keys.splice(0..0, held.into_iter().take(4).map(|f| (rgba(Tone::Holds(f)), engine::fluids::FLUIDS.now().get(f).name.clone())));
                }
                Layer::Gases => {
                    // the open cell before the block aimed at; with none in reach the eye's own
                    let eye = || self.world.block_at(self.me.pos + engine::phys::up(&self.world, self.me.pos) * self.eye_h());
                    let (at, word) = self.aim.map_or_else(|| (eye(), "Gases, here"), |(_, before)| (before, "Gases, where you look"));
                    part[0] = Said::Head(word.into());
                    let read = hud::gas_here(&self.world, &self.gas_cells, at);
                    part.extend(hud::gas_rows(&read).into_iter().map(|(c, n, v)| Said::Read(c, n.into(), v)));
                }
                _ => {}
            }
            part.extend(flow(keys));
            if let (Layer::Power, Some(line)) = (l, &o.line) {
                part.extend(network(line).map(Said::Words));
            }
            said.push(part);
        }
        let foot = format!("{}: change or turn off", self.overlay_key());
        // (too many for the room over the cards: the names of all still, the colours of the first)
        let room = ((h - top - FOOT.max(cards + 8.0) - 12.0) / ROW).max(5.0) as usize - 1;
        for k in (1..said.len()).rev() {
            if said.iter().map(Vec::len).sum::<usize>() > room {
                said[k].truncate(1);
            }
        }
        let stand = |said: &[Vec<Said>]| {
            let rows = said.iter().map(Vec::len).sum::<usize>() + 1;
            (rows, 12.0, top.min((h - rows as f32 * ROW - 12.0).max(0.0)))
        };
        // (on a narrow screen it reached a diver's gauge and the ball of who flies by hand: the names alone there)
        let (rows, x, y) = stand(&said);
        let edges = [x, y, x + WIDE, y + rows as f32 * ROW + 12.0];
        let gauge = self.dives().then(|| crate::rovers::gauge(p.w, h));
        let ball = self.steers().then(|| crate::ball::edges(p.w, h));
        if gauge.into_iter().chain(ball).any(|b| crate::modes::on(edges, b)) {
            said.iter_mut().for_each(|part| part.truncate(1));
        }
        let (rows, x, y) = stand(&said);
        hud::glass(p, x, y, WIDE, rows as f32 * ROW + 12.0);
        let ink = [0.85, 0.9, 0.95, 1.0];
        for (k, s) in said.iter().flatten().enumerate() {
            let ry = y + 8.0 + k as f32 * ROW;
            let mut swatch = |x: f32, c: [f32; 4]| p.rect(x, ry - 1.0, 14.0, 14.0, c, 0);
            match s {
                Said::Head(t) => p.text(x + 10.0, ry, t, hud::CYAN),
                Said::Words(t) => p.text(x + 10.0, ry, t, [1.0; 4]),
                Said::Colours(v) => {
                    v.iter().for_each(|(dx, c, _)| swatch(x + dx, *c));
                    v.iter().for_each(|(dx, _, w)| p.text(x + dx + 20.0, ry, w, ink));
                }
                Said::Read(c, name, value) => {
                    if c[3] > 0.0 {
                        swatch(x + 10.0, *c);
                    }
                    p.text(x + 30.0, ry, name, ink);
                    p.text(x + 270f32.min(WIDE - 10.0 - hud::text_width(value)), ry, value, [1.0; 4]);
                }
            }
        }
        p.text(x + 10.0, y + 8.0 + (rows - 1) as f32 * ROW, &foot, [0.6, 0.65, 0.7, 1.0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world and a cell in the air over its spawn.
    fn air() -> (World, Block) {
        let w = World::new(256, 32, 1);
        let b = &w.bodies[0];
        let (f, i, j) = b.locate(b.spawn);
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let at = Block { body: 0, face: f, pos: IVec3::new(i, j, b.first_air(b.col_height(f, i, j)) + 4) };
        (w, at)
    }
    fn step(b: Block, x: i32) -> Block {
        Block { pos: b.pos + IVec3::X * x, ..b }
    }
    fn good(l: Layer, b: Block) -> (Layer, Block, Option<Mark>) {
        (l, b, Some(Mark::new(Tone::Good, 0.5)))
    }
    fn make(o: &mut Overlays, w: &World) {
        while !o.todo.is_empty() {
            o.make(w);
        }
    }
    fn drawn(o: &Overlays) -> usize {
        [&o.solid, &o.shells].iter().flat_map(|p| p.verts.chunks_exact(BOX)).filter(|c| c.iter().any(|v| v.colour != [0; 4])).count()
    }

    /// A row of cable is one box a cell, joined into one line; a cell that goes takes its box along and its place is used again; an overlay switched off
    /// leaves nothing, and a late word about it brings nothing back.
    #[test]
    fn a_row_of_cable_is_drawn_and_forgotten() {
        let (mut w, at) = air();
        for x in 0..3 {
            w.set_block(step(at, x), BLOCKS.id("copper cable"));
        }
        let mut o = Overlays::default();
        o.switch(Layer::Power);
        let row = || (0..3).map(|x| good(Layer::Power, step(at, x))).collect::<Vec<_>>();
        o.told(Told { marks: row(), line: None });
        make(&mut o, &w);
        assert_eq!(drawn(&o), 3);
        // the middle one reaches both ends of its cell
        let long = |o: &Overlays, x: i32| {
            let c = &o.solid.verts[o.solid.places[&Thing::Cell(Layer::Power, step(at, x))][0] as usize * BOX..][..BOX];
            c.iter().map(|v| Vec3::from(v.pos).distance(Vec3::from(c[0].pos))).fold(0.0, f32::max)
        };
        assert!(long(&o, 1) > 0.85 && long(&o, 0) < 0.85, "{} {}", long(&o, 1), long(&o, 0));
        let size = o.solid.verts.len();
        o.told(Told { marks: vec![(Layer::Power, step(at, 1), None)], line: None });
        make(&mut o, &w);
        assert_eq!(drawn(&o), 2);
        assert!(long(&o, 0) < 0.45, "the end let go of it: {}", long(&o, 0));
        o.told(Told { marks: vec![good(Layer::Power, step(at, 1))], line: None });
        make(&mut o, &w);
        assert_eq!((drawn(&o), o.solid.verts.len()), (3, size), "its place used again");
        o.switch(Layer::Power);
        o.told(Told { marks: row(), line: Some(Line { made: 1.0, used: 1.0, stored: None, short: false }) });
        make(&mut o, &w);
        assert_eq!((drawn(&o), o.count(), o.line), (0, [0; 2], None));
    }

    /// Two overlays show the same machine apart; one switched off leaves the other's.
    #[test]
    fn overlays_are_switched_apart() {
        let (mut w, at) = air();
        w.set_block(at, BLOCKS.id("electric furnace"));
        let mut o = Overlays::default();
        o.switch(Layer::Power);
        o.switch(Layer::Machines);
        o.told(Told { marks: vec![good(Layer::Power, at)], line: None });
        o.sweep(&w, &HashMap::from([(at, Sign::Stuck)]), w.block_centre(at));
        make(&mut o, &w);
        assert_eq!(drawn(&o), 2);
        assert!(o.shells.verts.iter().any(|v| v.colour[3] == BEATS), "one stuck beats");
        o.switch(Layer::Power);
        make(&mut o, &w);
        assert_eq!((drawn(&o), o.marks.len()), (1, 1));
        o.clear();
        make(&mut o, &w);
        assert!(!o.any() && o.count() == [0; 2]);
    }

    /// A belt turned is drawn turned, though it does as well as it did and no word comes of it.
    #[test]
    fn a_belt_laid_anew_turns_its_arrow() {
        let (mut w, at) = air();
        let belts: Vec<u16> = (1..4096).filter(|m| engine::belt::runs(*m).is_some()).collect();
        let other = *belts.iter().find(|m| engine::belt::runs(**m) != engine::belt::runs(belts[0])).unwrap();
        w.set_block(at, belts[0]);
        let mut o = Overlays::default();
        o.switch(Layer::Belts);
        o.told(Told { marks: vec![good(Layer::Belts, at)], line: None });
        make(&mut o, &w);
        let was = o.solid.verts.clone();
        w.set_block(at, other);
        o.edited(at);
        make(&mut o, &w);
        assert_ne!(bytemuck::cast_slice::<_, u8>(&was), bytemuck::cast_slice::<_, u8>(&o.solid.verts));
        assert_eq!(drawn(&o), 2, "its arrow and its tint");
    }

    /// The words of every overlay fit the pane, and each colour named is one of its own.
    #[test]
    fn the_panes_words_fit() {
        for l in LAYERS {
            for (t, w) in legend(l) {
                assert!(hud::text_width(w) + 38.0 <= WIDE, "{w}");
                assert_eq!(legend(l).iter().filter(|x| rgb(x.0) == rgb(*t)).count(), 1);
            }
            assert!(named(l).1.len() <= 80, "{}", named(l).1);
        }
        let line = Line { made: 123_456.0, used: 1.5e9, stored: Some(1.0), short: true };
        for t in network(&line).iter().chain(&network(&Line { made: 0.0, ..line })) {
            assert!(hud::text_width(t) + 20.0 <= WIDE, "{t}");
        }
        assert_eq!([999.0, 12_000.0, 1.0e6, 40.0].map(watts), ["1.0 kW", "12.0 kW", "1.0 MW", "40 W"]);
    }

    /// What a full round of marks costs the frame thread: the first frames as it is switched on, and a frame after with nothing new.
    /// `cargo test --profile play -p client --lib overlay_marks_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn overlay_marks_cost() {
        let (mut w, at) = air();
        let cell = |k: i32| Block { pos: at.pos + IVec3::new(k % 100 - 50, k / 100 % 30, k / 3000), ..at };
        (0..MOST as i32).for_each(|k| _ = w.set_block(cell(k), BLOCKS.id("copper cable")));
        let mut o = Overlays::default();
        o.switch(Layer::Power);
        let t = Instant::now();
        o.told(Told { marks: (0..MOST as i32).map(|k| good(Layer::Power, cell(k))).collect(), line: None });
        println!("told: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
        let mut ms = Vec::new();
        while !o.todo.is_empty() {
            let t = Instant::now();
            o.make(&w);
            ms.push(t.elapsed().as_secs_f64() * 1e3);
        }
        println!("{} frames, {:.1} ms in all, {:.2} ms the worst, {} boxes", ms.len(), ms.iter().sum::<f64>(), ms.iter().fold(0.0, |a: f64, b| a.max(*b)), (o.solid.verts.len() + o.shells.verts.len()) / BOX);
    }
}
