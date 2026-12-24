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
        // a door or a bed is one thing in two blocks: it comes out whole, or its halves would each be dug up as one
        for (c, item) in unhinged(&mut body, s.flip) {
            *self.item_made.entry(item).or_default() += 1;
            self.let_go(body.to_world(c.as_dvec3() + 0.5) + up, DVec3::ZERO, vec![Stack::new(item, 1)], (0, 0), 0);
        }
        // the pieces, each where its blocks were
        let parts = breakup::pieces(body.dims, &body.cells, breakup::pieces_at(knock));
        let slide = (v - up * v.dot(up)) * KEEPS;
        let slide = slide.clamp_length_max(SLIDES);
        for p in &parts {
            self.wreck_piece(&body, p, up, slide, knock);
        }
        // what it carried lies about
        let held = s.chests.iter().filter(|c| BLOCKS.get(body.cell(c.0)).is_none_or(|d| d.sign.is_none() && d.dial.is_none())).map(|(c, x)| (*c, x.clone())).chain(s.furnaces.iter().map(|(c, f)| (*c, f.slots.to_vec())));
        for (c, slots) in held.collect::<Vec<_>>() {
            // (a silo's thousands by the stack)
            let all: Vec<Stack> = slots.into_iter().flatten().filter(|s| !engine::signs::is_text(s)).flat_map(chests::by_the_stack).collect();
            if !all.is_empty() {
                self.let_go(body.to_world(c.as_dvec3() + 0.5) + up, slide, all, (0, 0), 0);
            }
        }
        self.thrown_clear(&s, &body, up, r.max(wide / 2.0) + CLEAR_OF, parts.len());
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

    /// The cells `p` of ship `body` as a body of their own.
    fn wreck_piece(&mut self, body: &Rigid, p: &[usize], up: DVec3, slide: DVec3, knock: f64) {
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
        let Some(b) = self.world.rigid.get_mut(id) else { return };
        // (a new body stands with its weight's middle at the origin: where its first cell belongs says the rest)
        b.pos = body.to_world(lo.as_dvec3()) - b.to_world(DVec3::ZERO);
        let off = b.pos - body.pos;
        let out = off.normalize_or(up) * (knock * APART.0).min(APART.1);
        b.v = slide + out + up * (knock * APART.0 * 0.5).min(APART.1 * 0.5);
        b.w = up.cross(off).normalize_or_zero() * (knock * 0.01).min(0.8);
        b.rest = (b.pos, b.rot);
    }

    /// Those aboard wreck `s` thrown clear of it, `far` m from its middle, on the ground; one who left the server aboard finds itself there.
    fn thrown_clear(&mut self, s: &Ship, body: &Rigid, up: DVec3, far: f64, parts: usize) {
        let (a, b) = up.any_orthonormal_pair();
        for (n, name) in s.riders.keys().enumerate() {
            let t = n as f64 * 2.4;
            let aside = body.pos + (a * t.cos() + b * t.sin()) * far;
            // (from over the wreck down to the ground there)
            let from = aside + up * far;
            let mut p = engine::edit::aim(&self.world, from, -up, far * 4.0).map_or(aside, |h| self.world.block_centre(h.1) - up * 0.45);
            // (in the sea: up to its surface)
            for _ in 0..200 {
                if self.world.water_surface(p + up).is_none() {
                    break;
                }
                p += up;
            }
            // (who works through a player drone is thrown clear with their body, not with the drone)
            if let Some(c) = self.clients.iter().find(|c| c.player.name == *name && c.avatar.is_some()) {
                c.tell(engine::notice::Notice::new(engine::notice::Tone::Bad, "ship", format!("The ship broke into {parts} pieces"), "Its cargo lies round them"));
            }
            if let Some(c) = self.clients.iter_mut().find(|c| c.player.name == *name && c.avatar.is_none()) {
                if c.rides {
                    c.link.send(ToClient::Helm(None));
                }
                (c.seat, c.rides) = (None, false);
                c.tell(Notice::new(Tone::Bad, "ship", format!("The ship broke into {parts} parts"), "Its cargo lies in the wreck"));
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
