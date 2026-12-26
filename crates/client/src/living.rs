//! What moves by itself in a quiet place round the eye: leaves that fall, drops from a cave's roof, spores over glowing fungus,
//! glints on lit crystals and fireflies on warm nights (rows of data/effects.toml). Presentation only: nothing is told the server.

use crate::app::App;
use crate::bench::Pose;
use crate::fx::At;
use engine::blocks::{AIR, BLOCKS, ROW};
use engine::clutter::{season, Thing, CLUTTER, NO_SEASON};
use engine::grotto;
use engine::phys;
use engine::world::{Block, World};
use glam::{DVec3, IVec3};

/// How far from the eye such places are looked for, m; one farther off than `LOST_M` is forgotten.
const LOOK_M: f64 = 14.0;
const LOST_M: f64 = 18.0;
/// Columns looked at a frame: the caves', of which each keeps its list, and the trees', cell by cell.
const CAVES: usize = 6;
const TREES: usize = 2;
/// A canopy is looked for from the eye up to this far over it, m, every second cell (a crown is thicker than one).
const CANOPY: i32 = 12;
/// The most places kept of each sort.
const KEPT: usize = 48;

/// The sorts of places, and what each gives at the most a second, and one place of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sort {
    Leaves,
    Drips,
    Spores,
    Crystals,
}
use Sort::*;
const SORTS: [(Sort, f64, f64); 4] = [(Leaves, 3.0, 0.06), (Drips, 1.2, 0.05), (Spores, 5.0, 0.3), (Crystals, 2.5, 0.12)];
/// Fireflies a second on the best of nights: each lives some 6 s.
const FIREFLIES: f64 = 10.0;

/// The places found so far, and what is owed to each sort's next one.
#[derive(Default)]
pub(crate) struct Living {
    found: [Vec<(Block, u16)>; 4],
    owed: [f64; 5],
    seed: u32,
}

/// What a cave's thing gives, by its row's name and what it hangs from: nothing for the rest.
fn sort_of(row: &engine::clutter::Row) -> Option<Sort> {
    let c = row.cave.as_ref().filter(|c| !c.wet)?;
    match c.way {
        grotto::Way::Drip if c.at == grotto::At::Roof && row.name.contains("stalactite") => Some(Drips),
        grotto::Way::Heart | grotto::Way::Patch if row.name.contains("fungus") => Some(Spores),
        grotto::Way::Pocket if row.name.contains("crystals") => Some(Crystals),
        _ => None,
    }
}

/// The leaf that falls from canopy block `m` in season `s` (`clutter::season`), and how many times as many as in summer.
/// None from what keeps its needles or fronds.
fn leaf_of(m: u16, s: u8) -> Option<(&'static str, f64)> {
    let d = BLOCKS.get(m).filter(|d| d.name.ends_with("leaves"))?;
    if ["spruce", "pine", "palm", "bamboo"].iter().any(|n| d.name.contains(n)) {
        return None;
    }
    let c = d.tone(if s == NO_SEASON { 0 } else { ROW[s as usize & 3] }).colour;
    Some(match s {
        0 if c[2] > c[1] => ("petals", 5.0),
        2 if c[0] > c[1] => ("leaves autumn", 5.0),
        3 if c[0] > c[1] => ("leaves autumn", 0.6),
        _ => ("leaves", 1.6),
    })
}

impl Living {
    /// A number from 0 to 1.
    fn rnd(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f64 / (1u32 << 24) as f64
    }

    /// A point level with the eye, anywhere in the round of `far` m.
    fn round(&mut self, eye: DVec3, up: DVec3, far: f64) -> DVec3 {
        let (s, t) = up.any_orthonormal_pair();
        let (a, r) = (self.rnd() * std::f64::consts::TAU, self.rnd().sqrt() * far);
        eye + (s * a.cos() + t * a.sin()) * r
    }

    fn keep(&mut self, sort: Sort, b: Block, m: u16) {
        let k = (self.rnd() * KEPT as f64) as usize;
        let v = &mut self.found[sort as usize];
        if v.iter().any(|x| x.0 == b) {
        } else if v.len() < KEPT {
            v.push((b, m));
        } else {
            v[k.min(KEPT - 1)] = (b, m);
        }
    }

    /// Looks at a few columns round the eye for what is alive there (`trees`: it may have some; `lies`: not taken), and forgets
    /// what is far off.
    pub(crate) fn look(&mut self, world: &World, eye: DVec3, trees: bool, lies: impl Fn(Block, &Thing) -> bool) {
        let up = phys::up(world, eye);
        for v in &mut self.found {
            v.retain(|x| world.block_centre(x.0).distance(eye) < LOST_M);
        }
        for _ in 0..CAVES {
            let b = world.block_at(self.round(eye, up, LOOK_M));
            for (at, th) in grotto::standing(world, b, 10) {
                if let Some(sort) = sort_of(&CLUTTER[th.row]).filter(|_| lies(at, &th)) {
                    self.keep(sort, at, th.row as u16);
                }
            }
        }
        for _ in 0..if trees { TREES } else { 0 } {
            let b = world.block_at(self.round(eye, up, LOOK_M));
            if !world.loaded(b.body as usize) {
                continue;
            }
            // (the column's height once, not once a cell)
            let (cell, high) = (|dz: i32| Block { pos: b.pos + IVec3::Z * dz, ..b }, world.column_height(b));
            let block = |dz: i32| world.edit(cell(dz)).unwrap_or_else(|| world.generated_under(cell(dz), high));
            let leaf = |dz: i32| Some(block(dz)).filter(|m| leaf_of(*m, NO_SEASON).is_some());
            // (from within a crown or under a hill nothing falls: the first cell met that is no air says it)
            let Some(z) = (0..=CANOPY).step_by(2).find(|z| block(*z) != AIR) else { continue };
            let z = if z > 0 && leaf(z - 1).is_some() { z - 1 } else { z };
            if let Some(m) = leaf(z).filter(|_| z > 0) {
                self.keep(Leaves, cell(z), m);
            }
        }
    }

    /// Whether sort `k` gives one now, at `rate` a second.
    fn due(&mut self, k: usize, rate: f64, dt: f64) -> bool {
        self.owed[k] = (self.owed[k] + rate * dt).min(2.0);
        let due = self.owed[k] >= 1.0;
        if due {
            // (never by the clock: the next comes after half to one and a half of the mean wait)
            self.owed[k] -= 0.5 + self.rnd();
        }
        due
    }

    /// The place that gives something this frame, of each sort: at `share` of its rate.
    fn gives(&mut self, share: impl Fn(Sort) -> f64, dt: f64) -> impl Iterator<Item = (Sort, Block, u16)> {
        SORTS.map(|(sort, most, each)| {
            let n = self.found[sort as usize].len();
            let rate = (n as f64 * each * share(sort)).min(most);
            let due = n > 0 && self.due(sort as usize, rate, dt);
            due.then(|| (self.rnd() * n as f64) as usize).map(|k| {
                let (b, m) = self.found[sort as usize][k.min(n - 1)];
                (sort, b, m)
            })
        })
        .into_iter()
        .flatten()
    }

    /// A place that turned out to be gone (dug, picked).
    fn gone(&mut self, sort: Sort, b: Block) {
        self.found[sort as usize].retain(|x| x.0 != b);
    }

    /// One of the stalactites near, for the drop that is heard.
    fn drips(&mut self) -> Option<Block> {
        let k = self.rnd();
        let v = &self.found[Drips as usize];
        v.get((k * v.len() as f64) as usize).map(|x| x.0)
    }
}

/// What the head hears of the place (`App::hear`): its trees and grass (0 to 1), the wind, the warm night's life.
pub(crate) struct Mood {
    pub life: f32,
    pub blow: f64,
    pub night: f32,
}

/// What falls from `p` on body `cf`, to the ground or onto the water over it.
fn falling(world: &World, cf: usize, p: DVec3) -> Option<At> {
    let centre = world.bodies[cf].centre;
    let mut at = At::falling(world, cf as u16, p - centre, DVec3::ZERO)?;
    let foot = centre + (p - centre).normalize() * (at.floor as f64 + 0.05);
    if let Some(top) = world.water_surface(foot).filter(|r| *r < (p - centre).length()) {
        if top > at.floor as f64 {
            (at.floor, at.col) = (top as f32, crate::fx::Column::NONE);
        }
    }
    Some(at)
}

impl App {
    /// Each frame: what falls, drips, floats and twinkles round the eye `p`.
    pub(crate) fn living(&mut self, dt: f64, p: &Pose, mood: Mood) {
        let cf = self.world.frame_at(p.pos);
        if !self.fx.on || self.world.bodies.get(cf).is_none_or(|b| b.gas) {
            return;
        }
        let dt = dt.min(0.1);
        let (home, eye, centre) = (cf == 0, p.pos, self.world.bodies[cf].centre);
        let mut living = std::mem::take(&mut self.living);
        living.look(&self.world, eye, home && mood.life > 0.05, |b, t| self.untaken(b, t));
        self.living = living;
        let s = season(phys::up(&self.world, eye), self.world.time, self.world.sky.year);
        let share = |sort| match sort {
            Leaves => 1.0 + mood.blow.min(2.0),
            // (only home's caves are warm and wet)
            Drips => home as u8 as f64,
            _ => 1.0,
        };
        let gives: Vec<_> = self.living.gives(share, dt).collect();
        for (sort, b, m) in gives {
            let up = phys::up(&self.world, self.world.block_centre(b));
            let at = self.world.block_centre(b);
            let stands = match sort {
                Leaves => self.world.block(b) == m,
                _ => self.grows(b),
            };
            if !stands {
                self.living.gone(sort, b);
                continue;
            }
            let falls = |p: DVec3| falling(&self.world, cf, p);
            let (row, at) = match sort {
                Leaves => match leaf_of(m, s) {
                    // (the rate is a summer's: what a season brings more, or less, is played as chance)
                    Some((row, k)) if self.living.rnd() < k / 5.0 => (row, falls(at - up * 0.7)),
                    _ => continue,
                },
                Drips => ("drip", falls(at - up * 0.3)),
                Spores => ("spores", falls(at)),
                Crystals if self.shone_on(at, p) => ("glint", Some(At::point(cf as u16, at + (eye - at).normalize_or_zero() * 0.2 - centre, DVec3::ZERO, 0.0))),
                Crystals => continue,
            };
            if let Some(at) = at {
                self.fx.play_named(row, &at);
            }
        }
        // fireflies: where the crickets are heard, over the grass itself
        if home && self.living.due(4, FIREFLIES * mood.night as f64, dt) {
            let up = phys::up(&self.world, eye);
            let high = 0.4 + 1.6 * self.living.rnd();
            let from = self.living.round(eye, up, LOOK_M) + up * 3.0;
            if let Some(mut at) = At::falling(&self.world, 0, from - centre, DVec3::ZERO) {
                let foot = at.p.normalize().as_dvec3() * at.floor as f64;
                let grass = BLOCKS.get(self.world.block(self.world.block_at(centre + foot - up * 0.3))).is_some_and(|d| d.sound == "grass");
                if grass && from.distance(centre + foot) < 8.0 {
                    at.p = (foot + up * high).as_vec3();
                    self.fx.play_named("firefly", &at);
                }
            }
        }
    }

    /// Whether cave thing `th` in cell `b` is not taken.
    fn untaken(&self, b: Block, th: &Thing) -> bool {
        engine::clutter::lies(&CLUTTER[th.row], self.streamer.taken.get(&b).copied(), engine::clutter::year(self.world.time, self.world.sky.year))
    }

    /// Whether what was found in cave cell `b` still grows there.
    fn grows(&self, b: Block) -> bool {
        grotto::at(&self.world, b).is_some_and(|t| self.untaken(b, &t))
    }

    /// Whether a lamp of the world or the one in hand shines on `at`.
    fn shone_on(&self, at: DVec3, p: &Pose) -> bool {
        // (a torch that is out, under water or without oxygen, shines on nothing)
        let held = || [self.slot, engine::items::OFFHAND].into_iter().any(|k| crate::gpu::held_lamp(&self.world, self.slot_block(k).and_then(|m| BLOCKS.get(m)), 0, p.pos, p.fwd, p.up).is_some());
        self.lamps.iter().any(|l| l.1.distance(at) < 9.0) || at.distance(p.pos) < 9.0 && held()
    }

    /// The drop that is heard at `at` is seen too: it falls from a stalactite near if there is one. Gives where from.
    pub(crate) fn drop_seen(&mut self, at: DVec3) -> DVec3 {
        // (not one farther off than the roof's would be: it may hang in the next cave)
        let near = self.living.drips().filter(|b| self.world.block_centre(*b).distance(at) < 10.0 && self.grows(*b));
        let at = near.map_or(at, |b| self.world.block_centre(b));
        let up = phys::up(&self.world, at);
        if let Some(a) = falling(&self.world, 0, at - up * 0.3) {
            self.fx.play_named("drip", &a);
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::clutter::Kind;
    use engine::liquid::{Ground, OPEN, U};

    #[test]
    fn a_leaf_falls_in_the_colour_of_its_season() {
        let id = |n| BLOCKS.id(n);
        let of = |n, s| leaf_of(id(n), s).map(|l| l.0);
        assert_eq!(of("broadleaf leaves", 1), Some("leaves"));
        assert_eq!(of("broadleaf leaves", 2), Some("leaves autumn"));
        assert_eq!(of("cherry leaves", 0), Some("petals"));
        assert_eq!(of("jungle leaves", 2), Some("leaves"), "green all year");
        assert_eq!(of("broadleaf leaves", NO_SEASON), Some("leaves"), "no seasons here");
        assert_eq!((of("spruce leaves", 2), of("palm leaves", 1), of("dirt", 1)), (None, None, None));
        let most = |s| leaf_of(id("oak leaves"), s).unwrap().1;
        assert!(most(2) > 3.0 * most(1) && (0..5).all(|s| most(s) <= 5.0), "the chance is a share of 5");
    }

    #[test]
    fn each_row_of_the_caves_gives_what_it_should() {
        let of = |n: &str| CLUTTER.iter().find(|r| r.name == n).map(sort_of).unwrap();
        assert_eq!([of("stalactite"), of("long stalactite"), of("stalagmite"), of("lava drip")], [Some(Drips), Some(Drips), None, None]);
        assert_eq!([of("great glowing fungus"), of("bracket fungus"), of("great glowing ice")], [Some(Spores), Some(Spores), None]);
        assert_eq!([of("wall quartz crystals"), of("sea lantern"), of("tube worms")], [Some(Crystals), None, None]);
        assert!(CLUTTER.iter().all(|r| r.kind == Kind::Pickup || r.cave.is_none() || sort_of(r).is_none()));
    }

    #[test]
    fn a_canopy_overhead_is_found_and_forgotten_once_far() {
        let mut w = World::with_grid(768, 256, 1, None, None, 0.0, 0);
        let foot = w.air_over_ground(0, DVec3::new(0.3, 0.2, 0.9).normalize());
        let leaves = BLOCKS.id("oak leaves");
        for (i, j) in (-15..=15).flat_map(|i| (-15..=15).map(move |j| (i, j))) {
            w.set_block(Block { pos: foot.pos + IVec3::new(i, j, 7), ..foot }, leaves);
        }
        let eye = w.block_centre(foot) + phys::up(&w, w.block_centre(foot)) * 1.1;
        let mut l = Living::default();
        for _ in 0..200 {
            l.look(&w, eye, true, |_, _| true);
        }
        let n = l.found[Leaves as usize].len();
        // (every second cell is asked: a crown one cell thick is seen where the ground's step suits)
        assert!(n > 5 && n <= KEPT, "{n}");
        assert!(l.found[Leaves as usize].iter().all(|x| x.1 == leaves && x.0.pos.z == foot.pos.z + 7));
        l.look(&w, eye + phys::up(&w, eye) * 40.0, false, |_, _| true);
        assert!(l.found[Leaves as usize].is_empty());
    }

    #[test]
    fn a_drop_over_a_pool_lands_on_the_water() {
        let mut w = World::with_grid(768, 256, 1, None, None, 0.0, 0);
        let foot = w.air_over_ground(0, DVec3::new(0.3, 0.2, 0.9).normalize());
        let over = w.block_centre(Block { pos: foot.pos + IVec3::Z * 5, ..foot });
        let dry = falling(&w, 0, over).unwrap().floor;
        let floor = w.ground().gaps(World::col(foot)).last().unwrap().0;
        w.water.set_column(&(World::col(foot), vec![(floor, OPEN, 2 * U)]));
        let wet = falling(&w, 0, over).unwrap().floor;
        assert!(wet > dry + 1.0 && wet < dry + 2.5, "{dry} {wet}");
    }

    #[test]
    fn no_sort_gives_more_than_its_most() {
        let mut l = Living::default();
        let b = Block { body: 0, face: 0, pos: IVec3::ZERO };
        l.found = std::array::from_fn(|_| (0..KEPT as i32).map(|k| (Block { pos: IVec3::X * k, ..b }, 1)).collect());
        let mut n = [0; 4];
        for _ in 0..60 * 100 {
            l.gives(|_| 9.0, 1.0 / 60.0).for_each(|g| n[g.0 as usize] += 1);
        }
        for (sort, most, _) in SORTS {
            let (got, most) = (n[sort as usize] as f64, most * 100.0);
            assert!((0.85 * most..1.15 * most).contains(&got), "{sort:?}: {got} of {most}");
        }
        l.found.iter_mut().for_each(Vec::clear);
        assert_eq!((0..600).map(|_| l.gives(|_| 9.0, 0.1).count()).sum::<usize>(), 0, "nothing near, nothing moves");
    }

    #[test]
    fn its_effects_are_there() {
        let w = World::with_grid(768, 256, 1, None, None, 0.0, 0);
        let mut fx = crate::fx::Fx::new(true, 256, 1.0, 3);
        for row in ["leaves", "leaves autumn", "petals", "drip", "spores", "glint", "firefly"] {
            let live = fx.live();
            assert!(fx.play_named(row, &At::point(0, DVec3::new(0.0, 2000.0, 0.0), DVec3::ZERO, 1990.0)), "{row}");
            assert_eq!(fx.live(), live + 1, "{row}: one at a time");
        }
        fx.step(&w, 0.1);
    }
}
