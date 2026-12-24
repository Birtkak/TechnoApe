//! Meteorite falls ([draft] the meteorite falls; `engine::meteorites`): the home's, from the seed and the clock, sent as
//! `/meteor`'s are (`launch_meteor`), never near a home or a base, and told to whoever saw one.
use engine::notice::{Notice, Tone};
use super::*;
use engine::meteorites as mf;

/// A fall's strike is quiet within this many metres of where it was foreseen (`quiet_at`).
const QUIET_M: f64 = 32.0;
/// Flights foreseen for one slot's fall at the most (each some 10 000 steps on the tick thread); a slot whose
/// first places all miss has none.
const MAX_FLIGHTS: u32 = 3;
/// A level 0 chunk's diagonal, 32 cells a side (`built_near`).
const CHUNK_REACH: f64 = 56.0;

impl Server {
    /// This tick's fall, if the clock's step since the last tick crossed a slot's moment: the slot's first place on land
    /// clear of every home and base by `CLEAR_M` (`bases`), coming from `COMING_S` out. None while four meteorites fly.
    pub(super) fn sky_falls(&mut self) {
        let tick = self.tick;
        self.quiet.retain(|q| q.1 > tick);
        let t1 = self.world.time;
        let t0 = self.fall_t.replace(t1).unwrap_or(t1);
        let Some(per) = mf::slot_s(self.world.rows[0].falls, self.world.bodies[0].year) else { return };
        let Some(k) = mf::due(self.seed, t0, t1, per) else { return };
        // (a slot passed over is not the asker's: a later fall is not told to them)
        let asker = self.fall_asker.take();
        if self.meteors.len() >= 4 {
            return;
        }
        let keep = self.bases();
        // (the tick thread's: the cheap checks on the place under the try first, and few flights foreseen)
        let mut flights = 0;
        for n in 0..mf::TRIES {
            let f = mf::fall(self.seed, k, per, n);
            let b = &self.world.bodies[0];
            let (c, top) = (b.centre, b.centre + f.dir * (b.radius + 3000.0));
            let under = c + f.dir * b.radius;
            if !mf::clear(under, &keep) || self.built_near(under) {
                continue;
            }
            let Some((hit, _)) = edit::aim(&self.world, top, -f.dir, 6000.0) else { continue };
            let p = self.world.block_centre(hit);
            // (a sea slows it to a sink on its floor, nothing found: falls on land alone are made)
            if !mf::clear(p, &keep) || self.built_near(p) || self.world.fluid_surface(p + (p - c).normalize()).is_some() {
                continue;
            }
            let (north, east) = mf::north_east((p - c).normalize());
            let flat = north * f.heading.cos() + east * f.heading.sin();
            if flights == MAX_FLIGHTS {
                return;
            }
            flights += 1;
            if let Ok((hit, s, _, _, secs)) = self.launch_meteor(hit, flat, f.strike, mf::COMING_S) {
                self.quiet.push((hit, tick + ((mf::COMING_S + 90.0) * TICK_HZ) as u64));
                // (a weather satellite tells everyone on this body, as `/fall`'s asker is told)
                if self.weather_watch() {
                    let at = self.world.block_centre(hit);
                    for cl in self.clients.iter().filter(|cl| self.world.frame_at(cl.phys.pos) == 0) {
                        cl.tell(Notice::new(Tone::Care, "meteorite", format!("Meteorite in {secs:.0} s"), format!("It lands {} of you", mf::way(c, cl.phys.pos, at))));
                    }
                }
                // (`/fall`'s asker: where, by the chat's place, which /goto takes)
                if let Some(cl) = asker.and_then(|id| self.clients.iter().find(|cl| cl.player.id == id)) {
                    let at = self.world.block_centre(hit) - c;
                    cl.link.send(ToClient::Chat(format!(
                        "a meteorite of {:.1} m at {:.0} m/s will land in {secs:.0} s at {:.0},{:.0},{:.0}, {} of you",
                        s.size,
                        s.speed,
                        at.x,
                        at.y,
                        at.z,
                        mf::way(c, cl.phys.pos, self.world.block_centre(hit))
                    )));
                }
                return;
            }
        }
    }

    /// Where a fall must not come down: every player's home (bed), here or away, and the base blocks (chests, furnaces
    /// and benches with their slots, farmland's crops); other built blocks are `built_near`'s.
    fn bases(&self) -> Vec<DVec3> {
        let homes = self.clients.iter().filter_map(|c| c.marks.home).chain(self.absent.values().filter_map(|p| p.marks.home));
        let kept = self.chests.keys().chain(self.furnaces.keys()).chain(self.crops.iter()).map(|k| unkey(*k));
        homes.chain(kept).filter(|b| b.body == 0).map(|b| self.world.block_centre(b)).collect()
    }

    /// Whether a block was put within `CLEAR_M` of `p` on the home: a chunk is looked through only when a cell lies
    /// within `CLEAR_M` and `CHUNK_REACH`. A put block is one a recipe or work makes; ejecta and hand-moved ground are
    /// not. shortcut: a base of dug ground and laid stone is not seen.
    fn built_near(&self, p: DVec3) -> bool {
        let at = |face: u8, pos: glam::IVec3| self.world.block_centre(Block { body: 0, face, pos });
        // (a block a recipe or a work makes: the ground's own kinds, a crater's rock, rubble and iron, are not)
        let made = |v: u16| BLOCKS.solid(v) && (engine::recipes::RECIPES.making(v).is_some() || engine::recipes::RECIPES.work_making(v).is_some());
        (self.world.edits.iter().filter(|(k, _)| k.body == 0)).any(|(k, m)| {
            m.keys().next().is_some_and(|q| at(k.face, *q).distance(p) <= mf::CLEAR_M + CHUNK_REACH)
                && m.iter().any(|(q, &v)| made(v) && at(k.face, *q).distance(p) <= mf::CLEAR_M)
        })
    }

    /// Whether cell `hit` is where a fall that came by itself strikes: its numbers are not said to everyone.
    pub(super) fn quiet_at(&self, hit: Block) -> bool {
        let at = self.world.block_centre(hit);
        self.quiet.iter().any(|q| q.0.body == hit.body && self.world.block_centre(q.0).distance(at) < QUIET_M)
    }

    /// A fall struck at cell `hit`, `streak` the point of its path `STREAK_S` before: each player on that body within
    /// `events::ERUPT_SEEN` who had it over the horizon is told where it fell from where it stands, roughly.
    pub(super) fn tell_fall(&self, hit: Block, streak: DVec3) {
        let i = hit.body as usize;
        let (c, at) = (self.world.bodies[i].centre, self.world.block_centre(hit));
        for cl in self.clients.iter().filter(|cl| self.world.frame_at(cl.phys.pos) == i) {
            let eye = cl.phys.pos + phys::up(&self.world, cl.phys.pos) * phys::EYE;
            if eye.distance(at) <= engine::events::ERUPT_SEEN && mf::seen(c, eye, streak) {
                cl.tell(Notice::new(Tone::Info, "meteorite", "A meteorite fell", format!("{} of you", mf::way(c, eye, at))));
            }
        }
    }
}
