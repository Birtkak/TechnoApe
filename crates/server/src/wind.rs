//! Server: the windmill ([draft], progression.md's Big power), as Create's: a `windmill bearing` is a shaft engine (data/shafts.toml)
//! whose axle runs along its turn. Blades and plain frame (planks, logs) built on either end of it in any pattern are gathered when it
//! is used into one rigid body, moved by this file about the bearing's axle at its shaft's speed (the solver leaves it alone, as it
//! does a balloon); used again, the body turns on to its nearest quarter turn and settles back into blocks.
//!
//! The wind drives it by real physics: its blades sweep a disc as wide as the farthest blade, the blades' count sets the share of it
//! covered, and the rotor's torque at its speed gives at its best ½ ρ A v³ Cp, from a cut-in speed, capped at a rated wind, furled
//! past a cut-out. Only the wind along its axle counts (the bearing does not turn to face it), and the wind is the weather grid's at
//! the hub's height over the sea (a hill reaches a higher layer), stronger up a tower by the power law of the wind's shear.
//!
//! A running mill is saved as its body (with the world's bodies) and found again after a load: the awake build in a cell on its axle.
//! shortcut: the body passes through what is in its way; settled, a cell whose place is taken is lost; the blades' own inertia is not
//! the line's; nothing in front of it (a building, another mill) takes any of its wind.
use super::*;
use engine::blocks::{AIR, BLOCKS};
use glam::{DQuat, IVec3};

/// The share of the wind's power through the swept disc its blades take at best: 0.45 (a modern three-bladed rotor; Betz's limit 0.593).
pub const CP: f64 = 0.45;
/// The tips' speed over the wind's at its best: a modern rotor's 7. Its torque falls evenly to nothing at twice that (the parabola of
/// Cp over the tip speed ratio), so it never runs away.
pub const TIP: f64 = 7.0;
/// The share of its disc covered by blade at which it takes all it can: 0.15 (taste default: a real rotor's blades cover some 5 %, but
/// a blade here is a metre wide).
pub const BEST_COVER: f64 = 0.15;
/// Under this wind along its axle, m/s, it stands.
pub const CUT_IN: f64 = 3.0;
/// Over this the blades spill what they cannot take: its power is the rated wind's.
pub const RATED: f64 = 12.0;
/// Over this hub wind, m/s, it is furled and stands (a storm).
pub const CUT_OUT: f64 = 25.0;
/// Air at sea level at 15 C, kg/m3: where there is no live air to read (a test's forced weather).
pub const RHO0: f64 = 1.225;
/// The height the weather's wind is taken at, m over the ground (a weather station's 10 m), and the shear's exponent (open country's
/// 1/7 power law): the wind at h is v (h / 10)^(1/7).
pub const REF_M: f64 = 10.0;
pub const SHEAR: f64 = 1.0 / 7.0;
/// The most cells a bearing turns, and how far from its axle, m (as Create's cap).
pub const MAX_CELLS: usize = 256;
pub const MAX_R: f64 = 12.0;

/// The wind at a hub `h` m over the ground, from the weather's wind `v` (taken at `REF_M`), m/s.
pub fn at_hub(v: f64, h: f64) -> f64 {
    v * (h.max(1.0) / REF_M).powf(SHEAR)
}

/// The share of the wind's power a rotor of `blades` blade blocks sweeping a disc of `radius` m takes at its best.
pub fn cp(blades: usize, radius: f64) -> f64 {
    let area = std::f64::consts::PI * radius * radius;
    if area <= 0.0 {
        return 0.0;
    }
    CP * (blades as f64 / area / BEST_COVER).min(1.0)
}

/// The wind that drives it, m/s: `v` along its axle (`cos` of the angle between them, either way), none under `CUT_IN` or with the hub
/// wind past `CUT_OUT`, the rated wind's past `RATED`.
fn driving(v: f64, cos: f64) -> f64 {
    let along = v * cos.abs();
    if along < CUT_IN || v > CUT_OUT {
        0.0
    } else {
        along.min(RATED)
    }
}

/// Its torque at `omega` rad/s, N m: T0 (1 - omega / omega_run), the torque standing T0 = ρ A v² R Cp / TIP and the runaway
/// omega_run = 2 TIP v / R, whose best (at half the runaway) is `power`.
pub fn torque(omega: f64, v: f64, cos: f64, rho: f64, radius: f64, blades: usize) -> f64 {
    let v = driving(v, cos);
    if v <= 0.0 || radius <= 0.0 {
        return 0.0;
    }
    let area = std::f64::consts::PI * radius * radius;
    let t0 = rho * area * v * v * radius * cp(blades, radius) / TIP;
    t0 * (1.0 - omega.abs() * radius / (2.0 * TIP * v)).max(0.0)
}

/// What it gives at its best speed, W: ½ ρ A v³ Cp of the wind that drives it.
pub fn power(v: f64, cos: f64, rho: f64, radius: f64, blades: usize) -> f64 {
    let v = driving(v, cos);
    0.5 * rho * std::f64::consts::PI * radius * radius * v * v * v * cp(blades, radius)
}

/// Whether block `m` is the windmill bearing, either way it is turned.
pub fn is_bearing(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| BLOCKS.get(d.upright()).is_some_and(|u| u.name == "windmill bearing"))
}

/// Whether block `m` is a windmill blade, either way it is turned.
pub fn is_blade(m: u16) -> bool {
    BLOCKS.get(BLOCKS.get(m).map_or(m, |d| d.upright())).is_some_and(|d| d.name == "windmill blade")
}

/// Whether block `m` is part of a windmill's body: a blade (either way turned), or plain frame (steel, iron, planks, any log).
fn glue(m: u16) -> bool {
    BLOCKS.get(m).map(|d| BLOCKS.get(d.upright()).unwrap_or(d)).is_some_and(|d| d.name == "windmill blade" || d.name == "steel" || d.name == "iron" || d.name == "planks" || d.name.ends_with(" log"))
}

/// The world's axle of a bearing along grid axis `ax` (i or j) whose cell's frame is `cell_turn`'s (`rot`, `flip`): the body's own x or y
/// turned to the world, so a quarter turn about it maps the body's cells onto themselves (the grid's j need not be square to its i).
fn axle(rot: DQuat, flip: bool, ax: IVec3) -> DVec3 {
    rot * if ax.x != 0 { DVec3::X * ax.x as f64 } else { DVec3::Y * if flip { -ax.y } else { ax.y } as f64 }
}

/// The sample three-bladed rotor of `/windmill` and the tests (across the axle, up, from the steel hub): one arm straight up, two down as
/// steps at about 30 degrees under the level, 4.5 m long; 16 blades.
pub const SAMPLE: [(i32, i32); 16] = [(0, 1), (0, 2), (0, 3), (0, 4), (-1, 0), (-1, -1), (-2, -1), (-3, -1), (-3, -2), (-4, -2), (1, 0), (1, -1), (2, -1), (3, -1), (3, -2), (4, -2)];

/// A windmill turning: its bearing, its body, the world's axle through the bearing's middle, its blades and the disc they sweep, and
/// the wind along it at the last look (hub wind m/s, the cosine to the axle, the air's density).
#[derive(Clone, Debug)]
pub(super) struct Mill {
    pub bearing: Block,
    pub body: u32,
    pub axis: DVec3,
    pub blades: usize,
    pub radius: f64,
    pub wind: (f64, f64, f64),
}

impl Server {
    /// The place button on a windmill bearing: its blades gathered into a turning body, or a turning one stopped; told to the user.
    pub(super) fn use_bearing(&mut self, i: usize, at: Block, changed: &mut Vec<(Block, u16)>) {
        let line = match self.mills.iter().position(|m| m.bearing == at) {
            Some(k) => {
                let lost = self.stop_mill(k, changed);
                if lost > 0 { format!("the windmill stops; {lost} blocks had no room and are lost") } else { "the windmill stops".into() }
            }
            None => match self.start_mill(at, changed) {
                Ok(m) => format!("the windmill turns: {} blades sweep {:.1} m across, {:.0} W at its best in the wind along it now", m.blades, m.radius * 2.0, power(m.wind.0, m.wind.1, m.wind.2, m.radius, m.blades)),
                Err(e) => e,
            },
        };
        self.clients[i].link.send(ToClient::Chat(line));
    }

    /// The bearing at `at`'s blades and frame, gathered from both ends of its axle, taken out of the world into a body that turns.
    pub(super) fn start_mill(&mut self, at: Block, changed: &mut Vec<(Block, u16)>) -> Result<Mill, String> {
        let m = self.world.block(at);
        let d = BLOCKS.get(m).filter(|_| is_bearing(m)).ok_or("no windmill bearing there")?;
        let t = engine::edit::TURNS[d.turn as usize];
        let ax = IVec3::new(t[0], t[1], 0);
        let mut seen = std::collections::BTreeSet::new();
        let mut todo: Vec<IVec3> = [ax, -ax].into_iter().filter(|o| glue(self.world.block(Block { pos: at.pos + *o, ..at }))).collect();
        let off_axis = |o: IVec3| (o - ax * o.dot(ax)).as_dvec3().length();
        while let Some(o) = todo.pop() {
            if !seen.insert(o.to_array()) {
                continue;
            }
            if seen.len() > MAX_CELLS || off_axis(o) > MAX_R {
                return Err(format!("too big to turn: a windmill bearing turns at most {MAX_CELLS} blocks, {MAX_R} m from its axle"));
            }
            for s in [IVec3::X, IVec3::Y, IVec3::Z, -IVec3::X, -IVec3::Y, -IVec3::Z] {
                let n = o + s;
                if n != IVec3::ZERO && !seen.contains(&n.to_array()) && glue(self.world.block(Block { pos: at.pos + n, ..at })) {
                    todo.push(n);
                }
            }
        }
        if seen.is_empty() {
            return Err("nothing on the bearing: build blades on an end of its axle (joined through planks or logs), then use it".into());
        }
        let seen: Vec<IVec3> = seen.into_iter().map(IVec3::from_array).collect();
        let (lo, hi) = seen.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), o| (lo.min(*o), hi.max(*o)));
        // (the bearing's own cell in the box too: its middle is the pivot the body is placed by)
        let (lo, hi) = (lo.min(IVec3::ZERO), hi.max(IVec3::ZERO));
        let dims = hi - lo + 1;
        let (rot, flip) = engine::rigid::cell_turn(&self.world, at);
        // (the body's own cells as the grid's there: x along i, z up, y along j or against it)
        let local = |o: IVec3| IVec3::new(o.x - lo.x, if flip { hi.y - o.y } else { o.y - lo.y }, o.z - lo.z);
        let mut cells = vec![AIR; (dims.x * dims.y * dims.z) as usize];
        let (mut blades, mut radius) = (0, 0.0f64);
        for &o in &seen {
            let b = Block { pos: at.pos + o, ..at };
            let m = self.world.block(b);
            let c = local(o);
            cells[((c.z * dims.y + c.y) * dims.x + c.x) as usize] = m;
            if is_blade(m) {
                blades += 1;
                radius = radius.max(off_axis(o) + 0.5);
            }
            self.world.set_block(b, AIR);
            changed.push((b, AIR));
        }
        let pivot = self.world.block_centre(at);
        let axis = axle(rot, flip, ax);
        let id = self.world.rigid.spawn(dims, cells, DVec3::ZERO, rot, false);
        let body = self.world.rigid.get_mut(id).expect("just spawned");
        body.pos = pivot - (body.to_world(local(IVec3::ZERO).as_dvec3() + 0.5) - body.pos);
        let mill = Mill { bearing: at, body: id, axis, blades, radius, wind: self.mill_wind(at, axis) };
        self.mills.push(mill.clone());
        Ok(mill)
    }

    /// The mill `k` stopped: its body turned on to its nearest quarter turn about the axle and set back into the grid's cells by their steps
    /// from the bearing, each into air only; how many found no room.
    pub(super) fn stop_mill(&mut self, k: usize, changed: &mut Vec<(Block, u16)>) -> usize {
        let m = self.mills.remove(k);
        let Some(mut body) = self.world.rigid.get(m.body).cloned() else { return 0 };
        self.world.rigid.remove(m.body);
        let pivot = self.world.block_centre(m.bearing);
        let (rot0, flip) = engine::rigid::cell_turn(&self.world, m.bearing);
        let q = body.rot * rot0.inverse();
        let a = 2.0 * q.xyz().dot(m.axis).atan2(q.w);
        let fix = DQuat::from_axis_angle(m.axis, (a / std::f64::consts::FRAC_PI_2).round() * std::f64::consts::FRAC_PI_2 - a);
        body.rot = (fix * body.rot).normalize();
        body.pos = pivot + fix * (body.pos - pivot);
        let mut lost = 0;
        for z in 0..body.dims.z {
            for y in 0..body.dims.y {
                for x in 0..body.dims.x {
                    let c = IVec3::new(x, y, z);
                    let blk = body.cell(c);
                    if blk == AIR {
                        continue;
                    }
                    // (by the grid's own steps from the bearing, as it was gathered: a grid's cell is not everywhere a metre wide)
                    let l = (rot0.inverse() * (body.to_world(c.as_dvec3() + 0.5) - pivot)).round().as_ivec3();
                    let b = Block { pos: m.bearing.pos + IVec3::new(l.x, if flip { -l.y } else { l.y }, l.z), ..m.bearing };
                    if self.world.block(b) == AIR {
                        self.world.set_block(b, blk);
                        changed.push((b, blk));
                    } else {
                        lost += 1;
                    }
                }
            }
        }
        lost
    }

    /// Every turning mill one tick on: its body turned about its axle by its bearing's shaft speed, its wind looked at again once a
    /// second; one whose bearing or body is gone stopped. After a load, the mills its bodies were are found first.
    pub(super) fn mills(&mut self, changed: &mut Vec<(Block, u16)>) {
        if !self.mills_found {
            self.mills_found = true;
            self.find_mills();
        }
        let mut k = 0;
        while k < self.mills.len() {
            let m = self.mills[k].clone();
            if !is_bearing(self.world.block(m.bearing)) || self.world.rigid.get(m.body).is_none() {
                self.stop_mill(k, changed);
                continue;
            }
            if (self.tick + k as u64) % TICK_HZ as u64 == 0 {
                self.mills[k].wind = self.mill_wind(m.bearing, m.axis);
            }
            let w = self.shaft_speed(m.bearing);
            let pivot = self.world.block_centre(m.bearing);
            let q = DQuat::from_axis_angle(m.axis, w * self.dt);
            let body = self.world.rigid.get_mut(m.body).expect("checked above");
            body.rot = (q * body.rot).normalize();
            body.pos = pivot + q * (body.pos - pivot);
            (body.w, body.v, body.asleep, body.idle) = (m.axis * w, (m.axis * w).cross(body.pos - pivot), false, 0.0);
            k += 1;
        }
    }

    /// `/windmill` ([draft]): the sample three-bladed windmill (`SAMPLE`) built 8 m ahead of player `i` on a granite tower, its hub 7 m up
    /// and its disc square to the look, a wooden shaft behind its bearing into a crusher, and set turning; what was done.
    pub(super) fn demo_windmill(&mut self, i: usize, changed: &mut Vec<(Block, u16)>) -> String {
        let c = &self.clients[i];
        let (feet, fwd) = (c.phys.pos, c.phys.fwd);
        let ground = self.world.block_at(feet - phys::up(&self.world, feet) * 0.5);
        let centre = self.world.block_centre(ground);
        let along = |v: IVec3| (self.world.block_centre(Block { pos: ground.pos + v, ..ground }) - centre).normalize().dot(fwd);
        let ahead = [IVec3::X, IVec3::Y, -IVec3::X, -IVec3::Y].into_iter().max_by(|a, b| along(*a).total_cmp(&along(*b))).unwrap();
        let across = IVec3::new(-ahead.y, ahead.x, 0);
        let bearing = Block { pos: ground.pos + ahead * 8 + IVec3::Z * 7, ..ground };
        let at = |x: i32, y: i32, z: i32| Block { pos: bearing.pos - ahead * x + across * y + IVec3::Z * z, ..bearing };
        let turn = if ahead.x != 0 { "" } else { " 1" };
        let mut put: Vec<(Block, u16)> = (1..7).map(|z| (at(0, 0, -z), BLOCKS.id("granite"))).collect();
        put.extend([(at(0, 0, 0), format!("windmill bearing{turn}")), (at(-1, 0, 0), format!("wooden shaft{turn}")), (at(-2, 0, 0), "crusher".into()), (at(1, 0, 0), "steel".into())].map(|(b, n)| (b, BLOCKS.id(&n))));
        put.extend(SAMPLE.iter().map(|&(y, z)| (at(1, y, z), BLOCKS.id(&format!("windmill blade{turn}")))));
        for &(b, m) in &put {
            self.world.set_block(b, m);
            changed.push((b, m));
        }
        self.note_shafts(&put);
        match self.start_mill(bearing, changed) {
            Ok(m) => format!("a windmill 8 m ahead: {} blades sweep {:.1} m across, {:.0} W at its best in the wind along it now (use its bearing to stop it)", m.blades, m.radius * 2.0, power(m.wind.0, m.wind.1, m.wind.2, m.radius, m.blades)),
            Err(e) => e,
        }
    }

    /// The share of its row's torque the windmill bearing at `k` gives now, its line at its speed of the last tick ([draft]; the
    /// engine's drive is torque x share x (1 - omega / speed)); 0 for one that is not turning.
    pub(super) fn mill_steam(&self, k: PileKey) -> f64 {
        let Some(m) = self.mills.iter().find(|m| key(m.bearing) == k) else { return 0.0 };
        let Some(engine::shaft::Kind::Engine { torque: most, speed }) = engine::shaft::SHAFTS.of(self.world.block(m.bearing)).map(|p| p.kind) else { return 0.0 };
        let w = self.shaft_speed(m.bearing);
        let (v, cos, rho) = m.wind;
        let t = torque(w, v, cos, rho, m.radius, m.blades);
        let room = most * (1.0 - w.abs() / speed);
        if room > 0.0 { (t / room).min(1.0) } else { 0.0 }
    }

    /// The wind at a bearing at `b` with its axle along `axis`: the hub wind (m/s, at its height over the ground by the shear), the
    /// cosine between it and the axle, and the air's density.
    pub(super) fn mill_wind(&self, b: Block, axis: DVec3) -> (f64, f64, f64) {
        let (w, rho) = self.wind_on(b);
        let v = w.length();
        if b.body != 0 || v < 1e-9 {
            return (0.0, 0.0, rho);
        }
        let b0 = &self.world.bodies[0];
        let d = b0.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5);
        let h = b0.layer_r(b.pos.z as f64 + 0.5) - b0.height(d);
        (at_hub(v, h), w.dot(axis) / v, rho)
    }

    /// The weather's wind at cell `b` (taken as at `REF_M` over the ground), in the world's frame, m/s, and the air's density there,
    /// kg/m3: the grid's layer at its height over the sea, at least a forced weather's (`/weather`; with no grid, a test's, from the
    /// east); nothing on another body.
    pub(super) fn wind_on(&self, b: Block) -> (DVec3, f64) {
        if b.body != 0 {
            return (DVec3::ZERO, 0.0);
        }
        let b0 = &self.world.bodies[0];
        let d = b0.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5);
        let sea = b0.sea.map_or(b0.radius, |s| b0.layer_r(s));
        let over = b0.layer_r(b.pos.z as f64) - sea;
        let (en, rho) = match self.weather.as_ref() {
            Some(wx) => {
                let here = wx.here(d, over);
                let en = wx.wind_at(d, over);
                let en = self.force.map_or(en, |f| f.here(engine::weather::Here { wind: en, ..here }, 0.0).wind);
                // (ρ = p M / (R T): the pressure the weather station reads at that height)
                let rho = match self.world.gases.first().copied().flatten() {
                    Some(g) => {
                        let pa = engine::liquid::phases::pressure(&g, over, here.temp as f64, self.world.gravity(self.world.block_centre(b)).length());
                        pa * g.molar / (8.314 * (here.temp as f64 + 273.15))
                    }
                    None => RHO0,
                };
                (en, rho)
            }
            None => (self.force.map_or([0.0; 2], |f| [f.wind, 0.0]), RHO0),
        };
        let east = DVec3::Z.cross(d).try_normalize().unwrap_or(DVec3::X);
        (east * en[0] as f64 + d.cross(east) * en[1] as f64, rho)
    }

    /// After a load: each windmill bearing with an awake build (not debris, not a stack, not a balloon) in a cell on its axle turns it.
    fn find_mills(&mut self) {
        let bearings: Vec<Block> = self.shafts.cells().map(unkey).filter(|b| is_bearing(self.world.block(*b))).collect();
        for at in bearings {
            let Some(d) = BLOCKS.get(self.world.block(at)) else { continue };
            let t = engine::edit::TURNS[d.turn as usize];
            let ax = IVec3::new(t[0], t[1], 0);
            let ends = [ax, -ax].map(|o| self.world.block_centre(Block { pos: at.pos + o, ..at }));
            let taken: Vec<u32> = self.mills.iter().map(|m| m.body).chain(self.balloons.iter().map(|b| b.body)).collect();
            let Some(body) = self.world.rigid.list.iter().find(|r| !r.asleep && !r.debris && r.loose.is_none() && !taken.contains(&r.id) && ends.iter().any(|p| r.solid(r.to_local(*p).floor().as_ivec3()))) else { continue };
            let (mut blades, mut radius) = (0, 0.0f64);
            let pivot = self.world.block_centre(at);
            let (rot, flip) = engine::rigid::cell_turn(&self.world, at);
            let axis = axle(rot, flip, ax);
            for z in 0..body.dims.z {
                for y in 0..body.dims.y {
                    for x in 0..body.dims.x {
                        let c = IVec3::new(x, y, z);
                        if is_blade(body.cell(c)) {
                            let p = body.to_world(c.as_dvec3() + 0.5) - pivot;
                            blades += 1;
                            radius = radius.max((p - axis * p.dot(axis)).length() + 0.5);
                        }
                    }
                }
            }
            let id = body.id;
            let wind = self.mill_wind(at, axis);
            self.mills.push(Mill { bearing: at, body: id, axis, blades, radius, wind });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three arms of four blades and more: 16 blades sweeping 4.5 m round the axle, past the cover it needs.
    const BLADES: usize = 16;
    const R: f64 = 4.5;

    #[test]
    fn no_output_under_the_cut_in_speed() {
        for v in [0.0, 1.0, 2.0, 2.99] {
            assert_eq!(power(v, 1.0, RHO0, R, BLADES), 0.0, "{v} m/s");
            assert_eq!(torque(0.0, v, 1.0, RHO0, R, BLADES), 0.0, "{v} m/s");
        }
        assert!(power(CUT_IN, 1.0, RHO0, R, BLADES) > 0.0);
    }

    #[test]
    fn output_rises_with_the_cube_of_the_wind_and_is_capped_at_rated() {
        let p = |v: f64| power(v, 1.0, RHO0, R, BLADES);
        assert!((p(6.0) / p(4.0) - 1.5f64.powi(3)).abs() < 1e-9 && (p(8.0) / p(4.0) - 8.0).abs() < 1e-9);
        // ½ ρ A v³ Cp at 6 m/s
        assert!((p(6.0) - 0.5 * RHO0 * std::f64::consts::PI * R * R * 216.0 * CP).abs() < 1e-6, "{}", p(6.0));
        assert!(p(11.0) < p(RATED) && p(RATED) == p(15.0) && p(15.0) == p(24.0));
        assert!(power(8.0, 1.0, 1.0, R, BLADES) < p(8.0), "thinner air gives less");
        // the torque's best over the rotor's speed is that power, at half its runaway
        for v in [4.0, 8.0, 20.0] {
            let best = (0..4000).map(|k| k as f64 * 0.005).map(|w| w * torque(w, v, 1.0, RHO0, R, BLADES)).fold(0.0, f64::max);
            assert!((best / p(v) - 1.0).abs() < 1e-3, "{v} m/s: {best} {}", p(v));
        }
    }

    #[test]
    fn it_stops_above_the_cut_out_speed() {
        assert!(power(CUT_OUT, 1.0, RHO0, R, BLADES) > 0.0);
        for v in [25.5, 30.0, 40.0] {
            assert_eq!(power(v, 1.0, RHO0, R, BLADES), 0.0, "{v} m/s");
            assert_eq!(torque(0.0, v, 1.0, RHO0, R, BLADES), 0.0, "{v} m/s");
        }
    }

    #[test]
    fn a_taller_hub_gives_more() {
        let on = |h: f64| power(at_hub(6.0, h), 1.0, RHO0, R, BLADES);
        let p: Vec<f64> = [5.0, 10.0, 20.0, 40.0].into_iter().map(on).collect();
        assert!(p.windows(2).all(|w| w[1] > w[0]), "{p:?}");
        // the 1/7 law: a hub four times as high gets 4^(3/7) the power
        assert!((on(40.0) / on(10.0) - 4f64.powf(3.0 / 7.0)).abs() < 1e-9);
    }

    #[test]
    fn more_blades_and_a_bigger_disc_give_more_and_none_gives_nothing() {
        let p = |blades: usize, r: f64| power(8.0, 1.0, RHO0, r, blades);
        assert_eq!(p(0, 0.0), 0.0, "a bearing with no blades");
        assert_eq!(p(0, R), 0.0);
        assert!(p(4, R) < p(8, R) && p(8, R) < p(16, R), "more blades, more covered");
        assert_eq!(p(16, R), p(40, R), "past `BEST_COVER` no more");
        assert!(p(16, R) < p(64, 9.0), "a bigger disc, fully bladed");
    }

    #[test]
    fn only_the_wind_along_its_axle_drives_it() {
        let p = |cos: f64| power(10.0, cos, RHO0, R, BLADES);
        assert_eq!(p(1.0), p(-1.0), "from either end");
        assert!((p(0.8) / p(1.0) - 0.8f64.powi(3)).abs() < 1e-9, "the wind along it, cubed");
        assert_eq!(p(0.0), 0.0, "side on");
        assert_eq!(p(0.25), 0.0, "2.5 m/s along it: under the cut-in");
    }
}
