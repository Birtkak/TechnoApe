//! Meteorite falls ([draft] the meteorite falls; `engine::meteorites`): the home's, from the seed and the clock, sent as
//! `/meteor`'s are (`launch_meteor`), never near a home or a base, and told to whoever saw one.
use engine::notice::{Notice, Tone};
use super::*;
use engine::meteorites as mf;
use engine::same::Same;

/// A fall's strike is quiet within this many metres of where it was foreseen (`quiet_at`).
const QUIET_M: f64 = 32.0;
/// Flights foreseen for one slot's fall at the most (each some 10 000 steps on the tick thread); a slot whose
/// first places all miss has none.
const MAX_FLIGHTS: u32 = 3;
/// The most meteorites on their way at once that a shower adds to.
const MOST_COMING: usize = 10;

/// A shower being sent: whose, where they stood, when it was due, and its meteorites still to send. One a tick (`send_one`): each flight is foreseen on the
/// tick thread, some 8 ms, and five at once would hold it up.
pub(crate) struct Shower {
    who: u32,
    body: usize,
    feet: DVec3,
    begun: u64,
    rocks: std::collections::VecDeque<engine::strikes::Rock>,
    /// How far from `feet` the nearest comes down, and where; and how many are sent.
    near: Option<(f64, DVec3)>,
    sent: Vec<Block>,
}
#[cfg(test)]
impl Shower {
    pub(super) fn at(who: u32, body: usize, feet: DVec3, begun: u64) -> Shower {
        Shower { who, body, feet, begun, rocks: Default::default(), near: None, sent: Vec::new() }
    }
}
/// Who else is told of a shower: whoever is within this many m of its walker, about as far as its rings are drawn (`client::strikes`).
const TOLD_M: f64 = 160.0;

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
        if self.home_meteors() >= 4 {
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
            if !mf::clear(under, &keep) || self.built_near(0, under, mf::CLEAR_M) {
                continue;
            }
            let Some((hit, _)) = edit::aim(&self.world, top, -f.dir, 6000.0) else { continue };
            let p = self.world.block_centre(hit);
            // (a sea slows it to a sink on its floor, nothing found: falls on land alone are made)
            if !mf::clear(p, &keep) || self.built_near(0, p, mf::CLEAR_M) || self.world.fluid_surface(p + (p - c).normalize()).is_some() {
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

    /// The showers on worlds without air (`engine::strikes`): each walker's own, told as it sets out. Only to who is out under the open sky on
    /// foot or in a rover, and never to who is away.
    pub(super) fn showers(&mut self) {
        let t1 = self.world.time;
        let t0 = self.shower_t.replace(t1).unwrap_or(t1);
        let asker = self.shower_asker.take();
        if self.warp > 1 {
            return;
        }
        let tick = self.tick;
        self.warned.retain(|w| w.1 > tick);
        self.send_one();
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let (id, asked) = (c.player.id, asker == Some(c.player.id));
            let b = self.world.frame_at(c.phys.pos);
            let Some(row) = self.world.rows.get(b).filter(|_| self.world.loaded(b)).and_then(|r| engine::strikes::row(&r.name)) else { continue };
            let Some(k) = row.due(self.seed, id, t0, t1).or(asked.then_some(self.tick)) else { continue };
            // (`shade` is looked at only for who can be hurt)
            let out = !c.spectator && !c.creative && c.vitals.dead.is_none() && c.avatar.is_none() && c.aboard.is_none() && !c.aired && !c.in_hull && c.shade[1] > 0.2;
            let low = (c.phys.pos - self.world.bodies[b].centre).length() - self.world.bodies[b].height((c.phys.pos - self.world.bodies[b].centre).normalize_or_zero()) < 30.0;
            if (out || asked) && low {
                let (feet, rocks) = (c.phys.pos, row.shower(self.seed, id, k).into());
                self.showering.push(Shower { who: id, body: b, feet, begun: self.tick, rocks, near: None, sent: Vec::new() });
            }
        }
    }

    /// The next meteorite of the first shower being sent, if its place is clear (`untouched`); after its last its walker is told.
    fn send_one(&mut self) {
        let Some(mut s) = (!self.showering.is_empty()).then(|| self.showering.remove(0)) else { return };
        if let Some(rock) = s.rocks.pop_front() {
            if let Some(at) = (self.meteors.len() < MOST_COMING).then(|| self.drop_rock(&s, &rock)).flatten() {
                let (hit, at) = at;
                s.sent.push(hit);
                let far = at.distance(s.feet);
                if s.near.is_none_or(|n| far < n.0) {
                    s.near = Some((far, at));
                }
            }
        }
        if !s.rocks.is_empty() {
            return self.showering.insert(0, s);
        }
        let Some((_, at)) = s.near else { return };
        let warn = engine::strikes::STRIKES.warn_s;
        let title = format!("{} in {warn:.0} s", if s.sent.len() > 1 { "Meteorites" } else { "Meteorite" });
        let mut told = Vec::new();
        for cl in self.clients.iter().filter(|c| c.player.id == s.who || self.world.frame_at(c.phys.pos) == s.body && c.phys.pos.distance(s.feet) < TOLD_M) {
            let feet = cl.phys.pos;
            let todo = if at.distance(feet) < 30.0 {
                "Right where you are: get out of the red ring".to_string()
            } else {
                format!("{} of you: stay out of the red rings", mf::way(self.world.bodies[s.body].centre, feet, at))
            };
            cl.tell(Notice::new(Tone::Bad, "meteorite", title.clone(), todo));
            told.push(cl.player.id);
        }
        let ends = s.begun + ((warn + 90.0) * TICK_HZ) as u64;
        self.warned.extend(s.sent.iter().map(|&hit| (hit, ends, told.clone())));
    }

    /// Meteorite `r` of shower `s` sent down, and where it will land; None when that place is not clear.
    pub(super) fn drop_rock(&mut self, s: &Shower, r: &engine::strikes::Rock) -> Option<(Block, DVec3)> {
        let p = &*engine::strikes::STRIKES;
        let body = self.world.bodies[s.body].clone();
        let up = (s.feet - body.centre).normalize();
        let (north, east) = mf::north_east(up);
        let (sin, cos) = r.way.sin_cos_same();
        let dir = (up + (north * cos + east * sin) * (r.far / body.radius)).normalize();
        let (hit, _) = edit::aim(&self.world, body.centre + dir * (body.height(dir).max(body.radius) + 40.0), -dir, 400.0)?;
        let at = self.world.block_centre(hit);
        if hit.body as usize != s.body || self.world.fluid_surface(at + dir).is_some() || !self.untouched(s.body, at, p.clear_m) {
            return None;
        }
        let (n, e) = mf::north_east(dir);
        let (sin, cos) = r.from.sin_cos_same();
        let g = self.world.gravity(at).length().max(0.1);
        let strike = r.strike(g, engine::impact::ground_strength(&self.world, hit), body.radius);
        let secs = p.warn_s + r.after - (self.tick - s.begun) as f64 / TICK_HZ;
        let (hit, .., flies) = self.launch_meteor(hit, n * cos + e * sin, strike, secs).ok()?;
        let at = self.world.block_centre(hit);
        // (what it really meets, a hill on its way, is asked again; and none comes sooner than was told)
        if flies < secs - 1.0 || !self.untouched(s.body, at, p.clear_m) {
            self.meteors.pop();
            self.events.pop();
            return None;
        }
        self.quiet.push((hit, self.tick + ((secs + 90.0) * TICK_HZ) as u64));
        Some((hit, at))
    }

    /// Whether nothing built, dug, parked or dropped is within `clear` m of `p` on body `b`: any cell not as the world made it counts.
    pub(super) fn untouched(&self, b: usize, p: DVec3, clear: f64) -> bool {
        let at = |face: u8, pos: glam::IVec3| self.world.block_centre(Block { body: b as u16, face, pos });
        self.none_parked(p, clear)
            && self.world.edits.iter().filter(|(k, _)| k.body as usize == b).all(|(k, m)| {
                m.keys().next().is_none_or(|q| at(k.face, *q).distance(p) > clear + CHUNK_REACH) || m.keys().all(|q| at(k.face, *q).distance(p) > clear)
            })
    }

    /// Whether no ship, empty rover or dropped thing is within `clear` m of `p` (a ship's middle, and half a huge one's length more).
    pub(super) fn none_parked(&self, p: DVec3, clear: f64) -> bool {
        self.world.rigid.list.iter().filter(|r| !r.debris).all(|r| r.pos.distance(p) > clear + if r.loose.is_none() { 30.0 } else { 0.0 })
            && self.rovers.list.iter().filter(|r| r.seats.iter().all(Option::is_none)).all(|r| r.at.pos.distance(p) > clear)
    }

    /// Whether a shower's meteorite about to strike at `hit` must not: something was put down, parked or dropped near there while it flew. (The ground other
    /// ones of its shower dug does not count.)
    pub(super) fn spared(&self, hit: Block) -> bool {
        let (p, clear) = (self.world.block_centre(hit), engine::strikes::STRIKES.clear_m);
        hit.body != 0 && self.quiet_at(hit) && (!self.none_parked(p, clear) || self.built_near(hit.body, p, clear))
    }

    /// The meteorites on their way to the home.
    pub(super) fn home_meteors(&self) -> usize {
        self.meteors.iter().filter(|m| m.0.body == 0).count()
    }

    /// A meteorite struck a world without air at `mid`, its crater `radius` m in radius: whoever stands near is hurt by what it flings, unless a roof
    /// or rock keeps it off; in the crater itself nobody lives.
    /// `told`: whom its shower was told to; nobody else is hurt (who came in, or joined, while it flew never saw its ring). None: one sent by `/meteor`.
    pub(super) fn struck_near(&mut self, body: usize, mid: DVec3, radius: f64, told: Option<&[u32]>) {
        for k in 0..self.clients.len() {
            let c = &mut self.clients[k];
            let far = c.phys.pos.distance(mid);
            let harm = engine::strikes::harm(far, radius);
            if harm == 0 || c.creative || c.spectator || c.avatar.is_some() || c.aboard.is_some() || c.vitals.dead.is_some() || self.world.frame_at(c.phys.pos) != body || told.is_some_and(|t| !t.contains(&c.player.id)) {
                continue;
            }
            // (a crater's bowl is 0.4 of its radius deep: rock over the head holds outside it)
            if c.shade[1] <= 0.2 && far > radius * 0.6 {
                continue;
            }
            let name = if c.player.name.is_empty() { "?".to_string() } else { c.player.name.clone() };
            c.inv_dirty = true;
            let n = if far < radius { harm } else { items::armoured(&c.slots, harm, &mut c.kept) };
            if c.vitals.hurt(n, || format!("{name} was struck by a meteorite")) {
                if let Some(line) = c.vitals.dead.clone() {
                    self.died(&line);
                    self.say(line);
                }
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

    /// Whether a block was put within `clear` m of `p` on body `body`: a chunk is looked through only when a cell lies
    /// within `clear` and `CHUNK_REACH`. A put block is one a recipe or work makes; ejecta and hand-moved ground are
    /// not. shortcut: a base of dug ground and laid stone is not seen.
    pub(super) fn built_near(&self, body: u16, p: DVec3, clear: f64) -> bool {
        let at = |face: u8, pos: glam::IVec3| self.world.block_centre(Block { body, face, pos });
        // (a block a recipe or a work makes, a torch or a rail too: the ground's own kinds, a crater's rock, rubble and iron, are not)
        let made = |v: u16| v != AIR && (engine::recipes::RECIPES.making(v).is_some() || engine::recipes::RECIPES.work_making(v).is_some());
        (self.world.edits.iter().filter(|(k, _)| k.body == body)).any(|(k, m)| {
            m.keys().next().is_some_and(|q| at(k.face, *q).distance(p) <= clear + CHUNK_REACH)
                && m.iter().any(|(q, &v)| made(v) && at(k.face, *q).distance(p) <= clear)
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
