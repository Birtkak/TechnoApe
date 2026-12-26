//! Voxel models in the game (ADR 0047; the format: `engine::models`, docs/design/studio-tools.md "Models").
//! A thread reads and meshes `data/models/` (`models=dir` another folder) and again within a second of a file
//! there changing; the frame thread copies the quads once per change and, each frame, one transform per part
//! of every model drawn: cells whose block names a model, the block in hand, `model=` and `run=models`.
//! Drawn by `vs_model` into the G-buffer with the terrain, lit by `light()` where they stand.
//! States (ADR 0050): a model asked into one (`model=name@state`, `set_state` for a placed cell) plays the
//! state's clip, starts its lasting effects at its points and moves them with the parts, holds its looping sound
//! by the distance to it, gives its light as a lamp, and fires its clip's events once a pass. The particles with
//! a model look (fx.rs) are drawn here too.
use crate::wounds::{Blow, Drawn, Whose};
use engine::blocks::BLOCKS;
use engine::models::{events_between, mesh, parse_life, Bx, Life, Model, Painting, Part, Quad, State, VOXEL};
use engine::world::{Block, World};
use glam::{DMat3, DMat4, DVec3, Mat4, Vec3};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::Receiver;

/// The quads of every model at once, 16 bytes each (64 MB: 2 MB until the players' looks, ADR 0209, twenty painted
/// figures; 8 MB until the machines' painted models, 2026-12-06; 32 MB until Titan's boat and works, 2026-12-24,
/// filled it past its 30 % to spare).
pub const MAX_MQUADS: usize = 1 << 22;
/// One transform per part of every model drawn in a frame, 64 bytes each (4 MB). (shortcut: every instance is
/// posed on the frame thread, about 0.3 us each; pose on rayon or the GPU when thousands run at once, ADR 0047)
pub const MAX_PIECES: usize = 1 << 16;
/// The middle of a cell's floor, in its metres: where a model stands and is scaled about.
const FLOOR: Vec3 = Vec3::new(0.5, 0.0, 0.5);
/// A crucible standing in a fire (ADR 0325): its model's scale and its lift onto the embers, m.
const POT_SCALE: f32 = 0.6;
const POT_LIFT: f32 = 1.0 / 32.0;
/// Cells with a model block are drawn this near the camera, metres.
const NEAR_M: f64 = 128.0;
/// The smoke and sparks of a machine at work go on this far, m; past it only its light is seen (`glints`).
const SMOKE_M: f64 = 500.0;
/// How long a chest's `shut` clip and its sound are given before it is at rest again, seconds (`Models::lid`).
const LID_S: f64 = 0.5;

/// A part drawn: its transform from its voxels to the camera's frame (3 rows), its first quad, its body's GPU slot
/// (fx.rs `slot_word`, as a particle's; ADR 0359).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Piece {
    pub x: [[f32; 4]; 3],
    pub q0: u32,
    pub body: u32,
    pub _p: [u32; 2],
}

/// A model read and meshed off the frame thread: its quads per part, packed as `vs_model` reads them.
#[derive(Clone)]
pub struct Loaded {
    pub name: String,
    pub model: Model,
    /// Its states and its clips' events.
    pub life: Life,
    pub quads: Vec<Vec<[u32; 4]>>,
    /// How large it is drawn, about its cell's floor centre: a creature's `scale` (ADR 0053), else 1.
    pub scale: f32,
    /// Painted boxes as pixel quads (ADR 0114), after its parts' in `quads`: each box's part and `Bx::frame`.
    pub boxes: Vec<(usize, Mat4)>,
    /// Where it is at rest in its cell's metres, the lowest corner and the highest (what a pile lays down).
    pub bounds: [Vec3; 2],
    /// Its pictures for the inventory (ADR 0113): a slot's, and the ape's large one (`FIGURE`, its looks and the player drone only).
    pub pictures: [Option<crate::sprite::Sprite>; 2],
    /// Its quads at rest, made the first time a guide's diorama draws it (`guide::model_quads`).
    pub rest: std::sync::OnceLock<Vec<(Vec3, Vec3, Vec3, Vec3, [u8; 3], u16)>>,
    /// A player's look's painting, kept to dress it (`dress`, ADR 0300), and those with no file of their own (a dressed look, a held block or piece); none for every other model.
    pub paint: Option<std::sync::Arc<engine::models::Painting>>,
    /// The connected looks: for each of `quads`, the side (a bit of `LINKS`) that must be joined for it to be drawn, or
    /// with `OPEN` must not be (`shows`), or several sides at once (`WHEN`); 0 always drawn (a missing entry too).
    pub links: Vec<u16>,
    /// `quads` for far off, by twice and four times larger pixels (`coarse`): a placed machine's alone, else none.
    pub far: [Vec<Vec<[u32; 4]>>; FAR],
    /// Where a machine's signal light sits on it (`glints::perch`).
    pub perch: Option<Vec3>,
}

/// How many sets of larger pixels a machine has.
const FAR: usize = 2;

/// Connected sides (`engine::links`): a part named so and its children draw only while the neighbour on that side (at
/// turn 0) is joined, bit 1 << its place; `open` instead of `link` draws only while not joined (`OPEN`).
pub const LINKS: [(&str, [i32; 3]); 6] = [("link+x", [1, 0, 0]), ("link-x", [-1, 0, 0]), ("link+z", [0, 0, 1]), ("link-z", [0, 0, -1]), ("link+y", [0, 1, 0]), ("link-y", [0, -1, 0])];
/// On a side's bit of `Loaded::links`: drawn while that side is not joined (a chute's funnel, its spout).
pub const OPEN: u16 = 1 << 7;
/// On a side's bit of `Loaded::links`: drawn at a run's end, when that side is open and its opposite is joined (a
/// cable's terminal), so a line is one strap and only its ends differ.
pub const END: u16 = 1 << 6;

/// In `Loaded::links`, a pipe's shapes: k under 3 draws only while joined along axis k of `RUNS` (part `run x`); 3
/// draws while not joined (`hub`: corner, T, cross); 4 + k also where side k of `LINKS` is not joined (`hub+x`).
pub const RUN: u16 = OPEN | END;
/// In `Loaded::links`, what waits for several sides at once (a fuel tank's walls and corners): bits 0 to 5 those of `LINKS` that must all
/// be joined, bits 6 to 11 those that must all not be. Its part is named `when`, then `+x` for a joined side and `!+x` for an open one.
pub const WHEN: u16 = 1 << 15;
/// The sides of a straight run along x, z and y.
const RUNS: [u8; 3] = [0b11, 0b1100, 0b11_0000];

/// The sides `on` that pipe `id` is drawn joined on: one with a single neighbour runs on straight to an open end, and one alone
/// lies along x. Any other block as it is.
pub fn run_on(id: u16, on: u8) -> u8 {
    match on.count_ones() {
        0 if engine::pipes::is_pipe(id) => RUNS[0],
        1 if engine::pipes::is_pipe(id) => RUNS.into_iter().find(|r| r & on != 0).unwrap_or(on),
        _ => on,
    }
}

/// Whether what waits for `side` (`Loaded::links`) is drawn with the sides `joined`.
pub fn shows(side: u16, joined: u8) -> bool {
    let joined = joined as u16;
    if side == 0 {
        return true;
    }
    if side & WHEN != 0 {
        return joined & side & 0x3f == side & 0x3f && joined & side >> 6 & 0x3f == 0;
    }
    if side & RUN == RUN {
        let run = RUNS.iter().position(|r| *r as u16 == joined);
        return match side & 0x3f {
            3 => run.is_none(),
            k if k < 3 => run == Some(k as usize),
            k => run.is_none() && joined & 1 << (k - 4) == 0,
        };
    }
    let bit = side & 0x3f;
    if side & END != 0 {
        let opposite = 1 << match bit.trailing_zeros() {
            0 => 1,
            1 => 0,
            2 => 3,
            3 => 2,
            4 => 5,
            _ => 4,
        };
        return joined.count_ones() == 1 && joined & bit == 0 && joined & opposite != 0;
    }
    (joined & bit != 0) == (side & OPEN == 0)
}

/// How the name of a machine's interface ends (`multiblocks`, ADR 0455).
const INTERFACE: &str = " interface";

/// The sides model `name` shows joined where it is in no cell (a slot's picture, the hand, a pile): a pipe or a cable is a straight
/// length of itself, not the bare joint it is with nothing beside it (the developer, 2026-12-12); any other none.
fn alone(name: &str) -> u8 {
    // (a funnel as it stands on a belt before a chest)
    if name.starts_with("funnel") { 0b10_0100 } else if name.ends_with(" pipe") || name.ends_with(" cable") { 0b11 } else { 0 }
}

/// The side part `i` of `m` waits for: its own name's or its nearest parent's of `LINKS` (with `OPEN` for an `open`), else 0.
fn link_of(m: &Model, mut i: usize) -> u16 {
    loop {
        let name = &m.parts[i].name;
        if let Some(sides) = name.strip_prefix("when ") {
            return sides.split(' ').fold(WHEN, |on, s| {
                let k = LINKS.iter().position(|(n, _)| n.strip_prefix("link") == Some(s.trim_start_matches('!')));
                k.map_or(on, |k| on | 1 << (k + 6 * s.starts_with('!') as usize))
            });
        }
        if let Some(k) = ["run x", "run z", "run y", "hub"].iter().position(|n| name == n) {
            return RUN | k as u16;
        }
        for (k, (n, _)) in LINKS.iter().enumerate() {
            if name == n {
                return 1 << k;
            }
            if name.strip_prefix("open").is_some_and(|s| n.strip_prefix("link") == Some(s)) {
                return 1 << k | OPEN;
            }
            if name.strip_prefix("end").is_some_and(|s| n.strip_prefix("link") == Some(s)) {
                return 1 << k | END;
            }
            if name.strip_prefix("hub").is_some_and(|s| n.strip_prefix("link") == Some(s)) {
                return RUN | (4 + k as u16);
            }
        }
        match m.up[i] {
            Some(u) => i = u,
            None => return 0,
        }
    }
}

/// The grid step (i, j, layer) to side `k` of `LINKS` of a model turned `turn` quarter turns (`turned`).
pub(crate) fn side_step(turn: u8, k: usize) -> glam::IVec3 {
    let v = turned(turn).transform_vector3(Vec3::from(LINKS[k].1.map(|v| v as f32)));
    glam::IVec3::new(v.z.round() as i32, v.x.round() as i32, v.y.round() as i32)
}

/// Sides (`LINKS` bits) of block `id`'s model in cell `b` with a joined neighbour (`engine::links::linked`), turned
/// onto the grid (`engine::links::turn`); only edits ask, never over a face's edge.
pub fn linked_sides(world: &World, b: Block, id: u16) -> u8 {
    joined_sides(id, |d| world.edit(Block { pos: b.pos + d, ..b }).unwrap_or(engine::blocks::AIR))
}

/// `linked_sides` of block `id` among any neighbours: `next`, the block a grid step away.
pub fn joined_sides(id: u16, next: impl Fn(glam::IVec3) -> u16) -> u8 {
    let turn = engine::links::turn(id, &next);
    let mut on = 0;
    for k in 0..LINKS.len() {
        let d = side_step(turn, k);
        if engine::links::linked(id, next(d), d) {
            on |= 1 << k;
        }
    }
    run_on(id, on)
}

/// What is seen in a clear pipe's bore (`bore`): the share of it that is water, whether the rest is steam, and how far along x, z
/// or y of the model what is in it has moved, in painted pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    pub level: f32,
    pub steam: bool,
    pub axis: usize,
    pub moved: f32,
    /// How fast it moves now, m/s.
    pub speed: f32,
    /// Its liquid's colour over the water's painting, `tint_of` (0: water's own).
    pub tint: u32,
}

/// A clear pipe's liquid's colour as its water part is drawn in ([draft], any liquid in the pipes): 0 for water (its own painting),
/// else the row's colour packed 3-3-2 bits over an 8-bit word (`vs_model`'s bits 24-31 of `_b`), never 0.
fn tint_of(kind: u8) -> u32 {
    if kind == engine::fluids::WATER {
        return 0;
    }
    let fluids = engine::fluids::FLUIDS.now();
    let Some(f) = fluids.rows.get(kind as usize) else { return 0 };
    let q = |c: f32, n: u32| (c.clamp(0.0, 1.0) * n as f32).round() as u32;
    (q(f.colour[0], 7) << 5 | q(f.colour[1], 7) << 2 | q(f.colour[2], 3)).max(1)
}

/// Where the bore lies across its pipe, the side of it, and how long its painting is before it comes round, pixels.
const BORE: [f32; 3] = [8.0, 16.0, 24.0];

/// Boxes of clear pipe parts `water` and `steam` (index and matrix after its frame, as `sloshed`): bore slices round
/// the pipe by `moved`, cut at the ends with caps; water fills the bore, steam is the rest. None: no size.
fn bore(m: &Model, joined: u8, seen: Seen) -> Vec<(usize, Mat4)> {
    let [low, wide, round] = BORE;
    let sides = RUNS[seen.axis];
    let (plus, minus) = (joined & sides & 0b01_0101 != 0, joined & sides & 0b10_1010 != 0);
    // (`LINKS` has the positive side first; to the arm's inside where one joins, else behind the hub's own window)
    let (lo, hi) = (if minus { 6.0 } else { low }, if plus { 26.0 } else { low + wide });
    let mid = Vec3::splat(16.0);
    let turn = match seen.axis {
        0 => Mat4::IDENTITY,
        1 => Mat4::from_rotation_y(-std::f32::consts::FRAC_PI_2),
        _ => Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2),
    };
    let (floor, high) = if seen.axis == 2 { (lo, hi - lo) } else { (low, wide) };
    let mut out = Vec::new();
    let boxes = m.parts.iter().flat_map(|p| p.boxes.iter().map(move |b| (p.name.as_str(), b)));
    for (k, (part, b)) in boxes.enumerate().filter(|(_, (p, _))| *p == WATER || *p == "steam") {
        let (from, tall) = match part {
            WATER => (0.0, seen.level),
            // (none in the last sliver over the water, which it would only hide from above)
            _ if seen.steam && seen.level < 0.9 => (seen.level, 1.0 - seen.level),
            _ => (0.0, 0.0),
        };
        let long = b.size[0] as f32;
        let (x0, x1) = if long == 0.0 {
            let x = if b.at[0] < 16.0 { lo } else { hi };
            (x, x + 1.0)
        } else {
            // (from a slice before the bore's start, so one that comes in or goes out is cut there)
            let x = 6.0 - long + (b.at[0] + seen.moved).rem_euclid(round);
            (x.clamp(lo, hi), (x + long).clamp(lo, hi))
        };
        let along = if long == 0.0 { 1.0 } else { (x1 - x0) / long };
        let laid = Mat4::from_translation(Vec3::new(x0, b.at[1], b.at[2])) * Mat4::from_scale(Vec3::new(along, 1.0, 1.0));
        let turned = Mat4::from_translation(mid) * turn * Mat4::from_translation(-mid);
        let level = Mat4::from_translation(Vec3::Y * (floor + from * high)) * Mat4::from_scale(Vec3::new(1.0, tall, 1.0)) * Mat4::from_translation(Vec3::Y * -floor);
        let size = if tall <= 0.0 || x1 <= x0 { Mat4::from_scale(Vec3::ZERO) } else { level * turned * laid };
        out.push((k, Mat4::from_translation(-Vec3::from(b.at)) * size));
    }
    out
}

/// The first-person item in hand drawn this much larger than its size (a figure's in its fist keeps its size).
const IN_HAND: f64 = 1.5;
/// A tool in hand is drawn no larger than this, m of its cell: a pick at `IN_HAND` ran off the screen's right edge and behind the
/// goal card (the developer's list of 2026-12-24, number 5).
const TOOL_MOST: f64 = 0.7;
/// A model longer than the first in cells is drawn as long as the second in hand (`Loaded::hand_m`).
const HAND_CELLS: f32 = 1.5;
const HAND_LONG: f32 = 0.6;
/// A block in hand is drawn as a cube of its own painting, `held:<block>` (2026-12-06): generated only for the
/// block held, so the models' quads hold a cube or two, not one for every block.
pub const HELD: &str = "held:";

/// Whether item `name` is a block with no model of its own, drawn in hand as its painting's cube.
pub fn block_in_hand(name: &str) -> bool {
    engine::items::ITEMS.named(name).is_some_and(|id| id != engine::blocks::AIR && BLOCKS.get(id).is_some_and(|d| d.model.is_none()))
}
/// A held block's cube's size in its cell, metres (it fills half of the cell the item scale is for).
const BLOCK_M: f32 = 0.5;

/// From a model's own cell to its place's floor, m: what lies loose by its bounds, on the floor and in the middle; a block of a ship as it
/// stands in its cell (by its bounds a drawn up leg hung 0.7 m under its hull, and a ladder stood off its wall).
fn put(block: bool, [a, b]: [Vec3; 2]) -> Vec3 {
    if block { Vec3::new(-0.5, 0.0, -0.5) } else { Vec3::new(-(a.x + b.x) * 0.5, -a.y, -(a.z + b.z) * 0.5) }
}
/// Block in hand's place, right and down of the eye (m): further out than an item, its corner out of the view's middle.
const BLOCK_HOLD: (f64, f64) = (0.55, 0.42);

impl Loaded {
    /// A copy without what only the graphics card needs.
    fn unquad(&self) -> Loaded {
        Loaded { name: self.name.clone(), model: self.model.clone(), life: Life::default(), quads: Vec::new(), scale: self.scale, boxes: Vec::new(), bounds: self.bounds, pictures: [None, None], rest: Default::default(), paint: self.paint.clone(), links: Vec::new(), far: Default::default(), perch: self.perch }
    }

    /// How it lies in a pile (ADR 0114): its scale (the item's size, a model of painted boxes at its real size
    /// unless its file says, a tool `TOOL_LYING` times), its turn (an item standing taller than it is wide laid
    /// down on its face, +z up; a bucket stands) and its bounds so turned.
    pub fn lying(&self, item: bool, tool: bool) -> (f32, Mat4, [Vec3; 2]) {
        let s = self.model.item.unwrap_or(if !self.painted_item() { engine::models::ITEM_M } else { 1.0 }) * if tool { TOOL_LYING } else if item { PICKUP_SCALE } else { 1.0 };
        let [lo, hi] = self.bounds;
        let d = hi - lo;
        let lay = if item && d.y > d.x.max(d.z) && !vessel(&self.name) { Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2) } else { Mat4::IDENTITY };
        let (a, b) = (lay.transform_point3(lo), lay.transform_point3(hi));
        (s, lay, [a.min(b), a.max(b)])
    }

    /// A ball that holds it whatever its clips do, in its cell's metres: round it at rest, three times as wide and 2 m more.
    fn reach(&self) -> (Vec3, f32) {
        ((self.bounds[0] + self.bounds[1]) * 0.5, self.bounds[0].distance(self.bounds[1]) * 1.5 + 2.0)
    }

    /// The size of its cell in a hand, m: its file's, or `ITEM_M`, less for a model of several blocks (a chip fab, 4 m wide, filled the
    /// view: bugs/2026-12-23_19-45-05).
    fn hand_m(&self) -> f32 {
        let long = (self.bounds[1] - self.bounds[0]).max_element();
        self.model.item.unwrap_or(engine::models::ITEM_M * if long > HAND_CELLS { HAND_LONG / long } else { 1.0 })
    }

    /// In-hand cell placement: a painted model by its rest bounds' middle (a flint lies low, under the screen's edge);
    /// a flat one tipped 60 degrees to show its top; a voxel model by its cell as before (ADR 0114).
    pub fn held(&self) -> Mat4 {
        let [lo, hi] = self.bounds;
        let d = hi - lo;
        if !self.painted_item() && d.max_element() <= HAND_CELLS {
            return Mat4::IDENTITY;
        }
        // flat: under 0.4 of its width (flint 0.34, the stick 0.15; the loose stone, a lump, 0.49 is not)
        let tip = if d.y < 0.4 * d.x.max(d.z) { Mat4::from_rotation_x(60f32.to_radians()) } else { Mat4::IDENTITY };
        // (a machine's interface has its front toward -z, as the one who places it sees it, ADR 0455: turned to the eye)
        let tip = if self.name.ends_with(INTERFACE) { tip * Mat4::from_rotation_y(std::f32::consts::PI) } else { tip };
        Mat4::from_translation(Vec3::splat(0.5) - tip.transform_point3((lo + hi) * 0.5)) * tip
    }

    /// A painted item (clutter, flint tool): painted boxes in one rigid part, held, laid and pictured by its bounds
    /// (ADR 0114); a multi-part figure (creature, furnace) is placed by its cell, as a voxel model (ADR 0116). A fuel tank is one: its parts,
    /// all `when ...`, are the pieces of one drum.
    pub fn painted_item(&self) -> bool {
        let parts = || self.model.parts.iter().filter(|p| p.name != WATER && p.name != GLOW);
        !self.boxes.is_empty() && (parts().count() == 1 || parts().all(|p| p.name.starts_with("when ")))
    }

    /// A model meshed: its parts' voxels, then its painted boxes from `paint` (its `.png`; none, no boxes drawn).
    pub fn new(name: String, model: Model, life: Life, paint: Option<&engine::models::Painting>) -> Loaded {
        let mut quads: Vec<Vec<[u32; 4]>> = model.parts.iter().map(|p| mesh(p).iter().map(|q| pack(q, model.rgb[q.colour as usize])).collect()).collect();
        let mut boxes = Vec::new();
        for (i, p) in model.parts.iter().enumerate() {
            for b in p.boxes.iter().filter(|_| paint.is_some()) {
                // a box over `TILE` px a side drawn in tiles of it, each moved to its place (ADR 0323): the quad's
                // corner has 6 bits
                let mut tiles: std::collections::BTreeMap<[u8; 3], Vec<_>> = Default::default();
                for (q, c) in b.pixel_quads(paint.unwrap()) {
                    let t = q.at.map(|v| v / engine::models::TILE as u8);
                    let at = [0, 1, 2].map(|a| q.at[a] - t[a] * engine::models::TILE as u8);
                    tiles.entry(t).or_default().push((engine::models::Quad { at, ..q }, c));
                }
                for (t, qs) in tiles {
                    quads.push(engine::models::Bx::merged(qs).iter().map(|(q, c)| pack(q, *c)).collect());
                    boxes.push((i, b.frame() * Mat4::from_translation(Vec3::from(t.map(|v| (v as u32 * engine::models::TILE) as f32)))));
                }
            }
        }
        // the corners of every quad's cell at rest
        let rest = model.pose(None, 0.0);
        let mut bounds = [Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)];
        for (k, qs) in quads.iter().enumerate() {
            let m = if k < rest.len() { rest[k] } else { rest[boxes[k - rest.len()].0] * boxes[k - rest.len()].1 };
            for q in qs {
                let at = Vec3::new((q[0] & 63) as f32, (q[0] >> 6 & 63) as f32, (q[0] >> 12 & 63) as f32);
                // (as `vs_model` spans it: one voxel deep, w and h along the next two axes)
                let a = (q[0] >> 18 & 7) as usize / 2;
                let mut ext = Vec3::ONE;
                (ext[(a + 1) % 3], ext[(a + 2) % 3]) = ((q[1] & 63) as f32, (q[1] >> 6 & 63) as f32);
                for c in 0..8 {
                    let p = m.transform_point3(at + ext * Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32));
                    bounds = [bounds[0].min(p), bounds[1].max(p)];
                }
            }
        }
        if bounds[0].x > bounds[1].x {
            bounds = [Vec3::ZERO; 2];
        }
        let links = (0..quads.len()).map(|k| link_of(&model, if k < model.parts.len() { k } else { boxes[k - model.parts.len()].0 })).collect();
        let perch = crate::glints::perch(&model);
        Loaded { perch, name, model, life, quads, scale: 1.0, boxes, bounds, pictures: [None, None], rest: Default::default(), paint: None, links, far: Default::default() }
    }
}

/// The pack among what a player is seen wearing (`items::seen_worn`), by its name: drawn on its back (`Figure::pack`).
pub fn pack_seen(wear: [u16; 5]) -> Option<String> {
    engine::items::ITEMS.get(wear[4]).filter(|d| wear[4] != 0 && d.pack > 0).map(|d| d.name.clone())
}

/// The blocks in the hands of `others` (how far each is, m, and its hands' items) to draw as cubes: those near, the nearest
/// first, `HELD_MOST` kinds at most, in the order of their names so that the same hands ask for the same list.
pub fn blocks_in_hands(others: impl Iterator<Item = (f64, [u16; 2])>) -> Vec<String> {
    let mut near: Vec<(f64, [u16; 2])> = others.filter(|o| o.0 < HELD_NEAR_M).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<String> = Vec::new();
    for i in near.into_iter().flat_map(|o| o.1).filter(|i| *i != 0) {
        let n = engine::items::ITEMS.name(i);
        if out.len() < HELD_MOST && block_in_hand(n) && !out.iter().any(|o| o == n) {
            out.push(n.to_string());
        }
    }
    out.sort();
    out
}
const HELD_NEAR_M: f64 = 48.0;
const HELD_MOST: usize = 16;

/// Name of look `look` dressed in `wear` (`items::WEAR` slots, 0 none); the look itself when nothing is worn.
pub fn dressed_name(look: &str, mut wear: [u16; 5]) -> String {
    // (every pack has the same straps: one look for them all, the pack itself drawn beside it)
    if pack_seen(wear).is_some() {
        wear[4] = engine::items::ITEMS.named("basket").unwrap_or(wear[4]);
    }
    if wear == [0; 5] {
        return look.to_string();
    }
    format!("{look}{DRESSED}{}", wear.map(|w| w.to_string()).join(","))
}
/// What a dressed look's name carries after its look's.
pub const DRESSED: &str = " dressed ";

/// Look `base` dressed in `wear` (ADR 0300): each covered part gets a box a pixel larger per side, painted in the
/// piece's cloth: cap over the head's top third, shirt or chestpiece over body and upper arms, pants over thighs and
/// shins' top half, boots over shins' bottom half. None for a look with no painting.
pub fn dress(base: &Loaded, wear: [u16; 5]) -> Option<Loaded> {
    let paint = base.paint.as_ref()?;
    let name = dressed_name(&base.name, wear);
    let mut model = base.model.clone();
    // (part names, the share of each box's height covered: from, to, of its height from the foot)
    const COVER: [&[(&str, f32, f32)]; 4] = [
        &[("head", 0.66, 1.0)],
        &[("body", 0.0, 1.0), ("arm_l", 0.0, 1.0), ("arm_r", 0.0, 1.0)],
        &[("leg_l", 0.0, 1.0), ("leg_r", 0.0, 1.0), ("shin_l", 0.45, 1.0), ("shin_r", 0.45, 1.0)],
        &[("shin_l", 0.0, 0.45), ("shin_r", 0.0, 0.45)],
    ];
    let mut add: Vec<(usize, engine::models::Bx, [u8; 3], usize)> = Vec::new();
    // (which of them are trims, not shells: their planes kept apart by a step of their own)
    let mut trimmed: Vec<std::ops::Range<usize>> = Vec::new();
    // a suit is one piece from helmet to boots: it dresses every part no other armour covers
    let named = |w: u16| engine::items::ITEMS.get(w);
    let whole = |w: u16| named(w).is_some_and(|d| d.suit.is_some_and(|s| s.drive.is_some()) || suit_look(&d.name).is_some());
    // (and goes on over clothes)
    let under = |w: u16| w == 0 || named(w).is_some_and(|d| ["fibre ", "leather "].iter().any(|s| d.name.starts_with(s)));
    let wear: [u16; 5] = std::array::from_fn(|k| if k < 4 && whole(wear[1]) && under(wear[k]) { wear[1] } else { wear[k] });
    for (k, &item) in wear.iter().enumerate().filter(|(_, w)| **w != 0) {
        let Some(d) = engine::items::ITEMS.get(item) else { continue };
        // (copper's plates, and iron's and steel's alike in their own grey, ADR 0480; carbon composite's near black, [draft])
        let metal = ["copper ", "iron ", "steel ", "lunar ", "composite "].iter().position(|s| d.name.starts_with(s));
        let stuff = if metal.is_some() { 2 } else { usize::from(d.name.starts_with("leather")) };
        let suit = suit_look(&d.name);
        let stuff = suit.map_or(stuff, |s| if s.plates { 2 } else { SUIT });
        let cloth = suit.map(|s| s.cloth).unwrap_or_else(|| metal.map_or_else(|| [[196, 172, 112], [122, 80, 46]][stuff], |m| [COPPER, [124, 122, 120], STEEL, LUNAR, COMPOSITE][m]));
        // a pack is drawn as its own model (`pack_on`); the look wears its straps, each piece on what stands furthest out there
        // wings (`phys::soar`): film on ribs, spread a little either side of the back
        if k == 4 && d.wings > 0.0 {
            let Some(pi) = model.parts.iter().position(|p| p.name == "body") else { continue };
            let from = add.len();
            let Some(b) = model.parts[pi].boxes.first().cloned() else { continue };
            let (mid, z) = (b.at[0] + b.size[0] as f32 / 2.0, b.at[2] - 1.3);
            for side in [-1.0f32, 1.0] {
                for q in 0..4 {
                    // (each strip of film a little lower and further back than the one before it)
                    let (x, y, back) = (mid + side * (3.6 + 5.0 * q as f32), b.at[1] + 5.0 - 1.7 * q as f32, z - 0.53 * q as f32);
                    add.push((pi, engine::models::Bx { at: [x - 2.5, y, back], size: [5, 14, 1], turn: [0.0; 3], uv: [0, 0] }, [206, 150, 72], 0));
                    add.push((pi, engine::models::Bx { at: [x + side * 2.5 - 0.5, y - 1.0, back - 0.27], size: [1, 16, 1], turn: [0.0; 3], uv: [0, 0] }, [150, 156, 164], 2));
                }
            }
            add.push((pi, engine::models::Bx { at: [mid - 2.0, b.at[1] + 4.0, z - 0.41], size: [4, 12, 1], turn: [0.0; 3], uv: [0, 0] }, [104, 116, 130], 3));
            trimmed.push(from..add.len());
            continue;
        }
        if k == 4 && d.steam.is_none() {
            let from = add.len();
            straps(&model, &mut add);
            trimmed.push(from..add.len());
            continue;
        }
        // steam gear on the back (ADR 0402): a drum, or a jetpack's two over their nozzles
        if k == 4 {
            let Some(pi) = model.parts.iter().position(|p| p.name == "body") else { continue };
            // (counted as trims: as shells its boxes, after every other, drifted off the back)
            let from = add.len();
            let Some(b) = model.parts[pi].boxes.first().cloned() else { continue };
            let (mid, z) = (b.at[0] + b.size[0] as f32 / 2.0, b.at[2] - 1.2);
            let mut put = |x: f32, y: f32, z: f32, size: [u32; 3], stuff: usize| {
                // (the steam tank's and jetpack's own: riveted steel, copper hoops, bronze bells)
                let cloth = [[104, 116, 130], [190, 112, 76], [150, 104, 44]][stuff - 3];
                add.push((pi, engine::models::Bx { at: [x, b.at[1] + y, z], size, turn: [0.0; 3], uv: [0, 0] }, cloth, stuff));
            };
            let jet = d.steam.is_some_and(|s| s.jet);
            // a drum `w` wide, its middle at x: rounded by a narrower deep box and ends, two brass bands round it
            for (x, w) in if jet { vec![(mid - 4.6, 7u32), (mid + 4.6, 7)] } else { vec![(mid, 8)] } {
                let h = w as f32 / 2.0;
                put(x - h, 2.0, z - 1.0 - w as f32 + 1.0, [w, 13, w - 1], 3);
                put(x - h + 1.0, 1.0, z - 1.5 - w as f32 + 1.0, [w - 2, 15, w], 3);
                for y in [4.2, 10.8] {
                    put(x - h - 0.4, y, z - 1.9 - w as f32 + 1.0, [w + 1, 2, w + 1], 4);
                }
                put(x - 1.0, 15.8, z - 1.0 - h, [2, 3, 2], 4);
                if jet {
                    put(x - 1.5, -1.2, z - 5.6, [3, 3, 3], 4);
                    put(x - 2.5, -3.4, z - 6.6, [5, 3, 5], 5);
                }
            }
            if jet {
                put(mid - 5.6, 17.6, z - 4.2, [11, 1, 1], 4);
                // (a hair off the middle: square on it, its side met a mandrill's tail in one plane)
                put(mid - 1.43, 6.0, z - 5.0, [3, 5, 5], 5);
            }
            // (9 high and a little further back: at 10, and 0.3 back, it met an orangutan's back and its shirt in one plane)
            put(mid - 5.0, 3.3, z - 0.42, [10, 9, 1], 5);
            trimmed.push(from..add.len());
            continue;
        }
        // (a suit's helmet goes round the whole head: `trims`)
        for &(name, lo, hi) in COVER[k].iter().filter(|_| k != 0 || suit.is_none()) {
            let Some(pi) = model.parts.iter().position(|p| p.name == name) else { continue };
            // a cap only over the boxes that reach the head's own (its first box's) top: not the muzzle, not the ears; a
            // gorilla's crest above it as well as the head (only the crest's, it floated over it)
            let top = model.parts[pi].boxes.first().map_or(f32::MIN, |b| b.at[1] + b.size[1] as f32);
            for b in model.parts[pi].boxes.iter().filter(|b| k != 0 || b.at[1] + b.size[1] as f32 >= top - 0.5) {
                // a part of a turned box would turn about another middle: whole, or not at all
                let (lo, hi) = if b.turn != [0.0; 3] { (0.0, 1.0) } else { (lo, hi) };
                let sy = b.size[1] as f32;
                let (y0, y1) = ((sy * lo).round(), (sy * hi).round() + if hi >= 1.0 { 1.0 } else { 0.0 });
                if y1 - y0 < 1.0 {
                    continue;
                }
                let at = [b.at[0] - 1.0, b.at[1] + y0 - if lo <= 0.0 { 1.0 } else { 0.0 }, b.at[2] - 1.0];
                let size = [b.size[0] + 2, (y1 - y0) as u32 + (lo <= 0.0) as u32, b.size[2] + 2];
                add.push((pi, engine::models::Bx { at, size, turn: b.turn, uv: [0, 0] }, cloth, stuff));
            }
        }
        let from = add.len();
        trims(&model, k, stuff, cloth, suit, &mut add);
        trimmed.push(from..add.len());
    }
    // what a suit has whatever armour is worn over its chest
    if let Some(s) = wear[..4].iter().find_map(|w| suit_look(&named(*w)?.name)) {
        // its sleeves go on to the wrist, and its gloves cover the hands
        for (pi, part) in model.parts.iter().enumerate().filter(|(_, p)| p.name.starts_with("fore_")) {
            let mid = |b: &engine::models::Bx| b.at[1] + b.size[1] as f32 / 2.0;
            let (lo, hi) = part.boxes.iter().map(mid).fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
            for b in &part.boxes {
                // (what hangs lowest is the hand)
                let c = if mid(b) > (lo + hi) / 2.0 { (s.cloth, if s.plates { 2 } else { SUIT }) } else { (GLOVE, SUIT) };
                // (under a forearm plate's faces, the shells' own steps outward counted in)
                add.push((pi, engine::models::Bx { at: b.at.map(|v| v - 0.8), size: b.size.map(|v| v + 1), turn: b.turn, uv: [0, 0] }, c.0, c.1));
            }
        }
        let from = add.len();
        // the tanks it breathes from, where no pack hangs
        if wear[4] == 0 {
            if let Some((pi, b)) = model.parts.iter().position(|p| p.name == "body").and_then(|pi| Some((pi, model.parts[pi].boxes.first()?.clone()))) {
                let (mid, y, z) = (b.at[0] + b.size[0] as f32 / 2.0, b.at[1], b.at[2] - 1.2);
                for x in [mid - 3.4, mid + 3.4] {
                    let mut put = |x: f32, y: f32, z: f32, size: [u32; 3], c: [u8; 3]| add.push((pi, engine::models::Bx { at: [x, y, z], size, turn: [0.0; 3], uv: [0, 0] }, c, TRIM));
                    put(x - 3.0, y + 3.0, z - 5.0, [6, 12, 6], s.cloth);
                    put(x - 2.0, y + 14.4, z - 4.0, [4, 2, 4], GLOVE);
                    put(x - 3.4, y + 10.6, z - 5.5, [7, 2, 7], s.band);
                }
            }
        }
        trimmed.push(from..add.len());
    }
    if add.is_empty() {
        return None;
    }
    // (in a closed helmet only the head itself is left: ears, a crest and a ruff would stand out through it)
    if engine::items::ITEMS.get(wear[0]).is_some_and(|d| suit_look(&d.name).is_some()) {
        model.parts.iter_mut().filter(|p| p.name == "head").for_each(|p| p.boxes.truncate(1));
    }
    // Flush pieces would share planes and flicker: each shell sits a hair further out than the last, counted over the
    // whole outfit; trims a hair the other way, counted per piece. Neither passes a sixth of a pixel (a full set and a
    // jetpack drifted half a pixel).
    let mut shells = 0;
    for (j, (_, b, _, _)) in add.iter_mut().enumerate() {
        let off = match trimmed.iter().find(|r| r.contains(&j)) {
            Some(r) => -0.012 * (j - r.start + 1) as f32,
            None => {
                shells += 1;
                shells as f32 * 0.0117
            }
        };
        b.at = b.at.map(|v| v + off);
    }
    // and what still meets another face in one plane by chance, of its part or of another as the look stands (a jetpack's
    // band and a mandrill's shirt, a neck guard and a shoulder), a hair further on that axis, a few rounds at most
    let rest = model.pose(None, 0.0);
    let span = |pi: usize, b: &engine::models::Bx| {
        let m = rest[pi] * b.frame();
        let px = m.x_axis.length();
        let (a, z) = (m.transform_point3(Vec3::ZERO) / px, m.transform_point3(Vec3::from(b.size.map(|v| v as f32))) / px);
        (a.min(z), a.max(z))
    };
    let own: Vec<(Vec3, Vec3)> = model.parts.iter().enumerate().flat_map(|(pi, p)| p.boxes.iter().map(move |b| (pi, b))).filter(|(_, b)| b.turn == [0.0; 3]).map(|(pi, b)| span(pi, b)).collect();
    for _ in 0..8 {
        let mut moved = false;
        for j in 0..add.len() {
            let (pi, bj) = (add[j].0, add[j].1.clone());
            if bj.turn != [0.0; 3] {
                continue;
            }
            let (lo, hi) = span(pi, &bj);
            let others = own.iter().copied().chain(add[..j].iter().filter(|a| a.1.turn == [0.0; 3]).map(|a| span(a.0, &a.1)));
            let mut nudge = [0.0f32; 3];
            for (ol, oh) in others {
                for ax in 0..3 {
                    let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
                    let over = (hi[u].min(oh[u]) - lo[u].max(ol[u])).min(hi[v].min(oh[v]) - lo[v].max(ol[v]));
                    if over > 0.05 && ((lo[ax] - ol[ax]).abs() < 0.01 || (hi[ax] - oh[ax]).abs() < 0.01) {
                        nudge[ax] = 0.023;
                    }
                }
            }
            if nudge != [0.0; 3] {
                add[j].1.at = std::array::from_fn(|i| add[j].1.at[i] + nudge[i]);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    // each new box's net in a strip of its own under the look's painting
    let w = paint.w.max(add.iter().map(|(_, b, _, _)| 2 * (b.size[0] + b.size[2])).max().unwrap_or(0));
    let h = paint.h + add.iter().map(|(_, b, _, _)| b.size[2] + b.size[1]).sum::<u32>();
    let mut px = vec![[0u8; 4]; (w * h) as usize];
    for y in 0..paint.h {
        for x in 0..paint.w {
            px[(y * w + x) as usize] = paint.px[(y * paint.w + x) as usize];
        }
    }
    let mut v = paint.h;
    for (pi, mut b, cloth, stuff) in add {
        b.uv = [0, v];
        let (nw, nh) = (2 * (b.size[0] + b.size[2]), b.size[2] + b.size[1]);
        for y in 0..nh {
            for x in 0..nw {
                let n = ((x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ (pi as u32 * 83_492_791)) >> 4) % 7;
                // which face of the box's net this pixel is on, and where on it: the top strip as the top face, the sides below
                let (sx, sy, sz) = (b.size[0], b.size[1], b.size[2]);
                let (fx, fw, fy, fh) = if y < sz {
                    (x.checked_sub(sz).filter(|v| *v < sx).unwrap_or(0), sx, y, sz)
                } else {
                    let fx = [(0, sz), (sz, sx), (sz + sx, sz), (2 * sz + sx, sx)].iter().find(|(o, w)| x >= *o && x < o + w).map_or((0, 1), |(o, w)| (x - o, *w));
                    (fx.0, fx.1, y - sz, sy)
                };
                // the face: the top strip's top and bottom, then the four sides (two of them front and back)
                let face = if y >= sz { 2 + usize::from(fx_side(x, sz, sx) % 2 == 1) } else if (sz..sz + sx).contains(&x) { 0 } else { 1 };
                let c = if stuff > 2 && stuff < 6 {
                    // steam gear: sheet metal, a darker seam near each end
                    let y = y.saturating_sub(b.size[2]);
                    let k = 0.92 + n as f32 * 0.025 - if y == 2 || y + 3 == b.size[1] { 0.25 } else { 0.0 } + if y == 0 { 0.15 } else { 0.0 };
                    cloth.map(|c| (c as f32 * k).clamp(0.0, 255.0) as u8)
                } else {
                    worn_px(stuff, cloth, face, fx, fw, fy, fh, n)
                };
                px[((v + y) * w + x) as usize] = [c[0], c[1], c[2], 255];
            }
        }
        v += nh;
        model.parts[pi].boxes.push(b);
    }
    let painting = engine::models::Painting { w, h, px };
    let mut l = Loaded::new(name, model, base.life.clone(), Some(&painting));
    l.scale = base.scale;
    l.pictures = pictures(&l, Some(&painting));
    l.paint = Some(std::sync::Arc::new(painting));
    Some(l)
}

/// Which side of a box's net column `x` is on (0 to 3), its depth `sz` and width `sx`.
fn fx_side(x: u32, sz: u32, sx: u32) -> u32 {
    [(0, sz), (sz, sx), (sz + sx, sz), (2 * sz + sx, sx)].iter().position(|(o, w)| x >= *o && x < o + w).unwrap_or(0) as u32
}

// what a trim is made of (`dress`'s `stuff` past the steam gear's 3 to 5): a dark leather strap, brass, the piece's metal
// polished, plaited cord
const STRAP: usize = 6;
/// Worn copper's colour.
const COPPER: [u8; 3] = [180, 108, 72];
/// Worn steel's: lighter and bluer than iron's, and trimmed in brass.
const STEEL: [u8; 3] = [150, 160, 176];
/// Carbon composite's: near black.
const COMPOSITE: [u8; 3] = [54, 61, 65];
/// The lunar armour's: pale titanium, trimmed in gold, a gold visor before the face.
const LUNAR: [u8; 3] = [206, 210, 218];
const BRASS: usize = 7;
const TRIM: usize = 8;
const CORD: usize = 9;
const SUIT: usize = 10;

/// A suit's gloves.
const GLOVE: [u8; 3] = [74, 80, 88];

/// How a pressure suit looks on: its cloth (or plates), the colour of its rings and bands, and its visor's.
#[derive(Clone, Copy)]
struct SuitLook {
    name: &'static str,
    cloth: [u8; 3],
    plates: bool,
    band: [u8; 3],
    visor: [u8; 3],
}

/// After their items' models (data/models/<name>.toml).
const SUITS: [SuitLook; 5] = [
    SuitLook { name: "space suit", cloth: [214, 214, 208], plates: false, band: [176, 58, 46], visor: [214, 158, 40] },
    SuitLook { name: "storm suit", cloth: [164, 80, 32], plates: false, band: [92, 104, 116], visor: [54, 62, 72] },
    SuitLook { name: "hard suit", cloth: [120, 144, 148], plates: true, band: [92, 104, 112], visor: [222, 160, 52] },
    SuitLook { name: "mirror suit", cloth: [204, 212, 218], plates: true, band: [226, 122, 24], visor: [226, 150, 40] },
    SuitLook { name: "belt suit", cloth: [112, 122, 140], plates: false, band: [224, 188, 44], visor: [40, 44, 52] },
];

fn suit_look(name: &str) -> Option<&'static SuitLook> {
    SUITS.iter().find(|s| s.name == name)
}

/// The parts that make a worn piece more than a skin (the developer, 2026-12-17: the painted skins "look cheap"): for wear
/// `k` (head, chest, legs, feet) of `stuff` (0 fibre, 1 leather, 2 metal in `cloth`), boxes on the look's parts in their own
/// frame: armour's collar, belt and buckle, breast plates and lames, shoulder and forearm plates, thigh plates and knee cops,
/// brim, cheek and neck guards, comb and lamed toes, steel's edges in brass and its helmet plumed (2026-12-22);
/// clothes' collars, belts, cuffs, brims, soles and laces. Sized for the ape's parts.
fn trims(model: &engine::models::Model, k: usize, stuff: usize, cloth: [u8; 3], suit: Option<&SuitLook>, add: &mut Vec<(usize, engine::models::Bx, [u8; 3], usize)>) {
    use engine::models::Bx;
    // copper's set the lighter, iron's and steel's with more plates (the developer, 2026-12-17: both weights "look fine")
    let heavy = stuff == 2 && cloth != COPPER;
    let (strap, brass, cord) = ([70, 44, 28], [200, 150, 58], [168, 140, 92]);
    // the plates' edges: steel's and the lunar armour's in brass
    let (edge, rim) = if cloth == STEEL || cloth == LUNAR { (brass, BRASS) } else { (cloth, TRIM) };
    // a part's box (its first, its lowest, or round all its unturned ones) as its least and most corner: every trim is sized
    // from it, so a gorilla's belt goes round a gorilla
    #[derive(Clone, Copy)]
    struct A {
        pi: usize,
        lo: [f32; 3],
        hi: [f32; 3],
    }
    impl A {
        fn mid(&self, i: usize) -> f32 {
            (self.lo[i] + self.hi[i]) / 2.0
        }
        fn len(&self, i: usize) -> f32 {
            self.hi[i] - self.lo[i]
        }
    }
    let part = |name: &str, pick: u8| -> Option<A> {
        let pi = model.parts.iter().position(|p| p.name == name)?;
        let bs: Vec<&Bx> = model.parts[pi].boxes.iter().filter(|b| b.turn == [0.0; 3]).collect();
        let span = |b: &Bx| (b.at, std::array::from_fn(|i| b.at[i] + b.size[i] as f32));
        let (lo, hi) = match pick {
            0 => span(bs.first()?),
            1 => span(bs.iter().min_by(|a, b| a.at[1].total_cmp(&b.at[1]))?),
            _ => bs.iter().map(|b| span(b)).reduce(|a, b| (std::array::from_fn(|i| a.0[i].min(b.0[i])), std::array::from_fn(|i| a.1[i].max(b.1[i]))))?,
        };
        Some(A { pi, lo, hi })
    };
    type Out = Vec<(usize, Bx, [u8; 3], usize)>;
    fn put(o: &mut Out, a: A, at: [f32; 3], size: [f32; 3], c: [u8; 3], s: usize) {
        let size = size.map(|v| v.round().max(1.0) as u32);
        o.push((a.pi, Bx { at, size, turn: [0.0; 3], uv: [0, 0] }, c, s));
    }
    // a plate turned about its middle, which is at `at`
    fn plate(o: &mut Out, a: A, at: [f32; 3], size: [f32; 3], turn: [f32; 3], c: [u8; 3], s: usize) {
        let size = size.map(|v| v.round().max(1.0));
        o.push((a.pi, Bx { at: std::array::from_fn(|i| at[i] - size[i] / 2.0), size: size.map(|v| v as u32), turn, uv: [0, 0] }, c, s));
    }
    // a band round `a` from height y, t high, m out from its box on every side (the shells are 1 out)
    fn wrap(o: &mut Out, a: A, y: f32, t: f32, m: f32, c: [u8; 3], s: usize) {
        let (w, d) = ((a.len(0) + 2.0 * m).round(), (a.len(2) + 2.0 * m).round());
        put(o, a, [a.mid(0) - w / 2.0, y, a.mid(2) - d / 2.0], [w, t, d], c, s);
    }
    let o = add;
    // the boxes' fronts face +z
    if let Some(s) = suit {
        let (band, visor) = (s.band, s.visor);
        let shell = if s.plates { TRIM } else { SUIT };
        match k {
            // a helmet round the whole head, muzzle and ears too, its corners stepped in, a visor before the face on a ring at the neck
            0 => {
                let (Some(h), Some(all)) = (part("head", 0), part("head", 2)) else { return };
                let (w, d) = ((all.len(0) + 2.0).round(), (all.len(2) + 2.0).round());
                let (x, z, y, tall) = (all.mid(0) - w / 2.0, all.mid(2) - d / 2.0, all.lo[1] - 0.6, (all.len(1) + 1.6).round());
                put(o, h, [x, y + 1.0, z], [w, tall - 2.0, d], cloth, shell);
                put(o, h, [x + 1.0, y + tall - 1.3, z + 1.0], [w - 2.0, 2.0, d - 2.0], cloth, shell);
                put(o, h, [x + 1.0, y - 0.4, z + 1.0], [w - 2.0, 2.0, d - 2.0], band, TRIM);
                let (vw, vh) = ((w * 0.7).round(), (tall * 0.45).round());
                let (vx, vy) = (all.mid(0) - vw / 2.0, y + tall * 0.36);
                put(o, h, [vx - 1.0, vy - 1.0, z + d - 0.7], [vw + 2.0, vh + 2.0, 1.0], if s.plates { cloth } else { band }, TRIM);
                put(o, h, [vx, vy, z + d - 0.3], [vw, vh, 1.0], visor, BRASS);
                match s.name {
                    // two round filters at the mouth
                    "storm suit" => for x in [all.mid(0) - vw / 2.0 - 0.3, all.mid(0) + vw / 2.0 - 2.7] {
                        put(o, h, [x, y + 0.7, z + d - 0.2], [3.0, 3.0, 2.0], band, TRIM);
                    },
                    // a sunshade, wide over the brow
                    "mirror suit" => {
                        put(o, h, [x - 2.0, y + tall + 0.9, z - 2.0], [w + 4.0, 1.0, d + 4.0], cloth, TRIM);
                        put(o, h, [x - 1.0, y + tall + 0.3, z - 1.0], [w + 2.0, 1.0, d + 2.0], band, TRIM);
                    }
                    // bolts beside its port
                    "hard suit" => for (x, y) in [(vx - 1.6, vy), (vx + vw + 0.6, vy), (vx - 1.6, vy + vh - 1.0), (vx + vw + 0.6, vy + vh - 1.0)] {
                        put(o, h, [x, y, z + d + 0.1], [1.0, 1.0, 1.0], visor, BRASS);
                    },
                    _ => {}
                }
            }
            // rings at the neck and the waist, a panel with its lamps on the chest, a band round each arm
            1 => {
                let (Some(b), Some(all)) = (part("body", 0), part("body", 2)) else { return };
                let w = (b.len(0) * 0.72).round();
                put(o, b, [b.mid(0) - w / 2.0, all.hi[1] - 0.6, b.mid(2) - (b.len(2) + 1.0) / 2.0], [w, 2.0, b.len(2) + 1.0], band, TRIM);
                wrap(o, all, b.lo[1] + 1.2, 2.0, 1.5, band, TRIM);
                let (pw, py, pz) = ((b.len(0) * 0.45).round(), b.lo[1] + b.len(1) * 0.5, all.hi[2] + 1.0);
                put(o, b, [b.mid(0) - pw / 2.0, py, pz], [pw, 4.0, 1.0], [70, 78, 88], TRIM);
                put(o, b, [b.mid(0) - pw / 2.0 + 0.7, py + 2.0, pz + 0.4], [1.0, 1.0, 1.0], visor, BRASS);
                put(o, b, [b.mid(0) + pw / 2.0 - 1.7, py + 2.0, pz + 0.4], [1.0, 1.0, 1.0], [90, 190, 130], BRASS);
                if s.name == "belt suit" {
                    // the lead apron and its mantle, both edged yellow
                    let w = b.len(0) + 3.0;
                    put(o, b, [b.mid(0) - w / 2.0, all.hi[1] - 3.4, all.mid(2) - (all.len(2) + 5.0) / 2.0], [w, 1.0, all.len(2) + 5.0], band, TRIM);
                    put(o, b, [b.mid(0) - w / 2.0, all.hi[1] - 2.6, all.mid(2) - (all.len(2) + 5.0) / 2.0], [w, 3.0, all.len(2) + 5.0], cloth, SUIT);
                }
                for arm in ["arm_l", "arm_r"] {
                    let (Some(a), Some(top)) = (part(arm, 2), part(arm, 0)) else { continue };
                    if s.plates {
                        // (a ball joint)
                        wrap(o, a, a.hi[1] - 3.0, 4.0, 1.7, cloth, TRIM);
                    }
                    wrap(o, top, top.lo[1] + top.len(1) * 0.45, 2.0, 1.4, band, TRIM);
                }
            }
            // a ring over each knee
            2 => for shin in ["shin_l", "shin_r"] {
                let Some(s) = part(shin, 0) else { continue };
                wrap(o, s, s.hi[1] - 2.4, 2.0, 1.4, band, TRIM);
            },
            // thick soles, a ring at the cuff
            3 => for shin in ["shin_l", "shin_r"] {
                let (Some(s), Some(f)) = (part(shin, 0), part(shin, 1)) else { continue };
                wrap(o, f, f.lo[1] - 1.6, 2.0, 1.7, [70, 78, 88], TRIM);
                wrap(o, s, s.lo[1] + (s.len(1) * 0.45).round() - 0.6, 1.0, 1.5, band, TRIM);
            },
            _ => {}
        }
        return;
    }
    match (k, stuff) {
        (0, _) => {
            let (Some(h), Some(all)) = (part("head", 0), part("head", 2)) else { return };
            let brim = h.lo[1] + (h.len(1) * 0.66).round() - 0.5;
            if stuff == 2 {
                wrap(o, h, brim, 1.0, 1.5, edge, rim);
                // the comb, two high; steel's under a plume
                put(o, h, [h.mid(0) - 1.0, all.hi[1] + 0.7, h.mid(2) - (h.len(2) + 1.0) / 2.0], [2.0, 1.0, h.len(2) + 1.0], edge, rim);
                let (l, up, red) = ((h.len(2) - 2.0).round(), if cloth == STEEL { 3.0 } else { 1.0 }, [148, 40, 36]);
                let (c, s) = if cloth == STEEL { (red, CORD) } else { (cloth, TRIM) };
                put(o, h, [h.mid(0) - 0.5, all.hi[1] + 1.6, h.mid(2) - l / 2.0 - 0.6], [1.0, up, l], c, s);
                // the guards: cheeks ahead of the ears, the neck behind, a boss at each temple
                let (foot, d) = (h.lo[1] + 1.0, (h.len(2) * 0.33).round());
                for (x, out) in [(h.lo[0] - 1.32, h.lo[0] - 2.2), (h.hi[0] + 0.32, h.hi[0] + 1.2)] {
                    put(o, h, [x, foot, h.hi[2] - d + 0.4], [1.0, brim - foot + 0.4, d], cloth, 2);
                    put(o, h, [out, brim - 0.8, h.mid(2) - 1.5], [1.0, 3.0, 3.0], brass, BRASS);
                }
                put(o, h, [h.lo[0] - 0.5, foot, h.lo[2] - 1.35], [h.len(0) + 1.0, brim - foot + 0.4, 1.0], cloth, 2);
                put(o, h, [h.lo[0] - 1.0, foot - 1.2, h.lo[2] - 2.1], [h.len(0) + 2.0, 2.0, 1.0], edge, rim);
                if cloth == LUNAR {
                    // the visor, from the brim to the chin
                    wrap(o, h, brim + 1.1, 1.0, 1.65, cloth, TRIM);
                    put(o, h, [h.lo[0] + 0.5, foot, h.hi[2] + 0.9], [h.len(0) - 1.0, brim - foot, 1.0], brass, BRASS);
                } else if heavy {
                    wrap(o, h, brim + 1.1, 1.0, 1.65, cloth, TRIM);
                    put(o, h, [h.mid(0) - 1.0, brim - 2.4, h.hi[2] + 0.75], [2.0, 3.0, 1.0], edge, rim);
                }
            } else {
                let w = (h.len(0) * 0.8).round();
                put(o, h, [h.mid(0) - w / 2.0, brim, h.hi[2] - 2.0], [w, 1.0, 5.0], cloth, stuff);
                if stuff == 1 {
                    wrap(o, h, brim + 0.7, 1.0, 1.2, strap, STRAP);
                }
            }
        }
        (1, _) => {
            let (Some(b), Some(all)) = (part("body", 0), part("body", 2)) else { return };
            let (cx, cz) = (b.mid(0), b.mid(2));
            // round every body box at the hips (an orangutan's belly too, not a mandrill's tail higher up); a quarter pixel
            // forward: square on the hips, its back met the trousers' in one plane
            let hips = model.parts[b.pi].boxes.iter().filter(|x| x.turn == [0.0; 3] && x.at[1] <= b.lo[1] + 0.5 && x.at[1] + x.size[1] as f32 >= b.lo[1] + 0.5);
            let hips = hips.fold(b, |a, x| A { pi: a.pi, lo: std::array::from_fn(|i| a.lo[i].min(x.at[i])), hi: std::array::from_fn(|i| a.hi[i].max(x.at[i] + x.size[i] as f32)) });
            let belt = |o: &mut Out| {
                let mut b2 = hips;
                b2.lo[2] += 0.25;
                b2.hi[2] += 0.25;
                wrap(o, b2, b.lo[1] - 0.6, 2.0, 1.4, strap, STRAP);
                put(o, b, [hips.mid(0) - 1.5, b.lo[1] - 0.9, hips.hi[2] + 1.35], [3.0, 3.0, 1.0], brass, BRASS);
            };
            // a ridge, a belly plate or laces down the front only where no box (an orangutan's belly and chest) stands out of it
            let flat = all.hi[2] <= b.hi[2] + 0.5;
            if stuff == 2 {
                let w = (b.len(0) * 0.75).round();
                put(o, b, [cx - w / 2.0, all.hi[1] - 0.4, cz - (b.len(2) + 1.0) / 2.0], [w, 2.0, b.len(2) + 1.0], edge, rim);
                belt(o);
                if flat {
                    // two breast plates, each turned back to its side, a keel between; lames down to the belt
                    let (w, tall) = ((b.len(0) * 0.5).round(), (b.len(1) * 0.5).round());
                    let y = b.hi[1] - tall / 2.0 - 0.5;
                    for s in [-1.0, 1.0] {
                        plate(o, b, [cx + s * w * 0.48, y, b.hi[2] + 1.2], [w, tall, 1.0], [0.0, 9.0 * s, 0.0], cloth, 2);
                    }
                    put(o, b, [cx - 0.5, y - tall / 2.0, b.hi[2] + 1.45], [1.0, tall, 1.0], edge, rim);
                    let (from, to) = (b.lo[1] + 1.2, y - tall / 2.0);
                    for i in 0..((to - from) / 2.0).round().max(1.0) as u32 {
                        put(o, b, [b.lo[0] + 0.5, from + 2.0 * i as f32, b.hi[2] + 0.6 + 0.16 * (i % 3) as f32], [b.len(0) - 1.0, 2.0, 1.0], cloth, TRIM);
                    }
                }
                if heavy {
                    // a lame under the belt, over the hips
                    let mut low = hips;
                    low.lo[2] += 0.25;
                    low.hi[2] += 0.25;
                    wrap(o, low, b.lo[1] - 2.3, 2.0, 1.75, cloth, TRIM);
                }
                for fore in ["fore_l", "fore_r"] {
                    let Some(f) = part(fore, 0) else { continue };
                    // a forearm plate, its cuff at the elbow
                    let tall = (f.len(1) * 0.6).round();
                    wrap(o, f, f.lo[1] - 0.5, tall, 1.0, cloth, 2);
                    wrap(o, f, f.lo[1] - 0.5 + tall - 0.6, 1.0, 1.5, edge, rim);
                }
                for arm in ["arm_l", "arm_r"] {
                    let Some(a) = part(arm, 2) else { continue };
                    let grow = if heavy { 5.0 } else { 4.0 };
                    let (w, d) = ((a.len(0) + grow).round(), (a.len(2) + grow).round());
                    let at = |w: f32, y: f32, d: f32| [a.mid(0) - w / 2.0, y, a.mid(2) - d / 2.0];
                    put(o, a, at(w, a.hi[1] - 1.4, d), [w, 3.0, d], edge, rim);
                    put(o, a, at(w - 2.0, a.hi[1] + 1.1, d - 2.0), [w - 2.0, 1.0, d - 2.0], cloth, TRIM);
                    put(o, a, at(w - 1.0, a.hi[1] - 3.4, d - 1.0), [w - 1.0, 2.0, d - 1.0], cloth, 2);
                    if heavy {
                        put(o, a, at(w - 2.0, a.hi[1] - 5.2, d - 2.0), [w - 2.0, 2.0, d - 2.0], cloth, 2);
                    }
                    put(o, a, [a.mid(0) - 1.0, a.hi[1] - 1.8, a.mid(2) + d / 2.0 - 0.3], [2.0, 2.0, 1.0], brass, BRASS);
                }
            } else if stuff == 1 {
                let w = (b.len(0) * 0.65).round();
                put(o, b, [cx - w / 2.0, all.hi[1] - 0.6, cz - (b.len(2) + 1.0) / 2.0], [w, 2.0, b.len(2) + 1.0], cloth, 1);
                belt(o);
                if flat {
                    put(o, b, [cx - 1.0, b.lo[1] + b.len(1) * 0.45, b.hi[2] + 1.1], [2.0, b.len(1) * 0.5, 1.0], cord, CORD);
                }
                for arm in ["arm_l", "arm_r"] {
                    let Some(a) = part(arm, 2) else { continue };
                    wrap(o, a, a.hi[1] - 1.4, 2.0, 1.5, cloth, 1);
                }
            } else {
                let w = (b.len(0) * 0.65).round();
                put(o, b, [cx - w / 2.0, all.hi[1] - 0.6, cz - (b.len(2) + 1.0) / 2.0], [w, 2.0, b.len(2) + 1.0], cord, CORD);
                wrap(o, b, b.lo[1] + 1.4, 1.0, 1.4, cord, CORD);
            }
        }
        (2, _) => {
            for (leg, shin) in [("leg_l", "shin_l"), ("leg_r", "shin_r")] {
                let (Some(l), Some(s)) = (part(leg, 0), part(shin, 0)) else { continue };
                if stuff == 2 {
                    let w = (l.len(0) + 1.0).round();
                    put(o, l, [l.mid(0) - w / 2.0, l.lo[1] - 1.6, l.hi[2] + 0.9], [w, 6.0, 1.0], cloth, TRIM);
                    if heavy {
                        // (the right's a shade further in: between a gorilla's close legs the two inner plates met in a plane)
                        let e = if leg == "leg_r" { 0.15 } else { 0.0 };
                        put(o, l, [l.lo[0] - 1.63 + e, l.lo[1] - 1.2, l.lo[2]], [1.0, 5.0, l.len(2)], cloth, TRIM);
                        put(o, l, [l.hi[0] + 0.63 - e, l.lo[1] - 1.2, l.lo[2]], [1.0, 5.0, l.len(2)], cloth, TRIM);
                    }
                    put(o, s, [s.lo[0], s.hi[1] - 3.8, s.hi[2] + 1.1], [s.len(0), 3.0, 1.0], cloth, TRIM);
                    // the knee: a square on its corner over the plate, a boss on it
                    plate(o, s, [s.mid(0), s.hi[1] - 1.8, s.hi[2] + 2.2], [4.0, 4.0, 1.0], [0.0, 0.0, 45.0], edge, rim);
                    put(o, s, [s.mid(0) - 1.0, s.hi[1] - 2.8, s.hi[2] + 2.0], [2.0, 2.0, 1.0], brass, BRASS);
                } else {
                    if stuff == 1 {
                        put(o, s, [s.lo[0] + 0.5, s.hi[1] - 2.6, s.hi[2] + 1.1], [s.len(0) - 1.0, 3.0, 1.0], strap, STRAP);
                    }
                    let (c, m) = if stuff == 1 { (cloth, 1) } else { (cord, CORD) };
                    wrap(o, s, s.lo[1] + (s.len(1) * 0.45).round() - 0.4, 1.0, 1.4, c, m);
                }
            }
        }
        (3, _) => {
            for shin in ["shin_l", "shin_r"] {
                let (Some(s), Some(f)) = (part(shin, 0), part(shin, 1)) else { continue };
                let top = s.lo[1] + (s.len(1) * 0.45).round() - 0.6;
                if stuff == 2 {
                    let w = (f.len(0) + 3.0).round();
                    put(o, f, [f.mid(0) - w / 2.0, f.lo[1] - 1.3, f.hi[2] - 1.4], [w, 2.0, 3.0], edge, rim);
                    put(o, f, [f.mid(0) - w / 2.0 + 0.15, f.lo[1] - 1.2, f.hi[2] - 3.7], [w, 4.0, 3.0], cloth, TRIM);
                    wrap(o, f, f.lo[1] - 1.6, 1.0, 1.7, strap, STRAP);
                    wrap(o, s, top, 1.0, 1.5, edge, rim);
                } else {
                    wrap(o, f, f.lo[1] - 1.6, 1.0, 1.6, strap, STRAP);
                    if stuff == 1 {
                        put(o, f, [f.mid(0) - 1.0, f.lo[1] - 0.4, f.hi[2] + 1.1], [2.0, 3.0, 1.0], cord, CORD);
                        wrap(o, s, top, 1.0, 1.5, cloth, 1);
                    } else {
                        wrap(o, f, f.lo[1] + 1.0, 1.0, 1.3, cord, CORD);
                    }
                }
            }
        }
        _ => {}
    }
}

/// A pack's two straps: over each shoulder and down the chest in short lengths, each just proud of whatever the look and what
/// it wears (`add`) have there, so they lie on an orangutan's belly and on a breast plate alike.
fn straps(model: &engine::models::Model, add: &mut Vec<(usize, engine::models::Bx, [u8; 3], usize)>) {
    use engine::models::Bx;
    let Some(pi) = model.parts.iter().position(|p| p.name == "body") else { return };
    let Some(b) = model.parts[pi].boxes.first().cloned() else { return };
    let boxes: Vec<Bx> = model.parts[pi].boxes.iter().chain(add.iter().filter(|a| a.0 == pi).map(|a| &a.1)).cloned().collect();
    let (w, tall) = (b.size[0] as f32, b.size[1] as f32);
    // the furthest any box reaches along `ax` (up or ahead) within a strap's width and `lo..hi` on the other axis
    // (a turned box by the points of its faces, a pixel apart)
    let points: Vec<Vec3> = boxes.iter().filter(|q| q.turn != [0.0; 3]).flat_map(|q| {
        let (m, s) = (q.frame(), q.size);
        let on = |v: u32, n: u32| v == 0 || v == n;
        (0..=s[0]).flat_map(move |x| (0..=s[1]).flat_map(move |y| (0..=s[2]).map(move |z| [x, y, z]))).filter(move |p| on(p[0], s[0]) || on(p[1], s[1]) || on(p[2], s[2])).map(move |p| m.transform_point3(Vec3::from(p.map(|v| v as f32))) * BOX_PX)
    }).collect();
    let reach = |x: f32, ax: usize, lo: f32, hi: f32| {
        let o = 3 - ax;
        let there = |q: &&Bx| q.turn == [0.0; 3] && q.at[0] < x + 2.0 && q.at[0] + q.size[0] as f32 > x && q.at[o] < hi && q.at[o] + q.size[o] as f32 > lo;
        let level = boxes.iter().filter(there).map(|q| q.at[ax] + q.size[ax] as f32).fold(f32::MIN, f32::max);
        points.iter().filter(|p| p.x >= x && p.x <= x + 2.0 && p[o] >= lo && p[o] <= hi).map(|p| p[ax]).fold(level, f32::max)
    };
    let sloped = !points.is_empty();
    let strap = [96, 62, 38];
    let mut put = |at: [f32; 3], size: [u32; 3], c: [u8; 3], s: usize| add.push((pi, Bx { at, size, turn: [0.0; 3], uv: [0, 0] }, c, s));
    for x in [b.at[0] + (w * 0.14).round(), b.at[0] + w - (w * 0.14).round() - 2.0] {
        // down the chest in three lengths, the middle one with its buckle
        // (on a sloping chest in shorter ones)
        let (len, n) = if sloped { (2.0, (tall * 0.36).round() as usize) } else { ((tall * 0.24).round().max(2.0), 3) };
        for i in 0..n {
            let y = b.at[1] + tall - len * (i + 1) as f32;
            let z = reach(x, 2, y, y + len).max(b.at[2]) - 0.35;
            put([x, y, z], [2, len as u32, 1], strap, STRAP);
            if i == n / 2 {
                put([x - 0.5, y + 0.6, z + 0.45], [3, 2, 1], [200, 150, 58], BRASS);
            }
        }
        // and over the shoulder, back to the pack
        let top = reach(x, 1, b.at[2], b.at[2] + b.size[2] as f32).max(b.at[1] + tall);
        if !sloped {
            put([x, top - 0.35, b.at[2] - 0.4], [2, 1, b.size[2] + 1], strap, STRAP);
            continue;
        }
        // (a sloping shoulder: step by step up its front, over it and down its back)
        let (mut z, mut was) = (b.at[2] - 3.0, None::<f32>);
        while z < b.at[2] + b.size[2] as f32 + 4.0 {
            let up = reach(x, 1, z, z + 1.0);
            if up > b.at[1] + tall * 0.6 {
                let low = was.map_or(up, |w| w.min(up)) - 0.6;
                put([x, low, z], [2, ((up - low) + 0.6).ceil() as u32, 1], strap, STRAP);
                was = Some(up);
            }
            z += 1.0;
        }
    }
}

/// Painted pixels a voxel of a part.
const BOX_PX: f32 = engine::models::VOXEL / engine::models::PIXEL;

/// The back of a look: its body's rearmost point about its middle (no tail, no trim), in the body's own voxels, and the foot of
/// its trunk: where a pack hangs.
fn back_of(m: &engine::models::Model) -> Option<(usize, Vec3)> {
    let i = m.parts.iter().position(|p| p.name == "body")?;
    let b = m.parts[i].boxes.first()?;
    let (lo, hi) = (b.at[1] + b.size[1] as f32 * 0.3, b.at[1] + b.size[1] as f32);
    let wide = m.parts[i].boxes.iter().filter(|q| q.size[0] >= 6 && q.at[1] < hi && q.at[1] + q.size[1] as f32 > lo);
    let z = wide.map(|q| q.at[2]).fold(b.at[2], f32::min);
    Some((i, Vec3::new(b.at[0] + b.size[0] as f32 * 0.5, b.at[1], z) / BOX_PX))
}

/// A pack's model (its cell's metres) onto the back of a figure: from the pack's frame to its body part's voxels, its flap
/// behind, `PACK_M` times its size as an item, `grow` voxels a metre of the figure as drawn.
fn pack_on(pack: &Loaded, at: Vec3, voxels_a_metre: f32) -> Mat4 {
    let [lo, hi] = pack.bounds;
    let s = pack.model.item.unwrap_or(engine::models::ITEM_M) * PACK_M * voxels_a_metre;
    // (its straps' side, low z in its file, to the back)
    Mat4::from_translation(at) * Mat4::from_rotation_y(std::f32::consts::PI) * Mat4::from_scale(Vec3::splat(s)) * Mat4::from_translation(-Vec3::new((lo.x + hi.x) * 0.5, lo.y, lo.z))
}
const PACK_M: f32 = 1.15;

/// How a figure holds item `l`: from the item's cell to the fist's frame in metres (x to the figure's left, y up out of the
/// fist, z ahead), at `HELD_M` times its size. A tool, a torch or anything long by its handle, its head ahead; a gun or a drill
/// along the arm; a bucket hung under the hand; a lump or a block on the palm. `side` 0 the right hand; at a `swing`'s peak a tool
/// stands straight over the hand and strikes ahead.
fn in_fist(l: &Loaded, side: usize, swing: f32) -> Mat4 {
    let name = l.name.as_str();
    let c = Vec3::splat(0.5);
    let about = |r: Mat4| Mat4::from_translation(c) * r * Mat4::from_translation(-c);
    let quarter = std::f32::consts::FRAC_PI_2;
    let turn = if l.name.starts_with(HELD) {
        about(Mat4::from_rotation_y(0.5))
    } else if vessel(name) {
        Mat4::IDENTITY
    } else if tool_turn(name) != Mat4::IDENTITY {
        about(Mat4::from_rotation_y(-quarter))
    } else {
        Mat4::IDENTITY
    };
    let x = turn * l.held();
    let [a, b] = l.bounds;
    let corners = (0..8).map(|k| x.transform_point3(Vec3::new(if k & 1 == 0 { a.x } else { b.x }, if k & 2 == 0 { a.y } else { b.y }, if k & 4 == 0 { a.z } else { b.z })));
    let [lo, hi] = corners.fold([Vec3::MAX, Vec3::MIN], |[p, q], v| [p.min(v), q.max(v)]);
    let (mid, d) = ((lo + hi) * 0.5, hi - lo);
    let s = l.hand_m() * HELD_M;
    let (grip, lean) = if barrelled(name) {
        // (the hand at its back end, under it)
        (Vec3::new(mid.x, lo.y + d.y * 0.35, lo.z + d.z * 0.25), 0.0)
    } else if vessel(name) {
        (Vec3::new(mid.x, hi.y, mid.z), 0.0)
    } else if d.y > 1.5 * d.x.min(d.z) && d.y > 0.45 {
        (Vec3::new(mid.x, lo.y + d.y * 0.24, mid.z), LEAN_OUT * (1.0 - swing))
    } else {
        (Vec3::new(mid.x, lo.y, mid.z) - Vec3::Y * (PALM / s), 0.0)
    };
    Mat4::from_rotation_z(if side == 0 { lean } else { -lean }) * Mat4::from_scale(Vec3::splat(s)) * Mat4::from_translation(-grip) * x
}
/// An item in a figure's hand, times its own size: seen from the camera's 4 m behind.
const HELD_M: f32 = 1.2;
/// How far over the fist's middle a thing on the palm rests, m.
const PALM: f32 = 0.07;
/// How far a held thing tips ahead in the fist at a swing's peak, radians.
const CHOP: f32 = 0.9;
/// How far a tool or a torch leans out from the body, radians: seen past the shoulder from behind, while the arm hangs close.
const LEAN_OUT: f32 = 0.6;

/// A worn pixel's colour (2026-12-17): `stuff`'s material in `base` through a ramp from a cool shadow to a warm light (metal
/// lighter), lit by its face (0 top, 1 bottom, 2 a side, 3 the front or back), lighter up each side; metal with a
/// shine down a quarter of its width, a lit upper edge and riveted corners, leather mottled with a stitched edge, fibre woven with soft folds.
#[allow(clippy::too_many_arguments)]
fn worn_px(stuff: usize, base: [u8; 3], face: usize, fx: u32, fw: u32, fy: u32, fh: u32, n: u32) -> [u8; 3] {
    let metal = matches!(stuff, 2 | BRASS | TRIM);
    let side = face >= 2;
    let nf = n as f32 - 3.0;
    let mut v = [0.84, 0.3, 0.5, 0.6][face] + if side { 0.16 * (0.5 - fy as f32 / fh.max(2) as f32) } else { 0.0 };
    let edge_x = fx == 0 || fx + 1 >= fw;
    if metal {
        v += nf * 0.006 + if stuff == TRIM { 0.03 } else { 0.0 };
        if stuff != BRASS && side && fw >= 6 && fh >= 4 && (fx == 1 || fx + 2 == fw) && (fy == 1 || fy + 2 == fh) {
            v += 0.24; // a rivet in each corner of a plate
        } else if side && fw >= 4 && fx == fw / 4 {
            v += 0.17;
        } else if side && fw >= 8 && fx == fw / 4 + 1 {
            v += 0.08;
        }
        if side && fy == 0 {
            v += 0.14;
        } else if side && fy + 1 == fh && fh > 2 {
            v -= 0.2;
        } else if edge_x && fw > 2 {
            v -= 0.1;
        }
    } else if stuff == 1 || stuff == STRAP {
        v += nf * 0.025;
        // (stitched down the edges of the front's and back's large panels only: on every face it was busy)
        let stitch = stuff == 1 && face == 3 && fw >= 7 && fh >= 6 && (fx == 1 || fx + 2 == fw) && fy % 2 == 1 && fy + 1 < fh;
        if stitch {
            return [178, 152, 112];
        }
        if side && (fy + 1 == fh || edge_x) {
            v -= 0.12;
        } else if side && fy == 0 {
            v += 0.08;
        }
    } else if stuff == SUIT {
        // thick cloth over a bladder: smooth, tucked in every few rows, a seam down its edges
        v += nf * 0.012;
        if side && fh > 4 && fy % 5 == 4 {
            v -= 0.11;
        } else if side && fh > 4 && fy % 5 == 0 {
            v += 0.05;
        } else if side && edge_x {
            v -= 0.07;
        }
    } else {
        v += if (fx + fy).is_multiple_of(2) { 0.03 } else { -0.03 };
        if stuff == CORD {
            v += if (fx + fy).is_multiple_of(3) { 0.1 } else { -0.04 };
        } else if side && fy % 5 == 4 && !(fx + fy / 5).is_multiple_of(3) {
            v -= 0.07;
        } else if side && edge_x {
            v -= 0.06;
        } else if side && fy + 1 == fh {
            v -= 0.1;
        }
    }
    ramp(base, v, metal)
}

/// `base` at shade `v` (0 to 1, `base` at 0.55): from a cool shadow up to a warm light, metal's further.
fn ramp(base: [u8; 3], v: f32, metal: bool) -> [u8; 3] {
    let v = v.clamp(0.0, 1.0);
    let b = base.map(|c| c as f32);
    let dark = [b[0] * 0.26 + 8.0, b[1] * 0.28 + 10.0, b[2] * 0.32 + 22.0];
    let reach = if metal { 0.6 } else { 0.42 };
    let light = [b[0] + (255.0 - b[0]) * reach + 6.0, b[1] + (255.0 - b[1]) * reach + 2.0, b[2] + (255.0 - b[2]) * reach - 8.0];
    std::array::from_fn(|i| {
        let c = if v < 0.55 { dark[i] + (b[i] - dark[i]) * v / 0.55 } else { b[i] + (light[i] - b[i]) * (v - 0.55) / 0.45 };
        c.clamp(0.0, 255.0) as u8
    })
}

/// In-hand display at lower right (ADR 0115): the item or block by name (a block as its painted cube when no model has
/// its name), or `None` for the bare `FIGURE` arm; `swing` 0 rest to 1 peak.
#[derive(Clone, Copy, Debug)]
pub struct Hand<'a> {
    pub item: Option<&'a str>,
    pub swing: f32,
    /// The action whose swing this is (a place pushes, a strike chops quick, ...; `engine::hand::Swing`).
    pub kind: engine::hand::Swing,
    /// lifted to the mouth, eating (0 not, 1 there; `play::mouth`)
    pub mouth: f32,
    /// the offhand's item (ADR 0321): drawn in the left hand, still, when it has a model
    pub off: Option<&'a str>,
    /// The walk's steps: their phase (radians, the body's) and pace (0 standing, past 1 running), for the hand's
    /// own bob; and the clock's seconds for the resting breath (2026-12-06).
    pub gait: (f64, f64),
    pub t: f64,
    /// The look's lag on the hand, (side, up) metres in the eye's frame: it trails a flick of the mouse.
    pub sway: [f32; 2],
    /// How much of its bob, sway, roll and resting breath the hand shows: the "Head bob and sway" setting's share,
    /// 0 to 1 (the swing is its own and is never scaled).
    pub bob: f32,
}

/// A tool in hand turned a quarter about its cell's up, head (+x) ahead as held to strike (bug 2026-11-26_15-03-34);
/// only tools whose head runs across the stick (pick, axe, hammer): flat blades stay. How strong a furnace's light is
/// at heat `c` (C): a third at 300 and under, twice from 1500 (ADR 0276).
fn glow_strength(c: f32) -> f32 {
    1.0 / 3.0 + (2.0 - 1.0 / 3.0) * ((c - 300.0) / 1200.0).clamp(0.0, 1.0)
}

/// Where a tool is held, right and down of the eye (m), and any other item; further out than before to clear the
/// middle of the view (the developer, 2026-12-01: "a small bit more to the side")
const TOOL_HOLD: (f64, f64) = (0.60, 0.56);
const ITEM_HOLD: (f64, f64) = (0.50, 0.36);

/// How large an item of `hand` m stands in the first person's hand, m.
fn in_hand(hand: f64, tool: bool) -> f64 {
    let s = hand * IN_HAND;
    if tool { s.min(TOOL_MOST) } else { s }
}

/// The part of a bucket's model that is its water.
const WATER: &str = "water";
/// How far a bucket in hand tips its mouth to the eye, degrees: level, the rim hid all but a full one's water.
const VESSEL_TIP: f32 = 40.0;

/// Whether the model `name` is a bucket's, empty or at any fill (`stack_name`).
fn vessel(name: &str) -> bool {
    let items = &engine::items::ITEMS;
    let name = name.trim_end_matches([' ', '1', '2', '3']);
    // (a steel bucket's full model, "steel bucket of water", is no item row: the bucket it is of)
    [name, name.split_once(" of ").map_or(name, |x| x.0)].iter().any(|n| items.named(n).and_then(|i| items.get(i)).is_some_and(|d| d.full.is_some() || d.melts.is_some()))
}

/// The grapple gun with its hook out, the hook, and a metre of its rope (ADR 0402; both along +z).
pub const FIRED: &str = "grapple gun fired";
const HOOK: &str = "grapple hook";
const ROPE: &str = "grapple rope";
const LINE: &str = "power line";

/// An item held as a gun is, its barrel to +x: the grapple gun, the steam drill, the battery tools.
fn barrelled(item: &str) -> bool {
    let items = &engine::items::ITEMS;
    item == FIRED || items.named(item).and_then(|i| items.get(i)).is_some_and(|d| d.grapple || d.tool.as_ref().is_some_and(|t| t.powered()))
}

fn tool_turn(item: &str) -> Mat4 {
    let items = &engine::items::ITEMS;
    let c = Vec3::splat(0.5);
    if vessel(item) {
        return Mat4::from_translation(c) * Mat4::from_rotation_x(VESSEL_TIP.to_radians()) * Mat4::from_translation(-c);
    }
    let kind = items.named(item).and_then(|i| items.get(i)).and_then(|d| d.tool.as_ref()).and_then(|t| t.kind.as_deref());
    if !barrelled(item) && !matches!(kind, Some("pick" | "axe" | "hammer")) {
        return Mat4::IDENTITY;
    }
    Mat4::from_translation(c) * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2) * Mat4::from_translation(-c)
}

/// A held block's turn about its middle (degrees: yaw about up, then pitch about right), so its top and two sides
/// show as the hotbar's cube does. Its painted cube is centred at the middle of its cell (2026-12-06).
fn block_turn(yaw: f64, pitch: f64) -> Mat4 {
    let c = Vec3::splat(0.5);
    Mat4::from_translation(c) * Mat4::from_rotation_x(pitch.to_radians() as f32) * Mat4::from_rotation_y(yaw.to_radians() as f32) * Mat4::from_translation(-c)
}

/// The figure's part shown as the bare arm (ape.toml's `arm_r`), with any part hung from it.
const ARM: &str = "arm_r";
/// The part whose end is the right hand: the forearm under `ARM` where the figure has one (ADR 0253), else the arm.
const FORE: &str = "fore_r";
fn hand_part(m: &engine::models::Model) -> Option<usize> {
    m.parts.iter().position(|p| p.name == FORE).or_else(|| m.parts.iter().position(|p| p.name == ARM))
}
/// The left hand's part, as `hand_part`'s right: the forearm `fore_l`, else the arm `arm_l`.
fn left_hand_part(m: &engine::models::Model) -> Option<usize> {
    m.parts.iter().position(|p| p.name == "fore_l").or_else(|| m.parts.iter().position(|p| p.name == "arm_l"))
}
/// The model the inventory shows large, standing, and the pixels of its picture and of a slot's.
pub const FIGURE: &str = "ape";

/// A tool lying in a pile is drawn this many times its item size, so it is found in the grass (the developer's
/// call of 2026-11-14: "make dropped tools larger"); in hand and in slots it keeps its size. A footprint that
/// would then reach past its cell is shrunk to fit it (`Lying::fit`, `piles::lay`).
pub const TOOL_LYING: f32 = 2.0;
/// A loose entity item is enlarged a little so it reads clearly against the ground.
const PICKUP_SCALE: f32 = 1.35;
pub const FIGURE_PX: u16 = 176;
pub const ICON_PX: u16 = 40;

/// A quad as `vs_model` reads it: corner x | y << 6 | z << 12 | dir << 18; w | h << 6; rgba8.
pub fn pack(q: &Quad, rgb: [u8; 3]) -> [u32; 4] {
    [
        q.at[0] as u32 | (q.at[1] as u32) << 6 | (q.at[2] as u32) << 12 | (q.dir as u32) << 18,
        q.w as u32 | (q.h as u32) << 6,
        u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 255]),
        0,
    ]
}

/// Takes the pixels off a placed machine's boxes that lie wholly inside another box of the same part, which moves with it: no eye
/// sees them. A box whose rest would take more quads (calm ones, cut up) keeps all. `sift`: each quad's pixels are held only against the
/// boxes it comes near (without, against all of them: the slow way, for the test). Box by box on `threads` threads.
fn bury(models: &mut [&mut Loaded], sift: bool, threads: usize) {
    let hides: Vec<Hides> = models.iter().map(|l| hides(l)).collect();
    let mut open: Vec<Vec<Option<Vec<[u32; 4]>>>> = models.iter().map(|l| vec![None; l.boxes.len()]).collect();
    let boxes = models.iter().zip(&hides).zip(&mut open).flat_map(|((l, h), o)| o.iter_mut().enumerate().map(move |(k, o)| (&**l, h, k, o)));
    across(boxes, threads, |(l, h, k, o)| *o = open_pixels(l, h, k, sift));
    for (l, open) in models.iter_mut().zip(open) {
        let n = l.model.parts.len();
        for (q, o) in l.quads[n..].iter_mut().zip(open) {
            if let Some(o) = o {
                *q = o;
            }
        }
    }
}

/// Of each box of a model: its size when it is whole, and the way into its own frame (none for a flat one).
type Hides = (Vec<Option<Vec3>>, Vec<Option<Mat4>>);

fn hides(l: &Loaded) -> Hides {
    let n = l.model.parts.len();
    // each box's size when it is whole, a full painted face on all six sides: only such a one hides what is in it
    let whole: Vec<Option<Vec3>> = l.quads[n..]
        .iter()
        .map(|qs| {
            let (mut hi, mut area) = ([0u32; 3], 0);
            for q in qs {
                let a = (q[0] >> 18 & 7) as usize / 2;
                let mut ext = [1; 3];
                (ext[(a + 1) % 3], ext[(a + 2) % 3]) = (q[1] & 63, q[1] >> 6 & 63);
                hi = [0, 1, 2].map(|k| hi[k].max((q[0] >> (6 * k) & 63) + ext[k]));
                area += ext[(a + 1) % 3] * ext[(a + 2) % 3];
            }
            (area > 0 && area == 2 * (hi[0] * hi[1] + hi[1] * hi[2] + hi[2] * hi[0])).then(|| Vec3::from(hi.map(|v| v as f32)))
        })
        .collect();
    let back: Vec<Option<Mat4>> = l.boxes.iter().map(|(_, f)| (f.determinant().abs() > 1e-9).then(|| f.inverse())).collect();
    (whole, back)
}

/// The quads left of box `k` of a model without its buried pixels (`bury`); none where it keeps all.
fn open_pixels(l: &Loaded, (whole, back): &Hides, k: usize, sift: bool) -> Option<Vec<[u32; 4]>> {
    // (a tool's and a liquid's boxes move apart, as `lay_as` has it)
    let apart = moves_apart(&l.name);
    let n = l.model.parts.len();
    let lone = |p: usize| apart || [WATER, "steam"].contains(&l.model.parts[p].name.as_str());
    let (part, f) = l.boxes[k];
    if lone(part) {
        return None;
    }
    let (lo, up) = l.quads[n + k].iter().map(span).fold((Vec3::MAX, Vec3::MIN), |(lo, up), s| (lo.min(s.0), up.max(s.1)));
    let over: Vec<(Mat4, Vec3)> = (0..l.boxes.len()).filter(|&j| j != k && l.boxes[j].0 == part).filter_map(|j| Some((back[j]? * f, whole[j]?))).filter(|(m, hi)| !sift || touches(m, *hi, lo, up)).collect();
    let mut open = Vec::new();
    for q in &l.quads[n + k] {
        let (dir, rgba) = ((q[0] >> 18 & 7) as usize, q[2].to_le_bytes());
        let a = dir / 2;
        let (lo, up) = span(q);
        let near: Vec<&(Mat4, Vec3)> = over.iter().filter(|(m, hi)| !sift || touches(m, *hi, lo, up)).collect();
        for (i, j) in (0..q[1] >> 6 & 63).flat_map(|j| (0..q[1] & 63).map(move |i| (i, j))) {
            let mut at = [q[0] & 63, q[0] >> 6 & 63, q[0] >> 12 & 63];
            at[(a + 1) % 3] += i;
            at[(a + 2) % 3] += j;
            // (its four corners, a hair before its face: a box is convex, so with them in it the pixel is)
            let corner = |c: usize| {
                let mut p = Vec3::from(at.map(|v| v as f32));
                p[a] += if dir % 2 == 0 { 1.01 } else { -0.01 };
                p[(a + 1) % 3] += [0.01, 0.99][c & 1];
                p[(a + 2) % 3] += [0.01, 0.99][c >> 1];
                p
            };
            let hidden = near.iter().any(|(m, hi)| (0..4).all(|c| { let p = m.transform_point3(corner(c)); p.cmpge(Vec3::ZERO).all() && p.cmple(*hi).all() }));
            if !hidden {
                open.push((Quad { at: at.map(|v| v as u8), dir: dir as u8, w: 1, h: 1, colour: 0 }, [rgba[0], rgba[1], rgba[2]]));
            }
        }
    }
    let open = engine::models::Bx::merged(open);
    (open.len() < l.quads[n + k].len()).then(|| open.iter().map(|(q, c)| pack(q, *c)).collect())
}

/// Where the pixels of a painted box's quad are looked for in other boxes (`bury`): from and to, a hair before its face.
fn span(q: &[u32; 4]) -> (Vec3, Vec3) {
    let dir = (q[0] >> 18 & 7) as usize;
    let a = dir / 2;
    let mut lo = Vec3::new((q[0] & 63) as f32, (q[0] >> 6 & 63) as f32, (q[0] >> 12 & 63) as f32);
    lo[a] += if dir % 2 == 0 { 1.01 } else { -0.01 };
    let mut up = lo;
    up[(a + 1) % 3] += (q[1] & 63) as f32;
    up[(a + 2) % 3] += (q[1] >> 6 & 63) as f32;
    (lo, up)
}

/// Whether what lies from `lo` to `up` may reach into the box from zero to `hi` that `m` leads to: no when it is all to one side of it.
fn touches(m: &Mat4, hi: Vec3, lo: Vec3, up: Vec3) -> bool {
    let (mid, half) = (m.transform_point3((lo + up) * 0.5), (up - lo) * 0.5);
    let reach = m.x_axis.truncate().abs() * half.x + m.y_axis.truncate().abs() * half.y + m.z_axis.truncate().abs() * half.z + 1e-3;
    (mid + reach).cmpge(Vec3::ZERO).all() && (mid - reach).cmple(hi).all()
}

/// Placed machines' models made light to draw: no buried pixels, and their quads for far off. On `threads` threads, as at the start the
/// game shows no machine before it is done, box by box, as one ship's nose has a quarter of the work.
fn lighten(mut models: Vec<&mut Loaded>, threads: usize) {
    bury(&mut models, true, threads);
    let quads = models.into_iter().flat_map(|l| {
        let n = l.model.parts.len();
        l.far = [(); 2].map(|_| vec![Vec::new(); l.quads.len()]);
        let [half, quarter] = &mut l.far;
        l.quads.iter().zip(half.iter_mut().zip(quarter)).enumerate().map(move |(k, (q, far))| (k < n, q, far))
    });
    // (a part's voxels, four times a painting's pixels, stay as they are)
    across(quads, threads, |(part, q, (half, quarter))| (*half, *quarter) = if part { (q.clone(), q.clone()) } else { (coarse(q, 2), coarse(q, 4)) });
}

/// `f` of each of `items`, on `threads` threads that each take the next one left.
fn across<T>(items: impl Iterator<Item = T> + Send, threads: usize, f: impl Fn(T) + Sync) {
    let left = std::sync::Mutex::new(items);
    let next = || left.lock().ok()?.next();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                // (a reload in play leaves the frame's thread first)
                if crate::bench::LOW_WORKERS.load(std::sync::atomic::Ordering::Relaxed) {
                    crate::sys::below_normal();
                }
                while let Some(x) = next() {
                    f(x);
                }
            });
        }
    });
}

/// Whether the boxes of model `name` move one by one: a tool's, worn back at its head.
fn moves_apart(name: &str) -> bool {
    engine::items::ITEMS.named(name).and_then(|i| engine::items::ITEMS.get(i)).is_some_and(|d| d.tool.is_some())
}

/// A painted box's quads (`pack`) for far off, where `by` of its pixels a side are one of the screen's or less: each block of
/// `by` x `by` pixels one quad in their mean colour, so a hall of machines is a fraction of the faces and their noise does not
/// shimmer. A block with a hole or a stepped edge keeps its own pixels, in the mean colour: no outline moves.
fn coarse(quads: &[[u32; 4]], by: u32) -> Vec<[u32; 4]> {
    // (each pixel with its block's key)
    let mut all: Vec<([u32; 4], [u32; 2], [u8; 4])> = Vec::new();
    for q in quads {
        let at = [q[0] & 63, q[0] >> 6 & 63, q[0] >> 12 & 63];
        let dir = q[0] >> 18 & 7;
        let a = dir as usize / 2;
        for (i, j) in (0..q[1] >> 6 & 63).flat_map(|j| (0..q[1] & 63).map(move |i| (i, j))) {
            let (u, v) = (at[(a + 1) % 3] + i, at[(a + 2) % 3] + j);
            all.push(([dir, at[a], v / by, u / by], [u, v], q[2].to_le_bytes()));
        }
    }
    all.sort_by_key(|p| p.0);
    let mut out = Vec::new();
    for px in all.chunk_by(|a, b| a.0 == b.0) {
        let [dir, d, _, _] = px[0].0;
        let n = px.len() as u32;
        // (in steps of 4 of 255, which no eye tells apart, so calm blocks still merge)
        let mean = [0, 1, 2].map(|c| ((px.iter().map(|p| p.2[c] as u32).sum::<u32>() / n + 2) / 4 * 4).min(255) as u8);
        let lo = [0, 1].map(|k| px.iter().map(|p| p.1[k]).min().unwrap());
        let hi = [0, 1].map(|k| px.iter().map(|p| p.1[k]).max().unwrap() + 1);
        let quad = |[u, v]: [u32; 2], w: u32, h: u32| {
            let a = dir as usize / 2;
            let mut at = [0; 3];
            (at[a], at[(a + 1) % 3], at[(a + 2) % 3]) = (d as u8, u as u8, v as u8);
            (Quad { at, dir: dir as u8, w: w as u8, h: h as u8, colour: 0 }, mean)
        };
        if (hi[0] - lo[0]) * (hi[1] - lo[1]) == n {
            out.push(quad(lo, hi[0] - lo[0], hi[1] - lo[1]));
        } else {
            out.extend(px.iter().map(|p| quad(p.1, 1, 1)));
        }
    }
    engine::models::Bx::merged(out).iter().map(|(q, c)| pack(q, *c)).collect()
}

/// A model as the GPU has it from quad `at` on: the first quad and count of each of `l.quads`, and the words there. The painted boxes of a part
/// move together, so they are one piece: the first box has all their quads, the others none. A quad of another box has in its last word
/// where, from the piece's first quad, that box's frame stands (3 rows of f32, from its pixels to the first box's), as `vs_model` reads it.
/// A tool's and a pipe's own boxes move apart (`worn`, `bore`, `sloshed`) and stay pieces of their own.
fn lay(l: &Loaded, at: u32) -> (Vec<(u32, u32)>, Vec<[u32; 4]>) {
    lay_as(l, &l.quads, at)
}

/// A set of models with its place in the GPU's quads, and those quads ready to copy there.
struct Laid {
    list: Vec<(Loaded, Vec<(u32, u32)>)>,
    far: Vec<[Vec<(u32, u32)>; FAR]>,
    /// The quads of the models' own, and with those for far off.
    own: usize,
    used: usize,
    quads: Option<wgpu::Buffer>,
}

impl Laid {
    fn of(set: Vec<Loaded>, device: &wgpu::Device) -> Laid {
        let mut quads: Vec<[u32; 4]> = Vec::new();
        let (mut list, mut far) = (Vec::with_capacity(set.len()), Vec::with_capacity(set.len()));
        for l in set {
            let (parts, words) = lay(&l, quads.len() as u32);
            if quads.len() + words.len() > MAX_MQUADS {
                eprintln!("[technoape] models: {} not drawn, more than {MAX_MQUADS} quads in all", l.name);
                continue;
            }
            quads.extend(words);
            list.push((l, parts));
        }
        let own = quads.len();
        for (l, _) in &mut list {
            let start = quads.len();
            let sets = std::mem::take(&mut l.far).map(|q| {
                let (parts, words) = lay_as(l, &q, quads.len() as u32);
                // (a tenth of the room kept for dressed looks and what is held; with no room it is drawn by its own)
                if (quads.len() + words.len()) * 10 > MAX_MQUADS * 9 {
                    return Vec::new();
                }
                quads.extend(words);
                parts
            });
            // (both sets or none)
            if sets.iter().any(Vec::is_empty) {
                quads.truncate(start);
            }
            far.push(sets);
        }
        let used = quads.len();
        let quads = (used > 0).then(|| {
            use wgpu::util::DeviceExt;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("models laid out"), contents: bytemuck::cast_slice(&quads), usage: wgpu::BufferUsages::COPY_SRC })
        });
        Laid { list, far, own, used, quads }
    }
}

/// `lay` with `quads` in the place of its own (`Loaded::far`).
fn lay_as(l: &Loaded, quads: &[Vec<[u32; 4]>], at: u32) -> (Vec<(u32, u32)>, Vec<[u32; 4]>) {
    let n = l.model.parts.len();
    let apart = moves_apart(&l.name);
    let (mut parts, mut words) = (Vec::with_capacity(quads.len()), Vec::new());
    let mut k = 0;
    while k < quads.len() {
        let q0 = words.len();
        words.extend_from_slice(&quads[k]);
        let part = k.checked_sub(n).map(|b| l.boxes[b].0);
        let one = part.filter(|&p| !apart && ![WATER, "steam"].contains(&l.model.parts[p].name.as_str()));
        let run = one.map_or(1, |p| l.boxes[k - n..].iter().take_while(|b| b.0 == p).count());
        let mut frames = Vec::new();
        for j in k + 1..k + run {
            frames.push((words.len(), quads[j].len(), l.boxes[k - n].1.as_dmat4().inverse() * l.boxes[j - n].1.as_dmat4()));
            words.extend_from_slice(&quads[j]);
        }
        parts.push((at + q0 as u32, (words.len() - q0) as u32));
        parts.extend((1..run).map(|_| (at + q0 as u32, 0)));
        for (first, count, f) in frames {
            let to = (words.len() - q0) as u32;
            words[first..first + count].iter_mut().for_each(|q| q[3] = to);
            let f = f.as_mat4().transpose();
            words.extend([f.x_axis, f.y_axis, f.z_axis].map(|r| r.to_array().map(f32::to_bits)));
        }
        k += run;
    }
    (parts, words)
}

/// Copies the quads of `list`'s models to their places in the GPU's buffer.
fn write_quads(list: &[(Loaded, Vec<(u32, u32)>)], queue: &wgpu::Queue, buf: &wgpu::Buffer) {
    for (l, parts) in list.iter().filter(|(_, p)| !p.is_empty()) {
        let (_, words) = lay(l, parts[0].0);
        if !words.is_empty() {
            queue.write_buffer(buf, parts[0].0 as u64 * 16, bytemuck::cast_slice(&words));
        }
    }
}

/// The cube block `name` is drawn as in hand (2026-12-06): its top and side paintings on a 16 x 16 box 0.5 m a side,
/// centred in its cell, as the hotbar's cube is painted but lit and turned in the world. None for a block with no
/// painting, and for one whose own model draws it. `held_block` is named `held:<block>` and is only built while it
/// is in hand (`sync_held`), so a file's quads hold a cube or two and not one for every block.
pub fn held_block(name: &str) -> Option<Loaded> {
    let d = engine::items::ITEMS.named(name).and_then(|id| BLOCKS.get(id))?;
    if d.model.is_some() {
        return None;
    }
    let [top, side] = crate::gpu::painting(d);
    let top = top?;
    Some(held_cube(name, &top, &side.unwrap_or(top)))
}

/// `held_block`'s cube from its two paintings (the texture watcher's, or a test's): the top and the side each on
/// every face that takes them.
pub fn held_cube(name: &str, top: &engine::textures::Pixels, side: &engine::textures::Pixels) -> Loaded {
    let paint = block_net(top, side);
    let model = Model {
        colours: Vec::new(),
        item: Some(BLOCK_M),
        parts: vec![Part {
            name: "block".into(),
            parent: String::new(),
            at: [0; 3],
            pivot: [0.0; 3],
            size: [1, 1, 1],
            voxels: ".".into(),
            turn: [0.0; 3],
            // (in the cell's middle: `held` is then its own place in hand, and the cube turns about 0.5 m)
            boxes: vec![Bx { at: [8.0, 8.0, 8.0], size: [16, 16, 16], turn: [0.0; 3], uv: [0, 0] }],
            cells: vec![0],
        }],
        points: Vec::new(),
        clips: Vec::new(),
        rgb: Vec::new(),
        up: vec![None],
    };
    let mut l = Loaded::new(format!("{HELD}{name}"), model, Life::default(), Some(&paint));
    l.paint = Some(std::sync::Arc::new(paint));
    l
}

/// A BlockCutter's piece as it lies (ADR 0420), named `held:cut:<id>`: a box per `Cuts::boxes`, a small cube a model
/// pixel (scale 2: 16 to the cell), each box's net painted where its faces lie in the block, so cut faces carry the
/// block's pattern. None without painting (data/models/cut.toml draws it).
pub fn cut_model(id: u16, c: &engine::cut::Cut, pics: impl FnOnce(&Loaded, &Painting) -> [Option<crate::sprite::Sprite>; 2]) -> Option<Loaded> {
    let [top, side] = crate::gpu::painting(BLOCKS.get(c.block)?);
    let top = top?;
    let side = side.unwrap_or(top);
    let boxes = c.shape.turned(c.turn).boxes();
    // each box's net in its own 64 x 32 band (a box is at most 16 x 16 x 16)
    let mut px = vec![[0u8; 4]; 64 * 32 * boxes.len()];
    let mut bxs = Vec::new();
    for (k, &(at, size)) in boxes.iter().enumerate() {
        let b = Bx { at: [at[0] as f32 + 8.0, at[1] as f32, at[2] as f32 + 8.0], size: size.map(u32::from), turn: [0.0; 3], uv: [0, 32 * k as u32] };
        let s = glam::Vec3::from(size.map(f32::from));
        let (x, y, z) = (glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z);
        // the faces' corners and edges as `Bx::pixel_quads` lays them: +x -x +y -y +z -z
        let faces = [(s, -z * s.z, -y * s.y), (glam::Vec3::new(0.0, s.y, 0.0), z * s.z, -y * s.y), (glam::Vec3::new(0.0, s.y, 0.0), x * s.x, z * s.z), (glam::Vec3::new(0.0, 0.0, s.z), x * s.x, -z * s.z), (glam::Vec3::new(0.0, s.y, s.z), x * s.x, -y * s.y), (glam::Vec3::new(s.x, s.y, 0.0), -x * s.x, -y * s.y)];
        for (f, (r, &(o, eu, ev))) in b.rects().iter().zip(&faces).enumerate() {
            let n = [x, -x, y, -y, z, -z][f] * 0.5;
            for (u, v) in (0..r[3]).flat_map(|v| (0..r[2]).map(move |u| (u, v))) {
                // the small cube under this pixel, in the cell
                let q = o + eu * ((u as f32 + 0.5) / r[2] as f32) + ev * ((v as f32 + 0.5) / r[3] as f32) - n + glam::Vec3::from(at.map(f32::from));
                let [cx, cy, cz] = q.floor().clamp(glam::Vec3::ZERO, glam::Vec3::splat(15.0)).to_array().map(|v| v as usize);
                px[((r[1] + v) * 64 + r[0] + u) as usize] = if f / 2 == 1 { top[cz * 16 + cx] } else { side[(15 - cy) * 16 + if f / 2 == 0 { cz } else { cx }] };
            }
        }
        bxs.push(b);
    }
    let model = Model {
        colours: Vec::new(),
        // (in hand at a block's size)
        item: Some(BLOCK_M),
        parts: vec![Part { name: "piece".into(), parent: String::new(), at: [0; 3], pivot: [0.0; 3], size: [1, 1, 1], voxels: ".".into(), turn: [0.0; 3], boxes: bxs, cells: vec![0] }],
        points: Vec::new(),
        clips: Vec::new(),
        rgb: Vec::new(),
        up: vec![None],
    };
    let paint = Painting { w: 64, h: 32 * boxes.len() as u32, px };
    let mut l = Loaded::new(format!("{HELD}{CUT}{id}"), model, Life::default(), Some(&paint));
    // its slot's picture (bugs/2026-12-09_19-17-13: a piece in a slot was the plain grey cube, not its shape), made
    // once a piece (`Models::cut_pics`): an id names one piece for the world's life
    l.pictures = pics(&l, &paint);
    l.paint = Some(std::sync::Arc::new(paint));
    Some(l)
}

/// The name prefix of a piece's model in `want_held` (`cut_model`).
pub const CUT: &str = "cut:";

/// The painting net `Bx::rects` reads for a 16 x 16 x 16 box at (0, 0): top and bottom on the first row, the four
/// sides (-x, +z, +x, -z) below, each face 16 x 16.
fn block_net(top: &engine::textures::Pixels, side: &engine::textures::Pixels) -> Painting {
    let mut px = vec![[0u8; 4]; 64 * 32];
    let put = |px: &mut Vec<[u8; 4]>, dx: usize, dy: usize, p: &engine::textures::Pixels| {
        for y in 0..16 {
            for x in 0..16 {
                px[(dy + y) * 64 + dx + x] = p[y * 16 + x];
            }
        }
    };
    put(&mut px, 16, 0, top);
    put(&mut px, 32, 0, top);
    put(&mut px, 0, 16, side);
    put(&mut px, 16, 16, side);
    put(&mut px, 32, 16, side);
    put(&mut px, 48, 16, side);
    Painting { w: 64, h: 32, px }
}

/// Every model in `dir`, read against `data/palette.toml`, meshed, states checked against `effects`; a refused file is
/// named on stderr, not drawn. shortcut: palette-only changes show at the next change in `dir`.
pub fn load(dir: &std::path::Path, effects: &std::path::Path) -> Vec<Loaded> {
    load_keeping(dir, effects, &crate::audio::rows_file(), &mut Default::default())
}

/// The most kinds of machine heard going round at once: the loudest; the mixer's other voices are for all else.
const LOOPS: usize = 8;

/// The machines heard this frame, by their looping sound: each one's voice is held once, as loud as all that make it are
/// together and from where they are.
#[derive(Default)]
pub(crate) struct Hall(Vec<Heard>);

pub(crate) struct Heard {
    row: String,
    /// The nearest one's loudness, the sum of all their squares, and the ways to them by those squares.
    top: f32,
    sum: f32,
    way: DVec3,
}

impl Hall {
    /// A machine at `to` from the ear, its sound gone at `reach` metres.
    pub(crate) fn add(&mut self, row: &str, to: DVec3, reach: f32) {
        self.add_at(row, to, reach, 1.0);
    }

    /// `add` for one running at `share` of its full loudness.
    pub(crate) fn add_at(&mut self, row: &str, to: DVec3, reach: f32, share: f32) {
        let d = to.length();
        let g = (1.0 - d as f32 / reach).max(0.0).powi(2) * share;
        if g <= 0.0 {
            return;
        }
        // (one within two metres is less and less on a side: it does not jump over as the head goes past)
        let way = to / d.max(2.0) * (g * g) as f64;
        match self.0.iter_mut().find(|h| h.row == row) {
            Some(h) => (h.top, h.sum, h.way) = (h.top.max(g), h.sum + g * g, h.way + way),
            None => self.0.push(Heard { row: row.into(), top: g, sum: g * g, way }),
        }
    }

    /// Each kind's row, loudness and way, the loudest `LOOPS` of them. Many of a kind are louder than one, up to twice (6 dB,
    /// from four side by side). `was`: those heard last frame stay before others about as loud, so none flutters.
    pub(crate) fn heard(self, was: &[String]) -> Vec<(String, f32, DVec3)> {
        let mut all: Vec<_> = self.0.into_iter().map(|h| (h.sum.sqrt().min(2.0 * h.top), h.way / h.sum as f64, h.row)).collect();
        if all.len() > LOOPS {
            let rank = |g: f32, row: &String| g * if was.contains(row) { 1.25 } else { 1.0 };
            all.sort_by(|a, b| rank(b.0, &b.2).total_cmp(&rank(a.0, &a.2)));
            all.truncate(LOOPS);
        }
        all.into_iter().map(|(g, way, row)| (row, g, way)).collect()
    }
}

/// `load` in a running game: a file refused now keeps its last good model (still named). A state may name the effects
/// and sounds of the files in use (`effects=`, `sound_dir=`), else the built-in ones.
fn known(effects: &std::path::Path, sounds: &std::path::Path, palette: &engine::palette::Palette) -> (crate::fx::Set, Vec<String>) {
    let fx = std::fs::read_to_string(effects).ok().and_then(|t| crate::fx::parse_set(&t, palette).ok()).unwrap_or_else(|| crate::fx::SET.clone());
    let sounds = std::fs::read_to_string(sounds).ok().and_then(|t| crate::audio::parse(&t).ok()).or_else(|| crate::audio::parse(crate::audio::ROWS_TOML).ok()).unwrap_or_default().into_iter().map(|r| r.name).collect();
    (fx, sounds)
}

pub fn load_keeping(dir: &std::path::Path, effects: &std::path::Path, sounds: &std::path::Path, kept: &mut std::collections::BTreeMap<String, Loaded>) -> Vec<Loaded> {
    let palette = match std::fs::read_to_string("data/palette.toml").map_err(|e| e.to_string()).and_then(|t| engine::palette::Palette::parse(&t)) {
        Ok(p) => p,
        Err(e) => {
            // the last good models of the files still there, as a refused file keeps its own
            eprintln!("[technoape] models: data/palette.toml: {e}; the models before stay");
            return kept.values().filter(|l| dir.join(format!("{}.toml", l.name)).exists()).cloned().collect();
        }
    };
    let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
    files.sort();
    let (fx, sounds) = known(effects, sounds, &palette);
    let (effect, sound) = (|n: &str| fx.rows_of(n).is_some(), |n: &str| sounds.iter().any(|s| s == n));
    let mut out = Vec::new();
    for f in files {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let shown = f.display().to_string().replace('\\', "/");
        // its painting, for its pictures and (a model of painted boxes, ADR 0081) its boxes as the clutter reads it:
        // a painted model whose painting is missing or refused is refused as a refused file is (its last good stays)
        let png = || std::fs::read(dir.join(format!("{name}.png"))).ok();
        let read = std::fs::read_to_string(&f).map_err(|e| format!("{shown}: {e}")).and_then(|t| parse_life(&shown, &t, &palette, &effect, &sound));
        match read.and_then(|(m, l)| painting_of(&m, png(), &palette).map_err(|e| format!("{}: {e}", shown.replace(".toml", ".png"))).map(|p| (m, l, p))) {
            Ok((model, life, png)) => {
                let mut l = Loaded::new(name, model, life, png.as_ref());
                l.pictures = pictures(&l, png.as_ref());
                if l.name.starts_with(crate::looks::LOOKS) {
                    l.paint = png.clone().map(std::sync::Arc::new);
                }
                kept.insert(l.name.clone(), l.clone());
                out.push(l);
            }
            Err(e) => match kept.get(&name) {
                Some(l) => {
                    eprintln!("[technoape] models: {e}; its last good model stays");
                    out.push(l.clone());
                }
                None => eprintln!("[technoape] models: {e}; not drawn"),
            },
        }
    }
    kept.retain(|n, _| out.iter().any(|l| &l.name == n));
    out
}

/// `creature=name[:speed]`: the row of `data/creatures.toml` (checked against the loaded models) makes its model's
/// clip `walk` at `speed` m/s (the row's walk speed when none; 0 stands idle), in place of one the file keys.
/// (shortcut: a change to data/creatures.toml alone is seen at the next change of the models folder)
fn creature_walk(list: &mut [Loaded], spec: &str, text: &str) {
    let (name, speed) = spec.split_once(':').map_or((spec, None), |(n, s)| (n, s.parse::<f32>().ok()));
    let rows = match engine::creatures::parse("data/creatures.toml", text, &|m| list.iter().find(|l| l.name == m).map(|l| l.model.clone()), &|_| true) {
        Ok(r) => r,
        Err(e) => return eprintln!("[technoape] creatures: {e}"),
    };
    let Some(c) = rows.iter().find(|c| c.name == name) else { return eprintln!("[technoape] creatures: no creature '{name}'") };
    if let Some(l) = list.iter_mut().find(|l| l.name == c.model) {
        walk_into(l, c, speed);
    }
}
/// The creature's walk at `speed` (its row's when none) as its model's clip `walk`, and its scale.
fn walk_into(l: &mut Loaded, c: &engine::creatures::Creature, speed: Option<f32>) {
    let speed = speed.unwrap_or(c.walk_speed);
    let mut clip = engine::creatures::walk(&l.model, c, speed);
    clip.name = "walk".into();
    l.model.clips.retain(|k| k.name != "walk");
    l.model.clips.push(clip);
    // its footfalls play its step sound, as any clip's events do
    l.life.events.retain(|(n, _)| n != "walk");
    l.life.events.push(("walk".into(), engine::creatures::steps(c, speed)));
    l.scale = c.scale;
}

/// An animal to draw (ADR 0083): its model, what it does (`herds::Mind` as a number), its feet and look in
/// body 0's frame, its row's scale.
pub struct Beast {
    pub id: u32,
    pub model: String,
    pub act: u8,
    pub pos: DVec3,
    pub fwd: DVec3,
    pub scale: f32,
    /// How hurt it is (`net::hurt_share`) and the seconds since that last rose (ADR 0229).
    pub hurt: u8,
    pub since: f32,
    /// Its neck turned after this player, radians to its right (ADR 0269).
    pub look: f32,
    /// The blow that hurt it last, if its giver is known: from its feet, in body 0's axes (`wounds`).
    pub blow: Option<(DVec3, DVec3)>,
}

/// A player drawn as its figure (ADR 0208, ADR 0209): its look's model, frame, feet, look direction and up, clip and
/// clip time, and its place in the shadow bodies plus one (0 none), so its own boxes don't shade it.
pub struct Figure {
    /// Its player.
    pub id: u32,
    pub look: String,
    pub body: usize,
    pub at: DVec3,
    pub fwd: DVec3,
    pub up: DVec3,
    pub clip: &'static str,
    pub t: f64,
    pub pass: u32,
    /// Its head's pitch over the ground (radians, up positive), how far through its swing its right arm is (0 at
    /// rest, 1 at the peak), how far it lies forward (a swimmer; radians), and the item in its hand (ADR 0212).
    pub pitch: f32,
    pub swing: f32,
    pub lean: f32,
    pub item: Option<String>,
    /// The item in its offhand, in its left hand (ADR 0321).
    pub off: Option<String>,
    /// The pack on its back, by its item's name (steam gear is the look's own, `dress`).
    pub pack: Option<String>,
    /// How hurt it is (`net::hurt_share`) and the seconds since that last rose (ADR 0229).
    pub hurt: u8,
    pub since: f32,
    /// How far it leans over its hips crouching (radians; 0 standing, `CROUCH_LEAN` crouched; bugs/2026-11-30_18-28-02).
    pub crouch: f32,
    /// Its head turned to its right, where it looks ahead of its body (radians; `watch::turn_to`).
    pub look_side: f32,
    /// What its arm does (`net::gesture`'s wave or point), and what it sits on.
    pub arm: u8,
    pub sits: Option<Sits>,
    /// It sits in a rover, `at` its seat; and whether it drives.
    pub rides: Option<bool>,
}

/// What a figure sits on: its legs lie before it, or hang from a chair's edge. Its feet point is where it sits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sits {
    Ground,
    Chair,
}

impl Sits {
    /// On a chair or not, and its gesture.
    pub fn of(chair: bool, gesture: u8) -> Option<Sits> {
        if chair { Some(Sits::Chair) } else { (gesture & engine::net::gesture::SIT != 0).then_some(Sits::Ground) }
    }
}

/// A crouching figure's lean forward over its hips, its legs kept upright (radians).
pub const CROUCH_LEAN: f32 = 0.5;

/// How long a flinch plays (`creatures::act`'s "hurt", ADR 0229).
const FLINCH_S: f32 = 0.35;
/// How near an animal must be to a hurt player's middle to have bitten them, in metres.
const BITES_M: f32 = 3.0;
/// How long one hurt flashes red (ADR 0349), and the share of it that fades out at its end.
const FLASH_S: f32 = 0.4;
const FLASH_FADE: f32 = 0.3;

/// The red flash's strength, 0 to 255, `since` seconds after the hurt rose (ADR 0349): full at once, held, faded out
/// over its last `FLASH_FADE`, none after `FLASH_S` (nor for `f32::MAX`, never hurt).
pub fn flash(since: f32) -> u32 {
    (((FLASH_S - since) / (FLASH_S * FLASH_FADE)).clamp(0.0, 1.0) * 255.0).round() as u32
}
/// A number of its own for thing `k` of one numbered `id` (its wounds, its limbs gone slack).
pub(crate) fn mix(id: u32, k: u64) -> u64 {
    let h = (id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (k + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    (h ^ h >> 31).wrapping_mul(0x94d0_49bb_1331_11eb)
}

/// A body where one died (ADR 0231): it falls as a ragdoll (ADR 0232, `crate::ragdoll`) and after `CORPSE_S` it is
/// gone in a puff (frame.rs). `feet` in its body's frame; a player's figure is fit to the player's height, an
/// animal drawn at its row's `scale`; `push` its start, m/s in the world's axes (a kill knocks it away).
#[derive(Clone)]
pub struct Corpse {
    pub model: String,
    pub figure: bool,
    pub id: u32,
    pub body: usize,
    pub feet: DVec3,
    pub fwd: DVec3,
    pub scale: f32,
    pub push: DVec3,
    /// The blow that killed it, as `Beast::blow`.
    pub blow: Option<(DVec3, DVec3)>,
    /// Seconds since it died.
    pub t: f32,
}

/// How long a body lies.
pub const CORPSE_S: f32 = 3.0;

/// The wounds `spots` (`wounds::Wounds`) of one drawn at `whole` in `pose`, to draw: each one's model and frame.
fn wounds_on<'a>(whole: Mat4, pose: &'a [Mat4], spots: &'a [crate::wounds::Spot]) -> impl Iterator<Item = (usize, Mat4)> + 'a {
    spots.iter().filter_map(move |s| Some((s.kind, whole * *pose.get(s.part)? * s.frame * Mat4::from_scale(Vec3::splat(1.0 / VOXEL)))))
}

/// Scaled by `s` about its cell's floor centre (a creature's scale).
fn about_floor(s: f32) -> Mat4 {
    Mat4::from_translation(FLOOR) * Mat4::from_scale(Vec3::splat(s)) * Mat4::from_translation(-FLOOR)
}

/// The figure's head, and how far its arm rises forward at a swing's peak (radians).
const HEAD: &str = "head";
const SWING_ARM: f32 = 1.4;

/// Fill level drawn for a stack's container (a bucket; 2026-12-06): 1 to 3 for under a third, two thirds and a whole
/// block of fluid; 0 for full or other. Payload 0 (show stacks) counts as full.
pub(crate) fn fill_band(s: engine::items::Stack) -> u64 {
    let whole = engine::liquid::U as u64;
    let held = engine::items::ITEMS.held_fluid(s).map_or(0, |h| h.1 as u64);
    if (1..whole).contains(&held) { held * 3 / whole + 1 } else { 0 }
}

/// The name of the model a stack is drawn as, in a hand, a slot, a pile or loose: its item's, a part-filled
/// bucket's `<name> 1` to `3` (`fill_band`).
pub(crate) fn stack_name(s: engine::items::Stack) -> std::borrow::Cow<'static, str> {
    // a BlockCutter's piece is drawn as its own shape, in hand, in a slot and in a pile (bugs/2026-12-09_19-17-13)
    if engine::cut::is(s.item) {
        return format!("{HELD}{CUT}{}", s.item).into();
    }
    let items = &engine::items::ITEMS;
    // a bucket kind holding any fluid ([draft]) is drawn as its water bucket: its water row's model (the copper one's), else
    // "<bucket> of water"
    // (its slot picture's water is tinted by the fluid, `sprite::draw_tinted`)
    // shortcut: the model in hand and in a pile is not tinted (a model's parts have no tint of their own); give the water part one for a lava bucket's glow
    let n: std::borrow::Cow<'static, str> = match items.held_fluid(s).filter(|_| items.get(s.item).is_some_and(|d| d.melts.is_some())) {
        Some(_) => items.filled(s.item, "water").map_or(format!("{} of water", items.name(s.item)).into(), |w| items.name(w).into()),
        None => items.name(s.item).into(),
    };
    match fill_band(s) {
        0 => n,
        b => format!("{n} {b}").into(),
    }
}

/// The water in a bucket in hand (2026-12-06: "half full buckets just should hold less water that moves a bit around
/// inside"): how far its surface leans, a slope along the item's x and z, on a spring that swings past and settles.
#[derive(Default)]
pub struct Slosh {
    tilt: [f32; 2],
    v: [f32; 2],
}
impl Slosh {
    /// The steepest it leans: a wave 1.4 px high at the wall of a bucket 8 px wide.
    const MOST: f32 = 0.35;

    /// `dt` seconds (0.1 at most) toward the slopes `want`.
    pub fn step(&mut self, want: [f32; 2], dt: f32) {
        // (about 1.6 swings a second, a few of them before it lies still)
        const W: f32 = 10.0;
        const DAMP: f32 = 0.15;
        for k in 0..2 {
            self.v[k] += (W * W * (want[k] - self.tilt[k]) - 2.0 * DAMP * W * self.v[k]) * dt;
            let t = self.tilt[k] + self.v[k] * dt;
            self.tilt[k] = t.clamp(-Self::MOST, Self::MOST);
            if t != self.tilt[k] {
                self.v[k] = 0.0;
            }
        }
    }
}

/// The boxes of a model's part "water" leaning by `tilt` about each box's middle, as `worn` gives them. A shear, not a
/// turn: the water keeps to its walls.
fn sloshed(m: &Model, tilt: [f32; 2]) -> Vec<(usize, Mat4)> {
    let boxes = m.parts.iter().flat_map(|p| p.boxes.iter().map(move |b| (p.name == WATER, b)));
    let lean = |b: &engine::models::Bx| {
        let mut x = Mat4::IDENTITY;
        (x.x_axis.y, x.z_axis.y) = (tilt[0], tilt[1]);
        x.w_axis.y = -(tilt[0] * b.size[0] as f32 + tilt[1] * b.size[2] as f32) * 0.5;
        x
    };
    boxes.enumerate().filter(|(_, b)| b.0).map(|(k, b)| (k, lean(b.1))).collect()
}

/// A painted tool worn (the developer's pick of diegetic ideas, 2026-11-28): the boxes at the ends of its head
/// across x (those reaching within 3 px of the farthest from the boxes' middle, and at least 6 px out) shortened
/// toward where they join the head, to 40 % at worn out, each end's boxes together (a point stays on its flint).
/// Each as its box's index and the matrix after its frame (box pixels).
/// A box turned about z (a pick's angled point) shortens along its own length toward its own inner end; one on the haft's
/// line (x 16) never does.
/// shortcut: across x only, as every tool's head is drawn; a blade along y keeps its length.
/// A hoe's blade runs along y, and an electric tool's ends are its battery and its bar: neither shortens.
fn worn(name: &str, m: &Model, wear: f32) -> Vec<(usize, Mat4)> {
    let boxes: Vec<&engine::models::Bx> = m.parts.iter().flat_map(|p| p.boxes.iter()).collect();
    if wear <= 0.0 || boxes.is_empty() || barrelled(name) || name.ends_with(" hoe") {
        return Vec::new();
    }
    let lo = boxes.iter().map(|b| b.at[0]).fold(f32::MAX, f32::min);
    let hi = boxes.iter().map(|b| b.at[0] + b.size[0] as f32).fold(f32::MIN, f32::max);
    let mid = (lo + hi) / 2.0;
    let out = |b: &engine::models::Bx| (b.at[0] - mid).abs().max((b.at[0] + b.size[0] as f32 - mid).abs());
    let far = boxes.iter().map(|b| out(b)).fold(0.0, f32::max);
    let s = 1.0 - 0.6 * wear.clamp(0.0, 1.0);
    // (a box across the middle is no end: a shovel's blade; the review of 0276)
    let across = |b: &engine::models::Bx| [mid, 16.0].iter().any(|x| b.at[0] < *x && b.at[0] + b.size[0] as f32 > *x);
    let along_x = |b: &engine::models::Bx| b.turn[1] == 0.0 && (b.turn[0] == 0.0 || b.turn[2] == 0.0);
    let ends: Vec<(usize, &&engine::models::Bx)> = boxes.iter().enumerate().filter(|(_, b)| along_x(b) && b.size[0] > 0 && !across(b) && out(b) >= (far - 3.0).max(6.0)).collect();
    let right = |b: &engine::models::Bx| b.at[0] + b.size[0] as f32 / 2.0 > mid;
    // where each end joins the head: the innermost edge of its boxes
    let join_r = ends.iter().filter(|(_, b)| b.turn[2] == 0.0 && right(b)).map(|(_, b)| b.at[0]).fold(f32::MAX, f32::min);
    let join_l = ends.iter().filter(|(_, b)| b.turn[2] == 0.0 && !right(b)).map(|(_, b)| b.at[0] + b.size[0] as f32).fold(f32::MIN, f32::max);
    ends.into_iter()
        .map(|(k, b)| {
            // model x' = join + (x - join) s; in the box's own pixels (x = at + lx): lx s + (join - at)(1 - s)
            let join = match (b.turn[2] != 0.0, right(b)) {
                (true, true) => b.at[0],
                (true, false) => b.at[0] + b.size[0] as f32,
                (false, true) => join_r,
                (false, false) => join_l,
            };
            (k, Mat4::from_translation(Vec3::new((join - b.at[0]) * (1.0 - s), 0.0, 0.0)) * Mat4::from_scale(Vec3::new(s, 1.0, 1.0)))
        })
        .collect()
}

/// A part drawn only while its machine's fire burns (state `lit` or `working`), by its own light (`BURNS` in its look word, vs_model).
pub const FIRE: &str = "glow fire";
/// A part always drawn by its own light: a lantern's panes, a sconce's flame (2026-12-22).
const GLOW: &str = "glow";
const BURNS: u32 = 1 << 1;

/// A pressure gauge's hand: at rest on nothing, turned clockwise as seen from the front (-z) by `needle_turn`.
pub const NEEDLE: &str = "needle";

/// How far a gauge's hand has turned at `bar`: three quarters round at its dial's end, 20 bar, where riveted casing bursts; it stops there.
fn needle_turn(bar: f32) -> f32 {
    1.5 * std::f32::consts::PI * (bar / engine::boiler::bar(engine::boiler::BURST)).clamp(0.0, 1.0)
}

/// What a figure or an animal does over its clip, by its place in its model's instances.
#[derive(Clone, Copy, Debug, Default)]
struct Act {
    /// The shadow's body its own rays pass.
    pass: u32,
    /// The head's pitch (radians, up positive) and the right arm's swing (0 rest, 1 peak; ADR 0212).
    pitch: f32,
    swing: f32,
    /// An animal's neck or a figure's head turned about up, radians to its right (ADR 0269, `watch::part`).
    look: f32,
    crouch: f32,
    /// Something in its right and its left hand: that arm carries it before the body and hardly swings.
    hold: [bool; 2],
    /// Sat in a rover, and whether it drives.
    rides: Option<bool>,
    /// The pose it comes from, of its model's clips by their places: `Gait`.
    from: Option<Fade<usize>>,
    /// What it does for others to see, and how far it has come to it.
    pose: Pose,
}

/// A figure's gesture and seat, each eased in and out over `POSE_S`: what its arm does and what it sits on, their shares (0 to 1),
/// and the seconds of the frame clock.
#[derive(Clone, Copy, Debug, Default)]
struct Pose {
    arm: u8,
    arm_k: f32,
    sits: Option<Sits>,
    sit_k: f32,
    t: f64,
}
const POSE_S: f64 = 0.3;

impl Pose {
    /// The frame at `t` finds the figure doing `arm` on `sits`: another thing starts once the one before has eased out.
    fn step(&mut self, arm: u8, sits: Option<Sits>, t: f64) {
        let by = ((t - self.t).clamp(0.0, 0.1) / POSE_S) as f32;
        self.t = t;
        let ease = |k: f32, on: bool| (k + if on { by } else { -by }).clamp(0.0, 1.0);
        if self.arm_k == 0.0 {
            self.arm = arm;
        }
        if self.sit_k == 0.0 {
            self.sits = sits;
        }
        self.arm_k = ease(self.arm_k, arm != 0 && self.arm == arm);
        self.sit_k = ease(self.sit_k, sits.is_some() && self.sits == sits);
    }
}

/// What a figure still shows of the clips it played before, oldest first: each its clip, time, and share over the ones before it;
/// and how much of them all is left (1 to 0).
type Fade<C> = ([Option<(C, f32, f32)>; 3], f32);

/// Which clip a figure plays, its time last frame, since when, and what it played before: one runs into the other over
/// `EASE_S`, and one broken off on its way goes on from the pose it had come to.
struct Gait {
    clip: &'static str,
    t: f32,
    at: f64,
    past: [Option<(&'static str, f32, f32)>; 3],
}
const EASE_S: f64 = 0.18;

impl Gait {
    /// The clip's own share at `now`, 1 once it is all there is.
    fn share(&self, now: f64) -> f32 {
        let k = (now - self.at) / EASE_S;
        if (0.0..1.0).contains(&k) && self.past.iter().any(Option::is_some) { (k * k * (3.0 - 2.0 * k)) as f32 } else { 1.0 }
    }

    /// The frame at `now` finds the figure at `t` of `clip`: what is left of the clips before.
    fn step(&mut self, clip: &'static str, t: f32, now: f64) -> Option<Fade<&'static str>> {
        let share = self.share(now);
        if share >= 1.0 {
            self.past = [None; 3];
        }
        if self.clip != clip {
            self.past = [self.past[1], self.past[2], Some((self.clip, self.t, share))];
            (self.at, self.clip) = (now, clip);
        }
        self.t = t;
        self.past[2].map(|_| (self.past, 1.0 - self.share(now)))
    }
}

/// `poses` with share `k` of pose `b` in them: joint by joint, so no limb shrinks on its way.
fn between(m: &Model, poses: &mut [Mat4], b: &[Mat4], k: f32) {
    let own = |p: &[Mat4], i: usize| m.up[i].map_or(p[i], |u| p[u].inverse() * p[i]);
    let locals: Vec<Mat4> = (0..poses.len())
        .map(|i| {
            let pivot = Vec3::from(m.parts[i].pivot);
            let [x, y] = [own(poses, i), own(b, i)];
            let ((s, q, _), (_, r, _)) = (x.to_scale_rotation_translation(), y.to_scale_rotation_translation());
            Mat4::from_scale_rotation_translation(s, q.slerp(r, k), x.transform_point3(pivot).lerp(y.transform_point3(pivot), k)) * Mat4::from_translation(-pivot)
        })
        .collect();
    // (a parent may stand after its child in a file)
    let mut done = vec![false; poses.len()];
    while let Some(i) = (0..poses.len()).find(|&i| !done[i] && m.up[i].is_none_or(|u| done[u])) {
        poses[i] = m.up[i].map_or(Mat4::IDENTITY, |u| poses[u]) * locals[i];
        done[i] = true;
    }
}

/// A carrying arm: the upper arm ahead and the elbow bent (degrees) at rest, then at a swing's peak; how far the arm hangs
/// out from the body and its forearm points out, a little (the tool leans, not the arm: `LEAN_OUT`); and the share of the walk's own swing it keeps.
const CARRY: [f32; 2] = [8.0, 64.0];
const STRIKE: [f32; 2] = [58.0, 30.0];
const CARRY_OUT: f32 = 6.0;
const CARRY_ASIDE: f32 = 13.0;
const CARRY_GIVE: f32 = 0.2;

/// The arms of one that holds something, its hands kept before it: `a.hold`'s side by side, the right one's swing a strike.
fn carry(m: &Model, poses: &mut [Mat4], a: &Act) {
    for (side, (arm, fore)) in [(ARM, FORE), ("arm_l", "fore_l")].into_iter().enumerate().filter(|(k, _)| a.hold[*k]) {
        let part = |n: &str| m.parts.iter().position(|p| p.name == n);
        let (Some(i), Some(j)) = (part(arm), part(fore)) else { continue };
        let Some(up) = m.up[i].filter(|_| m.up[j] == Some(i)) else { continue };
        let k = if side == 0 { a.swing.clamp(0.0, 1.0) } else { 0.0 };
        let [ahead, bend] = [0, 1].map(|n| (CARRY[n] + (STRIKE[n] - CARRY[n]) * k).to_radians());
        let out = if side == 0 { -CARRY_OUT } else { CARRY_OUT }.to_radians();
        let was = [poses[up].inverse() * poses[i], poses[i].inverse() * poses[j]];
        let want = [glam::Quat::from_rotation_z(out) * glam::Quat::from_rotation_x(-ahead), glam::Quat::from_rotation_y(out.signum() * CARRY_ASIDE.to_radians()) * glam::Quat::from_rotation_x(-bend)];
        let local = |n: usize, p: usize| {
            let pivot = Vec3::from(m.parts[p].pivot);
            // (the clip's own turn about the joint, most of it let go)
            let q = want[n].slerp(glam::Quat::from_mat4(&was[n]), CARRY_GIVE);
            Mat4::from_translation(was[n].transform_point3(pivot)) * Mat4::from_quat(q) * Mat4::from_translation(-pivot)
        };
        let (upper, lower) = (local(0, i), local(1, j));
        poses[i] = poses[up] * upper;
        poses[j] = poses[i] * lower;
    }
}

/// The way from the shoulder of a waving arm, and from its elbow, x out from the body, y up, z ahead; how far the forearm goes to and
/// fro, and how often a second.
const WAVE_ARM: Vec3 = Vec3::new(0.8, 0.35, 0.3);
const WAVE_FORE: Vec3 = Vec3::new(0.12, 1.0, 0.12);
const WAVE_FAR: f32 = 0.5;
const WAVE_HZ: f64 = 1.7;
/// One that sits on the ground: its hips this high over it (a figure's voxels), its thighs up from level (degrees), its knees apart.
const SIT_HIPS: f32 = 0.55;
const SIT_THIGH: f32 = 32.0;
const SIT_APART: f32 = 14.0;
/// On a chair the shins hang, a little ahead of straight down (degrees).
const CHAIR_SHIN: f32 = 8.0;

/// A limb's turn that lays it (it hangs along its own -y at rest) along `d`, its sides kept level.
fn along(d: Vec3) -> glam::Quat {
    let y = -d.normalize_or(Vec3::NEG_Y);
    let x = (Vec3::X - y * y.x).normalize_or(Vec3::X);
    glam::Quat::from_mat3(&glam::Mat3::from_cols(x, y, x.cross(y)))
}

/// Where the elbow of a two-boned arm `a` and `b` long from `s` to `to` is, bent towards `pole`; the arm stretched out when `to` is too far.
fn elbow(s: Vec3, to: Vec3, [a, b]: [f32; 2], pole: Vec3) -> Vec3 {
    let d = (to - s).normalize_or(Vec3::NEG_Y);
    let l = (to - s).length().clamp((a - b).abs() * 1.02, (a + b) * 0.98).max(1e-3);
    let along = (a * a + l * l - b * b) / (2.0 * l);
    s + d * along + (pole - d * pole.dot(d)).normalize_or(Vec3::NEG_Z) * (a * a - along * along).max(0.0).sqrt()
}

/// Where an eating hand's end is from the mouth, m: under and before it, for the food stands over the fist; and the way its elbow points.
const BITE: Vec3 = Vec3::new(0.0, -0.24, 0.08);
const EAT_ELBOW: Vec3 = Vec3::new(-0.7, -0.6, 0.0);

/// The mouth of head `i`, in its voxels: low in the middle of its front.
fn mouth(m: &Model, i: usize) -> Vec3 {
    let p = &m.parts[i];
    let front = p.boxes.iter().map(|b| b.at[2] + b.size[2] as f32).fold(p.size[2] as f32 * BOX_PX, f32::max);
    let (x, y) = p.boxes.first().map_or((p.size[0] as f32 * 0.5, 0.0), |b| ((b.at[0] + b.size[0] as f32 * 0.5) / BOX_PX, (b.at[1] + b.size[1] as f32 * 0.25) / BOX_PX));
    Vec3::new(x, y, front / BOX_PX)
}

/// A figure that sits, and what its arm does (`Pose`), over the pose it has: each part of it eased.
fn posed(m: &Model, poses: &mut [Mat4], a: &Act) {
    use engine::net::gesture::{EAT, POINT, WAVE};
    let Pose { arm, arm_k, sits, sit_k, t } = a.pose;
    let smooth = |k: f32| k * k * (3.0 - 2.0 * k);
    let part = |n: &str| m.parts.iter().position(|p| p.name == n);
    let pivot = |i: usize| Vec3::from(m.parts[i].pivot);
    let voxel = engine::models::VOXEL;
    let put = |i: usize, at: Vec3, q: glam::Quat| Mat4::from_scale_rotation_translation(Vec3::splat(voxel), q, at) * Mat4::from_translation(-pivot(i));
    let limbs = |arm: &str, fore: &str| Some((part(arm)?, part(fore)?));
    // (an arm's two lengths, shoulder to elbow and elbow to the end of the hand)
    let lengths = |i: usize, j: usize| {
        let foot = m.parts[j].boxes.iter().map(|b| b.at[1]).fold(f32::MAX, f32::min).min(pivot(j).y * BOX_PX) / BOX_PX;
        [(pivot(i) - pivot(j) - Vec3::from(m.parts[j].at.map(|v| v as f32))).length() * voxel, (pivot(j).y - foot) * voxel]
    };
    if let Some(on) = sits.filter(|_| sit_k > 0.0) {
        let mut own = poses.to_vec();
        let floor = m.pose(None, 0.0);
        let (Some(l), Some(r)) = (limbs("leg_l", "shin_l"), limbs("leg_r", "shin_r")) else { return };
        let foot = |j: usize| m.parts[j].boxes.iter().map(|b| b.at[1]).fold(f32::MAX, f32::min) / BOX_PX;
        let ground = floor[l.1].transform_point3(Vec3::Y * foot(l.1)).y;
        let hip = (own[l.0].transform_point3(pivot(l.0)).y + own[r.0].transform_point3(pivot(r.0)).y) * 0.5;
        let down = Mat4::from_translation(Vec3::Y * (ground + SIT_HIPS * voxel - hip));
        own.iter_mut().for_each(|p| *p = down * *p);
        for ((i, j), side, names) in [(l, 1.0, ("arm_l", "fore_l")), (r, -1.0, (ARM, FORE))] {
            let [thigh, shin] = lengths(i, j);
            let at = own[i].transform_point3(pivot(i));
            let turn = |down: f32| glam::Quat::from_rotation_y(side * SIT_APART.to_radians()) * glam::Quat::from_rotation_x(down - std::f32::consts::FRAC_PI_2);
            let up = if on == Sits::Ground { SIT_THIGH } else { 0.0 }.to_radians();
            let q = turn(-up);
            let knee = at + q * Vec3::NEG_Y * thigh;
            // (the heel on the ground, wherever the knee came to)
            let q2 = turn(if on == Sits::Ground { ((knee.y - ground) / shin).clamp(0.0, 1.0).asin() } else { (90.0 - CHAIR_SHIN).to_radians() });
            (own[i], own[j]) = (put(i, at, q), put(j, knee, q2));
            // the arms round the knees, the hands before the shins (they are long: on the knees the elbows would stand out like wings), but for one
            // that carries something
            let Some((i, j)) = limbs(names.0, names.1).filter(|_| !a.hold[(side > 0.0) as usize]) else { continue };
            let (s, long) = (own[i].transform_point3(pivot(i)), lengths(i, j));
            let to = knee + (q2 * Vec3::new(-side * 0.3, -1.3, 1.3)) * voxel;
            let e = elbow(s, to, long, Vec3::new(side, 0.0, -0.35));
            (own[i], own[j]) = (put(i, s, along(e - s)), put(j, e, along(to - e)));
        }
        between(m, poses, &own, smooth(sit_k));
    }
    if arm != 0 && arm_k > 0.0 {
        // (the right arm, unless that one alone has something in it; the food is in the right)
        let left = a.hold[0] && !a.hold[1] && arm & EAT == 0;
        let Some((i, j)) = (if left { limbs("arm_l", "fore_l") } else { limbs(ARM, FORE) }) else { return };
        let side = Vec3::new(if left { 1.0 } else { -1.0 }, 1.0, 1.0);
        let mut own = poses.to_vec();
        let (s, long) = (own[i].transform_point3(pivot(i)), lengths(i, j));
        let [d, d2] = if arm & EAT != 0 {
            let Some(head) = part(HEAD) else { return };
            let to = own[head].transform_point3(mouth(m, head)) + BITE;
            let e = elbow(s, to, long, EAT_ELBOW);
            [e - s, to - e]
        } else if arm & WAVE != 0 {
            let to = (t * WAVE_HZ * std::f64::consts::TAU).sin() as f32 * WAVE_FAR;
            [WAVE_ARM * side, (WAVE_FORE + Vec3::X * to) * side]
        } else {
            debug_assert!(arm & POINT != 0);
            [glam::Quat::from_rotation_y(a.look) * glam::Quat::from_rotation_x(-a.pitch) * Vec3::Z; 2]
        };
        own[i] = put(i, s, along(d));
        own[j] = put(j, s + d.normalize() * long[0], along(d2));
        between(m, poses, &own, smooth(arm_k));
    }
}

/// The end of a figure's right hand in its arm's voxels at rest: under the middle of its forearm's first box.
fn hand_foot(m: &Model) -> Vec3 {
    let find = |n: &str| m.parts.iter().position(|p| p.name == n);
    let Some((a, f)) = find(ARM).zip(find(FORE)) else { return Vec3::new(0.5, 0.0, 1.0) };
    let (p, rest) = (&m.parts[f], m.pose(None, 0.0));
    let Some(b) = p.boxes.first() else { return Vec3::new(0.5, 0.0, 1.0) };
    let of = |k: usize| (b.at[k] + b.size[k] as f32 * 0.5) / BOX_PX;
    let foot = p.boxes.iter().map(|b| b.at[1]).fold(f32::MAX, f32::min) / BOX_PX;
    rest[a].inverse().transform_point3(rest[f].transform_point3(Vec3::new(of(0), foot, of(2))))
}

/// A figure's fist in its pose: the middle of its hand, x to its left, y out of the thumb's side of the fist (up, the forearm
/// level), z along the forearm to the fingers; in metres of the frame `whole` puts the pose in.
fn fist(m: &Model, pose: &[Mat4], whole: Mat4, part: usize) -> Mat4 {
    let p = &m.parts[part];
    let of = |b: &engine::models::Bx, k: usize| (b.at[k] + b.size[k] as f32 * 0.5) / BOX_PX;
    let foot = p.boxes.iter().map(|b| b.at[1]).fold(f32::MAX, f32::min) / BOX_PX;
    let at = p.boxes.first().map_or(Vec3::new(p.size[0] as f32 * 0.5, 0.0, p.size[2] as f32 * 0.5), |b| Vec3::new(of(b, 0), foot + 0.9, of(b, 2)));
    let hand = whole * pose[part];
    let [x, y, z] = [hand.x_axis, hand.y_axis, hand.z_axis].map(|v| v.truncate().normalize_or_zero());
    Mat4::from_cols(x.extend(0.0), z.extend(0.0), (-y).extend(0.0), hand.transform_point3(at).extend(1.0))
}

/// A rover's parts as it is now: its model's "wheel fl" (ahead, left) and so on, "steer" and its lamps' `GLOW`.
fn rover_pose(m: &Model, s: &crate::rovers::Shown) -> Vec<Mat4> {
    let mut poses = m.pose(None, 0.0);
    for (p, part) in poses.iter_mut().zip(&m.parts) {
        let c = Vec3::from(part.pivot);
        let own = match part.name.as_str() {
            GLOW if !s.lamp => Mat4::from_scale(Vec3::ZERO),
            "steer" => Mat4::from_rotation_z(-3.0 * s.steer),
            n => match ["wheel fl", "wheel fr", "wheel bl", "wheel br"].iter().position(|w| *w == n) {
                Some(k) => Mat4::from_translation(Vec3::Y * s.wheels[k] / VOXEL) * Mat4::from_rotation_y(if k < 2 { s.steer } else { 0.0 }) * Mat4::from_rotation_x(s.rolled),
                None => continue,
            },
        };
        *p = *p * Mat4::from_translation(c) * own * Mat4::from_translation(-c);
    }
    poses
}

/// A figure sat down: its thighs level, its shins down, and a driver's arms out to the wheel.
fn riding(m: &Model, poses: &mut [Mat4], drives: bool) {
    let part = |n: &str| m.parts.iter().position(|p| p.name == n);
    for (upper, lower, up, down) in [("leg_l", "shin_l", -1.45, 1.25), ("leg_r", "shin_r", -1.45, 1.25), ("arm_l", "fore_l", -0.75, -0.35), (ARM, FORE, -0.75, -0.35)] {
        let (Some(i), Some(j)) = (part(upper), part(lower)) else { continue };
        let Some(root) = m.up[i].filter(|_| m.up[j] == Some(i) && (drives || upper.starts_with("leg"))) else { continue };
        let about = |p: usize, was: Mat4, a: f32| {
            let c = Vec3::from(m.parts[p].pivot);
            Mat4::from_translation(was.transform_point3(c)) * Mat4::from_rotation_x(a) * Mat4::from_translation(-c)
        };
        let rest = [poses[root].inverse() * poses[i], poses[i].inverse() * poses[j]];
        poses[i] = poses[root] * about(i, rest[0], up);
        poses[j] = poses[i] * about(j, rest[1], down);
    }
}

/// How far over its feet a figure's hips are, a share of its height: sat down it is drawn that much lower.
const HIPS: f64 = 0.36;

/// Figure pose with head pitched and right arm swung forward (ADR 0212), or carrying (`carry`), and so on (`Act`).
fn tweak(m: &Model, poses: &mut [Mat4], a: &Act) {
    let Act { pitch, look, crouch, .. } = *a;
    let swing = if a.hold[0] { 0.0 } else { a.swing };
    if let Some((past, left)) = a.from {
        let was = past.iter().flatten().fold(None, |was: Option<Vec<Mat4>>, &(c, t, share)| {
            let mut own = m.pose(Some(&m.clips[c].name), t);
            if let Some(b) = was {
                between(m, &mut own, &b, 1.0 - share);
            }
            Some(own)
        });
        if let Some(b) = was {
            between(m, poses, &b, left);
        }
    }
    if let Some(drives) = a.rides {
        riding(m, poses, drives);
    }
    carry(m, poses, a);
    let mut turn = |i: Option<usize>, r: Mat4| {
        if let Some(i) = i {
            let c = Vec3::from(m.parts[i].pivot);
            poses[i] = poses[i] * Mat4::from_translation(c) * r * Mat4::from_translation(-c);
        }
    };
    let part = |name: &str| m.parts.iter().position(|p| p.name == name);
    // (to the side first: a figure's head then tips about its own right)
    if look != 0.0 {
        let names: Vec<(&str, &str)> = m.parts.iter().map(|p| (p.name.as_str(), p.parent.as_str())).collect();
        turn(crate::watch::part(&names), Mat4::from_rotation_y(look));
    }
    if pitch != 0.0 {
        turn(part(HEAD), Mat4::from_rotation_x(-pitch));
    }
    if swing != 0.0 {
        turn(part(ARM), Mat4::from_rotation_x(-swing * SWING_ARM));
    }
    // a crouch: everything but the legs (and what hangs from them) turned forward about the root's pivot, the hips
    if crouch != 0.0 {
        let Some(root) = m.up.iter().position(|u| u.is_none()) else { return };
        let hip = poses[root].transform_point3(Vec3::from(m.parts[root].pivot));
        // (as far over as it goes, less what the clip leans already)
        let tip = poses[root].y_axis;
        let crouch = crouch * (1.0 - tip.z.atan2(tip.y) / CROUCH_LEAN).clamp(0.0, 1.0);
        let lean = Mat4::from_translation(hip) * Mat4::from_rotation_x(crouch) * Mat4::from_translation(-hip);
        let on_leg = |mut i: usize| loop {
            if m.parts[i].name.starts_with("leg") {
                break true;
            }
            match m.up[i] {
                Some(k) => i = k,
                None => break false,
            }
        };
        for i in (0..m.parts.len()).filter(|&i| !on_leg(i)) {
            poses[i] = lean * poses[i];
        }
    }
    posed(m, poses, a);
}

/// The clip each `herds::Mind` plays, by its number: stand, graze, wander, flee, sleep, charge; then a bird in the air
/// (`herds::FLYING`).
pub const ACT_CLIPS: [&str; 7] = ["a.idle", "a.eat", "a.walk", "a.run", "a.idle", "a.run", "a.fly"];

/// How far an animal is drawn, m, for one `size` m at its widest: a small one no further than it is a few pixels (a robin 50 m,
/// a hare the whole of `NEAR_M`), so a wood full of birds costs only the near ones.
fn drawn_to(size: f32) -> f64 {
    (size as f64 * 200.0).min(NEAR_M)
}

/// Every creature row's clips for live animals on its model (ADR 0083): `a.idle`, `a.eat`, `a.walk` at its walk
/// speed and `a.run` at its run speed. A row the models refuse is skipped (its animals stand unanimated).
fn animal_clips(list: &mut [Loaded], text: &str) {
    for c in engine::creatures::rows(text).unwrap_or_default() {
        // the players' figures (ADR 0209): the plain ape and every look, which keep its rig, walk by its row at the
        // player's own speeds, so a figure's feet do not slide
        for l in list.iter_mut().filter(|l| c.model == FIGURE && (l.name == FIGURE || l.name.starts_with(crate::looks::LOOKS))) {
            if c.check(Some(&l.model), &|_| true).is_err() {
                continue;
            }
            let (v, run) = (engine::phys::WALK as f32, (engine::phys::WALK * engine::phys::SPRINT) as f32);
            let mut clips = vec![engine::creatures::idle(&l.model, &c), engine::creatures::walk(&l.model, &c, v), engine::creatures::walk(&l.model, &c, run), engine::creatures::act(&l.model, &c, "hurt"), engine::creatures::air(&l.model, &c), engine::creatures::idle(&l.model, &engine::creatures::Creature { lean: 0.0, roll: 0.0, ..c.clone() })];
            for (k, n) in clips.iter_mut().zip([crate::looks::IDLE, crate::looks::WALK, crate::looks::RUN, crate::looks::HURT, crate::looks::AIR, crate::looks::LIE]) {
                k.name = n.into();
            }
            l.model.clips.retain(|k| !k.name.starts_with("p."));
            l.model.clips.extend(clips);
        }
        let Some(l) = list.iter_mut().find(|l| l.name == c.model) else { continue };
        if c.check(Some(&l.model), &|_| true).is_err() {
            continue;
        }
        let mut clips = vec![engine::creatures::idle(&l.model, &c), engine::creatures::act(&l.model, &c, "eat"), engine::creatures::walk(&l.model, &c, c.walk_speed), engine::creatures::walk(&l.model, &c, c.run_speed), engine::creatures::act(&l.model, &c, "hurt"), engine::creatures::act(&l.model, &c, "fly")];
        for (k, n) in clips.iter_mut().zip(["a.idle", "a.eat", "a.walk", "a.run", "a.hurt", "a.fly"]) {
            k.name = n.into();
        }
        l.model.clips.retain(|k| !k.name.starts_with("a."));
        l.model.clips.extend(clips);
    }
}

/// One draw: a part's quads for a run of pieces.
pub struct Draw {
    pub quads: u32,
    pub first: u32,
    pub count: u32,
}

/// A model's state: since when (frame clock), the clip time it read last, and its lasting effects with their points.
struct Run {
    model: String,
    state: String,
    start: f64,
    prev: f64,
    fx: Vec<(crate::fx::Handle, String)>,
}

pub struct Models {
    /// How far the clips of the shafts' parts have played at each pace (`shaft::level`), s: one clock a pace, so a line turns in step;
    /// and the time of the last frame.
    paces: [f64; engine::shaft::LEVELS as usize + 1],
    paced: f64,
    /// The wind where the camera is, east and north, m/s, and the clock cloth swings on (`breeze`): the state
    /// `wind` of a placed model plays on it (ADR 0419, family 4); a state `vane` is turned into it (family 6).
    pub wind: [f32; 2],
    /// The lifts ridden, this client's and every other player's, and how far each rider's feet are over its floor, m ([draft];
    /// `frame::lifted`): drawn there, so a car rises with its rider rather than a cell at a time.
    pub lifted: Vec<(Block, f32)>,
    /// The star telescope looked through ([draft]): not drawn, its tube in the view a dark bar across the sky.
    pub hidden: Option<Block>,
    /// The view's planes, camera-relative (inside where the dot is 0 or more): only what may show is drawn. None: all.
    pub planes: Option<[glam::Vec4; 6]>,
    /// How wide a pixel of the scene is 1 m ahead, m: past where a machine's pixels are less, it is drawn by its `far` ones. 0: never.
    pub pixel: f32,
    /// Where `Loaded::far` lies in the GPU's quads, by model as `list` has them (as its parts): none where it has none.
    far: Vec<[Vec<(u32, u32)>; FAR]>,
    blown: f64,
    rx: Receiver<Vec<Loaded>>,
    /// The watcher's newest set laid out on a worker (`Laid`), each with its number; only the last one asked for (`laying`) is taken.
    laid: (std::sync::mpsc::Sender<(u64, Laid)>, Receiver<(u64, Laid)>),
    laying: u64,
    /// Dressed looks made on a worker (`dressed`, ADR 0300), the names asked for, and the model buffer's quads in use,
    /// where the next dressed one goes (each with the set `gen` its look came from; a replaced set's is dropped).
    dress_tx: std::sync::mpsc::Sender<(u64, Loaded)>,
    dress_rx: Receiver<(u64, Loaded)>,
    dressing: std::collections::HashSet<String>,
    /// The inventory's figure as last drawn (`Models::portrait`), and of what.
    portrait: std::cell::RefCell<Portrait>,
    used: usize,
    /// data/hand.toml's watcher (ADR 0172): it puts the file in force itself; kept so it runs on.
    _hand: Receiver<()>,
    /// `creature=` or the last `/spawn`: whose walk the watcher gives its model at each reading.
    creature: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    /// The models as the GPU has them: each with its parts' first quad and count.
    pub list: Vec<(Loaded, Vec<(u32, u32)>)>,
    /// `model=name[:clip|@state]` and run=models' count: what stands ahead of the camera, and where once placed.
    spec: Option<(String, Option<String>, usize)>,
    spec_state: Option<String>,
    /// The Studio's view: the shown model's scale (a creature's, ADR 0053), else its own.
    spec_scale: Option<f32>,
    /// The Studio's view: where the shown model stands from its cell and how it is turned (`show_place`).
    spec_place: Mat4,
    /// The body the bare arm and the held item pass through on their way to the sun and the lamps (ADR 0119):
    /// the camera's own player's place in the proxy list plus one, 0 none.
    pub hand: u32,
    /// How worn the tool in hand is, 0 new to 1 worn out (`worn`): its head's ends worn back.
    pub held_wear: f32,
    /// The water of a bucket in either hand, first person.
    pub slosh: Slosh,
    /// What each clear pipe near shows in its window now (`Seen`).
    bores: std::collections::HashMap<Block, Seen>,
    /// The players' figures this frame (ADR 0209), and this player's look: its bare arm's model.
    pub figures: Vec<Figure>,
    /// What each figure played last, by its player (`Gait`).
    gaits: std::collections::BTreeMap<u32, Gait>,
    wounds: crate::wounds::Wounds,
    /// What each figure does for others to see and sits on, eased.
    poses: std::collections::BTreeMap<u32, Pose>,
    /// The grapple guns' ropes this frame (ADR 0402): the body, and from where to where, in its frame.
    pub ropes: Vec<(usize, DVec3, DVec3)>,
    /// The power poles' lines this frame ([draft]): the body, and each straight piece of a sagging span from where to where, in its frame.
    pub lines: Vec<(usize, DVec3, DVec3)>,
    /// A stand run's lines (`strung=1`): drawn with the server's, which knows nothing of the stand's poles.
    pub stand_spans: Vec<(Block, Block)>,
    /// The space elevators' tethers and what climbs them ([draft]).
    pub tethers: crate::tethers::Tethers,
    /// The packs mass drivers throw, in flight ([draft], `pods`).
    pub packs: Vec<crate::tethers::Shown>,
    /// The carts this frame (ADR 0402): the body, an ore cart or not, where on the track and which way, in its frame, and its wheels' turns.
    pub carts: Vec<(usize, bool, DVec3, DVec3, f64)>,
    /// The camera drones in sight ([draft]): the body, its middle, the way it faces, and whether it is a player drone.
    pub drones: Vec<(usize, DVec3, DVec3, bool)>,
    /// The rovers in sight (ADR 0627).
    pub rovers: Vec<crate::rovers::Shown>,
    /// What swims near by under Europa's ice.
    pub swimmers: Vec<crate::ocean::Swimmer>,
    /// The bodies of the dead to draw this frame (ADR 0231), and where each lay last drawn: the middle of its box
    /// in its frame (x its right, y up, z its look; from its feet), by (a figure, id).
    pub corpses: Vec<Corpse>,
    pub corpse_mids: std::collections::BTreeMap<(bool, u32), Vec3>,
    /// Their falls, by (a figure, id).
    rags: std::collections::BTreeMap<(bool, u32), crate::ragdoll::Rag>,
    pub look: String,
    /// The looks a player can have (ADR 0209), in the order of their names: the same list on every client.
    pub looks: Vec<String>,
    /// The state "" a clip with events plays in without a state: that clip and nothing else.
    clip_state: State,
    /// Placed model cells asked into a state (`set_state`), and the states playing.
    states: std::collections::HashMap<Block, String>,
    /// The machines at work by their signal light (`set_at_work`).
    at_work: std::collections::HashSet<Block>,
    /// The cells whose state changed since `Glints::step` took them, to ask for their light.
    pub turned: Vec<Block>,
    runs: std::collections::HashMap<Block, Run>,
    /// The lasting effects of things held burning (a torch's flame): by hand (0 the hand, 1 the offhand, then two
    /// a figure: `2 + 2 * id + side`), each its `placed` state's effects (2026-12-01).
    hand_fx: std::collections::HashMap<u64, Vec<crate::fx::Handle>>,
    /// The looping sounds held last frame, each sound's reach, and this frame's state lights (body, place, light).
    held: Vec<String>,
    reach: std::collections::HashMap<String, f32>,
    lamps: Vec<(u16, DVec3, [f32; 3])>,
    /// Furnaces' heat as the server tells it, C (`set_heat`).
    heat: std::collections::HashMap<Block, f32>,
    /// What the gauges of the near boilers show, bar: it eases to their heat's pressure.
    gauges: std::collections::HashMap<Block, f32>,
    /// How every placed model stands (`Stand`), and the models and edits it was worked out with.
    stands: engine::world::FxMap<Block, Stand>,
    stands_seen: (u64, (u64, u64)),
    /// Where the needles of the dials in view stand (ADR 0615).
    needles: crate::dials::Needles,
    /// The Studio's view: the shown model's heat, C (`show_heat`).
    spec_heat: f32,
    /// Furnaces with a crucible in them (`set_pot`, ADR 0325): the crucible's model drawn in the fire.
    pots: std::collections::HashSet<Block>,
    /// The chests whose lids are up (none: since when one is shutting) (`lids`).
    lids: HashMap<Block, Option<f64>>,
    cells: Vec<Block>,
    /// The model blocks being dug and how far, 0 to 1 (`play::cracks`): cracked on the model itself.
    pub cracks: std::collections::HashMap<Block, f32>,
    pub(crate) pieces: Vec<Piece>,
    pub draws: Vec<Draw>,
    /// This frame's stacks lying in piles as models (`piles::lay`, ADR 0114).
    pub piles: Vec<crate::piles::Lying>,
    /// The blocks still to place that have a model ([draft], `piles::planned`), and their draws: seen through, over the finished frame.
    pub planned: Vec<crate::piles::Lying>,
    pub ghosts: Vec<Draw>,
    /// `take` swapped in new models since the last frame.
    reloaded: bool,
    /// Counts the sets of models taken: what a kept look (`hud::Looks`) was made from.
    pub gen: u64,
    /// The blocks wanted as a cube in hand this frame (`want_held`, from the frame's hand and offhand) and those
    /// built; the quads in `list` that are no held cube (`base_len`, `base_used`: a held cube goes after them) and
    /// the paintings' generation it was built from (2026-12-06).
    want_held: Vec<String>,
    held_built: Vec<String>,
    /// The pieces `want_held` names, with their entries (`want_cuts`).
    cut_defs: Vec<(u16, engine::cut::Cut)>,
    /// Each piece's slot pictures, made once (`cut_model`): the held models are built again at every change of hand.
    cut_pics: std::cell::RefCell<std::collections::HashMap<u16, [Option<crate::sprite::Sprite>; 2]>>,
    base_len: usize,
    base_used: usize,
    held_gen: u64,
}

/// How much of a player's height is left, `k` of the way to sitting.
pub(crate) fn seated(k: f32) -> f32 {
    1.0 - 0.3 * k
}

impl Models {
    /// How much of a player's height its figure has, 1 but for one that sits: its shadow's body is the standing one's, pressed (proxy.rs).
    // shortcut: its legs cast no shadow before it; a body of its own when that is missed
    pub fn stature(&self, id: u32) -> f32 {
        seated(self.poses.get(&id).map_or(0.0, |p| p.sit_k))
    }

    pub fn new(a: &crate::Args) -> Models {
        let dir = std::path::PathBuf::from(a.s("models", "data/models"));
        // `creature=name[:speed]` (ADR 0053): that creature's model takes the walk its row makes, as clip `walk`
        let creature = std::sync::Arc::new(std::sync::Mutex::new(a.0.get("creature").cloned()));
        let spawned = creature.clone();
        let kept = std::cell::RefCell::new(Default::default());
        let (effects, sounds) = (std::path::PathBuf::from(a.s("effects", "data/effects.toml")), crate::audio::rows_file());
        // a state is checked against the effects and sounds files: a change to either (or to the creatures) reads
        // the models again, so a model refused for an effect it names loads once the effect is there
        let also = vec![effects.clone(), sounds.clone(), "data/creatures.toml".into()];
        let rx = crate::gpu::watch("models", dir, also, move |d| {
            let mut l = load_keeping(d, &effects, &sounds, &mut kept.borrow_mut());
            // (the spec is taken out first: the lock is never held over the reading, nor a panic here left in it)
            let spec = creature.lock().ok().and_then(|g| g.clone());
            let rows = std::fs::read_to_string("data/creatures.toml").unwrap_or_default();
            if let Some(spec) = &spec {
                creature_walk(&mut l, spec, &rows);
            }
            animal_clips(&mut l, &rows);
            let placed: std::collections::HashSet<String> = (1..=u16::MAX).filter_map(|id| BLOCKS.get(id)?.model.clone()).collect();
            lighten(l.iter_mut().filter(|l| !l.boxes.is_empty() && placed.contains(&l.name)).collect(), 4);
            let any = !l.is_empty();
            (l, any)
        });
        // the swing's numbers (ADR 0172), read again within a second of a change; a bad file keeps those before
        let hand = crate::gpu::watch("hand", std::path::PathBuf::new(), vec!["data/hand.toml".into()], |_| {
            match std::fs::read_to_string("data/hand.toml").map_err(|e| format!("data/hand.toml: {e}")).and_then(|t| engine::hand::Hand::parse(&t)) {
                Ok(h) => engine::hand::HAND.set(h),
                Err(e) => eprintln!("[technoape] {e}; the swing before stays"),
            }
            ((), true)
        });
        let n = if a.s("run", "stand") == "models" { a.get("n", 100usize) } else { a.0.contains_key("model") as usize };
        let spec = a.s("model", "furnace");
        let (spec, state) = spec.split_once('@').map_or((spec.clone(), None), |(n, s)| (n.to_string(), Some(s.to_string())));
        let (name, clip) = spec.split_once(':').map_or((spec.clone(), None), |(n, c)| (n.to_string(), Some(c.to_string())));
        // the reach of the rows in use (`sound_dir=`), else the built-in ones (shortcut: read once at start; a
        // reloaded sounds file's new reach is used from the next run)
        let rows = std::fs::read_to_string(crate::audio::rows_file()).ok().and_then(|t| crate::audio::parse(&t).ok());
        let reach = rows.or_else(|| crate::audio::parse(crate::audio::ROWS_TOML).ok()).unwrap_or_default().into_iter().map(|r| (r.name, r.reach)).collect();
        let (dress_tx, dress_rx) = std::sync::mpsc::channel();
        Models {
            rx,
            laid: std::sync::mpsc::channel(),
            laying: 0,
            dress_tx,
            dress_rx,
            dressing: Default::default(),
            portrait: Default::default(),
            used: 0,
            _hand: hand,
            creature: spawned,
            list: Vec::new(),
            clip_state: State { clip: clip.clone(), ..State::default() },
            spec: (n > 0).then_some((name, clip, n)),
            spec_state: state,
            spec_scale: None,
            spec_place: Mat4::IDENTITY,
            hand: 0,
            held_wear: 0.0,
            slosh: Slosh::default(),
            bores: Default::default(),
            figures: Vec::new(),
            gaits: Default::default(),
            wounds: Default::default(),
            poses: Default::default(),
            ropes: Vec::new(),
            tethers: Default::default(),
            packs: Vec::new(),
            lines: Vec::new(),
            stand_spans: Vec::new(),
            carts: Vec::new(),
            drones: Vec::new(),
            rovers: Vec::new(),
            swimmers: Vec::new(),
            corpses: Vec::new(),
            corpse_mids: Default::default(),
            rags: Default::default(),
            look: FIGURE.into(),
            looks: Vec::new(),
            states: Default::default(),
            at_work: Default::default(),
            turned: Vec::new(),
            runs: Default::default(),
            paces: Default::default(),
            paced: 0.0,
            wind: [0.0; 2],
            lifted: Vec::new(),
            hidden: None,
            planes: None,
            pixel: 0.0,
            far: Vec::new(),
            blown: 0.0,
            hand_fx: Default::default(),
            held: Vec::new(),
            reach,
            lamps: Vec::new(),
            heat: std::collections::HashMap::new(),
            gauges: Default::default(),
            stands: Default::default(),
            stands_seen: Default::default(),
            needles: Default::default(),
            spec_heat: 0.0,
            pots: Default::default(),
            lids: HashMap::new(),
            cells: Vec::new(),
            cracks: Default::default(),
            pieces: Vec::new(),
            draws: Vec::new(),
            piles: Vec::new(),
            planned: Vec::new(),
            ghosts: Vec::new(),
            reloaded: false,
            gen: 0,
            want_held: Vec::new(),
            cut_defs: Vec::new(),
            cut_pics: Default::default(),
            held_built: Vec::new(),
            base_len: 0,
            base_used: 0,
            held_gen: u64::MAX,
        }
    }

    /// The blocks the hand and the offhand hold this frame: their cubes are built by the next `take` (only these,
    /// so the quads of every block need not be kept).
    pub fn want_held<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) {
        self.want_held.clear();
        for n in names {
            if !self.want_held.iter().any(|m| m == n) {
                self.want_held.push(n.to_string());
            }
        }
    }

    /// The pieces in the world's cells this frame (ADR 0420), after `want_held`: their models built with the held
    /// cubes (`cut_model`), each id once.
    pub fn want_cuts(&mut self, cuts: Vec<(u16, engine::cut::Cut)>) {
        self.want_held.extend(cuts.iter().map(|c| format!("{CUT}{}", c.0)));
        self.cut_defs = cuts;
    }


    /// Puts the model in cell `b` into a state (None: back to `idle`), from the next frame.
    pub fn set_state(&mut self, b: Block, state: Option<&str>) {
        let same = self.states.get(&b).map(|s| s.as_str()) == state;
        match state {
            Some(s) if !same => _ = self.states.insert(b, s.to_string()),
            None => _ = self.states.remove(&b),
            _ => {}
        }
        if !same {
            self.turned.push(b);
        }
    }

    /// The lids of the chests that are open (`open`: this player's own and the others'): up while they are, then shut, at `now` seconds
    /// (bugs/2026-12-23_14-01-32). Only a model with a state `open` has one.
    pub fn lids(&mut self, world: &World, open: &[Block], now: f64) {
        for &b in open {
            let name = world.models.get(&b).and_then(|id| BLOCKS.get(*id)).and_then(|d| d.model.as_deref());
            let has = name.is_some_and(|n| self.list.iter().any(|(l, _)| l.name == n && l.life.states.iter().any(|s| s.name == "open")));
            if has && self.lids.get(&b) != Some(&None) {
                self.lids.insert(b, None);
                self.set_state(b, Some("open"));
            }
        }
        let shut: Vec<(Block, Option<f64>)> = self.lids.iter().filter(|(b, _)| !open.contains(b)).map(|(b, t)| (*b, *t)).collect();
        for (b, since) in shut {
            match since {
                None => {
                    self.lids.insert(b, Some(now));
                    self.set_state(b, Some("shut"));
                }
                // (its clip over: at rest)
                Some(t) if now - t > LID_S => {
                    self.lids.remove(&b);
                    self.set_state(b, None);
                }
                _ => {}
            }
        }
    }

    /// The machine at `b` as its fire and its shaft are: `working` with both, `lit` or `turning` with one (a model
    /// with no such state plays its `working`), neither at rest.
    pub fn set_machine(&mut self, b: Block, lit: bool, turning: bool) {
        self.set_state(b, match (lit, turning) {
            (true, true) => Some("working"),
            (true, false) => Some("lit"),
            (false, true) => Some("turning"),
            (false, false) => None,
        });
    }

    /// Whether the machine at `b` is at work by its signal light (`ToClient::Signs`): one no other message sets going (a reactor, a quarry, a
    /// generator) plays its model's `working` by this.
    pub fn set_at_work(&mut self, b: Block, on: bool) {
        if if on { self.at_work.insert(b) } else { self.at_work.remove(&b) } {
            self.turned.push(b);
        }
    }

    /// Whether the furnace at `b` holds a crucible (ADR 0325): it is drawn standing in the fire.
    pub fn set_pot(&mut self, b: Block, on: bool) {
        if on {
            self.pots.insert(b);
        } else {
            self.pots.remove(&b);
        }
    }

    /// A furnace's heat at `b`, C (0: cold, forgotten): its state's light glows by it (ADR 0276).
    pub fn set_heat(&mut self, b: Block, c: f32) {
        if c > 0.0 {
            self.heat.insert(b, c);
        } else {
            self.heat.remove(&b);
        }
    }

    /// The Studio's view: the shown model drawn at `scale` (set after `show`).
    pub fn show_scale(&mut self, scale: f32) {
        self.spec_scale = Some(scale);
    }

    /// The Studio's view: the shown model stands `at` metres from its cell along the cell's x and z, turned by
    /// `yaw` about its floor centre (set after `show`; the Fauna page's walk in a circle).
    pub fn show_place(&mut self, at: [f32; 2], yaw: f32) {
        self.spec_place = Mat4::from_translation(Vec3::new(at[0], 0.0, at[1]) + FLOOR) * Mat4::from_rotation_y(yaw) * Mat4::from_translation(-FLOOR);
    }

    /// The Studio's view: the shown model's state (None: its clip or `idle`).
    pub fn show_state(&mut self, state: Option<&str>) {
        self.spec_state = state.map(str::to_string);
    }

    /// The Studio's view: the shown model's heat, C (0: cold), which its pressure gauge shows.
    pub fn show_heat(&mut self, c: f32) {
        self.spec_heat = c;
    }

    /// The light the model at `b` gives in the state it is in, however far (a lit furnace, a machine at work that glows).
    pub fn glow(&self, world: &World, b: Block) -> Option<[f32; 3]> {
        let st = self.states.get(&b).map(|s| s.as_str()).or_else(|| self.at_work.contains(&b).then_some("working"))?;
        let name = BLOCKS.get(*world.models.get(&b)?)?.model.as_deref()?;
        let l = &self.list.iter().find(|(l, _)| l.name == name)?.0;
        let s = l.life.states.iter().find(|s| s.name == st).or_else(|| l.life.states.iter().find(|s| s.name == "working"))?;
        s.light.as_ref().map(|li| li.rgb.map(|v| v * li.strength))
    }

    /// This frame's lights of the models in a state: (body, place in the world, light).
    pub fn lamps(&self) -> &[(u16, DVec3, [f32; 3])] {
        &self.lamps
    }

    /// The Studio's view (ADR 0049): models come from the returned sender, no longer from the folder's watcher.
    pub fn feed(&mut self) -> std::sync::mpsc::Sender<Vec<Loaded>> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = rx;
        tx
    }

    /// The Studio's view: one model (and its clip) in `cell`, or none.
    pub fn show(&mut self, spec: Option<(String, Option<String>)>, cell: Block) {
        self.spec_scale = None;
        self.spec_place = Mat4::IDENTITY;
        self.clip_state.clip = spec.as_ref().and_then(|s| s.1.clone());
        self.spec = spec.map(|(n, c)| (n, c, 1));
        self.cells = vec![cell];
    }

    /// `/spawn name[:speed]` in a running game: that creature of `data/creatures.toml` walking in place in
    /// `cell`; `/spawn` alone takes it away. A preview for the developer (ADR 0053): this player's eyes only,
    /// nothing lives in the world yet. The answer, or what is wrong, for the chat.
    /// shortcut: the creatures file is read here on the frame thread (small, on a typed command, as the
    /// server's /structure); and a reading of the models already on its way when this runs brings the model
    /// back without the walk until the next save: /spawn again. Both go when creatures are the server's.
    pub fn spawn(&mut self, spec: &str, cell: Block) -> Result<String, String> {
        let text = std::fs::read_to_string("data/creatures.toml").map_err(|e| format!("data/creatures.toml: {e}"))?;
        self.spawn_from(spec, &text, cell)
    }
    pub(crate) fn spawn_from(&mut self, spec: &str, text: &str, cell: Block) -> Result<String, String> {
        let set = |me: &Self, v: Option<String>| {
            if let Ok(mut g) = me.creature.lock() {
                *g = v;
            }
        };
        if spec.is_empty() {
            set(self, None);
            self.show(None, cell);
            return Ok("no creature stands there now".into());
        }
        let (name, speed) = spec.split_once(':').map_or((spec, None), |(n, s)| (n, Some(s)));
        let speed = speed.map(|s| s.parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0).ok_or("usage: /spawn <creature>[:speed]   the speed after ':' is metres a second")).transpose()?;
        let rows = engine::creatures::parse("data/creatures.toml", text, &|m| self.list.iter().find(|(l, _)| l.name == m).map(|(l, _)| l.model.clone()), &|_| true)?;
        let Some(c) = rows.iter().find(|c| c.name == name) else {
            return Err(format!("no creature '{name}'. There are: {}", rows.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")));
        };
        let Some((l, _)) = self.list.iter_mut().find(|(l, _)| l.name == c.model) else { return Err(format!("{name}'s model '{}' is not loaded", c.model)) };
        walk_into(l, c, speed);
        set(self, Some(spec.to_string()));
        self.show(Some((c.model.clone(), Some("walk".into()))), cell);
        Ok(format!("{name} walks in place three blocks ahead of you: a preview, for your eyes only. /spawn alone takes it away"))
    }

    /// A model's picture by its name: 0 a slot's, 1 the ape's large one (ADR 0113).
    pub fn picture(&self, name: &str, k: usize) -> Option<&crate::sprite::Sprite> {
        drawn(&self.list, name).and_then(|m| self.list[m].0.pictures[k].as_ref())
    }

    /// The figure of look `name` with these things in its right and left hand and this pack on its back (`portrait`): made by a
    /// worker once it is asked for, the last one made meanwhile.
    pub fn portrait(&self, name: &str, hold: [Option<&str>; 2], pack: Option<&str>) -> Option<std::rc::Rc<crate::sprite::Sprite>> {
        let l = &self.list[drawn(&self.list, name).or_else(|| drawn(&self.list, FIGURE))?].0;
        let of = |n: Option<&str>| n.and_then(|n| drawn(&self.list, n).or_else(|| drawn(&self.list, &format!("{HELD}{n}")))).map(|m| &self.list[m].0);
        let all = [Some(l), of(hold[0]), of(hold[1]), of(pack)];
        let key: PortraitOf = (self.gen, all.map(|l| l.map(|l| l.name.clone())));
        let mut p = self.portrait.borrow_mut();
        if p.asked.as_ref() != Some(&key) {
            p.asked = Some(key.clone());
            let ([own, right, left, pack], tx) = (all.map(|l| l.map(Loaded::unquad)), p.made.0.clone());
            std::thread::spawn(move || {
                let [own, right, left, pack] = [own, right, left, pack].map(|l| l.map(painted));
                let made = own.and_then(|l| portrait(&l, [right.as_ref(), left.as_ref()], pack.as_ref()));
                let _ = tx.send((key, made));
            });
        }
        while let Ok((key, made)) = p.made.1.try_recv() {
            if p.asked.as_ref() == Some(&key) {
                p.shown = made.map(std::rc::Rc::new);
            }
        }
        p.shown.clone()
    }

    /// A model's bounds at rest in its cell's metres, lowest and highest corner, by name (the box a torch's or shaft's
    /// outline is drawn on, bugs/2026-12-06_15-05-21); None if no model of that name is loaded with something to draw.
    pub fn bounds(&self, name: &str) -> Option<[Vec3; 2]> {
        drawn(&self.list, name).map(|m| self.list[m].0.bounds)
    }

    /// The half width in metres of model `name`'s footprint lying in a pile, whichever way it is turned (its
    /// contact shadow's, `piles::shade`); None when no model of that name has anything to draw.
    pub fn lying_half(&self, name: &str, item: bool, tool: bool) -> Option<f32> {
        let (s, _, [a, b]) = self.list[drawn(&self.list, name)?].0.lying(item, tool);
        Some(0.5 * s * (b.x - a.x).hypot(b.z - a.z))
    }

    /// The scale model `name` of a block lies in a pile at (`Lying::fit` over it is its scale of a whole cell's).
    pub fn lying_scale(&self, name: &str) -> Option<f32> {
        Some(self.list[drawn(&self.list, name)?].0.lying(false, false).0)
    }

    /// Whether a model of this name is loaded with something to draw (ADR 0114: a painted one whose painting is
    /// missing or refused has none): the one test the hand, a pile and a slot's picture make.
    pub fn has(&self, name: &str) -> bool {
        drawn(&self.list, name).is_some()
    }

    /// Look `look` dressed in `wear` (ADR 0300): its name when it is made; else asked of a worker once, and the
    /// look undressed meanwhile (or when it cannot be dressed).
    pub fn dressed(&mut self, look: &str, wear: [u16; 5]) -> String {
        let name = dressed_name(look, wear);
        if name == look || drawn(&self.list, &name).is_some() {
            return name;
        }
        if self.dressing.insert(name) {
            if let Some((base, _)) = self.list.iter().find(|(l, _)| l.name == look && l.paint.is_some()) {
                let (base, tx, gen) = (base.clone(), self.dress_tx.clone(), self.gen);
                std::thread::spawn(move || {
                    if let Some(l) = dress(&base, wear) {
                        let _ = tx.send((gen, l));
                    }
                });
            }
        }
        look.to_string()
    }

    /// Swaps in the watcher's newest models once a worker has laid them out (on the frame's thread that took 40 ms): one copy of
    /// their quads, on the graphics card; and puts the dressed looks made since after them (a new set drops them, to be made again
    /// from its looks).
    pub fn take(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, buf: &wgpu::Buffer) {
        if let Some(set) = self.rx.try_iter().last() {
            self.laying += 1;
            let (n, tx, device) = (self.laying, self.laid.0.clone(), device.clone());
            let few = set.iter().flat_map(|l| &l.quads).map(Vec::len).sum::<usize>() < 1 << 16;
            let lay = move || drop(tx.send((n, Laid::of(set, &device))));
            // (few, as the Studio's one model: at once, to be seen in this frame)
            if few {
                lay();
            } else {
                std::thread::spawn(lay);
            }
        }
        let laying = self.laying;
        let Some((_, set)) = self.laid.1.try_iter().filter(|l| l.0 == laying).last() else {
            for (gen, l) in self.dress_rx.try_iter().collect::<Vec<_>>() {
                if gen != self.gen || !self.dressing.contains(&l.name) || drawn(&self.list, &l.name).is_some() {
                    continue;
                }
                // (the held cubes go after every file model and dressed look: the look is put where they were, and
                // only the file models and the looks before it count against the room)
                self.drop_held();
                if self.put(l) {
                    write_quads(&self.list[self.base_len..], queue, buf);
                    self.based();
                }
            }
            self.sync_held(queue, buf);
            return;
        };
        self.dressing.clear();
        // (the old set's hundreds of thousands of small lists take their time to free as well)
        let old = (std::mem::replace(&mut self.list, set.list), std::mem::replace(&mut self.far, set.far));
        std::thread::spawn(move || drop(old));
        if let Some(from) = &set.quads {
            let mut to = device.create_command_encoder(&Default::default());
            to.copy_buffer_to_buffer(from, 0, buf, 0, from.size());
            queue.submit([to.finish()]);
        }
        self.used = set.used;
        self.based();
        self.looks = self.list.iter().map(|l| l.0.name.clone()).filter(|n| n.starts_with(crate::looks::LOOKS) && !n.contains(DRESSED)).collect();
        self.looks.sort();
        self.reloaded = true;
        self.gen += 1;
        eprintln!("[technoape] models: {} loaded, {} quads, {} more for far off", self.list.len(), set.own, set.used - set.own);
        self.sync_held(queue, buf);
    }

    /// Puts a model's quads after all the others'; false when there is no room for them.
    fn put(&mut self, l: Loaded) -> bool {
        let (parts, words) = lay(&l, self.used as u32);
        if self.used + words.len() > MAX_MQUADS {
            return false;
        }
        self.used += words.len();
        self.list.push((l, parts));
        true
    }

    /// All that is in `list` now stays there: the held cubes go after it, and none is built.
    fn based(&mut self) {
        (self.base_len, self.base_used) = (self.list.len(), self.used);
        self.held_built.clear();
    }

    /// Drops the held cubes at the end of `list` (before a dressed look goes there, or another hand).
    fn drop_held(&mut self) {
        self.list.truncate(self.base_len);
        self.used = self.base_used;
        self.held_built.clear();
    }

    /// Builds the cubes in hand that this frame's hand and offhand ask for (`want_held`), and only those: one 16 x 16
    /// painted box's quads a cube, after every file model. Built again when another block is held or the paintings
    /// reload; a block with no painting has none (the HUD's cube draws it).
    fn sync_held(&mut self, queue: &wgpu::Queue, buf: &wgpu::Buffer) {
        let defs = std::mem::take(&mut self.cut_defs);
        let pics = std::mem::take(&mut self.cut_pics);
        let cube = |n: &str| match n.strip_prefix(CUT) {
            Some(id) => defs.iter().find(|d| id.parse() == Ok(d.0)).and_then(|d| cut_model(d.0, &d.1, |l, p| pics.borrow_mut().entry(d.0).or_insert_with(|| pictures(l, Some(p))).clone())),
            None => held_block(n),
        };
        let built = self.build_held(crate::gpu::PAINT_GEN.load(std::sync::atomic::Ordering::Relaxed), cube);
        self.cut_defs = defs;
        self.cut_pics = pics;
        if built {
            write_quads(&self.list[self.base_len..], queue, buf);
        }
    }

    /// `sync_held` without the GPU: `cube` makes a block's, `gen` the paintings' generation; whether they were
    /// built anew.
    fn build_held(&mut self, gen: u64, cube: impl Fn(&str) -> Option<Loaded>) -> bool {
        if self.held_built == self.want_held && self.held_gen == gen {
            return false;
        }
        // (those already made are kept: a neighbour scrolling through blocks makes one cube a step, not every piece again)
        let mut old: Vec<Loaded> = if self.held_gen == gen && !self.held_built.is_empty() { self.list.drain(self.base_len..).map(|l| l.0).collect() } else { Vec::new() };
        self.drop_held();
        for name in self.want_held.clone() {
            let kept = old.iter().position(|l| l.name.strip_prefix(HELD) == Some(name.as_str())).map(|k| old.swap_remove(k));
            let Some(l) = kept.or_else(|| cube(&name)) else { continue };
            if !self.put(l) {
                eprintln!("[technoape] models: {HELD}{name} not drawn, more than {MAX_MQUADS} quads in all");
            }
        }
        self.held_built = self.want_held.clone();
        self.held_gen = gen;
        true
    }

    /// This frame's pieces and draws, uploaded. `cams`: per body the camera there and the turn into the
    /// camera's frame (frame.rs); `eye`: the camera's place, look and up in body `cf`'s frame; `hand`: what is
    /// held at the lower right, None when nothing is shown there (ADR 0115).
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&mut self, world: &World, cams: &[(DVec3, DMat3)], cf: usize, eye: (DVec3, DVec3, DVec3), t: f64, hand: Option<Hand>, herd: &[Beast], fx: &mut crate::fx::Fx, audio: &mut crate::audio::Audio) {
        self.pieces.clear();
        self.draws.clear();
        self.ghosts.clear();
        self.lamps.clear();
        // new models: the states' lasting effects start again from the files as they are now
        if std::mem::take(&mut self.reloaded) || self.list.is_empty() {
            for r in self.runs.values_mut() {
                r.fx.drain(..).for_each(|(h, _)| fx.stop(h));
            }
        }
        if self.list.is_empty() {
            // none left (every file refused): nothing plays on unseen
            self.runs.clear();
            self.held.drain(..).for_each(|n| audio.hold(&n, 0.0));
            return;
        }
        // the cells ahead for model= and run=models, once: a widening fan, 1.5 m apart, 3 m out at first
        if let (Some((_, _, n)), true) = (&self.spec, self.cells.is_empty()) {
            let pl = &world.bodies[0];
            let up = (eye.0 - pl.centre).normalize();
            let ahead = (eye.1 - up * eye.1.dot(up)).normalize_or(DVec3::X);
            let side = up.cross(ahead);
            let mut a = 3.0;
            while self.cells.len() < *n {
                let mut b = -(0.6 * a / 1.5f64).floor() * 1.5;
                while b <= 0.6 * a && self.cells.len() < *n {
                    let d = (eye.0 + ahead * a + side * b - pl.centre).normalize();
                    self.cells.push(world.air_over_ground(0, d));
                    b += 1.5;
                }
                a += 1.5;
            }        }
        // (round every hour, a whole number of every clip's turns: a clip's time is an f32)
        // shortcut: a part jumps to the next pace's clock as its speed doubles; a clock a network if that is seen
        let dt = (t - std::mem::replace(&mut self.paced, t)).clamp(0.0, 1.0);
        self.paces.iter_mut().zip(0..).for_each(|(c, l)| *c = (*c + dt * engine::shaft::pace(l)) % 3600.0);
        self.blown = (self.blown + dt * breeze(self.wind[0].hypot(self.wind[1]))) % 3600.0;
        // (the models by name: a big factory asks for thousands a frame among the hundreds)
        let mut names: HashMap<&str, usize> = HashMap::with_capacity(self.list.len());
        for (m, (l, _)) in self.list.iter().enumerate() {
            names.entry(&l.name).or_insert(m);
        }
        let by_name = |n: &str| names.get(n).copied();
        // the models asked into a state: (cell, model, state, clock)
        // (the states borrowed, never a String per cell per frame)
        let mut asked: Vec<(Block, usize, &str, f64)> = Vec::new();
        if let (Some((name, _, _)), Some(st)) = (&self.spec, &self.spec_state) {
            if let Some(m) = by_name(name) {
                asked.extend(self.cells.iter().enumerate().map(|(k, b)| (*b, m, st.as_str(), t + k as f64 * 0.37)));
            }
        }
        // a clip with events and no state (`model=boar:walk` of a creature): its events fire, as the state "" whose
        // clip it is; the clock as without a state, so the drawing is unchanged
        if let (Some((name, Some(clip), _)), None) = (&self.spec, &self.spec_state) {
            if let Some(m) = by_name(name).filter(|m| self.list[*m].0.life.events.iter().any(|(n, e)| n == clip && !e.is_empty())) {
                asked.extend(self.cells.iter().enumerate().map(|(k, b)| (*b, m, "", t + k as f64 * 0.37)));
            }
        }
        let off = |b: &Block| cams.get(b.body as usize).map_or(f64::MAX, |c| (world.block_centre(*b) - c.0).length());
        // (a factory has them by the ten thousand: first by whole blocks, on the camera's own face, without a look at the world)
        let eyes: Vec<Option<Block>> = cams.iter().enumerate().map(|(i, c)| world.loaded(i).then(|| world.block_at(c.0)).filter(|e| e.body as usize == i)).collect();
        let beyond = |b: &Block, m: f64| match eyes.get(b.body as usize) {
            Some(Some(e)) => e.face == b.face && (e.pos - b.pos).abs().max_element() as f64 > 2.0 * m,
            _ => false,
        };
        for (b, st) in &self.states {
            if beyond(b, SMOKE_M) {
                continue;
            }
            let far = off(b);
            if far > SMOKE_M {
                continue;
            }
            // (a cube, with no model to draw, plays the states of the one of its own name: a formed boiler's top casing whistles)
            let model = match world.models.get(b) {
                Some(id) => BLOCKS.get(*id).and_then(|d| d.model.as_deref()),
                None => BLOCKS.get(world.block(*b)).map(|d| d.name.as_str()),
            };
            if let Some(m) = model.and_then(by_name) {
                let states = &self.list[m].0.life.states;
                let s = states.iter().find(|s| &s.name == st);
                let has = s.is_some();
                // (too far for its parts to be drawn: only what smokes goes on)
                if far > NEAR_M && s.or_else(|| states.iter().find(|s| s.name == "working")).is_none_or(|s| s.effects.is_empty()) {
                    continue;
                }
                // (a part that stands, lit, and one a film sets turning, by the plain clock)
                let clock = world.turning.get(b).map_or(t, |l| self.paces[*l as usize]);
                asked.push((*b, m, if has { st.as_str() } else { "working" }, clock));
            }
        }
        // a machine at work by its signal light alone, near
        for b in self.at_work.iter().filter(|b| !beyond(b, NEAR_M) && !self.states.contains_key(b)) {
            let Some(m) = world.models.get(b).and_then(|id| BLOCKS.get(*id)?.model.as_deref()).and_then(by_name) else { continue };
            if self.list[m].0.life.states.iter().any(|s| s.name == "working") && off(b) < NEAR_M {
                asked.push((*b, m, "working", t));
            }
        }
        // A placed model with a state `placed` plays it while near and asked into no other (a torch's flame, ADR 0117); a flame under
        // water or without oxygen is out (`World::flame_out`). What the world moves (ADR 0419): cloth and chimes play `wind` on the
        // wind's clock (family 4); a `vane` is held at the clip time turning it into the wind; a chimney cap plays `over fire` while
        // something works under it (family 6). Near ones only; none with `placed` or asked into another.
        // (by the block's row, looked up once a frame: most placed models have none of the four)
        let mut own: engine::world::FxMap<u16, Option<(usize, [bool; 5])>> = Default::default();
        let mut suns = vec![None; world.bodies.len()];
        for (b, id) in &world.models {
            let of = || {
                let m = by_name(BLOCKS.get(*id)?.model.as_deref()?)?;
                let has = [PLACED, WIND, VANE, OVER_FIRE, SUN[0]].map(|n| self.list[m].0.life.states.iter().any(|s| s.name == n));
                has.contains(&true).then_some((m, has))
            };
            let Some((m, [placed, wind, vane, over, sun])) = *own.entry(*id).or_insert_with(of) else { continue };
            if self.states.contains_key(b) || (world.block_centre(*b) - cams[b.body as usize].0).length() >= NEAR_M {
                continue;
            }
            if placed {
                if !(BLOCKS.get(*id).is_some_and(|d| d.flame) && world.flame_out(*b)) {
                    asked.push((*b, m, PLACED, t));
                }
                continue;
            }
            // (each a little out of step with its neighbour, by its cell)
            let step = (b.pos.x * 7 + b.pos.y * 13).rem_euclid(10) as f64 * 0.11;
            if wind || vane {
                if let Some((st, at)) = by_wind(world, *b, wind, vane, self.wind, self.blown, step) {
                    asked.push((*b, m, st, at));
                }
            } else if sun {
                let to = *suns[b.body as usize].get_or_insert_with(|| engine::power::to_sun(world, b.body as usize));
                let (st, at) = by_sun(world, *b, to);
                asked.push((*b, m, st, at));
            } else if over && over_fire(world, *b, &|c| self.states.get(&c).is_some_and(|s| s != "turning")) {
                asked.push((*b, m, OVER_FIRE, t));
            }
        }
        forget_changed(&mut self.stands, &mut self.stands_seen, self.gen, world);
        // each one's clip and time, for the drawing below
        let mut posed: engine::world::FxMap<Block, (Option<usize>, f64)> = Default::default();
        let mut held = Hall::default();
        for (b, m, st, clock) in asked {
            let l = &self.list[m].0;
            let s = match l.life.states.iter().find(|s| s.name == st) {
                Some(s) => s,
                None if st.is_empty() => &self.clip_state,
                None => continue,
            };
            // (the parts of a shaft's line, and belts, on one clock, so one placed later turns in step with the rest)
            let line = world.models.get(&b).is_some_and(|id| engine::shaft::SHAFTS.of(*id).is_some() || engine::belt::runs(*id).is_some());
            let (start, prev) = if st.is_empty() || line || st == WIND || st == VANE || SUN.contains(&st) { (0.0, clock) } else { (clock, -1e-9) };
            let run = self.runs.entry(b).or_insert_with(|| Run { model: l.name.clone(), state: st.to_string(), start, prev, fx: Vec::new() });
            if run.model != l.name || run.state != st {
                for (h, _) in run.fx.drain(..) {
                    fx.stop(h);
                }
                (run.model, run.state, run.start, run.prev) = (l.name.clone(), st.to_string(), start, prev);
            }
            let ct = clock - run.start;
            // (another pace's clock: nothing happened between the two)
            if line && (ct < run.prev || ct > run.prev + 4.0) {
                run.prev = ct;
            }
            let ci = s.clip.as_deref().and_then(|c| l.model.clips.iter().position(|k| k.name == c)).or_else(|| l.model.clips.iter().position(|c| c.name == "idle"));
            // (only for one with a point asked for: most of a factory's have none)
            let poses = std::cell::OnceCell::new();
            // (the shown model's cells in the view's square frame, as it is drawn)
            let stand = world.models.get(&b).map(|id| *self.stands.entry(b).or_insert_with(|| Stand::of(world, b, *id, &by_name)));
            let shown = self.spec.is_some() && self.cells.contains(&b);
            let [o, x, y, z] = if shown { view_axes(world, b) } else { stand.map_or_else(|| cell_axes(world, b), |s| s.axes_in(world, b)) };
            let lean = stand.and_then(|s| s.lean).unwrap_or_else(|| lean(world, b));
            let place = |p: Vec3| {
                let p = lean.transform_point3(FLOOR + (p - FLOOR) * l.scale);
                o + x * p.x as f64 + y * p.y as f64 + z * p.z as f64
            };
            let point = |n: Option<&str>| place(n.and_then(|n| l.model.point_at(poses.get_or_init(|| l.model.pose(ci.map(|c| l.model.clips[c].name.as_str()), ct as f32)), n)).unwrap_or(FLOOR));
            let body = &world.bodies[b.body as usize];
            let floor = body.layer_r(b.pos.z as f64);
            let at = |p: DVec3| crate::fx::At::point(b.body, p - body.centre, DVec3::ZERO, floor);
            if run.fx.is_empty() {
                // a placed block that gives light is its own lamp: its effects' glow adds none (ADR 0117)
                let lit = world.models.get(&b).and_then(|id| BLOCKS.get(*id)).is_some_and(|d| d.light != [0.0; 3]);
                for e in &s.effects {
                    if let Some(h) = fx.start(&e.effect, &at(point(Some(&e.point)))) {
                        if lit {
                            fx.unlit(h);
                        }
                        run.fx.push((h, e.point.clone()));
                    }
                }
            } else {
                for (h, p) in &run.fx {
                    fx.moved(*h, &at(point(Some(p))));
                }
            }
            if let Some((c, evs)) = ci.and_then(|c| l.life.events.iter().find(|(n, _)| *n == l.model.clips[c].name).map(|(_, e)| (c, e))) {
                for e in events_between(&l.model.clips[c], evs, run.prev, ct) {
                    let p = point(e.point.as_deref());
                    if let Some(snd) = &e.sound {
                        audio.play(snd, Some(p), 1.0, 1.0, false);
                    }
                    if let Some(ef) = &e.effect {
                        fx.play_named(ef, &at(p));
                    }
                }
            }
            run.prev = ct;
            if let Some(snd) = &s.sound {
                held.add(snd, point(None) - eye.0, self.reach.get(snd).copied().unwrap_or(16.0));
            }
            if let Some(li) = &s.light {
                // a furnace's light by its heat (ADR 0276): glowing metal's colour, dim and red while it warms,
                // twice as strong white-hot; the state's own colour where none is told
                // (none by a boiler's, its water's: its fire is as bright cold)
                let rgb = match self.heat.get(&b) {
                    Some(&c) if !l.model.parts.iter().any(|p| p.name == NEEDLE) => {
                        let (g, k) = (crate::inventory::glow_colour(c), li.strength * glow_strength(c));
                        [g[0] * k, g[1] * k, g[2] * k]
                    }
                    _ => li.rgb.map(|v| v * li.strength),
                };
                self.lamps.push((b.body, point(Some(&li.point)), rgb));
            }
            posed.insert(b, (ci, ct));
        }
        // states no longer asked for: their effects stop, their particles live out
        self.runs.retain(|b, r| {
            let keep = posed.contains_key(b);
            if !keep {
                r.fx.iter().for_each(|(h, _)| fx.stop(*h));
            }
            keep
        });
        let held = held.heard(&self.held);
        for name in std::mem::take(&mut self.held) {
            if !held.iter().any(|h| h.0 == name) {
                audio.hold(&name, 0.0);
            }
        }
        for (name, g, way) in &held {
            audio.hold_from(name, *g * audio.carry, *way);
        }
        self.held = held.into_iter().map(|h| h.0).collect();
        // what to draw: (model, clip, time, its cell's frame or the hand's, in the camera's frame)
        let mut inst: Vec<Vec<(Option<usize>, f64, Mat4, u32, f32)>> = vec![Vec::new(); self.list.len()];
        let idles: Vec<Option<usize>> = self.list.iter().map(|(l, _)| l.model.clips.iter().position(|c| c.name == "idle")).collect();
        let idle = |m: usize| idles[m];
        // (by model and place in its instances: whether its fire burns, and what its gauge shows, bar; none listed, neither)
        let mut alight: std::collections::HashMap<(usize, usize), (bool, f32)> = Default::default();
        let burns = |st: Option<&String>| st.is_some_and(|s| s == "lit" || s == "working");
        if let Some((name, clip, _)) = &self.spec {
            if let Some(m) = by_name(name) {
                let c = clip.as_deref().and_then(|c| self.list[m].0.model.clips.iter().position(|k| k.name == c)).or_else(|| idle(m)).or((!self.list[m].0.model.clips.is_empty()).then_some(0));
                for (k, b) in self.cells.iter().enumerate() {
                    let (c, t) = posed.get(b).copied().unwrap_or((c, t + k as f64 * 0.37));
                    alight.insert((m, inst[m].len()), (burns(self.spec_state.as_ref()), engine::boiler::bar(self.spec_heat)));
                    inst[m].push((c, t, frame_of(view_axes(world, *b), cams, *b) * self.spec_place, b.body as u32, self.spec_scale.unwrap_or(self.list[m].0.scale)));
                }
            }
        }
        let pot = by_name("crucible");
        // (by model and place in its instances: the sides joined, for its connected looks; none listed, none)
        let mut joined: std::collections::HashMap<(usize, usize), u8> = Default::default();
        // (by model and place in its instances: how far its dig is, 1 to 255)
        let mut cracked: std::collections::HashMap<(usize, usize), u32> = Default::default();
        // (by model and place in its instances: what a clear pipe's window shows)
        let mut bores: std::collections::HashMap<(usize, usize), Seen> = Default::default();
        self.gauges.retain(|b, _| world.models.contains_key(b));
        // (by model and place in its instances: what a dial shows)
        let mut shown_by: std::collections::HashMap<(usize, usize), crate::dials::Shows> = Default::default();
        self.needles.tidy();
        self.bores.retain(|b, _| world.models.get(b).is_some_and(|id| engine::pipes::is_clear(*id)));
        for (b, id) in world.models.iter().filter(|(b, _)| self.hidden != Some(**b)) {
            // (one too far to be drawn is not worked out)
            if beyond(b, NEAR_M) || !self.stands.contains_key(b) && off(b) > NEAR_M + 2.0 {
                continue;
            }
            let s = *self.stands.entry(*b).or_insert_with(|| Stand::of(world, *b, *id, &by_name));
            let crack = self.cracks.get(b).map(|k| (k * 255.0) as u32 & 255).filter(|k| *k > 0);
            // a piece (ADR 0420): its own model at scale 2 when it is built, else the row's plain one
            if let Some(m) = Some(*id).filter(|id| engine::cut::is(*id)).and_then(|id| by_name(&format!("{HELD}{CUT}{id}"))) {
                let x = frame_of(s.axes_in(world, *b), cams, *b);
                if (x.w_axis.truncate().length() as f64) < NEAR_M {
                    crack.map(|k| cracked.insert((m, inst[m].len()), k));
                    inst[m].push((idle(m), t, x, b.body as u32, 2.0));
                }
                continue;
            }
            let Some(m) = s.model else { continue };
            let x = frame_of(s.axes_in(world, *b), cams, *b);
            if (x.w_axis.truncate().length() as f64) < NEAR_M {
                let x = x * s.lean.unwrap_or_else(|| lean(world, *b)) * self.lifted.iter().find(|l| l.0 == *b).map_or(Mat4::IDENTITY, |l| Mat4::from_translation(Vec3::Y * l.1));
                let (c, t) = posed.get(b).copied().unwrap_or((idle(m), t));
                if self.list[m].0.links.iter().any(|&l| l != 0) {
                    let on = s.on;
                    joined.insert((m, inst[m].len()), on);
                    if engine::pipes::is_clear(*id) {
                        // what the server last told of it (once a second): the level eases there, the water moves on at its speed
                        let (fill, _, steam, _, flow, kind) = world.told_pipes.get(b).copied().unwrap_or_default();
                        // (the grid's j is the model's x and its i the z; `RUNS`' order)
                        let v = [flow[1], flow[0], flow[2]].map(|v| v as f32 / 16.0);
                        let want = fill as f32 / 100.0;
                        let s = self.bores.entry(*b).or_insert(Seen { level: want, ..Default::default() });
                        // (where it turns, the way it lay unless another is clearly faster: a corner's two are nearly one)
                        let axis = RUNS.iter().position(|r| *r == on).unwrap_or_else(|| (0..3).fold(s.axis, |a, k| if v[k].abs() > v[a].abs() + 0.15 { k } else { a }));
                        s.level += (want - s.level) * (dt as f32 * 3.0).min(1.0);
                        s.speed += (v[axis] - s.speed) * (dt as f32 * 3.0).min(1.0);
                        (s.axis, s.steam, s.tint) = (axis, steam > 0, tint_of(kind));
                        s.moved = (s.moved + s.speed * 32.0 * dt as f32).rem_euclid(BORE[2]);
                        bores.insert((m, inst[m].len()), *s);
                    }
                }
                let (fire, hot) = (burns(self.states.get(b)), self.heat.get(b));
                if fire || hot.is_some() || self.gauges.contains_key(b) {
                    let bar = hot.map_or(0.0, |c| engine::boiler::bar(*c));
                    let g = self.gauges.entry(*b).or_insert(bar);
                    *g += (bar - *g) * (dt as f32 * 1.5).min(1.0);
                    alight.insert((m, inst[m].len()), (fire, *g));
                }
                crack.map(|k| cracked.insert((m, inst[m].len()), k));
                if let Some(s) = crate::dials::wall(world, *b, *id) {
                    shown_by.insert((m, inst[m].len()), self.needles.ease(s, dt as f32));
                }
                inst[m].push((c, t, x, b.body as u32, 1.0));
                // a crucible in the fire (ADR 0325): its model, smaller, standing on the embers
                if let Some(p) = pot.filter(|_| self.pots.contains(b)) {
                    inst[p].push((idle(p), t, x * Mat4::from_translation(Vec3::Y * POT_LIFT), b.body as u32, POT_SCALE));
                }
            }
        }
        // (per model and instance: shadow body to pass, head pitch, arm swing, an animal's watch)
        let mut tweaks: std::collections::BTreeMap<(usize, usize), Act> = std::collections::BTreeMap::new();
        // the wounds on the hurt (ADR 0229): their frames, bodies and shadow passes, drawn after the figures
        let mut hurt: Vec<((usize, Mat4), u32, u32)> = Vec::new();
        // (by model and place in its instances: its red flash, `flash`)
        let mut flashes: std::collections::BTreeMap<(usize, usize), u32> = std::collections::BTreeMap::new();
        // the animals (ADR 0083): the clip of what each does, each a little out of step with the others; the
        // model's floor centre on its feet, its +z along its look
        for a in herd {
            let Some(m) = by_name(&a.model) else { continue };
            let up = (a.pos - world.bodies[0].centre).normalize_or(DVec3::Z);
            let z = (a.fwd - up * a.fwd.dot(up)).normalize_or(up.any_orthonormal_vector());
            let x = up.cross(z);
            let o = a.pos - (x + z) * 0.5;
            let (cam, turn) = cams[0];
            let [lo, hi] = self.list[m].0.bounds;
            if (o - cam).length() > drawn_to((hi - lo).max_element() * a.scale) {
                continue;
            }
            let model = &self.list[m].0.model;
            let c = model.clips.iter().position(|k| k.name == ACT_CLIPS[(a.act as usize).min(ACT_CLIPS.len() - 1)]).or_else(|| idle(m));
            // just hurt: its flinch (ADR 0229)
            let (c, ct) = match model.clips.iter().position(|k| k.name == "a.hurt") {
                Some(h) if a.since < FLINCH_S => (Some(h), a.since as f64),
                _ => (c, t + a.id as f64 * 0.37),
            };
            let f = (DMat4::from_mat3(turn) * DMat4::from_cols(x.extend(0.0), up.extend(0.0), z.extend(0.0), (o - cam).extend(1.0))).as_mat4();
            if a.look != 0.0 {
                tweaks.insert((m, inst[m].len()), Act { look: a.look, ..Act::default() });
            }
            flashes.insert((m, inst[m].len()), flash(a.since));
            inst[m].push((c, ct, f, 0, a.scale));
            if a.hurt > 0 {
                let mut pose = model.pose(c.map(|c| model.clips[c].name.as_str()), ct as f32);
                tweak(model, &mut pose, &Act { look: a.look, ..Act::default() });
                let whole = f * about_floor(a.scale);
                let blow = a.blow.map(|(from, way)| Blow { from: (turn * (a.pos + from - cam)).as_vec3(), way: (turn * way).as_vec3() });
                let spots = self.wounds.living(Whose { dead: false, figure: false, id: a.id }, Drawn { name: &a.model, m: model, whole, pose: &pose }, a.hurt, blow);
                hurt.extend(wounds_on(whole, &pose, spots).map(|w| (w, 0, 0)));
            }
        }
        // the players' figures (ADR 0209; the camera's own in third person, ADR 0208): each its look's model on its
        // feet, as tall as the player's box and its middle on the player's, as its shadow's boxes (proxy.rs), its +z
        // along the look
        // (by model and place in its instances: the shadows' body to pass, the head's pitch, the arm's swing)
        // the things held this frame, for their flames: key (`hand_fx`), model, frame in the camera's, body
        let mut flames: Vec<(u64, usize, Mat4, usize)> = Vec::new();
        self.gaits.retain(|id, _| self.figures.iter().any(|g| g.id == *id));
        self.poses.retain(|id, _| self.figures.iter().any(|g| g.id == *id));
        for g in &self.figures {
            let Some(m) = by_name(&g.look).or_else(|| by_name(FIGURE)) else { continue };
            let l = &self.list[m].0;
            let [lo, hi] = l.bounds;
            let z = (g.fwd - g.up * g.fwd.dot(g.up)).normalize_or(g.up.any_orthonormal_vector());
            let turn = cams.get(g.body).map_or(DMat3::IDENTITY, |c| c.1);
            let at = g.at - if g.rides.is_some() { g.up * HIPS * engine::phys::HEIGHT } else { DVec3::ZERO };
            let f = DMat4::from_mat3(turn) * DMat4::from_cols(g.up.cross(z).extend(0.0), g.up.extend(0.0), z.extend(0.0), at.extend(1.0));
            let fit = Mat4::from_scale(Vec3::splat(engine::phys::HEIGHT as f32 / (hi.y - lo.y).max(1e-3))) * Mat4::from_translation(-Vec3::new((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5));
            // a swimmer lies forward about its middle
            let mid = Vec3::Y * (engine::phys::HEIGHT as f32 * 0.5);
            let whole = f.as_mat4() * Mat4::from_translation(mid) * Mat4::from_rotation_x(g.lean) * Mat4::from_translation(-mid) * fit;
            // just hurt: its flinch (ADR 0229)
            let find = |n: &str| l.model.clips.iter().position(|k| k.name == n);
            let (name, gt) = if g.since < FLINCH_S && find(crate::looks::HURT).is_some() { (crate::looks::HURT, g.since as f64) } else { (g.clip, g.t) };
            let clip = find(name);
            // from one clip into the next, no jump between them
            let gait = self.gaits.entry(g.id).or_insert(Gait { clip: name, t: gt as f32, at: t, past: [None; 3] });
            let from = gait.step(name, gt as f32, t).map(|(past, left)| (past.map(|p| p.and_then(|(n, t, k)| Some((find(n)?, t, k)))), left));
            let pose = self.poses.entry(g.id).or_default();
            pose.step(g.arm, g.sits, t);
            let pose = *pose;
            // what it holds, when a model has its name or it is a block's cube: in its right hand, the offhand's in its left (ADR 0321)
            let in_hand = |n: &Option<String>| n.as_deref().and_then(|n| drawn(&self.list, n).or_else(|| drawn(&self.list, &format!("{HELD}{n}"))));
            let holds = [in_hand(&g.item), in_hand(&g.off)];
            let act = Act { pass: g.pass, pitch: g.pitch, swing: g.swing, look: g.look_side, crouch: g.crouch, rides: g.rides, hold: holds.map(|h| h.is_some()), from, pose };
            tweaks.insert((m, inst[m].len()), act);
            flashes.insert((m, inst[m].len()), flash(g.since));
            inst[m].push((clip, gt, whole, g.body as u32, 1.0));
            let pack = g.pack.as_deref().and_then(|n| drawn(&self.list, n)).zip(back_of(&l.model));
            if g.hurt == 0 && pack.is_none() && act.hold == [false; 2] {
                continue;
            }
            let mut pose = l.model.pose(clip.map(|c| l.model.clips[c].name.as_str()), gt as f32);
            tweak(&l.model, &mut pose, &act);
            if g.hurt > 0 {
                // (what bit it is not told: the nearest animal, if one is near enough to have)
                let (cam, turn) = cams[0];
                let mid = whole.transform_point3((lo + hi) * 0.5);
                let near = herd.iter().filter(|_| g.body == 0).map(|a| (turn * (a.pos + (a.pos - world.bodies[0].centre).normalize_or(DVec3::Z) * 0.45 * a.scale as f64 - cam)).as_vec3());
                let blow = near.filter(|p| p.distance(mid) < BITES_M).min_by(|a, b| a.distance(mid).total_cmp(&b.distance(mid))).map(|p| Blow { from: p, way: mid - p });
                let spots = self.wounds.living(Whose { dead: false, figure: true, id: g.id }, Drawn { name: &l.name, m: &l.model, whole, pose: &pose }, g.hurt, blow);
                hurt.extend(wounds_on(whole, &pose, spots).map(|w| (w, g.body as u32, g.pass)));
            }
            let own = Act { pass: g.pass, ..Act::default() };
            if let Some((i, (part, at))) = pack {
                let back = whole * pose[part];
                tweaks.insert((i, inst[i].len()), own);
                inst[i].push((idle(i), t, back * pack_on(&self.list[i].0, at, 1.0 / back.x_axis.truncate().length().max(1e-6)), g.body as u32, 1.0));
            }
            let hands = [hand_part(&l.model), left_hand_part(&l.model)];
            for (side, (i, a)) in holds.into_iter().zip(hands).enumerate().filter_map(|(k, (i, a))| Some((k, (i?, a?)))) {
                let it = &self.list[i].0;
                // a tool chops: its head ahead at the swing's peak
                let chop = if side == 0 && !barrelled(&it.name) && !it.name.starts_with(HELD) { act.swing.clamp(0.0, 1.0) * CHOP } else { 0.0 };
                let x = fist(&l.model, &pose, whole, a) * Mat4::from_rotation_x(chop) * in_fist(it, side, if side == 0 { act.swing.clamp(0.0, 1.0) } else { 0.0 });
                tweaks.insert((i, inst[i].len()), own);
                inst[i].push((idle(i), t, x, g.body as u32, 1.0));
                flames.push((2 + 2 * g.id as u64 + side as u64, i, x, g.body));
            }
        }
        // the ropes: their model once a metre or so, the hook at the end
        for &(body, from, to) in &self.ropes {
            let (Some(rope), Some(hook), Some(&(cam, turn))) = (by_name(ROPE), by_name(HOOK), cams.get(body)) else { continue };
            let (z, n) = ((to - from).normalize_or(DVec3::Z), (to - from).length().ceil().max(1.0));
            let x = z.any_orthonormal_vector();
            let mut put = |m: usize, at: DVec3, long: f64| {
                let f = DMat4::from_mat3(turn) * DMat4::from_cols(x.extend(0.0), z.cross(x).extend(0.0), (z * long).extend(0.0), (at - cam).extend(1.0));
                inst[m].push((None, 0.0, f.as_mat4() * Mat4::from_translation(Vec3::new(-0.5, -0.5, 0.0)), body as u32, 1.0));
            };
            for k in 0..n as usize {
                put(rope, from + (to - from) * (k as f64 / n), (to - from).length() / n);
            }
            put(hook, to - z * 0.3, 1.0);
        }
        // the pole lines ([draft]): each piece the line's model stretched along it, near ones only
        for &(body, from, to) in &self.lines {
            let (Some(line), Some(&(cam, turn))) = (by_name(LINE), cams.get(body)) else { continue };
            if (from - cam).length() > NEAR_M {
                continue;
            }
            let z = (to - from).normalize_or(DVec3::Z);
            let x = z.any_orthonormal_vector();
            let f = DMat4::from_mat3(turn) * DMat4::from_cols(x.extend(0.0), z.cross(x).extend(0.0), (to - from).extend(0.0), (from - cam).extend(1.0));
            inst[line].push((None, 0.0, f.as_mat4() * Mat4::from_translation(Vec3::new(-0.5, -0.5, 0.0)), body as u32, 1.0));
        }
        // the space elevators ([draft]): the ribbon in pieces, the climbers and the cabin on it
        for (name, body, at, x, y, z) in self.tethers.shown(world, cams, std::time::Instant::now()).into_iter().chain(self.packs.iter().copied()) {
            let (Some(m), Some(&(cam, turn))) = (by_name(name), cams.get(body)) else { continue };
            let f = DMat4::from_mat3(turn) * DMat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), (at - cam).extend(1.0));
            inst[m].push((None, 0.0, f.as_mat4() * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5)), body as u32, 1.0));
        }
        // the carts, standing on their track, along z
        for &(body, ore, at, z, turns) in &self.carts {
            let (Some(m), Some(&(cam, turn))) = (by_name(if ore { engine::rail::ORE } else { engine::rail::RIDE }), cams.get(body)) else { continue };
            if (at - cam).length() > NEAR_M {
                continue;
            }
            let x = (at - world.bodies[body].centre).cross(z).normalize_or(z.any_orthonormal_vector());
            let f = DMat4::from_mat3(turn) * DMat4::from_cols(x.extend(0.0), z.cross(x).extend(0.0), z.extend(0.0), (at - cam).extend(1.0));
            let roll = self.list[m].0.model.clips.iter().position(|c| c.name == "roll");
            inst[m].push((roll, turns.rem_euclid(1.0), f.as_mat4() * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5)), body as u32, 1.0));
        }
        // the camera drones ([draft]), hung in the air, along z
        for &(body, at, z, player) in &self.drones {
            let (Some(m), Some(&(cam, turn))) = (by_name(if player { engine::avatar::MODEL } else { engine::drone::MODEL }), cams.get(body)) else { continue };
            if (at - cam).length() > NEAR_M {
                continue;
            }
            let y = (at - world.bodies[body].centre).normalize_or(DVec3::Z);
            let x = y.cross(z).normalize_or(y.any_orthonormal_vector());
            let f = DMat4::from_mat3(turn) * DMat4::from_cols(x.extend(0.0), y.extend(0.0), x.cross(y).extend(0.0), (at - cam).extend(1.0));
            inst[m].push((None, 0.0, f.as_mat4() * Mat4::from_translation(Vec3::splat(-0.5)), body as u32, 1.0));
        }
        // the dead (ADR 0231, 0232): each a ragdoll in its own frame (x its right, y up, z its look, from its feet)
        // falling onto the ground as it is
        let mut rag_poses: std::collections::BTreeMap<(usize, usize), Vec<Mat4>> = std::collections::BTreeMap::new();
        // the rovers (ADR 0627) on their wheels, along z: each wheel on its spring, rolled and steered, the lamps gone while they are off
        for s in &self.rovers {
            let (Some(m), Some(&(cam, turn))) = (by_name(engine::rover::KINDS[s.kind as usize].item), cams.get(s.body)) else { continue };
            if (s.at - cam).length() > NEAR_M {
                continue;
            }
            let [x, y, z] = s.axes;
            let f = DMat4::from_mat3(turn) * DMat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), (s.at - cam).extend(1.0));
            rag_poses.insert((m, inst[m].len()), rover_pose(&self.list[m].0.model, s));
            inst[m].push((None, 0.0, f.as_mat4() * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5)), s.body as u32, 1.0));
        }
        for s in &self.swimmers {
            let (Some(m), Some(&(cam, turn))) = (by_name(s.model), cams.get(s.body)) else { continue };
            let [x, y, z] = s.axes;
            let f = DMat4::from_mat3(turn) * DMat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), (s.at - cam).extend(1.0));
            if !s.lit {
                let model = &self.list[m].0.model;
                let mut poses = model.pose(None, 0.0);
                poses.iter_mut().zip(&model.parts).filter(|p| p.1.name == GLOW).for_each(|p| *p.0 *= Mat4::from_scale(Vec3::ZERO));
                rag_poses.insert((m, inst[m].len()), poses);
            }
            inst[m].push((None, 0.0, f.as_mat4() * Mat4::from_scale(Vec3::splat(s.size)) * Mat4::from_translation(Vec3::splat(-0.5)), s.body as u32, 1.0));
        }
        self.corpse_mids.clear();
        // (a fall ahead of its body's time is an earlier death of the same one: it starts again)
        self.rags.retain(|k, r| self.corpses.iter().any(|c| (c.figure, c.id) == *k && r.t <= c.t + 0.1));
        for c in &self.corpses {
            let Some(m) = by_name(&c.model).or_else(|| if c.figure { by_name(FIGURE) } else { None }) else { continue };
            let (Some(&(cam, turn)), Some(b)) = (cams.get(c.body), world.bodies.get(c.body)) else { continue };
            if (c.feet - cam).length() > NEAR_M {
                continue;
            }
            let l = &self.list[m].0;
            let [lo, hi] = l.bounds;
            let up = (c.feet - b.centre).normalize_or(DVec3::Z);
            let z = (c.fwd - up * c.fwd.dot(up)).normalize_or(up.any_orthonormal_vector());
            let f = (DMat4::from_mat3(turn) * DMat4::from_cols(up.cross(z).extend(0.0), up.extend(0.0), z.extend(0.0), (c.feet - cam).extend(1.0))).as_mat4();
            // the model's floor centre on the feet
            let fit = if c.figure {
                let k = engine::phys::HEIGHT as f32 / (hi.y - lo.y).max(1e-3);
                Mat4::from_scale(Vec3::splat(k)) * Mat4::from_translation(-Vec3::new((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5))
            } else {
                Mat4::from_scale(Vec3::splat(c.scale)) * Mat4::from_translation(-FLOOR)
            };
            let x = up.cross(z);
            let rag = self.rags.entry((c.figure, c.id)).or_insert_with(|| {
                let rest: Vec<Mat4> = l.model.pose(None, 0.0).into_iter().map(|p| fit * p).collect();
                let size: Vec<Vec3> = l.model.parts.iter().map(|p| Vec3::from(p.size.map(|v| v as f32))).collect();
                let pivot: Vec<Vec3> = l.model.parts.iter().map(|p| Vec3::from(p.pivot)).collect();
                let push = Vec3::new(c.push.dot(x) as f32, c.push.dot(up) as f32, c.push.dot(z) as f32);
                crate::ragdoll::Rag::new(&rest, &size, &l.model.up, &pivot, push, c.id)
            });
            // the ground under a point of its frame: the top of the solid block that holds it, as a height in the
            // frame (each block looked up once a frame)
            let tops = std::cell::RefCell::new(std::collections::HashMap::new());
            let ground = |p: Vec3| -> Option<f32> {
                let w = c.feet + x * p.x as f64 + up * p.y as f64 + z * p.z as f64;
                let k = world.block_at(w);
                let top = *tops.borrow_mut().entry(k).or_insert_with(|| BLOCKS.solid(world.block(k)).then(|| b.layer_r(k.pos.z as f64 + 1.0)));
                top.map(|r| p.y + (r - (w - b.centre).length()) as f32)
            };
            rag.run(c.t, &ground);
            let pose = rag.poses();
            self.corpse_mids.insert((c.figure, c.id), rag.middle());
            let blow = c.blow.map(|(from, way)| Blow { from: (turn * (c.feet + from - cam)).as_vec3(), way: (turn * way).as_vec3() });
            let spots = self.wounds.dead(Whose { dead: true, figure: c.figure, id: c.id }, Drawn { name: &l.name, m: &l.model, whole: f, pose: &pose }, c.t, blow);
            hurt.extend(wounds_on(f, &pose, spots).map(|w| (w, c.body as u32, 0)));
            rag_poses.insert((m, inst[m].len()), pose);
            flashes.insert((m, inst[m].len()), flash(c.t));
            inst[m].push((None, 0.0, f, c.body as u32, 1.0));
        }
        let (figures, corpses) = (&self.figures, &self.corpses);
        self.wounds.keep(t, |w| match (w.dead, w.figure) {
            (true, f) => Some(corpses.iter().any(|c| c.figure == f && c.id == w.id)),
            (_, true) => figures.iter().find(|g| g.id == w.id).map(|g| g.hurt > 0),
            _ => herd.iter().find(|a| a.id == w.id).map(|a| a.hurt > 0),
        });
        let kinds = crate::wounds::KINDS.map(|k| by_name(k.0));
        for ((kind, x), body, pass) in hurt {
            let Some(w) = kinds[kind] else { continue };
            if pass != 0 {
                tweaks.insert((w, inst[w].len()), Act { pass, ..Act::default() });
            }
            inst[w].push((idle(w), t, x, body, 1.0));
        }
        // the effects' particles with a model look: at `size` times the model, resting on its first part's foot
        for (name, p) in fx.models() {
            let Some(m) = by_name(name) else { continue };
            let foot = self.list[m].0.model.parts.first().map_or(Vec3::ZERO, |q| Vec3::new(q.at[0] as f32 + q.size[0] as f32 * 0.5, q.at[1] as f32, q.at[2] as f32 + q.size[2] as f32 * 0.5) * VOXEL);
            let (cam, turn) = cams[p.body as usize];
            let r = (p.turn * p.size).as_dmat3();
            let x = DMat4::from_mat3(turn) * DMat4::from_cols(r.x_axis.extend(0.0), r.y_axis.extend(0.0), r.z_axis.extend(0.0), (world.bodies[p.body as usize].centre + p.p.as_dvec3() - cam).extend(1.0)) * DMat4::from_translation(-foot.as_dvec3());
            inst[m].push((idle(m), t, x.as_mat4(), p.body as u32, 1.0));
        }
        // in hand (ADR 0115): the item, the block as its own painted cube, or the figure's bare right arm, all on
        // the one swing; the hand bobs with the steps and the look lags on it (data/hand.toml, 2026-12-06)
        let mut bare: Option<(usize, usize, Mat4)> = None;
        // the held item's model and place in its instances
        let mut held: Option<(usize, usize)> = None;
        // and the offhand's
        let mut held_off: Option<(usize, usize)> = None;
        // whether an item name is a block one can place
        let block_of = |n: &str| engine::items::ITEMS.named(n).filter(|&id| id != engine::blocks::AIR && BLOCKS.get(id).is_some());
        // The hand's pose in the eye's frame (no camera turn): bob, look lag and swing (the bob's roll about the hand's
        // point, `roll_at`: the wrist or the item's place; then the swing's chop and wrist roll about the arm's hand).
        let pose_of = |k: &engine::hand::Hand, h: &Hand, fwd: DVec3, right: DVec3, up: DVec3, mouth: DVec3, roll_at: DVec3| {
            let (bob, roll) = k.bob(h.gait.0, h.gait.1, h.t);
            let k2 = h.bob as f64;
            let off = (right * (bob[0] + h.sway[0] as f64) + up * (bob[1] + h.sway[1] as f64)) * k2 + mouth;
            DMat4::from_translation(off) * DMat4::from_translation(roll_at) * DMat4::from_axis_angle(fwd, roll * k2) * DMat4::from_translation(-roll_at) * k.turn(h.swing as f64, h.kind, fwd, right, up)
        };
        // the eye's own frame turned to the camera's; none in the inertial frame between bodies, which has no
        // camera of its own (bugs/2026-12-09_19-19-24-crash)
        let eye_turn = DMat4::from_mat3(cams.get(cf).map_or(DMat3::IDENTITY, |c| c.1));
        if let Some(h) = hand {
            let (_, fwd, up) = eye;
            let right = fwd.cross(up).normalize();
            let up = right.cross(fwd);
            // the pose and the swing: data/hand.toml (ADR 0172)
            let k = engine::hand::HAND.now();
            let (hand_at, way) = (k.hand_at(fwd, right, up), k.way(fwd, right, up));
            // eating: the hand in to the middle, up and back to the mouth (bugs/2026-11-29_08-19-37)
            let mouth = (-right * 0.34 + up * 0.3 - fwd * 0.22) * h.mouth as f64;
            // an item with no model drawn shows the bare arm (bugs/2026-11-29_15-08-29: else the hand was gone)
            let model = h.item.and_then(|n| Some((n, drawn(&self.list, n).or_else(|| block_of(n).and_then(|_| drawn(&self.list, &format!("{HELD}{n}"))))?)));
            match model {
                Some((n, m)) => {
                    let l = &self.list[m].0;
                    // a block's cube, drawn from its painting and turned to show its top and two sides
                    let is_block = l.name.starts_with(HELD);
                    // first person only, IN_HAND times its size (bugs/2026-11-29_08-13-09: "make items bigger in hand")
                    // a tool lower and further right, clear of the view (bugs/2026-11-30_18-41-07), and no larger than `TOOL_MOST`
                    let tool = engine::items::ITEMS.named(n).and_then(|i| engine::items::ITEMS.get(i)).is_some_and(|d| d.tool.is_some());
                    let s = in_hand(l.hand_m() as f64, tool);
                    let (side, low) = if is_block { BLOCK_HOLD } else if tool { TOOL_HOLD } else { ITEM_HOLD };
                    let o = fwd * 0.8 + right * side - up * low - (right + up - fwd) * (s * 0.5);
                    let x = DMat4::from_cols((right * s).extend(0.0), (up * s).extend(0.0), (-fwd * s).extend(0.0), o.extend(1.0));
                    let hold = if is_block { block_turn(k.block_yaw, k.block_pitch) } else { tool_turn(n) };
                    let turn = eye_turn * pose_of(k, &h, fwd, right, up, mouth, o + (right + up - fwd) * (s * 0.5));
                    let place = (turn * x).as_mat4() * hold * l.held();
                    held = Some((m, inst[m].len()));
                    inst[m].push((idle(m), t, place, cf as u32, 1.0));
                    flames.push((0, m, place, cf));
                }
                // a block with no painting is the HUD's cube at the lower right (play.rs), no arm with it
                // (bugs/2026-11-30_18-32-07)
                None if h.item.is_some_and(|n| block_of(n).is_some()) => {}
                None => {
                    let m = drawn(&self.list, &self.look).or_else(|| drawn(&self.list, FIGURE));
                    if let Some((m, a)) = m.and_then(|m| Some((m, self.list[m].0.model.parts.iter().position(|p| p.name == ARM)?))) {
                        // the arm's voxels to the eye's frame: its length (+y, hand to shoulder) along `way`, its
                        // width level across it; then the model's metres to the arm's voxels at rest
                        let v = engine::models::VOXEL as f64;
                        let ax = up.cross(way).normalize();
                        let az = ax.cross(way);
                        // (its hand's end there, wherever its shoulder sits)
                        let end = hand_foot(&self.list[m].0.model).as_dvec3();
                        let o = hand_at - (ax * end.x + way * end.y + az * end.z) * v;
                        let x = DMat4::from_cols((ax * v).extend(0.0), (way * v).extend(0.0), (az * v).extend(0.0), o.extend(1.0));
                        let rest = self.list[m].0.model.pose(None, 0.0)[a].as_dmat4();
                        let turn = eye_turn * pose_of(k, &h, fwd, right, up, mouth, hand_at);
                        bare = Some((m, a, (turn * x * rest.inverse()).as_mat4()));
                    }
                }
            }
        }
        // the offhand's item (ADR 0321): the hand's place mirrored to the left, bobbing with it, still on a swing;
        // only one with a model (a block as its cube)
        if let Some((n, m)) = hand.and_then(|h| h.off).and_then(|n| Some((n, drawn(&self.list, n).or_else(|| block_of(n).and_then(|_| drawn(&self.list, &format!("{HELD}{n}"))))?))) {
            let (_, fwd, up) = eye;
            let right = fwd.cross(up).normalize();
            let up = right.cross(fwd);
            let k = engine::hand::HAND.now();
            let l = &self.list[m].0;
            let is_block = l.name.starts_with(HELD);
            let tool = engine::items::ITEMS.named(n).and_then(|i| engine::items::ITEMS.get(i)).is_some_and(|d| d.tool.is_some());
            let s = in_hand(l.hand_m() as f64, tool);
            let (side, low) = if is_block { BLOCK_HOLD } else if tool { TOOL_HOLD } else { ITEM_HOLD };
            let o = fwd * 0.8 - right * side - up * low - (right + up - fwd) * (s * 0.5);
            let x = DMat4::from_cols((right * s).extend(0.0), (up * s).extend(0.0), (-fwd * s).extend(0.0), o.extend(1.0));
            // the offhand does not swing: its own swing is at rest, but it bobs and lags with the hand
            let still = Hand { item: Some(n), swing: 0.0, kind: engine::hand::Swing::Dig, mouth: 0.0, off: None, gait: hand.unwrap().gait, t: hand.unwrap().t, sway: hand.unwrap().sway, bob: hand.unwrap().bob };
            let turn = eye_turn * pose_of(k, &still, fwd, right, up, DVec3::ZERO, o + (right + up - fwd) * (s * 0.5));
            let hold = if is_block { block_turn(k.block_yaw, k.block_pitch) } else { tool_turn(n) };
            let place = (turn * x).as_mat4() * hold * l.held();
            held_off = Some((m, inst[m].len()));
            inst[m].push((idle(m), t, place, cf as u32, 1.0));
            flames.push((1, m, place, cf));
        }
        // a torch held still burns (the developer, 2026-12-01): its `placed` state's effects at their points, moved
        // with the hand each frame (unlit: the torch held is its own lamp); out under water and without oxygen
        let mut burning = std::collections::HashSet::new();
        for (key, m, x, body) in flames {
            let l = &self.list[m].0;
            let (Some(s), Some(&(cam, turn)), Some(b)) = (l.life.states.iter().find(|s| s.name == PLACED && !s.effects.is_empty()), cams.get(body), world.bodies.get(body)) else { continue };
            let poses = l.model.pose(None, 0.0);
            let at: Vec<DVec3> = s.effects.iter().map(|e| cam + turn.transpose() * x.transform_point3(l.model.point_at(&poses, &e.point).unwrap_or(FLOOR)).as_dvec3()).collect();
            if at.iter().any(|p| world.held_flame_out(*p)) {
                continue;
            }
            let here = |p: DVec3| crate::fx::At::point(body as u16, p - b.centre, DVec3::ZERO, b.layer_r(world.block_at(p).pos.z as f64));
            let hs = self.hand_fx.entry(key).or_default();
            if hs.len() != at.len() {
                hs.drain(..).for_each(|h| fx.stop(h));
                for (e, p) in s.effects.iter().zip(&at) {
                    if let Some(h) = fx.start(&e.effect, &here(*p)) {
                        fx.unlit(h);
                        hs.push(h);
                    }
                }
            } else {
                for (h, p) in hs.iter().zip(&at) {
                    fx.moved(*h, &here(*p));
                }
            }
            burning.insert(key);
        }
        self.hand_fx.retain(|k, hs| {
            let keep = burning.contains(k);
            if !keep {
                hs.drain(..).for_each(|h| fx.stop(h));
            }
            keep
        });
        // the stacks lying in piles (ADR 0114): at the item's size (a model of painted boxes at its real size unless
        // its file says), an item standing taller than it is wide laid down on its face (+z up), turned about the
        // cell's up, its rest bounds centred on its place and resting on the floor
        // (a name is looked for once a frame among the hundreds of models, however many things lie or fly by it)
        type Found = Option<(usize, Option<usize>, (f32, Mat4, [Vec3; 2]))>;
        fn find<'a>(found: &mut HashMap<(&'a str, bool, bool), Found>, list: &[(Loaded, Vec<(u32, u32)>)], p: &'a crate::piles::Lying) -> Found {
            *found.entry((&p.name, p.item, p.tool)).or_insert_with(|| {
                let m = drawn(list, &p.name)?;
                Some((m, list[m].0.model.clips.iter().position(|c| c.name == "idle"), list[m].0.lying(p.item, p.tool)))
            })
        }
        let laid = |p: &crate::piles::Lying, (s, lay, [a, b]): (f32, Mat4, [Vec3; 2])| {
            let off = put(p.joined.is_some(), [a, b]);
            let (cam, turn) = cams[p.body as usize];
            let (up, x) = (p.axes[0].as_dvec3(), p.axes[1].as_dvec3());
            let o = world.bodies[p.body as usize].centre + p.p - cam;
            let cell = (DMat4::from_mat3(turn) * DMat4::from_cols(x.extend(0.0), up.extend(0.0), x.cross(up).extend(0.0), o.extend(1.0))).as_mat4();
            cell * Mat4::from_rotation_y(p.turn) * Mat4::from_scale(Vec3::splat(s * p.fit)) * Mat4::from_translation(off) * lay
        };
        let mut found = HashMap::new();
        for p in &self.piles {
            let Some((m, idle, how)) = find(&mut found, &self.list, p) else { continue };
            if let Some(on) = p.joined {
                joined.insert((m, inst[m].len()), on);
            }
            if let Some(s) = &p.shows {
                shown_by.insert((m, inst[m].len()), self.needles.ease(s.clone(), dt as f32));
            }
            inst[m].push((idle, t, laid(p, how), p.body as u32, 1.0));
        }
        // (between two bodies it is lit as on the nearest: a frame that is no body's has no slot, and what stood in it was not
        // drawn, bugs/2026-12-23_20-03-09)
        let near = world.nearest(eye.0);
        let on = |b: usize| if b < world.bodies.len() { b } else { near };
        for (m, list) in inst.iter().enumerate() {
            let bare = bare.filter(|b| b.0 == m);
            if list.is_empty() && bare.is_none() {
                continue;
            }
            let (l, parts) = &self.list[m];
            // those in the view: past it nothing of them shows (no ray meets a piece)
            let (mid, reach) = l.reach();
            let seen: Vec<bool> = list
                .iter()
                .enumerate()
                .map(|(k, (_, _, x, _, s))| {
                    let x = *x * about_floor(*s);
                    let long = x.x_axis.length().max(x.y_axis.length()).max(x.z_axis.length());
                    let (c, r) = (x.transform_point3(mid), reach * long);
                    // (nor one with a pose of its own, a fallen body: it may lie anywhere)
                    [held, held_off].contains(&Some((m, k))) || rag_poses.contains_key(&(m, k)) || self.planes.is_none_or(|v| v.iter().all(|p| p.truncate().dot(c) + p.w >= -r))
                })
                .collect();
            // the bare arm: its part and the parts hung from it, at rest
            let arm = |mut i: usize| loop {
                match bare {
                    Some((_, a, _)) if i == a => break true,
                    Some(_) => match l.model.up.get(i).copied().flatten() {
                        Some(k) => i = k,
                        None => break false,
                    },
                    None => break false,
                }
            };
            // (its painted boxes after its parts, as `poses` below: a box is the bare arm's when its part is)
            let rest = match bare {
                Some(_) => {
                    let mut r = l.model.pose(None, 0.0);
                    r.extend(l.boxes.iter().map(|(part, f)| r[*part] * *f).collect::<Vec<_>>());
                    r
                }
                None => Vec::new(),
            };
            let owner = |pi: usize| l.boxes.get(pi.wrapping_sub(l.model.parts.len())).map_or(pi, |b| b.0);
            // a model past the pieces' room is not drawn at all, never in part
            // (the sides each is joined on; and what it draws so, counted: a tank has 170 parts and boxes and shows a few)
            let sides: Vec<u8> = (0..list.len()).map(|k| joined.get(&(m, k)).copied().unwrap_or(alone(&l.name))).collect();
            let shown = |pi: usize, k: usize| shows(l.links.get(pi).copied().unwrap_or(0), sides[k]);
            let mut each = [None; 64];
            let mut count = |k: usize| {
                let on = sides[k];
                *each[on as usize & 63].get_or_insert_with(|| parts.iter().enumerate().filter(|(pi, p)| p.1 > 0 && shows(l.links.get(*pi).copied().unwrap_or(0), on)).count())
            };
            if self.pieces.len() + (0..list.len()).filter(|k| seen[*k]).map(&mut count).sum::<usize>() > MAX_PIECES {
                continue;
            }
            // each one's scale about its cell's floor centre (a creature's in its cells only, never in hand or as a particle)
            let sc = about_floor;
            // (then each painted box's: its part's, then the box's own frame)
            let needle = l.model.parts.iter().position(|p| p.name == NEEDLE);
            // (those in the same moment of the same clip, joined on the same sides, with nothing of their own, a pile's and the robots', share one pose)
            let boxed = |mut p: Vec<Mat4>, k: usize| {
                let n = p.len();
                // (a box drawn with another's piece, `lay`, needs none)
                p.extend(l.boxes.iter().enumerate().map(|(b, (part, f))| if parts.get(n + b).is_some_and(|at| at.1 > 0) && shown(n + b, k) { p[*part] * *f } else { Mat4::ZERO }).collect::<Vec<_>>());
                p
            };
            let mut plain: Option<(Option<usize>, f64, u8, Rc<Vec<Mat4>>)> = None;
            let none = Rc::new(Vec::new());
            let poses: Vec<Rc<Vec<Mat4>>> = list
                .iter()
                .enumerate()
                .map(|(k, (c, t, _, _, _))| {
                    if !seen[k] {
                        return none.clone();
                    }
                    let posed = || l.model.pose(c.map(|c| l.model.clips[c].name.as_str()), *t as f32);
                    let rag = rag_poses.remove(&(m, k));
                    let own = rag.is_some() || shown_by.contains_key(&(m, k)) || tweaks.contains_key(&(m, k)) || alight.contains_key(&(m, k)) || bores.contains_key(&(m, k)) || [held, held_off].contains(&Some((m, k)));
                    if !own {
                        if let Some((_, _, _, p)) = plain.as_ref().filter(|p| (p.0, p.1, p.2) == (*c, *t, sides[k])) {
                            return p.clone();
                        }
                        let p = Rc::new(boxed(posed(), k));
                        plain = Some((*c, *t, sides[k], p.clone()));
                        return p;
                    }
                    let mut p = rag.unwrap_or_else(posed);
                    if let Some(w) = tweaks.get(&(m, k)) {
                        tweak(&l.model, &mut p, w);
                    }
                    if let (Some((_, bar)), Some(i)) = (alight.get(&(m, k)), needle) {
                        let c = Vec3::from(l.model.parts[i].pivot);
                        p[i] = p[i] * Mat4::from_translation(c) * Mat4::from_rotation_z(needle_turn(*bar)) * Mat4::from_translation(-c);
                    }
                    if let Some(s) = shown_by.get(&(m, k)) {
                        crate::dials::pose(&l.model, &mut p, s);
                    }
                    let mut p = boxed(p, k);
                    // the tool in hand worn back as it is used (first person)
                    if held == Some((m, k)) {
                        let n = p.len() - l.boxes.len();
                        for (b, w) in worn(&l.name, &l.model, self.held_wear).into_iter().filter(|(b, _)| *b < l.boxes.len()) {
                            p[n + b] *= w;
                        }
                    }
                    if let Some(s) = bores.get(&(m, k)) {
                        let n = p.len() - l.boxes.len();
                        for (b, w) in bore(&l.model, joined.get(&(m, k)).copied().unwrap_or(0), *s).into_iter().filter(|(b, _)| *b < l.boxes.len()) {
                            p[n + b] *= w;
                        }
                    }
                    if [held, held_off].contains(&Some((m, k))) {
                        let n = p.len() - l.boxes.len();
                        for (b, w) in sloshed(&l.model, self.slosh.tilt).into_iter().filter(|(b, _)| *b < l.boxes.len()) {
                            p[n + b] *= w;
                        }
                    }
                    Rc::new(p)
                })
                .collect();
            // (which of its sets of quads each is drawn by: 0 its own, else the first of `far`'s whose pixels the screen's still hide)
            let far = self.far.get(m).filter(|f| self.pixel > 0.0 && f.iter().all(|p| p.len() == parts.len()));
            let level = |k: usize, x: &Mat4| {
                if far.is_none() || [held, held_off].contains(&Some((m, k))) {
                    return 0;
                }
                let long = x.x_axis.length().max(x.y_axis.length()).max(x.z_axis.length());
                // (how far ahead, not how far off, and less by its angle off the middle: a thing at the view's edge is drawn larger)
                let to = x.transform_point3(mid);
                let ahead = to.dot(eye.1.as_vec3());
                let off = ahead * (ahead / to.length().max(1e-3)) - 0.5 * l.bounds[0].distance(l.bounds[1]) * long;
                (1..=FAR).rev().find(|k| (1 << k) as f32 * engine::models::PIXEL * long <= self.pixel * off).unwrap_or(0)
            };
            // each one's own words, looked up once and not once a part: (its place, its frame, its body's word, `_p`, its water's
            // tint, whether it burns, whether a part of it can be shown as nothing, its set of quads), a set after the other
            let mut each: Vec<(usize, Mat4, u32, [u32; 2], u32, bool, bool, usize)> = list
                .iter()
                .enumerate()
                .filter(|(k, _)| seen[*k])
                .map(|(k, (_, _, x, body, s))| {
                    let at = (m, k);
                    // (a figure too: its own shadow's boxes would shade it, ADR 0208)
                    let mine = [held, held_off].contains(&Some(at));
                    let hand = if mine { self.hand } else { tweaks.get(&at).map_or(0, |w| w.pass) };
                    // (bit 0: the first person's view model, drawn in front of the world; bit 1 a fire or a light, `BURNS`; bits 8-15 its red flash, 16-23 its cracks; vs_model)
                    let look = mine as u32 | flashes.get(&at).copied().unwrap_or(0) << 8 | cracked.get(&at).copied().unwrap_or(0) << 16;
                    let tint = bores.get(&at).map_or(0, |s| s.tint);
                    let x = *x * sc(*s);
                    (k, x, crate::fx::slot_word(on(*body as usize) as u16), [hand, look], tint, alight.get(&at).is_some_and(|a| a.0), shown_by.contains_key(&at), level(k, &x))
                })
                .collect();
            each.sort_by_key(|e| e.7);
            for (pi, (q0, nq)) in parts.iter().enumerate() {
                if *nq == 0 {
                    continue;
                }
                let mut first = self.pieces.len() as u32;
                let mut set = (0, *q0, *nq);
                // (a clear pipe's water part tinted by its liquid, bits 24-31, `tint_of`)
                let water = l.model.parts.get(owner(pi)).is_some_and(|p| p.name == WATER);
                let fire = l.model.parts.get(owner(pi)).is_some_and(|p| p.name == FIRE);
                let lit = fire || l.model.parts.get(owner(pi)).is_some_and(|p| p.name == GLOW);
                for &(k, ref x, own_slot, [hand, look], tint, burns, blank, level) in &each {
                    if !shown(pi, k) || blank && poses[k][pi] == Mat4::ZERO || fire && !burns {
                        continue;
                    }
                    if level != set.0 {
                        let count = self.pieces.len() as u32 - first;
                        if count > 0 {
                            self.draws.push(Draw { quads: set.2, first, count });
                        }
                        first += count;
                        let (q0, nq) = far.unwrap()[level - 1][pi];
                        set = (level, q0, nq);
                    }
                    let r = (*x * poses[k][pi]).transpose();
                    let look = look | lit as u32 * BURNS | if water { tint << 24 } else { 0 };
                    self.pieces.push(Piece { x: [r.x_axis.to_array(), r.y_axis.to_array(), r.z_axis.to_array()], q0: set.1, body: own_slot, _p: [hand, look] });
                }
                // (the bare arm's model is no machine: all by its own quads)
                if let Some((_, _, x)) = bare.filter(|_| pi < rest.len() && arm(owner(pi))) {
                    let r = (x * rest[pi]).transpose();
                    self.pieces.push(Piece { x: [r.x_axis.to_array(), r.y_axis.to_array(), r.z_axis.to_array()], q0: *q0, body: crate::fx::slot_word(on(cf) as u16), _p: [self.hand, 1] });
                }
                let count = self.pieces.len() as u32 - first;
                if count > 0 {
                    self.draws.push(Draw { quads: set.2, first, count });
                }
            }
        }
        // the ghosts of what is still to place: at rest, nothing burning in them, a draw for each model's part
        let mut ghosts: std::collections::BTreeMap<usize, Vec<(Mat4, u16)>> = Default::default();
        for p in &self.planned {
            if let Some((m, _, how)) = find(&mut found, &self.list, p) {
                ghosts.entry(m).or_default().push((laid(p, how), p.body));
            }
        }
        for (m, list) in ghosts {
            let (l, parts) = &self.list[m];
            if self.pieces.len() + list.len() * parts.len() > MAX_PIECES {
                continue;
            }
            let mut rest = l.model.pose(None, 0.0);
            let n = rest.len();
            rest.extend(l.boxes.iter().map(|(part, f)| rest[*part] * *f).collect::<Vec<_>>());
            for (pi, (q0, nq)) in parts.iter().enumerate().filter(|p| p.1 .1 > 0) {
                let part = if pi < n { pi } else { l.boxes[pi - n].0 };
                if l.model.parts.get(part).is_some_and(|p| p.name == FIRE) || !shows(l.links.get(pi).copied().unwrap_or(0), alone(&l.name)) {
                    continue;
                }
                let first = self.pieces.len() as u32;
                self.pieces.extend(list.iter().map(|(x, body)| {
                    let r = (*x * rest[pi]).transpose();
                    Piece { x: [r.x_axis.to_array(), r.y_axis.to_array(), r.z_axis.to_array()], q0: *q0, body: crate::fx::slot_word(*body), _p: [0, 0] }
                }));
                self.ghosts.push(Draw { quads: *nq, first, count: list.len() as u32 });
            }
        }
    }

    /// This frame's pieces to the GPU.
    pub fn upload(&self, queue: &wgpu::Queue, buf: &wgpu::Buffer) {
        if !self.pieces.is_empty() {
            queue.write_buffer(buf, 0, bytemuck::cast_slice(&self.pieces));
        }
    }
}

/// Slot picture view (yaw, pitch) showing a painted face: tall painted items from the front (+z), flat ones from above,
/// lumps from three-quarters above, buckets with water showing; voxel models as before.
fn picture_view(l: &Loaded) -> (f32, f32) {
    let d = l.bounds[1] - l.bounds[0];
    match () {
        _ if !l.painted_item() => (35.0, 30.0),
        _ if vessel(&l.name) => (35.0, 60.0),
        _ if l.name.ends_with(INTERFACE) => (205.0, 25.0),
        _ if d.y > d.x.max(d.z) => (0.0, 0.0),
        _ if d.y < 0.4 * d.x.max(d.z) => (35.0, 70.0),
        _ => (35.0, 55.0),
    }
}

/// `l`'s model with no fire in it and nothing of what joins it to a neighbour.
fn unlit(l: &Loaded) -> Model {
    let mut bare = l.model.clone();
    for i in (0..bare.parts.len()).filter(|&i| l.model.parts[i].name == FIRE || !shows(link_of(&l.model, i), alone(&l.name))) {
        bare.parts[i].boxes.clear();
    }
    bare
}

/// What `Models::portrait` shows: the models' generation, and the figure, what it holds in its right and left hand and its pack.
type PortraitOf = (u64, [Option<String>; 4]);

/// The inventory's figure: what was last asked for, the last one made, and the way back from the workers.
struct Portrait {
    asked: Option<PortraitOf>,
    shown: Option<std::rc::Rc<crate::sprite::Sprite>>,
    #[allow(clippy::type_complexity)]
    made: (std::sync::mpsc::Sender<(PortraitOf, Option<crate::sprite::Sprite>)>, std::sync::mpsc::Receiver<(PortraitOf, Option<crate::sprite::Sprite>)>),
}

impl Default for Portrait {
    fn default() -> Portrait {
        Portrait { asked: None, shown: None, made: std::sync::mpsc::channel() }
    }
}

/// `l` with its painting read again from its file, where it is not kept.
fn painted(mut l: Loaded) -> Loaded {
    if l.paint.is_none() {
        let png = std::fs::read(format!("data/models/{}.png", l.name)).ok();
        let pal = std::fs::read_to_string("data/palette.toml").ok().and_then(|t| engine::palette::Palette::parse(&t).ok());
        l.paint = pal.and_then(|p| painting_of(&l.model, png, &p).ok()).flatten().map(std::sync::Arc::new);
    }
    l
}

/// How much of `portrait`'s picture the figure fills: the rest is room for what it holds.
pub const PORTRAIT_FILL: f32 = 0.8;

/// Figure `l` standing with `hold` in its right and its left hand and `pack` on its back, as it is seen in the world.
fn portrait(l: &Loaded, hold: [Option<&Loaded>; 2], pack: Option<&Loaded>) -> Option<crate::sprite::Sprite> {
    let mut pose = l.model.pose(None, 0.0);
    tweak(&l.model, &mut pose, &Act { hold: hold.map(|h| h.is_some()), ..Act::default() });
    let [lo, hi] = l.bounds;
    let whole = Mat4::from_scale(Vec3::splat(engine::phys::HEIGHT as f32 / (hi.y - lo.y).max(1e-3)));
    let mut more: Vec<(Model, &Loaded, Mat4)> = Vec::new();
    for (side, (it, part)) in hold.into_iter().zip([hand_part(&l.model), left_hand_part(&l.model)]).enumerate() {
        if let (Some(it), Some(part)) = (it, part) {
            more.push((unlit(it), it, fist(&l.model, &pose, whole, part) * in_fist(it, side, 0.0)));
        }
    }
    if let Some((it, (part, at))) = pack.zip(back_of(&l.model)) {
        let back = whole * pose[part];
        more.push((unlit(it), it, back * pack_on(it, at, 1.0 / back.x_axis.truncate().length().max(1e-6))));
    }
    let own = crate::sprite::Posed { m: &l.model, paint: l.paint.as_deref(), pose: pose.iter().map(|p| whole * *p).collect() };
    let rest = more.iter().map(|(m, l, x)| crate::sprite::Posed { m, paint: l.paint.as_deref(), pose: m.pose(None, 0.0).iter().map(|p| *x * *p).collect() });
    crate::sprite::shot(&std::iter::once(own).chain(rest).collect::<Vec<_>>(), FIGURE_PX, 22.0, 8.0, PORTRAIT_FILL)
}

/// Its pictures, made off the frame thread: a slot's (`picture_view`), and for the `FIGURE` the inventory's large
/// one, nearly level; both from its painting when it has painted boxes.
fn pictures(l: &Loaded, paint: Option<&engine::models::Painting>) -> [Option<crate::sprite::Sprite>; 2] {
    let (yaw, pitch) = picture_view(l);
    // shortcut (`unlit`): only a link part's painted boxes are cleared, not its voxels; clear those too when a link part has any
    let bare = unlit(l);
    // (the player drone's as its slot's: seen from over it)
    let figure = match l.name.as_str() {
        n if n == FIGURE || n.starts_with(crate::looks::LOOKS) => crate::sprite::sprite(&bare, paint, FIGURE_PX, 22.0, 8.0),
        engine::avatar::MODEL => crate::sprite::sprite(&bare, paint, FIGURE_PX, yaw, pitch),
        _ => None,
    };
    [crate::sprite::sprite(&bare, paint, ICON_PX, yaw, pitch), figure]
}

/// A model's painting from its file's bytes: none for unpainted models with a missing or unreadable painting; refused
/// for painted ones (ADR 0114: else a half-written painting would blank it).
fn painting_of(m: &Model, bytes: Option<Vec<u8>>, palette: &engine::palette::Palette) -> Result<Option<engine::models::Painting>, String> {
    let boxes = m.parts.iter().any(|p| !p.boxes.is_empty());
    match bytes.ok_or_else(|| "no painting".to_string()).and_then(|b| engine::models::painting(&b, palette)) {
        Ok(p) if boxes => m.check_painting(&p).map(|_| Some(p)),
        Ok(p) => Ok(Some(p)),
        Err(e) if boxes => Err(e),
        Err(_) => Ok(None),
    }
}

/// The state a placed model plays by itself when it has one (ADR 0117: a torch's flame).
pub const PLACED: &str = "placed";
/// The state a placed cloth plays (family 4), on the wind's clock.
pub const WIND: &str = "wind";

/// The state of a model that turns into the wind (a weathervane, family 6): its clip turns it once round in
/// `VANE_TURN` seconds, and is held at the time of the wind's bearing.
pub const VANE: &str = "vane";
pub const VANE_TURN: f64 = 4.0;
/// The state a chimney cap plays while something burns or works under it (family 6).
pub const OVER_FIRE: &str = "over fire";

/// The turn about up, degrees 0 to 360, that points a model's +z (the grid's i) into the wind at cell `b`: where an
/// (east, north) wind comes from, in the cell's axes (+z toward +x, the grid's j). 0 in still air.
pub fn bearing(world: &World, b: Block, wind: [f32; 2]) -> f32 {
    let c = world.block_centre(b);
    let axis = |v: glam::IVec3| (world.block_centre(Block { pos: b.pos + v, ..b }) - c).normalize();
    let from = -crate::weather::wind_at((c - world.bodies[b.body as usize].centre).normalize(), wind);
    if from.length() < 1e-6 {
        return 0.0;
    }
    (from.dot(axis(glam::IVec3::Y)).atan2(from.dot(axis(glam::IVec3::X))).to_degrees() as f32).rem_euclid(360.0)
}

/// What a model the wind moves is asked into (ADR 0419 families 4 and 6): cloth and chimes (`cloth`) their state
/// `wind` on the wind's clock `blown` (`step` out of step with its neighbour), a vane its state `vane` held at the
/// clip time that turns it into `wind` with a gust's wobble. `wind` is the air where the camera stands (Terra's; none
/// on an airless body).
pub fn by_wind(world: &World, b: Block, cloth: bool, vane: bool, wind: [f32; 2], blown: f64, step: f64) -> Option<(&'static str, f64)> {
    let speed = wind[0].hypot(wind[1]);
    // only Terra has air; in calm they rest in their clip's first pose, and a chime asked into nothing rings not
    if b.body != 0 || speed < CALM {
        return None;
    }
    if cloth {
        return Some((WIND, blown + step));
    }
    if !vane {
        return None;
    }
    // (a whole number of wobbles in the clock's hour, so it has no jump; the stronger the wind, the more it swings)
    let wobble = (blown * std::f64::consts::TAU * 0.35 + step).sin() * (speed as f64).min(12.0);
    Some((VANE, (bearing(world, b, wind) as f64 + wobble).rem_euclid(360.0) / 360.0 * VANE_TURN))
}

/// The states of a panel that leans after the sun (the solar tracker, the solar dish): its clip leans it from `-SUN_LEAN` to `SUN_LEAN` degrees in `SUN_TURN`
/// seconds, the first about the model's z (toward its x), the second about its x (toward its z), and is held where the sun is.
pub const SUN: [&str; 2] = ["sun x", "sun z"];
pub const SUN_LEAN: f64 = 60.0;
pub const SUN_TURN: f64 = 4.0;

/// The state and clip time that lean a tracker in cell `b` to the sun, `to` in its body's own axes. It leans about the one of the grid's two
/// ways that lies nearest north, so a row stays in line and follows the sun from east to west; flat by night, and aboard a ship (`rigid`).
pub fn by_sun(world: &World, b: Block, to: DVec3) -> (&'static str, f64) {
    let c = world.block_centre(b);
    let axis = |v: glam::IVec3| (world.block_centre(Block { pos: b.pos + v, ..b }) - c).normalize();
    // (the model's x is the grid's j, its z the grid's i)
    let (up, x, z) = (axis(glam::IVec3::Z), axis(glam::IVec3::Y), axis(glam::IVec3::X));
    let about_z = z.z.abs() >= x.z.abs();
    let (side, high) = (to.dot(if about_z { x } else { z }), to.dot(up));
    // (back to flat while the sun sinks its last degrees, not at once)
    // (nor from one side to the other at once where a low sun goes round the horizon, near a pole)
    let lean = (side.atan2(high.max(0.1)).to_degrees()).clamp(-SUN_LEAN, SUN_LEAN) * ((high + 0.1) / 0.1).clamp(0.0, 1.0);
    // (a turn about +z leans the top toward -x)
    let lean = if about_z { -lean } else { lean };
    // (by quarter degrees, so that a field shares its poses)
    (SUN[!about_z as usize], ((lean * 4.0).round() / 4.0 / SUN_LEAN + 1.0) / 2.0 * SUN_TURN)
}

/// Whether something burns or works under cell `b` (for a chimney cap's smoke): down through at most six air cells and
/// models, to the first flame that is not out or a `works` cell; a solid block ends the flue.
pub fn over_fire(world: &World, b: Block, works: &dyn Fn(Block) -> bool) -> bool {
    for k in 1..=6 {
        let c = Block { pos: b.pos - glam::IVec3::Z * k, ..b };
        let Some(d) = BLOCKS.get(world.block(c)) else { continue };
        if works(c) || d.flame && !world.flame_out(c) {
            return true;
        }
        if d.solid && d.model.is_none() {
            return false;
        }
    }
    false
}

/// How fast cloth's clock runs in a wind of `speed` m/s: standing in still air (a shot, a body with no air), the
/// clip's own pace in a fresh breeze, two and a half times it in a gale and no more.
pub fn breeze(speed: f32) -> f64 {
    (speed.max(0.0) as f64 * 0.2).min(2.5)
}
/// Wind under this, m/s, is calm: cloth hangs, chimes are still, a vane rests (one step of the wire's 0.25 m/s and a bit).
pub const CALM: f32 = 0.5;

/// A hanging block's model in its cell (ADR 0117): on a floor as is; held from a side, its foot against that wall and
/// top leaned 12 degrees out (a sconce; at 30 it read crooked, bug 2026-11-25_20-03-31). `from` is `fall::held_from`'s
/// (di, dj, dl); x the grid's j, z its i (`cell_axes`).
pub fn hang(from: Option<(i32, i32, i32)>) -> Mat4 {
    match from {
        Some((di, dj, 0)) => {
            let wall = Vec3::new(dj as f32, 0.0, di as f32);
            let mid = Vec3::new(0.5, 0.0, 0.5);
            // the 6 cm stick's back 1 cm off the face, its middle 3 cm further in
            Mat4::from_translation(mid + wall * 0.46 + Vec3::Y * 0.25) * Mat4::from_axis_angle(Vec3::Y.cross(-wall), 12f32.to_radians()) * Mat4::from_translation(-mid)
        }
        _ => Mat4::IDENTITY,
    }
}

/// A block's model in its cell: what a placed one is drawn by (a torch leaning out from its wall), the frame the
/// outline of it in the look-at is drawn in too (bugs/2026-12-06_15-05-21).
pub(crate) fn lean(world: &World, b: Block) -> Mat4 {
    match world.models.get(&b).and_then(|id| BLOCKS.get(*id)) {
        Some(d) if d.hangs && engine::rail::ends(d.id).is_none() => hang(engine::fall::held_from(world, b)),
        Some(d) if engine::links::is_blade(d.id) => blade_look(world, b, d.id).map_or(turned(d.turn), |p| p.1),
        Some(d) => turned(engine::links::turn(d.id, |s| world.edit(Block { pos: b.pos + s, ..b }).unwrap_or(engine::blocks::AIR))),
        None => Mat4::IDENTITY,
    }
}

/// The joined look of the windmill blade `id` placed in cell `b` (`blade_piece`, its neighbours the placed blocks round it).
fn blade_look(world: &World, b: Block, id: u16) -> Option<(&'static str, Mat4)> {
    blade_piece(id, |s| world.edit(Block { pos: b.pos + s, ..b }).unwrap_or(engine::blocks::AIR))
}

/// A windmill blade's piece of one joined blade (`engine::links::blade`, the developer 2026-12-18): its model's name and its turn in the
/// cell, the model's y (its length) rolled about its thin z onto the way from the hub, the farther out the slimmer; None for any other
/// block or a blade alone.
pub(crate) fn blade_piece(id: u16, next: impl Fn(glam::IVec3) -> u16) -> Option<(&'static str, Mat4)> {
    let (piece, d, wide) = engine::links::blade(id, next)?;
    let slim = Vec3::new(wide as f32, 1.0, wide as f32);
    let turn = turned(BLOCKS.get(id)?.turn);
    // (the cell's frame: x the grid's j, y up, z its i)
    let want = Vec3::new(d.y as f32, d.z as f32, d.x as f32);
    let mid = FLOOR + Vec3::Y * 0.5;
    (0..4)
        .map(|k| turn * Mat4::from_translation(mid) * Mat4::from_rotation_z(k as f32 * std::f32::consts::FRAC_PI_2) * Mat4::from_scale(slim) * Mat4::from_translation(-mid))
        .find(|m| m.transform_vector3(Vec3::Y).distance(want) < 1e-3)
        .map(|m| (piece.model(), m))
}

/// A block's model turned `k` quarter turns about its cell's floor middle (a bed, ADR 0287): its +z, the head,
/// then along the grid's way `edit::TURNS[k]` (the model's z is the grid's i, its x the grid's j).
pub(crate) fn turned(k: u8) -> Mat4 {
    Mat4::from_translation(FLOOR) * Mat4::from_rotation_y(k as f32 * std::f32::consts::FRAC_PI_2) * Mat4::from_translation(-FLOOR)
}

/// The place in `list` of the model named `name` that has at least one quad to draw.
fn drawn(list: &[(Loaded, Vec<(u32, u32)>)], name: &str) -> Option<usize> {
    list.iter().position(|(l, _)| l.name == name && l.quads.iter().any(|q| !q.is_empty()))
}

/// A cell's frame in the camera's and its body's: x along the grid's j, y up, z along i (a turn of the axes, so nothing
/// mirrors), each as long as the cell, the corner at the cell's.
pub(crate) fn cell_axes(world: &World, b: Block) -> [DVec3; 4] {
    let body = &world.bodies[b.body as usize];
    let c = b.pos.as_dvec3() + 0.5;
    let at = |i: f64, j: f64| body.dir(b.face as usize, i, j);
    let r = body.layer_r(c.z);
    let up = at(c.x, c.y);
    let si = (at(c.x + 0.5, c.y) - at(c.x - 0.5, c.y)) * r;
    let sj = (at(c.x, c.y + 0.5) - at(c.x, c.y - 0.5)) * r;
    let su = up * (body.layer_r(c.z + 0.5) - body.layer_r(c.z - 0.5));
    [body.centre + up * r - (si + sj + su) * 0.5, sj, su, si]
}

/// Studio view frame of a cell (ADR 0065): `cell_axes` made square, 1 m axes at right angles, y up; the camera and
/// shown model stand in it so the overlay lines up (a cell's own axes are skewed, up to a tenth longer).
pub(crate) fn view_axes(world: &World, b: Block) -> [DVec3; 4] {
    let [o, cx, cy, cz] = cell_axes(world, b);
    let y = cy.normalize();
    let x = (cx - y * cx.dot(y)).normalize();
    let z = x.cross(y) * x.cross(y).dot(cz).signum();
    [o + (cx + cz) * 0.5 - (x + z) * 0.5, x, y, z]
}

/// What a placed model's cell and the six beside it settle, kept as it costs some fifteen tangents and powers and a dozen look-ups for
/// thousands of machines a frame: its model's place in the list, its cell's axes from its body's centre, its
/// turn in the cell (none kept for one that hangs: what holds it may be generated ground) and its joined sides.
#[derive(Clone, Copy)]
struct Stand {
    model: Option<usize>,
    axes: [DVec3; 4],
    lean: Option<Mat4>,
    on: u8,
}

impl Stand {
    fn of(world: &World, b: Block, id: u16, by_name: &impl Fn(&str) -> Option<usize>) -> Stand {
        let [o, x, y, z] = cell_axes(world, b);
        let d = BLOCKS.get(id);
        // (a windmill blade in a row is its piece of one joined blade)
        let model = blade_look(world, b, id).map(|p| p.0).or_else(|| d.and_then(|d| d.model.as_deref())).and_then(by_name);
        let lean = (!d.is_some_and(|d| d.hangs)).then(|| lean(world, b));
        Stand { model, axes: [o - world.bodies[b.body as usize].centre, x, y, z], lean, on: linked_sides(world, b, id) }
    }

    fn axes_in(&self, world: &World, b: Block) -> [DVec3; 4] {
        let [o, x, y, z] = self.axes;
        [world.bodies[b.body as usize].centre + o, x, y, z]
    }
}

/// Drops the stands that an edit since `seen` may have changed, its own cell's and those beside it; all of them for another set of
/// models (`gen`).
fn forget_changed(stands: &mut engine::world::FxMap<Block, Stand>, seen: &mut (u64, (u64, u64)), gen: u64, world: &World) {
    let (edited, now) = world.edited_since(seen.1);
    match edited.filter(|_| seen.0 == gen) {
        Some(cells) => cells.for_each(|b| {
            for d in LINKS.iter().map(|l| glam::IVec3::from(l.1)).chain([glam::IVec3::ZERO]) {
                stands.remove(&Block { pos: b.pos + d, ..b });
            }
            // (a windmill's blade is as wide as its place in its row makes it)
            let row = engine::links::blades_by(|s| world.edit(Block { pos: b.pos + s, ..b }).unwrap_or(engine::blocks::AIR));
            for k in 2..=row {
                for d in LINKS.iter().map(|l| glam::IVec3::from(l.1)) {
                    stands.remove(&Block { pos: b.pos + d * k, ..b });
                }
            }
        }),
        None => stands.clear(),
    }
    *seen = (gen, now);
}

/// Axes (`cell_axes`, `view_axes`) as a frame in the camera's.
fn frame_of([o, x, y, z]: [DVec3; 4], cams: &[(DVec3, DMat3)], b: Block) -> Mat4 {
    let (cam, turn) = cams[b.body as usize];
    (DMat4::from_mat3(turn) * DMat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), (o - cam).extend(1.0))).as_mat4()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A joined blade's piece is drawn with its length (the model's y) along the way away from the hub and its thin z kept along the
    /// row's thin way: a turn-0 blade's tip out along j, a turn-1 blade's root up.
    #[test]
    fn a_blade_piece_points_away_from_its_hub() {
        let id = |n: &str| BLOCKS.id(n);
        let (b0, b1) = (id("windmill blade"), id("windmill blade 1"));
        let (name, m) = blade_piece(b0, |d| if d == -glam::IVec3::Y { b0 } else { engine::blocks::AIR }).unwrap();
        assert_eq!(name, "windmill blade tip");
        // (the cell's frame: x the grid's j, y up, z its i)
        assert!(m.transform_vector3(Vec3::Y).distance(Vec3::X) < 1e-5 && m.transform_vector3(Vec3::Z).distance(Vec3::Z) < 1e-5, "{m}");
        let (name, m) = blade_piece(b1, |d| if d == -glam::IVec3::Z { id("windmill hub 1") } else { engine::blocks::AIR }).unwrap();
        assert_eq!(name, "windmill blade root");
        assert!(m.transform_vector3(Vec3::Y).distance(Vec3::Y) < 1e-5, "{m}");
        let (_, m) = blade_piece(b1, |d| if d == -glam::IVec3::X { b1 } else { engine::blocks::AIR }).unwrap();
        assert!(m.transform_vector3(Vec3::Y).distance(Vec3::Z) < 1e-5 && m.transform_vector3(Vec3::Z).abs().distance(Vec3::X) < 1e-5, "a turn-1 tip out along i, thin along j: {m}");
        assert!(blade_piece(b0, |_| engine::blocks::AIR).is_none() && blade_piece(id("granite"), |_| b0).is_none());
    }

    /// A fuel tank is drawn round where it stands alone, one flat wall along a side others join, and four plain quarters within a tank; its rims show
    /// where the whole tank ends.
    #[test]
    fn a_tank_among_tanks_is_drawn_as_one() {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let m = Model::parse("fuel tank", &include_str!("../../../data/models/fuel tank.toml").replace("\r\n", "\n"), &pal).unwrap();
        // its painted boxes seen with the sides `on` joined: (height, whether it is a slanted one)
        let seen = |on: u8| (0..m.parts.len()).filter(|&i| shows(link_of(&m, i), on)).flat_map(|i| m.parts[i].boxes.iter().map(|b| (b.size, b.turn[1] % 90.0 != 0.0))).collect::<Vec<_>>();
        let (walls, slanted) = (|on| seen(on).iter().filter(|b| b.0[1] == 32).count(), |on| seen(on).iter().filter(|b| b.1).count());
        assert_eq!((walls(0), slanted(0)), (16, 36), "a drum in two rims");
        assert_eq!((walls(0b11_0000), slanted(0b11_0000)), (16, 12), "a length of a drum, no rims");
        // joined at +x: the round of the far side, two flat quarters
        assert_eq!((walls(0b1), slanted(0b1)), (3 + 6 + 2, 18));
        assert_eq!(slanted(0b1111), 0);
        assert!((0..63).all(|on| walls(on) > 0) && walls(63) == 4);
    }

    /// A cable's terminal waits for an open end of a run: its own side open, the opposite side joined.
    /// [draft] Every bucket's model is a vessel, so its slot picture looks into its mouth where its fluid shows: the steel
    /// bucket's full models ("steel bucket of water", part-filled "... 2") too, which are no item rows (a shot showed them
    /// from the side, their lava and molten copper unseen).
    #[test]
    fn every_buckets_model_is_seen_into() {
        for n in ["bucket", "water bucket", "water bucket 2", "steel bucket", "steel bucket of water", "steel bucket of water 1"] {
            assert!(vessel(n), "{n}");
        }
        assert!(!vessel("flint axe") && !vessel("stick of water"));
    }

    #[test]
    fn a_cable_terminal_shows_only_at_an_open_end() {
        let (px, nx) = (1u16 << 0, 1u16 << 1);
        let shows = |side: u16, on: u16| shows(side, on as u8);
        assert!(shows(px | END, nx), "open +x after a joined -x: its terminal");
        assert!(!shows(px | END, 0), "nothing joins it: no run to end");
        assert!(!shows(px | END, px), "the +x side itself joined: no terminal");
        assert!(!shows(px | END, px | nx), "both ends joined: a middle, no terminal");
        assert!(!shows(px | END, nx | 1 << 4), "a T has no open end: the opposite side is a wall");
        assert!(shows(px, px), "a link side shows when joined");
        assert!(shows(px | OPEN, 0), "an open side shows when nothing joins it");
    }

    /// Family 6: a vane's turn points its +z into the wind, in the cell's own axes; a chimney cap smokes over a
    /// flame or a working cell down its flue, not through a plain block, not over a flame under water's place.
    #[test]
    fn a_vane_turns_into_the_wind_and_a_cap_smokes_over_a_fire() {
        let mut w = World::new(768, 256, 1);
        let b = w.air_over_ground(0, w.bodies[0].spawn);
        let b = Block { pos: b.pos + glam::IVec3::Z * 8, ..b };
        let c = w.block_centre(b);
        let axis = |v: glam::IVec3| (w.block_centre(Block { pos: b.pos + v, ..b }) - c).normalize();
        let up = (c - w.bodies[0].centre).normalize();
        let east = DVec3::Z.cross(up).normalize();
        // a wind blowing along `to`, as (east, north)
        let wind = |to: DVec3| [to.dot(east) as f32 * 6.0, to.dot(up.cross(east)) as f32 * 6.0];
        let near = |a: f32, want: f32| ((a - want + 180.0).rem_euclid(360.0) - 180.0).abs() < 3.0;
        assert_eq!(bearing(&w, b, [0.0, 0.0]), 0.0);
        // blowing toward +i: it comes from -i, the model's +z turned half round; toward +j: from -j, +z toward -x
        for (to, want) in [(axis(glam::IVec3::X), 180.0), (-axis(glam::IVec3::X), 0.0), (axis(glam::IVec3::Y), 270.0), (-axis(glam::IVec3::Y), 90.0)] {
            let a = bearing(&w, b, wind(to));
            assert!(near(a, want), "{a} {want}");
            // the engine's own quarter turns agree: +z turned by it lies along where the wind comes from
            let z = glam::Quat::from_rotation_y(a.to_radians()) * Vec3::Z;
            let from = axis(glam::IVec3::X) * z.z as f64 + axis(glam::IVec3::Y) * z.x as f64;
            assert!(from.dot(-to) > 0.99, "{from:?} {to:?}");
        }
        assert!(turned(1).transform_vector3(Vec3::Z).x > 0.99);
        // the cap: nothing under it, a torch three down, a plain block between, a working cell
        let id = |n: &str| BLOCKS.id(n);
        let down = |k: i32| Block { pos: b.pos - glam::IVec3::Z * k, ..b };
        let none = |_: Block| false;
        assert!(!over_fire(&w, b, &none));
        w.set_block(down(3), id("torch"));
        assert!(over_fire(&w, b, &none));
        w.set_block(down(1), id("chimney"));
        assert!(over_fire(&w, b, &none), "through a stack");
        w.set_block(down(2), id("planks"));
        assert!(!over_fire(&w, b, &none), "not through a plain block");
        assert!(over_fire(&w, b, &|c| c == down(1)), "a working cell");
        w.set_block(down(2), 0);
        w.set_block(down(3), 0);
        w.set_block(down(7), id("torch"));
        assert!(!over_fire(&w, b, &none), "too far down");
        // every such model has its state
        for (n, st) in [("weathervane", VANE), ("wind chimes", WIND), ("chimney cap", OVER_FIRE)] {
            let text = std::fs::read_to_string(format!("{}/../../data/models/{n}.toml", env!("CARGO_MANIFEST_DIR"))).unwrap();
            assert!(text.contains(&format!(r#"name = "{st}""#)), "{n}");
        }
    }

    /// A solar tracker's panel, and a solar dish, faces the sun as far as it leans, by its own file's clip; it lies flat by night, and moves by no jump at dusk.
    #[test]
    fn a_tracker_leans_to_the_sun_and_lies_flat_by_night() {
        let w = World::new(768, 256, 1);
        let (panel, dish) = (shipped("solar tracker"), shipped("solar dish"));
        for (l, at) in [(&panel, w.bodies[0].spawn), (&dish, DVec3::new(0.7, 0.1, 0.2).normalize()), (&panel, DVec3::new(-0.2, 0.9, -0.4).normalize())] {
            let b = w.air_over_ground(0, at);
            let c = w.block_centre(b);
            let axis = |v: glam::IVec3| (w.block_centre(Block { pos: b.pos + v, ..b }) - c).normalize();
            let (up, x, z) = (axis(glam::IVec3::Z), axis(glam::IVec3::Y), axis(glam::IVec3::X));
            // the panel's face in the world, for the sun at `to`
            let face = |to: DVec3| {
                let (st, t) = by_sun(&w, b, to.normalize());
                let clip = l.life.states.iter().find(|s| s.name == st).and_then(|s| s.clip.as_deref()).unwrap();
                let poses = l.model.pose(Some(clip), t as f32);
                let n = (l.model.point_at(&poses, "face").unwrap() - l.model.point_at(&poses, "knuckle").unwrap()).normalize();
                x * n.x as f64 + up * n.y as f64 + z * n.z as f64
            };
            // (from east to west: along the grid's way it leans, the other one)
            let east = if by_sun(&w, b, up).0 == SUN[0] { x } else { z };
            for deg in [-85.0f64, -60.0, -30.0, 0.0, 20.0, 60.0, 80.0] {
                let r = deg.to_radians();
                let (to, held) = (up * r.cos() + east * r.sin(), r.clamp(-SUN_LEAN.to_radians(), SUN_LEAN.to_radians()));
                let want = up * held.cos() + east * held.sin();
                assert!(face(to).dot(want) > 0.999, "{deg}: {:?}, not {want:?}", face(to));
            }
            assert!(face(-up).dot(up) > 0.999, "flat by night");
            let dusk = |h: f64| face(east * (1.0 - h * h).sqrt() + up * h);
            assert!((0..40).all(|k| dusk(0.05 - k as f64 * 0.005).dot(dusk(0.045 - k as f64 * 0.005)) > 0.99), "no jump at dusk");
            // a sun that goes round just over or under the horizon, as near a pole
            for h in [-0.03f64, 0.0, 0.03] {
                let round = |deg: f64| face((x * deg.to_radians().cos() + z * deg.to_radians().sin()) * (1.0 - h * h).sqrt() + up * h);
                assert!((0..360).all(|k| round(k as f64).dot(round(k as f64 + 1.0)) > 0.97), "no jump round the horizon at {h}");
            }
        }
    }

    /// The real wind moves them (bug 2026-12-09_19-42-20): nothing sways on an airless body; the vane follows a set
    /// wind; cloth and chimes rest in calm (chimes ring only from their `wind` clip's events).
    #[test]
    fn the_real_wind_moves_cloth_chimes_and_vanes_and_none_on_an_airless_body() {
        let w = World::new(768, 256, 1);
        let b = w.air_over_ground(0, w.bodies[0].spawn);
        let luna = Block { body: 1, ..b };
        assert_eq!(by_wind(&w, luna, true, false, [8.0, 0.0], 10.0, 0.0), None, "no sway on Luna");
        assert_eq!(by_wind(&w, luna, false, true, [8.0, 0.0], 10.0, 0.0), None, "no vane turned on Luna");
        assert_eq!(by_wind(&w, b, true, false, [0.1, 0.1], 10.0, 0.0), None, "chimes and cloth silent in calm");
        assert_eq!(by_wind(&w, b, true, false, [6.0, 0.0], 10.0, 0.5), Some((WIND, 10.5)));
        for wind in [[6.0, 0.0], [0.0, -6.0], [-4.0, 4.0]] {
            let (st, at) = by_wind(&w, b, false, true, wind, 0.0, 0.0).unwrap();
            assert_eq!(st, VANE);
            assert!((at - bearing(&w, b, wind) as f64 / 360.0 * VANE_TURN).abs() < 1e-6, "{wind:?}");
        }
        assert_eq!(breeze(0.0), 0.0, "cloth's clock stands in still air");
    }

    /// Family 4: cloth's clock runs with the wind, not at all in still air and no faster than a gale's; every cloth's
    /// model has the state the game plays on it.
    #[test]
    fn cloth_swings_at_the_winds_pace() {
        assert!((breeze(5.0) - 1.0).abs() < 0.1 && breeze(10.0) > breeze(5.0) && breeze(99.0) == 2.5 && breeze(-1.0) == 0.0);
        for n in ["banner", "flag", "curtain", "open curtain", "awning", "bunting"] {
            assert_eq!(BLOCKS.get(BLOCKS.id(n)).and_then(|d| d.model.as_deref()), Some(n));
            let text = std::fs::read_to_string(format!("{}/../../data/models/{n}.toml", env!("CARGO_MANIFEST_DIR"))).unwrap();
            assert!(text.contains(&format!(r#"name = "{WIND}""#)) && text.contains(r#"clip = "sway""#), "{n}");
        }
    }

    /// A bed's model turns with its row's `turn`: the middle of its head edge (model +z) goes the way its head half
    /// lies, `edit::TURNS` in the cell's axes (x the grid's j, z its i).
    #[test]
    fn a_block_model_turns_with_its_row() {
        for (k, [i, j]) in engine::edit::TURNS.into_iter().enumerate() {
            let got = turned(k as u8).transform_point3(Vec3::new(0.5, 0.0, 1.0));
            let want = FLOOR + Vec3::new(j as f32, 0.0, i as f32) * 0.5;
            assert!(got.distance(want) < 1e-5, "turn {k}: {got} {want}");
        }
    }
    use engine::hand::HAND;
    use glam::Vec4;

    /// ADR 0349: red at once, held, gone by 0.4 s and for the never hurt.
    #[test]
    fn a_hurt_flashes_red_and_fades() {
        assert_eq!((flash(0.0), flash(0.25), flash(0.4), flash(f32::MAX)), (255, 255, 0, 0));
        assert!(flash(0.34) > 0 && flash(0.34) < 255);
    }

    fn furnace(effects: bool) -> Loaded {
        let p = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let mut text = include_str!("../../../data/models/furnace.toml").replace("\r\n", "\n");
        if !effects {
            text = text.replace("effects = [{ effect = \"fire\", point = \"flame\" }, { effect = \"smoke\", point = \"chimney\" }]\n", "");
        }
        let (model, life) = parse_life("furnace.toml", &text, &p, &|_| true, &|_| true).unwrap();
        assert_eq!(life.states.iter().find(|s| s.name == "working").unwrap().effects.is_empty(), !effects);
        Loaded { perch: None, name: "furnace".into(), model, life, quads: Vec::new(), scale: 1.0, boxes: vec![], bounds: [Vec3::ZERO; 2], pictures: Default::default(), rest: Default::default(), paint: None, links: vec![], far: Default::default() }
    }

    /// The interface is one rigid item, so in hand and in its picture it is centred with its front to the eye (ADR 0455); and only a
    /// portable boiler's own steam puffs, not another machine turning it cold.
    #[test]
    fn a_boiler_is_held_by_its_front_and_puffs_only_its_own_steam() {
        assert!(shipped("steel boiler interface").painted_item());
        let l = shipped("portable boiler");
        let puffs = |st: &str| {
            let clip = l.life.states.iter().find(|s| s.name == st).unwrap().clip.clone().unwrap();
            assert!(l.model.clips.iter().any(|c| c.name == clip), "{st} turns");
            l.life.events.iter().find(|(n, _)| *n == clip).map_or(0, |e| e.1.len())
        };
        assert_eq!((puffs("turning"), puffs("working")), (0, 2));
    }

    /// A lamp's panes and flame shine by their own light in every state, the rest of it by the world's.
    #[test]
    fn a_lamps_panes_always_glow() {
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let cell = w.block_at(b.spawn * (b.height(b.spawn) + 0.1));
        let cams = vec![(b.centre + b.spawn * (b.height(b.spawn) + 2.0), DMat3::IDENTITY); w.bodies.len()];
        for name in ["lantern", "hanging lantern", "lamp post", "wall sconce", "fireplace"] {
            let l = shipped(name);
            // (one rigid item still: in hand, in a pile and in its picture as it was)
            assert!(l.painted_item(), "{name}");
            let n = l.model.parts.len() + l.boxes.len();
            let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
            m.list = vec![(l, (0..n as u32).map(|k| (k, 1)).collect())];
            m.show(Some((name.into(), None)), cell);
            m.frame(&w, &cams, 0, (cams[0].0, DVec3::X, b.spawn), 0.0, None, &[], &mut crate::fx::Fx::new(true, 4096, 1.0, 1), &mut crate::audio::Audio::new());
            let lit = m.pieces.iter().filter(|p| p._p[1] & BURNS != 0).count();
            assert!(lit > 0 && lit < m.pieces.len(), "{name}: {lit} of {} glow", m.pieces.len());
        }
    }

    /// A chest's lid is up while its window is open and at rest again after; another block's window moves none.
    #[test]
    fn a_chests_lid_is_up_while_its_window_is_open() {
        let mut w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let (cell, d) = (w.block_at(b.spawn * (b.height(b.spawn) + 0.1)), b.spawn);
        let other = w.block_at(d * (w.bodies[0].height(d) + 3.1));
        w.set_block(cell, BLOCKS.id("chest"));
        w.set_block(other, BLOCKS.id("fridge"));
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        m.list = ["chest", "fridge"].map(|n| (shipped(n), Vec::new())).into();
        let of = |m: &Models, b: Block| m.states.get(&b).cloned();
        m.lids(&w, &[cell], 0.0);
        m.lids(&w, &[cell], 5.0);
        assert_eq!(of(&m, cell).as_deref(), Some("open"));
        m.lids(&w, &[], 6.0);
        assert_eq!(of(&m, cell).as_deref(), Some("shut"));
        m.lids(&w, &[], 6.0 + LID_S * 2.0);
        assert_eq!(of(&m, cell), None, "at rest");
        // opened again while it shuts, then another block's window
        m.lids(&w, &[cell], 8.0);
        m.lids(&w, &[], 8.1);
        m.lids(&w, &[cell], 8.2);
        assert_eq!(of(&m, cell).as_deref(), Some("open"));
        m.lids(&w, &[other], 9.0);
        assert_eq!((of(&m, cell).as_deref(), of(&m, other)), (Some("shut"), None), "a fridge has no lid");
        // a friend opens a second one: each for itself
        w.set_block(other, BLOCKS.id("chest"));
        m.lids(&w, &[other, cell], 10.0);
        m.lids(&w, &[other], 11.0);
        assert_eq!((of(&m, cell).as_deref(), of(&m, other).as_deref()), (Some("shut"), Some("open")));
        m.lids(&w, &[other], 12.0);
        assert_eq!((of(&m, cell), of(&m, other).as_deref()), (None, Some("open")));
        for n in ["chest", "copper chest", "iron chest", "steel chest", "storage chest", "supply chest", "request chest"] {
            let l = shipped(n);
            let tip = |clip: &str, t: f32| l.model.pose(Some(clip), t)[1].transform_point3(Vec3::new(4.0, 5.0, 1.0));
            assert!(tip("open", 9.0).y > tip("open", 0.0).y + 0.3, "{n}: its front goes up");
            assert!((tip("shut", 9.0) - tip("open", 0.0)).length() < 1e-5, "{n}: and comes down where it was");
        }
    }

    /// A boiler's coals are drawn, by their own light, only while its fire burns, and its gauge's hand stands at its steam's pressure.
    #[test]
    fn a_boilers_fire_and_gauge_are_the_machines_own() {
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let cell = w.block_at(b.spawn * (b.height(b.spawn) + 0.1));
        let cams = vec![(b.centre + b.spawn * (b.height(b.spawn) + 2.0), DMat3::IDENTITY); w.bodies.len()];
        for name in ["portable boiler", "steel boiler"] {
            let l = shipped(name);
            // (a boiler's painted boxes as pieces of a quad each, told apart by their place in the list)
            let n = l.model.parts.len() + l.boxes.len();
            let hand = l.model.parts.len() + l.boxes.iter().position(|(p, _)| l.model.parts[*p].name == NEEDLE).expect("a gauge");
            let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
            m.list = vec![(l, (0..n as u32).map(|k| (k, 1)).collect())];
            m.show(Some((name.into(), None)), cell);
            let mut look = |state: Option<&str>, c: f32| {
                m.show_state(state);
                m.show_heat(c);
                m.frame(&w, &cams, 0, (cams[0].0, DVec3::X, b.spawn), 0.0, None, &[], &mut crate::fx::Fx::new(true, 4096, 1.0, 1), &mut crate::audio::Audio::new());
                let x = m.pieces.iter().find(|p| p.q0 == hand as u32).unwrap().x;
                (m.pieces.iter().filter(|p| p._p[1] & BURNS != 0).count(), Vec3::new(x[0][1], x[1][1], x[2][1]).normalize())
            };
            let (cold, still) = look(None, 0.0);
            assert_eq!((cold, look(Some("turning"), 0.0).0), (0, 0), "{name}: no fire, no coals");
            // (out in a guide's picture of it too)
            assert!(crate::guide::model_quads(&shipped(name)).len() < shipped(name).quads.iter().map(Vec::len).sum(), "{name}: cold in a guide");
            assert!(look(Some("lit"), 0.0).0 > 0 && look(Some("working"), 0.0).0 > 0, "{name}: its coals glow");
            for (c, turn) in [(100.0, 13.4), (engine::boiler::VALVE, 174.2), (engine::boiler::BURST, 270.0), (400.0, 270.0)] {
                let a = look(None, c).1.angle_between(still).to_degrees();
                assert!((a - if turn > 180.0 { 360.0 - turn } else { turn as f32 }).abs() < 1.0, "{name} at {c} C: {a}");
            }
        }
    }

    /// Furnace working for a second, then `change` to the models, then 30 s more: the particles alive at the end.
    fn alive_after(change: impl Fn(&mut Models)) -> usize {
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let cell = w.block_at(b.spawn * (b.height(b.spawn) + 0.1));
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        m.list = vec![(furnace(true), Vec::new())];
        m.show(Some(("furnace".into(), None)), cell);
        m.show_state(Some("working"));
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 4096, 1.0, 1), crate::audio::Audio::new());
        let cams = vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()];
        let eye = (b.centre + b.spawn * (b.height(b.spawn) + 2.0), DVec3::X, b.spawn);
        let mut t = 0.0;
        let mut run = |m: &mut Models, fx: &mut crate::fx::Fx, secs: f64| {
            while t < secs {
                m.frame(&w, &cams, 0, eye, t, None, &[], fx, &mut audio);
                fx.step(&w, 0.1);
                t += 0.1;
            }
        };
        run(&mut m, &mut fx, 1.0);
        assert!(fx.live() > 0, "the working furnace burns");
        change(&mut m);
        run(&mut m, &mut fx, 31.0);
        fx.live()
    }

    #[test]
    fn a_bad_palette_keeps_the_models_before() {
        // (the tests run in crates/client, where data/palette.toml is not: the palette read fails)
        assert!(!std::path::Path::new("data/palette.toml").exists());
        let d = std::env::temp_dir().join(format!("technoape-models-keep-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("furnace.toml"), "x").unwrap();
        let mut kept = std::collections::BTreeMap::new();
        kept.insert("furnace".to_string(), furnace(false));
        kept.insert("gone".to_string(), Loaded { name: "gone".into(), ..furnace(false) });
        let names: Vec<String> = load_keeping(&d, "data/effects.toml".as_ref(), "data/sounds.toml".as_ref(), &mut kept).into_iter().map(|l| l.name).collect();
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(names, ["furnace"], "the last good model of each file still there");
    }

    /// The boar of `data/` walking as `creature=boar` with its row's scale times `scale`, `model=boar:walk`
    /// on the planet for 2 s: the first piece's transform and how often its step sound played.
    fn boar_walking(scale: f32) -> (Piece, u32) {
        let (p, n) = boar_drawn(scale, None, false, None);
        (p[0], n)
    }

    /// As `boar_walking`, the Studio's view scale `view` given after `show`, and the boar in hand too: the first
    /// part's pieces (in its cell, then in hand) and the step sounds played.
    fn boar_drawn(scale: f32, view: Option<f32>, in_hand: bool, place: Option<([f32; 2], f32)>) -> (Vec<Piece>, u32) {
        // (meshed, with its real bounds: what the hand reads)
        let mut list = vec![shipped("boar")];
        let text = include_str!("../../../data/creatures.toml").replace("\r\n", "\n");
        // the boar's row alone: the rows after it name models this test does not load
        let row = &text[text.find("[[creature]]\nname = \"boar\"").unwrap()..];
        let row = &row[..row[1..].find("[[creature]]").map_or(row.len(), |i| i + 1)];
        // (the row with its `scale` line set, whatever the data file gives the boar)
        let row: String = row.lines().map(|l| if l.starts_with("scale = ") { format!("scale = {scale:?}\n") } else { format!("{l}\n") }).collect();
        creature_walk(&mut list, "boar", &row);
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let cell = w.block_at(b.spawn * (b.height(b.spawn) + 0.1));
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let parts = (0..list[0].model.parts.len()).map(|_| (0, 1)).collect();
        m.list = vec![(list.remove(0), parts)];
        m.show(Some(("boar".into(), Some("walk".into()))), cell);
        if let Some(s) = view {
            m.show_scale(s);
        }
        if let Some((at, yaw)) = place {
            m.show_place(at, yaw);
        }
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        let eye = (b.centre + b.spawn * (b.height(b.spawn) + 2.0), DVec3::X, b.spawn);
        audio.ear[0] = eye.0;
        let cams = vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()];
        let mut t = 0.0;
        while t < 2.0 {
            m.frame(&w, &cams, 0, eye, t, in_hand.then_some(Hand { item: Some("boar"), swing: 0.0, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None }), &[], &mut fx, &mut audio);
            t += 1.0 / 60.0;
        }
        let n = m.draws[0].count as usize;
        (m.pieces[..n].to_vec(), audio.played.get("step.dirt").copied().unwrap_or(0))
    }

    /// `/spawn boar:2` in a running game: the loaded boar takes the walk its row makes and stands in the cell;
    /// what is no creature or no speed is refused by name and changes nothing; `/spawn` alone takes it away.
    #[test]
    fn spawn_stands_a_creature_of_the_rows_walking_and_refuses_by_name() {
        let p = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let (model, life) = parse_life("boar.toml", include_str!("../../../data/models/boar.toml"), &p, &|_| true, &|_| true).unwrap();
        let text = include_str!("../../../data/creatures.toml").replace("\r\n", "\n");
        let row = &text[text.find("[[creature]]\nname = \"boar\"").unwrap()..];
        let row = &row[..row[1..].find("[[creature]]").map_or(row.len(), |i| i + 1)];
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let cell = w.block_at(b.spawn * (b.height(b.spawn) + 0.1));
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let parts = (0..model.parts.len()).map(|_| (0, 1)).collect();
        m.list = vec![(Loaded { perch: None, name: "boar".into(), quads: vec![Vec::new(); model.parts.len()], model, life, scale: 1.0, boxes: vec![], bounds: [Vec3::ZERO; 2], pictures: Default::default(), rest: Default::default(), paint: None, links: vec![], far: Default::default() }, parts)];
        for (bad, why) in [("ape", "no creature 'ape'"), ("boar:fast", "metres a second")] {
            let e = m.spawn_from(bad, row, cell).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
            assert!(m.spec.is_none() && !m.list[0].0.model.clips.iter().any(|c| c.name == "walk"), "{bad} changed something");
        }
        let said = m.spawn_from("boar:2", row, cell).unwrap();
        assert!(said.starts_with("boar walks"), "{said}");
        assert_eq!(m.spec.as_ref().map(|s| (s.0.as_str(), s.1.as_deref())), Some(("boar", Some("walk"))));
        assert!(m.list[0].0.model.clips.iter().any(|c| c.name == "walk") && m.cells == vec![cell]);
        // the spec the watcher reads at its next reading of the models (that reading is not run here)
        assert_eq!(m.creature.lock().unwrap().as_deref(), Some("boar:2"));
        m.spawn_from("", row, cell).unwrap();
        assert!(m.spec.is_none() && m.creature.lock().unwrap().is_none());
    }

    fn axis_len(p: &Piece, r: usize) -> f32 {
        Vec3::new(p.x[0][r], p.x[1][r], p.x[2][r]).length()
    }

    /// A creature's scale is its cells' only: the same model in hand is drawn as any block in hand.
    #[test]
    fn a_creatures_scale_never_reaches_the_model_in_hand() {
        let ((one, _), (two, _)) = (boar_drawn(1.0, None, true, None), boar_drawn(2.0, None, true, None));
        assert_eq!((one.len(), two.len()), (2, 2), "in its cell and in hand");
        for r in 0..3 {
            assert!((axis_len(&two[0], r) / axis_len(&one[0], r) - 2.0).abs() < 1e-3, "the cell's axis {r}");
            assert!((axis_len(&two[1], r) / axis_len(&one[1], r) - 1.0).abs() < 1e-3, "in hand, axis {r}: {} then {}", axis_len(&one[1], r), axis_len(&two[1], r));
        }
    }

    /// The boar's first part drawn once in hand, its file's `item` set to `item`; and, with `pile`, lying in a pile.
    fn in_hand(item: Option<f32>, pile: bool) -> Vec<Piece> {
        let mut l = shipped("boar");
        l.model.item = item;
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let parts = (0..l.model.parts.len()).map(|_| (0, 1)).collect();
        m.list = vec![(l, parts)];
        if pile {
            let at = crate::fx::At::floor_of(&w, w.air_over_ground(0, b.spawn));
            m.piles = vec![crate::piles::Lying { name: "boar".into(), item: true, tool: false, body: 0, p: at.p.as_dvec3(), axes: at.axes, turn: 0.3, fit: 1.0, joined: None, shows: None }];
        }
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        let eye = (b.centre + b.spawn * (b.height(b.spawn) + 2.0), DVec3::X, b.spawn);
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, eye, 0.0, Some(Hand { item: Some("boar"), swing: 0.0, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None }), &[], &mut fx, &mut audio);
        m.pieces[..m.draws[0].count as usize].to_vec()
    }

    /// ADR 0114: a model of painted boxes (flint, clutter) has a quad a pixel for an instance, on all six faces of
    /// its box, and is drawn in hand (ADR 0110 said so; before this nothing was drawn).
    #[test]
    fn a_painted_box_model_is_drawn_in_hand() {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let (model, life) = parse_life("flint.toml", include_str!("../../../data/models/flint.toml"), &pal, &|_| true, &|_| true).unwrap();
        let paint = engine::models::painting(include_bytes!("../../../data/models/flint.png"), &pal).unwrap();
        // what the file says, so the test follows a repainted flint (four boxes since 2026-11-16): its parts, its
        // boxes, the first box's middle
        let (parts, n, bx) = (model.parts.len(), model.parts[0].boxes.len(), model.parts[0].boxes[0].clone());
        let size = Vec3::from(bx.size.map(|v| v.max(1) as f32));
        let mid = bx.frame().transform_point3(size * 0.5);
        let l = Loaded::new("flint".into(), model, life, Some(&paint));
        assert_eq!((l.quads.len(), l.boxes.len()), (parts + n, n), "its part (one empty voxel), then its boxes");
        let dirs: std::collections::BTreeSet<u32> = l.quads[parts].iter().map(|q| q[0] >> 18 & 7).collect();
        assert_eq!(dirs.len(), 6, "six faces");
        let (centre, half) = ((l.bounds[0] + l.bounds[1]) * 0.5, (l.bounds[1] - l.bounds[0]).length() * 0.5);
        assert!((centre - mid * engine::models::VOXEL).length() < 0.02 + if n == 1 { 0.0 } else { half }, "its bounds about its boxes: {:?} against {}", l.bounds, mid * engine::models::VOXEL);
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let parts = l.quads.iter().map(|q| (0, q.len() as u32)).collect();
        m.list = vec![(l, parts)];
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        let eye = (b.centre + b.spawn * (b.height(b.spawn) + 2.0), DVec3::X, b.spawn);
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, eye, 0.0, Some(Hand { item: Some("flint"), swing: 0.0, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None }), &[], &mut fx, &mut audio);
        assert_eq!(m.draws.iter().map(|d| d.count as usize).sum::<usize>(), n, "each box drawn once, in hand");
        assert!(m.draws.iter().all(|d| d.quads > 0));
        // its middle where the hand holds things (not low in its cell, under the screen's edge); a flat thing's
        // painted top is turned to the eye, and a lump like the flint's new model (2026-12-06) shows its painted front
        let p = m.pieces[m.draws[0].first as usize];
        let at = |v: Vec4| Vec3::new(Vec4::from(p.x[0]).dot(v), Vec4::from(p.x[1]).dot(v), Vec4::from(p.x[2]).dot(v));
        let (fwd, up) = (eye.1, eye.2);
        let right = fwd.cross(up).normalize();
        let hold = (fwd * 0.8 + right * 0.42 - right.cross(fwd) * 0.36).as_vec3();
        let mid = size.extend(2.0) * 0.5;
        // (the model's middle is held there: a box of several lies within the model's half size of it)
        assert!((at(mid) - hold).length() < 0.03 + if n == 1 { 0.0 } else { half }, "{} against {hold}", at(mid));
        assert!(at(Vec4::Z).normalize().dot(-fwd.as_vec3()) > 0.6, "its painted front to the eye: {}", at(Vec4::Z));
    }

    /// bugs/2026-12-09_19-17-13: a BlockCutter's piece in a slot and in hand was the plain grey cube; it is drawn by
    /// its own model's name (`cut_model`, built for the pieces in the pack too), each piece its own.
    #[test]
    fn a_piece_in_a_slot_or_hand_is_its_own_model() {
        use engine::items::Stack;
        let (a, b) = (engine::cut::BASE, engine::cut::BASE + 7);
        assert_eq!(stack_name(Stack::new(a, 1)), format!("{HELD}{CUT}{a}"));
        assert_ne!(stack_name(Stack::new(a, 1)), stack_name(Stack::new(b, 1)));
    }

    /// A part-filled bucket is drawn at its fill, everywhere by one name; each name has its model, with its water in a
    /// part of its own; a stack made for show (no payload) and a full one are the full bucket.
    #[test]
    fn a_bucket_is_drawn_as_full_as_it_is() {
        use engine::items::{Stack, ITEMS};
        let item = ITEMS.named("water bucket").unwrap();
        let name = |payload: i64| stack_name(Stack { payload: payload as u64, ..Stack::new(item, 1) });
        let u = engine::liquid::U;
        assert_eq!([0, 1, u / 3, u / 2, u * 2 / 3 + 1, u - 1, u].map(name), ["water bucket", "water bucket 1", "water bucket 1", "water bucket 2", "water bucket 3", "water bucket 3", "water bucket"]);
        assert_eq!(stack_name(Stack { payload: 5, ..Stack::new(ITEMS.named("flint axe").unwrap(), 1) }), "flint axe", "a tool's payload is its wear");
        // any fluid in a bucket kind ([draft]): drawn as its water bucket, as full as it is
        let (copper, steel) = (ITEMS.named("bucket").unwrap(), ITEMS.named("steel bucket").unwrap());
        let tin = engine::fluids::FLUIDS.now().kind("molten tin").unwrap();
        let of = |b: u16, units: i64| stack_name(Stack { payload: engine::items::bucket_payload(tin, units, 300.0), ..Stack::new(b, 1) });
        assert_eq!([of(copper, u / 2), of(copper, u), of(steel, u / 4), of(steel, u)], ["water bucket 2", "water bucket", "steel bucket of water 1", "steel bucket of water"]);
        assert_eq!((stack_name(Stack::new(copper, 1)), stack_name(Stack::new(steel, 1))), ("bucket".into(), "steel bucket".into()));
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models");
        let mut high = Vec::new();
        for name in ITEMS.defs.iter().filter(|d| d.full.is_some()).map(|d| d.name.as_str()).chain(["steel bucket of water"]) {
            for n in [format!("{name} 1"), format!("{name} 2"), format!("{name} 3"), name.to_string()] {
                let text = std::fs::read_to_string(dir.join(format!("{n}.toml"))).unwrap_or_else(|e| panic!("{n}: {e}"));
                let m = Model::parse(&n, &text.replace("\r\n", "\n"), &pal).unwrap();
                let water = m.parts.iter().find(|p| p.name == "water").unwrap_or_else(|| panic!("{n}: no water"));
                high.push(water.boxes[0].at[1] + water.boxes[0].size[1] as f32);
            }
        }
        assert!(high.len() >= 8 && high.chunks(4).all(|c| c.windows(2).all(|h| h[0] < h[1])), "more water, higher: {high:?}");
        // every fill is held, laid and pictured as the empty bucket is, standing, and its water is seen over the rim
        let load = |n: &str| {
            let model = Model::parse(n, &std::fs::read_to_string(dir.join(format!("{n}.toml"))).unwrap().replace("\r\n", "\n"), &pal).unwrap();
            let png = painting_of(&model, std::fs::read(dir.join(format!("{n}.png"))).ok(), &pal).unwrap();
            Loaded::new(n.into(), model, Life::default(), png.as_ref())
        };
        let empty = load("bucket");
        for n in ["water bucket 1", "water bucket 2", "water bucket 3", "water bucket"] {
            let l = load(n);
            assert_eq!((l.held(), l.lying(true, false), picture_view(&l), tool_turn(n)), (empty.held(), empty.lying(true, false), picture_view(&empty), tool_turn("bucket")), "{n}");
            assert_eq!(l.lying(true, false).1, Mat4::IDENTITY, "{n} stands");
            // (the mouth is 18 px deep and its rim 20.6 px up; the eye looks down on the hand at about 23 degrees)
            let w = &l.model.parts.iter().find(|p| p.name == WATER).unwrap().boxes[0];
            let under = 20.6 - (w.at[1] + w.size[1] as f32);
            for down in [23.0 + VESSEL_TIP, picture_view(&l).1] {
                assert!(under < 18.0 * down.to_radians().tan(), "{n}: its water is {under} px under the rim, seen from {down} degrees");
            }
        }
    }

    /// The water in a held bucket leans as the hand moves, swings past and comes to rest, never over its most; its box
    /// leans about its own middle and stays inside its walls.
    #[test]
    fn the_water_in_a_held_bucket_sloshes_and_settles() {
        let mut s = Slosh::default();
        let mut run = |want: [f32; 2], secs: f32| {
            let mut seen = Vec::new();
            for _ in 0..(secs * 100.0) as usize {
                s.step(want, 0.01);
                seen.push(s.tilt[0]);
                assert!(s.tilt.iter().all(|t| t.abs() <= Slosh::MOST));
            }
            seen
        };
        assert!(run([0.0; 2], 1.0).iter().all(|t| *t == 0.0), "a still hand, still water");
        assert!(run([0.2, 0.0], 0.5).iter().any(|t| *t > 0.25), "past where the hand sends it");
        let back = run([0.0; 2], 6.0);
        assert!(back.iter().any(|t| *t < -0.05), "and back over the middle");
        assert!(back[back.len() - 100..].iter().all(|t| t.abs() < 0.005), "then at rest");
        run([9.0, -9.0], 2.0);
        for _ in 0..50 {
            s.step([9.0, -9.0], 0.1);
            assert!(s.tilt.iter().all(|t| t.is_finite() && t.abs() <= Slosh::MOST), "a slow frame too");
        }
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let m = Model::parse("water bucket 2", &include_str!("../../../data/models/water bucket 2.toml").replace("\r\n", "\n"), &pal).unwrap();
        let lean = sloshed(&m, [0.3, 0.1]);
        let boxes: Vec<_> = m.parts.iter().flat_map(|p| p.boxes.iter()).collect();
        assert!(!lean.is_empty() && lean.len() == m.parts.iter().filter(|p| p.name == WATER).map(|p| p.boxes.len()).sum(), "the water alone");
        let (b, x) = (boxes[lean[0].0], lean[0].1);
        let [w, h, d] = b.size.map(|v| v as f32);
        let mid = Vec3::new(w, h, d) * 0.5;
        assert!((x.transform_point3(mid) - mid).length() < 1e-5, "about its middle");
        let (l, r) = (x.transform_point3(Vec3::new(0.0, h, d * 0.5)), x.transform_point3(Vec3::new(w, h, d * 0.5)));
        assert!((l.x, r.x) == (0.0, w) && (r.y - l.y - 0.3 * w).abs() < 1e-4, "higher at +x, between the same walls: {l} {r}");
    }

    /// A pipe is a straight tube along the way it runs, also at its open end and alone, and a plate with its arms where it turns or
    /// crosses; its clear form the same, a window on each side of a turn where nothing joins.
    #[test]
    fn a_pipe_runs_straight_or_turns() {
        let (pipe, stone) = (BLOCKS.id("copper pipe"), BLOCKS.id("stone"));
        assert_eq!([0, 0b1, 0b10, 0b100, 0b10_0000, 0b101, 0b11].map(|on| run_on(pipe, on)), [0b11, 0b11, 0b11, 0b1100, 0b11_0000, 0b101, 0b11]);
        assert_eq!(run_on(stone, 0b1), 0b1);
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let m = Model::parse("clear pipe", &include_str!("../../../data/models/clear pipe.toml").replace("\r\n", "\n"), &pal).unwrap();
        let seen = |on: u8| (0..m.parts.len()).filter(|&i| !m.parts[i].boxes.is_empty() && shows(link_of(&m, i), on)).map(|i| m.parts[i].name.as_str()).collect::<Vec<_>>();
        assert_eq!(seen(0b1100), ["run z", "link+z", "link-z", "water", "steam"]);
        assert_eq!(seen(0b1_0001), ["hub-x", "hub-y", "hub+z", "hub-z", "link+x", "link+y", "water", "steam"]);
    }

    /// What is in a clear pipe's bore stays in it however far it has moved, fills it from end to end along each axis without a gap, and
    /// stands as high as it is full, the steam over it.
    #[test]
    fn a_clear_pipes_water_fills_its_bore() {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let m = Model::parse("clear pipe", &include_str!("../../../data/models/clear pipe.toml").replace("\r\n", "\n"), &pal).unwrap();
        let boxes: Vec<_> = m.parts.iter().flat_map(|p| p.boxes.iter().map(move |b| (p.name.as_str(), b))).collect();
        // (model axis of `RUNS`' order)
        for (axis, along) in [(0, 0), (1, 2), (2, 1)] {
            for moved in [0.0, 0.7, 7.9, 23.5] {
                let seen = Seen { level: 0.5, steam: true, axis, moved, speed: 0.0, tint: 0 };
                let spans = |part: &str| -> Vec<[Vec3; 2]> {
                    bore(&m, RUNS[axis], seen).into_iter().filter(|(k, w)| boxes[*k].0 == part && boxes[*k].1.size[0] > 0 && w.x_axis != glam::Vec4::ZERO).map(|(k, w)| {
                        let b = boxes[k].1;
                        let x = Mat4::from_translation(Vec3::from(b.at)) * w;
                        let (p, q) = (x.transform_point3(Vec3::ZERO), x.transform_point3(Vec3::from(b.size.map(|v| v as f32))));
                        [p.min(q), p.max(q)]
                    }).collect()
                };
                let (water, steam) = (spans("water"), spans("steam"));
                let round = |v: Vec3| v.to_array().map(|x| (x * 100.0).round() / 100.0);
                let ends = |s: &[[Vec3; 2]]| (round(s.iter().fold(Vec3::MAX, |a, b| a.min(b[0]))), round(s.iter().fold(Vec3::MIN, |a, b| a.max(b[1]))));
                let (mut lo, mut hi) = ([8.0; 3], [24.0; 3]);
                (lo[along], hi[along]) = (6.0, 26.0);
                let (mut wet, mut dry) = (hi, lo);
                (wet[1], dry[1]) = (16.0, 16.0);
                assert_eq!((ends(&water), ends(&steam)), ((lo, wet), (dry, hi)), "axis {axis}, moved {moved}");
                if along != 1 {
                    let long: f32 = water.iter().map(|s| s[1][along] - s[0][along]).sum();
                    assert!((long - 20.0).abs() < 1e-3, "no gap, none twice: {long}");
                }
            }
        }
        assert!(bore(&m, 0b11, Seen::default()).iter().all(|(_, w)| w.x_axis == glam::Vec4::ZERO), "an empty one shows nothing");
    }

    /// A pick worn: nothing changes new; worn, both ends of its head shorten toward where they join it, each end still one
    /// piece (the steel one's angled points in their own line too), and the haft, its grip and
    /// the eye stay; a hoe and the electric tools keep their shape.
    #[test]
    fn a_worn_pick_loses_its_points_and_keeps_its_handle() {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let read = |name: &str| {
            let text = std::fs::read_to_string(format!("{}/../../data/models/{name}.toml", env!("CARGO_MANIFEST_DIR"))).unwrap().replace("\r\n", "\n");
            Model::parse(&format!("{name}.toml"), &text, &pal).unwrap()
        };
        for name in ["flint pick", "steel pick", "steel axe", "iron hammer"] {
            let m = read(name);
            assert!(worn(name, &m, 0.0).is_empty());
            let boxes: Vec<_> = m.parts.iter().flat_map(|p| p.boxes.iter()).collect();
            let w = worn(name, &m, 1.0);
            // (box, its inner and its outer end along x in its own pixels, before and after)
            let mut sides = [0, 0];
            for (k, t) in &w {
                let (b, sx) = (boxes[*k], boxes[*k].size[0] as f32);
                assert!(!(b.at[0] < 16.0 && b.at[0] + sx > 16.0), "{name}: box {k} is on the haft's line");
                let (x0, x1) = (t.transform_point3(Vec3::ZERO).x, t.transform_point3(Vec3::new(sx, 0.0, 0.0)).x);
                assert!((x1 - x0 - 0.4 * sx).abs() < 1e-4, "{name} {k}: 40 % long");
                let right = b.at[0] > 16.0;
                sides[right as usize] += 1;
                if b.turn[2] != 0.0 {
                    assert!(if right { x0.abs() < 1e-4 } else { (x1 - sx).abs() < 1e-4 }, "{name} {k}: an angled point keeps its join");
                }
            }
            assert!(sides[0] > 0 && sides[1] > 0, "{name}: {sides:?}");
        }
        for name in ["steel hoe", "chainsaw", "angle grinder", "electric drill"] {
            assert!(worn(name, &read(name), 1.0).is_empty(), "{name}");
        }
        // the flint's points still touch the flint they are on
        let (m, near) = (read("flint pick"), |a: f32, b: f32| (a - b).abs() < 1e-3);
        let boxes: Vec<_> = m.parts.iter().flat_map(|p| p.boxes.iter()).collect();
        let spans: Vec<(f32, f32)> = worn("flint pick", &m, 1.0).iter().map(|(k, t)| (boxes[*k].at[0] + t.transform_point3(Vec3::ZERO).x, boxes[*k].at[0] + t.transform_point3(Vec3::new(boxes[*k].size[0] as f32, 0.0, 0.0)).x)).collect();
        assert_eq!(spans.len(), 4, "{spans:?}");
        for right in [false, true] {
            let e: Vec<_> = spans.iter().filter(|s| (s.0 > 16.0) == right).collect();
            assert!(e.len() == 2 && (near(e[0].0, e[1].1) || near(e[0].1, e[1].0)), "{spans:?}");
        }
        // a shovel's blade lies across the middle: no end, nothing worn away
        {
            let name = "copper shovel";
            let text = std::fs::read_to_string(format!("{}/../../data/models/{name}.toml", env!("CARGO_MANIFEST_DIR"))).unwrap().replace("\r\n", "\n");
            let m = Model::parse(&format!("{name}.toml"), &text, &pal).unwrap();
            let bs: Vec<_> = m.parts.iter().flat_map(|p| p.boxes.iter()).collect();
            let mid = (bs.iter().map(|b| b.at[0]).fold(f32::MAX, f32::min) + bs.iter().map(|b| b.at[0] + b.size[0] as f32).fold(f32::MIN, f32::max)) / 2.0;
            assert!(worn("copper shovel", &m, 1.0).iter().all(|(k, _)| !(bs[*k].at[0] < mid && bs[*k].at[0] + bs[*k].size[0] as f32 > mid)), "{name}");
        }
    }

    /// Review of ADR 0114: a painted model's painting missing, unreadable or too small for its boxes refuses the
    /// model (a reload keeps its last good one); a voxel model reads without one.
    #[test]
    fn a_painted_model_without_a_good_painting_is_refused() {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let flint = Model::parse("flint.toml", include_str!("../../../data/models/flint.toml"), &pal).unwrap();
        let png = include_bytes!("../../../data/models/flint.png").to_vec();
        assert!(painting_of(&flint, Some(png.clone()), &pal).unwrap().is_some());
        assert!(painting_of(&flint, None, &pal).is_err(), "missing");
        assert!(painting_of(&flint, Some(png[..png.len() / 2].to_vec()), &pal).is_err(), "half written");
        let small = engine::models::painting(include_bytes!("../../../data/models/pebbles.png"), &pal).unwrap();
        let mut stone = Model::parse("loose stone.toml", include_str!("../../../data/models/loose stone.toml"), &pal).unwrap();
        stone.parts[0].boxes[0].uv = [small.w, small.h];
        let mut bytes = Vec::new();
        bytes.extend_from_slice(include_bytes!("../../../data/models/pebbles.png"));
        assert!(painting_of(&stone, Some(bytes), &pal).is_err(), "its boxes outside the painting");
        let voxels = Model::parse("cube.toml", "colours = [\"copper\"]
[[part]]
name = \"a\"
box = [1, 1, 1]
voxels = \"a\"
", &pal).unwrap();
        assert!(painting_of(&voxels, None, &pal).unwrap().is_none(), "a voxel model needs none");
    }

    /// Review of ADR 0114: a model that loads but has nothing to draw (a painted one without its painting) is no
    /// model to the hand, a pile or a slot: the item is its cube again.
    #[test]
    fn a_model_with_nothing_to_draw_is_its_cube() {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let (model, life) = parse_life("flint.toml", include_str!("../../../data/models/flint.toml"), &pal, &|_| true, &|_| true).unwrap();
        let l = Loaded::new("flint".into(), model, life, None);
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let parts = l.quads.iter().map(|q| (0, q.len() as u32)).collect();
        m.list = vec![(l, parts)];
        assert!(!m.has("flint"), "nothing to draw");
        assert!(m.picture("flint", 0).is_none(), "no picture in a slot either");
        let cell = w.air_over_ground(0, b.spawn);
        let piles = [(cell, vec![Some(engine::items::Stack::new(engine::items::ITEMS.named("flint").unwrap(), 1))])].into_iter().collect();
        let (lying, cubes, _) = crate::piles::lay(&w, &piles, w.block_centre(cell), &|n, i, t| m.lying_half(n, i, t));
        assert_eq!((lying.len(), cubes.len()), (0, 1), "its cube in the pile");
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        let eye = (b.centre + b.spawn * (b.height(b.spawn) + 2.0), DVec3::X, b.spawn);
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, eye, 0.0, Some(Hand { item: Some("flint"), swing: 0.0, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None }), &[], &mut fx, &mut audio);
        assert!(m.draws.is_empty(), "nothing in hand");
    }

    /// Review of ADR 0114: a voxel model in hand (a block's, a creature's) is held as before: its cell's corner where
    /// it was, not moved to its middle nor tipped; only flat painted items are.
    #[test]
    fn a_voxel_model_in_hand_is_held_as_before() {
        let p = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let _ = p;
        let l = shipped("boar");
        assert!(l.bounds[1].x > l.bounds[0].x, "real bounds");
        let first = l.quads.iter().position(|q| !q.is_empty()).unwrap();
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let parts = l.quads.iter().map(|q| (0, q.len() as u32)).collect();
        m.list = vec![(l, parts)];
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        let eye = (b.centre + b.spawn * (b.height(b.spawn) + 2.0), DVec3::X, b.spawn);
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, eye, 0.0, Some(Hand { item: Some("boar"), swing: 0.0, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None }), &[], &mut fx, &mut audio);
        // main's hold: the cell's corner so that its middle is at the hand's point, its axes 0.35 m
        let (fwd, up) = (eye.1, eye.2);
        let right = fwd.cross(up).normalize();
        let up = right.cross(fwd);
        let s = 0.35 * IN_HAND;
        let o = fwd * 0.8 + right * ITEM_HOLD.0 - up * ITEM_HOLD.1 - (right + up - fwd) * (s * 0.5);
        let x = DMat4::from_cols((right * s).extend(0.0), (up * s).extend(0.0), (-fwd * s).extend(0.0), o.extend(1.0)).as_mat4();
        let l = &m.list[0].0;
        let idle = l.model.clips.iter().find(|c| c.name == "idle").map(|c| c.name.as_str());
        let mut pose = l.model.pose(idle, 0.0);
        pose.extend(l.boxes.iter().map(|(part, f)| pose[*part] * *f).collect::<Vec<_>>());
        let want = (x * pose[first]).transpose();
        let got = m.pieces[m.draws[0].first as usize];
        for (r, row) in [want.x_axis, want.y_axis, want.z_axis].iter().enumerate() {
            assert!((Vec4::from(got.x[r]) - *row).length() < 1e-4, "row {r}: {:?} against {row}", got.x[r]);
        }
    }

    /// Bug 2026-11-26_15-03-34: a pick, axe or hammer in hand has its head (+x) pointing ahead, away from the eye,
    /// about its cell's middle; flat blades and non-tools face the eye as before.
    #[test]
    fn a_hafted_tool_points_its_head_ahead() {
        let t = tool_turn("bronze pick");
        assert!(t.transform_vector3(Vec3::X).abs_diff_eq(-Vec3::Z, 1e-6), "the head points ahead");
        assert!(t.transform_point3(Vec3::splat(0.5)).abs_diff_eq(Vec3::splat(0.5), 1e-6), "turned about its cell's middle");
        assert_eq!(tool_turn("bronze shovel"), Mat4::IDENTITY, "a flat blade faces the eye");
        assert_eq!(tool_turn("flint"), Mat4::IDENTITY);
    }

    /// A ship's block is drawn where it stands in its cell, under the hull over it or on its wall; what lies loose, on the floor and in the middle.
    #[test]
    fn a_ships_block_stands_in_its_cell_as_placed() {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models");
        let [leg, ladder] = ["folded landing leg", "ladder"].map(|name| {
            let text = std::fs::read_to_string(dir.join(format!("{name}.toml"))).unwrap();
            let (model, life) = parse_life(&format!("{name}.toml"), &text, &pal, &|_| true, &|_| true).unwrap();
            let png = painting_of(&model, std::fs::read(dir.join(format!("{name}.png"))).ok(), &pal).unwrap();
            Loaded::new(name.into(), model, life, png.as_ref()).bounds
        });
        assert!((put(true, leg).y + leg[1].y - 1.0).abs() < 0.01, "up against the hull: {leg:?}");
        assert!(put(true, ladder).z + ladder[1].z > 0.45, "on its wall: {ladder:?}");
        assert!((put(false, leg).y + leg[0].y).abs() < 1e-6 && (put(false, ladder).z + ladder[1].z) < 0.1);
    }

    /// Review of ADR 0114: of hand models, only flat ones (the stick; the flint until its 2026-12-06 lump) are tipped;
    /// voxel ones (creatures, furnace) are held as before.
    #[test]
    fn only_flat_painted_models_are_tipped_in_hand() {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models");
        let mut tipped = vec![];
        for name in ["berries", "flint", "loose stone", "mushroom", "stick", "boar", "furnace", "ape", "deer"] {
            let text = std::fs::read_to_string(dir.join(format!("{name}.toml"))).unwrap();
            let (model, life) = parse_life(&format!("{name}.toml"), &text, &pal, &|_| true, &|_| true).unwrap();
            let png = painting_of(&model, std::fs::read(dir.join(format!("{name}.png"))).ok(), &pal).unwrap();
            let l = Loaded::new(name.into(), model, life, png.as_ref());
            let h = l.held();
            if (l.bounds[1] - l.bounds[0]).max_element() > HAND_CELLS {
                // (longer than a hand holds: about its middle, and smaller)
                assert!(h.transform_point3((l.bounds[0] + l.bounds[1]) * 0.5).distance(Vec3::splat(0.5)) < 1e-4 && l.hand_m() < engine::models::ITEM_M, "{name}");
            } else if !l.painted_item() {
                assert_eq!(h, Mat4::IDENTITY, "{name}: a voxel model or a painted figure is held by its cell as on main");
            } else if h.y_axis.y < 0.99 {
                tipped.push(name);
            }
        }
        assert_eq!(tipped, ["stick"], "the flint is a lump now: held upright, not tipped");
    }

    /// ADR 0114: a model's `item` is the size of its cell in hand (IN_HAND times, first person), in place of the
    /// fixed 0.35 m; a pile lays it at `PICKUP_SCALE` times its size.
    #[test]
    fn a_models_item_size_is_its_size_in_hand_and_in_a_pile() {
        let (plain, small) = (in_hand(None, false), in_hand(Some(0.2), false));
        for r in 0..3 {
            assert!((axis_len(&small[0], r) / axis_len(&plain[0], r) - 0.2 / 0.35).abs() < 1e-3, "axis {r}: {} then {}", axis_len(&plain[0], r), axis_len(&small[0], r));
        }
        let lying = in_hand(Some(0.2), true);
        assert_eq!(lying.len(), 2, "in hand and in the pile");
        for r in 0..3 {
            // (first person draws it IN_HAND times larger, bugs/2026-11-29_08-13-09)
            assert!((axis_len(&lying[1], r) / axis_len(&small[0], r) - PICKUP_SCALE / IN_HAND as f32).abs() < 1e-3, "lying, axis {r}");
        }
    }

    /// ADR 0114 second round: a flint axe in a pile rests on the ground (lowest corner at the floor); a tool lies at
    /// `TOOL_LYING` times its `item` size (about 42 cm), else `PICKUP_SCALE` times.
    #[test]
    fn a_lying_axe_rests_on_the_floor_at_its_size() {
        for (tool, fit, k) in [(true, 1.0, TOOL_LYING), (false, 1.0, PICKUP_SCALE), (true, 0.5, TOOL_LYING * 0.5)] {
            let (low, span, long) = lying_axe(tool, fit);
            assert!(low.abs() < 0.005, "tool {tool}: its lowest corner {low} m from the floor");
            assert!((span - long * k).abs() < 0.03 * k, "tool {tool}: {span} m long on the ground, its item size {long}");
        }
    }

    /// A lone flint axe: its lowest corner over the floor, its length on the ground, its item size's length.
    fn lying_axe(tool: bool, fit: f32) -> (f32, f32, f32) {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let (model, life) = parse_life("flint axe.toml", include_str!("../../../data/models/flint axe.toml"), &pal, &|_| true, &|_| true).unwrap();
        let paint = engine::models::painting(include_bytes!("../../../data/models/flint axe.png"), &pal).unwrap();
        let l = Loaded::new("flint axe".into(), model, life, Some(&paint));
        let long = (l.bounds[1] - l.bounds[0]).max_element() * l.model.item.unwrap();
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let mut at = 0;
        let parts: Vec<(u32, u32)> = l.quads.iter().map(|q| { at += q.len() as u32; (at - q.len() as u32, q.len() as u32) }).collect();
        let quads: Vec<[u32; 4]> = l.quads.concat();
        m.list = vec![(l, parts.clone())];
        let floor = crate::fx::At::floor_of(&w, w.air_over_ground(0, b.spawn));
        m.piles = vec![crate::piles::Lying { name: "flint axe".into(), item: true, tool, body: 0, p: floor.p.as_dvec3(), axes: floor.axes, turn: 0.7, fit, joined: None, shows: None }];
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        let eye = (b.centre + b.spawn * (b.height(b.spawn) + 2.0), DVec3::X, b.spawn);
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, eye, 0.0, None, &[], &mut fx, &mut audio);
        let (up, base) = (floor.axes[0], b.centre.as_vec3() + floor.p);
        let (mut low, mut pts) = (f32::MAX, vec![]);
        for pc in &m.pieces {
            let (q0, n) = *parts.iter().find(|p| p.0 == pc.q0 && p.1 > 0).unwrap();
            for q in &quads[q0 as usize..(q0 + n) as usize] {
                let dir = q[0] >> 18 & 7;
                let a = (dir / 2) as usize;
                let mut c = Vec3::new((q[0] & 63) as f32, (q[0] >> 6 & 63) as f32, (q[0] >> 12 & 63) as f32);
                c[a] += if dir & 1 == 0 { 1.0 } else { 0.0 };
                let (e1, e2) = ((a + 1) % 3, (a + 2) % 3);
                for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                    let mut p = c;
                    p[e1] += u * (q[1] & 63) as f32;
                    p[e2] += v * (q[1] >> 6 & 63) as f32;
                    let v4 = p.extend(1.0);
                    let r = Vec3::new(Vec4::from(pc.x[0]).dot(v4), Vec4::from(pc.x[1]).dot(v4), Vec4::from(pc.x[2]).dot(v4)) - base;
                    low = low.min(r.dot(up));
                    pts.push(r - up * r.dot(up));
                }
            }
        }
        let span = pts.iter().flat_map(|a| pts.iter().map(move |b| (*a - *b).length())).fold(0.0, f32::max);
        (low, span, long)
    }

    /// A placed machine's kept stand is what is worked out anew, through blocks placed, changed and dug beside it, an edit put back,
    /// more edits at once than are remembered, another set of models and another world, on a body that moves.
    #[test]
    fn a_kept_stand_is_the_one_worked_out_anew() {
        let id = |n: &str| BLOCKS.id(n);
        let kinds = [id("fuel tank"), id("chute"), id("windmill blade"), id("windmill hub"), id("wooden shaft"), id("crusher"), id("conveyor"), id("torch"), id("granite"), engine::blocks::AIR];
        let mut w = World::new(768, 256, 1);
        let from = w.air_over_ground(0, DVec3::Y);
        let by_name = |n: &str| Some(n.len());
        let (mut stands, mut seen) = (Default::default(), Default::default());
        let mut rng = 7u64;
        let mut roll = |n: usize| {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (rng >> 33) as usize % n
        };
        let (mut kept, mut joined) = (0, 0);
        for step in 0..400 {
            for _ in 0..if step % 100 == 50 { 1500 } else { 1 + roll(3) } {
                let b = Block { pos: from.pos + glam::IVec3::new(roll(4) as i32, roll(4) as i32, roll(3) as i32), ..from };
                if roll(8) == 0 { w.put_edit(b, None) } else { w.set_block(b, kinds[roll(kinds.len())]) }
            }
            // (a row of blades and its hub, now and then: what is done at one end is seen at the other)
            if step % 3 == 0 {
                let j = roll(9) as i32;
                let b = Block { pos: from.pos + glam::IVec3::new(6, j, 1), ..from };
                w.set_block(b, if j == 0 && roll(2) == 0 { id("windmill hub") } else if roll(6) == 0 { engine::blocks::AIR } else { id("windmill blade") });
            }
            if step % 70 == 30 {
                w.refresh_defs();
            }
            if step == 300 {
                let mut other = World::new(768, 256, 1);
                w.models.iter().skip(3).for_each(|(b, m)| other.set_block(*b, *m));
                w = other;
            }
            std::sync::Arc::get_mut(&mut std::sync::Arc::make_mut(&mut w.bodies)[0]).expect("one owner").centre += DVec3::new(100.0, -7.0, 3.0);
            forget_changed(&mut stands, &mut seen, (step / 150) as u64, &w);
            kept += stands.len();
            assert!(stands.keys().all(|b| w.models.contains_key(b)), "step {step}: one of a machine that is gone");
            for (b, id) in &w.models {
                let s = *stands.entry(*b).or_insert_with(|| Stand::of(&w, *b, *id, &by_name));
                let new = Stand::of(&w, *b, *id, &by_name);
                assert_eq!((s.model, s.lean, s.on), (new.model, new.lean, new.on), "step {step}, {b:?}");
                assert!(s.axes_in(&w, *b).iter().zip(cell_axes(&w, *b)).all(|(a, b)| a.distance(b) < 1e-9), "step {step}, {b:?}");
                joined += (s.on != 0) as usize;
            }
        }
        assert!(kept > 2000 && joined > 500, "{kept} kept, {joined} joined");
    }

    /// The Studio overlay draws in square metres about its eye, so the camera and shown model frame must be square too,
    /// or they drift apart from the look-at point (cube-sphere cells are skewed, not quite 1 m).
    #[test]
    fn the_view_frame_is_square_metres() {
        for planet in [768, 6144] {
            let w = World::new(planet, 256, 1);
            let b = &w.bodies[0];
            for d in [DVec3::Y, b.spawn, DVec3::new(0.3, 1.0, 0.7).normalize()] {
                let cell = w.air_over_ground(0, d);
                let [_, x, y, z] = view_axes(&w, cell);
                let [_, cx, cy, cz] = cell_axes(&w, cell);
                for (n, a) in [("x", x), ("y", y), ("z", z)] {
                    assert!((a.length() - 1.0).abs() < 1e-9, "{planet} {d}: axis {n} is {} m (cell: {} {} {})", a.length(), cx.length(), cy.length(), cz.length());
                }
                assert!(x.dot(y).abs() < 1e-9 && y.dot(z).abs() < 1e-9 && z.dot(x).abs() < 1e-9, "{planet} {d}: not at right angles");
                // the same way round as the cell's, up its up
                assert!(y.dot(cy.normalize()) > 1.0 - 1e-9 && x.cross(y).dot(z) * cx.cross(cy).dot(cz) > 0.0);
            }
        }
    }

    /// The Studio's view walks a creature about: the shown model stands `at` metres from its cell along the
    /// cell's x and z, turned by `yaw` about its floor centre, and is otherwise drawn as it was.
    #[test]
    fn the_view_draws_the_shown_model_where_and_turned_as_given() {
        let (at, yaw) = ([2.0, -1.0], 0.7f32);
        let ((was, _), (now, _)) = (boar_drawn(1.0, None, false, None), boar_drawn(1.0, None, false, Some((at, yaw))));
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let x = frame_of(view_axes(&w, w.block_at(b.spawn * (b.height(b.spawn) + 0.1))), &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], w.block_at(b.spawn * (b.height(b.spawn) + 0.1)));
        let mat = |p: &Piece| Mat4::from_cols_array_2d(&[p.x[0], p.x[1], p.x[2], [0.0, 0.0, 0.0, 1.0]]).transpose();
        let want = x * Mat4::from_translation(Vec3::new(at[0], 0.0, at[1]) + FLOOR) * Mat4::from_rotation_y(yaw) * Mat4::from_translation(-FLOOR) * x.inverse() * mat(&was[0]);
        let got = mat(&now[0]);
        assert!(got.abs_diff_eq(want, 1e-2), "got {got:?}
want {want:?}");
        assert!(!got.abs_diff_eq(mat(&was[0]), 0.5), "it moved");
    }

    /// The Studio's view draws the shown model at the scale it was given (the Fauna page: the row's `scale`).
    #[test]
    fn the_view_draws_the_shown_model_at_its_given_scale() {
        let ((one, _), (three, _)) = (boar_drawn(1.0, None, false, None), boar_drawn(1.0, Some(3.0), false, None));
        for r in 0..3 {
            assert!((axis_len(&three[0], r) / axis_len(&one[0], r) - 3.0).abs() < 1e-3, "axis {r}: {} then {}", axis_len(&one[0], r), axis_len(&three[0], r));
        }
    }

    #[test]
    fn a_creature_is_drawn_at_its_scale_and_steps_on_its_footfalls() {
        let ((one, steps), (two, _)) = (boar_walking(1.0), boar_walking(2.0));
        for r in 0..3 {
            let len = |p: &Piece| Vec3::new(p.x[0][r], p.x[1][r], p.x[2][r]).length();
            assert!((len(&two) / len(&one) - 2.0).abs() < 1e-3, "axis {r}: {} then {}", len(&one), len(&two));
        }
        // 2 s of a 0.58 s cycle, two footfalls a cycle
        let cycle = 2.0 * 0.35 / 1.2;
        assert_eq!(steps, (0..20).filter(|k| (0.25 + 0.5 * *k as f64) * cycle < 2.0).count() as u32, "the boar's footfalls, a quarter and three quarters into each cycle");
    }

    /// No machine that draws or makes 200 W or more works in silence: its `working` state has a sound, or its clip's strikes have.
    #[test]
    fn every_machine_at_work_is_heard() {
        // (no noise of their own: lamps, rods that glow, rails and aerials, what moves as a whole with its own sounds)
        let still = ["floodlight", "electric heater", "electric rail", "station rail", "rectenna", "radioisotope generator", "drone dock", "lift", "space elevator", "dev generator"];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models");
        let p = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let heard = |name: &str| {
            let model = BLOCKS.get(BLOCKS.id(name)).and_then(|d| d.model.clone()).unwrap_or(name.into());
            let Ok(text) = std::fs::read_to_string(dir.join(format!("{model}.toml"))) else { return false };
            let (_, life) = parse_life(&model, &text, &p, &|_| true, &|_| true).unwrap();
            life.states.iter().any(|s| s.name == "working" && s.sound.is_some()) || life.events.iter().any(|(_, e)| e.iter().any(|e| e.sound.is_some()))
        };
        let power: toml::Value = toml::from_str(include_str!("../../../data/power.toml")).unwrap();
        let works = |r: &&toml::Value| matches!(r["kind"].as_str(), Some("use" | "dynamo")) && r.get("watts").and_then(|w| w.as_float().or(w.as_integer().map(|i| i as f64))).is_some_and(|w| w >= 200.0);
        let names: Vec<_> = power["machine"].as_array().unwrap().iter().filter(works).map(|r| r["block"].as_str().unwrap()).collect();
        assert!(names.len() > 40, "{names:?}");
        let bad: Vec<_> = names.into_iter().filter(|n| heard(n) == still.contains(n)).collect();
        assert!(bad.is_empty(), "silent at work, or listed as such and heard: {bad:?}");
    }

    /// A hall of machines is louder than one, and is heard from where most of it stands.
    #[test]
    fn a_hall_of_machines_is_heard_as_one_from_its_side() {
        let hall = |at: &[(f64, f64)]| {
            let mut h = Hall::default();
            at.iter().for_each(|&(x, z)| h.add("a", DVec3::new(x, 0.0, z), 20.0));
            h.heard(&[]).pop().map(|(_, g, way)| (g, way))
        };
        let (one, way) = hall(&[(5.0, 0.0)]).unwrap();
        assert!((one - 0.5625).abs() < 1e-3 && way.distance(DVec3::X) < 1e-6, "{one} {way}");
        let (two, _) = hall(&[(5.0, 0.0), (5.0, 0.1)]).unwrap();
        assert!((two / one - 2f32.sqrt()).abs() < 0.01, "{two}");
        let (many, way) = hall(&vec![(5.0, 0.0); 50]).unwrap();
        assert!((many / one - 2.0).abs() < 1e-3 && way.distance(DVec3::X) < 1e-6, "{many} {way}");
        let (_, amid) = hall(&[(5.0, 0.0), (-5.0, 0.0)]).unwrap();
        assert!(amid.length() < 1e-6, "all round: {amid}");
        let (_, side) = hall(&[(3.0, 0.0), (-12.0, 0.0)]).unwrap();
        assert!(side.x > 0.9, "the near one leads: {side}");
        assert!(hall(&[(0.2, 0.0)]).unwrap().1.length() < 0.11, "at the ear it has no side");
        assert!(hall(&[(20.0, 0.0)]).is_none() && hall(&[]).is_none(), "out of reach");
    }

    /// Only the loudest kinds have a voice, and two about as loud do not take turns.
    #[test]
    fn the_loudest_machines_are_heard_and_none_flutters() {
        let of = |last: f64, was: &[String]| {
            let mut h = Hall::default();
            (0..LOOPS).for_each(|k| h.add(&format!("k{k}"), DVec3::X * (2.0 + k as f64 * 0.5), 20.0));
            h.add("new", DVec3::X * last, 20.0);
            h.heard(was).into_iter().map(|h| h.0).collect::<Vec<_>>()
        };
        let was = of(15.0, &[]);
        assert!(was.len() == LOOPS && !was.contains(&"new".into()));
        assert!(!of(5.4, &was).contains(&"new".into()), "a little nearer than the last one");
        assert!(of(2.0, &was).contains(&"new".into()) && of(2.0, &was).len() == LOOPS);
    }

    #[test]
    fn states_are_checked_against_the_effects_and_sounds_in_use() {
        let d = std::env::temp_dir().join(format!("technoape-models-known-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        std::fs::write(d.join("effects.toml"), "[[effect]]\nname='only here'\ncount=1\nlife=[1,1]\nsize=[0.1,0.1]\nlook='debris'\n").unwrap();
        std::fs::write(d.join("sounds.toml"), "[[sound]]\nname = 'only.here'\nbus = 'world'\nlayer = [{ wave = 'sine', freq = [440, 440], decay = 0.1 }]\n").unwrap();
        let (fx, sounds) = known(&d.join("effects.toml"), &d.join("sounds.toml"), &p);
        let _ = std::fs::remove_dir_all(&d);
        assert!(fx.rows_of("only here").is_some() && fx.rows_of("fire").is_none(), "the effects file in use");
        assert_eq!(sounds, ["only.here"], "the sounds file in use");
    }

    #[test]
    fn a_reload_or_a_refused_model_stops_the_old_states_effects() {
        // the file read again without the state's effects: they stop, their particles live out
        assert_eq!(alive_after(|m| (m.list, m.reloaded) = (vec![(furnace(false), Vec::new())], true)), 0);
        // every model refused (none left): nothing burns on unseen
        assert_eq!(alive_after(|m| m.list.clear()), 0);
        // and with nothing changed it burns on
        assert!(alive_after(|_| ()) > 0);
    }

    /// The ape loaded, each part's quads at its index times 1000 (so a piece names its part), and `hand` drawn:
    /// the pieces and the eye's look, up and right.
    fn ape_hand(hand: Option<Hand>) -> (Models, Loaded, [DVec3; 3]) {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let load = || {
            let (model, life) = parse_life("ape.toml", include_str!("../../../data/models/ape.toml"), &pal, &|_| true, &|_| true).unwrap();
            let paint = painting_of(&model, Some(include_bytes!("../../../data/models/ape.png").to_vec()), &pal).unwrap();
            Loaded::new(FIGURE.into(), model, life, paint.as_ref())
        };
        let l = load();
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let parts = l.quads.iter().enumerate().map(|(i, q)| (i as u32 * 1000, q.len() as u32)).collect();
        m.list = vec![(l, parts)];
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        let up = b.spawn;
        let fwd = up.any_orthonormal_vector();
        let eye = (b.centre + up * (b.height(up) + 2.0), fwd, up);
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, eye, 0.0, hand, &[], &mut fx, &mut audio);
        (m, load(), [fwd, up, fwd.cross(up)])
    }

    /// A piece's transform in the arm's own voxels: a box's piece (the painted ape, ADR 0116) is its part's pose
    /// times its box's frame, so that frame is taken off again. The first piece is the arm's first box.
    fn arm_voxels(m: &Models, k: usize) -> Mat4 {
        let p = &m.pieces[k];
        let l = &m.list[0].0;
        let part = l.model.parts.len();
        let b = (p.q0 / 1000) as usize - part;
        Mat4::from_cols(Vec4::from(p.x[0]), Vec4::from(p.x[1]), Vec4::from(p.x[2]), Vec4::W).transpose() * l.boxes[b].1.inverse()
    }

    /// The hand's end in the camera's frame, from the forearm as it is drawn: under the middle of its first box, at its lowest box's foot.
    fn hand_end(m: &Models) -> DVec3 {
        let l = &m.list.iter().find(|l| l.0.model.parts.iter().any(|p| p.name == FORE)).unwrap().0;
        let f = l.model.parts.iter().position(|p| p.name == FORE).unwrap();
        let first = l.model.parts.len() + l.boxes.iter().position(|b| b.0 == f).unwrap();
        let k = m.pieces.iter().position(|p| (p.q0 / 1000) as usize == first).unwrap();
        let b = &l.model.parts[f].boxes;
        let mid = |k: usize| (b[0].at[k] + b[0].size[k] as f32 * 0.5) / BOX_PX;
        let foot = b.iter().map(|b| b.at[1]).fold(f32::MAX, f32::min) / BOX_PX;
        arm_voxels(m, k).transform_point3(Vec3::new(mid(0), foot, mid(2))).as_dvec3()
    }

    /// ADR 0115: with nothing in hand only the ape's own right arm is drawn, low right, ahead of the eye. ADR 0116: the
    /// painted arm is its boxes (forearm, palm, fingers, thumb), all of them and nothing else.
    #[test]
    fn an_empty_hand_draws_the_figures_arm_only() {
        // ADR 0253: the arm is its upper arm and the forearm hung from it, the hand on the forearm
        let (m, l, [fwd, up, right]) = ape_hand(Some(Hand { item: None, swing: 0.0, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None }));
        let arm = |n: &str| l.model.parts.iter().position(|p| p.name == n).unwrap();
        let (upper, fore) = (arm("arm_r"), arm("fore_r"));
        let want: Vec<u32> = l.boxes.iter().enumerate().filter(|(_, b)| b.0 == upper || b.0 == fore).map(|(k, _)| (l.model.parts.len() + k) as u32 * 1000).collect();
        assert!(want.len() >= 3, "the arm is boxes: {want:?}");
        assert_eq!(m.pieces.iter().map(|p| p.q0).collect::<Vec<_>>(), want, "the right arm's boxes, once each");
        let h = hand_end(&m);
        assert!(h.dot(fwd) > 0.2 && h.dot(right) > 0.0 && h.dot(up) < 0.0, "ahead, right and low: {h}");
        // at the ape's own size: its 5 voxels, 0.625 m from hand to shoulder, every box on the one arm
        for k in 0..m.pieces.len() {
            let r = arm_voxels(&m, k);
            let len = (r.transform_point3(Vec3::new(0.5, 5.0, 1.0)).as_dvec3() - h).length();
            assert!((len - 0.625).abs() < 1e-3, "box {k}: the arm {len} m long");
        }
    }

    /// An item in hand with no model drawn (raw fish, a hide before its model) shows the bare arm and its swing,
    /// never nothing (bugs/2026-11-29_15-07-10, 15-08-29: the hand was gone and no click seemed to do anything).
    #[test]
    fn an_item_without_a_model_shows_the_arm() {
        let bare = ape_hand(Some(Hand { item: None, swing: 0.5, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None })).0;
        let fish = ape_hand(Some(Hand { item: Some("raw fish"), swing: 0.5, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None })).0;
        assert!(!bare.pieces.is_empty());
        assert_eq!(fish.pieces.iter().map(|p| (p.q0, p.x)).collect::<Vec<_>>(), bare.pieces.iter().map(|p| (p.q0, p.x)).collect::<Vec<_>>());
    }

    /// A block in hand with no model is the HUD's cube at lower right, no arm (bugs/2026-11-30_18-32-07).
    #[test]
    fn a_block_in_hand_draws_no_arm() {
        assert!(ape_hand(Some(Hand { item: Some("granite"), swing: 0.0, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None })).0.pieces.is_empty());
    }

    /// 2026-12-06: a block in hand is its own painted cube, six faces of 16 x 16 texels, half a metre a side, centred
    /// in its cell (0.375 m on screen, BLOCK_M at IN_HAND); it bobs with the steps and swings.
    #[test]
    fn a_block_in_hand_is_drawn_as_its_painted_cube() {
        // a top and a side that tell their texels apart
        let top = std::array::from_fn(|k| [10 + (k % 16) as u8, 20 + (k / 16) as u8, 30, 255]);
        let side = std::array::from_fn(|k| [200, 100, 50 + (k % 16) as u8, 255]);
        let l = held_cube("granite", &top, &side);
        assert_eq!(l.name, "held:granite");
        assert!(l.painted_item());
        assert_eq!(l.quads.len(), 2, "its one empty voxel part, then its painted box");
        assert_eq!(l.quads[1].iter().map(|q| (q[1] & 63) * (q[1] >> 6 & 63)).sum::<u32>(), 6 * 16 * 16, "six faces, every texel once (neighbours of one colour are one quad)");
        let dirs: std::collections::BTreeSet<u32> = l.quads[1].iter().map(|q| q[0] >> 18 & 7).collect();
        assert_eq!(dirs, (0..6).collect(), "all six faces");
        assert!((l.bounds[0] - Vec3::splat(0.25)).length() < 1e-6 && (l.bounds[1] - Vec3::splat(0.75)).length() < 1e-6, "half a metre, centred in its cell: {:?}", l.bounds);
        assert!(l.held().abs_diff_eq(Mat4::IDENTITY, 1e-6), "no shift: the cube is already about the cell's middle");
        assert_eq!(l.model.item, Some(BLOCK_M));
        // the top's texels on the top face, the side's on a side
        let rgba = |c: [u8; 4]| u32::from_le_bytes(c);
        let has = |dir: u32, c: [u8; 4]| l.quads[1].iter().any(|q| q[0] >> 18 & 7 == dir && q[2] == rgba(c));
        assert!(has(2, top[0]), "the top's first texel on +y");
        assert!(has(0, side[0]), "the side's first texel on +x");
        assert!(has(1, side[0]), "on -x too");
        // and what a block's name is
        assert!(block_in_hand("granite"), "a block with no model of its own");
        assert!(!block_in_hand("flint"), "a painted item, not a block");
        assert!(!block_in_hand("torch"), "a block drawn as its own model");
        // drawn in hand: one piece, a cube 0.375 m a side at the hand's point
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let n = l.quads[1].len() as u32;
        m.list = vec![(l, vec![(0, 0), (0, n)])];
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        let eye = (b.centre + b.spawn * (b.height(b.spawn) + 2.0), DVec3::X, b.spawn);
        let hand = |swing: f32, kind: engine::hand::Swing, gait: (f64, f64), sway: [f32; 2], bob: f32| Hand { item: Some("granite"), swing, kind, gait, t: 0.0, sway, bob, mouth: 0.0, off: None };
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, eye, 0.0, Some(hand(0.0, engine::hand::Swing::Dig, (0.0, 0.0), [0.0; 2], 1.0)), &[], &mut fx, &mut audio);
        assert_eq!(m.draws.iter().map(|d| d.count as usize).sum::<usize>(), 1, "one piece, in hand");
        let p = m.pieces[m.draws[0].first as usize];
        // (the piece maps box pixels: the 16-pixel box is 0.5 m of the model's cell, and IN_HAND 1.5 of that: 0.375)
        let axis = |r: usize| Vec3::new(p.x[0][r], p.x[1][r], p.x[2][r]);
        assert!((axis(0).length() * 16.0 - 0.375).abs() < 1e-5 && (axis(1).length() * 16.0 - 0.375).abs() < 1e-5, "a cube 0.375 m a side: {:?} {:?}", axis(0), axis(1));
        // (the painted cube's middle, 8 of its 16 box pixels, is at the hand's point)
        let at = |m: &Models| {
            let p = m.pieces[m.draws[0].first as usize];
            let v = Vec3::splat(8.0).extend(1.0);
            Vec3::new(Vec4::from(p.x[0]).dot(v), Vec4::from(p.x[1]).dot(v), Vec4::from(p.x[2]).dot(v))
        };
        let (fwd, up) = (eye.1, eye.2);
        let right = fwd.cross(up).normalize();
        let hold = (fwd * 0.8 + right * BLOCK_HOLD.0 - right.cross(fwd) * BLOCK_HOLD.1).as_vec3();
        assert!((at(&m) - hold).length() < 1e-5, "{} against {hold}", at(&m));
        // upright, its top tipped to the eye (yaw and pitch the wrong way round rolled it 15 degrees to the right)
        let top = Vec3::new(p.x[0][1], p.x[1][1], p.x[2][1]).normalize();
        assert!(top.dot(right.as_vec3()).abs() < 1e-4, "the cube leans sideways: {top}");
        assert!(top.dot(-fwd.as_vec3()) > 0.3, "its top shows: {top}");
        // the first person's view model: its depth is squeezed in front (ADR 0233)
        assert_eq!(p._p[1] & 1, 1, "drawn as the view model");
        // a step's bob moves it side by bob_side and up by bob_up at the step's high, and a place lifts it
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, eye, 0.0, Some(hand(0.0, engine::hand::Swing::Dig, (std::f64::consts::FRAC_PI_2, 1.0), [0.0; 2], 1.0)), &[], &mut fx, &mut audio);
        let walked = at(&m);
        let k = engine::hand::HAND.now();
        // (the eye's up levelled across the look, as `models::frame` does)
        let bob = (right * k.bob_side + right.cross(fwd) * k.bob_up).as_vec3();
        assert!((walked - (hold + bob)).length() < 1e-5, "the bob: {walked} against {hold} plus {bob}");
        // the bob's roll turns it about its middle: a corner moves, its distance to the middle does not
        let corner = |m: &Models| {
            let p = m.pieces[m.draws[0].first as usize];
            let v = Vec3::ZERO.extend(1.0);
            Vec3::new(Vec4::from(p.x[0]).dot(v), Vec4::from(p.x[1]).dot(v), Vec4::from(p.x[2]).dot(v))
        };
        let c1 = corner(&m) - walked;
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, eye, 0.0, Some(hand(0.0, engine::hand::Swing::Dig, (std::f64::consts::FRAC_PI_2, 1.0), [0.0; 2], 0.0)), &[], &mut fx, &mut audio);
        let c0 = corner(&m) - at(&m);
        assert!(c1.length() > 0.1 && (c1.length() - c0.length()).abs() < 1e-5 && (c1 - c0).length() > 1e-4, "the corner turns about the middle: {} then {}", c1, c0);
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, eye, 0.0, Some(hand(1.0, engine::hand::Swing::Place, (0.0, 0.0), [0.0; 2], 1.0)), &[], &mut fx, &mut audio);
        let swung = at(&m);
        assert!(swung.dot(up.as_vec3()) > hold.dot(up.as_vec3()) + 0.02, "a place lifts the block: {swung} against {hold}");
    }

    /// Larger pixels cover the very pixels the small ones do, a step in an outline and a hole too, in their mean colour, and are fewer.
    #[test]
    fn larger_pixels_cover_what_the_small_ones_do() {
        let texels = |qs: &[[u32; 4]]| {
            let mut out = std::collections::BTreeMap::new();
            for q in qs {
                let a = (q[0] >> 18 & 7) as usize / 2;
                for (i, j) in (0..q[1] >> 6 & 63).flat_map(|j| (0..q[1] & 63).map(move |i| (i, j))) {
                    let mut at = [q[0] & 63, q[0] >> 6 & 63, q[0] >> 12 & 63];
                    at[(a + 1) % 3] += i;
                    at[(a + 2) % 3] += j;
                    assert_eq!(out.insert((q[0] >> 18 & 7, at), q[2].to_le_bytes()), None, "a pixel drawn twice");
                }
            }
            out
        };
        let px = |u: u32, v: u32, c: u8| [u | v << 6 | 4 << 18, 1 | 1 << 6, u32::from_le_bytes([c, 0, 100, 255]), 0];
        // 5 x 4 with a hole, +z: the block with the hole keeps its three pixels
        let small: Vec<_> = (0..20).filter(|k| *k != 6).map(|k| px(k % 5, k / 5, 40 * (k % 2) as u8)).collect();
        let large = coarse(&small, 2);
        let (s, g) = (texels(&small), texels(&large));
        assert!(s.keys().eq(g.keys()) && large.len() < small.len() / 2 + 2, "{} of {}", large.len(), small.len());
        assert_eq!(g[&(4, [2, 2, 0])], [20, 0, 100, 255], "the mean of its four");
        let mut n = [0; 3];
        for name in ["steel boiler", "assembler", "chute", "steam turbine"] {
            for (k, q) in shipped(name).quads.iter().enumerate().filter(|(_, q)| !q.is_empty()) {
                n[0] += q.len();
                for (at, by) in [(1, 2), (2, 4)] {
                    let far = coarse(q, by);
                    assert!(far == coarse_plainly(q, by));
                    n[at] += far.len();
                    assert!(texels(q).keys().eq(texels(&far).keys()), "{name}, box {k} by {by}");
                }
            }
        }
        println!("quads: {n:?}");
        assert!(n[2] * 3 < n[0] * 2, "{n:?}");
    }

    /// `coarse` with a map of the blocks: slower, plainly right.
    fn coarse_plainly(quads: &[[u32; 4]], by: u32) -> Vec<[u32; 4]> {
        let mut blocks: std::collections::BTreeMap<[u32; 4], Vec<([u32; 2], [u8; 4])>> = Default::default();
        for q in quads {
            let at = [q[0] & 63, q[0] >> 6 & 63, q[0] >> 12 & 63];
            let dir = q[0] >> 18 & 7;
            let a = dir as usize / 2;
            for (i, j) in (0..q[1] >> 6 & 63).flat_map(|j| (0..q[1] & 63).map(move |i| (i, j))) {
                let (u, v) = (at[(a + 1) % 3] + i, at[(a + 2) % 3] + j);
                blocks.entry([dir, at[a], v / by, u / by]).or_default().push(([u, v], q[2].to_le_bytes()));
            }
        }
        let mut out = Vec::with_capacity(blocks.len());
        for ([dir, d, _, _], px) in blocks {
            let n = px.len() as u32;
            // (in steps of 4 of 255, which no eye tells apart, so calm blocks still merge)
            let mean = [0, 1, 2].map(|c| ((px.iter().map(|p| p.1[c] as u32).sum::<u32>() / n + 2) / 4 * 4).min(255) as u8);
            let lo = [0, 1].map(|k| px.iter().map(|p| p.0[k]).min().unwrap());
            let hi = [0, 1].map(|k| px.iter().map(|p| p.0[k]).max().unwrap() + 1);
            let quad = |[u, v]: [u32; 2], w: u32, h: u32| {
                let a = dir as usize / 2;
                let mut at = [0; 3];
                (at[a], at[(a + 1) % 3], at[(a + 2) % 3]) = (d as u8, u as u8, v as u8);
                (Quad { at, dir: dir as u8, w: w as u8, h: h as u8, colour: 0 }, mean)
            };
            if (hi[0] - lo[0]) * (hi[1] - lo[1]) == n {
                out.push(quad(lo, hi[0] - lo[0], hi[1] - lo[1]));
            } else {
                out.extend(px.iter().map(|p| quad(p.0, 1, 1)));
            }
        }
        engine::models::Bx::merged(out).iter().map(|(q, c)| pack(q, *c)).collect()
    }

    /// What making every placed machine light costs at the start, by threads, and that they change nothing.
    /// (against the slow way too, in every model)
    #[test]
    #[ignore]
    fn cost_of_making_the_machines_light() {
        let placed: std::collections::BTreeSet<String> = (1..=u16::MAX).filter_map(|id| BLOCKS.get(id)?.model.clone()).collect();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models");
        let all: Vec<Loaded> = placed.iter().filter(|n| dir.join(format!("{n}.toml")).exists()).map(|n| shipped(n)).filter(|l| !l.boxes.is_empty()).collect();
        let slow = std::time::Instant::now();
        let mut plain = all.clone();
        plain.iter_mut().for_each(|l| bury(&mut [l], false, 1));
        println!("{} models, hidden faces the slow way: {:?}", all.len(), slow.elapsed());
        // (which step and which models it goes to)
        let mut by: Vec<(std::time::Duration, std::time::Duration, &str, usize, usize)> = all
            .iter()
            .map(|l| {
                let (mut l2, n, at) = (l.clone(), l.model.parts.len(), std::time::Instant::now());
                bury(&mut [&mut l2], true, 1);
                let (hid, at) = (at.elapsed(), std::time::Instant::now());
                let far = [2, 4].map(|by| l2.quads[n..].iter().map(|q| coarse(q, by).len()).sum::<usize>());
                (hid, at.elapsed(), l.name.as_str(), l.boxes.len(), far[0])
            })
            .collect();
        println!("hidden {:?}, far {:?}", by.iter().map(|b| b.0).sum::<std::time::Duration>(), by.iter().map(|b| b.1).sum::<std::time::Duration>());
        by.sort_by_key(|b| std::cmp::Reverse(b.0 + b.1));
        by.iter().take(8).for_each(|b| println!("{b:?}"));
        for l in &mut plain {
            let n = l.model.parts.len();
            l.far = [2, 4].map(|by| l.quads.iter().enumerate().map(|(k, q)| if k < n { q.clone() } else { coarse_plainly(q, by) }).collect());
        }
        for threads in [1, 2, 4, 6] {
            let mut l = all.clone();
            let at = std::time::Instant::now();
            lighten(l.iter_mut().collect(), threads);
            println!("{threads} threads: {:?}", at.elapsed());
            plain.iter().zip(&l).for_each(|(a, b)| assert!(a.quads == b.quads && a.far == b.far, "{}", a.name));
        }
    }

    /// A machine's buried pixels go and no other: each one gone is inside a whole box of its part, checked on finer points of it,
    /// and a two-box part keeps all but where they meet.
    #[test]
    fn only_pixels_inside_another_box_are_buried() {
        let pixels = |l: &Loaded| {
            let n = l.model.parts.len();
            let mut out = std::collections::BTreeSet::new();
            for (k, q) in l.quads.iter().enumerate().skip(n).flat_map(|(k, qs)| qs.iter().map(move |q| (k - n, q))) {
                let a = (q[0] >> 18 & 7) as usize / 2;
                for (i, j) in (0..q[1] >> 6 & 63).flat_map(|j| (0..q[1] & 63).map(move |i| (i, j))) {
                    let mut at = [q[0] & 63, q[0] >> 6 & 63, q[0] >> 12 & 63];
                    at[(a + 1) % 3] += i;
                    at[(a + 2) % 3] += j;
                    out.insert((k, q[0] >> 18 & 7, at));
                }
            }
            out
        };
        for name in ["steel boiler", "assembler", "rocket works", "ball mill", "conveyor", "clear pipe"] {
            let old = shipped(name);
            let mut new = old.clone();
            bury(&mut [&mut new], true, 2);
            let mut slow = old.clone();
            bury(&mut [&mut slow], false, 1);
            assert!(new.quads == slow.quads, "{name}: the sifted boxes hide what all of them do");
            let (o, w) = (pixels(&old), pixels(&new));
            assert!(w.is_subset(&o), "{name}: no pixel is made");
            let size: Vec<Vec3> = (0..old.boxes.len()).map(|k| o.iter().filter(|p| p.0 == k).fold(Vec3::ZERO, |m, p| m.max(Vec3::from(p.2.map(|v| v as f32 + 1.0))))).collect();
            let mut gone = 0;
            for (k, dir, at) in o.difference(&w) {
                let a = *dir as usize / 2;
                gone += 1;
                let within = (0..old.boxes.len()).filter(|j| j != k && old.boxes[*j].0 == old.boxes[*k].0).any(|j| {
                    let m = old.boxes[j].1.inverse() * old.boxes[*k].1;
                    (0..25).all(|s| {
                        let mut p = Vec3::from(at.map(|v| v as f32));
                        p[a] += if dir % 2 == 0 { 1.0 } else { 0.0 };
                        p[(a + 1) % 3] += (s % 5) as f32 / 4.0;
                        p[(a + 2) % 3] += (s / 5) as f32 / 4.0;
                        let p = m.transform_point3(p);
                        p.cmpge(Vec3::splat(-0.03)).all() && p.cmple(size[j] + 0.03).all()
                    })
                });
                assert!(within, "{name}: box {k}'s pixel {at:?} facing {dir} shows");
            }
            println!("{name}: {gone} of {} pixels buried, {} quads of {}", o.len(), new.quads.iter().map(Vec::len).sum::<usize>(), old.quads.iter().map(Vec::len).sum::<usize>());
            assert!(gone > 0 || name == "clear pipe", "{name}");
        }
    }

    /// A part's painted boxes laid as one piece draw every corner where each box's own piece did, in its colour, and a machine takes a
    /// piece a part.
    #[test]
    fn a_parts_boxes_in_one_piece_are_where_they_were() {
        for name in ["portable boiler", "steam turbine", "steel boiler", "clear pipe", "steam drill", FIGURE] {
            let l = shipped(name);
            let (parts, words) = lay(&l, 1000);
            let n = l.model.parts.len();
            let corners = |q: &[u32; 4], f: Mat4| {
                let at = Vec3::new((q[0] & 63) as f32, (q[0] >> 6 & 63) as f32, (q[0] >> 12 & 63) as f32);
                let a = (q[0] >> 18 & 7) as usize / 2;
                let mut ext = Vec3::ONE;
                (ext[(a + 1) % 3], ext[(a + 2) % 3]) = ((q[1] & 63) as f32, (q[1] >> 6 & 63) as f32);
                [f.transform_point3(at), f.transform_point3(at + ext)]
            };
            let frame = |k: usize| if k < n { Mat4::IDENTITY } else { l.boxes[k - n].1 };
            let owner = |k: usize| if k < n { k } else { l.boxes[k - n].0 };
            let want: Vec<_> = (0..l.quads.len()).flat_map(|k| l.quads[k].iter().map(move |q| (k, q))).map(|(k, q)| (owner(k), q[2], corners(q, frame(k)))).collect();
            let mut got = Vec::new();
            for (k, &(q0, count)) in parts.iter().enumerate() {
                let piece = &words[q0 as usize - 1000..];
                for q in &piece[..count as usize] {
                    let row = |i: usize| Vec4::from(piece[q[3] as usize + i].map(f32::from_bits));
                    let own = if q[3] == 0 { Mat4::IDENTITY } else { Mat4::from_cols(row(0), row(1), row(2), Vec4::W).transpose() };
                    got.push((owner(k), q[2], corners(q, frame(k) * own)));
                }
            }
            assert_eq!(got.len(), want.len(), "{name}");
            for (g, w) in got.iter().zip(&want) {
                assert!((g.0, g.1) == (w.0, w.1) && g.2.iter().zip(&w.2).all(|(a, b)| a.distance(*b) < 1e-3), "{name}: {g:?} against {w:?}");
            }
            let pieces = parts.iter().filter(|p| p.1 > 0).count();
            println!("{name}: {pieces} pieces of {} boxes", l.boxes.len());
            if name == "steam drill" {
                assert_eq!(pieces, l.quads.iter().filter(|q| !q.is_empty()).count(), "a tool's boxes wear apart");
            } else if name == "portable boiler" {
                assert!(pieces <= n, "a piece a part");
            }
        }
    }

    /// The held cubes' places in the shared quads: always after the models that stay, never over them or each other,
    /// through another block held, a dressed look arriving, the paintings reloading and the models reloading.
    #[test]
    fn the_held_cubes_keep_off_the_other_models_quads() {
        let px = [[100u8, 100, 100, 255]; 256];
        let cube = |n: &str| Some(held_cube(n, &px, &px));
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        // what is drawn, in order, its parts end to end from 0
        let names = |m: &Models| {
            let mut at = 0;
            for (l, parts) in &m.list {
                for (q, p) in l.quads.iter().zip(parts) {
                    assert_eq!(*p, (at, q.len() as u32), "{}", l.name);
                    at += p.1;
                }
            }
            assert_eq!(m.used, at as usize, "what is used is what is listed");
            m.list.iter().map(|l| l.0.name.trim_start_matches(HELD).to_string()).collect::<Vec<_>>()
        };
        assert!(m.put(cube("file").unwrap()));
        m.based();
        m.want_held(["granite", "basalt"]);
        assert!(m.build_held(1, cube));
        assert_eq!(names(&m), ["file", "granite", "basalt"]);
        assert!(!m.build_held(1, cube), "the same hand builds nothing");
        assert!(m.build_held(2, cube), "new paintings build them again");
        assert_eq!(names(&m), ["file", "granite", "basalt"]);
        m.want_held(["basalt", "basalt"]);
        assert!(m.build_held(2, |n| panic!("{n} is made already")));
        assert_eq!(names(&m), ["file", "basalt"], "one cube for both hands");
        // a dressed look arrives (`take`): it goes where the cubes were, and they after it
        m.drop_held();
        assert!(m.put(cube("look").unwrap()));
        m.based();
        assert!(m.build_held(2, cube));
        assert_eq!(names(&m), ["file", "look", "basalt"]);
        // the models reload: the cube is built again after the new set
        (m.list, m.used) = (Vec::new(), 0);
        assert!(m.put(cube("new").unwrap()));
        m.based();
        assert!(m.build_held(2, cube));
        assert_eq!(names(&m), ["new", "basalt"]);
        m.want_held([]);
        assert!(m.build_held(2, cube));
        assert_eq!(names(&m), ["new"], "an empty hand leaves none");
        // no room: refused, and nothing of it counted
        m.used = MAX_MQUADS - 1;
        assert!(!m.put(cube("big").unwrap()));
        assert_eq!((m.list.len(), m.used), (1, MAX_MQUADS - 1));
    }

    /// The held cube's build cost (2026-12-06, `docs/perf-debt.md`): one block in hand, built when the slot changes.
    #[test]
    #[ignore]
    fn a_held_cubes_build_cost() {
        let top = [[120u8, 110, 100, 255]; 256];
        let side = [[90u8, 80, 70, 255]; 256];
        let n = 50;
        let t = std::time::Instant::now();
        let mut q = 0;
        for _ in 0..n {
            q = held_cube("granite", &top, &side).quads.iter().map(Vec::len).sum();
        }
        eprintln!("held cube: {q} quads, {:?} a build", t.elapsed() / n);
    }

    /// ADR 0115: nothing shown in hand (a hidden HUD, the death screen) draws no arm.
    #[test]
    fn no_hand_draws_no_arm() {
        assert!(ape_hand(None).0.pieces.is_empty());
    }

    /// ADR 0115: the swing strikes the hand in toward the aim at its peak, never out of the view (the first
    /// pose turned it down and the arm left the screen for a third of the swing), and puts it back at its end.
    #[test]
    fn the_swing_strikes_toward_the_aim_and_back() {
        let at = |s: f32| hand_end(&ape_hand(Some(Hand { item: None, swing: s, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None })).0);
        let (_, _, [fwd, up, _]) = ape_hand(None);
        let off = |p: DVec3| p.angle_between(fwd);
        let (rest, peak) = (at(0.0), at(1.0));
        assert!(off(peak) < off(rest) - 0.1, "nearer the aim at the peak: {rest} then {peak}");
        // the view's half height is 35 degrees: the hand stays inside it all the way
        for k in 0..=10 {
            let p = at(k as f32 / 10.0);
            assert!(p.dot(up) / p.dot(fwd) > -32f64.to_radians().tan(), "in view at {k}/10: {p}");
        }
        assert!((at(HAND.curve(HAND.seconds)) - rest).length() < 1e-6, "back at the end");
    }

    /// ADR 0115: a swing is 0 at rest and at its end and peaks once; a new event (its age 0 again) restarts it.
    #[test]
    fn a_swing_peaks_once_and_ends_at_rest() {
        let (swing, s_s) = (|a| HAND.curve(a), HAND.seconds);
        assert_eq!((swing(-1.0), swing(0.0), swing(s_s), swing(9.0)), (0.0, 0.0, 0.0, 0.0));
        let s: Vec<f32> = (0..=100).map(|k| swing(s_s * k as f64 / 100.0)).collect();
        let top = s.iter().cloned().fold(0.0, f32::max);
        assert!(top > 0.99, "it reaches its peak: {top}");
        let turns = s.windows(3).filter(|w| (w[1] - w[0]) * (w[2] - w[1]) < 0.0).count();
        assert_eq!(turns, 1, "up once, then down");
        // the hand is half way through when the next dig comes: its age is 0 again, the swing starts over
        assert!(swing(s_s * 0.5) > 0.0 && swing(0.0) == 0.0);
    }

    /// ADR 0117: a torch on a floor stands as its model; one held from a wall has its foot at that wall and its
    /// top out from it, from the blocks alone (`fall::held_from`, which the server's rule reads too).
    #[test]
    fn a_wall_torch_leans_out_from_its_wall() {
        assert_eq!(hang(Some((0, 0, -1))), Mat4::IDENTITY);
        assert_eq!(hang(None), Mat4::IDENTITY);
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let m = hang(Some((di, dj, 0)));
            let wall = Vec3::new(dj as f32, 0.0, di as f32);
            let (foot, top) = (m.transform_point3(Vec3::new(0.5, 0.0, 0.5)), m.transform_point3(Vec3::new(0.5, 0.65, 0.5)));
            // its foot against the wall's face (the stick is 6 cm), and it reads as upright, a sconce's small lean out
            // (bug 2026-11-25_20-03-31: at 30 degrees it looked crooked)
            assert!((foot - Vec3::new(0.5, 0.0, 0.5)).dot(wall) > 0.42, "{wall}: its foot by the wall: {foot}");
            assert!((top - foot).dot(wall) < -0.1 && (top - foot).y > 0.5, "{wall}: its top out from it: {top}");
            assert!((top - foot).angle_between(Vec3::Y).to_degrees() < 20.0, "{wall}: near upright: {top} {foot}");
            assert!((top - foot).dot(Vec3::new(wall.z, 0.0, wall.x)).abs() < 1e-4, "{wall}: no lean along the wall");
            assert!((0..3).all(|a| (-0.01..1.01).contains(&foot[a]) && (-0.01..1.01).contains(&top[a])), "{wall}: inside its cell: {foot} {top}");
        }
        // the client's drawing reads the placed cell's own world: a wall to -i
        let mut w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let cell = w.air_over_ground(0, b.spawn);
        let up = Block { pos: cell.pos + glam::IVec3::new(0, 0, 3), ..cell };
        for (di, dj, dl) in [(0, 0, -1), (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0)] {
            w.set_block(Block { pos: up.pos + glam::IVec3::new(di, dj, dl), ..up }, engine::blocks::AIR);
        }
        w.set_block(Block { pos: up.pos - glam::IVec3::X, ..up }, BLOCKS.id("stone"));
        w.set_block(up, BLOCKS.id("torch"));
        assert_eq!(lean(&w, up), hang(Some((-1, 0, 0))));
    }

    /// ADR 0117: a torch is one light: placed, its block's light (effects on or off); held, the hand's lamp only.
    #[test]
    fn a_torch_is_one_light_placed_or_held() {
        let mut w = World::new(768, 256, 1);
        let cell = w.air_over_ground(0, w.bodies[0].spawn);
        w.set_block(cell, BLOCKS.id("torch"));
        let c = w.block_centre(cell);
        let cams = vec![(c, DMat3::IDENTITY); w.bodies.len()];
        let eye = (c + DVec3::X * 2.0, -DVec3::X, (c - w.bodies[0].centre).normalize());
        for on in [true, false] {
            let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
            let l = shipped("torch");
            let parts = l.quads.iter().map(|q| (0, q.len() as u32)).collect();
            m.list = vec![(l, parts)];
            let (mut fx, mut audio) = (crate::fx::Fx::new(on, 4096, 1.0, 1), crate::audio::Audio::new());
            for k in 0..5 {
                m.frame(&w, &cams, 0, eye, k as f64 * 0.1, None, &[], &mut fx, &mut audio);
                fx.step(&w, 0.1);
            }
            assert!(!on || fx.live() > 0, "its flame plays");
            let n = w.lights.keys().filter(|b| **b == cell).count() + fx.lamps().len() + m.lamps().len();
            assert_eq!(n, 1, "placed, effects {on}: one lamp (block {:?}, fx {:?}, states {:?})", w.lights.get(&cell), fx.lamps(), m.lamps());
            m.frame(&w, &cams, 0, eye, 1.0, Some(Hand { item: Some("torch"), swing: 0.0, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: None }), &[], &mut fx, &mut audio);
            fx.step(&w, 0.1);
            let held = crate::gpu::held_lamp(&w, BLOCKS.get(BLOCKS.id("torch")), 0, eye.0, eye.1, eye.2);
            assert_eq!(held.iter().count() + m.lamps().len(), 1, "held: the hand's lamp alone");
        }
    }

    /// bugs/2026-12-09_19-19-24-crash: the eye in the inertial frame (between bodies, `frame_at` gives
    /// `INERTIAL`) still draws the hand, the offhand and the bare arm; it indexed the bodies' cameras by it.
    #[test]
    fn the_hand_draws_with_the_eye_between_bodies() {
        let w = World::new(768, 256, 1);
        let cams = vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()];
        let eye = (engine::world::INERTIAL_AT, DVec3::X, DVec3::Z);
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        m.list = ["torch", FIGURE].iter().map(|n| { let l = shipped(n); let p = l.quads.iter().map(|q| (0, q.len() as u32)).collect(); (l, p) }).collect();
        m.look = FIGURE.to_string();
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        for item in [Some("torch"), None] {
            let h = Hand { item, swing: 0.0, kind: engine::hand::Swing::Dig, gait: (0.0, 0.0), t: 0.0, sway: [0.0, 0.0], bob: 1.0, mouth: 0.0, off: Some("torch") };
            m.frame(&w, &cams, engine::world::INERTIAL, eye, 1.0, Some(h), &[], &mut fx, &mut audio);
            assert!(!m.pieces.is_empty(), "{item:?}: the hand is drawn");
        }
    }

    /// A placed shaft or wheel is drawn along the axle it joins on (`shaft::axis`): the shaft longest along it,
    /// the wheel thinnest, at both of its turns, in the cell's axes (x the grid's j, z its i).
    #[test]
    fn an_axle_is_drawn_along_the_way_it_joins() {
        for (name, longest) in [("wooden shaft", true), ("water wheel", false)] {
            let l = shipped(name);
            for row in [name.to_string(), format!("{name} 1")] {
                let id = BLOCKS.id(&row);
                let turn = turned(BLOCKS.get(id).unwrap().turn);
                let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
                for &(o, eu, ev, _, _, _) in crate::guide::model_quads(&l) {
                    for p in [o, o + eu, o + ev, o + eu + ev].map(|p| turn.transform_point3(p)) {
                        (lo, hi) = (lo.min(p), hi.max(p));
                    }
                }
                let (j, i) = (hi.x - lo.x, hi.z - lo.z);
                let along_i = if longest { i > j } else { i < j };
                let a = engine::shaft::axis(id).unwrap();
                assert_eq!(along_i, a.x != 0, "{row}: drawn {j} m along j, {i} m along i; it joins along {a}");
            }
        }
    }

    /// The crusher and boiler turn true (bugs/2026-12-06_15-06-51): their shaft lies on the cell's middle line end to
    /// end, as the wooden shaft's does, turning once in its time; nothing leaves its cell (a chute stands on it, ADR
    /// 0374).
    #[test]
    fn a_machines_shaft_turns_true_and_with_the_line() {
        use engine::models::{Bx, PIXEL};
        let line = shipped("wooden shaft");
        for name in ["crusher", "sawmill", "trip hammer", "wire drawer", "bellows", "portable boiler"] {
            let l = shipped(name);
            let m = &l.model;
            let p = m.parts.iter().position(|p| p.name == "shaft").unwrap();
            let corners = |m: &Model, p: usize, b: &Bx, t: f32| -> Vec<Vec3> {
                let x = m.pose(Some("turn"), t)[p] * b.frame();
                (0..8).map(|k| x.transform_point3(Vec3::new((k & 1) as f32 * b.size[0] as f32, (k >> 1 & 1) as f32 * b.size[1] as f32, (k >> 2) as f32 * b.size[2] as f32)) / PIXEL).collect()
            };
            let axle = |m: &Model| m.parts.iter().position(|p| p.name == "shaft").map(|p| (p, m.parts[p].boxes.iter().position(|b| b.size == [32, 7, 3]).expect("the shaft from end to end"))).unwrap();
            let ((p0, b0), (_, b1)) = (axle(&line.model), axle(m));
            for k in 0..=80 {
                let t = k as f32 / 20.0;
                let (a, b) = (corners(&line.model, p0, &line.model.parts[p0].boxes[b0], t), corners(m, p, &m.parts[p].boxes[b1], t));
                assert!(a.iter().zip(&b).all(|(a, b)| a.distance(*b) < 0.02), "{name} at {t} s: {b:?} against the line's {a:?}");
                for (i, q) in m.parts.iter().enumerate().filter(|_| ["crusher", "sawmill"].contains(&name)) {
                    for c in q.boxes.iter().flat_map(|b| corners(m, i, b, t)) {
                        assert!(c.min_element() > -0.01 && c.max_element() < 32.01, "at {t} s '{}' leaves the cell: {c}", q.name);
                    }
                }
            }
        }
    }

    /// The gearbox's two axles turn as the shafts joined to them do, in step, and nothing leaves its cell.
    #[test]
    fn a_gearboxs_axles_turn_with_their_shafts() {
        use engine::models::PIXEL;
        let (line, g) = (shipped("wooden shaft"), shipped("gearbox"));
        let part = |l: &Loaded, n: &str| l.model.parts.iter().position(|p| p.name == n).unwrap();
        let mid = Vec3::splat(0.5);
        for (row, axle) in [("wooden shaft", "axle z"), ("wooden shaft 1", "axle x")] {
            let turn = turned(BLOCKS.get(BLOCKS.id(row)).unwrap().turn);
            // how far each has turned since the start, as the turn it makes of any direction
            let spun = |l: &Loaded, p: usize, t: f32| l.model.pose(Some("turn"), t)[p] * l.model.pose(Some("turn"), 0.0)[p].inverse();
            for k in 0..=40 {
                let t = k as f32 / 10.0;
                let (a, b) = (turn * spun(&line, part(&line, "shaft"), t) * turn.inverse(), spun(&g, part(&g, axle), t));
                for v in [Vec3::X, Vec3::Y, Vec3::Z] {
                    assert!(a.transform_vector3(v).distance(b.transform_vector3(v)) < 1e-3, "{row} at {t} s");
                }
                assert!(b.transform_point3(mid).distance(mid) < 1e-3, "{axle} turns about the cell's middle");
            }
        }
        for k in 0..=40 {
            let pose = g.model.pose(Some("turn"), k as f32 / 10.0);
            for (i, p) in g.model.parts.iter().enumerate() {
                for (b, c) in p.boxes.iter().flat_map(|b| (0..8).map(move |c| (b, c))) {
                    let s = Vec3::new((c & 1) as f32 * b.size[0] as f32, (c >> 1 & 1) as f32 * b.size[1] as f32, (c >> 2) as f32 * b.size[2] as f32);
                    let v = (pose[i] * b.frame()).transform_point3(s) / PIXEL;
                    // (an axle's end goes round inside its neighbour's collar)
                    assert!(v.min_element() > -0.01 && v.max_element() < 32.01, "'{}' leaves the cell: {v}", p.name);
                }
            }
        }
    }

    /// A placed shaft's coupling shows on the end that is joined, and only there (bugs/2026-12-06_15-04-53: "the
    /// shaft refaces it the wrong direction"): a shaft in line along the grid's i has its +z side, along j its +x.
    #[test]
    fn a_placed_shafts_coupling_shows_where_it_joins() {
        let (shaft, across) = (BLOCKS.id("wooden shaft"), BLOCKS.id("wooden shaft 1"));
        let mut w = World::new(256, 32, 1);
        let b = Block { body: 0, face: 4, pos: glam::IVec3::new(10, 10, 20) };
        let next = Block { pos: b.pos + glam::IVec3::X, ..b };
        w.set_block(b, shaft);
        // alone: no coupling on any side
        assert_eq!(linked_sides(&w, b, shaft), 0, "a lone shaft's ends are plain");
        // joined along i: the +z side (bit 2) and only it
        w.set_block(next, shaft);
        assert_eq!(linked_sides(&w, b, shaft), 1 << 2, "the coupling on the side the next shaft is on");
        assert_eq!(linked_sides(&w, next, shaft), 1 << 3, "and on the side it faces");
        // a shaft across the way it joins is not joined: no coupling
        w.set_block(next, across);
        assert_eq!(linked_sides(&w, b, shaft), 0, "a shaft across the line is no join");
        // the wheel joins along its axle the same way, and a crusher on the side a shaft meets it
        let wheel = BLOCKS.id("water wheel");
        w.set_block(b, wheel);
        w.set_block(next, shaft);
        assert_eq!(linked_sides(&w, b, wheel) & 1 << 2, 1 << 2, "the wheel's coupling on its axle's end");
        let crusher = BLOCKS.id("crusher");
        w.set_block(b, crusher);
        w.set_block(next, engine::blocks::AIR);
        let side = Block { pos: b.pos + glam::IVec3::Y, ..b };
        w.set_block(side, across);
        // (turned in line with it, so that is its own +z side: its shaft's end)
        assert_eq!(linked_sides(&w, b, crusher), 1 << 2, "the crusher's coupling on its shaft's end, where the shaft is");
        w.set_block(next, shaft);
        assert_eq!(linked_sides(&w, b, crusher), 1 << 2 | 1 << 0, "driven both ways: in line with the one, the other at its side");
    }

    /// A carpet is one rug (the developer, 2026-12-09): rugs side by side join as a fence's rails do (ADR 0419), so a
    /// border shows only on the outer edges: a 3 x 3 rug's middle cell has none, an edge cell's only on its open side.
    #[test]
    fn a_three_by_three_rugs_middle_has_no_border() {
        let rug = BLOCKS.id("rug");
        let l = shipped("rug");
        let mut w = World::new(256, 32, 1);
        let b = Block { body: 0, face: 4, pos: glam::IVec3::new(10, 10, 20) };
        let at = |i: i32, j: i32| Block { pos: b.pos + glam::IVec3::new(i, j, 0), ..b };
        for (i, j) in (-1..=1).flat_map(|i| (-1..=1).map(move |j| (i, j))) {
            w.set_block(at(i, j), rug);
        }
        // the borders a cell shows: its parts drawn only while a side is open
        let borders = |w: &World, c: Block| -> Vec<String> {
            let joined = linked_sides(w, c, rug);
            (0..l.model.parts.len()).filter(|&k| link_of(&l.model, k) & OPEN != 0 && shows(link_of(&l.model, k), joined)).map(|k| l.model.parts[k].name.clone()).collect()
        };
        assert!(l.model.parts.iter().filter(|p| p.name.starts_with("open")).count() >= 4, "a border a side");
        assert_eq!(borders(&w, at(0, 0)), Vec::<String>::new(), "the middle: no border");
        // (the cell's x is the grid's j: the cell at j - 1 is open on its -x side only)
        assert_eq!(borders(&w, at(0, -1)), ["open-x"]);
        assert_eq!(borders(&w, at(-1, -1)).len(), 2, "a corner: two sides");
        // a lone rug: every border
        w.set_block(at(5, 5), rug);
        assert_eq!(borders(&w, at(5, 5)).len(), 4);
    }

    /// A lone chute shows its funnel and its spout; stacked, the funnel is on the top one only, the spout on the bottom one
    /// only, and a pipe runs up between; a chest or a machine over or under it changes nothing.
    #[test]
    fn stacked_chutes_are_one_pipe() {
        let chute = BLOCKS.id("chute");
        let l = shipped("chute");
        let mut w = World::new(256, 32, 1);
        let b = Block { body: 0, face: 4, pos: glam::IVec3::new(10, 10, 20) };
        let at = |k: i32| Block { pos: b.pos + glam::IVec3::Z * k, ..b };
        let seen = |w: &World, b: Block| -> Vec<&str> {
            let joined = linked_sides(w, b, chute);
            ["open+y", "link+y", "open-y"].into_iter().filter(|n| shows(link_of(&l.model, l.model.parts.iter().position(|p| p.name == *n).unwrap()), joined)).collect()
        };
        w.set_block(at(0), chute);
        w.set_block(at(1), BLOCKS.id("chest"));
        w.set_block(at(-1), BLOCKS.id("crusher"));
        assert_eq!(seen(&w, at(0)), ["open+y", "open-y"]);
        w.set_block(at(1), chute);
        w.set_block(at(2), chute);
        assert_eq!(seen(&w, at(0)), ["link+y", "open-y"]);
        assert_eq!(seen(&w, at(1)), ["link+y"]);
        assert_eq!(seen(&w, at(2)), ["open+y"]);
        // an item is joined to nothing: the whole chute
        assert!(shows(OPEN | 1 << 4, 0) && !shows(1 << 4, 0) && shows(0, 0));
    }

    /// The shaft's and the wheel's couplings lie on the sides that face along the axle they join on, at both turns,
    /// the crusher has one on each of its four sides and the gearbox on all six; nothing else of them waits for a side.
    #[test]
    fn the_connected_parts_face_the_way_they_join() {
        for (name, rows) in [("wooden shaft", 2), ("water wheel", 2), ("crusher", 1), ("sawmill", 1), ("trip hammer", 1), ("wire drawer", 1), ("bellows", 1), ("gearbox", 1), ("flywheel", 2), ("clutch", 2), ("step gear", 4), ("upright shaft", 1)] {
            let l = shipped(name);
            let sides = l.links.iter().fold(0, |a, b| a | b);
            let axle = engine::shaft::axis(BLOCKS.id(name)).is_some();
            assert_eq!(sides.count_ones(), if axle { 2 } else if name == "gearbox" { 6 } else { 4 }, "{name}: {sides:b}");
            assert!(l.links.iter().filter(|&&b| b == 0).count() > 0, "{name}: its frame drawn always");
            for row in (0..rows).map(|r| if r == 0 { name.to_string() } else { format!("{name} {r}") }) {
                let id = BLOCKS.id(&row);
                let turn = BLOCKS.get(id).unwrap().turn;
                for k in (0..LINKS.len()).filter(|k| sides & 1 << k != 0) {
                    let d = side_step(turn, k);
                    match engine::shaft::axis(id) {
                        Some(a) => assert!(d == a || d == -a, "{row}: {} steps {d}, its axle runs {a}", LINKS[k].0),
                        None => assert_eq!(d.abs().element_sum(), 1, "{row}"),
                    }
                    if name == "step gear" && LINKS[k].0 == "link+z" {
                        assert_eq!(Some(d), engine::shaft::axis(id), "{row}: its arrow points to its fast end");
                    }
                }
            }
        }
    }

    /// No clip carries a part out of the ball its model is left out of the view by.
    #[test]
    fn every_clip_stays_in_its_models_reach() {
        for (l, _) in &all_shipped().list {
            let (mid, r) = l.reach();
            for c in l.model.clips.iter().map(|c| Some(c.name.as_str())).chain([None]) {
                for t in 0..40 {
                    for (at, u, v, ..) in crate::guide::posed_quads(l, c, t as f32 * 0.13, true) {
                        let far = [at, at + u, at + v, at + u + v].map(|p| p.distance(mid)).into_iter().fold(0.0, f32::max);
                        assert!(far <= r, "{} in {c:?}: {far} m of {r}", l.name);
                    }
                }
            }
        }
    }

    /// Every model in `data/models`, laid out as the graphics card has them.
    pub(crate) fn all_shipped() -> Models {
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models");
        let mut names: Vec<String> = std::fs::read_dir(dir).unwrap().filter_map(|f| f.unwrap().file_name().to_str()?.strip_suffix(".toml").map(String::from)).collect();
        names.sort();
        m.list = names.iter().map(|n| shipped(n)).map(|l| (lay(&l, 0).0, l)).map(|(parts, l)| (l, parts)).collect();
        m
    }

    /// A model of `data/models` loaded as `load` loads it: its painting, its boxes, its pictures.
    pub(crate) fn shipped(name: &str) -> Loaded {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models");
        let text = std::fs::read_to_string(dir.join(format!("{name}.toml"))).unwrap();
        let (model, life) = parse_life(&format!("{name}.toml"), &text, &pal, &|_| true, &|_| true).unwrap();
        let png = painting_of(&model, std::fs::read(dir.join(format!("{name}.png"))).ok(), &pal).unwrap();
        let mut l = Loaded::new(name.into(), model, life, png.as_ref());
        l.pictures = pictures(&l, png.as_ref());
        // (as `load_keeping` keeps a look's)
        if name.starts_with(crate::looks::LOOKS) {
            l.paint = png.map(std::sync::Arc::new);
        }
        l
    }

    /// No face of a dressed look's clothes lies in one plane with another over each other at rest, or they fight over which is seen and
    /// the armour's painting flickers as the camera moves.
    #[test]
    fn a_dressed_looks_pieces_share_no_face() {
        let it = |n: &str| engine::items::ITEMS.named(n).unwrap();
        // (every species, every set: the trims are sized from each look's own parts, 2026-12-17)
        let looks = ["ape chimp brown", "ape gorilla black", "ape orangutan ginger", "ape mandrill blue"];
        let sets = ["copper", "iron", "steel", "fibre", "leather", "space suit", "storm suit", "hard suit", "mirror suit", "belt suit"];
        for (look, set) in looks.iter().flat_map(|l| sets.iter().map(move |s| (*l, *s))) {
            let parts = match set {
                "fibre" => ["cap", "shirt", "pants", "boots"],
                "leather" => ["cap", "chestpiece", "pants", "boots"],
                _ => ["helmet", "chestplate", "leggings", "boots"],
            };
            let suit = suit_look(set).is_some();
            let wear = parts.map(|n| it(&if suit { set.to_string() } else { format!("{set} {n}") }));
            let base = shipped(look);
            for back in ["steam jetpack", "hide pack", ""] {
                let l = dress(&base, [wear[0], wear[1], wear[2], wear[3], if back.is_empty() { 0 } else { it(back) }]).unwrap();
                let poses = l.model.pose(None, 0.0);
                let painted = l.model.parts.iter().zip(&base.model.parts).flat_map(|(p, o)| p.boxes.iter().enumerate().map(move |(k, b)| ((p.name.clone(), k >= if suit && p.name == "head" { 1 } else { o.boxes.len() }), b)));
                let boxes: Vec<((String, bool), Vec3, Vec3)> = (painted.zip(&l.boxes))
                    .filter(|((_, b), _)| b.turn == [0.0; 3])
                    .map(|((name, b), (part, f))| {
                        let x = poses[*part] * *f;
                        let (a, z) = (x.transform_point3(Vec3::ZERO), x.transform_point3(Vec3::from(b.size.map(|v| v as f32))));
                        (name, a.min(z), a.max(z))
                    })
                    .collect();
                let px = (poses[l.boxes[0].0] * l.boxes[0].1).x_axis.length();
                let mut bad = Vec::new();
                for (i, a) in boxes.iter().enumerate() {
                    for b in boxes[i + 1..].iter().filter(|b| a.0 .1 || b.0 .1) {
                        for ax in 0..3 {
                            let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
                            let over = (a.2[u].min(b.2[u]) - a.1[u].max(b.1[u])).min(a.2[v].min(b.2[v]) - a.1[v].max(b.1[v]));
                            if over > 0.05 * px && ((a.1[ax] - b.1[ax]).abs() < 0.01 * px || (a.2[ax] - b.2[ax]).abs() < 0.01 * px) {
                                bad.push(format!("{} and {}, axis {ax}", a.0 .0, b.0 .0));
                            }
                        }
                    }
                }
                assert!(bad.is_empty(), "{look} {set}, {back}: {} faces shared: {bad:?}", bad.len());
            }
        }
    }

    /// ADR 0300: a look dressed has boxes over the parts each piece covers, a pixel out from the look's own, painted
    /// in its cloth; nothing worn is no dressing; the cap stays over the head's top, clear of the face.
    #[test]
    fn a_look_is_dressed_over_the_parts_its_clothes_cover() {
        let it = |n: &str| engine::items::ITEMS.named(n).unwrap();
        let base = shipped("ape chimp brown");
        assert!(dress(&base, [0; 5]).is_none());
        let boxes = |l: &Loaded, part: &str| l.model.parts.iter().find(|p| p.name == part).map_or(0, |p| p.boxes.len());
        let all = dress(&base, [it("fibre cap"), it("leather chestpiece"), it("fibre pants"), it("leather boots"), 0]).unwrap();
        assert_eq!(all.name, dressed_name(&base.name, [it("fibre cap"), it("leather chestpiece"), it("fibre pants"), it("leather boots"), 0]));
        // a suit of one piece goes by the name it was asked for by, or it is never drawn
        let suit = [0, it("lunar armour"), 0, 0, 0];
        assert_eq!(dress(&base, suit).unwrap().name, dressed_name(&base.name, suit));
        // (a shell over each box, and the trims besides: belts, collars, soles, 2026-12-17)
        for (part, more) in [("body", 1), ("arm_l", 1), ("fore_l", 0), ("leg_r", 1), ("shin_r", 2)] {
            let (got, shells) = (boxes(&all, part), boxes(&base, part) * (1 + more));
            assert!(got >= shells && (more > 0 || got == shells), "{part}: {got} {shells}");
        }
        assert!(boxes(&all, "head") > boxes(&base, "head") && boxes(&all, "head") < 2 * boxes(&base, "head"), "the cap leaves the muzzle and ears");
        assert!(all.quads.iter().map(Vec::len).sum::<usize>() > base.quads.iter().map(Vec::len).sum::<usize>());
        // the cap: over the head's top, wider than it, its foot above the head's middle
        let head = |l: &Loaded| l.model.parts.iter().find(|p| p.name == "head").unwrap().boxes.clone();
        let n = head(&base).len();
        let (h, cap) = (head(&base)[0].clone(), head(&dress(&base, [it("fibre cap"), 0, 0, 0, 0]).unwrap())[n].clone());
        assert!(cap.at[1] > h.at[1] + h.size[1] as f32 / 2.0 && cap.at[1] + cap.size[1] as f32 > h.at[1] + h.size[1] as f32 && cap.size[0] == h.size[0] + 2);
        // and the boots only on the shins' lower part
        let only_boots = dress(&base, [0, 0, 0, it("fibre boots"), 0]).unwrap();
        assert!(boxes(&only_boots, "shin_l") >= boxes(&base, "shin_l") * 2 && boxes(&only_boots, "head") == boxes(&base, "head"));
        // a jetpack hangs behind the back, clear of the body in front (ADR 0402)
        let jet = dress(&base, [0, 0, 0, 0, it("steam jetpack")]).unwrap();
        let back = |l: &Loaded| l.model.parts.iter().find(|p| p.name == "body").unwrap().boxes.iter().map(|b| b.at[2]).fold(f32::MAX, f32::min);
        assert!(back(&jet) < back(&base) - 4.0 && boxes(&jet, "head") == boxes(&base, "head"));
        // its picture for the inventory is made too
        assert!(all.pictures[1].is_some());
    }

    /// A jetpack's streams come out of its two bells, whoever wears it.
    #[test]
    fn a_jetpack_blows_out_of_its_bells() {
        let id = engine::items::ITEMS.named("steam jetpack").unwrap();
        for look in ["ape chimp brown", "ape gorilla black", "ape orangutan ginger", "ape mandrill blue"] {
            let l = dress(&shipped(look), [0, 0, 0, 0, id]).unwrap();
            // (as `Models::draw` stands a figure: on its feet, over its middle, a player high; +z ahead)
            let [lo, hi] = l.bounds;
            let k = engine::phys::HEIGHT as f32 / (hi.y - lo.y);
            let body = l.model.parts.iter().position(|p| p.name == "body").unwrap();
            let rest = l.model.pose(None, 0.0)[body];
            let bells: Vec<Vec3> = l.model.parts[body].boxes.iter().filter(|b| b.size == [5, 3, 5])
                .map(|b| ((rest * b.frame()).transform_point3(Vec3::new(2.5, 0.0, 2.5)) - Vec3::new((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5)) * k).collect();
            assert_eq!(bells.len(), 2, "{look}");
            for at in crate::frame::nozzles(DVec3::ZERO, DVec3::Z, DVec3::Y) {
                let off = bells.iter().map(|b| b.distance(at.as_vec3())).fold(f32::MAX, f32::min);
                assert!(off < 0.12, "{look}: a stream from {at}, its bells at {bells:?}");
            }
        }
    }

    /// Every pressure suit has its own look on an ape, over all of it: a closed helmet that hides the ears, gloves, legs and boots; clothes
    /// under it are not seen, armour over it is.
    #[test]
    fn a_suit_covers_its_ape_whole() {
        let id = |n: &str| engine::items::ITEMS.named(n).unwrap();
        let items = engine::items::ITEMS.now();
        let suits: Vec<&str> = items.defs.iter().filter(|d| d.suit.is_some_and(|s| s.drive.is_none())).map(|d| d.name.as_str()).collect();
        assert!(suits.len() >= 5, "{suits:?}");
        for look in ["ape chimp brown", "ape gorilla black", "ape orangutan ginger", "ape mandrill blue"] {
            let base = shipped(look);
            for suit in &suits {
                assert!(suit_look(suit).is_some(), "{suit} is worn as a straw shirt: give it a row in SUITS");
                let on = dress(&base, [0, id(suit), 0, 0, 0]).unwrap();
                let part = |l: &Loaded, n: &str| l.model.parts.iter().find(|p| p.name == n).unwrap().boxes.clone();
                for n in ["body", "arm_l", "arm_r", "fore_l", "fore_r", "leg_l", "leg_r", "shin_l", "shin_r"] {
                    assert!(part(&on, n).len() > part(&base, n).len(), "{suit} leaves {look}'s {n} bare");
                }
                let head = part(&on, "head");
                let skull = &head[0];
                // (its shell, its crown and the ring at its neck)
                let lo = |i: usize| head[1..4].iter().map(|b| b.at[i]).fold(f32::MAX, f32::min);
                let hi = |i: usize| head[1..4].iter().map(|b| b.at[i] + b.size[i] as f32).fold(f32::MIN, f32::max);
                assert!((0..3).all(|i| lo(i) < skull.at[i] && hi(i) > skull.at[i] + skull.size[i] as f32), "{look} in {suit}");
                // the tanks give way to what hangs on the back; a chestplate over it leaves the rest of the suit on
                let packed = dress(&base, [0, id(suit), 0, 0, id("steam jetpack")]).unwrap();
                assert!(part(&on, "body").iter().filter(|b| b.size == [6, 12, 6]).count() == 2 && !part(&packed, "body").iter().any(|b| b.size == [6, 12, 6]), "{suit}'s tanks");
                let plated = dress(&base, [id(suit), id("steel chestplate"), id(suit), id(suit), 0]).unwrap();
                assert_eq!(part(&plated, "head").len(), head.len(), "{suit} under a chestplate");
                assert!(part(&plated, "fore_l").len() > part(&dress(&base, [0, id("steel chestplate"), 0, 0, 0]).unwrap(), "fore_l").len(), "{suit}'s gloves");
                assert!(head.iter().skip(1).all(|b| b.turn == [0.0; 3]), "an ear stands out through {suit}");
                assert_eq!(part(&dress(&base, [id("fibre cap"), id(suit), 0, 0, 0]).unwrap(), "head").len(), head.len(), "a cap under a helmet");
                assert_ne!(part(&dress(&base, [id("steel helmet"), id(suit), 0, 0, 0]).unwrap(), "head").len(), head.len(), "a steel helmet is worn as it is");
            }
        }
    }

    /// A hat covers a head alike on both sides, not one cheek pad of the two.
    #[test]
    fn a_hat_covers_both_sides_of_a_head() {
        for look in ["ape chimp brown", "ape gorilla black", "ape orangutan ginger", "ape mandrill blue"] {
            let base = shipped(look);
            let boxes = |l: &Loaded| l.model.parts.iter().find(|p| p.name == "head").unwrap().boxes.clone();
            let n = boxes(&base).len();
            for hat in ["fibre cap", "steel helmet"] {
                let id = engine::items::ITEMS.named(hat).unwrap();
                let on = boxes(&dress(&base, [id, 0, 0, 0, 0]).unwrap());
                let turned: Vec<f32> = on[n..].iter().filter(|b| b.turn[1] != 0.0 || b.turn[2] != 0.0).map(|b| b.turn[1] + b.turn[2]).collect();
                assert!(turned.iter().sum::<f32>().abs() < 1e-3, "{look}, {hat}: covers turned boxes of one side, {turned:?}");
            }
        }
    }

    /// ADR 0116: a painted box on a part the walk moves (the deer's front leg) is drawn by that part's pose at
    /// each time, not by its rest: what stays fixed between two times is only the cell's frame.
    #[test]
    fn a_painted_box_follows_its_part_through_a_walk() {
        let mut list = vec![shipped("deer")];
        let text = include_str!("../../../data/creatures.toml").replace("\r\n", "\n");
        let row = &text[text.find("[[creature]]\nname = \"deer\"").unwrap()..];
        let row = &row[..row[1..].find("[[creature]]").map_or(row.len(), |i| i + 1)];
        creature_walk(&mut list, "deer", row);
        let l = list.remove(0);
        let (n, leg) = (l.model.parts.len(), l.model.parts.iter().position(|p| p.name == "leg_fl").unwrap());
        let b = l.boxes.iter().position(|x| x.0 == leg).unwrap();
        let frame = l.boxes[b].1;
        let w = World::new(768, 256, 1);
        let body = &w.bodies[0];
        let cell = w.block_at(body.spawn * (body.height(body.spawn) + 0.1));
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let parts = l.quads.iter().enumerate().map(|(i, q)| (i as u32 * 1000, q.len() as u32)).collect();
        m.list = vec![(l, parts)];
        m.show(Some(("deer".into(), Some("walk".into()))), cell);
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        let eye = (body.centre + body.spawn * (body.height(body.spawn) + 2.0), DVec3::X, body.spawn);
        let cams = vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()];
        let mut at = |t: f64| {
            m.frame(&w, &cams, 0, eye, t, None, &[], &mut fx, &mut audio);
            let p = m.pieces.iter().find(|p| p.q0 == (n + b) as u32 * 1000).expect("the leg's box drawn");
            let got = Mat4::from_cols(Vec4::from(p.x[0]), Vec4::from(p.x[1]), Vec4::from(p.x[2]), Vec4::W).transpose();
            let pose = m.list[0].0.model.pose(Some("walk"), t as f32)[leg];
            (got, got * frame.inverse() * pose.inverse())
        };
        let ((a, cell_a), (c, cell_c)) = (at(0.1), at(0.35));
        assert!(!a.abs_diff_eq(c, 1e-3), "the leg's box moved between the two times");
        assert!(cell_a.abs_diff_eq(cell_c, 1e-3), "and moved as its leg did:\n{cell_a}\n{cell_c}");
    }

    /// ADR 0116: the inventory's large ape is drawn from its painting (the painted ape's voxels are empty).
    #[test]
    fn the_inventorys_figure_is_its_painting() {
        let l = shipped(FIGURE);
        let fig = l.pictures[1].as_ref().expect("the figure's picture");
        let filled: usize = fig.runs.iter().map(|r| r.2 as usize).sum();
        assert!(filled > (FIGURE_PX as usize).pow(2) / 8, "it fills its square: {filled} px");
        assert!(l.pictures[0].is_some(), "and a slot's");
    }

    /// ADR 0212: a figure's head looks up with its player and its right arm rises forward on a swing; the rest of
    /// it stays as its clip has it.
    #[test]
    fn a_figures_head_pitches_and_its_arm_swings() {
        let l = shipped(FIGURE);
        let part = |n: &str| l.model.parts.iter().position(|p| p.name == n).unwrap();
        let (head, arm, body) = (part(HEAD), part(ARM), part("body"));
        let rest = l.model.pose(None, 0.0);
        let mut p = rest.clone();
        tweak(&l.model, &mut p, &Act { pitch: 0.6, swing: 1.0, ..Act::default() });
        // the middle of the face (the head's +z side) rises and the neck stays put
        let size = |i: usize| Vec3::new(l.model.parts[i].size[0] as f32, l.model.parts[i].size[1] as f32, l.model.parts[i].size[2] as f32);
        let face = size(head) * Vec3::new(0.5, 0.5, 1.0);
        let neck = Vec3::from(l.model.parts[head].pivot);
        assert!(p[head].transform_point3(face).y > rest[head].transform_point3(face).y + 0.02, "the face rises");
        assert!(p[head].transform_point3(neck).distance(rest[head].transform_point3(neck)) < 1e-4, "about the neck");
        // the hand (the arm's foot) goes forward and up, the shoulder stays
        let hand = size(arm) * Vec3::new(0.5, 0.0, 0.5);
        let (was, now) = (rest[arm].transform_point3(hand), p[arm].transform_point3(hand));
        assert!(now.z > was.z + 0.2 && now.y > was.y + 0.1, "the hand from {was} to {now}");
        assert_eq!(p[body], rest[body]);
        // level and at rest nothing changes
        let mut q = rest.clone();
        tweak(&l.model, &mut q, &Act::default());
        assert!(q.iter().zip(&rest).all(|(a, b)| a.abs_diff_eq(*b, 1e-5)));
    }

    /// bugs/2026-11-30_18-28-02: a crouching figure leans forward over its hips, its head lower and ahead, its legs
    /// as they were.
    #[test]
    fn a_crouching_figure_leans_over_its_hips() {
        let l = shipped(FIGURE);
        let part = |n: &str| l.model.parts.iter().position(|p| p.name == n).unwrap();
        let rest = l.model.pose(None, 0.0);
        let mut p = rest.clone();
        tweak(&l.model, &mut p, &Act { crouch: CROUCH_LEAN, ..Act::default() });
        let top = |q: &[Mat4]| q[part(HEAD)].transform_point3(Vec3::new(2.0, 4.0, 1.0));
        let (was, now) = (top(&rest), top(&p));
        assert!(now.y < was.y - 0.05 && now.z > was.z + 0.1, "the head from {was} to {now}");
        for leg in ["leg_l", "leg_r"] {
            assert!(p[part(leg)].abs_diff_eq(rest[part(leg)], 1e-5), "{leg} kept");
        }
        // the arms go with the body
        let shoulder = |q: &[Mat4]| q[part(ARM)].transform_point3(Vec3::from(l.model.parts[part(ARM)].pivot));
        assert!(shoulder(&p).z > shoulder(&rest).z + 0.05, "the arm leans with it");
        let (fore, arm) = (part("fore_r"), part(ARM));
        assert!((p[fore] * rest[fore].inverse()).abs_diff_eq(p[arm] * rest[arm].inverse(), 1e-4), "the forearm with the arm");
    }

    /// The inventory's figure shows a dressed look, what is in its fist (a tool, a block's cube) and the pack on its back, the figure as
    /// large whatever it holds.
    #[test]
    fn the_portrait_shows_the_dressed_figure_and_what_it_carries() {
        let bare = shipped("ape chimp brown");
        let chest = engine::items::ITEMS.named("leather chestpiece").unwrap();
        let worn = dress(&bare, [0, chest, 0, 0, 0]).unwrap();
        let mut tool = shipped("hide");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        tool.paint = painting_of(&tool.model, std::fs::read(dir.join("models/hide.png")).ok(), &pal).unwrap().map(std::sync::Arc::new);
        let cube = held_cube("stone", &[[120u8, 110, 100, 255]; 256], &[[90u8, 80, 70, 255]; 256]);
        let area = |s: &crate::sprite::Sprite| s.runs.iter().map(|r| r.2 as u32).sum::<u32>();
        let tall = |s: &crate::sprite::Sprite| s.runs.iter().map(|r| r.1).max().unwrap();
        for l in [&bare, &worn] {
            let l = l.unquad();
            let alone = portrait(&l, [None, None], None).unwrap();
            for it in [&tool, &cube] {
                let holds = portrait(&l, [Some(&it.unquad()), None], None).unwrap();
                assert!(area(&holds) > area(&alone) + 50, "{} with {}: {} to {}", l.name, it.name, area(&holds), area(&alone));
                assert_eq!(tall(&holds), tall(&alone), "it stands where it stood");
            }
        }
    }

    /// Every kind of ape waves over its shoulder, points where it looks and sits down on the ground with its feet on it, eased from how
    /// it stands; the arm that carries something stays as it is.
    #[test]
    fn an_ape_waves_points_eats_and_sits() {
        use engine::net::gesture::{EAT, POINT, WAVE};
        for look in ["ape chimp brown", "ape gorilla black", "ape orangutan ginger", "ape mandrill blue"] {
            let l = shipped(look);
            let part = |n: &str| l.model.parts.iter().position(|p| p.name == n).unwrap();
            let rest = l.model.pose(None, 0.0);
            let at = |a: Act| {
                let mut p = rest.clone();
                tweak(&l.model, &mut p, &a);
                p
            };
            let pivot = |p: &[Mat4], n: &str| p[part(n)].transform_point3(Vec3::from(l.model.parts[part(n)].pivot));
            let end = |p: &[Mat4], n: &str| {
                let m = &l.model.parts[part(n)];
                p[part(n)].transform_point3(Vec3::new(m.pivot[0], m.boxes.iter().map(|b| b.at[1]).fold(f32::MAX, f32::min) / BOX_PX, m.pivot[2]))
            };
            let arm = |arm: u8, arm_k: f32| Pose { arm, arm_k, ..Pose::default() };
            let wave = at(Act { pose: arm(WAVE, 1.0), ..Act::default() });
            assert!(end(&wave, "fore_r").y > pivot(&rest, "arm_r").y + 0.3, "{look}: the hand over the shoulder");
            assert!(wave[part("fore_l")].abs_diff_eq(rest[part("fore_l")], 1e-4) && wave[part("shin_l")].abs_diff_eq(rest[part("shin_l")], 1e-4), "{look}: nothing else moves");
            // with a tool in the right hand the left one waves
            let tool = Act { hold: [true, false], ..Act::default() };
            let (still, wave) = (at(tool), at(Act { pose: arm(WAVE, 1.0), ..tool }));
            assert!(end(&wave, "fore_l").y > pivot(&rest, "arm_l").y + 0.3 && wave[part("fore_r")].abs_diff_eq(still[part("fore_r")], 1e-4), "{look}");
            // pointing up and to its right
            let point = at(Act { pose: arm(POINT, 1.0), pitch: 0.5, look: -0.6, ..Act::default() });
            let way = (end(&point, "fore_r") - pivot(&point, "arm_r")).normalize();
            let want = Vec3::new(-0.6f32.sin() * 0.5f32.cos(), 0.5f32.sin(), 0.6f32.cos() * 0.5f32.cos());
            assert!(way.dot(want) > 0.99, "{look}: points {way}, looks {want}");
            // eating, food in hand: the hand at the mouth
            let head = part(HEAD);
            let eats = at(Act { pose: arm(EAT, 1.0), hold: [true, false], ..Act::default() });
            let far = end(&eats, "fore_r").distance(eats[head].transform_point3(mouth(&l.model, head)));
            assert!(far < 0.35, "{look}: the hand {far} m from the mouth");
            let sat = |sits, sit_k| at(Act { pose: Pose { sits: Some(sits), sit_k, ..Pose::default() }, ..Act::default() });
            let (ground, chair) = (sat(Sits::Ground, 1.0), sat(Sits::Chair, 1.0));
            let (hip, floor) = (pivot(&rest, "leg_l").y, end(&rest, "shin_l").y);
            for foot in ["shin_l", "shin_r"] {
                assert!((end(&ground, foot).y - floor).abs() < 0.03, "{look}: {} m off the ground", end(&ground, foot).y - floor);
                assert!(end(&ground, foot).z > end(&rest, foot).z + 0.15, "{look}: its legs before it");
                assert!(end(&chair, foot).y < floor - 0.1, "{look}: they hang from a chair");
            }
            assert!(pivot(&ground, "leg_l").y - floor < 0.1 && pivot(&ground, "arm_r").y < pivot(&rest, "arm_r").y - 0.1, "{look}: down");
            let half = pivot(&sat(Sits::Ground, 0.5), "leg_l").y;
            assert!(half < hip - 0.02 && half > pivot(&ground, "leg_l").y + 0.02, "{look}: half way down");
        }
    }

    /// A gesture eases in and out, and the next one waits till the last is out.
    #[test]
    fn a_gesture_eases_into_the_next() {
        let mut p = Pose::default();
        let mut t = 0.0;
        let mut go = |p: &mut Pose, arm: u8, sits, s: f64| {
            for _ in 0..(s * 100.0) as usize {
                t += 0.01;
                p.step(arm, sits, t);
            }
        };
        go(&mut p, 1, Some(Sits::Ground), POSE_S / 2.0);
        assert!((0.3..0.7).contains(&p.arm_k) && (0.3..0.7).contains(&p.sit_k), "{p:?}");
        go(&mut p, 1, Some(Sits::Ground), 1.0);
        assert_eq!((p.arm_k, p.sit_k), (1.0, 1.0));
        go(&mut p, 2, None, POSE_S / 2.0);
        assert!(p.arm == 1 && p.arm_k < 1.0 && p.sits == Some(Sits::Ground), "the wave still sinks: {p:?}");
        go(&mut p, 2, None, 1.0);
        assert_eq!((p.arm, p.arm_k, p.sit_k), (2, 1.0, 0.0));
    }

    /// ADR 0116: every model of `data/models` together stays under `MAX_MQUADS` with 30 % to spare.
    #[test]
    fn every_shipped_model_fits_the_quads_with_room_to_spare() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models");
        let mut total = 0;
        for f in std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")) {
            let l = shipped(&f.file_stem().unwrap().to_string_lossy());
            // (a boiler's wall is drawn by the boiler, ADR 0402)
            assert!(l.quads.iter().any(|q| !q.is_empty()) || l.name == "boiler wall", "{}: nothing to draw", l.name);
            total += lay(&l, 0).1.len();
        }
        assert!(total * 10 <= MAX_MQUADS * 7, "{total} quads of {MAX_MQUADS}");
    }
}

#[cfg(test)]
mod hand_tests {
    use super::*;

    /// ADR 0253: an item is held at the forearm's end where the figure has a forearm (it bends at the elbow), else
    /// at the arm's.
    #[test]
    fn the_hand_is_the_forearms_end() {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let (ape, _) = parse_life("ape.toml", include_str!("../../../data/models/ape.toml"), &pal, &|_| true, &|_| true).unwrap();
        assert_eq!(hand_part(&ape).map(|i| ape.parts[i].name.as_str()), Some("fore_r"));
        let mut old = ape.clone();
        old.parts.retain(|p| p.name != "fore_r");
        assert_eq!(hand_part(&old).map(|i| old.parts[i].name.as_str()), Some("arm_r"));
    }
}

#[cfg(test)]
mod figure_tests {
    use super::tests::shipped;
    use super::*;

    fn rows() -> String {
        include_str!("../../../data/creatures.toml").replace("\r\n", "\n")
    }

    /// Figures as the game draws them, their models and what they hold and wear from the files; each piece with its model.
    pub(super) fn drawn_figures(names: &[&str], figures: Vec<Figure>) -> Models {
        let w = World::new(768, 256, 1);
        let mut m = Models::new(&crate::Args([("models".to_string(), "no/such/folder".to_string())].into_iter().collect()));
        let mut list: Vec<Loaded> = names.iter().map(|n| if let Some(b) = n.strip_prefix(HELD) { held_block(b).unwrap_or_else(|| held_cube(b, &[[120, 90, 60, 255]; 256], &[[120, 90, 60, 255]; 256])) } else { shipped(n) }).collect();
        animal_clips(&mut list, &rows());
        for f in &figures {
            if let Some((look, wear)) = f.look.split_once(DRESSED) {
                let wear: Vec<u16> = wear.split(',').map(|w| w.parse().unwrap()).collect();
                let base = list.iter().find(|l| l.name == look).unwrap().clone();
                list.push(dress(&base, wear.try_into().unwrap()).unwrap());
            }
        }
        m.list = list.into_iter().enumerate().map(|(k, l)| { let p = l.quads.iter().enumerate().map(|(i, q)| ((k * 1_000_000 + i * 1000) as u32, q.len() as u32)).collect(); (l, p) }).collect();
        m.figures = figures;
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, (w.bodies[0].centre + DVec3::Y * 1e4, DVec3::X, DVec3::Y), 0.0, None, &[], &mut fx, &mut audio);
        m
    }

    /// One standing at x, its feet at 0, looking along +z.
    pub(super) fn one(look: &str, x: f64, wear: [u16; 5], item: Option<&str>) -> Figure {
        let pack = pack_seen(wear);
        Figure { id: 1, look: dressed_name(look, wear), body: 0, at: DVec3::X * x, fwd: DVec3::Z, up: DVec3::Y, clip: crate::looks::IDLE, t: 0.0, pass: 0, pitch: 0.0, swing: 0.0, lean: 0.0, item: item.map(str::to_string), off: None, pack, hurt: 0, since: f32::MAX, crouch: 0.0, look_side: 0.0, arm: 0, rides: None, sits: None }
    }

    /// The least and most corner of model `k`'s pieces drawn, m.
    pub(super) fn span(m: &Models, k: usize) -> [Vec3; 2] {
        let l = &m.list[k].0;
        let mut b = [Vec3::MAX, Vec3::MIN];
        for p in m.pieces.iter().filter(|p| p.q0 as usize / 1_000_000 == k) {
            let x = Mat4::from_cols(glam::Vec4::from(p.x[0]), glam::Vec4::from(p.x[1]), glam::Vec4::from(p.x[2]), glam::Vec4::W).transpose();
            let i = p.q0 as usize % 1_000_000 / 1000 - l.model.parts.len();
            let (part, _) = l.boxes[i];
            let first = l.boxes[..i].iter().filter(|q| q.0 == part).count();
            let s = Vec3::from(l.model.parts[part].boxes[first].size.map(|v| v as f32));
            for c in 0..8 {
                let v = x.transform_point3(s * Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32));
                b = [b[0].min(v), b[1].max(v)];
            }
        }
        b
    }

    const LOOKS: [&str; 5] = [FIGURE, "ape chimp brown", "ape gorilla black", "ape orangutan ginger", "ape mandrill blue"];

    /// F9, 2026-12-23: "I cannot see the pack on my back". A worn pack hangs behind every look's back, over whatever it wears, off
    /// the ground and under the top of its head.
    #[test]
    fn a_worn_pack_is_seen_on_every_back() {
        let it = |n: &str| engine::items::ITEMS.named(n).unwrap();
        let sets = [[0; 4], ["steel helmet", "steel chestplate", "steel leggings", "steel boots"].map(it)];
        for (look, pack, set) in LOOKS.iter().flat_map(|l| ["basket", "hide pack", "frame pack"].into_iter().flat_map(move |p| sets.into_iter().map(move |s| (*l, p, s)))) {
            // (the plain ape keeps no painting to be dressed on)
            let wear = if look == FIGURE { None } else { Some([set[0], set[1], set[2], set[3], it(pack)]) };
            let f = Figure { pack: Some(pack.into()), ..one(look, 0.0, wear.unwrap_or([0; 5]), None) };
            let bare = span(&drawn_figures(&[look, pack], vec![one(look, 0.0, [0; 5], None)]), 0);
            let [lo, hi] = span(&drawn_figures(&[look, pack], vec![f]), 1);
            let at = format!("{look}, {pack}, {}: {lo} to {hi}, the ape {} to {}", if set[0] == 0 { "bare" } else { "in steel" }, bare[0], bare[1]);
            assert!(hi.z < 0.0 && hi.z > -0.45, "against the back: {at}");
            assert!(lo.y > 0.25 && hi.y < bare[1].y + 0.05, "over the legs, under the head's top: {at}");
            assert!(hi.x - lo.x > 0.25 && (hi.x + lo.x).abs() < 0.25, "in the middle: {at}");
        }
    }

    /// F9, 2026-12-23: "now u cannot see anything they are holding". What is held stands out ahead of the body in both hands, off the
    /// ground; a tool's head ahead of its handle; and a strike brings it ahead and down.
    #[test]
    fn a_held_thing_is_held_out_ahead() {
        for (look, item) in LOOKS.iter().flat_map(|l| ["flint pick", "copper axe", "torch", "copper ingot", "water bucket", "held:granite"].map(|i| (*l, i))) {
            let named = item.trim_start_matches(HELD);
            let m = |f: Figure| span(&drawn_figures(&[look, item], vec![f]), 1);
            let right = m(one(look, 0.0, [0; 5], Some(named)));
            let left = m(Figure { off: Some(named.into()), ..one(look, 0.0, [0; 5], None) });
            for (side, [lo, hi], s) in [("right", right, -1.0), ("left", left, 1.0)] {
                let mid = (lo + hi) * 0.5;
                assert!(mid.z > 0.1 && mid.x * s > 0.2, "{look}: the {item} in its {side} hand at {mid}");
                assert!(lo.y > 0.03, "{look}: the {item} at {lo} drags on the ground");
            }
            if item.contains(' ') && !item.ends_with("ingot") && !item.ends_with("bucket") {
                let [lo, hi] = m(Figure { swing: 1.0, ..one(look, 0.0, [0; 5], Some(named)) });
                assert!((lo.z + hi.z) * 0.5 > (right[0].z + right[1].z) * 0.5 + 0.1, "{look}: the {item} strikes ahead, {lo} to {hi}");
            }
        }
    }

    /// "the arm placement on the models look weird" (the developer, 2026-12-23): a carrying arm hangs along the body and bends
    /// ahead, never out to the side, and the tool in it is still seen past the shoulder from behind.
    #[test]
    fn a_carrying_arm_stays_close_and_its_tool_is_seen() {
        for look in LOOKS {
            let l = shipped(look);
            let mut pose = l.model.pose(None, 0.0);
            carry(&l.model, &mut pose, &Act { hold: [true; 2], ..Act::default() });
            for (arm, fore) in [(ARM, FORE), ("arm_l", "fore_l")] {
                let down = |n: &str| -pose[l.model.parts.iter().position(|p| p.name == n).unwrap()].y_axis.truncate().normalize();
                let (a, f) = (down(arm), down(fore));
                assert!(a.x.abs() < 0.14 && f.x.abs() < 0.3 && f.z > 0.8, "{look}: the {arm} {a}, the {fore} {f}");
            }
            for item in ["copper pick", "copper axe"] {
                let m = drawn_figures(&[look, item], vec![one(look, 0.0, [0; 5], Some(item))]);
                let (ape, tool) = (span(&m, 0), span(&m, 1));
                assert!(tool[0].x < ape[0].x - 0.1, "{look}: the {item} is seen past the arm: {} {}", tool[0].x, ape[0].x);
            }
        }
    }

    /// A figure going from one clip into another passes between them: no limb jumps in a frame, none shrinks, and it is there in time.
    #[test]
    fn one_clip_runs_into_the_next() {
        let mut m = drawn_figures(&["ape gorilla black"], vec![one("ape gorilla black", 0.0, [0; 5], None)]);
        let w = World::new(768, 256, 1);
        let places = |m: &mut Models, clip: &'static str, now: f64| {
            m.figures[0].clip = clip;
            let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
            m.frame(&w, &vec![(DVec3::ZERO, DMat3::IDENTITY); w.bodies.len()], 0, (w.bodies[0].centre + DVec3::Y * 1e4, DVec3::X, DVec3::Y), now, None, &[], &mut fx, &mut audio);
            m.pieces.iter().map(|p| Mat4::from_cols(glam::Vec4::from(p.x[0]), glam::Vec4::from(p.x[1]), glam::Vec4::from(p.x[2]), glam::Vec4::W).transpose()).collect::<Vec<_>>()
        };
        let far = |a: &[Mat4], b: &[Mat4]| a.iter().zip(b).map(|(a, b)| a.w_axis.distance(b.w_axis)).fold(0.0, f32::max);
        let idle = places(&mut m, crate::looks::IDLE, 1.0);
        let steps: Vec<Vec<Mat4>> = (0..=16).map(|k| places(&mut m, crate::looks::AIR, 1.0 + k as f64 / 80.0)).collect();
        let whole = far(&idle, steps.last().unwrap());
        assert!(whole > 0.1 && far(&idle, &steps[0]) < 1e-3, "it starts where it stood, {whole} m to go");
        for (a, b) in steps.iter().zip(&steps[1..]) {
            assert!(far(a, b) < whole * 0.35, "a jump of {} m", far(a, b));
            assert!(a.iter().zip(&idle).all(|(a, i)| (a.x_axis.length() / i.x_axis.length() - 1.0).abs() < 1e-3), "a limb shrinks");
        }
        assert!(far(&steps[15], &steps[16]) < 1e-6, "there after {EASE_S} s");
        // broken off on the way, it goes on from the pose it had: a stumble of one frame is hardly seen, a landing in mid change no jump
        for (from, air) in [(3.0, 1), (4.0, 8)] {
            let mut was = places(&mut m, crate::looks::IDLE, from);
            let mut most = 0.0f32;
            for k in 1..40 {
                let now = places(&mut m, if k <= air { crate::looks::AIR } else { crate::looks::IDLE }, from + k as f64 / 80.0);
                most = most.max(far(&was, &now));
                was = now;
            }
            assert!(most < whole * 0.2, "{air} frames off the ground: a jump of {most} m of {whole}");
        }
    }

    /// Others' blocks are asked for near ones first, each once; and packs share one dressed look.
    #[test]
    fn others_blocks_are_drawn_and_packs_share_a_look() {
        let it = |n: &str| engine::items::ITEMS.named(n).unwrap();
        let (granite, basalt, pick) = (it("granite"), it("basalt"), it("copper pick"));
        assert_eq!(blocks_in_hands([(5.0, [granite, 0]), (3.0, [basalt, granite]), (2.0, [pick, 0]), (90.0, [it("planks"), 0])].into_iter()), ["basalt", "granite"]);
        let kinds: Vec<u16> = (1..400).filter(|&i| block_in_hand(engine::items::ITEMS.name(i))).take(HELD_MOST + 4).collect();
        let crowd = (0..40).map(|k| (20.0, [kinds[k % kinds.len()], 0])).chain([(1.0, [granite, 0])]);
        let got = blocks_in_hands(crowd);
        assert!(got.len() == HELD_MOST && got.iter().any(|n| n == "granite"), "the nearest is among them: {got:?}");
        assert_eq!(pack_seen([0, 0, 0, 0, it("hide pack")]).as_deref(), Some("hide pack"));
        assert!(pack_seen([0, 0, 0, 0, it("steam jetpack")]).is_none() && pack_seen([0; 5]).is_none());
        let on = |n: &str| dressed_name("ape chimp brown", [0, 0, 0, 0, it(n)]);
        assert!(on("basket") == on("frame pack") && on("basket") != on("steam jetpack"));
    }

    /// A walking ape's load stays before it: "everytwhing swings around a lot".
    #[test]
    fn a_held_thing_hardly_swings_in_the_walk() {
        for clip in [crate::looks::WALK, crate::looks::RUN] {
            let at: Vec<Vec3> = (0..12).map(|k| { let [a, b] = span(&drawn_figures(&["ape chimp brown", "torch"], vec![Figure { clip, t: k as f64 * 0.05, ..one("ape chimp brown", 0.0, [0; 5], Some("torch")) }]), 1); (a + b) * 0.5 }).collect();
            let far = at.iter().flat_map(|a| at.iter().map(move |b| (a.z - b.z).abs())).fold(0.0, f32::max);
            assert!(far < 0.2 && far > 0.005, "{clip}: it goes {far} m back and forth");
            // carried by the world's level, not the leaning body's
            let still = { let [a, b] = span(&drawn_figures(&["ape chimp brown", "torch"], vec![one("ape chimp brown", 0.0, [0; 5], Some("torch"))]), 1); (a + b) * 0.5 };
            let sunk = still.y - at.iter().map(|a| a.y).sum::<f32>() / at.len() as f32;
            assert!(sunk < 0.05, "{clip}: it hangs {sunk} m lower than standing");
        }
    }
}
