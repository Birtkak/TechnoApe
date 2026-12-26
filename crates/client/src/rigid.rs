//! The rigid bodies as drawn (ADR 0226): the server's bodies kept whole (`ToClient::Rigid`), their poses eased from
//! the last tick's to this one's over a tick (a tick late, never a jump), and each block with an open side laid as a
//! cube among the particles: the debris look turned by the body's own turn (bit 14 of its info,
//! shader_sky_fx.wgsl), its block's whole texture on every face.
//! shortcut: particles cast no shadow and are not in the traced scene; a body's own mesh when ships need it.
use crate::app::App;
use crate::flame::{Burner, Fire, LONG};
use crate::fx::{self, FxGpu};
use engine::net::ToClient;
use engine::rigid::Rigid;
use engine::world::World;
use glam::{DQuat, DVec3, IVec3, Vec3};
use std::collections::BTreeMap;
use std::time::Instant;

/// Bodies farther than this are not drawn, m.
const DRAWN: f64 = 256.0;
const TICK_S: f64 = 1.0 / engine::net::TICK_HZ;
/// A rocket's or a ship's ([draft]), seen all the way up.
const ROCKET_DRAWN: f64 = 2500.0;

/// How far off body `s` is drawn, m.
pub(crate) fn drawn(s: &Seen) -> f64 {
    // (what burns as it falls, a piece of a ship that broke up, as far as a ship)
    if s.far || s.hot.heat > 0.0 { ROCKET_DRAWN } else { DRAWN + s.body.dims.max_element() as f64 }
}
/// A block of a body drawn turned by the body (shader_sky_fx.wgsl `vs_fx`, `fx_colour`).
pub(crate) const BODY_BIT: u32 = 1 << 14;
/// And one of a kind that joins (`blocks::Def::joins`), or glass (the shader's `clear_glass`): its seed's top six bits are the sides (`SIDES`) it meets its own kind on.
const JOINED_BIT: u32 = 1 << 15;

/// Those bits of cell `c` of `body`, block `m`, as a flying ship's hull has them; None for a block that does not join and is no glass.
/// shortcut: a neighbour covered from the front counts, and an inner corner has no frame (the mesher tells both, 48 bits a block): at a
/// notch or a step in a hull that much of the frame goes at lift-off.
fn met(body: &Rigid, c: IVec3, m: u16) -> Option<u32> {
    let b = &engine::blocks::BLOCKS;
    (b.joins(m) || b.glass(m)).then(|| (0..6).map(|k| ((body.cell(c + SIDES[k]) == m) as u32) << (26 + k)).sum())
}

pub(crate) struct Seen {
    pub body: Rigid,
    /// The cells with an open side, the only ones drawn, and which of `models` each is.
    shell: Vec<(IVec3, u16, Option<usize>)>,
    /// The cells drawn as their block's model (a windmill's blades and hub), worked out once: the cell, the model's name, its axes in the
    /// body's frame (along its up, its x, its y), its turn about its up and the sides it is joined on.
    models: Vec<(IVec3, &'static str, [DVec3; 3], f32, u8)>,
    /// Each of `models`' scale as the renderer draws it (None: no such model, drawn as a cube), looked up once they are loaded.
    scales: std::cell::OnceCell<Vec<Option<f32>>>,
    /// The pose it is eased from, since when, and how long that takes, s: a tick, and what the last one still had to go when the news came.
    was: (DVec3, DQuat),
    at: Instant,
    span: f64,
    /// The ends of a windmill's blades, from its middle (`swish`); none for a ship or an airship, whatever it is built of.
    ends: Vec<DVec3>,
    /// An airship (ADR 0612), and how far round its propellers are, radians.
    floats: bool,
    spin: f32,
    /// Looked for once, as its cells come or change (a yard has 290,000): whether it is a rocket or a ship, whether it is a yard in orbit, and
    /// its trail (`lay_rigid`).
    far: bool,
    pub yard: bool,
    trail: Option<&'static str>,
    /// How hard its engines burn as drawn, 0 to 1: up to what the server tells (`ToClient::Burns`) in a moment.
    lit: f32,
    /// How it burns in the air it falls through (`entry`).
    pub(crate) hot: crate::entry::Hot,
    /// Its walls as the shader reads them (`hullshade`), worked out when first asked for.
    walls: std::cell::OnceCell<std::sync::Arc<[u32]>>,
}

type Model = (IVec3, &'static str, [DVec3; 3], f32, u8);
const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

/// Cell `c` of `body` as drawn: its block, and the model it is drawn as; None: nothing, or closed in all round.
fn look(body: &Rigid, c: IVec3) -> Option<(u16, Option<Model>)> {
    let m = body.cell(c);
    if m == engine::blocks::AIR || !SIDES.iter().any(|&d| !engine::blocks::BLOCKS.opaque(body.cell(c + d))) {
        return None;
    }
    let model = engine::blocks::BLOCKS.get(m).and_then(|d| Some((d, d.model.as_deref()?))).map(|(d, name)| {
        // (the body's own cells are the grid's where it was built: x along i, z up; a blade in a row its piece of one blade)
        match engine::links::blade(m, |o| body.cell(c + o)) {
            // (its way across as long as it is wide there: `Models::frame` draws its thickness by it too)
            Some((piece, along, wide)) => {
                let (l, thin) = (along.as_dvec3(), if d.turn % 2 == 0 { DVec3::X } else { DVec3::Y });
                (c, piece.model(), [l, l.cross(thin) * wide, thin * wide], 0.0, 0)
            }
            None => (c, if engine::airship::AIRSHIPS.of(m).is_some_and(|p| p.pushes > 0.0) { MOUNT } else { name }, [DVec3::Z, DVec3::X, DVec3::Y], (engine::links::turn(m, |o| body.cell(c + o)) as f32 + 1.0) * std::f32::consts::FRAC_PI_2, crate::models::joined_sides(m, |o| body.cell(c + o))),
        }
    });
    Some((m, model))
}

/// `v` added to the `models` of a body, a propeller's blades behind it, about its axle, the way it looks (ADR 0612); its place among them.
fn lay(models: &mut Vec<Model>, m: u16, v: Model) -> usize {
    let (c, mount) = (v.0, v.1 == MOUNT);
    models.push(v);
    if let Some(d) = engine::blocks::BLOCKS.get(m).filter(|_| mount) {
        let l = if d.turn % 2 == 0 { DVec3::X } else { DVec3::Y };
        models.push((c, BLADES, [l, DVec3::Z, l.cross(DVec3::Z)], 0.0, 0));
        return models.len() - 2;
    }
    models.len() - 1
}

/// The blades of an airship's propeller, drawn on their own while its body flies, and what stays of the propeller's model without them.
const BLADES: &str = "airship blades";
const MOUNT: &str = "airship propeller mount";
/// How fast they turn, rad/s, and the seconds they take to come up to it or to a stop.
const SPIN: f32 = 11.0;
const SPIN_UP_S: f32 = 1.5;

/// The sounds of a windmill's rotor and of an airship's propellers, and how far they are heard, m (their rows' `reach`).
pub(crate) const MILL: &str = "windmill.turn";
pub(crate) const MILL_M: f32 = 60.0;
pub(crate) const PROPELLER: &str = "propeller.turn";
pub(crate) const PROPELLER_M: f32 = 45.0;
/// The speed of its tips a rotor is heard in full at, m/s, and how much of that is left while no blade goes past its tower.
const SWISH_MS: f64 = 45.0;
const SWISH_LOW: f32 = 0.4;

/// How an airship runs, as the server tells it (`ToClient::Airship`): how hard its burner burns, whether its propellers are driven, and how fast
/// and how far round they are.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Runs {
    pub burn: f32,
    pub turned: bool,
    rate: f32,
    spin: f32,
}

impl Runs {
    fn on(&mut self, dt: f32) {
        let to = if self.turned { SPIN } else { 0.0 };
        self.rate += (to - self.rate).clamp(-SPIN * dt / SPIN_UP_S, SPIN * dt / SPIN_UP_S);
        self.spin = (self.spin + self.rate * dt) % std::f32::consts::TAU;
    }
}

impl Seen {
    fn new(mut body: Rigid, now: Instant) -> Seen {
        body.shape();
        let (mut shell, mut models) = (Vec::new(), Vec::new());
        for z in 0..body.dims.z {
            for y in 0..body.dims.y {
                for x in 0..body.dims.x {
                    let c = IVec3::new(x, y, z);
                    let Some((m, model)) = look(&body, c) else { continue };
                    let slot = model.map(|v| lay(&mut models, m, v));
                    shell.push((c, m, slot));
                }
            }
        }
        let mut s = Seen { was: (body.pos, body.rot), shell, models, scales: Default::default(), body, at: now, span: 0.0, far: false, yard: false, trail: None, ends: Vec::new(), floats: false, spin: 0.0, lit: 0.0, hot: Default::default(), walls: Default::default() };
        s.note();
        s
    }

    /// What its blocks as a whole say of it.
    fn note(&mut self) {
        let [nose, hot, lit, desk] = ["rocket nose", "lava bomb", "rocket engine lit", "elevator control desk"].map(|n| engine::blocks::BLOCKS.id(n));
        let cells = &self.body.cells;
        self.far = cells.iter().any(|m| *m == nose || engine::ship::is_helm(*m));
        self.floats = cells.iter().any(|m| engine::airship::is_wheel(*m));
        self.yard = cells.contains(&desk);
        self.ends.clear();
        if !self.far && !self.floats && !self.yard && self.body.cells.iter().any(|m| engine::links::is_blade(*m)) {
            let com = self.body.shape.as_ref().expect("made in Seen::new").com;
            let blades: Vec<DVec3> = self.shell.iter().filter(|c| engine::links::is_blade(c.1)).map(|c| c.0.as_dvec3() + 0.5 - com).collect();
            let far = blades.iter().map(|e| e.length()).fold(0.0, f64::max);
            self.ends = blades.into_iter().filter(|e| e.length() > 0.9 * far).collect();
        }
        self.trail = if cells.contains(&hot) { Some("lava bomb") } else if cells.contains(&lit) { Some("rocket exhaust") } else { None };
    }

    /// Cells `set`, as `body` has them set already: only the cells round them are looked at again, unless the box grew. (What a cell is drawn as
    /// asks its neighbours and no further, `look`, but for a windmill's blade, as wide as its place in its row.)
    fn set(&mut self, body: &Rigid, set: &[IVec3], now: Instant) {
        if body.dims != self.body.dims {
            *self = Seen::new(body.clone(), now);
            return;
        }
        let near: std::collections::HashSet<IVec3> = set.iter().flat_map(|c| SIDES.iter().map(move |d| *c + *d).chain([*c])).chain(set.iter().flat_map(|c| {
            let row = engine::links::blades_by(|o| body.cell(*c + o));
            SIDES.iter().flat_map(move |d| (2..=row).map(move |k| *c + *d * k))
        })).collect();
        self.body = body.clone();
        self.walls = Default::default();
        (self.was, self.span) = ((body.pos, body.rot), 0.0);
        self.shell.retain(|s| !near.contains(&s.0));
        let had = self.models.len();
        self.models.retain(|m| !near.contains(&m.0));
        let gone = self.models.len() < had;
        for c in near {
            let Some((m, model)) = look(body, c) else { continue };
            let slot = model.map(|v| lay(&mut self.models, m, v));
            self.shell.push((c, m, slot));
        }
        if gone {
            // (the places in the list of those that stayed moved up)
            let place: std::collections::HashMap<IVec3, usize> = self.models.iter().enumerate().filter(|m| m.1.1 != BLADES).map(|(k, m)| (m.0, k)).collect();
            self.shell.iter_mut().filter(|s| s.2.is_some()).for_each(|s| s.2 = place.get(&s.0).copied());
        }
        if gone || self.models.len() > had {
            self.scales = Default::default();
        }
        self.note();
    }

    /// Each of its models' scale (`scale`, the renderer's by name), looked up once; again while it finds none, for the models load after one joins.
    fn scales(&self, scale: &dyn Fn(&str) -> Option<f32>) -> std::borrow::Cow<'_, [Option<f32>]> {
        if let Some(v) = self.scales.get() {
            return v.into();
        }
        let v: Vec<_> = self.models.iter().map(|m| scale(m.1)).collect();
        if v.iter().any(Option::is_some) {
            let _ = self.scales.set(v.clone());
        }
        v.into()
    }

    /// Those drawn as cubes, not as a model.
    pub(crate) fn plates(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.shell.iter().filter(|c| c.2.is_none()).map(|c| c.0)
    }

    /// The cells of it that are drawn.
    pub(crate) fn cells(&self) -> impl ExactSizeIterator<Item = IVec3> + '_ {
        self.shell.iter().map(|c| c.0)
    }

    pub(crate) fn walls(&self) -> &std::sync::Arc<[u32]> {
        self.walls.get_or_init(|| crate::hullshade::cells(&self.body))
    }

    pub(crate) fn floats(&self) -> bool {
        self.floats
    }

    /// How fast it goes, m/s, by its last tick; still when there has been no news of it for `still` s.
    pub(crate) fn speed(&self, now: Instant, still: f32) -> DVec3 {
        if now.saturating_duration_since(self.at).as_secs_f32() > still { DVec3::ZERO } else { self.pace() }
    }

    /// How fast it is drawn going, m/s.
    fn pace(&self) -> DVec3 {
        if self.span > 0.0 { (self.body.pos - self.was.0) / self.span } else { DVec3::ZERO }
    }

    /// How loud a windmill's rotor is as drawn at `now`, 0 to 1, `up` there: by the speed of its tips, a swish as each goes down past the
    /// tower; 0 for a body without blades or one that stands.
    fn swish(&self, now: Instant, up: DVec3) -> f32 {
        // (no news for a few ticks: it stands)
        if self.ends.is_empty() || self.span <= 0.0 || now.saturating_duration_since(self.at).as_secs_f64() > 4.0 * TICK_S {
            return 0.0;
        }
        let turn = self.was.1.angle_between(self.body.rot) / self.span;
        // (about its middle: a rotor of one arm turns about its hub, and is heard a little softer than it is)
        let far = self.ends.iter().map(|e| e.length()).fold(0.0, f64::max);
        if far * turn < 0.5 {
            return 0.0;
        }
        let rot = self.pose(now).1;
        let down = self.ends.iter().map(|e| -(rot * *e).normalize_or_zero().dot(up)).fold(0.0, f64::max) as f32;
        ((far * turn / SWISH_MS).min(1.0) as f32).sqrt() * (SWISH_LOW + (1.0 - SWISH_LOW) * down.powi(8))
    }

    /// The pose drawn at `now`: from the last tick's toward this one's over `span`.
    pub fn pose(&self, now: Instant) -> (DVec3, DQuat) {
        let k = if self.span > 0.0 { (now.duration_since(self.at).as_secs_f64() / self.span).clamp(0.0, 1.0) } else { 1.0 };
        (self.was.0.lerp(self.body.pos, k), self.was.1.slerp(self.body.rot, k))
    }
}

/// A `ToClient::Rigid` taken in: new bodies kept, poses moved on, the gone dropped.
pub(crate) fn take(world: &World, seen: &mut BTreeMap<u32, Seen>, m: ToClient, now: Instant) {
    let ToClient::Rigid { full, poses, gone, .. } = m else { return };
    for b in full {
        seen.insert(b.id, Seen::new(b, now));
    }
    for (id, p, q) in poses {
        if let Some(s) = seen.get_mut(&id) {
            // (news comes a frame early or late: what the last ease still had to go is added, or the ship runs fast and slow by turns. A little
            // less each time, so it is drawn no later than it must be)
            let left = (s.span - now.saturating_duration_since(s.at).as_secs_f64()).max(0.0);
            s.was = s.pose(now);
            s.span = (0.9 * left).min(TICK_S) + TICK_S;
            // (into another body's frame the place is told in others: no easing over what is no way at all. A crossing's own tick may be km)
            let to = DVec3::from_array(p);
            if s.was.0.distance(to) > 1000.0 && world.frame_at(s.body.pos) != world.frame_at(to) {
                (s.was, s.span) = ((DVec3::from_array(p), DQuat::from_array(q)), TICK_S);
            }
            (s.body.pos, s.body.rot, s.at) = (DVec3::from_array(p), DQuat::from_array(q), now);
        }
    }
    for id in gone {
        seen.remove(&id);
    }
}

/// `ToClient::Cells` taken in, in the physics' copies and as drawn: the cells of one body that keep its box with one look at its shape.
pub(crate) fn set(world: &mut World, seen: &mut BTreeMap<u32, Seen>, told: &[(u32, [i32; 3], u16)], now: Instant) {
    for of in told.chunk_by(|a, b| a.0 == b.0) {
        let Some(b) = world.rigid.get_mut(of[0].0) else { continue };
        let inside = |b: &Rigid, c: IVec3| c.cmpge(IVec3::ZERO).all() && c.cmplt(b.dims).all();
        let mut rest = of;
        while !rest.is_empty() {
            let n = rest.iter().take_while(|c| inside(b, c.1.into())).count();
            let mut set: Vec<IVec3> = rest[..n].iter().map(|c| c.1.into()).collect();
            if n > 0 {
                b.set_cells(rest[..n].iter().map(|c| (c.1.into(), c.2)));
            } else {
                let c = IVec3::from_array(rest[0].1);
                if b.set_cell(c, rest[0].2) {
                    set.push(c - c.min(IVec3::ZERO));
                }
            }
            if let Some(s) = seen.get_mut(&b.id).filter(|_| !set.is_empty()) {
                s.set(b, &set, now);
            }
            rest = &rest[n.max(1)..];
        }
    }
}

/// The body a thing at `pos` turned `rot` is drawn on, and both in that body's own frame: out between two bodies (a ship on its way,
/// [draft]) a place is told in the inertial frame, and the renderer hangs every particle on a body.
pub(crate) fn on_body(world: &World, pos: DVec3, rot: DQuat) -> (usize, DVec3, DQuat) {
    let (f, bi) = (world.frame_at(pos), world.nearest(pos));
    if f == bi {
        return (bi, pos, rot);
    }
    let (r, off) = world.place(f, bi);
    (bi, r * (pos - world.nominal(f)) + off, r * rot)
}

/// The GPU slot of `far_out`: a second telling of the nearest body, its places from the eye.
pub(crate) const EYE_SLOT: usize = crate::gpu::MAX_BODIES - 1;

/// With the eye far from every body (a ship on its way, [draft]): the nearest body and the eye from its centre. A particle's place is
/// single floats, a metre and more apart that far out, so the rigid bodies' cubes are told from the eye there, on `EYE_SLOT`.
/// shortcut: none in a world of 256 bodies or more, where the slot is a body's; a slot of its own when such worlds have ships.
pub(crate) fn far_out(world: &World, eye: DVec3) -> Option<(usize, DVec3)> {
    let (bi, at, _) = on_body(world, eye, DQuat::IDENTITY);
    let at = at - world.bodies[bi].centre;
    (world.bodies.len() <= EYE_SLOT && at.length() > 30_000.0).then_some((bi, at))
}

/// Every drawn block of the bodies near `me` as a particle cube, but those drawn as their model (`scale`: a model's by its name; `modelled`).
pub(crate) fn cubes(world: &World, seen: &BTreeMap<u32, Seen>, me: DVec3, now: Instant, but: Option<u32>, scale: &dyn Fn(&str) -> Option<f32>) -> Vec<FxGpu> {
    let mut out = Vec::new();
    let far = far_out(world, me);
    // (a loose stack is drawn as its stack, `loose`)
    for s in seen.values().filter(|s| s.body.loose.is_none() && but != Some(s.body.id)) {
        let (pos, rot) = s.pose(now);
        if pos.distance(me) > drawn(s) {
            continue;
        }
        let (bi, pos, rot) = on_body(world, pos, rot);
        let (from, eye_or_slot) = far.filter(|f| f.0 == bi).map_or((DVec3::ZERO, fx::slot_word(bi as u16)), |f| (f.1, EYE_SLOT as u32));
        let centre = world.bodies[bi].centre + from;
        let (axis, angle) = rot.to_axis_angle();
        let a = fx::pack_dir(axis.as_vec3());
        let com = s.body.shape.as_ref().expect("made in Seen::new").com;
        let scales = s.scales(scale);
        for &(c, m, slot) in &s.shell {
            if slot.is_some_and(|k| scales[k].is_some()) {
                continue;
            }
            let wp = pos + rot * (c.as_dvec3() + 0.5 - com);
            let mut info = fx::block_bits(m) | fx::look_bits(fx::Look::Debris as u32) | BODY_BIT | s.hot.ember(&s.body, com, c);
            let mut seed = (s.body.id.wrapping_mul(0x9e37_79b9)) ^ (c.x as u32) ^ (c.y as u32).rotate_left(10) ^ (c.z as u32).rotate_left(20);
            if let Some(sides) = met(&s.body, c, m) {
                info |= JOINED_BIT;
                seed = seed & 0x03ff_ffff | sides;
            }
            out.push(FxGpu { p: (wp - centre).as_vec3().to_array(), size: 1.0, info, angle: angle as f32, a, b: seed, body: eye_or_slot });
        }
    }
    out
}

/// A cube of a block's look on a body at `pos` turned `rot`: its place from the body's middle, the block, its size and its seed. (As `cubes`' are.)
pub(crate) fn cube_at(world: &World, eye: DVec3, pos: DVec3, rot: DQuat) -> impl Fn(DVec3, u16, f32, u32) -> FxGpu {
    let (bi, pos, rot) = on_body(world, pos, rot);
    let (from, eye_or_slot) = far_out(world, eye).filter(|f| f.0 == bi).map_or((DVec3::ZERO, fx::slot_word(bi as u16)), |f| (f.1, EYE_SLOT as u32));
    let centre = world.bodies[bi].centre + from;
    let (axis, angle) = rot.to_axis_angle();
    let a = fx::pack_dir(axis.as_vec3());
    move |p, m, size, seed| {
        let info = fx::block_bits(m) | fx::look_bits(fx::Look::Debris as u32) | BODY_BIT;
        FxGpu { p: (pos + rot * p - centre).as_vec3().to_array(), size, info, angle: angle as f32, a, b: seed, body: eye_or_slot }
    }
}

/// How many bits a hole draws in at a time, and a strike throws; how far off a hole the air is seen to move, m; how long a strike's fly, s.
const DRAWN_IN: u32 = 14;
const THROWN: u32 = 40;
const REACH: f64 = 1.6;
const THROWN_S: f64 = 1.2;

/// The air's way out of ship `s` by its `holes`, seen by the dust that goes with it, and the splinters of the cell `struck` so many seconds
/// ago, flying in: small bits told as the ship's blocks are (`cubes`), at `t` seconds of the clock. (No particles of `fx`: those move in
/// the frame of a planet, which a ship leaves by kilometres a second.)
#[allow(clippy::too_many_arguments)]
fn hole_bits(world: &World, s: &Seen, me: DVec3, now: Instant, holes: &[IVec3], faults: &[engine::dangers::Fault], struck: Option<(IVec3, f64)>, t: f64) -> Vec<FxGpu> {
    let (pos, rot) = s.pose(now);
    let (bi, pos, rot) = on_body(world, pos, rot);
    let (from, eye_or_slot) = far_out(world, me).filter(|f| f.0 == bi).map_or((DVec3::ZERO, fx::slot_word(bi as u16)), |f| (f.1, EYE_SLOT as u32));
    let centre = world.bodies[bi].centre + from;
    let com = s.body.shape.as_ref().expect("made in Seen::new").com;
    let (dust, metal) = (engine::blocks::BLOCKS.id("snow"), engine::blocks::BLOCKS.id("ship hull"));
    let spark = engine::blocks::BLOCKS.id("electric lamp");
    let rnd = |k: u32, c: IVec3| {
        let h = (k.wrapping_mul(0x9e37_79b9) ^ (c.x as u32) ^ (c.y as u32).rotate_left(10) ^ (c.z as u32).rotate_left(20)).wrapping_mul(0x85eb_ca6b);
        ((h ^ h >> 15).wrapping_mul(0xc2b2_ae35) >> 8) as f64 / (1u32 << 24) as f64
    };
    // (the way in from a hole: its side with no block before it, the nearest to the ship's middle)
    let inward = |c: IVec3| {
        let to = com - (c.as_dvec3() + 0.5);
        engine::pipes::FACES.iter().filter(|d| !s.body.solid(c + **d)).map(|d| d.as_dvec3()).max_by(|a, b| a.dot(to).total_cmp(&b.dot(to)))
    };
    let mut out = Vec::new();
    let mut bit = |c: IVec3, k: u32, off: DVec3, size: f64, look: u16| {
        let p = pos + rot * (c.as_dvec3() + 0.5 + off - com) - centre;
        let info = fx::block_bits(look) | fx::look_bits(fx::Look::Debris as u32) | BODY_BIT;
        let turn = t * 3.0 + k as f64;
        out.push(FxGpu { p: p.as_vec3().to_array(), size: size as f32, info, angle: (turn % std::f64::consts::TAU) as f32, a: fx::pack_dir(rot.mul_vec3(DVec3::ONE.normalize()).as_vec3()), b: k, body: eye_or_slot });
    };
    let spread = |k: u32, c: IVec3, d: DVec3| {
        let v = DVec3::new(rnd(k, c), rnd(k + 1000, c), rnd(k + 2000, c)) * 2.0 - 1.0;
        v - d * v.dot(d)
    };
    for &c in holes {
        let Some(d) = inward(c) else { continue };
        for k in 0..DRAWN_IN {
            // (each comes in quicker the nearer it is, over and over)
            let left = 1.0 - (t * 1.5 + rnd(k + 3000, c)).fract().powi(2);
            bit(c, k, d * (0.5 + REACH * left) + spread(k, c, d) * 0.7 * left, 0.02 + 0.03 * left, dust);
        }
    }
    // steam out of a wall whose coolant leaks, and sparks off wiring, a shower of them every second or so
    for f in faults {
        let c = IVec3::from_array(f.at);
        let Some(d) = inward(c) else { continue };
        for k in 0..DRAWN_IN {
            let x = (t * 0.9 + rnd(k + 4000, c)).fract();
            if f.what == engine::dangers::Broken::Coolant {
                bit(c, k, d * (0.5 + 1.2 * x) + spread(k, c, d) * 0.6 * x + DVec3::Z * 0.4 * x * x, 0.03 + 0.09 * x, dust);
            } else {
                let x = (t * 0.8).fract() * 2.5;
                if x < 1.0 {
                    bit(c, k, d * (0.5 + 0.8 * x * rnd(k + 5000, c)) + spread(k, c, d) * 0.9 * x - DVec3::Z * 0.7 * x * x, 0.035 * (1.0 - x), spark);
                }
            }
        }
    }
    if let Some((c, ago)) = struck.filter(|s| s.1 < THROWN_S) {
        if let Some(d) = inward(c) {
            for k in 0..THROWN {
                let v = d * (1.0 + 4.0 * rnd(k + 3000, c)) + spread(k, c, d) * 2.0;
                bit(c, k, d * 0.5 + v * ago, 0.09 * (1.0 - ago / THROWN_S), metal);
            }
        }
    }
    out
}

/// The blocks of the bodies near `me` that have a model (a windmill's blades and hub), as their model in a pile's place (`scale`: the
/// scale a model of that name lies at, None for one not drawn), turned with the body: a blade in a row as its piece of one joined blade
/// (`models::blade_piece`), the rest as placed. The rest of a body's blocks are `cubes`.
/// `but`: a body not drawn, the ship whose telescope is looked through (it stands out of its hull).
/// shortcut: a body's model blocks are as many models as cells; a ship of them wants its own mesh.
pub(crate) fn modelled(world: &World, seen: &BTreeMap<u32, Seen>, me: DVec3, now: Instant, but: Option<u32>, scale: &dyn Fn(&str) -> Option<f32>) -> Vec<crate::piles::Lying> {
    let mut out = Vec::new();
    for s in seen.values().filter(|s| s.body.loose.is_none() && but != Some(s.body.id)) {
        let (pos, rot) = s.pose(now);
        if pos.distance(me) > drawn(s) {
            continue;
        }
        let (bi, pos, rot) = on_body(world, pos, rot);
        let centre = world.bodies[bi].centre;
        let com = s.body.shape.as_ref().expect("made in Seen::new").com;
        for (&(c, name, axes, turn, on), sc) in s.models.iter().zip(s.scales(scale).iter()) {
            let Some(sc) = sc else { continue };
            let turn = if name == BLADES { s.spin } else { turn };
            let axes = axes.map(|a| rot * a);
            let p = pos + rot * (c.as_dvec3() + 0.5 - com) - axes[0] * 0.5 - centre;
            // (the model's x and z there: its cell's, turned about its up)
            let across = |a: f32| { let (s, k) = (turn as f64 + a as f64).sin_cos(); axes[1] * k - axes[1].cross(axes[0]) * s };
            let shows = crate::dials::aboard(world, s.body.id, c, s.body.cell(c), world.up_at(pos), [across(0.0), axes[0], across(-std::f32::consts::FRAC_PI_2)]);
            out.push(crate::piles::Lying { name: name.into(), item: false, tool: false, body: bi as u16, p, axes: axes.map(|a| a.as_vec3()), turn, fit: 1.0 / sc, joined: Some(on), shows });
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

/// Loose stacks near `me` as drawn (ADR 0341): a block as a cube of its look turned with its body; an item as its model
/// (`footprint`'s half width, as a pile's) on its box's floor with the box's turn, `LIES_M` wide.
pub(crate) fn loose(world: &World, seen: &BTreeMap<u32, Seen>, me: DVec3, now: Instant, footprint: &dyn Fn(&str, bool, bool) -> Option<f32>) -> (Vec<crate::piles::Lying>, Vec<FxGpu>) {
    let (mut models, mut cubes) = (Vec::new(), Vec::new());
    let far = far_out(world, me);
    for s in seen.values() {
        let Some(l) = s.body.loose else { continue };
        let (pos, rot) = s.pose(now);
        if pos.distance(me) > crate::piles::PILE_DRAWN {
            continue;
        }
        // (up from what it lies on: a ship's floor however the ship is turned, else the ground)
        let deck = world.rigid.deck(s.body.pos).map(|b| on_body(world, pos, b.rot).2 * DVec3::Z);
        let (bi, pos, rot) = on_body(world, pos, rot);
        let centre = world.bodies[bi].centre;
        let above = deck.unwrap_or_else(|| world.up_at(pos));
        let item = l.stack.item;
        let name = crate::models::stack_name(l.stack);
        let tool = engine::items::tool(Some(l.stack)).is_some();
        let is_item = item >= engine::items::ITEM_BASE;
        if let Some(half) = footprint(&name, is_item, tool) {
            // (fallen upside down it stands on its box's other side: a bucket drawn from there on down was in the ground,
            // bugs/2026-12-23_19-49-25)
            let over = (rot * DVec3::Z).dot(above) < 0.0;
            let rot = if over { rot * DQuat::from_rotation_x(std::f64::consts::PI) } else { rot };
            let up = rot * DVec3::Z;
            let floor = pos - up * (l.size.z * 0.5);
            let fit = (if tool { TOOL_LIES_M } else { LIES_M } * 0.5 / half).min(LARGER);
            models.push(crate::piles::Lying { name: name.to_string().into(), item: is_item, tool, body: bi as u16, p: floor - centre, axes: [up.as_vec3(), (rot * DVec3::X).as_vec3(), (rot * DVec3::Y).as_vec3()], turn: 0.0, fit, joined: None, shows: None });
            continue;
        }
        let (axis, angle) = rot.to_axis_angle();
        let info = fx::block_bits(engine::items::ITEMS.look(item)) | fx::look_bits(fx::Look::Debris as u32) | BODY_BIT;
        // (larger than its box, raised by as much as it would sink)
        let size = l.size.x as f32 * LARGER;
        let p = pos - centre + above * ((size as f64 - l.size.x) * 0.5);
        let (from, eye_or_slot) = far.filter(|f| f.0 == bi).map_or((DVec3::ZERO, fx::slot_word(bi as u16)), |f| (f.1, EYE_SLOT as u32));
        cubes.push(FxGpu { p: (p - from).as_vec3().to_array(), size, info, angle: angle as f32, a: fx::pack_dir(axis.as_vec3()), b: s.body.id.wrapping_mul(0x9e37_79b9), body: eye_or_slot });
    }
    (models, cubes)
}

/// How wide an item on a conveyor is drawn, m, a block's cube a little less.
const BELTED_M: f32 = 0.3;

/// What lies on the conveyors near `me` ([draft], `engine::belt`): an item as its model lying along the belt, a block as a small cube.
pub(crate) fn belted(world: &World, me: DVec3, footprint: &dyn Fn(&str, bool, bool) -> Option<f32>) -> (Vec<crate::piles::Lying>, Vec<FxGpu>) {
    let (mut models, mut cubes) = (Vec::new(), Vec::new());
    for (&b, lanes) in &world.belts.cells {
        let at = world.block_centre(b);
        let Some(d) = engine::belt::runs(world.block(b)).filter(|_| at.distance(me) <= crate::piles::PILE_DRAWN) else { continue };
        let centre = world.bodies[b.body as usize].centre;
        let t = engine::rigid::cell_turn(world, b).0;
        let (up, fwd) = (t * DVec3::Z, t * d.as_dvec3());
        let left = up.cross(fwd);
        let top = at + up * 0.5 - centre;
        for (lane, i) in lanes.iter().enumerate().flat_map(|(l, v)| v.iter().map(move |i| (l, i))) {
            let (s, off) = engine::belt::spot(lane, i);
            // (down into a belt tunnel, and out of sight in it)
            let Some(low) = engine::belt::sunk(world.block(b), s) else { continue };
            let p = top + fwd * (s as f64 - 0.5) + left * off as f64 - up * low as f64;
            let item = i.stack.item;
            let name = crate::models::stack_name(i.stack);
            let (is_item, tool) = (item >= engine::items::ITEM_BASE, engine::items::tool(Some(i.stack)).is_some());
            if let Some(half) = footprint(&name, is_item, tool) {
                let fit = (BELTED_M * 0.5 / half).min(LARGER);
                models.push(crate::piles::Lying { name: name.to_string().into(), item: is_item, tool, body: b.body, p, axes: [up.as_vec3(), fwd.as_vec3(), left.as_vec3()], turn: 0.0, fit, joined: None, shows: None });
                continue;
            }
            let size = BELTED_M * 0.75;
            let (axis, angle) = DQuat::from_mat3(&glam::DMat3::from_cols(fwd, left, up)).to_axis_angle();
            let info = fx::block_bits(engine::items::ITEMS.look(item)) | fx::look_bits(fx::Look::Debris as u32) | BODY_BIT;
            cubes.push(FxGpu { p: (p + up * (size as f64 * 0.5)).as_vec3().to_array(), size, info, angle: angle as f32, a: fx::pack_dir(axis.as_vec3()), b: item as u32 * 0x9e37, body: fx::slot_word(b.body) });
        }
    }
    (models, cubes)
}

impl App {
    /// This frame's bodies among the particles.
    pub(crate) fn lay_rigid(&mut self) {
        let now = self.posed_at;
        let models = &self.models;
        let cubes = cubes(&self.world, &self.rigid, self.view_at(), now, self.scoped(), &|n| models.lying_scale(n));
        self.fx.lay(cubes);
        if let Some((d, _)) = self.danger.as_ref().filter(|d| self.scoped() != Some(d.0.body)) {
            let holes: Vec<IVec3> = if self.leaking() { d.holes.iter().map(|h| IVec3::from_array(*h)).collect() } else { Vec::new() };
            let struck = self.hull_struck.map(|(c, at)| (c, now.saturating_duration_since(at).as_secs_f64()));
            let bits = self.rigid.get(&d.body).map(|s| hole_bits(&self.world, s, self.view_at(), now, &holes, &d.faults, struck, self.start.elapsed().as_secs_f64()));
            self.fx.lay(bits.into_iter().flatten());
        }
        // a hot lava bomb glows and trails smoke (data/effects.toml `lava bomb`) until it cools or is gone, and a climbing rocket has its
        // flame and trail (`rocket exhaust`, [draft]) from its lit engine, a cell under its middle at its foot
        let (rigid, fx) = (&self.rigid, &mut self.fx);
        self.bomb_fx.retain(|id, h| {
            let keep = rigid.get(id).is_some_and(|s| s.trail.is_some());
            if !keep {
                fx.stop(*h);
            }
            keep
        });
        for s in self.rigid.values() {
            let Some(name) = s.trail else { continue };
            let (pos, rot) = s.pose(now);
            let rocket = name == "rocket exhaust";
            let pos = if rocket { pos - rot * DVec3::Z * (s.body.dims.z as f64 / 2.0 + 0.8) } else { pos };
            let bi = self.world.nearest(pos);
            let at = fx::At::point(bi as u16, pos - self.world.bodies[bi].centre, DVec3::ZERO, 0.0);
            match self.bomb_fx.get(&s.body.id) {
                Some(&h) => self.fx.moved(h, &at),
                None => {
                    if let Some(h) = self.fx.start(name, &at) {
                        self.bomb_fx.insert(s.body.id, h);
                        if rocket {
                            // its lift-off, quieter the further off
                            let far = pos.distance(self.me.pos);
                            self.audio.play("eruption", None, (1.4 - far / 600.0).clamp(0.0, 1.2) as f32, 0.8, false);
                            self.audio.play_untold("thunder", None, (1.2 - far / 800.0).clamp(0.0, 1.0) as f32, 0.6, false);
                        }
                    }
                }
            }
        }
        self.exhaust(now);
        self.falls(now);
        self.vents_play();
        self.quakes_play();
        self.ocean_play();
        self.leaks(now);
    }

    /// What ails the ship this player is aboard, as told: a strike heard and seen where it came through.
    pub(crate) fn endangered(&mut self, d: Option<engine::dangers::Told>) {
        if let Some((d, c)) = d.as_ref().and_then(|d| Some((d, d.struck?))) {
            self.audio.play_untold("boiler.burst", None, 1.0, 0.8, true);
            self.audio.play("dig.metal", None, 1.0, 0.6, true);
            self.hull_struck = Some((IVec3::from_array(c), Instant::now()));
        }
        // (none on its way any more: the next one told is heard again)
        if d.as_ref().is_none_or(|d| d.coming.is_none()) {
            self.danger_beep = 0;
        }
        // (something new broke)
        let had = self.danger.as_ref().map_or(0, |d| d.0.faults.len());
        if d.as_ref().is_some_and(|d| d.faults.len() > had) {
            self.audio.play("ship.alarm", None, 1.0, 1.0, true);
        }
        self.danger = d.map(|d| (d, Instant::now()));
    }

    /// Whether cell `c` of body `id` is one with a hole in it.
    pub(crate) fn holed(&self, id: u32, c: IVec3) -> bool {
        self.danger.as_ref().is_some_and(|(d, _)| d.body == id && d.holes.contains(&c.to_array()))
    }

    /// The holes in the hull this player is aboard, the cell a meteoroid is on its way to and what is broken, and where the middle of each is.
    pub(crate) fn holes_seen(&self) -> Vec<(IVec3, DVec3, crate::hud::Mark)> {
        use crate::hud::Mark;
        let Some((d, _)) = &self.danger else { return Vec::new() };
        let marks = d.holes.iter().map(|h| (*h, Mark::Hole)).chain(d.coming.map(|c| (c.2, Mark::Coming))).chain(d.faults.iter().map(|f| (f.at, Mark::Fault(*f))));
        marks.map(|(h, m)| (IVec3::from_array(h), m)).filter_map(|(c, m)| Some((c, self.ship_cell(d.body, c)?, m))).collect()
    }

    /// The hiss of the cabin's air at its holes, once a second; and a beep for each of a meteoroid's last ten seconds, and one as it is told.
    fn leaks(&mut self, now: Instant) {
        let Some((d, at)) = &self.danger else { return };
        let left = d.coming.map_or(0, |c| (c.1 - at.elapsed().as_secs_f32()).max(0.0).ceil() as u32);
        if left != self.danger_beep {
            if left > 0 && (left <= 10 || self.danger_beep == 0) {
                self.audio.play("ship.alarm", None, 1.0, 1.0, true);
            }
            self.danger_beep = left;
        }
        if self.leaking() && self.leak_at.elapsed().as_secs_f32() >= 1.0 {
            self.leak_at = now;
            self.audio.play("ship.leak", None, 1.0, 1.0, true);
        }
    }

    /// The rotors of the windmills and the propellers of the airships that turn near the ear, for `Hall`.
    pub(crate) fn rotors_heard(&self, ear: DVec3, now: Instant, hall: &mut crate::models::Hall) {
        for s in self.rigid.values().filter(|s| !s.ends.is_empty() || s.floats) {
            let (pos, rot) = s.pose(now);
            // (a body is a few dozen metres at most round its middle: one far off is let be)
            if pos.distance(ear) > 2.0 * MILL_M as f64 {
                continue;
            }
            hall.add_at(MILL, pos - ear, MILL_M, s.swish(now, self.world.up_at(pos)));
            let Some(rate) = self.airships.get(&s.body.id).map(|r| r.rate / SPIN).filter(|r| *r > 0.02) else { continue };
            let com = s.body.shape.as_ref().expect("made in Seen::new").com;
            for m in s.models.iter().filter(|m| m.1 == BLADES) {
                hall.add_at(PROPELLER, pos + rot * (m.0.as_dvec3() + 0.5 - com) - ear, PROPELLER_M, rate);
            }
        }
    }

    /// Whether the cabin this player is told of loses air now.
    fn leaking(&self) -> bool {
        self.danger.as_ref().is_some_and(|d| matches!(d.0.air, engine::dangers::Air::Lasts(_)))
    }

    /// The fire under the engines of the ships in flight ([draft]) and the smoke and dust it blows about, by how hard each burns as the server tells it
    /// (`ToClient::Burns`): none under one that drifts, or whose tanks are empty.
    fn exhaust(&mut self, now: Instant) {
        (self.liftoff.roar, self.blaze) = (0.0, 0.0);
        self.flames.clear();
        let dt = std::mem::replace(&mut self.blades_at, now);
        let dt = now.duration_since(dt).as_secs_f32().min(0.1);
        let rigid = &mut self.rigid;
        self.airships.retain(|id, r| {
            r.on(dt);
            rigid.get_mut(id).map(|s| s.spin = r.spin).is_some()
        });
        // (the flames every frame; the smoke a few times a second and large: a billow near the eye costs 0.07 ms of GPU, 300 took 20)
        let puff = self.exhaust_at.elapsed().as_secs_f32() >= PUFFS;
        if puff {
            self.exhaust_at = now;
        }
        self.entries(now, dt, puff);
        let rigid = &mut self.rigid;
        self.burns.retain(|id, _| rigid.contains_key(id));
        for s in rigid.values_mut() {
            let to = self.burns.get(&s.body.id).copied().unwrap_or(0.0);
            s.lit += (to - s.lit).clamp(-dt / LIGHT_S, dt / LIGHT_S);
        }
        if self.world.rigid.decks.is_empty() {
            return;
        }
        let t = self.start.elapsed().as_secs_f32() % 1000.0;
        let far_from = far_out(&self.world, self.view_at());
        // (however many ships burn, no more smoke than `SMOKY` of them would make: they take turns)
        let turn = (t / PUFFS) as usize;
        let turns = self.smoking.div_ceil(SMOKY).max(1);
        self.smoking = 0;
        for s in self.world.rigid.decks.iter().filter_map(|id| self.rigid.get(id)) {
            let (pos, rot) = s.pose(now);
            // (an airship's fire goes up into its bag)
            if s.floats {
                let burn = self.airships.get(&s.body.id).map_or(0.0, |r| r.burn);
                let off = pos.distance(self.view_at());
                if burn > 0.0 && off < drawn(s) {
                    self.blaze = self.blaze.max((0.3 + 0.7 * burn) * (BLAZE_M / off.max(BLAZE_M)) as f32);
                    let (bi, pos, rot) = on_body(&self.world, pos, rot);
                    let from = far_from.filter(|f| f.0 == bi);
                    let origin = self.world.bodies[bi].centre + from.map_or(DVec3::ZERO, |f| f.1);
                    let com = s.body.shape.as_ref().expect("made in Seen::new").com;
                    let by = Burner::of(&self.fx.set, "exhaust flame");
                    let mut lamps = Vec::new();
                    for (c, ..) in s.shell.iter().filter(|c| engine::airship::AIRSHIPS.of(c.1).is_some_and(|p| p.heats > 0.0)) {
                        let p = pos + rot * (c.as_dvec3() + DVec3::new(0.5, 0.5, 0.75) - com);
                        let Some(by) = &by else { continue };
                        let f = Fire { r: BURNER_R, burn: 0.35 + 0.65 * burn, open: f32::INFINITY, air: 1.0, seed: c.x as u32 * 31 + c.y as u32 };
                        // (up)
                        self.flames.burn(&f, by, p, rot * DQuat::from_rotation_x(std::f64::consts::PI), origin, from.map_or(fx::slot_word(bi as u16), |_| EYE_SLOT as u32));
                        let glow = by.colour(0.4, 1.0).map(|x| x * LIT * BURNER_R * (0.4 + burn));
                        lamps.push((bi as u16, p + rot * DVec3::Z, glow));
                    }
                    lamps.into_iter().for_each(|l| self.fx.lamp(l));
                }
                continue;
            }
            let v = s.pace();
            let burn = flames(s.lit.max(self.liftoff.lit(s.body.id, now)));
            let off = pos.distance(self.view_at());
            self.liftoff.roar = self.liftoff.roar.max(crate::liftoff::roar(burn, off));
            if burn == 0.0 || off > drawn(s) {
                continue;
            }
            let (was, (bi, pos, rot)) = (rot, on_body(&self.world, pos, rot));
            let v = rot * (was.inverse() * v);
            let body = &self.world.bodies[bi];
            // (as `cubes`)
            let (from, eye_or_slot) = far_from.filter(|f| f.0 == bi).map_or((DVec3::ZERO, fx::slot_word(bi as u16)), |f| (f.1, EYE_SLOT as u32));
            // the ground or the water, in steps of a block down from `p`; none looked for high up
            let low = (pos - body.centre).length() - body.radius < engine::world::AMP + engine::world::BUILD_HEADROOM + 100.0;
            let under = |p: DVec3, most: f64| {
                (0..=most as i32).filter(|_| low).map(|k| k as f64).find(|h| {
                    let q = p + rot * DVec3::NEG_Z * (h + 0.5);
                    engine::blocks::BLOCKS.solid(self.world.block(self.world.block_at(q))) || self.world.water_surface(q).is_some_and(|r| r > (q - body.centre).length())
                })
            };
            // (no air: the fire spreads wide and fades soon, and leaves no smoke)
            let air = self.world.air_share(bi, (pos - body.centre).length()) as f32;
            let com = s.body.shape.as_ref().expect("made in Seen::new").com;
            let down = rot * -DVec3::Z;
            let (mut mid, mut deep, mut n, mut near, mut kind) = (DVec3::ZERO, f64::MIN, 0.0, f32::INFINITY, ("exhaust flame", 0.0f32));
            for (c, m, ..) in s.shell.iter().filter(|c| !s.body.solid(c.0 - IVec3::Z)) {
                let Some(part) = engine::ship::SHIPS.of(*m).filter(|p| p.thrust > 0.0) else { continue };
                kind = match (part.engine.as_str(), part.thrust > 2e6) {
                    ("fusion", _) => ("fusion flame", 1.3),
                    (_, true) => ("large exhaust flame", 1.3),
                    _ => ("exhaust flame", 0.5),
                };
                let p = pos + rot * (c.as_dvec3() + DVec3::new(0.5, 0.5, 0.05) - com);
                (mid, deep, n) = (mid + p, deep.max((p - pos).dot(down)), n + 1.0);
                // how far under it the ground is
                let far = (kind.1 * LONG * burn) as f64;
                let open = under(p, far).map_or(f32::INFINITY, |h| h as f32);
                near = near.min(open);
                let Some(by) = Burner::of(&self.fx.set, kind.0) else { continue };
                let f = Fire { r: kind.1, burn, open, air, seed: c.x as u32 * 31 + c.y as u32 };
                self.flames.burn(&f, &by, p, rot, body.centre + from, eye_or_slot);
            }
            if n == 0.0 {
                continue;
            }
            let (mid, r) = (mid / n, kind.1);
            if let Some(by) = Burner::of(&self.fx.set, kind.0) {
                let c = by.colour(0.2, air).map(|x| x * LIT * r * burn * (n as f32).sqrt());
                // (under the lowest of them, and as wide as the hull is about it)
                let mid = mid + down * (deep - (mid - pos).dot(down));
                let own = (rot.inverse() * (mid - pos) + com).truncate();
                let wide = s.shell.iter().map(|c| (c.0.as_dvec3().truncate() + 0.5).distance_squared(own)).fold(0.0, f64::max).sqrt() as f32 + 1.0;
                self.fx.lamp_along((bi as u16, mid + down * (2.0 * r).min(near - 0.5).max(0.1) as f64, c), down, wide);
            }
            self.smoking += 1;
            if !puff || !(self.smoking + turn).is_multiple_of(turns) {
                continue;
            }
            // (whatever the throttle: `k` is how many billows too)
            let k = 1.5 * r * (n as f32).sqrt();
            // (with the ground nearer than the fire's end, the blast is its smoke)
            if kind.0 != "fusion flame" && near.is_infinite() && air > 0.1 {
                let at = fx::At::point(bi as u16, mid + down * ((r * burn * LONG) as f64 * 0.95) - body.centre, v + down * 22.0, 0.0);
                self.fx.play_scaled("exhaust smoke", &at, k);
            }
            // near the ground it blows outward over it
            let reach = 12.0 + 14.0 * k as f64;
            let Some(h) = under(mid, reach) else { continue };
            let ground = mid + down * (h - 0.6);
            let (a, b) = down.any_orthonormal_pair();
            // (round by the golden angle)
            let w = (t / PUFFS).floor() as f64 * 2.399_963;
            let out = a * w.cos() + b * w.sin();
            let at = fx::At::point(bi as u16, ground + out * (1.5 * k as f64) - body.centre, out * (9.0 + 7.0 * k as f64) * (1.0 - 0.6 * h / reach), (ground - body.centre).length() - 0.5);
            self.fx.play_scaled("exhaust blast", &at, k * (1.0 - 0.5 * (h / reach) as f32));
        }
    }
}

/// An airship's burner: its mouth's radius, m, and how near it is heard whole, m.
const BURNER_R: f32 = 0.13;
const BLAZE_M: f64 = 6.0;
/// Seconds between two puffs of a ship's smoke.
pub(crate) const PUFFS: f32 = 0.28;
/// Seconds an engine takes from nothing to its whole fire, and back.
const LIGHT_S: f32 = 0.35;

/// How long the fire of an engine is that gives `share` of its thrust, 0 to 1: a hovering ship's is shorter, the smallest still a flame, and one that
/// gives none has none.
fn flames(share: f32) -> f32 {
    if share > 0.0 { 0.4 + 0.6 * share.min(1.0) } else { 0.0 }
}
/// How many ships' smoke is made at once.
const SMOKY: usize = 1;
/// How brightly it lights what is round it, for each metre of its bell's radius.
pub(crate) const LIT: f32 = 9.0;

/// A cube of fire: where from its middle (z up the ship), its edge, its turn about the ship's axis and how burnt out it is, 0 to 1.
pub(crate) struct Flame {
    pub(crate) at: Vec3,
    pub(crate) size: f32,
    pub(crate) turn: f32,
    pub(crate) age: f32,
}

impl Flame {
    /// It drawn in the colours of `row`: of a fire at `p` turned `rot`, its place told from `origin` on slot `body`.
    pub(crate) fn cube(&self, row: &fx::Row, p: DVec3, rot: DQuat, origin: DVec3, body: u32) -> FxGpu {
        let (axis, angle) = (rot * DQuat::from_rotation_z(self.turn as f64)).to_axis_angle();
        let col = fx::gradient_at(&row.grad, self.age).map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u32);
        let glow = ((row.glow * (1.0 - 0.6 * self.age) * 32.0) as u32).min(255);
        FxGpu {
            p: (p + rot * self.at.as_dvec3() - origin).as_vec3().to_array(),
            size: self.size,
            info: fx::look_bits(fx::Look::Square as u32) | (fx::Face::Tumble as u32) << 16 | BODY_BIT | glow << 24,
            angle: angle as f32,
            a: fx::pack_dir(axis.as_vec3()),
            b: col[0] | col[1] << 8 | col[2] << 16 | 255 << 24,
            body,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A holed ship's bits stay by the hole on its inner side however fast it goes; none after the strike is over with no hole.
    #[test]
    fn a_holes_bits_go_with_the_ship() {
        let w = World::new(6144, 256, 1);
        let mut bodies = engine::rigid::Bodies::default();
        let hull = engine::blocks::BLOCKS.id("ship hull");
        let cells = (0..125).map(|k| if [k % 5, k / 5 % 5, k / 25].iter().any(|x| *x == 0 || *x == 4) { hull } else { engine::blocks::AIR }).collect();
        let at = w.bodies[0].centre + w.bodies[0].spawn * 60_000.0;
        let id = bodies.spawn(IVec3::splat(5), cells, at, DQuat::IDENTITY, false);
        let now = Instant::now();
        let mut s = Seen::new(bodies.get(id).unwrap().clone(), now);
        s.was.0 -= DVec3::X * 400.0;
        let hole = IVec3::new(0, 2, 2);
        for ms in [0u64, 20, 50, 3000] {
            let then = now + std::time::Duration::from_millis(ms);
            let (pos, _) = s.pose(then);
            let bits = hole_bits(&w, &s, pos, then, &[hole], &[], Some((hole, 0.1)), ms as f64 / 1000.0);
            assert_eq!(bits.len() as u32, DRAWN_IN + THROWN);
            for b in &bits {
                assert_eq!(b.body, EYE_SLOT as u32);
                // (from the ship's middle, 2 m in from the hole's)
                let p = glam::Vec3::from(b.p);
                assert!((-1.6..0.7).contains(&p.x) && p.y.abs() < 1.5 && p.z.abs() < 1.5, "{p} at {ms} ms");
            }
        }
        assert!(hole_bits(&w, &s, at, now, &[], &[], Some((hole, THROWN_S + 0.1)), 9.0).is_empty());
    }

    /// An engine that does not burn has no fire, one that burns a little has some, and more the harder it burns.
    #[test]
    fn only_engines_that_burn_have_fire() {
        assert_eq!((flames(0.0), flames(1.0)), (0.0, 1.0));
        assert!(flames(0.125) > 0.4 && flames(0.125) < flames(0.5));
    }

    /// A ship halfway between two bodies is drawn on the nearer one, at the place it is.
    #[test]
    fn a_body_between_two_planets_is_drawn_where_it_is() {
        let w = World::new(6144, 256, 1);
        let luna = w.pose(1, w.time).centre;
        let x = w.pose(0, w.time).centre.lerp(luna, 0.7);
        let (pos, f) = w.locate(x);
        let (bi, p, _) = on_body(&w, pos, DQuat::IDENTITY);
        // out there its cubes are told from the eye: a step of a centimetre is one
        let far = |x| far_out(&w, x).expect("far from both");
        assert_eq!(far(pos), (bi, p - w.bodies[bi].centre));
        let step = (far(pos + DVec3::X * 0.01).1 - far(pos).1).length();
        assert!((step - 0.01).abs() < 1e-4, "{step}");
        assert!(far_out(&w, w.bodies[0].centre + DVec3::Z * (w.bodies[0].radius + 100.0)).is_none(), "on the ground as ever");
        assert!(w.from_inertial(bi, x).distance(p) < 1e-3, "frame {f}, drawn on {bi}");
    }

    /// What lies loose in a ship is drawn on that ship's own floor however it is turned, and between two bodies to the centimetre.
    #[test]
    fn what_lies_in_a_ship_far_out_is_drawn_on_its_floor() {
        let mut w = World::new(6144, 256, 1);
        let (at, _) = w.locate(w.pose(0, w.time).centre.lerp(w.pose(1, w.time).centre, 0.7));
        let id = |n| engine::blocks::BLOCKS.id(n);
        // a room of 3 x 3 x 2 in a hull
        let dims = IVec3::new(5, 5, 4);
        let wall = |i: i32| [(i % 5, 5), (i / 5 % 5, 5), (i / 25, 4)].iter().any(|&(c, n)| c == 0 || c == n - 1);
        let hull: Vec<u16> = (0..100).map(|i| if i == 0 { id("cockpit") } else if wall(i) { id("ship hull") } else { 0 }).collect();
        let size = DVec3::splat(0.25);
        for turn in [DQuat::IDENTITY, DQuat::from_rotation_x(std::f64::consts::PI), DQuat::from_rotation_y(1.7)] {
            let ship = w.rigid.spawn(dims, hull.clone(), at, turn, false);
            w.rigid.decks = vec![ship];
            let floor = w.rigid.get(ship).unwrap().to_world(DVec3::new(2.5, 2.5, 1.0));
            let up = turn * DVec3::Z;
            let lies = |item, w: &mut World| {
                let l = engine::rigid::Loose { stack: engine::items::Stack::new(item, 1), size, kg: 1.0, wait: (0, 0), mark: 0 };
                w.rigid.spawn_loose(l, floor + up * (size.z * 0.5), turn, DVec3::ZERO, DVec3::ZERO)
            };
            let ids = [lies(id("stone"), &mut w), lies(engine::items::ITEMS.named("iron ingot").unwrap(), &mut w)];
            let now = Instant::now();
            let seen: BTreeMap<u32, Seen> = ids.iter().map(|i| (*i, Seen::new(w.rigid.get(*i).unwrap().clone(), now))).collect();
            let eye = floor + up;
            let (models, cubes) = loose(&w, &seen, eye, now, &|_, item, _| item.then_some(0.5));
            let (bi, on, r) = on_body(&w, floor, turn);
            let up = r * DVec3::Z;
            let m = &models[0];
            assert!((m.p + w.bodies[bi].centre).distance(on) < 0.01 && m.axes[0].dot(up.as_vec3()) > 0.999, "{turn}: the ingot at {}, up {}", m.p + w.bodies[bi].centre - on, m.axes[0]);
            let (_, from) = far_out(&w, eye).expect("far from both");
            let c = &cubes[0];
            let low = glam::Vec3::from(c.p).as_dvec3() + w.bodies[bi].centre + from - up * (c.size as f64 * 0.5);
            assert!(c.body == EYE_SLOT as u32 && low.distance(on) < 0.01, "{turn}: the stone's underside {} from the floor, slot {}", low - on, c.body);
        }
    }

    /// A cell set in a big build is drawn as a build made with it: the cells it hides or opens too.
    #[test]
    fn a_cell_set_is_drawn_as_a_body_made_with_it() {
        let hull = engine::blocks::BLOCKS.id("ship hull");
        let mut w = World::new(256, 32, 1);
        let id = w.rigid.spawn(IVec3::splat(4), vec![hull; 64], DVec3::Z * 9.0, DQuat::IDENTITY, false);
        let cock = engine::blocks::BLOCKS.id("cockpit");
        w.rigid.get_mut(id).unwrap().shape();
        let now = Instant::now();
        let mut seen = BTreeMap::from([(id, Seen::new(w.rigid.get(id).unwrap().clone(), now))]);
        let (tank, chest) = (engine::blocks::BLOCKS.id("fuel tank"), engine::blocks::BLOCKS.id("chest"));
        let told: [&[([i32; 3], u16)]; 8] = [&[([3, 0, 3], tank), ([3, 1, 3], tank), ([0, 3, 3], chest)], &[([3, 2, 3], tank), ([0, 3, 3], 0)], &[([3, 1, 3], 0)], &[([1, 1, 3], 0), ([1, 1, 2], 0)], &[([1, 1, 3], hull), ([-1, 0, 0], hull), ([0, 0, 0], 0)], &[([2, 2, 2], 0)], &[([2, 2, 2], cock)], &[([3, 3, 3], 0), ([2, 2, 2], 0)]];
        for set_ in told {
            let v: Vec<_> = set_.iter().map(|(c, m)| (id, *c, *m)).collect();
            set(&mut w, &mut seen, &v, now);
            let sorted = |s: &Seen| {
                let mut v: Vec<_> = s.shell.iter().map(|c| (c.0.to_array(), c.1, c.2.map(|k| format!("{:?}", s.models[k])))).collect();
                v.sort();
                (v, s.models.len(), s.far)
            };
            assert_eq!(sorted(&seen[&id]), sorted(&Seen::new(w.rigid.get(id).unwrap().clone(), now)), "{set_:?}");
        }
        // a windmill's arm that loses a blade: those far out are as wide as they are now
        let (hub, blade) = (engine::blocks::BLOCKS.id("windmill hub"), engine::blocks::BLOCKS.id("windmill blade"));
        let arm = w.rigid.spawn(IVec3::new(1, 1, 9), (0..9).map(|k| if k == 0 { hub } else { blade }).collect(), DVec3::Z * 9.0, DQuat::IDENTITY, false);
        w.rigid.get_mut(arm).unwrap().shape();
        seen.insert(arm, Seen::new(w.rigid.get(arm).unwrap().clone(), now));
        let drawn = |s: &Seen| {
            let mut v: Vec<_> = s.models.iter().map(|m| (m.0.to_array(), format!("{m:?}"))).collect();
            v.sort();
            v
        };
        let whole = drawn(&seen[&arm]);
        set(&mut w, &mut seen, &[(arm, [0, 0, 3], 0)], now);
        let broken = drawn(&seen[&arm]);
        assert_eq!(broken, drawn(&Seen::new(w.rigid.get(arm).unwrap().clone(), now)));
        assert!(whole.last() != broken.last(), "the last blade is narrower on a whole arm");
    }

    /// A turning rotor swishes as a blade goes down past its tower, more the faster it turns; one that stands, and a hull that turns, are silent.
    #[test]
    fn a_rotor_swishes_as_a_blade_goes_past_its_tower() {
        let mut w = World::new(256, 32, 1);
        let [hub, blade, hull] = ["windmill hub", "windmill blade", "ship hull"].map(|n| engine::blocks::BLOCKS.id(n));
        let cells: Vec<u16> = (0..17).map(|k| if k == 8 { hub } else { blade }).collect();
        let (mill, ship) = (w.rigid.spawn(IVec3::new(1, 1, 17), cells, DVec3::Z * 9.0, DQuat::IDENTITY, false), w.rigid.spawn(IVec3::new(1, 1, 17), vec![hull; 17], DVec3::Z * 9.0, DQuat::IDENTITY, false));
        let t0 = Instant::now();
        // the arms along z, turned to `a` about x in a tick from a little before it
        let mut at = |id: u32, a: f64, rate: f64| {
            w.rigid.get_mut(id).unwrap().shape();
            let mut s = Seen::new(w.rigid.get(id).unwrap().clone(), t0);
            (s.was.1, s.body.rot, s.span) = (DQuat::from_rotation_x(a - rate * TICK_S), DQuat::from_rotation_x(a), TICK_S);
            s.swish(t0 + std::time::Duration::from_secs_f64(TICK_S), DVec3::Z)
        };
        let (past, level, slow) = (at(mill, 0.0, 5.0), at(mill, std::f64::consts::FRAC_PI_2, 5.0), at(mill, 0.0, 1.0));
        assert!(past > 0.8 && past <= 1.0 && (level / past - SWISH_LOW).abs() < 0.01, "{past} {level}");
        assert!(slow > 0.2 && slow < 0.6 * past, "{slow}");
        assert!(at(mill, 0.0, 0.0) == 0.0 && at(ship, 0.0, 5.0) == 0.0);
        // blades of one block round a hub are a rotor too; a ship with a row of blades on it is none
        let small = w.rigid.spawn(IVec3::new(1, 1, 3), vec![blade, hub, blade], DVec3::Z * 9.0, DQuat::IDENTITY, false);
        let mut cells = vec![blade; 17];
        cells[0] = engine::blocks::BLOCKS.id("cockpit");
        let trim = w.rigid.spawn(IVec3::new(1, 1, 17), cells, DVec3::Z * 9.0, DQuat::IDENTITY, false);
        let mut heard = |id: u32, later: f64| {
            w.rigid.get_mut(id).unwrap().shape();
            let mut s = Seen::new(w.rigid.get(id).unwrap().clone(), t0);
            (s.was.1, s.span) = (DQuat::from_rotation_x(-0.5), TICK_S);
            s.swish(t0 + std::time::Duration::from_secs_f64(later), DVec3::Z)
        };
        assert!(heard(small, TICK_S) > 0.0 && heard(trim, TICK_S) == 0.0);
        assert!(heard(mill, TICK_S) > 0.0 && heard(mill, 1.0) == 0.0, "no news of it: it stands");
        let rows = crate::audio::parse(crate::audio::ROWS_TOML).unwrap();
        let rides = [(crate::rovers::BOAT, crate::rovers::BOAT_M), (crate::carts::ROLL, crate::carts::HEARD), (crate::frame::hear::LIFT, crate::frame::hear::LIFT_M)];
        for (name, far) in [(MILL, MILL_M), (PROPELLER, PROPELLER_M)].into_iter().chain(rides) {
            assert_eq!(rows.iter().find(|r| r.name == name).unwrap().reach, far, "{name}");
        }
    }

    /// A hull's blocks in flight know the sides they join on, so its walls look as they did on its pad.
    #[test]
    fn a_flying_hulls_blocks_know_the_sides_they_join_on() {
        let w = World::new(256, 32, 1);
        let mut bodies = engine::rigid::Bodies::default();
        let p = w.bodies[0].centre + w.bodies[0].spawn * 300.0;
        let [hull, stone, glass] = ["ship hull", "stone", "glass"].map(|n| engine::blocks::BLOCKS.id(n));
        bodies.spawn(IVec3::new(6, 1, 1), vec![hull, hull, hull, stone, glass, glass], p, DQuat::IDENTITY, false);
        let t0 = Instant::now();
        let mut seen = BTreeMap::new();
        take(&w, &mut seen, ToClient::Rigid { full: bodies.list.clone(), poses: vec![], gone: vec![], loose: vec![] }, t0);
        let got: Vec<_> = cubes(&w, &seen, p, t0, None, &|_| None).iter().map(|q| (q.info & JOINED_BIT != 0).then_some(q.b >> 26)).collect();
        assert_eq!(got, [Some(1), Some(3), Some(2), None, Some(1), Some(2)], "+x, both, -x, stone joins nothing, and two panes are one window");
    }

    #[test]
    fn a_pose_eases_over_a_tick_and_a_hidden_cell_is_not_drawn() {
        let w = World::new(256, 32, 1);
        let mut bodies = engine::rigid::Bodies::default();
        let p = w.bodies[0].centre + w.bodies[0].spawn * 300.0;
        let stone = engine::blocks::BLOCKS.id("stone");
        bodies.spawn(IVec3::splat(3), vec![stone; 27], p, DQuat::IDENTITY, false);
        let t0 = Instant::now();
        let mut seen = BTreeMap::new();
        take(&w, &mut seen, ToClient::Rigid { full: bodies.list.clone(), poses: vec![], gone: vec![], loose: vec![] }, t0);
        assert_eq!(cubes(&w, &seen, p, t0, None, &|_| None).len(), 26, "the middle of a 3-cube is hidden");
        take(&w, &mut seen, ToClient::Rigid { full: vec![], poses: vec![(0, (p + DVec3::X).to_array(), DQuat::IDENTITY.to_array())], gone: vec![], loose: vec![] }, t0);
        let half = t0 + std::time::Duration::from_secs_f64(0.5 / engine::net::TICK_HZ);
        assert!((seen[&0].pose(half).0 - (p + DVec3::X * 0.5)).length() < 1e-6, "half way at half a tick (a Duration is whole nanoseconds)");
        assert!((seen[&0].pose(t0 + std::time::Duration::from_secs(1)).0 - (p + DVec3::X)).length() < 1e-9);
        take(&w, &mut seen, ToClient::Rigid { full: vec![], poses: vec![], gone: vec![0], loose: vec![] }, t0);
        assert!(seen.is_empty());
    }

    /// A body met before the models are loaded (a ship in flight as one joins) is drawn by them once they are.
    #[test]
    fn a_body_seen_before_its_models_are_loaded_takes_them_up() {
        let w = World::new(256, 32, 1);
        let mut bodies = engine::rigid::Bodies::default();
        let p = w.bodies[0].centre + w.bodies[0].spawn * 300.0;
        bodies.spawn(IVec3::ONE, vec![engine::blocks::BLOCKS.id("ship nose")], p, DQuat::IDENTITY, false);
        let t0 = Instant::now();
        let mut seen = BTreeMap::new();
        take(&w, &mut seen, ToClient::Rigid { full: bodies.list.clone(), poses: vec![], gone: vec![], loose: vec![] }, t0);
        let drawn = |scale: &dyn Fn(&str) -> Option<f32>| (cubes(&w, &seen, p, t0, None, scale).len(), modelled(&w, &seen, p, t0, None, scale).len());
        assert_eq!(drawn(&|_| None), (1, 0), "a cube meanwhile");
        assert_eq!(drawn(&|_| Some(1.0)), (0, 1));
    }

    /// The demo turbine's rotor (a hub and two blades of 9) seen turning: what `cubes` and `modelled` cost a frame, each model name
    /// looked up in a list of 450 as the renderer's is. `cargo test --profile play -p client --lib rotor_draw_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn rotor_draw_cost() {
        let w = World::new(256, 32, 1);
        let mut bodies = engine::rigid::Bodies::default();
        let p = w.bodies[0].centre + w.bodies[0].spawn * 300.0;
        let id = |n: &str| engine::blocks::BLOCKS.id(n);
        let mut cells = vec![engine::blocks::AIR; 19];
        for z in 0..19 {
            cells[z] = id(if z == 9 { "windmill hub" } else { "windmill blade" });
        }
        bodies.spawn(IVec3::new(1, 1, 19), cells, p, DQuat::IDENTITY, false);
        let t0 = Instant::now();
        let mut seen = BTreeMap::new();
        take(&w, &mut seen, ToClient::Rigid { full: bodies.list.clone(), poses: vec![], gone: vec![], loose: vec![] }, t0);
        let names: Vec<String> = (0..450).map(|k| format!("model {k}")).chain(["windmill hub", "windmill blade root", "windmill blade middle", "windmill blade tip"].map(String::from)).collect();
        let find = |n: &str| names.iter().position(|m| m == n).map(|_| 1.0f32);
        let n = 20_000;
        let t = Instant::now();
        let mut k = 0;
        for _ in 0..n {
            k += cubes(&w, &seen, p, t0, None, &find).len() + modelled(&w, &seen, p, t0, None, &find).len();
        }
        println!("rotor draw: {:.2} us a frame ({k})", t.elapsed().as_secs_f64() * 1e6 / n as f64);
    }

    /// A ship going evenly is drawn going evenly, though its news comes in a frame early or late (frames of 1/60 s, ticks of 1/20 s that come up to
    /// 12 ms late): it went up to a third too fast and too slow by turns, and the sky and its path shook with it.
    #[test]
    fn a_ship_is_drawn_going_evenly_though_its_news_does_not_come_so() {
        let w = World::new(256, 32, 1);
        let mut bodies = engine::rigid::Bodies::default();
        let id = bodies.spawn(IVec3::ONE, vec![engine::blocks::BLOCKS.id("ship hull")], DVec3::ZERO, DQuat::IDENTITY, false);
        let t0 = Instant::now();
        let mut seen = BTreeMap::from([(id, Seen::new(bodies.get(id).unwrap().clone(), t0))]);
        let (mut told, mut last, mut most) = (0u32, 0.0f64, 0.0f64);
        for f in 0..600u32 {
            let t = f as f64 / 60.0;
            let now = t0 + std::time::Duration::from_secs_f64(t);
            let x = seen[&id].pose(now).0.x;
            if t > 2.0 {
                most = most.max(((x - last) * 60.0 / 360.0 - 1.0).abs());
            }
            last = x;
            while (told + 1) as f64 / 20.0 + (told * 7 % 13) as f64 * 1e-3 <= t {
                told += 1;
                take(&w, &mut seen, ToClient::Rigid { full: vec![], poses: vec![(id, [360.0 * told as f64 / 20.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0])], gone: vec![], loose: vec![] }, now);
            }
        }
        assert!(most < 0.1, "{:.0} % off its even pace", most * 100.0);
    }

    /// News taken in after the frame's eye was worked out leaves a body, that frame, where the eye had it, however fast it goes.
    #[test]
    fn news_within_a_frame_does_not_move_the_ship_from_under_the_eye() {
        let w = World::new(768, 256, 1);
        let mut bodies = engine::rigid::Bodies::default();
        let id = bodies.spawn(IVec3::ONE, vec![engine::blocks::BLOCKS.id("ship hull")], DVec3::ZERO, DQuat::IDENTITY, false);
        let t0 = Instant::now();
        let mut seen = BTreeMap::from([(id, Seen::new(bodies.get(id).unwrap().clone(), t0))]);
        let news = |k: f64| ToClient::Rigid { full: vec![], poses: vec![(id, [750.0 * k, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0])], gone: vec![], loose: vec![] };
        take(&w, &mut seen, news(1.0), t0);
        let eye = t0 + std::time::Duration::from_millis(30);
        let had = seen[&id].pose(eye).0;
        take(&w, &mut seen, news(2.0), eye);
        assert!((had.x - 450.0).abs() < 1e-6 && seen[&id].pose(eye).0 == had, "{had} {}", seen[&id].pose(eye).0);
    }
}
