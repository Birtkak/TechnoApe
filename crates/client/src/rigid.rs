//! The rigid bodies as drawn (ADR 0226): the server's bodies kept whole (`ToClient::Rigid`), their poses eased from
//! the last tick's to this one's over a tick (a tick late, never a jump), and each block with an open side laid as a
//! cube among the particles: the debris look turned by the body's own turn (bit 14 of its info,
//! shader_sky_fx.wgsl), its block's whole texture on every face.
//! shortcut: particles cast no shadow and are not in the traced scene; a body's own mesh when ships need it.
use crate::app::App;
use crate::fx::{self, FxGpu};
use engine::net::ToClient;
use engine::rigid::Rigid;
use engine::world::World;
use glam::{DQuat, DVec3, IVec3};
use std::collections::BTreeMap;
use std::time::Instant;

/// Bodies farther than this are not drawn, m.
const DRAWN: f64 = 256.0;
/// A block of a body drawn turned by the body (shader_sky_fx.wgsl `vs_fx`, `fx_colour`).
pub(crate) const BODY_BIT: u32 = 1 << 14;

pub(crate) struct Seen {
    pub body: Rigid,
    /// The cells with an open side, the only ones drawn.
    shell: Vec<(IVec3, u16)>,
    was: (DVec3, DQuat),
    at: Instant,
}

impl Seen {
    fn new(mut body: Rigid, now: Instant) -> Seen {
        body.shape();
        let mut shell = Vec::new();
        for z in 0..body.dims.z {
            for y in 0..body.dims.y {
                for x in 0..body.dims.x {
                    let c = IVec3::new(x, y, z);
                    let m = body.cell(c);
                    let open = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z].iter().any(|&d| !engine::blocks::BLOCKS.opaque(body.cell(c + d)));
                    if m != engine::blocks::AIR && open {
                        shell.push((c, m));
                    }
                }
            }
        }
        Seen { was: (body.pos, body.rot), shell, body, at: now }
    }

    /// The pose drawn at `now`: from the last tick's toward this one's over a tick.
    pub fn pose(&self, now: Instant) -> (DVec3, DQuat) {
        let k = (now.duration_since(self.at).as_secs_f64() * engine::net::TICK_HZ).clamp(0.0, 1.0);
        (self.was.0.lerp(self.body.pos, k), self.was.1.slerp(self.body.rot, k))
    }
}

/// A `ToClient::Rigid` taken in: new bodies kept, poses moved on, the gone dropped.
pub(crate) fn take(seen: &mut BTreeMap<u32, Seen>, m: ToClient, now: Instant) {
    let ToClient::Rigid { full, poses, gone, .. } = m else { return };
    for b in full {
        seen.insert(b.id, Seen::new(b, now));
    }
    for (id, p, q) in poses {
        if let Some(s) = seen.get_mut(&id) {
            s.was = s.pose(now);
            (s.body.pos, s.body.rot, s.at) = (DVec3::from_array(p), DQuat::from_array(q), now);
        }
    }
    for id in gone {
        seen.remove(&id);
    }
}

/// Every drawn block of the bodies near `me` as a particle cube, but those drawn as their model (`drawn`, by its name: `modelled`).
pub(crate) fn cubes(world: &World, seen: &BTreeMap<u32, Seen>, me: DVec3, now: Instant, drawn: &dyn Fn(&str) -> bool) -> Vec<FxGpu> {
    let mut out = Vec::new();
    // (a loose stack is drawn as its stack, `loose`)
    for s in seen.values().filter(|s| s.body.loose.is_none()) {
        let (pos, rot) = s.pose(now);
        if pos.distance(me) > DRAWN + s.body.dims.max_element() as f64 {
            continue;
        }
        let bi = world.nearest(pos);
        let centre = world.bodies[bi].centre;
        let (axis, angle) = rot.to_axis_angle();
        let a = fx::pack_dir(axis.as_vec3());
        let com = s.body.shape.as_ref().expect("made in Seen::new").com;
        for &(c, m) in &s.shell {
            if engine::blocks::BLOCKS.get(m).and_then(|d| d.model.as_deref()).is_some_and(drawn) {
                continue;
            }
            let wp = pos + rot * (c.as_dvec3() + 0.5 - com);
            let info = fx::block_bits(m) | fx::look_bits(fx::Look::Debris as u32) | BODY_BIT;
            let seed = (s.body.id.wrapping_mul(0x9e37_79b9)) ^ (c.x as u32) ^ (c.y as u32).rotate_left(10) ^ (c.z as u32).rotate_left(20);
            out.push(FxGpu { p: (wp - centre).as_vec3().to_array(), size: 1.0, info, angle: angle as f32, a, b: seed, body: fx::slot_word(bi as u16) });
        }
    }
    out
}

/// The blocks of the bodies near `me` that have a model (a windmill's blades and hub), as their model in a pile's place (`scale`: the
/// scale a model of that name lies at, None for one not drawn), turned with the body: a blade in a row as its piece of one joined blade
/// (`models::blade_piece`), the rest as placed. The rest of a body's blocks are `cubes`.
/// shortcut: a body's model blocks are as many models as cells; a ship of them wants its own mesh.
pub(crate) fn modelled(world: &World, seen: &BTreeMap<u32, Seen>, me: DVec3, now: Instant, scale: &dyn Fn(&str) -> Option<f32>) -> Vec<crate::piles::Lying> {
    let mut out = Vec::new();
    for s in seen.values().filter(|s| s.body.loose.is_none()) {
        let (pos, rot) = s.pose(now);
        if pos.distance(me) > DRAWN + s.body.dims.max_element() as f64 {
            continue;
        }
        let bi = world.nearest(pos);
        let centre = world.bodies[bi].centre;
        let com = s.body.shape.as_ref().expect("made in Seen::new").com;
        for &(c, m) in &s.shell {
            let Some(d) = engine::blocks::BLOCKS.get(m) else { continue };
            let Some(name) = d.model.as_deref() else { continue };
            let mid = pos + rot * (c.as_dvec3() + 0.5 - com);
            // (the body's own cells are the grid's where it was built: x along i, z up)
            let (name, axes, turn) = match crate::models::blade_piece(m, |o| s.body.cell(c + o)) {
                Some((piece, _)) => {
                    let (_, along) = engine::links::blade(m, |o| s.body.cell(c + o)).expect("a piece");
                    let l = rot * along.as_dvec3();
                    let thin = rot * if d.turn % 2 == 0 { DVec3::X } else { DVec3::Y };
                    (piece, [l, l.cross(thin), thin], 0.0)
                }
                None => (name, [rot * DVec3::Z, rot * DVec3::X, rot * DVec3::Y], (d.turn as f32 + 1.0) * std::f32::consts::FRAC_PI_2),
            };
            let Some(sc) = scale(name) else { continue };
            let p = (mid - axes[0] * 0.5 - centre).as_vec3();
            out.push(crate::piles::Lying { name: name.to_string(), item: false, tool: false, body: bi as u16, p, axes: axes.map(|a| a.as_vec3()), turn, fit: 1.0 / sc });
        }
    }
    out
}

/// How wide a dropped item lies, m across its footprint's corners, and a tool: each at one size, so a bundle of fibre
/// is seen in the grass as a stone is (bugs/2026-12-16_18-29-08). Its box on the server is smaller.
const LIES_M: f32 = 0.6;
const TOOL_LIES_M: f32 = 0.8;
/// The most a small one is enlarged to lie so, and a dropped block's cube to its box.
const LARGER: f32 = 1.5;

/// The loose stacks near `me` as drawn (ADR 0341): a block's as a cube of its look turned with its body, an item's as
/// its model (`footprint`: its lying footprint's half width, as a pile's) lying on its box's floor with the box's
/// turn, `LIES_M` wide.
pub(crate) fn loose(world: &World, seen: &BTreeMap<u32, Seen>, me: DVec3, now: Instant, footprint: &dyn Fn(&str, bool, bool) -> Option<f32>) -> (Vec<crate::piles::Lying>, Vec<FxGpu>) {
    let (mut models, mut cubes) = (Vec::new(), Vec::new());
    for s in seen.values() {
        let Some(l) = s.body.loose else { continue };
        let (pos, rot) = s.pose(now);
        if pos.distance(me) > crate::piles::PILE_DRAWN {
            continue;
        }
        let bi = world.nearest(pos);
        let centre = world.bodies[bi].centre;
        let item = l.stack.item;
        let name = crate::models::stack_name(l.stack);
        let tool = engine::items::tool(Some(l.stack)).is_some();
        let is_item = item >= engine::items::ITEM_BASE;
        if let Some(half) = footprint(&name, is_item, tool) {
            let up = rot * DVec3::Z;
            let floor = pos - up * (l.size.z * 0.5);
            let fit = (if tool { TOOL_LIES_M } else { LIES_M } * 0.5 / half).min(LARGER);
            models.push(crate::piles::Lying { name: name.to_string(), item: is_item, tool, body: bi as u16, p: (floor - centre).as_vec3(), axes: [up.as_vec3(), (rot * DVec3::X).as_vec3(), (rot * DVec3::Y).as_vec3()], turn: 0.0, fit });
            continue;
        }
        let (axis, angle) = rot.to_axis_angle();
        let info = fx::block_bits(engine::items::ITEMS.look(item)) | fx::look_bits(fx::Look::Debris as u32) | BODY_BIT;
        // (larger than its box, raised by as much as it would sink)
        let size = l.size.x as f32 * LARGER;
        let p = pos - centre + world.up_at(pos) * ((size as f64 - l.size.x) * 0.5);
        cubes.push(FxGpu { p: p.as_vec3().to_array(), size, info, angle: angle as f32, a: fx::pack_dir(axis.as_vec3()), b: s.body.id.wrapping_mul(0x9e37_79b9), body: fx::slot_word(bi as u16) });
    }
    (models, cubes)
}

impl App {
    /// This frame's bodies among the particles.
    pub(crate) fn lay_rigid(&mut self) {
        let now = Instant::now();
        let models = &self.models;
        let cubes = cubes(&self.world, &self.rigid, self.me.pos, now, &|n| models.lying_scale(n).is_some());
        self.fx.lay(cubes);
        // a hot lava bomb glows and trails smoke (data/effects.toml `lava bomb`) until it cools or is gone
        let hot = engine::blocks::BLOCKS.id("lava bomb");
        let (rigid, fx) = (&self.rigid, &mut self.fx);
        self.bomb_fx.retain(|id, h| {
            let keep = rigid.get(id).is_some_and(|s| s.body.cells.contains(&hot));
            if !keep {
                fx.stop(*h);
            }
            keep
        });
        for s in self.rigid.values().filter(|s| s.body.cells.contains(&hot)) {
            let (pos, _) = s.pose(now);
            let bi = self.world.nearest(pos);
            let at = fx::At::point(bi as u16, pos - self.world.bodies[bi].centre, DVec3::ZERO, 0.0);
            match self.bomb_fx.get(&s.body.id) {
                Some(&h) => self.fx.moved(h, &at),
                None => {
                    if let Some(h) = self.fx.start("lava bomb", &at) {
                        self.bomb_fx.insert(s.body.id, h);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pose_eases_over_a_tick_and_a_hidden_cell_is_not_drawn() {
        let w = World::new(256, 32, 1);
        let mut bodies = engine::rigid::Bodies::default();
        let p = w.bodies[0].centre + w.bodies[0].spawn * 300.0;
        let stone = engine::blocks::BLOCKS.id("stone");
        bodies.spawn(IVec3::splat(3), vec![stone; 27], p, DQuat::IDENTITY, false);
        let t0 = Instant::now();
        let mut seen = BTreeMap::new();
        take(&mut seen, ToClient::Rigid { full: bodies.list.clone(), poses: vec![], gone: vec![], loose: vec![] }, t0);
        assert_eq!(cubes(&w, &seen, p, t0, &|_| false).len(), 26, "the middle of a 3-cube is hidden");
        take(&mut seen, ToClient::Rigid { full: vec![], poses: vec![(0, (p + DVec3::X).to_array(), DQuat::IDENTITY.to_array())], gone: vec![], loose: vec![] }, t0);
        let half = t0 + std::time::Duration::from_secs_f64(0.5 / engine::net::TICK_HZ);
        assert!((seen[&0].pose(half).0 - (p + DVec3::X * 0.5)).length() < 1e-6, "half way at half a tick (a Duration is whole nanoseconds)");
        assert!((seen[&0].pose(t0 + std::time::Duration::from_secs(1)).0 - (p + DVec3::X)).length() < 1e-9);
        take(&mut seen, ToClient::Rigid { full: vec![], poses: vec![], gone: vec![0], loose: vec![] }, t0);
        assert!(seen.is_empty());
    }
}
