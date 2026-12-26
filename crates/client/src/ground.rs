//! The ground answers the feet (ADR 0266): prints pressed into soft ground and snow, a kick of the ground's own grains
//! on a sprint's steps and a landing on dry loose ground, a ring of ripples round the feet each step wading. The
//! player's own steps (`frame/eye.rs`, where its footsteps sound). A print is a bare foot's shape, drawn as a contact
//! shadow is (`vs_shade`, `in_print`) at the foot, turned the way walked, left and right of the way walked in turn, two a footstep sound (one a stride). Only loose ground and
//! snow keep it, for as long as they lie as they were trodden; the oldest go past `PRINTS`.

use crate::fx::{At, FxGpu};
use engine::world::{Block, World};
use glam::DVec3;
use std::collections::VecDeque;

/// How many prints lie at once; how many are drawn, the newest, and how far off, m.
// shortcut: this player's own, forgotten when the game is left; in the save, by column, when others' are to be seen too
pub(crate) const PRINTS: usize = 1024;
const PRINTS_DRAWN: usize = 256;
const PRINT_FAR: f32 = 40.0;
/// How many have the ground under them looked at a frame.
const PRINTS_LOOKED: usize = 32;
/// How far a print lies to the side of the way walked (m).
const PRINT_SIDE: f64 = 0.11;
/// Half a print's length and a little (m): the half width of the square it is drawn in, and how far in from its cell's edge its
/// middle lies at least.
const PRINT_ROOM: f32 = 0.16;

/// What the ground under a step does, by its block's sound family and the snow in the feet's cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Answer {
    pub print: bool,
    pub kick: bool,
    pub ripple: bool,
}

/// A step's answer: `sound` the family of the block underfoot, `snow` whether snow lies where the feet stand,
/// `wading` in water to the shins, `hard` a sprint's step or a landing.
pub(crate) fn answer(sound: &str, snow: bool, wading: bool, hard: bool) -> Answer {
    if wading {
        return Answer { print: false, kick: false, ripple: true };
    }
    Answer { print: snow || sound == "dust", kick: hard && sound == "dust" || hard && sound == "dirt" && !snow, ripple: false }
}

/// What a print is pressed into: the feet's cell, the block under it and how high snow lies in it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Trodden {
    cell: Block,
    under: u16,
    snow: Option<f32>,
}

impl Trodden {
    pub(crate) fn of(world: &World, cell: Block) -> Trodden {
        let snow = world.snow.seen.get(&World::col(cell)).filter(|s| s.z == cell.pos.z).map(|s| s.top);
        Trodden { cell, under: world.block(Block { pos: cell.pos - glam::IVec3::Z, ..cell }), snow }
    }

    /// Whether it lies as it was trodden: not dug, not built or snowed over. (Snow gone altogether is most often only snow the server
    /// tells of no more, 16 m off: its prints wait for it, unseen.)
    fn lies(&self, world: &World) -> bool {
        let now = Trodden::of(world, self.cell);
        now.under == self.under && (now.snow == self.snow || now.snow.is_none()) && !engine::blocks::BLOCKS.solid(world.block(self.cell))
    }

    /// Whether what it is pressed into is there to be seen.
    fn seen(&self, world: &World) -> bool {
        self.snow.is_none() || world.snow.seen.contains_key(&World::col(self.cell))
    }
}

#[derive(Default)]
pub(crate) struct Prints {
    /// Each print's floor, its offset along the floor's axes (m), what it is pressed into, the way walked and whether the left foot's.
    list: VecDeque<(At, (f32, f32), Trodden, glam::Vec3, bool)>,
    left: bool,
    /// The print whose ground was last looked at.
    at: usize,
}

impl Prints {
    /// A print where the foot came down: `floor` the floor of the feet's cell (lifted to the snow's top when on snow),
    /// `on` the ground there, `feet` the body's point, `way` the way walked.
    pub(crate) fn press(&mut self, floor: At, on: Trodden, feet: glam::Vec3, way: glam::Vec3) {
        self.left = !self.left;
        let side = floor.axes[0].cross(way).normalize_or_zero() * if self.left { PRINT_SIDE as f32 } else { -PRINT_SIDE as f32 };
        let d = feet + side - floor.p;
        let off = (d.dot(floor.axes[1]), d.dot(floor.axes[2]));
        self.list.push_back((floor, off, on, way, self.left));
        while self.list.len() > PRINTS {
            self.list.pop_front();
        }
    }

    /// The prints that lie near `eye` (from the centre of body `body`), among the contact shadows (`info` 1 a right foot, 2 a left).
    pub(crate) fn shades(&mut self, world: &World, body: usize, eye: glam::Vec3) -> Vec<FxGpu> {
        let near = |p: &(At, (f32, f32), Trodden, glam::Vec3, bool)| p.2.cell.body as usize == body && p.0.p.distance_squared(eye) < PRINT_FAR * PRINT_FAR;
        for _ in 0..PRINTS_LOOKED.min(self.list.len()) {
            self.at = (self.at + 1) % self.list.len().max(1);
            if self.list.get(self.at).is_some_and(|p| near(p) && !p.2.lies(world)) {
                self.list.remove(self.at);
            }
        }
        // a shade is cut to its cell (never over a step): a print near the edge is moved in so it stays whole
        let room = |half: f32, v: f32| v.clamp(-(half - PRINT_ROOM).max(0.0), (half - PRINT_ROOM).max(0.0));
        let print = |(at, off, _, way, left): &(At, (f32, f32), Trodden, glam::Vec3, bool)| {
            let p = at.p + at.axes[1] * room(at.half.y, off.0) + at.axes[2] * room(at.half.z, off.1);
            let flat = *way - at.axes[0] * way.dot(at.axes[0]);
            FxGpu { p: p.to_array(), size: PRINT_ROOM, info: 1 + *left as u32, angle: 0.0, a: crate::fx::pack_dir(flat), b: 0, body: crate::fx::slot_word(at.body) }
        };
        self.list.iter().rev().filter(|p| near(p) && p.2.seen(world)).take(PRINTS_DRAWN).map(print).collect()
    }
}

/// The floor a print lies on in the feet's cell `c`: lifted to the top of any snow in it.
pub(crate) fn print_floor(world: &World, c: Block) -> At {
    let mut at = At::floor_of(world, c);
    if let Some(s) = world.snow.seen.get(&World::col(c)).filter(|s| s.z == c.pos.z) {
        at.p += at.axes[0] * (s.top * 2.0 * at.half.x + 0.004);
    }
    at
}

impl crate::app::App {
    /// The ground's answer to one of this player's footsteps: `feet` the body's point, `under` the block stood on.
    pub(crate) fn ground_step(&mut self, feet: DVec3, under: u16, sound: &str, wading: bool, land: bool) {
        let up = engine::phys::up(&self.world, feet);
        let c = self.world.block_at(feet + up * 0.1);
        let snow = self.world.snow.sunk(World::col(c), c.pos.z) > 0.0;
        let a = answer(sound, snow, wading, land || self.sprinted);
        let centre = self.world.bodies[c.body as usize].centre;
        if a.print {
            let way = self.me.vel - up * self.me.vel.dot(up);
            let moving = way.length() > 0.1;
            let way = if moving { way } else { self.me.fwd };
            // a footstep sounds once a stride (`STEP_M`): the other foot came down half a stride back, if the body
            // moved there and that foot stood on the same level of soft ground (not over a step, not on grass)
            let back = feet - way.normalize() * (crate::app::STEP_M * crate::ambience::stretch(way.length()) / 2.0);
            let bc = self.world.block_at(back + up * 0.1);
            let b_under = self.world.block(Block { pos: bc.pos - glam::IVec3::Z, ..bc });
            let b_sound = engine::blocks::BLOCKS.get(b_under).filter(|d| d.solid).map_or("", |d| d.sound.as_str());
            let b_snow = self.world.snow.sunk(World::col(bc), bc.pos.z) > 0.0;
            if moving && bc.pos.z == c.pos.z && bc.body == c.body && answer(b_sound, b_snow, false, false).print {
                self.prints.press(print_floor(&self.world, bc), Trodden::of(&self.world, bc), (back - centre).as_vec3(), way.as_vec3());
            }
            self.prints.press(print_floor(&self.world, c), Trodden::of(&self.world, c), (feet - centre).as_vec3(), way.as_vec3());
        }
        if a.kick {
            let mut at = At::point(c.body, feet - centre, DVec3::ZERO, (feet - centre).length());
            at.block = under;
            self.fx.play_named("kick", &at);
        }
        if a.ripple {
            if let Some(r) = self.world.water_surface(feet + up * 0.05) {
                let p = (feet - centre).normalize() * r;
                self.fx.play_named("ripple", &At::point(c.body, p, DVec3::ZERO, r));
            }
        }
    }

    /// The ground thrown up by a rover's wheel at `p` (ADR 0627), where it is dry and loose.
    pub(crate) fn wheel_dust(&mut self, p: DVec3) {
        let up = engine::phys::up(&self.world, p);
        let c = self.world.block_at(p + up * 0.1);
        let under = self.world.block(Block { pos: c.pos - glam::IVec3::Z, ..c });
        let sound = engine::blocks::BLOCKS.get(under).filter(|d| d.solid).map_or("", |d| d.sound.as_str());
        if answer(sound, self.world.snow.sunk(World::col(c), c.pos.z) > 0.0, false, true).kick {
            let at = p - self.world.bodies[c.body as usize].centre;
            self.fx.play_named("wheel dust", &At { block: under, ..At::point(c.body, at, DVec3::ZERO, at.length()) });
        }
    }
}

#[test]
fn soft_ground_takes_prints_dry_ground_kicks_and_water_ripples() {
    assert_eq!(answer("dirt", false, false, false), Answer { print: false, kick: false, ripple: false }, "earth holds");
    assert_eq!(answer("dust", false, false, true), Answer { print: true, kick: true, ripple: false });
    assert_eq!(answer("stone", false, false, true), Answer { print: false, kick: false, ripple: false });
    assert!(!answer("grass", false, false, false).print, "grass springs back");
    assert!(answer("stone", true, false, false).print, "snow on rock takes a print");
    assert!(!answer("dirt", true, false, true).kick, "snow is not kicked up as dust");
    assert_eq!(answer("dirt", false, true, true), Answer { print: false, kick: false, ripple: true });
}

#[test]
fn prints_lie_left_and_right_of_the_way_and_the_oldest_go() {
    let mut w = World::new(768, 256, 1);
    let c = w.air_over_ground(0, w.bodies[0].spawn);
    let floor = At::floor_of(&w, c);
    let mut p = Prints::default();
    let (way, on, me) = (floor.axes[1], Trodden::of(&w, c), floor.p);
    for _ in 0..PRINTS + 5 {
        p.press(floor, on, floor.p, way);
    }
    assert_eq!(p.list.len(), PRINTS, "the oldest go past the cap");
    let side = |i: usize| p.list[i].1 .1;
    assert!(side(0) * side(1) < 0.0 && (side(0).abs() - PRINT_SIDE as f32).abs() < 1e-3, "{} {}", side(0), side(1));
    assert!(p.list.iter().all(|q| q.1 .0.abs() < 1e-3), "beside the way, not along it");
    let feet: Vec<u32> = p.shades(&w, 0, me).iter().map(|s| s.info).collect();
    assert_eq!(feet.len(), PRINTS_DRAWN);
    assert!(feet[0] != feet[1] && feet[0] == feet[2] && feet.iter().all(|f| [1, 2].contains(f)), "left and right in turn: {feet:?}");
    // one pressed right at its cell's edge is moved in and still drawn
    let mut q = Prints::default();
    q.press(floor, on, floor.p + floor.axes[1] * (floor.half.y - 0.01), floor.axes[2]);
    let s = q.shades(&w, 0, me);
    assert!(s.len() == 1 && s[0].size == PRINT_ROOM, "a print at the cell's edge is drawn whole: {:?}", s.first().map(|s| s.size));
    // out of sight they lie on; the ground dug from under them takes them along (bugs/2026-12-26_15-03-58)
    assert!(p.shades(&w, 0, me + floor.axes[1] * 2.0 * PRINT_FAR).is_empty() && p.list.len() == PRINTS);
    w.set_block(Block { pos: c.pos - glam::IVec3::Z, ..c }, engine::blocks::AIR);
    (0..=PRINTS / PRINTS_LOOKED).for_each(|_| drop(p.shades(&w, 0, me)));
    assert!(p.shades(&w, 0, me).is_empty() && p.list.is_empty(), "none hangs in the air");
    // one in snow the server tells of no more waits for it; one snowed over is gone
    let mut w = World::new(768, 256, 1);
    let snow = |w: &mut World, top: f32| drop(w.snow.seen.insert(World::col(c), engine::snow::Seen { z: c.pos.z, top, eighths: (top * 8.0) as u8, block: 1 }));
    snow(&mut w, 0.25);
    let mut q = Prints::default();
    q.press(print_floor(&w, c), Trodden::of(&w, c), floor.p, way);
    assert_eq!(q.shades(&w, 0, me).len(), 1);
    w.snow.seen.clear();
    assert!(q.shades(&w, 0, me).is_empty() && q.list.len() == 1, "unseen, not forgotten");
    snow(&mut w, 0.25);
    assert_eq!(q.shades(&w, 0, me).len(), 1);
    snow(&mut w, 0.5);
    assert!(q.shades(&w, 0, me).is_empty() && q.list.is_empty(), "snowed over");
}
