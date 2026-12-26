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
//! Only what is in front of the bearing turns: blades at most 3 layers out along its axle, and the frame (steel, iron, planks, logs, the
//! hub) that joins them to it, never a tower, a wall or a tree beside them. The rotor's own inertia (its cells' m r²) is its line's.
//! Stopped, each cell goes back to its place, or the nearest free cell round it, or lies there as an item: nothing is lost.
//!
//! A running mill is saved as its body (a debris body, with the world's bodies) and found again after a load by its bearing in the body's
//! own empty cell; one no bearing claims falls and settles back into blocks as debris does.
//! shortcut: the body passes through what is in its way; nothing in front of it (a building, another mill) takes any of its wind.
use engine::factory::Why;
use engine::notice::{Notice, Tone};
use super::*;
use engine::blocks::{AIR, BLOCKS};
use glam::{DQuat, IVec3};

/// The share of the wind's power through the swept disc its blades take at best: 0.45 (a modern three-bladed rotor; Betz's limit 0.593).
pub const CP: f64 = 0.45;
/// The tips' speed over the wind's at which it runs away unloaded: 7, a modern rotor's tip speed ratio (a slow, calm turn). Its torque
/// falls evenly from standing to nothing there, so its best (`power`) is at half that, 3.5, and it never runs away.
pub const TIP: f64 = 7.0;
/// The share of its disc covered by blade at which it takes all it can: 0.06 (a modern rotor's blades cover some 5 %; a blade block's
/// drawn blade is about 0.4 m of chord), so two long arms of blades are a full rotor.
pub const BEST_COVER: f64 = 0.06;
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
/// How deep in front of the bearing, along its axle, its rotor is taken from, layers.
pub const DEPTH: i32 = 3;
/// The most cells looked through for its blades (past it the rest are not found).
const SEARCH: usize = 4096;
/// The masses of a rotor's cells, kg, for its inertia: a blade (a hollow aluminium shell a metre long) and the rest (hub, frame)
/// (taste defaults).
const BLADE_KG: f64 = 50.0;
const FRAME_KG: f64 = 200.0;
/// The most the drawn body turns in a tick, rad: under half a turn, so a pose eased between ticks the short way round always turns it
/// forward (the shaft's speed itself is not held to it).
pub const MAX_TURN: f64 = 1.0;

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

/// Its rotor's torque standing, N m, and its runaway speed, rad/s: T0 = 2 ρ A v² R Cp / TIP and omega_run = TIP v / R, the torque
/// falling evenly from T0 to nothing at omega_run, whose best (at half of it) is `power`.
pub fn rotor(v: f64, cos: f64, rho: f64, radius: f64, blades: usize) -> (f64, f64) {
    let v = driving(v, cos);
    if v <= 0.0 || radius <= 0.0 {
        return (0.0, 0.0);
    }
    let area = std::f64::consts::PI * radius * radius;
    (2.0 * rho * area * v * v * radius * cp(blades, radius) / TIP, TIP * v / radius)
}

/// Its torque at `omega` rad/s, N m (`rotor`).
pub fn torque(omega: f64, v: f64, cos: f64, rho: f64, radius: f64, blades: usize) -> f64 {
    let (t0, run) = rotor(v, cos, rho, radius, blades);
    if run > 0.0 { t0 * (1.0 - omega.abs() / run).max(0.0) } else { 0.0 }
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

pub use engine::links::is_blade;

/// Whether block `m` is part of a windmill's body: a blade (either way turned), or frame (the windmill hub, steel, iron, planks, any log).
pub fn glue(m: u16) -> bool {
    is_blade(m) || engine::links::rotor_frame(m) && !is_bearing(m)
}

/// The cell `o` grid steps from `at`, folded over a face's edge as `rigid::settle` does; none under the ground's floor.
fn step(world: &World, at: Block, o: IVec3) -> Option<Block> {
    let p = at.pos + o;
    let (f, i, j) = engine::world::fold(at.face as usize, p.x, p.y, world.bodies[at.body as usize].n);
    (p.z >= 0).then_some(Block { face: f as u8, pos: IVec3::new(i, j, p.z), ..at })
}

/// A body's rotor about the axle through `pivot` along `axis`: its blades, the radius they sweep (to a blade's outer edge), and its
/// inertia about the axle, kg m² (each cell's m r², and m/6 its own as a cube's).
fn rotor_of(body: &engine::rigid::Rigid, pivot: DVec3, axis: DVec3) -> (usize, f64, f64) {
    let (mut blades, mut radius, mut inertia) = (0, 0.0f64, 0.0);
    for z in 0..body.dims.z {
        for y in 0..body.dims.y {
            for x in 0..body.dims.x {
                let c = IVec3::new(x, y, z);
                let m = body.cell(c);
                if m == AIR {
                    continue;
                }
                let p = body.to_world(c.as_dvec3() + 0.5) - pivot;
                let r = (p - axis * p.dot(axis)).length();
                let kg = if is_blade(m) { BLADE_KG } else { FRAME_KG };
                inertia += kg * (r * r + 1.0 / 6.0);
                if is_blade(m) {
                    blades += 1;
                    radius = radius.max(r + 0.5);
                }
            }
        }
    }
    (blades, radius, inertia)
}

/// The world's axle of a bearing along grid axis `ax` (i or j) whose cell's frame is `cell_turn`'s (`rot`, `flip`): the body's own x or y
/// turned to the world, so a quarter turn about it maps the body's cells onto themselves (the grid's j need not be square to its i).
fn axle(rot: DQuat, flip: bool, ax: IVec3) -> DVec3 {
    rot * if ax.x != 0 { DVec3::X * ax.x as f64 } else { DVec3::Y * if flip { -ax.y } else { ax.y } as f64 }
}

/// The tests' three-bladed rotor (across the axle, up, from the steel hub): one arm straight up, two down as
/// steps at about 30 degrees under the level, 4.5 m long; 16 blades.
pub const SAMPLE: [(i32, i32); 16] = [(0, 1), (0, 2), (0, 3), (0, 4), (-1, 0), (-1, -1), (-2, -1), (-3, -1), (-3, -2), (-4, -2), (1, 0), (1, -1), (2, -1), (3, -1), (3, -2), (4, -2)];

/// The `/windmill` turbine's hub height over the ground, m, and each of its two blades' length, blocks.
pub const DEMO_UP: i32 = 18;
pub const DEMO_ARM: i32 = 9;

/// A windmill turning: its bearing, its body, the world's axle through the bearing's middle, its blades and the disc they sweep, and
/// the wind along it at the last look (hub wind m/s, the cosine to the axle, the air's density).
#[derive(Clone, Debug)]
pub(super) struct Mill {
    pub bearing: Block,
    pub body: u32,
    pub axis: DVec3,
    pub blades: usize,
    pub radius: f64,
    pub inertia: f64,
    pub wind: (f64, f64, f64),
}

impl Mill {
    /// Why no wind drives it, or None while one does.
    fn lacks(&self) -> Option<Why> {
        let (v, cos, _) = self.wind;
        match () {
            _ if driving(v, cos) > 0.0 => None,
            _ if self.bearing.body != 0 => Some(Why::Windless),
            _ if v > CUT_OUT => Some(Why::Furled),
            _ => Some(Why::Calm),
        }
    }
}

impl Server {
    /// The place button on a windmill bearing: its blades gathered into a turning body, told to the user, or a turning one stopped.
    pub(super) fn use_bearing(&mut self, i: usize, at: Block, changed: &mut Vec<(Block, u16)>) {
        let mut tone = Tone::Info;
        let line = match self.mills.iter().position(|m| m.bearing == at) {
            Some(k) => {
                let moved = self.stop_mill(k, changed);
                if moved == 0 {
                    return self.clients[i].tell(Notice::over("windmill"));
                }
                format!("the windmill stops; {moved} blocks found their place taken and were set beside it")
            }
            None => match self.start_mill(at, changed) {
                Ok(m) => match m.lacks() {
                    None => format!("the windmill turns: {} blades, {:.0} W in the wind there is now", m.blades, power(m.wind.0, m.wind.1, m.wind.2, m.radius, m.blades)),
                    Some(why) => {
                        tone = Tone::Care;
                        format!("the windmill stands still: {}", why.needs(None).to_lowercase())
                    }
                },
                Err(e) => {
                    tone = Tone::Care;
                    e
                }
            },
        };
        self.clients[i].tell(Notice::told(tone, "windmill", &line));
    }

    /// The rotor in front of the bearing at `at` on side `front` (one end of its axle), as grid steps from it: from the cell on that end,
    /// through blades and frame no more than `DEPTH` out and `MAX_R` from the axle, the blades and the frame on the way to them (fewest
    /// frame cells first, so a log or a wall beside the blades is never on it); and how many blades.
    fn rotor_cells(&self, at: Block, front: IVec3) -> (Vec<IVec3>, usize) {
        let off_axis = |o: IVec3| (o - front * o.dot(front)).as_dvec3().length();
        let glued = |o: IVec3| step(&self.world, at, o).is_some_and(|b| glue(self.world.block(b)));
        if !glued(front) {
            return (Vec::new(), 0);
        }
        let blade = |o: IVec3| step(&self.world, at, o).is_some_and(|b| is_blade(self.world.block(b)));
        // (a search by the frame cells on the way: a blade costs nothing to pass, frame one)
        let cost = |o: IVec3| (!blade(o)) as u32;
        let mut best: std::collections::BTreeMap<[i32; 3], (u32, IVec3)> = Default::default();
        let mut todo = std::collections::VecDeque::from([(cost(front), front, front)]);
        while let Some((d, o, from)) = todo.pop_front() {
            if best.get(&o.to_array()).is_some_and(|b| b.0 <= d) {
                continue;
            }
            best.insert(o.to_array(), (d, from));
            if best.len() >= SEARCH {
                break;
            }
            for s in [IVec3::X, IVec3::Y, IVec3::Z, -IVec3::X, -IVec3::Y, -IVec3::Z] {
                let n = o + s;
                if (1..=DEPTH).contains(&n.dot(front)) && off_axis(n) <= MAX_R && glued(n) {
                    let c = cost(n);
                    let e = (d + c, n, o);
                    if c == 0 { todo.push_front(e) } else { todo.push_back(e) }
                }
            }
        }
        let mut keep = std::collections::BTreeSet::new();
        let mut blades = 0;
        for (&o, _) in best.iter().filter(|(o, _)| blade(IVec3::from_array(**o))) {
            blades += 1;
            let mut o = IVec3::from_array(o);
            while keep.insert(o.to_array()) && o != front {
                o = best[&o.to_array()].1;
            }
        }
        (keep.into_iter().map(IVec3::from_array).collect(), blades)
    }

    /// The bearing at `at`'s rotor (`rotor_cells`, on the end of its axle with more blades) taken out of the world into a body that turns.
    pub(super) fn start_mill(&mut self, at: Block, changed: &mut Vec<(Block, u16)>) -> Result<Mill, String> {
        let m = self.world.block(at);
        let d = BLOCKS.get(m).filter(|_| is_bearing(m)).ok_or("no windmill bearing there")?;
        let t = engine::edit::TURNS[d.turn as usize];
        let ax = IVec3::new(t[0], t[1], 0);
        let ((seen, blades), front) = [ax, -ax].map(|f| (self.rotor_cells(at, f), f)).into_iter().reduce(|a, b| if b.0.1 > a.0.1 { b } else { a }).unwrap();
        if blades == 0 {
            return Err("no blades on the bearing: build blades on an end of its axle (joined through a hub, steel, planks or logs), then use it".into());
        }
        if seen.len() > MAX_CELLS {
            return Err(format!("too big to turn: a windmill bearing turns at most {MAX_CELLS} blocks"));
        }
        let (lo, hi) = seen.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), o| (lo.min(*o), hi.max(*o)));
        // (the bearing's own cell in the box too: its middle is the pivot the body is placed by)
        let (lo, hi) = (lo.min(IVec3::ZERO), hi.max(IVec3::ZERO));
        let dims = hi - lo + 1;
        let (rot, flip) = engine::rigid::cell_turn(&self.world, at);
        // (the body's own cells as the grid's there: x along i, z up, y along j or against it)
        let local = |o: IVec3| IVec3::new(o.x - lo.x, if flip { hi.y - o.y } else { o.y - lo.y }, o.z - lo.z);
        let mut cells = vec![AIR; (dims.x * dims.y * dims.z) as usize];
        for &o in &seen {
            let Some(b) = step(&self.world, at, o) else { continue };
            let c = local(o);
            cells[((c.z * dims.y + c.y) * dims.x + c.x) as usize] = self.world.block(b);
            self.world.set_block(b, AIR);
            changed.push((b, AIR));
        }
        let pivot = self.world.block_centre(at);
        let axis = axle(rot, flip, front.abs());
        // (debris: one no bearing claims after a load falls and settles back into blocks; the solver never steps it while it turns)
        let id = self.world.rigid.spawn(dims, cells, DVec3::ZERO, rot, true);
        let body = self.world.rigid.get_mut(id).expect("just spawned");
        body.pos = pivot - (body.to_world(local(IVec3::ZERO).as_dvec3() + 0.5) - body.pos);
        let (blades, radius, inertia) = rotor_of(body, pivot, axis);
        let mill = Mill { bearing: at, body: id, axis, blades, radius, inertia, wind: self.mill_wind(at, axis) };
        self.mills.push(mill.clone());
        Ok(mill)
    }

    /// The mill `k` stopped: its body turned on to its nearest quarter turn about the axle and set back into the grid's cells by their steps
    /// from the bearing. A cell whose place is taken goes into the nearest free cell round it (or up to 8 over it), as settling debris
    /// does, else lies there as an item: nothing is lost. How many did not go back to their own place.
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
        let mut later = Vec::new();
        for z in 0..body.dims.z {
            for y in 0..body.dims.y {
                for x in 0..body.dims.x {
                    let c = IVec3::new(x, y, z);
                    let blk = body.cell(c);
                    if blk == AIR {
                        continue;
                    }
                    // (by the grid's own steps from the bearing, as it was gathered: a grid's cell is not everywhere a metre wide)
                    let wp = body.to_world(c.as_dvec3() + 0.5);
                    let l = (rot0.inverse() * (wp - pivot)).round().as_ivec3();
                    match step(&self.world, m.bearing, IVec3::new(l.x, if flip { -l.y } else { l.y }, l.z)) {
                        Some(b) if self.world.block(b) == AIR => {
                            self.world.set_block(b, blk);
                            changed.push((b, blk));
                        }
                        b => later.push((b.unwrap_or_else(|| self.world.block_at(wp)), wp, blk)),
                    }
                }
            }
        }
        let moved = later.len();
        for (at, wp, blk) in later {
            let mut round: Vec<Block> = (0..27).filter_map(|k| step(&self.world, at, IVec3::new(k % 3 - 1, (k / 3) % 3 - 1, k / 9 - 1))).collect();
            round.sort_by(|p, q| self.world.block_centre(*p).distance(wp).total_cmp(&self.world.block_centre(*q).distance(wp)));
            let free = round.into_iter().chain((2..8).filter_map(|k| step(&self.world, at, IVec3::Z * k))).find(|t| self.world.block(*t) == AIR);
            match free {
                Some(t) => {
                    self.world.set_block(t, blk);
                    changed.push((t, blk));
                }
                None => self.knock_off(at, blk),
            }
        }
        moved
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
            if (self.tick + k as u64).is_multiple_of(TICK_HZ as u64) {
                self.mills[k].wind = self.mill_wind(m.bearing, m.axis);
            }
            let w = self.shaft_speed(m.bearing);
            let pivot = self.world.block_centre(m.bearing);
            let q = DQuat::from_axis_angle(m.axis, (w * self.dt).clamp(-MAX_TURN, MAX_TURN));
            let body = self.world.rigid.get_mut(m.body).expect("checked above");
            body.rot = (q * body.rot).normalize();
            body.pos = pivot + q * (body.pos - pivot);
            // (its spin is not the solver's, and not kept: a rotor no bearing claims after a load falls from rest, not flung, the review)
            (body.w, body.v, body.asleep, body.idle) = (DVec3::ZERO, DVec3::ZERO, false, 0.0);
            k += 1;
        }
    }

    /// `/windmill`'s turbine for player `i` (`demo_windmill`), as a player builds one from general blocks: its bearing, and every block
    /// it puts: a tower of white steel down from under the nacelle through the air to the ground (at most `DEMO_UP`), an iron ladder up
    /// its side to the nacelle, the bearing, a shaft behind it, the hub and the blades.
    pub(super) fn demo_plan(&self, i: usize) -> (Block, Vec<(Block, u16)>) {
        let c = &self.clients[i];
        let (feet, fwd) = (c.phys.pos, c.phys.fwd);
        let ground = self.world.block_at(feet - phys::up(&self.world, feet) * 0.5);
        let centre = self.world.block_centre(ground);
        let along = |v: IVec3| (self.world.block_centre(Block { pos: ground.pos + v, ..ground }) - centre).normalize().dot(fwd);
        let ahead = [IVec3::X, IVec3::Y, -IVec3::X, -IVec3::Y].into_iter().max_by(|a, b| along(*a).total_cmp(&along(*b))).unwrap();
        let across = IVec3::new(-ahead.y, ahead.x, 0);
        let bearing = Block { pos: ground.pos + ahead * 14 + IVec3::Z * DEMO_UP, ..ground };
        let at = |x: i32, y: i32, z: i32| Block { pos: bearing.pos - ahead * x + across * y + IVec3::Z * z, ..bearing };
        let turn = if ahead.x != 0 { "" } else { " 1" };
        // (the tower white steel from under the nacelle through the air to the ground, an iron ladder up its side facing it)
        let tower: Vec<Block> = (1..DEMO_UP + 1).map(|z| at(0, 0, -z)).take_while(|b| self.world.block(*b) == AIR).collect();
        let wall = -across;
        let k = engine::edit::TURNS.iter().position(|t| IVec3::new(t[0], t[1], 0) == wall).unwrap_or(0);
        let ladder = BLOCKS.placeable().find(|d| d.faces == Some(BLOCKS.id("iron ladder")) && d.turn as usize == k).map_or(BLOCKS.id("iron ladder"), |d| d.id);
        let mut put: Vec<(Block, u16)> = tower.iter().map(|&b| (b, BLOCKS.id("white steel"))).collect();
        put.extend((0..=tower.len() as i32).map(|z| at(0, 1, -z)).take_while(|b| self.world.block(*b) == AIR).map(|b| (b, ladder)));
        put.extend([(at(0, 0, 0), format!("windmill bearing{turn}")), (at(-1, 0, 0), format!("wooden shaft{turn}")), (at(1, 0, 0), format!("windmill hub{turn}"))].map(|(b, n)| (b, BLOCKS.id(&n))));
        put.extend((1..=DEMO_ARM).flat_map(|k| [k, -k]).map(|z| (at(1, 0, z), BLOCKS.id(&format!("windmill blade{turn}")))));
        (bearing, put)
    }

    /// `/windmill` ([draft]): a modern wind turbine 14 m ahead of player `i`: a white steel tower with an iron ladder, the bearing as its nacelle `DEMO_UP` m up
    /// with a wooden shaft behind it (in the nacelle's tail), a hub, and two straight blades of `DEMO_ARM`, up and down, its disc square
    /// to the look; set turning; what was done. Refused where anything stands in its place (it never overwrites, the review).
    pub(super) fn demo_windmill(&mut self, i: usize, changed: &mut Vec<(Block, u16)>) -> String {
        // (its tower goes down to the ground: from orbit there is none, and no cells to build in)
        if self.world.altitude(self.clients[i].phys.pos) > engine::world::AMP + engine::world::BUILD_HEADROOM - (DEMO_UP + DEMO_ARM) as f64 {
            return "too high up: stand near the ground first".into();
        }
        let (bearing, put) = self.demo_plan(i);
        if put.iter().any(|(b, _)| self.world.block(*b) != AIR) {
            return "no room for a wind turbine 14 m ahead: its nacelle, hub and blades need open air (turn to an open view)".into();
        }
        for &(b, m) in &put {
            self.world.set_block(b, m);
            changed.push((b, m));
        }
        self.note_shafts(&put);
        match self.start_mill(bearing, changed) {
            Ok(m) => format!("a wind turbine 14 m ahead: {} blades sweep {:.1} m across, {:.0} W at its best in the wind along it now (use its bearing to stop it)", m.blades, m.radius * 2.0, power(m.wind.0, m.wind.1, m.wind.2, m.radius, m.blades)),
            Err(e) => e,
        }
    }

    /// What the windmill bearing at `k` is to its line now ([draft]): its rotor in the wind along it at the last look (`rotor`), its
    /// inertia the rotor's; nothing for one that is not turning.
    pub(super) fn mill_now(&self, k: PileKey) -> engine::shaft::Now {
        let Some(m) = self.mills.iter().find(|m| key(m.bearing) == k) else { return engine::shaft::Now::Shaft };
        let (v, cos, rho) = m.wind;
        let (torque, run) = rotor(v, cos, rho, m.radius, m.blades);
        engine::shaft::Now::Wind { torque, run, inertia: m.inertia }
    }

    /// Why the windmill bearing at `b` does not turn, or None while the wind drives it.
    pub(super) fn mill_lacks(&self, b: Block) -> Option<Why> {
        let Some(m) = self.mills.iter().find(|m| m.bearing == b) else { return Some(Why::NoRotor) };
        m.lacks()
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
    /// east); nothing on a body without live air.
    pub(super) fn wind_on(&self, b: Block) -> (DVec3, f64) {
        let live = self.skies().of(b.body as usize);
        if b.body != 0 && live.is_none() {
            return (DVec3::ZERO, 0.0);
        }
        let b0 = &self.world.bodies[b.body as usize];
        let d = b0.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5);
        let sea = b0.sea.map_or(b0.radius, |s| b0.layer_r(s));
        let over = b0.layer_r(b.pos.z as f64) - sea;
        let (en, rho) = match live {
            Some(wx) => {
                let here = wx.here(d, over);
                let en = wx.wind_at(d, over);
                let en = self.force.filter(|_| b.body == 0).map_or(en, |f| f.here(engine::weather::Here { wind: en, ..here }, 0.0).wind);
                // (ρ = p M / (R T): the pressure the weather station reads at that height)
                let rho = match self.world.gases.get(b.body as usize).copied().flatten() {
                    Some(g) => {
                        let pa = engine::liquid::phases::pressure(&g, over, here.temp as f64, self.world.gravity(self.world.block_centre(b)).length()) * engine::world::air_left(over + sea - b0.radius);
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

    /// After a load: each windmill bearing whose rotor is a body (debris, not a stack, not taken) with the bearing's middle in an empty cell
    /// of its own and blocks on its axle turns it.
    fn find_mills(&mut self) {
        let bearings: Vec<Block> = self.shafts.cells().map(unkey).filter(|b| is_bearing(self.world.block(*b))).collect();
        for at in bearings {
            let Some(d) = BLOCKS.get(self.world.block(at)) else { continue };
            let t = engine::edit::TURNS[d.turn as usize];
            let ax = IVec3::new(t[0], t[1], 0);
            let pivot = self.world.block_centre(at);
            let ends = [ax, -ax].map(|o| self.world.block_centre(Block { pos: at.pos + o, ..at }));
            let taken: Vec<u32> = self.mills.iter().map(|m| m.body).chain(self.balloons.iter().map(|b| b.body)).chain(self.ships.iter().map(|s| s.body)).collect();
            let (rot, flip) = engine::rigid::cell_turn(&self.world, at);
            let axis = axle(rot, flip, ax);
            // (its own bearing only: its axle along the body's own x or y, and its middle in an empty cell on the box's end along it, as
            // a rotor is built in front of its bearing; a bearing inside another's rotor is neither, the review)
            let claims = |r: &engine::rigid::Rigid| {
                let l = r.to_local(pivot);
                let c = l.floor().as_ivec3();
                let mid = (l - l.floor() - 0.5).abs().max_element() < 0.05;
                let inside = c.cmpge(IVec3::ZERO).all() && c.cmplt(r.dims).all();
                let a = r.rot.inverse() * axis;
                let k = if a.x.abs() > 0.999 { 0 } else if a.y.abs() > 0.999 { 1 } else { return false };
                let end = c[k] == 0 || c[k] == r.dims[k] - 1;
                r.debris && r.loose.is_none() && !taken.contains(&r.id) && mid && inside && end && r.cell(c) == AIR && ends.iter().any(|p| r.solid(r.to_local(*p).floor().as_ivec3()))
            };
            let Some(body) = self.world.rigid.list.iter().find(|r| claims(r)) else { continue };
            let (blades, radius, inertia) = rotor_of(body, pivot, axis);
            let id = body.id;
            let wind = self.mill_wind(at, axis);
            self.mills.push(Mill { bearing: at, body: id, axis, blades, radius, inertia, wind });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two arms of eight blades: 16 blades sweeping 8.5 m round the axle, past the cover it needs.
    const BLADES: usize = 16;
    const R: f64 = 8.5;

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
        assert!(p(4, R) < p(8, R) && p(8, R) < p(14, R), "more blades, more covered");
        assert_eq!(p(16, R), p(40, R), "past `BEST_COVER` no more");
        assert!(p(16, R) < p(24, 11.0), "a bigger disc, fully bladed");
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
