//! The flying robots ([draft], `engine::robots`) as the client shows them: each on its way from the one word its flight began with, what
//! it carries under it; the cells laid out for them as ghosts, those marked to go under a red mark; the plan in hand used on a block.
use crate::fx::{self, FxGpu};
use crate::piles::{Lying, PILE_DRAWN};
use crate::App;
use engine::blocks::{AIR, BLOCKS};
use engine::multiblocks::Holds;
use engine::net::ToServer;
use engine::robots::{self, Seen};
use engine::world::Block;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

/// The most laid-out cells drawn, the nearest first come: a big plan's rest shows as it is come near to.
const GHOSTS: usize = 1500;
/// How large what a robot carries is, and a mark over a block to be taken away, m.
const CARRIED_M: f32 = 0.35;
/// How much larger a robot flies than its item lies (the developer, 2026-12-23: "a bit bigger and blockier"): a cube of about 0.75 m, 1.2 m over its rotors.
const FLOWN: f32 = 1.8;
const MARK_M: f32 = 0.2;

/// What the server told of the robots.
#[derive(Default)]
pub(crate) struct Robots {
    air: BTreeMap<u32, (Seen, Instant)>,
    /// What each laid-out cell is to become (`AIR`: taken away).
    plans: HashMap<Block, u16>,
}

impl Robots {
    pub(crate) fn told(&mut self, seen: Vec<Seen>, gone: Vec<u32>, plans: Vec<(Block, Option<u16>)>) {
        self.air.retain(|id, _| !gone.contains(id));
        let now = Instant::now();
        self.air.extend(seen.into_iter().map(|s| (s.id, (s, now))));
        for (b, w) in plans {
            match w {
                Some(m) => drop(self.plans.insert(b, m)),
                None => drop(self.plans.remove(&b)),
            }
        }
    }
}

impl App {
    /// The robots near and the marks on what is to go.
    pub(crate) fn robots_shown(&self) -> (Vec<Lying>, Vec<FxGpu>) {
        let (w, me, models) = (&self.world, self.me.pos, &self.models);
        let (mut lying, mut cubes) = (Vec::new(), Vec::new());
        for (s, told) in self.robots.air.values() {
            let p = s.at(w, told.elapsed().as_secs_f64());
            if p.distance(me) > PILE_DRAWN {
                continue;
            }
            let centre = w.bodies[s.from.body as usize].centre;
            let up = (p - centre).normalize();
            let way = w.block_centre(s.to) - w.block_centre(s.from);
            let fwd = way.reject_from(up).try_normalize().unwrap_or_else(|| up.any_orthonormal_vector());
            let axes = [up.as_vec3(), fwd.as_vec3(), up.cross(fwd).as_vec3()];
            let name = engine::items::ITEMS.name(robots::item_of(s.kind)).to_string();
            if models.lying_half(&name, true, false).is_some() {
                // (its face, the model's -z, along the flight, which is the x axis)
                lying.push(Lying { name: name.into(), item: true, tool: false, body: s.from.body, p: p - centre, axes, turn: -std::f32::consts::FRAC_PI_2, fit: FLOWN, joined: None, shows: None });
            }
            if s.holds == 0 {
                continue;
            }
            let under = (p - centre - up * CARRIED_M as f64).as_vec3();
            let (is_item, load) = (s.holds >= engine::items::ITEM_BASE, crate::models::stack_name(engine::items::Stack::new(s.holds, 1)).to_string());
            match models.lying_half(&load, is_item, false) {
                Some(half) => lying.push(Lying { name: load.into(), item: is_item, tool: false, body: s.from.body, p: under.as_dvec3(), axes, turn: 0.0, fit: (CARRIED_M * 0.5 / half).min(1.0), joined: None, shows: None }),
                None => {
                    let info = fx::block_bits(engine::items::ITEMS.look(s.holds)) | fx::look_bits(fx::Look::Debris as u32) | crate::rigid::BODY_BIT;
                    cubes.push(FxGpu { p: under.to_array(), size: CARRIED_M * 0.7, info, angle: 0.0, a: fx::pack_dir(axes[0]), b: s.id, body: fx::slot_word(s.from.body) });
                }
            }
        }
        let go = self.robots.plans.iter().filter(|(b, m)| **m == AIR && w.block_centre(**b).distance(me) <= PILE_DRAWN);
        // shortcut: a block to go under another shows no mark of its own: the top one's stands for it
        let red = BLOCKS.id("red dust");
        for b in go.map(|p| *p.0).take(GHOSTS) {
            let over = Block { pos: b.pos + glam::IVec3::Z, ..b };
            if w.block(over) != AIR {
                continue;
            }
            let info = fx::block_bits(red) | fx::look_bits(fx::Look::Block as u32) | 1 << 19;
            let (a, code) = fx::cell_code(fx::gpu_cell(w, over));
            cubes.push(FxGpu { p: [0.0, 0.0, MARK_M - 0.5], size: MARK_M, info, angle: 0.0, a, b: code, body: fx::slot_word(b.body) });
        }
        (lying, cubes)
    }

    /// The ghosts of the blocks laid out near.
    pub(crate) fn robot_plans(&self) -> (Vec<Lying>, Vec<FxGpu>) {
        let (w, me, models) = (&self.world, self.me.pos, &self.models);
        let near = self.robots.plans.iter().filter(|(b, m)| **m != AIR && w.block_centre(**b).distance(me) <= PILE_DRAWN && w.block(**b) == AIR);
        let set: Vec<(Block, u16, Holds)> = near.take(GHOSTS).map(|(b, m)| (*b, *m, Holds::Nothing)).collect();
        crate::piles::planned(w, &set, &|n| models.lying_scale(n))
    }

    /// The block laid out at `b`, when `m` is what goes there: it goes down turned as its ghost.
    pub(crate) fn plan_at(&self, b: Block, m: u16) -> Option<u16> {
        self.robots.plans.get(&b).copied().filter(|w| *w != AIR && engine::edit::turns_into(m, *w))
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
