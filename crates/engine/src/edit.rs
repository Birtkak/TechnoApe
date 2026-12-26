//! Edits as shapes (ADR 0008, 0014): a box of cells on one face of one body. A single block, the soak's brush and
//! a dragged line, wall or floor are all boxes. `changes` is the one rule for what a box does, so the server
//! applies it and the client predicts with it.
use crate::blocks::{AIR, BLOCKS};
use crate::notice::{Notice, Tone};
use crate::world::{Block, World};
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};

/// The longest side of a shape, in blocks: 16 m, the reach.
pub const MAX_SIDE: i32 = 16;
/// The most cells one shape may cover: a full 16 x 16 wall or floor, two blocks thick.
pub const MAX_CELLS: i32 = 512;

/// What part of its box a shape covers (ADR 0017). Cylinders and cones stand on the layers, so they stay
/// upright on the planet.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    /// Every cell: a block, the brush, a line, a wall or a floor.
    #[default]
    Box,
    /// The upright cylinder inscribed in the box: towers, pipes, round rooms.
    Cylinder,
    /// The upright cone inscribed in the box, its point at the top layer: roofs and spires.
    Cone,
}

/// A `kind` inside the box from `min` to `max` (inclusive) in (column i, column j, layer).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub body: u16,
    pub face: u8,
    pub min: IVec3,
    pub max: IVec3,
    pub kind: Kind,
}

impl Shape {
    pub fn one(b: Block) -> Shape {
        Shape { body: b.body, face: b.face, min: b.pos, max: b.pos, kind: Kind::Box }
    }

    /// The box spanned by two blocks of one face (a drag from `a` to `b`); `None` across faces or bodies.
    pub fn between(a: Block, b: Block) -> Option<Shape> {
        (a.body == b.body && a.face == b.face).then(|| Shape { body: a.body, face: a.face, min: a.pos.min(b.pos), max: a.pos.max(b.pos), kind: Kind::Box })
    }

    pub fn size(&self) -> IVec3 {
        self.max - self.min + 1
    }

    /// True for a box within the size limits; where it lies is the server's check.
    pub fn sane(&self) -> bool {
        let s = self.size();
        s.min_element() >= 1 && s.max_element() <= MAX_SIDE && s.x * s.y * s.z <= MAX_CELLS
    }

    /// True for a sane box whose every cell exists in `world`; reach is the server's to check.
    pub fn fits(&self, world: &World) -> bool {
        let Some(body) = world.bodies.get(self.body as usize) else { return false };
        let inside = |v: IVec3| (0..body.n).contains(&v.x) && (0..body.n).contains(&v.y) && (0..body.built_to(self.face, v.x, v.y)).contains(&v.z);
        self.face < 6 && self.sane() && inside(self.min) && inside(self.max)
    }

    pub fn cells(&self) -> impl Iterator<Item = Block> + '_ {
        let (lo, hi) = (self.min, self.max);
        (lo.x..=hi.x)
            .flat_map(move |i| (lo.y..=hi.y).flat_map(move |j| (lo.z..=hi.z).map(move |l| IVec3::new(i, j, l))))
            .filter(|p| self.covers(*p))
            .map(|pos| Block { body: self.body, face: self.face, pos })
    }

    /// True when the cell at `p` (inside the box) belongs to the shape: its centre lies within the ellipse
    /// the box's columns inscribe, which for a cone narrows layer by layer towards the top.
    fn covers(&self, p: IVec3) -> bool {
        let s = self.size().as_vec3();
        let c = p.as_vec3() + 0.5 - self.min.as_vec3();
        let (dx, dy) = (c.x / s.x * 2.0 - 1.0, c.y / s.y * 2.0 - 1.0);
        let r = match self.kind {
            Kind::Box => return true,
            Kind::Cylinder => 1.0,
            Kind::Cone => 1.0 - (c.z - 0.5) / s.z,
        };
        dx * dx + dy * dy <= r * r + 1e-4
    }
}

/// What a shape does to the world, as (cell, block before): digging (`m` = air) clears every non-air cell,
/// placing fills every air cell with `m` except those `keep_clear` names (where a player stands); a solid block never goes
/// where a pole line, post or crossarm passes ([draft], `lines::Lines::crosses`).
pub fn changes(world: &World, shape: &Shape, m: u16, keep_clear: impl Fn(Block) -> bool) -> Vec<(Block, u16)> {
    shape
        .cells()
        .filter(|&b| !world.closed_floor(b))
        .filter_map(|b| {
            let old = world.block(b);
            let does = if m == AIR { old != AIR } else { old == AIR && !(BLOCKS.solid(m) && (keep_clear(b) || world.lines.crosses(world, b))) };
            does.then_some((b, old))
        })
        .collect()
}

/// Seconds a survival player holds to dig `shape` with bare hands (ADR 0034): its hardest block's hardness,
/// so the hammer digs a shape in its slowest cell's time (the developer, 2026-11-11); 0 when there is nothing
/// to dig. Creative does not wait.
pub fn dig_time(world: &World, shape: &Shape) -> f32 {
    dig_time_with(world, shape, None)
}

/// `dig_time` with `tool` in hand (ADR 0110): a cell whose block names the tool's kind takes `hardness / speed`,
/// any other its bare-hand time.
pub fn dig_time_with(world: &World, shape: &Shape, tool: Option<&crate::items::Tool>) -> f32 {
    shape.cells().filter(|&b| !world.closed_floor(b)).filter_map(|b| BLOCKS.get(world.block(b))).filter(|d| d.solid || d.hardness > 0.0).map(|d| block_time(d, tool)).fold(0.0, f32::max)
}

/// Allowance on a survival dig's time for the network: the `Dig` and its `Edit` travel the same way, so most
/// of their delays cancel; this covers the rest and a tick's step. A dig shorter than it goes at the click.
pub const DIG_LAG_S: f32 = 0.15;

/// Seconds a survival dig of one block `d` takes with `tool` in hand (`dig_time_with`; a rigid body's block too).
pub fn block_time(d: &crate::blocks::Def, tool: Option<&crate::items::Tool>) -> f32 {
    tool.filter(|t| t.fits(d)).map_or(d.hardness, |t| d.hardness / t.speed)
}

/// A dig this long, s, with the wrong tool is worth a word on the right one.
const SLOW_S: f32 = 5.0;

/// What to tell a survival player who begins to dig a block `d` with `tool` in hand that will not do: it would break and give nothing (`Care`),
/// or the right tool would be much faster (`Info`). None: it does, or it is as good as bare hands get.
pub fn wrong_tool(d: &crate::blocks::Def, tool: Option<&crate::items::Tool>) -> Option<Notice> {
    let kind = d.tool.as_deref().filter(|_| d.solid && !d.flame)?;
    let gives = d.loose || d.yields.is_some() || d.rubble.is_some() || tool.is_some_and(|t| t.takes(d));
    let a = |what: &str| format!("{} {what}", if what.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" });
    if !gives {
        let need = match d.grade {
            0 | 1 => a(kind),
            2 => a(&format!("copper {kind}")),
            3 => a(&format!("iron {kind}")),
            _ => return Some(Notice::new(Tone::Care, "tool", "No tool you can make takes this", "It breaks and gives you nothing")),
        };
        return Some(Notice::new(Tone::Care, "tool", format!("This needs {need}"), "With what you hold it breaks and gives you nothing"));
    }
    let slow = !tool.is_some_and(|t| t.fits(d)) && block_time(d, tool) >= SLOW_S;
    slow.then(|| Notice::new(Tone::Info, "tool", format!("Slow work without {}", a(kind)), "Any of that kind is at least three times as fast"))
}

/// Seconds a half-dug shape keeps its progress after its player looks away or lets go (ADR 0034).
pub const DIG_KEEP_S: f32 = 5.0;
/// Half-dug shapes kept at most.
const KEPT: usize = 8;

/// A survival dig held over time (ADR 0034), as the server counts it and the client shows it: the shape held
/// now, the clock when the hold began and the seconds it had before; shapes left half dug keep their seconds
/// for `DIG_KEEP_S`. The clock is the caller's, in seconds (the server's ticks, the client's frames).
#[derive(Clone, Debug, Default)]
pub struct Hold {
    now: Option<(Shape, f64, f32)>,
    kept: Vec<(Shape, f32, f64)>,
}

impl Hold {
    /// Holds on `at` from clock `t`, or lets go: the shape held before keeps its seconds, a kept one comes
    /// back with its own. True when what is held changed.
    pub fn on(&mut self, at: Option<Shape>, t: f64) -> bool {
        if self.shape() == at {
            return false;
        }
        if let Some((s, t0, base)) = self.now.take() {
            self.kept.push((s, base + (t - t0) as f32, t));
        }
        self.kept.retain(|k| t - k.2 <= DIG_KEEP_S as f64);
        if self.kept.len() > KEPT {
            self.kept.remove(0);
        }
        self.now = at.map(|s| (s, t, self.kept.iter().position(|k| k.0 == s).map_or(0.0, |i| self.kept.remove(i).1)));
        true
    }

    /// The shape held now.
    pub fn shape(&self) -> Option<Shape> {
        self.now.map(|n| n.0)
    }

    /// Seconds held on `s` by clock `t`: 0 unless it is the shape held now.
    pub fn held(&self, s: &Shape, t: f64) -> f32 {
        self.now.filter(|n| n.0 == *s).map_or(0.0, |(_, t0, base)| base + (t - t0) as f32)
    }

    /// The dig went: nothing is held, and nothing kept of that shape.
    pub fn done(&mut self) {
        if let Some((s, ..)) = self.now.take() {
            self.kept.retain(|k| k.0 != s);
        }
    }

    /// The shapes left half dug that still keep their seconds by clock `t`, with them.
    pub fn kept(&self, t: f64) -> impl Iterator<Item = (Shape, f32)> + '_ {
        self.kept.iter().filter(move |k| t - k.2 <= DIG_KEEP_S as f64).map(|k| (k.0, k.1))
    }
}

/// A group of 2 x 2 x 2 blocks around `b`, kept on its face. It was the plain dig and place on 0.5 m
/// blocks (ADR 0008); since ADR 0033 that is one block, and only the soak's bots still use this.
pub fn brush(world: &World, b: Block) -> Shape {
    let body = &world.bodies[b.body as usize];
    let min = b.pos.div_euclid(IVec3::splat(2)) * 2;
    let max = (min + 1).min(IVec3::new(body.n - 1, body.n - 1, body.layers - 1));
    Shape { min: min.max(IVec3::ZERO), max, ..Shape::one(b) }
}

/// What the player builds with (ADR 0017): a kind, the brush or (`single`) one block at each end of a drag,
/// and for cylinders and cones a height in layers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tool {
    pub kind: Kind,
    pub single: bool,
    pub height: i32,
}

impl Tool {
    /// The shape of a press at `a` dragged to `b` (the same block for a click). A box spans both ends; a
    /// cylinder or cone is centred on `a` with the drag as its radius and the tool's height, growing up from
    /// the ground when placing and down into it when digging. `None` across a face edge.
    pub fn shape(&self, world: &World, a: Block, b: Block, dig: bool) -> Option<Shape> {
        let end = |c: Block| if self.single { Shape::one(c) } else { brush(world, c) };
        let (ea, eb) = (end(a), end(b));
        if (ea.body, ea.face) != (eb.body, eb.face) {
            return None;
        }
        let mut s = Shape { min: ea.min.min(eb.min), max: ea.max.max(eb.max), kind: self.kind, ..ea };
        if self.kind != Kind::Box {
            let d = (b.pos - a.pos).abs();
            let r = IVec3::new(d.x.max(d.y), d.x.max(d.y), 0);
            (s.min, s.max) = (ea.min - r, ea.max + r);
            if dig {
                s.min.z = s.max.z - (self.height - 1);
            } else {
                s.max.z = s.min.z + (self.height - 1);
            }
        }
        Some(s)
    }
}

/// The first solid block along the ray from `eye` in direction `dir` within `reach` metres, and the block the
/// ray was in just before it (where a place goes; the block itself when the eye is inside it).
pub fn aim(world: &World, eye: DVec3, dir: DVec3, reach: f64) -> Option<(Block, Block)> {
    // shortcut: fixed 5 cm steps instead of an exact grid walk; a corner clipped by under 5 cm can be missed
    let mut prev = world.block_at(eye);
    // an eye inside a block (buried, ADR 0079) aims at that block: the way out; not a seat's, where one lies on a
    // bed with the eye in its cell: that aims past it
    if prev.pos.z >= 0 && BLOCKS.solid(world.block(prev)) && !BLOCKS.get(world.block(prev)).is_some_and(|d| d.seat) {
        return Some((prev, prev));
    }
    let mut t = 0.0;
    while t < reach {
        t += 0.05;
        let p = eye + dir * t;
        let b = world.block_at(p);
        // snow, ice or rock in eighths (ADR 0189) stops it at its top: the block it lies on is aimed at (a dig takes
        // the layer), its cell takes a place (bug 2026-11-25_20-15-39)
        if world.snow.seen.get(&World::col(b)).is_some_and(|s| s.z == b.pos.z && world.grid_at(p).2.z - (b.pos.z as f64) < s.top as f64) {
            return Some((Block { pos: b.pos - IVec3::Z, ..b }, b));
        }
        if b == prev {
            continue;
        }
        if aimed(world, b) {
            return Some((b, prev));
        }
        prev = b;
    }
    None
}

/// Whether cell b stops an aim: a solid block, or one drawn as a model (a torch, ADR 0117), aimed at by its cell
/// though rays and walkers pass it.
fn aimed(world: &World, b: Block) -> bool {
    b.pos.z >= 0 && BLOCKS.get(world.block(b)).is_some_and(|d| d.solid || d.model.is_some())
}

/// What the look-at panel names (draft 2026-11-24, "Felt temperature"): the block `aim` meets, or a fluid's cell
/// and kind when the fluid's surface lies before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Block(Block),
    Fluid(Block, u8),
}

/// `aim`'s walk that also stops at a fluid (stored, or the sea, a river, a lake, a crater's lava): the first step
/// into a fluid other than the one the eye is in. Looking from inside water sees through it to what is beyond.
pub fn look(world: &World, eye: DVec3, dir: DVec3, reach: f64) -> Option<Look> {
    let mut prev = world.block_at(eye);
    if prev.pos.z >= 0 && BLOCKS.solid(world.block(prev)) {
        return Some(Look::Block(prev));
    }
    let mine = world.fluid_at(eye);
    let mut t = 0.0;
    while t < reach {
        t += 0.05;
        let p = eye + dir * t;
        let b = world.block_at(p);
        if b != prev && aimed(world, b) {
            return Some(Look::Block(b));
        }
        if let Some(k) = world.fluid_at(p).filter(|k| Some(*k) != mine) {
            return Some(Look::Fluid(b, k));
        }
        prev = b;
    }
    None
}

/// The client's side of an edit (ADR 0015): it shows the edit at once and puts back, when the server answers,
/// every cell the server did not confirm. It keeps the server's last word on each cell a pending edit
/// covers; a cell shows the newest pending edit's block until its last pending edit is answered, then the
/// server's. The server sends an edit's `Edits` before its `Done`, so what is put back is the server's state.
#[derive(Default)]
pub struct Predictor {
    next: u32,
    /// Edits sent and not answered yet, oldest first: (seq, cells).
    pending: std::collections::VecDeque<(u32, Vec<Block>)>,
    /// The server's word on every cell a pending edit covers, as `World::edit` gives it.
    truth: crate::world::FxMap<Block, Option<u16>>,
}

/// What a dig leaves of block `old` (ADR 0093, mining.md 4): in survival a rock's or ore's rubble, else air; a block
/// that `yields` items leaves none.
pub fn dug(old: u16, survival: bool) -> u16 {
    BLOCKS.get(old).filter(|d| d.yields.is_none()).and_then(|d| d.rubble).filter(|_| survival).unwrap_or(AIR)
}

/// The items a survival dig of block `old` gives in place of itself (`Def::yields`: coal's lumps), as (item, n).
pub fn yields(old: u16) -> Option<(u16, u16)> {
    let (name, n) = BLOCKS.get(old)?.yields.as_ref()?;
    crate::items::ITEMS.named(name).map(|i| (i, *n))
}

/// What a survival dig of block `old` from cell `b` finds in it besides the block (ADR 0097: flint in gravel):
/// the item its row `holds`, by a roll from the seed and the cell against the row's chance, and only in a cell
/// whose block is still as generated (no edit ever made there). A block placed, or fallen into the cell, is an
/// edit and holds nothing, so placing and digging again finds nothing. Ask before the dig is written.
pub fn held(world: &crate::world::World, b: Block, old: u16) -> Option<u16> {
    let (name, chance) = BLOCKS.get(old)?.holds.as_ref()?;
    if world.edit(b).is_some() || world.generated_block(b) != old {
        return None;
    }
    let bd = world.bodies.get(b.body as usize)?;
    let seed = bd.baked_seed().unwrap_or(0);
    let h = crate::world::mix(seed ^ 0x401d_5000 ^ (b.body as u64) << 61 ^ (b.face as u64) << 58 ^ (b.pos.x as u32 as u64) << 29 ^ b.pos.y as u32 as u64 ^ ((b.pos.z - bd.mantle) as u32 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    (crate::world::unit(h) < *chance).then(|| crate::items::ITEMS.named(name)).flatten()
}

/// Whether a cell going from `was` to `now` is a block dug (a solid one, or one not solid with a hardness: an open
/// door, the campfire): to an open cell, or to `was`'s own rubble; a door
/// swinging into its twin is not (ADR 0213).
pub fn breaks(was: u16, now: u16) -> bool {
    BLOCKS.get(was).is_some_and(|d| d.solid || d.hardness > 0.0) && (!BLOCKS.solid(now) || BLOCKS.get(now).is_some_and(|d| d.rubble_of == Some(was))) && !swings(was, now)
}

/// The other half of the two-block thing whose half `old` was in cell `b` (a wooden door and its top, draft ADR
/// one-wooden-door; a bed's foot and head): its cell (`other_half`) while it still holds that half, else None.
pub fn partner(world: &World, b: Block, old: u16) -> Option<Block> {
    let (p, want) = other_half(world, b, old)?;
    (world.block(p) == want).then_some(p)
}

/// A row's `turn` as a step in the grid (i, j): 0 +i, 1 +j, 2 -i, 3 -j.
pub const TURNS: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

/// Where block `m` in cell `b` has its other half, and which block that is, whatever is there now: a door's top
/// over it (ADR 0215), a bed's head one cell along its `turn` and its foot one back (ADR 0287). None: it has none,
/// or that cell is off the face or under the bottom layer.
pub fn other_half(world: &World, b: Block, m: u16) -> Option<(Block, u16)> {
    let d = BLOCKS.get(m)?;
    let (s, want) = d.above.map(|a| (1, a)).or(d.below.map(|u| (-1, u)))?;
    let step = if d.lie { IVec3::new(TURNS[d.turn as usize][0], TURNS[d.turn as usize][1], 0) } else { IVec3::Z };
    let p = Block { pos: b.pos + step * s, ..b };
    let n = world.bodies[b.body as usize].n;
    ((0..n).contains(&p.pos.x) && (0..n).contains(&p.pos.y) && p.pos.z >= 0).then_some((p, want))
}

/// What a place of `m` puts in a cell of a rigid body for a player looking along `fwd` in its cells: the twin of `m` turned the way nearest
/// the look, as `facing`'s for a block with twins of its own, a bed or a ladder; anything else itself.
pub fn facing_aboard(m: u16, fwd: glam::DVec3) -> u16 {
    let k = (0..4).max_by(|a, b| { let d = |t: usize| TURNS[t][0] as f64 * fwd.x + TURNS[t][1] as f64 * fwd.y; d(*a).total_cmp(&d(*b)) }).unwrap_or(0);
    let twin = |t: usize| BLOCKS.placeable().find(|d| d.faces == Some(m) && d.turn as usize == t);
    if BLOCKS.get(m).is_some_and(|d| d.faces == Some(m)) {
        return twin(k).or_else(|| twin(k % 2)).map_or(m, |d| d.id);
    }
    BLOCKS.placeable().find(|d| d.drops == Some(m) && (d.lie && d.above.is_some() || d.climb) && d.turn as usize == k).map_or(m, |d| d.id)
}

/// What a place of `m` puts in cell `b` for a player looking along `fwd` (level) who clicked the side `side` of the block
/// next to it (a grid step out of that block, None for a place on no block): the bed item a bed's foot turned the
/// grid's way nearest the look, its head to go one cell on (Minecraft's); a ladder its row turned that way, facing the
/// wall ahead (ADR 0307); a log along the side clicked, upright on a top or an underside (Minecraft's, its `lays`
/// twins); a wheel or a shaft out of the side clicked, on a top or an underside along the look, or upright on a gearbox or an upright
/// shaft there; a funnel its back to the holder it stands at (`belt::lay_funnel`); a belt tunnel's end the one its line lacks (`belt::lay_tunnel`); a step gear its fast end away from what it is put on; a conveyor running and a rail lying along the look; anything else itself.
pub fn facing(world: &World, b: Block, m: u16, fwd: glam::DVec3, side: Option<IVec3>) -> u16 {
    let k = look_turn(world, b, fwd);
    if crate::belt::funnel(m).is_some() {
        return crate::belt::lay_funnel(world, b, k, side);
    }
    if crate::belt::tunnel(m).is_some() {
        return crate::belt::lay_tunnel(&|c| world.block(c), b, k);
    }
    // a row with turned twins of its own (ADR 0419): the one facing the look, of four, or of two (a gate lies along i or j)
    if BLOCKS.get(m).is_some_and(|d| d.faces == Some(m)) {
        let twin = |t: usize| BLOCKS.placeable().find(|d| d.faces == Some(m) && d.turn as usize == t);
        return twin(k).or_else(|| twin(k % 2)).map_or(m, |d| d.id);
    }
    if BLOCKS.get(m).is_some_and(|d| d.climb && d.turn as usize == k) {
        return m;
    }
    // the ground axis of the side clicked, None on a top or an underside
    let axis = side.and_then(|s| (0..2).find(|&t| s.z == 0 && s.x.abs() == TURNS[t][0].abs() && s.y.abs() == TURNS[t][1].abs()));
    let base = turned_of(m);
    if BLOCKS.placeable().any(|d| d.lays && d.drops == Some(base)) {
        return axis.and_then(|t| BLOCKS.placeable().find(|d| d.lays && d.drops == Some(base) && d.turn as usize == t)).map_or(base, |d| d.id);
    }
    if crate::belt::runs(m).is_some() || crate::rail::driven(m) {
        return BLOCKS.placeable().find(|d| turned_of(d.id) == base && d.turn as usize == k).map_or(m, |d| d.id);
    }
    // a rail along the look, turned to the rails beside it by the server (`rail::settle`)
    if crate::rail::ends(base).is_some() {
        return BLOCKS.placeable().find(|d| turned_of(d.id) == base && d.model == BLOCKS.get(base).and_then(|d| d.model.clone()) && d.turn as usize == k % 2).map_or(m, |d| d.id);
    }
    // a shaft on a gearbox's top or underside, or on an upright shaft's end, stands
    let stands = side.filter(|s| s.z != 0 && crate::shaft::joins(world.block(Block { pos: b.pos - *s, ..b }), *s));
    if let Some(up) = stands.and_then(|_| BLOCKS.placeable().find(|d| turned_of(d.id) == base && upright_shaft(d.id))) {
        return up.id;
    }
    // (two twins: a turn and its opposite are one axle, but a step gear's)
    if let Some(p) = crate::shaft::SHAFTS.of(m).filter(|p| p.axle()) {
        let t = match p.kind {
            crate::shaft::Kind::Step { .. } => side.and_then(|s| TURNS.iter().position(|t| s == IVec3::new(t[0], t[1], 0))).unwrap_or(k),
            _ => axis.unwrap_or(k % 2),
        };
        return BLOCKS.placeable().find(|d| turned_of(d.id) == base && d.turn as usize == t).map_or(m, |d| d.id);
    }
    BLOCKS.placeable().find(|d| d.drops == Some(m) && (d.lie && d.above.is_some() || d.climb) && d.turn as usize == k).map_or(m, |d| d.id)
}

/// The quarter turn (`TURNS`) of the grid's way in cell `b` nearest a look along `fwd`: how a placed thing faces.
pub fn look_turn(world: &World, b: Block, fwd: glam::DVec3) -> usize {
    let body = &world.bodies[b.body as usize];
    let c = b.pos.as_dvec3() + 0.5;
    let along = |[i, j]: [i32; 2]| {
        let (i, j) = (i as f64 * 0.5, j as f64 * 0.5);
        (body.dir(b.face as usize, c.x + i, c.y + j) - body.dir(b.face as usize, c.x - i, c.y - j)).dot(fwd)
    };
    (0..4).max_by(|&x, &y| along(TURNS[x]).total_cmp(&along(TURNS[y]))).unwrap_or(0)
}

/// The item a turned twin is placed from (a laid log, a turned shaft, ladder or bed's foot); any other block itself.
pub fn turned_of(m: u16) -> u16 {
    let twin = |d: &crate::blocks::Def| d.lays || d.climb || d.faces.is_some() || (d.lie && d.above.is_some());
    match BLOCKS.get(m) {
        // (its way out is the same thing)
        Some(d) if crate::belt::tunnel(m) == Some(true) => BLOCKS.get(d.upright()).and_then(|d| d.drops).unwrap_or(m),
        Some(d) if twin(d) => d.drops.unwrap_or(m),
        Some(d) if crate::rail::ends(m).is_some() => d.drops.unwrap_or(m),
        Some(d) if upright_shaft(m) => d.drops.unwrap_or(m),
        Some(d) if crate::belt::runs(m).is_some() || crate::shaft::SHAFTS.of(m).is_some_and(|p| p.axle()) => d.upright(),
        _ => m,
    }
}

fn upright_shaft(m: u16) -> bool {
    crate::shaft::SHAFTS.of(m).is_some_and(|p| p.kind == crate::shaft::Kind::Upright || p.up)
}

/// Whether item `m` can go down as block `put` (`facing` gives it for some look and side): the server's check of a
/// client's turn.
pub fn turns_into(m: u16, put: u16) -> bool {
    let (base, two_cells) = (turned_of(m), BLOCKS.placeable().any(|d| d.drops == Some(put) && d.lie && d.above.is_some() && d.faces.is_none()));
    // (a turn of the item's own row, ADR 0419: never its open twin, which only a swing makes)
    // (nor is a funnel's other way an open twin, or a tunnel's way out: each goes down either way)
    BLOCKS.get(put).is_some_and(|d| d.faces.is_none_or(|f| f == base) || crate::belt::funnel(put).is_some() || crate::belt::tunnel(put).is_some()) && turned_of(put) == base && !two_cells
}

/// Whether `was` going to `now` is a door swinging (ADR 0213): `now` is the twin `was` opens into.
pub fn swings(was: u16, now: u16) -> bool {
    BLOCKS.get(was).is_some_and(|d| d.opens == Some(now))
}

/// The sound row a swing into `now` plays (ADR 0419): its `swing`'s `open` when it gives way and `close` when it bars
/// the way again (the solid twin); a row that names none, its place sound both ways (the first door, ADR 0213), or
/// `lever.throw` when neither twin is in the way: a switch, a breaker, a clutch or a funnel turned over, not a block put down.
pub fn swing_sound(now: u16) -> Option<String> {
    let d = BLOCKS.get(now)?;
    Some(match &d.swing {
        Some(s) => format!("{}.{s}", if d.solid { "close" } else { "open" }),
        None if d.opens.and_then(|t| BLOCKS.get(t)).is_some_and(|t| t.solid == d.solid) => "lever.throw".into(),
        None => format!("place.{}", d.sound),
    })
}

#[test]
fn a_switch_sounds_like_a_lever_and_a_door_like_a_door() {
    let sound = |name: &str| swing_sound(BLOCKS.id(name)).unwrap();
    for name in ["switch", "switch off", "circuit breaker", "circuit breaker tripped", "clutch", "open clutch", "funnel"] {
        assert_eq!(sound(name), "lever.throw", "{name}");
    }
    assert_eq!(sound("iron door"), "close.iron");
}

impl Predictor {
    /// The last `seq` handed out (an edit's or `fresh`'s). Only for a sender that ignores its `Done` (the soak's
    /// bots): one that waits on its own `Done` takes `fresh`, or another message's answer clears it.
    pub fn seq(&self) -> u32 {
        self.next
    }
    /// A `seq` of its own for a message that is not an edit but is answered by its own `Done` (an item move):
    /// later than every edit sent, so its `Done` still confirms only what was sent before it, and no other
    /// message shares it.
    pub fn fresh(&mut self) -> u32 {
        self.next = self.next.wrapping_add(1);
        self.next
    }
    /// Applies the edit to `world` and returns the `seq` to send with it and the cells it changed. A shape that
    /// does not fit the world changes nothing here; the server will refuse it.
    /// A survival dig leaves rubble where the server will (`dug`).
    pub fn edit(&mut self, world: &mut World, shape: &Shape, m: u16, survival: bool, keep_clear: impl Fn(&World, Block) -> bool) -> (u32, Vec<Block>) {
        self.next = self.next.wrapping_add(1);
        let w: &World = world;
        let olds = if shape.fits(w) && BLOCKS.get(m).is_some() { changes(w, shape, m, |b| keep_clear(w, b)) } else { Vec::new() };
        for &(b, old) in &olds {
            self.truth.entry(b).or_insert_with(|| world.edit(b));
            world.set_block(b, if m == AIR { dug(old, survival) } else { m });
        }
        let cells: Vec<Block> = olds.into_iter().map(|(b, _)| b).collect();
        self.pending.push_back((self.next, cells.clone()));
        (self.next, cells)
    }

    /// A cell from the server's `Edits`; true when the world shows it now (no pending edit hides it).
    pub fn server(&mut self, world: &mut World, b: Block, m: u16) -> bool {
        match self.truth.get_mut(&b) {
            Some(t) => {
                *t = Some(m);
                false
            }
            None => {
                world.set_block(b, m);
                true
            }
        }
    }

    /// The server's `Done` for `seq` (and so for every older edit): returns the cells put back.
    pub fn done(&mut self, world: &mut World, seq: u32) -> Vec<Block> {
        let mut back = Vec::new();
        while self.pending.front().is_some_and(|(s, _)| s.wrapping_sub(seq) as i32 <= 0) {
            let (_, cells) = self.pending.pop_front().unwrap();
            for b in cells {
                // shortcut: a linear scan per cell, fine for the few edits in flight; a count per cell if drags pile up
                if self.pending.iter().any(|(_, c)| c.contains(&b)) {
                    continue; // a newer edit still shows here
                }
                // a confirmed cell already shows the server's block: nothing to put back or remesh
                if let Some(t) = self.truth.remove(&b).filter(|t| *t != world.edit(b)) {
                    world.put_edit(b, t);
                    back.push(b);
                }
            }
        }
        back
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests {

    /// Before a block is dug for nothing, or by hand for ages, the player hears which tool it takes; never of a tool that does.
    #[test]
    fn the_wrong_tool_is_told_before_the_block_is_lost() {
        use crate::items::ITEMS;
        use crate::notice::{Tone, TITLE, TODO};
        let tool = |n: &str| ITEMS.get(ITEMS.named(n).unwrap()).unwrap().tool.as_ref();
        let says = |block: &str, t: Option<&str>| wrong_tool(BLOCKS.get(BLOCKS.id(block)).unwrap(), t.and_then(tool)).map(|n| (n.tone, n.title));
        assert_eq!(says("meteoric iron", Some("flint pick")), Some((Tone::Care, "This needs an iron pick".into())));
        assert_eq!(says("meteoric iron", Some("iron pick")), None);
        assert_eq!(says("granite", None), Some((Tone::Info, "Slow work without a pick".into())), "it leaves its rubble, but takes long");
        assert_eq!(says("granite", Some("flint pick")), None);
        assert_eq!(says("dirt", None), None);
        for d in BLOCKS.placeable() {
            if let Some(n) = wrong_tool(d, None) {
                assert!(n.title.chars().count() <= TITLE && n.todo.chars().count() <= TODO, "{}: {n:?}", d.name);
            }
        }
    }


    /// A log lies along the side it is clicked onto and stands on a top, an underside or no block; a shaft runs out of
    /// the side clicked, and along the look on a top (the developer, 2026-12-06: as Minecraft). The look is level, as
    /// the game gives it. What `facing` gives is always a turn the server takes, and no other block is.
    #[test]
    fn a_log_and_a_shaft_follow_the_side_clicked() {
        use super::*;
        let w = World::new(256, 32, 1337);
        let cell = w.block_at(w.bodies[0].spawn_point());
        let (log, shaft, c) = (BLOCKS.id("log"), BLOCKS.id("wooden shaft"), w.block_centre(cell));
        let look = |t: usize| (w.block_centre(Block { pos: cell.pos + IVec3::new(TURNS[t][0], TURNS[t][1], 0), ..cell }) - c).normalize();
        for t in 0..4 {
            for item in [log, BLOCKS.placeable().find(|d| d.lays && d.drops == Some(log)).unwrap().id] {
                for s in [None, Some(IVec3::Z), Some(IVec3::NEG_Z)] {
                    assert_eq!(facing(&w, cell, item, look(t), s), log, "a log stands on {s:?}");
                }
                for (a, [i, j]) in TURNS.into_iter().enumerate() {
                    let put = facing(&w, cell, item, look(t), Some(IVec3::new(i, j, 0)));
                    let d = BLOCKS.get(put).unwrap();
                    assert_eq!((d.lays, d.turn as usize, d.drops), (true, a % 2, Some(log)), "{}", d.name);
                    assert!(turns_into(item, put));
                }
            }
            let turn = |s| {
                let put = facing(&w, cell, shaft, look(t), s);
                assert!(turns_into(shaft, put));
                BLOCKS.get(put).unwrap().turn as usize
            };
            assert_eq!((turn(None), turn(Some(IVec3::Z))), (t % 2, t % 2), "a shaft along the look");
            for (a, [i, j]) in TURNS.into_iter().enumerate() {
                assert_eq!(turn(Some(IVec3::new(i, j, 0))), a % 2, "a shaft out of the side");
            }
        }
        // a step gear's fast end goes away from what it is put on, on the ground ahead; a shaft stands on a gearbox, a flywheel lies
        let (mut w2, gear) = (World::new(256, 32, 1337), BLOCKS.id("step gear"));
        for (t, [i, j]) in TURNS.into_iter().enumerate() {
            let (on, ahead) = (facing(&w, cell, gear, look(0), Some(IVec3::new(i, j, 0))), facing(&w, cell, gear, look(t), Some(IVec3::Z)));
            assert_eq!((crate::shaft::axis(on), on), (Some(IVec3::new(i, j, 0)), ahead));
            assert!(turns_into(gear, on) && turned_of(on) == gear);
        }
        w2.set_block(Block { pos: cell.pos - IVec3::Z, ..cell }, BLOCKS.id("gearbox"));
        let up = facing(&w2, cell, shaft, look(0), Some(IVec3::Z));
        assert_eq!((BLOCKS.get(up).unwrap().name.as_str(), turned_of(up)), ("upright shaft", shaft));
        assert!(turns_into(shaft, up) && !turns_into(gear, up));
        assert_eq!(turned_of(facing(&w2, cell, BLOCKS.id("flywheel"), look(0), Some(IVec3::Z))), BLOCKS.id("flywheel"));
        // the electric motor stands there too, its axle up (ADR 0488)
        let motor = BLOCKS.id("electric motor");
        let up = facing(&w2, cell, motor, look(0), Some(IVec3::Z));
        assert_eq!((BLOCKS.get(up).unwrap().name.as_str(), turned_of(up), crate::shaft::axis(up)), ("electric motor upright", motor, Some(IVec3::Z)));
        assert!(turns_into(motor, up));
        let bed = BLOCKS.id("bed");
        assert!(turns_into(bed, facing(&w, cell, bed, look(0), None)) && !turns_into(bed, bed), "a bed goes down as its foot");
        let stone = BLOCKS.id("stone");
        assert!(turns_into(stone, stone) && !turns_into(stone, log) && !turns_into(log, shaft) && !turns_into(log, u16::MAX));
    }

    /// ADR 0419: a row with `turns` goes down turned to the look: a gate along i or j (one twin), a trapdoor each of
    /// the four ways, an iron ladder as the ladder, a switch and a circuit breaker their backs to the wall looked at; never as
    /// its open twin; the server takes each turn for the item.
    #[test]
    fn a_turned_row_faces_the_look() {
        use super::*;
        let w = World::new(256, 32, 1337);
        let cell = w.block_at(w.bodies[0].spawn_point());
        let c = w.block_centre(cell);
        let id = |n: &str| BLOCKS.id(n);
        for (k, [i, j]) in TURNS.into_iter().enumerate() {
            let fwd = (w.block_centre(Block { pos: cell.pos + IVec3::new(i, j, 0), ..cell }) - c).normalize();
            for (item, turns) in [("wooden gate", 2), ("wattle gate", 2), ("wooden trapdoor", 4), ("iron hatch", 4), ("iron ladder", 4), ("switch", 4), ("circuit breaker", 4)] {
                let put = facing(&w, cell, id(item), fwd, None);
                let d = BLOCKS.get(put).unwrap();
                assert_eq!((d.turn as usize, d.faces, d.solid || d.climb), (k % turns, Some(id(item)), true), "{item} looking {k}: {}", d.name);
                assert!(turns_into(id(item), put) && turned_of(put) == id(item), "{}", d.name);
                // swung open it is still the item's, and digs into it
                if let Some(o) = d.opens {
                    assert_eq!((turned_of(o), BLOCKS.get(o).unwrap().turn), (id(item), d.turn));
                }
            }
        }
        assert!(!turns_into(id("wooden gate"), id("wattle gate 1")) && !turns_into(id("wooden fence"), id("wooden gate")));
        // (the review of family 1: a client may not put a gate or a hatch down already open)
        for open in ["open wooden gate", "open wooden gate 1", "open wooden trapdoor 2", "open iron hatch"] {
            let item = turned_of(id(open));
            assert!(!turns_into(item, id(open)), "{open}");
        }
    }

    /// The two-cell bed (the developer, 2026-11-28): a place of the bed item faces the look, each of the four
    /// ways, its head one cell on; each half finds the other; lain on from either half the seat point is on the
    /// head half by its pillow, head to feet back toward the foot; a lone half is a one-cell bed.
    #[test]
    fn a_bed_faces_the_look_and_its_halves_find_each_other() {
        use super::*;
        use crate::phys;
        let mut w = World::new(256, 32, 1337);
        let foot = w.block_at(w.bodies[0].spawn_point());
        let bed = BLOCKS.id("bed");
        let c = w.block_centre(foot);
        for (k, [i, j]) in TURNS.into_iter().enumerate() {
            let next = Block { pos: foot.pos + IVec3::new(i, j, 0), ..foot };
            let fwd = (w.block_centre(next) - c).normalize();
            let put = facing(&w, foot, bed, fwd, None);
            let d = BLOCKS.get(put).unwrap();
            assert_eq!((d.turn as usize, d.drops, d.lie), (k, Some(bed), true), "{}", d.name);
            let (head, hid) = other_half(&w, foot, put).expect("a head half");
            assert_eq!(head, next, "the head one cell on along the look");
            w.set_block(foot, put);
            w.set_block(head, hid);
            assert_eq!((partner(&w, foot, put), partner(&w, head, hid)), (Some(head), Some(foot)));
            let hc = w.block_centre(head);
            for b in [foot, head] {
                let s = phys::seat_at(&w, b);
                assert_eq!(w.block_at(s), head, "lain on the head half");
                assert!(((s - hc).dot(fwd) - phys::LIE_HEAD).abs() < 1e-3, "by the pillow");
                assert!(phys::lie_dir(&w, b).unwrap().dot(-fwd) > 0.99, "head to feet toward the foot");
            }
            // a lone half (a crater took the other): a one-cell bed, its seat point in its own cell
            w.set_block(head, AIR);
            assert_eq!(partner(&w, foot, put), None);
            assert_eq!(w.block_at(phys::seat_at(&w, foot)), foot);
            w.set_block(foot, AIR);
        }
        assert_eq!(facing(&w, foot, BLOCKS.id("stone"), glam::DVec3::X, None), BLOCKS.id("stone"), "a block faces no way");
        // a ladder (ADR 0307) turns to face the look, its turn-0 row itself, the others dropping it
        let ladder = BLOCKS.id("ladder");
        for (k, [i, j]) in TURNS.into_iter().enumerate() {
            let fwd = (w.block_centre(Block { pos: foot.pos + IVec3::new(i, j, 0), ..foot }) - c).normalize();
            let d = BLOCKS.get(facing(&w, foot, ladder, fwd, None)).unwrap();
            assert_eq!((d.turn as usize, d.climb, d.id == ladder || d.drops == Some(ladder)), (k, true, true), "{}", d.name);
        }
    }

    /// The fibre bedroll is two cells long as the bed is (the developer, 2026-12-09), each way, and lies low: its
    /// seat point well under a bed's.
    #[test]
    fn a_bedroll_is_two_cells_and_low() {
        use super::*;
        use crate::phys;
        let mut w = World::new(256, 32, 1337);
        let foot = w.block_at(w.bodies[0].spawn_point());
        let roll = BLOCKS.id("fibre bedroll");
        let c = w.block_centre(foot);
        for (k, [i, j]) in TURNS.into_iter().enumerate() {
            let next = Block { pos: foot.pos + IVec3::new(i, j, 0), ..foot };
            let put = facing(&w, foot, roll, (w.block_centre(next) - c).normalize(), None);
            assert!(turns_into(roll, put), "the server takes it");
            let (head, hid) = other_half(&w, foot, put).expect("a head half");
            assert_eq!((head, BLOCKS.get(put).unwrap().turn as usize, BLOCKS.get(hid).unwrap().drops), (next, k, Some(roll)));
            w.set_block(foot, put);
            w.set_block(head, hid);
            let s = phys::seat_at(&w, foot);
            assert!((s - w.block_centre(head)).dot(phys::up(&w, s)) < -0.3, "lain on low");
            w.set_block(foot, AIR);
            w.set_block(head, AIR);
        }
    }

    /// Lain on a bed (the review of lying, 2026-11-28) the eye is in the bed's own cell: that is no buried eye,
    /// and the aim goes past the bed to the block beside it or over it, not the bed under the player.
    #[test]
    fn one_lying_on_a_bed_aims_past_it() {
        use crate::{blocks::BLOCKS, phys, world::World};
        let mut w = World::new(256, 32, 1337);
        let bed = w.block_at(w.bodies[0].spawn_point());
        w.set_block(bed, BLOCKS.id("bed"));
        let (stone, air) = (BLOCKS.id("stone"), crate::blocks::AIR);
        let near = |di: i32, dl: i32| crate::world::Block { pos: bed.pos + glam::IVec3::new(di, 0, dl), ..bed };
        for dl in 1..4 {
            w.set_block(near(-1, dl), air);
            w.set_block(near(0, dl), air);
        }
        w.set_block(near(-1, 0), stone);
        w.set_block(near(0, 3), stone);
        let seat = phys::seat_at(&w, bed);
        let u = phys::up(&w, seat);
        let eye = seat + u * phys::seat_eye(&w, seat);
        assert_eq!(w.block_at(eye), bed, "the eye is in the bed's cell");
        let d = phys::lie_dir(&w, bed).unwrap();
        // toward the headboard, a little down: the stone beside the bed's head
        let got = super::aim(&w, eye, (-d - u * 0.2).normalize(), 5.0);
        assert_eq!(got.map(|g| g.0), Some(near(-1, 0)), "beside");
        // straight up: the stone two over the bed, the cell under it to place into
        assert_eq!(super::aim(&w, eye, u, 5.0), Some((near(0, 3), near(0, 2))), "over");
    }

    /// Every `holds` names an item (ADR 0097), and gravel holds flint.
    #[test]
    fn what_blocks_hold_are_items() {
        let mut n = 0;
        for d in BLOCKS.placeable().filter(|d| d.holds.is_some()) {
            let (name, _) = d.holds.as_ref().unwrap();
            assert!(crate::items::ITEMS.named(name).is_some(), "{} holds '{name}', no item", d.name);
            n += 1;
        }
        assert!(n >= 1 && BLOCKS.get(BLOCKS.id("gravel")).unwrap().holds.as_ref().is_some_and(|h| h.0 == "flint"));
    }

    use super::*;

    #[test]
    fn a_hold_counts_its_time_and_keeps_a_left_shape_five_seconds() {
        let b = |i| Shape::one(Block { body: 0, face: 2, pos: IVec3::new(i, 0, 0) });
        let mut h = Hold::default();
        assert!(h.on(Some(b(1)), 10.0) && !h.on(Some(b(1)), 10.5), "only a change counts");
        assert_eq!(h.held(&b(1), 11.0), 1.0);
        // elsewhere for 2 s: the first keeps its second, shown while kept; back, it goes on from it
        h.on(Some(b(2)), 11.0);
        assert_eq!((h.held(&b(1), 12.0), h.held(&b(2), 12.0)), (0.0, 1.0));
        assert_eq!(h.kept(12.0).collect::<Vec<_>>(), vec![(b(1), 1.0)]);
        h.on(Some(b(1)), 13.0);
        assert_eq!(h.held(&b(1), 13.5), 1.5);
        // let go for longer than DIG_KEEP_S: it starts over
        h.on(None, 14.0);
        assert_eq!(h.kept(14.0 + DIG_KEEP_S as f64 + 0.1).count(), 0);
        h.on(Some(b(1)), 14.0 + DIG_KEEP_S as f64 + 0.1);
        assert_eq!(h.held(&b(1), 14.0 + DIG_KEEP_S as f64 + 0.1), 0.0);
        // a dig that went keeps nothing
        h.done();
        assert_eq!((h.shape(), h.kept(20.0).count()), (None, 0));
    }

    #[test]
    fn a_dig_takes_its_slowest_cell_s_time() {
        let mut w = World::new(256, 32, 1);
        let b = &w.bodies[0];
        let top = w.block_at(b.centre + DVec3::Z * (b.height(DVec3::Z) - 0.5));
        let hard = |n: &str| BLOCKS.get(BLOCKS.id(n)).unwrap().hardness;
        w.set_block(top, BLOCKS.id("dirt"));
        let below = Block { pos: top.pos - IVec3::Z, ..top };
        w.set_block(below, BLOCKS.id("stone"));
        assert_eq!(dig_time(&w, &Shape::one(top)), hard("dirt"));
        // the hammer's shape over dirt and stone goes in the stone's time, not the sum (the developer, 2026-11-11)
        assert_eq!(dig_time(&w, &Shape { min: below.pos, ..Shape::one(top) }), hard("stone"));
        let air = Block { pos: top.pos + IVec3::Z * 3, ..top };
        assert_eq!(dig_time(&w, &Shape::one(air)), 0.0);
        // an open door is walked through but digs as the shut one (bug 2026-11-30_20-26-26)
        w.set_block(air, BLOCKS.id("open wooden door"));
        assert_eq!(dig_time(&w, &Shape::one(air)), hard("wooden door"));
    }

    /// The look-at target is a fluid when its surface lies before the block (water poured in a pit over stone,
    /// looked down at), and the block when there is none.
    #[test]
    fn the_look_meets_a_fluid_before_the_block_under_it() {
        for wet in [false, true] {
            let mut w = World::new(256, 32, 1);
            let b = w.bodies[0].clone();
            let top = w.block_at(b.centre + DVec3::Z * (b.height(DVec3::Z) - 0.5));
            let at = |dz: i32| Block { pos: top.pos + IVec3::Z * dz, ..top };
            w.set_block(at(-2), BLOCKS.id("stone"));
            for dz in -1..4 {
                w.set_block(at(dz), AIR);
            }
            if wet {
                let World { bodies, edits, water, time, .. } = &mut w;
                let g = crate::world::Solid::at(bodies, edits, *time);
                let c = World::col(at(0));
                water.regap(&g, c);
                assert!(water.pour(&g, c, at(-1).pos.z, crate::liquid::U));
            }
            let eye = w.block_centre(at(3));
            let down = (b.centre - eye).normalize();
            assert_eq!(w.fluid_at(eye), None, "the eye stands in the air");
            let want = if wet { Look::Fluid(at(-1), crate::fluids::WATER) } else { Look::Block(at(-2)) };
            assert_eq!(look(&w, eye, down, 6.0), Some(want), "wet {wet}");
        }
    }

    #[test]
    fn a_box_covers_its_cells_and_the_limits_hold() {
        let b = |i, j, l| Block { body: 0, face: 2, pos: IVec3::new(i, j, l) };
        let s = Shape::between(b(5, 3, 9), b(4, 4, 8)).unwrap();
        assert_eq!(s.cells().count(), 8);
        assert!(s.cells().all(|c| c.pos.cmpge(IVec3::new(4, 3, 8)).all() && c.pos.cmple(IVec3::new(5, 4, 9)).all()));
        assert!(s.sane() && Shape::one(b(1, 1, 1)).sane());
        assert!(Shape::between(b(0, 0, 0), Block { face: 3, ..b(0, 0, 0) }).is_none());
        assert!(!Shape::between(b(0, 0, 0), b(32, 0, 0)).unwrap().sane(), "33 long");
        assert!(!Shape::between(b(0, 0, 0), b(31, 31, 2)).unwrap().sane(), "too many cells");
        assert!(!Shape { min: IVec3::ONE, max: IVec3::ZERO, ..s }.sane(), "inside out");
    }

    #[test]
    fn cylinders_are_round_and_cones_narrow_to_the_top() {
        let o = Block { body: 0, face: 2, pos: IVec3::ZERO };
        let cyl = Shape { max: IVec3::new(9, 9, 3), kind: Kind::Cylinder, ..Shape::one(o) };
        let layer = |s: &Shape, l: i32| s.cells().filter(|c| c.pos.z == l).count();
        // a 10 x 10 disc: about pi * 25 = 79 cells, the corners left out, the edge middles kept
        assert!((70..=90).contains(&layer(&cyl, 0)), "{}", layer(&cyl, 0));
        assert!((0..4).all(|l| layer(&cyl, l) == layer(&cyl, 0)));
        let has = |s: &Shape, p: IVec3| s.cells().any(|c| c.pos == p);
        assert!(!has(&cyl, IVec3::ZERO) && has(&cyl, IVec3::new(0, 4, 0)) && has(&cyl, IVec3::new(9, 5, 2)));
        let cone = Shape { max: IVec3::new(8, 8, 4), kind: Kind::Cone, ..cyl };
        let sizes: Vec<usize> = (0..5).map(|l| layer(&cone, l)).collect();
        assert!(sizes.windows(2).all(|w| w[0] > w[1]) && sizes[4] >= 1, "{sizes:?}");
        assert_eq!(Shape::one(o).cells().count(), 1);
        assert_eq!(Shape { kind: Kind::Cylinder, ..Shape::one(o) }.cells().count(), 1, "a 1-wide cylinder is its column");
    }

    #[test]
    fn digging_takes_what_is_there_and_placing_fills_only_air() {
        let mut w = World::new(256, 32, 1);
        let top = surface(&w);
        let s = Shape::between(top, Block { pos: top.pos + IVec3::new(1, 1, 1), ..top }).unwrap();
        let dug = changes(&w, &s, AIR, |_| false);
        assert!(dug.iter().all(|(_, old)| *old != AIR) && !dug.is_empty());
        for (b, _) in &dug {
            w.set_block(*b, AIR);
        }
        let stone = BLOCKS.id("stone");
        assert_eq!(changes(&w, &s, stone, |_| false).len(), 8, "all eight are air now");
        assert_eq!(changes(&w, &s, stone, |b| b == top).len(), 7, "a player keeps a cell clear");
    }

    /// The server's side for the predictor tests: applies an edit and returns the `Edits` it would send.
    fn serve(w: &mut World, s: &Shape, m: u16, keep_clear: impl Fn(Block) -> bool) -> Vec<(Block, u16)> {
        let c: Vec<(Block, u16)> = changes(w, s, m, keep_clear).into_iter().map(|(b, _)| (b, m)).collect();
        for (b, m) in &c {
            w.set_block(*b, *m);
        }
        c
    }

    /// Two item moves after an edit get two seqs, both after the edit's, and the first one's `Done` leaves
    /// an edit sent after it pending.
    #[test]
    fn each_item_move_has_its_own_seq() {
        let mut cli = World::new(256, 32, 1);
        let top = surface(&cli);
        let mut p = Predictor::default();
        let (s1, _) = p.edit(&mut cli, &Shape::one(top), AIR, false, |_, _| false);
        let (a, b) = (p.fresh(), p.fresh());
        assert!(a != b && a != s1 && b != s1, "{s1} {a} {b}");
        let (s2, _) = p.edit(&mut cli, &Shape::one(top), BLOCKS.id("stone"), false, |_, _| false);
        p.done(&mut cli, a);
        assert_eq!(p.pending(), 1, "the edit after the move waits for its own answer ({s2})");
    }

    #[test]
    fn a_prediction_ends_as_the_server_decided() {
        let fresh = World::new(256, 32, 1);
        let top = surface(&fresh);
        let brush = Shape { max: top.pos + 1, ..Shape::one(top) };
        let stone = BLOCKS.id("stone");
        let (mut srv, mut cli, mut p) = (World::new(256, 32, 1), World::new(256, 32, 1), Predictor::default());

        // refused: nothing comes back, everything is put back, down to no edit being recorded
        let (s1, cells) = p.edit(&mut cli, &brush, AIR, false, |_, _| false);
        assert!(!cells.is_empty() && cli.chunk_hashes() != fresh.chunk_hashes());
        p.done(&mut cli, s1);
        assert_eq!((cli.chunk_hashes(), cli.edit_count, p.pending()), (fresh.chunk_hashes(), 0, 0));

        // accepted, but the server kept one cell open for a player the client did not know about
        let (s2, _) = p.edit(&mut cli, &brush, AIR, false, |_, _| false);
        for (b, m) in serve(&mut srv, &brush, AIR, |_| false) {
            p.server(&mut cli, b, m);
        }
        p.done(&mut cli, s2);
        let (s3, _) = p.edit(&mut cli, &brush, stone, false, |_, _| false);
        for (b, m) in serve(&mut srv, &brush, stone, |b| b == top) {
            p.server(&mut cli, b, m);
        }
        p.done(&mut cli, s3);
        assert_eq!(cli.block(top), AIR);
        assert_eq!(cli.chunk_hashes(), srv.chunk_hashes());

        // two edits in flight over the same cells; the first is refused, another player's edit lands on one
        // cell in between, the second is accepted
        let line = Shape { max: top.pos + IVec3::new(3, 0, 0), ..Shape::one(top) };
        let (s4, _) = p.edit(&mut cli, &brush, stone, false, |_, _| false);
        let (s5, _) = p.edit(&mut cli, &line, AIR, false, |_, _| false);
        let other = Block { pos: top.pos + IVec3::new(0, 1, 1), ..top };
        for (b, m) in serve(&mut srv, &Shape::one(other), BLOCKS.id("dirt"), |_| false) {
            p.server(&mut cli, b, m);
        }
        p.done(&mut cli, s4);
        assert_eq!(cli.block(top), AIR, "the newer edit still shows");
        for (b, m) in serve(&mut srv, &line, AIR, |_| false) {
            p.server(&mut cli, b, m);
        }
        p.done(&mut cli, s5);
        assert_eq!((cli.chunk_hashes(), cli.edit_count, p.pending()), (srv.chunk_hashes(), srv.edit_count, 0));
    }

    #[test]
    fn the_brush_is_the_1m_cell_and_tools_shape_drags() {
        let w = World::new(256, 32, 1);
        let at = |i, j, l| Block { body: 0, face: 4, pos: IVec3::new(i, j, l) };
        let b = brush(&w, at(5, 6, 9));
        assert_eq!((b.min, b.max), (IVec3::new(4, 6, 8), IVec3::new(5, 7, 9)));
        assert_eq!(brush(&w, at(4, 7, 8)), b, "every block of a 1 m cell gives that cell");
        let wall = Tool { kind: Kind::Box, single: false, height: 8 }.shape(&w, at(5, 6, 9), at(14, 6, 13), false).unwrap();
        assert_eq!((wall.min, wall.max), (IVec3::new(4, 6, 8), IVec3::new(15, 7, 13)));
        let one = Tool { kind: Kind::Box, single: true, height: 8 };
        assert_eq!(one.shape(&w, at(5, 6, 9), at(5, 6, 9), true).unwrap(), Shape::one(at(5, 6, 9)));
        let tower = Tool { kind: Kind::Cylinder, single: false, height: 8 };
        // centred on the press, the drag is the radius whichever way it goes
        let up = tower.shape(&w, at(20, 20, 10), at(24, 21, 10), false).unwrap();
        assert_eq!((up.min, up.max, up.kind), (IVec3::new(16, 16, 10), IVec3::new(25, 25, 17), Kind::Cylinder));
        let down = tower.shape(&w, at(20, 20, 10), at(20, 16, 10), true).unwrap();
        assert_eq!((down.min, down.max), (IVec3::new(16, 16, 4), IVec3::new(25, 25, 11)), "a dug shaft goes down");
        let thin = Tool { single: true, ..tower }.shape(&w, at(20, 20, 10), at(17, 20, 10), false).unwrap();
        assert_eq!((thin.min, thin.max), (IVec3::new(17, 17, 10), IVec3::new(23, 23, 17)), "radius 3 around one block");
        assert!(tower.shape(&w, at(20, 20, 10), Block { face: 3, ..at(20, 20, 10) }, false).is_none());
    }

    #[test]
    fn aim_finds_the_ground_and_the_cell_before_it() {
        let w = World::new(256, 32, 1);
        let ground = w.bodies[0].centre + glam::DVec3::Z * w.bodies[0].height(glam::DVec3::Z);
        let (hit, before) = aim(&w, ground + glam::DVec3::Z * 1.6, -glam::DVec3::Z, 8.0).unwrap();
        assert!(BLOCKS.solid(w.block(hit)) && !BLOCKS.solid(w.block(before)));
        assert_eq!((hit.pos.x, hit.pos.y, hit.pos.z + 1), (before.pos.x, before.pos.y, before.pos.z));
        assert!(aim(&w, ground + glam::DVec3::Z * 1.6, glam::DVec3::Z, 8.0).is_none(), "nothing in the sky");
    }

    /// ADR 0117 (review): a torch is aimed at by its cell, so a click breaks it and the cell before it takes a
    /// place; the ray does not go on to the ground behind it.
    #[test]
    fn a_torch_is_aimed_at_not_through() {
        let mut w = World::new(256, 32, 1);
        let ground = w.bodies[0].centre + glam::DVec3::Z * w.bodies[0].height(glam::DVec3::Z);
        let eye = ground + glam::DVec3::Z * 1.6;
        let (floor, before) = aim(&w, eye, -glam::DVec3::Z, 8.0).unwrap();
        w.set_block(before, BLOCKS.id("torch"));
        let (hit, front) = aim(&w, eye, -glam::DVec3::Z, 8.0).unwrap();
        assert_eq!(hit, before, "the torch, not the floor {floor:?} under it");
        assert_eq!(front.pos, before.pos + IVec3::Z, "the cell over it takes a place");
    }

    /// Buried to the eyes (sand fallen on the head, ADR 0079): the block the eye is in is the one aimed at, so
    /// a buried player can dig out, whichever way they look.
    #[test]
    fn an_eye_inside_a_block_aims_at_that_block() {
        let mut w = World::new(256, 32, 1);
        let ground = w.bodies[0].centre + glam::DVec3::Z * w.bodies[0].height(glam::DVec3::Z);
        let eye = ground + glam::DVec3::Z * 1.6;
        let head = w.block_at(eye);
        w.set_block(head, BLOCKS.id("sand"));
        for dir in [glam::DVec3::Z, -glam::DVec3::Z, glam::DVec3::X] {
            assert_eq!(aim(&w, eye, dir, 8.0).map(|a| a.0), Some(head), "looking {dir}");
        }
    }

    /// Snow short of a block (ADR 0189) stops the aim at its top, not the ground past it: the block it lies on
    /// is aimed at (a dig takes the snow), the snow's cell takes a place (bug 2026-11-25_20-15-39).
    #[test]
    fn snow_in_eighths_is_aimed_at_by_its_top() {
        let mut w = World::new(256, 32, 1);
        let g = surface(&w);
        let at = |dx: i32, dz: i32| Block { pos: g.pos + IVec3::new(dx, 0, dz), ..g };
        for dx in -7..=4 {
            for dy in -2..=2 {
                for dz in 0..=4 {
                    w.set_block(Block { pos: g.pos + IVec3::new(dx, dy, dz), ..g }, if dz == 0 { 3 } else { AIR });
                }
            }
        }
        let snow = crate::snow::Seen { z: g.pos.z + 1, top: 0.5, eighths: 4, block: BLOCKS.id("snow") };
        let eye = w.block_centre(at(-5, 2));
        let up = (w.block_centre(at(0, 1)) - w.block_centre(g)).normalize();
        // a shallow look into the snow's lower half: past it the floor one column on
        let dir = (w.block_centre(at(0, 1)) - up * 0.25 - eye).normalize();
        assert_eq!(aim(&w, eye, dir, 8.0).map(|a| a.0), Some(at(1, 0)), "no snow: the floor past it");
        w.snow.apply(&[(World::col(g), Some(snow))]);
        assert_eq!(aim(&w, eye, dir, 8.0), Some((g, at(0, 1))), "the snow's top");
        // over its top the ray goes on
        let over = (w.block_centre(at(0, 1)) + up * 0.2 - eye).normalize();
        assert_ne!(aim(&w, eye, over, 8.0).map(|a| a.0), Some(g));
    }

    /// The block just under the surface at the planet's +z pole.
    fn surface(w: &World) -> Block {
        let b = &w.bodies[0];
        w.block_at(b.centre + glam::DVec3::Z * (b.height(glam::DVec3::Z) - 0.25))
    }
}
