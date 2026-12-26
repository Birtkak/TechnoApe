//! A ship that strikes too hard (ADR 0640; the developer, 2026-12-23: "a fast crashing spaceship doesnt cause a small impact effect and/or crater", "The
//! ship should also break on its weakpoitns"): it breaks where it is weakest (`engine::breakup`) into pieces that tumble as rubble does and lie as blocks
//! once they rest, so all of it can be dug up and built again; what its chests and machines held lies about; its propellant goes up. The ground gets the
//! crater a mass at that speed makes (`engine::impact`), a small one at most.
use engine::notice::{Notice, Tone};
use super::ships::Ship;
use super::*;
use engine::blocks::{AIR, BLOCKS};
use engine::breakup;
use engine::impact::{self, Contact, Strike};
use engine::rigid::Rigid;
use glam::IVec3;

/// The widest crater a ship digs, m: a base beside the pad must not go with it.
const WIDEST: f64 = 16.0;
/// Blocks of the crater thrown as bodies.
const THROWN: usize = 12;
/// How much of its speed along the ground a piece keeps, and how fast the pieces part, a share of the knock and at the most, m/s.
const KEEPS: f64 = 0.4;
const SLIDES: f64 = 20.0;
const APART: (f64, f64) = (0.12, 6.0);
/// Those aboard come to lie this far outside the wreck and its crater, m.
const CLEAR_OF: f64 = 3.0;
/// A ship torn apart in the air breaks as at this knock at least, m/s, and those aboard come to stand this far behind where it falls, m: they see it come
/// down, and none of it on them.
const TORN: f64 = 60.0;
const BEHIND: f64 = 80.0;
/// A falling piece is held to about this speed by the air, m/s, of what it goes over that so much a second is gone.
const TERMINAL: f64 = 130.0;
const AIR_SLOWS: f64 = 2.0;

/// The strike of a ship of `kg` at `v` m/s straight down, no wider than `WIDEST` in ground of strength `y` under pull `g`.
fn strike(kg: f64, v: f64, g: f64, y: f64) -> Strike {
    // (as the law's impactor: the iron ball of its weight)
    let iron = Strike { size: 1.0, speed: 1.0, angle: 90.0 };
    let mut s = Strike { size: (kg / impact::impactor_kg(&iron)).cbrt(), speed: v, angle: 90.0 };
    while impact::crater_m(&s, g, y) > WIDEST {
        s.speed *= 0.9;
    }
    s
}

impl Server {
    /// Ship k, taken from the list as `s`, struck at `knock` m/s going at `v` before: in pieces.
    pub(super) fn wreck(&mut self, k: usize, knock: f64, v: DVec3, changed: &mut Vec<(Block, u16)>) {
        let Some(mut body) = self.world.rigid.get(self.ships[k].body).cloned() else { return };
        let s = self.ships.remove(k);
        self.run_lost(&s, body.pos);
        // (its legs and ladders lie there as the blocks they are, not drawn up)
        body.cells.iter_mut().for_each(|m| *m = engine::ship::let_down(*m));
        let up = phys::up_outside(&self.world, body.pos);
        let ways = v.normalize_or(-up);
        let r = body.shape.as_ref().map_or(4.0, |b| b.radius);
        self.healed(&s);
        self.world.rigid.remove(s.body);
        self.world.rigid.decks.retain(|d| *d != s.body);
        let fuel = s.flight.fuel;
        let kg = s.craft.dry + fuel;
        // the ground it struck: along its way, else right under its keel; none in water
        let keel = s.shell.iter().map(|c| (body.to_world(*c) - body.pos).dot(up)).fold(0.0, f64::min).abs();
        let hit = [(ways, r + 2.0), (-up, keel + 2.0)].into_iter().find_map(|(d, far)| engine::edit::aim(&self.world, body.pos, d, far)).map(|h| h.0);
        let at = hit.unwrap_or_else(|| self.world.block_at(body.pos - up * keel));
        let dry = hit.filter(|h| self.world.water_surface(self.world.block_centre(*h) + up).is_none());
        let wide = dry.map_or(0.0, |h| self.dent(h, kg, knock, ways, changed));
        self.events.push(Event::Crash { at, speed: knock as f32, fuel: if ship_kind(&body) == engine::ship::CHEMICAL { fuel as f32 } else { 0.0 } });
        self.unhinge(&mut body, s.flip, up);
        // the pieces, each where its blocks were
        let slide = ((v - up * v.dot(up)) * KEEPS).clamp_length_max(SLIDES);
        let parts = self.part(&body, up, slide, knock).len();
        self.strew(&s, &body, up, slide);
        self.unstow(s.body, slide, |l| body.to_world(l) + up);
        self.thrown_clear(&s, up, body.pos, r.max(wide / 2.0) + CLEAR_OF, ("The ship broke into", "Its cargo lies in the wreck"), parts);
    }

    /// Ship k, too big to land and going at `v`, torn apart in the air ([draft], `Ship::doomed`): its pieces fall on, each to its own bang (`pieces_land`), and
    /// those aboard stand under it, behind where it comes down.
    pub(super) fn tear(&mut self, k: usize, v: DVec3) {
        let Some(mut body) = self.world.rigid.get(self.ships[k].body).cloned() else { return };
        let s = self.ships.remove(k);
        let up = phys::up_outside(&self.world, body.pos);
        self.healed(&s);
        self.world.rigid.remove(s.body);
        self.world.rigid.decks.retain(|d| *d != s.body);
        self.events.push(Event::Crash { at: self.world.block_at(body.pos), speed: v.length() as f32, fuel: 0.0 });
        self.unhinge(&mut body, s.flip, up);
        let across = v - up * v.dot(up);
        let slide = (across * KEEPS).clamp_length_max(SLIDES);
        let ids = self.part(&body, up, slide + up * v.dot(up), v.length().max(TORN));
        self.strew(&s, &body, up, slide);
        self.unstow(s.body, slide, |l| body.to_world(l) + up);
        self.shards.extend(ids.iter().filter_map(|id| Some((*id, -self.world.rigid.get(*id)?.v.dot(up)))));
        let r = body.shape.as_ref().map_or(4.0, |b| b.radius);
        let back = -across.normalize_or(up.any_orthonormal_vector()) * (r + BEHIND);
        self.thrown_clear(&s, up, body.pos + back, CLEAR_OF, ("The big ship broke into", "You got out. Its cargo comes down with it"), ids.len());
    }

    /// The pieces of a ship torn in the air that came down this tick: each strikes as a ship does, with its hole, its dust and its bang.
    pub(super) fn pieces_land(&mut self, changed: &mut Vec<(Block, u16)>) {
        let falling = std::mem::take(&mut self.shards);
        for (id, was) in falling {
            let Some(b) = self.world.rigid.get(id) else { continue };
            let up = phys::up_outside(&self.world, b.pos);
            let now = -b.v.dot(up);
            // (still falling, quicker each tick, up to where the air bears it: a rigid body feels no air of its own)
            if now > was - breakup::BREAKS && !b.asleep {
                let over = (now - TERMINAL).max(0.0) * AIR_SLOWS * self.dt;
                if let Some(b) = self.world.rigid.get_mut(id).filter(|_| over > 0.0) {
                    b.v += up * over;
                }
                self.shards.push((id, now - over));
                continue;
            }
            let (p, far) = (b.pos, b.shape.as_ref().map_or(4.0, |s| s.radius) + 4.0);
            let kg = b.cells.iter().map(|m| engine::ship::weighs(*m)).sum::<f64>();
            let hit = engine::edit::aim(&self.world, p, -up, far).map(|h| h.0);
            let at = hit.unwrap_or_else(|| self.world.block_at(p - up * far));
            if let Some(h) = hit.filter(|h| self.world.water_surface(self.world.block_centre(*h) + up).is_none()) {
                self.dent(h, kg, was, -up, changed);
            }
            self.events.push(Event::Crash { at, speed: was as f32, fuel: 0.0 });
        }
    }

    /// Body `body`, a ship's, in the pieces a knock of `knock` m/s makes of it, going at `v`: the bodies they are now.
    fn part(&mut self, body: &Rigid, up: DVec3, v: DVec3, knock: f64) -> Vec<u32> {
        breakup::pieces(body.dims, &body.cells, breakup::pieces_at(knock)).iter().map(|p| self.wreck_piece(body, p, up, v, knock)).collect()
    }

    /// What ship `s`, its body `body` as it was, carried lies about, going at `slide`.
    fn strew(&mut self, s: &Ship, body: &Rigid, up: DVec3, slide: DVec3) {
        let held = s.chests.iter().filter(|c| BLOCKS.get(body.cell(c.0)).is_none_or(|d| d.sign.is_none() && d.dial.is_none())).map(|(c, x)| (*c, x.clone())).chain(s.furnaces.iter().map(|(c, f)| (*c, f.slots.to_vec())));
        for (c, slots) in held.collect::<Vec<_>>() {
            // (a silo's thousands by the stack)
            let all: Vec<Stack> = slots.into_iter().flatten().filter(|s| !engine::signs::is_text(s)).flat_map(chests::by_the_stack).collect();
            if !all.is_empty() {
                self.let_go(body.to_world(c.as_dvec3() + 0.5) + up, slide, all, (0, 0), 0);
            }
        }
    }

    /// The doors and beds of `body` out of it, each let go as the one item it is: a door or a bed is one thing in two blocks, and its halves would each be dug
    /// up as one.
    fn unhinge(&mut self, body: &mut Rigid, flip: bool, up: DVec3) {
        for (c, item) in unhinged(body, flip) {
            *self.item_made.entry(item).or_default() += 1;
            self.let_go(body.to_world(c.as_dvec3() + 0.5) + up, DVec3::ZERO, vec![Stack::new(item, 1)], (0, 0), 0);
        }
    }

    /// The dent or crater a ship of `kg` leaves at `hit`; how wide, m.
    fn dent(&mut self, hit: Block, kg: f64, knock: f64, ways: DVec3, changed: &mut Vec<(Block, u16)>) -> f64 {
        let g = self.world.gravity(self.world.block_centre(hit)).length().max(0.1);
        let y = impact::ground_strength(&self.world, hit);
        let s = strike(kg, knock, g, y);
        // (a tower or a tree it clipped: the ground at its foot was not struck)
        if hit.pos.z > impact::ground_under(&self.world, hit).pos.z + 2 {
            return 0.0;
        }
        match impact::contact(&s, g, y) {
            Contact::Rest => 0.0,
            Contact::Pit(d) => {
                // (the one block it met, thrown out)
                let m = self.world.block(hit);
                if BLOCKS.solid(m) && !self.world.closed_floor(hit) {
                    self.struck(hit);
                    self.world.set_block(hit, AIR);
                    changed.push((hit, AIR));
                    self.knock_off(hit, m);
                }
                d
            }
            Contact::Crater(d) => {
                let seed = (self.seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.tick;
                // (none of its own matter in the floor: that is its pieces)
                let c = impact::dig_with(&self.world, hit, &s, ways, seed, AIR, THROWN);
                self.forming.push(commands::Forming { hit, s, c, next: 0, thrown: false, t0: Instant::now(), block: Some(AIR), scar: false });
                d
            }
        }
    }

    /// The cells `p` of ship `body` as a body of their own, its id.
    fn wreck_piece(&mut self, body: &Rigid, p: &[usize], up: DVec3, slide: DVec3, knock: f64) -> u32 {
        let d = body.dims;
        let cell = |k: usize| IVec3::new(k as i32 % d.x, k as i32 / d.x % d.y, k as i32 / (d.x * d.y));
        let (lo, hi) = p.iter().map(|k| cell(*k)).fold((IVec3::MAX, IVec3::MIN), |(lo, hi), c| (lo.min(c), hi.max(c)));
        let dims = hi - lo + 1;
        let mut cells = vec![AIR; (dims.x * dims.y * dims.z) as usize];
        for &k in p {
            let c = cell(k) - lo;
            cells[((c.z * dims.y + c.y) * dims.x + c.x) as usize] = body.cells[k];
        }
        let id = self.world.rigid.spawn(dims, cells, DVec3::ZERO, body.rot, true);
        let Some(b) = self.world.rigid.get_mut(id) else { return id };
        // (a new body stands with its weight's middle at the origin: where its first cell belongs says the rest)
        b.pos = body.to_world(lo.as_dvec3()) - b.to_world(DVec3::ZERO);
        let off = b.pos - body.pos;
        let out = off.normalize_or(up) * (knock * APART.0).min(APART.1);
        b.v = slide + out + up * (knock * APART.0 * 0.5).min(APART.1 * 0.5);
        b.w = up.cross(off).normalize_or_zero() * (knock * 0.01).min(0.8);
        b.rest = (b.pos, b.rot);
        id
    }

    /// Those aboard wreck `s` thrown clear of it, `far` m from `mid`, on the ground under there, however high that is; one who left the server aboard finds
    /// itself there. `say`: what each is told, before how many `parts` it is in and under that.
    fn thrown_clear(&mut self, s: &Ship, up: DVec3, mid: DVec3, far: f64, say: (&str, &str), parts: usize) {
        // (down to under the lowest ground: plains and sea floors lie under the datum)
        let deep = far * 4.0 + self.world.altitude(mid).max(0.0) + engine::world::CRUST;
        let (a, b) = up.any_orthonormal_pair();
        for (n, name) in s.riders.keys().enumerate() {
            let t = n as f64 * 2.4;
            let aside = mid + (a * t.cos() + b * t.sin()) * far;
            // (from over the wreck down to the ground there)
            let from = aside + up * far;
            let mut p = engine::edit::aim(&self.world, from, -up, deep).map_or(aside, |h| self.world.block_centre(h.1) - up * 0.45);
            // (in the sea: up to its surface)
            for _ in 0..200 {
                if self.world.water_surface(p + up).is_none() {
                    break;
                }
                p += up;
            }
            // (who works through a player drone is thrown clear with their body, not with the drone)
            if let Some(c) = self.clients.iter().find(|c| c.player.name == *name && c.avatar.is_some()) {
                c.tell(Notice::new(Tone::Bad, "ship", format!("{} {parts} parts", say.0), say.1));
            }
            if let Some(c) = self.clients.iter_mut().find(|c| c.player.name == *name && c.avatar.is_none()) {
                if c.rides {
                    c.link.send(ToClient::Helm(None));
                }
                (c.seat, c.rides) = (None, false);
                c.tell(Notice::new(Tone::Bad, "ship", format!("{} {parts} parts", say.0), say.1));
                if c.vitals.dead.is_none() {
                    (c.phys.pos, c.phys.vel) = (p, DVec3::ZERO);
                    phys::onto_ground(&self.world, &mut c.phys);
                    c.player.pos = c.phys.pos.to_array();
                }
            } else if let Some(a) = self.absent.get_mut(name) {
                a.pos = p.to_array();
            }
        }
    }
}

/// The doors and beds of `body` taken out of it: where each was, and the one item it is.
fn unhinged(body: &mut Rigid, flip: bool) -> Vec<(IVec3, u16)> {
    let d = body.dims;
    let cell = |k: usize| IVec3::new(k as i32 % d.x, k as i32 / d.x % d.y, k as i32 / (d.x * d.y));
    let mut out = Vec::new();
    for k in 0..body.cells.len() {
        let c = cell(k);
        let Some((row, above)) = BLOCKS.get(body.cells[k]).and_then(|r| Some((r, r.above?))) else { continue };
        // (a bed's head lies along its turn, mirrored where the grid the ship left ran against its cells)
        let [x, y] = engine::edit::TURNS[row.turn as usize];
        let o = c + if row.lie { IVec3::new(x, if flip { -y } else { y }, 0) } else { IVec3::Z };
        if body.cell(o) != above {
            continue;
        }
        out.push((c, row.drops.unwrap_or(row.id)));
        body.cells[k] = AIR;
        body.cells[((o.z * d.y + o.y) * d.x + o.x) as usize] = AIR;
    }
    out
}

fn ship_kind(b: &Rigid) -> &'static str {
    ships::kind_of(&b.cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two beds in a line come out as two beds, and nothing of them is left.
    #[test]
    fn beds_in_a_line_come_out_whole() {
        for (turn, flip) in [("", false), (" 1", false), (" 1", true), (" 2", false), (" 3", false), (" 3", true)] {
            let (foot, head) = (BLOCKS.id(&format!("bed foot{turn}")), BLOCKS.id(&format!("bed head{turn}")));
            let [x, y] = engine::edit::TURNS[BLOCKS.get(foot).unwrap().turn as usize];
            let back = x + if flip { -y } else { y } < 0;
            let row = if back { [head, foot, head, foot] } else { [foot, head, foot, head] };
            let dims = if x != 0 { IVec3::new(4, 1, 1) } else { IVec3::new(1, 4, 1) };
            let mut all = engine::rigid::Bodies::default();
            all.spawn(dims, row.to_vec(), DVec3::ZERO, glam::DQuat::IDENTITY, false);
            let mut b = all.list.remove(0);
            let out = unhinged(&mut b, flip);
            assert_eq!((out.len(), b.cells.iter().filter(|m| **m != AIR).count()), (2, 0), "{turn} {flip}");
        }
    }

    /// The hole grows with the speed and the weight, is small at a slow crash, wider in dirt than in stone, and never past `WIDEST`.
    #[test]
    fn the_hole_grows_with_the_crash() {
        let wide = |kg: f64, v: f64, m: &str| {
            let y = impact::strength(BLOCKS.id(m));
            impact::crater_m(&strike(kg, v, 9.8, y), 9.8, y)
        };
        for m in ["dirt", "stone"] {
            for kg in [20e3, 100e3] {
                println!("{m} {kg}: {:.1?}", [15.0, 25.0, 50.0, 100.0, 300.0, 1000.0].map(|v| wide(kg, v, m)));
            }
            assert!(wide(50e3, 100.0, m) > wide(50e3, 25.0, m) && wide(100e3, 60.0, m) > wide(20e3, 60.0, m));
            assert!(wide(200e3, 3000.0, m) <= WIDEST && wide(50e3, 15.0, m) < 4.0);
        }
        assert!(wide(50e3, 60.0, "dirt") > wide(50e3, 60.0, "stone"));
    }
}
