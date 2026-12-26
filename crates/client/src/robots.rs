//! The flying robots ([draft], `engine::robots`) as the client shows them: each on its way from the one word its flight began with, what
//! it carries under it; the cells laid out for them as ghosts, those marked to go under a red mark; the plan in hand used on a block.
use crate::fx::{self, FxGpu};
use crate::piles::{Lying, PILE_DRAWN};
use crate::models::Models;
use crate::App;
use engine::blocks::{AIR, BLOCKS};
use engine::multiblocks::Holds;
use engine::net::ToServer;
use engine::robots::{self, Flight, Seen};
use engine::world::{Block, World};
use glam::DVec3;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

/// The most laid-out cells drawn, the nearest first come: a big plan's rest shows as it is come near to.
const GHOSTS: usize = 1500;
/// How large what a robot carries is, and a mark over a block to be taken away, m.
const CARRIED_M: f32 = 0.35;
/// How much larger a robot flies than its item lies (the developer, 2026-12-23: "a bit bigger and blockier"): a cube of about 0.75 m, 1.2 m over its rotors.
const FLOWN: f32 = 1.8;
const MARK_M: f32 = 0.2;
/// The sound of one in the air, and how far it is heard, m (its row's `reach`).
pub(crate) const FLY: &str = "robot.fly";
pub(crate) const HEARD_M: f32 = 26.0;

/// What the server told of the robots.
#[derive(Default)]
pub(crate) struct Robots {
    air: BTreeMap<u32, (Seen, Instant, Flight)>,
    plans: Laid,
    /// How often the server told of cells laid out, built or let go.
    pub(crate) changes: u64,
}

/// What each laid-out cell is to become (`AIR`: taken away), in chunks: up to `LAID` on the server, looked at each frame.
#[derive(Default)]
struct Laid(HashMap<Block, HashMap<Block, u16>>);

/// Cells a side of a chunk of laid-out cells, and how far from its middle one lies at most, m.
const CHUNK: i32 = 16;
const CHUNK_M: f64 = 24.0;

impl Laid {
    fn chunk(b: Block) -> Block {
        Block { pos: b.pos.map(|v| v.div_euclid(CHUNK) * CHUNK + CHUNK / 2), ..b }
    }
    fn set(&mut self, b: Block, to: Option<u16>) {
        let k = Self::chunk(b);
        match to {
            Some(m) => drop(self.0.entry(k).or_default().insert(b, m)),
            None => {
                if self.0.get_mut(&k).is_some_and(|c| c.remove(&b).is_some() && c.is_empty()) {
                    self.0.remove(&k);
                }
            }
        }
    }
    fn get(&self, b: Block) -> Option<u16> {
        self.0.get(&Self::chunk(b))?.get(&b).copied()
    }
    /// The cells within `PILE_DRAWN` of `me`, the nearest chunk's first.
    fn near<'a>(&'a self, w: &'a World, me: DVec3) -> impl Iterator<Item = (Block, u16)> + 'a {
        self.within(w, me, PILE_DRAWN)
    }
    fn within<'a>(&'a self, w: &'a World, me: DVec3, far: f64) -> impl Iterator<Item = (Block, u16)> + 'a {
        let mut chunks: Vec<_> = self.0.iter().map(|c| (w.block_centre(*c.0).distance(me), c.1)).filter(|c| c.0 <= far + CHUNK_M).collect();
        chunks.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        chunks.into_iter().flat_map(|c| c.1).map(|(b, m)| (*b, *m)).filter(move |(b, _)| w.block_centre(*b).distance(me) <= far)
    }
}

impl Robots {
    pub(crate) fn told(&mut self, w: &World, seen: Vec<Seen>, gone: Vec<u32>, plans: Vec<(Block, Option<u16>)>) {
        self.air.retain(|id, _| !gone.contains(id));
        let now = Instant::now();
        self.air.extend(seen.into_iter().map(|s| (s.id, (s, now, Flight::of(w, &s)))));
        self.changes += !plans.is_empty() as u64;
        for (b, m) in plans {
            self.plans.set(b, m);
        }
    }

    /// What is laid out at `b`.
    pub(crate) fn laid_at(&self, b: Block) -> Option<u16> {
        self.plans.get(b)
    }
    /// What is laid out within `far` of `me`, the nearest chunk's first.
    pub(crate) fn laid_near<'a>(&'a self, w: &'a World, me: DVec3, far: f64) -> impl Iterator<Item = (Block, u16)> + 'a {
        self.plans.within(w, me, far)
    }
    pub(crate) fn none_laid(&self) -> bool {
        self.plans.0.is_empty()
    }

    /// The rotors of the robots near the ear, for `Hall`: a swarm is one sound from where most of it is.
    pub(crate) fn heard(&self, w: &World, ear: DVec3, hall: &mut crate::models::Hall) {
        for (s, told, flight) in self.air.values() {
            let to = ear - w.bodies[s.from.body as usize].centre;
            if flight.off(to) <= HEARD_M as f64 {
                hall.add(FLY, flight.at(told.elapsed().as_secs_f64()) - to, HEARD_M);
            }
        }
    }

    /// The robots near `me`, and what they carry.
    fn shown(&self, w: &World, me: DVec3, models: &Models) -> (Vec<Lying>, Vec<FxGpu>) {
        let (mut lying, mut cubes) = (Vec::new(), Vec::new());
        // (many robots and few things: each thing's model is looked up once)
        let mut loads: HashMap<u16, (Cow<'static, str>, bool, Option<f32>)> = HashMap::new();
        let mut model = |item: u16| {
            loads.entry(item).or_insert_with(|| {
                let (is_item, name) = (item >= engine::items::ITEM_BASE, crate::models::stack_name(engine::items::Stack::new(item, 1)));
                let half = models.lying_half(&name, is_item, false);
                (name, is_item, half)
            }).clone()
        };
        for (s, told, flight) in self.air.values() {
            let centre = w.bodies[s.from.body as usize].centre;
            if flight.off(me - centre) > PILE_DRAWN {
                continue;
            }
            let p = flight.at(told.elapsed().as_secs_f64());
            if p.distance(me - centre) > PILE_DRAWN {
                continue;
            }
            let up = p.normalize();
            let fwd = flight.way().reject_from(up).try_normalize().unwrap_or_else(|| up.any_orthonormal_vector());
            let axes = [up.as_vec3(), fwd.as_vec3(), up.cross(fwd).as_vec3()];
            let (name, _, half) = model(robots::item_of(s.kind));
            if half.is_some() {
                // (its face, the model's -z, along the flight, which is the x axis)
                lying.push(Lying { name, item: true, tool: false, body: s.from.body, p, axes, turn: -std::f32::consts::FRAC_PI_2, fit: FLOWN, joined: None, shows: None });
            }
            if s.holds == 0 {
                continue;
            }
            let under = (p - up * CARRIED_M as f64).as_vec3();
            let (name, is_item, half) = model(s.holds);
            match half {
                Some(half) => lying.push(Lying { name, item: is_item, tool: false, body: s.from.body, p: under.as_dvec3(), axes, turn: 0.0, fit: (CARRIED_M * 0.5 / half).min(1.0), joined: None, shows: None }),
                None => {
                    let info = fx::block_bits(engine::items::ITEMS.look(s.holds)) | fx::look_bits(fx::Look::Debris as u32) | crate::rigid::BODY_BIT;
                    cubes.push(FxGpu { p: under.to_array(), size: CARRIED_M * 0.7, info, angle: 0.0, a: fx::pack_dir(axes[0]), b: s.id, body: fx::slot_word(s.from.body) });
                }
            }
        }
        (lying, cubes)
    }
}

impl App {
    /// The robots near and the marks on what is to go.
    pub(crate) fn robots_shown(&self) -> (Vec<Lying>, Vec<FxGpu>) {
        let (w, me) = (&self.world, self.me.pos);
        let (lying, mut cubes) = self.robots.shown(w, me, &self.models);
        let go = self.robots.plans.near(w, me).filter(|p| p.1 == AIR);
        // what is to be swapped: the new block, small, over the old
        let swaps = self.robots.plans.near(w, me).filter(|p| p.1 != AIR && w.block(p.0) != AIR && robots::planned(w.block(p.0)) != p.1);
        for (b, m) in swaps.take(GHOSTS) {
            let info = fx::block_bits(engine::items::ITEMS.look(robots::made_of(m))) | fx::look_bits(fx::Look::Block as u32) | 1 << 19;
            let (a, code) = fx::cell_code(fx::gpu_cell(w, Block { pos: b.pos + glam::IVec3::Z, ..b }));
            cubes.push(FxGpu { p: [0.0, 0.0, MARK_M * 1.5 - 0.5], size: MARK_M * 1.5, info, angle: 0.0, a, b: code, body: fx::slot_word(b.body) });
        }
        // shortcut: a block to go under another shows no mark of its own: the top one's stands for it
        let red = BLOCKS.id("red dust");
        // (looked at a few times over: most of a deep volume lies under its top)
        let tops = go.take(4 * GHOSTS).map(|p| (p.0, Block { pos: p.0.pos + glam::IVec3::Z, ..p.0 })).filter(|p| w.block(p.1) == AIR);
        for (b, over) in tops.take(GHOSTS) {
            let info = fx::block_bits(red) | fx::look_bits(fx::Look::Block as u32) | 1 << 19;
            let (a, code) = fx::cell_code(fx::gpu_cell(w, over));
            cubes.push(FxGpu { p: [0.0, 0.0, MARK_M - 0.5], size: MARK_M, info, angle: 0.0, a, b: code, body: fx::slot_word(b.body) });
        }
        (lying, cubes)
    }

    /// The ghosts of the blocks laid out near.
    pub(crate) fn robot_plans(&self) -> (Vec<Lying>, Vec<FxGpu>) {
        let (w, me, models) = (&self.world, self.me.pos, &self.models);
        let near = self.robots.plans.near(w, me).filter(|(b, m)| *m != AIR && w.block(*b) == AIR);
        let set: Vec<(Block, u16, Holds)> = near.take(GHOSTS).map(|(b, m)| (b, m, Holds::Nothing)).collect();
        // (and what the blueprint in hand would lay out)
        let set: Vec<(Block, u16, Holds)> = set.into_iter().chain(self.print_ghosts().iter().copied()).collect();
        crate::piles::planned(w, &set, &|n| models.lying_scale(n))
    }

    /// The block laid out at `b`, when `m` is what goes there: it goes down turned as its ghost.
    pub(crate) fn plan_at(&self, b: Block, m: u16) -> Option<u16> {
        self.robots.plans.get(b).filter(|w| *w != AIR && engine::edit::turns_into(m, *w))
    }

    /// The block the plan in hand would be used on.
    pub(crate) fn plan_target(&self) -> Option<Block> {
        let (hit, _) = self.aim.filter(|_| self.dead.is_none() && !self.hammer && !self.spectator)?;
        robots::tool(self.inv.get(self.slot).copied().flatten()?).map(|_| hit)
    }

    /// The plan in hand used on `b`: the server draws, lays out or marks, and says so in chat.
    pub(crate) fn use_plan(&mut self, b: Block) {
        // (the slot in hand first, as a strike's)
        if self.hand_sent != Some(self.slot) {
            self.link.send(ToServer::Hand(self.slot as u8));
            self.hand_sent = Some(self.slot);
        }
        self.link.send(ToServer::Strike(b));
        self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Place);
        self.audio.play("ui.pick", None, 1.0, 1.0, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A robot in the air is heard from its side, a swarm louder than one, one far off not at all; and the ranges are the rows' own.
    #[test]
    fn robots_in_the_air_are_heard_from_where_they_are() {
        let w = World::new(768, 256, 1);
        // (a body whose centre is not the world's: a flight is told from its body's)
        let home = w.air_over_ground(1, w.bodies[1].spawn);
        let ear = w.block_centre(home);
        let (mut all, off) = (Robots::default(), |x: i32| Block { pos: home.pos + glam::IVec3::X * x, ..home });
        let hear = |r: &Robots| {
            let mut h = crate::models::Hall::default();
            r.heard(&w, ear, &mut h);
            h.heard(&[]).pop()
        };
        let one = |id: u32, a: i32, b: i32| Seen { id, kind: robots::Kind::Cargo, from: off(a), to: off(b), secs: 1000.0, went: 0.0, holds: 0 };
        all.told(&w, vec![one(1, 60, 90)], vec![], vec![]);
        assert!(hear(&all).is_none(), "60 m off");
        all.told(&w, vec![one(2, 6, 40)], vec![], vec![]);
        let (row, near, way) = hear(&all).unwrap();
        let there = (w.block_centre(off(6)) - ear).normalize();
        assert!(row == FLY && near > 0.3 && way.dot(there) > 0.9, "{near} {way}");
        all.told(&w, (3..40).map(|k| one(k, 7, 40)).collect(), vec![], vec![]);
        let swarm = hear(&all).unwrap().1;
        assert!(swarm > near * 1.5 && swarm <= near * 2.01, "{swarm} against {near}");
        let rows = crate::audio::parse(crate::audio::ROWS_TOML).unwrap();
        for (name, far) in [(FLY, HEARD_M), (crate::drone::FLY, crate::drone::HEARD_M)] {
            assert_eq!(rows.iter().find(|r| r.name == name).unwrap().reach, far, "{name}");
        }
    }

    /// The cells laid out near are those every cell looked at would give, also as some are built; and what the biggest plan costs a frame.
    #[test]
    fn laid_out_cells_near_are_found_by_chunk() {
        let w = World::new(768, 256, 1);
        let home = w.air_over_ground(0, w.bodies[0].spawn);
        let (mut laid, mut all) = (Laid::default(), HashMap::new());
        for k in 0..40_000i32 {
            let b = Block { pos: home.pos + glam::IVec3::new(k % 200 - 30, k / 200 % 100 - 50, k / 20_000 * 9), ..home };
            laid.set(b, Some((k % 3) as u16));
            all.insert(b, (k % 3) as u16);
        }
        for b in all.keys().copied().filter(|b| b.pos.x % 7 == 0).collect::<Vec<_>>() {
            laid.set(b, None);
            all.remove(&b);
        }
        for me in [home, Block { pos: home.pos + glam::IVec3::new(70, 20, 4), ..home }].map(|b| w.block_centre(b)) {
            let slow: HashMap<Block, u16> = all.iter().filter(|p| w.block_centre(*p.0).distance(me) <= PILE_DRAWN).map(|p| (*p.0, *p.1)).collect();
            assert!(slow.len() > 1000 && slow.len() < all.len());
            assert_eq!(laid.near(&w, me).collect::<HashMap<_, _>>(), slow);
        }
        // (more than are drawn: those left out are the far ones)
        let first: Vec<f64> = laid.near(&w, w.block_centre(home)).take(GHOSTS).map(|p| w.block_centre(p.0).distance(w.block_centre(home))).collect();
        assert!(first.len() == GHOSTS && first.iter().all(|d| *d < 50.0), "{:?}", first.iter().copied().fold(0.0, f64::max));
        all.keys().for_each(|b| laid.set(*b, None));
        assert!(laid.0.is_empty(), "nothing is left of it");
    }

    /// Looking one way draws, of the robots all round, just those that way, each as with no view given.
    #[test]
    fn robots_out_of_the_view_are_not_posed() {
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let home = w.air_over_ground(0, b.spawn);
        let me = w.block_centre(home);
        let mut m = crate::models::tests::all_shipped();
        let mut r = Robots::default();
        let cell = |x: i32, y: i32| Block { pos: home.pos + glam::IVec3::new(x, y, 0), ..home };
        r.told(&w, (0..200).map(|k| Seen { id: k as u32, kind: robots::Kind::Cargo, from: cell(k % 40 - 20, k / 5 - 20), to: cell(20 - k % 37, 12 - k / 9), secs: 6.0, went: (k % 50) as f32 * 0.1, holds: 0 }).collect(), vec![], vec![]);
        m.piles = r.shown(&w, me, &m).0;
        let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
        let cams = vec![(me, glam::DMat3::IDENTITY); w.bodies.len()];
        let mut drawn = |planes| {
            m.planes = planes;
            m.frame(&w, &cams, 0, (me, DVec3::X, b.spawn), 0.0, None, &[], &mut fx, &mut audio);
            m.pieces.iter().map(|p| p.x).collect::<Vec<_>>()
        };
        let side = glam::Vec4::new(1.0, 0.0, 0.0, -8.0);
        let (all, some) = (drawn(None), drawn(Some([side; 6])));
        assert!(!some.is_empty() && some.len() < all.len() * 3 / 4, "{} of {}", some.len(), all.len());
        assert!(some.iter().all(|x| all.contains(x)), "drawn otherwise");
        assert!(all.iter().filter(|x| x[0][3] > 8.0).all(|x| some.contains(x)), "one in the view is missing");
    }

    /// What a thousand robots near the player, each with a load, cost the frame thread (the developer, 2026-12-23: "a 1000 robots going
    /// around"): placing them, and their models' pieces (`cargo test -p client --lib a_thousand_robots_drawn -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn a_thousand_robots_drawn() {
        let w = World::new(768, 256, 1);
        let b = &w.bodies[0];
        let home = w.air_over_ground(0, b.spawn);
        let me = w.block_centre(home);
        let mut m = crate::models::tests::all_shipped();
        let load = |k: i32| engine::items::ITEMS.named(["iron ingot", "copper ingot", "planks", "stone", "tin ingot"][k as usize % 5]).unwrap();
        for n in [0, 100, 1000] {
            let mut r = Robots::default();
            let cell = |x: i32, y: i32| Block { pos: home.pos + glam::IVec3::new(x, y, 0), ..home };
            r.told(&w, (0..n).map(|k| Seen { id: k as u32, kind: if k % 4 == 0 { robots::Kind::Builder } else { robots::Kind::Cargo }, from: cell(k % 40 - 20, k / 40 - 12), to: cell(20 - k % 37, 12 - k / 50), secs: 6.0, went: (k % 50) as f32 * 0.1, holds: load(k) }).collect(), vec![], vec![]);
            let (mut fx, mut audio) = (crate::fx::Fx::new(true, 64, 1.0, 1), crate::audio::Audio::new());
            let cams = vec![(DVec3::ZERO, glam::DMat3::IDENTITY); w.bodies.len()];
            let (mut place, mut draw) = (Vec::new(), Vec::new());
            for f in 0..200 {
                let t = Instant::now();
                m.piles = r.shown(&w, me, &m).0;
                place.push(t.elapsed().as_secs_f64() * 1e3);
                let t = Instant::now();
                m.frame(&w, &cams, 0, (me, DVec3::X, b.spawn), f as f64 / 60.0, None, &[], &mut fx, &mut audio);
                draw.push(t.elapsed().as_secs_f64() * 1e3);
            }
            [&mut place, &mut draw].into_iter().for_each(|v| v.sort_by(f64::total_cmp));
            println!("{n} robots: placed in {:.3} ms, their models in {:.3} ms (medians); {} pieces, {} draws", place[100], draw[100], m.pieces.len(), m.draws.len());
        }
    }
}
