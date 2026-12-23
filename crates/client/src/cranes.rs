//! Client: the ship a yard's cranes build from a plan ([number at merge], `server::cranes`), seen through where it is still to go, and the robots that
//! carry its blocks to their places. The robots are drawn alone: the server says no more than which cells were set.
use crate::fx::{self, FxGpu};
use crate::piles::Lying;
use crate::App;
use engine::blocks::AIR;
use engine::robots;
use engine::world::World;
use glam::{DVec3, IVec3};
use std::collections::BTreeMap;
use std::time::Instant;

/// The most cells drawn seen through, the nearest come first, how far off, m, and how large one is.
const GHOSTS: usize = 12_000;
const FAR: f64 = 260.0;
const SIZE: f32 = 0.8;
/// How far the eye goes before they are looked for anew, m.
const MOVED: f64 = 6.0;
/// The most robots drawn at a yard, how fast one flies, m/s, how long it stays at a block, s, and how long with nothing to do before it goes home.
const ROBOTS: usize = 32;
const SPEED: f64 = 14.0;
const STAYS: f64 = 0.7;
const IDLE: f64 = 5.0;
/// How far over a block it stays, m, how much larger than its item it is, and how large the block is that it carries.
const OVER: f64 = 1.6;
const BIG: f32 = 1.8;
const LOAD: f32 = 0.5;

/// One robot of the yard, in the cells of its body: where it set out, the block it goes to, what that is of, since when.
struct Robot {
    from: DVec3,
    to: DVec3,
    block: u16,
    since: Instant,
    sparked: bool,
}

impl Robot {
    fn secs(&self) -> f64 {
        (self.from.distance(self.to) / SPEED).max(0.6)
    }
    /// Where it is `t` seconds on its way: eased, in an arc over what stands between.
    fn at(&self, t: f64) -> DVec3 {
        let k = (t / self.secs()).clamp(0.0, 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        self.from.lerp(self.to, k) + DVec3::Z * (4.0 * k * (1.0 - k) * (self.from.distance(self.to) * 0.18).min(9.0))
    }
}

/// What a yard's cranes build.
pub(crate) struct Slip {
    lo: IVec3,
    dims: IVec3,
    cells: Vec<u16>,
    /// The cells of it that show, those with nothing of the ship on some side.
    skin: Vec<(IVec3, u16)>,
    /// Those near the eye that are still to go, in the body's cells, and where the eye was as they were looked for; None: look anew.
    near: Vec<(IVec3, u16)>,
    seen_from: Option<DVec3>,
    robots: Vec<Robot>,
}

impl Slip {
    fn new(lo: IVec3, dims: IVec3, cells: Vec<u16>) -> Slip {
        let mut s = Slip { lo, dims, cells, skin: Vec::new(), near: Vec::new(), seen_from: None, robots: Vec::new() };
        let all = (0..s.cells.len() as i32).map(|k| IVec3::new(k % dims.x, k / dims.x % dims.y, k / (dims.x * dims.y)));
        s.skin = all.filter(|c| s.cell(*c) != AIR && engine::pipes::FACES.iter().any(|d| s.cell(*c + *d) == AIR)).map(|c| (c, s.cell(c))).collect();
        s
    }

    fn cell(&self, c: IVec3) -> u16 {
        let inside = c.cmpge(IVec3::ZERO).all() && c.cmplt(self.dims).all();
        if inside { self.cells[((c.z * self.dims.y + c.y) * self.dims.x + c.x) as usize] } else { AIR }
    }

    /// The cells still to go nearest `eye` (both in the cells of `b`, whose yard's corner is at `o`), looked for again when it moved or some were set.
    fn look(&mut self, b: &engine::rigid::Rigid, o: IVec3, eye: DVec3) {
        if self.seen_from.is_some_and(|p| p.distance(eye) < MOVED) {
            return;
        }
        self.seen_from = Some(eye);
        let off = |c: IVec3| (c.as_dvec3() + 0.5).distance_squared(eye);
        let at = o + self.lo;
        self.near = self.skin.iter().map(|(c, m)| (*c + at, *m)).filter(|(c, _)| b.cell(*c) == AIR && off(*c) < FAR * FAR).collect();
        if self.near.len() > GHOSTS {
            self.near.select_nth_unstable_by(GHOSTS, |a, b| off(a.0).total_cmp(&off(b.0)));
            self.near.truncate(GHOSTS);
        }
    }

    /// The robots sent to the cells `set` (of the yard's body): each the one that is free nearest to it, or a new one from the store at `home`.
    fn send(&mut self, set: &[(IVec3, u16)], home: DVec3, now: Instant) {
        for &(c, m) in set {
            let to = c.as_dvec3() + DVec3::new(0.5, 0.5, 0.5 + OVER);
            let since = |r: &Robot| now.saturating_duration_since(r.since).as_secs_f64();
            let more = self.robots.len() < ROBOTS;
            let free = self.robots.iter_mut().filter(|r| since(r) > r.secs() + STAYS).min_by(|a, b| a.to.distance(to).total_cmp(&b.to.distance(to)));
            match free {
                Some(r) => *r = Robot { from: r.to, to, block: m, since: now, sparked: false },
                None if more => self.robots.push(Robot { from: home, to, block: m, since: now, sparked: false }),
                None => {}
            }
        }
    }
}

/// The yard's store on its porch, over it, from the yard's corner.
const HOME: DVec3 = DVec3::new(2.5, 24.5, 4.0);

/// The corner of the yard `b` is: its desk's cell less its place there (`server::yard`).
fn corner(b: &engine::rigid::Rigid) -> Option<IVec3> {
    let desk = engine::blocks::BLOCKS.id("elevator control desk");
    let k = b.cells.iter().position(|m| *m == desk)? as i32;
    Some(IVec3::new(k % b.dims.x, k / b.dims.x % b.dims.y, k / (b.dims.x * b.dims.y)) - engine::tether::YARD_DESK)
}

/// The yards' ships to be, by the yard's body.
#[derive(Default)]
pub(crate) struct Slips(BTreeMap<u32, Slip>);

impl Slips {
    /// `ToClient::Slipway` taken in.
    pub(crate) fn told(&mut self, body: u32, lo: [i32; 3], dims: [i32; 3], cells: Vec<u16>) {
        if cells.is_empty() {
            self.0.remove(&body);
        } else {
            self.0.insert(body, Slip::new(lo.into(), dims.into(), cells));
        }
    }

    /// Single cells of the bodies set (`ToClient::Cells`), as they are now in `world`.
    pub(crate) fn set(&mut self, world: &World, told: &[(u32, [i32; 3], u16)], now: Instant) {
        for (id, slip) in &mut self.0 {
            let Some(b) = world.rigid.get(*id).filter(|_| told.iter().any(|t| t.0 == *id)) else { continue };
            // (only what is set goes: a dug one shows again when the eye moves on)
            let gone: std::collections::HashSet<[i32; 3]> = told.iter().filter(|t| t.0 == *id && t.2 != AIR).map(|t| t.1).collect();
            slip.near.retain(|c| !gone.contains(&c.0.to_array()));
            let Some(o) = corner(b) else { continue };
            let new: Vec<(IVec3, u16)> = told.iter().filter(|t| t.0 == *id && t.2 != AIR).map(|t| (IVec3::from(t.1), t.2)).filter(|(c, _)| slip.cell(*c - o - slip.lo) != AIR).collect();
            slip.send(&new, o.as_dvec3() + HOME, now);
        }
    }
}

impl App {
    /// The cell of a yard's body the plan in hand would be used on.
    pub(crate) fn yard_plan(&self) -> Option<(u32, IVec3)> {
        let (id, _, hit, _) = self.aim_body.filter(|a| self.dead.is_none() && !self.spectator && self.rigid.get(&a.0).is_some_and(|s| s.yard))?;
        robots::tool(self.inv.get(self.slot).copied().flatten()?).map(|_| (id, hit))
    }

    /// The robots at the yards with their loads, and the blocks still to go there, seen through.
    pub(crate) fn slips_shown(&mut self) -> (Vec<Lying>, Vec<FxGpu>, Vec<FxGpu>) {
        let (mut lying, mut loads, mut ghosts) = (Vec::new(), Vec::new(), Vec::new());
        let (now, eye) = (Instant::now(), self.view_at());
        let builder = crate::models::stack_name(engine::items::Stack::new(robots::item_of(robots::Kind::Builder), 1));
        for (id, slip) in &mut self.slips.0 {
            let Some((s, o)) = self.rigid.get(id).and_then(|s| Some((s, corner(&s.body)?))) else { continue };
            let (pos, rot) = s.pose(self.posed_at);
            let com = s.body.shape.as_ref().expect("made in Seen::new").com;
            let local = rot.inverse() * (eye - pos) + com;
            if (local - local.clamp(DVec3::ZERO, s.body.dims.as_dvec3())).length() > FAR {
                continue;
            }
            slip.look(&s.body, o, local);
            let cube = crate::rigid::cube_at(&self.world, eye, pos, rot);
            ghosts.extend(slip.near.iter().map(|(c, m)| cube(c.as_dvec3() + 0.5 - com, *m, SIZE, c.x as u32 ^ (c.y as u32) << 10 ^ (c.z as u32) << 20)));
            slip.robots.retain(|r| now.saturating_duration_since(r.since).as_secs_f64() < r.secs() + STAYS + IDLE);
            let bi = self.world.nearest(pos);
            for (k, r) in slip.robots.iter_mut().enumerate() {
                let t = now.saturating_duration_since(r.since).as_secs_f64();
                // (a little to and fro while it hangs there)
                let sway = DVec3::new((t * 2.1 + k as f64).sin(), (t * 1.7 + 2.0 * k as f64).cos(), (t * 2.9 + k as f64).sin()) * 0.08;
                let (p, way) = (r.at(t) + sway, r.to - r.from);
                let fwd = DVec3::new(way.x, way.y, 0.0).try_normalize().unwrap_or(DVec3::X);
                let axes = [DVec3::Z, fwd, DVec3::Z.cross(fwd)].map(|a| (rot * a).as_vec3());
                let at = pos + rot * (p - com);
                if self.models.lying_half(&builder, true, false).is_some() {
                    lying.push(Lying { name: builder.clone(), item: true, tool: false, body: bi as u16, p: at - self.world.bodies[bi].centre, axes, turn: -std::f32::consts::FRAC_PI_2, fit: BIG, joined: None, shows: None });
                }
                if t < r.secs() {
                    loads.push(cube(p - com - DVec3::Z * 0.55, r.block, LOAD, k as u32));
                } else if !std::mem::replace(&mut r.sparked, true) {
                    let c = pos + rot * (r.to - DVec3::Z * (OVER - 0.5) - com);
                    self.fx.play_named("sparks", &fx::At::point(bi as u16, c - self.world.bodies[bi].centre, DVec3::ZERO, 0.0));
                    if c.distance(eye) < 40.0 {
                        self.audio.play("place.metal", Some(c), 0.5, 1.0, false);
                    }
                }
            }
        }
        (lying, loads, ghosts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only what shows of a ship to be is drawn, the cells that stand are left out, and a set cell sends one robot, which comes to it.
    #[test]
    fn a_ship_to_be_shows_its_skin_and_robots_go_to_what_is_set() {
        let hull = engine::blocks::BLOCKS.id("ship hull");
        let d = IVec3::splat(5);
        let mut s = Slip::new(IVec3::new(10, 5, 1), d, vec![hull; 125]);
        assert_eq!(s.skin.len(), 125 - 27);
        let mut all = engine::rigid::Bodies::default();
        let mut cells = vec![AIR; 8000];
        cells[(20 + 5) * 40 + 10] = hull;
        let id = all.spawn(IVec3::new(40, 20, 10), cells, DVec3::ZERO, glam::DQuat::IDENTITY, false);
        let b = all.get(id).unwrap();
        s.look(b, IVec3::ZERO, DVec3::new(12.0, 7.0, 3.0));
        assert_eq!(s.near.len(), 97);
        let now = Instant::now();
        s.send(&[(IVec3::new(10, 5, 1), hull)], DVec3::new(2.5, 10.0, 4.0), now);
        let r = &s.robots[0];
        assert!(s.robots.len() == 1 && r.at(0.0) == DVec3::new(2.5, 10.0, 4.0) && r.at(r.secs()).distance(r.to) < 1e-9);
        // (one at work is left at it)
        s.send(&[(IVec3::new(11, 5, 1), hull)], DVec3::new(2.5, 10.0, 4.0), now);
        assert_eq!(s.robots.len(), 2);
    }
}
