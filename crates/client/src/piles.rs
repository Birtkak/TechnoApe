//! The piles on the ground (ADR 0074, 0082, 0114): each stack drawn as the model of its item's or block's name
//! when one is loaded, lying at its place in the cell; else as the small cube of what it looks like.
use crate::app::App;
use crate::fx::{self, FxGpu};
use engine::items::{Slot, ITEMS, ITEM_BASE};
use engine::world::{Block, World};
use glam::{DVec3, Vec3};

/// Piles farther than this are not drawn: a quarter-metre cube is a few pixels there.
pub(crate) const PILE_DRAWN: f64 = 64.0;

/// A block lying in a pile: its edge in cells (about metres).
const BLOCK_M: f32 = 0.2;

/// A block still to place, its edge of a whole block's: smaller, so it is told from one that stands.
const PLAN_SIZE: f32 = 0.8;

/// A stack drawn as a model (`Models::frame`): model name, whether an item (a tool lies flat), its floor place in its
/// body's frame, the cell's up and ground axes, and its turn about up (radians).
#[derive(Clone, Debug, PartialEq)]
pub struct Lying {
    /// (borrowed for a model block's name, made for a stack's)
    pub name: std::borrow::Cow<'static, str>,
    pub item: bool,
    /// A tool (its item row has `tool`): it lies larger (`models::TOOL_LYING`), in the middle of its quarter.
    pub tool: bool,
    pub body: u16,
    /// From its body's centre (in doubles: a ship's parts between two planets are far from any).
    pub p: glam::DVec3,
    pub axes: [Vec3; 3],
    pub turn: f32,
    /// Its scale's share kept (at most 1): shrunk so its footprint stays inside its cell however it is turned.
    pub fit: f32,
    /// The sides its model is joined on (`models::shows`), where it stands among others: a tank in a ship under way.
    pub joined: Option<u8>,
    /// What it shows, a dial aboard (ADR 0615, `dials`).
    pub shows: Option<crate::dials::Shows>,
}

/// Piles within `PILE_DRAWN` of `me`: stacks naming a model (`footprint`) drawn as models, others as cubes of their
/// look among the particles, each with a contact shadow (`shade`). Up to four stacks a cell, each at its own corner,
/// turned by the cell's hash, so a pile looks the same each frame.
pub(crate) fn lay(world: &World, piles: &std::collections::HashMap<Block, Vec<Slot>>, me: DVec3, footprint: &dyn Fn(&str, bool, bool) -> Option<f32>) -> (Vec<Lying>, Vec<FxGpu>, Vec<FxGpu>) {
    let (mut models, mut still, mut shades) = (Vec::new(), Vec::new(), Vec::new());
    for (b, slots) in piles {
        if world.block_centre(*b).distance(me) > PILE_DRAWN {
            continue;
        }
        // (a sign's text, told as a pile's slots, is drawn by `written`)
        if engine::blocks::BLOCKS.get(world.block(*b)).is_some_and(|d| d.sign.is_some()) {
            continue;
        }
        let at = fx::At::floor_of(world, *b);
        // a holder's (ADR 0419, family 3): each stack at its row's place, turned with the block, no pile's shadow
        if let Some(d) = engine::blocks::BLOCKS.get(world.block(*b)).filter(|d| !d.shows.is_empty()) {
            for (k, s) in slots.iter().enumerate().filter_map(|(k, s)| Some((k, (*s)?))).filter(|(k, _)| *k < d.shows.len()) {
                let [x, y, z, scale] = d.shows[k];
                // (the model's z is the grid's i, its x the grid's j)
                let q = crate::models::turned(d.turn).transform_point3(Vec3::new(x, y, z));
                let name = crate::models::stack_name(s);
                let tool = engine::items::tool(Some(s)).is_some();
                if footprint(&name, s.item >= ITEM_BASE, tool).is_some() {
                    let p = at.p + at.axes[0] * q.y * 2.0 * at.half.x + at.axes[1] * (q.z - 0.5) * 2.0 * at.half.y + at.axes[2] * (q.x - 0.5) * 2.0 * at.half.z;
                    let turn = (d.turn as f32 + k as f32 * 0.08) * std::f32::consts::FRAC_PI_2;
                    models.push(Lying { name: name.to_string().into(), item: s.item >= ITEM_BASE, tool, body: b.body, p: p.as_dvec3(), axes: at.axes, turn, fit: scale, joined: None, shows: None });
                } else {
                    let info = fx::block_bits(ITEMS.look(s.item)) | fx::look_bits(fx::Look::Block as u32) | 1 << 19;
                    let (a, code) = fx::cell_code(fx::gpu_cell(world, *b));
                    let size = BLOCK_M * scale;
                    still.push(FxGpu { p: [q.z - 0.5, q.x - 0.5, q.y - 0.5 + size / 2.0], size, info, angle: 0.0, a, b: code, body: fx::slot_word(b.body) });
                }
            }
            continue;
        }
        // no shadow over air (dug out from under it), on a see-through floor (glass, leaves) or under water
        let below = world.block(Block { pos: b.pos - glam::IVec3::Z, ..*b });
        let solid = engine::blocks::BLOCKS.opaque(below) && engine::blocks::BLOCKS.solid(below);
        // asked a few centimetres up: the floor itself is the top of the block below, which holds no water
        let dry = world.water_surface(world.bodies[b.body as usize].centre + (at.p + at.axes[0] * 0.05).as_dvec3()).is_none_or(|s| s <= at.p.length() as f64 + 1e-3);
        // a liquid in the cell, its surface over the floor (m) and its density: a stack lighter floats on it (ADR 0336)
        let wet = world.fluid_surface(world.bodies[b.body as usize].centre + (at.p + at.axes[0] * 0.01).as_dvec3()).map(|(r, k)| ((r - at.p.length() as f64).clamp(0.0, 2.0 * at.half.x as f64) as f32, engine::fluids::FLUIDS.now().get(k).density as f64));
        // each stack's footprint on the floor, in metres from the cell's middle: one shadow round them all
        let mut feet: Vec<((f32, f32), f32)> = Vec::new();
        let seed = b.pos.x as u32 ^ (b.pos.y as u32).rotate_left(11) ^ (fx::gpu_cell(world, *b).pos.z as u32).rotate_left(22);
        for (k, s) in slots.iter().enumerate().filter_map(|(k, s)| Some((k, (*s)?))) {
            let side = [(-0.15, -0.15), (0.15, 0.1), (-0.1, 0.17), (0.17, -0.15)][k % 4];
            let tool = engine::items::tool(Some(s)).is_some();
            // a tool lies twice its size (`TOOL_LYING`): in its quarter's middle
            let side = if tool { (0.25f32.copysign(side.0), 0.25f32.copysign(side.1)) } else { side };
            // in cells, as the cubes are placed: a cell is 0.7 to 1 m across by where it is on its face
            let off = (side.0 * 2.0 * at.half.y, side.1 * 2.0 * at.half.z);
            let lift = wet.filter(|w| engine::recipes::density_of(s.item) < w.1).map_or(0.0, |w| w.0);
            // never out of the top of its cell (a flooded cell under a ceiling): a model 0.1 m under it at most
            let lift = lift.min(2.0 * at.half.x - 0.1);
            let floor = at.p + at.axes[0] * lift + at.axes[1] * off.0 + at.axes[2] * off.1;
            let name = crate::models::stack_name(s);
            if let Some(half) = footprint(&name, s.item >= ITEM_BASE, tool) {
                // shrunk so that turned any way its footprint stays inside its cell (a long tool, a narrow cell)
                let fit = ((at.half.y - off.0.abs()).min(at.half.z - off.1.abs()) / half).min(1.0);
                feet.push((off, half * fit));
                let turn = (seed.wrapping_mul(2654435761) >> 8) as f32 / (1 << 24) as f32 * std::f32::consts::TAU + k as f32 * 1.9;
                models.push(Lying { name: name.to_string().into(), item: s.item >= ITEM_BASE, tool, body: b.body, p: floor.as_dvec3(), axes: at.axes, turn, fit, joined: None, shows: None });
                continue;
            }
            // the block's own cell look (its painting, as the world draws it) shrunk about the cell's middle, moved
            // in cells (bit 19, as a glide) to its corner and down onto the floor
            let info = fx::block_bits(ITEMS.look(s.item)) | fx::look_bits(fx::Look::Block as u32) | 1 << 19;
            let (a, code) = fx::cell_code(fx::gpu_cell(world, *b));
            still.push(FxGpu { p: [side.0, side.1, (BLOCK_M / 2.0 - 0.5 + lift / (2.0 * at.half.x)).min(0.5 - BLOCK_M / 2.0)], size: BLOCK_M, info, angle: 0.0, a, b: code, body: fx::slot_word(b.body) });
            feet.push((off, BLOCK_M * std::f32::consts::FRAC_1_SQRT_2 * 2.0 * at.half.y.max(at.half.z)));
        }
        if !feet.is_empty() {
            let lo = feet.iter().fold((f32::MAX, f32::MAX), |m, ((x, y), h)| (m.0.min(x - h), m.1.min(y - h)));
            let hi = feet.iter().fold((f32::MIN, f32::MIN), |m, ((x, y), h)| (m.0.max(x + h), m.1.max(y + h)));
            let mid = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
            let half = feet.iter().map(|((x, y), h)| (x - mid.0).hypot(y - mid.1) + h).fold(0.0, f32::max);
            shades.extend(shade(&at, mid, half, solid && dry));
        }
    }
    (models, still, shades)
}

/// The blocks still to place of a machine's plan (ADR 0455), each whole and seen through in its empty cell, `PLAN_SIZE` of a block: a model's as
/// its model (`scale`: the one it lies in a pile at), any other as a cube of its look.
pub(crate) fn planned(world: &World, plan: &[(Block, u16, engine::multiblocks::Holds)], scale: &dyn Fn(&str) -> Option<f32>) -> (Vec<Lying>, Vec<FxGpu>) {
    let (mut models, mut cubes) = (Vec::new(), Vec::new());
    for &(b, m, _) in plan.iter().filter(|c| c.2 == engine::multiblocks::Holds::Nothing) {
        let Some(d) = engine::blocks::BLOCKS.get(m) else { continue };
        if let Some((name, s)) = d.model.as_deref().and_then(|n| Some((n, scale(n)?))) {
            let at = fx::At::floor_of(world, b);
            let p = at.p + at.axes[0] * at.half.x * (1.0 - PLAN_SIZE);
            models.push(Lying { name: name.to_string().into(), item: false, tool: false, body: b.body, p: p.as_dvec3(), axes: at.axes, turn: (d.turn as f32 + 1.0) * std::f32::consts::FRAC_PI_2, fit: PLAN_SIZE / s, joined: None, shows: None }); // (the model's z is the grid's i)
            continue;
        }
        let info = fx::block_bits(m) | fx::look_bits(fx::Look::Block as u32) | 1 << 19;
        let (a, code) = fx::cell_code(fx::gpu_cell(world, b));
        cubes.push(FxGpu { p: [0.0; 3], size: PLAN_SIZE, info, angle: 0.0, a, b: code, body: fx::slot_word(b.body) });
    }
    (models, cubes)
}

/// The nearest pile within `reach` of `me`: one lying on the ground, never what a holder shows under its own cell
/// (ADR 0419, family 3: that is told as a pile's slots, and is no pile to open).
pub(crate) fn nearest(world: &World, piles: &std::collections::HashMap<Block, Vec<Slot>>, me: DVec3, reach: f64) -> Option<Block> {
    let lying = |b: &&Block| engine::blocks::BLOCKS.get(world.block(**b)).is_none_or(|d| d.shows.is_empty() && d.sign.is_none());
    piles.keys().filter(lying).map(|b| (world.block_centre(*b).distance(me), *b)).filter(|(d, _)| *d <= reach).min_by(|a, b| a.0.total_cmp(&b.0)).map(|p| p.1)
}

/// How much larger than a full board's its letters stand at the most.
const SIGN_BIG: f64 = 2.5;

/// Sign text in cell `b` as the eye sees it (ADR 0419, family 4): each character's square (lower left, upper right,
/// world) on the board's face toward `eye`; as large as the words let it, and centred on the board; nothing from behind unwritten backs.
pub(crate) fn written(world: &World, b: Block, slots: &[Slot], eye: DVec3) -> Vec<(char, DVec3, DVec3)> {
    let Some((d, [x, y, z, width, thick])) = engine::blocks::BLOCKS.get(world.block(b)).and_then(|d| Some((d, d.sign?))) else { return Vec::new() };
    let c = world.block_centre(b);
    let axis = |v: glam::IVec3| world.block_centre(Block { pos: b.pos + v, ..b }) - c;
    let (up, ai, aj) = (axis(glam::IVec3::Z), axis(glam::IVec3::X), axis(glam::IVec3::Y));
    // (the model's z is the grid's i, its x the grid's j; its floor's middle half a cell under the cell's)
    let turn = crate::models::turned(d.turn);
    let place = |q: Vec3| c + up * (q.y as f64 - 0.5) + ai * (q.z as f64 - 0.5) + aj * (q.x as f64 - 0.5);
    let dir = |v: Vec3| (ai * v.z as f64 + aj * v.x as f64).normalize();
    let front = (place(turn.transform_point3(Vec3::new(x, y, z))), dir(turn.transform_vector3(Vec3::NEG_Z)));
    let back = (place(turn.transform_point3(Vec3::new(x, y, z + thick))), -front.1);
    let Some((mid, n)) = [Some(front), (thick > 0.0).then_some(back)].into_iter().flatten().find(|(p, n)| (eye - *p).dot(*n) > 0.0) else { return Vec::new() };
    let (up, right) = (up.normalize(), up.normalize().cross(n));
    // a character's square and its step, a line's height: the HUD font's 8 pixels, `ADV` on, 10 a line
    // (few words stand larger, up to `SIGN_BIG` times: one alone stood tiny at the board's top)
    let lines = engine::signs::read(slots);
    let used = |l: &String| !l.trim().is_empty();
    let Some(first) = lines.iter().position(used) else { return Vec::new() };
    let lines = &lines[first..=lines.iter().rposition(used).unwrap_or(first)];
    let long = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1);
    let (wide, high) = (engine::signs::WIDTH as f64 / (long + 1) as f64, engine::signs::LINES as f64 / lines.len() as f64);
    let step = width as f64 / engine::signs::WIDTH as f64 * wide.min(high).clamp(1.0, SIGN_BIG);
    let (size, line) = (step * 8.0 / crate::hud::ADV as f64, step * 10.0 / crate::hud::ADV as f64);
    let mut out = Vec::new();
    for (r, l) in lines.iter().enumerate() {
        let top = mid + up * ((lines.len() as f64 / 2.0 - r as f64) * line - (line - size) / 2.0) + n * 0.004;
        let left = -(l.chars().count() as f64 * step) / 2.0;
        out.extend(l.chars().enumerate().filter(|(_, ch)| *ch != ' ').map(|(k, ch)| {
            let a = top + right * (left + k as f64 * step) - up * size;
            (ch, a, a + right * size + up * size)
        }));
    }
    out
}

/// The ground's texels a metre: a contact shadow steps in them, as the shadows do (ADR 0108).
const TEXELS: f32 = 32.0;

/// A contact shadow under a pile whose stacks lie within `half` metres of `off` (metres along the floor's axes
/// from the middle of the floor `at`; ADR 0114 second round): a square `vs_shade` draws flat on the floor, `size`
/// its half width, darkening the albedo under it in rings of whole texels (`fs_shade`). One a pile, as shades
/// that overlapped would multiply darker. Its middle on the ground's texel grid, its half width the footprint's
/// and a little more in whole texels, held inside its cell (so it never hangs over a step); None where the floor
/// is not solid, is see-through or under water (`open` false).
pub(crate) fn shade(at: &fx::At, off: (f32, f32), half: f32, open: bool) -> Option<FxGpu> {
    let snap = |v: f32| (v * TEXELS).round() / TEXELS;
    let (hy, hz) = (at.half.y, at.half.z);
    let (x, y) = (snap(off.0.clamp(-0.9 * hy, 0.9 * hy)), snap(off.1.clamp(-0.9 * hz, 0.9 * hz)));
    let r = ((half * 1.15 * TEXELS).ceil() + 1.0) / TEXELS;
    let r = r.min(((hy - x.abs()).min(hz - y.abs()) * TEXELS).floor() / TEXELS);
    let p = at.p + at.axes[1] * x + at.axes[2] * y;
    (open && r > 0.0).then(|| FxGpu { p: p.to_array(), size: r, info: 0, angle: 0.0, a: fx::pack_dir(at.axes[1]), b: 0, body: fx::slot_word(at.body) })
}

/// Slabs of snow, ice or rock in eighths farther than this are not laid (the live snow's square is 33 columns).
const SLAB_DRAWN: f64 = 48.0;
/// Laid again when the player has moved this far from where they were laid.
const SLAB_MOVE: f64 = 8.0;
/// Ice's slab stands this much (cells) over its water's top, so the two surfaces never fight.
const ICE_LIFT: f32 = 0.004;

/// Every column's eighths within `SLAB_DRAWN` of `me` as a slab (ADR 0189): its block's own cell look, moved in
/// cells (bit 19) and squashed to its height (`angle`, `vs_fx`): snow's from its cell's floor, ice's down from its
/// water's top. Laid once a change or a move of `SLAB_MOVE`, not each frame.
pub(crate) fn slabs(world: &World, me: DVec3) -> Vec<FxGpu> {
    let mut out = Vec::new();
    for (c, s) in &world.snow.seen {
        let b = Block { body: c.body(), face: c.face(), pos: glam::IVec3::new(c.i(), c.j(), s.z) };
        if (c.body() as usize) >= world.bodies.len() || world.block_centre(b).distance(me) > SLAB_DRAWN {
            continue;
        }
        let h = s.eighths as f32 / 8.0;
        let mid = s.top - h / 2.0 + if s.top > h { ICE_LIFT } else { 0.0 };
        let info = fx::block_bits(s.block) | fx::look_bits(fx::Look::Block as u32) | 1 << 19;
        let (a, code) = fx::cell_code(fx::gpu_cell(world, b));
        out.push(FxGpu { p: [0.0, 0.0, mid - 0.5], size: 1.0, info, angle: h, a, b: code, body: fx::slot_word(b.body) });
    }
    out
}

impl App {
    /// This frame's piles: the models to `Models::frame`, the cubes laid among the particles.
    pub(crate) fn lay_piles(&mut self) {
        if self.slabs_at.is_none_or(|p| p.distance(self.view_at()) > SLAB_MOVE) {
            self.slabs = slabs(&self.world, self.view_at());
            self.slabs_at = Some(self.view_at());
        }
        self.fx.lay(self.slabs.iter().copied());
        let models = &self.models;
        let (mut lying, still, shades) = lay(&self.world, &self.piles, self.view_at(), &|n, item, tool| models.lying_half(n, item, tool));
        // and the loose stacks (ADR 0341)
        let (loose, cubes) = crate::rigid::loose(&self.world, &self.rigid, self.view_at(), self.posed_at, &|n, item, tool| models.lying_half(n, item, tool));
        lying.extend(loose);
        // and what lies on the conveyors
        let (belted, things) = crate::rigid::belted(&self.world, self.view_at(), &|n, item, tool| models.lying_half(n, item, tool));
        lying.extend(belted);
        // and the model blocks of the bodies (a windmill turning)
        lying.extend(crate::rigid::modelled(&self.world, &self.rigid, self.view_at(), self.posed_at, self.scoped(), &|n| models.lying_scale(n)));
        let (wanted, want_cubes) = planned(&self.world, &self.ghost_plan, &|n| models.lying_scale(n));
        // and the flying robots, and what is laid out for them
        let (robots, robot_cubes) = self.robots_shown();
        lying.extend(robots);
        let (laid_out, laid_cubes) = self.robot_plans();
        // and the ships the yards' cranes build
        let (at_yards, loads, ships) = self.slips_shown();
        lying.extend(at_yards);
        self.models.piles = lying;
        self.models.planned = wanted.into_iter().chain(laid_out).collect();
        self.fx.lay(still);
        self.fx.lay(cubes);
        self.fx.lay(things);
        self.fx.lay(robot_cubes);
        self.fx.lay(loads);
        // (after what is solid, before the shadows: seen through, drawn over the finished frame)
        self.fx.ghosts = want_cubes.len() + laid_cubes.len() + ships.len();
        self.fx.lay(want_cubes);
        self.fx.lay(laid_cubes);
        self.fx.lay(ships);
        // this player's prints (ADR 0266) are contact shadows too
        let mut shades = shades;
        let body = self.world.frame_at(self.me.pos);
        if let Some(b) = self.world.bodies.get(body) {
            shades.extend(self.prints.shades(&self.world, body, (self.me.pos - b.centre).as_vec3()));
        }
        // last in the buffer: `vs_shade` draws them after the particles (frame.rs)
        self.fx.shades = shades.len();
        self.fx.lay(shades);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::items::Stack;

    fn pile(has: &[&str], me_off: f64) -> (Vec<Lying>, Vec<FxGpu>) {
        let w = World::new(768, 256, 1);
        let b = w.air_over_ground(0, w.bodies[0].spawn);
        let id = |n: &str| ITEMS.named(n).unwrap_or_else(|| panic!("no {n}"));
        let slots = vec![Some(Stack::new(id("flint axe"), 1)), Some(Stack::new(id("granite"), 3)), None, Some(Stack::new(id("flint"), 2))];
        let piles = [(b, slots)].into_iter().collect();
        let me = w.block_centre(b) + (w.block_centre(b) - w.bodies[0].centre).normalize().any_orthonormal_vector() * me_off;
        let (m, c, _) = lay(&w, &piles, me, &|n, _, _| has.contains(&n).then_some(0.1));
        (m, c)
    }

    /// ADR 0114 second round: a contact shadow sits on the texel grid, a little larger than the footprint in
    /// whole texels, inside its cell, and is not made on a see-through floor or under water.
    #[test]
    fn a_contact_shadow_is_snapped_sized_and_kept_in_its_cell() {
        let w = World::new(768, 256, 1);
        let at = fx::At::floor_of(&w, w.air_over_ground(0, w.bodies[0].spawn));
        for (off, half) in [((0.0, 0.0), 0.1), ((-0.153, 0.171), 0.12), ((0.25, -0.25), 0.24), ((0.4, 0.4), 0.3)] {
            let s = shade(&at, off, half, true).expect("a shadow on open ground");
            let d = Vec3::from(s.p) - at.p;
            let (x, y) = (d.dot(at.axes[1]), d.dot(at.axes[2]));
            assert!(d.dot(at.axes[0]).abs() < 1e-4, "on the floor: {d}");
            for v in [x, y, s.size] {
                assert!((v * TEXELS - (v * TEXELS).round()).abs() < 1e-3, "{v} on the texel grid");
            }
            assert!(x.abs() + s.size <= at.half.y + 1e-4 && y.abs() + s.size <= at.half.z + 1e-4, "inside its cell: {x} {y} {}", s.size);
            if off.0.abs() + half * 1.1 < 0.45 {
                assert!(s.size >= half * 1.1, "{} round a footprint of {half}", s.size);
            }
            assert_eq!(s.info >> 8 & 15, at.body as u32);
        }
        assert_eq!(shade(&at, (0.0, 0.0), 0.1, false), None, "none on glass or in water");
    }

    /// ADR 0114 review: via `lay`, a pile on solid opaque dry ground gets one contact shadow for all its stacks; none
    /// over air, glass, leaves or under water.
    #[test]
    fn a_pile_shades_only_solid_dry_opaque_ground_once() {
        use engine::blocks::{AIR, BLOCKS};
        use engine::liquid::{Ground, OPEN, U};
        let id = |n: &str| ITEMS.named(n).unwrap();
        let slots = vec![Some(Stack::new(id("flint axe"), 1)), Some(Stack::new(id("granite"), 3)), Some(Stack::new(id("flint"), 2)), Some(Stack::new(id("granite"), 1))];
        let shades = |under: Option<u16>, wet: bool| {
            let mut w = World::new(768, 256, 1);
            let b = w.air_over_ground(0, w.bodies[0].spawn);
            if let Some(m) = under {
                w.set_block(Block { pos: b.pos - glam::IVec3::Z, ..b }, m);
            }
            if wet {
                let floor = w.ground().gaps(World::col(b)).last().unwrap().0;
                w.water.set_column(&(World::col(b), vec![(floor, OPEN, U)]));
            }
            let piles = [(b, slots.clone())].into_iter().collect();
            lay(&w, &piles, w.block_centre(b), &|n, _, _| ["flint axe", "flint"].contains(&n).then_some(0.2)).2
        };
        for (what, under, wet) in [("air", Some(AIR), false), ("glass", Some(BLOCKS.id("glass")), false), ("leaves", Some(BLOCKS.id("broadleaf leaves")), false), ("water", None, true)] {
            assert!(shades(under, wet).is_empty(), "none over {what}");
        }
        assert_eq!(shades(None, false).len(), 1, "one shade for the pile's four stacks");
    }

    /// ADR 0114 review: a footprint past its cell (a long tool) is shrunk to fit, any turn, and its shadow follows.
    #[test]
    fn a_long_tool_shrinks_to_fit_its_cell() {
        let w = World::new(768, 256, 1);
        let b = w.air_over_ground(0, w.bodies[0].spawn);
        let at = fx::At::floor_of(&w, b);
        let slots = vec![Some(Stack::new(ITEMS.named("flint axe").unwrap(), 1))];
        let piles = [(b, slots)].into_iter().collect();
        let (long, footprint) = (0.8, |_: &str, _, _| Some(0.8));
        let (m, _, s) = lay(&w, &piles, w.block_centre(b), &footprint);
        let d = m[0].p.as_vec3() - at.p;
        let (x, y) = (d.dot(at.axes[1]).abs(), d.dot(at.axes[2]).abs());
        let half = long * m[0].fit;
        assert!(m[0].fit < 1.0 && x + half <= at.half.y + 1e-4 && y + half <= at.half.z + 1e-4, "inside its cell: fit {} at {x} {y}", m[0].fit);
        assert!(s[0].size <= ((half * 1.15 * TEXELS).ceil() + 1.0) / TEXELS + 1e-4, "its shadow the shrunk footprint's: {}", s[0].size);
    }

    /// ADR 0114: a stack whose item has a loaded model lies as that model, the rest are cubes; the same pile is
    /// turned the same each time; past `PILE_DRAWN` nothing; a model not loaded falls back to the cube.
    #[test]
    fn a_pile_draws_its_models_and_cubes_for_the_rest() {
        let (models, cubes) = pile(&["flint axe", "flint"], 1.0);
        assert_eq!(models.iter().map(|m| (&*m.name, m.item, m.tool)).collect::<Vec<_>>(), [("flint axe", true, true), ("flint", true, false)]);
        assert_eq!(cubes.len(), 1, "granite: a block's look is its cube");
        assert_eq!(cubes[0].info & fx::BLOCK_BITS, fx::block_bits(ITEMS.look(ITEMS.named("granite").unwrap())));
        // drawn as the block's own cell look (its painting, as the world has it; ADR 0114 second round), 0.2 m,
        // resting on the cell's floor: `p` its offset in cells (bit 19, as a glide's), its middle 0.1 over the floor
        assert_eq!((cubes[0].info >> 12) & 3, fx::Look::Block as u32, "the block's cell look, not a debris cube");
        assert_eq!(cubes[0].info >> 19 & 1, 1, "p is an offset in cells");
        assert_eq!(cubes[0].size, 0.2);
        assert!((cubes[0].p[2] - (cubes[0].size / 2.0 - 0.5)).abs() < 1e-6, "on the floor: {:?}", cubes[0].p);
        assert!(cubes[0].p[0].abs() < 0.5 - 0.1 && cubes[0].p[1].abs() < 0.5 - 0.1, "inside its cell: {:?}", cubes[0].p);
        assert_ne!(models[0].p, models[1].p, "apart in the cell");
        assert_ne!(models[0].turn, models[1].turn);
        assert_eq!(pile(&["flint axe", "flint"], 1.0).0, models, "the same every frame");
        let (far, far_cubes) = pile(&["flint axe", "flint"], 70.0);
        assert!(far.is_empty() && far_cubes.is_empty(), "past 64 m nothing");
        let (one, cubes) = pile(&["flint axe"], 1.0);
        assert_eq!((one.len(), cubes.len()), (1, 2), "flint without its model is a cube");
    }

    /// ADR 0336: in a cell half full of water a log floats at the water's surface, an iron ingot lies on the floor.
    #[test]
    fn a_floating_stack_is_drawn_at_the_surface() {
        let mut w = World::new(768, 256, 1);
        let b = w.air_over_ground(0, w.bodies[0].spawn);
        {
            let engine::world::World { bodies, edits, water, time, .. } = &mut w;
            let g = engine::world::Solid::at(bodies, edits, *time);
            assert!(water.pour(&g, World::col(b), b.pos.z, engine::liquid::U / 2));
        }
        let slots = vec![Some(Stack::new(engine::blocks::BLOCKS.id("log"), 1)), Some(Stack::new(ITEMS.named("iron ingot").unwrap(), 1))];
        let piles = [(b, slots)].into_iter().collect();
        let (_, cubes, _) = lay(&w, &piles, w.block_centre(b), &|_, _, _| None);
        let floor = cubes[1].size / 2.0 - 0.5;
        assert!((cubes[1].p[2] - floor).abs() < 1e-6, "iron on the floor: {:?}", cubes[1].p);
        assert!((cubes[0].p[2] - floor - 0.5).abs() < 0.05, "the log half a cell up, at the surface: {:?}", cubes[0].p);
    }

    /// The review of family 3: the pile panel is the nearest lying pile's, not a nearer holder's.
    #[test]
    fn a_holder_is_no_pile_to_open() {
        let mut w = World::new(768, 256, 1);
        let b = w.air_over_ground(0, w.bodies[0].spawn);
        let far = Block { pos: b.pos + glam::IVec3::new(2, 0, 0), ..b };
        let stick = Some(Stack::new(ITEMS.named("stick").unwrap(), 1));
        let piles: std::collections::HashMap<Block, Vec<Slot>> = [(b, vec![stick]), (far, vec![stick])].into_iter().collect();
        assert_eq!(nearest(&w, &piles, w.block_centre(b), 4.0), Some(b));
        w.set_block(b, engine::blocks::BLOCKS.id("wall shelf"));
        assert_eq!(nearest(&w, &piles, w.block_centre(b), 4.0), Some(far));
        assert_eq!(nearest(&w, &piles, w.block_centre(b), 0.5), None);
    }

    /// Family 4: a sign's text is on its board's face toward the eye, turned with the sign, read left to right,
    /// the lines one under the other; a wall sign has no back; a sign is no pile to draw or open.
    #[test]
    fn a_signs_text_is_on_the_face_toward_the_eye() {
        let mut w = World::new(768, 256, 1);
        let b = w.air_over_ground(0, w.bodies[0].spawn);
        let id = |n: &str| engine::blocks::BLOCKS.id(n);
        let slots = engine::signs::slots(id("wooden sign"), &engine::signs::lines("AB|C"));
        let c = w.block_centre(b);
        let axis = |v: glam::IVec3| (w.block_centre(Block { pos: b.pos + v, ..b }) - c).normalize();
        let (up, ai, aj) = (axis(glam::IVec3::Z), axis(glam::IVec3::X), axis(glam::IVec3::Y));
        assert!(written(&w, b, &slots, c - ai * 3.0).is_empty(), "no sign there");
        for (name, from) in [("wooden sign", -ai), ("wooden sign 1", -aj), ("wooden sign 2", ai), ("wooden sign 3", aj), ("wooden sign", ai), ("wall sign", -ai)] {
            w.set_block(b, id(name));
            let eye = c + from * 3.0;
            let t = written(&w, b, &slots, eye);
            assert_eq!(t.iter().map(|g| g.0).collect::<String>(), "ABC", "{name}");
            // seen from the eye: right is up x (toward the eye)
            let right = up.cross(from);
            let (a, bb, cc) = (t[0], t[1], t[2]);
            assert!((a.2 - a.1).dot(right) > 0.01 && (a.2 - a.1).dot(up) > 0.01, "{name}: a square, right way up");
            assert!((bb.1 - a.1).dot(right) > 0.01 && (bb.1 - a.1).dot(up).abs() < 1e-6, "{name}: B right of A");
            assert!((cc.1 - a.1).dot(up) < -0.01, "{name}: C under A");
            // centred across the cell, within it, in front of the board
            let mid = (a.1 + bb.2) / 2.0 - c;
            // (a letter's square is a third wider than its step)
            assert!(mid.dot(right).abs() < 0.02 && t.iter().all(|g| (g.1 - c).dot(right).abs() < 0.5 && (g.2 - c).dot(up).abs() < 0.5), "{name}: {mid:?}");
            // (inside its cell, which is wider than a metre here)
            let half = w.block_centre(Block { pos: b.pos + glam::IVec3::X, ..b }).distance(c) / 2.0;
            assert!(mid.dot(from).abs() < half, "{name}: {mid:?} in {half}");
        }
        // one word stands large in the board's middle, wherever it was written; a full board keeps its size, inside its width
        w.set_block(b, id("wall sign"));
        let tall = |text: &str| {
            let t = written(&w, b, &engine::signs::slots(id("wall sign"), &engine::signs::lines(text)), c - ai * 3.0);
            let (lo, hi) = t.iter().fold((f64::MAX, f64::MIN), |(lo, hi), g| (lo.min((g.1 - c).dot(up)), hi.max((g.2 - c).dot(up))));
            let wide = t.iter().map(|g| (g.1 - c).dot(up.cross(-ai)).abs().max((g.2 - c).dot(up.cross(-ai)).abs())).fold(0.0, f64::max);
            ((lo + hi) / 2.0, (t[0].2 - t[0].1).dot(up), wide)
        };
        let (one, low, full) = (tall("Parts"), tall("|||Parts"), tall("ABCDEFGHIJKLMNOP|b|c|d"));
        assert!((one.0 - low.0).abs() < 1e-6 && (one.0 - full.0).abs() < 0.01, "in the middle: {one:?} {low:?} {full:?}");
        assert!(one.1 > 2.0 * full.1 && one.2 < 0.4 && full.2 <= 0.42, "large, on the board: {one:?} {full:?}");
        // a wall sign from behind: nothing; a sign's slots are no pile
        assert!(written(&w, b, &slots, c + ai * 3.0).is_empty());
        let piles: std::collections::HashMap<Block, Vec<Slot>> = [(b, slots.clone())].into_iter().collect();
        let (m, cubes, _) = lay(&w, &piles, c, &|_, _, _| Some(0.1));
        assert!(m.is_empty() && cubes.is_empty() && nearest(&w, &piles, c, 4.0).is_none());
    }

    /// Family 3: what a holder holds is drawn at its row's places, turned with it, not in a pile's corners on the
    /// floor, and casts no pile's shadow.
    #[test]
    fn a_holders_stacks_are_drawn_at_its_places() {
        use engine::blocks::BLOCKS;
        let mut w = World::new(768, 256, 1);
        let b = w.air_over_ground(0, w.bodies[0].spawn);
        let stick = ITEMS.named("stick").unwrap();
        let piles: std::collections::HashMap<Block, Vec<Slot>> = [(b, vec![Some(Stack::new(stick, 1)), None, Some(Stack::new(stick, 1))])].into_iter().collect();
        let at = fx::At::floor_of(&w, b);
        let place = |w: &World| {
            let (m, _, shades) = lay(w, &piles, w.block_centre(b), &|_, _, _| Some(0.1));
            assert!(shades.is_empty() || BLOCKS.get(w.block(b)).is_none_or(|d| d.shows.is_empty()));
            m.iter().map(|l| ((l.p.as_vec3() - at.p).dot(at.axes[0]), (l.p.as_vec3() - at.p).dot(at.axes[1]), (l.p.as_vec3() - at.p).dot(at.axes[2]))).collect::<Vec<_>>()
        };
        let lying = place(&w);
        assert!(lying.iter().all(|p| p.0.abs() < 1e-3), "a pile lies on the floor: {lying:?}");
        for turn in ["wall shelf", "wall shelf 1"] {
            let d = BLOCKS.get(BLOCKS.id(turn)).unwrap();
            w.set_block(b, d.id);
            let got = place(&w);
            assert_eq!(got.len(), 2, "{turn}");
            for (k, p) in [0usize, 2].into_iter().zip(&got) {
                // (the model's z is the grid's i, its x the grid's j; turned as the model is)
                let [x, y, z, _] = d.shows[k];
                let q = crate::models::turned(d.turn).transform_point3(Vec3::new(x, y, z));
                assert!(d.turn != 0 || q.distance(Vec3::new(x, y, z)) < 1e-5);
                let want = (q.y * 2.0 * at.half.x, (q.z - 0.5) * 2.0 * at.half.y, (q.x - 0.5) * 2.0 * at.half.z);
                assert!((p.0 - want.0).abs() < 1e-3 && (p.1 - want.1).abs() < 1e-3 && (p.2 - want.2).abs() < 1e-3, "{turn} slot {k}: {p:?} not {want:?}");
            }
        }
    }
}
